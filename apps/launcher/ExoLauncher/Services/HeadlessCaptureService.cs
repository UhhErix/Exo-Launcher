using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

internal sealed class HeadlessCaptureService : IDisposable
{
    private static readonly string[] Extensions = [".mp4", ".png", ".gif", ".webm"];
    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        WriteIndented = true,
    };

    private readonly AppServices _services;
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
    {
        _services = services;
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

    internal bool IsCaptureBusy =>
        Volatile.Read(ref _lastState)?["recording"]?.GetValue<bool>() == true;

    internal void Prewarm()
    {
        if (HostMode.IsDisposable || Addon is not { } addon) return;
        addon.Start();
        _ = Task.Run(EnforceCaptureLimits);
    }

    internal void MicChanged()
    {
        if (_addon is not null) _ = ConfigureAsync();
    }

    private CaptureAddon? Addon
    {
        get
        {
            if (_addon is not null || !CaptureAddon.Present) return _addon;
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
                        DriverInstallSignal.Changed += OnDriverInstallChanged;
                        _services.Launcher.GameRunStateChanged += OnGameRunStateChanged;
                    }
                }
                return _addon;
            }
        }
    }

    private void OnDriverInstallChanged(DriverInstallSignal.Step step)
    {
        if (_addon is not { } addon) return;
        if (step.Phase is "installing" or "reloading") addon.Suspend();
        else if (step.Phase is "done" or "failed") addon.Resume();
    }

    private void OnGameRunStateChanged(string gameId, GameRunState state)
    {
        _ = Task.Run(() => SyncGameAsync());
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
                ["printScreen"] = s.PrintScreen,
                ["callVoices"] = s.CallVoices,
                ["mic"] = _services.Settings.Shared.DiscordInputDevice ?? "",
                ["cleanClips"] = DiscordClient.Voice.RecordedVoice.CanCleanLater,
                ["font"] = MainWindow.CaptureFont(),
                ["hotkeys"] = new JsonObject { ["saveReplay"] = s.SaveReplayKeys, ["record"] = s.RecordKeys, ["snip"] = s.SnipKeys },
            };
            if (replay.MaxBytes is long bytes) parameters["replayMaxBytes"] = bytes;
            return parameters;
        }
    }

    private async Task ConfigureAsync(bool retry = false)
    {
        if (HostMode.IsDisposable || Addon is not { } addon || _lifetimeCts.IsCancellationRequested) return;
        var generation = addon.ReadyGeneration;
        if (generation is null) { addon.Start(); return; }
        var attemptAgain = false;
        await _syncGate.WaitAsync().ConfigureAwait(false);
        try
        {
            if (addon.ReadyGeneration != generation) return;
            await addon.CallAsync("configure", CaptureParameters(addon.SupportsReplayBudget), _lifetimeCts.Token, generation, applyState: true).ConfigureAwait(false);
            if (addon.ReadyGeneration != generation) return;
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
            catch (OperationCanceledException) { return; }
            if (addon.ReadyGeneration == generation && !_lifetimeCts.IsCancellationRequested)
                await ConfigureAsync().ConfigureAwait(false);
        }
        else await SyncGameAsync().ConfigureAwait(false);
    }

    private async Task SyncGameAsync(bool retry = true)
    {
        if (_addon is not { } addon || _lifetimeCts.IsCancellationRequested) return;
        var attemptAgain = false;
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

            if (addon.ReadyGeneration is not long generation || Volatile.Read(ref _configuredGeneration) != generation
                || !_target.Begin(generation, id)) return;
            var target = id is null ? new JsonObject() : new JsonObject
            {
                ["id"] = id,
                ["title"] = game!.Title,
                ["folder"] = game.Path,
                ["hook"] = AntiCheatCheck.Allows(game, AntiCheatCheck.Cached(game), AntiCheatCheck.Change.InjectedHook),
            };
            await addon.CallAsync("game", target, _lifetimeCts.Token, generation).ConfigureAwait(false);
            _target.Acknowledge(generation, id);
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
            catch (OperationCanceledException) { return; }
            await SyncGameAsync(retry: false).ConfigureAwait(false);
        }
    }

    internal void HandleAddonEvent(string name, JsonNode? data)
    {
        var publish = Volatile.Read(ref _publishEvent);
        switch (name)
        {
            case "ready":
                Volatile.Write(ref _lastState, data);
                publish?.Invoke("capture.state", StateDto());
                _ = ConfigureAsync(retry: true);
                break;
            case "state":
                Volatile.Write(ref _lastState, data);
                publish?.Invoke("capture.state", StateDto());
                break;
            case "exited":
            case "failed":
                Volatile.Write(ref _lastState, null);
                publish?.Invoke("capture.state", StateDto());
                break;
            case "saved":
                if (data?["path"]?.GetValue<string>() is not { } path) return;
                var nameOfFile = Path.GetFileNameWithoutExtension(path);
                _ = Task.Run(EnforceCaptureLimits);
                publish?.Invoke("capture.saved", new { name = string.IsNullOrWhiteSpace(nameOfFile) ? "capture" : nameOfFile });
                break;
        }
    }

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
            recording = state?["recording"]?.GetValue<bool>() ?? false,
            recordingMs = state?["recordingMs"]?.GetValue<double>() ?? 0,
            codec = state?["codec"]?.GetValue<string>(),
            encoder = state?["encoder"]?.GetValue<string>(),
            width = state?["width"]?.GetValue<double>(),
            height = state?["height"]?.GetValue<double>(),
            fps = state?["fps"]?.GetValue<double>(),
            hdr = state?["hdr"]?.GetValue<bool>() ?? false,
            error = state?["error"]?.GetValue<string>(),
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
                folder = CaptureFolder,
            };
        }
    }

    private void SaveSettings()
    {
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
                        var keys = v.GetString()!.Trim();
                        if (MainWindow.CaptureHotkeyProblem(keys) is { } problem) { error = problem; break; }
                        var holder = new[] { ("saveReplayKeys", "Save replay", s.SaveReplayKeys), ("recordKeys", "Record", s.RecordKeys), ("snipKeys", "Snip", s.SnipKeys) }
                            .FirstOrDefault(other => other.Item1 != prop.Name && string.Equals(other.Item3, keys, StringComparison.OrdinalIgnoreCase));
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
        try { SaveSettings(); }
        catch { return new { ok = false, message = "Could not save capture settings." }; }
        await ConfigureAsync().ConfigureAwait(false);
        _ = Task.Run(EnforceCaptureLimits);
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
            catch { return new { ok = false, message = "Could not open captures folder." }; }
        }
        if (Addon is not { } addon)
            return new { ok = false, message = "Exo Capture is not installed." };
        var method = action switch
        {
            "saveReplay" => "replay.save",
            "record" => "record.toggle",
            "snip" => "snip",
            "screenshot" => "screenshot",
            _ => null,
        };
        if (method is null) return new { ok = false, message = "Unknown capture action." };
        try
        {
            if (method == "snip") addon.AllowForeground();
            await addon.CallAsync(method, new JsonObject(), ct, applyState: true).ConfigureAwait(false);
            return new { ok = true };
        }
        catch (Exception ex) { return new { ok = false, message = ex.Message }; }
    }

    internal void EnforceCaptureLimits()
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
            var paths = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            foreach (var path in EnumerateFiles())
            {
                var info = new FileInfo(path);
                if (!info.Exists) continue;
                files.Add((info.Name, info.CreationTimeUtc, info.Length));
                paths[info.Name] = info.FullName;
            }
            int removed = 0;
            foreach (var relative in MainWindow.CapturesPastLimit(files, keepDays, keepGb, DateTime.UtcNow))
            {
                if (!MainWindow.RecycleFile(paths[relative])) { AppLog.Debug("Capture limit: could not recycle a capture."); continue; }
                removed++;
            }
            if (removed > 0) AppLog.Info($"Capture storage limit moved {removed} old capture(s) to the Recycle Bin.");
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
            if (_subscribed)
            {
                _subscribed = false;
                DriverInstallSignal.Changed -= OnDriverInstallChanged;
                _services.Launcher.GameRunStateChanged -= OnGameRunStateChanged;
            }
        }
        var addon = Interlocked.Exchange(ref _addon, null);
        if (addon is not null)
        {
            addon.Event -= HandleAddonEvent;
            try { addon.Dispose(); } catch { }
        }
        _lifetimeCts.Dispose();
        _syncGate.Dispose();
    }
}
