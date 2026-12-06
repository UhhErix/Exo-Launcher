using ExoLauncher.Helpers;

namespace ExoLauncher.Services.DiscordClient;

internal enum NotifyRoute { None, Sound, InApp, Windows }

internal static class DiscordNotifier
{
    internal static event Action<string?, string, string?, string?>? Opened;
    internal static event Action? AppOpened;

    internal static NotifyRoute Route(bool exoInFront, string? viewing, string channelId, bool gameQuiet, bool streamerQuiet, bool desktop) =>
        exoInFront && viewing == channelId ? NotifyRoute.None
        : gameQuiet ? NotifyRoute.None
        : streamerQuiet || !desktop ? NotifyRoute.Sound
        : exoInFront ? NotifyRoute.InApp
        : NotifyRoute.Windows;

    internal static string? Where(string? place, string? server) =>
        place is null ? server : server is null ? place : place + " · " + server;

    internal static void ShowApp(string title, string body)
    {
        _ = AppOpened;
        AppLog.Debug($"Headless notice: {title} — {body}");
    }

    internal static void ShowCall(string title, string body, string channelId)
    {
        _ = Opened;
        AppLog.Debug($"Headless call notice ({channelId}): {title}");
    }

    internal static void Show(DiscordCache.Notification n) =>
        AppLog.Debug($"Headless Discord notice ({n.ChannelId}): {n.Author}");

    internal static void Clear(string channelId, string? messageId) { }
}
