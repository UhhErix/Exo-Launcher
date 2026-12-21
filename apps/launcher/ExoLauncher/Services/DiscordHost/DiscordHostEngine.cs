using System.Diagnostics;

namespace ExoLauncher.Services.DiscordHost;

internal sealed record DiscordHostSettings(bool Enabled, DiscordEmbedMode Mode, string? AppPath)
{
    internal static DiscordHostSettings Default { get; } = new(true, DiscordEmbedMode.Overlay, null);
}

internal sealed record DiscordHostStatus(
    bool Enabled,
    string Mode,
    string Phase,
    string? AppPath,
    bool AppFound,
    bool Running,
    string Origin,
    bool Shown,
    bool Busy,
    bool Throttled,
    string Policy,
    int CaptionRows,
    int Pid,
    long Hwnd,
    string? Message,
    int[]? Pids = null,
    long CallStartedMs = 0,
    long CallRevision = 0);

internal sealed partial class DiscordHostEngine : IDisposable
{
    private const uint WmAppWake = 0x8000 + 0x51;
    private const uint WmAppQuit = 0x8000 + 0x52;
    private const uint TimerTick = 1;
    private const uint TimerAudio = 2;
    private const int TickMs = 100;
    private const int AudioMs = 2000;
    private const int ContainerWaitMs = 4000;
    private const int ReleaseMs = 2000;
    private const int RestoreRetries = 3;
    private const double DiscoveryRetrySeconds = 2;

    private readonly Action<string> _log;
    private readonly Func<bool> _gameRunning;
    private readonly string? _custodianExe;
    private readonly Func<IReadOnlyList<GuestWindowInfo>>? _isolatedWindows;
    private readonly Func<nint, int> _windowDpi;
    private readonly Func<GuestProcessIdentity, bool, bool> _setProcessThrottled;
    private readonly Action<string> _writeDisarmMarker;
    private readonly DiscordHostPolicy _policy = new();
    private TaskCompletionSource? _starting;
    private DiscordHostSettings? _pendingSettings;
    internal Action? JoinedAttemptForTests { get; set; }
    internal Action? BeforeStartForTests { get; set; }
    internal Action? BeforeCleanupEndsForTests { get; set; }
    internal Action<Action>? PumpForTests { get; set; }
    internal Action<DiscordHostSettings>? ApplySettingsForTests { get; set; }
    private readonly object _gate = new();
    private readonly Queue<Action> _work = new();
    private readonly Lock _statusGate = new();

    private Thread? _thread;
    internal Action? BeforeThreadSetupForTests { get; set; }
    internal bool ThreadAliveForTests => _thread is { IsAlive: true };
    internal void AttachThreadForTests(Thread thread) => _thread = thread;
    private uint _threadId;
    private nint _messageWindow;
    private nint _container;
    private bool _containerInCustodian;
    private nint _uiHwnd;
    private long _exitStarted;
    private int _uiQuitting;
    private volatile DiscordHostStatus _status =
        new(true, "overlay", "finding", null, false, false, "user", false, false, false, "normal", 0, 0, 0, null);

    private DiscordHostSettings _settings = DiscordHostSettings.Default with { Enabled = false };
    private DiscordHostPhase _phase = DiscordHostPhase.Finding;
    private string? _message;
    private nint _guest;
    private int _guestPid;
    private long _guestCreated;
    private string _guestImage = string.Empty;
    private GuestWindowState? _saved;
    private GuestOrigin _origin = GuestOrigin.UserStarted;
    private Process? _launched;
    private GuestProcessIdentity _launchIdentity;
    private bool _standInQuit;
    private bool _restoreHidden;
    private bool _guestIsPhoenix;
    private bool _startedHidden;
    private readonly string? _ownedMarker;
    private double _launchedAt;
    private double _lastEntryDiscovery = double.NegativeInfinity;
    private int _captionRows;
    private int _captionDpi;
    private bool _shown;
    private int _contentX, _contentY, _contentW, _contentH;
    private bool _uiRectKnown;
    private GuestWindow.Rect _uiRectAtPresent;
    internal event Action<long, long>? CallChanged;
    private readonly DiscordCallTracker _call = new();
    private AudioBusyState _audioState = AudioBusyState.Unknown;
    private bool Busy => _audioState != AudioBusyState.Idle;
    private readonly HashSet<GuestProcessIdentity> _throttled = [];
    private readonly HashSet<GuestProcessIdentity> _restorePending = [];
    private readonly HashSet<GuestProcessIdentity> _powerErrors = [];
    private readonly HashSet<GuestProcessIdentity> _guardedProcesses = [];
    private GuestProcessIdentity[] _guestProcesses = [];
    private bool _custodianArmed;
    private double _presentedAt;
    private bool _reportedOpenMs;
    private Process? _custodian;
    private string? _custodianStatePath;
    private nint[] _zHooks = [];
    private GuestWindow.WinEventProc? _onZEvent;

    internal DiscordHostEngine(Action<string> log, Func<bool> gameRunning,
        Func<IReadOnlyList<GuestWindowInfo>>? isolatedWindows = null,
        Func<nint, int>? windowDpi = null, Func<GuestProcessIdentity, bool, bool>? setProcessThrottled = null,
        Action<string>? writeDisarmMarker = null, string? ownedMarker = null)
    {
        _log = log;
        _ownedMarker = ownedMarker;
        _gameRunning = gameRunning;
        _isolatedWindows = isolatedWindows;
        _windowDpi = windowDpi ?? (hwnd => (int)GuestWindow.GetDpiForWindow(hwnd));
        _setProcessThrottled = setProcessThrottled ?? GuestWindow.SetProcessThrottled;
        _writeDisarmMarker = writeDisarmMarker ?? (path => File.WriteAllText(path, "done"));
        _custodianExe = LocateCustodian();
        _launchIdentity = RememberedLaunch();
    }

    private static string? LocateCustodian()
    {
        var own = Environment.ProcessPath;
        if (own is not null && string.Equals(Path.GetFileNameWithoutExtension(own), "ExoLauncher", StringComparison.OrdinalIgnoreCase))
            return own;
        var beside = Path.Combine(AppContext.BaseDirectory, "ExoLauncher.exe");
        return File.Exists(beside) ? beside : null;
    }

    internal DiscordHostStatus Status
    {
        get
        {
            lock (_statusGate) return _status;
        }
    }

    internal nint ContainerHwnd => _container;

    internal void Start()
    {
        TaskCompletionSource ready;
        Thread? start = null;
        lock (_gate)
        {
            if (Ending) return;
            if (_starting is null)
            {
                ready = new(TaskCreationOptions.RunContinuationsAsynchronously);
                start = new Thread(() => BackgroundGuard.Run(() => ThreadMain(ready)))
                {
                    IsBackground = true,
                    Name = "exo-discord-host",
                };
                start.SetApartmentState(ApartmentState.STA);
                _thread = start;
                _starting = ready;
            }
            else ready = _starting;
        }
        if (start is not null)
        {
            try
            {
                BeforeStartForTests?.Invoke();
                lock (_gate)
                {
                    if (Ending) FinishAttempt(ready);
                    else start.Start();
                }
            }
            catch
            {
                FinishAttempt(ready);
                throw;
            }
        }
        else JoinedAttemptForTests?.Invoke();
        ready.Task.Wait(TimeSpan.FromSeconds(5));
    }

    private void FinishAttempt(TaskCompletionSource ready)
    {
        lock (_gate)
        {
            _work.Clear();
            _pendingSettings = null;
            _threadId = 0;
            _thread = null;
            _starting = null;
            ready.TrySetResult();
        }
    }

    internal void Configure(DiscordHostSettings settings)
    {
        lock (_gate)
        {
            if (Ending || _thread is null) return;
            var queued = _pendingSettings is not null;
            _pendingSettings = settings;
            if (!queued) Post(ApplyLatest);
        }
    }

    private void ApplyLatest()
    {
        DiscordHostSettings settings;
        lock (_gate)
        {
            if (Ending || _pendingSettings is not { } latest) return;
            settings = latest;
            _pendingSettings = null;
        }
        if (ApplySettingsForTests is { } apply)
        {
            apply(settings);
            return;
        }
        var was = _settings;
        _settings = settings;
        if (!settings.Enabled)
        {
            if (was.Enabled)
            {
                var started = _origin == GuestOrigin.ExoStarted;
                Release("the feature is off", visible: started ? true : null);
                if (started)
                {
                    ForgetLaunch();
                    _launchIdentity = default;
                }
            }
            _phase = DiscordHostPhase.Off;
            Publish();
            return;
        }
        if (!was.Enabled || !string.Equals(was.AppPath, settings.AppPath, StringComparison.OrdinalIgnoreCase))
        {
            FindAndStart();
        }
        else if (was.Mode != settings.Mode && _saved is not null && _guest != 0)
        {
            Reapply();
        }
        Publish();
    }

    internal void HostExistingWindow(nint hwnd, int pid, GuestOrigin origin = GuestOrigin.UserStarted) =>
        Post(() => Attach(hwnd, pid, origin));

    internal void WatchUiProcess(Process process)
    {
        int handled = 0;
        void Exited(object? sender, EventArgs args)
        {
            if (Interlocked.Exchange(ref handled, 1) != 0) return;
            var clean = false;
            try { clean = DiscordHostService.CleanUiQuit(UiQuittingRequested, process.ExitCode); }
            catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception)
            {
                _log($"discord-host: could not read interface exit code: {ex.Message}");
            }
            if (clean)
            {
                _log("discord-host: the interface quit cleanly; quitting with it");
                ExoExit();
                return;
            }
            _log("discord-host: the interface process ended; giving the guest back");
            UiGone();
        }
        try
        {
            process.Exited += (s, e) => BackgroundGuard.Run(() => Exited(s, e));
            process.EnableRaisingEvents = true;
            if (process.HasExited) BackgroundGuard.Run(() => Exited(process, EventArgs.Empty));
        }
        catch (Exception ex)
        {
            _log($"discord-host: could not watch the interface: {ex.Message}");
        }
    }

    internal void UiQuitting() => Volatile.Write(ref _uiQuitting, 1);

    internal void Present(int x, int y, int w, int h, nint uiHwnd) => Post(() =>
    {
        _contentX = x;
        _contentY = y;
        _contentW = Math.Max(1, w);
        _contentH = Math.Max(1, h);
        var wasShown = _shown;
        if (uiHwnd != 0 && uiHwnd != _uiHwnd)
        {
            _uiHwnd = uiHwnd;
            _uiRectKnown = false;
            RemoveZHooks();
            InstallZHooks();
        }
        _uiRectKnown = _uiHwnd != 0 && GuestWindow.GetWindowRect(_uiHwnd, out _uiRectAtPresent);
        _shown = true;
        if (_guest != 0 && (!wasShown || !GuestWindow.IsWindowVisible(_guest)) && !ExoHidden())
            ShowGuest();
        else
        {
            ApplyBounds();
            RaiseAboveUi();
        }
    });

    internal void Hide() => Post(() =>
    {
        _shown = false;
        HideGuest();
    });

    internal void Open() => Post(() =>
    {
        if (_phase is DiscordHostPhase.GuestQuit or DiscordHostPhase.NotInstalled or DiscordHostPhase.Failed or DiscordHostPhase.Off)
            FindAndStart();
    });

    internal void DiscoverOnEntry() => Post(() =>
    {
        if (!_settings.Enabled || _phase is not (DiscordHostPhase.NotInstalled or DiscordHostPhase.Failed))
            return;
        var now = Now();
        if (now - _lastEntryDiscovery < DiscoveryRetrySeconds)
            return;
        _lastEntryDiscovery = now;
        FindAndStart();
    });

    internal void ExoExit() => End("Exo exited", quitOwnedGuest: true);

    internal void UiGone() => End("Exo's interface went away");

    internal void UiRestarting()
    {
        Volatile.Write(ref _uiQuitting, 0);
        Post(() =>
        {
            RemoveZHooks();
            _uiHwnd = 0;
            _uiRectKnown = false;
            _shown = false;
            if (_phase is DiscordHostPhase.Ready or DiscordHostPhase.Starting)
            {
                Release("Exo's interface is restarting");
                _phase = DiscordHostPhase.NotInstalled;
            }
            Publish();
        });
    }

    internal bool UiQuittingRequested => Volatile.Read(ref _uiQuitting) != 0;

    public void Dispose()
    {
        End("the host is shutting down");
    }

    private bool Ending => Volatile.Read(ref _exitStarted) != 0;

    private TimeSpan ReleaseTimeLeft()
    {
        var started = Volatile.Read(ref _exitStarted);
        return started == 0 ? TimeSpan.FromMilliseconds(ReleaseMs)
            : TimeSpan.FromMilliseconds(ReleaseMs) - Stopwatch.GetElapsedTime(started);
    }

    private void End(string reason, bool quitOwnedGuest = false)
    {
        bool first;
        lock (_gate) first = Interlocked.CompareExchange(ref _exitStarted, Stopwatch.GetTimestamp(), 0) == 0;
        if (first)
        {
            Post(() =>
            {
                try
                {
                    if (ReleaseTimeLeft() <= TimeSpan.Zero)
                        return;
                    if (_guest != 0 && quitOwnedGuest && _origin == GuestOrigin.ExoStarted)
                        QuitGuest();
                    else
                        Release(reason);
                }
                finally
                {
                    Shutdown();
                }
            }, shutdown: true);
        }
        var thread = _thread;
        var remaining = ReleaseTimeLeft();
        if (thread is { IsAlive: true } && thread != Thread.CurrentThread && remaining > TimeSpan.Zero &&
            !thread.Join(remaining) && first)
            _log("discord-host: release timed out; leaving crash recovery armed");
    }

    private void Post(Action action, bool shutdown = false)
    {
        lock (_gate)
        {
            if (_thread is null || Ending && !shutdown) return;
            _work.Enqueue(action);
        }
        if (_threadId != 0)
            GuestWindow.PostThreadMessageW(_threadId, WmAppWake, 0, 0);
    }

    private void DrainWork()
    {
        while (true)
        {
            Action next;
            lock (_gate)
            {
                if (_work.Count == 0) return;
                next = _work.Dequeue();
            }
            BackgroundGuard.Run(next);
            if (_messageWindow == 0 && PumpForTests is null) return;
        }
    }

    private void ThreadMain(TaskCompletionSource ready)
    {
        var setupComplete = false;
        var coInitialized = false;
        try
        {
            BeforeThreadSetupForTests?.Invoke();
            if (PumpForTests is { } pump)
            {
                setupComplete = true;
                ready.TrySetResult();
                pump(DrainWork);
                return;
            }
            GuestWindow.CoInitialize();
            coInitialized = true;
            _threadId = GuestWindow.GetCurrentThreadId();
            _messageWindow = GuestWindow.CreateMessageWindow();
            if (_messageWindow == 0) throw new InvalidOperationException("Discord host message window could not be created.");
            GuestWindow.SetTimer(_messageWindow, TimerTick, TickMs);
            GuestWindow.SetTimer(_messageWindow, TimerAudio, AudioMs);
            setupComplete = true;
            ready.TrySetResult();
            GuestWindow.PostThreadMessageW(_threadId, WmAppWake, 0, 0);
            while (GuestWindow.PumpMessage(_messageWindow, out var message))
            {
                if (message == WmAppWake)
                {
                    DrainWork();
                    if (_messageWindow == 0) return;
                    continue;
                }
                if (message == GuestWindow.WmTimer)
                {
                    var timer = GuestWindow.TimerId();
                    try
                    {
                        if (timer == TimerTick)
                            Tick();
                        else if (timer == TimerAudio)
                            ReadAudio();
                    }
                    catch (Exception ex)
                    {
                        _log($"discord-host: tick: {ex.GetType().Name}: {ex.Message}");
                    }
                }
            }
        }
        finally
        {
            try
            {
                if (!setupComplete)
                {
                    _phase = DiscordHostPhase.Failed;
                    _message = "Discord host could not start.";
                    BackgroundGuard.Run(Publish);
                }
                if (_messageWindow != 0) BackgroundGuard.Run(Shutdown);
                BackgroundGuard.Run(() => _launched?.Dispose());
                BackgroundGuard.Run(RemoveZHooks);
                if (coInitialized) GuestWindow.CoUninitialize();
                BeforeCleanupEndsForTests?.Invoke();
            }
            finally { FinishAttempt(ready); }
        }
    }

    private void Shutdown()
    {
        if (!_custodianArmed || ReleaseTimeLeft() > TimeSpan.Zero)
            StopCustodian();
        if (_messageWindow != 0)
        {
            GuestWindow.KillTimer(_messageWindow, TimerTick);
            GuestWindow.KillTimer(_messageWindow, TimerAudio);
            GuestWindow.DestroyWindow(_messageWindow);
            _messageWindow = 0;
        }
        GuestWindow.PostThreadMessageW(_threadId, WmAppQuit, 0, 0);
    }

    private void FindAndStart()
    {
        if (!_settings.Enabled)
        {
            _phase = DiscordHostPhase.Off;
            Publish();
            return;
        }
        if (ExoLauncher.Helpers.HostMode.IsDisposable && !OnlyChosen() && _isolatedWindows is null)
        {
            _phase = DiscordHostPhase.Off;
            _message = ExoLauncher.Helpers.HostMode.Refusal;
            Publish();
            return;
        }
        if (_guest != 0)
        {
            var requested = _shown;
            Release("the configured app changed");
            _shown = requested;
        }
        var onlyChosen = OnlyChosen();
        var localAppData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var isolated = _isolatedWindows?.Invoke();
        var windows = ShownWindows(isolated, onlyChosen);
        var pick = DiscordGuestDiscovery.Decide(windows, onlyChosen || _isolatedWindows is not null ? null : localAppData, _settings.AppPath);
        if (pick is null)
        {
            _phase = DiscordHostPhase.NotInstalled;
            _message = null;
            Publish();
            return;
        }

        if (pick.IsRunning)
        {
            _restoreHidden = false;
            Attach(pick.Window, pick.Pid, OriginOf(pick.Pid));
            return;
        }

        if (HiddenGuest(isolated, onlyChosen) is { } hidden)
        {
            _restoreHidden = false;
            Attach(hidden.Hwnd, hidden.Pid, OriginOf(hidden.Pid));
            return;
        }

        if (!File.Exists(pick.ExePath))
        {
            _phase = DiscordHostPhase.NotInstalled;
            Publish();
            return;
        }

        try
        {
            _launched?.Dispose();
            var start = new ProcessStartInfo(pick.ExePath)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                WorkingDirectory = Path.GetDirectoryName(pick.ExePath) ?? AppContext.BaseDirectory,
            };
            _startedHidden = StartsHidden(pick.ExePath);
            if (_startedHidden)
                start.ArgumentList.Add("--start-minimized");
            _launched = Process.Start(start);
            _launchIdentity = _launched is null
                ? default
                : new(_launched.Id, _launched.StartTime.ToFileTimeUtc());
            if (_launched is not null)
                RememberLaunch(_launched.Id);
            _standInQuit = onlyChosen && string.Equals(Path.GetFileName(pick.ExePath),
                "exo-discord-standin.exe", StringComparison.OrdinalIgnoreCase);
            _launchedAt = Now();
            _origin = GuestOrigin.UserStarted;
            _phase = DiscordHostPhase.Starting;
            _message = null;
            _log($"discord-host: started {pick.ExePath}{(_startedHidden ? " in its tray" : "")} (pid {_launched?.Id})");
        }
        catch (Exception ex)
        {
            _phase = DiscordHostPhase.Failed;
            _message = ex.Message;
            _log($"discord-host: could not start {pick.ExePath}: {ex.Message}");
        }
        Publish();
    }

    private static bool OnlyChosen() =>
        Environment.GetEnvironmentVariable("EXO_DISCORD_HOST_ONLY_CHOSEN") == "1";

    private static List<GuestWindowInfo> ShownWindows(IReadOnlyList<GuestWindowInfo>? isolated, bool onlyChosen) =>
        isolated is not null ? [.. isolated.Where(window => GuestWindow.IsWindowVisible(window.Hwnd))]
        : onlyChosen ? [] : GuestWindow.VisibleTopLevel();

    private static GuestWindowInfo? HiddenGuest(IReadOnlyList<GuestWindowInfo>? isolated, bool onlyChosen) =>
        DiscordGuestDiscovery.MainWindow(isolated is not null
            ? isolated.Where(window => !GuestWindow.IsWindowVisible(window.Hwnd))
            : onlyChosen ? [] : GuestWindow.HiddenTopLevel(DiscordGuestDiscovery.PhoenixWindowClass));

    private GuestOrigin OriginOf(int pid) => LaunchedByExo(pid) ? GuestOrigin.ExoStarted : GuestOrigin.UserStarted;

    internal static bool StartsHidden(string exe) =>
        !string.IsNullOrWhiteSpace(exe) && PhoenixImages.Contains(Path.GetFileName(exe), StringComparer.OrdinalIgnoreCase) &&
        Path.GetFileName(Path.GetDirectoryName(exe))?.StartsWith("phoenix-", StringComparison.OrdinalIgnoreCase) == true;

    private GuestProcessIdentity RememberedLaunch()
    {
        if (_ownedMarker is null)
            return default;
        try
        {
            if (!File.Exists(_ownedMarker))
                return default;
            var parts = File.ReadAllText(_ownedMarker).Split(' ', StringSplitOptions.RemoveEmptyEntries);
            if (parts.Length == 2 && int.TryParse(parts[0], out var pid) && long.TryParse(parts[1], out var created) &&
                GuestWindow.TryProcessIdentity(pid, out var current) && current.Created == created)
            {
                _log($"discord-host: the Discord Exo started earlier is still running (pid {pid})");
                return current;
            }
            Helpers.DeletionGate.DeleteFile(_ownedMarker);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            _log($"discord-host: could not read which Discord Exo started: {ex.Message}");
        }
        return default;
    }

    private void RememberLaunch(int pid)
    {
        if (_ownedMarker is null || !GuestWindow.TryProcessIdentity(pid, out var identity))
            return;
        try
        {
            File.WriteAllText(_ownedMarker, $"{identity.Pid} {identity.Created}");
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            _log($"discord-host: could not note which Discord Exo started: {ex.Message}");
        }
    }

    private void ForgetLaunch()
    {
        if (_ownedMarker is null)
            return;
        try
        {
            Helpers.DeletionGate.DeleteFile(_ownedMarker);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            _log($"discord-host: could not clear which Discord Exo started: {ex.Message}");
        }
    }

    private void LookForStartedGuest()
    {
        var hwnd = DiscordGuestDiscovery.BestWindowForProcess(_launchIdentity.Pid);
        if (hwnd == 0 && _startedHidden)
            hwnd = DiscordGuestDiscovery.MainWindow(GuestWindow.TopLevelForPid(_launchIdentity.Pid))?.Hwnd ?? 0;
        if (hwnd != 0 && LaunchedByExo(_launchIdentity.Pid))
        {
            Attach(hwnd, _launchIdentity.Pid, GuestOrigin.ExoStarted);
            return;
        }
        var isolated = _isolatedWindows?.Invoke();
        var windows = isolated is null ? GuestWindow.VisibleTopLevel() : ShownWindows(isolated, false);
        foreach (var window in windows)
        {
            if (window.ClassName == DiscordGuestDiscovery.PhoenixWindowClass && LaunchedByExo(window.Pid))
            {
                Attach(window.Hwnd, window.Pid, GuestOrigin.ExoStarted);
                return;
            }
        }
        if ((!OnlyChosen() || _isolatedWindows is not null) &&
            DiscordGuestDiscovery.Decide(windows, null, null) is { IsRunning: true } user)
        {
            _restoreHidden = true;
            Attach(user.Window, user.Pid, GuestOrigin.UserStarted);
            return;
        }
        if (_startedHidden && HiddenGuest(isolated, OnlyChosen()) is { } hidden)
        {
            Attach(hidden.Hwnd, hidden.Pid, OriginOf(hidden.Pid));
            return;
        }
        if (Now() - _launchedAt > 25)
        {
            _phase = DiscordHostPhase.Failed;
            _message = "Discord did not open a window.";
            Publish();
        }
    }

    private static bool DescendsFrom(IReadOnlyDictionary<int, Helpers.ProcessRow> rows,
        Helpers.ProcessRow child, GuestProcessIdentity root)
    {
        while (child.CreateTime >= root.Created && child.Pid > 0)
        {
            if (child.Pid == root.Pid)
                return child.CreateTime == root.Created;
            if (child.Parent == root.Pid)
                return !rows.TryGetValue(root.Pid, out var currentRoot) || currentRoot.CreateTime == root.Created;
            if (!rows.TryGetValue(child.Parent, out var parent) || parent.CreateTime >= child.CreateTime)
                return false;
            child = parent;
        }
        return false;
    }

    private void Attach(nint hwnd, int pid, GuestOrigin origin)
    {
        if (hwnd == 0 || pid <= 0 || GuestWindow.GetWindowThreadProcessId(hwnd, out var ownerPid) == 0 ||
            ownerPid != pid || !GuestWindow.TryProcessIdentity(pid, out var identity))
            return;
        if (origin == GuestOrigin.ExoStarted && !LaunchedByExo(pid))
        {
            origin = GuestOrigin.UserStarted;
            _restoreHidden = true;
        }
        var showNow = _shown;
        if (_guest != 0 && _guest != hwnd)
            Release("a different guest was found");
        if (_guest == hwnd && _saved is not null)
        {
            _origin = origin;
            if (_shown)
                ShowGuest();
            Publish();
            return;
        }
        var saved = GuestWindow.Capture(hwnd);
        if (saved is null)
        {
            _phase = DiscordHostPhase.Failed;
            _message = "Its window would not answer.";
            Publish();
            return;
        }
        _guest = hwnd;
        _guestPid = pid;
        _origin = origin;
        _saved = saved;
        _guestCreated = identity.Created;
        _guestImage = GuestWindow.ProcessImageName((uint)pid);
        _guestIsPhoenix = GuestWindow.ClassName(hwnd) == DiscordGuestDiscovery.PhoenixWindowClass;
        _captionRows = 0;
        _captionDpi = 0;
        _audioState = AudioBusyState.Unknown;
        _call.Reset();
        _guestProcesses = ReadGuestProcesses() ?? [identity];
        _log($"discord-host: guest hwnd={hwnd} pid={pid} origin={origin} class={GuestWindow.ClassName(hwnd)} " +
             $"style=0x{_saved.Style:X8} ex=0x{_saved.ExStyle:X8}");
        if (!StartCustodian())
        {
            _guest = 0;
            _guestPid = 0;
            _guestProcesses = [];
            _saved = null;
            _phase = DiscordHostPhase.Failed;
            _message = "Discord's crash recovery could not be started.";
            StopCustodian();
            Publish();
            return;
        }
        _shown = showNow;
        _phase = DiscordHostPhase.Ready;
        if (_shown && !ExoHidden())
            ShowGuest();
        else if (!GuestWindow.HideTaskbarButton(hwnd))
            ReleaseRefusedGuest();
        else
            GuestWindow.ParkOffScreen(hwnd);
        Publish();
    }

    private bool LaunchedByExo(int pid)
    {
        if (_launchIdentity.Pid == 0 || !Helpers.ProcessSnapshot.TryRead(out var rows))
            return false;
        var byPid = rows.ToDictionary(row => row.Pid);
        return byPid.TryGetValue(pid, out var guest) && DescendsFrom(byPid, guest, _launchIdentity);
    }

    private GuestProcessIdentity[]? ReadGuestProcesses()
    {
        if (!Helpers.ProcessSnapshot.TryRead(out var rows))
            return null;
        var root = new GuestProcessIdentity(_guestPid, _guestCreated);
        var byPid = rows.ToDictionary(row => row.Pid);
        if (!byPid.TryGetValue(root.Pid, out var guest) || guest.CreateTime != root.Created)
            return null;
        var verified = new List<GuestProcessIdentity>();
        foreach (var row in rows)
        {
            var sibling = !OnlyChosen() && row.Pid > 0 && row.Session == guest.Session && row.CreateTime >= root.Created &&
                _guestImage.Length > 0 && Helpers.ProcessSnapshot.NameEquals(row.Name, guest.Name) &&
                string.Equals(GuestWindow.ProcessImageName((uint)row.Pid), _guestImage, StringComparison.OrdinalIgnoreCase);
            if (sibling || DescendsFrom(byPid, row, root))
                verified.Add(new(row.Pid, row.CreateTime));
        }
        return [.. verified.OrderBy(process => process.Pid)];
    }

    private void Reapply()
    {
        if (_guest == 0 || _saved is null)
            return;
        Apply();
    }

    private DiscordEmbedMode Mode =>
        _settings.Mode == DiscordEmbedMode.Child && _containerInCustodian ? DiscordEmbedMode.Child : DiscordEmbedMode.Overlay;

    private nint Surface => Mode == DiscordEmbedMode.Child && _container != 0 ? _container : _guest;

    private GuestPlacement Placement()
    {
        var x = _contentX;
        var y = _contentY;
        if (_uiHwnd != 0 && _uiRectKnown && GuestWindow.GetWindowRect(_uiHwnd, out var now))
        {
            x += now.Left - _uiRectAtPresent.Left;
            y += now.Top - _uiRectAtPresent.Top;
        }
        return GuestPlacement.For(x, y, _contentW, _contentH, _captionRows);
    }

    private void ShowGuest()
    {
        if (_guest == 0 || _saved is null)
            return;
        _presentedAt = Now();
        _reportedOpenMs = false;
        Apply();
    }

    private void HideGuest()
    {
        if (_guest == 0)
            return;
        GuestWindow.ShowWindow(_guest, GuestWindow.SwHide);
        GuestWindow.ParkOffScreen(_guest);
        if (_container != 0)
            GuestWindow.ShowWindow(_container, GuestWindow.SwHide);
    }

    private void Apply()
    {
        if (_guest == 0 || _saved is null || !_shown || ExoHidden())
            return;
        var mode = Mode;
        if (mode == DiscordEmbedMode.Child)
        {
            EnsureContainer();
            if (_container == 0)
            {
                HideGuest();
                return;
            }
        }
        if (!GuestWindow.ApplyFrame(_guest, _saved, mode, _container))
        {
            ReleaseRefusedGuest();
            return;
        }
        var dpi = Math.Max(96, _windowDpi(_guest));
        MeasureCaption(dpi);
        var place = Placement();
        if (mode == DiscordEmbedMode.Child)
        {
            GuestWindow.SetWindowPos(_container, 0, place.X, place.Y, place.W, place.H,
                GuestWindow.SwpNoActivate | GuestWindow.SwpNoZOrder | GuestWindow.SwpShowWindow |
                GuestWindow.SwpAsyncWindowPos);
        }
        else
        {
            if (_container != 0)
                GuestWindow.ShowWindow(_container, GuestWindow.SwHide);
            GuestWindow.ClipCaptionRow(_guest, place);
        }
        GuestWindow.PlaceGuest(_guest, mode, place);
        GuestWindow.ShowWindow(_guest, GuestWindow.SwShowNoActivate);
        GuestWindow.DeleteTaskbarTab(_guest);
        RaiseAboveUi();
        Publish();
        if (!_reportedOpenMs)
        {
            _reportedOpenMs = true;
            _log($"discord-host: guest on screen {1000 * (Now() - _presentedAt):F0}ms after the tab ask");
        }
    }

    private void ReleaseRefusedGuest()
    {
        _log("discord-host: the guest refused its new place; giving it back");
        Release("the guest refused its place");
        _phase = DiscordHostPhase.GuestQuit;
        Publish();
    }

    private void EnsureContainer()
    {
        if (_container != 0 && GuestWindow.IsWindow(_container))
            return;
        if (_custodianStatePath is null || _custodian is null)
            return;
        var ready = _custodianStatePath + ".container";
        var watch = Stopwatch.StartNew();
        while (watch.ElapsedMilliseconds < ContainerWaitMs)
        {
            try
            {
                if (File.Exists(ready))
                {
                    var text = File.ReadAllText(ready).Trim();
                    if (long.TryParse(text, out var handle) && handle > 0 && GuestWindow.IsWindow((nint)handle))
                    {
                        _container = (nint)handle;
                        _containerInCustodian = true;
                        _log($"discord-host: container hwnd={_container} (in the custodian)");
                        return;
                    }
                }
            }
            catch (IOException)
            {
            }
            Thread.Sleep(25);
        }
        if (!_containerInCustodian)
            _message = "Child mode needs its crash-safe container; hosting over the tab instead.";
    }

    private void RaiseAboveUi()
    {
        var surface = Surface;
        if (surface == 0 || _uiHwnd == 0 || !_shown || _guest == 0)
            return;
        if (ExoHidden())
            return;
        var above = GuestWindow.GetWindow(_uiHwnd, GuestWindow.GwHwndPrev);
        const uint flags = GuestWindow.SwpNoActivate | GuestWindow.SwpNoMove | GuestWindow.SwpNoSize |
            GuestWindow.SwpNoOwnerZOrder | GuestWindow.SwpAsyncWindowPos;
        var foreground = GuestWindow.GetForegroundWindow();
        var exoTopmost = GuestWindow.IsTopmost(_uiHwnd);
        var surfaceTopmost = GuestWindow.IsTopmost(surface);
        if (foreground == _guest || foreground == _container && _container != 0)
        {
            if (above != surface && exoTopmost == surfaceTopmost)
                GuestWindow.SetWindowPos(_uiHwnd, surface, 0, 0, 0, 0, flags);
            return;
        }

        if (exoTopmost != surfaceTopmost)
        {
            GuestWindow.SetWindowPos(surface, exoTopmost ? GuestWindow.HwndTopmost : GuestWindow.HwndNotTopmost,
                0, 0, 0, 0, flags);
            return;
        }
        if (above == surface)
            return;
        var insertAfter = exoTopmost && above == 0 ? GuestWindow.HwndTopmost
            : !exoTopmost && (above == 0 || GuestWindow.IsTopmost(above)) ? GuestWindow.HwndTop : above;
        GuestWindow.SetWindowPos(surface, insertAfter, 0, 0, 0, 0, flags);
    }

    private void InstallZHooks()
    {
        if (_zHooks.Length != 0 || _uiHwnd == 0)
            return;
        GuestWindow.GetWindowThreadProcessId(_uiHwnd, out var pid);
        if (pid == 0)
            return;
        _onZEvent = OnZEvent;
        _zHooks =
        [
            Hook(GuestWindow.EventSystemForeground, GuestWindow.EventSystemForeground, 0),
            Hook(GuestWindow.EventSystemMinimizeStart, GuestWindow.EventSystemMinimizeEnd, pid),
            Hook(GuestWindow.EventObjectLocationChange, GuestWindow.EventObjectLocationChange, pid),
            Hook(GuestWindow.EventObjectReorder, GuestWindow.EventObjectReorder, pid),
        ];
        nint Hook(uint first, uint last, uint process) =>
            GuestWindow.SetWinEventHook(first, last, 0, _onZEvent, process, 0, GuestWindow.WineventOutOfContext);
        _log($"discord-host: z-order sync on Exo's window {_uiHwnd} (pid {pid})");
    }

    private void RemoveZHooks()
    {
        foreach (var hook in _zHooks)
            if (hook != 0)
                GuestWindow.UnhookWinEvent(hook);
        _zHooks = [];
        _onZEvent = null;
    }

    private void OnZEvent(nint hook, uint evt, nint hwnd, int idObject, int idChild, uint thread, uint time)
    {
        if (_uiHwnd == 0 || _guest == 0 || !_shown || Ending)
            return;
        if (evt is GuestWindow.EventObjectLocationChange or GuestWindow.EventObjectReorder &&
            (hwnd != _uiHwnd || idObject != 0 || idChild != 0))
            return;
        try
        {
            if (evt is GuestWindow.EventObjectLocationChange)
                ApplyBounds();
            RaiseAboveUi();
            if (evt is GuestWindow.EventSystemMinimizeStart or GuestWindow.EventSystemMinimizeEnd)
                Tick();
        }
        catch (Exception ex)
        {
            _log($"discord-host: window event: {ex.GetType().Name}: {ex.Message}");
        }
    }

    private void Tick()
    {
        if (Ending)
            return;
        if (_settings.Enabled && _phase == DiscordHostPhase.Starting)
            LookForStartedGuest();

        if (_guest != 0 && !GuestWindow.IsWindow(_guest))
        {
            _log("discord-host: the guest's window is gone");
            Release("the guest window closed");
            _phase = DiscordHostPhase.GuestQuit;
            Publish();
            return;
        }

        if (_guest == 0 || _saved is null || _phase != DiscordHostPhase.Ready)
        {
            ApplyThrottle(false);
            Publish();
            return;
        }

        var dpi = _windowDpi(_guest);
        if (_captionDpi > 0 && dpi > 0 && dpi != _captionDpi)
        {
            MeasureCaption(dpi);
            ApplyBounds();
        }

        var want = _shown && !ExoHidden();
        if (want)
        {
            if (!GuestWindow.IsWindowVisible(_guest))
                ShowGuest();
            else
            {
                GuestWindow.EnsureTaskbarHidden(_guest);
                ApplyBounds();
                RaiseAboveUi();
            }
        }
        else if (GuestWindow.IsWindowVisible(_guest))
        {
            HideGuest();
        }

        _policy.Step(want, Busy, _gameRunning(), Now());
        ApplyThrottle(_policy.Throttled);
        Publish();
    }

    private void MeasureCaption(int dpi)
    {
        var probe = GuestWindow.MeasureCaptionRow(_guest, dpi);
        _captionRows = probe.Rows > 0 ? probe.Rows : GuestWindow.DefaultCaptionRows(dpi);
        _captionDpi = dpi;
        _log($"discord-host: caption rows={_captionRows} measured={probe.Rows} hit={probe.HitAtTop} buttons={probe.HitAtButtons} dpi={dpi}");
    }

    private bool ExoHidden() =>
        _uiHwnd != 0 &&
        (!GuestWindow.IsWindowVisible(_uiHwnd) || GuestWindow.IsIconic(_uiHwnd) || GuestWindow.IsCloaked(_uiHwnd));

    private void ApplyBounds()
    {
        if (_guest == 0 || _saved is null || !_shown || _uiHwnd == 0)
            return;
        var place = Placement();
        var mode = Mode;
        if (mode == DiscordEmbedMode.Child)
        {
            if (_container == 0)
                return;
            if (GuestWindow.GetWindowRect(_container, out var currentContainer) &&
                !SameRect(currentContainer, place.X, place.Y, place.W, place.H))
            {
                GuestWindow.SetWindowPos(_container, 0, place.X, place.Y, place.W, place.H,
                    GuestWindow.SwpNoActivate | GuestWindow.SwpNoZOrder | GuestWindow.SwpAsyncWindowPos);
            }
            if (GuestWindow.GetWindowRect(_guest, out var currentGuest))
            {
                if (!SameRect(currentGuest, place.GuestX, place.GuestY, place.GuestW, place.GuestH))
                    GuestWindow.PlaceGuest(_guest, mode, place);
            }
            return;
        }
        if (GuestWindow.GetWindowRect(_guest, out var current) && SameRect(current, place.GuestX, place.GuestY, place.GuestW, place.GuestH))
            return;
        GuestWindow.PlaceGuest(_guest, mode, place);
        GuestWindow.ClipCaptionRow(_guest, place);
    }

    private static bool SameRect(GuestWindow.Rect rect, int x, int y, int w, int h) =>
        rect.Left == x && rect.Top == y && rect.Right - rect.Left == w && rect.Bottom - rect.Top == h;

    private void ReadAudio()
    {
        if (_guest == 0 || _saved is null)
            return;
        var current = ReadGuestProcesses();
        if (current is not null)
            _guestProcesses = current;
        var sample = current is null
            ? new DiscordAudioSample(AudioBusyState.Unknown, false, false)
            : DiscordAudioBusy.Probe(current.Select(process => process.Pid).ToArray(), _log);
        _call.Observe(sample, DateTimeOffset.UtcNow.ToUnixTimeMilliseconds());
        var state = sample.Busy;
        if (state != _audioState)
            _log($"discord-host: audio {_audioState} -> {state}");
        _audioState = state;
        _policy.Step(_shown && !ExoHidden(), Busy, _gameRunning(), Now());
        ApplyThrottle(_policy.Throttled);
        Publish();
    }

    private void ApplyThrottle(bool on)
    {
        foreach (var process in _throttled.ToArray())
        {
            if (!on || !_guestProcesses.Contains(process))
            {
                _throttled.Remove(process);
                _restorePending.Add(process);
            }
        }
        foreach (var process in _restorePending.ToArray())
        {
            if (TryRestorePower(process))
            {
                _restorePending.Remove(process);
            }
        }
        if (!on || !_custodianArmed || !WriteCustodianState())
            return;
        foreach (var process in _guestProcesses)
        {
            if (_throttled.Contains(process) || _restorePending.Contains(process))
                continue;
            if (_setProcessThrottled(process, true))
            {
                _throttled.Add(process);
                _powerErrors.Remove(process);
                _log($"discord-host: throttled pid {process.Pid}");
            }
            else
            {
                LogPowerError(process);
                if (!TryRestorePower(process))
                    _restorePending.Add(process);
            }
        }
    }

    private bool TryRestorePower(GuestProcessIdentity process)
    {
        if (_setProcessThrottled(process, false) || GuestWindow.ProcessHasExited(process))
        {
            _log($"discord-host: cleared throttling for pid {process.Pid}: {_policy.Reason}");
            return true;
        }
        LogPowerError(process);
        return false;
    }

    private void LogPowerError(GuestProcessIdentity process)
    {
        if (_powerErrors.Add(process))
            _log($"discord-host: could not verify the power state of {process.Pid}");
    }

    private bool Release(string why, bool? visible = null)
    {
        var hwnd = _guest;
        var saved = _saved;
        if (saved is not null && (visible == false || (visible is null && _restoreHidden)))
            saved = GuestWindow.Hidden(saved);
        else if (saved is not null && visible == true && !saved.Visible)
            saved = GuestWindow.Shown(saved);
        _restoreHidden = false;
        _guestIsPhoenix = false;
        var identity = new GuestProcessIdentity(_guestPid, _guestCreated);
        var started = Stopwatch.GetTimestamp();
        bool InTime() => ReleaseTimeLeft() > TimeSpan.Zero &&
            Stopwatch.GetElapsedTime(started).TotalMilliseconds < ReleaseMs;

        _guest = 0;
        _guestPid = 0;
        _guestCreated = 0;
        _guestImage = string.Empty;
        _guestProcesses = [];
        _saved = null;
        _shown = false;
        _origin = GuestOrigin.UserStarted;
        _audioState = AudioBusyState.Idle;
        _call.Reset();
        _policy.Reset();
        var restored = hwnd == 0 || saved is null;
        try
        {
            for (var attempt = 0; attempt < 3 && InTime(); attempt++)
            {
                ApplyThrottle(false);
                if (_restorePending.Count == 0)
                    break;
            }
            for (var retry = 0; retry <= RestoreRetries && !restored && InTime(); retry++)
            {
                if (GuestWindow.GetWindowThreadProcessId(hwnd, out var pid) == 0 ||
                    pid != identity.Pid || !GuestWindow.TryProcessIdentity(identity.Pid, out var current) || current != identity)
                    break;
                restored = GuestWindow.Restore(hwnd, saved!);
            }
            if (!InTime() && Ending)
                return false;
            _log(restored ? $"discord-host: guest restored ({why})" : $"discord-host: guest could not be restored ({why})");
            return restored;
        }
        finally
        {
            if (restored || !_custodianArmed || ReleaseTimeLeft() > TimeSpan.Zero)
                StopCustodian();
            Publish();
        }
    }

    private void QuitGuest()
    {
        var hwnd = _guest;
        var image = _guestImage;
        var phoenix = _guestIsPhoenix && !_standInQuit;
        var identity = new GuestProcessIdentity(_guestPid, _guestCreated);
        var thread = GuestWindow.GetWindowThreadProcessId(hwnd, out _);
        ForgetLaunch();
        var released = Release("Exo exited", visible: false);
        if (thread == 0 ||
            GuestWindow.GetWindowThreadProcessId(hwnd, out var pid) != thread || pid != identity.Pid ||
            !GuestWindow.TryProcessIdentity(identity.Pid, out var current) || current != identity)
            return;
        if (phoenix && AskPhoenixToQuit(image))
            return;
        if (!released)
            return;
        GuestWindow.PostMessageW(hwnd, GuestWindow.WmClose, 0, 0);
        if (_standInQuit && StandInThreadStillOwnsWindow())
            GuestWindow.PostThreadMessageW(thread, GuestWindow.WmQuit, 0, 0);

        bool StandInThreadStillOwnsWindow() =>
            GuestWindow.GetWindowThreadProcessId(hwnd, out var owner) == thread && owner == identity.Pid;
    }

    private bool AskPhoenixToQuit(string image)
    {
        if (PhoenixQuit(image) is not { } start)
            return false;
        try
        {
            using var helper = Process.Start(start);
            if (helper is null)
                return false;
            var wait = (int)Math.Clamp(ReleaseTimeLeft().TotalMilliseconds, 250, 1500);
            if (!helper.WaitForExit(wait) || helper.ExitCode != 0)
                return false;
            _log("discord-host: asked Discord to quit");
            return true;
        }
        catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            _log($"discord-host: Discord's quit did not start: {ex.Message}");
            return false;
        }
    }

    private static readonly string[] PhoenixImages = ["Discord.exe", "DiscordPTB.exe", "DiscordCanary.exe", "DiscordDevelopment.exe"];

    internal static ProcessStartInfo? PhoenixQuit(string image)
    {
        if (string.IsNullOrWhiteSpace(image) || !Path.IsPathFullyQualified(image) ||
            !PhoenixImages.Contains(Path.GetFileName(image), StringComparer.OrdinalIgnoreCase))
            return null;
        var start = new ProcessStartInfo(image)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = Path.GetDirectoryName(image) ?? AppContext.BaseDirectory,
        };
        start.ArgumentList.Add("--phoenix-setup-quit");
        return start;
    }

    private bool StartCustodian()
    {
        if (_custodianExe is null || _custodian is not null || _guest == 0 || _saved is null)
            return false;
        try
        {
            var path = Path.Combine(Path.GetTempPath(), $"exo-discord-custodian-{Environment.ProcessId}-{Guid.NewGuid():N}.json");
            _custodianStatePath = path;
            var psi = new ProcessStartInfo(_custodianExe)
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardError = false,
                RedirectStandardOutput = false,
            };
            psi.ArgumentList.Add(DiscordCustodianMode.Flag);
            psi.ArgumentList.Add("--state");
            psi.ArgumentList.Add(path);
            psi.ArgumentList.Add("--host-pid");
            psi.ArgumentList.Add(Environment.ProcessId.ToString());
            psi.ArgumentList.Add("--log");
            psi.ArgumentList.Add(path + ".log");
            if (!WriteCustodianState())
                return false;
            _custodian = Process.Start(psi);
            if (_custodian is null)
                return false;
            var watch = Stopwatch.StartNew();
            while (!_custodian.HasExited && watch.ElapsedMilliseconds < ContainerWaitMs)
            {
                if (File.Exists(path + ".armed"))
                {
                    _custodianArmed = true;
                    EnsureContainer();
                    _log($"discord-host: custodian pid {_custodian.Id} guarding the guest");
                    return true;
                }
                Thread.Sleep(20);
            }
        }
        catch (Exception ex)
        {
            _log($"discord-host: no custodian: {ex.Message}");
        }
        return false;
    }

    private bool WriteCustodianState()
    {
        if (_custodianStatePath is null || _saved is null || _guest == 0)
            return false;
        try
        {
            if (_guestProcesses.All(_guardedProcesses.Contains))
                return true;
            var processes = _guardedProcesses.Union(_guestProcesses).ToArray();
            var json = System.Text.Json.JsonSerializer.Serialize(
                new CustodianState(_saved, (long)_guest, new(_guestPid, _guestCreated), processes));
            var temp = _custodianStatePath + ".tmp";
            File.WriteAllText(temp, json);
            File.Move(temp, _custodianStatePath, overwrite: true);
            _guardedProcesses.UnionWith(processes);
            return true;
        }
        catch (Exception ex)
        {
            _log($"discord-host: custodian state: {ex.Message}");
            return false;
        }
    }

    private void StopCustodian()
    {
        var custodian = _custodian;
        var statePath = _custodianStatePath;
        if (custodian is not null)
        {
            try
            {
                if (!custodian.HasExited && statePath is not null)
                {
                    try
                    {
                        _writeDisarmMarker(statePath + ".done");
                        var remaining = ReleaseTimeLeft();
                        if (remaining > TimeSpan.Zero)
                            custodian.WaitForExit(remaining);
                    }
                    catch (Exception ex)
                    {
                        _log($"discord-host: could not signal the custodian: {ex.Message}");
                    }
                }
                if (!custodian.HasExited &&
                    (!ProcessTermination.Kill(custodian) || !custodian.WaitForExit(250)))
                {
                    _log("discord-host: the custodian did not acknowledge disarm");
                    return;
                }
            }
            catch (Exception ex)
            {
                if (!custodian.HasExited)
                {
                    _log($"discord-host: could not stop the custodian: {ex.Message}");
                    return;
                }
            }
            custodian.Dispose();
        }
        else if (statePath is not null)
        {
            Helpers.DeletionGate.DeleteFile(statePath);
        }
        _custodian = null;
        _custodianStatePath = null;
        _container = 0;
        _containerInCustodian = false;
        _custodianArmed = false;
        _guardedProcesses.Clear();
        _throttled.Clear();
        _powerErrors.IntersectWith(_restorePending);
    }

    private void Publish()
    {
        var previous = _status;
        var started = _guest == 0 ? 0 : _call.StartedMs;
        var changed = started != previous.CallStartedMs;
        var status = new DiscordHostStatus(
            Enabled: _settings.Enabled,
            Mode: Mode == DiscordEmbedMode.Child ? "child" : "overlay",
            Phase: PhaseName(_phase),
            AppPath: _settings.AppPath,
            AppFound: _phase is not (DiscordHostPhase.NotInstalled or DiscordHostPhase.Off),
            Running: _guest != 0 && GuestWindow.IsWindow(_guest),
            Origin: _origin == GuestOrigin.ExoStarted ? "exo" : "user",
            Shown: _shown && _guest != 0 && GuestWindow.IsWindowVisible(_guest) && !ExoHidden(),
            Busy: _guest != 0 && Busy,
            Throttled: _guestProcesses.Length > 0 && _guestProcesses.All(_throttled.Contains),
            Policy: _guest != 0 && _audioState == AudioBusyState.Unknown ? "audio state unavailable" : _policy.Reason,
            CaptionRows: _captionRows,
            Pid: _guestPid,
            Hwnd: _guest,
            Message: _message,
            Pids: _guestProcesses.Length == 0 ? null : _guestProcesses.Select(process => process.Pid).ToArray(),
            CallStartedMs: started,
            CallRevision: changed ? previous.CallRevision + 1 : previous.CallRevision);
        lock (_statusGate)
            _status = status;
        if (changed)
            CallChanged?.Invoke(started, status.CallRevision);
    }

    private static string PhaseName(DiscordHostPhase phase) => phase switch
    {
        DiscordHostPhase.Off => "off",
        DiscordHostPhase.Finding => "finding",
        DiscordHostPhase.Starting => "starting",
        DiscordHostPhase.Ready => "ready",
        DiscordHostPhase.NotInstalled => "notInstalled",
        DiscordHostPhase.GuestQuit => "guestQuit",
        _ => "failed",
    };

    private static double Now() => Stopwatch.GetTimestamp() / (double)Stopwatch.Frequency;
}
