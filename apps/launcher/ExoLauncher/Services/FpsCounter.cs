using System.Globalization;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal static class FpsItems
{
    internal const string Low = "low", FrameTime = "frametime", Pace = "pace", Upscaler = "upscaler", FrameGen = "framegen", GpuUse = "gpu", GpuTemperature = "gputemp", CpuUse = "cpu", Vram = "vram", Ram = "ram", Battery = "battery", Clock = "clock";
    private static readonly string[] Order = [Low, FrameTime, Pace, Upscaler, FrameGen, GpuUse, GpuTemperature, CpuUse, Vram, Ram, Battery, Clock];

    internal readonly record struct Sample(int? GpuUse, int? GpuTemperature, int? CpuUse, double? VramGb, double? RamGb, (string Kind, int Percent)? Battery = null);

    internal readonly record struct Tech(string? Upscaler, string? FrameGen);

    private static readonly (string File, string Family, string Label)[] Upscalers =
    [
        ("nvngx_dlss.dll", "dlss", "DLSS"),
        ("amd_fidelityfx_upscaler_dx12.dll", "fsr", "FSR"),
        ("amd_fidelityfx_dx12.dll", "fsr", "FSR"),
        ("amd_fidelityfx_vk.dll", "fsr", "FSR"),
        ("libxess.dll", "xess", "XeSS"),
        ("libxess_dx11.dll", "xess", "XeSS"),
    ];

    private static readonly (string File, string Family, string Label)[] FrameGens =
    [
        ("nvngx_dlssg.dll", "dlss", "DLSS FG"),
        ("amd_fidelityfx_framegeneration_dx12.dll", "fsr", "FSR FG"),
        ("libxess_fg.dll", "xess", "XeSS FG"),
    ];

    internal static Tech TechOf(IEnumerable<(string FileName, string? Version)> files, IReadOnlyList<string> adapters)
    {
        var found = files.ToList();
        var nvidia = adapters.Any(name => name.Contains("NVIDIA", StringComparison.OrdinalIgnoreCase));
        var amd = !nvidia && adapters.Any(name => name.Contains("Radeon", StringComparison.OrdinalIgnoreCase) || name.Contains("AMD", StringComparison.OrdinalIgnoreCase));
        var intel = !nvidia && !amd && adapters.Any(name => name.Contains("Intel", StringComparison.OrdinalIgnoreCase));
        var dlssFrameGen = adapters.Any(HasDlssFrameGen);
        string[] order = amd ? ["fsr", "xess"] : intel ? ["xess", "fsr"] : ["dlss", "fsr", "xess"];
        string? Pick((string File, string Family, string Label)[] table, bool frameGen)
        {
            foreach (var family in order)
            {
                if (frameGen && family == "dlss" && !dlssFrameGen) continue;
                foreach (var (file, owner, label) in table)
                {
                    if (owner != family) continue;
                    var hit = found.FirstOrDefault(f => string.Equals(f.FileName, file, StringComparison.OrdinalIgnoreCase));
                    if (hit.FileName is null) continue;
                    return hit.Version is { Length: > 0 } version ? label + " " + version : label;
                }
            }
            return null;
        }
        return new(Pick(Upscalers, frameGen: false), Pick(FrameGens, frameGen: true));
    }

    private static bool HasDlssFrameGen(string adapter)
    {
        if (!adapter.Contains("NVIDIA", StringComparison.OrdinalIgnoreCase) || adapter.Contains("Quadro", StringComparison.OrdinalIgnoreCase)) return false;
        if (adapter.Contains(" Ada", StringComparison.OrdinalIgnoreCase) || adapter.Contains("Blackwell", StringComparison.OrdinalIgnoreCase)) return true;
        var words = adapter.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        for (var i = 0; i + 1 < words.Length; i++)
            if (words[i].Equals("RTX", StringComparison.OrdinalIgnoreCase) && int.TryParse(words[i + 1], NumberStyles.None, CultureInfo.InvariantCulture, out var model) && model is >= 4000 and < 10000)
                return true;
        return false;
    }

    internal static List<string> Clean(IEnumerable<string>? items) => items is null ? [] : [.. Order.Where(items.Contains)];

    internal static bool NeedsGpu(IReadOnlyList<string> items) => items.Contains(GpuUse) || items.Contains(GpuTemperature) || items.Contains(Vram);

    internal static string? Text(IReadOnlyList<string> items, int fps, int? low, Sample sample, DateTime now, Tech tech = default)
    {
        var text = "";
        void Add(string item) => text += " · " + item;
        foreach (var item in items)
        {
            switch (item)
            {
                case Low when low is { } value: Add(Number(value) + " LOW"); break;
                case FrameTime when fps > 0: Add((1000.0 / fps).ToString("0.0", CultureInfo.InvariantCulture) + " MS"); break;
                case Upscaler when tech.Upscaler is { } upscaler: Add(upscaler); break;
                case FrameGen when tech.FrameGen is { } frameGen: Add(frameGen); break;
                case GpuUse when sample.GpuUse is { } value: Add(Number(value) + "% GPU"); break;
                case GpuTemperature when sample.GpuTemperature is { } value: Add(Number(value) + "°C"); break;
                case CpuUse when sample.CpuUse is { } value: Add(Number(value) + "% CPU"); break;
                case Vram when sample.VramGb is { } value: Add(value.ToString("0.0", CultureInfo.InvariantCulture) + " VRAM"); break;
                case Ram when sample.RamGb is { } value: Add(value.ToString("0.0", CultureInfo.InvariantCulture) + " RAM"); break;
                case Battery when sample.Battery is { } battery: Add(Number(battery.Percent) + "% " + battery.Kind); break;
                case Clock: Add(now.ToString("t", CultureInfo.CurrentCulture)); break;
            }
        }
        return text.Length == 0 ? null : text;
    }

    private static string Number(int value) => value.ToString(CultureInfo.InvariantCulture);
}

internal static class BuiltInFps
{
    private static readonly string[] Titles =
    [
        "valorant", "fortnite", "apex legends", "counter-strike", "call of duty", "warzone", "black ops", "modern warfare",
        "rocket league", "overwatch", "league of legends", "dota 2", "rainbow six", "destiny 2", "marvel rivals", "minecraft",
        "the finals", "pubg", "battlefield", "cyberpunk 2077", "forza horizon", "the witcher 3", "red dead redemption", "gta v",
        "grand theft auto v", "halo infinite", "sea of thieves", "world of warcraft", "path of exile", "deadlock", "street fighter 6",
        "tekken 8", "mortal kombat", "doom", "hitman", "borderlands 3", "assassin's creed", "far cry",
    ];

    internal static bool Has(GameEntry game) =>
        game.Title is { Length: > 0 } title && Titles.Any(known => title.Contains(known, StringComparison.OrdinalIgnoreCase));
}

internal interface IFpsTrace : IDisposable
{
    void Watch(IReadOnlyCollection<int> pids);
    FpsReading Read(int front, bool withLow);
    string Pace() => "";
}

internal interface IFpsSensors : IDisposable
{
    (int? Use, int? Temperature, long? MemoryBytes) Gpu(bool use, bool temperature, bool memory);
    int? CpuUse();
    double? RamGb();
    (string Kind, int Percent)? LowestBattery();
}

internal sealed class FpsSampler(IFpsSensors sensors) : IDisposable
{
    private sealed record Box((string Kind, int Percent)? Value);

    private static int s_batteryReading;
    private readonly Lock _gate = new();
    private long _batteryNext;
    private int _disposed;
    private Box? _battery;
    private Task? _batteryTask;

    internal FpsItems.Sample Read(IReadOnlyList<string> items, long now)
    {
        var gpu = FpsItems.NeedsGpu(items)
            ? sensors.Gpu(items.Contains(FpsItems.GpuUse), items.Contains(FpsItems.GpuTemperature), items.Contains(FpsItems.Vram))
            : default;
        var battery = items.Contains(FpsItems.Battery) ? Volatile.Read(ref _battery)?.Value : null;
        lock (_gate)
        {
            if (items.Contains(FpsItems.Battery) && _disposed == 0 && now >= _batteryNext
                && Volatile.Read(ref s_batteryReading) == 0 && Interlocked.CompareExchange(ref s_batteryReading, 1, 0) == 0)
            {
                _batteryNext = now + 60_000;
                _batteryTask = Task.Run(() =>
                {
                    try { Volatile.Write(ref _battery, new Box(sensors.LowestBattery())); }
                    catch (Exception ex) { AppLog.Debug("Overlay monitor battery: " + ex.Message); }
                    finally { Volatile.Write(ref s_batteryReading, 0); }
                });
            }
        }
        return new(gpu.Use, gpu.Temperature, items.Contains(FpsItems.CpuUse) ? sensors.CpuUse() : null,
            gpu.MemoryBytes / (double)(1L << 30), items.Contains(FpsItems.Ram) ? sensors.RamGb() : null, battery);
    }

    public void Dispose()
    {
        Task? task;
        lock (_gate)
        {
            if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
            task = _batteryTask;
            if (task is null || task.IsCompleted)
            {
                sensors.Dispose();
                return;
            }
        }
        _ = task.ContinueWith(_ =>
        {
            try { sensors.Dispose(); }
            catch { }
        }, CancellationToken.None, TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default);
    }
}

internal interface IFpsPlatform
{
    bool MayTrace();
    bool InPerformanceLogUsers();
    void StartStaleStop();
    bool WaitForStaleStop(TimeSpan timeout);
    string? Ask(Func<bool> current);
    void Denied(string operation) { }
    (int Pid, long Screen) Foreground();
    IFpsTrace Start();
    IDisposable EveryHalfSecond(Action tick);
    IFpsSensors Sensors();
    long Now { get; }
}

internal sealed class FpsCounter(
    Func<AppSettings> current, Action<Action<AppSettings>> save, IFpsPlatform platform,
    Action<FpsCounter.Status> state, Action<FpsCounter.Line> publish, Action rescan, Action<string>? warn = null,
    Func<GameEntry, FpsItems.Tech>? techOf = null) : IDisposable
{
    internal sealed record Status(bool On, string State, string? Message, string Position, List<string> Items, bool HideOverBuiltIn, bool NeedsPermission, string Size = "regular");
    internal sealed record Line(int? Fps, string? Extra, long Screen, string Position, bool InClips, string? Trace = null, string? Size = null);
    internal sealed record Change(bool? On = null, string? Position = null, List<string>? Items = null, bool? HideOverBuiltIn = null, string? Size = null);
    internal sealed record Game(GameEntry Entry, IReadOnlyList<int> Pids);

    private readonly Action<string> _warn = warn ?? AppLog.Warn;
    private const string WaitingMessage = "Waiting for Windows’ permission…";
    private const string AccessDeniedMessage = "Windows refused permission to count frames.";
    private const string SignOutMessage = "Sign out of Windows and back in to turn this on.";
    private const string NotPermittedMessage = "This account doesn’t have permission to count frames yet.";

    private readonly Lock _gate = new();
    private IFpsTrace? _trace;
    private IDisposable? _timer;
    private FpsSampler? _sampler;
    private string? _game, _refusal;
    private int _pid;
    private bool _disposed, _waiting, _republish, _staleWaited;
    private long _request, _nextItems, _retryAt;
    private int _retryAttempt;
    private object? _followToken;
    private IReadOnlyList<int> _tree = [];
    private List<string> _items = [];
    private string? _extra, _pace;
    private Line? _last;
    private FpsItems.Tech _tech;
    private string? _techFor;

    internal static string PositionOf(string? value) => value is "left" or "middle" ? value : "right";

    internal static string SizeOf(string? value) => value is "small" or "large" ? value : "regular";

    internal static bool ShouldSuppressOverlay(bool hideOverBuiltIn, GameEntry game, IEnumerable<string>? items) =>
        hideOverBuiltIn && BuiltInFps.Has(game) && FpsItems.Clean(items).Count == 0;

    internal static long RetryDelayMs(int error, int failureAttempt) => error == PresentTrace.AccessDenied
        ? 600_000L
        : failureAttempt switch
        {
            <= 1 => 2_000L,
            2 => 5_000L,
            3 => 15_000L,
            _ => 60_000L,
        };

    private Status Snapshot()
    {
        var s = current();
        var unpermitted = !platform.MayTrace() && _trace is null;
        var inGroup = unpermitted && platform.InPerformanceLogUsers();
        var refusal = _refusal;
        if (refusal is null && s.FpsCounter && !_waiting && unpermitted && platform.WaitForStaleStop(TimeSpan.Zero))
            refusal = inGroup ? SignOutMessage : NotPermittedMessage;
        var mode = _waiting ? "waiting" : refusal is not null ? "refused" : s.FpsCounter ? "on" : "off";
        return new(s.FpsCounter, mode, _waiting ? WaitingMessage : refusal,
            PositionOf(s.FpsCounterPosition), FpsItems.Clean(s.FpsCounterItems), s.FpsCounterHideOverBuiltIn, unpermitted && !inGroup, SizeOf(s.FpsCounterSize));
    }

    internal Status Configure(Change change)
    {
        long request;
        lock (_gate)
        {
            if (_disposed) return Snapshot();
            if (change.Position != null || change.Items != null || change.HideOverBuiltIn != null || change.Size != null)
            {
                save(s =>
                {
                    if (change.Position != null) s.FpsCounterPosition = PositionOf(change.Position);
                    if (change.Items != null) s.FpsCounterItems = FpsItems.Clean(change.Items);
                    if (change.HideOverBuiltIn is { } hide) s.FpsCounterHideOverBuiltIn = hide;
                    if (change.Size != null) s.FpsCounterSize = SizeOf(change.Size);
                });
                if (current().FpsCounter) rescan();
            }
            if (change.On is not { } on) return Snapshot();
            if (on && _waiting) return Snapshot();
            if (!on)
            {
                _request++;
                _waiting = false;
                _refusal = null;
                Stop();
                if (current().FpsCounter) save(s => s.FpsCounter = false);
                var off = Snapshot();
                state(off);
                return off;
            }
            request = ++_request;
            _waiting = false;
            _refusal = null;
            if (!current().FpsCounter) save(s => s.FpsCounter = true);
            if (_trace != null || platform.MayTrace())
            {
                rescan();
                var active = Snapshot();
                state(active);
                return active;
            }
            if (platform.InPerformanceLogUsers())
            {
                _refusal = SignOutMessage;
                var refused = Snapshot();
                state(refused);
                return refused;
            }
            _waiting = true;
            state(Snapshot());
        }

        string? refusal;
        try { refusal = platform.Ask(() => Volatile.Read(ref _request) == request); }
        catch (Exception ex)
        {
            _warn($"Overlay monitor: Ask {ex.GetType().Name} returned {ex.HResult}.");
            refusal = "Windows couldn’t grant permission to count frames.";
        }
        lock (_gate)
        {
            if (_disposed || request != _request) return Snapshot();
            _waiting = false;
            if (refusal != null)
            {
                Stop();
                _refusal = refusal;
            }
            else
            {
                _refusal = null;
                rescan();
            }
            var result = Snapshot();
            state(result);
            return result;
        }
    }

    internal void Follow(IReadOnlyList<Game> games)
    {
        lock (_gate)
        {
            var s = current();
            if (_disposed || !s.FpsCounter || games.Count == 0 || _waiting || _refusal != null)
            {
                Stop();
                return;
            }
            var front = platform.Foreground().Pid;
            if (front <= 0)
            {
                Stop();
                return;
            }
            var game = games.FirstOrDefault(g => g.Pids.Contains(front));
            if (game is null || ShouldSuppressOverlay(s.FpsCounterHideOverBuiltIn, game.Entry, s.FpsCounterItems))
            {
                Stop();
                return;
            }
            if (_game != game.Entry.Id || _pid != front) Stop();
            _game = game.Entry.Id;
            _pid = front;
            _tree = game.Pids;
            var items = FpsItems.Clean(s.FpsCounterItems);
            if (!_items.SequenceEqual(items))
            {
                ResetItems();
                _items = items;
            }
            if (techOf is not null && _techFor != game.Entry.Id && (items.Contains(FpsItems.Upscaler) || items.Contains(FpsItems.FrameGen)))
                ReadTech(game.Entry);
            var token = _followToken ??= new object();
            _timer ??= platform.EveryHalfSecond(() => Tick(token));
            if (_trace is null)
            {
                if (platform.Now < _retryAt) return;
                if (!TryStart()) return;
                return;
            }
            try { _trace.Watch(_tree); }
            catch (Exception ex) { Failed(ex, "provider enable"); }
        }
    }

    private void ReadTech(GameEntry entry)
    {
        _techFor = entry.Id;
        _tech = default;
        _ = Task.Run(() =>
        {
            FpsItems.Tech found;
            try { found = techOf!(entry); }
            catch (Exception ex)
            {
                _warn($"Overlay monitor: upscaler read {ex.GetType().Name}.");
                return;
            }
            lock (_gate)
            {
                if (_disposed || _techFor != entry.Id) return;
                _tech = found;
                _nextItems = 0;
            }
        });
    }

    private void WaitForStaleStop()
    {
        if (_staleWaited) return;
        _staleWaited = true;
        platform.WaitForStaleStop(TimeSpan.FromSeconds(2));
    }

    private bool TryStart()
    {
        WaitForStaleStop();
        var operation = "real start";
        try
        {
            var trace = platform.Start();
            _trace = trace;
            operation = "provider enable";
            try { trace.Watch(_tree); }
            catch
            {
                _trace = null;
                try { trace.Dispose(); } catch { }
                _timer?.Dispose();
                _timer = null;
                _followToken = null;
                throw;
            }
            _retryAttempt = 0;
            _retryAt = 0;
            return true;
        }
        catch (Exception ex)
        {
            Failed(ex, operation);
            return false;
        }
    }

    private void Refused(string sentence)
    {
        Stop();
        _refusal = sentence;
        var result = Snapshot();
        state(result);
    }

    private void Tick(object token)
    {
        lock (_gate)
        {
            if (!ReferenceEquals(_followToken, token)) return;
            try
            {
                var s = current();
                var (pid, screen) = platform.Foreground();
                if (!s.FpsCounter || pid != _pid || screen == 0)
                {
                    Stop();
                    if (s.FpsCounter) rescan();
                    return;
                }
                if (_trace is null)
                {
                    if (platform.Now < _retryAt) return;
                    if (!TryStart()) return;
                }
                var now = platform.Now;
                var sample = _items.Count != 0 && now >= _nextItems;
                var reading = _trace!.Read(pid, sample && _items.Contains(FpsItems.Low));
                if (!reading.Seen && _last is null) return;
                if (sample)
                {
                    _nextItems = now + 1000;
                    var sensors = _items.Any(i => i is not (FpsItems.FrameTime or FpsItems.Low or FpsItems.Pace or FpsItems.Clock or FpsItems.Upscaler or FpsItems.FrameGen));
                    var values = sensors ? (_sampler ??= new FpsSampler(platform.Sensors())).Read(_items, now) : default;
                    _extra = FpsItems.Text(_items, reading.Fps, reading.Fps > 0 ? reading.Low : null, values, DateTime.Now, _techFor == _game ? _tech : default);
                }
                if (_items.Contains(FpsItems.Pace))
                {
                    _pace ??= new string('0', FpsWindow.PaceMarks);
                    if (_trace.Pace() is { Length: > 0 } marks) _pace = (_pace + marks)[^FpsWindow.PaceMarks..];
                }
                var size = SizeOf(s.FpsCounterSize);
                var line = new Line(reading.Fps, _extra, screen, PositionOf(s.FpsCounterPosition), s.AchievementInClips, _pace, size == "regular" ? null : size);
                if (line == _last && !_republish) return;
                _republish = false;
                _last = line;
                publish(line);
            }
            catch (Exception ex) { Failed(ex, "update"); }
        }
    }

    private void Failed(Exception error, string operation)
    {
        if (error is PresentTrace.TraceError traceError) operation = traceError.Operation;
        var code = error is System.ComponentModel.Win32Exception native ? native.NativeErrorCode : error.HResult;
        _warn($"Overlay monitor: {operation} returned {code}.");
        if (error is PresentTrace.TraceError { NativeErrorCode: PresentTrace.AccessDenied })
        {
            platform.Denied(operation);
            Refused(AccessDeniedMessage);
            return;
        }
        try { _trace?.Dispose(); } catch { }
        _trace = null;
        _retryAttempt++;
        _retryAt = platform.Now + RetryDelayMs(0, _retryAttempt);
    }

    internal void Refresh()
    {
        lock (_gate) _republish = true;
    }

    private void ResetItems()
    {
        _sampler?.Dispose();
        _sampler = null;
        _extra = null;
        _pace = null;
        _nextItems = 0;
        _items = [];
    }

    private void Stop()
    {
        _timer?.Dispose();
        _timer = null;
        _followToken = null;
        if (_last != null) publish(new(null, null, 0, "right", false));
        _last = null;
        ResetItems();
        _trace?.Dispose();
        _trace = null;
        _game = null;
        _pid = 0;
        _tree = [];
        _retryAttempt = 0;
        _retryAt = 0;
    }

    public void Dispose()
    {
        lock (_gate)
        {
            _disposed = true;
            _request++;
            Stop();
        }
    }
}
