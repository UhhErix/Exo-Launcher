using ExoLauncher.Adapters;
using ExoLauncher.Services;
using SharedApp = ExoLauncher.Adapters.SteamFamilyLibrary.SharedApp;

namespace ExoLauncher.Tests;

/// <summary>
/// The family games Steam last listed, kept per account for while Steam is closed (Exo closes it when idle: 107 of 217
/// games left the library). Ways it could fail: another account's family shows; a share Steam stopped listing stays;
/// a game's name or owners are lost on the way to disk; the file written before 3.26.0 (ids only) no longer reads;
/// a damaged file throws or invents ids or owners; a scan that started for one account writes its family under another
/// one signed in meanwhile.
/// </summary>
public sealed class SteamFamilySharesTests : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-family-" + Guid.NewGuid().ToString("N"));
    private readonly string _was = SteamFamilyShares.FilePath;

    public SteamFamilySharesTests() => SteamFamilyShares.FilePath = Path.Combine(_dir, "steam-family.json");

    private static Dictionary<string, SharedApp> Apps(params SharedApp[] apps) =>
        apps.ToDictionary(app => app.AppId, StringComparer.Ordinal);

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task ARevokedLoanCannotReturnThroughAnOldManifestAfterAnOfflineRescan(bool remembered)
    {
        const string account = "steam:111";
        var apps = Apps(new SharedApp("730", "Lent", ["200"]));
        if (remembered) Assert.True(SteamFamilyShares.Remember(account, apps, () => account));
        var kept = SteamFamilyShares.Recall(account, out var previous);
        var answer = await SteamClientIpc.QueryOwnedInBatchesAsync(["730", "999"], ids => Task.FromResult(
            SteamClientIpc.ParseOwnedOutput("""{"owned":[],"unconfirmed":[],"checked":2,"online":true}""", ids)));
        Assert.NotNull(answer);
        var live = new SteamAdapter.ClientRead(answer, Online: true);
        var revoked = SteamFamilyShares.Revocations(previous, kept, ["730"], live, null, null);
        var family = SteamFamilyLibrary.Resolve(null, live.Answer.Owned, null, true, false, kept,
            clientUnsubscribed: live.Unsubscribed);
        Assert.Empty(family.Apps);
        Assert.Equal(["730"], revoked);
        Assert.True(SteamFamilyShares.Remember(account, family.Apps, () => account, revoked));
        Assert.True(SteamFamilyShares.Remember("steam:222", apps, () => "steam:222"));
        Assert.Single(SteamFamilyShares.Recall("steam:222", out var others)!);
        Assert.Empty(others);
        var offline = SteamFamilyShares.Recall(account, out var denied);
        Assert.Empty(offline!);
        var stillDenied = SteamFamilyShares.Revocations(denied, offline, ["730"], null, null, null);
        var fields = new Dictionary<string, string> { ["LastOwner"] = "76561197960265928" };
        bool Manifest(IReadOnlySet<string> exclusions) => SteamLibraryExtras.ManifestLooksFamilyShared(
            fields, "76561197960265828", new HashSet<string> { "200" }, clientDenied: exclusions.Contains("730"));
        Assert.False(Manifest(stillDenied));
        var offlineClient = new SteamAdapter.ClientRead(answer with
        {
            Owned = new HashSet<string> { "730" }, Unsubscribed = new HashSet<string>(), Online = false,
        }, Online: false);
        Assert.False(Manifest(SteamFamilyShares.Revocations(denied, offline, ["730"], offlineClient, null, null)));
        var returned = SteamFamilyShares.Revocations(denied, offline, ["730"], live, null, new(1, apps));
        Assert.True(Manifest(returned));
        Assert.True(SteamFamilyShares.Remember(account, apps, () => account, returned));
        Assert.Single(SteamFamilyShares.Recall(account, out var now)!);
        Assert.Empty(now);
    }

    [Fact]
    public void UncheckedAndOfflineAnswersCannotClearARevocationButALiveSubscriptionCan()
    {
        var denied = new HashSet<string> { "730" };
        var answer = new SteamClientIpc.OwnedAnswer(new HashSet<string>(), ["730"], new HashSet<string>(),
            new HashSet<string>(), Online: true);
        var partial = new SteamAdapter.ClientRead(answer, Online: true);
        Assert.Equal(["730"], SteamFamilyShares.Revocations(denied, null, [], partial, null, null));
        var positive = answer with { Unchecked = [], SubscribedWithoutPurchase = new HashSet<string> { "730" } };
        Assert.Equal(["730"], SteamFamilyShares.Revocations(denied, null, [], new(positive, false), null, null));
        Assert.Empty(SteamFamilyShares.Revocations(denied, null, [], new(positive, true), null, null));
    }

    [Fact]
    public void LeavingAFamilyWhileSteamIsClosedInvalidatesOnlyUnverifiedManifestLoans()
    {
        const string account = "steam:111";
        var owned = new HashSet<string> { "620" };
        var excluded = SteamFamilyShares.Revocations(new HashSet<string>(), null, ["620", "730"],
            null, null, SteamFamilyLibrary.Shares.None, owned);
        Assert.Equal(["730"], excluded);
        Assert.True(SteamFamilyShares.Remember(account, Apps(), () => account, excluded));
        var remembered = SteamFamilyShares.Recall(account, out var denied);
        var offline = SteamFamilyShares.Revocations(denied, remembered, ["620", "730"], null, null, null, owned);
        var fields = new Dictionary<string, string> { ["LastOwner"] = "76561197960265928" };
        Assert.False(SteamLibraryExtras.ManifestLooksFamilyShared(fields, "76561197960265828",
            new HashSet<string> { "200" }, clientDenied: offline.Contains("730")));
        Assert.DoesNotContain("620", offline);
        Assert.Empty(SteamFamilyShares.Revocations(offline, remembered, ["730"], null,
            new HashSet<string> { "730" }, null, owned));
    }

    [Fact]
    public void ADisconnectedLibraryCannotBringBackAManifestLoanTheServiceRevoked()
    {
        const string scope = "steam:111";
        Assert.True(SteamFamilyShares.Remember(scope, Apps(), () => scope, inferred: new HashSet<string> { "730" }));
        var kept = SteamFamilyShares.Recall(scope, out var denied, out var inaccessible);
        Assert.Empty(kept!);
        Assert.Equal(["730"], inaccessible);
        Assert.Empty(denied);
        var now = SteamFamilyShares.Revocations(denied, kept, inaccessible, null, null, SteamFamilyLibrary.Shares.None);
        Assert.Equal(["730"], now);
        Assert.True(SteamFamilyShares.Remember(scope, Apps(), () => scope, now));
        Assert.Empty(SteamFamilyShares.Recall(scope, out var offline, out var hints)!);
        Assert.Empty(hints);
        var fields = new Dictionary<string, string> { ["LastOwner"] = "76561197960265928" };
        Assert.False(SteamLibraryExtras.ManifestLooksFamilyShared(fields, "76561197960265828",
            new HashSet<string> { "200" }, clientDenied: offline.Contains("730")));
        Assert.True(SteamFamilyShares.Remember(scope, Apps(new SharedApp("730", "Lent", ["200"])), () => scope));
        Assert.Single(SteamFamilyShares.Recall(scope, out var fresh, out var obsolete)!);
        Assert.Empty(fresh);
        Assert.Empty(obsolete);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task AnEarlierSlowGrantCannotPublishAfterANewerRevocationOrRefillTheInvalidatedCache(bool invalidate)
    {
        const string scope = "steam:111";
        const string account = "76561197960265839";
        var ct = TestContext.Current.CancellationToken;
        var reply = new TaskCompletionSource<SteamFamilyLibrary.Shares>(TaskCreationOptions.RunContinuationsAsynchronously);
        var checkedAgain = 0;
        Task<(SteamCommunityGames.OwnedGamesResult, SteamFamilyLibrary.Shares?)> Exclusion()
        {
            checkedAgain++;
            return Task.FromResult<(SteamCommunityGames.OwnedGamesResult, SteamFamilyLibrary.Shares?)>(
                (SteamCommunityGames.OwnedGamesResult.Unavailable, SteamFamilyLibrary.Shares.None));
        }
        SteamCommunityGames.InvalidateOwnedGames();
        try
        {
            var earlier = SteamCommunityGames.BeginRead(account);
            var slow = SteamCommunityGames.LoadOwnedGamesAsync(earlier, ct, async () =>
                (SteamCommunityGames.OwnedGamesResult.Unavailable,
                    await reply.Task.WaitAsync(TimeSpan.FromSeconds(5), ct)));
            Assert.False(slow.IsCompleted);
            if (invalidate) SteamCommunityGames.InvalidateOwnedGames();
            var newer = SteamCommunityGames.BeginRead(account);
            var (_, family) = await SteamCommunityGames.LoadOwnedGamesAsync(newer, ct, Exclusion);
            Assert.True(SteamFamilyShares.Remember(scope, family!.Apps, () => scope,
                new HashSet<string> { "730" }, read: newer));
            var oldApps = Apps(new SharedApp("730", "Old loan", ["200"]));
            reply.SetResult(new(1, oldApps));
            await Assert.ThrowsAsync<SteamCommunityGames.SupersededReadException>(() => slow.WaitAsync(TimeSpan.FromSeconds(5), ct));
            Assert.Throws<SteamCommunityGames.SupersededReadException>(() => SteamFamilyShares.Remember(scope, oldApps, () => scope, read: earlier));
            var cached = await SteamCommunityGames.LoadOwnedGamesAsync(SteamCommunityGames.BeginRead(account), ct, Exclusion);
            Assert.Equal(1, checkedAgain);
            Assert.Empty(cached.Family!.Apps);
            Assert.Empty(SteamFamilyShares.Recall(scope, out var denied)!);
            Assert.Equal(["730"], denied);
        }
        finally
        {
            reply.TrySetCanceled(ct);
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Fact]
    public void CancellingTheLaterManifestPassCannotUndoAResolvedRevocation()
    {
        const string scope = "steam:111";
        var old = Apps(new SharedApp("730", "Old loan", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, old, () => scope, inferred: new HashSet<string> { "620", "400" }));
        var read = SteamCommunityGames.BeginRead("76561197960265839");
        try
        {
            var resolved = SteamFamilyLibrary.Resolve(SteamFamilyLibrary.Shares.None, null, null, false, true, old);
            var revoked = new HashSet<string> { "730", "620" };
            var hints = new HashSet<string> { "620", "400" };
            SteamFamilyShares.SaveResolution(read, scope, () => scope, resolved, new HashSet<string>(), revoked, hints, null);
            SteamCommunityGames.InvalidateOwnedGames();
            Assert.Throws<SteamCommunityGames.SupersededReadException>(() =>
                SteamFamilyShares.Remember(scope, old, () => scope, inferred: hints, read: read));
            Assert.Empty(SteamFamilyShares.Recall(scope, out var denied, out var inferred)!);
            Assert.Equal(["620", "730"], denied.Order(StringComparer.Ordinal));
            Assert.Equal(["400"], inferred);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void EachAccountKeepsItsOwnFamilyListUntilSteamListsItAgain()
    {
        SteamFamilyShares.Remember("steam:111", Apps(new SharedApp("2767030", "Marvel Rivals", ["200"]), new("1245620", null, [])), () => "steam:111");
        SteamFamilyShares.Remember("steam:222", Apps(new SharedApp("730", null, [])), () => "steam:222");
        Assert.Equal(["1245620", "2767030"], SteamFamilyShares.Recall("steam:111")!.Keys.Order());
        Assert.Equal(["730"], SteamFamilyShares.Recall("steam:222")!.Keys);
        Assert.Null(SteamFamilyShares.Recall("steam:333"));

        var rivals = SteamFamilyShares.Recall("steam:111")!["2767030"];
        Assert.Equal("Marvel Rivals", rivals.Name);
        Assert.Equal(["200"], rivals.OwnerAccountIds);
        Assert.Null(SteamFamilyShares.Recall("steam:111")!["1245620"].Name);

        SteamFamilyShares.Remember("steam:111", Apps(new SharedApp("2767030", "Marvel Rivals", ["200"])), () => "steam:111");   // one share stopped
        Assert.Equal(["2767030"], SteamFamilyShares.Recall("steam:111")!.Keys);
        SteamFamilyShares.Remember("steam:111", Apps(), () => "steam:111");                                            // left the family
        Assert.Empty(SteamFamilyShares.Recall("steam:111")!);
    }

    [Fact]
    public void AFamilyIsNotKeptWhenAnotherAccountSignedInDuringTheScan()
    {
        SteamFamilyShares.Remember("steam:222", Apps(new SharedApp("730", null, [])), () => "steam:222");

        // The scan started for 111; by the time it is written, 222 is signed in.
        Assert.False(SteamFamilyShares.Remember("steam:111", Apps(new SharedApp("2767030", "Marvel Rivals", ["200"])), () => "steam:222"));
        Assert.False(SteamFamilyShares.Remember("steam:111", Apps(new SharedApp("2767030", "Marvel Rivals", ["200"])), () => null));
        Assert.False(SteamFamilyShares.Remember("steam:111", Apps(new SharedApp("2767030", "Marvel Rivals", ["200"])), () => throw new IOException()));

        Assert.Null(SteamFamilyShares.Recall("steam:111"));
        Assert.Equal(["730"], SteamFamilyShares.Recall("steam:222")!.Keys);   // 222's own list is untouched
        Assert.True(SteamFamilyShares.Remember("steam:111", Apps(new SharedApp("2767030", "Marvel Rivals", ["200"])), () => "steam:111"));
        Assert.Equal(["2767030"], SteamFamilyShares.Recall("steam:111")!.Keys);
    }

    [Fact]
    public void TheIdsOnlyFileFromBefore326StillReads()
    {
        Directory.CreateDirectory(_dir);
        File.WriteAllText(SteamFamilyShares.FilePath, """{"steam:111":["730","570"]}""");

        var kept = SteamFamilyShares.Recall("steam:111")!;

        Assert.Equal(["570", "730"], kept.Keys.Order());
        Assert.All(kept.Values, app => Assert.True(app.Name is null && app.OwnerAccountIds.Count == 0));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ASecondWriterCannotReplaceTheSharedCacheBeforeTheFirstWriterFinishes(bool discard)
    {
        const string first = "steam:111";
        const string second = "steam:222";
        var loan = Apps(new SharedApp("730", "Kept loan", ["200"]));
        Assert.True(SteamFamilyShares.Remember(first, loan, () => first));
        var path = SteamFamilyShares.FilePath;
        var prior = File.ReadAllBytes(path);
        var request = SteamCommunityGames.BeginRead("76561197960265839");
        try
        {
            using (File.Open(path + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                if (discard)
                    Assert.False(SteamFamilyShares.DiscardExcludedLoans(first, new HashSet<string> { "730" }, () => first, request));
                else Assert.False(SteamFamilyShares.Remember(second, loan, () => second, read: request));
            }
            Assert.Equal(prior, File.ReadAllBytes(path));
            Assert.True(SteamFamilyShares.Remember(second, loan, () => second, read: request));
            Assert.Equal(["730"], SteamFamilyShares.Recall(first)!.Keys);
            Assert.Equal(["730"], SteamFamilyShares.Recall(second)!.Keys);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ReplacingTheFileDuringTheFinalAccountProbeDoesNotLoseNewerAccounts(bool discard)
    {
        const string scope = "steam:111";
        var loan = Apps(new SharedApp("730", "Old name", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, loan, () => scope));
        var path = SteamFamilyShares.FilePath;
        const string other = """{"steam:222":["400"]}""";
        var probes = 0;
        string Active()
        {
            if (++probes == (discard ? 1 : 2))
            {
                File.Move(path, path + ".older");
                File.WriteAllText(path, other);
            }
            return scope;
        }
        var request = SteamCommunityGames.BeginRead("76561197960265839");
        try
        {
            if (discard)
                Assert.False(SteamFamilyShares.DiscardExcludedLoans(scope, new HashSet<string> { "730" }, Active, request));
            else Assert.False(SteamFamilyShares.Remember(scope, Apps(), Active, read: request));
            Assert.Equal(other, File.ReadAllText(path));
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AContendedFamilyRevocationSurvivesAnOfflineScanAndReachesDisk(bool holdThroughRetries)
    {
        const string first = "steam:111";
        const string second = "steam:222";
        var loan = Apps(new SharedApp("730", "Old lender", ["200"]));
        Assert.True(SteamFamilyShares.Remember(first, loan, () => first, inferred: new HashSet<string> { "620" }));
        Assert.True(SteamFamilyShares.Remember(second, loan, () => second));
        var request = SteamCommunityGames.BeginRead("76561197960265839");
        var path = SteamFamilyShares.FilePath;
        try
        {
            var kept = SteamFamilyShares.Recall(first, out var denied, out var hints);
            var revoked = SteamFamilyShares.Revocations(denied, kept, hints, null, null, SteamFamilyLibrary.Shares.None);
            var family = SteamFamilyLibrary.Resolve(SteamFamilyLibrary.Shares.None, null, null, false, true, kept);
            using (var other = File.Open(path + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                var probes = 0;
                string Active()
                {
                    if (++probes == 2 && !holdThroughRetries) other.Dispose();
                    return first;
                }
                SteamFamilyShares.SaveResolution(request, first, Active, family, denied, revoked, hints, null);
            }
            var offline = SteamFamilyShares.Recall(first, out var excluded, out var remaining);
            var resolved = SteamFamilyLibrary.Resolve(null, null, null, false, true, offline);
            Assert.Empty(resolved.Apps);
            Assert.Empty(remaining);
            Assert.True(excluded.SetEquals(["620", "730"]));
            if (holdThroughRetries)
            {
                var next = SteamCommunityGames.BeginRead("76561197960265839");
                SteamFamilyShares.SaveResolution(next, first, () => first, resolved, excluded, excluded, remaining, null);
            }
            using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllBytes(path));
            var saved = doc.RootElement.GetProperty(first);
            Assert.False(saved.TryGetProperty("730", out _));
            Assert.Equal(2, saved.GetProperty("$denied").GetArrayLength());
            Assert.Single(SteamFamilyShares.Recall(second)!);
            Assert.True(SteamFamilyShares.Remember(first, loan, () => first));
            Assert.Single(SteamFamilyShares.Recall(first)!);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public void ANewerAnswerSupersedesAPendingFamilyDenialEvenWhileTheWriterIsUnavailable(bool restored, bool retireAgain)
    {
        const string scope = "steam:111";
        var old = Apps(new SharedApp("730", "First loan", ["200"]));
        var current = restored ? Apps(new SharedApp("730", "Current loan", ["300"])) : Apps();
        Assert.True(SteamFamilyShares.Remember(scope, old, () => scope));
        var path = SteamFamilyShares.FilePath;
        var initial = SteamCommunityGames.BeginRead("76561197960265839");
        try
        {
            using (File.Open(path + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                var probes = 0;
                Assert.Throws<SteamCommunityGames.SupersededReadException>(() =>
                    SteamFamilyShares.Remember(scope, Apps(), () =>
                    {
                        if (++probes == 2) SteamCommunityGames.BeginRead("76561197960265839");
                        return scope;
                    }, new HashSet<string> { "730" }, read: initial));
                Assert.Empty(SteamFamilyShares.Recall(scope, out var denied)!);
                Assert.Equal(["730"], denied);
                var newer = SteamCommunityGames.BeginRead("76561197960265839");
                var answer = new SteamFamilyLibrary.Resolved(current, restored ? "family-service" : "none", restored);
                SteamFamilyShares.SaveResolution(newer, scope, () => scope, answer, denied,
                    new HashSet<string>(), new HashSet<string>(), null);
                if (retireAgain)
                {
                    var last = SteamCommunityGames.BeginRead("76561197960265839");
                    Assert.False(SteamFamilyShares.DiscardExcludedLoans(scope, denied, () => scope, last));
                }
            }
            var next = SteamCommunityGames.BeginRead("76561197960265839");
            var offline = SteamFamilyShares.Recall(scope, out var remaining, out var hints);
            Assert.Equal(retireAgain, remaining.Contains("730"));
            var resolved = SteamFamilyLibrary.Resolve(null, null, null, false, true, offline);
            if (restored && !retireAgain) Assert.Equal(["300"], Assert.Single(resolved.Apps).Value.OwnerAccountIds);
            else Assert.Empty(resolved.Apps);
            SteamFamilyShares.SaveResolution(next, scope, () => scope, resolved, remaining, remaining, hints, null);
            using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllBytes(path));
            var saved = doc.RootElement.GetProperty(scope);
            Assert.Equal(retireAgain, saved.TryGetProperty("$denied", out _));
            Assert.Equal(restored && !retireAgain, saved.TryGetProperty("730", out var app));
            if (restored && !retireAgain) Assert.Equal("Current loan", app.GetProperty("Name").GetString());
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AWebPurchaseRetiresAPreviousLenderWithoutACompleteFamilyAnswer(bool previousWriteBusy)
    {
        const string scope = "steam:111";
        var old = Apps(new SharedApp("730", "First loan", ["200"]), new("620", "Still lent", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, old, () => scope));
        var path = SteamFamilyShares.FilePath;
        var purchased = new HashSet<string> { "730" };
        try
        {
            using (File.Open(path + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                if (previousWriteBusy)
                {
                    var first = SteamCommunityGames.BeginRead("76561197960265839");
                    Assert.False(SteamFamilyShares.Remember(scope, Apps(old["620"]), () => scope, purchased, read: first));
                    var second = SteamCommunityGames.BeginRead("76561197960265839");
                    var current = Apps(new SharedApp("730", "Another lender", ["300"]), old["620"]);
                    Assert.False(SteamFamilyShares.Remember(scope, current, () => scope, new HashSet<string>(), read: second));
                    Assert.Equal("Another lender", SteamFamilyShares.Recall(scope)!["730"].Name);
                }
                var newer = SteamCommunityGames.BeginRead("76561197960265839");
                var recalled = SteamFamilyShares.Recall(scope, out var denied, out var hints);
                var bought = SteamFamilyLibrary.Resolve(null, null, purchased, false, true, recalled);
                Assert.Equal(["620"], bought.AppIds);
                Assert.False(bought.Remember);
                SteamFamilyShares.SaveResolution(newer, scope, () => scope, bought, denied, denied, hints, purchased);
            }
            var offline = SteamFamilyShares.Recall(scope, out var excluded, out var remaining);
            Assert.Empty(excluded);
            var resolved = SteamFamilyLibrary.Resolve(null, null, null, false, true, offline);
            Assert.Equal(["620"], resolved.AppIds);
            var retry = SteamCommunityGames.BeginRead("76561197960265839");
            SteamFamilyShares.SaveResolution(retry, scope, () => scope, resolved, excluded, excluded, remaining, null);
            using var doc = System.Text.Json.JsonDocument.Parse(File.ReadAllBytes(path));
            var saved = doc.RootElement.GetProperty(scope);
            Assert.False(saved.TryGetProperty("730", out _));
            Assert.False(saved.TryGetProperty("$denied", out _));
            Assert.Equal("Still lent", saved.GetProperty("620").GetProperty("Name").GetString());
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ALoanBoughtBeforeManifestCancellationReopensOfflineWithoutTheLender(bool missingMetadata)
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "purchase.json");
        var catalog = new SteamOwnershipCatalog(path);
        var remembered = Apps(new SharedApp("400", "Portal", ["200"]), new("620", "Portal 2", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, remembered, () => scope));
        var read = SteamCommunityGames.BeginRead("76561197960265770");
        try
        {
            var purchases = new HashSet<string> { "400" };
            var metadata = new Dictionary<string, SteamAppInfoNames.Entry>();
            if (!missingMetadata) metadata.Add("400", new("Portal", "game", SizeBytes: 7531));
            var family = SteamFamilyLibrary.Resolve(null, null, purchases, true, true, remembered);
            SteamFamilyShares.SaveResolution(read, scope, () => scope, family, new HashSet<string>(),
                new HashSet<string>(), new HashSet<string>(), purchases, catalog, metadata);
            SteamCommunityGames.InvalidateOwnedGames();
            var disk = new SteamOwnershipCatalog(path);
            var owned = Assert.Single(disk.RestoreMissing(scope, [], null));
            Assert.Equal("steam:400", owned.Id);
            Assert.True(owned.Owned && owned.CanInstall && !owned.FamilyShared);
            Assert.Null(owned.SharedBy);
            Assert.DoesNotContain("200", owned.LaunchNote);
            Assert.Equal("Portal", owned.Title);
            if (!missingMetadata) Assert.Equal(7531L, owned.SizeBytes);
            Assert.Empty(disk.RestoreMissing(SteamPlaytime.HashAccountId("43"), [], null));
            Assert.Equal(["620"], SteamFamilyShares.Recall(scope)!.Keys);
            disk.WithdrawVerification(scope, "400");
            Assert.Empty(new SteamOwnershipCatalog(path).RestoreMissing(scope, [], null));
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ABlockedPurchaseSaveRetainsThePreviousRowUntilAWriteSucceeds(bool fullAnswer)
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "locked.json");
        var remembered = Apps(new SharedApp("400", "Portal", ["200"]), new("620", "Portal 2", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, remembered, () => scope));
        var catalog = new SteamOwnershipCatalog(path);
        var read = SteamCommunityGames.BeginRead("76561197960265770");
        try
        {
            var purchases = new HashSet<string> { "400" };
            var family = SteamFamilyLibrary.Resolve(fullAnswer ? SteamFamilyLibrary.Shares.None : null,
                null, purchases, true, true, remembered);
            var revoked = fullAnswer ? new HashSet<string> { "620" } : [];
            void Save() => SteamFamilyShares.SaveResolution(read, scope, () => scope, family,
                new HashSet<string>(), revoked, new HashSet<string>(), purchases, catalog);
            using (File.Open(path + ".tmp", FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None))
            {
                Save();
                var kept = SteamFamilyShares.Recall(scope)!;
                Assert.True(kept.ContainsKey("400"));
                Assert.Equal(!fullAnswer, kept.ContainsKey("620"));
                Assert.False(Assert.Single(catalog.RestoreMissing(scope, [], null)).FamilyShared);
                Assert.Empty(new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
            }
            Save();
            Assert.DoesNotContain("400", SteamFamilyShares.Recall(scope)!.Keys);
            Assert.Equal(["400"], new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void AnOfflineScanPrefersARecordedPurchaseWhenFamilyRetirementWasInterrupted()
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var remembered = Apps(new SharedApp("400", "Portal", ["200"]), new("620", "Portal 2", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, remembered, () => scope));
        var path = Path.Combine(_dir, "recorded.json");
        var read = SteamCommunityGames.BeginRead("76561197960265770");
        try
        {
            var purchases = new HashSet<string> { "400" };
            var family = SteamFamilyLibrary.Resolve(null, null, purchases, true, true, remembered);
            var probes = 0;
            SteamFamilyShares.SaveResolution(read, scope, () => ++probes == 1 ? scope : null, family,
                new HashSet<string>(), new HashSet<string>(), new HashSet<string>(), purchases, new SteamOwnershipCatalog(path));
            Assert.Equal(2, SteamFamilyShares.Recall(scope)!.Count);
            SteamCommunityGames.InvalidateOwnedGames();
            var verified = new SteamOwnershipCatalog(path).ReadAccount(scope);
            var offline = SteamFamilyLibrary.Resolve(null, null, null, true, true, SteamFamilyShares.Recall(scope),
                priorOwnership: verified);
            Assert.Equal(["620"], offline.AppIds);
            Assert.Empty(offline.PurchasedLoans);
            var renewed = SteamFamilyLibrary.Resolve(new(1, remembered), null, null, true, true,
                SteamFamilyShares.Recall(scope), priorOwnership: verified);
            Assert.Equal(2, renewed.AppIds.Count);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ANewGrantWinsOfflineEvenIfTheLaterCatalogPruneNeverRuns(bool blockCatalog)
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "grants.json");
        var catalog = new SteamOwnershipCatalog(path);
        var rows = Apps(new SharedApp("400", "Portal", ["200"]), new("620", "Portal 2", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, rows, () => scope));
        var bought = new HashSet<string> { "400", "620" };
        var account = "76561197960265770";
        try
        {
            var purchase = SteamCommunityGames.BeginRead(account);
            SteamFamilyShares.SaveResolution(purchase, scope, () => scope,
                SteamFamilyLibrary.Resolve(null, null, bought, true, true, rows),
                new HashSet<string>(), new HashSet<string>(), new HashSet<string>(), bought, catalog);
            Assert.Empty(SteamFamilyShares.Recall(scope)!);
            var fresh = SteamCommunityGames.BeginRead(account);
            fresh.Family = new(1, Apps(rows["400"]));
            var settings = catalog.ReadAccount(scope);
            var renewed = SteamFamilyLibrary.Resolve(fresh.Family, null, null, true, true, SteamFamilyShares.Recall(scope),
                priorOwnership: settings);
            using (blockCatalog ? File.Open(path + ".tmp", FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None) : null)
            {
                SteamFamilyShares.SaveResolution(fresh, scope, () => scope, renewed, new HashSet<string>(),
                    new HashSet<string>(), new HashSet<string>(), null, catalog);
                var repeat = SteamCommunityGames.BeginRead(account);
                repeat.Family = fresh.Family;
                var again = SteamFamilyLibrary.Resolve(repeat.Family, null, null, true, true, SteamFamilyShares.Recall(scope),
                    priorOwnership: catalog.ReadAccount(scope));
                SteamFamilyShares.SaveResolution(repeat, scope, () => scope, again, new HashSet<string>(),
                    new HashSet<string>(), new HashSet<string>(), null, catalog);
            }
            SteamCommunityGames.InvalidateOwnedGames();

            var disk = new SteamOwnershipCatalog(path);
            var reopened = disk.ReadAccount(scope);
            if (!blockCatalog) Assert.Equal(["620"], reopened.Verified);
            var offline = SteamFamilyLibrary.Resolve(null, null, null, true, true,
                SteamFamilyShares.Recall(scope), priorOwnership: reopened);
            var shared = Assert.Single(offline.Apps).Value;
            Assert.Equal(["200"], shared.OwnerAccountIds);
            var names = rows.Values.ToDictionary(app => app.AppId, app => new SteamAppInfoNames.Entry(app.Name!, "game"));
            var library = SteamAccountLibrary.UninstalledOwnedGames(offline.AppIds, new HashSet<string>(), names,
                offline.AppIds, offline.AppIds, sharedBy: _ => "Sam").ToList();
            library.AddRange(disk.RestoreMissing(scope, library, null));
            Assert.Equal("Sam", Assert.Single(library, game => game.FamilyShared).SharedBy);
            Assert.Equal("steam:620", Assert.Single(library, game => !game.FamilyShared).Id);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void AManifestUpdateCannotDropTheOnlyDurableRowWhileTheCatalogIsStillBlocked()
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "busy.json");
        var catalog = new SteamOwnershipCatalog(path);
        var remembered = Apps(new SharedApp("400", "Portal", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, remembered, () => scope));
        var account = "76561197960265770";
        try
        {
            using (File.Open(path + ".tmp", FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None))
            {
                var owned = new HashSet<string> { "400" };
                var read = SteamCommunityGames.BeginRead(account);
                var purchase = SteamFamilyLibrary.Resolve(null, null, owned, true, true, remembered);
                SteamFamilyShares.SaveResolution(read, scope, () => scope, purchase, new HashSet<string>(),
                    new HashSet<string>(), new HashSet<string>(), owned, catalog);
                var next = SteamCommunityGames.BeginRead(account);
                var last = SteamFamilyShares.Recall(scope, out var denied, out var previous);
                var fallback = SteamFamilyLibrary.Resolve(null, null, null, true, true, last,
                    priorOwnership: catalog.ReadAccount(scope));
                Assert.Empty(fallback.Apps);
                var (inferred, saved) = SteamFamilyShares.SaveResolution(next, scope, () => scope, fallback,
                    denied, denied, previous, null, catalog);
                inferred.Add("620");
                Assert.True(SteamFamilyShares.Remember(scope, saved, () => scope, denied, inferred, next));
            }
            SteamCommunityGames.InvalidateOwnedGames();
            var restarted = new SteamOwnershipCatalog(path).ReadAccount(scope);
            Assert.Empty(restarted.Verified);
            var recalled = SteamFamilyShares.Recall(scope, out _, out var hints);
            Assert.Contains("620", hints);
            var offline = SteamFamilyLibrary.Resolve(null, null, null, true, true, recalled,
                priorOwnership: restarted);
            Assert.Equal(["400"], offline.AppIds);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void ABlockedRenewalKeepsThePreviousPurchaseThroughCatalogPruningUntilTheGrantIsDurable()
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "busy-grant.json");
        var catalog = new SteamOwnershipCatalog(path);
        var rows = Apps(new SharedApp("400", "Portal", ["200"]));
        var owned = new HashSet<string> { "400" };
        Assert.True(SteamFamilyShares.Remember(scope, rows, () => scope));
        var account = "76561197960265770";
        try
        {
            var purchase = SteamCommunityGames.BeginRead(account);
            SteamFamilyShares.SaveResolution(purchase, scope, () => scope,
                SteamFamilyLibrary.Resolve(null, null, owned, true, true, rows),
                new HashSet<string>(), new HashSet<string>(), new HashSet<string>(), owned, catalog);
            var current = SteamCommunityGames.BeginRead(account);
            current.Family = new(1, rows);
            var renewed = SteamFamilyLibrary.Resolve(current.Family, null, null, true, true, SteamFamilyShares.Recall(scope),
                priorOwnership: catalog.ReadAccount(scope));
            var purchases = new HashSet<string>();
            using (File.Open(SteamFamilyShares.FilePath + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                SteamFamilyShares.SaveResolution(current, scope, () => scope, renewed, new HashSet<string>(),
                    new HashSet<string>(), new HashSet<string>(), purchases, catalog);
                var proof = new SteamAdapter.LibraryEvidence(scope, purchases, null, null, FamilyGrants: rows, Request: current);
                catalog.PruneToAuthoritative(scope, purchases, proof);
                using var disk = System.Text.Json.JsonDocument.Parse(File.ReadAllBytes(SteamFamilyShares.FilePath));
                Assert.False(disk.RootElement.GetProperty(scope).TryGetProperty("400", out _));
                Assert.Equal(["400"], new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
            }
            var offline = SteamCommunityGames.BeginRead(account);
            var pending = SteamFamilyShares.Recall(scope, out var denied, out var hints);
            var answer = SteamFamilyLibrary.Resolve(null, null, null, true, true, pending,
                priorOwnership: catalog.ReadAccount(scope));
            Assert.Equal(["400"], answer.AppIds);
            SteamFamilyShares.SaveResolution(offline, scope, () => scope, answer, denied, denied, hints, null, catalog);
            using var stored = System.Text.Json.JsonDocument.Parse(File.ReadAllBytes(SteamFamilyShares.FilePath));
            Assert.True(stored.RootElement.GetProperty(scope).TryGetProperty("400", out _));
            Assert.Empty(new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void ALegacyGrantCannotReplaceAnAccountVerifiedPurchaseWithNoRetirementField()
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "legacy.json");
        var catalog = new SteamOwnershipCatalog(path);
        var owned = new HashSet<string> { "400" };
        Assert.True(SteamFamilyShares.Remember(scope, Apps(new SharedApp("400", null, ["200"])), () => scope));
        catalog.RememberVerifiedInstalled(scope, [new ExoLauncher.Models.GameEntry
        {
            Id = "steam:400", Title = "Portal", Store = ExoLauncher.Models.StoreKind.Steam,
            Installed = true, LaunchTarget = "400", SteamAppType = "game",
        }], owned);
        var disk = new SteamOwnershipCatalog(path);
        var result = SteamFamilyLibrary.Resolve(null, null, null, true, true, SteamFamilyShares.Recall(scope),
            priorOwnership: disk.ReadAccount(scope));
        Assert.Empty(result.Apps);
        Assert.Equal("Portal", Assert.Single(disk.RestoreMissing(scope, [], null)).Title);
    }

    [Fact]
    public void AManifestPurchaseSupersedesTheTaggedLoanWhenEarlyMetadataAndFamilyWritesAreUnavailable()
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "installed.json");
        var catalog = new SteamOwnershipCatalog(path);
        const long grant = 15;
        var original = Apps(new SharedApp("400", null, ["200"]) { Grant = grant });
        Assert.True(SteamFamilyShares.Remember(scope, original, () => scope));
        var owned = new HashSet<string> { "400" };
        var read = SteamCommunityGames.BeginRead("76561197960265770");
        var source = SteamFamilyShares.FilePath;
        try
        {
            using (File.Open(source + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                var result = SteamFamilyLibrary.Resolve(null, null, owned, true, true, SteamFamilyShares.Recall(scope));
                SteamFamilyShares.SaveResolution(read, scope, () => scope, result, new HashSet<string>(),
                    new HashSet<string>(), new HashSet<string>(), owned, catalog);
                Assert.Empty(catalog.ReadAccount(scope).Verified);
                var proof = new SteamAdapter.LibraryEvidence(scope, owned, null, null, WebPurchases: owned, Request: read)
                {
                    PurchasedGrants = result.PurchasedLoans.ToDictionary(app => app.AppId, app => app.Grant),
                };
                catalog.RememberVerifiedInstalled(scope, [new ExoLauncher.Models.GameEntry
                {
                    Id = "steam:400", Title = "Portal", Store = ExoLauncher.Models.StoreKind.Steam,
                    Installed = true, LaunchTarget = "400", SteamAppType = "game",
                }], owned, proof);
            }
            SteamCommunityGames.InvalidateOwnedGames();
            SteamFamilyShares.FilePath = Path.Combine(_dir, "restarted.json");
            File.Copy(source, SteamFamilyShares.FilePath);
            var disk = new SteamOwnershipCatalog(path);
            Assert.Equal(grant, disk.ReadAccount(scope).ReplacedLoans["400"]);
            var offline = SteamFamilyLibrary.Resolve(null, null, null, true, true, SteamFamilyShares.Recall(scope),
                priorOwnership: disk.ReadAccount(scope));
            Assert.Empty(offline.Apps);
            Assert.False(Assert.Single(disk.RestoreMissing(scope, [], null)).FamilyShared);
        }
        finally
        {
            SteamFamilyShares.FilePath = source;
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Fact]
    public void ARepurchaseReplacesThePendingGrantAndItsOlderOnDiskPredecessor()
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var account = "76561197960265770";
        var path = Path.Combine(_dir, "repurchase.json");
        var source = SteamFamilyShares.FilePath;
        var old = Apps(new SharedApp("400", "Portal", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, old, () => scope));
        var owned = new HashSet<string> { "400" };
        var catalog = new SteamOwnershipCatalog(path);
        try
        {
            var initial = SteamCommunityGames.BeginRead(account);
            var probes = 0;
            SteamFamilyShares.SaveResolution(initial, scope, () => ++probes == 1 ? scope : null,
                SteamFamilyLibrary.Resolve(null, null, owned, true, true, old),
                new HashSet<string>(), new HashSet<string>(), new HashSet<string>(), owned, catalog);
            using (File.Open(source + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
            {
                var renew = SteamCommunityGames.BeginRead(account);
                renew.Family = new(1, Apps(new SharedApp("400", "Portal", ["300"])));
                var loan = SteamFamilyLibrary.Resolve(renew.Family, null, null, true, true, SteamFamilyShares.Recall(scope),
                    priorOwnership: catalog.ReadAccount(scope));
                SteamFamilyShares.SaveResolution(renew, scope, () => scope, loan, new HashSet<string>(),
                    new HashSet<string>(), new HashSet<string>(), null, catalog);
                Assert.Equal(["300"], SteamFamilyShares.Recall(scope)!["400"].OwnerAccountIds);
                var repurchase = SteamCommunityGames.BeginRead(account);
                var paid = SteamFamilyLibrary.Resolve(null, null, owned, true, true, SteamFamilyShares.Recall(scope),
                    priorOwnership: catalog.ReadAccount(scope));
                SteamFamilyShares.SaveResolution(repurchase, scope, () => scope, paid, new HashSet<string>(),
                    new HashSet<string>(), new HashSet<string>(), owned, catalog);
            }
            SteamCommunityGames.InvalidateOwnedGames();
            SteamFamilyShares.FilePath = Path.Combine(_dir, "after-repurchase.json");
            File.Copy(source, SteamFamilyShares.FilePath);
            var restart = new SteamOwnershipCatalog(path);
            var remembered = SteamFamilyShares.Recall(scope);
            Assert.Equal(["200"], remembered!["400"].OwnerAccountIds);
            var offline = SteamFamilyLibrary.Resolve(null, null, null, true, true, remembered,
                priorOwnership: restart.ReadAccount(scope));
            Assert.Empty(offline.Apps);
            Assert.Empty(offline.RenewedLoans);
            Assert.Equal("Portal", Assert.Single(restart.RestoreMissing(scope, [], null)).Title);
        }
        finally
        {
            SteamFamilyShares.FilePath = source;
            SteamCommunityGames.InvalidateOwnedGames();
        }
    }

    [Fact]
    public void AMixedRenewalCannotRetireANamelessPurchaseBeforeItsManifestIsSaved()
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var account = "76561197960265770";
        var path = Path.Combine(_dir, "mixed.json");
        var catalog = new SteamOwnershipCatalog(path);
        var apps = Apps(new SharedApp("400", "Portal", ["200"]), new("620", null, ["300"]));
        Assert.True(SteamFamilyShares.Remember(scope, apps, () => scope));
        try
        {
            var old = SteamCommunityGames.BeginRead(account);
            var previous = new HashSet<string> { "400" };
            SteamFamilyShares.SaveResolution(old, scope, () => scope,
                SteamFamilyLibrary.Resolve(null, null, previous, true, true, apps),
                new HashSet<string>(), new HashSet<string>(), new HashSet<string>(), previous, catalog);
            var read = SteamCommunityGames.BeginRead(account);
            read.Family = new(1, Apps(apps["400"]));
            var paid = new HashSet<string> { "620" };
            var both = SteamFamilyLibrary.Resolve(read.Family, null, paid, true, true, SteamFamilyShares.Recall(scope),
                priorOwnership: catalog.ReadAccount(scope));
            using (File.Open(path + ".tmp", FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None))
            {
                SteamFamilyShares.SaveResolution(read, scope, () => scope, both,
                    new HashSet<string>(), new HashSet<string>(), new HashSet<string>(), paid, catalog);
                var proof = new SteamAdapter.LibraryEvidence(scope, paid, null, null, WebPurchases: paid, Request: read);
                catalog.RememberVerifiedInstalled(scope, [new ExoLauncher.Models.GameEntry
                {
                    Id = "steam:620", Title = "Portal 2", Store = ExoLauncher.Models.StoreKind.Steam,
                    Installed = true, LaunchTarget = "620", SteamAppType = "game",
                }], paid, proof);
            }
            SteamCommunityGames.InvalidateOwnedGames();
            var restart = new SteamOwnershipCatalog(path);
            var offline = SteamFamilyLibrary.Resolve(null, null, null, true, true, SteamFamilyShares.Recall(scope),
                priorOwnership: restart.ReadAccount(scope));
            Assert.Equal(["400", "620"], offline.AppIds.Order());
            Assert.Equal(["300"], offline.Apps["620"].OwnerAccountIds);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(true, false)]
    [InlineData(false, false)]
    [InlineData(true, true)]
    [InlineData(false, true)]
    public void AnOnlineClientPurchaseCannotBecomeALoanWhenTheProfileOmitsIt(bool profileAvailable, bool cachedGrant)
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var path = Path.Combine(_dir, "client-purchases.json");
        var catalog = new SteamOwnershipCatalog(path);
        var initial = Apps(new SharedApp("400", "Portal", ["200"]), new("620", "Portal 2", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, initial, () => scope));
        var read = SteamCommunityGames.BeginRead("76561197960265770");
        try
        {
            var known = SteamFamilyShares.Recall(scope, out var denied, out var hints, read);
            var paid = new HashSet<string> { "400", "730" };
            var client = new SteamAdapter.ClientRead(new(paid, [], new HashSet<string> { "620", "570" },
                new HashSet<string>(), true), true);
            read.Family = cachedGrant ? new(3, initial) : null;
            var merged = SteamAdapter.ResolveFamily(read.Family, client, profileAvailable ? new HashSet<string>() : null,
                true, known, client.Unsubscribed, catalog.ReadAccount(scope));
            Assert.Equal(["620"], merged.AppIds);
            Assert.Equal("400", Assert.Single(merged.PurchasedLoans).AppId);
            SteamFamilyShares.SaveResolution(read, scope, () => scope, merged, denied, denied, hints, paid, catalog,
                clientPurchases: paid);
            Assert.Equal(["620"], SteamFamilyShares.Recall(scope)!.Keys);
            Assert.Equal(["400"], new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void ABlockedFirstGrantFromANewSessionSurvivesAnOfflineRetry()
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var path = SteamFamilyShares.FilePath;
        Directory.CreateDirectory(_dir);
        File.WriteAllText(path, System.Text.Json.JsonSerializer.Serialize(new Dictionary<string, object>
        {
            [scope] = new Dictionary<string, object> { ["400"] = new { Name = "Previous", Owners = new[] { "200" }, Session = Guid.NewGuid() } },
        }));
        const string account = "76561197960265770";
        var read = SteamCommunityGames.BeginRead(account);
        try
        {
            var before = SteamFamilyShares.Recall(scope, out var denied, out var hints, read);
            Assert.Empty(before!);
            var grant = new SteamFamilyLibrary.Shares(1, Apps(new SharedApp("400", "Fresh game", ["300"])));
            read.Family = grant;
            var fresh = SteamFamilyLibrary.Resolve(grant, null, null, true, true, before);
            using (File.Open(path + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None))
                SteamFamilyShares.SaveResolution(read, scope, () => scope, fresh, denied, denied, hints, null);
            var retry = SteamCommunityGames.BeginRead(account);
            var pending = SteamFamilyShares.Recall(scope, out denied, out hints, retry);
            Assert.Equal(["300"], Assert.Single(pending!).Value.OwnerAccountIds);
            var offline = SteamFamilyLibrary.Resolve(null, null, null, true, true, pending);
            SteamFamilyShares.SaveResolution(retry, scope, () => scope, offline, denied, denied, hints, null);
            Assert.Contains("Fresh game", File.ReadAllText(path));
            Assert.DoesNotContain("Previous", File.ReadAllText(path));
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ABlockedRecoveryCopyCannotRestoreAPurchaseAfterDenialOrANewerLoan(bool renew)
    {
        var path = Path.Combine(_dir, "recovery.json");
        var catalog = new SteamOwnershipCatalog(path);
        var scope = SteamPlaytime.HashAccountId("42");
        var owned = new HashSet<string> { "400", "620" };
        var old = Apps(new SharedApp("400", "Portal", ["200"]) { Grant = 4 }, new("620", "Portal 2", ["200"]));
        var empty = new HashSet<string>();
        const string account = "76561197960265770";
        try
        {
            Assert.True(SteamFamilyShares.Remember(scope, old, () => scope));
            SteamFamilyShares.SaveResolution(SteamCommunityGames.BeginRead(account), scope, () => scope,
                SteamFamilyLibrary.Resolve(null, null, owned, true, true, old), empty, empty, empty, owned, catalog);
            var backup = File.ReadAllBytes(path + ".bak");
            using (File.Open(path + ".bak", FileMode.Open, FileAccess.Read, FileShare.Read))
            {
                if (renew)
                {
                    var read = SteamCommunityGames.BeginRead(account);
                    read.Family = new(8, Apps(new SharedApp("400", "Portal", ["900"])));
                    var newer = SteamFamilyLibrary.Resolve(read.Family, null, null, true, true, SteamFamilyShares.Recall(scope),
                        priorOwnership: catalog.ReadAccount(scope));
                    SteamFamilyShares.SaveResolution(read, scope, () => scope, newer, empty, empty, empty, null, catalog);
                }
                else catalog.WithdrawVerification(scope, "400");
                Assert.Equal(backup, File.ReadAllBytes(path + ".bak"));
                using var current = System.Text.Json.JsonDocument.Parse(File.ReadAllBytes(path));
                var suppressed = current.RootElement.GetProperty("games").EnumerateArray()
                    .Single(row => row.GetProperty("appId").GetString() == "400");
                Assert.False(suppressed.GetProperty("accountVerified").GetBoolean());
                Assert.True(suppressed.GetProperty("withdrawn").GetBoolean());
                File.WriteAllText(path, "{");
                Assert.Equal(["620"], new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
            }
            var reopened = new SteamOwnershipCatalog(path);
            var proof = reopened.ReadAccount(scope);
            Assert.Equal(["620"], proof.Verified);
            Assert.Equal(["400"], proof.Withdrawn);
            var family = SteamFamilyLibrary.Resolve(null, null, null, true, true, SteamFamilyShares.Recall(scope), priorOwnership: proof);
            if (renew) Assert.Equal(["900"], Assert.Single(family.Apps).Value.OwnerAccountIds);
            else Assert.Empty(family.Apps);
            File.WriteAllText(path, "{");
            var repeated = new SteamOwnershipCatalog(path).ReadAccount(scope);
            Assert.Equal(["620"], repeated.Verified);
            Assert.Equal(["400"], repeated.Withdrawn);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Theory]
    [InlineData("renew")]
    [InlineData("prune")]
    [InlineData("withdraw")]
    public void AGrantAfterRemovalStillSupersedesTheLastDurablePurchaseWhenCatalogWritesFail(string retirement)
    {
        var scope = SteamPlaytime.HashAccountId("42");
        var account = "76561197960265770";
        var path = Path.Combine(_dir, "retire-again.json");
        var catalog = new SteamOwnershipCatalog(path);
        var prior = Apps(new SharedApp("400", "Portal", ["200"]) { Grant = 4 });
        var paid = new HashSet<string> { "400" };
        var none = new HashSet<string>();
        Assert.True(SteamFamilyShares.Remember(scope, prior, () => scope));
        void Apply(SteamFamilyLibrary.Shares grants)
        {
            var read = SteamCommunityGames.BeginRead(account);
            read.Family = grants;
            var remembered = SteamFamilyShares.Recall(scope, out var denied, out var inferred);
            var resolved = SteamFamilyLibrary.Resolve(grants, null, null, true, true, remembered,
                priorOwnership: catalog.ReadAccount(scope));
            var excluded = SteamFamilyShares.Revocations(denied, remembered, [], null, null, grants);
            SteamFamilyShares.SaveResolution(read, scope, () => scope, resolved, denied, excluded, inferred, null, catalog);
        }
        try
        {
            var read = SteamCommunityGames.BeginRead(account);
            SteamFamilyShares.SaveResolution(read, scope, () => scope,
                SteamFamilyLibrary.Resolve(null, null, paid, true, true, prior), none, none, none, paid, catalog);
            Assert.Equal(4, catalog.ReadAccount(scope).ReplacedLoans["400"]);
            using (File.Open(path + ".tmp", FileMode.CreateNew, FileAccess.ReadWrite, FileShare.None))
            {
                if (retirement == "prune") catalog.PruneToAuthoritative(scope, none);
                else if (retirement == "withdraw") catalog.WithdrawVerification(scope, "400");
                else Apply(new(1, prior));
                Apply(SteamFamilyLibrary.Shares.None);
                Assert.Empty(SteamFamilyShares.Recall(scope)!);
                Assert.Empty(catalog.ReadAccount(scope).Verified);
                Apply(new(1, Apps(new SharedApp("400", "Portal", ["300"]))));
            }
            SteamCommunityGames.InvalidateOwnedGames();
            var disk = new SteamOwnershipCatalog(path);
            var proof = disk.ReadAccount(scope);
            Assert.Contains("400", proof.Verified);
            var recovered = SteamFamilyLibrary.Resolve(null, null, null, true, true, SteamFamilyShares.Recall(scope),
                priorOwnership: proof);
            Assert.Equal(["300"], Assert.Single(recovered.Apps).Value.OwnerAccountIds);
            var retry = SteamCommunityGames.BeginRead(account);
            SteamFamilyShares.SaveResolution(retry, scope, () => scope, recovered, none, none, none, null, disk);
            Assert.Empty(new SteamOwnershipCatalog(path).ReadAccount(scope).Verified);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void EarlyPurchaseProofRequiresCurrentScopeAndAConfirmedGame()
    {
        var first = SteamPlaytime.HashAccountId("42");
        var other = SteamPlaytime.HashAccountId("43");
        var path = Path.Combine(_dir, "proof.json");
        var catalog = new SteamOwnershipCatalog(path);
        var remembered = Apps(new SharedApp("400", "Portal", ["200"]), new("620", "Bonus Content", ["200"]),
            new("730", null, []), new("570", "Companion", ["200"]));
        Assert.True(SteamFamilyShares.Remember(first, remembered, () => first));
        var read = SteamCommunityGames.BeginRead("76561197960265770");
        try
        {
            var purchases = new HashSet<string> { "400", "620", "730", "570" };
            var metadata = new Dictionary<string, SteamAppInfoNames.Entry>
            {
                ["620"] = new("Bonus Content", "dlc"),
                ["570"] = new("Companion", "game", ParentAppId: "400"),
            };
            var family = SteamFamilyLibrary.Resolve(null, null, purchases, true, true, remembered);
            void Save(string scope, Func<string?> active) =>
                SteamFamilyShares.SaveResolution(read, scope, active, family, new HashSet<string>(),
                    new HashSet<string>(), new HashSet<string>(), purchases, catalog, metadata);
            Assert.Throws<SteamCommunityGames.SupersededReadException>(() => Save(first, () => other));
            Assert.Throws<SteamCommunityGames.SupersededReadException>(() => Save(other, () => other));
            Assert.Empty(catalog.ReadAccount(first).Verified);
            Assert.Empty(catalog.ReadAccount(other).Verified);
            Assert.Equal(4, SteamFamilyShares.Recall(first)!.Count);
            var old = read;
            read = SteamCommunityGames.BeginRead("76561197960265770");
            Assert.Throws<SteamCommunityGames.SupersededReadException>(() => SteamFamilyShares.SaveResolution(
                old, first, () => first, family, new HashSet<string>(), new HashSet<string>(),
                new HashSet<string>(), purchases, catalog, metadata));
            Save(first, () => first);
            Assert.Equal(["400"], new SteamOwnershipCatalog(path).ReadAccount(first).Verified);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void AContendedFamilyWriteCannotFollowASwitchOrANewerRead()
    {
        const string scope = "steam:111";
        var loan = Apps(new SharedApp("730", "Kept", ["200"]));
        Assert.True(SteamFamilyShares.Remember(scope, loan, () => scope));
        var path = SteamFamilyShares.FilePath;
        var before = File.ReadAllBytes(path);
        var request = SteamCommunityGames.BeginRead("76561197960265839");
        try
        {
            using var other = File.Open(path + ".writer.lock", FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None);
            var probes = 0;
            Assert.False(SteamFamilyShares.Remember(scope, Apps(), () => ++probes == 1 ? scope : "steam:222", read: request));
            Assert.True(probes >= 2);
            probes = 0;
            Assert.Throws<SteamCommunityGames.SupersededReadException>(() =>
                SteamFamilyShares.Remember(scope, Apps(), () =>
                {
                    if (++probes == 2) SteamCommunityGames.BeginRead("76561197960265839");
                    return scope;
                }, read: request));
            Assert.Equal(before, File.ReadAllBytes(path));
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void AnUnreadableFamilyFileCannotBeReplacedWithOnlyTheCurrentAccount()
    {
        const string first = "steam:111";
        const string second = "steam:222";
        var loan = Apps(new SharedApp("730", "Kept loan", ["200"]));
        Assert.True(SteamFamilyShares.Remember(second, loan, () => second,
            denied: new HashSet<string> { "620" }, inferred: new HashSet<string> { "400" }));
        var path = SteamFamilyShares.FilePath;
        var original = File.ReadAllBytes(path);
        using (File.Open(path, FileMode.Open, FileAccess.Read, FileShare.Delete))
            Assert.False(SteamFamilyShares.Remember(first, Apps(), () => first));
        Assert.Equal(original, File.ReadAllBytes(path));
        File.WriteAllText(path, "{");
        Assert.False(SteamFamilyShares.Remember(first, Apps(), () => first));
        Assert.Equal("{", File.ReadAllText(path));
    }

    [Fact]
    public void ExcludingALoanPreservesOtherAccountsAndRefusesAChangedSource()
    {
        const string first = "steam:111";
        const string second = "steam:222";
        var loan = Apps(new SharedApp("730", "Kept loan", ["200"]));
        Assert.True(SteamFamilyShares.Remember(first, loan, () => first));
        Assert.True(SteamFamilyShares.Remember(second, loan, () => second,
            denied: new HashSet<string> { "620" }, inferred: new HashSet<string> { "400" }));
        var read = SteamCommunityGames.BeginRead("76561197960265839");
        var path = SteamFamilyShares.FilePath;
        var changed = File.ReadAllText(path).Replace("Kept loan", "New name", StringComparison.Ordinal);
        var excluded = new HashSet<string> { "730" };
        try
        {
            Assert.False(SteamFamilyShares.DiscardExcludedLoans(first, excluded, () =>
            {
                File.WriteAllText(path, changed);
                return first;
            }, read));
            Assert.Equal(changed, File.ReadAllText(path));
            Assert.True(SteamFamilyShares.DiscardExcludedLoans(first, excluded, () => first, read));
            Assert.Empty(SteamFamilyShares.Recall(first, out var removed)!);
            Assert.Contains("730", removed);
            var other = SteamFamilyShares.Recall(second, out var denied, out var inferred);
            Assert.Equal("New name", other!["730"].Name);
            Assert.Equal(["620"], denied);
            Assert.Equal(["400"], inferred);
        }
        finally { SteamCommunityGames.InvalidateOwnedGames(); }
    }

    [Fact]
    public void ADamagedFileReadsAsNothingKept()
    {
        Directory.CreateDirectory(_dir);
        File.WriteAllText(SteamFamilyShares.FilePath, "{ not json");
        Assert.Null(SteamFamilyShares.Recall("steam:111"));
        File.WriteAllText(SteamFamilyShares.FilePath, """{"steam:111":["730","../x","12a"]}""");
        Assert.Equal(["730"], SteamFamilyShares.Recall("steam:111")!.Keys);
        File.WriteAllText(SteamFamilyShares.FilePath, """{"steam:111":{"730":{"Name":"CS2","Owners":["200","x/1",""]},"../x":{}},"steam:222":5}""");
        var kept = SteamFamilyShares.Recall("steam:111")!;
        Assert.Equal(["730"], kept.Keys);
        Assert.Equal(["200"], kept["730"].OwnerAccountIds);
        Assert.Null(SteamFamilyShares.Recall("steam:222"));
    }

    public void Dispose()
    {
        SteamFamilyShares.FilePath = _was;
        try { DeletionGate.DeleteDirectory(_dir, true); } catch (IOException) { }
    }
}
