namespace ExoLauncher.Services.DiscordHost;

internal sealed record DiscordAppPick(string ExePath, string Source, nint Window = 0, int Pid = 0, string ClassName = "")
{
    internal bool IsRunning => Window != 0;
}

internal static class DiscordGuestDiscovery
{
    internal const string PhoenixWindowClass = "Zed::Window";

    private static readonly string[] Products =
    [
        "Discord",
        "DiscordPTB",
        "DiscordCanary",
        "DiscordDevelopment",
    ];

    internal static DiscordAppPick? Decide(
        IEnumerable<GuestWindowInfo> windows,
        string? localAppData,
        string? chosenPath,
        Func<string, bool>? fileExists = null)
    {
        fileExists ??= File.Exists;

        foreach (var window in windows)
        {
            if (!window.ClassName.Equals(PhoenixWindowClass, StringComparison.Ordinal))
                continue;
            if (!IsDiscordImage(window.ExePath))
                continue;
            return new DiscordAppPick(window.ExePath, "running", window.Hwnd, window.Pid, window.ClassName);
        }

        if (!string.IsNullOrWhiteSpace(localAppData))
        {
            foreach (var product in Products)
            {
                var exe = InstalledExe(Path.Combine(localAppData, product), fileExists);
                if (exe is not null)
                    return new DiscordAppPick(exe, "install");
            }
        }

        if (!string.IsNullOrWhiteSpace(chosenPath) && fileExists(chosenPath))
            return new DiscordAppPick(chosenPath, "chosen");

        return null;
    }

    internal static string? InstalledExe(string productDir, Func<string, bool>? fileExists = null)
    {
        fileExists ??= File.Exists;
        if (!Directory.Exists(productDir))
            return null;

        var phoenix = NewestVersionDir(productDir, "phoenix-");
        if (phoenix is not null)
        {
            foreach (var name in new[] { "Discord.exe", "discord.exe" })
            {
                var candidate = Path.Combine(phoenix, name);
                if (fileExists(candidate))
                    return candidate;
            }
        }

        var app = NewestVersionDir(productDir, "app-");
        if (app is not null)
        {
            foreach (var name in new[] { "Discord.exe", "discord.exe" })
            {
                var candidate = Path.Combine(app, name);
                if (fileExists(candidate))
                    return candidate;
            }
        }

        var direct = Path.Combine(productDir, "Discord.exe");
        return fileExists(direct) ? direct : null;
    }

    internal static string? NewestVersionDir(string productDir, string prefix)
    {
        if (!Directory.Exists(productDir))
            return null;
        string? best = null;
        Version? bestVersion = null;
        try
        {
            foreach (var dir in Directory.EnumerateDirectories(productDir))
            {
                var name = Path.GetFileName(dir);
                if (!name.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
                    continue;
                var rank = VersionRank(name[prefix.Length..]);
                if (rank is not null && (bestVersion is null || rank > bestVersion))
                {
                    bestVersion = rank;
                    best = dir;
                }
            }
        }
        catch (IOException)
        {
            return null;
        }
        catch (UnauthorizedAccessException)
        {
            return null;
        }
        return best;
    }

    internal static Version? VersionRank(string version)
    {
        var end = 0;
        while (end < version.Length && (char.IsAsciiDigit(version[end]) || version[end] == '.'))
            end++;
        var parts = version[..end].TrimEnd('.');
        if (!parts.Contains('.'))
            parts += ".0";
        return Version.TryParse(parts, out var parsed) ? parsed : null;
    }

    internal static nint WindowOfProcess(int pid)
    {
        foreach (var window in GuestWindow.VisibleTopLevel())
        {
            if (window.Pid == pid && window.ClassName.Equals(PhoenixWindowClass, StringComparison.Ordinal))
                return window.Hwnd;
        }
        return 0;
    }

    internal static nint BestWindowForProcess(int pid)
    {
        nint own = 0;
        long ownArea = -1;
        nint legacy = 0;
        long legacyArea = -1;
        foreach (var window in GuestWindow.VisibleTopLevel())
        {
            if (window.Pid != pid)
                continue;
            var area = Area(window.Hwnd);
            if (window.ClassName.Equals(PhoenixWindowClass, StringComparison.Ordinal) && area > ownArea)
            {
                own = window.Hwnd;
                ownArea = area;
            }
            if (window.ClassName == "Chrome_WidgetWin_1" && area > legacyArea)
            {
                legacy = window.Hwnd;
                legacyArea = area;
            }
        }
        return own != 0 ? own : legacy;
    }

    internal static GuestWindowInfo? MainWindow(IEnumerable<GuestWindowInfo> windows)
    {
        GuestWindowInfo? best = null;
        long bestArea = -1;
        foreach (var window in windows)
        {
            if (!window.ClassName.Equals(PhoenixWindowClass, StringComparison.Ordinal) || !IsDiscordImage(window.ExePath) ||
                GuestWindow.WindowTitle(window.Hwnd).Length == 0)
                continue;
            var area = Area(window.Hwnd);
            if (area > bestArea)
            {
                best = window;
                bestArea = area;
            }
        }
        return best;
    }

    internal static bool IsDiscordImage(string exePath)
    {
        var name = Path.GetFileName(exePath);
        return name.StartsWith("Discord", StringComparison.OrdinalIgnoreCase) &&
               name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase);
    }

    private static long Area(nint hwnd) =>
        GuestWindow.GetWindowRect(hwnd, out var rect)
            ? Math.Max(0, rect.Right - rect.Left) * (long)Math.Max(0, rect.Bottom - rect.Top)
            : 0;
}