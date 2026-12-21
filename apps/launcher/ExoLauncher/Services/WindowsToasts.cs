using System.Security;
using Microsoft.Win32;

namespace ExoLauncher.Services;

internal static class WindowsToasts
{
    private const string AppIdKey = @"Software\Classes\AppUserModelId\";

    internal static void Unregister(string appId)
    {
        try { Registry.CurrentUser.DeleteSubKeyTree(AppIdKey + appId, throwOnMissingSubKey: false); }
        catch (Exception ex) when (ex is UnauthorizedAccessException or SecurityException or IOException)
        {
            AppLog.Warn("Windows notifications: app name not removed: " + ex.GetType().Name);
        }
    }
}
