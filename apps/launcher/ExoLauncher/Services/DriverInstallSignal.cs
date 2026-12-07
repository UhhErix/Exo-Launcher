using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

internal static class DriverInstallSignal
{
    internal sealed record Step(string Phase, string? Version, string? Message, IReadOnlyList<string>? Restored = null, IReadOnlyList<string>? NotRestored = null);

    private static int _installing;

    internal static event Action<Step>? Changed;

    internal static bool Installing => Volatile.Read(ref _installing) == 1;

    internal static void Report(Step step)
    {
        if (step.Phase is "installing" or "reloading" or "restoring") Volatile.Write(ref _installing, 1);
        else if (step.Phase is "done" or "failed") Volatile.Write(ref _installing, 0);
        AppLog.Info($"Driver install: {step.Phase}{(step.Message is { } message ? ": " + message : "")}.");
        try { Changed?.Invoke(step); }
        catch (Exception ex) { AppLog.Debug("Driver install step not posted: " + ex.Message); }
    }
}
