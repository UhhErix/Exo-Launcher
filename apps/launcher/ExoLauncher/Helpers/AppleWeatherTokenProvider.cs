using System.Buffers.Text;
using System.Net.Http.Headers;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace ExoLauncher.Helpers;

internal sealed class AppleWeatherTokenProvider(HttpClient http, Func<DateTimeOffset> clock, Func<string, string?> environment)
{
    internal sealed record Token(string Value, DateTimeOffset ExpiresAt);

    private sealed class TokenCache
    {
        internal readonly SemaphoreSlim Gate = new(1, 1);
        internal Token? Current;
        internal DateTimeOffset RefreshAt;
    }

    private readonly TokenCache _weather = new();
    private readonly TokenCache _maps = new();

    internal Task<string?> WeatherAsync(CancellationToken ct) => GetAsync(_weather, false, ct);
    internal Task<string?> MapsAsync(CancellationToken ct) => GetAsync(_maps, true, ct);

    private async Task<string?> GetAsync(TokenCache cache, bool maps, CancellationToken ct)
    {
        await cache.Gate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            var now = clock();
            if (now >= cache.RefreshAt)
            {
                try
                {
                    var token = await FetchAsync(maps, now, ct).ConfigureAwait(false);
                    var lifetime = token.ExpiresAt - clock();
                    if (lifetime <= TimeSpan.Zero || lifetime > TimeSpan.FromHours(maps ? 24 : 1) ||
                        string.IsNullOrWhiteSpace(token.Value) || token.Value.Length > 4096 || token.Value.Any(char.IsControl))
                        throw new InvalidDataException();
                    cache.Current = token;
                    cache.RefreshAt = token.ExpiresAt - TimeSpan.FromSeconds(Math.Min(120, lifetime.TotalSeconds / 3));
                }
                catch (Exception) when (!ct.IsCancellationRequested)
                {
                    cache.RefreshAt = now.AddMinutes(1);
                }
            }
            return cache.Current is { } hit && hit.ExpiresAt > now ? hit.Value : null;
        }
        finally { cache.Gate.Release(); }
    }

    private async Task<Token> FetchAsync(bool maps, DateTimeOffset now, CancellationToken ct)
    {
        string? Read(string key) => environment(key)?.Trim() is { Length: > 0 } value ? value : null;

        var mapsFile = maps ? Read("EXO_APPLE_MAPS_KEY_FILE") : null;
        if (!AppleMusicTokenProvider.LocalKeyArmed(mapsFile) || Read("EXO_APPLE_MAPS_KEY_ID") is null) mapsFile = null;
        var file = mapsFile ?? Read("EXO_APPLE_WEATHER_KEY_FILE");
        if (AppleMusicTokenProvider.LocalKeyArmed(file))
        {
            var team = Read("EXO_APPLE_WEATHER_TEAM_ID") ?? AppleMusicTokenProvider.DefaultTeamId;
            var key = Read(mapsFile is null ? "EXO_APPLE_WEATHER_KEY_ID" : "EXO_APPLE_MAPS_KEY_ID")
                ?? throw new InvalidDataException();
            var service = maps ? null : Read("EXO_APPLE_WEATHER_SERVICE_ID") ?? throw new InvalidDataException();
            var pem = await File.ReadAllTextAsync(file!, ct).ConfigureAwait(false);
            var signed = MintLocalToken(pem, team, key, service, now);
            if (!maps) return new(signed.Token, signed.ExpiresAt);
            return await ExchangeMapsAsync(signed.Token, now, ct).ConfigureAwait(false);
        }

        using var request = new HttpRequestMessage(HttpMethod.Get, maps
            ? "https://covers.getexo.app/v1/apple-maps/token"
            : "https://covers.getexo.app/v1/apple-weather/token");
        request.Headers.Add(maps ? "x-exo-apple-maps-token" : "x-exo-apple-weather-token", "1");
        using var reply = await SendAsync(http, request, 8192, ct).ConfigureAwait(false);
        var root = reply.RootElement;
        if (!root.GetProperty("ok").GetBoolean()) throw new InvalidDataException();
        var value = root.GetProperty("token").GetString() ?? throw new InvalidDataException();
        if (!maps && (value.Split('.') is not [{ Length: > 0 }, { Length: > 0 }, { Length: > 0 }] ||
            value.Any(c => !(char.IsAsciiLetterOrDigit(c) || c is '-' or '_' or '.'))))
            throw new InvalidDataException();
        return new(value, root.GetProperty("expiresAt").GetDateTimeOffset());
    }

    internal async Task<Token> ExchangeMapsAsync(string jwt, DateTimeOffset now, CancellationToken ct)
    {
        using var request = new HttpRequestMessage(HttpMethod.Get, "https://maps-api.apple.com/v1/token");
        request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", jwt);
        using var reply = await SendAsync(http, request, 8192, ct).ConfigureAwait(false);
        var root = reply.RootElement;
        return new(root.GetProperty("accessToken").GetString() ?? throw new InvalidDataException(),
            now.AddSeconds(root.GetProperty("expiresInSeconds").GetInt32()));
    }

    internal static async Task<JsonDocument> SendAsync(HttpClient client, HttpRequestMessage request, int limit, CancellationToken ct)
    {
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(client.Timeout);
        using var response = await client.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, timeout.Token).ConfigureAwait(false);
        response.EnsureSuccessStatusCode();
        var body = await ExoHttp.ReadBodyLimitedAsync(response.Content, limit, timeout.Token).ConfigureAwait(false);
        return JsonDocument.Parse(body ?? throw new InvalidDataException());
    }

    internal static (string Token, DateTimeOffset ExpiresAt) MintLocalToken(
        string pem, string teamId, string keyId, string? serviceId, DateTimeOffset now)
    {
        var iat = now.ToUnixTimeSeconds();
        var exp = iat + 3600;
        static string Encode(object value) => Base64Url.EncodeToString(JsonSerializer.SerializeToUtf8Bytes(value));
        var header = serviceId is null
            ? Encode(new { alg = "ES256", kid = keyId, typ = "JWT" })
            : Encode(new { alg = "ES256", kid = keyId, id = $"{teamId}.{serviceId}" });
        var payload = serviceId is null
            ? Encode(new { iss = teamId, iat, exp })
            : Encode(new { iss = teamId, iat, exp, sub = serviceId });
        var input = header + "." + payload;
        using var key = ECDsa.Create();
        key.ImportFromPem(pem);
        var signature = key.SignData(Encoding.ASCII.GetBytes(input), HashAlgorithmName.SHA256);
        return (input + "." + Base64Url.EncodeToString(signature), DateTimeOffset.FromUnixTimeSeconds(exp));
    }
}
