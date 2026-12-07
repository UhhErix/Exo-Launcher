namespace ExoLauncher.Services;

internal sealed record ChipsetStep(string Phase, string? Version, string? Message);

internal static class ChipsetInstallSignal
{
    internal static event Action<ChipsetStep>? Changed;

    internal static void Report(ChipsetStep step) => Changed?.Invoke(step);
}
