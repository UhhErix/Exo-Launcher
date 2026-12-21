using System.Runtime.InteropServices;
using ExoLauncher.Services;

namespace ExoLauncher;

public static class Program
{
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    private static extern int SetCurrentProcessExplicitAppUserModelID(string appID);

    [DllImport("kernel32.dll")]
    private static extern uint SetErrorMode(uint uMode);

    private const uint ErrorModeNoDialogs = 0x0001 | 0x0002 | 0x8000;

    public const string AppUserModelId = "ImAvgErix.ExoLauncher";

    internal static string[] LaunchArgs { get; private set; } = [];

    internal static void InstallCrashHandlers()
    {
        CrashBreadcrumb.InstallNativeFilter();
        SubscribeManagedHandlers(h => AppDomain.CurrentDomain.UnhandledException += h,
            h => AppDomain.CurrentDomain.FirstChanceException += h);
        TaskScheduler.UnobservedTaskException += OnUnobservedTaskException;
    }

    internal static void SubscribeManagedHandlers(Action<UnhandledExceptionEventHandler> fatal,
        Action<EventHandler<System.Runtime.ExceptionServices.FirstChanceExceptionEventArgs>> first)
    {
        fatal(OnUnhandledException);
        first(OnFirstChanceException);
    }

    internal static void OnUnhandledException(object? sender, UnhandledExceptionEventArgs e)
    {
        var ex = e.ExceptionObject as Exception;
        CrashBreadcrumb.RememberFatal(ex);
        CrashBreadcrumb.Record("host-domain-unhandled", ex);
    }

    internal static void OnFirstChanceException(object? sender, System.Runtime.ExceptionServices.FirstChanceExceptionEventArgs e) =>
        CrashBreadcrumb.RememberFirstChance(e.Exception);

    internal static void OnUnobservedTaskException(object? sender, UnobservedTaskExceptionEventArgs e)
    {
        CrashBreadcrumb.Record("host-unobserved-task", e.Exception.GetBaseException());
        e.SetObserved();
    }

    [STAThread]
    public static void Main(string[] args)
    {
        SetErrorMode(ErrorModeNoDialogs);
        InstallCrashHandlers();
        if (!args.Contains("--uninstall-cleanup", StringComparer.OrdinalIgnoreCase) && !WindowsRequirement.Supports(Environment.OSVersion.Version.Build))
        {
            WindowsRequirement.Refuse();
            return;
        }
        try
        {
            NativeProcessSecurity.HardenDllSearch();
            if (RecoveryMode.SafeModeRequested(args)) Environment.SetEnvironmentVariable(RecoveryMode.SafeModeVariable, "1");
            ThreadPool.GetMinThreads(out var workers, out var io);
            ThreadPool.SetMinThreads(Math.Max(workers, Math.Min(Environment.ProcessorCount, 8)), Math.Max(io, 4));

            if (Services.DiscordHost.DiscordCustodianMode.Wants(args))
            {
                Environment.ExitCode = Services.DiscordHost.DiscordCustodianMode.Run(args);
                return;
            }
            if (args.Contains("--uninstall-cleanup", StringComparer.OrdinalIgnoreCase))
            {
                ExoUninstall.Run();
                return;
            }
            if (args.Contains("--fetch-components", StringComparer.OrdinalIgnoreCase))
            {
                Environment.ExitCode = ExoComponents.RunFromSetup(args);
                return;
            }

            if (RecoveryMode.IsRequested(args))
            {
                Environment.ExitCode = RecoveryMode.Run(args);
                return;
            }

            var fromSetup = Environment.GetEnvironmentVariable(UpdateHandOff.FromSetupVariable);
            Environment.SetEnvironmentVariable(UpdateHandOff.FromSetupVariable, null);
            Environment.SetEnvironmentVariable("EXO_SILENT_INSTALL", null);
            UpdatePicture.Capture();
            try { Environment.CurrentDirectory = PathHelper.AppDataDir; } catch { }

            if (RuneHostSession.TryParse(args, onWarning: AppLog.Warn) is { SpawnUi: false } headlessRune)
            {
                Environment.ExitCode = RuneHostSession.Run(headlessRune);
                return;
            }

            AppDomain.CurrentDomain.SetData("REGEX_DEFAULT_MATCH_TIMEOUT", TimeSpan.FromSeconds(5));
            PackagedSmoke.Configure(args);
            try { SetCurrentProcessExplicitAppUserModelID(AppUserModelId); } catch { }

            using var instance = Win32SingleInstance.Acquire(PackagedSmoke.InstanceKey);
            if (HostIdleDiagnostics.IsDiagCommand(args))
            {
                if (!instance.IsPrimary)
                {
                    Environment.ExitCode = instance.TryForwardActivation(args) ? 0 : 1;
                    return;
                }
                Environment.ExitCode = 1;
                return;
            }
            var adopted = instance.IsPrimary && fromSetup != "1" ? UpdateStartupHealth.ReadPrimaryPromotion() : null;
            var root = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, ".."));
            var engine = UpdateHandOff.EngineName(root);
            var route = UpdateHandOff.RouteOf(!instance.IsPrimary, () => !HostMode.IsDisposable && UpdateHandOff.HoldsBack(
                Directory.Exists(AppUpdateService.DefaultUpdatesDirectory) ? UpdateHandOff.RunningSetupImages() : [],
                UpdateHandOff.EngineRunning(engine), AppUpdateService.DefaultUpdatesDirectory,
                adopted ?? Environment.GetEnvironmentVariable(UpdateStartupHealth.NonceVariable), fromSetup));

            if (route == UpdateHandOff.Route.ToRunningExo)
            {
                if (instance.TryForwardActivation(args) && UpdateStartupHealth.Requested)
                    Environment.ExitCode = Win32SingleInstance.ForwardedHealthLaunch;
                return;
            }
            if (route == UpdateHandOff.Route.WaitForUpdate ||
                (adopted is not null && (!UpdateHandOff.WaitForEngine(engine) || UpdateStartupHealth.ReadPrimaryPromotion() != adopted)) ||
                File.Exists(Path.Combine(root, "update-ledger.journal")))
            {
                UpdateHandOff.Save(UpdateHandOff.FilePath, args, DateTimeOffset.UtcNow);
                AppLog.Info("Startup: Exo is updating; this launch waits for the new version.");
                return;
            }

            args = UpdateHandOff.Take(UpdateHandOff.FilePath, args, DateTimeOffset.UtcNow);
            LaunchArgs = args;
            if (ExoLinks.Find(args) is { } place) WebHostBridge.QueueOpen(place);

            var runeOptions = RuneHostSession.TryParse(args, onWarning: AppLog.Warn)
                ?? new RuneHostSession.Options($"exo-launcher-rpc-{Environment.ProcessId}", SpawnUi: true, UiExecutableOverride: Environment.GetEnvironmentVariable("EXO_RUNE_UI_PATH"));

            instance.SetActivationHandler(forwarded => UiGuard.Run(() => RuneHostSession.Activate(forwarded)));

            Environment.ExitCode = RuneHostSession.Run(runeOptions);
        }
        catch (Exception ex)
        {
            CrashBreadcrumb.Record("host-main-fatal", ex);
            try { AppLog.Crash("Fatal headless host startup exception", ex); } catch { }
            throw;
        }
    }
}
