using System.Globalization;
using System.Text.Json;

namespace ExoLauncher.Services;

public sealed partial class WebHostBridge
{
    private const int FreeGamesBodyLimit = 2 * 1024 * 1024;
    private static readonly HttpClient FreeGamesHttp = ExoHttp.Create(TimeSpan.FromSeconds(10),
        new SocketsHttpHandler { AllowAutoRedirect = false });
    private readonly Lazy<FreeGamesService> _freeGames;

    private FreeGamesService CreateFreeGamesService() => new(
        _services.Settings, FetchFreeGamesAsync, static () => DateTimeOffset.UtcNow,
        static () => EpicFreeGames.Region(RegionInfo.CurrentRegion, CultureInfo.CurrentUICulture), _bridgeLifetime.Token);

    private static async Task<string?> FetchFreeGamesAsync(Uri address, CancellationToken ct)
    {
        using var response = await FreeGamesHttp.GetAsync(address, HttpCompletionOption.ResponseHeadersRead, ct).ConfigureAwait(false);
        if (!response.IsSuccessStatusCode) return null;
        return await ExoHttp.ReadBodyLimitedAsync(response.Content, FreeGamesBodyLimit, ct).ConfigureAwait(false);
    }

    internal static FreeGamesSetReply FreeGamesSeen(FreeGamesService service, JsonElement p, bool hasParams)
    {
        if (!hasParams || !p.TryGetProperty("ids", out var ids) || ids.ValueKind != JsonValueKind.Array) return new(false);
        var seen = ids.EnumerateArray().Where(id => id.ValueKind == JsonValueKind.String)
            .Select(id => id.GetString()!).Take(32).ToArray();
        return service.Seen(seen);
    }
}