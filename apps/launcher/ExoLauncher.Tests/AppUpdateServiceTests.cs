using System.Net;
using System.Text;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways update metadata parsing can fail:
/// - an asset with another name (a .zip, a .sha256, a look-alike) is taken as the installer;
/// - a download URL on another host, port, user-info or repository, or for another tag, is trusted;
/// - a .sha256 file naming a different asset, or with extra tokens, is accepted;
/// - a digest that is not 64 hex characters is accepted, or a "sha256:" prefix or upper case is rejected;
/// - release JSON without assets, or with a bad digest, throws instead of returning incomplete metadata;
/// - a later verified asset loses to an earlier unverified one;
/// - the update address's answer for another app, or with a tag that isn't a plain vX.Y.Z (a suffix, no "v", a path,
///   a trailing newline, non-ASCII digits), is taken, or a body that isn't JSON throws;
/// - file URLs in the address's answer are followed instead of the ones Exo builds on the address itself;
/// - an address that is down or answers wrong sends the check to a host other than Exo's, or makes it throw instead of failing cleanly;
/// - a download of Exo's files is followed to a GitHub host;
/// - an up-to-date check still asks for the release's files.
/// </summary>
public sealed class AppUpdateServiceTests
{
    private const string Hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private const string Address = "https://updates.getexo.app/v1/launcher/";

    [Theory]
    [InlineData("ExoLauncher.exe", true)]
    [InlineData("ExoLauncher-Setup.exe", true)]
    [InlineData("exolauncher-setup.EXE", true)]
    [InlineData("ExoLauncher-Setup.exe.sha256", false)]
    [InlineData("ExoLauncher-Setup.zip", false)]
    [InlineData("ExoLauncher-Setup.exe ", false)]
    [InlineData("", false)]
    [InlineData("  ", false)]
    public void UpdateAssetNames(string name, bool expected) =>
        Assert.Equal(expected, AppUpdateService.IsUpdateAssetName(name));

    [Theory]
    [InlineData(Address + "download/v3.17.1/ExoLauncher-Setup.exe", true)]
    [InlineData("https://UPDATES.GETEXO.APP/x", true)]
    [InlineData("https://github.com/x", false)]
    [InlineData("https://objects.githubusercontent.com/x", false)]
    [InlineData("https://release-assets.githubusercontent.com/x", false)]
    [InlineData("http://updates.getexo.app/x", false)]
    [InlineData("https://exo-relay.exo-erix.workers.dev/x", false)]
    [InlineData("https://exo-erix.workers.dev/x", false)]
    [InlineData("https://updates.getexo.app.evil.example/x", false)]
    [InlineData("https://evil.workers.dev/x", false)]
    [InlineData("http://github.com/x", false)]
    [InlineData("https://raw.githubusercontent.com/x", false)]
    [InlineData("https://example.com/x", false)]
    public void DownloadRedirectHosts(string url, bool expected) =>
        Assert.Equal(expected, AppUpdateService.IsAllowedDownloadUri(new Uri(url)));

    private static string AddressReply(string app = "launcher", string tag = "v3.17.1", string files = "", int? epoch = AppUpdateService.CurrentReleaseEpoch)
    {
        var epochPart = epoch is { } e ? ",\"epoch\":" + e : "";
        return $$"""{"app":"{{app}}","tag":"{{tag}}","version":"{{tag.TrimStart('v')}}"{{epochPart}},"source":"github"{{files}}}""";
    }

    [Fact]
    public void ParsesTheUpdateAddressReply()
    {
        var release = AppUpdateService.ParseUpdateAddressReply(AddressReply());
        Assert.NotNull(release);
        Assert.Equal("v3.17.1", release.Tag);
        Assert.Equal(Address + "download/v3.17.1/ExoLauncher-Setup.exe", release.DownloadUrl);
        Assert.Equal("ExoLauncher-Setup.exe", release.AssetName);
        Assert.Equal(Address + "download/v3.17.1/whats-new.json", release.WhatsNewUrl);
        Assert.Null(release.Size);
        Assert.Null(release.Sha256);
    }

    [Fact]
    public void TakesTheInstallerCheckFromTheManifest()
    {
        var sha = new string('a', 64);
        var release = AppUpdateService.ParseUpdateAddressReply(AddressReply(files:
            ",\"checks\":{\"setup\":{\"size\":123456,\"sha256\":\"" + sha + "\"}}"));
        Assert.NotNull(release);
        Assert.Equal(123456L, release.Size);
        Assert.Equal(sha, release.Sha256);
    }
    [Theory]
    [InlineData("\"size\":0,\"sha256\":\"AAAA\"")]
    [InlineData("\"size\":123,\"sha256\":\"xyz\"")]
    [InlineData("\"size\":123")]
    [InlineData("\"size\":600000000,\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"")]
    [InlineData("\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"")]
    [InlineData("\"size\":\"123\",\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"")]
    public void IgnoresAMalformedInstallerCheck(string setup)
    {
        var release = AppUpdateService.ParseUpdateAddressReply(AddressReply(files: $",\"checks\":{{\"setup\":{{{setup}}}}}"));
        Assert.NotNull(release);
        Assert.Null(release.Size);
        Assert.Null(release.Sha256);
    }
    [Fact]
    public void BuildsTheFileUrlsOnTheAddressNotFromTheReply()
    {
        var release = AppUpdateService.ParseUpdateAddressReply(AddressReply(files: """
            ,"files":{"setup":"https://evil.example/v1/launcher/download/v3.17.1/ExoLauncher-Setup.exe",
            "sha256":"https://evil.example/x.sha256","whatsNew":"https://evil.example/whats-new.json"}
            """));
        Assert.NotNull(release);
        Assert.Equal(Address + "download/v3.17.1/ExoLauncher-Setup.exe", release.DownloadUrl);
        Assert.Equal(Address + "download/v3.17.1/whats-new.json", release.WhatsNewUrl);
    }

    [Theory]
    [InlineData("cinema", "v3.17.1")]
    [InlineData("browser", "v3.17.1")]
    [InlineData("Launcher", "v3.17.1")]
    [InlineData("launcher ", "v3.17.1")]
    [InlineData("launcher", "v3.17.1-beta")]
    [InlineData("launcher", "3.17.1")]
    [InlineData("launcher", "v1.2.3/../x")]
    [InlineData("launcher", "v1.2.3\\n")]
    [InlineData("launcher", "v3.17")]
    [InlineData("launcher", "v3.17.1.0")]
    [InlineData("launcher", "V3.17.1")]
    [InlineData("launcher", "v٣.17.1")] // an Arabic-Indic three
    [InlineData("launcher", "v1234567890.0.0")]
    [InlineData("launcher", "")]
    public void RejectsAnotherAppOrTag(string app, string tag) =>
        Assert.Null(AppUpdateService.ParseUpdateAddressReply(AddressReply(app, tag)));

    [Theory]
    [InlineData("<html>Not found</html>")]
    [InlineData("")]
    [InlineData("null")]
    [InlineData("[]")]
    [InlineData("\"v3.17.1\"")]
    [InlineData("{\"tag\":\"v3.17.1\"}")]
    [InlineData("{\"app\":\"launcher\"}")]
    [InlineData("{\"app\":\"launcher\",\"tag\":3}")]
    [InlineData("{\"app\":[\"launcher\"],\"tag\":\"v3.17.1\"}")]
    [InlineData("{\"app\":\"launcher\",\"tag\":\"v3.17.1\"")]
    public void RejectsRepliesThatAreNotTheAnswer(string body) =>
        Assert.Null(AppUpdateService.ParseUpdateAddressReply(body));

    /// <summary>Answers each URL from the table, records what was asked, and fails anything it doesn't know.</summary>
    private sealed class Stub(Func<Uri, HttpResponseMessage?> respond) : HttpMessageHandler
    {
        public List<Uri> Asked { get; } = [];
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            lock (Asked) Asked.Add(request.RequestUri!);
            return Task.FromResult(respond(request.RequestUri!) ?? new HttpResponseMessage(HttpStatusCode.NotFound));
        }
    }

    private static HttpResponseMessage Text(string body, HttpStatusCode status = HttpStatusCode.OK) =>
        new(status) { Content = new StringContent(body, Encoding.UTF8) };

    private static HttpResponseMessage RedirectTo(string url) => new(HttpStatusCode.Found) { Headers = { Location = new Uri(url) } };

    private static async Task<(AppUpdateService.CheckResult Result, List<Uri> Asked)> CheckWith(string local, Func<Uri, HttpResponseMessage?> respond)
    {
        var stub = new Stub(respond);
#pragma warning disable RS0030 // Stub handler: no request leaves the process.
        using var http = new HttpClient(stub);
#pragma warning restore RS0030
        var updates = Path.Combine(Path.GetTempPath(), "exo-updtest-" + Guid.NewGuid().ToString("N"));
        try
        {
            var result = await new AppUpdateService(http, updates, TimeProvider.System).CheckAsync(local, TestContext.Current.CancellationToken);
            return (result, stub.Asked);
        }
        finally { try { DeletionGate.DeleteDirectory(updates, true); } catch { /* never created */ } }
    }

    [Fact]
    public async Task OffersTheReleaseTheAddressNamesThroughTheAddress()
    {
        var (result, asked) = await CheckWith("3.16.0", uri => uri.AbsoluteUri switch
        {
            Address + "latest" => Text(AddressReply(files: ",\"files\":{\"setup\":\"https://evil.example/x.exe\"}")),
            Address + "download/v3.17.1/ExoLauncher-Setup.exe.sha256" => Text(Hash + "  ExoLauncher-Setup.exe\n"),
            _ => null,
        });
        Assert.True(result.UpdateAvailable, result.Message);
        Assert.Equal("3.17.1", result.RemoteVersion);
        Assert.Equal(Address + "download/v3.17.1/ExoLauncher-Setup.exe", result.DownloadUrl);
        Assert.Equal(Hash, result.Sha256);
        Assert.Null(result.DownloadSize);
        Assert.All(asked, uri => Assert.Equal("updates.getexo.app", uri.Host));
    }

    [Fact]
    public async Task ACheckStartedBeforeTheUpdaterExistedIsAdoptedNotRepeated()
    {
        var attempts = 0;
        var stub = new Stub(uri =>
        {
            if (uri.AbsoluteUri != Address + "latest") return null;
            Interlocked.Increment(ref attempts);
            return Text(AddressReply());
        });
#pragma warning disable RS0030
        using var http = new HttpClient(stub);
#pragma warning restore RS0030
        var updates = Path.Combine(Path.GetTempPath(), "exo-updadopt-" + Guid.NewGuid().ToString("N"));
        var earlyUpdates = Path.Combine(Path.GetTempPath(), "exo-updadopt-early-" + Guid.NewGuid().ToString("N"));
        try
        {
            var early = new AppUpdateService(http, earlyUpdates, TimeProvider.System, cleanup: false);
            var started = early.OpenCheck("3.17.1");
            var service = new AppUpdateService(http, updates, TimeProvider.System);
            service.AdoptEarly(started);
            var result = await service.OpenCheck("3.17.1").WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken);
            Assert.True(result.AlreadyLatest, result.Message);
            Assert.Same(started, service.OpenCheck("3.17.1"));
            Assert.Equal(1, attempts);
        }
        finally
        {
            try { DeletionGate.DeleteDirectory(updates, true); } catch { }
            try { DeletionGate.DeleteDirectory(earlyUpdates, true); } catch { }
        }
    }

    [Fact]
    public async Task TheLaunchCheckRetriesATransientFeedFailureWithBackoff()
    {
        var attempts = 0;
        var stub = new Stub(uri => uri.AbsoluteUri == Address + "latest"
            ? Interlocked.Increment(ref attempts) <= 2
                ? new HttpResponseMessage(HttpStatusCode.ServiceUnavailable)
                : Text(AddressReply())
            : null);
#pragma warning disable RS0030
        using var http = new HttpClient(stub);
#pragma warning restore RS0030
        var updates = Path.Combine(Path.GetTempPath(), "exo-updretry-" + Guid.NewGuid().ToString("N"));
        try
        {
            var service = new AppUpdateService(http, updates, TimeProvider.System)
            {
                OpenCheckRetryDelays = [TimeSpan.Zero, TimeSpan.Zero, TimeSpan.Zero],
            };
            var result = await service.OpenCheck("3.17.1").WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken);
            Assert.True(result.AlreadyLatest, result.Message);
            Assert.Equal(3, attempts);
        }
        finally { try { DeletionGate.DeleteDirectory(updates, true); } catch { } }
    }

    [Fact]
    public async Task OpeningAgainstTheOldReleaseLineStopsAtOneManifestAndCanRecoverOnManualCheck()
    {
        var published = false;
        var stub = new Stub(uri => uri.AbsoluteUri != Address + "latest" ? null
            : Text(published ? AddressReply(tag: "v0.1.0") : AddressReply(tag: "v4.1.0", epoch: null)));
#pragma warning disable RS0030
        using var http = new HttpClient(stub);
#pragma warning restore RS0030
        var updates = Path.Combine(Path.GetTempPath(), "exo-updline-" + Guid.NewGuid().ToString("N"));
        try
        {
            var service = new AppUpdateService(http, updates, TimeProvider.System)
            {
                OpenCheckRetryDelays = [TimeSpan.Zero, TimeSpan.Zero, TimeSpan.Zero],
            };
            var ct = TestContext.Current.CancellationToken;
            var result = await service.OpenCheck("0.1.0").WaitAsync(TimeSpan.FromSeconds(10), ct);
            Assert.False(result.UpdateAvailable);
            Assert.False(result.AlreadyLatest);
            Assert.Null(result.DownloadUrl);
            Assert.Equal("?", result.RemoteVersion);
            Assert.DoesNotContain("4.1.0", result.Message);
            Assert.Equal(Address + "latest", Assert.Single(stub.Asked).AbsoluteUri);

            published = true;
            Assert.True((await service.CheckAsync("0.1.0", ct, fresh: true)).AlreadyLatest);
            Assert.Equal(2, stub.Asked.Count);
        }
        finally { try { DeletionGate.DeleteDirectory(updates, true); } catch { } }
    }

    [Fact]
    public async Task TheLaunchCheckGivesUpAfterItsRetryBudgetAndStillAnswers()
    {
        var attempts = 0;
        var stub = new Stub(uri => uri.AbsoluteUri == Address + "latest"
            ? Interlocked.Increment(ref attempts) == 0 ? null : new HttpResponseMessage(HttpStatusCode.ServiceUnavailable)
            : null);
#pragma warning disable RS0030
        using var http = new HttpClient(stub);
#pragma warning restore RS0030
        var updates = Path.Combine(Path.GetTempPath(), "exo-updretry-" + Guid.NewGuid().ToString("N"));
        try
        {
            var service = new AppUpdateService(http, updates, TimeProvider.System)
            {
                OpenCheckRetryDelays = [TimeSpan.Zero, TimeSpan.Zero],
            };
            var result = await service.OpenCheck("3.17.1").WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken);
            Assert.False(result.UpdateAvailable);
            Assert.False(result.AlreadyLatest);
            Assert.Equal("?", result.RemoteVersion);
            Assert.Equal(3, attempts);
        }
        finally { try { DeletionGate.DeleteDirectory(updates, true); } catch { } }
    }

    [Fact]
    public async Task AnUpToDateCheckAsksOnlyForTheLatestTag()
    {
        var (result, asked) = await CheckWith("3.17.1", uri => uri.AbsoluteUri == Address + "latest" ? Text(AddressReply()) : null);
        Assert.True(result.AlreadyLatest, result.Message);
        Assert.Equal(Address + "latest", Assert.Single(asked).AbsoluteUri);
    }

    [Fact]
    public async Task AnUnavailableAddressFailsCleanlyAndAsksNoOtherHost()
    {
        // The address is the only source: when it doesn't answer, no GitHub (or any other) host is asked.
        var (result, asked) = await CheckWith("3.16.0", uri => uri.AbsoluteUri == Address + "latest"
            ? Text("No release found", HttpStatusCode.ServiceUnavailable)
            : null);
        Assert.False(result.UpdateAvailable);
        Assert.False(result.AlreadyLatest);
        Assert.Contains("Could not check", result.Message);
        Assert.All(asked, uri => Assert.Equal("updates.getexo.app", uri.Host));
    }

    [Theory]
    [InlineData(Hash, Hash)]
    [InlineData("sha256:" + Hash, Hash)]
    [InlineData("SHA256:0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF", Hash)]
    [InlineData("  " + Hash + "  ", Hash)]
    [InlineData("0123", null)]
    [InlineData("zz23456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", null)]
    [InlineData("", null)]
    [InlineData(null, null)]
    public void NormalizesDigests(string? digest, string? expected) =>
        Assert.Equal(expected, AppUpdateService.NormalizeSha(digest));

    [Theory]
    [InlineData(Hash, Hash)]
    [InlineData(Hash + "\n", Hash)]
    [InlineData(Hash + "  ExoLauncher-Setup.exe\n", Hash)]
    [InlineData(Hash + " *ExoLauncher-Setup.exe", Hash)]
    [InlineData(Hash + "  ExoLauncher.exe", null)]
    [InlineData(Hash + "  ExoLauncher-Setup.exe extra", null)]
    [InlineData("", null)]
    [InlineData("nothex  ExoLauncher-Setup.exe", null)]
    public void ParsesSha256Files(string text, string? expected) =>
        Assert.Equal(expected, AppUpdateService.ParseSha256File(text, "ExoLauncher-Setup.exe"));

    [Fact]
    public async Task CleansUpUnstagedInstallersAndOldTempsImmediately()
    {
        var root = Path.Combine(Path.GetTempPath(), "exo-updclean-" + Guid.NewGuid().ToString("N"));
        var updates = Path.Combine(root, "updates");
        Directory.CreateDirectory(updates);
        try
        {
            var stub = new Stub(_ => null);
#pragma warning disable RS0030
            using var http = new HttpClient(stub);
#pragma warning restore RS0030
            var clock = new FixedClock(DateTimeOffset.UtcNow);
            var service = new AppUpdateService(http, updates, clock) { AppFolder = Path.Combine(root, "app") };
            await service.WaitForCleanupForTestAsync();

            var activeFile = $"ExoLauncher-Setup-{Guid.NewGuid():N}.exe";
            var staleFile = $"ExoLauncher-Setup-{Guid.NewGuid():N}.exe";
            var partialFile = $"ExoLauncher-Setup-{Guid.NewGuid():N}.partial";
            var oldTmp = "staged-update.json.tmp-" + Guid.NewGuid().ToString("N");
            var freshTmp = "staged-update.json.tmp-" + Guid.NewGuid().ToString("N");

            File.WriteAllText(Path.Combine(updates, activeFile), "staged");
            File.WriteAllText(Path.Combine(updates, staleFile), "stale");
            File.WriteAllText(Path.Combine(updates, partialFile), "partial");
            File.WriteAllText(Path.Combine(updates, oldTmp), "old");
            File.WriteAllText(Path.Combine(updates, freshTmp), "fresh");

            var now = clock.GetUtcNow().UtcDateTime;
            File.SetLastWriteTimeUtc(Path.Combine(updates, staleFile), now - TimeSpan.FromSeconds(5));
            File.SetLastWriteTimeUtc(Path.Combine(updates, oldTmp), now - TimeSpan.FromMinutes(3));
            File.SetLastWriteTimeUtc(Path.Combine(updates, freshTmp), now - TimeSpan.FromSeconds(30));

            File.WriteAllText(
                Path.Combine(updates, "staged-update.json"),
                $$"""{"schema":2,"version":"3.28.0","sha256":"{{Hash}}","size":6,"file":"{{activeFile}}","starts":0}""");

            service.CleanupUpdateArtifactsNow();

            Assert.True(File.Exists(Path.Combine(updates, activeFile)));
            Assert.False(File.Exists(Path.Combine(updates, staleFile)));
            Assert.False(File.Exists(Path.Combine(updates, partialFile)));
            Assert.False(File.Exists(Path.Combine(updates, oldTmp)));
            Assert.True(File.Exists(Path.Combine(updates, freshTmp)));
        }
        finally
        {
            try { ExoLauncher.Helpers.DeletionGate.DeleteDirectory(root, true); } catch { }
        }
    }

    [Theory]
    [InlineData(null, true)]
    [InlineData(0, true)]
    [InlineData(1, true)]
    [InlineData(2, false)]
    [InlineData(3, false)]
    public void ClassifiesRetiredLineByEpoch(int? epoch, bool retired) =>
        Assert.Equal(retired, AppUpdateService.IsRetiredLineOffer(epoch));

    [Theory]
    [InlineData("0.1.0", "0.1.1", 2, "offer")]
    [InlineData("0.1.0", "1.0.0", 2, "offer")]
    [InlineData("0.1.0", "3.0.0", 2, "offer")]
    [InlineData("0.1.0", "4.1.0", 2, "offer")]
    [InlineData("0.1.0", "4.2.0", 2, "offer")]
    [InlineData("0.1.0", "4.1.0", null, "refuse")]
    [InlineData("0.9.9", "0.1.1", 2, "latest")]
    [InlineData("0.9.9", "1.0.0", 2, "offer")]
    [InlineData("0.9.9", "3.0.0", 2, "offer")]
    [InlineData("0.9.9", "4.2.0", 2, "offer")]
    [InlineData("0.9.9", "4.1.0", null, "refuse")]
    [InlineData("1.0.0", "0.1.1", 2, "latest")]
    [InlineData("1.0.0", "1.0.0", 2, "latest")]
    [InlineData("1.0.0", "3.0.0", 2, "offer")]
    [InlineData("1.0.0", "4.2.0", 2, "offer")]
    [InlineData("1.0.0", "4.1.0", null, "refuse")]
    [InlineData("2.9.9", "0.1.1", 2, "latest")]
    [InlineData("2.9.9", "1.0.0", 2, "latest")]
    [InlineData("2.9.9", "3.0.0", 2, "offer")]
    [InlineData("2.9.9", "4.2.0", 2, "offer")]
    [InlineData("2.9.9", "4.1.0", null, "refuse")]
    [InlineData("3.0.0", "0.1.1", 2, "latest")]
    [InlineData("3.0.0", "1.0.0", 2, "latest")]
    [InlineData("3.0.0", "3.0.0", 2, "latest")]
    [InlineData("3.0.0", "4.1.0", 2, "offer")]
    [InlineData("3.0.0", "4.2.0", 2, "offer")]
    [InlineData("3.0.0", "4.1.0", null, "refuse")]
    public async Task FullInstallerPathDecisionMatrixCoversDormantUpgradesDowngradesAndLegacyFeed(
        string localVersion, string feedVersion, int? feedEpoch, string expectedOutcome)
    {
        var tag = "v" + feedVersion;
        var (result, asked) = await CheckWith(localVersion, uri => uri.AbsoluteUri switch
        {
            Address + "latest" => Text(AddressReply("launcher", tag, epoch: feedEpoch)),
            _ when uri.AbsoluteUri == Address + $"download/{tag}/ExoLauncher-Setup.exe.sha256" => Text(Hash + "  ExoLauncher-Setup.exe\n"),
            _ => null,
        });
        switch (expectedOutcome)
        {
            case "offer":
                Assert.True(result.UpdateAvailable, result.Message);
                Assert.False(result.AlreadyLatest);
                Assert.Equal(localVersion, result.LocalVersion);
                Assert.Equal(feedVersion, result.RemoteVersion);
                Assert.Equal(Address + $"download/{tag}/ExoLauncher-Setup.exe", result.DownloadUrl);
                Assert.Equal($"{VersionLabel.Of(feedVersion)} is available (you have {VersionLabel.Of(localVersion)}).", result.Message);
                break;
            case "latest":
                Assert.True(result.AlreadyLatest, result.Message);
                Assert.False(result.UpdateAvailable);
                Assert.Equal(Address + "latest", Assert.Single(asked).AbsoluteUri);
                break;
            case "refuse":
                Assert.False(result.UpdateAvailable);
                Assert.False(result.AlreadyLatest);
                Assert.Equal(Address + "latest", Assert.Single(asked).AbsoluteUri);
                break;
            default:
                throw new InvalidOperationException(expectedOutcome);
        }
    }

    [Fact]
    public async Task SingleFeedRejectsRemovedLauncherBetaAppNameAndFormatsBetaUpToDateLabel()
    {
        Assert.Null(AppUpdateService.ParseUpdateAddressReply(AddressReply("launcher-beta", "v0.1.1")));
        var (result, asked) = await CheckWith("0.1.0", uri => uri.AbsoluteUri == Address + "latest"
            ? Text(AddressReply("launcher", "v0.1.0"))
            : null);
        Assert.True(result.AlreadyLatest, result.Message);
        Assert.False(result.UpdateAvailable);
        Assert.Equal("You're up to date (Beta 0.1.0).", result.Message);
        Assert.Equal(Address + "latest", Assert.Single(asked).AbsoluteUri);
    }

    [Theory]
    [InlineData("0.1.0", "0.1.1", 2, true)]
    [InlineData("0.1.0", "1.0.0", 2, true)]
    [InlineData("0.1.0", "3.0.0", 2, true)]
    [InlineData("0.1.0", "4.2.0", 2, true)]
    [InlineData("0.1.0", "4.1.0", 1, false)]
    [InlineData("0.9.9", "0.1.1", 2, false)]
    [InlineData("0.9.9", "1.0.0", 2, true)]
    [InlineData("0.9.9", "3.0.0", 2, true)]
    [InlineData("0.9.9", "4.2.0", 2, true)]
    [InlineData("0.9.9", "4.1.0", 1, false)]
    [InlineData("1.0.0", "0.1.1", 2, false)]
    [InlineData("1.0.0", "1.0.0", 2, false)]
    [InlineData("1.0.0", "3.0.0", 2, true)]
    [InlineData("1.0.0", "4.2.0", 2, true)]
    [InlineData("1.0.0", "4.1.0", 1, false)]
    [InlineData("2.9.9", "0.1.1", 2, false)]
    [InlineData("2.9.9", "1.0.0", 2, false)]
    [InlineData("2.9.9", "3.0.0", 2, true)]
    [InlineData("2.9.9", "4.2.0", 2, true)]
    [InlineData("2.9.9", "4.1.0", 1, false)]
    [InlineData("3.0.0", "0.1.1", 2, false)]
    [InlineData("3.0.0", "1.0.0", 2, false)]
    [InlineData("3.0.0", "3.0.0", 2, false)]
    [InlineData("3.0.0", "4.2.0", 2, true)]
    [InlineData("3.0.0", "4.1.0", 1, false)]
    public async Task StagedPathDecisionMatrixAppliesCurrentLineUpgradesAndDiscardsDowngradesAndLegacySchema(
        string runningVersion, string stagedVersion, int stagedSchema, bool shouldApply)
    {
        var root = Path.Combine(Path.GetTempPath(), "exo-staged-matrix-" + Guid.NewGuid().ToString("N"));
        var updates = Path.Combine(root, "updates");
        Directory.CreateDirectory(updates);
        try
        {
            var payload = System.Text.Encoding.UTF8.GetBytes("installer-" + stagedVersion);
            var payloadSha = Convert.ToHexStringLower(System.Security.Cryptography.SHA256.HashData(payload));
            var fileName = $"ExoLauncher-Setup-{Guid.NewGuid():N}.exe";
            var filePath = Path.Combine(updates, fileName);
            File.WriteAllBytes(filePath, payload);
            File.WriteAllText(
                Path.Combine(updates, AppUpdateService.StagedRecordName),
                $$"""{"schema":{{stagedSchema}},"version":"{{stagedVersion}}","sha256":"{{payloadSha}}","size":{{payload.Length}},"file":"{{fileName}}","starts":0}""");

            var started = new List<string>();
            var stub = new Stub(_ => null);
#pragma warning disable RS0030
            using var http = new HttpClient(stub);
#pragma warning restore RS0030
            var service = new AppUpdateService(http, updates, TimeProvider.System)
            {
                InstallFolder = root,
                GameRunningAtStart = () => Task.FromResult(false),
                IsInstaller = _ => true,
                ReleaseSha256 = (_, _) => Task.FromResult<string?>(payloadSha),
                StartInstaller = p => { started.Add(p); return true; },
            };
            await service.WaitForCleanupForTestAsync();
            if (stagedSchema == 1 && !File.Exists(filePath))
            {
                File.WriteAllBytes(filePath, payload);
                File.WriteAllText(
                    Path.Combine(updates, AppUpdateService.StagedRecordName),
                    $$"""{"schema":1,"version":"{{stagedVersion}}","sha256":"{{payloadSha}}","size":{{payload.Length}},"file":"{{fileName}}","starts":0}""");
            }

            var applied = await service.ApplyKeptAtStartAsync(runningVersion, TestContext.Current.CancellationToken);
            Assert.Equal(shouldApply, applied);
            if (shouldApply)
            {
                Assert.Single(started, filePath);
                Assert.Equal(stagedVersion, AppUpdateService.ReadStaged(updates)?.Version);
            }
            else
            {
                Assert.Empty(started);
                Assert.Null(AppUpdateService.ReadStaged(updates));
                Assert.False(File.Exists(Path.Combine(updates, AppUpdateService.StagedRecordName)));
                Assert.False(File.Exists(filePath));
            }
        }
        finally
        {
            try { ExoLauncher.Helpers.DeletionGate.DeleteDirectory(root, true); } catch { }
        }
    }

    [Theory]
    [InlineData("Exo Launcher", true)]
    [InlineData("Exo Launcher Beta 0.1.0", true)]
    [InlineData("Exo Launcher Beta 0.0.1", true)]
    [InlineData("Exo Launcher Beta 0.2.0", true)]
    [InlineData("Exo Launcher Beta 0.10.3", true)]
    [InlineData("Exo Launcher Beta 0.1.0-rc.1", true)]
    [InlineData("Exo Launcher Beta 0.1.0-beta-1", true)]
    [InlineData("Exo Launcher Beta ", false)]
    [InlineData("Exo Launcher Beta", false)]
    [InlineData("Exo Launcher Beta 0.0.0", false)]
    [InlineData("Exo Launcher Beta 0.01.0", false)]
    [InlineData("Exo Launcher Beta 0.1.00", false)]
    [InlineData("Exo Launcher Beta 0.1.01", false)]
    [InlineData("Exo Launcher Beta 0.1.0---", false)]
    [InlineData("Exo Launcher Beta 0.1.0-", false)]
    [InlineData("Exo Launcher Beta 0.1.0-.1", false)]
    [InlineData("Exo Launcher Beta 0.1.0-rc.", false)]
    [InlineData("Exo Launcher Beta 1.0.0", false)]
    [InlineData("Exo Launcher Beta 4.1.0", false)]
    [InlineData("Exo Launcher Beta anything", false)]
    [InlineData("Exo Launcher Beta 0.1.0 extra", false)]
    [InlineData("Exo Launcher Beta 0.1.0\n", false)]
    [InlineData("exo launcher", false)]
    [InlineData("Other App", false)]
    [InlineData("", false)]
    [InlineData(null, false)]
    public void InstallerProductNameAllowsStableAndBetaMetadata(string? productName, bool expected) =>
        Assert.Equal(expected, AppUpdateService.IsExpectedInstallerProductName(productName));

    [Fact]
    public async Task OverlappingFreshChecksDoNotPairNewETagWithPreBackfillRelease()
    {
        var ct = TestContext.Current.CancellationToken;
        const string oldEtag = "\"launcher-e2-v0.1.1-old\"";
        const string newEtag = "\"launcher-e2-v0.1.1-new\"";
        var preBackfillBody = AddressReply("launcher", "v0.1.1",
            $",\"files\":{{\"setup\":\"{Address}download/v0.1.1/ExoLauncher-Setup.exe\"}}");
        var backfilledBody = AddressReply("launcher", "v0.1.1",
            $",\"files\":{{\"setup\":\"{Address}download/v0.1.1/ExoLauncher-Setup.exe\",\"filesJson\":\"{Address}download/v0.1.1/files.json\",\"filesPack\":\"{Address}download/v0.1.1/files.pack\"}}" +
            $",\"checks\":{{\"setup\":{{\"size\":123456,\"sha256\":\"{Hash}\"}},\"filesJson\":{{\"name\":\"files.json\",\"size\":64,\"sha256\":\"{Hash}\"}},\"filesPack\":{{\"name\":\"files.pack\",\"size\":512,\"sha256\":\"{Hash}\"}}}}");

        var latestCalls = 0;
        var heldOld304Started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var releaseOld304 = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var observedIfNoneMatch = new List<string?>();

        var handler = new AsyncStub(async (req, token) =>
        {
            if (req.RequestUri!.AbsoluteUri == Address + "download/v0.1.1/ExoLauncher-Setup.exe.sha256")
                return Text(Hash + "  ExoLauncher-Setup.exe\n");
            if (req.RequestUri.AbsoluteUri != Address + "latest")
                return new HttpResponseMessage(HttpStatusCode.NotFound);

            var call = Interlocked.Increment(ref latestCalls);
            var inm = req.Headers.IfNoneMatch.FirstOrDefault()?.ToString();
            lock (observedIfNoneMatch) observedIfNoneMatch.Add(inm);

            if (call == 1)
            {
                var first = Text(preBackfillBody);
                first.Headers.ETag = System.Net.Http.Headers.EntityTagHeaderValue.Parse(oldEtag);
                return first;
            }
            if (call == 2)
            {
                heldOld304Started.TrySetResult();
                await releaseOld304.Task.WaitAsync(token);
                var delayed = new HttpResponseMessage(HttpStatusCode.NotModified);
                delayed.Headers.ETag = System.Net.Http.Headers.EntityTagHeaderValue.Parse(oldEtag);
                return delayed;
            }
            if (call == 3)
            {
                var backfilled = Text(backfilledBody);
                backfilled.Headers.ETag = System.Net.Http.Headers.EntityTagHeaderValue.Parse(newEtag);
                return backfilled;
            }
            var notModified = new HttpResponseMessage(HttpStatusCode.NotModified);
            notModified.Headers.ETag = System.Net.Http.Headers.EntityTagHeaderValue.Parse(newEtag);
            return notModified;
        });

#pragma warning disable RS0030
        using var http = new HttpClient(handler);
#pragma warning restore RS0030
        var updates = Path.Combine(Path.GetTempPath(), "exo-etag-race-" + Guid.NewGuid().ToString("N"));
        try
        {
            var service = new AppUpdateService(http, updates, TimeProvider.System);
            var initial = await service.CheckAsync("0.1.0", ct, fresh: true);
            Assert.True(initial.UpdateAvailable);
            Assert.Null(initial.Delta);

            var delayedOldCheck = service.CheckAsync("0.1.0", ct, fresh: true);
            await heldOld304Started.Task.WaitAsync(ct);

            var backfillCheck = await service.CheckAsync("0.1.0", ct, fresh: true);
            Assert.True(backfillCheck.UpdateAvailable);
            Assert.NotNull(backfillCheck.Delta);
            Assert.Equal(Address + "download/v0.1.1/files.json", backfillCheck.Delta.ManifestUrl);
            Assert.Equal(Address + "download/v0.1.1/files.pack", backfillCheck.Delta.PackUrl);

            releaseOld304.TrySetResult();
            await delayedOldCheck;

            var third = await service.CheckAsync("0.1.0", ct, fresh: true);
            Assert.True(third.UpdateAvailable);
            Assert.NotNull(third.Delta);
            Assert.Equal(Address + "download/v0.1.1/files.json", third.Delta.ManifestUrl);
            Assert.Equal(Address + "download/v0.1.1/files.pack", third.Delta.PackUrl);

            var cachedResult = await service.CheckAsync("0.1.0", ct, fresh: false);
            Assert.NotNull(cachedResult.Delta);
            Assert.Equal(newEtag, observedIfNoneMatch[3]);
        }
        finally
        {
            try { ExoLauncher.Helpers.DeletionGate.DeleteDirectory(updates, true); } catch { }
        }
    }

    [Fact]
    public async Task FreshCheckWithoutETagReplacesTheCachedReleaseAndClearsTheOldValidator()
    {
        var ct = TestContext.Current.CancellationToken;
        const string oldEtag = "\"launcher-e2-v0.1.1-old\"";
        var checks = $",\"checks\":{{\"setup\":{{\"size\":123456,\"sha256\":\"{Hash}\"}}}}";
        var observedValidators = new List<string?>();
        var olderStarted = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var releaseOlder = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);

        var handler = new AsyncStub(async (request, token) =>
        {
            if (request.RequestUri!.AbsoluteUri != Address + "latest")
                return new HttpResponseMessage(HttpStatusCode.NotFound);

            observedValidators.Add(request.Headers.IfNoneMatch.FirstOrDefault()?.ToString());
            var call = observedValidators.Count;
            if (call == 2)
            {
                olderStarted.TrySetResult();
                await releaseOlder.Task.WaitAsync(token);
            }

            var response = Text(AddressReply(tag: call <= 2 ? "v0.1.1" : "v0.1.2", files: checks));
            if (call <= 2) response.Headers.ETag = System.Net.Http.Headers.EntityTagHeaderValue.Parse(oldEtag);
            return response;
        });

#pragma warning disable RS0030
        using var http = new HttpClient(handler);
#pragma warning restore RS0030
        var updates = Path.Combine(Path.GetTempPath(), "exo-etag-omitted-" + Guid.NewGuid().ToString("N"));
        try
        {
            var service = new AppUpdateService(http, updates, TimeProvider.System);
            Assert.Equal("0.1.1", (await service.CheckAsync("0.1.0", ct, fresh: true)).RemoteVersion);
            var older = service.CheckAsync("0.1.0", ct, fresh: true);
            await olderStarted.Task.WaitAsync(ct);

            try
            {
                Assert.Equal("0.1.2", (await service.CheckAsync("0.1.0", ct, fresh: true)).RemoteVersion);
                Assert.Equal("0.1.2", (await service.CheckAsync("0.1.0", ct)).RemoteVersion);
            }
            finally
            {
                releaseOlder.TrySetResult();
                await older;
            }

            Assert.Equal("0.1.2", (await service.CheckAsync("0.1.0", ct)).RemoteVersion);
            Assert.Equal("0.1.2", (await service.CheckAsync("0.1.0", ct, fresh: true)).RemoteVersion);
            Assert.Equal(new string?[] { null, oldEtag, oldEtag, null }, observedValidators);
        }
        finally
        {
            try { ExoLauncher.Helpers.DeletionGate.DeleteDirectory(updates, true); } catch { }
        }
    }

    private sealed class AsyncStub(Func<HttpRequestMessage, CancellationToken, Task<HttpResponseMessage>> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) =>
            respond(request, cancellationToken);
    }

    private sealed class FixedClock(DateTimeOffset now) : TimeProvider
    {
        public override DateTimeOffset GetUtcNow() => now;
    }
}
