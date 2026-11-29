using ExoLauncher.Services;
using Microsoft.UI.Xaml;

namespace ExoLauncher;

public partial class App : Application
{
    public static AppServices Services { get; } = new();

    public App()
    {
        InitializeComponent();
        Services.Initialize();
        Helpers.KeepAwake.SettingOn = () => true;
        AppDomain.CurrentDomain.ProcessExit += (_, _) => Helpers.KeepAwake.Shared.ReleaseAll();
        UnhandledException += (_, e) =>
        {
            Helpers.CrashBreadcrumb.Record("winui-unhandled", e.Exception);
            try { Helpers.AppLog.Crash("Unhandled UI exception", e.Exception); }
            catch { }
        };
        TaskScheduler.UnobservedTaskException += (_, e) =>
        {
            Helpers.CrashBreadcrumb.Record("unobserved-task", e.Exception.GetBaseException());
            try { Helpers.AppLog.Warn("Unobserved task exception: " + e.Exception.GetBaseException()); }
            catch { }
            e.SetObserved();
        };
        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
        {
            Helpers.CrashBreadcrumb.Record("domain-unhandled", e.ExceptionObject as Exception);
            try { Helpers.AppLog.Crash("Unhandled domain exception", e.ExceptionObject as Exception); }
            catch { }
        };
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
#if DEBUG
        if (Helpers.ChromePreview.Wanted)
        {
            Helpers.ChromePreview.Show();
            return;
        }
#endif
        Exit();
    }
}
