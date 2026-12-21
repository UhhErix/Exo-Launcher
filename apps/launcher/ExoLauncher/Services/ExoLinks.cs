using Microsoft.Win32;

namespace ExoLauncher.Services;

/// <summary>
/// Opens Exo at a place from a protocol link or a taskbar task. Protocol links open the Library.
/// The Discord task passes a separate command-line flag to the launcher, so the same action
/// works at startup, through the update handoff and when Exo is already running.
/// </summary>
internal static class ExoLinks
{
    internal const string Scheme = "exolauncher";
    internal const string DiscordArgument = "--open-discord";

    /// <summary>A place a link opens: the room, and the part of it (the page names a part; no link does today).</summary>
    internal sealed record Place(string Room, string? Part);

    /// <summary>The room every exolauncher:// link opens: the Library.</summary>
    private static readonly Place Library = new("library", null);

    private static readonly Place Discord = new("discord", null);

    /// <summary>The place named by the first launch argument that opens a room.</summary>
    internal static Place? Find(IEnumerable<string> args)
    {
        foreach (var arg in args)
        {
            if (arg.Equals(DiscordArgument, StringComparison.OrdinalIgnoreCase)) return Discord;
            if (arg.StartsWith(Scheme + "://", StringComparison.OrdinalIgnoreCase)) return Library;
        }
        return null;
    }

    private static string? LauncherEntryPoint()
    {
        try
        {
            var root = Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(AppContext.BaseDirectory));
            if (root is null) return null;
            var launcher = Path.Combine(root, "Exo.exe");
            return File.Exists(launcher) ? launcher : null;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException) { return null; }
    }

    /// <summary>Registers the scheme for this user, pointing at this Exo; nothing when it already does.</summary>
    internal static void Register()
    {
        if (HostMode.IsDisposable) return;
        try
        {
            var exe = LauncherEntryPoint() ?? Environment.ProcessPath;
            if (string.IsNullOrEmpty(exe)) return;
            var command = $"\"{exe}\" \"%1\"";
            using var key = Registry.CurrentUser.CreateSubKey($@"Software\Classes\{Scheme}");
            using var open = key.CreateSubKey(@"shell\open\command");
            if (Equals(open.GetValue(null), command)) return;
            key.SetValue(null, "URL:Exo Launcher");
            key.SetValue("URL Protocol", "");
            open.SetValue(null, command);
            AppLog.Info("Links: exolauncher:// opens this Exo.");
        }
        catch (Exception ex) when (ex is UnauthorizedAccessException or IOException or System.Security.SecurityException)
        {
            AppLog.Warn("Links: exolauncher:// not registered: " + ex.GetType().Name);
        }
    }
}
