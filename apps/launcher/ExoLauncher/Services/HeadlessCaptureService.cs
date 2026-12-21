using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace ExoLauncher.Services;

internal sealed record CaptureCut(string? Source, double? StartMs, double? EndMs, string? Preset = null);
internal sealed record CaptureTrimReply(bool Ok, string? Message = null, string? Source = null,
    long DurationMs = 0, JsonArray? KeyframesMs = null, CaptureItem? Item = null, bool CanExport = false);

internal sealed partial class HeadlessCaptureService : IDisposable
{
    private static readonly string[] Extensions = [".mp4", ".png", ".gif", ".webm"];
    internal const string CaptureMicrophoneOff = "off";
    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        WriteIndented = true,
    };

    private readonly AppServices? _services;
    private readonly SettingsService _settingsService;
    private readonly Lock _gate = new();
    private readonly SemaphoreSlim _syncGate = new(1, 1);
    private readonly CancellationTokenSource _lifetimeCts = new();
    private readonly CaptureGameTarget _target = new();
    private CaptureAddon? _addon;
    private Action<string, object?>? _publishEvent;
    private JsonNode? _lastState;
    private MainWindow.CaptureSettings? _settings;
    private long _configuredGeneration;
    private string? _gameId;
    private bool _subscribed;
    private int _clipBusy;
    private readonly CaptureLibrary _library;
    private readonly CaptureAnnouncer _announcer;
    private readonly Func<string, bool>? _recycleOverride;
    private readonly bool _persistSettings;

    [StructLayout(LayoutKind.Sequential)]
    private struct MemoryStatusEx
    {
        public uint Length;
        public uint MemoryLoad;
        public ulong TotalPhys;
        public ulong AvailPhys;
        public ulong TotalPageFile;
        public ulong AvailPageFile;
        public ulong TotalVirtual;
        public ulong AvailVirtual;
        public ulong AvailExtendedVirtual;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GlobalMemoryStatusEx(ref MemoryStatusEx status);

    private static readonly Lazy<ulong> PhysicalMemory = new(() =>
    {
        var status = new MemoryStatusEx { Length = (uint)Marshal.SizeOf<MemoryStatusEx>() };
        return GlobalMemoryStatusEx(ref status) ? status.TotalPhys : 0;
    });

    internal HeadlessCaptureService(AppServices services)
        : this(services.Settings, services, null, null, null, null)
    {
    }

    internal HeadlessCaptureService(
        SettingsService settings,
        string? thumbsDirOverride = null,
        Func<string, bool>? recycleOverride = null,
        MainWindow.CaptureSettings? initialSettings = null,
        CaptureAddon? addon = null)
        : this(settings, null, thumbsDirOverride, recycleOverride, initialSettings, addon)
    {
    }

    private HeadlessCaptureService(
        SettingsService settings,
        AppServices? services,
        string? thumbsDirOverride,
        Func<string, bool>? recycleOverride,
        MainWindow.CaptureSettings? initialSettings,
        CaptureAddon? addon)
    {
        _services = services;
        _settingsService = settings;
        _recycleOverride = recycleOverride;
        _persistSettings = initialSettings is null;
        _settings = initialSettings;
        _addon = addon;
        _library = new CaptureLibrary(
            () => CaptureFolder,
            thumbsDirOverride ?? ThumbsDir,
            recycleOverride ?? MainWindow.RecycleFile,
            GameRunning,
            MakeThumbnailAsync,
            info => Process.Start(info)?.Dispose(),
            DeletionGate.DeleteFile,
            PublishLibraryChanged);
        _announcer = new CaptureAnnouncer(_library.Describe);
        if (addon is not null) addon.Event += HandleAddonEvent;
    }

    internal static string ThumbsDir => Path.Combine(DataDir, "thumbs");

    private async Task<bool> MakeThumbnailAsync(string path, string output, CancellationToken ct)
    {
        if (HostMode.IsDisposable || Addon is not { } addon) return false;
        var made = await addon.CallAsync("thumbnail",
            new JsonObject { ["path"] = path, ["output"] = output, ["width"] = CaptureLibrary.ThumbWidth }, ct).ConfigureAwait(false);
        return made is JsonValue value && value.TryGetValue<bool>(out var ok) && ok;
    }

    internal void Attach(Action<string, object?> publishEvent)
    {
        Volatile.Write(ref _publishEvent, publishEvent);
    }

    internal void Detach()
    {
        Volatile.Write(ref _publishEvent, null);
    }

    internal static string DataDir => MainWindow.CaptureData;

    private static string SettingsPath => MainWindow.CaptureSettingsPath;

    private static string DefaultFolder => MainWindow.DefaultCaptureFolder;

    internal string CaptureFolder => Path.TrimEndingDirectorySeparator(Path.GetFullPath(Config.Folder ?? DefaultFolder));

    private MainWindow.CaptureSettings Config
    {
        get
        {
            lock (_gate)
            {
                if (_settings is not null) return _settings;
                try
                {
                    if (File.Exists(SettingsPath))
                        _settings = JsonSerializer.Deserialize<MainWindow.CaptureSettings>(File.ReadAllText(SettingsPath), JsonOpts);
                }
                catch { }
                return _settings ??= new MainWindow.CaptureSettings();
            }
        }
    }

    internal CaptureAddon? StreamCapture => Addon;

    private bool GameRunning() => Volatile.Read(ref _gameId) is not null ||
        (_services is not null && MainWindow.RunningLibraryGames().Count > 0);

    internal bool IsCaptureBusy => Volatile.Read(ref _clipBusy) != 0 || Recording;

    private bool Recording =>
        Volatile.Read(ref _lastState)?["recording"]?.GetValue<bool>() == true;

    internal void Prewarm()
    {
        if (HostMode.IsDisposable || Addon is not { } addon) return;
        addon.Start();
        BackgroundGuard.Queue(EnforceCaptureLimits);
    }

    private CaptureAddon? Addon
    {
        get
        {
            if (_services is null || _addon is not null || !CaptureAddon.Present) return _addon;
            lock (_gate)
            {
                if (_addon is null)
                {
                    var addon = new CaptureAddon();
                    addon.Event += HandleAddonEvent;
                    _addon = addon;
                    if (!_subscribed)
                    {
                        _subscribed = true;
                        _services.Launcher.GameRunStateChanged += OnGameRunStateChanged;
                    }
                }
                return _addon;
            }
        }
    }

    private void OnGameRunStateChanged(string gameId, GameRunState state)
    {
        BackgroundGuard.QueueAsync(async () =>
        {
            await SyncGameAsync().ConfigureAwait(false);
            _library.Pump();
        });
    }

    private JsonObject CaptureParameters(bool supportsReplayBudget)
    {
        var folder = CaptureFolder;
        try { Directory.CreateDirectory(folder); } catch (Exception ex) { AppLog.Warn("Captures folder: " + ex.Message); }
        lock (_gate)
        {
            var s = Config;
            var replay = CaptureReplayBudget.For(s.ReplaySeconds, PhysicalMemory.Value, supportsReplayBudget);
            var parameters = new JsonObject
            {
                ["replaySeconds"] = replay.Seconds,
                ["replayMode"] = s.ReplayMode,
                ["cursor"] = s.Cursor,
                ["folder"] = folder,
                ["thumbs"] = ThumbsDir,
                ["printScreen"] = s.PrintScreen,
                ["callVoices"] = s.CallVoices,
                ["mic"] = _settingsService.Shared.CaptureMicrophone ?? CaptureMicrophoneOff,
                ["launcherPid"] = Environment.ProcessId,
                ["uiPid"] = RuneHostSession.ActiveUiProcessId(),
                ["font"] = MainWindow.CaptureFont(),
                ["hotkeys"] = new JsonObject { ["saveReplay"] = s.SaveReplayKeys, ["record"] = s.RecordKeys, ["snip"] = s.SnipKeys },
            };
            if (replay.MaxBytes is long bytes) parameters["replayMaxBytes"] = bytes;
            return parameters;
        }
    }

    private async Task<bool> ConfigureAsync(bool retry = false)
    {
        if (!_persistSettings || HostMode.IsDisposable || Addon is not { } addon || _lifetimeCts.IsCancellationRequested) return true;
        var generation = addon.ReadyGeneration;
        if (generation is null) { addon.Start(); return true; }
        var attemptAgain = false;
        var configured = false;
        await _syncGate.WaitAsync().ConfigureAwait(false);
        try
        {
            if (addon.ReadyGeneration != generation) return true;
            await addon.CallAsync("configure", CaptureParameters(addon.SupportsReplayBudget), _lifetimeCts.Token, generation, applyState: true).ConfigureAwait(false);
            configured = true;
            if (addon.ReadyGeneration != generation) return true;
            Volatile.Write(ref _configuredGeneration, generation.Value);
        }
        catch (OperationCanceledException) when (_lifetimeCts.IsCancellationRequested) { }
        catch (Exception ex)
        {
            AppLog.Warn("Capture configure: " + ex.Message);
            attemptAgain = retry && addon.ReadyGeneration == generation;
        }
        finally { _syncGate.Release(); }
        if (attemptAgain)
        {
            try { await Task.Delay(TimeSpan.FromSeconds(2), _lifetimeCts.Token).ConfigureAwait(false); }
            catch (OperationCanceledException) { return false; }
            if (addon.ReadyGeneration == generation && !_lifetimeCts.IsCancellationRequested)
                return await ConfigureAsync().ConfigureAwait(false);
            return true;
        }
        await SyncGameAsync().ConfigureAwait(false);
        return configured;
    }

    private async Task<(bool Ready, long? Generation)> ConfiguredAsync(CaptureAddon addon, CancellationToken ct)
    {
        if (!_persistSettings || HostMode.IsDisposable) return (true, null);
        var waited = Stopwatch.StartNew();
        while (waited.Elapsed < TimeSpan.FromSeconds(15))
        {
            if (addon.IsOutdated || addon.IsSuspended) return (true, null);
            if (addon.ReadyGeneration is long generation)
            {
                if (Volatile.Read(ref _configuredGeneration) != generation) await ConfigureAsync().ConfigureAwait(false);
                if (addon.ReadyGeneration == generation && Volatile.Read(ref _configuredGeneration) == generation
                    && await SyncGameAsync(retry: false).ConfigureAwait(false)) return (true, generation);
            }
            else addon.Start();
            await Task.Delay(50, ct).ConfigureAwait(false);
        }
        return (false, null);
    }

    private async Task PushSettingsAsync(bool privacyChanged)
    {
        var generation = Addon?.ReadyGeneration;
        if (await ConfigureAsync().ConfigureAwait(false) || !privacyChanged || generation is not long missed || Addon is not { } addon) return;
        AppLog.Warn("Capture add-on did not take a microphone or call voices change; restarting it.");
        addon.Restart(missed);
    }

    private async Task<bool> SyncGameAsync(bool retry = true)
    {
        if (_services is null || _addon is not { } addon) return true;
        if (_lifetimeCts.IsCancellationRequested) return false;
        var attemptAgain = false;
        var synced = false;
        await _syncGate.WaitAsync().ConfigureAwait(false);
        try
        {
            var running = MainWindow.RunningLibraryGames();
            var before = _gameId;
            var id = before is not null && running.ContainsKey(before) ? before : running.Keys.FirstOrDefault();
            var game = id is null ? null : _services.Library.Find(id);
            if (game is null || string.IsNullOrWhiteSpace(game.Path)) id = null;
            _gameId = id;
            if (id is not null && !string.Equals(id, before, StringComparison.OrdinalIgnoreCase))
                AppLog.Info("Capture: following " + game!.Title + ".");

            if (addon.ReadyGeneration is not long generation || Volatile.Read(ref _configuredGeneration) != generation) return false;
            if (!_target.Begin(generation, id)) return true;
            var target = id is null ? new JsonObject() : new JsonObject
            {
                ["id"] = id,
                ["title"] = game!.Title,
                ["folder"] = game.Path,
                ["hook"] = AntiCheatCheck.Allows(game, AntiCheatCheck.Cached(game), AntiCheatCheck.Change.InjectedHook),
            };
            await addon.CallAsync("game", target, _lifetimeCts.Token, generation).ConfigureAwait(false);
            _target.Acknowledge(generation, id);
            synced = true;
        }
        catch (OperationCanceledException) when (_lifetimeCts.IsCancellationRequested) { }
        catch (Exception ex)
        {
            AppLog.Debug("Capture: game target not applied: " + ex.GetType().Name);
            attemptAgain = retry;
        }
        finally { _syncGate.Release(); }
        if (attemptAgain)
        {
            try { await Task.Delay(TimeSpan.FromSeconds(2), _lifetimeCts.Token).ConfigureAwait(false); }
            catch (OperationCanceledException) { return false; }
            return await SyncGameAsync(retry: false).ConfigureAwait(false);
        }
        return synced;
    }

    internal void HandleAddonEvent(string name, JsonNode? data)
    {
        var publish = Volatile.Read(ref _publishEvent);
        switch (name)
        {
            case "ready":
                Volatile.Write(ref _lastState, data);
                publish?.Invoke("capture.state", StateDto());
                BackgroundGuard.Detach(() => ConfigureAsync(retry: true));
                break;
            case "state":
                Volatile.Write(ref _lastState, data);
                publish?.Invoke("capture.state", StateDto());
                break;
            case "exited":
            case "failed":
                var before = Interlocked.Exchange(ref _lastState, null);
                publish?.Invoke("capture.state", StateDto());
                if (CaptureAnnouncer.Exited(before) is { } stopped) publish?.Invoke("capture.failed", stopped);
                break;
            case "problem":
                publish?.Invoke("capture.failed", CaptureAnnouncer.Problem(data));
                break;
            case "clip.progress":
                if (data?["job"] is JsonValue job && job.TryGetValue<string>(out var key)
                    && data["percent"] is JsonValue percent && percent.TryGetValue<int>(out var progress))
                    publish?.Invoke("capture.clipProgress", new { job = key, percent = Math.Clamp(progress, 0, 100) });
                break;
            case "saved":
                if (_announcer.Saved(data) is { } saved) publish?.Invoke("capture.saved", saved);
                if (data?["path"] is JsonValue path && path.TryGetValue<string>(out var file) && !string.IsNullOrEmpty(file))
                    publish?.Invoke("capture.libraryChanged", new { reason = "saved" });
                if (data?["kind"]?.ToString() is not ("trim" or "export" or "concat" or "shrink")) BackgroundGuard.Queue(EnforceCaptureLimits);
                break;
        }
    }

    private void PublishLibraryChanged(string reason) =>
        Volatile.Read(ref _publishEvent)?.Invoke("capture.libraryChanged", new { reason });

    internal object List(string? kind, int? offset, int? limit) => _library.List(kind, offset, limit, CaptureAddon.Present);

    internal object UnseenCount(string? since) => _library.UnseenCount(since);

    internal object Reveal(string? id) => _library.Reveal(id);

    internal object Delete(string? id) => HostMode.IsDisposable
        ? new { ok = false, message = HostMode.Refusal }
        : _library.Delete(id);

    internal async Task<CaptureTrimReply> TrimAsync(string? id, CaptureCut? cut, CancellationToken ct)
    {
        if (HostMode.IsDisposable) return new(false, HostMode.Refusal);
        if (cut is not null && (cut.StartMs is not double start || cut.EndMs is not double end
            || !double.IsFinite(start) || !double.IsFinite(end) || start < 0 || end <= start
            || start != Math.Truncate(start) || end != Math.Truncate(end)))
            return new(false, "Choose a start and end inside the clip.");
        if (cut?.Preset is not (null or "discord" or "vertical" or "youtube"))
            return new(false, "Choose an MP4 preset.");
        if (cut?.Preset is not null && (Recording || GameRunning()))
            return new(false, "Finish your game or recording before exporting.");
        if (Interlocked.Exchange(ref _clipBusy, 1) != 0) return new(false, ClipBusy);
        try
        {
            ct.ThrowIfCancellationRequested();
            if (_library.Find(id) is not { } path || _library.Describe(path) is not { Kind: "clip" })
                return new(false, "This clip is no longer in Captures.");

            using var input = File.Open(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            var source = $"{id}:{input.Length}:{File.GetLastWriteTimeUtc(input.SafeFileHandle).Ticks}";
            if (cut is not null && cut.Source != source) return new(false, "The clip changed. Open Trim again.");
            if (Addon is not { } addon) return new(false, CaptureMessages.Missing);

            var args = new JsonObject { ["path"] = path };
            if (cut is null)
            {
                var info = await addon.CallAsync("trim.info", args, ct).ConfigureAwait(false);
                if (info?["durationMs"] is not JsonValue d || !d.TryGetValue<long>(out var duration) || duration <= 0
                    || info["keyframesMs"] is not JsonArray { Count: > 0 and <= 65_536 } keys)
                    return new(false, "No cut points were found in this clip.");
                return new(true, Source: source, DurationMs: duration, KeyframesMs: keys,
                    CanExport: info["canExport"]?.GetValue<bool>() == true);
            }

            args["startMs"] = cut.StartMs;
            args["endMs"] = cut.EndMs;
            args["aligned"] = true;
            if (cut.Preset is not null) args["preset"] = cut.Preset;
            var result = await addon.CallAsync(cut.Preset is null ? "trim" : "export", args, ct).ConfigureAwait(false);
            if (result?["path"] is not JsonValue value || !value.TryGetValue<string>(out var output)
                || !string.Equals(Path.GetDirectoryName(path), Path.GetDirectoryName(output), StringComparison.OrdinalIgnoreCase)
                || string.Equals(path, output, StringComparison.OrdinalIgnoreCase)
                || _library.Describe(output) is not { Kind: "clip", DurationMs: > 0 } item
                || item.Id == id || (cut.Preset == "discord" && item.SizeBytes > 10L * 1024 * 1024))
                return new(false, "Couldn't verify the copy. Check Captures before trying again.");
            return new(true, Item: item);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return new(false, "The clip is busy or unavailable. Try again when it's finished recording.");
        }
        catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            return new(false, CaptureMessages.Sentence(ex.Message));
        }
        finally { Volatile.Write(ref _clipBusy, 0); }
    }

    internal object SaveEdit(
        string? id,
        string? relPath,
        string? pngBase64,
        string? token = null,
        int? chunkIndex = null,
        int? totalChunks = null,
        string? chunkBase64 = null,
        bool cancel = false) => HostMode.IsDisposable
        ? new { ok = false, message = HostMode.Refusal }
        : _library.SaveEdit(id, relPath, pngBase64, token, chunkIndex, totalChunks, chunkBase64, cancel);

    private object StateDto()
    {
        var s = Config;
        var state = Volatile.Read(ref _lastState);
        return new
        {
            present = CaptureAddon.Present,
            running = state is not null,
            replay = s.ReplayMode != "off",
            buffering = state?["buffering"]?.GetValue<bool>() ?? false,
            replayRetainedMs = CaptureReplayBudget.RetainedMs(state),
            recording = state?["recording"]?.GetValue<bool>() ?? false,
            recordingMs = state?["recordingMs"]?.GetValue<double>() ?? 0,
            codec = state?["codec"]?.GetValue<string>(),
            encoder = state?["encoder"]?.GetValue<string>(),
            width = state?["width"]?.GetValue<double>(),
            height = state?["height"]?.GetValue<double>(),
            fps = state?["fps"]?.GetValue<double>(),
            hdr = state?["hdr"]?.GetValue<bool>() ?? false,
            error = state?["error"]?.GetValue<string>() is { Length: > 0 } problem ? CaptureMessages.Sentence(problem) : null,
            hotkeys = new
            {
                saveReplay = state?["hotkeys"]?["saveReplay"]?["ok"]?.GetValue<bool>() ?? true,
                record = state?["hotkeys"]?["record"]?["ok"]?.GetValue<bool>() ?? true,
                snip = state?["hotkeys"]?["snip"]?["ok"]?.GetValue<bool>() ?? true,
                printScreen = state?["printScreenOk"]?.GetValue<bool>() ?? true,
            },
        };
    }

    private object SettingsDto()
    {
        var microphones = CaptureMicrophones.List();
        lock (_gate)
        {
            var s = Config;
            return new
            {
                replaySeconds = s.ReplaySeconds,
                replayMode = s.ReplayMode,
                cursor = s.Cursor,
                printScreen = s.PrintScreen,
                saveReplayKeys = s.SaveReplayKeys,
                recordKeys = s.RecordKeys,
                snipKeys = s.SnipKeys,
                keepGb = s.KeepGb,
                keepDays = s.KeepDays,
                callVoices = s.CallVoices,
                microphone = _settingsService.Shared.CaptureMicrophone ?? CaptureMicrophoneOff,
                microphones = microphones.Select(device => new { id = device.Id, name = device.Name }).ToArray(),
                folder = CaptureFolder,
            };
        }
    }

    private void SaveSettings()
    {
        if (!_persistSettings) return;
        lock (_gate)
        {
            Directory.CreateDirectory(DataDir);
            AtomicFile.WriteAllText(SettingsPath, JsonSerializer.Serialize(Config, JsonOpts));
        }
    }

    internal object Status() => new
    {
        ok = true,
        present = CaptureAddon.Present,
        folder = CaptureFolder,
        state = StateDto(),
        settings = SettingsDto(),
    };

    internal async Task<object> UpdateSettingsAsync(JsonElement p)
    {
        if (p.ValueKind != JsonValueKind.Object) return new { ok = false, message = "Nothing to change." };
        if (p.TryGetProperty("microphone", out var microphone))
        {
            if (microphone.ValueKind != JsonValueKind.String || microphone.GetString() is not { Length: <= 512 } endpoint)
                return new { ok = false, message = "Choose a microphone." };
            if (!_settingsService.TrySetCaptureMicrophone(endpoint))
                return new { ok = false, message = "Could not save capture settings." };
        }
        var beforeFolder = CaptureFolder;
        string? error = null;
        lock (_gate)
        {
            var s = Config;
            foreach (var prop in p.EnumerateObject())
            {
                var v = prop.Value;
                int? n = v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out var i) ? i : null;
                switch (prop.Name)
                {
                    case "replaySeconds" when n is { } secs: s.ReplaySeconds = Math.Clamp(secs, 15, 600); break;
                    case "replayMode" when v.ValueKind == JsonValueKind.String && v.GetString() is "games" or "always" or "off": s.ReplayMode = v.GetString()!; break;
                    case "cursor" when v.ValueKind is JsonValueKind.True or JsonValueKind.False: s.Cursor = v.GetBoolean(); break;
                    case "printScreen" when v.ValueKind is JsonValueKind.True or JsonValueKind.False: s.PrintScreen = v.GetBoolean(); break;
                    case "saveReplayKeys" or "recordKeys" or "snipKeys" when v.ValueKind == JsonValueKind.String:
                        var keys = MainWindow.NormalizeCaptureKeys(v.GetString()!);
                        if (MainWindow.CaptureHotkeyProblem(keys) is { } problem) { error = problem; break; }
                        var holder = new[] { ("saveReplayKeys", "Save replay", s.SaveReplayKeys), ("recordKeys", "Record", s.RecordKeys), ("snipKeys", "Snip", s.SnipKeys) }
                            .FirstOrDefault(other => other.Item1 != prop.Name && string.Equals(MainWindow.NormalizeCaptureKeys(other.Item3), keys, StringComparison.OrdinalIgnoreCase));
                        if (holder.Item2 is { } taken) { error = "Already used for " + taken + "."; break; }
                        if (prop.Name == "saveReplayKeys") s.SaveReplayKeys = keys;
                        else if (prop.Name == "recordKeys") s.RecordKeys = keys;
                        else s.SnipKeys = keys;
                        break;
                    case "keepGb" when n is { } gb: s.KeepGb = Math.Clamp(gb, 0, 10_000); break;
                    case "keepDays" when n is { } days: s.KeepDays = Math.Clamp(days, 0, 3650); break;
                    case "callVoices" when v.ValueKind is JsonValueKind.True or JsonValueKind.False: s.CallVoices = v.GetBoolean(); break;
                    case "folder" when v.ValueKind == JsonValueKind.String:
                        var folder = v.GetString()!;
                        if (!PickedPaths.Consume(folder)) error = "Pick the folder with Change.";
                        else if (MainWindow.CaptureFolderProblem(folder) is { } folderProblem) error = folderProblem;
                        else s.Folder = Path.TrimEndingDirectorySeparator(Path.GetFullPath(folder));
                        break;
                    case "folder" when v.ValueKind == JsonValueKind.Null: s.Folder = null; break;
                }
            }
        }
        var privacyChanged = p.TryGetProperty("microphone", out _) || p.TryGetProperty("callVoices", out _);
        try
        {
            if (p.EnumerateObject().Any(prop => prop.Name != "microphone")) SaveSettings();
        }
        catch
        {
            if (privacyChanged) await PushSettingsAsync(privacyChanged).ConfigureAwait(false);
            return new { ok = false, message = "Could not save capture settings." };
        }
        if (!string.Equals(beforeFolder, CaptureFolder, StringComparison.OrdinalIgnoreCase))
            PublishLibraryChanged("folder");
        await PushSettingsAsync(privacyChanged).ConfigureAwait(false);
        BackgroundGuard.Queue(EnforceCaptureLimits);
        return new { ok = error is null, message = error, present = CaptureAddon.Present, folder = CaptureFolder, state = StateDto(), settings = SettingsDto() };
    }

    internal async Task<object> ActAsync(string? action, CancellationToken ct)
    {
        if (action == "openFolder")
        {
            try
            {
                Directory.CreateDirectory(CaptureFolder);
                Process.Start(new ProcessStartInfo("explorer.exe", "\"" + CaptureFolder + "\"") { UseShellExecute = true });
                return new { ok = true };
            }
            catch { return new { ok = false, message = "Exo couldn't open the captures folder." }; }
        }
        if (Addon is not { } addon)
            return new { ok = false, message = CaptureMessages.Missing };
        var method = action switch
        {
            "saveReplay" => "replay.save",
            "record" => "record.toggle",
            "stopRecording" => "record.stop",
            "snip" => "snip",
            "screenshot" => "screenshot",
            _ => null,
        };
        if (method is null) return new { ok = false, message = "Unknown capture action." };
        if (method == "record.stop" || method == "record.toggle" && Recording)
            return await CaptureActions.RunAsync(addon, "record.stop", ct).ConfigureAwait(false);
        var (ready, generation) = await ConfiguredAsync(addon, ct).ConfigureAwait(false);
        if (!ready) return new { ok = false, message = "Exo Capture is still starting. Try again in a moment." };
        return await CaptureActions.RunAsync(addon, method, ct, generation: generation).ConfigureAwait(false);
    }

    private void EnforceCaptureLimits()
    {
        if (HostMode.IsDisposable) return;
        int keepDays, keepGb;
        lock (_gate)
        {
            var s = Config;
            keepDays = s.KeepDays;
            keepGb = s.KeepGb;
            if (keepDays <= 0 && keepGb <= 0) return;
        }
        try
        {
            var files = new List<(string Relative, DateTime CreatedUtc, long Length)>();
            foreach (var path in EnumerateFiles())
            {
                var info = new FileInfo(path);
                if (!info.Exists) continue;
                files.Add((info.FullName, info.CreationTimeUtc, info.Length));
            }
            int removed = 0;
            var recycle = _recycleOverride ?? MainWindow.RecycleFile;
            foreach (var full in MainWindow.CapturesPastLimit(files, keepDays, keepGb, DateTime.UtcNow))
            {
                if (!recycle(full)) { AppLog.Debug("Capture limit: could not recycle a capture."); continue; }
                _library.Forget(full);
                removed++;
            }
            if (removed > 0)
            {
                AppLog.Info($"Capture storage limit moved {removed} old capture(s) to the Recycle Bin.");
                PublishLibraryChanged("retention");
            }
        }
        catch (Exception ex) { AppLog.Warn("Capture storage limit: " + ex.Message); }
    }

    private IEnumerable<string> EnumerateFiles()
    {
        var folder = CaptureFolder;
        if (!Directory.Exists(folder)) return [];
        var found = new List<string>();
        foreach (var path in Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories))
            if (Extensions.Contains(Path.GetExtension(path), StringComparer.OrdinalIgnoreCase))
                found.Add(path);
        return found;
    }

    public void Dispose()
    {
        Detach();
        try { _lifetimeCts.Cancel(); } catch { }
        lock (_gate)
        {
            if (_subscribed && _services is not null)
            {
                _subscribed = false;
                _services.Launcher.GameRunStateChanged -= OnGameRunStateChanged;
            }
        }
        var addon = Interlocked.Exchange(ref _addon, null);
        if (addon is not null)
        {
            addon.Event -= HandleAddonEvent;
            try { addon.Dispose(); } catch { }
        }
        _library.Dispose();
        _lifetimeCts.Dispose();
        _syncGate.Dispose();
    }
}
