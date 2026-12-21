using System.Net;
using System.Security.Cryptography;
using System.Text;

namespace ExoLauncher.Tests;

[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class AppleMusicTokenState
{
    public const string Name = "Apple Music token state";
}

[Collection(AppleMusicTokenState.Name)]
public sealed class AppleMusicTokenProviderTests
{
    private static string Base64UrlDecode(string segment)
    {
        var padded = segment.Replace('-', '+').Replace('_', '/');
        padded = padded.PadRight(padded.Length + (4 - padded.Length % 4) % 4, '=');
        return Encoding.UTF8.GetString(Convert.FromBase64String(padded));
    }

    [Fact]
    public void LocalMintSignsTheDeveloperTokenShapeAndItVerifies()
    {
        using var ecdsa = ECDsa.Create(ECCurve.NamedCurves.nistP256);
        var pem = ecdsa.ExportPkcs8PrivateKeyPem();
        var now = DateTimeOffset.FromUnixTimeSeconds(1700000000);

        var (token, expiresAt) = AppleMusicTokenProvider.MintLocalToken(pem, "TEAM000000", "KEY0000000", now);

        var parts = token.Split('.');
        Assert.Equal(3, parts.Length);
        Assert.Contains("\"alg\":\"ES256\"", Base64UrlDecode(parts[0]));
        Assert.Contains("\"kid\":\"KEY0000000\"", Base64UrlDecode(parts[0]));
        Assert.Contains("\"iss\":\"TEAM000000\"", Base64UrlDecode(parts[1]));
        Assert.Contains("\"iat\":1700000000", Base64UrlDecode(parts[1]));
        Assert.Contains("\"exp\":1700021600", Base64UrlDecode(parts[1]));
        Assert.Contains("\"origin\":[\"https://music.exo.local\"]", Base64UrlDecode(parts[1]));
        Assert.Equal(now.AddHours(6), expiresAt);

        var signature = Convert.FromBase64String(parts[2].Replace('-', '+').Replace('_', '/').PadRight(parts[2].Length + (4 - parts[2].Length % 4) % 4, '='));
        Assert.True(ecdsa.VerifyData(Encoding.ASCII.GetBytes(parts[0] + "." + parts[1]), signature, HashAlgorithmName.SHA256));
        Assert.False(ecdsa.VerifyData(Encoding.ASCII.GetBytes(parts[0] + ".forged"), signature, HashAlgorithmName.SHA256));
    }

    [Fact]
    public void LocalMintRefusesABadKey()
    {
        Assert.ThrowsAny<Exception>(() =>
            AppleMusicTokenProvider.MintLocalToken("not a key", "TEAM000000", "KEY0000000", DateTimeOffset.UtcNow));
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("   ")]
    [InlineData("C:/no/such/key.pem")]
    [InlineData("\\\\server\\share\\key.p8")]
    [InlineData("relative/key.p8")]
    public void LocalMintStaysDisarmedWithoutItsFile(string? path) =>
        Assert.False(AppleMusicTokenProvider.LocalKeyArmed(path));

    [Fact]
    public void LocalMintArmsOnAnExistingFile()
    {
        var file = Path.Combine(Path.GetTempPath(), "exo-apple-music-test-" + Guid.NewGuid().ToString("N") + ".pem");
        try
        {
            File.WriteAllText(file, "not read here");
            Assert.True(AppleMusicTokenProvider.LocalKeyArmed(file));
        }
        finally { DeletionGate.DeleteFile(file); }
    }

    [Theory]
    [InlineData("web", true)]
    [InlineData("WEB", true)]
    [InlineData(" web ", true)]
    [InlineData("native", false)]
    [InlineData("auto", false)]
    [InlineData(null, false)]
    [InlineData("", false)]
    public void WebFlagReads(string? engine, bool web) => Assert.Equal(web, AppleMusicTokenProvider.WebForced(engine));

    [Fact]
    public void TokenReplyParsesOnlyTheShapedAnswer()
    {
        var soon = DateTimeOffset.UtcNow.AddMinutes(10);
        var parsed = AppleMusicTokenProvider.ParseTokenReply(
            "{\"ok\":true,\"token\":\"a.b.c\",\"expiresAt\":\"" + soon.ToString("o", System.Globalization.CultureInfo.InvariantCulture) + "\"}");
        Assert.NotNull(parsed);
        Assert.Equal("a.b.c", parsed!.Value.Token);
        Assert.Equal(soon, parsed.Value.ExpiresAt);

        Assert.Null(AppleMusicTokenProvider.ParseTokenReply("{\"ok\":false}"));
        Assert.Null(AppleMusicTokenProvider.ParseTokenReply("{\"token\":\"x\"}"));
        Assert.Null(AppleMusicTokenProvider.ParseTokenReply("{\"ok\":true,\"token\":\" \",\"expiresAt\":\"2030-01-01T00:00:00Z\"}"));
        Assert.Null(AppleMusicTokenProvider.ParseTokenReply("{\"ok\":true,\"token\":\"x\",\"expiresAt\":\"soon\"}"));
        Assert.Null(AppleMusicTokenProvider.ParseTokenReply("{\"ok\":true,\"token\":\"notajwt\",\"expiresAt\":\"" + soon.ToString("o", System.Globalization.CultureInfo.InvariantCulture) + "\"}"));
        Assert.Null(AppleMusicTokenProvider.ParseTokenReply("{\"ok\":true,\"token\":\"a.b.c\",\"expiresAt\":\"2030-01-01T00:00:00Z\"}"));
        Assert.Null(AppleMusicTokenProvider.ParseTokenReply("{\"ok\":true,\"token\":\"a.b.c\",\"expiresAt\":\"2000-01-01T00:00:00Z\"}"));
        Assert.Null(AppleMusicTokenProvider.ParseTokenReply("not json"));
        Assert.Null(AppleMusicTokenProvider.ParseTokenReply(""));
    }

    private sealed class SlowHandler : HttpMessageHandler
    {
        internal int Calls;
        internal required Func<CancellationToken, Task<HttpResponseMessage>> Respond;

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            Interlocked.Increment(ref Calls);
            return await Respond(cancellationToken);
        }
    }

    private static HttpResponseMessage TokenReply(string token = "a.b.c")
    {
        var expires = DateTimeOffset.UtcNow.AddMinutes(10).ToString("o", System.Globalization.CultureInfo.InvariantCulture);
        return new HttpResponseMessage(HttpStatusCode.OK)
        {
            Content = new StringContent("{\"ok\":true,\"token\":\"" + token + "\",\"expiresAt\":\"" + expires + "\"}", Encoding.UTF8, "application/json"),
        };
    }

    private static string? ClearLocalKey()
    {
        var previous = Environment.GetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable);
        Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, null);
        return previous;
    }

    [Fact]
    public async Task SlowTokenEndpointTimesOutIntoNullNotACancellation()
    {
        var previousKey = ClearLocalKey();
        var handler = new SlowHandler { Respond = async ct => { await Task.Delay(TimeSpan.FromSeconds(30), ct); return TokenReply(); } };
        try
        {
            using var http = ExoHttp.Create(TimeSpan.FromMilliseconds(200), handler);
            AppleMusicTokenProvider.SetHttpForTests(http);
            var token = await AppleMusicTokenProvider.GetAsync(CancellationToken.None);
            Assert.Null(token);
            Assert.Equal(1, handler.Calls);
            Assert.Null(await AppleMusicTokenProvider.GetAsync(CancellationToken.None));
            Assert.Equal(1, handler.Calls);
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, previousKey);
            AppleMusicTokenProvider.ResetForTests();
        }
    }

    [Fact]
    public async Task ParallelAsksShareOneTokenFetch()
    {
        var previousKey = ClearLocalKey();
        var handler = new SlowHandler { Respond = async ct => { await Task.Delay(300, ct); return TokenReply(); } };
        try
        {
            using var http = ExoHttp.Create(TimeSpan.FromSeconds(10), handler);
            AppleMusicTokenProvider.SetHttpForTests(http);
            var asks = Enumerable.Range(0, 3).Select(_ => AppleMusicTokenProvider.GetAsync(CancellationToken.None)).ToArray();
            var tokens = await Task.WhenAll(asks);
            Assert.All(tokens, token => Assert.Equal("a.b.c", token));
            Assert.Equal(1, handler.Calls);
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, previousKey);
            AppleMusicTokenProvider.ResetForTests();
        }
    }

    [Fact]
    public async Task RefreshFetchesANewTokenPastTheCache()
    {
        var previousKey = ClearLocalKey();
        var calls = 0;
        var handler = new SlowHandler { Respond = _ => Task.FromResult(TokenReply(++calls == 1 ? "a.b.c" : "d.e.f")) };
        try
        {
            using var http = ExoHttp.Create(TimeSpan.FromSeconds(10), handler);
            AppleMusicTokenProvider.SetHttpForTests(http);
            Assert.Equal("a.b.c", await AppleMusicTokenProvider.GetAsync(CancellationToken.None));
            Assert.Equal("a.b.c", await AppleMusicTokenProvider.GetAsync(CancellationToken.None));
            Assert.Equal(1, handler.Calls);
            Assert.Equal("d.e.f", await AppleMusicTokenProvider.RefreshAsync(CancellationToken.None));
            Assert.Equal(2, handler.Calls);
            var snapshot = await AppleMusicTokenProvider.GetWithExpiryAsync(CancellationToken.None);
            Assert.NotNull(snapshot);
            Assert.Equal("d.e.f", snapshot!.Value.Token);
            Assert.True(snapshot.Value.ExpiresAt > DateTimeOffset.UtcNow.AddMinutes(5));
            Assert.True(snapshot.Value.ExpiresAt <= DateTimeOffset.UtcNow.AddMinutes(11));
            Assert.Equal(2, handler.Calls);
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, previousKey);
            AppleMusicTokenProvider.ResetForTests();
        }
    }

    [Fact]
    public async Task CallerCancellationStillCancels()
    {
        var previousKey = ClearLocalKey();
        var handler = new SlowHandler { Respond = async ct => { await Task.Delay(TimeSpan.FromSeconds(10), ct); return TokenReply(); } };
        try
        {
            using var http = ExoHttp.Create(TimeSpan.FromSeconds(30), handler);
            AppleMusicTokenProvider.SetHttpForTests(http);
            using var cts = new CancellationTokenSource(TimeSpan.FromMilliseconds(150));
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => AppleMusicTokenProvider.GetAsync(cts.Token));
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, previousKey);
            AppleMusicTokenProvider.ResetForTests();
        }
    }

    [Fact]
    public async Task LocalKeyRenewsAcrossMultipleLifetimesAndSleepResumeAndReportsSource()
    {
        var previousKey = ClearLocalKey();
        var file = Path.Combine(Path.GetTempPath(), "exo-apple-clock-test-" + Guid.NewGuid().ToString("N") + ".p8");
        try
        {
            using var ecdsa = ECDsa.Create(ECCurve.NamedCurves.nistP256);
            File.WriteAllText(file, ecdsa.ExportPkcs8PrivateKeyPem());
            Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, file);
            AppleMusicTokenProvider.ResetForTests();

            var fakeNow = DateTimeOffset.FromUnixTimeSeconds(1700000000);
            AppleMusicTokenProvider.Clock = () => fakeNow;

            var t0 = await AppleMusicTokenProvider.GetWithExpiryAsync(CancellationToken.None);
            Assert.NotNull(t0);
            Assert.Equal("local", AppleMusicTokenProvider.LastSource);
            Assert.Null(AppleMusicTokenProvider.LastFailureReason);
            Assert.Equal(fakeNow.AddHours(6), t0!.Value.ExpiresAt);

            fakeNow = fakeNow.AddMinutes(15);
            Assert.Equal(t0.Value.Token, (await AppleMusicTokenProvider.GetWithExpiryAsync(CancellationToken.None))!.Value.Token);
            fakeNow = fakeNow.AddMinutes(45);
            Assert.Equal(t0.Value.Token, (await AppleMusicTokenProvider.GetWithExpiryAsync(CancellationToken.None))!.Value.Token);

            fakeNow = fakeNow.AddHours(4).AddMinutes(10);
            var t1 = await AppleMusicTokenProvider.GetWithExpiryAsync(CancellationToken.None);
            Assert.NotNull(t1);
            Assert.NotEqual(t0.Value.Token, t1!.Value.Token);
            Assert.Equal(fakeNow.AddHours(6), t1.Value.ExpiresAt);

            fakeNow = fakeNow.AddHours(8);
            var t2 = await AppleMusicTokenProvider.GetWithExpiryAsync(CancellationToken.None);
            Assert.NotNull(t2);
            Assert.NotEqual(t1.Value.Token, t2!.Value.Token);
            Assert.Equal(fakeNow.AddHours(6), t2.Value.ExpiresAt);
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, previousKey);
            AppleMusicTokenProvider.ResetForTests();
            DeletionGate.DeleteFile(file);
        }
    }

    [Fact]
    public async Task HostedEndpoint404RecordsClearFailureReason()
    {
        var previousKey = ClearLocalKey();
        var handler = new SlowHandler { Respond = _ => Task.FromResult(new HttpResponseMessage(HttpStatusCode.NotFound)) };
        try
        {
            using var http = ExoHttp.Create(TimeSpan.FromSeconds(5), handler);
            AppleMusicTokenProvider.SetHttpForTests(http);
            Assert.Null(await AppleMusicTokenProvider.GetAsync(CancellationToken.None));
            Assert.Null(AppleMusicTokenProvider.LastSource);
            Assert.Contains("404", AppleMusicTokenProvider.LastFailureReason ?? "");
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, previousKey);
            AppleMusicTokenProvider.ResetForTests();
        }
    }
}
