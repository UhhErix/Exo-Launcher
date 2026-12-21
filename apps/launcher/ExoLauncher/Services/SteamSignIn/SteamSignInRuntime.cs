namespace ExoLauncher.Services.SteamSignIn;

/// <summary>The app's one Steam sign-in: Steam's web API, the DPAPI token vault, this PC's device identity.</summary>
internal static class SteamSignInRuntime
{
    private static readonly Lazy<SteamWebApi> SharedApi = new(() => new SteamWebApi(SteamWebApi.CreateDefaultClient()));

    private static readonly Lazy<SteamSignInService> Shared = new(() => new SteamSignInService(
        SharedApi.Value,
        new StoreSecretVault(),
        () => DateTimeOffset.UtcNow,
        SteamSignInService.MachineIdFor(Environment.MachineName, Environment.UserName),
        "Exo on " + Environment.MachineName,
        () => AccountChanged?.Invoke()));

    internal static event Action? AccountChanged;

    internal static SteamSignInService Service => Shared.Value;

    /// <summary>Steam's web API.</summary>
    internal static SteamWebApi Api => SharedApi.Value;
}
