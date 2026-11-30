namespace ExoLauncher.Services;

internal static class TuningPolicy
{
    internal const string VGateSentence = "Exo leaves security and kernel-driver settings alone while an anti-cheat that needs them is installed.";

    internal static bool IsVGate(string? id) =>
        TuningCatalog.TryGet(id, out var mutation) && mutation.AntiCheat == TuningAntiCheat.VGate;

    internal static bool IsRefused(string? id) =>
        TuningCatalog.TryGet(id, out var mutation) && mutation.Decision == TuningDecision.Refuse;

    internal static bool NeedsVGate(AntiCheatCheck.Answer answer)
    {
        if (answer.Kind == AntiCheatCheck.Kind.Unknown) return true;
        foreach (var name in answer.Names)
        {
            if (string.Equals(name, DlssSwapService.RiotVanguard, StringComparison.OrdinalIgnoreCase)
                || name.Contains("FACEIT", StringComparison.OrdinalIgnoreCase)
                || string.Equals(name, AntiCheatCheck.SteamListed, StringComparison.OrdinalIgnoreCase)
                || (!string.Equals(name, AntiCheatCheck.PossiblyVacName, StringComparison.OrdinalIgnoreCase)
                    && AntiCheatClass.IsUnknownAntiCheatLabel(name)))
                return true;
        }
        return false;
    }

    internal static string? Refusal(string? id, AntiCheatCheck.Answer answer) =>
        IsVGate(id) && NeedsVGate(answer) ? VGateSentence : null;

    internal static string? Refusal(string? id, string? installedRefusal) =>
        IsVGate(id) && !string.IsNullOrWhiteSpace(installedRefusal) ? installedRefusal : null;

    internal static bool Eligible(string? id, AntiCheatCheck.Answer answer, bool gameOrCallRunning) =>
        TuningCatalog.TryGet(id, out var mutation)
        && mutation.Decision != TuningDecision.Refuse
        && !gameOrCallRunning
        && Refusal(id, answer) is null;
}
