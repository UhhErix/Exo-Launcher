using System.Globalization;
using System.Text.RegularExpressions;

namespace ExoLauncher.Services;

internal static partial class UpdatePicture
{
    internal const string ReadyVariable = "EXO_HANDOVER_READY";

    internal static readonly TimeSpan HeldMost = TimeSpan.FromSeconds(2);

    private static string? _ready;

    [GeneratedRegex(@"^Local\\ExoLauncher\.HandoverReady\.[0-9]{1,10}$")]
    private static partial Regex ReadyName();

    internal static string HeldEventName(nint window) =>
        "Local\\ExoLauncher.Handover." + ((long)window).ToString(CultureInfo.InvariantCulture);

    internal static void Capture(Func<string, string?>? read = null)
    {
        var value = (read ?? Environment.GetEnvironmentVariable)(ReadyVariable);
        Environment.SetEnvironmentVariable(ReadyVariable, null);
        Volatile.Write(ref _ready, value is not null && ReadyName().IsMatch(value) ? value : null);
    }

    internal static string? TakeReady() => Interlocked.Exchange(ref _ready, null);

    internal static nint Window(nint window, Func<nint, bool> visible, Func<nint, bool> minimized) =>
        window != 0 && visible(window) && !minimized(window) ? window : 0;

    internal static nint Window() => Window(HostWindow.OwnerHwnd, Win32Native.IsWindowVisible, Win32Native.IsIconic);

    internal static EventWaitHandle? HeldEvent(nint window)
    {
        if (window == 0) return null;
        try { return new EventWaitHandle(false, EventResetMode.ManualReset, HeldEventName(window)); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or WaitHandleCannotBeOpenedException or ArgumentException)
        {
            AppLog.Warn("Update: the picture of the window could not be arranged (" + ex.GetType().Name + "); it restarts as before.");
            return null;
        }
    }

    internal static void ResetForTests() => Volatile.Write(ref _ready, null);
}