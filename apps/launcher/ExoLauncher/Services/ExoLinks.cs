using ExoLauncher.Helpers;
using Microsoft.Win32;

namespace ExoLauncher.Services;

/// <summary>
/// exolauncher:// links, so Windows and other programs can open Exo at a place. The one place is
/// exolauncher://library (the Library room); a link Exo doesn't know opens there too. Registered for this user only,
/// pointing at this copy of Exo (written again when Exo moved).
/// </summary>
internal static class ExoLinks
{
    internal const string Scheme = "exolauncher";

    /// <summary>A place a link opens: the room, and the part of it (the page names a part; no link does today).</summary>
    internal sealed record Place(string Room, string? Part);

    /// <summary>The room every exolauncher:// link opens: the Library.</summary>
    private static readonly Place Library = new("library", null);

    /// <summary>The place a command line names (its exolauncher:// argument), or null.</summary>
    internal static Place? Find(IEnumerable<string> args)
    {
        foreach (var arg in args)
        {
            if (arg.StartsWith(Scheme + "://", StringComparison.OrdinalIgnoreCase)) return Library;
        }
        return null;
    }

    /// <summary>Registers the scheme for this user, pointing at this Exo; nothing when it already does.</summary>
    internal static void Register()
    {
        if (HostMode.IsDisposable) return;
        try
        {
            var exe = Environment.ProcessPath;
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
