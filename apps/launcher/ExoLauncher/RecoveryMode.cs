using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher;

internal static class RecoveryMode
{
    internal const string Flag = "--recover";
    internal const string SafeModeFlag = "--safe-mode";
    internal const string PreviousPrefix = "app.previous-";
    internal const string SafeModeVariable = "EXO_SAFE_MODE";

    internal static bool IsRequested(string[] args) =>
        args.Any(a => string.Equals(a, Flag, StringComparison.OrdinalIgnoreCase));

    internal static bool SafeModeRequested(IEnumerable<string> args) =>
        args.Any(a => string.Equals(a, SafeModeFlag, StringComparison.OrdinalIgnoreCase));

    internal static bool SafeMode => Environment.GetEnvironmentVariable(SafeModeVariable) == "1";

    internal static int Run(string[] args)
    {
        AttachParentConsole();
        var command = args.SkipWhile(a => !string.Equals(a, Flag, StringComparison.OrdinalIgnoreCase))
            .Skip(1)
            .FirstOrDefault()?.ToLowerInvariant();
        var root = Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(AppContext.BaseDirectory));
        if (root is null)
        {
            Console.Error.WriteLine("Recovery: the install folder could not be found.");
            return 1;
        }
        try
        {
            return command switch
            {
                "rollback" => RollbackAt(root),
                "repair" => Repair(),
                _ => Check(),
            };
        }
        catch (Exception ex)
        {
            AppLog.Warn("Recovery: " + ex.GetType().Name);
            Console.Error.WriteLine("Recovery: " + Plain(ex));
            return 1;
        }
    }

    private static int Check()
    {
        var version = AppServices.RunningVersion;
        Console.WriteLine($"Installed: {version}");
        var result = Minimal().CheckAsync(version, CancellationToken.None).GetAwaiter().GetResult();
        if (result.AlreadyLatest)
        {
            Console.WriteLine($"Up to date: {result.RemoteVersion}");
            return 0;
        }
        if (result.UpdateAvailable)
        {
            Console.WriteLine($"Update available: {result.RemoteVersion} ({result.DownloadSize ?? 0} bytes)");
            return 0;
        }
        Console.WriteLine("Could not reach the update address: " + result.Message);
        return 2;
    }

    private static int Repair()
    {
        var version = AppServices.RunningVersion;
        Console.WriteLine($"Installed: {version}");
        var result = Minimal().InstallAsync(version, new Progress<(string status, double? percent)>(p =>
        {
            if (p.percent is { } percent) Console.WriteLine($"{p.status} {percent:0}%");
            else Console.WriteLine(p.status);
        }), CancellationToken.None).GetAwaiter().GetResult();
        if (result.ShouldExit || result.Installed || result.Staged)
        {
            Console.WriteLine("The installer was verified and started. Exo will reopen when it finishes.");
            return 0;
        }
        Console.WriteLine(result.AlreadyLatest
            ? "Exo is the newest version; run the installer again to repair this copy."
            : "No repair could be installed: " + result.Message);
        return 1;
    }

    internal static int RollbackAt(string root)
    {
        var app = Path.Combine(root, "app");
        var previous = NewestPrevious(root);
        if (previous is null)
        {
            Console.WriteLine("There is no earlier build to go back to.");
            return 1;
        }
        var failedVersion = InstalledVersion(root);
        Console.WriteLine($"Rolling back to {previous.Name}");

        var broken = Path.Combine(root, "app.failed-" + Guid.NewGuid().ToString("N"));
        var movedAside = false;
        if (Directory.Exists(app))
        {
            if (!Move(app, broken)) return Fail("The current app folder is in use and could not be moved aside.");
            movedAside = true;
        }
        if (!Move(previous.FullName, app))
        {
            if (movedAside) Move(broken, app);
            return Fail("The earlier build could not be put back; the current one was left where it was.");
        }
        if (!File.Exists(Path.Combine(app, "ExoLauncher.exe")))
        {
            Move(app, previous.FullName);
            if (movedAside) Move(broken, app);
            return Fail("The earlier build is incomplete; nothing was changed.");
        }

        try
        {
            File.WriteAllText(Path.Combine(root, UpdateOutcome.ResultFile), JsonSerializer.Serialize(new
            {
                schema = 1,
                version = failedVersion,
                status = "rolled-back",
                atUtc = DateTimeOffset.UtcNow.ToString("o"),
            }));
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) {  }
        Console.WriteLine($"Rolled back to the earlier build (was {failedVersion}).");
        return 0;
    }

    internal static string InstalledVersion(string root)
    {
        try
        {
            var path = Path.Combine(root, "app", "VERSION");
            if (File.Exists(path) && new FileInfo(path).Length is > 0 and <= 64)
            {
                var text = File.ReadAllText(path).Trim();
                if (text.Length is > 0 and <= 32) return text;
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        return AppServices.RunningVersion;
    }

    private static DirectoryInfo? NewestPrevious(string root)
    {
        try
        {
            return Directory.EnumerateDirectories(root, PreviousPrefix + "*", SearchOption.TopDirectoryOnly)
                .Select(p => new DirectoryInfo(p))
                .Where(d => (d.Attributes & FileAttributes.ReparsePoint) == 0 &&
                    File.Exists(Path.Combine(d.FullName, "ExoLauncher.exe")))
                .OrderByDescending(d => d.LastWriteTimeUtc)
                .FirstOrDefault();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return null; }
    }

    private static bool Move(string from, string to)
    {
        for (var attempt = 0; attempt < 10; attempt++)
        {
            try { Directory.Move(from, to); return true; }
            catch (IOException) { Thread.Sleep(300); }
            catch (UnauthorizedAccessException) { Thread.Sleep(300); }
        }
        return false;
    }

    [System.Runtime.InteropServices.DllImport("kernel32.dll", SetLastError = true)]
    [return: System.Runtime.InteropServices.MarshalAs(System.Runtime.InteropServices.UnmanagedType.Bool)]
    private static extern bool AttachConsole(uint processId);

    private const uint AttachParentProcess = 0xFFFFFFFF;

    private static void AttachParentConsole()
    {
        try { AttachConsole(AttachParentProcess); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidOperationException) { }
    }

    private static int Fail(string why)
    {
        Console.Error.WriteLine("Recovery: " + why);
        return 1;
    }

    private static AppUpdateService Minimal() => AppUpdateService.CreateForRecovery();

    private static string Plain(Exception ex) => ex.Message;
}
