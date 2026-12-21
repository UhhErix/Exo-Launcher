using System.Collections.Concurrent;
using System.Diagnostics;
using System.Globalization;
using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// A game's Properties: what its store's own Properties page offers, done by Exo
/// where the store lets a program do it. Steam changes go through the Steam
/// client's own calls (the helper's <c>set</c>), so Steam writes its manifests
/// itself; Legendary's per-game config is written only while Legendary is not
/// running. A change that downloads or deletes files hands the work to the
/// store's own download, which shows in Exo's downloads.
/// </summary>
public sealed partial class WebHostBridge
{
    private static readonly ConcurrentDictionary<string, IReadOnlyList<EpicComponent>> EpicSdlCache = new(StringComparer.Ordinal);
    private static readonly ConcurrentDictionary<string, IReadOnlyDictionary<string, long>> EpicTagSizeCache = new(StringComparer.Ordinal);

    private readonly SteamFileRequests _steamFileRequests = new();

    private async Task<object> GamePropertiesAsync(JsonElement p, bool hasParams, CancellationToken ct)
    {
        var id = ReadString(p, hasParams, "id");
        if (!string.IsNullOrWhiteSpace(id))
            await _steamFileRequests.WaitForMoveAsync(id, ct).ConfigureAwait(true);
        var game = await PropertiesGameAsync(id, ct).ConfigureAwait(true);
        if (game is null) return new { ok = false, message = "Game not found. Refresh the library." };
        try
        {
            return (await Task.Run(() => BuildPropertiesAsync(game, ct), ct).ConfigureAwait(true)).ToDto();
        }
        catch (Exception ex) when (ex is not OperationCanceledException)
        {
            AppLog.Warn($"game.properties failed: {ex.GetType().Name}: {ex.Message}");
            return new { ok = false, message = "Exo could not read this game's properties." };
        }
    }

    // Steam can open or close while the request waits for the write gate. Only the pass that
    // handles the change knows whether it took effect. A warning can accompany either result.
    internal readonly record struct PropertyChange(string? Message, bool Pending = false)
    {
        internal string? SteamAccountId { get; init; }

        internal PropertyChange ForSteamChoice(bool? waiting, string? note) => waiting switch
        {
            true => new(note ?? Message, Pending: true),
            false => default,
            null => this,
        };

        internal async Task<object> BuildReplyAsync(string key, Func<Task<PropertiesView>> load)
        {
            if (key == "folder" && Pending)
                return new { ok = false, pending = true, message = Message };
            return (await load().ConfigureAwait(false)).Reply(key, this);
        }

        internal object Reply(object properties) => Pending
            ? new { ok = true, pending = true, message = Message, properties }
            : new { ok = true, message = Message, properties };
    }

    private async Task<object> GamePropertiesSetAsync(JsonElement p, bool hasParams)
    {
        var id = ReadString(p, hasParams, "id");
        var key = ReadString(p, hasParams, "key") ?? "";
        var moving = key == "folder" && id?.StartsWith("steam:", StringComparison.OrdinalIgnoreCase) == true;
        var otherMove = false;
        using var submission = moving ? _steamFileRequests.TryBegin(id!, moving: true, out otherMove) : null;
        if (moving && submission is null) return MoveConflict(otherMove);
        var game = await PropertiesGameAsync(id, _bridgeLifetime.Token).ConfigureAwait(true);
        if (game is null) return new { ok = false, message = "Game not found. Refresh the library." };
        var value = ReadString(p, hasParams, "value") ?? "";
        var secret = ReadString(p, hasParams, "secret");
        PropertyChange change;
        try
        {
            change = await ApplyPropertyAsync(game, key, value, secret, _bridgeLifetime.Token).ConfigureAwait(true);
        }
        catch (Exception ex) when (ex is InvalidDataException or UserFacingException)
        {
            return new { ok = false, message = ex.Message };
        }
        catch (Exception ex) when (ex is not OperationCanceledException)
        {
            AppLog.Warn($"game.properties.set {key} failed: {ex.GetType().Name}: {ex.Message}");
            return new { ok = false, message = "That change did not go through. Try again." };
        }
        return await change.BuildReplyAsync(key,
            () => Task.Run(() => BuildPropertiesAsync(game, _bridgeLifetime.Token))).ConfigureAwait(true);
    }

    private async Task<GameEntry?> PropertiesGameAsync(string? id, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        if (string.IsNullOrWhiteSpace(id)) return null;
        // The library's account checks and every read below (the game's folder, Steam's config files, appinfo) run
        // off the UI thread: each open of Properties read appinfo there.
        var lifetime = _bridgeLifetime.Token;
        await Task.Run(() => _services.Library.GetLibraryAsync(ct: lifetime), ct).WaitAsync(ct).ConfigureAwait(true);
        ct.ThrowIfCancellationRequested();
        return _services.Library.Find(id) is { Installed: true } game ? game : null;
    }

    private static bool LaunchOptionsStore(GameEntry game) =>
        game.Store is StoreKind.Steam or StoreKind.Epic or StoreKind.Gog or StoreKind.Amazon or StoreKind.Local;

    /// <summary>
    /// The stores Exo passes launch options to, for any game but Riot's or one Exo couldn't check (the kept answer, so
    /// Properties waits on no walk); and the one sentence shown in place of the field when it is refused.
    /// </summary>
    private static (bool Takes, string? Note) TakesLaunchOptions(GameEntry game)
    {
        if (!LaunchOptionsStore(game)) return (false, null);
        var answer = AntiCheatCheck.Cached(game);
        return AntiCheatCheck.Allows(game, answer, AntiCheatCheck.Change.LaunchOptions)
            ? (true, null)
            : (false, AntiCheatCheck.LaunchSentence(game, answer, admin: false, field: true));
    }

    private async Task<PropertiesView> BuildPropertiesAsync(GameEntry game, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        var running = _services.Launcher.GetGameRunState(game).IsRunning;
        var adapter = _services.FindAdapter(game.Store);
        var canVerify = adapter is IStoreRepair repair && repair.CanRepair(game);
        var launchOptions = TakesLaunchOptions(game);
        var common = new PropertiesView
        {
            Store = game.Store.ToString().ToLowerInvariant(),
            LaunchOptions = launchOptions.Takes ? _services.Settings.LaunchArgs(game.Id) : null,
            LaunchOptionsNote = launchOptions.Note,
            SizeBytes = game.SizeBytes is > 0 ? game.SizeBytes : null,
            VerifyLabel = canVerify ? game.Store == StoreKind.Steam ? "Verify files" : "Repair" : null,
            CanBrowse = !string.IsNullOrWhiteSpace(game.Path) && Directory.Exists(game.Path),
            Running = running,
        };
        if (game.Store == StoreKind.Steam && SteamProtocol.IsValidAppId(game.LaunchTarget))
        {
            // Steam Input, cloud saves and updates are Exo's to keep (WebHostBridge.SteamOverlay): no row. The overlay is
            // Exo's rule until the player picks it here. Steam's own page stays one press away where Steam Input maps the
            // controller, for its layout.
            var app = await Task.Run(() => FillSteamAsync(common, game.LaunchTarget!, ct), ct).ConfigureAwait(true);
            ct.ThrowIfCancellationRequested();
            if (app is not null && SteamInputInUse(game.LaunchTarget!, app)) common.StoreProperties = "Steam";
            (common.SteamOverlay, common.SteamOverlayNote, common.SteamPending, common.SteamAccountId) = SteamOverlayState(game.LaunchTarget!);
            common.AntiCheatLaunch = AntiCheatLaunchFor(game);
        }
        else if (game.Store == StoreKind.Epic && LegendaryProperties.IsAppName(game.LaunchTarget))
            await Task.Run(() => FillEpicAsync(common, game.LaunchTarget!, ct), ct).ConfigureAwait(true);
        if (game.Store != StoreKind.Steam)
            (common.ThroughSteam, common.SteamPending, common.SteamAccountId) = await Task.Run(() => ThroughSteamFor(game), ct).ConfigureAwait(true);
        if (common.SteamPending == true) common.SteamPendingNote = SteamPendingMessage();
        return common;
    }

    /// <summary>
    /// Properties › Anti-cheat for a Steam game whose Play menu has an entry without its anti-cheat (NBA 2K26's "without
    /// EAC (offline only)"): "with" (the default) or "without", and Steam's own words for that entry. A game left on
    /// "without" after Steam stopped offering the entry keeps the row (Play refuses until it goes back to "with"); null
    /// for any other.
    /// </summary>
    private (string Value, string Detail)? AntiCheatLaunchFor(GameEntry game)
    {
        if (game.Store != StoreKind.Steam || AntiCheatCheck.IsRiot(game) || AntiCheatCheck.SteamAppId(game) is not { } id) return null;
        var without = _services.Settings.SteamWithoutAntiCheat(game.Id);
        if (AntiCheatCheck.SteamFreeEntry(id) is { } entry) return (without ? "without" : "with", entry.Description);
        return without ? ("without", "Steam no longer offers this game without its anti-cheat. Pick Launch with anti-cheat to play.") : null;
    }

    /// <summary>The pick saved: the store's own entry, or Steam's offline entry, which starts the game without its anti-cheat.</summary>
    private Task<string?> SetAntiCheatLaunchAsync(GameEntry game, bool without)
    {
        if (without)
        {
            _services.Settings.SetSteamWithoutAntiCheat(game.Id, true);
            AppLog.Info($"Anti-cheat: {game.Title} starts from Steam's entry without its anti-cheat.");
            return Task.FromResult<string?>("Plays offline, without anti-cheat, from Exo's Play.");
        }
        _services.Settings.SetSteamWithoutAntiCheat(game.Id, false);
        AppLog.Info($"Anti-cheat: {game.Title} starts with its anti-cheat again.");
        return Task.FromResult<string?>("Plays with anti-cheat.");
    }

    internal const string GlobalOverlayOffWarning =
        "Steam’s global in-game overlay is turned off in Steam Settings → In Game, so this game will not show it until that setting is on.";

    /// <summary>The overlay as the game will have it, plus a warning if opted ON while Steam's global EnableGameOverlay is 0.</summary>
    internal static (bool? Shown, string? Note) ResolveSteamOverlayState(
        string? recordEntry,
        string? localConfigText,
        string appId)
    {
        if (!SteamOverlayConfig.TryApps(localConfigText, out var apps) || !SteamOverlayConfig.CanManage(apps, appId))
            localConfigText = null;
        var picked = recordEntry?.TrimEnd('?');
        bool? shown = picked switch
        {
            "on=" or "on" or "on!" => true,
            "off=" or "off" or "off!" => false,
            _ => localConfigText is null ? null : SteamOverlayConfig.Read(apps, appId) ?? true,
        };
        var note = shown == true && localConfigText is not null && !SteamOverlayConfig.GlobalEnabled(localConfigText)
            ? GlobalOverlayOffWarning
            : null;
        return (shown, note);
    }

    private static string SteamPendingMessage() => ProcessHelper.IsProcessRunning("steam")
        ? OverlayPass.WaitsForSteamToClose : SteamFilesBusy;

    private (bool? Shown, string? Note, bool? Pending, string? AccountId) SteamOverlayState(string appId)
    {
        if (SteamInstallation.ResolveRoot() is not { } root || SteamPlaytime.TryGetLocalConfigPath(root) is not { } config ||
            ActiveSteamProfile(root, config) is not { } profile) return default;
        var entry = profile.SteamOverlay.GetValueOrDefault(appId);
        var state = ResolveSteamOverlayState(entry, SteamPlaytime.ReadSharedText(config), appId);
        return (state.Shown, state.Note, entry is "on=?" or "off=?", AccountIdFromConfigPath(config));
    }


    /// <summary>Fills Steam's rows; returns the game's appinfo record (empty when appinfo has none), or null when Steam has no manifest for it.</summary>
    private static async Task<SteamKeyValues?> FillSteamAsync(PropertiesView view, string appId, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        var root = SteamInstallation.ResolveRoot();
        if (root is null) return null;
        var manifestPath = SteamGameProperties.FindManifest(root, appId,
            SteamPlaytime.ReadSharedText(Path.Combine(root, "steamapps", "libraryfolders.vdf")), File.Exists);
        ct.ThrowIfCancellationRequested();
        if (manifestPath is null || SteamPlaytime.ReadSharedText(manifestPath) is not { } acf) return null;
        var manifest = SteamGameProperties.ReadManifest(acf);
        view.SizeBytes = manifest.SizeOnDisk is > 0 ? manifest.SizeOnDisk : view.SizeBytes;

        ct.ThrowIfCancellationRequested();
        var id = uint.Parse(appId, CultureInfo.InvariantCulture);
        var app = SteamAppInfoNames.ReadApps(root, new HashSet<uint> { id }).GetValueOrDefault(id) ?? SteamKeyValues.Empty;
        ct.ThrowIfCancellationRequested();
        var dlcIds = SteamGameProperties.DlcIds(app).ToHashSet();
        var dlcRecords = SteamAppInfoNames.ReadApps(root, dlcIds);
        ct.ThrowIfCancellationRequested();
        // Every listed DLC is asked about: one without files is held by a license only Steam knows.
        var live = ProcessHelper.IsProcessRunning("steam") && SteamClientReady.ReadActiveUser() != 0
            ? await SteamClientIpc.QueryPropertiesAsync(appId, dlcIds.Order().Take(1000), ct).ConfigureAwait(false)
            : null;

        ct.ThrowIfCancellationRequested();
        var languages = SteamGameProperties.Languages(app);
        var language = live?.Language is int code && code >= 0 && code < SteamGameProperties.LanguageCodes.Length
            ? SteamGameProperties.LanguageCodes[code]
            : manifest.Language is { Length: > 0 } named ? named : "english";
        if (languages.Count > 1)
        {
            var current = languages.FirstOrDefault(entry => entry.Name.Equals(language, StringComparison.OrdinalIgnoreCase));
            view.Language = current?.Name ?? language;
            view.LanguageChoices = languages
                .Select(entry => new PropertyChoice(entry.Name, SteamGameProperties.LanguageName(entry.Name),
                    SizeBytes: entry.DepotBytes))
                .OrderBy(choice => choice.Label, StringComparer.CurrentCulture)
                .ToList();
        }

        var beta = live?.Beta ?? manifest.Beta;
        var branches = SteamGameProperties.Branches(app, beta);
        view.Beta = beta;
        view.BetaCode = true;
        view.BetaChoices = branches
            .Select(branch => new PropertyChoice(branch.Name, branch.Name.Length == 0 ? "None" : branch.Name, branch.Description.Length > 0 ? branch.Description : null))
            .ToList();

        view.ContentLabel = "DLC";
        view.Content = SteamGameProperties.DlcContent(app, dlcRecords, manifest, live)
            .Select(dlc => new PropertyContent(dlc.Id.ToString(CultureInfo.InvariantCulture), dlc.Name, dlc.Enabled, dlc.SizeBytes,
                dlc.Toggle, dlc.Toggle ? null : dlc.Owned switch { true => "Owned", false => "Not owned", null => live is null ? "Open Steam to change" : null }))
            .ToList();

        if (live is { CanMove: true, Folder: int folder })
        {
            view.FolderChoices = live.Folders.Select((path, index) => new PropertyChoice(
                SteamMoveSelection.Choice(id, folder, index, live.Folders), DriveLabel(path, live.Folders, index), FreeSpace(path))).ToList();
            view.Folder = view.FolderChoices[folder].Value;
        }
        view.SetMove(live);
        return app;
    }

    private static async Task FillEpicAsync(PropertiesView view, string appName, CancellationToken ct)
    {
        var folder = EpicAccounts.MainConfigFolder();
        var installed = LegendaryProperties.InstalledTags(SteamPlaytime.ReadSharedText(Path.Combine(folder, "installed.json")), appName);
        if (installed is null) return;
        var components = await EpicComponentsAsync(folder, appName, ct).ConfigureAwait(false);
        if (components.Count > 1)
        {
            var sizes = await EpicTagSizesAsync(appName, ct).ConfigureAwait(false);
            view.ContentLabel = "Optional content";
            view.Content = components.Where(component => !component.Required)
                .Select(component => new PropertyContent(component.Id, component.Name,
                    LegendaryProperties.IsSelected(component, installed), LegendaryProperties.ComponentBytes(component, sizes), Toggle: true))
                .ToList();
        }
        view.CloudSync = EpicHasCloudSaves(SteamPlaytime.ReadSharedText(Path.Combine(folder, "metadata", appName + ".json")));
    }

    /// <summary>
    /// Legendary's selective-download list for the game: only for apps Legendary's
    /// own update data names (<c>version.json</c> › <c>game_overrides.sdl_config</c>),
    /// fetched once per run from the same API Legendary uses.
    /// </summary>
    private static readonly Lazy<HttpClient> EpicSdlHttp = new(() =>
    {
        var http = ExoHttp.Create(TimeSpan.FromSeconds(6), new SocketsHttpHandler
        {
            AllowAutoRedirect = false,
            AutomaticDecompression = System.Net.DecompressionMethods.All,
            PooledConnectionLifetime = TimeSpan.FromMinutes(15),
        });
        http.DefaultRequestHeaders.UserAgent.ParseAdd("ExoLauncher/1.0");
        return http;
    });

    private static async Task<IReadOnlyList<EpicComponent>> EpicComponentsAsync(string folder, string appName, CancellationToken ct)
    {
        if (EpicSdlCache.TryGetValue(appName, out var cached)) return cached;
        if (!EpicListsSdl(SteamPlaytime.ReadSharedText(Path.Combine(folder, "version.json")), appName)) return [];
        try
        {
            var json = await EpicSdlHttp.Value.GetStringAsync($"https://api.legendary.gl/v1/sdl/{appName}.json", ct).ConfigureAwait(false);
            var components = LegendaryProperties.ParseSdl(json);
            EpicSdlCache[appName] = components;
            return components;
        }
        catch (Exception ex) when (ex is not OperationCanceledException || !ct.IsCancellationRequested)
        {
            AppLog.Info($"Epic optional content list unavailable: {ex.GetType().Name}");
            return [];
        }
    }

    internal static bool EpicListsSdl(string? versionJson, string appName)
    {
        if (string.IsNullOrWhiteSpace(versionJson)) return false;
        try
        {
            using var doc = JsonDocument.Parse(versionJson);
            return doc.RootElement.TryGetProperty("data", out var data) &&
                   data.TryGetProperty("game_overrides", out var overrides) &&
                   overrides.TryGetProperty("sdl_config", out var sdl) && sdl.ValueKind == JsonValueKind.Object &&
                   sdl.TryGetProperty(appName, out _);
        }
        catch (JsonException) { return false; }
    }

    internal static bool EpicHasCloudSaves(string? metadataJson)
    {
        if (string.IsNullOrWhiteSpace(metadataJson)) return false;
        try
        {
            using var doc = JsonDocument.Parse(metadataJson);
            return doc.RootElement.TryGetProperty("metadata", out var metadata) &&
                   metadata.TryGetProperty("customAttributes", out var attributes) && attributes.ValueKind == JsonValueKind.Object &&
                   attributes.TryGetProperty("CloudSaveFolder", out var folder) && folder.ValueKind == JsonValueKind.Object;
        }
        catch (JsonException) { return false; }
    }

    private static async Task<IReadOnlyDictionary<string, long>> EpicTagSizesAsync(string appName, CancellationToken ct)
    {
        if (EpicTagSizeCache.TryGetValue(appName, out var cached)) return cached;
        if (EpicAdapter.ResolveLegendary() is not { } legendary) return new Dictionary<string, long>();
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(TimeSpan.FromSeconds(20));
        try
        {
            var (code, output, _) = await CliRunner.RunJsonAsync(legendary, ["info", appName, "--json"], null, timeout.Token).ConfigureAwait(false);
            var sizes = code == 0 ? LegendaryProperties.TagSizes(output) : new Dictionary<string, long>();
            if (sizes.Count > 0) EpicTagSizeCache[appName] = sizes;
            return sizes;
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            return new Dictionary<string, long>();
        }
    }

    private async Task<PropertyChange> ApplyPropertyAsync(GameEntry game, string key, string value, string? secret, CancellationToken ct)
    {
        if (key == "launchOptions")
        {
            if (await Task.Run(() => TakesLaunchOptions(game), ct).ConfigureAwait(true) is { Takes: false } refused)
                throw new UserFacingException(refused.Note ?? "This game takes no launch options from Exo.");
            // In a game that isn't clean, no switch that turns its anti-cheat off or loads other code.
            if (AntiCheatCheck.RefusedArgument(value) is not null && AntiCheatCheck.Cached(game).Kind != AntiCheatCheck.Kind.None)
                throw new UserFacingException(AntiCheatCheck.RefusedArgumentSentence);
            _services.Settings.SetLaunchArgs(game.Id, value);
            return default;
        }
        if (key == "storeProperties") return new(await OpenStorePropertiesAsync(game).ConfigureAwait(true));
        if (key == "steamOverlay")
        {
            if (game.Store != StoreKind.Steam || !SteamProtocol.IsValidAppId(game.LaunchTarget) || value is not ("on" or "off"))
                throw new UserFacingException("Steam does not take that change.");
            // Record the preference while holding the same gate as background passes. Steam can
            // rewrite its file as it exits, so a running Steam only receives the change later.
            return await ApplySteamOverlayAsync(ct, account =>
            {
                var record = new Dictionary<string, string>(account.Current.SteamOverlay, StringComparer.OrdinalIgnoreCase)
                {
                    [game.LaunchTarget!] = value + "=?",
                };
                account.Commit(account.Current with { SteamOverlay = record });
                AppLog.Info($"Steam overlay: {game.Title} ({game.LaunchTarget}) {value}, picked in Properties.");
            }).ConfigureAwait(true);
        }
        if (key == "antiCheatLaunch")
        {
            // Back to "with" is always taken where the row is; "without" only while Steam offers the entry.
            var offered = AntiCheatCheck.SteamAppId(game) is { } appId && AntiCheatCheck.SteamFreeEntry(appId) is not null;
            if (value is not ("with" or "without") || AntiCheatLaunchFor(game) is null || value == "without" && !offered)
                throw new UserFacingException("Steam offers this game no start without its anti-cheat.");
            if (_services.Launcher.GetGameRunState(game).IsRunning) throw new UserFacingException($"Close {game.Title} first.");
            return new(await SetAntiCheatLaunchAsync(game, value == "without").ConfigureAwait(true));
        }
        if (key == "throughSteam")
        {
            if (game.Store == StoreKind.Steam) throw new UserFacingException("Steam does not take that change.");
            return await ApplyThroughSteamAsync(game, value, ct).ConfigureAwait(true);
        }
        var touchesFiles = key is "content" or "beta" or "betaCode" or "language" or "folder";
        if (touchesFiles && _services.Launcher.GetGameRunState(game).IsRunning)
            throw new UserFacingException($"Close {game.Title} first.");
        return game.Store switch
        {
            StoreKind.Steam when SteamProtocol.IsValidAppId(game.LaunchTarget) =>
                await ApplySteamPropertyAsync(game, game.LaunchTarget!, key, value, secret, ct).ConfigureAwait(true),
            StoreKind.Epic when LegendaryProperties.IsAppName(game.LaunchTarget) =>
                new(await ApplyEpicPropertyAsync(game, game.LaunchTarget!, key, value, ct).ConfigureAwait(true)),
            _ => throw new UserFacingException("Exo cannot change that for this game."),
        };
    }

    internal static object MoveConflict(bool moving) => new
    {
        ok = false,
        pending = moving,
        message = moving ? "Another move is already starting." : "Wait for the other file operation to finish, then try again.",
    };

    internal static PropertyChange SteamMoveChange(SteamIpcStatus status) => status switch
    {
        SteamIpcStatus.Ok => new("Steam is moving the game."),
        SteamIpcStatus.AlreadyMoving => new("Steam is already moving this game.", Pending: true),
        SteamIpcStatus.LibraryChanged => throw new UserFacingException("Steam’s library folders changed. Refresh and choose a drive again."),
        SteamIpcStatus.Unavailable => new("Waiting for Steam to confirm the move.", Pending: true),
        SteamIpcStatus.HostMissing => throw new UserFacingException("Exo's Steam helper is missing. Reinstall Exo."),
        _ => throw new UserFacingException("Steam did not take that change. Try again."),
    };

    private async Task<PropertyChange> ApplySteamPropertyAsync(GameEntry game, string appId, string key, string value, string? secret, CancellationToken ct)
    {
        string[] change = key switch
        {
            "language" when SteamGameProperties.LanguageCode(value) is int code and >= 0 =>
                ["language", code.ToString(CultureInfo.InvariantCulture)],
            "beta" when value.Length == 0 || IsSteamBranch(value) => ["beta", value.Length == 0 ? "-" : value],
            "betaCode" when secret is { Length: > 0 and <= 256 } => ["betacode"],
            "content" when ParseContentChange(value) is (string dlc, bool on) && uint.TryParse(dlc, out _) => ["dlc", dlc, on ? "1" : "0"],
            "folder" when SteamMoveSelection.IsChoice(value) => ["move", value],
            _ => throw new UserFacingException("Steam does not take that change."),
        };
        if (!await EnsureSteamSignedInAsync(ct).ConfigureAwait(true))
            throw new UserFacingException("Steam did not start. Open Steam, then try again.");
        var status = await SteamClientIpc.SetPropertyAsync(appId, change, key == "betaCode" ? secret : null, ct).ConfigureAwait(true);
        if (key == "folder") return SteamMoveChange(status);
        if (status != SteamIpcStatus.Ok)
        {
            AppLog.Info($"Steam properties: {change[0]} for {appId} returned {status}.");
            throw new UserFacingException(key switch
            {
                "betaCode" => "Steam did not accept that code.",
                _ when status == SteamIpcStatus.HostMissing => "Exo's Steam helper is missing. Reinstall Exo.",
                _ => "Steam did not take that change. Try again.",
            });
        }
        AppLog.Info($"Steam properties: {change[0]} set for {appId}.");
        switch (key)
        {
            case "content":
            case "beta":
            case "language":
                // Steam queues the files the change adds or removes; Exo runs that
                // job so its progress shows in Exo's downloads.
                StartStoreDownload(game, update: true);
                return new(key != "content" ? "Steam is updating the game."
                    : change[2] == "1" ? "Steam is downloading it." : "Steam is removing its files.");
            case "betaCode":
                // Steam checks the code with its servers and adds the branch it opens.
                await Task.Delay(TimeSpan.FromSeconds(3), ct).ConfigureAwait(true);
                return new("Code sent. Its beta shows in the list once Steam accepts it.");
            default:
                return default;
        }
    }

    private async Task<string?> ApplyEpicPropertyAsync(GameEntry game, string appName, string key, string value, CancellationToken ct)
    {
        var folder = EpicAccounts.MainConfigFolder();
        switch (key)
        {
            case "content":
            {
                if (ParseContentChange(value) is not (string id, bool on)) throw new UserFacingException("Unknown content.");
                var components = await EpicComponentsAsync(folder, appName, ct).ConfigureAwait(true);
                var installed = LegendaryProperties.InstalledTags(SteamPlaytime.ReadSharedText(Path.Combine(folder, "installed.json")), appName) ?? [];
                if (components.All(component => component.Id != id || component.Required)) throw new UserFacingException("Unknown content.");
                var chosen = components.Where(component => !component.Required && LegendaryProperties.IsSelected(component, installed))
                    .Select(component => component.Id).ToHashSet(StringComparer.Ordinal);
                if (on) chosen.Add(id); else chosen.Remove(id);
                if (ProcessHelper.IsProcessRunning("legendary"))
                    throw new UserFacingException("Epic is busy with another download. Try again when it finishes.");
                var config = Path.Combine(folder, "config.ini");
                var text = SteamPlaytime.ReadSharedText(config);
                var updated = LegendaryProperties.SetIniValue(text, appName, "install_tags",
                    string.Join(',', LegendaryProperties.TagsFor(components, chosen)));
                // Written beside it and moved over, so a crash or a full disk never leaves Epic's config cut off.
                var staged = config + ".exo-" + Guid.NewGuid().ToString("N");
                try
                {
                    await File.WriteAllTextAsync(staged, updated, ct).ConfigureAwait(true);
                    File.Move(staged, config, overwrite: true);
                }
                catch
                {
                    try { DeletionGate.DeleteFile(staged); } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
                    throw;
                }
                AppLog.Info($"Epic properties: install tags changed for {appName}.");
                // Legendary's repair downloads what the tags add and deletes what they drop.
                StartStoreDownload(game, update: false);
                return on ? "Epic is downloading it." : "Epic is removing its files.";
            }
            case "cloudSync":
            {
                if (EpicAdapter.ResolveLegendary() is not { } legendary) throw new UserFacingException("Epic is not ready yet.");
                using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
                timeout.CancelAfter(TimeSpan.FromMinutes(2));
                var (code, _, _) = await CliRunner.RunAsync(legendary, ["sync-saves", appName, "-y"], null, null, timeout.Token).ConfigureAwait(true);
                if (code != 0) throw new UserFacingException("Epic could not sync the saves. Try again.");
                return "Saves are in sync.";
            }
            default:
                throw new UserFacingException("Epic does not take that change.");
        }
    }

    private void StartStoreDownload(GameEntry game, bool update)
    {
        BackgroundGuard.QueueAsync(async () =>
        {
            try
            {
                var result = update
                    ? await _services.Launcher.UpdateAsync(game).ConfigureAwait(false)
                    : await _services.Launcher.RepairAsync(game).ConfigureAwait(false);
                if (!result.Ok) AppLog.Info($"Properties download for {game.Id}: {result.Message}");
                _services.Library.Invalidate();
            }
            catch (Exception ex)
            {
                AppLog.Warn($"Properties download for {game.Id} failed: {ex.GetType().Name}: {ex.Message}");
            }
        });
    }

    /// <summary>
    /// Steam's own page for what Exo leaves to Steam (the controller layout, where
    /// Steam Input maps the controller): Steam shows its window on the game's library page.
    /// </summary>
    private async Task<string?> OpenStorePropertiesAsync(GameEntry game)
    {
        if (game.Store != StoreKind.Steam || !SteamProtocol.IsValidAppId(game.LaunchTarget) ||
            SteamInstallation.ResolveRoot() is not { } root)
            throw new UserFacingException("This store has no properties page of its own.");
        var opened = await OpenStoreClientAsync("steam").ConfigureAwait(true);
        if (!opened.Ok) throw new UserFacingException(opened.Message);
        using (Process.Start(new ProcessStartInfo
        {
            FileName = Path.Combine(root, "steam.exe"),
            Arguments = $"steam://nav/games/details/{game.LaunchTarget}",
            UseShellExecute = false,
        })) { }
        return "Opened in Steam. Its Properties are under the gear on the game's page.";
    }

    /// <summary>Starts Steam hidden when it is closed and waits for it to sign in.</summary>
    private async Task<bool> EnsureSteamSignedInAsync(CancellationToken ct)
    {
        if (!ProcessHelper.IsProcessRunning("steam"))
        {
            if (SteamInstallation.ResolveRoot() is not { } root) return false;
            await StartSteamHiddenAsync(Path.Combine(root, "steam.exe"), ct).ConfigureAwait(false);
        }
        var deadline = DateTimeOffset.UtcNow + TimeSpan.FromSeconds(90);
        while (SteamClientReady.ReadActiveUser() == 0)
        {
            if (DateTimeOffset.UtcNow > deadline) return false;
            await Task.Delay(1000, ct).ConfigureAwait(false);
        }
        return true;
    }

    internal static (string Id, bool On)? ParseContentChange(string value)
    {
        var at = value.LastIndexOf(':');
        if (at <= 0 || value[(at + 1)..] is not ("on" or "off")) return null;
        var id = value[..at];
        return id.Length <= 128 && id.All(c => char.IsAsciiLetterOrDigit(c) || c is '_' or '-' or '.') ? (id, value[(at + 1)..] == "on") : null;
    }

    private static bool IsSteamBranch(string value) =>
        value.Length is > 0 and <= 64 && value.All(c => char.IsAsciiLetterOrDigit(c) || c is '_' or '-' or '.');

    /// <summary>A library folder as its drive ("D:"), numbered when one drive holds two.</summary>
    private static string DriveLabel(string path, IReadOnlyList<string> all, int index)
    {
        static string Drive(string value) => (Path.GetPathRoot(value) ?? value).TrimEnd('\\', '/').ToUpperInvariant();
        var drive = Drive(path);
        var same = all.Select((other, at) => (other, at)).Where(entry => Drive(entry.other) == drive).Select(entry => entry.at).ToList();
        return same.Count > 1 ? $"{drive} ({same.IndexOf(index) + 1})" : drive;
    }

    private static string? FreeSpace(string path)
    {
        try
        {
            var free = new DriveInfo(Path.GetPathRoot(path) ?? path).AvailableFreeSpace;
            return $"{free / (1024.0 * 1024 * 1024):0} GB free";
        }
        catch (Exception ex) when (ex is IOException or ArgumentException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    internal sealed record PropertyChoice(string Value, string Label, string? Detail = null, long? SizeBytes = null);

    /// <summary>One optional item: <see cref="Toggle"/> when the store lets it be switched, else <see cref="State"/> says where it stands.</summary>
    internal sealed record PropertyContent(string Id, string Name, bool Enabled, long? SizeBytes, bool Toggle, string? State = null);

    /// <summary>The page's view of a game's Properties: a null field is a row this game does not have.</summary>
    internal sealed class PropertiesView
    {
        public string Store { get; init; } = "";
        public string? LaunchOptions { get; init; }
        /// <summary>Why the game takes no launch options from Exo, one sentence in the field's place; null when it takes them or its store has none.</summary>
        public string? LaunchOptionsNote { get; init; }
        public long? SizeBytes { get; set; }
        public string? VerifyLabel { get; init; }
        public bool CanBrowse { get; init; }
        public bool Running { get; init; }
        public bool CloudSync { get; set; }
        public string? Language { get; set; }
        public List<PropertyChoice> LanguageChoices { get; set; } = [];
        public string? Beta { get; set; }
        public List<PropertyChoice> BetaChoices { get; set; } = [];
        public bool BetaCode { get; set; }
        public string ContentLabel { get; set; } = "DLC";
        public List<PropertyContent>? Content { get; set; }
        public string? Folder { get; set; }
        public List<PropertyChoice> FolderChoices { get; set; } = [];
        public (long Done, long Total)? Moving { get; private set; }
        public bool MoveChecked { get; private set; }

        internal void SetMove(SteamLiveConfig? live)
        {
            MoveChecked = live is { MoveChecked: true };
            Moving = live is { MoveTotal: > 0, MoveDone: >= 0 } ? (live.MoveDone.Value, live.MoveTotal.Value) : null;
        }
        /// <summary>Steam, for a Steam game whose controller Steam Input maps: its layout is on Steam's own page.</summary>
        public string? StoreProperties { get; set; }
        /// <summary>A game that isn't Steam's, started through Steam for Steam Input; null where that isn't offered.</summary>
        public bool? ThroughSteam { get; set; }
        /// <summary>A Steam game's overlay switch; null for other stores.</summary>
        public bool? SteamOverlay { get; set; }
        /// <summary>Warning when the game overlay is opted on while Steam's global EnableGameOverlay is 0.</summary>
        public string? SteamOverlayNote { get; set; }
        internal string? SteamAccountId { get; set; }
        public bool? SteamPending { get; set; }
        public string? SteamPendingNote { get; set; }
        /// <summary>A Steam game Steam offers without its anti-cheat: "with" or "without", and that entry's own words; null otherwise.</summary>
        public (string Value, string Detail)? AntiCheatLaunch { get; set; }

        internal object Reply(string key, PropertyChange change)
        {
            if (key is "steamOverlay" or "throughSteam")
            {
                if (change.SteamAccountId is { } saved && SteamAccountId != saved)
                {
                    ThroughSteam = SteamOverlay = SteamPending = null;
                    StoreProperties = SteamOverlayNote = SteamPendingNote = null;
                    return change.Reply(ToDto());
                }
                change = change.ForSteamChoice(SteamPending, SteamPendingNote);
            }
            return change.Reply(ToDto());
        }

        public object ToDto() => new
        {
            ok = true,
            store = Store,
            launchOptions = LaunchOptions,
            sizeBytes = SizeBytes,
            verifyLabel = VerifyLabel,
            canBrowse = CanBrowse,
            running = Running,
            cloudSync = CloudSync,
            language = Language,
            languageChoices = LanguageChoices.Select(Choice),
            beta = Beta,
            betaChoices = BetaChoices.Select(Choice),
            betaCode = BetaCode,
            contentLabel = ContentLabel,
            content = Content?.Select(item => new { id = item.Id, name = item.Name, enabled = item.Enabled, sizeBytes = item.SizeBytes, toggle = item.Toggle, state = item.State }),
            folder = Folder,
            folderChoices = FolderChoices.Select(Choice),
            moveChecked = MoveChecked,
            moving = Moving is { } moving ? new { done = moving.Done, total = moving.Total } : null,
            storeProperties = StoreProperties,
            throughSteam = ThroughSteam,
            steamOverlay = SteamOverlay,
            steamOverlayNote = SteamOverlayNote,
            steamPendingNote = SteamPendingNote,
            steamPendingValue = SteamPending == true ? SteamOverlay ?? ThroughSteam ?? false : (bool?)null,
            antiCheatLaunch = AntiCheatLaunch is { } launch ? new { value = launch.Value, detail = launch.Detail } : null,
        };

        private static object Choice(PropertyChoice choice) =>
            new { value = choice.Value, label = choice.Label, detail = choice.Detail, sizeBytes = choice.SizeBytes };
    }
}
