using System.Text.Json;
using System.Collections.Frozen;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

public sealed class SettingsService
{
    private readonly Lock _stateGate = new();
    private readonly Lock _persistenceGate = new();
    private static readonly string[] RetiredDiscordUiKeys =
    [
        "discord", "discordTextSize", "discordCamera", "discordPerformance",
        "goLiveQuality", "goLivePreview", "voiceChat", "discordPinnedDms"
    ];
    private AppSettings _current = new();
    private bool _loadFailed;
    // No settings.json at the last Load: a new install (SyncAppVersion marks its What's New seen).
    // Guarded by _persistenceGate. An unchanged snapshot is not rewritten.
    private string? _lastWrittenJson;
    // Guarded by _persistenceGate. Set by a restore or import: the restored settings.json stays, and nothing this run holds is written over it.
    private bool _restoredFileKept;
    private long _revision;
    private long _libraryPreferencesRevision = -1;
    private LibraryPreferences? _libraryPreferences;

    internal sealed record LibraryPreferences(
        FrozenDictionary<string, DateTimeOffset> LastPlayed,
        FrozenDictionary<string, string> CustomCovers,
        FrozenDictionary<string, string> PreferredGameSources);

    /// <summary>One immutable, parsed view for a whole library projection.</summary>
    internal LibraryPreferences GetLibraryPreferences()
    {
        lock (_stateGate)
        {
            if (_libraryPreferences is not null && _libraryPreferencesRevision == _revision)
                return _libraryPreferences;
            var played = new Dictionary<string, DateTimeOffset>(StringComparer.OrdinalIgnoreCase);
            foreach (var pair in _current.LastPlayed)
                if (DateTimeOffset.TryParse(pair.Value, out var value)) played[pair.Key] = value;
            var covers = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            foreach (var pair in _current.CustomCoverImages)
                if (GameCoverImageStore.FileName(pair.Value) is { } name) covers[pair.Key] = name;
            _libraryPreferences = new(
                played.ToFrozenDictionary(StringComparer.OrdinalIgnoreCase),
                covers.ToFrozenDictionary(StringComparer.OrdinalIgnoreCase),
                _current.PreferredGameSources.ToFrozenDictionary(StringComparer.Ordinal));
            _libraryPreferencesRevision = _revision;
            return _libraryPreferences;
        }
    }

    public SettingsService()
    {
    }

    /// <summary>
    /// Returns a detached snapshot. Callers can safely enumerate its collections
    /// while settings are being changed on another thread, and cannot mutate the
    /// service by holding on to a list or dictionary reference.
    /// </summary>
    public AppSettings Current
    {
        get
        {
            lock (_stateGate) return Clone(_current);
        }
    }

    /// <summary>
    /// The same snapshot for as long as nothing changed, for code that reads settings many times a
    /// second (a call's sound reads them every 20 ms). Never mutate it.
    /// </summary>
    public AppSettings Shared
    {
        get
        {
            lock (_stateGate)
            {
                if (_shared is null || _sharedRevision != _revision) { _shared = Clone(_current); _sharedRevision = _revision; }
                return _shared;
            }
        }
    }

    private AppSettings? _shared;
    private long _sharedRevision = -1;

    public void Load()
    {
        // Load participates in the same disk gate as saves. Startup is the only
        // normal caller, but serializing it also prevents a diagnostic reload
        // from racing an in-flight atomic replacement.
        lock (_persistenceGate)
        {
            AppSettings loaded = new();
            var failed = false;
            var corrupt = false;
            var hasExplicitOnboardingState = false;
            var migrated = false;
            try
            {
                if (File.Exists(PathHelper.SettingsPath))
                {
                    var json = ReadSettingsText();
                    using var settingsDocument = JsonDocument.Parse(json);
                    var settingsRoot = settingsDocument.RootElement;
                    // A file holding [] or a bare value is corrupt, not locked: it is moved aside so defaults can be saved.
                    if (settingsRoot.ValueKind != JsonValueKind.Object) throw new JsonException("settings.json is not a JSON object");
                    hasExplicitOnboardingState = settingsRoot.TryGetProperty("onboardingComplete", out var onboarding) &&
                        onboarding.ValueKind is JsonValueKind.True or JsonValueKind.False;
                    loaded = DeserializeSalvaging(json, settingsRoot)
                        ?? throw new JsonException("settings.json deserialized to null");
                    NormalizeLoaded(loaded);
                    migrated = MigrateRetiredDiscordSettings(loaded, settingsRoot);
                }
                else
                {
                    loaded.ReduceMotion = !WindowsAnimates();
                }
            }
            catch (Exception ex)
            {
                failed = true;
                corrupt = ex is JsonException or NotSupportedException;
                loaded = new();
                AppLog.Warn("Settings load failed: " + AppLog.FailureTag(ex));
            }

            // Once a corrupt file is moved aside, defaults can be saved without
            // destroying it. A file that could not be opened (locked by
            // antivirus or a backup) is intact: it is only copied aside, and
            // saving stays blocked for the session so defaults never replace
            // it; the next start reads it normally.
            var blockSaves = failed && !(corrupt && QuarantineUnreadable());
            if (failed && !corrupt) CopyUnreadable();
            // A successfully persisted explicit value is authoritative. An old
            // advisory marker must not undo a completed "run setup again" save.
            if (failed || !hasExplicitOnboardingState) ApplyOnboardingMarker(loaded);
            _lastWrittenJson = null;
            lock (_stateGate)
            {
                _current = loaded;
                _loadFailed = blockSaves;
                _revision++;
            }
            if (migrated) Save();
        }
    }

    private static bool MigrateRetiredDiscordSettings(AppSettings settings, JsonElement root)
    {
        settings.UiPrefs ??= new(StringComparer.Ordinal);
        var migrated = false;
        foreach (var key in RetiredDiscordUiKeys)
            migrated |= settings.UiPrefs.Remove(key);

        foreach (var property in root.EnumerateObject())
        {
            if (!property.Name.Equals("discordInputDevice", StringComparison.OrdinalIgnoreCase)) continue;
            if (settings.CaptureMicrophone is null && property.Value.ValueKind == JsonValueKind.String
                && property.Value.GetString() is { Length: > 0 and <= 512 } endpoint)
                settings.CaptureMicrophone = endpoint;
            migrated = true;
            break;
        }
        return migrated;
    }

    /// <summary>Windows' "Animation effects" (SPI_GETCLIENTAREAANIMATION); animating when it can't be read.</summary>
    internal static bool WindowsAnimates()
    {
        try { return !SystemParametersInfo(0x1042, 0, out var on, 0) || on; }
        catch { return true; }
    }

    [System.Runtime.InteropServices.DllImport("user32.dll", SetLastError = true)]
    private static extern bool SystemParametersInfo(uint action, uint param, [System.Runtime.InteropServices.MarshalAs(System.Runtime.InteropServices.UnmanagedType.Bool)] out bool value, uint winIni);

    private static void NormalizeLoaded(AppSettings loaded)
    {
        // Product defaults — not user-toggleable (UI removed).
        EnforceProductDefaults(loaded);
        loaded.CheckForUpdates = true;
        loaded.Recent ??= new List<string>();
        loaded.LaunchOverrides = CopyLaunchOverrides(loaded.LaunchOverrides);
        loaded.CustomCoverImages = NormalizeCustomCoverImages(loaded.CustomCoverImages);
        loaded.PreferredGameSources = NormalizePreferredGameSources(loaded.PreferredGameSources);
        loaded.LastPlayed = CopyStrings(loaded.LastPlayed);
        loaded.HiddenGames = NormalizeHiddenGames(loaded.HiddenGames);
        loaded.SteamWithoutAntiCheat = NormalizeHiddenGames(loaded.SteamWithoutAntiCheat);
        loaded.AutoUpdateOff = NormalizeHiddenGames(loaded.AutoUpdateOff);
        if (string.IsNullOrWhiteSpace(loaded.SortMode) || !IsLibrarySortMode(loaded.SortMode))
            loaded.SortMode = "name";
    }

    /// <summary>Move an unreadable settings file aside for recovery instead of
    /// letting the next save silently overwrite it with defaults. Returns true
    /// when nothing unreadable is left at the settings path.</summary>
    private static bool QuarantineUnreadable()
    {
        try
        {
            var path = PathHelper.SettingsPath;
            if (!File.Exists(path)) return true;
            var backup = $"{path}.corrupt-{DateTime.UtcNow:yyyyMMddHHmmss}";
            File.Move(path, backup, overwrite: true);
            AppLog.Warn($"Settings quarantined to {backup}; starting from defaults.");
            return true;
        }
        catch (Exception ex)
        {
            AppLog.Warn("Settings quarantine failed: " + AppLog.FailureTag(ex));
            return false;
        }
    }

    /// <summary>
    /// The settings, or as many of them as read: one field of the wrong type (a hand edit, a field whose type changed between
    /// versions) used to send the whole file aside and reset every setting. The fields that don't read are left at their
    /// defaults and named in the log; the rest are kept.
    /// </summary>
    private static AppSettings? DeserializeSalvaging(string json, JsonElement root)
    {
        try { return JsonSerializer.Deserialize(json, SettingsJsonContext.Default.AppSettings); }
        catch (JsonException first)
        {
            var kept = new System.Text.Json.Nodes.JsonObject();
            var dropped = new List<string>();
            foreach (var property in root.EnumerateObject())
            {
                var single = new System.Text.Json.Nodes.JsonObject { [property.Name] = System.Text.Json.Nodes.JsonNode.Parse(property.Value.GetRawText()) };
                try { JsonSerializer.Deserialize(single.ToJsonString(), SettingsJsonContext.Default.AppSettings); kept[property.Name] = single[property.Name]!.DeepClone(); }
                catch (JsonException) { dropped.Add(property.Name); }
            }
            if (dropped.Count == 0) throw;
            AppLog.Warn($"Settings: {dropped.Count} field(s) did not read and are back at their defaults ({string.Join(", ", dropped.Take(10))}); the rest are kept. {first.Message}");
            return JsonSerializer.Deserialize(kept.ToJsonString(), SettingsJsonContext.Default.AppSettings);
        }
    }

    /// <summary>
    /// The settings file, read again a moment later when something else holds it (a scanner, a backup): one miss at start would
    /// otherwise show defaults and block every save for the session.
    /// </summary>
    internal const long MaxSettingsBytes = 8 * 1024 * 1024;

    private static string ReadSettingsText()
    {
        for (var attempt = 0; ; attempt++)
        {
            try
            {
                if (new FileInfo(PathHelper.SettingsPath).Length > MaxSettingsBytes)
                    throw new JsonException($"settings.json is larger than {MaxSettingsBytes} bytes");
                return File.ReadAllText(PathHelper.SettingsPath);
            }
            catch (IOException) when (attempt < 3) { Thread.Sleep(200); }
        }
    }

    private static void CopyUnreadable()
    {
        try
        {
            var path = PathHelper.SettingsPath;
            if (!File.Exists(path)) return;
            var backup = $"{path}.unreadable-{DateTime.UtcNow:yyyyMMddHHmmss}";
            File.Copy(path, backup, overwrite: true);
            AppLog.Warn($"Settings copied to {backup}; saving is off for this session.");
        }
        catch (Exception ex)
        {
            AppLog.Warn("Settings copy failed: " + ex.Message + "; saving is off for this session.");
        }
    }

    private static void ApplyOnboardingMarker(AppSettings settings)
    {
        try
        {
            if (File.Exists(PathHelper.OnboardedMarkerPath))
                settings.OnboardingComplete = true;
        }
        catch { /* marker is advisory */ }
    }

    /// <summary>
    /// Keep the advisory marker aligned with the persisted setting. Setting
    /// onboarding to false is the non-destructive "run setup again" path, so it
    /// clears only this marker; completing setup recreates it.
    /// </summary>
    private static bool TryReconcileOnboardingMarker(bool complete, out string? error)
    {
        error = null;
        try
        {
            if (complete)
            {
                if (!File.Exists(PathHelper.OnboardedMarkerPath))
                {
                    File.WriteAllText(PathHelper.OnboardedMarkerPath,
                        DateTimeOffset.UtcNow.ToString("O"));
                }
            }
            else
            {
                DeletionGate.DeleteFile(PathHelper.OnboardedMarkerPath);
            }
            return true;
        }
        catch (Exception ex)
        {
            error = "Onboarding state could not be saved: " + ex.Message;
            AppLog.Warn(error);
            return false;
        }
    }

    /// <summary>Persist settings. Returns false and sets error when disk write fails.</summary>
    public bool TrySave(out string? error)
    {
        return TryCommitMutation(settings =>
        {
            if (string.IsNullOrWhiteSpace(settings.AppVersion)) settings.AppVersion = "0.0.0";
        }, out error);
    }

    /// <summary>
    /// Serializes mutations with persistence, applying each edit to a detached
    /// candidate. Readers keep seeing the last committed state until its atomic
    /// replacement succeeds. A failed write cannot change the meaning of a retry
    /// or roll back a different writer's successful change.
    /// </summary>
    private bool TryCommitMutation(Action<AppSettings> mutate, out string? error, bool requireWrite = false,
        Func<bool>? stillCurrent = null)
    {
        error = null;
        lock (_persistenceGate)
        {
            if (_restoredFileKept)
            {
                AppLog.Info("Settings: a change after the restore is not written; the restored settings.json stays.");
                return !requireWrite;
            }
            AppSettings candidate;
            lock (_stateGate)
            {
                if (_loadFailed)
                {
                    error = "Settings were not saved because settings.json could not be read.";
                    AppLog.Warn(error);
                    return false;
                }
                candidate = Clone(_current);
            }

            mutate(candidate);
            EnforceProductDefaults(candidate);
            // A profile callback may retain its argument; never publish that
            // caller-owned object as mutable service state.
            var committed = Clone(candidate);
            var json = JsonSerializer.Serialize(committed, SettingsJsonContext.Default.AppSettings);
            if (string.Equals(json, _lastWrittenJson, StringComparison.Ordinal))
                return true;
            try
            {
                WriteSnapshotAtomically(json, stillCurrent);
            }
            catch (Exception ex)
            {
                error = ex.Message;
                AppLog.Warn("Settings save failed: " + ex.Message);
                return false;
            }

            _lastWrittenJson = json;
            lock (_stateGate)
            {
                _current = committed;
                _revision++;
            }
            // The settings file is the commit point. A stale advisory marker
            // cannot override that explicit value on the next load.
            TryReconcileOnboardingMarker(committed.OnboardingComplete, out _);
        }
        return true;
    }

    private void CommitMutation(Action<AppSettings> mutate)
    {
        if (!TryCommitMutation(mutate, out var error))
            throw new InvalidOperationException(error ?? "Could not save settings.");
    }

    private static void WriteSnapshotAtomically(string json, Func<bool>? stillCurrent)
    {
        var path = PathHelper.SettingsPath;
        var dir = Path.GetDirectoryName(path);
        if (!string.IsNullOrWhiteSpace(dir))
            Directory.CreateDirectory(dir);

        // A unique sibling temp protects against another SettingsService (for
        // example a recovery tool) sharing this path. The final move remains a
        // single same-volume filesystem replacement.
        var tmp = path + $".{Environment.ProcessId}.{Guid.NewGuid():N}.tmp";
        try
        {
            using (var stream = new FileStream(
                       tmp,
                       FileMode.Create,
                       FileAccess.Write,
                       FileShare.None,
                       4096,
                       FileOptions.WriteThrough))
            using (var writer = new StreamWriter(stream))
            {
                writer.Write(json);
                writer.Flush();
                // Power loss between write and replace must never leave an
                // empty or truncated settings.json behind after the rename.
                stream.Flush(flushToDisk: true);
            }

            if (stillCurrent?.Invoke() == false) throw new IOException("The library changed before settings could be saved.");
            File.Move(tmp, path, overwrite: true);
            if (!File.Exists(path))
                throw new IOException("Settings file missing after write.");
        }
        finally
        {
            try { if (File.Exists(tmp)) DeletionGate.DeleteFile(tmp); }
            catch { /* an orphaned temp is safer than deleting settings.json */ }
        }
    }

    public void Save() => TrySave(out _);

    internal void UpdateSteam(Action<AppSettings> mutate)
    {
        if (!TryCommitMutation(mutate, out _, requireWrite: true))
            throw new IOException("Exo couldn't save the Steam settings record.");
    }

    internal bool TrySetCaptureMicrophone(string endpoint) =>
        TryCommitMutation(settings => settings.CaptureMicrophone = endpoint, out _);

    /// <summary>Force settings.appVersion to the running build (call after Load).</summary>
    public void SyncAppVersion(string version)
    {
        if (string.IsNullOrWhiteSpace(version)) return;
        lock (_stateGate)
        {
            if (string.Equals(_current.AppVersion, version, StringComparison.Ordinal)) return;
            // A version bump must never be the thing that overwrites unreadable
            // settings with defaults — that is how first-run setup came back.
            if (_loadFailed)
            {
                AppLog.Warn("Skipping appVersion write: settings.json was unreadable.");
                return;
            }
        }
        TryCommitMutation(settings =>
        {
            settings.AppVersion = version;
        }, out _);
    }

    public void Flush() => Save();

    /// <summary>
    /// A restore or import has written settings.json, and Exo restarts next. The text on disk becomes the last written
    /// copy, and this run never writes its own (pre-restore) settings over it: the close-time Flush would undo the restore.
    /// </summary>
    public void KeepRestoredFile()
    {
        lock (_persistenceGate)
        {
            _lastWrittenJson = File.Exists(PathHelper.SettingsPath) ? File.ReadAllText(PathHelper.SettingsPath) : null;
            _restoredFileKept = true;
        }
    }

    /// <remarks>
    /// Locked product defaults (see <see cref="EnforceProductDefaults"/>) and
    /// the dead libraryShowInstalled/libraryShowOwned chips are not patchable;
    /// their AppSettings properties stay so older settings.json files load.
    /// </remarks>
    /// <summary>Settings > Downloads. Hours: both 0-23, or <paramref name="anyTime"/> to clear them.</summary>
    public void ApplyDownloadPatch(bool? pauseWhilePlaying, int? hoursStart, int? hoursEnd, bool anyTime, bool? autoUpdate, bool? keepAwake = null)
    {
        CommitMutation(settings =>
        {
            if (pauseWhilePlaying is { } pause) settings.PauseDownloadsWhilePlaying = pause;
            if (anyTime) (settings.DownloadHoursStart, settings.DownloadHoursEnd) = (null, null);
            else if (hoursStart is >= 0 and <= 23 && hoursEnd is >= 0 and <= 23 && hoursStart != hoursEnd)
                (settings.DownloadHoursStart, settings.DownloadHoursEnd) = (hoursStart, hoursEnd);
            if (autoUpdate is { } auto) settings.AutoUpdateGames = auto;
            if (keepAwake is { } awake) settings.KeepAwakeDownloads = awake;
        });
    }


    public void ApplyPatch(
        string? sortMode = null,
        string? defaultInstallRoot = null,
        bool? onboardingComplete = null,
        string? textColour = null,
        string? textSize = null,
        string? background = null,
        bool? framelessPinTop = null,
        bool? framelessPinSide = null,
        bool? showLibraryTools = null,
        IReadOnlyDictionary<string, string>? preferredGameSources = null,
        bool? hdrForGames = null,
        bool? hdrSdrGamma = null,
        bool? sendUsageData = null,
        bool? sendCrashReports = null,
        bool? sendDiagnosticLogs = null,
        bool? privacyChoiceMade = null)
    {
        _ = hdrForGames;
        _ = hdrSdrGamma;
        CommitMutation(settings =>
        {
            if (!string.IsNullOrWhiteSpace(sortMode))
                settings.SortMode = IsLibrarySortMode(sortMode) ? sortMode! : "name";
            if (defaultInstallRoot is not null)
                settings.DefaultInstallRoot = string.IsNullOrWhiteSpace(defaultInstallRoot) ? null : defaultInstallRoot;
            if (onboardingComplete is not null) settings.OnboardingComplete = onboardingComplete.Value;
            if (sendUsageData is not null) settings.SendUsageData = sendUsageData.Value;
            if (sendCrashReports is not null) settings.SendCrashReports = sendCrashReports.Value;
            if (sendDiagnosticLogs is not null) settings.SendDiagnosticLogs = sendDiagnosticLogs.Value;
            if (privacyChoiceMade is not null) settings.PrivacyChoiceMade = privacyChoiceMade.Value;

            if (textColour is not null)
                settings.TextColour = NormalizeTextColour(textColour);
            if (textSize is not null)
                settings.TextSize = NormalizeTextSize(textSize);
            if (background is not null)
                settings.Background = NormalizeBackground(background);
            if (framelessPinTop is not null)
                settings.FramelessPinTop = framelessPinTop.Value;
            if (framelessPinSide is not null)
                settings.FramelessPinSide = framelessPinSide.Value;
            if (showLibraryTools is not null)
                settings.ShowLibraryTools = showLibraryTools.Value;
            if (preferredGameSources is not null)
            {
                foreach (var pair in preferredGameSources)
                {
                    var key = pair.Key.Trim().ToLowerInvariant();
                    var source = pair.Value?.Trim();
                    if (!IsSafePreferenceKey(key) || source is null ||
                        source.Length > 512 || source.Any(char.IsControl))
                        throw new InvalidDataException("Invalid preferred game source.");
                    if (source.Length == 0) settings.PreferredGameSources.Remove(key);
                    else settings.PreferredGameSources[key] = source;
                }
                if (settings.PreferredGameSources.Count > 5_000)
                    throw new InvalidDataException("Too many preferred game sources are saved.");
            }
            EnforceProductDefaults(settings);
        });
    }

    /// <summary>
    /// The page's choices (AppSettings.UiPrefs): each key sent replaces its value, a null removes it. The whole patch is
    /// refused, with nothing saved, when a key is not one of <see cref="PlayerData.UiPrefKeys"/> or a value is too large.
    /// </summary>
    public void SetUiPrefs(IReadOnlyDictionary<string, System.Text.Json.JsonElement> patch)
    {
        foreach (var (key, value) in patch) CheckUiPref(key, value);
        CommitMutation(settings =>
        {
            foreach (var (key, value) in patch)
            {
                if (value.ValueKind is System.Text.Json.JsonValueKind.Null or System.Text.Json.JsonValueKind.Undefined) settings.UiPrefs.Remove(key);
                else settings.UiPrefs[key] = value.Clone();
            }
        });
    }

    private static void CheckUiPref(string key, System.Text.Json.JsonElement value)
    {
        if (!PlayerData.UiPrefKeys.Contains(key, StringComparer.Ordinal)) throw new InvalidDataException("Exo does not keep that choice.");
        if (value.GetRawText().Length > PlayerData.MaxUiPrefBytes) throw new InvalidDataException("That choice is too large to keep.");
    }

    /// <summary>
    /// Applies a profile edit to a detached candidate and commits it to disk
    /// before publishing. Throws without changing state when persistence fails.
    /// </summary>
    public void UpdateProfile(Action<AppSettings> apply)
    {
        ArgumentNullException.ThrowIfNull(apply);
        CommitMutation(settings =>
        {
            apply(settings);
        });
    }

    /// <summary>Library > Hide and Unhide: every hidden game, as the Library has them now.</summary>
    public void SetHiddenGames(IEnumerable<string?> gameIds)
    {
        var clean = NormalizeHiddenGames(gameIds);
        CommitMutation(settings => settings.HiddenGames = clean);
    }

    private static bool ValidId(string? text, int max) => !string.IsNullOrWhiteSpace(text) && text.Length <= max && !text.Any(char.IsControl);

    /// <summary>Settings › General › Open Exo when Windows starts.</summary>
    public void SetStartWithWindows(bool on) => CommitMutation(settings => settings.StartWithWindows = on);

    public void SetCloseToTray(bool on) => CommitMutation(settings => settings.CloseToTray = on);

    public void SetDiscordHost(bool? enabled, string? mode, string? appPath) =>
        CommitMutation(settings =>
        {
            if (enabled is { } on) settings.DiscordHostEnabled = on;
            if (mode is not null)
                settings.DiscordHostMode = string.Equals(mode, "child", StringComparison.OrdinalIgnoreCase) ? "child" : "overlay";
            if (appPath is not null) settings.DiscordHostAppPath = appPath.Length == 0 ? null : appPath;
        });
    /// <summary>Whether the player set this Steam game to Launch without anti-cheat (<see cref="AppSettings.SteamWithoutAntiCheat"/>).</summary>
    public bool SteamWithoutAntiCheat(string gameId)
    {
        lock (_stateGate)
            return _current.SteamWithoutAntiCheat.Contains(gameId, StringComparer.OrdinalIgnoreCase);
    }

    /// <summary>Properties › Anti-cheat: with (the default) or without, for this game.</summary>
    public void SetSteamWithoutAntiCheat(string gameId, bool without)
    {
        if (!ValidId(gameId, 512)) throw new InvalidDataException("Invalid game id.");
        CommitMutation(settings =>
        {
            var rest = settings.SteamWithoutAntiCheat.Where(id => !string.Equals(id, gameId, StringComparison.OrdinalIgnoreCase));
            settings.SteamWithoutAntiCheat = NormalizeHiddenGames(without ? rest.Append(gameId) : rest);
        });
    }

    /// <summary>Whether the player keeps this game out of automatic updates.</summary>
    public bool AutoUpdateOff(string gameId)
    {
        lock (_stateGate)
            return _current.AutoUpdateOff.Contains(gameId, StringComparer.OrdinalIgnoreCase);
    }

    /// <summary>A game's Update automatically switch: off keeps it out of the idle update sweep (DownloadPolicy), on lets it back in.</summary>
    public void SetAutoUpdateOff(string gameId, bool off)
    {
        if (!ValidId(gameId, 512)) throw new InvalidDataException("Invalid game id.");
        CommitMutation(settings =>
        {
            var rest = settings.AutoUpdateOff.Where(id => !string.Equals(id, gameId, StringComparison.OrdinalIgnoreCase));
            settings.AutoUpdateOff = NormalizeHiddenGames(off ? rest.Append(gameId) : rest);
        });
    }

    /// <summary>A copy that holds up to 5,000 game ids (512 characters at most), each once.</summary>
    internal static List<string> NormalizeHiddenGames(IEnumerable<string?>? gameIds) =>
        [.. (gameIds ?? []).Where(id => ValidId(id, 512)).Select(id => id!).Distinct(StringComparer.OrdinalIgnoreCase).Take(5_000)];

    /// <summary>Properties > Launch options: what Exo adds to this game's command line.</summary>
    public string LaunchArgs(string gameId)
    {
        lock (_stateGate)
            return _current.LaunchOverrides.TryGetValue(gameId, out var launch) ? launch.ExtraArgs ?? "" : "";
    }

    /// <summary>Saves this game's launch options; empty removes them (and the override once nothing else is set).</summary>
    public void SetLaunchArgs(string gameId, string args)
    {
        if (string.IsNullOrWhiteSpace(gameId) || gameId.Length > 512 || gameId.Any(char.IsControl))
            throw new InvalidDataException("Invalid game id.");
        var value = args.Trim();
        if (value.Length > 1024 || value.Any(char.IsControl)) throw new InvalidDataException("Launch options are too long.");
        CommitMutation(settings =>
        {
            settings.LaunchOverrides.TryGetValue(gameId, out var launch);
            launch ??= new GameLaunchOverride();
            launch.ExtraArgs = value.Length == 0 ? null : value;
            if (launch.IsEmpty) settings.LaunchOverrides.Remove(gameId);
            else settings.LaunchOverrides[gameId] = launch;
            if (settings.LaunchOverrides.Count > 5_000)
                throw new InvalidDataException("Too many launch options are saved.");
        });
    }

    /// <summary>Exo's start: apps still starting with Windows stop, once each (Epic's notifications go quiet with it).</summary>
    public void HandStartupToExo()
    {
        var off = StartupApps.HandOff(Shared.StartupHandedToExo.ToHashSet(StringComparer.Ordinal));
        if (off.Count == 0) return;
        if (off.Contains("epic")) Adapters.EpicQuietSettings.HandToExo(Shared.StoreClientsQuiet);
        TryCommitMutation(settings => settings.StartupHandedToExo = [.. settings.StartupHandedToExo.Union(off)], out _);
    }

    /// <summary>The retired bridge choice, once <see cref="MouseBridgeRetirement"/> has acted on it.</summary>
    public void ForgetMouseBridge() => CommitMutation(settings =>
    {
        settings.MouseBridge = null;
        settings.MouseBridgeAppAutostart = null;
        settings.MouseBridgeAppPath = null;
    });

    /// <summary>Records the completed one-time startup migration watermark on this PC.</summary>
    internal void RecordStartupMigrationVersion(int version) =>
        TryCommitMutation(settings => settings.StartupMigrationVersion = Math.Max(settings.StartupMigrationVersion, version), out _);

    public void RecordLaunch(string gameId)
    {
        if (string.IsNullOrWhiteSpace(gameId)) return;
        TryCommitMutation(settings =>
        {
            settings.LastPlayed[gameId] = DateTimeOffset.UtcNow.ToString("O");
            settings.Recent.RemoveAll(x => string.Equals(x, gameId, StringComparison.OrdinalIgnoreCase));
            settings.Recent.Insert(0, gameId);
            if (settings.Recent.Count > 40)
                settings.Recent.RemoveRange(40, settings.Recent.Count - 40);
        }, out _);
    }

    /// <summary>
    /// Returns the first valid Exo-owned cover attached to any exact source id.
    /// A grouped card supplies all of its variants so one override paints them all.
    /// </summary>
    public string? GetCustomCoverImage(IEnumerable<string> gameIds)
    {
        ArgumentNullException.ThrowIfNull(gameIds);
        lock (_stateGate)
        {
            foreach (var gameId in gameIds)
            {
                if (string.IsNullOrWhiteSpace(gameId) ||
                    !_current.CustomCoverImages.TryGetValue(gameId, out var value))
                    continue;
                var fileName = GameCoverImageStore.FileName(value);
                if (fileName is not null) return fileName;
            }
        }
        return null;
    }

    /// <summary>
    /// Atomically sets or clears a visual card's exact source ids. Invalid file
    /// names are rejected before state changes, and a failed disk write restores
    /// the prior in-memory dictionary instead of leaving a half-applied group.
    /// </summary>
    public void SetCustomCoverImages(IEnumerable<string> gameIds, string? fileName) =>
        CommitCustomCoverImages(gameIds, fileName, null);

    internal IReadOnlyCollection<string> CommitCustomCoverImages(IEnumerable<string> gameIds, string? fileName,
        Func<bool>? stillCurrent)
    {
        ArgumentNullException.ThrowIfNull(gameIds);
        var ids = gameIds
            .Select(id => id?.Trim() ?? string.Empty)
            .Distinct(StringComparer.OrdinalIgnoreCase)
            .ToArray();
        if (ids.Length == 0 || ids.Any(id => !IsSafeCustomCoverGameId(id)))
            throw new InvalidDataException("Invalid game id.");
        if (ids.Length > 32) throw new InvalidDataException("Too many game sources.");

        var normalizedFile = fileName is null ? null : GameCoverImageStore.FileName(fileName);
        if (fileName is not null && normalizedFile is null)
            throw new InvalidDataException("Invalid custom cover file name.");

        var previous = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        if (!TryCommitMutation(settings =>
        {
            foreach (var id in ids)
            {
                if (settings.CustomCoverImages.TryGetValue(id, out var old)) previous.Add(old);
                if (normalizedFile is null) settings.CustomCoverImages.Remove(id);
                else settings.CustomCoverImages[id] = normalizedFile;
            }
            if (settings.CustomCoverImages.Count > 1_000)
                throw new InvalidDataException("Too many custom covers are saved.");
        }, out var error, requireWrite: true, stillCurrent: stillCurrent))
            throw new IOException(error ?? "Cover settings could not be saved.");
        return previous;
    }

    public IReadOnlySet<string> CustomCoverImageFiles()
    {
        lock (_stateGate)
        {
            return _current.CustomCoverImages.Values
                .Select(GameCoverImageStore.FileName)
                .Where(name => name is not null)
                .Select(name => name!)
                .ToHashSet(StringComparer.OrdinalIgnoreCase);
        }
    }

    private static void EnforceProductDefaults(AppSettings settings)
    {
        settings.AntiCheatSafeMode = true;
        settings.MinimizeWhilePlaying = true;
        settings.AutoInstallRedistributables = true;
        settings.CloseStoreClientsAfterLaunch = true;
        settings.FramelessMode = true;
        settings.CheckForUpdates = true;
        settings.StoreClientsQuiet = true;
        settings.ReduceMotion = !WindowsAnimates();
        settings.TextColour = NormalizeTextColour(settings.TextColour);
        settings.TextSize = NormalizeTextSize(settings.TextSize);
        settings.Background = NormalizeBackground(settings.Background);
        if (!IsLibrarySortMode(settings.SortMode)) settings.SortMode = "name";
    }

    internal static bool IsLibrarySortMode(string? value) =>
        value is not null && ExoWireSchema.LibrarySortIds.Contains(value);

    private static string NormalizeTextColour(string? value) =>
        string.Equals(value, "grey", StringComparison.OrdinalIgnoreCase) ? "grey" : "white";

    /// <summary>The one background: Exo is pure black (AMOLED) under Liquid Glass.</summary>
    internal static readonly string[] Backgrounds = ["black"];

    /// <summary>Always "black": the palettes it once offered (near, grey, windows, graphite) and anything else come back as pure black.</summary>
    internal static string NormalizeBackground(string? value)
    {
        _ = value;
        return "black";
    }

    private static string NormalizeTextSize(string? value) =>
        value?.Trim().ToLowerInvariant() switch
        {
            "small" => "small",
            "large" => "large",
            _ => "normal",
        };

    internal static AppSettings Clone(AppSettings source) => new()
    {
        CloseStoreClientsAfterLaunch = source.CloseStoreClientsAfterLaunch,
        AutoInstallRedistributables = source.AutoInstallRedistributables,
        MinimizeWhilePlaying = source.MinimizeWhilePlaying,
        AntiCheatSafeMode = source.AntiCheatSafeMode,
        ReduceMotion = source.ReduceMotion,
        FramelessMode = source.FramelessMode,
        FramelessPinTop = source.FramelessPinTop,
        FramelessPinSide = source.FramelessPinSide,
        TextColour = source.TextColour,
        TextSize = source.TextSize,
        Background = source.Background,
        UiPrefs = new Dictionary<string, System.Text.Json.JsonElement>(source.UiPrefs, StringComparer.Ordinal),
        SendUsageData = source.SendUsageData,
        SendCrashReports = source.SendCrashReports,
        SendDiagnosticLogs = source.SendDiagnosticLogs,
        PrivacyChoiceMade = source.PrivacyChoiceMade,
        AppVersion = source.AppVersion,
        DefaultInstallRoot = source.DefaultInstallRoot,
        CheckForUpdates = source.CheckForUpdates,
        SortMode = source.SortMode,
        PreferredGameSources = NormalizePreferredGameSources(source.PreferredGameSources),
        Recent = source.Recent.ToList(),
        LastPlayed = CopyStrings(source.LastPlayed),

        OnboardingComplete = source.OnboardingComplete,
        LaunchOverrides = CopyLaunchOverrides(source.LaunchOverrides),
        CustomCoverImages = NormalizeCustomCoverImages(source.CustomCoverImages),
        ShowLibraryTools = source.ShowLibraryTools,
        AchievementBanners = source.AchievementBanners,
        AchievementVolume = source.AchievementVolume,
        AchievementInClips = source.AchievementInClips,
        FpsCounter = source.FpsCounter,
        FpsCounterPosition = source.FpsCounterPosition,
        FpsCounterSize = source.FpsCounterSize,
        FpsCounterItems = FpsItems.Clean(source.FpsCounterItems),
        FpsCounterHideOverBuiltIn = source.FpsCounterHideOverBuiltIn,
        CaptureMicrophone = source.CaptureMicrophone,
        FreeGameNotices = source.FreeGameNotices,
        WeatherMode = source.WeatherMode,
        WeatherPlaceName = source.WeatherPlaceName,
        WeatherPlaceDetail = source.WeatherPlaceDetail,
        WeatherPlaceLat = source.WeatherPlaceLat,
        WeatherPlaceLon = source.WeatherPlaceLon,
        DiscordHostEnabled = source.DiscordHostEnabled,
        DiscordHostMode = source.DiscordHostMode,
        DiscordHostAppPath = source.DiscordHostAppPath,
        PauseDownloadsWhilePlaying = source.PauseDownloadsWhilePlaying,
        DownloadHoursStart = source.DownloadHoursStart is >= 0 and <= 23 ? source.DownloadHoursStart : null,
        DownloadHoursEnd = source.DownloadHoursEnd is >= 0 and <= 23 ? source.DownloadHoursEnd : null,
        AutoUpdateGames = source.AutoUpdateGames,
        KeepAwakeDownloads = source.KeepAwakeDownloads,
        StoreClientsQuiet = source.StoreClientsQuiet,
        MouseBridge = source.MouseBridge is "exo" or "app" ? source.MouseBridge : null,
        MouseBridgeAppAutostart = source.MouseBridgeAppAutostart,
        MouseBridgeAppPath = source.MouseBridgeAppPath,
        StartLucidWithExo = source.StartLucidWithExo,
        HiddenGames = NormalizeHiddenGames(source.HiddenGames),
        SteamWithoutAntiCheat = NormalizeHiddenGames(source.SteamWithoutAntiCheat),
        AutoUpdateOff = NormalizeHiddenGames(source.AutoUpdateOff),
        SteamOverlay = CopyStrings(source.SteamOverlay),
        SteamOverlayPrior = CopyStrings(source.SteamOverlayPrior),
        ControllerSound = source.ControllerSound,
        SteamInput = CopyStrings(source.SteamInput),
        ThroughSteam = CopySteamIds(source.ThroughSteam),
        SteamAccounts = new Dictionary<string, JsonElement>(source.SteamAccounts ?? [], StringComparer.Ordinal),
        SteamShortcuts = CopyStrings(source.SteamShortcuts),
        PlayStationPadSeen = source.PlayStationPadSeen,
        SteamBetaJoined = source.SteamBetaJoined,
        StartupMigrationVersion = Math.Max(0, source.StartupMigrationVersion),
        StartWithWindows = source.StartWithWindows,
        CloseToTray = source.CloseToTray,
        StartupHandedToExo = [.. (source.StartupHandedToExo ?? []).Where(id => StartupApps.Known.Any(app => app.Id == id)).Distinct()],
    };

    private static List<string> CopySteamIds(List<string>? ids) =>
        [.. (ids ?? []).Where(id => !string.IsNullOrWhiteSpace(id)).Distinct(StringComparer.OrdinalIgnoreCase)];

    internal static SteamAccountSettings CopySteamAccount(SteamAccountSettings profile) => profile with
    {
        SteamOverlay = CopyStrings(profile.SteamOverlay),
        SteamInput = CopyStrings(profile.SteamInput),
        SteamShortcuts = CopyStrings(profile.SteamShortcuts),
        ThroughSteam = CopySteamIds(profile.ThroughSteam),
        RemovedShortcuts = CopySteamIds(profile.RemovedShortcuts),
        PendingShortcuts = profile.PendingShortcuts is { } pending
            ? pending with { Record = CopyStrings(pending.Record), Dropped = CopySteamIds(pending.Dropped) }
            : null,
    };

    // settings.json is read with case-sensitive keys and may hold nulls. Copies
    // skip nulls and let the last case variant win instead of throwing.
    private static Dictionary<string, string> CopyStrings(IDictionary<string, string>? source)
    {
        var copy = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        if (source is null) return copy;
        foreach (var pair in source)
            if (pair.Key is not null && pair.Value is not null) copy[pair.Key] = pair.Value;
        return copy;
    }

    private static Dictionary<string, GameLaunchOverride> CopyLaunchOverrides(
        IDictionary<string, GameLaunchOverride>? source)
    {
        var copy = new Dictionary<string, GameLaunchOverride>(StringComparer.OrdinalIgnoreCase);
        if (source is null) return copy;
        foreach (var pair in source)
        {
            if (pair.Key is null || pair.Value is null) continue;
            copy[pair.Key] = new GameLaunchOverride
            {
                ExtraArgs = pair.Value.ExtraArgs,
                WorkingDirectory = pair.Value.WorkingDirectory,
                RunAsAdmin = pair.Value.RunAsAdmin,
            };
        }
        return copy;
    }

    private static Dictionary<string, string> NormalizeCustomCoverImages(
        IDictionary<string, string>? source)
    {
        var normalized = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        if (source is null) return normalized;
        foreach (var pair in source)
        {
            var id = pair.Key?.Trim() ?? string.Empty;
            var fileName = GameCoverImageStore.FileName(pair.Value);
            if (!IsSafeCustomCoverGameId(id) || fileName is null) continue;
            normalized[id] = fileName;
            if (normalized.Count >= 1_000) break;
        }
        return normalized;
    }

    private static bool IsSafeCustomCoverGameId(string id) =>
        id.Length is > 0 and <= 512 && !id.Any(char.IsControl);

    private static bool IsSafePreferenceKey(string key) =>
        key.Length is > 0 and <= 512 && !key.Any(character => char.IsControl(character) || char.IsWhiteSpace(character));

    private static Dictionary<string, string> NormalizePreferredGameSources(IDictionary<string, string>? source)
    {
        var normalized = new Dictionary<string, string>(StringComparer.Ordinal);
        if (source is null) return normalized;
        foreach (var pair in source)
        {
            var key = pair.Key?.Trim().ToLowerInvariant() ?? string.Empty;
            var value = pair.Value?.Trim() ?? string.Empty;
            if (!IsSafePreferenceKey(key) || value.Length is < 1 or > 512 || value.Any(char.IsControl)) continue;
            normalized[key] = value;
            if (normalized.Count >= 5_000) break;
        }
        return normalized;
    }

}
