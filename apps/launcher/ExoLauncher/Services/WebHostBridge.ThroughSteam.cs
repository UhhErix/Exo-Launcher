using System.Globalization;
using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// Steam Input for games that aren't Steam's (Properties > Steam Input). A game that reads Xbox controllers only gets a
/// PlayStation controller through Steam Input when Steam starts it, so Exo adds a Steam shortcut that starts the game's
/// own program (<see cref="SteamShortcuts"/>) with Steam Input on for it, written with the overlay switch while Steam is
/// closed, and Play starts it through Steam (steam://rungameid). Offered for games Exo starts from their own program
/// (local games, GOG games, Epic games Legendary installed), once a PlayStation controller has been on this PC, unless
/// the game's Steam store page says it reads one itself; never for a game with anti-cheat, since Steam's overlay goes
/// into what Steam starts. Turning it off takes out only what Exo added; a shortcut the player changed or deleted in
/// Steam is theirs, and Exo's choice for that game goes off.
/// </summary>
public sealed partial class WebHostBridge
{
    /// <summary>What the game's Steam shortcut starts; null where Exo can't start the game from its own program.</summary>
    private SteamShortcuts.Wanted? ShortcutFor(GameEntry game)
    {
        if (!game.Installed || !SteamShortcutsAllowed(game)) return null;
        var settings = _services.Settings;
        var options = settings.LaunchArgs(game.Id).Trim();
        settings.Current.LaunchOverrides.TryGetValue(game.Id, out var launch);
        var exe = game.LaunchTarget ?? game.Path;
        switch (game.Store)
        {
            case StoreKind.Local or StoreKind.Gog when IsProgram(exe):
                var folder = launch?.WorkingDirectory is { Length: > 0 } wd && Directory.Exists(wd) ? wd : Path.GetDirectoryName(exe)!;
                return new(game.Id, game.Title, exe!, folder, options, exe);
            case StoreKind.Epic when LegendaryProperties.IsAppName(game.LaunchTarget) && EpicAdapter.ResolveLegendary() is { } legendary
                && EpicAdapter.ReadLegendaryInstalledJson().Any(row => string.Equals(row.AppName, game.LaunchTarget, StringComparison.OrdinalIgnoreCase)):
                // Legendary starts the game signed in (Exo's own Epic sign-in, in Legendary's folder), as Play does for a game it installed.
                var args = LegendaryCli.LaunchArgs(game.LaunchTarget!, options).Select(a => a.Contains(' ') ? $"\"{a}\"" : a);
                return new(game.Id, game.Title, legendary, Path.GetDirectoryName(legendary)!, string.Join(' ', args));
            default:
                return null;
        }
    }

    private static bool IsProgram(string? path) =>
        !string.IsNullOrWhiteSpace(path) && path.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) && File.Exists(path) && !path.Contains('"');

    /// <summary>
    /// Not Steam's, not Riot's, no anti-cheat by store or title: the cheap half of <see cref="AntiCheatCheck"/>. The install
    /// itself is checked when the player turns it on and again at each Play through Steam.
    /// </summary>
    private static bool SteamShortcutsAllowed(GameEntry game) =>
        game.Store is not (StoreKind.Steam or StoreKind.Riot) && AntiCheatCheck.Quick(game) is null;

    /// <summary>Exo's record: game id to the shortcut it wrote, and the games whose Steam Input the player took over in Steam.</summary>
    private static (Dictionary<string, SteamShortcuts.Kept> Record, HashSet<string> PlayersInput) ShortcutRecord(SteamAccountSettings profile)
    {
        var record = new Dictionary<string, SteamShortcuts.Kept>(StringComparer.OrdinalIgnoreCase);
        var players = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var (gameId, value) in profile.SteamShortcuts)
        {
            if (value.TrimEnd('!').Split(':') is not [var id, var stamp]
                || !uint.TryParse(id, CultureInfo.InvariantCulture, out var appId) || !uint.TryParse(stamp, CultureInfo.InvariantCulture, out var s)) continue;
            record[gameId] = new SteamShortcuts.Kept(appId, s);
            if (value.EndsWith('!')) players.Add(gameId);
        }
        return (record, players);
    }

    /// <summary>The shortcuts to have now: the games sent through Steam that are installed and still start from their own program.</summary>
    private ShortcutSelection ShortcutsWanted(SteamAccountSettings profile) =>
        SelectShortcuts(profile, _services.Library.Find, ShortcutFor);

    internal sealed record ShortcutSelection(List<SteamShortcuts.Wanted> Games, HashSet<string> Deferred);

    internal static ShortcutSelection SelectShortcuts(SteamAccountSettings profile, Func<string, GameEntry?> find,
        Func<GameEntry, SteamShortcuts.Wanted?> resolve)
    {
        var deferred = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var wanted = new List<SteamShortcuts.Wanted>();
        foreach (var id in profile.ThroughSteam)
        {
            var game = find(id);
            if (game is not null && !SteamShortcutsAllowed(game)) continue;
            if (game is { Installed: true } && resolve(game) is { } target) wanted.Add(target);
            else if (!profile.RemovedShortcuts.Contains(id, StringComparer.OrdinalIgnoreCase)) deferred.Add(id);
        }
        return new(wanted, deferred);
    }

    /// <summary>Steam Input on for each of Exo's shortcuts whose Steam Input the player hasn't taken over in Steam.</summary>
    private static Dictionary<string, string> ShortcutInputChoices(IReadOnlyDictionary<string, SteamShortcuts.Kept> record, IReadOnlySet<string> playersInput)
    {
        var choices = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var (gameId, kept) in record)
            if (!playersInput.Contains(gameId)) choices[kept.AppId.ToString(CultureInfo.InvariantCulture)] = "steam";
        return choices;
    }

    /// <summary>
    /// Keeps what Steam has now: the shortcuts' record, Exo's choice off for the games whose shortcut the player took over,
    /// and the shortcuts whose Steam Input the player changed in Steam (Steam Input's plan dropped them).
    /// </summary>
    internal static Dictionary<string, string> ShortcutValues(Dictionary<string, SteamShortcuts.Kept> record,
        IReadOnlySet<string> playersInput, IReadOnlyDictionary<string, string> inputChoices)
    {
        var appIds = record.ToDictionary(r => r.Value.AppId.ToString(CultureInfo.InvariantCulture), r => r.Key, StringComparer.Ordinal);
        var players = new HashSet<string>(playersInput, StringComparer.OrdinalIgnoreCase);
        foreach (var (appId, gameId) in appIds)
            if (!players.Contains(gameId) && !inputChoices.ContainsKey(appId)) players.Add(gameId);
        return record.ToDictionary(
            r => r.Key,
            r => $"{r.Value.AppId.ToString(CultureInfo.InvariantCulture)}:{r.Value.Stamp.ToString(CultureInfo.InvariantCulture)}{(players.Contains(r.Key) ? "!" : "")}",
            StringComparer.OrdinalIgnoreCase);
    }

    /// <summary>shortcuts.vdf beside the account's localconfig.vdf.</summary>
    private static string ShortcutsPath(string config) => Path.Combine(Path.GetDirectoryName(config)!, "shortcuts.vdf");

    internal sealed record ShortcutPlan(byte[]? Original, byte[]? File,
        Dictionary<string, SteamShortcuts.Kept> Record, List<string> Dropped);

    /// <summary>Only a genuinely missing file is a blank slate. A failed read must leave its ownership record intact.</summary>
    internal static bool TryPlanShortcuts(string config, IReadOnlyList<SteamShortcuts.Wanted> wanted,
        IReadOnlyDictionary<string, SteamShortcuts.Kept> record, out ShortcutPlan? plan,
        Func<string, uint, bool>? accept = null)
    {
        plan = null;
        if (wanted.Count == 0 && record.Count == 0) return true;
        var path = ShortcutsPath(config);
        try
        {
            if (!SteamShortcutJournal.TryRead(path, out var original)) return false;
            var (file, kept, dropped) = SteamShortcuts.Plan(original, wanted, record, accept);
            plan = new(original, file, kept, dropped);
            return true;
        }
        catch (Exception ex) when (ex is InvalidDataException or UserFacingException or IOException or UnauthorizedAccessException)
        {
            AppLog.Warn("Steam shortcuts: shortcuts.vdf not changed: " + ex.Message);
            return false;
        }
    }

    internal static bool TryWriteShortcuts(string config, ShortcutPlan plan, Func<bool> canWrite)
    {
        var path = ShortcutsPath(config);
        bool StillCurrent() => canWrite() && SteamShortcutJournal.Matches(path, plan.Original) &&
            canWrite() && SteamShortcutJournal.Matches(path, plan.Original);
        if (plan.File is null) return StillCurrent();
        return SteamOverlayConfig.TryReplace(path, plan.File, plan.Original is not null, StillCurrent);
    }

    internal static bool ConfirmedShortcut(SteamAccountSettings profile, string config, SteamShortcuts.Wanted target,
        out SteamShortcuts.Kept kept)
    {
        kept = default;
        if (profile.PendingShortcuts is not null || !profile.ThroughSteam.Contains(target.GameId, StringComparer.OrdinalIgnoreCase) ||
            !ShortcutRecord(profile).Record.TryGetValue(target.GameId, out var saved) ||
            !SteamShortcutJournal.TryRead(ShortcutsPath(config), out var file) || file is null) return false;
        try
        {
            if (!SteamShortcuts.MatchesTarget(file, saved, target)) return false;
            kept = saved;
            return true;
        }
        catch (InvalidDataException) { return false; }
    }

    internal static async Task<bool> PrepareShortcutAsync(SteamAccountSettings profile, string config,
        SteamShortcuts.Wanted target, Func<bool> running, Func<Task> reconcile, Func<SteamAccountSettings?> current)
    {
        if (ConfirmedShortcut(profile, config, target, out _)) return true;
        if (running() || !profile.ThroughSteam.Contains(target.GameId, StringComparer.OrdinalIgnoreCase)) return false;
        await reconcile().ConfigureAwait(false);
        return current() is { } updated && ConfirmedShortcut(updated, config, target, out _);
    }

    private async Task RecordShortcutRemovalAsync(string config, string id)
    {
        try
        {
            await _steamWrites.RunAsync(_bridgeLifetime.Token, _ =>
            {
                if (HostMode.IsDisposable || SteamInstallation.ResolveRoot() is not { } root ||
                    !config.Equals(SteamPlaytime.TryGetLocalConfigPath(root), StringComparison.OrdinalIgnoreCase))
                    return Task.FromResult(default(PropertyChange));
                var scope = SteamAccountScope.FromConfig(root, config);
                var account = SteamAccountWriter.Open(_services.Settings, scope, _services.Settings.Current);
                if (account.Current.ThroughSteam.Contains(id, StringComparer.OrdinalIgnoreCase))
                {
                    account.Commit(account.Current with { RemovedShortcuts = [.. account.Current.RemovedShortcuts, id] });
                    SetOverlayPending(true);
                }
                return Task.FromResult(default(PropertyChange));
            }).ConfigureAwait(false);
        }
        catch (Exception ex) when (ex is IOException or InvalidDataException or UnauthorizedAccessException or OperationCanceledException)
        {
            AppLog.Warn("Steam: shortcut retained after removal: " + ex.GetType().Name);
        }
    }

    internal static async Task<SteamShortcuts.Kept?> DispatchShortcutAsync(SteamWrites writes, string config,
        Func<SteamAccountSettings?> profile, Func<SteamShortcuts.Wanted?> target, Func<uint> activeUser,
        Func<string, bool> start, CancellationToken ct)
    {
        SteamShortcuts.Kept? dispatched = null;
        await writes.RunAsync(ct, token =>
        {
            token.ThrowIfCancellationRequested();
            if (profile() is { } current && target() is { } launch &&
                ConfirmedShortcut(current, config, launch, out var kept) && SignedInTo(config, activeUser()))
            {
                token.ThrowIfCancellationRequested();
                var uri = $"steam://rungameid/{SteamShortcuts.GameId(kept.AppId).ToString(CultureInfo.InvariantCulture)}";
                if (start(uri)) dispatched = kept;
            }
            return Task.FromResult(default(PropertyChange));
        }).ConfigureAwait(false);
        return dispatched;
    }

    internal static bool SignedInTo(string config, uint active) =>
        active != 0 && AccountIdFromConfigPath(config) == active.ToString(CultureInfo.InvariantCulture);

    private SteamAccountSettings? ActiveSteamProfile(string root, string config)
    {
        try { return SteamAccountScope.FromConfig(root, config).Read(_services.Settings.Current); }
        catch (InvalidDataException) { return null; }
    }

    /// <summary>A PlayStation controller is on this PC, or has been while Exo ran (one Exo calibrated or set up counts).</summary>
    private bool PlayStationPadKnown()
    {
        if (_services.Settings.Shared.PlayStationPadSeen) return true;
        var saved = Path.Combine(PathHelper.AppDataDir, "controllers");
        // Each DualSense's or Edge's own file there (games.json is every controller's per-game profiles).
        var here = Directory.Exists(saved) && Directory.EnumerateFiles(saved, "*.json").Any(f => !Path.GetFileName(f).Equals("games.json", StringComparison.OrdinalIgnoreCase));
        if (here) _services.Settings.UpdateProfile(s => s.PlayStationPadSeen = true);
        return here;
    }

    /// <summary>
    /// The game's Steam Input switch for Properties; null where it isn't offered. A game already sent through Steam keeps
    /// its switch, so it can be turned off whatever changed.
    /// </summary>
    private (bool? Shown, bool? Pending, string? AccountId) ThroughSteamFor(GameEntry game)
    {
        if (SteamInstallation.ResolveRoot() is not { } root || SteamPlaytime.TryGetLocalConfigPath(root) is not { } config ||
            ActiveSteamProfile(root, config) is not { } profile) return default;
        var accountId = AccountIdFromConfigPath(config);
        var waiting = ShortcutPending(profile, game.Id);
        if (profile.ThroughSteam.Contains(game.Id, StringComparer.OrdinalIgnoreCase)) return (true, waiting, accountId);
        if (ShortcutFor(game) is null || AntiCheatCheck.Cached(game).Kind != AntiCheatCheck.Kind.None) return (null, waiting, accountId);
        // Its Steam store page lists PlayStation controller support: the game reads the controller itself.
        if (CoverArtService.ExtractSteamAppIdFromUrl(game.CoverUrl) is { } steamId && InstalledAppInfo(root, [steamId]).Values.Any(SteamInputConfig.ReadsPlayStation))
            return (null, waiting, accountId);
        return (PlayStationPadKnown() ? false : null, waiting, accountId);
    }

    internal static bool ShortcutPending(SteamAccountSettings profile, string id)
    {
        if (profile.RemovedShortcuts.Contains(id, StringComparer.OrdinalIgnoreCase)) return false;
        var wanted = profile.ThroughSteam.Contains(id, StringComparer.OrdinalIgnoreCase);
        return wanted != profile.SteamShortcuts.ContainsKey(id) ||
            profile.PendingShortcuts is { } change && (change.Dropped.Contains(id, StringComparer.OrdinalIgnoreCase) ||
            change.Record.GetValueOrDefault(id) != profile.SteamShortcuts.GetValueOrDefault(id));
    }

    /// <summary>Properties > Steam Input on or off: the shortcut goes in or out with Steam's next close (now, when Steam is closed).</summary>
    private async Task<PropertyChange> ApplyThroughSteamAsync(GameEntry game, string value, CancellationToken ct)
    {
        if (value is not ("on" or "off")) throw new UserFacingException("On or off?");
        var on = value == "on";
        if (on)
        {
            if (ShortcutFor(game) is null) throw new UserFacingException("Exo can't start this game through Steam.");
            var answer = await Task.Run(() => AntiCheatCheck.Cached(game), ct).ConfigureAwait(true);
            if (!AntiCheatCheck.Allows(game, answer, AntiCheatCheck.Change.StartThroughSteam))
                throw new UserFacingException(answer.Kind == AntiCheatCheck.Kind.Unknown
                    ? "Exo could not check this game's folder for anti-cheat, so it doesn't start it through Steam."
                    : $"{game.Title} uses {answer.Name}: Exo never starts it through Steam.");
        }
        return await ApplySteamOverlayAsync(ct, account =>
        {
            var choices = account.Current.ThroughSteam.Where(id => !id.Equals(game.Id, StringComparison.OrdinalIgnoreCase)).ToList();
            if (on) choices.Add(game.Id);
            var removed = account.Current.RemovedShortcuts.Where(id => !id.Equals(game.Id, StringComparison.OrdinalIgnoreCase)).ToList();
            account.Commit(account.Current with { ThroughSteam = choices, RemovedShortcuts = removed });
        }, shortcutChange: true).ConfigureAwait(true);
    }

    /// <summary>
    /// Play for a game sent through Steam whose shortcut Steam has: Steam starts it (signed in first, started hidden when
    /// it's closed). Null for every other game, and for this one until Steam has its shortcut: Play starts it as always.
    /// </summary>
    private async Task<object?> PlayThroughSteamAsync(GameEntry game)
    {
        if (!SteamShortcutsAllowed(game) || SteamInstallation.ResolveRoot() is not { } root ||
            SteamPlaytime.TryGetLocalConfigPath(root) is not { } config ||
            ActiveSteamProfile(root, config) is not { } profile ||
            !profile.ThroughSteam.Contains(game.Id, StringComparer.OrdinalIgnoreCase)) return null;
        // Anti-cheat added since it was turned on: Play starts the game the usual way.
        var answer = await Task.Run(() => AntiCheatCheck.Cached(game)).ConfigureAwait(true);
        if (!AntiCheatCheck.Allows(game, answer, AntiCheatCheck.Change.StartThroughSteam))
        {
            AppLog.Info($"Through Steam skipped: gameId={game.Id}; anti-cheat {answer.Name ?? "unknown"} ({answer.Evidence}).");
            return null;
        }
        if (ShortcutFor(game) is not { } target || !await PrepareShortcutAsync(profile, config, target,
                () => ProcessHelper.IsProcessRunning("steam"),
                () => _steamWrites.RunAsync(_bridgeLifetime.Token, token => OverlayPassAsync(token, config, shortcutChange: true)),
                () => config.Equals(SteamPlaytime.TryGetLocalConfigPath(root), StringComparison.OrdinalIgnoreCase)
                    ? ActiveSteamProfile(root, config) : null).ConfigureAwait(true)) return null;
        PostEvent("launch.status", new { gameId = game.Id, ok = true, message = "Starting through Steam…", phase = "preparing" });
        if (!await EnsureSteamSignedInAsync(_bridgeLifetime.Token).ConfigureAwait(true))
        {
            var failed = new LaunchResult { Ok = false, Message = "Steam did not start. Open Steam, then try again." };
            PostEvent("launch.status", new { gameId = game.Id, ok = false, message = failed.Message, phase = "failed" });
            return MapDepAwareResult(failed);
        }
        var dispatched = await DispatchShortcutAsync(_steamWrites, config,
            () => config.Equals(SteamPlaytime.TryGetLocalConfigPath(root), StringComparison.OrdinalIgnoreCase)
                ? ActiveSteamProfile(root, config) : null,
            () => ShortcutFor(game), SteamClientReady.ReadActiveUser, uri =>
            {
                using var process = ProcessHelper.StartHiddenCli(Path.Combine(root, "steam.exe"), uri);
                return process is not null;
            }, _bridgeLifetime.Token).ConfigureAwait(true);
        if (dispatched is not { } started) return null;
        AppLog.Info($"Launch: gameId={game.Id}; through Steam Input (shortcut {started.AppId.ToString(CultureInfo.InvariantCulture)}).");
        var result = new LaunchResult { Ok = true, Message = "Steam is starting it.", HandoffOnly = true, BackendStarted = "steam" };
        PostEvent("launch.status", new { gameId = game.Id, ok = true, message = result.Message, backendStarted = "steam", handoffOnly = true, phase = "handoff" });
        return MapDepAwareResult(result);
    }
}
