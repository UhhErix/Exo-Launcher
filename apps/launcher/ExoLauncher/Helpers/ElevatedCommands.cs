using System.Diagnostics;

namespace ExoLauncher.Helpers;

internal static class ElevatedCommands
{
    internal static bool WindowsAsks()
    {
        try
        {
            using var identity = System.Security.Principal.WindowsIdentity.GetCurrent();
            if (new System.Security.Principal.WindowsPrincipal(identity).IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator)) return false;
            using var policy = Microsoft.Win32.Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System");
            if (policy?.GetValue("EnableLUA") is 0) return false;
            var admin = identity.Claims.Any(c => c.Type is System.Security.Claims.ClaimTypes.DenyOnlySid or System.Security.Claims.ClaimTypes.GroupSid && c.Value == "S-1-5-32-544");
            return !(admin && policy?.GetValue("ConsentPromptBehaviorAdmin") is 0);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException) { return true; }
    }

    internal static string? Run(IReadOnlyList<string> commands, string log, TimeSpan? wait = null,
        Func<ProcessStartInfo, Process?>? start = null)
    {
        var error = RunCore(commands, log, out var code, wait, start);
        if (error == null && code != 0) AppLog.Warn($"{log}: the change ended with exit code {code}.");
        return error;
    }

    internal static string? Run(IReadOnlyList<string> commands, out int exitCode,
        Func<ProcessStartInfo, Process?>? start = null) => RunCore(commands, null, out exitCode, Timeout.InfiniteTimeSpan, start);

    private static string? RunCore(IReadOnlyList<string> commands, string? log, out int exitCode, TimeSpan? wait,
        Func<ProcessStartInfo, Process?>? start)
    {
        exitCode = 0;
        if (commands.Count == 0) return null;
        try
        {
            using var process = (start ?? Process.Start)(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "cmd.exe"), "/d /s /c \"" + string.Join(" & ", commands) + "\"")
            {
                UseShellExecute = true,
                Verb = "runas",
                WindowStyle = ProcessWindowStyle.Hidden,
                WorkingDirectory = Environment.SystemDirectory,
            });
            if (process is null) { exitCode = 2; return "Windows didn't start the change."; }
            if (!process.WaitForExit(wait ?? TimeSpan.FromSeconds(60))) { exitCode = 1460; return "The change didn't finish."; }
            exitCode = process.ExitCode;
            return null;
        }
        catch (System.ComponentModel.Win32Exception ex) when (ex.NativeErrorCode == 1223)
        {
            exitCode = 1223;
            return "Windows' permission was declined, so nothing changed.";
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            exitCode = ex is System.ComponentModel.Win32Exception native ? native.NativeErrorCode : ex.HResult;
            if (log != null) AppLog.Warn($"{log}: the change didn't start: " + ex.Message);
            return "Windows didn't start the change.";
        }
    }
}
