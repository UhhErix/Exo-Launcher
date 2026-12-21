using System.Security.Cryptography;
using System.Text.Json;
using static ExoLauncher.Services.DiscordHost.DiscordIpc;

namespace ExoLauncher.Services.DiscordHost;

internal sealed record DiscordNotification(string Id, string Title, string Body, string Icon, string ChannelId, long At);

internal sealed class DiscordNotifications
{
    private readonly Queue<(string Key, long At)> _recent = new();

    internal static bool IsChannelId(string? id) => id is { Length: >= 15 and <= 20 } && id.All(char.IsAsciiDigit);

    internal DiscordNotification? Receive(JsonElement data, long now)
    {
        if (data.ValueKind != JsonValueKind.Object) return null;
        var id = Text(Field(data, "message"), "id") ?? Text(data, "message_id") ?? "";
        var title = Text(data, "title") ?? "";
        var body = Text(data, "body") ?? "";
        var channelId = Text(data, "channel_id") ?? "";
        var icon = Text(data, "icon_url") ?? "";
        var key = Convert.ToHexString(SHA256.HashData(JsonSerializer.SerializeToUtf8Bytes(new { id, title, body, channelId, icon })));
        while (_recent.TryPeek(out var oldest) && now - oldest.At >= 2000) _recent.Dequeue();
        if (_recent.Any(entry => entry.Key == key)) return null;
        _recent.Enqueue((key, now));

        if (!icon.StartsWith(DiscordCall.Cdn, StringComparison.Ordinal) || !Uri.IsWellFormedUriString(icon, UriKind.Absolute))
            icon = "";
        return new(id.Length > 0 ? id : Guid.NewGuid().ToString("N"), title, body, icon, channelId, now);
    }
}