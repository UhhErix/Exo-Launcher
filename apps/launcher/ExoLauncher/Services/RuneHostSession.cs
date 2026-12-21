using System.Diagnostics;
using System.Text.RegularExpressions;
using Microsoft.UI.Dispatching;

namespace ExoLauncher.Services;

internal sealed partial class RuneHostSession
{
    private const int SwRestore = 9;
    internal const string StartInTrayVariable = "EXO_UI_START_IN_TRAY";
    private static readonly object ActiveUiLock = new();
    private static Process? _activeUiProcess;
    private static WebHostBridge? _activeBridge;
    private static UiHandover? _activeHandover;
    private static CancellationToken _activeStopToken;

    internal static bool HandoverAllowedByLifecycle(
        bool sessionClosing, bool stopSet, bool recoveryStarting, UpdateFlow.State updaterState,
        bool handoverRunning, out string reason)
    {
        if (sessionClosing || stopSet) { reason = "The host is stopping."; return false; }
        if (recoveryStarting) { reason = "The interface is restarting."; return false; }
        if (updaterState is UpdateFlow.State.Applying or UpdateFlow.State.Restarting)
        {
            reason = "An update is being applied.";
            return false;
        }
        if (handoverRunning) { reason = "A handover is already running."; return false; }
        reason = string.Empty;
        return true;
    }

    internal static bool RecoveryDefersForLifecycle(
        bool handoverRunning, bool recoveryStarting, UpdateFlow.State updaterState) =>
        handoverRunning || recoveryStarting || updaterState is UpdateFlow.State.Applying or UpdateFlow.State.Restarting;

    internal static bool RecoveryRunsOnSurvivor(bool survivorAlive, bool deferredRecovery) =>
        survivorAlive && deferredRecovery;

    internal static bool IsAllowedHandoverExecutable(string? exePath) =>
        !string.IsNullOrWhiteSpace(exePath) &&
        string.Equals(Path.GetFileName(exePath), "exo-ui.exe", StringComparison.OrdinalIgnoreCase) &&
        File.Exists(exePath);

    internal static Task<UiHandoverResult> HandOverUi(string exePath, CancellationToken cancellationToken = default)
    {
        if (!IsAllowedHandoverExecutable(exePath))
            return Task.FromResult(UiHandoverResult.Failed("invalid-exe", "The replacement interface must be an existing exo-ui.exe file."));
        var handover = Volatile.Read(ref _activeHandover);
        if (handover is null) return Task.FromResult(UiHandoverResult.Failed("unavailable", "There is no running interface to replace."));
        var token = cancellationToken.CanBeCanceled ? cancellationToken : _activeStopToken;
        return handover.HandOverUi(exePath, token);
    }

    internal static int ActiveUiProcessId()
    {
        Process? ui;
        lock (ActiveUiLock) ui = _activeUiProcess;
        if (ui is null) return 0;
        try { return ui.HasExited ? 0 : ui.Id; }
        catch { return 0; }
    }

    internal static IntPtr ActiveUiMainWindowHandle()
    {
        Process? ui;
        lock (ActiveUiLock) ui = _activeUiProcess;
        if (ui is null) return IntPtr.Zero;
        try
        {
            if (ui.HasExited) return IntPtr.Zero;
            ui.Refresh();
            return ui.MainWindowHandle;
        }
        catch { return IntPtr.Zero; }
    }

    internal static void OpenLink(ExoLinks.Place place)
    {
        WebHostBridge? bridge;
        lock (ActiveUiLock) bridge = _activeBridge;
        if (bridge is not null) bridge.OpenLink(place);
        else WebHostBridge.QueueOpen(place);
    }

    internal static void Activate(string[] forwarded)
    {
        if (HostIdleDiagnostics.TryHandleActivationArgs(forwarded)) return;
        if (ForegroundWatcher.HasStartupArg(forwarded)) return;
        if (ExoLinks.Find(forwarded) is { } place) OpenLink(place);
        RequestActivate();
    }

    internal static void RequestActivate()
    {
        Process? ui;
        WebHostBridge? bridge;
        lock (ActiveUiLock)
        {
            ui = _activeUiProcess;
            bridge = _activeBridge;
        }
        try
        {
            if (ui is null || ui.HasExited)
            {
                WebHostBridge.QueueShow();
                return;
            }
            ui.Refresh();
            var hwnd = ui.MainWindowHandle;
            if (hwnd == IntPtr.Zero || !IsAppWindow(hwnd))
            {
                if (bridge is not null) bridge.ShowWindow();
                else WebHostBridge.QueueShow();
                return;
            }
            if (Win32Native.IsIconic(hwnd)) Win32Native.ShowWindow(hwnd, SwRestore);
            Win32Native.SetForegroundWindow(hwnd);
        }
        catch { }
    }

    private const long WsExToolWindow = 0x80;
    private const long WsExNoActivate = 0x08000000;

    private static bool IsAppWindow(IntPtr hwnd) =>
        (Win32Native.GetWindowLongPtrW(hwnd, Win32Native.GwlExStyle).ToInt64() & (WsExToolWindow | WsExNoActivate)) == 0;

    internal sealed record Options(string PipeName, bool SpawnUi, string? UiExecutableOverride)
    {
        internal Action? RestartNotificationForTests { get; init; }
    }

    [GeneratedRegex("^[A-Za-z0-9._-]{1,120}$")]
    private static partial Regex ValidPipeName();

    internal static ProcessStartInfo BuildUiStartInfo(string exe, string pipeName, bool startInTray = false, string? viewSnapshotPath = null, bool takeOver = false, string? updateReady = null)
    {
        var psi = new ProcessStartInfo(exe)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = PathHelper.AppDataDir,
            RedirectStandardError = true,
            StandardErrorEncoding = System.Text.Encoding.UTF8,
#pragma warning disable RS0030
            KillOnParentExit = true,
#pragma warning restore RS0030
        };
        psi.ArgumentList.Add("--pipe");
        psi.ArgumentList.Add(pipeName);
        if (!string.IsNullOrWhiteSpace(viewSnapshotPath))
        {
            psi.ArgumentList.Add("--view-snapshot");
            psi.ArgumentList.Add(viewSnapshotPath!);
        }
        if (takeOver) psi.ArgumentList.Add("--take-over");
        if (RecoveryMode.SafeMode) psi.Environment[RecoveryMode.SafeModeVariable] = "1";
        if (startInTray) psi.Environment[StartInTrayVariable] = "1";
        if (updateReady is not null) psi.Environment[UpdatePicture.ReadyVariable] = updateReady;
        return psi;
    }

    internal static Options? TryParse(
        string[]? args,
        Func<string, string?>? readEnv = null,
        Func<string, bool>? fileExists = null,
        Action<string>? onWarning = null)
    {
        readEnv ??= Environment.GetEnvironmentVariable;
        _ = fileExists;
        try
        {
            string? explicitPipe = null;
            var hasExplicitPipeFlag = false;
            string? uiMode = null;
            string? uiExe = null;

            if (args is not null)
            {
                for (var i = 0; i < args.Length; i++)
                {
                    var arg = args[i];
                    if (string.IsNullOrEmpty(arg))
                        continue;

                    if (arg.Equals("--host-pipe", StringComparison.OrdinalIgnoreCase))
                    {
                        hasExplicitPipeFlag = true;
                        explicitPipe = i + 1 < args.Length ? args[++i] : string.Empty;
                    }
                    else if (arg.StartsWith("--host-pipe=", StringComparison.OrdinalIgnoreCase))
                    {
                        hasExplicitPipeFlag = true;
                        explicitPipe = arg["--host-pipe=".Length..];
                    }
                    else if (arg.Equals("--ui", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
                    {
                        uiMode = args[++i];
                    }
                    else if (arg.StartsWith("--ui=", StringComparison.OrdinalIgnoreCase))
                    {
                        uiMode = arg["--ui=".Length..];
                    }
                    else if (arg.Equals("--rune-ui-path", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
                    {
                        uiExe = args[++i];
                    }
                    else if (arg.StartsWith("--rune-ui-path=", StringComparison.OrdinalIgnoreCase))
                    {
                        uiExe = arg["--rune-ui-path=".Length..];
                    }
                }
            }

            if (hasExplicitPipeFlag)
            {
                if (!IsSafePipeName(explicitPipe))
                {
                    SafeWarn(onWarning, "RuneHostSession: ignoring invalid --host-pipe argument.");
                    return null;
                }
                return new Options(explicitPipe!, SpawnUi: false, UiExecutableOverride: null);
            }

            uiMode ??= SafeReadEnv(readEnv, "EXO_UI", onWarning);
            if (uiMode is not null && uiMode.StartsWith("web", StringComparison.OrdinalIgnoreCase))
                SafeWarn(onWarning, $"RuneHostSession: ui mode '{uiMode}' has been retired; starting the native interface.");

            uiExe ??= SafeReadEnv(readEnv, "EXO_RUNE_UI_PATH", onWarning);
            return new Options($"exo-launcher-rpc-{Environment.ProcessId}", SpawnUi: true, UiExecutableOverride: uiExe);
        }
        catch (Exception ex)
        {
            SafeWarn(onWarning, $"RuneHostSession: failed to parse launch options ({ex.GetType().Name}).");
            return null;
        }
    }

    private static string? SafeReadEnv(Func<string, string?> readEnv, string name, Action<string>? onWarning)
    {
        try
        {
            return readEnv(name);
        }
        catch (Exception ex)
        {
            SafeWarn(onWarning, $"RuneHostSession: failed to read {name} ({ex.GetType().Name}); ignoring.");
            return null;
        }
    }

    private static void SafeWarn(Action<string>? onWarning, string message)
    {
        if (onWarning is null) return;
        try { onWarning(message); } catch { }
    }

    internal static bool IsSafePipeName(string? name) =>
        !string.IsNullOrWhiteSpace(name) && ValidPipeName().IsMatch(name);

    internal static string? ResolveUiExecutable(string? overridePath, string appBaseDirectory)
    {
        if (!string.IsNullOrWhiteSpace(overridePath) && File.Exists(overridePath))
            return Path.GetFullPath(overridePath);

        var beside = Path.Combine(appBaseDirectory, "exo-ui.exe");
        if (File.Exists(beside)) return beside;

        var dir = new DirectoryInfo(appBaseDirectory);
        for (var depth = 0; depth < 8 && dir is not null; depth++, dir = dir.Parent)
        {
            var release = Path.Combine(dir.FullName, "native-ui", "target", "release", "exo-ui.exe");
            if (File.Exists(release)) return release;
            var debug = Path.Combine(dir.FullName, "native-ui", "target", "debug", "exo-ui.exe");
            if (File.Exists(debug)) return debug;
        }
        return null;
    }

    private static void StartGameServices()
    {
        BackgroundGuard.Queue(ExoLinks.Register);
        Achievements.AchievementWatch.Start();
    }

    internal const string MissingFileMessage = "Exo is missing a file. Reinstall Exo to repair it.";
    internal static TimeSpan HangCheckInterval = TimeSpan.FromSeconds(15);
    internal static Func<DateTime> UtcNow = static () => DateTime.UtcNow;

    internal static void ExecuteUiExitHandler(
        Func<bool> keepHostForUpdate,
        Action handOverToUpdateRecovery,
        Action stopForUiExit,
        Action stopForHandlerFailure,
        Action? notifyRestart = null,
        Action? logRestart = null)
    {
        var transitioned = false;
        try
        {
            if (keepHostForUpdate())
            {
                handOverToUpdateRecovery();
                transitioned = true;
                if (notifyRestart is not null) BackgroundGuard.Run(notifyRestart);
                if (logRestart is not null) BackgroundGuard.Run(logRestart);
                return;
            }
            stopForUiExit();
            transitioned = true;
        }
        finally
        {
            if (!transitioned) stopForHandlerFailure();
        }
    }

    internal static void DisposeForegroundWatcher(Func<Action, bool> enqueue, Action dispose, TimeSpan budget)
    {
        var done = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        void Unhook()
        {
            try { dispose(); } catch { }
            finally { done.TrySetResult(); }
        }
        if (enqueue(Unhook)) done.Task.Wait(budget);
        else Unhook();
    }

    internal static void ExecuteInstallCompletedHandler(
        Func<bool> cleanQuit,
        Action signalRecovery,
        Action stopForHandlerFailure,
        Func<bool>? hasExited = null)
    {
        try
        {
            if (hasExited is not null && !hasExited()) return;
            if (cleanQuit()) return;
            signalRecovery();
        }
        catch
        {
            stopForHandlerFailure();
            throw;
        }
    }

    internal static bool KeepHostForUpdate(bool installing, UpdateFlow.State state, bool cleanQuit) =>
        state is UpdateFlow.State.Applying or UpdateFlow.State.Restarting ||
        !cleanQuit && (installing || state is UpdateFlow.State.Downloading);

    internal static int Run(Options options) => Run(options, App.Services);

    internal static int Run(Options options, AppServices services, CancellationToken shutdown = default)
    {
        if (options.SpawnUi && !PackagedSmoke.Enabled && !HostMode.IsDisposable && !HostMode.TestRun) ExoLauncher.Helpers.UpdateStartupCheck.Begin();
        var exe = options.SpawnUi ? ResolveUiExecutable(options.UiExecutableOverride, AppContext.BaseDirectory) : null;
        if (options.SpawnUi && exe is null)
        {
            AppLog.Error("RuneHostSession: exo-ui.exe not found.");
            if (!HostMode.TestRun) Win32Native.MessageBoxW(IntPtr.Zero, MissingFileMessage, "Exo Launcher", 0x10);
            return 2;
        }
        services.Initialize();
        services.Updater.AdoptEarly(ExoLauncher.Helpers.UpdateStartupCheck.Early);
        if (options.SpawnUi && !PackagedSmoke.Enabled && !HostMode.TestRun)
        {
            ExoLauncher.Helpers.Telemetry.Consent = () => services.Settings.Shared.SendUsageData;
            ExoLauncher.Helpers.CrashReport.Consent = () => services.Settings.Shared.SendCrashReports;
            ExoLauncher.Helpers.CrashReport.DiagnosticLogsConsent = () => services.Settings.Shared.SendDiagnosticLogs;
        }
        if (options.SpawnUi && !PackagedSmoke.Enabled && !HostMode.IsDisposable && !HostMode.TestRun && !ForegroundWatcher.StartedQuiet &&
            services.Updater.SettleKeptUpdate(services.AppVersion))
        {
            var started = false;
            try { started = services.Updater.ApplyKeptAtStartAsync(services.AppVersion).GetAwaiter().GetResult(); }
            catch (Exception ex) { AppLog.Warn("Update at start failed: " + ex.GetType().Name); }
            if (started)
            {
                UpdateHandOff.Save(UpdateHandOff.FilePath, Program.LaunchArgs, DateTimeOffset.UtcNow);
                services.Shutdown();
                return 0;
            }
        }
        KeepAwake.SettingOn = () => true;

        var dispatcherController = new Lazy<DispatcherQueueController>(() =>
        {
            var controller = DispatcherQueueController.CreateOnDedicatedThread();
            var q = controller.DispatcherQueue;
            var syncReady = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            if (q.TryEnqueue(() => UiGuard.Run(() =>
            {
                SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(q));
                syncReady.TrySetResult();
            })))
            {
                syncReady.Task.Wait(TimeSpan.FromSeconds(2));
            }
            return controller;
        });
        var transport = new NamedPipeHostTransport(options.PipeName);
        var mainTransports = new List<NamedPipeHostTransport> { transport };
        var bridge = new WebHostBridge(services, () => dispatcherController.Value.DispatcherQueue);
        lock (ActiveUiLock) _activeBridge = bridge;
        using var stop = new ManualResetEventSlim(false);
        string? shutdownReason = null;
        void TriggerStop(string reason)
        {
            Interlocked.CompareExchange(ref shutdownReason, reason, null);
            BackgroundGuard.Run(stop.Set);
        }
        using var shutdownRegistration = shutdown.Register(() => BackgroundGuard.Run(() => TriggerStop("host shutdown requested")));
        bridge.RequestHostShutdown = () => BackgroundGuard.Run(() => TriggerStop("host shutdown requested"));
        bridge.Attach(transport);
        transport.Start();
        AppLog.Info($"RuneHostSession: listening on {transport.FullPipePath} (spawnUi={options.SpawnUi})");

        ConsoleCancelEventHandler onCancel = (_, e) =>
        {
            e.Cancel = true;
            TriggerStop("console cancel");
        };
        Console.CancelKeyPress += onCancel;

        Process? uiProcess = null;
        UiHandover? handover = null;
        UiStderrBuffer? currentStderr = null;
        ProcessTarget? currentTarget = null;
        var snapshotFile = new UiSnapshotFile(PathHelper.AppDataDir);
        var processEnder = new UiProcessEnder();
        var handoverCandidates = new Dictionary<string, HandoverCandidate>();
        var candidateGate = new object();
        var postSpawnCts = new CancellationTokenSource();
        ForegroundWatcher? foregroundWatcher = null;
        var sessionExitCode = 0;
        var uiLifecycle = new object();
        var recoverUi = new SerializedAutoResetEvent();
        var exitHandlers = new List<(Process Child, EventHandler Handler)>();
        var uiExitedDuringUpdate = false;
        var sessionClosing = false;
        var recoveryStarting = false;
        var deferredRecovery = false;
        string? deferredOldExit = null;
        (int Pid, string Pipe)? deferredNewExit = null;
        Process? oldHandoverProcess = null;
        ProcessTarget? oldHandoverTarget = null;
        UiStderrBuffer? oldHandoverStderr = null;
        int? oldExitCode = null;
        IHostTransport? oldHandoverTransport = null;
        NamedPipeHostTransport? oldHandoverPrimaryTransport = null;
        var activeTransport = transport;
        var restartTracker = new UiSnapshotRestartTracker();
        var trayStart = ForegroundWatcher.HasStartupArg(Environment.GetCommandLineArgs());
        UiStderrBuffer? lastEndedCandidateStderr = null;
        int? lastEndedCandidateExitCode = null;
        transport.ClientConnected += () => snapshotFile.Delete();
        void EnsurePrimaryTransport()
        {
            if (!transport.IsDetached) return;
            var replacement = new NamedPipeHostTransport(options.PipeName);
            replacement.ClientConnected += () => snapshotFile.Delete();
            bridge.Attach(replacement);
            replacement.Start();
            transport = replacement;
            mainTransports.Add(replacement);
            AppLog.Info($"RuneHostSession: listening on {replacement.FullPipePath} (replaced pipe)");
        }

        void WireStderr(Process child, UiStderrBuffer buffer)
        {
            child.ErrorDataReceived += (_, e) => BackgroundGuard.Run(() =>
            {
                if (string.IsNullOrWhiteSpace(e.Data)) return;
                buffer.Add(e.Data);
            });
            child.BeginErrorReadLine();
        }
        void ClearPoisonSnapshot(Process child, int? exitCode)
        {
            if (restartTracker.NoteExit(child.Id, exitCode))
            {
                handover?.ClearSnapshot();
                AppLog.Info("RuneHostSession: the interface started with a view snapshot and exited before healthy; next start is plain.");
            }
        }
        void RunExistingExitHandling(Process? child, UiStderrBuffer buffer, int? exitCode)
        {
            ExecuteUiExitHandler(
                () =>
                {
                    var cleanQuit = ExoLauncher.Services.DiscordHost.DiscordHostService.CleanUiQuit(services.DiscordHost.UiQuittingRequested, exitCode);
                    return KeepHostForUpdate(services.Updater.Installing, services.Updater.State, cleanQuit);
                },
                () => uiExitedDuringUpdate = true,
                () => TriggerStop("ui process exited"),
                () => TriggerStop("ui exit handler failed"),
                options.RestartNotificationForTests ?? services.DiscordHost.UiRestarting,
                () => AppLog.Info("RuneHostSession: exo-ui exited during an update; keeping the host up."));
        }
        void HookUiExit(Process child, HandoverCandidate? candidate, UiStderrBuffer buffer)
        {
            void OnUiExit(object? sender, EventArgs args)
            {
                var detachOld = false;
                var deleteAttemptSnapshot = false;
                lock (uiLifecycle)
                {
                    if (sessionClosing || stop.IsSet) return;
                    if (candidate is not null && !candidate.Promoted)
                    {
                        handover?.OnNewExited(child.Id);
                        return;
                    }
                    int? exitCode = null;
                    try { exitCode = child.HasExited ? child.ExitCode : null; } catch { }
                    var isOld = ReferenceEquals(oldHandoverProcess, child);
                    if (isOld)
                    {
                        oldExitCode = exitCode;
                        oldHandoverStderr = buffer;
                    }
                    if (isOld && handover?.IsRunning == true)
                    {
                        handover.OnOldExited(child.Id);
                        detachOld = true;
                        if (restartTracker.UsedSnapshot(child.Id)) deleteAttemptSnapshot = true;
                        return;
                    }
                    if (!ReferenceEquals(uiProcess, child))
                    {
                        if (oldHandoverTransport is not null) detachOld = true;
                        return;
                    }
                    deleteAttemptSnapshot = restartTracker.UsedSnapshot(child.Id);
                    ClearPoisonSnapshot(child, exitCode);
                    RunExistingExitHandling(child, buffer, exitCode);
                }
                if (detachOld) bridge.DetachTransport(oldHandoverTransport ?? oldHandoverPrimaryTransport);
                if (deleteAttemptSnapshot) snapshotFile.Delete();
            }
            EventHandler exitHandler = (s, e) => BackgroundGuard.Run(() => OnUiExit(s, e));
            lock (exitHandlers) exitHandlers.Add((child, exitHandler));
            child.Exited += exitHandler;
            child.EnableRaisingEvents = true;
            if (child.HasExited) BackgroundGuard.Run(() => OnUiExit(child, EventArgs.Empty));
        }
        Process? StartUi(string executable, string? snapshotJson = null)
        {
            HostTrim.SetHidden(false);
            EnsurePrimaryTransport();
            UiRenderProgress.BeginSession(UtcNow());
            string? snapshotPath = null;
            if (!string.IsNullOrWhiteSpace(snapshotJson))
            {
                try { snapshotPath = snapshotFile.Write(snapshotJson!); } catch { snapshotPath = null; }
            }
            var buffer = new UiStderrBuffer();
            var child = Process.Start(BuildUiStartInfo(executable, options.PipeName, trayStart, snapshotPath, updateReady: UpdatePicture.TakeReady()));
            trayStart = false;
            if (child is null)
            {
                if (snapshotPath is not null) snapshotFile.Delete();
                return null;
            }
            WireStderr(child, buffer);
            var target = new ProcessTarget(child);
            lock (uiLifecycle)
            {
                Volatile.Write(ref uiProcess, child);
                lock (ActiveUiLock) _activeUiProcess = child;
                currentStderr = buffer;
                currentTarget = target;
                activeTransport = transport;
                restartTracker.Started(child.Id, snapshotPath is not null);
            }
            HookUiExit(child, null, buffer);
            return child;
        }
        bool StartHandoverNewUi(string exePath, string pipeName, string snapshotJson, out int processId)
        {
            processId = 0;
            NamedPipeHostTransport? candidateTransport = null;
            try
            {
                var snapshotPath = snapshotFile.Write(snapshotJson);
                candidateTransport = new NamedPipeHostTransport(pipeName);
                candidateTransport.ClientConnected += () => snapshotFile.Delete();
                bridge.AttachSecondary(candidateTransport);
                candidateTransport.Start();
                var child = Process.Start(BuildUiStartInfo(exePath, pipeName, startInTray: false, snapshotPath, takeOver: true));
                if (child is null)
                {
                    var leftover = bridge.AbortHandoverCandidate();
                    bridge.DetachTransport(leftover);
                    bridge.DetachTransport(candidateTransport);
                    snapshotFile.Delete();
                    return false;
                }
                var buffer = new UiStderrBuffer();
                WireStderr(child, buffer);
                var target = new ProcessTarget(child);
                var candidate = new HandoverCandidate
                {
                    Process = child,
                    Target = target,
                    Transport = candidateTransport,
                    PipeName = pipeName,
                    Stderr = buffer,
                };
                lock (candidateGate) handoverCandidates[pipeName] = candidate;
                HookUiExit(child, candidate, buffer);
                processId = child.Id;
                return true;
            }
            catch (Exception ex)
            {
                AppLog.Warn("RuneHostSession: handover interface failed to start: " + ex.GetType().Name);
                if (candidateTransport is not null)
                {
                    var leftover = bridge.AbortHandoverCandidate();
                    bridge.DetachTransport(leftover);
                    bridge.DetachTransport(candidateTransport);
                }
                snapshotFile.Delete();
                return false;
            }
        }
        void EndHandoverNewUi(string pipeName, int processId)
        {
            HandoverCandidate? candidate;
            lock (candidateGate)
            {
                handoverCandidates.Remove(pipeName, out candidate);
            }
            if (candidate is null)
            {
                bridge.DetachTransport(bridge.AbortHandoverCandidate());
                return;
            }
            candidate.Ended = true;
            lastEndedCandidateStderr = candidate.Stderr;
            lastEndedCandidateExitCode = candidate.Target.ExitCode;
            processEnder.End(candidate.Target, pipeName, snapshotFile.FilePath, "handover-candidate");
            var leftover = bridge.AbortHandoverCandidate();
            bridge.DetachTransport(leftover);
            bridge.DetachTransport(candidate.Transport);
        }
        bool TryPromoteNewUi(string pipeName, int processId)
        {
            var deleteFile = false;
            bool promoted;
            lock (uiLifecycle)
            {
                if (sessionClosing || stop.IsSet) return false;
                HandoverCandidate? candidate;
                lock (candidateGate) handoverCandidates.TryGetValue(pipeName, out candidate);
                if (candidate is null || candidate.Promoted || candidate.Ended || candidate.Process.Id != processId) return false;
                if (candidate.Target.HasExited || candidate.Process.HasExited) return false;
                var old = bridge.PromoteHandoverCandidate(candidate.Transport, processId);
                if (old is null) return false;
                oldHandoverTransport = old;
                candidate.Promoted = true;
                Volatile.Write(ref uiProcess, candidate.Process);
                lock (ActiveUiLock) _activeUiProcess = candidate.Process;
                currentStderr = candidate.Stderr;
                currentTarget = candidate.Target;
                activeTransport = candidate.Transport;
                mainTransports.Add(candidate.Transport);
                HostWindow.ClearNativeState();
                UiRenderProgress.BeginSession(UtcNow());
                HostTrim.SetHidden(false);
                lock (candidateGate) handoverCandidates.Remove(pipeName);
                deleteFile = true;
                promoted = true;
            }
            if (deleteFile) snapshotFile.Delete();
            if (promoted && oldHandoverTarget is not null && oldHandoverTarget.HasExited && oldHandoverTransport is not null)
                bridge.DetachTransport(oldHandoverTransport);
            return promoted;
        }
        bool IsNewUiAlive(int processId)
        {
            lock (candidateGate)
            {
                foreach (var candidate in handoverCandidates.Values)
                    if (candidate.Process.Id == processId) return !candidate.Ended && !candidate.Target.HasExited;
            }
            return false;
        }
        bool IsOldUiAlive(int processId) =>
            oldHandoverTarget is not null && oldHandoverProcess is not null && oldHandoverProcess.Id == processId && !oldHandoverTarget.HasExited;
        void EndOldUi(string reason)
        {
            var target = oldHandoverTarget;
            if (target is null || target.HasExited) return;
            processEnder.End(target, options.PipeName, null, reason);
            bridge.DetachTransport(oldHandoverTransport);
        }
        void OnHandoverEnded()
        {
            string? oldOutcome;
            (int Pid, string Pipe)? newExit;
            bool deferred;
            lock (uiLifecycle)
            {
                oldOutcome = deferredOldExit;
                deferredOldExit = null;
                newExit = deferredNewExit;
                deferredNewExit = null;
                deferred = deferredRecovery;
                deferredRecovery = false;
            }
            if (newExit is { } ne)
            {
                var oldTarget = oldHandoverTarget;
                if (oldTarget is not null && !oldTarget.HasExited) EndOldUi("new-exited");
                Process? deadProcess = null;
                try { deadProcess = Process.GetProcessById(ne.Pid); } catch { }
                int? code = lastEndedCandidateExitCode;
                var buffer = lastEndedCandidateStderr ?? new UiStderrBuffer();
                lock (uiLifecycle)
                {
                    if (!sessionClosing && !stop.IsSet) RunExistingExitHandling(deadProcess, buffer, code);
                }
                try { deadProcess?.Dispose(); } catch { }
            }
            else if (oldOutcome is not null)
            {
                bool oldIsStillSlot;
                Process? oldProc;
                UiStderrBuffer buffer;
                int? code;
                lock (uiLifecycle)
                {
                    oldIsStillSlot = ReferenceEquals(uiProcess, oldHandoverProcess);
                    oldProc = oldHandoverProcess;
                    buffer = oldHandoverStderr ?? currentStderr ?? new UiStderrBuffer();
                    code = oldExitCode;
                    if (oldIsStillSlot && !sessionClosing && !stop.IsSet) RunExistingExitHandling(oldProc, buffer, code);
                }
            }
            if (deferred) recoverUi.Set();
        }
        void OnInstallCompleted()
        {
            lock (uiLifecycle)
            {
                if (sessionClosing || stop.IsSet || uiProcess is not { } exitedUi) return;
                ExecuteInstallCompletedHandler(
                    () =>
                    {
                        int? exitCode = null;
                        try { exitCode = exitedUi.ExitCode; } catch { }
                        return ExoLauncher.Services.DiscordHost.DiscordHostService.CleanUiQuit(services.DiscordHost.UiQuittingRequested, exitCode);
                    },
                    () =>
                    {
                        uiExitedDuringUpdate = true;
                        if (!recoverUi.Set()) throw new InvalidOperationException("UI recovery signal is closed.");
                    },
                    () => TriggerStop("ui install handler failed"),
                    () => exitedUi.HasExited);
            }
        }
        void OnInstallCompletedGuarded() => BackgroundGuard.Run(OnInstallCompleted);

        handover = new UiHandover(new DelegateUiHandoverHost
        {
            OldUiAliveCallback = () => Volatile.Read(ref uiProcess) is { HasExited: false },
            OldUiProcessIdCallback = () =>
            {
                try { return Volatile.Read(ref uiProcess)?.Id ?? 0; } catch { return 0; }
            },
            CanHandOverCallback = reason =>
            {
                lock (uiLifecycle)
                {
                    var allowed = HandoverAllowedByLifecycle(sessionClosing, stop.IsSet, recoveryStarting,
                        services.Updater.State, handover?.IsRunning == true, out var why);
                    reason = allowed ? null : why;
                    return allowed;
                }
            },
            StartNewUiCallback = StartHandoverNewUi,
            IsNewUiAliveCallback = IsNewUiAlive,
            EndNewUiCallback = EndHandoverNewUi,
            TryPromoteNewUiCallback = TryPromoteNewUi,
            IsOldUiAliveCallback = IsOldUiAlive,
            EndOldUiCallback = EndOldUi,
            ExistingExitHandlingForOldCallback = outcome =>
            {
                lock (uiLifecycle) deferredOldExit = outcome;
            },
            ExistingExitHandlingForNewCallback = (processId, pipeName) =>
            {
                lock (uiLifecycle) deferredNewExit = (processId, pipeName);
            },
            BridgeBeginHandoverCallback = () =>
            {
                lock (uiLifecycle)
                {
                    oldHandoverProcess = Volatile.Read(ref uiProcess);
                    oldHandoverTarget = currentTarget;
                    oldHandoverStderr = currentStderr;
                    oldExitCode = null;
                    oldHandoverTransport = null;
                    oldHandoverPrimaryTransport = activeTransport;
                }
                snapshotFile.Delete();
                bridge.BeginHandover();
            },
            BridgeCandidateReadyCallback = (pipeName, pid) =>
            {
                var ready = bridge.MarkHandoverCandidateReady(pipeName, pid);
                snapshotFile.Delete();
                return ready;
            },
            BridgeAbortCandidateCallback = _ =>
            {
                bridge.DetachTransport(bridge.AbortHandoverCandidate());
            },
            BridgePromoteCandidateCallback = _ => { },
            ClearNativeStateCallback = () => HostWindow.ClearNativeState(),
            OnHandoverFinishedCallback = OnHandoverEnded,
            SendToOldCallback = (name, data) =>
            {
                if (name == "ui.handoverAsk") bridge.PostHandoverAskEvent();
                else if (name == "ui.handoverYield") bridge.PostHandoverYieldEvent(data);
                else if (name == "ui.handoverSwap") bridge.PostHandoverSwapEvent(oldHandoverTransport);
            },
            SendToNewCallback = (_, name, _) =>
            {
                if (name == "ui.handoverShow") bridge.PostHandoverShowEventToNew();
            },
            LogCallback = message => AppLog.Info(message),
        }, options.PipeName);
        using var sessionCts = new CancellationTokenSource();
        using var sessionStopRegistration = shutdown.Register(() => { try { sessionCts.Cancel(); } catch { } });
        Volatile.Write(ref _activeHandover, handover);
        _activeStopToken = sessionCts.Token;
        bridge.HandOverUi = () => HandOverUi(exe ?? string.Empty, sessionCts.Token);
        bridge.OnStoreUiSnapshot = snapshot => handover.StoreSnapshot(snapshot);
        bridge.OnUiHandoverVerdict = (ok, reason, snapshot) => handover.OnVerdict(ok, reason, snapshot);
        bridge.OnUiHandoverReady = (pipe, clientPid, wireVersion, schemaHash) => handover.OnNewReady(pipe, clientPid, wireVersion, schemaHash);
        bridge.OnUiHandoverAck = (pipe, clientPid, step) => handover.OnAck(pipe, clientPid, step);
        bridge.OnStartupHealthy = () =>
        {
            lock (uiLifecycle)
            {
                try
                {
                    var current = Volatile.Read(ref uiProcess);
                    if (current is not null) restartTracker.Healthy(current.Id);
                }
                catch { }
            }
        };

        services.Updater.InstallCompleted += OnInstallCompletedGuarded;
        try
        {
            if (exe is not null)
            {
                lock (uiLifecycle)
                {
                    if (StartUi(exe) is null)
                    {
                        AppLog.Error("RuneHostSession: failed to start exo-ui.exe.");
                        return 3;
                    }
                }
                var startCt = postSpawnCts.Token;
                BackgroundGuard.Queue(() =>
                {
                    if (startCt.IsCancellationRequested) return;
                    snapshotFile.CleanupLeftover();
                    try { services.DiscordHost.Start(); } catch (Exception ex) { AppLog.Warn("Discord host: " + ex.GetType().Name); }
                    if (!startCt.IsCancellationRequested) services.DiscordVoice.Start();
                }, startCt);
                var watchToken = postSpawnCts.Token;
                BackgroundGuard.QueueAsync(async () =>
                {
                    while (!stop.IsSet)
                    {
                        try { await Task.Delay(HangCheckInterval, watchToken).ConfigureAwait(false); }
                        catch (OperationCanceledException) { return; }
                        catch (ObjectDisposedException) { return; }
                        var child = Volatile.Read(ref uiProcess);
                        if (child is null || !TryGetUptimeStart(child, out var startedUtc)) continue;
                        var nowUtc = UtcNow();
                        if (UiRenderProgress.Hang(nowUtc, out var frames, out var visible))
                        {
                            var minutes = (nowUtc - startedUtc).TotalMinutes;
                            AppLog.Warn($"RuneHostSession: exo-ui stopped drawing (frames={frames}, visible={visible}, up {minutes:F1} min); it may be frozen.");
                            ExoLauncher.Helpers.CrashReport.Submit(
                                ExoLauncher.Helpers.CrashReport.NativeUiHang,
                                $"Exo's interface stopped drawing while running (frames={frames}, visible={visible}, exit not reached).",
                                "startup");
                        }
                    }
                }, postSpawnCts.Token);
            }

            else
            {
                snapshotFile.CleanupLeftover();
                try { services.DiscordHost.Start(); } catch (Exception ex) { AppLog.Warn("Discord host: " + ex.GetType().Name); }
                services.DiscordVoice.Start();
            }

            if (!stop.IsSet && !HostMode.TestRun)
            {
                var postCt = postSpawnCts.Token;
                HostIdleDiagnostics.RegisterDomainCacheProbe(() => SnapshotDomainCaches(services));
                HostIdleDiagnostics.StartFromEnvIfConfigured(postCt);
                BackgroundGuard.Queue(() =>
                {
                    if (postCt.IsCancellationRequested) return;
                    try
                    {
                        var queue = dispatcherController.Value.DispatcherQueue;
                        queue.TryEnqueue(() => UiGuard.Run(() =>
                        {
                            if (postCt.IsCancellationRequested) return;
                            var watcher = ForegroundWatcher.StartActivityOnly();
                            var prior = Interlocked.Exchange(ref foregroundWatcher, watcher);
                            prior?.Dispose();
                            bridge.RefreshRunStateSchedule();
                        }));
                    }
                    catch { }
                    bridge.EnsureCoreServicesWired();
                    if (options.SpawnUi && !PackagedSmoke.Enabled && !HostMode.IsDisposable && !RecoveryMode.SafeMode)
                        _ = services.Library.WarmFromDiskAsync();
                    bridge.EnsureHeadlessMusicWired();
                    if (!RecoveryMode.SafeMode) bridge.StartBackgroundMonitors();
                    if (options.SpawnUi)
                    {
                        BackgroundGuard.QueueAsync(async () =>
                        {
                            try
                            {
                                await Task.Delay(TimeSpan.FromSeconds(20), postCt).ConfigureAwait(false);
                                BackgroundTrim.CompactIdleHeap(force: true);
                            }
                            catch (OperationCanceledException) { }
                        }, postCt);
                        if (!PackagedSmoke.Enabled && !HostMode.IsDisposable)
                        {
                            _ = services.Updater.OpenCheck(services.AppVersion);
                            TaskbarJumpList.StartRegistration();
                        }
                        services.StartDeferredServices();
                        StartGameServices();
                        if (!PackagedSmoke.Enabled)
                        {
                            Telemetry.Start();
                            Telemetry.Track("app.start", ("startup_ms", (long)(DateTime.Now - Process.GetCurrentProcess().StartTime).TotalMilliseconds));
                            if (ExoLauncher.Helpers.CrashReport.Consent()) PendingReports.SendOnLaunch(TimeSpan.FromSeconds(15));
                            BackgroundGuard.Queue(() =>
                            {
                                try { Adapters.StoreWindowHider.CollapseOrphanSurfaces(); } catch { }
                                InstalledAppsEntry.Refresh(AppServices.RunningVersion);
                            });
                        }
                    }
                }, postCt);
            }

            while (recoverUi.WaitAny(stop.WaitHandle) == 1)
            {
                Process? exited = null;
                UiStderrBuffer? previousBuffer = null;
                int? exitCode = null;
                lock (uiLifecycle)
                {
                    if (sessionClosing || stop.IsSet) break;
                    if (RecoveryDefersForLifecycle(handover?.IsRunning == true, recoveryStarting, services.Updater.State))
                    {
                        deferredRecovery = true;
                        continue;
                    }
                    if (!uiExitedDuringUpdate || services.Updater.Installing ||
                        services.Updater.State == UpdateFlow.State.Restarting)
                    {
                        if (deferredRecovery)
                        {
                            deferredRecovery = false;
                            uiExitedDuringUpdate = false;
                            AppLog.Info("RuneHostSession: deferred restart acknowledged; the successor interface stays up.");
                        }
                        continue;
                    }
                    if (uiProcess is not { HasExited: true } oldChild)
                    {
                        if (deferredRecovery)
                        {
                            deferredRecovery = false;
                            uiExitedDuringUpdate = false;
                            AppLog.Info("RuneHostSession: deferred restart acknowledged; the successor interface stays up.");
                        }
                        continue;
                    }
                    exited = oldChild;
                    previousBuffer = currentStderr;
                    try { exitCode = oldChild.ExitCode; } catch { }
                    uiExitedDuringUpdate = false;
                    deferredRecovery = false;
                    recoveryStarting = true;
                    HostWindow.ClearNativeState();
                }
                if (exited is null) continue;
                try { exited.WaitForExit(); } catch { }
                string[] previousStderr = previousBuffer?.SnapshotAndClear() ?? [];
                lock (uiLifecycle)
                {
                    if (stop.IsSet) { recoveryStarting = false; break; }
                    try
                    {
                        if (StartUi(exe!, handover?.LatestSnapshot) is null)
                            throw new InvalidOperationException("Windows did not start exo-ui.exe.");
                    }
                    catch (Exception ex)
                    {
                        AppLog.Warn("RuneHostSession: exo-ui restart failed: " + ex.GetType().Name);
                        recoveryStarting = false;
                        TriggerStop("ui process exited");
                        break;
                    }
                    recoveryStarting = false;
                }
                try { exited.Dispose(); } catch { }
                if (exitCode is int code && code != 0)
                {
                    CrashReport.Submit(CrashReport.NativeUiExit,
                        $"Exo's interface exited with code {code}. Last stderr: {previousStderr.LastOrDefault() ?? "(none)"}", "startup");
                }
            }
        }
        finally
        {
            lock (uiLifecycle)
            {
                sessionClosing = true;
                services.Updater.InstallCompleted -= OnInstallCompletedGuarded;
                recoverUi.Dispose();
            }
            try { sessionCts.Cancel(); } catch { }
            try { postSpawnCts.Cancel(); } catch { }
            postSpawnCts.Dispose();
            HostWindow.ClearNativeState();
            List<HandoverCandidate> leftovers;
            lock (candidateGate)
            {
                leftovers = [.. handoverCandidates.Values];
                handoverCandidates.Clear();
            }
            foreach (var leftoverCandidate in leftovers)
            {
                processEnder.End(leftoverCandidate.Target, leftoverCandidate.PipeName, snapshotFile.FilePath, "shutdown");
                bridge.DetachTransport(leftoverCandidate.Transport);
            }
            lock (ActiveUiLock)
            {
                if (ReferenceEquals(_activeUiProcess, uiProcess)) _activeUiProcess = null;
                if (ReferenceEquals(_activeBridge, bridge)) _activeBridge = null;
                if (ReferenceEquals(_activeHandover, handover)) _activeHandover = null;
                if (_activeStopToken == sessionCts.Token) _activeStopToken = CancellationToken.None;
            }
            Console.CancelKeyPress -= onCancel;
            try { bridge.Detach(); } catch { }
            snapshotFile.Delete();
            foreach (var mainTransport in mainTransports)
            {
                try { mainTransport.Detach(); } catch { }
            }
            if (oldHandoverTransport is not null) bridge.DetachTransport(oldHandoverTransport);
            try { if (services.IsMusicEngineCreated) services.MusicEngine.Close(); } catch { }
            foreach (var proc in new[] { uiProcess, oldHandoverProcess })
            {
                if (proc is null) continue;
                try
                {
                    if (!proc.HasExited) proc.WaitForExit(1500);
                    if (proc.HasExited) proc.WaitForExit();
                }
                catch { }
            }
            string[] capturedStderr = currentStderr?.Snapshot() ?? [];
            var reason = Volatile.Read(ref shutdownReason) ?? "stop";
            var uiExited = false;
            int? uiExitCode = null;
            if (uiProcess is not null)
            {
                try
                {
                    uiExited = uiProcess.HasExited;
                    if (uiExited) uiExitCode = uiProcess.ExitCode;
                }
                catch { }
            }
            (Process Child, EventHandler Handler)[] hooked;
            lock (exitHandlers) hooked = [.. exitHandlers];
            foreach (var (hookedChild, handler) in hooked)
            {
                try { hookedChild.Exited -= handler; } catch { }
                try { hookedChild.EnableRaisingEvents = false; } catch { }
            }
            if (uiProcess is not null)
            {
                try { uiProcess.Dispose(); } catch { }
            }
            if (oldHandoverProcess is not null && !ReferenceEquals(oldHandoverProcess, uiProcess))
            {
                try { oldHandoverProcess.Dispose(); } catch { }
            }
            var stderrSummary = capturedStderr.Length > 0
                ? $" stderr=[{string.Join(" | ", capturedStderr)}]"
                : string.Empty;
            var reportBudget = TimeSpan.FromSeconds(2);
            if (uiExitCode is int code && code != 0)
            {
                if (reason is "ui process exited" or "ui already exited")
                    sessionExitCode = code;
                AppLog.WriteImmediate("ERROR", $"RuneHostSession: stopping ({reason}); exo-ui exited with code {code}.{stderrSummary}");
                ExoLauncher.Helpers.CrashReport.SubmitFinal(
                    ExoLauncher.Helpers.CrashReport.NativeUiExit,
                    $"Exo's interface exited with code {code}. Last stderr: {(capturedStderr.Length > 0 ? capturedStderr[^1] : "(none)")}",
                    "startup",
                    reportBudget);
            }
            else
            {
                AppLog.WriteImmediate("INFO", $"RuneHostSession: stopping ({reason}); uiExited={uiExited}{(uiExitCode is int c ? $", uiExitCode={c}" : string.Empty)}.{stderrSummary}");
                CrashReport.Flush(reportBudget);
            }
            var normalExit = ExoLauncher.Services.DiscordHost.DiscordHostService.CleanUiQuit(
                services.DiscordHost.UiQuittingRequested, uiExitCode);
            try { services.DiscordHost.ExoEnding(normalExit); } catch (Exception ex) { AppLog.Warn("Discord host: " + ex.Message); }
            try { services.Shutdown(uiExitCode); } catch { }
            try { KeepAwake.Shared.ReleaseAll(); } catch { }
            if (dispatcherController.IsValueCreated)
            {
                var watcher = Interlocked.Exchange(ref foregroundWatcher, null);
                if (watcher is not null)
                {
                    DisposeForegroundWatcher(action => dispatcherController.Value.DispatcherQueue.TryEnqueue(() => UiGuard.Run(action)),
                        watcher.Dispose, TimeSpan.FromSeconds(1));
                }
                try { dispatcherController.Value.ShutdownQueueAsync().AsTask().Wait(TimeSpan.FromSeconds(2)); } catch { }
            }
        }
        return sessionExitCode;
    }

    private static bool TryGetUptimeStart(Process process, out DateTime startedUtc)
    {
        startedUtc = default;
        try
        {
            if (process.HasExited) return false;
            startedUtc = process.StartTime.ToUniversalTime();
            return true;
        }
        catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception or NotSupportedException)
        {
            return false;
        }
    }

    private sealed class HandoverCandidate
    {
        internal required Process Process { get; init; }
        internal required ProcessTarget Target { get; init; }
        internal required NamedPipeHostTransport Transport { get; init; }
        internal required string PipeName { get; init; }
        internal required UiStderrBuffer Stderr { get; init; }
        internal bool Promoted { get; set; }
        internal bool Ended { get; set; }
    }

    private static Dictionary<string, object?> SnapshotDomainCaches(AppServices services)
    {
        var map = new Dictionary<string, object?>
        {
            ["foregroundActivityHooked"] = ForegroundWatcher.ActivityHooked,
            ["hiddenStoresOwnedCount"] = Adapters.HiddenStoreRuntime.OwnedCount,
            ["hiddenStoresHandoffActive"] = Adapters.HiddenStoreRuntime.IsHandoffActive,
            ["libraryCachedGames"] = services.IsLibraryCreated ? services.Library.PeekCachedLibrary().Count : 0,
            ["steamAppInfoLoadedCount"] = Adapters.SteamAppInfoNames.LoadedCount,
            ["steamAppInfoRetainedTagCount"] = Adapters.SteamAppInfoNames.RetainedTagCount,
        };
        return map;
    }
}
