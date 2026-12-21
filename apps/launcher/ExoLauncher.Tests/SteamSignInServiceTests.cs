using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Services.Achievements;
using ExoLauncher.Services.SteamSignIn;

namespace ExoLauncher.Tests;

/// <summary>
/// The Steam sign-in against recorded answers: the QR path, the password path with Steam Guard and phone approval, a
/// refused or expired sign-in, token renewal, sign-out that clears the tokens even when Steam can't be reached, the
/// account check that keeps one account's library from landing on another, and the scrubber that keeps tokens and
/// passwords out of the log.
/// </summary>
public sealed class SteamSignInServiceTests
{
    private const ulong SteamId = 76561197960265729;
    private const string Base = "https://api.test";

    private sealed class MemoryVault : ISteamTokenVault
    {
        public string? Json { get; set; }
        public bool Locked { get; set; }
        public string? Read() => Locked ? null : Json;
        public bool RefuseWrite { get; set; }
        public bool DeferRemoval { get; set; }
        public bool Write(string? json)
        {
            if (RefuseWrite) return false;
            Json = json;
            return json is not null || !DeferRemoval;
        }
    }

    private static string Jwt(object payload)
    {
        static string B64(byte[] bytes) => Convert.ToBase64String(bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_');
        var header = B64("{\"alg\":\"none\"}"u8.ToArray());
        var body = B64(JsonSerializer.SerializeToUtf8Bytes(payload));
        return header + "." + body + ".sig";
    }

    private static readonly string Refresh = Jwt(new { sub = SteamId.ToString(), exp = 2_000_000_000L, aud = new[] { "web" } });
    private static readonly string FreshAccess = Jwt(new { sub = SteamId.ToString(), exp = 1_900_000_000L });
    private static readonly string StaleAccess = Jwt(new { sub = SteamId.ToString(), exp = 1_000_000_000L });

    private static readonly DateTimeOffset Now = DateTimeOffset.FromUnixTimeSeconds(1_800_000_000);

    private static (SteamWebApi Api, SteamFixtureHandler Handler) Fixture(Func<HttpRequestMessage, (HttpStatusCode, string?, byte[])> answer)
    {
        var handler = new SteamFixtureHandler(answer);
        return (new SteamWebApi(ExoHttp.Create(TimeSpan.FromSeconds(5), handler), Base), handler);
    }

    private static SteamSignInService Service(SteamWebApi api, ISteamTokenVault vault, Action? changed = null) =>
        new(api, vault, () => Now, SteamSignInService.MachineIdFor("PC", "user"), "Exo on PC", changed);

    private static byte[] QrChallenge() => new SteamProtoWriter().Varint(1, 42).String(2, "https://s.team/q/1/77").Bytes(3, [9]).Float(4, 5f).ToArray();

    private static byte[] Done(string access = "") =>
        new SteamProtoWriter().String(3, Refresh).String(4, access).String(6, "someone").ToArray();

    internal static SteamSignInService ForBridge()
    {
        var (api, _) = Fixture(request => request.RequestUri!.AbsolutePath.Contains("BeginAuthSessionViaQR")
            ? (HttpStatusCode.OK, "1", QrChallenge()) : (HttpStatusCode.OK, "1", Done(FreshAccess)));
        return Service(api, new MemoryVault());
    }

    internal static SteamSignInService RenewableSession(ISteamTokenVault vault)
    {
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, "1", new SteamProtoWriter().String(1, FreshAccess).ToArray()));
        Assert.True(vault.Write(Saved(StaleAccess)));
        return Service(api, vault);
    }

    internal static SteamSignInService ExpiredSession(Action onChanged, ISteamTokenVault? vault = null)
    {
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, "27", []));
        vault ??= new MemoryVault();
        Assert.True(vault.Write(Saved(StaleAccess)));
        return Service(api, vault, onChanged);
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public async Task PendingCredentialDeletionRetiresSteamEvidenceEvenIfTheFileIsLocked(bool signOut, bool unreadable)
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault { Json = Saved(StaleAccess), DeferRemoval = true };
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, signOut ? "1" : "27", []));
        var changed = 0;
        var service = Service(api, vault, () => changed++);
        var read = SteamCommunityGames.BeginRead(SteamId.ToString());
        Assert.True(service.State().SignedIn);
        vault.Locked = unreadable;
        try
        {
            if (signOut) Assert.False(await service.SignOutAsync(ct));
            else Assert.Null(await service.FreshTokensAsync(ct));
            Assert.False(service.State().SignedIn);
            Assert.False(read.IsCurrent);
            Assert.Equal(1, changed);
            Assert.Null(await service.FreshTokensAsync(ct));
            Assert.Equal(1, changed);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public async Task ATokenRenewalRetainsTheCurrentLibraryWhenTheSignInIsUnchanged()
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault { Json = Saved(StaleAccess) };
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, "1", new SteamProtoWriter().String(1, FreshAccess).ToArray()));
        var changed = 0;
        var service = Service(api, vault, () => changed++);
        var read = SteamCommunityGames.BeginRead(SteamId.ToString());
        try
        {
            Assert.NotNull(await service.FreshTokensAsync(ct));
            Assert.True(read.IsCurrent);
            Assert.Equal(0, changed);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public async Task QrSignInGivesTheChallengeThenSavesTheTokens()
    {
        var polls = 0;
        var (api, _) = Fixture(request =>
        {
            if (request.RequestUri!.AbsolutePath.Contains("BeginAuthSessionViaQR")) return (HttpStatusCode.OK, "1", QrChallenge());
            polls++;
            return polls == 1
                ? (HttpStatusCode.OK, "1", new SteamProtoWriter().Varint(1, 42).ToArray())
                : (HttpStatusCode.OK, "1", Done(FreshAccess));
        });
        var vault = new MemoryVault();
        var service = Service(api, vault);

        var start = await service.BeginQrAsync(TestContext.Current.CancellationToken);
        var waiting = await service.PollAsync(TestContext.Current.CancellationToken);
        var done = await service.PollAsync(TestContext.Current.CancellationToken);

        Assert.Equal("waiting", start.State);
        Assert.Equal("https://s.team/q/1/77", start.ChallengeUrl);
        Assert.Equal(5, start.IntervalSeconds);
        Assert.Equal("waiting", waiting.State);
        Assert.Equal("done", done.State);
        Assert.Equal("someone", done.AccountName);
        var state = service.State();
        Assert.True(state.SignedIn);
        Assert.Equal(SteamId, state.SteamId);
        Assert.Contains(Refresh, vault.Json);
        var after = await service.PollAsync(TestContext.Current.CancellationToken);
        Assert.Equal("failed", after.State);
    }

    [Fact]
    public async Task QrSignInExpiresWhenSteamSaysSo()
    {
        var (api, _) = Fixture(request => request.RequestUri!.AbsolutePath.Contains("BeginAuthSessionViaQR")
            ? (HttpStatusCode.OK, "1", QrChallenge())
            : (HttpStatusCode.OK, "9", []));
        var service = Service(api, new MemoryVault());
        await service.BeginQrAsync(TestContext.Current.CancellationToken);

        var step = await service.PollAsync(TestContext.Current.CancellationToken);

        Assert.Equal("expired", step.State);
        Assert.Equal("failed", (await service.PollAsync(TestContext.Current.CancellationToken)).State);
    }

    [Fact]
    public async Task PasswordSignInSendsAnEncryptedPasswordAndStopsAtSteamGuard()
    {
        using var rsa = RSA.Create(1024);
        var parameters = rsa.ExportParameters(false);
        var modulus = Convert.ToHexString(parameters.Modulus!);
        var exponent = Convert.ToHexString(parameters.Exponent!);
        var (api, handler) = Fixture(request =>
        {
            var path = request.RequestUri!.AbsolutePath;
            if (path.Contains("GetPasswordRSAPublicKey"))
                return (HttpStatusCode.OK, "1", new SteamProtoWriter().String(1, modulus).String(2, exponent).Varint(3, 1700000000).ToArray());
            if (path.Contains("BeginAuthSessionViaCredentials"))
                return (HttpStatusCode.OK, "1", new SteamProtoWriter().Varint(1, 9).Bytes(2, [5]).Float(3, 4f)
                    .Message(4, new SteamProtoWriter().Varint(1, 3).String(2, "u***@mail").ToArray()).Varint(5, SteamId).ToArray());
            return (HttpStatusCode.OK, "1", Done(FreshAccess));
        });
        var service = Service(api, new MemoryVault());

        var guard = await service.BeginPasswordAsync("someone", "hunter2-correct", TestContext.Current.CancellationToken);

        Assert.Equal("guard", guard.State);
        Assert.Equal("DeviceCode", guard.Guard);
        var begin = handler.Bodies.Single(b => b.Contains("input_protobuf_encoded"));
        Assert.DoesNotContain("hunter2", begin);
        Assert.DoesNotContain("hunter2", string.Join('\n', handler.Requests.Select(r => r.RequestUri!.ToString())));

        var afterCode = await service.SubmitGuardAsync("abcde", TestContext.Current.CancellationToken);
        Assert.Equal("waiting", afterCode.State);
        var done = await service.PollAsync(TestContext.Current.CancellationToken);
        Assert.Equal("done", done.State);
        Assert.True(service.State().SignedIn);
    }

    [Fact]
    public async Task PasswordSignInWithAPhoneApprovalAsksForApproval()
    {
        using var rsa = RSA.Create(1024);
        var parameters = rsa.ExportParameters(false);
        var (api, _) = Fixture(request =>
        {
            if (request.RequestUri!.AbsolutePath.Contains("GetPasswordRSAPublicKey"))
                return (HttpStatusCode.OK, "1", new SteamProtoWriter().String(1, Convert.ToHexString(parameters.Modulus!))
                    .String(2, Convert.ToHexString(parameters.Exponent!)).Varint(3, 1).ToArray());
            return (HttpStatusCode.OK, "1", new SteamProtoWriter().Varint(1, 9).Bytes(2, [5])
                .Message(4, new SteamProtoWriter().Varint(1, 4).ToArray()).Varint(5, SteamId).ToArray());
        });

        var step = await Service(api, new MemoryVault()).BeginPasswordAsync("someone", "pw", TestContext.Current.CancellationToken);

        Assert.Equal("approve", step.State);
    }

    [Fact]
    public async Task SubmittingAGuardCodeWithoutOneAskedForFails()
    {
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, "1", []));

        var step = await Service(api, new MemoryVault()).SubmitGuardAsync("abcde", TestContext.Current.CancellationToken);

        Assert.Equal("failed", step.State);
    }

    [Fact]
    public async Task CancellingDropsThePendingSignIn()
    {
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, "1", QrChallenge()));
        var service = Service(api, new MemoryVault());
        await service.BeginQrAsync(TestContext.Current.CancellationToken);

        service.Cancel();

        Assert.Equal("failed", (await service.PollAsync(TestContext.Current.CancellationToken)).State);
    }

    private sealed class DelayedReply(string endpoint, Func<string, (string Result, byte[] Body)> answer) : HttpMessageHandler
    {
        private int _held;
        public TaskCompletionSource Started { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public TaskCompletionSource Release { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);
        public int Calls => Volatile.Read(ref _calls);
        private int _calls;

        internal SteamSignInService Connect(MemoryVault vault) =>
            Service(new SteamWebApi(ExoHttp.Create(TimeSpan.FromSeconds(10), this), Base), vault);

        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken ct)
        {
            Interlocked.Increment(ref _calls);
            var method = request.RequestUri!.AbsolutePath;
            var (code, body) = answer(method);
            if (method.Contains(endpoint, StringComparison.Ordinal) && Interlocked.Exchange(ref _held, 1) == 0)
            {
                Started.TrySetResult();
                await Release.Task.WaitAsync(ct);
            }
            var response = new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(body) };
            response.Headers.Add("x-eresult", code);
            return response;
        }
    }

    private static readonly TimeSpan Limit = TimeSpan.FromSeconds(5);

    [Theory]
    [InlineData("BeginAuthSessionViaQR")]
    [InlineData("PollAuthSessionStatus")]
    [InlineData("PollAuthSessionStatus", true)]
    [InlineData("GenerateAccessTokenForApp")]
    public async Task ACancelledSteamStepCannotRestoreAChallengeOrCommitTokens(string endpoint, bool rotate = false)
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault();
        using var held = new DelayedReply(endpoint, path =>
        {
            if (path.Contains("BeginAuthSessionViaQR")) return ("1", QrChallenge());
            if (path.Contains("GenerateAccessTokenForApp")) return ("1", new SteamProtoWriter().String(1, FreshAccess).ToArray());
            if (rotate) return ("1", new SteamProtoWriter().Varint(1, 93).String(2, "https://s.team/q/1/93").ToArray());
            return ("1", Done(endpoint == "GenerateAccessTokenForApp" ? "" : FreshAccess));
        });
        var service = held.Connect(vault);
        var step = service.BeginQrAsync(ct);
        if (endpoint != "BeginAuthSessionViaQR")
        {
            Assert.Equal("waiting", (await step).State);
            step = service.PollAsync(ct);
        }
        await held.Started.Task.WaitAsync(Limit, ct);
        service.Cancel();
        held.Release.SetResult();
        var reply = await step;
        Assert.Null(vault.Json);
        Assert.Equal("failed", reply.State);
        var calls = held.Calls;
        Assert.Equal("failed", (await service.PollAsync(ct)).State);
        Assert.Equal(calls, held.Calls);
    }

    [Theory]
    [InlineData("1")]
    [InlineData("9")]
    [InlineData("27")]
    public async Task APreviousPollCannotReplaceOrExpireTheNewerSignIn(string result)
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault();
        var polls = 0;
        using var held = new DelayedReply("PollAuthSessionStatus", path =>
        {
            if (path.Contains("BeginAuthSessionViaQR")) return ("1", QrChallenge());
            return Interlocked.Increment(ref polls) == 1 ? (result, Done(FreshAccess)) : ("1", Done(FreshAccess));
        });
        var service = held.Connect(vault);
        await service.BeginQrAsync(ct);
        var old = service.PollAsync(ct);
        await held.Started.Task.WaitAsync(Limit, ct);
        await service.BeginQrAsync(ct);
        held.Release.SetResult();
        Assert.Equal("failed", (await old).State);
        Assert.Null(vault.Json);
        Assert.Equal("done", (await service.PollAsync(ct)).State);
        Assert.True(service.State().SignedIn);
    }

    [Theory]
    [InlineData("GetPasswordRSAPublicKey")]
    [InlineData("BeginAuthSessionViaCredentials")]
    [InlineData("UpdateAuthSessionWithSteamGuardCode")]
    public async Task CancellingPasswordOrGuardCannotAdvanceThePreviousChallenge(string endpoint)
    {
        var ct = TestContext.Current.CancellationToken;
        using var rsa = RSA.Create(1024);
        var key = rsa.ExportParameters(false);
        using var held = new DelayedReply(endpoint, path =>
        {
            if (path.Contains("GetPasswordRSAPublicKey"))
                return ("1", new SteamProtoWriter().String(1, Convert.ToHexString(key.Modulus!))
                    .String(2, Convert.ToHexString(key.Exponent!)).Varint(3, 1700000000).ToArray());
            if (path.Contains("BeginAuthSessionViaCredentials"))
                return ("1", new SteamProtoWriter().Varint(1, 9).Bytes(2, [5]).Float(3, 4f)
                    .Message(4, new SteamProtoWriter().Varint(1, 3).ToArray()).Varint(5, SteamId).ToArray());
            return ("1", Done(FreshAccess));
        });
        var vault = new MemoryVault();
        var service = held.Connect(vault);
        var step = service.BeginPasswordAsync("someone", "fixture", ct);
        if (endpoint == "UpdateAuthSessionWithSteamGuardCode")
        {
            Assert.Equal("guard", (await step).State);
            step = service.SubmitGuardAsync("12345", ct);
        }
        await held.Started.Task.WaitAsync(Limit, ct);
        var calls = held.Calls;
        service.Cancel();
        held.Release.SetResult();
        Assert.Equal("failed", (await step).State);
        Assert.Equal("failed", (await service.PollAsync(ct)).State);
        Assert.Equal(calls, held.Calls);
        Assert.Null(vault.Json);
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public async Task RenewalCannotResurrectSignedOutTokensOrEraseTheReplacement(bool replace, bool rejected)
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault { Json = Saved(StaleAccess) };
        var replacement = Jwt(new { sub = SteamId, exp = 1_900_000_100L });
        using var held = new DelayedReply("GenerateAccessTokenForApp", path =>
        {
            if (path.Contains("BeginAuthSessionViaQR")) return ("1", QrChallenge());
            if (path.Contains("PollAuthSessionStatus")) return ("1", Done(replacement));
            if (path.Contains("GenerateAccessTokenForApp"))
                return (rejected ? "27" : "1", new SteamProtoWriter().String(1, FreshAccess).ToArray());
            return ("1", []);
        });
        var service = held.Connect(vault);
        var renewal = service.FreshTokensAsync(ct);
        await held.Started.Task.WaitAsync(Limit, ct);
        await service.SignOutAsync(ct);
        if (replace)
        {
            await service.BeginQrAsync(ct);
            Assert.Equal("done", (await service.PollAsync(ct)).State);
        }
        var saved = vault.Json;
        held.Release.SetResult();
        Assert.Null(await renewal);
        Assert.True(saved == vault.Json);
        Assert.Equal(replace, service.State().SignedIn);
    }

    [Fact]
    public async Task LocalSignOutPrecedesRevocationAndNeverDeletesANewerSignIn()
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault { Json = Saved(FreshAccess) };
        using var held = new DelayedReply("RevokeToken", path =>
            path.Contains("BeginAuthSessionViaQR") ? ("1", QrChallenge()) : ("1", Done(FreshAccess)));
        var service = held.Connect(vault);
        var signOut = service.SignOutAsync(ct);
        await held.Started.Task.WaitAsync(Limit, ct);
        var removed = !service.State().SignedIn;
        await service.BeginQrAsync(ct);
        Assert.Equal("done", (await service.PollAsync(ct)).State);
        held.Release.SetResult();
        await signOut;
        Assert.True(removed);
        Assert.True(service.State().SignedIn);
    }

    [Fact]
    public async Task ASignInRequiresMatchingTokenSubjectsAndADurableWrite()
    {
        var ct = TestContext.Current.CancellationToken;
        foreach (var refuse in new[] { false, true })
        {
            var access = refuse ? FreshAccess : Jwt(new { sub = SteamId + 1, exp = 1_900_000_000L });
            var (api, _) = Fixture(request => request.RequestUri!.AbsolutePath.Contains("BeginAuthSessionViaQR")
                ? (HttpStatusCode.OK, "1", QrChallenge()) : (HttpStatusCode.OK, "1", Done(access)));
            var vault = new MemoryVault { RefuseWrite = refuse };
            var service = Service(api, vault);
            await service.BeginQrAsync(ct);
            Assert.Equal("failed", (await service.PollAsync(ct)).State);
            Assert.Null(vault.Json);
            Assert.False(service.State().SignedIn);
        }
    }

    [Fact]
    public async Task AStaleOrUnusableRenewalMustLeaveTheSavedAccountIntact()
    {
        var ct = TestContext.Current.CancellationToken;
        foreach (var answer in new[] { "", StaleAccess, Jwt(new { sub = SteamId + 1, exp = 1_900_000_000L }) })
        {
            var vault = new MemoryVault { Json = Saved(StaleAccess) };
            var before = vault.Json;
            var (api, _) = Fixture(_ => (HttpStatusCode.OK, "1", new SteamProtoWriter().String(1, answer).ToArray()));
            var service = Service(api, vault);
            Assert.Null(await service.FreshTokensAsync(ct));
            Assert.True(before == vault.Json);
            Assert.True(service.State().SignedIn);
        }
    }

    [Fact]
    public async Task SigningOutRetiresLibraryReadsWhichAlreadyGotTheirTokens()
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault { Json = Saved(FreshAccess) };
        using var held = new DelayedReply("GetOwnedGames", path =>
        {
            if (path.Contains("GetOwnedGames"))
                return ("1", """{"response":{"games":[{"appid":570,"playtime_forever":60}]}}"""u8.ToArray());
            return ("1", """{"response":{"is_not_member_of_any_group":true}}"""u8.ToArray());
        });
        var service = held.Connect(vault);
        var read = service.LibraryAsync(SteamId, ct);
        await held.Started.Task.WaitAsync(Limit, ct);
        await service.SignOutAsync(ct);
        held.Release.SetResult();
        Assert.Null(await read);
    }

    [Fact]
    public async Task SavedSteamCredentialsRequireTheSameIndividualAccountOnBothTokens()
    {
        var (api, handler) = Fixture(_ => throw new InvalidOperationException("No request expected."));
        foreach (var invalid in new[] { "not-a-token", Jwt(new { sub = SteamId + 1, exp = 1_900_000_000L }),
                     Jwt(new { sub = 0, exp = 1_900_000_000L }), Jwt(new { sub = "invalid" }), Jwt(new { other = SteamId }) })
        {
            foreach (var stored in new[] { Saved(invalid), Saved(FreshAccess).Replace(Refresh, invalid, StringComparison.Ordinal) })
            {
                var vault = new MemoryVault { Json = stored };
                var service = Service(api, vault);
                Assert.False(service.State().SignedIn);
                Assert.Null(await service.FreshTokensAsync(TestContext.Current.CancellationToken));
                Assert.True(stored == vault.Json);
            }
        }
        Assert.Empty(handler.Requests);
    }

    [Fact]
    public async Task RefusedCredentialRemovalIsReportedToTheCaller()
    {
        var vault = new MemoryVault { Json = Saved(FreshAccess), RefuseWrite = true };
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, "1", []));
        var service = Service(api, vault);
        Assert.False(await service.SignOutAsync(TestContext.Current.CancellationToken));
        Assert.True(service.State().SignedIn);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ArbitraryUrlsCannotBecomeASteamSignInCode(bool rotate)
    {
        var ct = TestContext.Current.CancellationToken;
        var (api, _) = Fixture(request =>
        {
            if (rotate && request.RequestUri!.AbsolutePath.Contains("BeginAuthSessionViaQR")) return (HttpStatusCode.OK, "1", QrChallenge());
            return (HttpStatusCode.OK, "1", new SteamProtoWriter().Varint(1, 44)
                .String(2, "https://s.team@unrelated.test/q/1/44").Bytes(3, rotate ? [] : [1]).ToArray());
        });
        var service = Service(api, new MemoryVault());
        var result = await service.BeginQrAsync(ct);
        if (rotate) result = await service.PollAsync(ct);
        Assert.Equal("failed", result.State);
        Assert.Null(result.ChallengeUrl);
    }

    [Fact]
    public async Task AnObsoleteConnectionCannotUseCancelOrCommitANewSteamChallenge()
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault();
        using var held = new DelayedReply("PollAuthSessionStatus", path =>
            path.Contains("BeginAuthSessionViaQR") ? ("1", QrChallenge()) : ("1", Done(FreshAccess)));
        var service = held.Connect(vault);
        var primary = true;
        var old = new SteamSignInService.Client(() => primary);
        var next = new SteamSignInService.Client(() => !primary);
        Assert.Equal("waiting", (await service.BeginQrAsync(ct, new(old, 5))).State);
        var poll = service.PollAsync(ct, new(old, 6));
        await held.Started.Task.WaitAsync(Limit, ct);
        primary = false;
        held.Release.SetResult();
        Assert.Equal("failed", (await poll).State);
        Assert.Null(vault.Json);
        Assert.Equal("failed", (await service.PollAsync(ct, new(next, 1))).State);
        Assert.Equal("waiting", (await service.BeginQrAsync(ct, new(next, 2))).State);
        service.Retire(old);
        Assert.False(service.Cancel(new(old, 7)));
        Assert.Equal("failed", (await service.BeginQrAsync(ct, new(old, 8))).State);
        Assert.Equal("done", (await service.PollAsync(ct, new(next, 3))).State);
        Assert.False(await service.SignOutAsync(ct, new(old, 9)));
        Assert.True(service.State().SignedIn);
    }

    [Fact]
    public async Task AReorderedSteamRequestCannotCancelOrReplaceALaterStep()
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault();
        var (api, handler) = Fixture(request => request.RequestUri!.AbsolutePath.Contains("BeginAuthSessionViaQR")
            ? (HttpStatusCode.OK, "1", QrChallenge()) : (HttpStatusCode.OK, "1", Done(FreshAccess)));
        var service = Service(api, vault);
        var client = new SteamSignInService.Client(() => true);
        Assert.True(service.Cancel(new(client, 9)));
        Assert.Equal("failed", (await service.BeginQrAsync(ct, new(client, 8))).State);
        Assert.Empty(handler.Requests);
        Assert.Equal("waiting", (await service.BeginQrAsync(ct, new(client, 12))).State);
        Assert.False(service.Cancel(new(client, 11)));
        Assert.Equal("failed", (await service.PollAsync(ct, new(client, 10))).State);
        Assert.Equal("done", (await service.PollAsync(ct, new(client, 13))).State);
        Assert.True(service.State().SignedIn);
        Assert.Equal(2, handler.Requests.Count);
    }

    [Fact]
    public async Task AFileNotFoundReplyCannotEraseCredentialsDuringTokenRenewal()
    {
        var vault = new MemoryVault { Json = Saved(StaleAccess) };
        var before = vault.Json;
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, "9", []));
        var service = Service(api, vault);
        Assert.Null(await service.FreshTokensAsync(TestContext.Current.CancellationToken));
        Assert.True(before == vault.Json);
        Assert.True(service.State().SignedIn);
    }

    [Fact]
    public async Task AnUnwritableVaultStillAllowsTheRenewedTokenForThisRead()
    {
        var vault = new MemoryVault { Json = Saved(StaleAccess), RefuseWrite = true };
        var before = vault.Json;
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, "1", new SteamProtoWriter().String(1, FreshAccess).ToArray()));
        var service = Service(api, vault);
        var token = await service.FreshTokensAsync(TestContext.Current.CancellationToken);
        Assert.NotNull(token);
        Assert.True(service.IsCurrent(token));
        Assert.True(token.AccessToken == FreshAccess);
        Assert.True(before == vault.Json);
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(false, true)]
    [InlineData(true, false)]
    public async Task SteamAchievementRepliesBelongToTheRequestedAccountAndCredentialLifetime(bool change, bool mismatch)
    {
        var ct = TestContext.Current.CancellationToken;
        var vault = new MemoryVault { Json = Saved(FreshAccess) };
        using var held = new DelayedReply("GetPlayerAchievements", path =>
        {
            if (path.Contains("GetSchemaForGame"))
                return ("1", """{"game":{"availableGameStats":{"achievements":[{"name":"ONE"}]}}}"""u8.ToArray());
            if (path.Contains("GetPlayerAchievements")) return ("1", JsonSerializer.SerializeToUtf8Bytes(new
            {
                playerstats = new { success = true, steamID = (mismatch ? SteamId + 1 : SteamId).ToString(),
                    achievements = new[] { new { apiname = "ONE", achieved = 1 } } }
            }));
            if (path.Contains("BeginAuthSessionViaQR")) return ("1", QrChallenge());
            return ("1", Done(FreshAccess));
        });
        var api = new SteamWebApi(ExoHttp.Create(TimeSpan.FromSeconds(10), held), Base);
        var service = Service(api, vault);
        var read = SteamAccountAchievements.ReadAsync(service, api, "570", ct);
        await held.Started.Task.WaitAsync(Limit, ct);
        if (change)
        {
            await service.BeginQrAsync(ct);
            Assert.Equal("done", (await service.PollAsync(ct)).State);
        }
        held.Release.SetResult();
        if (change || mismatch) Assert.Null(await read);
        else Assert.NotNull(await read);
    }

    [Fact]
    public async Task ExpiredAccessTokenIsRenewedAndSaved()
    {
        var vault = new MemoryVault { Json = Saved(StaleAccess) };
        var (api, handler) = Fixture(_ => (HttpStatusCode.OK, "1", new SteamProtoWriter().String(1, FreshAccess).ToArray()));

        var tokens = await Service(api, vault).FreshTokensAsync(TestContext.Current.CancellationToken);

        Assert.NotNull(tokens);
        Assert.Equal(FreshAccess, tokens.AccessToken);
        Assert.Contains(FreshAccess, vault.Json);
        Assert.Contains("GenerateAccessTokenForApp", handler.Requests.Single().RequestUri!.AbsolutePath);
    }

    [Fact]
    public async Task ValidAccessTokenIsNotRenewed()
    {
        var vault = new MemoryVault { Json = Saved(FreshAccess) };
        var (api, handler) = Fixture(_ => (HttpStatusCode.OK, "1", []));

        var tokens = await Service(api, vault).FreshTokensAsync(TestContext.Current.CancellationToken);

        Assert.Equal(FreshAccess, tokens!.AccessToken);
        Assert.Empty(handler.Requests);
    }

    [Theory]
    [InlineData("26")]
    [InlineData("27")]
    public async Task RefreshRejectedSignsOutLocally(string result)
    {
        var vault = new MemoryVault { Json = Saved(StaleAccess) };
        var (api, _) = Fixture(_ => (HttpStatusCode.OK, result, []));

        var tokens = await Service(api, vault).FreshTokensAsync(TestContext.Current.CancellationToken);

        Assert.Null(tokens);
        Assert.Null(vault.Json);
        Assert.False(Service(api, vault).State().SignedIn);
    }

    [Fact]
    public async Task SignOutClearsTheTokensEvenWhenSteamCannotBeReached()
    {
        var vault = new MemoryVault { Json = Saved(FreshAccess) };
        var (api, handler) = Fixture(_ => (HttpStatusCode.InternalServerError, null, []));

        await Service(api, vault).SignOutAsync(TestContext.Current.CancellationToken);

        Assert.Null(vault.Json);
        Assert.Contains("RevokeToken", handler.Requests.Single().RequestUri!.AbsolutePath);
        Assert.Contains("access_token=", handler.Bodies.Single());
        Assert.DoesNotContain("access_token", handler.Requests.Single().RequestUri!.Query);
    }

    [Fact]
    public async Task SignOutWithNothingSavedDoesNothingToSteam()
    {
        var vault = new MemoryVault();
        var (api, handler) = Fixture(_ => (HttpStatusCode.OK, "1", []));

        await Service(api, vault).SignOutAsync(TestContext.Current.CancellationToken);

        Assert.Empty(handler.Requests);
        Assert.Null(vault.Json);
    }

    [Fact]
    public async Task LibraryIsReadForTheSignedInAccountOnly()
    {
        var vault = new MemoryVault { Json = Saved(FreshAccess) };
        var (api, _) = Fixture(request =>
        {
            var path = request.RequestUri!.AbsolutePath;
            if (path.Contains("GetOwnedGames")) return (HttpStatusCode.OK, null, Encoding.UTF8.GetBytes("""{"response":{"games":[{"appid":570,"playtime_forever":60}]}}"""));
            if (path.Contains("GetFamilyGroupForUser")) return (HttpStatusCode.OK, null, Encoding.UTF8.GetBytes("""{"response":{"family_groupid":"4242"}}"""));
            return (HttpStatusCode.OK, null, Encoding.UTF8.GetBytes("""{"response":{"apps":[{"appid":400}]}}"""));
        });
        var service = Service(api, vault);

        var mine = await service.LibraryAsync(SteamId, TestContext.Current.CancellationToken);
        var other = await service.LibraryAsync(SteamId + 2, TestContext.Current.CancellationToken);

        Assert.NotNull(mine);
        Assert.Equal(["570"], mine.Value.Owned.AppIds.Order(StringComparer.Ordinal));
        Assert.Equal(["400"], mine.Value.Family!.Apps.Keys.Order(StringComparer.Ordinal));
        Assert.Equal(4242UL, mine.Value.Family.GroupId);
        Assert.Null(other);
    }

    [Fact]
    public async Task NoFamilyIsAnEmptyListAndNoAnswerIsUnknown()
    {
        var (none, _) = Fixture(request => request.RequestUri!.AbsolutePath.Contains("GetFamilyGroupForUser")
            ? (HttpStatusCode.OK, null, Encoding.UTF8.GetBytes("""{"response":{"is_not_member_of_any_group":true}}"""))
            : (HttpStatusCode.OK, null, Encoding.UTF8.GetBytes("""{"response":{"games":[]}}""")));
        var (down, _) = Fixture(_ => (HttpStatusCode.ServiceUnavailable, null, []));
        var (sharesDown, _) = Fixture(request => request.RequestUri!.AbsolutePath.Contains("GetFamilyGroupForUser")
            ? (HttpStatusCode.OK, null, Encoding.UTF8.GetBytes("""{"response":{"family_groupid":"4242"}}"""))
            : (HttpStatusCode.TooManyRequests, null, []));
        var ct = TestContext.Current.CancellationToken;

        var noFamily = await SteamSignInService.LibraryWithTokenAsync(none, "t", SteamId, ct);
        var noAnswer = await SteamSignInService.LibraryWithTokenAsync(down, "t", SteamId, ct);
        var limited = await SteamSignInService.LibraryWithTokenAsync(sharesDown, "t", SteamId, ct);

        Assert.Equal(0UL, noFamily.Family!.GroupId);
        Assert.Empty(noFamily.Family.Apps);
        Assert.Null(noAnswer.Family);
        Assert.False(noAnswer.Owned.Authoritative);
        Assert.Null(limited.Family);   // in a family, but its games did not come: what was kept stands
    }

    [Fact]
    public void ClaimsReadTheAccountAndItsEnd()
    {
        var claims = SteamTokenClaims.Parse(Jwt(new { sub = 76561197960265729UL, exp = 123L }));

        Assert.Equal(SteamId, claims.SteamId);
        Assert.Equal(123L, claims.ExpiresAt);
        Assert.Equal(SteamId, SteamTokenClaims.Parse(Jwt(new { sub = SteamId.ToString() })).SteamId);
    }

    [Fact]
    public void MalformedTokenIsRefused()
    {
        Assert.ThrowsAny<Exception>(() => SteamTokenClaims.Parse("not-a-token"));
    }

    [Fact]
    public void PasswordIsEncryptedWithPkcs1ForTheAccountKey()
    {
        using var rsa = RSA.Create(1024);
        var p = rsa.ExportParameters(false);

        var encrypted = SteamPasswordCrypto.Encrypt(Convert.ToHexString(p.Modulus!), Convert.ToHexString(p.Exponent!), "correct horse");

        using var check = RSA.Create();
        check.ImportParameters(rsa.ExportParameters(true));
        Assert.Equal("correct horse", Encoding.UTF8.GetString(check.Decrypt(Convert.FromBase64String(encrypted), RSAEncryptionPadding.Pkcs1)));
    }

    [Fact]
    public void MachineIdIsStableForOnePcAndUser()
    {
        Assert.Equal(SteamSignInService.MachineIdFor("PC", "user"), SteamSignInService.MachineIdFor("PC", "user"));
        Assert.NotEqual(SteamSignInService.MachineIdFor("PC", "user"), SteamSignInService.MachineIdFor("PC", "other"));
        Assert.Equal(16, SteamSignInService.MachineIdFor("PC", "user").Length);
    }

    [Theory]
    [InlineData("https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/?access_token=eyJhbGciOi.eyJzdWIiOi.sig9Zq&steamid=1")]
    [InlineData("access_token=eyJhbG" + "ciOiJS" + "UzI1Ni" + "J9.eyJ" + "zdWIiO" + "iIxIn0" + ".Xq9zL" + "mN2b1R" + "kZW1v")]
    [InlineData("refresh_token: eyJhbG" + "ciOiJS" + "UzI1Ni" + "J9.eyJ" + "zdWIiO" + "iIxIn0" + ".Xq9zL" + "mN2b1R" + "kZW1v")]
    [InlineData("password=hunter2-correct")]
    public void ScrubberRemovesTokensAndPasswordsFromLogText(string text)
    {
        var scrubbed = AppLog.Redact(text);

        Assert.DoesNotContain("eyJ", scrubbed);
        Assert.DoesNotContain("hunter2", scrubbed);
        Assert.Contains("[redacted]", scrubbed);
    }

    private static string Saved(string access) =>
        JsonSerializer.Serialize(new Dictionary<string, string?>
        {
            ["Account"] = "someone",
            ["SteamId"] = SteamId.ToString(),
            ["Refresh"] = Refresh,
            ["Access"] = access,
        });
}
