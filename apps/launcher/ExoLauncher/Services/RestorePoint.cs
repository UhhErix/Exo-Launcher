using System.Text;
using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

internal static class RestorePoint
{
    internal enum Outcome { Made, Recent, Off, Declined, Failed }

    private static readonly string PowerShell = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "WindowsPowerShell", "v1.0", "powershell.exe");

    private const string Script =
        "$s=Get-Date;$o='off';try{Checkpoint-Computer -Description '{1}' -RestorePointType {2} -ErrorAction Stop -WarningAction SilentlyContinue;" +
        "$r=Get-ComputerRestorePoint|Sort-Object SequenceNumber|Select-Object -Last 1;" +
        "if($r){$t=$r.ConvertToDateTime($r.CreationTime);if($t -ge $s.AddMinutes(-1)){$o='made'}elseif($t -ge $s.AddHours(-24)){$o='recent'}else{$o='failed'}}else{$o='failed'}}catch{$o='off'};" +
        "[IO.File]::WriteAllText({0},$o)";

    internal static string Step(string answer) => Step(answer, "Exo Launcher: before removing apps", "APPLICATION_UNINSTALL");

    internal static string Step(string answer, string description, string type) =>
        $"{PowerShell} -NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand " +
        Convert.ToBase64String(Encoding.Unicode.GetBytes(Script
            .Replace("{0}", "'" + answer.Replace("'", "''") + "'", StringComparison.Ordinal)
            .Replace("{1}", description.Replace("'", "''"), StringComparison.Ordinal)
            .Replace("{2}", type is "MODIFY_SETTINGS" or "APPLICATION_UNINSTALL" ? type : "MODIFY_SETTINGS", StringComparison.Ordinal)));

    internal static Outcome Read(string? word) => word?.Trim() switch
    {
        "made" => Outcome.Made,
        "recent" => Outcome.Recent,
        "off" => Outcome.Off,
        _ => Outcome.Failed,
    };

    internal const string RestoreStep = "Making a restore point.";

    internal static string? AskTwice(bool windowsAsks) =>
        windowsAsks ? " Windows will ask for permission twice: once to make the restore point, once to install the driver." : null;

    internal static string? NoPointMessage(Outcome outcome, bool keptPrevious) => Problem(outcome) is not { } why ? null
        : why + (keptPrevious
            ? " No restore point was made; the previous driver installer is kept so you can go back."
            : " No restore point was made, and no earlier driver installer is kept; Windows' Device Manager can roll the driver back.");

    internal static string? Problem(Outcome outcome) => outcome switch
    {
        Outcome.Made or Outcome.Recent => null,
        Outcome.Off => "System Restore is off on this PC, so no restore point was made.",
        Outcome.Declined => "Windows' permission was declined, so no restore point was made.",
        _ => "Windows didn't make a restore point.",
    };

    private static DateTime? _made;

    internal static bool Standing(DateTime now, DateTime? made) => made is { } at && now >= at && now - at < TimeSpan.FromHours(24);

    internal static bool StandingNow => Standing(DateTime.UtcNow, _made);

    internal static void Noted(Outcome outcome, DateTime now) { if (outcome == Outcome.Made) _made = now; }

    internal static Task<Outcome> BeforeInstallAsync() =>
        MakeAsync(commands => Task.FromResult(ElevatedCommands.Run(commands, "Driver") is null));

    internal static async Task<Outcome> MakeAsync(Func<IReadOnlyList<string>, Task<bool>> admin)
    {
        if (HostMode.IsDisposable) return Outcome.Failed;
        if (StandingNow) return Outcome.Recent;
        var answer = Path.Combine(Path.GetTempPath(), $"exo-{Guid.NewGuid():N}.restore");
        try
        {
            if (!await admin([Step(answer)]).ConfigureAwait(false)) return Outcome.Declined;
            var outcome = Read(File.Exists(answer) ? await File.ReadAllTextAsync(answer).ConfigureAwait(false) : null);
            Noted(outcome, DateTime.UtcNow);
            AppLog.Info($"Driver: restore point before a change: {outcome}.");
            return outcome;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            AppLog.Debug("Driver: restore point answer unreadable: " + ex.GetType().Name);
            return Outcome.Failed;
        }
        finally
        {
            if (File.Exists(answer)) DeletionGate.DeleteFile(answer);
        }
    }
}
