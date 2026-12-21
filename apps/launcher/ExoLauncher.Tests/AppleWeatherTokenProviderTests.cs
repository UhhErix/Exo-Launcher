using System.Buffers.Text;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace ExoLauncher.Tests;

public sealed class AppleWeatherTokenProviderTests
{
    private static readonly DateTimeOffset Start = DateTimeOffset.FromUnixTimeSeconds(1700000000);

    [Theory]
    [InlineData("test.weather")]
    [InlineData(null)]
    public void WeatherAndMapsSignOnlyTheirOwnClaims(string? service)
    {
        using var key = ECDsa.Create(ECCurve.NamedCurves.nistP256);
        var signed = AppleWeatherTokenProvider.MintLocalToken(key.ExportPkcs8PrivateKeyPem(), "TEAM000000", "KEY0000000", service, Start);
        var parts = signed.Token.Split('.');
        Assert.Equal(3, parts.Length);
        using var header = JsonDocument.Parse(Base64Url.DecodeFromChars(parts[0]));
        using var payload = JsonDocument.Parse(Base64Url.DecodeFromChars(parts[1]));
        var head = header.RootElement;
        var body = payload.RootElement;
        Assert.Equal(3, head.EnumerateObject().Count());
        Assert.Equal("ES256", head.GetProperty("alg").GetString());
        Assert.Equal("KEY0000000", head.GetProperty("kid").GetString());
        Assert.Equal("TEAM000000", body.GetProperty("iss").GetString());
        Assert.Equal(Start.ToUnixTimeSeconds(), body.GetProperty("iat").GetInt64());
        Assert.Equal(Start.AddHours(1).ToUnixTimeSeconds(), body.GetProperty("exp").GetInt64());
        Assert.Equal(Start.AddHours(1), signed.ExpiresAt);
        if (service is null)
        {
            Assert.Equal("JWT", head.GetProperty("typ").GetString());
            Assert.Equal(3, body.EnumerateObject().Count());
        }
        else
        {
            Assert.Equal("TEAM000000.test.weather", head.GetProperty("id").GetString());
            Assert.Equal(service, body.GetProperty("sub").GetString());
            Assert.Equal(4, body.EnumerateObject().Count());
        }
        Assert.True(key.VerifyData(Encoding.ASCII.GetBytes(parts[0] + "." + parts[1]),
            Base64Url.DecodeFromChars(parts[2]), HashAlgorithmName.SHA256));
    }

    private sealed class Handler(Func<HttpRequestMessage, HttpResponseMessage> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) =>
            Task.FromResult(respond(request));
    }

    private static HttpResponseMessage Reply(object value) => new(HttpStatusCode.OK)
    {
        Content = new StringContent(JsonSerializer.Serialize(value)),
    };

    [Fact]
    public async Task MapsExchangesTheSignedBearerForAnExpiringAccessToken()
    {
        using var key = ECDsa.Create(ECCurve.NamedCurves.nistP256);
        var jwt = AppleWeatherTokenProvider.MintLocalToken(key.ExportPkcs8PrivateKeyPem(), "TEAM000000", "KEY0000000", null, Start);
        var access = Guid.NewGuid().ToString("N");
        using var http = ExoHttp.Create(TimeSpan.FromSeconds(2), new Handler(request =>
        {
            Assert.Equal(HttpMethod.Get, request.Method);
            Assert.Equal("https://maps-api.apple.com/v1/token", request.RequestUri!.AbsoluteUri);
            Assert.Equal("Bearer", request.Headers.Authorization?.Scheme);
            Assert.True(request.Headers.Authorization?.Parameter == jwt.Token);
            return Reply(new { accessToken = access, expiresInSeconds = 822 });
        }));
        var provider = new AppleWeatherTokenProvider(http, () => Start, _ => null);
        var result = await provider.ExchangeMapsAsync(jwt.Token, Start, TestContext.Current.CancellationToken);
        Assert.True(result.Value == access);
        Assert.Equal(Start.AddSeconds(822), result.ExpiresAt);
    }

    [Fact]
    public async Task HostedTokensAreIndependentAndRenewBeforeExpiry()
    {
        var now = Start;
        var calls = 0;
        using var http = ExoHttp.Create(TimeSpan.FromSeconds(2), new Handler(request =>
        {
            calls++;
            var maps = request.RequestUri!.AbsolutePath == "/v1/apple-maps/token";
            var service = maps ? "maps" : "weather";
            Assert.Equal($"https://covers.getexo.app/v1/apple-{service}/token", request.RequestUri.AbsoluteUri);
            Assert.Equal("1", request.Headers.GetValues($"x-exo-apple-{service}-token").Single());
            var value = Guid.NewGuid().ToString("N");
            return Reply(new { ok = true, token = maps ? value : $"{value}.{value}.{value}", expiresAt = now.AddMinutes(10) });
        }));
        var provider = new AppleWeatherTokenProvider(http, () => now, _ => null);
        var maps = await provider.MapsAsync(TestContext.Current.CancellationToken);
        var weather = await provider.WeatherAsync(TestContext.Current.CancellationToken);
        Assert.NotNull(maps);
        Assert.NotNull(weather);
        Assert.True(maps != weather);
        now = now.AddMinutes(7);
        Assert.True(maps == await provider.MapsAsync(TestContext.Current.CancellationToken));
        Assert.True(weather == await provider.WeatherAsync(TestContext.Current.CancellationToken));
        Assert.Equal(2, calls);
        now = now.AddMinutes(2);
        Assert.True(maps != await provider.MapsAsync(TestContext.Current.CancellationToken));
        Assert.True(weather != await provider.WeatherAsync(TestContext.Current.CancellationToken));
        Assert.Equal(4, calls);
    }

    [Fact]
    public async Task ExpiredReplyIsRejectedAndRepeatedAsksBackOff()
    {
        var calls = 0;
        using var http = ExoHttp.Create(TimeSpan.FromSeconds(2), new Handler(_ =>
        {
            calls++;
            return Reply(new { ok = true, token = Guid.NewGuid().ToString("N"), expiresAt = Start.AddSeconds(-1) });
        }));
        var provider = new AppleWeatherTokenProvider(http, () => Start, _ => null);
        Assert.Null(await provider.MapsAsync(TestContext.Current.CancellationToken));
        Assert.Null(await provider.MapsAsync(TestContext.Current.CancellationToken));
        Assert.Equal(1, calls);
    }
}
