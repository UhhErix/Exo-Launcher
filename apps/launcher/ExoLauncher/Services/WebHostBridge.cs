using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services.SteamSignIn;
using ExoLauncher.Ui;
using Microsoft.UI.Dispatching;

namespace ExoLauncher.Services;

/// <summary>
/// JSON-RPC bridge between the React UI (WebView2) and native services.
/// UI owns pixels; host owns discovery, install/progress, launch, and deps.
/// </summary>
public sealed partial class WebHostBridge
{
    private readonly AppServices _services;
    private readonly Lazy<SteamSignInService> _steamSignIn;
    private readonly Func<CancellationToken, object> _readStoreAccounts;
    private readonly Lazy<DispatcherQueue> _queue;
    private DispatcherQueue Queue => _queue.Value;

    // Each pipe client starts request IDs at 1 again, including a reconnect on the same transport.
    private sealed class ClientSession(WebHostBridge bridge, IHostTransport transport)
    {
        internal IHostTransport Transport { get; } = transport;
        internal BridgeRequestRegistry Requests { get; } = new();
        internal EarlyCancelTracker EarlyCancels { get; } = new();
        // Only a reply or event sent to this session can suppress its next Library update.
        internal LibraryResponseDto? LastLibrary;
        internal int PreparingReplies { get; set; }
        internal bool NeedsLibraryPush { get; set; }
        internal long LibraryOrder { get; set; }
        internal bool ReadyAccepted { get; set; }
        // Handover retains shared metadata only. The new session reads its own awards and install facts.
        internal long PageOrder, DetailsOrder, ExtrasOrder;
        internal string? PageId, DetailsId, ExtrasId;
        internal PageUpdate? DeferredDetails, DeferredAwards;

        internal long? Generation { get; } = (transport as NamedPipeHostTransport)?.SessionGeneration;
        internal bool Connected => Transport is not NamedPipeHostTransport pipe ||
            Generation is { } generation && pipe.IsConnected(generation);

        private SteamSignInService.Client? _signInClient;

        internal SteamSignInService.Request SteamRequest(string id)
        {
            var client = LazyInitializer.EnsureInitialized(ref _signInClient, () =>
                new SteamSignInService.Client(() => !bridge._detached &&
                    ReferenceEquals(Volatile.Read(ref bridge._delivery).Current, this) && Connected));
            ulong.TryParse(id, System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out var order);
            return new(client, order);
        }

        private long _callbackOrder;
        internal void Subscribe()
        {
            Transport.SessionReset += Reset;
            if (Transport is NamedPipeHostTransport pipe)
            {
                pipe.OrderedMessageReceived += OnOrderedMessage;
                pipe.WireRequestReceived += OnWireRequest;
            }
            else Transport.MessageReceived += OnMessage;
        }

        private void OnMessage(string raw) => OnOrderedMessage(raw, Interlocked.Increment(ref _callbackOrder));
        private void OnOrderedMessage(string raw, long order) => bridge.OnMessageFrom(this, raw, order);
        private void OnWireRequest(ExoWireInboundRequest request) => bridge.OnWireRequestFrom(this, request);
        private void Reset() => bridge.OnTransportReset(this);

        internal void Retire()
        {
            Transport.SessionReset -= Reset;
            if (Transport is NamedPipeHostTransport pipe)
            {
                pipe.OrderedMessageReceived -= OnOrderedMessage;
                pipe.WireRequestReceived -= OnWireRequest;
            }
            else Transport.MessageReceived -= OnMessage;
            LastLibrary = null;
            if (DetailsId is not null) bridge._services.GameDetails.SelectPage(this, null);
            Requests.CancelAll();
            if (Volatile.Read(ref _signInClient) is { } client && bridge._steamSignIn.IsValueCreated)
                bridge._steamSignIn.Value.Retire(client);
        }

        internal void Cancel(string id)
        {
            EarlyCancels.Record(id);
            if (Requests.Cancel(id)) EarlyCancels.Consume(id);
        }
    }

    private sealed record DeliveryTargets(ClientSession? Current, ClientSession? Next, bool CandidateActive)
    {
        internal IHostTransport? Primary => Current?.Transport;
        internal IHostTransport? Candidate => Next?.Transport;

        internal ClientSession? Find(IHostTransport source) =>
            ReferenceEquals(source, Primary) ? Current : ReferenceEquals(source, Candidate) ? Next : null;
    }
    private DeliveryTargets _delivery = new(null, null, false);
    private readonly object _broadcastGate = new();
    private bool _handoverCollecting;
    private readonly List<(string Name, object? Data)> _handoverEvents = [];
    private static readonly HashSet<string> StateEventNames = new(StringComparer.Ordinal)
    {
        "library.updated", "install.progress", "install.queue", "app.updateState", "music.playback", "music.status", "music.volume",
    };
    private readonly AsyncLocal<ClientSession?> _requestSession = new();
    private readonly CancellationTokenSource _bridgeLifetime = new();
    private readonly RpcTrace _trace = RpcTrace.Default;
    private readonly RpcWorkScheduler _rpcWork;
    private readonly DlssSwapService _dlss;
    private bool _detached;
    private int _backgroundMonitorsStarted;
    private int _coreServicesWired;
    private int _authDispatchersWired;
    private int _musicEngineWired;
    private int _headlessMusicWired;
    private int _headlessCaptureWired;
    private readonly object _serviceWireGate = new();
    private Action<UpdateFlow.State>? _updaterStateChanged;
    private Action? _libraryAntiCheatWarm;
    internal Action? RequestHostShutdown { get; set; }
    internal Func<Task<UiHandoverResult>>? HandOverUi { get; set; }
    internal Func<string, bool>? OnStoreUiSnapshot { get; set; }
    internal Func<bool, string?, string?, bool>? OnUiHandoverVerdict { get; set; }
    internal Func<string?, int, uint, string?, bool>? OnUiHandoverReady { get; set; }
    internal Func<string?, int, string?, bool>? OnUiHandoverAck { get; set; }
    internal Action? OnStartupHealthy { get; set; }

    private CancellationTokenSource? _keyWatchCts;
    private int _libraryPushScheduled;
    private int _libraryPushQueued;
    private int _libraryPushDelayMs = 80;
    private long _libraryPushedAtMs;
    private long _projectionOrder;
    // One timer for the run-state scan: due after an event (debounced), repeating only in the fallback (RunStatePlan).
    private System.Threading.Timer? _runStatePoll;
    private System.Threading.Timer? _steamTransferPoll;
    private int _runStatePolling;
    private int _runStateQueued;
    private volatile bool _runStateUnwatched;
    private volatile bool _runStateSessionOnly;
    private long _sessionOnlySince; // Environment.TickCount64 of the first scan with a session open and no game process; 0 when none
    // Window events: the process image per pid and the installed folders as a set, rebuilt only when the library changes.
    private readonly GameWindowWatch _windowWatch;
    private readonly ConcurrentDictionary<int, byte> _exitWatches = new();
    private readonly ConcurrentDictionary<string, byte> _launchesInFlight = new(StringComparer.OrdinalIgnoreCase);
    private readonly IFpsPlatform _fpsPlatform;
    private readonly Lazy<FpsCounter> _fps;
    internal Func<GameEntry[]>? InstalledGamesOverride { get; set; }
    internal Func<IReadOnlyList<GameEntry>, IReadOnlyDictionary<string, GameRunState>>? RunStatesOverride { get; set; }
    internal Func<GameEntry, IReadOnlyList<int>>? GameProcessIdsOverride { get; set; }
    internal Action<bool, int>? GameRunningSignalUpdateOverride { get; set; }
    internal Func<bool>? AnyGameRunningOverride { get; set; }
    internal Func<bool> StartRestartProcess { get; set; } = DefaultStartRestartProcess;
    internal Action<int> ExitProcess { get; set; } = static code => Environment.Exit(code);
    private static readonly TimeSpan RunStateDebounce = TimeSpan.FromMilliseconds(500);

    public WebHostBridge(AppServices services, DispatcherQueue queue)
        : this(services, () => queue)
    {
    }

    internal WebHostBridge(AppServices services, Func<DispatcherQueue> queueFactory, IFpsPlatform? fpsPlatform = null,
        SteamSignInService? steamSignIn = null, Func<CancellationToken, object>? accounts = null)
    {
        _services = services;
        _steamSignIn = new(() => steamSignIn ?? SteamSignInRuntime.Service);
        _readStoreAccounts = accounts ?? AccountsList;
        _fpsPlatform = fpsPlatform ?? new FpsPlatform();
        _fps = new(() => new FpsCounter(() => services.Settings.Shared, services.Settings.UpdateProfile,
            _fpsPlatform, status => PostEvent("fps.state", status), line => PostEvent("fps.reading", line),
            () => RequestRunStateScan(TimeSpan.Zero), techOf: entry => _dlss is { } dlss ? FpsItems.TechOf(dlss.InstalledUpscalers(entry), GpuCapability.Adapters()) : default));
        _fpsPlatform.StartStaleStop();
        _weather = new Lazy<WeatherService>(CreateWeatherService);
        _freeGames = new Lazy<FreeGamesService>(CreateFreeGamesService);
        _queue = new Lazy<DispatcherQueue>(queueFactory, LazyThreadSafetyMode.ExecutionAndPublication);
        _rpcWork = new RpcWorkScheduler(lifetime: _bridgeLifetime.Token);
        _dlss = new DlssSwapService
        {
            RunningWithAntiCheatCheck = (game, root, acNames) => _services.Launcher.GetGameRunState(game).IsRunning || DlssSwapService.IsGameRunning(game, root, acNames),
        };
        SteamPendingSettings.Attach(this);
        _windowWatch = new GameWindowWatch(pid => ProcessHelper.TryGetExecutablePath((int)pid),
            new GameFolderSet(() => InstalledGames().Select(game => game.Path!).ToArray()));
        _updaterStateChanged = state => PostEvent("app.updateState", new { state = UpdateStateName(state) });
        _services.Updater.StateChanged += _updaterStateChanged;
        LauncherBackup.StopAnnounced += OnBackupStopped;
        InstalledSizeCache.MeasurementUpdated += OnSizeMeasurementUpdated;
        ExoComponents.FailedTwice += OnComponentFailed;
        _runStatePoll = new System.Threading.Timer(_ => BackgroundGuard.Run(PollRunStates), null, Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
        ForegroundWatcher.WindowActivity += OnWindowActivity;
    }

    internal void EnsureCoreServicesWired()
    {
        if (Volatile.Read(ref _detached) || Volatile.Read(ref _coreServicesWired) != 0) return;
        lock (_serviceWireGate)
        {
            if (Volatile.Read(ref _detached) || _coreServicesWired != 0) return;
            _services.Launcher.ProgressChanged += OnProgress;
            _services.Launcher.DownloadQueueChanged += OnDownloadQueueChanged;
            _services.Launcher.GameSessionCompleted += OnGameSessionCompleted;
            _services.Launcher.GameLaunched += OnGameLaunched;
            _services.Launcher.GameRunStateChanged += OnGameRunStateChanged;
            _services.Achievements.SummaryChanged += OnAchievementsChanged;
            _services.DiscordHost.CallChanged += OnDiscordCallChanged;
            _services.DiscordVoice.Changed += OnDiscordVoiceChanged;
            _services.DiscordVoice.Notification += OnDiscordNotification;
            _services.GameDetails.Refreshed += OnGameDetailsRefreshed;
            _services.Library.LibraryUpdated += OnLibraryUpdated;
            _services.Library.StoreMatrixUpdated += OnLibraryUpdated;
            _libraryAntiCheatWarm = () => AntiCheatCheck.Warm(_services.Library.PeekCachedLibrary());
            _services.Library.LibraryUpdated += _libraryAntiCheatWarm;
            _services.Library.LibraryUpdated += FollowSteamTransfers;
            _services.Library.LibraryUpdated += SteamOverlaySoon;
            _services.Library.LibraryUpdated += OnLibraryChangedForGames;
            _services.Launcher.GameLaunched += OnGameLaunchedScan;
            _services.Launcher.GameLaunching += OnGameLaunchingAllowance;
            _services.Launcher.GameSessionCompleted += OnGameSessionEndedScan;
            _services.Launcher.GameLaunchFailed += OnGameSessionEndedScan;
            _services.Launcher.GameSessionCompleted += SteamOnlineAfterFamily;
            _services.Launcher.LaunchNotice += OnLaunchNotice;
            Volatile.Write(ref _coreServicesWired, 1);
            ArmRunStatePoll(TimeSpan.FromSeconds(10));
            _steamTransferPoll ??= new System.Threading.Timer(_ => BackgroundGuard.Run(PollSteamTransfers), null,
                TimeSpan.FromSeconds(4), TimeSpan.FromSeconds(4));
        }
    }

    internal void EnsureHeadlessMusicWired()
    {
        if (Volatile.Read(ref _detached) || Interlocked.CompareExchange(ref _headlessMusicWired, 1, 0) != 0) return;
        _services.HeadlessMusic.Attach(PostEvent, () => _services.IsMusicEngineActive);
    }

    private void EnsureAuthDispatchersWired()
    {
        if (Volatile.Read(ref _detached) || Interlocked.CompareExchange(ref _authDispatchersWired, 1, 0) != 0) return;
        _services.GogAuth.AttachDispatcher(Queue);
        _services.EpicAuth.AttachDispatcher(Queue);
    }

    private MusicEngineService GetWiredMusicEngine()
    {
        if (!Volatile.Read(ref _detached) && Interlocked.CompareExchange(ref _musicEngineWired, 1, 0) == 0)
            _services.MusicEngine.Attach(Queue, PostEvent);
        return _services.MusicEngine;
    }

    private HeadlessCaptureService GetWiredHeadlessCapture()
    {
        if (!Volatile.Read(ref _detached) && Interlocked.CompareExchange(ref _headlessCaptureWired, 1, 0) == 0)
            _services.HeadlessCapture.Attach(PostCaptureEvent);
        return _services.HeadlessCapture;
    }

    /// <summary>
    /// Starts background peripheral, Steam client, shader prepare, version check, and EQ watchers after
    /// WebView navigation begins so constructor work stays off the critical first-paint path.
    /// </summary>
    internal void StartBackgroundMonitors()
    {
        if (_detached || Interlocked.Exchange(ref _backgroundMonitorsStarted, 1) != 0) return;
        KeepSteamClientCurrent();
        BackgroundGuard.Queue(() => EpicQuietSettings.HandToExo(EpicQuietWanted()));
        BackgroundGuard.Queue(() =>
        {
            if (StoreWindowHider.PutBackAfterCrash() is > 0 and var back) AppLog.Info($"Store windows: {back} left off the taskbar by an Exo that stopped are back on it.");
        });
    }

    /// <summary>
    /// The run-state scan: one process snapshot matched against the installed games' folders, so a start or exit reaches
    /// game.runState (Exo Mouse's game profiles, Play/Stop) within moments. It runs after a game window shows or comes to
    /// the front (<see cref="OnWindowActivity"/>), after a watched game process exits (<see cref="WatchExitAsync"/>), after
    /// Exo launches a game, and every 15 s only when window events are unavailable (<see cref="RunStatePlan"/>). A request
    /// that lands during a scan is queued, not dropped.
    /// </summary>
    private void PollRunStates()
    {
        HostIdleDiagnostics.RecordTick("WebHostBridge.PollRunStates");
        // Read before the detached check: Detach sets _detached before Exo's shutdown clears the signal, so a scan that
        // passes the check with this generation and publishes after the clear is dropped (GameRunningSignal.Clear).
        var generation = GameRunningSignal.Generation;
        if (Volatile.Read(ref _detached)) return;
        if (Interlocked.Exchange(ref _runStatePolling, 1) == 1)
        {
            Volatile.Write(ref _runStateQueued, 1);
            return;
        }
        try
        {
            var installed = InstalledGamesOverride?.Invoke() ?? InstalledGames();
            var states = installed.Length > 0 ? (RunStatesOverride?.Invoke(installed) ?? _services.Launcher.GetGameRunStates(installed, underRootOnly: true)) : null;
            var runningIds = states?.Where(row => row.Value.IsRunning).Select(row => row.Key).ToHashSet(StringComparer.Ordinal) ?? [];
            List<FpsCounter.Game>? games = runningIds.Count > 0 && _services.Settings.Shared.FpsCounter ? [] : null;
            _runStateUnwatched = false;
            foreach (var game in installed.Where(game => runningIds.Contains(game.Id)))
            {
                var pids = GameProcessIdsOverride?.Invoke(game) ?? _services.Launcher.GameProcessIds(game);
                games?.Add(new(game, pids));
                if (pids.Count == 0) _runStateUnwatched = true;
                foreach (var pid in pids) ArmExitWatch(pid);
            }
            var found = runningIds.Count > 0;
            var sessionOpen = AnyGameRunningOverride?.Invoke() ?? _services.Launcher.AnyGameRunning;
            var now = Environment.TickCount64;
            if (found || !sessionOpen) Interlocked.Exchange(ref _sessionOnlySince, 0);
            else Interlocked.CompareExchange(ref _sessionOnlySince, now, 0);
            var since = Interlocked.Read(ref _sessionOnlySince);
            var sessionOnlyFor = since == 0 ? TimeSpan.Zero : TimeSpan.FromMilliseconds(now - since);
            var running = RunStatePlan.GameRunning(found, sessionOpen, sessionOnlyFor);
            if (!running && sessionOpen && GameRunningSignal.Running)
                AppLog.Info($"Game running signal: no game process for {sessionOnlyFor.TotalSeconds:0} s; the open session no longer counts.");
            _runStateSessionOnly = running && !found;
            if (GameRunningSignalUpdateOverride is { } signalUpdate) signalUpdate(running, generation);
            else GameRunningSignal.Update(running, generation);
            if (games != null || _fps.IsValueCreated) _fps.Value.Follow(_detached ? [] : games ?? []);
        }
        catch (Exception ex) { AppLog.Debug("Run-state poll failed: " + ex.GetType().Name); }
        finally
        {
            Interlocked.Exchange(ref _runStatePolling, 0);
            ArmRunStatePoll(Interlocked.Exchange(ref _runStateQueued, 0) == 1 ? RunStateDebounce : PeriodicOrNever());
        }
    }

    private GameEntry[] InstalledGames() => _services.Library.PeekCachedLibrary()
        .SelectMany(g => g.Variants.Count == 0 ? [g] : g.Variants
            .Where(v => v.Installed)
            .Select(v => v.ToGameEntry(g)))
        .Where(g => g.Installed && !string.IsNullOrWhiteSpace(g.Path))
        .ToArray();

    private TimeSpan PeriodicOrNever() =>
        RunStatePlan.PeriodicEvery(ForegroundWatcher.ActivityHooked, _runStateUnwatched, _runStateSessionOnly) ?? Timeout.InfiniteTimeSpan;

    private void ArmRunStatePoll(TimeSpan due) => _runStatePoll?.Change(due, PeriodicOrNever());

    internal void PollRunStatesForTest() => PollRunStates();

    internal void DisposeFps()
    {
        if (!_fps.IsValueCreated) return;
        try { _fps.Value.Dispose(); }
        catch (Exception ex) { AppLog.Warn("Overlay monitor: " + ex.Message); }
    }

    internal void ExitAfterDisposingFps(int code)
    {
        DisposeFps();
        ExitProcess(code);
    }

    private static bool DefaultStartRestartProcess()
    {
        var exe = Environment.ProcessPath;
        if (string.IsNullOrWhiteSpace(exe)) return false;
        System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(exe) { UseShellExecute = false });
        return true;
    }

    internal void RefreshRunStateSchedule()
    {
        if (Volatile.Read(ref _detached) || Volatile.Read(ref _coreServicesWired) == 0) return;
        if (Volatile.Read(ref _runStatePolling) != 0) return;
        ArmRunStatePoll(PeriodicOrNever());
    }

    private void RequestRunStateScan(TimeSpan? delay = null)
    {
        if (_detached) return;
        Volatile.Write(ref _runStateQueued, 1);
        ArmRunStatePoll(delay ?? RunStateDebounce);
    }

    /// <summary>
    /// A top-level window showed or came to the front. Its process is resolved once (<see cref="_windowImages"/>), and a
    /// process whose image is in an installed game's folder asks for a scan. Limit: a game with no window (a dedicated
    /// server, a launcher-only helper) raises no window event. It is found by the scan on Exo's own launch
    /// (<see cref="OnGameLaunchedScan"/>) and tracked by its exit watch, but a windowless game that a store starts
    /// on its own is not seen until something else scans.
    /// </summary>
    private void OnWindowActivity(uint pid)
    {
        if (_detached || pid == 0 || pid == (uint)Environment.ProcessId) return;
        if (_windowWatch.IsGameWindow(pid) || _exitWatches.ContainsKey((int)pid) && _services.Settings.Shared.FpsCounter)
            RequestRunStateScan();
    }

    /// <summary>The library changed: the installed folders are read again on the next window event.</summary>
    private void OnLibraryChangedForGames() => _windowWatch.LibraryChanged();

    /// <summary>Exo launched a game: one scan a few seconds on, once its process has appeared.</summary>
    private void OnGameLaunchedScan(GameEntry game) => RequestRunStateScan(TimeSpan.FromSeconds(5));

    /// <summary>A launch begins: its session gets its own <see cref="RunStatePlan.SessionOnlyLimit"/>, not what an
    /// earlier session left of it.</summary>
    private void OnGameLaunchingAllowance(GameEntry game) => Interlocked.Exchange(ref _sessionOnlySince, 0);

    /// <summary>
    /// A session Exo started closed (the game ended, or its launch never reached it). The exit watch's scan ran inside
    /// the session's exit debounce, while the session still counted the game as running; this scan is the one that
    /// clears the signal.
    /// </summary>
    private void OnGameSessionEndedScan(GameEntry game) => RequestRunStateScan();

    private void ArmExitWatch(int pid)
    {
        if (_exitWatches.TryAdd(pid, 0)) _ = WatchExitAsync(pid);
    }

    /// <summary>
    /// Waits on the process handle, no polling. When it exits, a scan decides whether the game is still running. A process
    /// that can't be opened (access denied) marks the run unwatched, so the 15 s fallback covers it.
    /// </summary>
    private async Task WatchExitAsync(int pid)
    {
        var lifetime = _bridgeLifetime.Token;
        try
        {
            using var process = Process.GetProcessById(pid);
            await process.WaitForExitAsync(lifetime);
        }
        catch (ArgumentException) { /* already exited: the scan sees it */ }
        catch (OperationCanceledException) { return; }
        catch (Exception ex)
        {
            AppLog.Debug("Game exit watch unavailable: " + ex.GetType().Name);
            _runStateUnwatched = true;
            ArmRunStatePoll(RunStatePlan.FallbackEvery);
            return;
        }
        finally { _exitWatches.TryRemove(pid, out _); }
        RequestRunStateScan();
    }

    private async Task<object> SaveWebPreferencesAsync(JsonElement patch)
    {
        var preferences = WebClientPreferences.Save(patch);
        if (preferences.MusicService is { } service && _services.IsMusicEngineCreated) _services.MusicEngine.SelectService(service);
        if (new[] { "microphone", "camera", "clipboard", "notifications" }.Any(key => patch.TryGetProperty(key, out _)) && _services.IsMusicEngineCreated)
            await _services.MusicEngine.ResetPermissionGrantsAsync().ConfigureAwait(false);
        return preferences;
    }

    public void Attach(IHostTransport transport)
    {
        ObjectDisposedException.ThrowIf(_detached, this);
        Services.Achievements.AchievementWatch.Unlocked -= OnAchievementUnlocked;
        Services.Achievements.AchievementWatch.Unlocked += OnAchievementUnlocked;
        DeliveryTargets previous;
        lock (_broadcastGate)
        {
            previous = _delivery;
            var current = new ClientSession(this, transport);
            Volatile.Write(ref _delivery, new DeliveryTargets(current, null, false));
            current.Subscribe();
            _handoverCollecting = false;
            _handoverEvents.Clear();
        }
        previous.Current?.Retire();
        previous.Next?.Retire();
        if (!ReferenceEquals(previous.Primary, transport)) DetachTransport(previous.Primary);
        if (!ReferenceEquals(previous.Candidate, transport) && !ReferenceEquals(previous.Candidate, previous.Primary))
            DetachTransport(previous.Candidate);
    }

    internal void AttachSecondary(IHostTransport transport)
    {
        ObjectDisposedException.ThrowIf(_detached, this);
        ClientSession? previous;
        lock (_broadcastGate)
        {
            previous = _delivery.Next;
            var next = new ClientSession(this, transport);
            Volatile.Write(ref _delivery, new DeliveryTargets(_delivery.Current, next, false));
            next.Subscribe();
        }
        previous?.Retire();
        if (!ReferenceEquals(previous?.Transport, transport)) DetachTransport(previous?.Transport);
    }

    internal void BeginHandover()
    {
        lock (_broadcastGate)
        {
            _handoverEvents.Clear();
            _handoverCollecting = true;
        }
    }

    internal bool MarkHandoverCandidateReady() => MarkHandoverCandidateReady(null, 0);

    internal bool MarkHandoverCandidateReady(string? expectedPipe, int processId)
    {
        var candidate = Volatile.Read(ref _delivery).Next;
        if (candidate is null || !candidate.Connected) return false;
        if (expectedPipe is not null && (candidate.Transport is not NamedPipeHostTransport pipe ||
            pipe.PipeName != expectedPipe || processId <= 0 || pipe.ConnectedClientProcessId != processId)) return false;
        for (var attempt = 0; attempt < 4; attempt++)
        {
            // Transfer callbacks enter the delivery gate while holding the launcher lock.
            // Read files and launcher state before taking that gate, then merge intervening events.
            List<(string Name, object? Data)> complete;
            LibraryProjection prepared;
            try
            {
                prepared = CurrentLibraryProjection(reply: false, skipExternal: true);
                complete =
                [
                    ("install.progress", MapProgress(_services.Launcher.CurrentProgress, _services.Launcher.TransferControl)),
                    ("install.queue", DownloadQueue()),
                    ("app.updateState", new { state = UpdateStateName(_services.Updater.State) }),
                ];
                var replay = ReplayHandover(candidate, prepared, complete, allowNewCovers: attempt > 0);
                if (replay == DeliveryResult.Retry) continue;
                if (replay == DeliveryResult.Delivered) ResumePageUpdates(candidate);
                return replay == DeliveryResult.Delivered;
            }
            catch (Exception ex)
            {
                AppLog.Debug("handover ready state failed: " + ex.Message);
                return false;
            }
        }
        return false;
    }

    internal IHostTransport? AbortHandoverCandidate()
    {
        ClientSession? candidate;
        lock (_broadcastGate)
        {
            candidate = _delivery.Next;
            Volatile.Write(ref _delivery, new DeliveryTargets(_delivery.Current, null, false));
            _handoverCollecting = false;
            _handoverEvents.Clear();
        }
        candidate?.Retire();
        return candidate?.Transport;
    }

    internal IHostTransport? PromoteHandoverCandidate(NamedPipeHostTransport? expected = null, int processId = 0)
    {
        ClientSession? old;
        lock (_broadcastGate)
        {
            if (_detached || !_delivery.CandidateActive || _delivery.Next is not { Connected: true } candidate) return null;
            if (expected is not null && (!ReferenceEquals(expected, candidate.Transport) ||
                expected.ConnectedClientProcessId != processId || processId <= 0 || _delivery.Current is null)) return null;
            old = _delivery.Current;
            Volatile.Write(ref _delivery, new DeliveryTargets(_delivery.Next, null, false));
            _handoverCollecting = false;
            _handoverEvents.Clear();
        }
        old?.Retire();
        return old?.Transport;
    }

    private IHostTransport? PrimaryTransport => Volatile.Read(ref _delivery).Primary;

    internal bool IsPrimaryTransport(IHostTransport? transport) =>
        transport is not null && ReferenceEquals(Volatile.Read(ref _delivery).Primary, transport);

    internal bool IsCandidateTransport(IHostTransport? transport) =>
        transport is not null && ReferenceEquals(Volatile.Read(ref _delivery).Candidate, transport);

    internal bool IsCurrentPrimaryRequest() =>
        _requestSession.Value is { } session && ReferenceEquals(Volatile.Read(ref _delivery).Current, session);

    internal void DetachTransport(IHostTransport? transport)
    {
        if (transport is null) return;
        try { transport.Detach(); } catch { }
    }

    internal void PostEventToTransport(IHostTransport? transport, string name, object? data)
    {
        if (transport is null || _detached) return;
        PostEventTo(transport, name, data);
    }

    internal void BroadcastEvent(string name, object? data)
    {
        if (_detached) return;
        if (name == "library.updated" && data is LibraryResponseDto direct)
            data = new LibraryProjection(direct, _services.IsLibraryCreated ? _services.Library.CurrentVersion : default,
                Interlocked.Increment(ref _projectionOrder), true);
        lock (_broadcastGate)
        {
            if (_detached) return;
            PostToActiveSessions(name, data);
            CollectHandoverEvent(name, data);
        }
    }

    private void PostToActiveSessions(string name, object? data)
    {
        var delivery = _delivery;
        PostSessionEvent(delivery.Current, name, data);
        if (delivery.CandidateActive && !ReferenceEquals(delivery.Candidate, delivery.Primary))
            PostSessionEvent(delivery.Next, name, data);
    }

    private void CollectHandoverEvent(string name, object? data)
    {
        if (!_handoverCollecting) return;
        if (name == "library.updated") _handoverEvents.RemoveAll(static pending => pending.Name == "library.updated");
        if (_handoverEvents.Count >= 512) _handoverEvents.RemoveAt(0);
        _handoverEvents.Add((name, data));
    }

    private static List<(string Name, object? Data)> BuildReadyStateEvents(
        List<(string Name, object? Data)> complete, List<(string Name, object? Data)> pending)
    {
        var latestPendingState = new Dictionary<string, object?>(StringComparer.Ordinal);
        foreach (var (name, data) in pending)
            if (StateEventNames.Contains(name)) latestPendingState[name] = data;
        var result = new List<(string Name, object? Data)>();
        var completeNames = new HashSet<string>(StringComparer.Ordinal);
        foreach (var (name, data) in complete)
        {
            completeNames.Add(name);
            result.Add((name, latestPendingState.TryGetValue(name, out var queued) ? queued : data));
        }
        foreach (var (name, data) in pending)
        {
            if (StateEventNames.Contains(name) && completeNames.Contains(name)) continue;
            result.Add((name, data));
        }
        return result;
    }

    private void OnTransportReset(ClientSession ended) => UiGuard.Run(() =>
    {
        var transport = ended.Transport;
        bool primary;
        lock (_broadcastGate)
        {
            var delivery = _delivery;
            if (!ReferenceEquals(delivery.Find(transport), ended)) return;
            primary = ReferenceEquals(ended, delivery.Current);
            if (!primary && transport is NamedPipeHostTransport && (delivery.CandidateActive || ended.ReadyAccepted))
            {
                Volatile.Write(ref _delivery, delivery with { CandidateActive = false });
            }
            else
            {
                var replacement = new ClientSession(this, transport);
                Volatile.Write(ref _delivery, primary
                    ? delivery with { Current = replacement }
                    : delivery with { Next = replacement });
                replacement.Subscribe();
            }
        }
        ended.Retire();
        if (!primary) return;
        HoldOpens();
        UpdateStartupHealth.ResetSession();
        if (_services.IsHeadlessMusicCreated) _services.HeadlessMusic.ResetPushState();
        if (Interlocked.Exchange(ref _keyWatchCts, null) is { } keyCts)
        {
            try { keyCts.Cancel(); } catch { }
            try { keyCts.Dispose(); } catch { }
        }
    });

    public void Detach()
    {
        if (_detached) return;
        Volatile.Write(ref _detached, true);
        DisposeFps();
        if (_services.IsHeadlessMusicCreated) _services.HeadlessMusic.Detach();
        if (_services.IsHeadlessCaptureCreated) _services.HeadlessCapture.Detach();
        Services.Achievements.AchievementWatch.Unlocked -= OnAchievementUnlocked;
        try { _bridgeLifetime.Cancel(); } catch { }
        if (Interlocked.Exchange(ref _keyWatchCts, null) is { } keyCts)
        {
            try { keyCts.Cancel(); } catch { }
            try { keyCts.Dispose(); } catch { }
        }
        DeliveryTargets retired;
        lock (_broadcastGate)
        {
            retired = _delivery;
            Volatile.Write(ref _delivery, new DeliveryTargets(null, null, false));
            _handoverCollecting = false;
            _handoverEvents.Clear();
        }
        retired.Current?.Retire();
        retired.Next?.Retire();
        DetachTransport(retired.Primary);
        if (!ReferenceEquals(retired.Candidate, retired.Primary)) DetachTransport(retired.Candidate);
        SteamPendingSettings.Detach(this);
        try { Interlocked.Exchange(ref _steamTransferPoll, null)?.Dispose(); } catch { }
        if (_updaterStateChanged is { } updaterChanged) _services.Updater.StateChanged -= updaterChanged;
        _updaterStateChanged = null;
        if (Volatile.Read(ref _coreServicesWired) != 0)
        {
            if (_services.IsLauncherCreated)
            {
                _services.Launcher.ProgressChanged -= OnProgress;
                _services.Launcher.DownloadQueueChanged -= OnDownloadQueueChanged;
                _services.Launcher.GameSessionCompleted -= OnGameSessionCompleted;
                _services.Launcher.GameSessionCompleted -= SteamOnlineAfterFamily;
                _services.Launcher.LaunchNotice -= OnLaunchNotice;
                _services.Launcher.GameLaunched -= OnGameLaunched;
                _services.Launcher.GameRunStateChanged -= OnGameRunStateChanged;
                _services.Launcher.GameLaunched -= OnGameLaunchedScan;
                _services.Launcher.GameLaunching -= OnGameLaunchingAllowance;
                _services.Launcher.GameSessionCompleted -= OnGameSessionEndedScan;
                _services.Launcher.GameLaunchFailed -= OnGameSessionEndedScan;
            }
            _services.Achievements.SummaryChanged -= OnAchievementsChanged;
            _services.GameDetails.Refreshed -= OnGameDetailsRefreshed;
            _services.DiscordHost.CallChanged -= OnDiscordCallChanged;
            _services.DiscordVoice.Changed -= OnDiscordVoiceChanged;
            _services.DiscordVoice.Notification -= OnDiscordNotification;
            if (_services.IsLibraryCreated)
            {
                _services.Library.LibraryUpdated -= OnLibraryUpdated;
                _services.Library.StoreMatrixUpdated -= OnLibraryUpdated;
                if (_libraryAntiCheatWarm is { } warmHandler) _services.Library.LibraryUpdated -= warmHandler;
                _libraryAntiCheatWarm = null;
                _services.Library.LibraryUpdated -= FollowSteamTransfers;
                _services.Library.LibraryUpdated -= SteamOverlaySoon;
                _services.Library.LibraryUpdated -= OnLibraryChangedForGames;
            }
        }
        LauncherBackup.StopAnnounced -= OnBackupStopped;
        InstalledSizeCache.MeasurementUpdated -= OnSizeMeasurementUpdated;
        ExoComponents.FailedTwice -= OnComponentFailed;
        Interlocked.Exchange(ref _steamClientPoll, null)?.Dispose();
        Interlocked.Exchange(ref _steamOutagePoll, null)?.Dispose();
        StopPendingWriteCheck();
        _runStatePoll?.Dispose();
        _runStatePoll = null;
        ForegroundWatcher.WindowActivity -= OnWindowActivity;
    }

    // Store tools report a sample per output line; the UI repaints at 4 Hz.
    // Running samples of one job post at most every 250 ms (the latest wins);
    // a new job, phase, cancel state or end posts at once and drops any older
    // pending sample so events never arrive out of order.
    private const int ProgressPostIntervalMs = 250;
    private readonly object _progressGate = new();
    // Games whose download asked for a banner this run (under _progressGate).
    private readonly ConcurrentDictionary<string, byte> _bannerAsked = new(StringComparer.OrdinalIgnoreCase);
    private InstallProgress? _progressPosted;
    private InstallProgress? _progressPending;
    private long _progressPostedAtMs;

    private void OnProgress(InstallProgress p)
    {
        lock (_progressGate)
        {
            var last = _progressPosted;
            var now = Environment.TickCount64;
            var urgent = !p.IsActive || last is null || !last.IsActive || last.Phase != p.Phase ||
                last.CanCancel != p.CanCancel ||
                !string.Equals(last.GameId, p.GameId, StringComparison.OrdinalIgnoreCase);
            if (urgent || now - _progressPostedAtMs >= ProgressPostIntervalMs)
            {
                PostProgressLocked(p, now);
                return;
            }
            var scheduled = _progressPending is not null;
            _progressPending = p;
            if (scheduled) return;
            var wait = (int)Math.Max(1, ProgressPostIntervalMs - (now - _progressPostedAtMs));
            _ = Task.Delay(wait).ContinueWith(_ => BackgroundGuard.Run(() =>
            {
                lock (_progressGate)
                {
                    if (_progressPending is { } pending && !_detached)
                        PostProgressLocked(pending, Environment.TickCount64);
                    _progressPending = null;
                }
            }), TaskScheduler.Default);
        }
    }

    private void PostProgressLocked(InstallProgress p, long now)
    {
        _progressPending = null;
        _progressPosted = p;
        _progressPostedAtMs = now;
        // The page reloads the library the moment it hears "completed": the library must already know it changed,
        // or that reload reuses the store's last answer and the new game shows as not installed.
        if (p.Phase == InstallPhase.Completed) _services.Library.Invalidate();
        else if (_bannerAsked.TryAdd(p.GameId, 0)) _ = WarmBannerAsync(p.GameId);
        PostEvent("install.progress", MapProgress(p, _services.Launcher.TransferControl));
    }

    /// <summary>
    /// A game that starts downloading gets its banner: Continue shows it wide, and library warms fetch banners for
    /// installed games only, so a download showed its poster blurred into a wash.
    /// </summary>
    private async Task WarmBannerAsync(string id)
    {
        try
        {
            if (_services.Library.ReadPageSource(id, includeSiblings: true) is not { } source) return;
            if (await CoverArtService.WarmBannerAsync(source.Game, _bridgeLifetime.Token).ConfigureAwait(false))
                await _services.Library.PublishArtworkChangeAsync(source.Game.Id, false, _bridgeLifetime.Token, source).ConfigureAwait(false);
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { AppLog.Debug($"Banner for a download failed: {ex.GetType().Name}: {ex.Message}"); }
    }

    // A Steam download Steam started itself gets live progress too (see LaunchOrchestrator.FollowSteamTransfers).
    private void FollowSteamTransfers()
    {
        try { _services.Launcher.FollowSteamTransfers(_services.Library.AllSourceEntries()); }
        catch (Exception ex) { AppLog.Debug("Following Steam downloads failed: " + ex.Message); }
    }

    private void PollSteamTransfers()
    {
        if (Volatile.Read(ref _detached)) return;
        try
        {
            if (SteamContentLogProgress.AnyDownloadingFolder()) FollowSteamTransfers();
        }
        catch (Exception ex) { AppLog.Debug("Steam transfer watch failed: " + ex.Message); }
    }

    private void OnDownloadQueueChanged() => PostEvent("install.queue", DownloadQueue());

    private object DownloadQueue() => new
    {
        queuedGameIds = _services.Launcher.QueuedGameIds,
        pausedDownloads = _services.Launcher.PausedDownloads,
        held = _services.Launcher.HoldReason,
    };

    // Run state goes out before launch.status: the UI counts each run-state
    // push as a newer read, so the game.get that launch.status triggers must
    // be issued after it or it would be dropped as stale.
    /// <summary>A store client needs the player (a prompt): the sentence goes out on the launch status the page already shows.</summary>
    private void OnLaunchNotice(GameEntry game, string message) =>
        PostEvent("launch.status", new { gameId = game.Id, ok = true, message, phase = "preparing" });

    private void OnGameLaunched(GameEntry game)
    {
        OnGameRunStateChanged(game.Id, _services.Launcher.GetGameRunState(game));
        PostEvent("launch.status", new { gameId = game.Id, ok = true, message = "Game started.", phase = "running" });
    }

    private void OnGameSessionCompleted(GameEntry game)
    {
        OnGameRunStateChanged(game.Id, _services.Launcher.GetGameRunState(game));
        PostEvent("launch.status", new { gameId = game.Id, ok = true, message = "Game closed.", phase = "stopped" });
        // Foreground tracking selects the next game or desktop after the window closes.
    }

    /// <summary>Same flags game.get projects for this exact id.</summary>
    private void OnGameRunStateChanged(string gameId, GameRunState state) =>
        PostEvent("game.runState", new { id = gameId, isRunning = state.IsRunning, canStop = state.CanStop });

    private void OnSizeMeasurementUpdated() => ScheduleLibraryPush(1_500);

    internal void OnLibraryUpdated() => ScheduleLibraryPush(80);

    private void ScheduleLibraryPush(int minIntervalMs)
    {
        // Cover warm used to fire this once per downloaded poster, each time
        // mapping and serialising the whole library on the UI thread. Throttle
        // to one push per 80 ms; a trailing pass still lands the last cover.
        var currentDelay = Volatile.Read(ref _libraryPushDelayMs);
        if (minIntervalMs < currentDelay || Volatile.Read(ref _libraryPushScheduled) == 0)
            Volatile.Write(ref _libraryPushDelayMs, minIntervalMs);
        Interlocked.Exchange(ref _libraryPushQueued, 1);
        if (Interlocked.CompareExchange(ref _libraryPushScheduled, 1, 0) != 0) return;
        BackgroundGuard.QueueAsync(async () =>
        {
            try
            {
                var retrying = false;
                do
                {
                    Interlocked.Exchange(ref _libraryPushQueued, 0);
                    var interval = Interlocked.Exchange(ref _libraryPushDelayMs, 80);
                    var wait = interval - (Environment.TickCount64 - Interlocked.Read(ref _libraryPushedAtMs));
                    if (wait > 0 && wait < 5_000)
                        await Task.Delay((int)wait).ConfigureAwait(false);
                    if (_detached) return;
                    Interlocked.Exchange(ref _libraryPushedAtMs, Environment.TickCount64);
                    try
                    {
                        // OnWarmBatch already refreshed the cover URLs before raising LibraryUpdated.
                        var update = CurrentLibraryProjection(reply: false, skipExternal: true);
                        var delivered = PublishLibraryUpdate(update, allowNewCovers: retrying);
                        retrying = delivered == DeliveryResult.Retry;
                        if (retrying || delivered == DeliveryResult.Delivered && !_services.Library.IsCurrentLibrary(update.Source))
                            Interlocked.Exchange(ref _libraryPushQueued, 1);
                    }
                    catch (Exception ex)
                    {
                        AppLog.Debug("library.updated failed: " + ex.Message);
                    }
                }
                while (!_detached && Interlocked.CompareExchange(ref _libraryPushQueued, 0, 1) == 1);
            }
            finally
            {
                Interlocked.Exchange(ref _libraryPushScheduled, 0);
                if (!_detached && Volatile.Read(ref _libraryPushQueued) != 0)
                    OnLibraryUpdated();
            }
        });
    }

    private sealed class LibraryProjection(LibraryResponseDto payload, LibraryService.LibraryVersion source,
        long order, bool skipExternal)
    {
        internal LibraryResponseDto Payload { get; } = payload with { Sequence = order, AccountRevision = source.AccountRevision };
        internal LibraryService.LibraryVersion Source { get; } = source;
        internal long Order => Payload.Sequence;
        internal bool SkipExternal { get; } = skipExternal;
    }

    private LibraryProjection CurrentLibraryProjection(bool reply, bool skipExternal)
    {
        var order = Interlocked.Increment(ref _projectionOrder);
        var games = _services.Library.LibraryForBroadcast(out var source);
        var payload = reply ? LibraryReply(games, skipExternal) : LibraryUpdate(games);
        return new(payload, source, order, skipExternal);
    }

    private LibraryResponseDto LibraryReply(IReadOnlyList<GameEntry> games, bool skipExternal)
    {
        var settings = _services.Settings.Shared;
        return BuildLibraryResponse(
            ProjectLibrary(games, skipExternal),
            games.Count,
            _services.Library.PeekStoreMatrix() ?? Array.Empty<LibraryService.StoreBackendStatus>(),
            _services.Launcher.CurrentProgress,
            _services.Launcher.QueuedGameIds,
            _services.Launcher.PausedDownloads,
            settings.SortMode,
            settings.Recent,
            _services.Launcher.TransferControl);
    }

    private LibraryResponseDto LibraryUpdate(IReadOnlyList<GameEntry> games) => new()
    {
        Games = ProjectLibrary(games, skipExternalRunStateScan: true),
        Count = games.Count,
        Stores = MapStoreMatrix(_services.Library.PeekStoreMatrix() ?? []),
        Recent = _services.Settings.Shared.Recent,
        QueuedGameIds = _services.Launcher.QueuedGameIds,
        PausedDownloads = _services.Launcher.PausedDownloads,
    };

    private void OnMessageFrom(ClientSession session, string raw, long order) => UiGuard.Run(() =>
    {
        if (_detached || string.IsNullOrWhiteSpace(raw) || !session.Connected ||
            !ReferenceEquals(Volatile.Read(ref _delivery).Find(session.Transport), session)) return;
        _ = BackgroundGuard.Observe(HandleAsync(raw, session, order));
    });

    private void OnWireRequestFrom(ClientSession session, ExoWireInboundRequest wireReq) => UiGuard.Run(() =>
    {
        if (_detached || !session.Connected || !ReferenceEquals(Volatile.Read(ref _delivery).Find(session.Transport), session))
        {
            wireReq.Dispose();
            return;
        }
        _ = BackgroundGuard.Observe(HandleWireRequestAsync(wireReq, session));
    });

    private async Task HandleWireRequestAsync(ExoWireInboundRequest wireReq, ClientSession session)
    {
        _requestSession.Value = session;
        var started = Stopwatch.GetTimestamp();
        try
        {
            var id = wireReq.ReqId.ToString(System.Globalization.CultureInfo.InvariantCulture);
            var method = wireReq.MethodName;
            if (wireReq.Encoding == ExoWireEncoding.BinaryTyped && wireReq.MethodId == ExoWireSchema.MethodRpcCancel)
            {
                var target = wireReq.BinaryCancelTargetId.ToString(System.Globalization.CultureInfo.InvariantCulture);
                session.Cancel(target);
                return;
            }

            if (wireReq.Encoding == ExoWireEncoding.JsonUtf8)
            {
                if (wireReq.PayloadLength > ExoBridgeProtocol.MaxRequestCharacters)
                {
                    if (!_detached)
                    {
                        AppLog.Warn($"RPC {method}: wire request of {wireReq.PayloadLength} bytes is over the limit.");
                        PostResponseCore(id, wireReq.ReqId, wireReq.MethodId, isWire: true, ok: false, error: "That is too large for Exo to take.", elapsedMs: Stopwatch.GetElapsedTime(started).TotalMilliseconds);
                    }
                    return;
                }
                using var doc = JsonDocument.Parse(wireReq.JsonPayloadMemory);
                await DispatchParsedAsync(id, wireReq.ReqId, wireReq.MethodId, isWire: true, method, doc.RootElement.Clone(), hasParams: true, binaryIdParam: null, binaryFlags: 0, started, wireReq.ArrivalOrder).ConfigureAwait(false);
                return;
            }

            await DispatchParsedAsync(
                id,
                wireReq.ReqId,
                wireReq.MethodId,
                isWire: true,
                method,
                default,
                hasParams: false,
                binaryIdParam: wireReq.BinaryIdParam,
                binaryFlags: wireReq.BinaryFlags,
                started, wireReq.ArrivalOrder).ConfigureAwait(false);
        }
        catch (JsonException)
        {
            if (!_detached)
            {
                var id = wireReq.ReqId.ToString(System.Globalization.CultureInfo.InvariantCulture);
                PostResponseCore(id, wireReq.ReqId, wireReq.MethodId, isWire: true, ok: false, error: "Invalid request payload.", elapsedMs: Stopwatch.GetElapsedTime(started).TotalMilliseconds);
            }
        }
        finally
        {
            wireReq.Dispose();
        }
    }

    private async Task HandleAsync(string raw, ClientSession session, long order)
    {
        _requestSession.Value = session;
        var started = Stopwatch.GetTimestamp();
        if (!ExoBridgeProtocol.TryParseRequest(raw, out var request))
        {
            if (request.Id.Length > 0 && !_detached)
            {
                AppLog.Warn($"RPC {request.Method}: request of {raw.Length} characters is over the limit.");
                PostResponse(request.Id, ok: false, error: "That is too large for Exo to take.", elapsedMs: Stopwatch.GetElapsedTime(started).TotalMilliseconds);
            }
            return;
        }
        await DispatchParsedAsync(request.Id, 0, 0, isWire: false, request.Method, request.Params, request.HasParams, binaryIdParam: null, binaryFlags: 0, started, order).ConfigureAwait(false);
    }

    private async Task DispatchParsedAsync(
        string id,
        ulong wireReqId,
        ushort wireMethodId,
        bool isWire,
        string method,
        JsonElement paramsEl,
        bool hasParams,
        string? binaryIdParam,
        byte binaryFlags,
        long started,
        long order)
    {
        var control = NamedPipeHostTransport.IsControlReply(method);
        string? perfKey = null;
        BridgeRequestRegistry.Lease? scope = null;
        if (_requestSession.Value is not { } session) return;
        var source = session.Transport;
        try
        {
            perfKey = hasParams ? PerfKey(paramsEl) : null;
            if (_detached) return;
            HostIdleDiagnostics.RecordWorkItem("rpc:" + method);
            if (_trace.IsEnabled)
                _trace.RecordRequest(RpcTrace.ClientKind(source), id, method, paramsEl, hasParams);
            if (_trace.IsEnabled && method == "debug.mark")
            {
                PostResponseCore(id, wireReqId, wireMethodId, isWire, ok: true, result: new { ok = true }, elapsedMs: Stopwatch.GetElapsedTime(started).TotalMilliseconds);
                return;
            }
            if (method == "rpc.cancel")
            {
                var target = ReadString(paramsEl, hasParams, "requestId") ?? ReadString(paramsEl, hasParams, "id");
                if (target is { Length: > 0 and <= 128 })
                    session.Cancel(target);
                return;
            }
            scope = session.Requests.Begin(id, method, _bridgeLifetime.Token);
            if (!ReferenceEquals(Volatile.Read(ref _delivery).Find(source), session)) return;
            if (session.EarlyCancels.Consume(id)) throw new OperationCanceledException();
            var requestToken = scope?.Token ?? _bridgeLifetime.Token;
            requestToken.ThrowIfCancellationRequested();

            if (isWire && binaryIdParam is not null && method is "game.get" or "game.extras")
            {
                EnsureCoreServicesWired();
                var fast = method == "game.get"
                    ? await GameGetByIdAsync(binaryIdParam).ConfigureAwait(false)
                    : await ReadPlayerPageAsync(binaryIdParam, false, order).ConfigureAwait(false);
                if (!_detached && scope?.Token.IsCancellationRequested != true)
                    PostResponseCore(id, wireReqId, wireMethodId, isWire, ok: true, result: fast, elapsedMs: Stopwatch.GetElapsedTime(started).TotalMilliseconds);
                return;
            }
            if (isWire && binaryFlags != 0 && method is "library.get" or "library.refresh")
            {
                EnsureCoreServicesWired();
                var force = method == "library.refresh" || (binaryFlags & 1) != 0;
                var full = (binaryFlags & 2) != 0;
                var fast = await _rpcWork.RunAsync(method, token => LibraryGetAsync(default, hasParams: false, force: force, full: full).WaitAsync(token), requestToken).ConfigureAwait(false);
                if (!_detached && scope?.Token.IsCancellationRequested != true)
                    await PostSuccessAsync(session, new(id, wireReqId, wireMethodId, isWire, Stopwatch.GetElapsedTime(started).TotalMilliseconds),
                        fast, control, requestToken).ConfigureAwait(false);
                return;
            }

            if (method.StartsWith("stores.auth", StringComparison.Ordinal) ||
                (method.StartsWith("accounts.", StringComparison.Ordinal) && method != "accounts.list"))
                EnsureAuthDispatchersWired();
            else if (method.StartsWith("library.", StringComparison.Ordinal)
                || method.StartsWith("game.", StringComparison.Ordinal)
                || method.StartsWith("downloads.", StringComparison.Ordinal)
                || method is "art.replace" or "art.reset" or "art.refetch" or "keys.activate")
                EnsureCoreServicesWired();
            if (method.StartsWith("downloads.", StringComparison.Ordinal))
                _services.Downloads.Start();
            else if (method is "music.playback" or "music.control" or "music.volume" && !_services.IsMusicEngineActive)
                EnsureHeadlessMusicWired();

            object? result = method switch
            {
                "library.get" => await _rpcWork.RunAsync(method, token => LibraryGetAsync(paramsEl, hasParams).WaitAsync(token), requestToken).ConfigureAwait(false),
                "library.refresh" => await _rpcWork.RunAsync(method, token => LibraryGetAsync(paramsEl, hasParams: true, force: true,
                    full: ReadBool(paramsEl, hasParams, "full") == true).WaitAsync(token), requestToken).ConfigureAwait(false),
                "keys.preview" => await KeysPreviewAsync(requestToken).ConfigureAwait(false),
                "keys.activate" => await KeysActivateAsync(paramsEl, hasParams).ConfigureAwait(false),
                "game.get" => await GameGetAsync(paramsEl, hasParams).ConfigureAwait(false),
                "runtimes.install" => await InstallRequirementsAsync(paramsEl, requestToken).ConfigureAwait(false),
                "game.launch" => await GameLaunchAsync(paramsEl, hasParams).ConfigureAwait(false),
                "game.stop" => await GameStopAsync(paramsEl, hasParams).ConfigureAwait(false),
                "game.install" => await GameInstallAsync(paramsEl, hasParams).ConfigureAwait(false),
                "game.update" => await GameUpdateAsync(paramsEl, hasParams).ConfigureAwait(false),
                "game.resumeDownload" => await GameResumeDownloadAsync(paramsEl, hasParams).ConfigureAwait(false),
                "game.uninstall" => await GameUninstallAsync(paramsEl, hasParams).ConfigureAwait(false),
                "game.repair" => await GameRepairAsync(paramsEl, hasParams).ConfigureAwait(false),
                "game.extras" or "game.details" => await ReadPlayerPageAsync(ReadString(paramsEl, hasParams, "id"),
                    method == "game.details", order).ConfigureAwait(false),
                "game.openFolder" => GameOpenFolder(paramsEl, hasParams),
                "game.properties" => await GamePropertiesAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "game.properties.set" => await GamePropertiesSetAsync(paramsEl, hasParams).ConfigureAwait(false),
                "game.upscalers.status" => await GameUpscalersStatusAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "game.upscalers.update" => await GameUpscalersUpdateAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "game.upscalers.restore" => await GameUpscalersRestoreAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "playtime.setSeed" => await PlaytimeSetSeedAsync(paramsEl, hasParams).ConfigureAwait(false),
                "art.replace" => await ArtworkReplaceAsync(paramsEl, hasParams).ConfigureAwait(false),
                "art.reset" => await ArtworkResetAsync(paramsEl, hasParams).ConfigureAwait(false),
                "art.refetch" => await ArtworkRefetchAsync(paramsEl, hasParams).ConfigureAwait(false),
                "art.base" => BuildArtBase(),
                "library.refreshAll" => await LibraryRefreshAllAsync(_bridgeLifetime.Token).ConfigureAwait(false),
                "game.cancelInstall" => _services.Launcher.Cancel(ReadString(paramsEl, hasParams, "id")),
                "game.pauseInstall" => _services.Launcher.Pause(ReadString(paramsEl, hasParams, "id") ?? ""),
                "game.dequeue" => _services.Launcher.Dequeue(ReadString(paramsEl, hasParams, "id") ?? ""),
                "downloads.list" => await DownloadsListAsync(requestToken).ConfigureAwait(false),
                "downloads.move" => _services.Launcher.MoveQueued(ReadString(paramsEl, hasParams, "id") ?? "",
                    hasParams && paramsEl.TryGetProperty("by", out var by) && by.ValueKind == JsonValueKind.Number && by.TryGetInt32(out var places) ? Math.Clamp(places, -500, 500) : 0),
                "downloads.pauseAll" => _services.Launcher.PauseAll(),
                "downloads.resumeAll" => _services.Launcher.ResumeAll(),
                "game.autoUpdate" => GameAutoUpdate(paramsEl, hasParams),
                "game.progress" => GameProgress(paramsEl, hasParams),
                "stores.auth" => await StoresAuthAsync(paramsEl, hasParams).ConfigureAwait(false),
                "auth.nativeProviders" => AuthNativeProviders(),
                "stores.outages" => StoresOutages(),
                "stores.playOffline" => await StoresPlayOfflineAsync(paramsEl, hasParams).ConfigureAwait(false),
                "steam.setOffline" => await SteamSetOfflineAsync(paramsEl, hasParams).ConfigureAwait(false),
                "steam.account" => SteamAccountState(),
                "steam.downloads" => OpenSteamProtocol("steam://nav/downloads"),
                "steam.signInQr" => await SteamSignInQrAsync(session.SteamRequest(id), requestToken).ConfigureAwait(false),
                "steam.signInCancel" => SteamSignInCancel(session.SteamRequest(id)),
                "steam.signInPoll" => await SteamSignInPollAsync(session.SteamRequest(id), requestToken).ConfigureAwait(false),
                "steam.signInPassword" => await SteamSignInPasswordAsync(paramsEl, hasParams, session.SteamRequest(id), requestToken).ConfigureAwait(false),
                "steam.signInGuard" => await SteamSignInGuardAsync(paramsEl, hasParams, session.SteamRequest(id), requestToken).ConfigureAwait(false),
                "steam.signOut" => await SteamSignOutAsync(session.SteamRequest(id), requestToken).ConfigureAwait(false),
                "web.preferences.get" => WebClientPreferences.Read(),

                "web.preferences.set" => await SaveWebPreferencesAsync(paramsEl).ConfigureAwait(false),
                "shell.heartbeat" => IsCurrentPrimaryRequest() ? HeartbeatReply(paramsEl, hasParams) : new { ok = false },
                "shell.painted" => ShellPainted(),
                "shell.ready" => IsCurrentPrimaryRequest() ? ShellReady() : new { ok = false },
                "shell.startupHealthy" => StartupHealthy(paramsEl, hasParams),
                "app.updateControlsProbe" => UpdateControlsProbe(),
                "shell.bootstrap" => await ShellBootstrapAsync(requestToken).ConfigureAwait(false),
                "shell.windowFocus" => IsCurrentPrimaryRequest() ? HandleShellWindowFocus(paramsEl, hasParams) : new { ok = false },
                "shell.prepare" => await PrepareHeadlessConnectedRoomsAsync().ConfigureAwait(false),
                "music.playback" => _services.IsMusicEngineActive
                    ? await GetWiredMusicEngine().PlaybackAsync().ConfigureAwait(false)
                    : await _services.HeadlessMusic.PlaybackAsync().ConfigureAwait(false),
                "music.control" => _services.IsMusicEngineActive
                    ? await GetWiredMusicEngine().ControlAsync(ReadString(paramsEl, hasParams, "action"),
                        ReadDouble(paramsEl, hasParams, "positionMs")).ConfigureAwait(false)
                    : await _services.HeadlessMusic.ControlAsync(ReadString(paramsEl, hasParams, "action"),
                        ReadDouble(paramsEl, hasParams, "positionMs")).ConfigureAwait(false),
                "music.volume" => _services.IsMusicEngineActive
                    ? await GetWiredMusicEngine().VolumeAsync(ReadDouble(paramsEl, hasParams, "level"),
                        ReadBool(paramsEl, hasParams, "muted")).ConfigureAwait(false)
                    : await _services.HeadlessMusic.VolumeAsync(ReadDouble(paramsEl, hasParams, "level"),
                        ReadBool(paramsEl, hasParams, "muted")).ConfigureAwait(false),
                "spotify.start" => await GetWiredMusicEngine().StartAsync("spotify").ConfigureAwait(false),
                "spotify.link" => await SpotifyLinks.LinkAsync(ReadString(paramsEl, hasParams, "url")).ConfigureAwait(false),
                "spotify.view" => await GetWiredMusicEngine().SpotifyViewAsync(ReadString(paramsEl, hasParams, "view"),
                    ReadString(paramsEl, hasParams, "uri"), ReadString(paramsEl, hasParams, "query"),
                    (int)(ReadDouble(paramsEl, hasParams, "offset") ?? 0)).ConfigureAwait(false),
                "spotify.act" => await GetWiredMusicEngine().SpotifyActAsync(ReadString(paramsEl, hasParams, "action"),
                    ReadString(paramsEl, hasParams, "uri"), ReadString(paramsEl, hasParams, "context"),
                    ReadDouble(paramsEl, hasParams, "index") is { } index ? (int)index : null,
                    ReadBool(paramsEl, hasParams, "on"), ReadString(paramsEl, hasParams, "uid"),
                    ReadString(paramsEl, hasParams, "query"), ReadString(paramsEl, hasParams, "name"),
                    ReadString(paramsEl, hasParams, "description"), ReadString(paramsEl, hasParams, "image")).ConfigureAwait(false),
                "ytmusic.start" or "applemusic.start" => await GetWiredMusicEngine().StartAsync(
                    method == "ytmusic.start" ? "youtube" : "apple").ConfigureAwait(false),
                "ytmusic.view" or "applemusic.view" => await GetWiredMusicEngine().WebMusicViewAsync(
                    method == "ytmusic.view" ? "youtube" : "apple", ReadString(paramsEl, hasParams, "view"),
                    ReadString(paramsEl, hasParams, "uri"), ReadString(paramsEl, hasParams, "query"),
                    (int)(ReadDouble(paramsEl, hasParams, "offset") ?? 0)).ConfigureAwait(false),
                "ytmusic.act" or "applemusic.act" => await GetWiredMusicEngine().WebMusicActAsync(
                    method == "ytmusic.act" ? "youtube" : "apple", ReadString(paramsEl, hasParams, "action"),
                    ReadString(paramsEl, hasParams, "uri"), ReadString(paramsEl, hasParams, "context"),
                    ReadDouble(paramsEl, hasParams, "index") is { } webIndex ? (int)webIndex : null,
                    ReadBool(paramsEl, hasParams, "on"), ReadString(paramsEl, hasParams, "uid"),
                    ReadString(paramsEl, hasParams, "query"), ReadString(paramsEl, hasParams, "text")).ConfigureAwait(false),
                "music.signIn" => await GetWiredMusicEngine().SignInAsync(ReadString(paramsEl, hasParams, "service")).ConfigureAwait(false),
                "weather.get" => await Task.Run(() => _weather.Value.GetAsync(ReadBool(paramsEl, hasParams, "force") == true, requestToken), requestToken).ConfigureAwait(false),
                "weather.places" => await _weather.Value.PlacesAsync(ReadString(paramsEl, hasParams, "query"), requestToken).ConfigureAwait(false),
                "weather.setPlace" => await Task.Run(() => SetWeatherPlace(_weather.Value, paramsEl, hasParams), requestToken).ConfigureAwait(false),
                "freeGames.get" => await Task.Run(() => _freeGames.Value.GetAsync(ReadBool(paramsEl, hasParams, "force") == true, requestToken), requestToken).ConfigureAwait(false),
                "freeGames.seen" => await Task.Run(() => FreeGamesSeen(_freeGames.Value, paramsEl, hasParams), requestToken).ConfigureAwait(false),
                "freeGames.set" => await Task.Run(() => _freeGames.Value.Set(ReadBool(paramsEl, hasParams, "enabled")), requestToken).ConfigureAwait(false),
                "music.warm" => await GetWiredMusicEngine().WarmAsync(ReadBool(paramsEl, hasParams, "roomVisible")).ConfigureAwait(false),
                "capture.status" => GetWiredHeadlessCapture().Status(),
                "capture.unseenCount" => await _rpcWork.RunAsync(method, () => GetWiredHeadlessCapture().UnseenCount(ReadString(paramsEl, hasParams, "since")), requestToken).ConfigureAwait(false),
                "capture.settings" => await GetWiredHeadlessCapture().UpdateSettingsAsync(paramsEl).ConfigureAwait(false),
                "capture.act" => await GetWiredHeadlessCapture().ActAsync(ReadString(paramsEl, hasParams, "action"), requestToken).ConfigureAwait(false),
                "capture.list" => await _rpcWork.RunAsync(method, () => GetWiredHeadlessCapture().List(
                    ReadString(paramsEl, hasParams, "kind"),
                    ReadDouble(paramsEl, hasParams, "offset") is { } captureOffset ? (int)captureOffset : null,
                    ReadDouble(paramsEl, hasParams, "limit") is { } captureLimit ? (int)captureLimit : null), requestToken).ConfigureAwait(false),
                "capture.reveal" => GetWiredHeadlessCapture().Reveal(ReadString(paramsEl, hasParams, "id")),
                "capture.saveEdit" => await _rpcWork.RunAsync(method, () => GetWiredHeadlessCapture().SaveEdit(
                    ReadString(paramsEl, hasParams, "id"),
                    ReadString(paramsEl, hasParams, "relPath"),
                    ReadString(paramsEl, hasParams, "pngBase64"),
                    ReadString(paramsEl, hasParams, "token"),
                    ReadDouble(paramsEl, hasParams, "chunkIndex") is { } ci ? (int)ci : null,
                    ReadDouble(paramsEl, hasParams, "totalChunks") is { } tc ? (int)tc : null,
                    ReadString(paramsEl, hasParams, "chunkBase64"),
                    ReadBool(paramsEl, hasParams, "cancel") ?? false), requestToken).ConfigureAwait(false),
                "capture.reelInfo" => await _rpcWork.RunAsync(method, ct => GetWiredHeadlessCapture().ReelInfoAsync(paramsEl, ct), requestToken).ConfigureAwait(false),
                "capture.reel" => await _rpcWork.RunAsync(method, ct => GetWiredHeadlessCapture().MakeReelAsync(
                    ReadString(paramsEl, hasParams, "token"), ReadString(paramsEl, hasParams, "job"), ct), requestToken).ConfigureAwait(false),
                "capture.shrink" => await _rpcWork.RunAsync(method, ct => GetWiredHeadlessCapture().ShrinkAsync(
                    ReadString(paramsEl, hasParams, "id"), ReadString(paramsEl, hasParams, "job"), ct), requestToken).ConfigureAwait(false),
                "capture.replaceShrink" => await _rpcWork.RunAsync(method, _ => GetWiredHeadlessCapture().ReplaceShrinkAsync(
                    ReadString(paramsEl, hasParams, "token")), requestToken).ConfigureAwait(false),
                "capture.cancelClip" => await GetWiredHeadlessCapture().CancelClipAsync(ReadString(paramsEl, hasParams, "job"), requestToken).ConfigureAwait(false),
                "capture.trimInfo" => await _rpcWork.RunAsync(method, ct => GetWiredHeadlessCapture().TrimAsync(
                    ReadString(paramsEl, hasParams, "id"), null, ct), requestToken).ConfigureAwait(false),
                "capture.trim" => await _rpcWork.RunAsync(method, ct => GetWiredHeadlessCapture().TrimAsync(
                    ReadString(paramsEl, hasParams, "id"),
                    new CaptureCut(ReadString(paramsEl, hasParams, "source"),
                        ReadDouble(paramsEl, hasParams, "startMs"), ReadDouble(paramsEl, hasParams, "endMs"),
                        ReadString(paramsEl, hasParams, "preset")),
                    ct), requestToken).ConfigureAwait(false),
                "capture.delete" => await _rpcWork.RunAsync(method, () => GetWiredHeadlessCapture().Delete(ReadString(paramsEl, hasParams, "id")), requestToken).ConfigureAwait(false),
                "backup.status" => await _rpcWork.RunAsync(method, BackupStatus, requestToken, coalesceKey: method).ConfigureAwait(false),
                "backup.decline" => BackupDecline(),
                "backup.now" => await _rpcWork.RunAsync(method, BackupNow, requestToken).ConfigureAwait(false),
                "backup.export" => await BackupExportAsync().ConfigureAwait(false),
                "backup.import" => await BackupImportAsync().ConfigureAwait(false),
                "backup.restore" => await BackupRestoreOfferAsync(paramsEl, hasParams).ConfigureAwait(false),
                "app.pendingOpen" => AppPendingOpen(),
                "telemetry.sent" => new { ok = true, payloads = Telemetry.Sent() },
                "telemetry.delete" => await TelemetryDeleteAsync(requestToken).ConfigureAwait(false),
                "telemetry.track" => await Task.Run(() => TelemetryTrack(paramsEl, hasParams)).ConfigureAwait(false),
                "achievements.preview" => AchievementsPreview(paramsEl, hasParams),
                "stores.check" => await StoresCheckAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "stores.matrix" => await _rpcWork.RunAsync(method, StoreMatrixMappedAsync, requestToken, coalesceKey: method).ConfigureAwait(false),
                "fps.counter" => await Task.Run(() => _fps.Value.Configure(hasParams
                    ? paramsEl.Deserialize<FpsCounter.Change>(ExoBridgeProtocol.JsonOptions) ?? new() : new())).ConfigureAwait(false),
                "settings.get" => BuildSettings(),
                "settings.set" => await Task.Run(() => SetSettings(paramsEl, hasParams)).ConfigureAwait(false),
                "accounts.list" => await _rpcWork.RunAsync(method, () => _readStoreAccounts(requestToken), requestToken)
                    .WaitAsync(requestToken).ConfigureAwait(false),
                "accounts.switch" => await AccountsSwitchAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "accounts.add" => await AccountsAddAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "accounts.remove" => await AccountsRemoveAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "accounts.signOut" => await AccountsSignOutAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "accounts.epicImport" => await AccountsEpicImportAsync(requestToken).ConfigureAwait(false),
                "accounts.epicAdd" => await AccountsEpicAddAsync(requestToken).ConfigureAwait(false),
                "accounts.epicNewLauncher" => await AccountsEpicNewLauncherAsync(requestToken).ConfigureAwait(false),
                "clients.status" => await _rpcWork.RunAsync(method, ClientsStatus, requestToken, coalesceKey: method).ConfigureAwait(false),
                "clients.fix" => await ClientsFixAsync(requestToken).ConfigureAwait(false),
                "accounts.epicRemove" => await AccountsEpicRemoveAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "shell.windowState" => WindowState(paramsEl, hasParams),
                "ui.snapshot" => IsCurrentPrimaryRequest() ? StoreUiSnapshot(ReadString(paramsEl, hasParams, "snapshot")) : new { ok = false },
                "ui.handoverVerdict" => IsCurrentPrimaryRequest() ? HandoverVerdict(ReadBool(paramsEl, hasParams, "ok") ?? false, ReadString(paramsEl, hasParams, "reason"), ReadString(paramsEl, hasParams, "snapshot")) : new { ok = false },
                "ui.handoverReady" => HandoverReady(ReadString(paramsEl, hasParams, "pipe"), (uint)(ReadDouble(paramsEl, hasParams, "wireVersion") ?? 0), ReadString(paramsEl, hasParams, "schemaHash")),
                "ui.handoverAck" => HandoverAck(ReadString(paramsEl, hasParams, "step")),
                "ui.handOver" => await HandOverUiAsync().ConfigureAwait(false),
                "shell.openUrl" => OpenUrl(paramsEl, hasParams),
                "shell.showStore" => await ShowStoreAsync(paramsEl, hasParams).ConfigureAwait(false),
                "shell.pickFolder" => await PickFolderAsync().ConfigureAwait(false),
                "shell.pickProgram" => await PickProgramAsync().ConfigureAwait(false),
                "shell.setChromeLayout" => SetChrome(paramsEl, hasParams),
                "app.log" => LogFromUi(paramsEl, hasParams),
                "app.repairCache" => await RepairCacheAsync(paramsEl, hasParams).ConfigureAwait(false),
                "app.openLogs" => OpenLogsFolder(),
                "app.logsFor" => await LogsForAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "report.preview" => await ReportPreviewAsync().ConfigureAwait(false),
                "report.send" => await ReportSendAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "app.checkUpdate" => await CheckUpdateAsync(ReadBool(paramsEl, hasParams, "manual") == true, requestToken).ConfigureAwait(false),
                "app.installUpdate" => await InstallUpdateAsync(requestToken).ConfigureAwait(false),
                "discord.host.status" => DiscordHostStatus(paramsEl, hasParams),
                "discord.host.bounds" => DiscordHostBounds(paramsEl, hasParams),
                "discord.host.hide" => DiscordHostHide(),
                "discord.host.open" => DiscordHostOpen(),
                "discord.host.channel" => await DiscordHostChannelAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "discord.host.configure" => await Task.Run(() => DiscordHostConfigure(paramsEl, hasParams)).ConfigureAwait(false),
                "discord.host.quitting" => DiscordHostQuitting(),
                "discord.host.voice.state" => DiscordVoiceGet(),
                "discord.host.voice.set" => await DiscordVoiceSetAsync(paramsEl, hasParams, requestToken).ConfigureAwait(false),
                "discord.host.voice.leave" => await DiscordVoiceLeaveAsync(requestToken).ConfigureAwait(false),
                "discord.host.voice.link" => DiscordVoiceLink(),
                _ => throw new UserFacingException($"Unknown method: {method}")
            };

            if (!_detached && scope?.Token.IsCancellationRequested != true)
                await PostSuccessAsync(session, new(id, wireReqId, wireMethodId, isWire, Stopwatch.GetElapsedTime(started).TotalMilliseconds),
                    result, control, requestToken).ConfigureAwait(false);
            if (result is ExoUpdateResponse { ShouldExit: true })
                ScheduleUpdateExit();
        }
        catch (OperationCanceledException)
        {
            if (!_detached && id is not null) PostResponseCore(id, wireReqId, wireMethodId, isWire, ok: false, error: "The request was canceled or timed out.", elapsedMs: Stopwatch.GetElapsedTime(started).TotalMilliseconds, control: control);
        }
        catch (BridgeRequestRegistry.DuplicateRequestException)
        {
            AppLog.Warn($"RPC {method}: a request reused the id of one still running; dropped.");
        }
        catch (Exception ex)
        {
            AppLog.Warn($"RPC {method} {id}: {ex.Message}");
            if (FailureReportRules.IsHostCallBug(ex)) CrashReport.Submit("HostCallFailed", FailureReportRules.HostCallReason(method ?? "unknown", ex), "rpc");
            if (!_detached && id is not null)
                PostResponseCore(id, wireReqId, wireMethodId, isWire, ok: false, error: UserMessage(ex, "Exo could not finish that. The details are in the log."), elapsedMs: Stopwatch.GetElapsedTime(started).TotalMilliseconds, control: control);
        }
        finally
        {
            scope?.Dispose();
            // A slow answer is what the UI waited on; installs, launches and
            // store sign-ins are long by nature and are left out.
            var elapsed = Stopwatch.GetElapsedTime(started).TotalMilliseconds;
            if (elapsed >= 250 && method is not null && !IsLongRunningRpc(method))
                AppLog.Info($"PERF rpc method={method} elapsedMs={elapsed:F0} pool={ThreadPool.ThreadCount}/{ThreadPool.PendingWorkItemCount}{(perfKey is null ? "" : " key=" + perfKey)}");
        }
    }

    private static bool IsLongRunningRpc(string method) =>
        method.StartsWith("game.", StringComparison.Ordinal) && method is not "game.get" ||
        method.Contains("install", StringComparison.OrdinalIgnoreCase) ||
        method.Contains("Update", StringComparison.Ordinal) && method is not "app.checkUpdate" ||
        method is "shell.pickFolder" or "shell.pickProgram" or "library.refresh" or "dlss.restore" or "library.refreshAll";
    private int _libraryTimingLogged;

    private async Task<object> LibraryGetAsync(JsonElement p, bool hasParams, bool force = false, bool full = false, bool skipExternalRunStateScan = false)
    {
        if (hasParams && p.ValueKind == JsonValueKind.Object
            && p.TryGetProperty("force", out var f) && f.ValueKind == JsonValueKind.True)
            force = true;

        var libraryStarted = Stopwatch.GetTimestamp();
        var library = _services.Library;
        var order = Interlocked.Increment(ref _projectionOrder);
        var source = library.CurrentVersion;
        var games = await library.GetLibraryAsync(force, full).ConfigureAwait(false);
        var libraryMs = Stopwatch.GetElapsedTime(libraryStarted).TotalMilliseconds;
        var projectionStarted = Stopwatch.GetTimestamp();
        var projected = await Task.Run(() => library.IsCurrentLibrary(source)
            ? new LibraryProjection(LibraryReply(games, skipExternalRunStateScan), source, order, skipExternalRunStateScan)
            : CurrentLibraryProjection(reply: true, skipExternalRunStateScan)).ConfigureAwait(false);
        var projectionMs = Stopwatch.GetElapsedTime(projectionStarted).TotalMilliseconds;
        if (Interlocked.Exchange(ref _libraryTimingLogged, 1) == 0)
        {
            var count = projected.Payload.Count;
            AppLog.Info($"PERF first library.get libraryMs={libraryMs:F0} projectionMs={projectionMs:F0} count={count}");
            Telemetry.Track("library.loaded", ("ms", (long)(libraryMs + projectionMs)), ("games", Telemetry.GameCountBucket(count)),
                ("stores", games.Select(game => game.Store).Distinct().Count()));
        }
        return projected;
    }

    private List<GamePageDto> ProjectLibrary(IReadOnlyList<GameEntry> games, bool skipExternalRunStateScan = false)
    {
        if (games.Count == 0) return [];
        IReadOnlyDictionary<string, GameRunState>? runStates = null;
        if (!skipExternalRunStateScan)
        {
            var entries = new List<GameEntry>(games.Count);
            foreach (var game in games)
            {
                entries.Add(game);
                foreach (var variant in game.Variants) entries.Add(variant.ToGameEntry(game));
            }
            runStates = _services.Launcher.GetGameRunStates(entries, underRootOnly: true);
        }
        var mapped = new List<GamePageDto>(games.Count);
        var display = AntiCheatCheck.LibraryDisplay();
        foreach (var game in games) mapped.Add(MapGame(LibraryService.LibraryCardForPage(game), runStates, display));
        return mapped;
    }

    internal static LibraryResponseDto BuildLibraryResponse(
        IReadOnlyList<GamePageDto> mappedGames,
        int count,
        IReadOnlyList<LibraryService.StoreBackendStatus> storeMatrix,
        InstallProgress progress,
        IReadOnlyList<string> queuedGameIds,
        IReadOnlyList<PausedDownload> pausedDownloads,
        string sortMode,
        IReadOnlyList<string> recent,
        Func<string, TransferControlInfo>? transferControl = null) =>
        new LibraryResponseDto
        {
            Games = mappedGames,
            Count = count,
            Stores = MapStoreMatrix(storeMatrix),
            Progress = MapProgress(progress, transferControl),
            QueuedGameIds = queuedGameIds,
            PausedDownloads = pausedDownloads,
            SortMode = sortMode,
            Recent = recent,
        };

    private Task<object> GameGetAsync(JsonElement p, bool hasParams) =>
        GameGetByIdAsync(ReadString(p, hasParams, "id"));

    private async Task<object> GameGetByIdAsync(string? gameId)
    {
        if (string.IsNullOrWhiteSpace(gameId))
            return new GameGetReplyDto { Ok = false, Message = "Missing game id." };

        await Task.CompletedTask.ConfigureAwait(ConfigureAwaitOptions.ForceYielding);
        var library = _services.Library;
        if (library.CurrentVersion.Publication is null)
            await library.GetLibraryAsync().ConfigureAwait(false);
        if (library.ReadPageSource(gameId, includeSiblings: true) is not { } source)
            return new GameGetReplyDto { Ok = false, Message = "Game not found." };
        var game = source.Game;
        var mapped = MapGame(game, discoverExternalRunningGame: false);
        if (!library.RevalidatePageSource(source))
            return new GameGetReplyDto { Ok = false, Message = "The library changed. Open the game again." };
        if (!mapped.IsRunning && game.Installed && !string.IsNullOrWhiteSpace(game.Path))
        {
            BackgroundGuard.Queue(() =>
            {
                try
                {
                    var live = _services.Launcher.GetGameRunState(game, true);
                    if (live.IsRunning && !_detached)
                        OnGameRunStateChanged(game.Id, live);
                }
                catch { }
            });
        }
        return new GameGetReplyDto { Ok = true, Game = mapped, AccountRevision = source.Version.AccountRevision };
    }

    private const int UiLogMaxChars = 4000;

    /// <summary>
    /// The web UI's error channel. Bounded, tagged, and written to the same
    /// rolling app.log so a render crash or swallowed RPC failure is diagnosable
    /// from the crash folder without any analytics.
    /// </summary>
    internal static object LogFromUi(JsonElement p, bool hasParams)
    {
        var level = ReadString(p, hasParams, "level")?.Trim().ToLowerInvariant();
        var message = ReadString(p, hasParams, "message")?.Trim();
        if (string.IsNullOrEmpty(message)) return new { ok = false, message = "Missing message." };
        var context = ReadString(p, hasParams, "context")?.Trim();
        var stack = ReadString(p, hasParams, "stack")?.Trim();
        var line = "UI " + (string.IsNullOrEmpty(context) ? "" : "[" + context + "] ") + message;
        if (!string.IsNullOrEmpty(stack)) line += " | " + stack.ReplaceLineEndings(" ");
        line = CrashReport.Scrub(line, Environment.UserName,
            Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), Environment.MachineName);
        if (line.Length > UiLogMaxChars)
        {
            const string marker = " [truncated]";
            var end = UiLogMaxChars - marker.Length;
            while (end > 0 && !char.IsWhiteSpace(line[end])) end--;
            line = line[..end].TrimEnd() + marker;
        }
        switch (level)
        {
            case "error":
                AppLog.Error(line);
                // A page error is reported on its own (an uncaught error, a rejected promise, a failure a room caught and
                // showed): nobody has to copy a log. The scrubber and the daily limits apply as to every report.
                CrashReport.Submit("UiError", CrashReport.UiErrorKind, "ui");
                break;
            case "warn": AppLog.Warn(line); break;
            default: AppLog.Info(line); break;
        }
        return new { ok = true };
    }

    /// <summary>A failed open for the page: what could not open, never the system message (it can carry a path). The log has the cause.</summary>
    private static object OpenFailed(string what, Exception ex)
    {
        AppLog.Warn($"Could not open {what}: {ex.GetType().Name}: {ex.Message}");
        return new { ok = false, message = $"Windows couldn’t open {what}." };
    }

    private static void EnsureUiSyncContext(DispatcherQueue queue)
    {
        if (SynchronizationContext.Current is not DispatcherQueueSynchronizationContext)
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(queue));
    }

    private Task<T> RunOnUiAsync<T>(Func<Task<T>> work, T whenUnavailable, CancellationToken ct = default)
    {
        if (ct.IsCancellationRequested)
            return Task.FromCanceled<T>(ct);
        var queue = Queue;
        if (queue.HasThreadAccess)
        {
            EnsureUiSyncContext(queue);
            try { return ct.CanBeCanceled ? work().WaitAsync(ct) : work(); }
            catch (OperationCanceledException ex)
            {
                var token = ex.CancellationToken.IsCancellationRequested ? ex.CancellationToken : ct;
                return Task.FromCanceled<T>(token.IsCancellationRequested ? token : new CancellationToken(canceled: true));
            }
            catch (Exception ex) { return Task.FromException<T>(ex); }
        }
        var done = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        if (!queue.TryEnqueue(() => UiGuard.Run(() => _ = RunAsync())))
            return Task.FromResult(whenUnavailable);
        return ct.CanBeCanceled ? done.Task.WaitAsync(ct) : done.Task;

        async Task RunAsync()
        {
            if (ct.IsCancellationRequested)
            {
                done.TrySetCanceled(ct);
                return;
            }
            EnsureUiSyncContext(queue);
            try
            {
                done.TrySetResult(await work().ConfigureAwait(true));
            }
            catch (OperationCanceledException ex)
            {
                var token = ex.CancellationToken.IsCancellationRequested ? ex.CancellationToken : ct;
                if (token.IsCancellationRequested) done.TrySetCanceled(token);
                else done.TrySetCanceled();
            }
            catch (Exception ex)
            {
                if (ct.IsCancellationRequested) done.TrySetCanceled(ct);
                else done.TrySetException(ex);
            }
        }
    }

    private Task<T> RunSyncOnUiAsync<T>(Func<T> work, T whenUnavailable, CancellationToken ct = default) =>
        RunOnUiAsync(() => Task.FromResult(work()), whenUnavailable, ct);

    private Task<bool> CopyClipboardTextOnUiAsync(string text, string context, CancellationToken ct = default) =>
        RunSyncOnUiAsync(() =>
        {
            try
            {
                var package = new Windows.ApplicationModel.DataTransfer.DataPackage();
                package.SetText(text);
                Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(package);
                Windows.ApplicationModel.DataTransfer.Clipboard.Flush();
                return true;
            }
            catch (Exception ex)
            {
                AppLog.Warn($"{context}: the clipboard refused the report: {ex.Message}");
                return false;
            }
        }, whenUnavailable: false, ct);

    /// <summary>
    /// app.logsFor: what an error's Copy logs button copies (<see cref="AppLog.ReportFor"/>), put on Windows' clipboard here
    /// (still on the UI thread, which owns it): the page's own clipboard write fails without a word when the window lost
    /// the focus while the report was built, which left the old clipboard to be pasted. copied says it took.
    /// </summary>
    private async Task<object> LogsForAsync(JsonElement p, bool hasParams, CancellationToken ct)
    {
        var error = ReadString(p, hasParams, "error") ?? "";
        var area = ReadString(p, hasParams, "area") ?? "";
        var profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var (text, report) = await Task.Run(() =>
        {
            var built = AppLog.ReportFor(error, area, AppLog.RecentLines(), DateTime.UtcNow,
                _services.AppVersion, Environment.OSVersion.Version.ToString(), Environment.UserName, profile);
            CrashReport.Payload? payload = CrashReport.BuildPayload(CrashReport.AppErrorKind, error, area);
            return (built, payload);
        }).ConfigureAwait(false);
        if (report is not null) _ = CrashReport.SendAsync(report);
        var copied = await CopyClipboardTextOnUiAsync(text, "Copy logs", ct).ConfigureAwait(false);
        AppLog.Info($"Logs {(copied ? "copied" : "built")} for an error in {(area.Length == 0 ? "the app" : area)}.");
        return new { ok = true, text, copied };
    }

    /// <summary>report.preview: the log excerpt Report a problem's Attach logs sends, scrubbed as a crash report's (UserReport.Excerpt).</summary>
    private async Task<object> ReportPreviewAsync()
    {
        var profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var excerpt = await Task.Run(() => UserReport.Excerpt(AppLog.RecentLines(), DateTime.UtcNow, _services.AppVersion,
            Environment.OSVersion.Version.ToString(), Environment.UserName, profile, Environment.MachineName)).ConfigureAwait(true);
        return new { ok = true, excerpt };
    }

    /// <summary>
    /// report.send: Report a problem's Send. The excerpt is the preview the player saw (null with Attach logs off); the host
    /// scrubs it again before it leaves (UserReport.ToJson). Answers its reference.
    /// </summary>
    private async Task<object> ReportSendAsync(JsonElement p, bool hasParams, CancellationToken ct)
    {
        var message = ReadString(p, hasParams, "message") ?? "";
        var result = await UserReport.SendAsync(message, ReadString(p, hasParams, "excerpt"), ReadString(p, hasParams, "contact"), _services.AppVersion, ct).ConfigureAwait(true);
        return new { ok = result.Ok, issue = result.Issue, @ref = result.Ref, message = result.Message };
    }

    private static object OpenLogsFolder()
    {
        try
        {
            Directory.CreateDirectory(PathHelper.LogsDir);
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(PathHelper.LogsDir) { UseShellExecute = true });
            return new { ok = true };
        }
        catch (Exception ex)
        {
            return OpenFailed("the logs folder", ex);
        }
    }

    private async Task<object> InstallRequirementsAsync(JsonElement p, CancellationToken ct)
    {
        if (HostMode.IsDisposable || HostMode.TestRun) return new { ok = false, message = HostMode.Refusal };
        if (p.ValueKind != JsonValueKind.Object || !p.TryGetProperty("gameId", out var gameId) ||
            gameId.ValueKind != JsonValueKind.String || string.IsNullOrWhiteSpace(gameId.GetString()) ||
            _services.Library.Find(gameId.GetString()!) is not { Installed: true } game ||
            !p.TryGetProperty("ids", out var ids))
            return new { ok = false, message = "Refresh the library and press Play again." };

        var deps = _services.Dependencies;
        return await Task.Run(async () =>
        {
            DependencyService.ForgetSnapshot();
            var missing = deps.GetMissingRequired(game).ToList();
            if (DependencyService.MissingAntiCheat(game) is { } extra) missing.Add(extra);
            return await InstallRequiredAsync(ids, missing,
                selected => deps.InstallAsync(selected, "missing", null, ct, deferForGame: false)).ConfigureAwait(false);
        }, ct).ConfigureAwait(false);
    }

    internal static async Task<RequirementReply> InstallRequiredAsync(JsonElement ids, IReadOnlyList<DependencyInfo> missing,
        Func<string[], Task<DependencyService.Result>> install)
    {
        var changed = new RequirementReply(false, "Requirements changed. Press Play to check again.");
        if (ids.ValueKind != JsonValueKind.Array || ids.GetArrayLength() is < 1 or > 64) return changed;
        var selected = new HashSet<string>(StringComparer.Ordinal);
        foreach (var item in ids.EnumerateArray())
        {
            if (item.ValueKind != JsonValueKind.String || item.GetString() is not { Length: > 0 } id ||
                !selected.Add(id) || !missing.Any(d => d.CanOfferInstall && d.Id == id)) return changed;
        }

        var result = await install([.. selected]).ConfigureAwait(false);
        if (!result.Ok || result.Deferred || result.Declined || result.Canceled)
            return new(false, result.Results.FirstOrDefault(r => r.Outcome == "failed")?.Message
                ?? result.Message ?? "Couldn’t install the requirements. Press Play to try again.");
        if (result.Results.Any(r => r.Outcome == "restart"))
            return new(true, "Restart Windows to finish installation.", true);
        return new(true, "Installed.");
    }

    internal sealed record RequirementReply(bool Ok, string Message, bool Restart = false);

    private async Task<object> GameLaunchAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, message = "Missing game id." };

        if (!_launchesInFlight.TryAdd(gameId!, 0))
        {
            AppLog.Debug($"game.launch ignored while launch in flight: gameId={gameId}.");
            return new { ok = true, message = "Already starting.", handoffOnly = true };
        }
        try
        {
            return await GameLaunchCoreAsync(gameId!, p, hasParams).ConfigureAwait(true);
        }
        finally
        {
            _launchesInFlight.TryRemove(gameId!, out _);
        }
    }

    private async Task<object> GameLaunchCoreAsync(string gameId, JsonElement p, bool hasParams)
    {
        var game = _services.Library.Find(gameId);
        if (game is null)
        {
            await _services.Library.GetLibraryAsync().ConfigureAwait(true);
            game = _services.Library.Find(gameId);
        }
        if (game is null)
            return new { ok = false, message = "Game not found. Refresh the library." };

        if (game.Store == StoreKind.Epic)
        {
            // A disk-hydrated card may still name Legendary's old folder.
            // Refresh the manifest overlay before launch and process tracking.
            await _services.Library.GetLibraryAsync(force: true).ConfigureAwait(true);
            game = _services.Library.Find(gameId);
            if (game is null)
                return new { ok = false, message = "Game not found. Refresh the library." };
        }


        // Steam can't sign in because its servers are down: Play offers its offline mode instead of waiting on it.
        // Both Steam checks read its logs, process table and appinfo: off the UI thread.
        if (await Task.Run(() => SteamPlayOfflineFirst(game)).ConfigureAwait(true) is { } offlineFirst) return offlineFirst;

        // Controller settings wait for Steam's next close while it runs (never closing it).
        if (game.Store == StoreKind.Steam && ExoLauncher.Adapters.Cli.SteamProtocol.IsValidAppId(game.LaunchTarget) &&
            await Task.Run(SteamDialogPending).ConfigureAwait(true))
        {
            try { await ApplySteamOverlayAsync(_bridgeLifetime.Token).ConfigureAwait(true); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidDataException)
            {
                AppLog.Warn($"Steam: settings before {game.Title} not written: {ex.Message}");
            }
        }

        // A game that isn't Steam's, sent through Steam Input: Steam starts it from its shortcut.
        if (await PlayThroughSteamAsync(game).ConfigureAwait(true) is { } throughSteam) return throughSteam;

        // A Steam Family game that plays offline: Steam goes offline first, and back online once it closes (SteamMode).
        var (offlineForFamily, steamNote) = await Task.Run(() => SteamModeForPlayAsync(game)).ConfigureAwait(true);

        PostEvent("launch.status", new
        {
            gameId = game.Id,
            ok = true,
            message = "Preparing launch…",
            phase = "preparing",
        });

        var skipDeps = ReadBool(p, hasParams, "skipDeps") == true;
        var result = await _services.Launcher.LaunchAsync(game, skipDeps).ConfigureAwait(true);
        if (!result.Ok && Helpers.HostMode.IsDisposable && string.Equals(result.Message, Helpers.HostMode.Refusal, StringComparison.Ordinal))
            result = result.WithReason(Helpers.HostMode.RefusalReason);
        NoteSteamPlayAnswer(result);
        // A saved launch option this Play left out for the game's anti-cheat: said once on the game's page as it runs.
        if (result.Ok && _services.Launcher.TakeDroppedNote(game.Id) is { } dropped) steamNote ??= dropped;
        if (offlineForFamily && !result.Ok && !result.NeedsDependencies)
        {
            result = await PlayOnlineAfterOfflineAsync(game, skipDeps, result).ConfigureAwait(true);
            steamNote = RunningOnline(SteamOfflineMode.Words(SteamOfflineMode.Online.WouldNotStart));
        }
        if (result.Ok && steamNote is not null) result = new LaunchResult
        {
            Ok = true, Message = steamNote, ProcessId = result.ProcessId, BackendStarted = result.BackendStarted, HandoffOnly = result.HandoffOnly,
        };

        PostEvent("launch.status", new
        {
            gameId = game.Id,
            ok = result.Ok,
            message = result.Ok
                ? (string.IsNullOrWhiteSpace(result.Message) ? "Running" : result.Message)
                : result.Message,
            processId = result.ProcessId,
            backendStarted = result.BackendStarted,
            handoffOnly = result.HandoffOnly,
            needsDependencies = result.NeedsDependencies,
            phase = result.HandoffOnly ? "handoff" : (result.Ok ? "running" : (result.NeedsDependencies ? "needsDeps" : "failed")),
        });

        return MapDepAwareResult(result);
    }

    private async Task<object> GameStopAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, message = "Missing game id." };

        var game = _services.Library.Find(gameId!);
        if (game is null)
        {
            await _services.Library.GetLibraryAsync().ConfigureAwait(true);
            game = _services.Library.Find(gameId!);
        }
        if (game is null)
            return new { ok = false, message = "Game not found. Refresh the library." };

        var result = await _services.Launcher.StopGameAsync(game).ConfigureAwait(true);
        PostEvent("launch.status", new
        {
            gameId = game.Id,
            ok = result.Ok,
            message = result.Message,
            phase = result.Ok ? "stopped" : "stopFailed",
        });
        return new { ok = result.Ok, message = result.Message };
    }

    private async Task<object> KeysPreviewAsync(CancellationToken ct)
    {
        var raw = await RunOnUiAsync(async () =>
        {
            try
            {
                var content = Windows.ApplicationModel.DataTransfer.Clipboard.GetContent();
                if (content.Contains(Windows.ApplicationModel.DataTransfer.StandardDataFormats.Text))
                    return await content.GetTextAsync();
            }
            catch
            {
                /* clipboard can be empty or locked */
            }
            return null;
        }, whenUnavailable: (string?)null, ct).ConfigureAwait(false);

        var key = GameKeyActivation.Normalize(raw);
        if (!GameKeyActivation.LooksLikeKey(key))
            return new { ok = true, looksLikeKey = false, store = "unknown", key = "" };

        return new
        {
            ok = true,
            looksLikeKey = true,
            store = GameKeyActivation.DetectStore(key),
            key,
        };
    }

    private async Task<object> KeysActivateAsync(JsonElement p, bool hasParams)
    {
        var key = GameKeyActivation.Normalize(ReadString(p, hasParams, "key"));
        if (key.Length == 0)
            return new { ok = false, message = "Paste a product key first." };

        var store = GameKeyActivation.ResolveStore(key, ReadString(p, hasParams, "store"));
        if (store is not ("steam" or "epic" or "gog"))
            return new { ok = false, message = "Choose Steam, Epic, or GOG." };

        var targetStore = store switch { "epic" => StoreKind.Epic, "gog" => StoreKind.Gog, _ => StoreKind.Steam };
        var ownedBefore = _services.Library.PeekCachedLibrary()
            .Where(game => game.Store == targetStore && game.Owned).Select(game => game.Id)
            .ToHashSet(StringComparer.OrdinalIgnoreCase);
        var url = GameKeyActivation.RedeemUrl(store, key);
        if (store == "steam") OpenSteamProtocol(url);
        else if (!ExoUrlLaunch.TryStart(url))
            return new { ok = false, message = "Could not open the redeem page." };

        StartKeyWatch(targetStore, ownedBefore);
        return new
        {
            ok = true,
            store,
            message = store switch
            {
                "steam" => "Steam's key page opened with your key filled in. Accept Steam's agreement and press Continue.",
                "gog" => "GOG's redeem page opened in your browser with your key filled in. Press Continue, then Redeem.",
                _ => "Epic's redeem page opened in your browser. Paste your key there and press Redeem.",
            },
        };
    }

    private void StartKeyWatch(StoreKind store, HashSet<string> owned)
    {
        if (_detached) return;
        var cts = CancellationTokenSource.CreateLinkedTokenSource(_bridgeLifetime.Token);
        if (Interlocked.Exchange(ref _keyWatchCts, cts) is { } prevKeyCts)
        {
            try { prevKeyCts.Cancel(); } catch { /* previous watch */ }
            try { prevKeyCts.Dispose(); } catch { }
        }
        var ct = cts.Token;
        BackgroundGuard.QueueAsync(async () =>
        {
            try
            {
                // Three bounded, store-specific reads replace fifteen full
                // library invalidations. Keys never overwrite the clipboard.
                foreach (var delay in new[] { 5, 10, 15 })
                {
                    await Task.Delay(TimeSpan.FromSeconds(delay), ct).ConfigureAwait(false);
                    var next = await _services.Library.RefreshStoreAsync(store, ct).ConfigureAwait(false);
                    ct.ThrowIfCancellationRequested();
                    var added = next.FirstOrDefault(game =>
                        game.Store == store && game.Owned && !owned.Contains(game.Id));
                    if (added is null) continue;
                    PostEvent("keys.found", new
                    {
                        ok = true,
                        gameId = added.Id,
                        title = added.Title,
                        message = added.Title + " is in your library.",
                    });
                    return;
                }

                ct.ThrowIfCancellationRequested();
                PostEvent("keys.found", new
                {
                    ok = false,
                    message = "No new game was confirmed. Finish redeeming in the store, then refresh the library.",
                });
            }
            catch (OperationCanceledException)
            {
                /* dismissed */
            }
            catch (Exception ex)
            {
                AppLog.Debug("Key watch failed: " + ex.Message);
            }
            finally
            {
                Interlocked.CompareExchange(ref _keyWatchCts, null, cts);
                cts.Dispose();
            }
        });
    }

    private async Task<object> GameInstallAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, message = "Missing game id." };

        // Auto root: Settings override → %LOCALAPPDATA%\ExoLauncher\Games
        var requested = ReadString(p, hasParams, "path");
        // Add a game registers a program that Exo will run: only one the user just chose in Windows' picker.
        if (gameId == Adapters.LocalAdapter.AddPortableId && !Helpers.PickedPaths.Consume(requested))
            return new { ok = false, message = "Choose the game in the file picker first." };
        if (string.IsNullOrWhiteSpace(requested))
            requested = _services.Settings.Shared.DefaultInstallRoot;
        string path;
        if (string.IsNullOrWhiteSpace(requested))
            path = Helpers.PathHelper.GamesRoot;
        else if (NormalizeInstallRoot(requested) is { } validRoot)
            path = validRoot;
        // Add a game: the game's own .exe, its folder held to the same rules as a folder.
        else if (gameId == Adapters.LocalAdapter.AddPortableId && ProgramInAllowedFolder(requested) is { } program)
            path = program;
        else
            return new { ok = false, message = InstallRootRejected };

        var skipDeps = ReadBool(p, hasParams, "skipDeps") == true;

        await _services.Library.GetLibraryAsync().ConfigureAwait(true);
        var game = _services.Library.Find(gameId!)
                   ?? TrySynthesizeFromId(gameId!, p, hasParams);
        if (game is null)
            return new { ok = false, message = "Game not found. Refresh the library." };
        if (!game.Owned && !OfficialClientCatalog.IsOfficialClientCatalogInstall(game))
            return new { ok = false, message = "This title is not owned by the active store account. Buy it from the store first." };

        // A drive left nearly full slows down and can't patch: said on the game's line with the roomiest SSD named, never
        // asked a second time (the Install press already asked, DESIGN.md › Confirm); one it can't fit on is refused.

        var result = await _services.Launcher.InstallAsync(game, path, skipDeps).ConfigureAwait(true);
        if (result.Ok)
            _services.Library.Invalidate();

        return new
        {
            ok = result.Ok,
            message = result.Message,
            handoffOnly = result.HandoffOnly,
            needsDependencies = result.NeedsDependencies,
            missingDependencies = MapMissingDeps(result.MissingDependencies),
            queued = result.Queued,
            queuedGameIds = _services.Launcher.QueuedGameIds,
            pausedDownloads = _services.Launcher.PausedDownloads,
            progress = MapProgress(_services.Launcher.CurrentProgress, _services.Launcher.TransferControl),
        };
    }

    /// <summary>An existing .exe whose folder <see cref="NormalizeInstallRoot"/> takes; its full path, else null.</summary>
    private static string? ProgramInAllowedFolder(string? path)
    {
        try
        {
            var full = Path.GetFullPath(path!.Trim());
            return string.Equals(Path.GetExtension(full), ".exe", StringComparison.OrdinalIgnoreCase) && File.Exists(full) &&
                NormalizeInstallRoot(Path.GetDirectoryName(full)) is not null ? full : null;
        }
        catch (Exception ex) when (ex is ArgumentException or IOException or NotSupportedException or System.Security.SecurityException) { return null; }
    }

    private const string InstallRootRejected =
        "Choose a folder on a local drive, outside Windows and not Program Files itself.";

    /// <summary>
    /// Install roots from the UI reach store clients as targets. Only an
    /// absolute folder on a local fixed or removable drive is accepted: not a
    /// share, not under Windows, not a Program Files root, and either existing
    /// or creatable (no path segment is a file). Returns the full path.
    /// </summary>
    private static string? NormalizeInstallRoot(string? path)
    {
        try
        {
            var trimmed = path?.Trim();
            if (string.IsNullOrEmpty(trimmed) || !Path.IsPathFullyQualified(trimmed) ||
                trimmed.StartsWith(@"\\", StringComparison.Ordinal) || trimmed.StartsWith("//", StringComparison.Ordinal))
                return null;
            var full = Path.TrimEndingDirectorySeparator(Path.GetFullPath(trimmed));
            var drive = new DriveInfo(Path.GetPathRoot(full)!);
            if (drive.DriveType is not (DriveType.Fixed or DriveType.Removable))
                return null;
            static bool Same(string left, string right) => string.Equals(left,
                Path.TrimEndingDirectorySeparator(Path.GetFullPath(right)), StringComparison.OrdinalIgnoreCase);
            var windows = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
            if (!string.IsNullOrEmpty(windows) && (Same(full, windows) || ProcessHelper.IsPathUnderRoot(full, windows)))
                return null;
            foreach (var programFiles in new[]
                     {
                         Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                         Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
                     })
            {
                if (!string.IsNullOrEmpty(programFiles) && Same(full, programFiles))
                    return null;
            }
            for (var probe = full; probe is not null; probe = Path.GetDirectoryName(probe))
            {
                if (Directory.Exists(probe)) return full;
                if (File.Exists(probe)) return null;
            }
            return null;
        }
        catch
        {
            return null;
        }
    }

    private async Task<object> GameResumeDownloadAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId)) return new { ok = false, message = "Missing game id." };
        var result = await _services.Launcher.ResumeDownloadAsync(gameId).ConfigureAwait(true);
        if (result.Ok && !result.Queued) _services.Library.Invalidate();
        return new
        {
            ok = result.Ok, message = result.Message, queued = result.Queued,
            handoffOnly = result.HandoffOnly, queuedGameIds = _services.Launcher.QueuedGameIds,
            pausedDownloads = _services.Launcher.PausedDownloads,
            progress = MapProgress(_services.Launcher.CurrentProgress, _services.Launcher.TransferControl),
        };
    }

    /// <summary>
    /// Install target the library lookup missed: an owned or installed source
    /// row from the cached library, or an official store client Exo can install.
    /// </summary>
    private GameEntry? TrySynthesizeFromId(string gameId, JsonElement p, bool hasParams)
    {
        var title = ReadString(p, hasParams, "title") ?? gameId;
        var fromLibrary = TryLibraryOwnedSource(gameId);
        if (fromLibrary is not null)
        {
            return new GameEntry
            {
                Id = fromLibrary.Id,
                Title = string.IsNullOrWhiteSpace(title) || title == gameId ? fromLibrary.Title : title,
                Store = fromLibrary.Store,
                Installed = fromLibrary.Installed,
                Owned = fromLibrary.Owned,
                EntitlementState = fromLibrary.EntitlementState,
                CanInstall = !fromLibrary.Installed && fromLibrary.Owned && fromLibrary.CanInstall,
                Path = fromLibrary.Path,
                LaunchTarget = fromLibrary.LaunchTarget,
                CoverUrl = fromLibrary.CoverUrl,
                Status = fromLibrary.Installed ? fromLibrary.Status : "Not installed",
                Deps = fromLibrary.Deps,
                LaunchNote = fromLibrary.LaunchNote,
            };
        }

        // Every owned Steam app is a library row keyed steam:<appid>, so the
        // library lookup above already covers Steam; nothing else is synthesized.
        return OfficialClientCatalog.TrySynthesizeOfficialClientInstall(gameId, title);
    }

    private GameEntry? TryLibraryOwnedSource(string gameId)
    {
        foreach (var game in _services.Library.PeekCachedLibrary())
        {
            if (string.Equals(game.Id, gameId, StringComparison.OrdinalIgnoreCase) &&
                (game.Owned || game.Installed))
                return game;
            var variant = game.Variants.FirstOrDefault(item =>
                string.Equals(item.Id, gameId, StringComparison.OrdinalIgnoreCase));
            if (variant is not null && (variant.Owned || variant.Installed))
                return variant.ToGameEntry(game);
        }
        return null;
    }

    private async Task<object> GameUpdateAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, message = "Missing game id." };

        try
        {
            await _services.Library.GetLibraryAsync().ConfigureAwait(true);
            var game = _services.Library.Find(gameId!);
            if (game is null)
                return new { ok = false, message = "Game not found. Refresh the library." };

            var skipDeps = ReadBool(p, hasParams, "skipDeps") == true;
            var result = await _services.Launcher.UpdateAsync(game, skipDeps).ConfigureAwait(true);
            if (result.Ok)
                _services.Library.Invalidate();

            return new
            {
                ok = result.Ok,
                message = result.Message,
                    handoffOnly = result.HandoffOnly,
                needsDependencies = result.NeedsDependencies,
                missingDependencies = MapMissingDeps(result.MissingDependencies),
                queued = result.Queued,
                queuedGameIds = _services.Launcher.QueuedGameIds,
                pausedDownloads = _services.Launcher.PausedDownloads,
                progress = MapProgress(_services.Launcher.CurrentProgress, _services.Launcher.TransferControl),
            };
        }
        catch (Exception ex)
        {
            AppLog.Warn($"game.update failed: {ex}");
            return new
            {
                ok = false,
                // A file or Windows error carries a path: it stays in the log (AGENTS.md).
                message = UserMessage(ex, "") is { Length: > 0 } line ? "Update failed: " + line : "Update failed. The details are in the log.",
                progress = MapProgress(_services.Launcher.CurrentProgress, _services.Launcher.TransferControl),
            };
        }
    }

    private async Task<object> GameUninstallAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, message = "Missing game id." };

        var isSteam = gameId.StartsWith("steam:", StringComparison.OrdinalIgnoreCase);
        using var request = isSteam ? _steamFileRequests.TryBegin(gameId, moving: false) : null;
        if (isSteam && request is null)
            return new { ok = false, message = "Wait for the other file operation to finish, then try again." };

        await _services.Library.GetLibraryAsync().ConfigureAwait(true);
        var game = _services.Library.Find(gameId!);
        if (game is null)
            return new { ok = false, message = "Game not found." };

        // Who the game is, read while it is still there: what Windows keeps about it goes once it is gone.
        var antiCheatBefore = await Task.Run(DependencyService.AntiCheatPresent).ConfigureAwait(true);
        var shortcutConfig = !HostMode.IsDisposable && game.Store is StoreKind.Local or StoreKind.Gog or StoreKind.Epic &&
            SteamInstallation.ResolveRoot() is { } steam ? SteamPlaytime.TryGetLocalConfigPath(steam) : null;
        var result = await _services.Launcher.UninstallAsync(game).ConfigureAwait(true);
        if (result.Ok && !result.Queued && antiCheatBefore.Count > 0) _ = WatchAntiCheatAsync(game, antiCheatBefore);
        if (result.Ok && !result.Queued && !result.HandoffOnly)
        {
            _services.Library.Invalidate();
            if (shortcutConfig is not null) await RecordShortcutRemovalAsync(shortcutConfig, game.Id).ConfigureAwait(true);
        }
        if (result.Ok && result.HandoffOnly)
            _ = FollowStoreRemovalAsync(game, shortcutConfig);
        return new
        {
            ok = result.Ok,
            queued = result.Queued,
            handoffOnly = result.HandoffOnly,
            queuedGameIds = _services.Launcher.QueuedGameIds,
            pausedDownloads = _services.Launcher.PausedDownloads,
            message = result.Message,
        };
    }


    /// <summary>
    /// A store's uninstall can take Easy Anti-Cheat with the game: it runs the anti-cheat's own uninstall, and the service
    /// is the PC's, shared by every game and every store's copy (Rocket League from Steam took it from Epic's copy). For
    /// ten minutes after a removal, while the store finishes it, a service that was there and is gone is said at once,
    /// with Repair, for an installed game that ships the setup and so needs it; else Play asks before that game starts.
    /// </summary>
    private async Task WatchAntiCheatAsync(GameEntry removed, IReadOnlySet<string> before)
    {
        var ct = _bridgeLifetime.Token;
        try
        {
            for (var deadline = DateTimeOffset.UtcNow.AddMinutes(10); DateTimeOffset.UtcNow < deadline;)
            {
                await Task.Delay(TimeSpan.FromSeconds(5), ct).ConfigureAwait(false);
                var gone = before.Where(service => !DependencyService.ServiceExists(service)).ToList();
                if (gone.Count == 0) continue;
                var games = await _services.Library.GetLibraryAsync().ConfigureAwait(false);
                var needing = games.Where(g => g.Installed && !string.Equals(g.Id, removed.Id, StringComparison.OrdinalIgnoreCase))
                    .Select(g => (Game: g, Need: DependencyService.MissingAntiCheat(g)))
                    .FirstOrDefault(x => x.Need is not null);
                AppLog.Info($"Anti-cheat: {string.Join(", ", gone)} went with {removed.Title}; {(needing.Need is null ? "no installed game needs it" : needing.Game.Title + " needs it")}.");
                if (needing.Need is { } need)
                {
                    // Two copies of one game (Steam's removed, Epic's left): each named with its store.
                    var same = string.Equals(removed.Title, needing.Game.Title, StringComparison.OrdinalIgnoreCase);
                    PostEvent("anticheat.missing", new
                    {
                        gameId = needing.Game.Id,
                        title = same ? $"{needing.Game.Title} on {needing.Game.Store}" : needing.Game.Title,
                        removed = same ? $"{removed.Title} on {removed.Store}" : removed.Title,
                        dependencyId = need.Id,
                        name = need.Name,
                    });
                }
                return;
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { AppLog.Warn("Anti-cheat watch: " + ex.GetType().Name + ": " + ex.Message); }
    }

    /// <summary>
    /// A removal handed to the store's own app finishes there, after Exo answered. Its install is checked until it
    /// is gone (20 minutes at most), then that store is re-read so the card changes by itself: GOG, Ubisoft and
    /// Battle.net keep installs in the registry, where no library watcher sees one go.
    /// </summary>
    private async Task FollowStoreRemovalAsync(GameEntry game, string? shortcutConfig)
    {
        var gogId = game.Store == StoreKind.Gog ? GogAdapter.ExtractGogId(game) : null;
        Func<bool> removed = game.Store == StoreKind.Gog
            ? () => !string.IsNullOrEmpty(gogId) && GogAdapter.GogRemovalConfirmed(gogId)
            : () => !OfficialInstalledLibraries.IsStillInstalled(game);
        var ct = _bridgeLifetime.Token;
        try
        {
            for (var deadline = DateTimeOffset.UtcNow.AddMinutes(20); DateTimeOffset.UtcNow < deadline;)
            {
                await Task.Delay(TimeSpan.FromSeconds(5), ct).ConfigureAwait(false);
                if (!await Task.Run(removed, ct).ConfigureAwait(false)) continue;
                if (game.Store == StoreKind.Gog && shortcutConfig is not null)
                    await RecordShortcutRemovalAsync(shortcutConfig, game.Id).ConfigureAwait(false);
                AppLog.Info($"Store removal finished: gameId={game.Id}.");
                await _services.Library.RefreshStoreAsync(game.Store, ct).ConfigureAwait(false);
                return;
            }
        }
        catch (OperationCanceledException) { /* Exo is closing */ }
        catch (Exception ex) { AppLog.Debug($"Following the removal of {game.Id} stopped: {ex.GetType().Name}: {ex.Message}"); }
    }

    private async Task<object> GameRepairAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, message = "Missing game id." };

        var isSteam = gameId.StartsWith("steam:", StringComparison.OrdinalIgnoreCase);
        using var request = isSteam ? _steamFileRequests.TryBegin(gameId, moving: false) : null;
        if (isSteam && request is null)
            return new { ok = false, message = "Wait for the other file operation to finish, then try again." };

        await _services.Library.GetLibraryAsync().ConfigureAwait(true);
        var game = _services.Library.Find(gameId!);
        if (game is null)
            return new { ok = false, message = "Game not found." };

        var result = await _services.Launcher.RepairAsync(game).ConfigureAwait(true);
        return new
        {
            ok = result.Ok,
            queued = result.Queued,
            queuedGameIds = _services.Launcher.QueuedGameIds,
            pausedDownloads = _services.Launcher.PausedDownloads,
            message = result.Message,
            handoffOnly = result.HandoffOnly,
            progress = MapProgress(_services.Launcher.CurrentProgress, _services.Launcher.TransferControl),
        };
    }

    private static GameExtrasDto PageExtras(LibraryService.PageSource source, AchievementService.PageState awards)
    {
        var game = source.Game;
        long? downloadBytes = null;
        string? installLocation = null;
        if (!game.Installed)
        {
            if (game.Store == StoreKind.Steam && SteamInstallation.ResolveRoot() is { } steamRoot)
            {
                installLocation = Path.Combine(steamRoot, "steamapps", "common");
                if (!string.IsNullOrWhiteSpace(game.LaunchTarget) &&
                    SteamAppInfoNames.Load(steamRoot).TryGetValue(game.LaunchTarget, out var info) &&
                    info.DownloadBytes is > 0)
                    downloadBytes = info.DownloadBytes;
            }
            else installLocation = PathHelper.GamesRoot;
        }
        var achievements = awards.Summary;
        var entries = awards.Entries;
        var hasAchievements = achievements is { Total: > 0 };
        GameAchievementItemDto[]? rows = null;
        if (hasAchievements && entries.Count > 0)
        {
            var unlocked = entries
                .Where(e => e.State.Unlocked && !string.IsNullOrWhiteSpace(e.Definition.Name))
                .OrderByDescending(e => e.State.UnlockedAtUtc ?? DateTimeOffset.MinValue)
                .ThenBy(e => e.Definition.Name, StringComparer.OrdinalIgnoreCase);
            var locked = entries
                .Where(e => !e.State.Unlocked && (e.Definition.Hidden || !string.IsNullOrWhiteSpace(e.Definition.Name)))
                .OrderBy(e => e.Definition.GlobalUnlockPercent ?? double.MaxValue)
                .ThenBy(e => e.Definition.Name, StringComparer.OrdinalIgnoreCase);
            rows = unlocked.Concat(locked).Select(e => new GameAchievementItemDto
            {
                Id = e.Definition.ExternalId,
                Name = e.Definition.Hidden && !e.State.Unlocked ? "Hidden achievement" : e.Definition.Name,
                Description = e.Definition.Hidden && !e.State.Unlocked ? "" : (e.Definition.Description ?? ""),
                UnlockedAtUtc = e.State.Unlocked ? UtcText(e.State.UnlockedAtUtc) : null,
                GlobalUnlockPercent = e.Definition.GlobalUnlockPercent,
                IconUrl = e.State.Unlocked
                    ? (e.Definition.IconUnlockedUrl ?? e.Definition.IconLockedUrl)
                    : (e.Definition.IconLockedUrl ?? e.Definition.IconUnlockedUrl),
                Unlocked = e.State.Unlocked,
                Hidden = e.Definition.Hidden,
            }).ToArray();
        }
        return new GameExtrasDto
        {
            AccountRevision = source.Version.AccountRevision,
            CoverageRevision = awards.CoverageRevision,
            Ok = true,
            AchievementsUnlocked = hasAchievements ? achievements!.Unlocked : null,
            AchievementsTotal = hasAchievements ? achievements!.Total : null,
            Achievements = rows is { Length: > 0 } ? rows : null,
            DownloadBytes = downloadBytes,
            InstallLocation = installLocation,
        };
    }

    private object GameOpenFolder(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, message = "Missing game id." };

        var game = _services.Library.Find(gameId!);
        if (game is null)
            return new { ok = false, message = "Game not found. Refresh the library." };

        var path = game.Path;
        if (string.IsNullOrWhiteSpace(path) || !Directory.Exists(path))
        {
            if (!string.IsNullOrWhiteSpace(game.LaunchTarget) && File.Exists(game.LaunchTarget))
                path = Path.GetDirectoryName(game.LaunchTarget);
        }

        if (string.IsNullOrWhiteSpace(path) || !Directory.Exists(path))
            return new { ok = false, message = "Install folder not found." };

        try
        {
            Process.Start(new ProcessStartInfo
            {
                FileName = "explorer.exe",
                Arguments = $"\"{path}\"",
                UseShellExecute = true,
            });
            return new { ok = true };
        }
        catch (Exception ex)
        {
            return OpenFailed("the game folder", ex);
        }
    }

    private async Task<object> ArtworkReplaceAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, cancelled = false, message = "Missing game id." };
        var card = _services.Library.FindVisualCard(gameId, out var source);
        if (card is null)
            return new { ok = false, cancelled = false, message = "That title is not in your library." };
        if (string.Equals(card.Id, "local:add", StringComparison.OrdinalIgnoreCase) ||
            (!card.Owned && !card.Installed))
            return new { ok = false, cancelled = false, message = "Artwork controls are available for library titles." };

        // The RPC has no path parameter. Only this native picker can produce the
        // path passed to the image store.
        var picked = await PickImageFileAsync().ConfigureAwait(true);
        if (picked.Cancelled)
            return new { ok = false, cancelled = true, message = "No changes made." };
        if (picked.Path is null)
            return new { ok = false, cancelled = false, message = "The image picker could not open." };

        var result = await _services.Artwork.ReplaceAsync(gameId, picked.Path, pickedFor: source).ConfigureAwait(true);
        return MapArtworkMutation(result);
    }

    private async Task<object> ArtworkResetAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, cancelled = false, message = "Missing game id." };
        return MapArtworkMutation(await _services.Artwork.ResetAsync(gameId).ConfigureAwait(true));
    }

    private async Task<object> ArtworkRefetchAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, cancelled = false, message = "Missing game id." };
        return MapArtworkMutation(await _services.Artwork.RefetchAsync(gameId).ConfigureAwait(true));
    }

    private object MapArtworkMutation(GameArtworkService.MutationResult result)
    {
        var game = result.Game;
        if (result.Source is { } source) game = _services.Library.CurrentArtworkReply(source)?.Game;
        if (game is null) return new { result.Ok, result.Cancelled, result.Message };
        return new
        {
            result.Ok,
            result.Cancelled,
            result.Message,
            game = MapGame(game),
            game.ArtRevision,
        };
    }

    private async Task<object> StoresAuthAsync(JsonElement p, bool hasParams)
    {
        var storeId = ReadString(p, hasParams, "store");
        if (string.IsNullOrWhiteSpace(storeId))
            return new { ok = false, message = "Missing store id." };

        var adapter = _services.FindAdapterById(storeId!);
        if (adapter is null)
            return new { ok = false, message = "Unknown store." };

        AppLog.Info($"stores.auth: {adapter.Id} sign-in started.");
        var result = await adapter.AuthenticateAsync().ConfigureAwait(true);
        if (result.Handoff)
        {
            // The store signs in inside its own app. Only claim the handoff once
            // that app's window is actually open; nothing is connected yet.
            var opened = await OpenStoreClientAsync(adapter.Id).ConfigureAwait(true);
            AppLog.Info($"stores.auth: {adapter.Id} handoff to its own app: {(opened.Ok ? "opened" : opened.Message)}");
            return opened.Ok
                ? new { ok = true, message = result.Message, requiresUserAction = true, handoff = true }
                : new { ok = false, message = opened.Message, requiresUserAction = true, handoff = false };
        }
        if (result.Ok)
        {
            AppLog.Info($"stores.auth: {adapter.Id} connected. {result.Message}");
            _services.Library.InvalidateStoreMatrix();
        }
        else
            AppLog.Warn($"stores.auth: {adapter.Id} did not connect: {result.Message}");

        return new
        {
            ok = result.Ok,
            message = result.Message,
            requiresUserAction = result.RequiresUserAction,
            handoff = false,
        };
    }

    /// <summary>The picked file's path, or why there is none. Only the host may name a file.</summary>
    private sealed record PickedFile(string? Path, bool Cancelled, string? Message);

    private async Task<PickedFile> PickImageFileAsync()
    {
        var tcs = new TaskCompletionSource<PickedFile>();
        void Run() => _ = RunPickImageAsync(tcs);

        var queue = Queue;
        if (!queue.HasThreadAccess)
            queue.Enqueue(Run);
        else
            Run();

        return await tcs.Task.ConfigureAwait(true);
    }

    private static async Task RunPickImageAsync(TaskCompletionSource<PickedFile> tcs)
    {
        try
        {
            var (path, failed) = await HostWindow.PickOpenFileAsync(
                "Choose cover art",
                [("Images", "*.png;*.jpg;*.jpeg;*.webp;*.gif")],
                Environment.GetFolderPath(Environment.SpecialFolder.MyPictures)).ConfigureAwait(false);
            tcs.TrySetResult(failed
                ? new PickedFile(null, true, "The file picker could not open.")
                : path is null
                    ? new PickedFile(null, true, null)
                    : new PickedFile(path, false, null));
        }
        catch (Exception ex)
        {
            tcs.TrySetResult(new PickedFile(null, false, UserMessage(ex, "Exo could not open the picker.")));
        }
    }

    private async Task<object> StoresCheckAsync(JsonElement p, bool hasParams, CancellationToken ct)
    {
        var retry = hasParams && p.ValueKind == JsonValueKind.Object && p.TryGetProperty("retrySequence", out var value) &&
            value.ValueKind == JsonValueKind.Number && value.TryGetInt64(out var sequence) ? sequence : 0;
        var check = await _services.Library.CheckStoresLocalAsync(TimeSpan.FromSeconds(20), ct, retry).ConfigureAwait(false);
        return new
        {
            check.state,
            check.checkSequence,
            checkedAtUtc = check.checkedAtUtc.ToString("O"),
            check.code,
            stores = check.stores.Select(store => new
            {
                store.store,
                store.client,
                store.backend,
                store.session,
                store.cache,
                store.readiness,
                store.code,
            }).ToList(),
        };
    }

    /// <summary>
    /// Every caller uses this mapper; library.get cannot race out a status-only row.
    /// </summary>
    private async Task<IReadOnlyList<object>> StoreMatrixMappedAsync(CancellationToken ct) =>
        MapStoreMatrix(await _services.Library.StoreMatrixAsync(ct).ConfigureAwait(false));

    private static IReadOnlyList<object> MapStoreMatrix(IReadOnlyList<LibraryService.StoreBackendStatus> statuses) =>
        statuses.Select(status => new
        {
            status.store,
            status.displayName,
            status.agentPresent,
            status.clientPresent,
            status.backendPresent,
            status.signedIn,
            status.cachePresent,
            status.detail,
            status.checkCode,
            status.checkSequence,
            checkedAtUtc = status.checkedAtUtc.ToString("O"),
        }).ToList();

    private object GameProgress(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "id");
        return MapProgress(_services.Launcher.GetProgress(gameId), _services.Launcher.TransferControl);
    }

    private object BuildSettings()
    {
        var s = _services.Settings.Shared;
        var musicService = WebClientPreferences.EffectiveMusicService(WebClientPreferences.Read().MusicService);
        return BuildSettingsResponse(
            s,
            _services.AppVersion,
            musicService);
    }

    internal static object BuildSettingsResponse(
        AppSettings s,
        string appVersion,
        string musicService) =>
        new
        {
            appVersion,
            reduceMotion = s.ReduceMotion,
            sendUsageData = s.SendUsageData,
            sendCrashReports = s.SendCrashReports,
            sendDiagnosticLogs = s.SendDiagnosticLogs,
            privacyChoiceMade = s.PrivacyChoiceMade,
            startWithWindows = s.StartWithWindows,
            closeToTray = s.CloseToTray,
            framelessPinTop = s.FramelessPinTop,
            framelessPinSide = s.FramelessPinSide,
            textColour = s.TextColour,
            textSize = s.TextSize,
            background = s.Background,
            musicService,
            uiPrefs = WebClientPreferences.BuildSettingsUiPrefs(s.UiPrefs, musicService),
            sortMode = s.SortMode,
            defaultInstallRoot = s.DefaultInstallRoot,
            preferredGameSources = s.PreferredGameSources,
            recent = s.Recent,
            onboardingComplete = s.OnboardingComplete,
            showLibraryTools = s.ShowLibraryTools,
            achievementBanners = s.AchievementBanners,
            achievementVolume = s.AchievementVolume,
            achievementInClips = s.AchievementInClips,
            pauseDownloadsWhilePlaying = s.PauseDownloadsWhilePlaying,
            downloadHoursStart = s.DownloadHoursStart,
            downloadHoursEnd = s.DownloadHoursEnd,
            autoUpdateGames = s.AutoUpdateGames,
            keepAwakeDownloads = s.KeepAwakeDownloads,
            hiddenGames = s.HiddenGames,
            discordHostEnabled = s.DiscordHostEnabled,
            discordHostMode = s.DiscordHostMode ?? "overlay",
            discordHostAppPath = s.DiscordHostAppPath,
        };

    private object SetSettings(JsonElement p, bool hasParams)
    {
        if (!hasParams || p.ValueKind != JsonValueKind.Object)
            return BuildSettings();

        // Locked/dead keys (closeStoreClientsAfterLaunch, autoInstallRedistributables,
        // minimizeWhilePlaying, antiCheatSafeMode, framelessMode, theme,
        // copyPortableIntoLibrary, allowResize, checkForUpdates,
        // libraryShowInstalled, libraryShowOwned) are ignored if an older UI sends them.
        bool? onboard = null;
        bool? sendUsageData = null, sendCrashReports = null, sendDiagnosticLogs = null, privacyChoiceMade = null;
        bool? framelessPinTop = null, framelessPinSide = null;
        bool? showLibraryTools = null;
        string? textColour = null, textSize = null;
        string? sort = null, root = null;
        Dictionary<string, string>? preferredGameSources = null;

        if (p.TryGetProperty("preferredGameSources", out var preferredSources))
        {
            if (preferredSources.ValueKind != JsonValueKind.Object)
                throw new UserFacingException("Preferred game sources must be an object.");
            preferredGameSources = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (var entry in preferredSources.EnumerateObject())
            {
                if (entry.Value.ValueKind != JsonValueKind.String || preferredGameSources.Count >= 5_000)
                    throw new UserFacingException("Invalid preferred game sources.");
                preferredGameSources[entry.Name] = entry.Value.GetString()!;
            }
        }

        PrivacyFlag(p, "sendUsageData", ref sendUsageData);
        PrivacyFlag(p, "sendCrashReports", ref sendCrashReports);
        PrivacyFlag(p, "sendDiagnosticLogs", ref sendDiagnosticLogs);
        PrivacyFlag(p, "privacyChoiceMade", ref privacyChoiceMade);
        if (p.TryGetProperty("onboardingComplete", out var ob) &&
            (ob.ValueKind is JsonValueKind.True or JsonValueKind.False))
            onboard = ob.GetBoolean();
        if (p.TryGetProperty("sortMode", out var sm) && sm.ValueKind == JsonValueKind.String)
            sort = sm.GetString();
        if (p.TryGetProperty("defaultInstallRoot", out var dr))
            root = dr.ValueKind == JsonValueKind.String ? dr.GetString() : (dr.ValueKind == JsonValueKind.Null ? "" : null);
        if (!string.IsNullOrWhiteSpace(root))
            root = NormalizeInstallRoot(root) ?? throw new UserFacingException(InstallRootRejected);

        if (p.TryGetProperty("framelessPinTop", out var fpt) &&
            (fpt.ValueKind is JsonValueKind.True or JsonValueKind.False))
            framelessPinTop = fpt.GetBoolean();
        if (p.TryGetProperty("framelessPinSide", out var fps) &&
            (fps.ValueKind is JsonValueKind.True or JsonValueKind.False))
            framelessPinSide = fps.GetBoolean();
        if (p.TryGetProperty("showLibraryTools", out var slt) &&
            (slt.ValueKind is JsonValueKind.True or JsonValueKind.False))
            showLibraryTools = slt.GetBoolean();
        if (p.TryGetProperty("textColour", out var tc) && tc.ValueKind == JsonValueKind.String)
            textColour = tc.GetString();
        if (p.TryGetProperty("textSize", out var tsz) && tsz.ValueKind == JsonValueKind.String)
            textSize = tsz.GetString();
        var previousShowLibraryTools = _services.Settings.Shared.ShowLibraryTools;
        // Settings validate and commit first; a rejected patch must not leave
        // the Riot ID or developer secrets half-applied.
        _services.Settings.ApplyPatch(
            sortMode: sort,
            defaultInstallRoot: root,
            onboardingComplete: onboard,
            textColour: textColour,
            textSize: textSize,
            framelessPinTop: framelessPinTop,
            framelessPinSide: framelessPinSide,
            showLibraryTools: showLibraryTools,
            preferredGameSources: preferredGameSources,
            sendUsageData: sendUsageData,
            sendCrashReports: sendCrashReports,
            sendDiagnosticLogs: sendDiagnosticLogs,
            privacyChoiceMade: privacyChoiceMade);
        if (sendUsageData is not null) Telemetry.ConsentChanged();
        if (showLibraryTools is { } tools && tools != previousShowLibraryTools)
            RefreshLibraryAfterToolsToggle();
        ApplyDownloadSettings(p);
        ApplyStartWithWindowsSetting(p);
        if (p.TryGetProperty("closeToTray", out var closeToTray) && closeToTray.ValueKind is JsonValueKind.True or JsonValueKind.False)
            _services.Settings.SetCloseToTray(closeToTray.GetBoolean());
        ApplyAchievementSettings(p);
        string? requestedMusicService = p.TryGetProperty("musicService", out var musicServiceProp) && musicServiceProp.ValueKind == JsonValueKind.String
            ? musicServiceProp.GetString()
            : null;
        if (p.TryGetProperty("uiPrefs", out var uiPrefs) && uiPrefs.ValueKind == JsonValueKind.Object)
        {
            var (fromUiPrefs, remaining) = WebClientPreferences.ExtractMusicServiceFromUiPrefs(uiPrefs);
            requestedMusicService ??= fromUiPrefs;
            if (remaining.Count > 0) _services.Settings.SetUiPrefs(remaining);
        }
        if (requestedMusicService is not null)
        {
            var normalized = WebClientPreferences.TryNormalizeMusicService(requestedMusicService)
                ?? throw new UserFacingException("Choose a music service.");
            WebClientPreferences.SaveMusicService(normalized);
            if (_services.IsMusicEngineCreated) _services.MusicEngine.SelectService(normalized);
        }
        if (p.TryGetProperty("hiddenGames", out var hidden) && hidden.ValueKind == JsonValueKind.Array)
            _services.Settings.SetHiddenGames(hidden.EnumerateArray().Where(id => id.ValueKind == JsonValueKind.String).Select(id => id.GetString()));

        if (p.TryGetProperty("discordHostEnabled", out var hostEnabled) ||
            p.TryGetProperty("discordHostMode", out _) ||
            p.TryGetProperty("discordHostAppPath", out _))
        {
            var enabled = hostEnabled.ValueKind is JsonValueKind.True or JsonValueKind.False ? hostEnabled.GetBoolean() : (bool?)null;
            var mode = p.TryGetProperty("discordHostMode", out var hostMode) && hostMode.ValueKind == JsonValueKind.String ? hostMode.GetString() : null;
            var appPath = p.TryGetProperty("discordHostAppPath", out var hostPath) && hostPath.ValueKind == JsonValueKind.String ? hostPath.GetString() : null;
            _services.Settings.SetDiscordHost(enabled, mode, appPath);
            _services.DiscordHost.Refresh();
        }

        return BuildSettings();
    }

    /// <summary>
    /// showLibraryTools is applied while a scan filters adapter rows, so the
    /// cached library still reflects the old value. Every adapter is re-read
    /// in the background; the scan raises LibraryUpdated, which pushes the
    /// existing <c>library.updated</c> event and replaces the UI's list.
    /// </summary>
    private void RefreshLibraryAfterToolsToggle()
    {
        EnsureCoreServicesWired();
        _services.Library.Invalidate();
        BackgroundGuard.QueueAsync(async () =>
        {
            try { await _services.Library.GetLibraryAsync(force: true).ConfigureAwait(false); }
            catch (Exception ex) { AppLog.Warn("Library refresh after showLibraryTools change failed: " + ex.Message); }
        });
    }


    public void NotifyWindowState(bool maximized) =>
        PostEvent("shell.window", new { maximized });


    /// The maximize button is a native region (snap layouts), so the page
    /// never sees the pointer over it; the host reports its hover instead.
    public void NotifyMaximizeHover(bool maximized, bool hover) =>
        PostEvent("shell.window", new { maximized, maximizeHover = hover });

    private static object ShellPainted() => new { ok = false };

    private object WindowState(JsonElement p, bool hasParams)
    {
        var minimized = ReadBool(p, hasParams, "minimized");
        var hidden = ReadBool(p, hasParams, "hidden");
        var visible = ReadBool(p, hasParams, "visible");
        if (minimized is not null || hidden is not null || visible is not null)
        {
            var isHidden = minimized == true || hidden == true || visible == false;
            HostTrim.SetHidden(isHidden);
            if (!isHidden) UiRenderProgress.WindowShown(DateTime.UtcNow);
        }
        return new { ok = true, maximized = false };
    }

    private static object SetChrome(JsonElement p, bool hasParams)
    {
        _ = (p, hasParams);
        return new { ok = true };
    }

    private static DateTimeOffset _lastSteamProtocolUtc = DateTimeOffset.MinValue;
    private static string? _lastSteamProtocolUri;

    private object OpenUrl(JsonElement p, bool hasParams)
    {
        var url = ReadString(p, hasParams, "url");
        if (string.IsNullOrWhiteSpace(url))
        {
            AppLog.Warn("shell.openUrl rejected: empty URL.");
            return new { ok = false, message = "Could not open that link." };
        }
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri) || !ExoUrlLaunch.IsAllowed(uri))
        {
            var label = Uri.TryCreate(url, UriKind.Absolute, out var parsed)
                ? $"{parsed.Scheme}://{parsed.Host}{parsed.AbsolutePath}"
                : "invalid URI";
            AppLog.Warn($"shell.openUrl rejected disallowed URI: {label}");
            return new { ok = false, message = "Exo cannot open that link." };
        }
        // A link from a message or a note: the page asks first (guard) and opens again once the person confirmed (confirmed).
        if (ReadBool(p, hasParams, "guard") == true && ReadBool(p, hasParams, "confirmed") != true && LinkLookalike.Check(uri) is { } finding)
        {
            AppLog.Info("Links: warned before opening a look-alike of " + (finding.Brand ?? "an address"));
            return new { ok = false, lookalike = finding.Brand ?? "" };
        }
        try
        {
            if (uri.Scheme.Equals("steam", StringComparison.OrdinalIgnoreCase))
                return OpenSteamProtocol(uri.AbsoluteUri);
            if (uri.Scheme.Equals("ms-windows-store", StringComparison.OrdinalIgnoreCase))
            {
                var outcome = ExoUrlLaunch.OpenStoreUri(uri);
                return outcome.Ok
                    ? new { ok = true }
                    : new { ok = false, message = outcome.Message ?? "Windows couldn’t open Microsoft Store." };
            }

            Process.Start(new ProcessStartInfo(ExoUrlLaunch.LaunchUri(uri)) { UseShellExecute = true });
            return new { ok = true };
        }
        catch (Exception ex)
        {
            return OpenFailed("that link", ex);
        }
    }

    /// <summary>
    /// One protocol handoff + reveal main Steam chrome only. Do not restore
    /// steamwebhelper windows — that spawned multiple Steam taskbar entries.
    /// </summary>
    private static object OpenSteamProtocol(string absoluteUri)
    {
        var now = DateTimeOffset.UtcNow;
        if (string.Equals(absoluteUri, _lastSteamProtocolUri, StringComparison.OrdinalIgnoreCase) &&
            now - _lastSteamProtocolUtc < TimeSpan.FromSeconds(2))
            return new { ok = true, message = "Already opening Steam." };

        _lastSteamProtocolUri = absoluteUri;
        _lastSteamProtocolUtc = now;

        HiddenStoreRuntime.AllowUserOpen(StoreKind.Steam);

        // Process snapshots and window walks used to run here, on the RPC thread,
        // so Buy sat still until they finished. Queue all of it and answer now,
        // the same way ShowStoreAsync does.
        BackgroundGuard.QueueAsync(async () =>
        {
            ProcessHelper.StartProtocol(absoluteUri);

            // Main steam.exe window only — helpers stay off the taskbar.
            var chrome = StoreWindowHider.SteamMainProcessNames;
            StoreWindowHider.RestoreStoreWindows(chrome);
            // Brief settle while Steam creates the store HWND; two nudges max.
            for (var i = 0; i < 2; i++)
            {
                await Task.Delay(600).ConfigureAwait(false);
                StoreWindowHider.RestoreStoreWindows(chrome);
            }
        });
        return new { ok = true };
    }


    /// <summary>
    /// Settings → Open a verified installed store client. This is deliberately
    /// an Open action only; it does not imply library or game control support.
    /// </summary>
    private async Task<object> ShowStoreAsync(JsonElement p, bool hasParams)
    {
        // Yield the WebView RPC turn so Settings can paint "Opening…" first.
        await Task.Yield();
        var store = (ReadString(p, hasParams, "store") ?? "steam").Trim().ToLowerInvariant();
        var result = await OpenStoreClientAsync(store).ConfigureAwait(true);
        return new { ok = result.Ok, message = result.Message };
    }

    /// <summary>Opens a verified installed store client and reveals its window.</summary>
    private async Task<StoreClientOpenResult> OpenStoreClientAsync(string store)
    {
        try
        {
            return store.Trim().ToLowerInvariant() switch
            {
                "steam" => await OpenVendorClient(
                    StoreKind.Steam,
                    StoreWindowHider.SteamMainProcessNames,
                    ExecutableCommand(SteamAdapter.TryResolveSteamExePublic()),
                    missing: "Steam is not installed.",
                    // Steam dispatch holds the settings gate through process creation.
                    ct: _bridgeLifetime.Token),
                "microsoft-store" => OpenMicrosoftStoreClient(),
                "epic" => await OpenVendorClient(
                    StoreKind.Epic,
                    StoreWindowHider.EpicProcessNames,
                    ExecutableCommand(ResolveEpicLauncherExe()),
                    missing: "Epic Games Launcher is not installed."),
                "gog" => await OpenVendorClient(
                    StoreKind.Gog,
                    StoreWindowHider.GalaxyProcessNames,
                    ExecutableCommand(ResolveGalaxyExe()),
                    missing: "GOG Galaxy is not installed."),
                "riot" => await OpenVendorClient(
                    StoreKind.Riot,
                    StoreWindowHider.RiotUiProcessNames,
                    ExecutableCommand(ResolveRiotClientExe()),
                    missing: "Riot Client is not installed.",
                    beforeStart: () => PrepareRiotVisibleLaunchAsync(_bridgeLifetime.Token)),
                "xbox" => await OpenOfficialClient("xbox", StoreKind.Xbox, "Xbox app is not installed."),
                "ea" => await OpenOfficialClient("ea", StoreKind.Ea, "EA app is not installed."),
                "ubisoft" => await OpenOfficialClient("ubisoft", StoreKind.Ubisoft, "Ubisoft Connect is not installed."),
                "battlenet" => await OpenOfficialClient("battlenet", StoreKind.BattleNet, "Battle.net is not installed."),
                "amazon" => await OpenOfficialClient("amazon", StoreKind.Amazon, "Amazon Games is not installed."),
                "rockstar" => await OpenOfficialClient("rockstar", StoreKind.Rockstar, "Rockstar Games Launcher is not installed."),
                "itch" => await OpenOfficialClient("itch", StoreKind.Itch, "The itch app is not installed."),
                "minecraft" => await OpenOfficialClient("minecraft", StoreKind.Minecraft, "Minecraft Launcher is not installed."),
                "roblox" => await OpenOfficialClient("roblox", StoreKind.Roblox, "Roblox is not installed."),
                "paradox" => await OpenOfficialClient("paradox", StoreKind.Paradox, "Paradox Launcher is not installed."),
                "wargaming" => await OpenOfficialClient("wargaming", StoreKind.Wargaming, "Wargaming Game Center is not installed."),
                _ => new StoreClientOpenResult(false, "Unknown store."),
            };
        }
        catch (Exception ex)
        {
            AppLog.Warn($"Open store {store}: {ex.GetType().Name}: {ex.Message}");
            return new StoreClientOpenResult(false, "Could not open the store app.");
        }
    }

    private static StoreClientOpenResult OpenMicrosoftStoreClient()
    {
        var outcome = ExoUrlLaunch.OpenStoreUri(new Uri(ExoUrlLaunch.MicrosoftStoreHomeUri));
        return new StoreClientOpenResult(
            outcome.Ok,
            outcome.Ok ? "Opened Microsoft Store." : outcome.Message ?? "Windows couldn’t open Microsoft Store.");
    }

    private static async Task<StoreClientOpenResult> OpenVendorClient(
        StoreKind kind,
        string[] processNames,
        StoreClientLaunchCommand? command,
        string missing,
        Func<Task<string?>>? beforeStart = null, CancellationToken ct = default)
    {
        if (command is null ||
            (!command.IsAppx && (string.IsNullOrWhiteSpace(command.FileName) || !File.Exists(command.FileName))))
            return new StoreClientOpenResult(false, missing);

        var label = kind switch
        {
            StoreKind.Epic => "Epic Games Launcher", StoreKind.Gog => "GOG Galaxy", StoreKind.Riot => "Riot Client",
            StoreKind.Ea => "EA app", StoreKind.Ubisoft => "Ubisoft Connect", StoreKind.BattleNet => "Battle.net",
            StoreKind.Amazon => "Amazon Games", StoreKind.Rockstar => "Rockstar Games Launcher",
            StoreKind.Wargaming => "Wargaming Game Center", StoreKind.Paradox => "Paradox Launcher",
            StoreKind.Minecraft => "Minecraft Launcher", StoreKind.Itch => "itch", _ => kind.ToString(),
        };
        if (beforeStart is not null && await beforeStart().ConfigureAwait(false) is { } failure)
            return new StoreClientOpenResult(false, failure);
        return await Task.Run(() => StoreClientOpener.OpenAsync(kind, label, command, processNames, ct), ct).ConfigureAwait(false);
    }

    private Task<StoreClientOpenResult> OpenOfficialClient(string adapterId, StoreKind kind, string missing)
    {
        var adapter = _services.FindAdapterById(adapterId) as IOfficialStoreClient;
        return adapter is null
            ? Task.FromResult(new StoreClientOpenResult(false, "Could not open the store app."))
            : OpenVendorClient(kind, OfficialClientUiProcessNames(kind), adapter.GetClientLaunchCommand(), missing);
    }

    /// <summary>
    /// Settings → Open is allowed to reveal only named launcher chrome. Keep
    /// this independent from an adapter's wider process observation list:
    /// helpers and services can be necessary for a game and must never be
    /// foregrounded merely because the user opened the launcher.
    /// </summary>
    private static string[] OfficialClientUiProcessNames(StoreKind kind) => kind switch
    {
        StoreKind.Xbox => StoreWindowHider.XboxClientProcessNames,
        StoreKind.Ea => StoreWindowHider.EaClientProcessNames,
        StoreKind.Ubisoft => StoreWindowHider.UbisoftClientProcessNames,
        StoreKind.BattleNet => StoreWindowHider.BattleNetClientProcessNames,
        StoreKind.Amazon => StoreWindowHider.AmazonClientProcessNames,
        StoreKind.Rockstar => StoreWindowHider.RockstarClientProcessNames,
        StoreKind.Itch => StoreWindowHider.ItchClientProcessNames,
        StoreKind.Minecraft => StoreWindowHider.MinecraftClientProcessNames,
        StoreKind.Roblox => StoreWindowHider.RobloxClientProcessNames,
        StoreKind.Paradox => StoreWindowHider.ParadoxClientProcessNames,
        StoreKind.Wargaming => StoreWindowHider.WargamingClientProcessNames,
        _ => [],
    };

    private static StoreClientLaunchCommand? ExecutableCommand(string? executable) =>
        string.IsNullOrWhiteSpace(executable) || !File.Exists(executable)
            ? null
            : new StoreClientLaunchCommand(executable);

    private static string? ResolveEpicLauncherExe() =>
        EpicAdapter.ResolveEpicLauncher();

    private static string? ResolveGalaxyExe() =>
        GogAdapter.ResolveGalaxy();

    private static string? ResolveRiotClientExe() =>
        RiotAdapter.TryResolveRiotClientServicesPublic();

    // FolderPicker has no title, so the UI's "title" param is not read.
    private static async Task<object> PickProgramAsync()
    {
        try
        {
            var (path, failed) = await HostWindow.PickOpenFileAsync(
                "Choose game executable",
                [("Programs", "*.exe")]).ConfigureAwait(false);
            if (failed) return new { ok = false, cancelled = true, message = "The file picker could not open." };
            if (path is not null) Helpers.PickedPaths.Remember(path);
            return path is null ? new { ok = false, cancelled = true, message = "Canceled." } : new { ok = true, cancelled = false, path };
        }
        catch (Exception ex)
        {
            AppLog.Warn("File picker: " + ex.Message);
            return new { ok = false, cancelled = false, message = "The file picker could not open." };
        }
    }

    private static async Task<object> PickFolderAsync()
    {
        try
        {
            var (path, failed) = await HostWindow.PickFolderAsync("Choose folder").ConfigureAwait(false);
            if (failed) return new { ok = false, cancelled = true, message = "The folder picker could not open." };
            if (path is null) return new { ok = false, cancelled = true, message = "Canceled." };
            Helpers.PickedPaths.Remember(path);
            return new { ok = true, cancelled = false, path };
        }
        catch (Exception ex)
        {
            AppLog.Warn("Folder picker: " + ex.Message);
            return new { ok = false, cancelled = false, message = "The folder picker could not open." };
        }
    }

    /// <summary>A launch target the page may see: a store id or a store URI, never a file path (AGENTS.md).</summary>
    internal static string? PageTarget(string? target)
    {
        if (string.IsNullOrWhiteSpace(target)) return null;
        if (!target.AsSpan().ContainsAnyExcept(StoreIdCharacters)) return target;
        return SteamTarget.IsMatch(target) ? target : null;
    }

    private static readonly System.Buffers.SearchValues<char> StoreIdCharacters =
        System.Buffers.SearchValues.Create("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_.!");
    private static readonly System.Text.RegularExpressions.Regex SteamTarget = new(
        @"\Asteam://(?:run|rungameid|launch|store)/[0-9]+/?\z",
        System.Text.RegularExpressions.RegexOptions.IgnoreCase | System.Text.RegularExpressions.RegexOptions.CultureInvariant);
    private GamePageDto MapGame(GameEntry g, bool discoverExternalRunningGame = false) =>
        MapGame(g, null, AntiCheatCheck.PeekDisplay, discoverExternalRunningGame);

    private GamePageDto MapGame(GameEntry g, IReadOnlyDictionary<string, GameRunState>? runStates,
        Func<GameEntry, AntiCheatCheck.Answer?> display, bool discoverExternalRunningGame = false) =>
        GameForPage(g, RunStateOf(g, runStates, discoverExternalRunningGame),
            copy => RunStateOf(copy, runStates, discoverExternalRunningGame), display);

    private GameRunState RunStateOf(GameEntry game, IReadOnlyDictionary<string, GameRunState>? runStates, bool discoverExternalRunningGame) =>
        runStates is not null && runStates.TryGetValue(game.Id, out var state) ? state : _services.Launcher.GetGameRunState(game, discoverExternalRunningGame);

    /// <summary>
    /// The line a failed call may show the player. A <see cref="UserFacingException"/>, or an InvalidOperation or InvalidData
    /// that Exo's own code threw (<see cref="ThrownByExo"/>), keeps its sentence unless it holds a path, the Windows user name or
    /// a token. A full disk and a network failure get their own plain sentence. Every other exception (JSON, COM, file,
    /// Windows, anything a framework or library threw) carries paths, hosts or internals, so the page gets <paramref name="generic"/>.
    /// </summary>
    internal static string UserMessage(Exception ex, string generic) => ex switch
    {
        _ when ExoSentence(ex) is { } line => line,
        IOException io when (io.HResult & 0xFFFF) is 0x27 or 0x70 => DriveFull,
        // A sharing or lock violation: a game, its store or an app still has the file open.
        IOException io when (io.HResult & 0xFFFF) is 0x20 or 0x21 => FileInUse,
        UnauthorizedAccessException => AccessRefused,
        System.ComponentModel.Win32Exception { NativeErrorCode: 5 } => AccessRefused,
        // ERROR_CANCELLED: Windows' prompt (UAC) was answered No.
        System.ComponentModel.Win32Exception { NativeErrorCode: 1223 } => PromptDeclined,
        HttpRequestException or System.Net.Sockets.SocketException => NoInternet,
        TimeoutException => TookTooLong,
        _ => generic,
    };

    // The page's errorWords.ts says the same sentences for the same failures reaching it from elsewhere.
    internal const string DriveFull = "The drive is full. Free up some space, then try again.";
    internal const string FileInUse = "A file is in use. Close the game or app using it, then try again.";
    internal const string AccessRefused = "Windows refused access. Try again, and allow Windows’ prompt if it asks.";
    internal const string PromptDeclined = "Windows’ prompt was declined. Try again and choose Yes.";
    internal const string NoInternet = "Exo couldn’t reach the internet. Check your connection, then try again.";
    internal const string TookTooLong = "That is taking too long. Try again.";

    private static string? ExoSentence(Exception ex) =>
        (ex is UserFacingException || ex is InvalidOperationException or InvalidDataException && ThrownByExo(ex)) && Safe(ex.Message) is { Length: > 0 } line ? line : null;

    /// <summary>The method that threw is in one of Exo's own assemblies (a lambda or async method counts through its compiler class).</summary>
    internal static bool ThrownByExo(Exception ex) =>
        ex.TargetSite?.DeclaringType?.Assembly.GetName().Name is { } name && name.StartsWith("ExoLauncher", StringComparison.Ordinal);

    private static readonly System.Text.RegularExpressions.Regex TokenLike = new(@"[A-Za-z0-9_\-]{32,}|Bearer\s", System.Text.RegularExpressions.RegexOptions.Compiled);

    /// <summary>A sentence for the page: no path, no Windows user name, nothing that looks like a token.</summary>
    internal static string Safe(string? text)
    {
        var line = PageText(text);
        if (line.Length == 0 || TokenLike.IsMatch(line)) return "";
        var user = Environment.UserName;
        return user.Length >= 3 && line.Contains(user, StringComparison.OrdinalIgnoreCase) ? "" : line;
    }

    // A drive path (not the "s:/" of "https://"), a share (either slash), or a user-profile path written with forward slashes.
    private static readonly System.Text.RegularExpressions.Regex PathInText = new(
        @"(?<![A-Za-z0-9])[A-Za-z]:[\\/]|(?<![:/\w])(?:\\\\|//)[^\s\\/]+[\\/]|(?<![\w])(?:~|/Users|/home)/[^\s/]+/",
        System.Text.RegularExpressions.RegexOptions.Compiled | System.Text.RegularExpressions.RegexOptions.IgnoreCase);

    /// <summary>Words from an adapter for the page: a text with a file path in it is dropped whole (a path can hold spaces, so cutting it out would leave its tail).</summary>
    internal static string PageText(string? text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        if (text.AsSpan().IndexOfAny(':', '\\', '/') < 0) return text;
        return PathInText.IsMatch(text) ? "" : text;
    }

    private static string PageDetail(string? value)
    {
        var text = PageText(value);
        if (text.Contains("file://", StringComparison.OrdinalIgnoreCase) ||
            text.Length >= 32 && TokenLike.IsMatch(text) ||
            text.Contains("Bearer ", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("token=", StringComparison.OrdinalIgnoreCase)) return "";
        return text;
    }

    private static string? PageLender(GameEntry game) =>
        game.FamilyShared && PageDetail(game.SharedBy) is { Length: > 0 } lender ? lender : null;

    private static string[] PageDependencies(IReadOnlyList<string> deps)
    {
        if (deps.Count == 0) return [];
        var result = new string[deps.Count];
        for (var i = 0; i < deps.Count; i++) result[i] = PageDetail(deps[i]);
        return result;
    }

    private static GameIncludeDto[]? PageIncludes(IReadOnlyList<IncludedGame>? games)
    {
        if (games is not { Count: > 0 }) return null;
        var result = new GameIncludeDto[games.Count];
        var count = 0;
        foreach (var game in games)
        {
            if (string.IsNullOrEmpty(game.AppId) || game.AppId.AsSpan().ContainsAnyExceptInRange('0', '9') ||
                PageDetail(game.Title) is not { Length: > 0 } title) continue;
            result[count++] = new GameIncludeDto { AppId = game.AppId, Title = title };
        }
        return count == 0 ? null : count == result.Length ? result : result[..count];
    }

    private static string? PageBuyUrl(GameEntry game, string? target)
    {
        if (game.EntitlementState != EntitlementState.NotOwned && (game.Installed || game.Owned)) return null;
        if (target is null && !string.IsNullOrWhiteSpace(game.LaunchTarget) || PageDetail(game.Title).Length == 0)
            return null;
        return Storefront.BuyUrl(game);
    }

    private static readonly string[] StoreSlugs = BuildStoreSlugs();
    private static readonly string[][] SingleStoreArrays = StoreSlugs.Select(s => new[] { s }).ToArray();

    private static string[] BuildStoreSlugs()
    {
        var values = Enum.GetValues<StoreKind>();
        var slugs = new string[values.Length];
        for (var i = 0; i < values.Length; i++)
            slugs[(int)values[i]] = values[i].ToString().ToLowerInvariant();
        return slugs;
    }

    private static string StoreSlug(StoreKind store)
    {
        var idx = (int)store;
        return (uint)idx < (uint)StoreSlugs.Length ? StoreSlugs[idx] : store.ToString().ToLowerInvariant();
    }

    private static string[] SingleStoreArray(StoreKind store)
    {
        var idx = (int)store;
        return (uint)idx < (uint)SingleStoreArrays.Length ? SingleStoreArrays[idx] : [store.ToString().ToLowerInvariant()];
    }

    /// <summary>What the page may know about one game: ids, flags and words, never a file path (AGENTS.md).</summary>
    internal static GamePageDto GameForPage(GameEntry g, GameRunState runState, Func<GameEntry, GameRunState> variantRunState,
        Func<GameEntry, AntiCheatCheck.Answer?>? display = null)
    {
        string[] stores;
        GameVariantDto[] variants;
        if (g.Variants.Count == 0)
        {
            stores = SingleStoreArray(g.Store);
            variants = [];
        }
        else
        {
            var seenStores = new List<string>(g.Variants.Count);
            variants = new GameVariantDto[g.Variants.Count];
            for (var i = 0; i < g.Variants.Count; i++)
            {
                var variant = g.Variants[i];
                var vSlug = StoreSlug(variant.Store);
                if (!seenStores.Contains(vSlug)) seenStores.Add(vSlug);
                var copy = variant.ToGameEntry(g);
                var variantRun = variantRunState(copy);
                var size = copy.SizeBytes is null ? InstalledSizeCache.Peek(copy.Path) : null;
                var target = PageTarget(copy.LaunchTarget);
                variants[i] = new GameVariantDto
                {
                    Id = copy.Id,
                    Store = vSlug,
                    Installed = copy.Installed,
                    Owned = copy.Owned,
                    EntitlementState = copy.EntitlementState,
                    UpdateAvailable = copy.UpdateAvailable,
                    CanInstall = copy.CanInstall,
                    PrimaryAction = copy.PrimaryAction,
                    Path = null,
                    LaunchTarget = target,
                    PlaytimeMinutes = copy.PlaytimeMinutes ?? 0,
                    PlaytimeKind = PlaytimeService.FormatPlaytimeKind(copy.PlaytimeKind),
                    PlaytimeSeedMinutes = copy.PlaytimeSeedMinutes,
                    SizeBytes = copy.SizeBytes ?? size?.Bytes,
                    SizeApproximate = size is { Complete: false, Bytes: not null },
                    LastPlayedUtc = copy.LastPlayedUtc?.ToString("O"),
                    Status = PageDetail(copy.Status),
                    LaunchNote = PageDetail(copy.LaunchNote),
                    Deps = PageDependencies(copy.Deps),
                    FamilyShared = copy.FamilyShared,
                    SharedBy = PageLender(copy),
                    Includes = PageIncludes(copy.Includes),
                    IsRunning = variantRun.IsRunning,
                    CanStop = variantRun.CanStop,
                    BuyUrl = PageBuyUrl(copy, target),
                    Tags = SteamAppTags.For(copy),
                    AntiCheatClass = AntiCheatClass.WireClass(copy, (display ?? AntiCheatCheck.PeekCached)(copy)),
                };
            }
            stores = seenStores.Count == 1 && seenStores[0] == StoreSlug(g.Store)
                ? SingleStoreArray(g.Store)
                : seenStores.ToArray();
        }
        var cachedSize = g.SizeBytes is null ? InstalledSizeCache.Peek(g.Path) : null;
        var launchTarget = PageTarget(g.LaunchTarget);
        return new GamePageDto
        {
            Id = g.Id,
            Title = g.Title,
            Store = StoreSlug(g.Store),
            Stores = stores,
            CanonicalTitleKey = g.CanonicalTitleKey,
            SelectedVariantId = g.SelectedVariantId ?? g.Id,
            Variants = variants,
            Installed = g.Installed,
            Owned = g.Owned,
            EntitlementState = g.EntitlementState,
            UpdateAvailable = g.UpdateAvailable,
            CanInstall = g.CanInstall,
            PrimaryAction = g.PrimaryAction,
            Path = null,
            CoverUrl = g.CoverUrl,
            CoverSource = g.CoverSource,
            ArtRevision = g.ArtRevision,
            PlaytimeMinutes = g.PlaytimeMinutes ?? 0,
            PlaytimeKind = PlaytimeService.FormatPlaytimeKind(g.PlaytimeKind),
            PlaytimeSeedMinutes = g.PlaytimeSeedMinutes,
            SizeBytes = g.SizeBytes ?? cachedSize?.Bytes,
            SizeApproximate = g.SizeBytes is null && cachedSize is { Complete: false, Bytes: not null },
            Status = PageDetail(g.Status),
            Deps = PageDependencies(g.Deps),
            LaunchNote = PageDetail(g.LaunchNote),
            FamilyShared = g.FamilyShared,
            SharedBy = PageLender(g),
            LaunchTarget = launchTarget,
            Includes = PageIncludes(g.Includes),
            LastPlayedUtc = g.LastPlayedUtc?.ToString("O"),
            IsAddPortable = string.Equals(g.Id, "local:add", StringComparison.OrdinalIgnoreCase),
            IsRunning = runState.IsRunning,
            CanStop = runState.CanStop,
            BuyUrl = PageBuyUrl(g, launchTarget),
            Tags = SteamAppTags.For(g),
            AntiCheatClass = AntiCheatClass.WireClass(g, (display ?? AntiCheatCheck.PeekCached)(g)),
        };
    }

    private async Task<object> PlaytimeSetSeedAsync(JsonElement p, bool hasParams)
    {
        var gameId = ReadString(p, hasParams, "gameId");
        if (string.IsNullOrWhiteSpace(gameId))
            return new { ok = false, message = "Choose a game first." };

        int? minutes = null;
        if (hasParams && p.TryGetProperty("minutes", out var minsEl))
        {
            if (minsEl.ValueKind == JsonValueKind.Number && minsEl.TryGetInt32(out var parsed))
            {
                if (parsed < 0 || parsed > 10_000_000)
                    return new { ok = false, message = "Enter a valid number of hours." };
                minutes = parsed == 0 ? null : parsed;
            }
            else if (minsEl.ValueKind != JsonValueKind.Null)
            {
                return new { ok = false, message = "Enter a valid number of hours." };
            }
        }

        var source = _services.Library.Find(gameId);
        if (source is null || string.Equals(source.Id, "local:add", StringComparison.OrdinalIgnoreCase))
            return new { ok = false, message = "This copy is no longer in your library." };
        if (source.Store is StoreKind.Steam or StoreKind.Epic or StoreKind.Gog)
            return new { ok = false, message = "This store tracks your playtime." };
        gameId = source.Id;
        var accountKey = PlaytimeService.SetPastHours(gameId, minutes);
        var account = accountKey is not null && RiotAccounts.ReadLive(RiotAccounts.LiveDataDir) is { } live && live.Key == accountKey ? live.Name : null;
        var updated = await _services.Library.RefreshDerivedStateAsync().ConfigureAwait(false);
        var match = LibraryService.FindSource(updated, gameId);
        return new
        {
            ok = true,
            playtimeMinutes = match?.PlaytimeMinutes ?? 0,
            playtimeKind = PlaytimeService.FormatPlaytimeKind(match?.PlaytimeKind ?? PlaytimeKind.Exact),
            seedMinutes = match is null ? PlaytimeService.GetManualSeedMinutes(gameId) : match.PlaytimeSeedMinutes,
            account,
        };
    }

    private static InstallProgressDto MapProgress(InstallProgress p, Func<string, TransferControlInfo>? transferControl = null)
    {
        var control = p.IsActive && transferControl is not null
            ? transferControl(p.GameId)
            : TransferControlInfo.None;
        return new InstallProgressDto
        {
            GameId = p.GameId,
            Phase = p.Phase.ToString().ToLowerInvariant(),
            Percent = p.Percent,
            BytesDownloaded = p.BytesDownloaded,
            BytesToDownload = p.BytesDownloaded.HasValue ? p.BytesToDownload : null,
            BytesPerSecond = p.BytesPerSecond,
            Status = p.Status,
            CanCancel = p.CanCancel,
            CanPause = control.Control == TransferControlKind.Pause,
            Control = control.Wire,
            StoreUrl = control.Control == TransferControlKind.OpenStore ? control.StoreUrl : null,
            IsActive = p.IsActive,
        };
    }

    /// <summary>The params that only name a page or a kind of call, never what it is about.</summary>
    private static readonly string[] PerfKeyParams = ["view", "action", "kind", "mode", "part", "section", "tab", "type", "service", "scope", "step"];

    /// <summary>
    /// What makes a slow call traceable in the PERF line: the params that name a page or kind of call ("view:playlist,action:play"),
    /// and only a plain lowercase word for each (no ids, uris, paths, names or text: those begin with a digit or hold a colon, slash or space).
    /// </summary>
    internal static string? PerfKey(JsonElement p)
    {
        if (p.ValueKind != JsonValueKind.Object) return null;
        List<string>? words = null;
        foreach (var name in PerfKeyParams)
        {
            if (!p.TryGetProperty(name, out var value) || value.ValueKind != JsonValueKind.String || value.GetString() is not { Length: <= 24 } word) continue;
            if (word.Length == 0 || !char.IsAsciiLetterLower(word[0]) || !word.All(c => char.IsAsciiLetterOrDigit(c) || c is '.' or '_' or '-')) continue;
            (words ??= []).Add(name + ":" + word);
        }
        return words is null ? null : string.Join(',', words);
    }

    private static string? ReadString(JsonElement p, bool hasParams, string name)
    {
        if (!hasParams || p.ValueKind != JsonValueKind.Object) return null;
        if (!p.TryGetProperty(name, out var el)) return null;
        return el.ValueKind == JsonValueKind.String ? el.GetString() : el.ToString();
    }

    private static object HeartbeatReply(JsonElement p, bool hasParams)
    {
        var visible = ReadBool(p, hasParams, "visible") ?? true;
        var frames = (long)(ReadDouble(p, hasParams, "frames") ?? 0);
        var resting = ReadBool(p, hasParams, "resting") ?? false;
        UiRenderProgress.Record(frames, visible, RuneHostSession.UtcNow(), resting);
        return new { ok = true, visible };
    }

    private object UpdateControlsProbe()
    {
        var reply = new
        {
            ok = true,
            local = true,
            state = UpdateStateName(_services.Updater.State),
            current = _services.AppVersion,
            skipped = _services.Updater.SkippedVersion,
            launchToken = UpdateStartupHealth.LaunchToken,
        };
        UpdateStartupHealth.UpdateControlsProbed();
        return reply;
    }

    private object StartupHealthy(JsonElement p, bool hasParams)
    {
        var launchToken = ReadString(p, hasParams, "launchToken");
        var frames = (long)(ReadDouble(p, hasParams, "interactiveFrame") ?? ReadDouble(p, hasParams, "frames") ?? 0);
        long? bootstrappedFrames = ReadDouble(p, hasParams, "bootstrappedFrames") is { } bf ? (long)bf : null;
        var certified = UpdateStartupHealth.UiCertifiedHealthy(
            _services.AppVersion,
            launchToken,
            frames,
            bootstrappedFrames);
        var (bootstrapped, framePresented, updateControls) = UpdateStartupHealth.Facts;
        if (certified) { try { OnStartupHealthy?.Invoke(); } catch { } }
        return new { ok = certified, bootstrapped, framePresented, updateControls };
    }

    private object StoreUiSnapshot(string? snapshot)
    {
        var ok = OnStoreUiSnapshot?.Invoke(snapshot ?? "") ?? false;
        return new { ok };
    }

    private object HandoverVerdict(bool ok, string? reason, string? snapshot)
    {
        var accepted = OnUiHandoverVerdict?.Invoke(ok, reason, snapshot) ?? false;
        return new { ok = accepted };
    }

    private object HandoverReady(string? pipe, uint wireVersion, string? schemaHash)
    {
        if (_requestSession.Value is not { Transport: NamedPipeHostTransport pipeSource } session ||
            !ReferenceEquals(Volatile.Read(ref _delivery).Next, session))
            return new { ok = false };
        if (!string.Equals(pipe, pipeSource.PipeName, StringComparison.Ordinal))
            return new { ok = false };
        var clientPid = pipeSource.ConnectedClientProcessId;
        if (clientPid <= 0) return new { ok = false };
        var hostHash = "0x" + ExoWireSchema.SchemaHash.ToString("x16", System.Globalization.CultureInfo.InvariantCulture);
        if (wireVersion != (uint)ExoWireSchema.WireSchemaVersion || string.IsNullOrWhiteSpace(schemaHash) ||
            !string.Equals(schemaHash, hostHash, StringComparison.OrdinalIgnoreCase))
            return new { ok = false };
        lock (_broadcastGate)
        {
            if (!ReferenceEquals(_delivery.Next, session) || !session.Connected) return new { ok = false };
            var accepted = OnUiHandoverReady?.Invoke(pipeSource.PipeName, clientPid, wireVersion, schemaHash) ?? false;
            session.ReadyAccepted |= accepted;
            return new { ok = accepted };
        }
    }

    private object HandoverAck(string? step)
    {
        if (_requestSession.Value is not { Transport: NamedPipeHostTransport pipeSource } session ||
            !ReferenceEquals(Volatile.Read(ref _delivery).Find(pipeSource), session))
            return new { ok = false };
        if (step is "yield" or "yield-refused" && !IsPrimaryTransport(pipeSource)) return new { ok = false };
        if (step is "show" or "show-failed" && !IsCandidateTransport(pipeSource)) return new { ok = false };
        var clientPid = pipeSource.ConnectedClientProcessId;
        if (clientPid <= 0) return new { ok = false };
        var accepted = OnUiHandoverAck?.Invoke(pipeSource.PipeName, clientPid, step) ?? false;
        return new { ok = accepted };
    }

    private async Task<object> HandOverUiAsync()
    {
        if (!IsCurrentPrimaryRequest()) return new { ok = false, outcome = "refused", reason = "Only the running interface can ask to reload." };
        var callback = HandOverUi;
        if (callback is null) return new { ok = false, outcome = "unavailable", reason = "This host cannot replace its interface." };
        var result = await callback().ConfigureAwait(false);
        return new { ok = result.Ok, outcome = result.Outcome, reason = result.Reason };
    }

    private void PostUiEvent(string name, object? data, bool primary, bool candidate)
    {
        if (_detached) return;
        var delivery = Volatile.Read(ref _delivery);
        if (primary && delivery.Current is { } current) PostEventTo(current.Transport, name, data, current.Generation);
        if (candidate && delivery.Next is { } next) PostEventTo(next.Transport, name, data, next.Generation);
    }

    internal void PostHandoverAskEvent() => PostUiEvent("ui.handoverAsk", new { }, primary: true, candidate: false);
    internal void PostHandoverYieldEvent(object? data) => PostUiEvent("ui.handoverYield", data ?? new { }, primary: true, candidate: false);
    internal void PostHandoverShowEventToNew() => PostUiEvent("ui.handoverShow", new { }, primary: false, candidate: true);
    private void PostUiEvent(string name, object? data, IHostTransport target)
    {
        if (_detached) return;
        PostEventTo(target, name, data);
    }

    internal void PostHandoverSwapEvent(IHostTransport? oldTransport)
    {
        if (oldTransport is not null) PostUiEvent("ui.handoverSwap", new { }, oldTransport);
    }

    private object HandleShellWindowFocus(JsonElement p, bool hasParams)
    {
        nint hwnd = 0;
        if (hasParams && p.ValueKind == JsonValueKind.Object && p.TryGetProperty("hwnd", out var h) && h.ValueKind == JsonValueKind.Number && h.TryGetInt64(out var raw) && raw != 0)
            hwnd = (nint)raw;
        var active = ReadBool(p, hasParams, "active");
        HostWindow.SetNativeState(hwnd, active);
        if (active == true)
        {
            HostWindow.StopFlash();
            UiRenderProgress.WindowShown(DateTime.UtcNow);
        }
        if (active is { } shown) HostTrim.SetHidden(!shown);
        return new { ok = true };
    }

    private async Task<object> PrepareHeadlessConnectedRoomsAsync()
    {
        if (PackagedSmoke.Enabled || !_services.Settings.Shared.OnboardingComplete) return new { ok = true };
        await Task.Run(() => GetWiredHeadlessCapture().Prewarm()).ConfigureAwait(false);
        return new { ok = true };
    }

    private static bool? ReadBool(JsonElement p, bool hasParams, string name)
    {
        if (!hasParams || p.ValueKind != JsonValueKind.Object) return null;
        if (!p.TryGetProperty(name, out var el)) return null;
        if (el.ValueKind is JsonValueKind.True or JsonValueKind.False) return el.GetBoolean();
        return null;
    }

    private static double? ReadDouble(JsonElement p, bool hasParams, string name)
    {
        if (!hasParams || p.ValueKind != JsonValueKind.Object) return null;
        if (!p.TryGetProperty(name, out var value) || value.ValueKind != JsonValueKind.Number)
            return null;
        return value.TryGetDouble(out var parsed) ? parsed : null;
    }

    private static object MapDepAwareResult(LaunchResult result) => new
    {
        ok = result.Ok,
        message = result.Message,
        processId = result.ProcessId,
        backendStarted = result.BackendStarted,
        handoffOnly = result.HandoffOnly,
        needsDependencies = result.NeedsDependencies,
        missingDependencies = MapMissingDeps(result.MissingDependencies),
        offline = result.OfflineStore,
        reason = result.Reason,
    };

    private static object MapMissingDeps(IReadOnlyList<DependencyInfo> deps) =>
        deps.Select(d => new
        {
            id = d.Id,
            name = d.Name,
            status = d.Status,
            canOfferInstall = d.CanOfferInstall,
            officialUrl = d.OfficialUrl,
        }).ToArray();

    internal static object BuildArtBaseResponse(
        bool isNamedPipe,
        string covers,
        string coversDir,
        string devicesDir,
        string notesDir) =>
        isNamedPipe
            ? new
            {
                covers,
                coversDir,
                devicesDir,
                notesDir,
            }
            : (object)new { covers };

    internal static readonly string CoverArtBaseUrl = $"https://{CoverArtService.VirtualHost}/{Guid.NewGuid():N}/";

    private object BuildArtBase() =>
        BuildArtBaseResponse(
            (_requestSession.Value?.Transport ?? PrimaryTransport) is NamedPipeHostTransport,
            CoverArtBaseUrl,
            CoverArtService.CacheRoot,
            "",
            "");

    internal static object BuildShellBootstrapResponse(
        object artBase,
        object settings,
        object library,
        object musicPlayback) =>
        new ShellBootstrapDto
        {
            Ok = true,
            ArtBase = artBase,
            Settings = settings,
            Library = library,
            MusicPlayback = musicPlayback,
        };

    private async Task<object> ShellBootstrapAsync(CancellationToken ct)
    {
        EnsureCoreServicesWired();
        EnsureHeadlessMusicWired();
        var libraryTask = Task.Run(() => LibraryGetAsync(default, false, skipExternalRunStateScan: true), ct);
        var settingsTask = Task.Run(BuildSettings, ct);
        var artBase = BuildArtBase();
        await Task.WhenAll(libraryTask, settingsTask).WaitAsync(ct).ConfigureAwait(false);
        var musicPlayback = _services.IsMusicEngineActive
            ? await GetWiredMusicEngine().PlaybackAsync().WaitAsync(ct).ConfigureAwait(false)
            : await _services.HeadlessMusic.PlaybackBootstrapAsync().WaitAsync(ct).ConfigureAwait(false);
        UpdateStartupHealth.BootstrapServed();
        if (_fps.IsValueCreated) _fps.Value.Refresh();
        return BuildShellBootstrapResponse(
            artBase,
            await settingsTask.ConfigureAwait(false),
            await libraryTask.ConfigureAwait(false),
            musicPlayback);
    }

    private void PostResponse(string id, bool ok, object? result = null, string? error = null, double elapsedMs = 0) =>
        PostResponseCore(id, 0, 0, isWire: false, ok, result, error, elapsedMs);

    private void PostResponseCore(string id, ulong wireReqId, ushort wireMethodId, bool isWire, bool ok, object? result = null, string? error = null, double elapsedMs = 0, bool control = false)
    {
        if (_detached || _requestSession.Value is not { } session) return;
        var transport = session.Transport;
        if (!ReferenceEquals(Volatile.Read(ref _delivery).Find(transport), session)) return;
        if (_trace.IsEnabled)
            _trace.RecordReply(RpcTrace.ClientKind(transport), id, ok, elapsedMs);
        try
        {
            if (transport is not NamedPipeHostTransport pipe)
                transport.PostJson(ExoBridgeProtocol.SerializeResponse(id, ok, result, error));
            else if (isWire)
                pipe.PostWireResponse(wireReqId, wireMethodId, ok, result, error, control, session.Generation);
            else pipe.TryPostJsonUtf8(ExoBridgeProtocol.SerializeResponseUtf8(id, ok, result, error),
                control, session.Generation);
        }
        catch (Exception ex) { AppLog.Debug($"Could not post a reply: {ex.GetType().Name}"); }
    }

    /// <summary>Capture events from HeadlessCaptureService.</summary>
    internal void PostCaptureEvent(string name, object? data) => PostEvent(name, data);

    /// <summary>components.failed: one of Exo's parts (<see cref="ExoComponents"/>) failed to fetch twice in a row.</summary>
    private void OnComponentFailed(string feature) => PostEvent("components.failed", new { feature });

    private void PostEvent(string name, object? data)
    {
        HostIdleDiagnostics.RecordWorkItem("event:" + name);
        BroadcastEvent(name, data);
    }

    private bool PostSessionEvent(ClientSession? session, string name, object? data, bool initial = false)
    {
        if (session is null) return false;
        var projection = name == "library.updated" ? data as LibraryProjection : null;
        if (projection is null) return PostEventTo(session.Transport, name, data, session.Generation);
        if (projection.Order < session.LibraryOrder) return !initial;
        var library = projection.Payload;
        if (!initial && library.SameUpdateAs(session.LastLibrary))
        {
            session.LibraryOrder = projection.Order;
            return true;
        }
        if (!PostEventTo(session.Transport, name, library, session.Generation)) return false;
        session.LastLibrary = library;
        session.LibraryOrder = projection.Order;
        return true;
    }

    private bool PostEventTo(IHostTransport transport, string name, object? data, long? generation = null)
    {
        if (_detached) return false;
        if (_trace.IsEnabled)
            _trace.RecordEvent(RpcTrace.ClientKind(transport), name, data);
        try
        {
            if (transport is not NamedPipeHostTransport pipe)
                transport.PostJson(ExoBridgeProtocol.SerializeEvent(name, data));
            else
            {
                generation ??= pipe.SessionGeneration;
                return pipe.IsBinaryWireActive
                    ? pipe.PostWireEvent(name, data, generation)
                    : pipe.TryPostJsonUtf8(ExoBridgeProtocol.SerializeEventUtf8(name, data), generation: generation);
            }
            return true;
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Could not post {name}: {ex.GetType().Name}");
            return false;
        }
    }

    internal sealed class EarlyCancelTracker
    {
        private const int MaxEntries = 256;
        private readonly long _ttlMs;
        private readonly Func<long> _clockMs;
        private readonly ConcurrentDictionary<string, long> _pending = new(StringComparer.Ordinal);

        internal EarlyCancelTracker(long ttlMs = 5_000, Func<long>? clockMs = null)
        {
            _ttlMs = ttlMs;
            _clockMs = clockMs ?? (() => Environment.TickCount64);
        }

        internal void Record(string id)
        {
            var now = _clockMs();
            if (_pending.Count >= MaxEntries) Prune(now);
            if (_pending.Count >= MaxEntries) _pending.Clear();
            _pending[id] = now;
        }

        internal bool Consume(string id)
        {
            if (!_pending.TryRemove(id, out var at)) return false;
            return _clockMs() - at <= _ttlMs;
        }

        internal void Clear() => _pending.Clear();

        private void Prune(long now)
        {
            foreach (var pair in _pending)
            {
                if (now - pair.Value > _ttlMs) _pending.TryRemove(pair.Key, out _);
            }
        }
    }
}
