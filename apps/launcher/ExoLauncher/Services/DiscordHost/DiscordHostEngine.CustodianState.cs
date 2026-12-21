namespace ExoLauncher.Services.DiscordHost;

internal readonly record struct GuestProcessIdentity(int Pid, long Created);

internal sealed partial class DiscordHostEngine
{
    internal sealed record CustodianState(GuestWindowState Saved, long Hwnd, GuestProcessIdentity Guest, GuestProcessIdentity[] Processes);
}
