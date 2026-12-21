using ExoLauncher.Services;

namespace ExoLauncher.Helpers;

internal static class UpdateStartupCheck
{
    private static Task<AppUpdateService.CheckResult>? _early;

    internal static Task<AppUpdateService.CheckResult>? Early => _early;

    internal static void Begin()
    {
        try
        {
            _early ??= AppUpdateService.CreateForRecovery().OpenCheck(AppServices.RunningVersion);
        }
        catch (Exception ex)
        {
            AppLog.Warn("Startup: the early release check could not start (" + ex.GetType().Name + ").");
        }
    }

    internal static void ResetForTests() => _early = null;
}
