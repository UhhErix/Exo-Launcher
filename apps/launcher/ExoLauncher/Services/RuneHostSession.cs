using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.RegularExpressions;
using ExoLauncher.Helpers;
using Microsoft.UI.Dispatching;

namespace ExoLauncher.Services;

internal sealed partial class RuneHostSession
{
    private const int SwRestore = 9;
    private static readonly object ActiveUiLock = new();
    private static Process? _activeUiProcess;
    private static WebHostBridge? _activeBridge;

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

    internal static void RequestActivate()
    {
        Process? ui;
        lock (ActiveUiLock) ui = _activeUiProcess;
        if (ui is null) return;
        try
        {
            if (ui.HasExited) return;
            ui.Refresh();
            var hwnd = ui.MainWindowHandle;
            if (hwnd == IntPtr.Zero) return;
            if (IsIconic(hwnd)) ShowWindow(hwnd, SwRestore);
            SetForegroundWindow(hwnd);
        }
        catch { }
    }

    internal sealed record Options(string PipeName, bool SpawnUi, string? UiExecutableOverride);

    [GeneratedRegex("^[A-Za-z0-9._-]{1,120}$")]
    private static partial Regex ValidPipeName();

    internal static ProcessStartInfo BuildUiStartInfo(string exe, string pipeName)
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
        _ = Task.Run(ExoLinks.Register);
        Achievements.AchievementWatch.Start();
        FpsCounter.Start();
        Achievements.AchievementSource.Start();
    }

    internal const string MissingFileMessage = "Exo is missing a file. Reinstall Exo to repair it.";

    internal static int Run(Options options)
    {
        var exe = options.SpawnUi ? ResolveUiExecutable(options.UiExecutableOverride, AppContext.BaseDirectory) : null;
        if (options.SpawnUi && exe is null)
        {
            AppLog.Error("RuneHostSession: exo-ui.exe not found.");
            MessageBoxW(IntPtr.Zero, MissingFileMessage, "Exo Launcher", 0x10);
            return 2;
        }
        WebViewRuntimeLocator.ClearStaleBrowserFolderPin();
        var services = App.Services;
        services.Initialize();
        if (options.SpawnUi && !PackagedSmoke.Enabled && !HostMode.IsDisposable && !ForegroundWatcher.StartedQuiet &&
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
        if (options.SpawnUi && !PackagedSmoke.Enabled && !HostMode.IsDisposable)
        {
            _ = services.Updater.OpenCheck(services.AppVersion);
        }
        KeepAwake.SettingOn = () => true;

        var dispatcherController = DispatcherQueueController.CreateOnDedicatedThread();
        var queue = dispatcherController.DispatcherQueue;
        using (var syncReady = new ManualResetEventSlim(false))
        {
            if (queue.TryEnqueue(() => UiGuard.Run(() =>
            {
                SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(queue));
                syncReady.Set();
            })))
            {
                syncReady.Wait(TimeSpan.FromSeconds(2));
            }
        }
        using var transport = new NamedPipeHostTransport(options.PipeName);
        var bridge = new WebHostBridge(services, queue);
        lock (ActiveUiLock) _activeBridge = bridge;
        using var stop = new ManualResetEventSlim(false);
        string? shutdownReason = null;
        void TriggerStop(string reason)
        {
            Interlocked.CompareExchange(ref shutdownReason, reason, null);
            stop.Set();
        }
        bridge.RequestHostShutdown = () => TriggerStop("host shutdown requested");
        bridge.Attach(transport);
        transport.Start();
        bridge.StartBackgroundMonitors();
        if (options.SpawnUi)
        {
            services.StartDeferredServices();
            StartGameServices();
            if (!PackagedSmoke.Enabled)
            {
                ExoLauncher.Helpers.Telemetry.Consent = () => services.Settings.Current.SendUsageData;
                ExoLauncher.Helpers.CrashReport.Consent = () => services.Settings.Current.SendCrashReports;
                ExoLauncher.Helpers.CrashReport.DiagnosticLogsConsent = () => services.Settings.Current.SendDiagnosticLogs;
                Telemetry.Start();
                Telemetry.Track("app.start", ("startup_ms", (long)(DateTime.Now - Process.GetCurrentProcess().StartTime).TotalMilliseconds));
                if (ExoLauncher.Helpers.CrashReport.Consent()) PendingReports.SendOnLaunch(TimeSpan.FromSeconds(15));
                _ = Task.Run(() =>
                {
                    try { Adapters.StoreWindowHider.CollapseOrphanSurfaces(); } catch { }
                    InstalledAppsEntry.Refresh(AppServices.RunningVersion);
                });
            }
        }
        Action<int> onDiscordBadge = count => bridge.PostFriendsBadge(count);
        DiscordClient.DiscordSession.BadgeChanged += onDiscordBadge;
        _ = Task.Run(DiscordClient.DiscordSession.Start);
        AppLog.Info($"RuneHostSession: listening on {transport.FullPipePath} (spawnUi={options.SpawnUi})");

        ConsoleCancelEventHandler onCancel = (_, e) =>
        {
            e.Cancel = true;
            TriggerStop("console cancel");
        };
        Console.CancelKeyPress += onCancel;

        Process? uiProcess = null;
        var stderrLines = new Queue<string>(40);
        var stderrLock = new object();
        try
        {
            if (exe is not null)
            {
                var psi = BuildUiStartInfo(exe, options.PipeName);
                uiProcess = Process.Start(psi);
                if (uiProcess is null)
                {
                    AppLog.Error("RuneHostSession: failed to start exo-ui.exe.");
                    return 3;
                }
                uiProcess.ErrorDataReceived += (_, e) =>
                {
                    if (string.IsNullOrWhiteSpace(e.Data)) return;
                    lock (stderrLock)
                    {
                        if (stderrLines.Count >= 40) stderrLines.Dequeue();
                        stderrLines.Enqueue(e.Data);
                    }
                };
                uiProcess.BeginErrorReadLine();
                lock (ActiveUiLock) _activeUiProcess = uiProcess;
                uiProcess.EnableRaisingEvents = true;
                uiProcess.Exited += (_, _) => TriggerStop("ui process exited");
                HostTrim.SetHidden(false);
                if (uiProcess.HasExited) TriggerStop("ui already exited");
            }

            stop.Wait();
            return 0;
        }
        finally
        {
            HostWindow.ClearNativeState();
            lock (ActiveUiLock)
            {
                if (ReferenceEquals(_activeUiProcess, uiProcess)) _activeUiProcess = null;
                if (ReferenceEquals(_activeBridge, bridge)) _activeBridge = null;
            }
            Console.CancelKeyPress -= onCancel;
            DiscordClient.DiscordSession.BadgeChanged -= onDiscordBadge;
            try { bridge.Detach(); } catch { }
            try { transport.Detach(); } catch { }
            try { services.MusicEngine.Close(); } catch { }
            if (uiProcess is not null)
            {
                try
                {
                    if (!uiProcess.HasExited) uiProcess.WaitForExit(1500);
                    if (uiProcess.HasExited) uiProcess.WaitForExit();
                }
                catch { }
            }
            string[] capturedStderr;
            lock (stderrLock) capturedStderr = [.. stderrLines];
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
                uiProcess.Dispose();
            }
            var stderrSummary = capturedStderr.Length > 0
                ? $" stderr=[{string.Join(" | ", capturedStderr)}]"
                : string.Empty;
            if (uiExitCode is int code && code != 0)
            {
                AppLog.WriteImmediate("ERROR", $"RuneHostSession: stopping ({reason}); exo-ui exited with code {code}.{stderrSummary}");
            }
            else
            {
                AppLog.WriteImmediate("INFO", $"RuneHostSession: stopping ({reason}); uiExited={uiExited}{(uiExitCode is int c ? $", uiExitCode={c}" : string.Empty)}.{stderrSummary}");
            }
            try { services.Shutdown(); } catch { }
            try { KeepAwake.Shared.ReleaseAll(); } catch { }
            try { dispatcherController.ShutdownQueueAsync().AsTask().Wait(TimeSpan.FromSeconds(2)); } catch { }
        }
    }

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsIconic(IntPtr hWnd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "MessageBoxW")]
    private static extern int MessageBoxW(IntPtr owner, string text, string caption, uint type);
}
