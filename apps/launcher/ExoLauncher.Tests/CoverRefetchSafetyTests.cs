using System.Net;
using System.Runtime.InteropServices.WindowsRuntime;
using ExoLauncher.Models;
using ExoLauncher.Services;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace ExoLauncher.Tests;

/// <summary>
/// Refetching a cover (the game menu's Find cover, and Library Refresh for every game) must never leave a game with less art
/// than it had. Ways this could fail silently:
/// - the old cover is deleted first, so an offline or failed refetch wipes it (what 3.26 did);
/// - a new file that is not a real portrait replaces the old one;
/// - a cover that another game also uses is set aside with the first game's;
/// - a crash mid-refetch leaves a stash that is never put back, or deletes a good cover for a broken one;
/// - the old cover comes back beside the new one and wins;
/// and the junk filter that decides which games get art must not hide a game that happens to have a marker word in its name.
/// The refetch tests run the real RefetchComputedAsync against a stub store, in the test data folder.
/// </summary>
[Collection("CoverCacheStatics")]
public sealed class CoverRefetchSafetyTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-refetch-" + Guid.NewGuid().ToString("N"));
    private readonly List<string> _cacheFiles = [];

    public CoverRefetchSafetyTests() => Directory.CreateDirectory(_root);

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_root, true); } catch (IOException) { }
        foreach (var file in _cacheFiles) { try { DeletionGate.DeleteFile(file); } catch (IOException) { } }
    }

    private static GameEntry SteamGame(string id, string title = "Hades", string? appType = null, string? rowId = null, bool installed = true) =>
        new() { Id = rowId ?? "steam:" + id, Title = title, Store = StoreKind.Steam, LaunchTarget = id, Installed = installed, SteamAppType = appType };

    internal static Task<byte[]> Jpeg(int seed, int width = 200, int height = 300) => Image(BitmapEncoder.JpegEncoderId, seed, width, height);

    private static async Task<byte[]> Image(Guid encoderId, int? seed, int width, int height, int? detailRows = null)
    {
        var pixels = new byte[width * height * 4];
        if (seed is { } noise) new Random(noise).NextBytes(pixels.AsSpan(0, width * (detailRows ?? height) * 4));
        for (var i = 3; i < pixels.Length; i += 4) pixels[i] = 255;
        using var bitmap = SoftwareBitmap.CreateCopyFromBuffer(pixels.AsBuffer(), BitmapPixelFormat.Bgra8, width, height, BitmapAlphaMode.Ignore);
        using var output = new InMemoryRandomAccessStream();
        var encoder = await BitmapEncoder.CreateAsync(encoderId, output);
        encoder.SetSoftwareBitmap(bitmap);
        await encoder.FlushAsync();
        var bytes = new byte[output.Size];
        await output.GetInputStreamAt(0).ReadAsync(bytes.AsBuffer(), (uint)bytes.Length, InputStreamOptions.None);
        return bytes;
    }

    [Fact]
    public async Task TheRankedPortraitSurvivesVirtualUrlSelection()
    {
        var cancellation = TestContext.Current.CancellationToken;
        var data = await Image(BitmapEncoder.PngEncoderId, 40, 320, 480);
        var variants = new (byte[] Bytes, bool Better)[]
        {
            (await Jpeg(81, 680, 380), false),
            (await Jpeg(82, 160, 240), false),
            (await Image(BitmapEncoder.JpegEncoderId, null, 960, 1440), false),
            (await Jpeg(83, 480, 720), true),
            (await Jpeg(84, 320, 480), true),
        };
        Directory.CreateDirectory(CoverArtService.CacheRoot);
        foreach (var legacy in new[] { true, false })
        for (var i = 0; i < variants.Length; i++)
        {
            var id = $"83542{(legacy ? 1 : 0)}{i}";
            var game = SteamGame(id);
            var slug = legacy ? "steam_" + id : CoverArtService.CollisionSafeCacheId(game.Id);
            var jpg = Path.Combine(CoverArtService.CacheRoot, slug + ".jpg");
            var png = Path.Combine(CoverArtService.CacheRoot, slug + ".png");
            _cacheFiles.Add(jpg);
            _cacheFiles.Add(png);
            await File.WriteAllBytesAsync(png, data, cancellation);
            await File.WriteAllBytesAsync(jpg, variants[i].Bytes, cancellation);
            var expected = variants[i].Better ? jpg : png;
            Assert.True(CoverArtService.IsValidImageFile(jpg));
            Assert.Equal(expected, CoverArtService.PickBestArt([jpg, png]));
            Assert.Equal(expected, CoverArtService.TryResolveLocalFile(CoverArtService.ResolvePreferredUrl(game)));
            Assert.Equal(expected, CoverArtService.TryResolveLocalFile(CoverArtService.WithCovers([game])[0].CoverUrl));
            Assert.Equal(expected, CoverArtService.TryResolveLocalFile(CoverArtService.PreferLocalArt(png, Path.GetFileName(png))));
        }
    }
    [Fact]
    public void LegacyIconNamesAreStableForEveryUtf16CodeUnit()
    {
        for (var start = 0; start <= char.MaxValue; start += 64)
        {
            var id = string.Create(64, start, static (dst, from) =>
            {
                for (var i = 0; i < dst.Length; i++) dst[i] = (char)(from + i);
            });
            var slug = new string(id.Select(c => char.IsLetterOrDigit(c) ? c : '_').ToArray());
            Assert.Equal("icon_" + slug + ".png", GameIconArt.CacheFileName(id));
            Assert.Equal("hero_" + slug + ".jpg", CoverArtService.WideArtFileName(id));
        }
    }

    [Fact]
    public async Task AReplacementMustBeDisplayableBeforeItsBackupIsDiscarded()
    {
        var ct = TestContext.Current.CancellationToken;
        var old = await Jpeg(171);
        var portrait = await Jpeg(172, 320, 480);
        var padded = await Image(BitmapEncoder.JpegEncoderId, 173, 320, 480, 304);
        var landscape = await Jpeg(174, 800, 400);
        var plate = await Image(BitmapEncoder.PngEncoderId, 175, 160, 240);
        var previousBanner = await Jpeg(176, 800, 400);
        var previousIcon = await Image(BitmapEncoder.PngEncoderId, 177, 160, 240);
        var cases = new (string Name, byte[] Fresh, bool KeepNew)[]
        {
            ("938817.jpg", portrait, true),
            ("938817.jpg", portrait[..^2], false),
            ("938817.jpg", padded, false),
            ("938817.jpg", landscape, false),
            ("hero_steam_938817.jpg", landscape, true),
            ("hero_steam_938817.jpg", landscape[..^2], false),
            ("icon_steam_938817.png", plate, true),
            ("icon_steam_938817.png", plate[..^12], false),
        };
        foreach (var recovery in new[] { false, true })
        foreach (var (name, fresh, keepNew) in cases)
        {
            var file = Cover(name);
            var stash = file + CoverArtService.StashSuffix;
            var before = name.StartsWith("hero_", StringComparison.Ordinal) ? previousBanner
                : name.StartsWith("icon_", StringComparison.Ordinal) ? previousIcon
                : old;
            await File.WriteAllBytesAsync(stash, before, ct);
            await File.WriteAllBytesAsync(file, fresh, ct);
            var restored = recovery
                ? CoverArtService.RecoverStashedCacheFiles(_root)
                : CoverArtService.SettleStashedCacheFiles([("steam:938817", file, stash)]);
            Assert.Equal(keepNew ? 0 : 1, restored);
            Assert.False(File.Exists(stash));
            Assert.Equal(keepNew ? fresh : before, await File.ReadAllBytesAsync(file, ct));
        }
    }

    [Fact]
    public async Task ASharperSteamImageWithBannerPaddingCannotReplaceTheOnlyPortrait()
    {
        var ct = TestContext.Current.CancellationToken;
        var previous = CoverArtService.SteamRootOverride.Value;
        CoverArtService.SteamRootOverride.Value = _root;
        try
        {
            Directory.CreateDirectory(CoverArtService.CacheRoot);
            var old = await Jpeg(180);
            foreach (var detailRows in new[] { 304, 352, 480 })
            {
                var appId = "9825" + detailRows;
                var game = SteamGame(appId);
                var path = Path.Combine(CoverArtService.CacheRoot, appId + "_2x.jpg");
                _cacheFiles.Add(path);
                _cacheFiles.Add(Path.Combine(CoverArtService.CacheRoot, "quality-v1-" + appId + ".stamp"));
                _cacheFiles.Add(Path.Combine(CoverArtService.CacheRoot, "quality-v1-" + appId + ".nogain"));
                await File.WriteAllBytesAsync(path, old, ct);
                var fresh = await Image(BitmapEncoder.JpegEncoderId, detailRows, 320, 480, detailRows);
                using var store = Store(req => req.RequestUri!.Host.EndsWith("steamstatic.com", StringComparison.Ordinal)
                    ? new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(fresh) { Headers = { ContentType = new("image/jpeg") } } }
                    : new HttpResponseMessage(HttpStatusCode.NotFound));
                Assert.True(CoverArtService.NeedsPortraitQualityUpgrade(game));
                var upgraded = await CoverArtService.UpgradeCachedPortraitAsync(store, game, ct);
                Assert.Equal(detailRows == 480, upgraded);
                Assert.Equal(path, CoverArtService.TryResolveLocalFile(CoverArtService.ResolvePreferredUrl(game)));
                Assert.Equal(upgraded ? fresh : old, await File.ReadAllBytesAsync(path, ct));
            }
        }
        finally { CoverArtService.SteamRootOverride.Value = previous; }
    }

    [Fact]
    public async Task AnIconFromAnOfflineRefetchCannotDisplaceAnExistingGamePoster()
    {
        var (game, paths, old) = await GameWithOldCovers();
        var ct = TestContext.Current.CancellationToken;
        var icon = Path.Combine(CoverArtService.CacheRoot, GameIconArt.CacheFileName(game.Id));
        _cacheFiles.Add(icon);
        _cacheFiles.Add(icon + CoverArtService.StashSuffix);
        var cache = Directory.CreateDirectory(Path.Combine(_root, "appcache", "librarycache", game.LaunchTarget!));
        await File.WriteAllBytesAsync(Path.Combine(cache.FullName, "icon.jpg"), await Jpeg(40, 192, 192), ct);
        using var http = Store(_ => new HttpResponseMessage(HttpStatusCode.NotFound));
        var previous = CoverArtService.SteamRootOverride.Value;
        CoverArtService.SteamRootOverride.Value = _root;
        try
        {
            await CoverArtService.RefetchComputedAsync([game], [game], http, ct);
            Assert.True(GameIconArt.IsValidPlate(icon));
            Assert.True(File.Exists(paths[0]));
            Assert.Equal(old, await File.ReadAllBytesAsync(paths[0], ct));
            Assert.Equal(paths[0], CoverArtService.TryResolveLocalFile(CoverArtService.ResolvePreferredUrl(game)));
            Assert.Equal(paths[0], CoverArtService.TryResolveLocalFile(CoverArtService.WithCovers([game])[0].CoverUrl));
        }
        finally { CoverArtService.SteamRootOverride.Value = previous; }
    }

    [Fact]
    public async Task BatchWarmEligibilityKeepsOrderAndRechecksQualityStampsBetweenPasses()
    {
        var ct = TestContext.Current.CancellationToken;
        var games = Enumerable.Range(0, 40)
            .Select(i => SteamGame((9586330 + i).ToString(), installed: false)).ToArray();
        Directory.CreateDirectory(CoverArtService.CacheRoot);
        var small = await Jpeg(187);
        var sharp = await Jpeg(188, 600, 900);
        var cooling = new List<string>();
        for (var i = 0; i < games.Length; i++)
        {
            var id = games[i].LaunchTarget!;
            if (i % 5 == 0) continue;
            var path = Path.Combine(CoverArtService.CacheRoot, id + ".jpg");
            _cacheFiles.Add(path);
            await File.WriteAllBytesAsync(path, i % 5 == 1 ? sharp : small, ct);
            if (i % 5 < 3) continue;
            var stamp = Path.Combine(CoverArtService.CacheRoot, "quality-v1-" + id + (i % 5 == 3 ? ".stamp" : ".nogain"));
            _cacheFiles.Add(stamp);
            cooling.Add(stamp);
            await File.WriteAllTextAsync(stamp, "1", ct);
        }

        var auto = CoverArtService.ArtworkWarmIntent.Library;
        var requested = CoverArtService.ArtworkWarmIntent.UserRefetch;
        for (var pass = 0; pass < 3; pass++)
        {
            var due = games.Where((_, i) => i % 5 is 0 or 2 || pass == 1 && i % 5 >= 3).ToArray();
            foreach (var slice in new[] { games.Take(1).ToArray(), games.Take(7).ToArray(), games, games.Reverse().ToArray() })
            {
                Assert.Equal(slice.Where(due.Contains), CoverArtService.WarmCandidates(slice, auto, ct));
                Assert.Equal(slice, CoverArtService.WarmCandidates(slice, requested, ct));
            }
            foreach (var file in cooling)
                File.SetLastWriteTimeUtc(file, DateTime.UtcNow.AddDays(pass == 0 ? -31 : 0));
        }
        using var cancelled = new CancellationTokenSource();
        cancelled.Cancel();
        Assert.Throws<OperationCanceledException>(() => CoverArtService.WarmCandidates(games, auto, cancelled.Token));
    }

    [Fact]
    public void CheckingABatchOfMissingPostersDoesNotProbeEachFileNameOnDisk()
    {
        var games = Enumerable.Range(0, 128).Select(i => SteamGame((9562000 + i).ToString(), installed: false)).ToArray();
        var ct = TestContext.Current.CancellationToken;
        var intent = CoverArtService.ArtworkWarmIntent.Library;
        Assert.Equal(games, CoverArtService.WarmCandidates(games, intent, ct));
        var before = GC.GetAllocatedBytesForCurrentThread();
        var chosen = CoverArtService.WarmCandidates(games, intent, ct);
        var bytes = GC.GetAllocatedBytesForCurrentThread() - before;
        Assert.Equal(games, chosen);
        Assert.True(bytes < 512 * 1024, $"Warm selection allocated {bytes} bytes for {games.Length} games");
    }

    [Fact]
    public async Task AFailedRefetchSetupAlwaysAllowsRecoveryAndTheNextWriter()
    {
        var ct = TestContext.Current.CancellationToken;
        var (game, paths, old) = await GameWithOldCovers();
        using var http = Store(_ => throw new InvalidOperationException("No download before setup"));
        IEnumerable<GameEntry> Broken()
        {
            yield return game;
            throw new InvalidDataException("library became unavailable");
        }

        await Assert.ThrowsAsync<InvalidDataException>(() =>
            CoverArtService.RefetchComputedAsync([game, game], Broken(), http, ct));
        Assert.Equal(old, await File.ReadAllBytesAsync(paths[0], ct));
        await CoverArtService.RunSerializedArtworkOperationAsync(game.Id, () => Task.CompletedTask, ct)
            .WaitAsync(TimeSpan.FromSeconds(5), ct);
        var original = Path.Combine(_root, "detached.jpg");
        await File.WriteAllBytesAsync(original + CoverArtService.StashSuffix, old, ct);
        Assert.Equal(1, CoverArtService.RecoverStashedCacheFiles(_root));
        Assert.Equal(old, await File.ReadAllBytesAsync(original, ct));
    }

    [Fact]
    public async Task ASecondOfflineRefetchCannotOverwriteARecoverableBackupWithBrokenArt()
    {
        var ct = TestContext.Current.CancellationToken;
        var (game, paths, old) = await GameWithOldCovers();
        foreach (var path in paths.Take(2)) File.Move(path, path + CoverArtService.StashSuffix);
        await File.WriteAllBytesAsync(paths[0], [0xff, 0xd8, 0xff, 0xe0], ct);
        using var http = Store(_ => throw new HttpRequestException("offline"));
        try { await CoverArtService.RefetchComputedAsync([game], [game], http, ct); }
        catch (HttpRequestException) { }
        foreach (var path in paths.Take(2))
        {
            Assert.Equal(old, await File.ReadAllBytesAsync(path, ct));
            Assert.False(File.Exists(path + CoverArtService.StashSuffix));
        }
    }

    [Fact]
    public async Task CancellingAnOverlappingRefetchReleasesItsEarlierIdsWithoutSplittingTheQueue()
    {
        var ct = TestContext.Current.CancellationToken;
        var games = new[] { SteamGame("9561901"), SteamGame("9561902"), SteamGame("9561903") };
        using var http = Store(_ => throw new InvalidOperationException("A cancelled waiter must not fetch"));
        foreach (var blocked in new[] { 1, 2 })
        foreach (var reverse in new[] { false, true })
        {
            using var cancel = CancellationTokenSource.CreateLinkedTokenSource(ct);
            var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            Task Run(int i, Func<Task> op) => CoverArtService.RunSerializedArtworkOperationAsync(games[i].Id, op, ct);
            var owner = Run(blocked, () => release.Task);
            Task? queued = null;
            try
            {
                var all = reverse ? games.Reverse() : games;
                var waiting = CoverArtService.RefetchComputedAsync(all.Concat([games[0]]), games, http, cancel.Token);
                Assert.False(waiting.IsCompleted);
                var entered = 0;
                queued = Run(0, () => { Interlocked.Increment(ref entered); return Task.CompletedTask; });
                Assert.False(queued.IsCompleted);
                cancel.Cancel();
                await Assert.ThrowsAnyAsync<OperationCanceledException>(() => waiting.WaitAsync(TimeSpan.FromSeconds(5), ct));
                await queued.WaitAsync(TimeSpan.FromSeconds(5), ct);
                Assert.Equal(1, Volatile.Read(ref entered));
                queued = CoverArtService.RunSerializedArtworkOperationAsync(games[blocked].Id.ToUpperInvariant(), () => Task.CompletedTask, ct);
                Assert.False(queued.IsCompleted);
            }
            finally
            {
                release.TrySetResult();
                await owner.WaitAsync(TimeSpan.FromSeconds(5), ct);
                if (queued is not null) await queued.WaitAsync(TimeSpan.FromSeconds(5), ct);
            }
        }
    }

    [Fact]
    public async Task SameIdWritersNeverOverlapAndOtherIdsCanMakeProgress()
    {
        var ct = TestContext.Current.CancellationToken;
        for (var round = 0; round < 12; round++)
        {
            var active = 0;
            var finished = 0;
            var slot = "local:writer-" + round;
            var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            async Task Write()
            {
                Assert.Equal(1, Interlocked.Increment(ref active));
                try { await release.Task.WaitAsync(ct); await Task.Yield(); }
                finally { Interlocked.Decrement(ref active); }
                Interlocked.Increment(ref finished);
            }
            var first = CoverArtService.RunSerializedArtworkOperationAsync(slot, Write, ct);
            var rest = Enumerable.Range(0, 24)
                .Select(i => CoverArtService.RunSerializedArtworkOperationAsync(i % 2 == 0 ? slot : slot.ToUpperInvariant(), Write, ct))
                .ToArray();
            try
            {
                await CoverArtService.RunSerializedArtworkOperationAsync(slot + "-other", () => Task.CompletedTask, ct)
                    .WaitAsync(TimeSpan.FromSeconds(5), ct);
                Assert.Equal(1, Volatile.Read(ref active));
                Assert.Equal(0, Volatile.Read(ref finished));
            }
            finally { release.TrySetResult(); }
            await Task.WhenAll(rest.Append(first)).WaitAsync(TimeSpan.FromSeconds(10), ct);
            Assert.Equal(25, Volatile.Read(ref finished));
            Assert.Equal(0, Volatile.Read(ref active));
        }
    }

    [Fact]
    public async Task FinishedAndFailedWritersDoNotRetainEveryPastGameId()
    {
        var ids = new List<WeakReference>();
        for (var i = 0; i < 128; i++) ids.Add(await OneShot(i % 2 != 0));
        GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: true);
        Assert.All(ids, id => Assert.False(id.IsAlive));

        static async Task<WeakReference> OneShot(bool fail)
        {
            var id = "temp:" + Guid.NewGuid().ToString("N");
            try
            {
                await CoverArtService.RunSerializedArtworkOperationAsync(id,
                    () => fail ? Task.FromException(new InvalidDataException("writer failed")) : Task.CompletedTask,
                    TestContext.Current.CancellationToken);
                Assert.False(fail);
            }
            catch (InvalidDataException) when (fail) { }
            return new WeakReference(id);
        }
    }

    [Fact]
    public async Task AnUnreadableReplacementCheckRestoresEveryAffectedGame()
    {
        var ct = TestContext.Current.CancellationToken;
        var old = await Jpeg(195);
        var games = new[] { SteamGame("9561904"), SteamGame("9561905") };
        var paths = games.Select(row => Path.Combine(_root, row.LaunchTarget + ".jpg")).ToArray();
        foreach (var path in paths) await File.WriteAllBytesAsync(path, old, ct);
        var stashed = CoverArtService.StashComputedCacheFiles(_root, games, games);
        Assert.Equal(2, stashed.Count);
        Assert.Equal(2, CoverArtService.SettleStashedCacheFiles(stashed, _ => throw new IOException("unavailable")));
        foreach (var path in paths)
        {
            Assert.Equal(old, await File.ReadAllBytesAsync(path, ct));
            Assert.False(File.Exists(path + CoverArtService.StashSuffix));
        }
    }

    [Fact]
    public async Task CancellationDuringAStoreRequestRestoresAllStashesAndLeavesTheGameRetryable()
    {
        var ct = TestContext.Current.CancellationToken;
        var (game, paths, old) = await GameWithOldCovers();
        using var cancel = CancellationTokenSource.CreateLinkedTokenSource(ct);
        using var http = Store(_ =>
        {
            cancel.Cancel();
            throw new OperationCanceledException(cancel.Token);
        });
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
            CoverArtService.RefetchComputedAsync([game], [game], http, cancel.Token));
        Assert.False(CoverMissMemory.Default.Suppressed(game.Id, DateTimeOffset.UtcNow));
        foreach (var path in paths.Take(2))
        {
            Assert.Equal(old, await File.ReadAllBytesAsync(path, ct));
            Assert.False(File.Exists(path + CoverArtService.StashSuffix));
        }
        await CoverArtService.RunSerializedArtworkOperationAsync(game.Id, () => Task.CompletedTask, ct)
            .WaitAsync(TimeSpan.FromSeconds(5), ct);
    }

    [Fact]
    public async Task StartupRecoveryIgnoresNamesThatARefetchCannotStash()
    {
        var ct = TestContext.Current.CancellationToken;
        var old = await Jpeg(65);
        foreach (var name in new[] { "profile-user.jpg", "CUSTOM-cover-user.png", "title-steam-map.json", "cache.db", "hero.tmp.jpg", "~transfer.jpeg", "dots..jpg" })
        {
            var original = Path.Combine(_root, name);
            var stash = original + CoverArtService.StashSuffix;
            foreach (var existing in new[] { false, true })
            {
                if (existing) await File.WriteAllTextAsync(original, "keep", ct);
                await File.WriteAllBytesAsync(stash, old, ct);
                Assert.Equal(0, CoverArtService.RecoverStashedCacheFiles(_root));
                Assert.Equal(existing, File.Exists(original));
                if (existing) Assert.Equal("keep", await File.ReadAllTextAsync(original, ct));
                Assert.Equal(old, await File.ReadAllBytesAsync(stash, ct));
            }
        }
    }

    [Fact]
    public async Task RefetchAfterInterruptionKeepsTheLatestGoodCopyOrTheBackup()
    {
        var ct = TestContext.Current.CancellationToken;
        var game = SteamGame("9561988");
        var old = await Jpeg(72);
        var latest = await Jpeg(73);
        var path = Path.Combine(_root, game.LaunchTarget + ".jpg");
        var stash = path + CoverArtService.StashSuffix;
        foreach (var state in new[] { "none", "truncated", "valid" })
        {
            await File.WriteAllBytesAsync(stash, old, ct);
            if (state != "none") await File.WriteAllBytesAsync(path, state == "valid" ? latest : latest[..200], ct);
            var stashed = CoverArtService.StashComputedCacheFiles(_root, [game], [game]);
            Assert.Single(stashed);
            Assert.Equal(1, CoverArtService.SettleStashedCacheFiles(stashed));
            Assert.Equal(state == "valid" ? latest : old, await File.ReadAllBytesAsync(path, ct));
            Assert.False(File.Exists(stash));
        }
    }

    [Fact]
    public async Task CancellingWaitersDuringHandoffNeverSplitsOrStallsTheQueue()
    {
        var ct = TestContext.Current.CancellationToken;
        for (var mask = 0; mask < 32; mask++)
        {
            var id = "local:handoff-" + mask;
            var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            using var cancel = CancellationTokenSource.CreateLinkedTokenSource(ct);
            var entered = 0;
            var finished = 0;
            var skipped = 0;
            var owner = CoverArtService.RunSerializedArtworkOperationAsync(id, () => release.Task, ct);
            async Task Write()
            {
                Assert.Equal(1, Interlocked.Increment(ref entered));
                await Task.Yield();
                Interlocked.Increment(ref finished);
                Assert.Equal(0, Interlocked.Decrement(ref entered));
            }
            async Task Wait(int index)
            {
                var cancellable = (mask & (1 << index)) != 0;
                try
                {
                    await CoverArtService.RunSerializedArtworkOperationAsync(
                        index % 2 == 0 ? id : id.ToUpperInvariant(), Write, cancellable ? cancel.Token : ct);
                }
                catch (OperationCanceledException) when (cancellable && cancel.IsCancellationRequested)
                {
                    Interlocked.Increment(ref skipped);
                }
            }
            var writers = Enumerable.Range(0, 5).Select(Wait).ToArray();
            var cancelling = cancel.CancelAsync();
            release.SetResult();
            var last = CoverArtService.RunSerializedArtworkOperationAsync(id, Write, ct);
            await Task.WhenAll([owner, cancelling, last, .. writers]).WaitAsync(TimeSpan.FromSeconds(5), ct);
            Assert.Equal(0, Volatile.Read(ref entered));
            Assert.Equal(6, Volatile.Read(ref finished) + Volatile.Read(ref skipped));
        }
    }

    [Theory]
    [InlineData("community", 1, 0)]
    [InlineData("store", 1, 1)]
    [InlineData("short", 2, 1)]
    public async Task SteamSearchFallbacksChooseTheFirstRealMatchAndVerifyItsPosterOnce(string stage, int expectedCommunity, int expectedStore)
    {
        var ct = TestContext.Current.CancellationToken;
        var suffix = new string(Guid.NewGuid().ToByteArray().Select(b => (char)('a' + b % 26)).ToArray());
        var title = "Zzyq " + suffix + " Memory Run";
        var game = new GameEntry { Id = "local:art-" + suffix, Store = StoreKind.Local, Title = title, Installed = true };
        var id = Random.Shared.Next(8400000, 8900000).ToString();
        var poster = await Jpeg(113, 400, 600);
        var slug = Path.Combine(CoverArtService.CacheRoot, CoverArtService.CollisionSafeCacheId(game.Id) + ".jpg");
        _cacheFiles.Add(slug);
        foreach (var template in CoverNames) _cacheFiles.Add(Path.Combine(CoverArtService.CacheRoot, string.Format(template, id)));
        var community = 0;
        var store = 0;
        var attempted = new List<string>();
        using var http = Store(request =>
        {
            var uri = request.RequestUri!;
            if (uri.Host == "steamcommunity.com")
            {
                community++;
                var hit = stage == "community" || (stage == "short" && community == 2);
                var reply = hit
                    ? $"[{{\"appid\":9999001,\"name\":\"{title} Soundtrack\"}},{{\"appid\":\"{id}\",\"name\":\"{title}\"}},{{\"appid\":9999002,\"name\":\"{title}\"}}]"
                    : "[]";
                return new(HttpStatusCode.OK) { Content = new StringContent(reply) };
            }
            if (uri.Host == "store.steampowered.com")
            {
                store++;
                var reply = stage == "store"
                    ? $"{{\"items\":[{{\"id\":9999001,\"name\":\"{title}\",\"type\":\"package\"}},{{\"id\":{id},\"name\":\"{title}\",\"type\":\"app\"}}]}}"
                    : "{\"items\":[]}";
                return new(HttpStatusCode.OK) { Content = new StringContent(reply) };
            }
            if (uri.AbsolutePath.Contains("library_600x900", StringComparison.Ordinal))
            {
                attempted.Add(uri.AbsolutePath);
                if (uri.AbsolutePath.Contains("/apps/" + id + "/", StringComparison.Ordinal))
                    return new(HttpStatusCode.OK) { Content = new ByteArrayContent(poster) };
            }
            return new(HttpStatusCode.NotFound);
        });

        Assert.True(await CoverArtService.WarmOneAsync(http, game, CoverArtService.ArtworkWarmIntent.Library, ct));
        Assert.Equal(expectedCommunity, community);
        Assert.Equal(expectedStore, store);
        Assert.Contains("/apps/" + id + "/", Assert.Single(attempted));
        Assert.Equal(poster, await File.ReadAllBytesAsync(slug, ct));
    }

    private const string PosterUrl = "https://cdn.cloudflare.steamstatic.com/steam/apps/1145360/library_600x900.jpg";

    private sealed class ProbeStream(byte[] body, Action? onRead = null) : MemoryStream(body)
    {
        public override bool CanSeek => false;
        public int Consumed { get; private set; }

        public override async ValueTask<int> ReadAsync(Memory<byte> buffer, CancellationToken cancellationToken = default)
        {
            onRead?.Invoke();
            var read = await base.ReadAsync(buffer, cancellationToken);
            Consumed += read;
            return read;
        }
    }

    [Fact]
    public async Task ArtworkOutsideTheDeclaredSizeRangeNeverOpensItsBodyOrCreatesAStagingFolder()
    {
        foreach (var length in new[] { 0, 870, CoverArtService.MinCoverBytes - 1, 102401 })
        {
            var stream = new ProbeStream(new byte[length]);
            using var http = Store(_ => new HttpResponseMessage(HttpStatusCode.OK)
                { Content = new StreamContent(stream) { Headers = { ContentLength = length } } });
            var parent = Path.Combine(_root, "no-download");
            Assert.False(await CoverArtService.DownloadValidatedImageAsync(http, PosterUrl,
                Path.Combine(parent, "image.jpg"), CoverArtService.MinCoverBytes, 102400, TestContext.Current.CancellationToken));
            Assert.Equal(0, stream.Consumed);
            Assert.False(Directory.Exists(parent));
        }
    }

    [Fact]
    public async Task StreamedArtMustFitTheBudgetAndMatchAnyDeclaredLengthBeforeReplacingAnImage()
    {
        var ct = TestContext.Current.CancellationToken;
        var prior = await Jpeg(125);
        var next = await Jpeg(126, 400, 600);
        var path = Cover("download.jpg");
        foreach (var delta in new[] { -1, 0, 1 })
        foreach (var declared in new int?[] { null, next.Length - 1, next.Length, next.Length + 1 })
        {
            await File.WriteAllBytesAsync(path, prior, ct);
            var stream = new ProbeStream(next);
            var limit = next.Length + delta;
            using var http = Store(_ => new HttpResponseMessage(HttpStatusCode.OK)
                { Content = new StreamContent(stream) { Headers = { ContentLength = declared } } });
            var accepted = delta >= 0 && (declared is null || declared == next.Length);
            Assert.Equal(accepted, await CoverArtService.DownloadValidatedImageAsync(
                http, PosterUrl, path, CoverArtService.MinCoverBytes, limit, ct));
            Assert.Equal(accepted ? next : prior, await File.ReadAllBytesAsync(path, ct));
            Assert.InRange(stream.Consumed, 0, limit + 1);
            Assert.Empty(Directory.EnumerateFiles(_root, "*.tmp.*"));
        }
    }

    [Fact]
    public async Task AnUnannouncedBodyStopsAtTheFirstBytePastTheLimit()
    {
        var stream = new ProbeStream(new byte[128 * 1024]);
        using var http = Store(_ => new HttpResponseMessage(HttpStatusCode.OK) { Content = new StreamContent(stream) });
        var path = Cover("oversized.jpg");
        Assert.False(await CoverArtService.DownloadValidatedImageAsync(http, PosterUrl, path, 0, 8000, TestContext.Current.CancellationToken));
        Assert.InRange(stream.Consumed, 1, 8001);
        Assert.False(File.Exists(path));
        Assert.Empty(Directory.EnumerateFiles(_root, "*.tmp.*"));
    }

    [Fact]
    public async Task AnInterruptedBodyCannotLeaveAPartialPosterOrAFalseMiss()
    {
        var ct = TestContext.Current.CancellationToken;
        var prior = await Jpeg(127);
        var path = Cover("interrupted.jpg");
        await File.WriteAllBytesAsync(path, prior, ct);
        foreach (var failure in new[] { "cancel", "timeout", "io" })
        {
            using var cancel = CancellationTokenSource.CreateLinkedTokenSource(ct);
            var flag = new CoverNetworkWatch.WarmFlag();
            CoverNetworkWatch.Current.Value = flag;
            var stream = new ProbeStream(prior, () =>
            {
                if (failure == "io") throw new IOException("stream reset");
                if (failure == "cancel") cancel.Cancel();
                throw new OperationCanceledException(cancel.Token);
            });
            using var http = Store(_ => new HttpResponseMessage(HttpStatusCode.OK) { Content = new StreamContent(stream) });
            Task<bool> Get() => CoverArtService.DownloadValidatedImageAsync(http, PosterUrl, path, 0, 102400, cancel.Token);
            if (failure == "cancel") await Assert.ThrowsAnyAsync<OperationCanceledException>(Get);
            else
            {
                if (failure == "io") await Assert.ThrowsAsync<IOException>(Get);
                else Assert.False(await Get());
                Assert.True(flag.Failed);
            }
            Assert.Equal(prior, await File.ReadAllBytesAsync(path, ct));
            Assert.Empty(Directory.EnumerateFiles(_root, "*.tmp.*"));
        }
    }

    private async Task<(bool Changed, bool Miss)> WarmSteam(GameEntry game, Func<HttpRequestMessage, HttpResponseMessage> respond)
    {
        var root = CoverArtService.SteamRootOverride.Value;
        CoverArtService.SteamRootOverride.Value = _root;
        CoverMissMemory.Default.Forget(game.Id);
        if (game.Store == StoreKind.Steam)
            foreach (var name in CoverNames)
                _cacheFiles.Add(Path.Combine(CoverArtService.CacheRoot, string.Format(name, game.LaunchTarget)));
        _cacheFiles.Add(Path.Combine(CoverArtService.CacheRoot, CoverArtService.WideArtFileName(game.Id)));
        _cacheFiles.Add(Path.Combine(CoverArtService.CacheRoot, GameIconArt.CacheFileName(game.Id)));
        try
        {
            using var http = ExoHttp.Create(TimeSpan.FromSeconds(5), new CoverNetworkWatch(new StubHandler(respond)));
            var changed = await CoverArtService.WarmOneAsync(http, game, CoverArtService.ArtworkWarmIntent.Library, TestContext.Current.CancellationToken);
            return (changed, CoverMissMemory.Default.Suppressed(game.Id, DateTimeOffset.UtcNow));
        }
        finally
        {
            CoverMissMemory.Default.Forget(game.Id);
            CoverArtService.SteamRootOverride.Value = root;
        }
    }

    private static HttpResponseMessage SteamItems(params object[] items) => new(HttpStatusCode.OK)
    {
        Content = new StringContent(System.Text.Json.JsonSerializer.Serialize(new { response = new { store_items = items } })),
    };

    [Theory]
    [InlineData("missing")]
    [InlineData("noitems")]
    [InlineData("empty")]
    [InlineData("listed")]
    public async Task SuccessfulItemAnswersAreReusedForOneWarmOnly(string result)
    {
        var game = SteamGame(Random.Shared.Next(9100000, 9200000).ToString(), "Zzyq Asset Lookup");
        var requests = 0;
        for (var pass = 1; pass <= 2; pass++)
        {
            var (changed, missed) = await WarmSteam(game, request =>
            {
                if (request.RequestUri!.Host != "api.steampowered.com") return new(HttpStatusCode.NotFound);
                requests++;
                return result switch
                {
                    "missing" => new(HttpStatusCode.NotFound),
                    "noitems" => SteamItems(),
                    "empty" => SteamItems(new { id = int.Parse(game.LaunchTarget!), assets = new { } }),
                    _ => SteamItems(new
                    {
                        appid = game.LaunchTarget,
                        assets = new { asset_url_format = "steam/apps/" + game.LaunchTarget + "/${FILENAME}", library_capsule_2x = "hash/library_capsule.jpg" },
                    }),
                };
            });
            Assert.False(changed);
            Assert.True(missed);
            Assert.Null(CoverArtService.ProvisionalSteamPosterUrl(game));
            Assert.Equal(pass, requests);
        }
    }

    [Theory]
    [InlineData("json")]
    [InlineData("envelope")]
    [InlineData("appid")]
    [InlineData("id")]
    [InlineData("type")]
    [InlineData("path")]
    [InlineData("error")]
    [InlineData("ambiguous")]
    public async Task AnUnrelatedOrUnreadableStoreItemCanNeitherSupplyArtworkNorSuppressARetry(string mismatch)
    {
        var game = SteamGame(Random.Shared.Next(9200000, 9300000).ToString(), "Zzyq Mixed Result");
        var assets = new { asset_url_format = "steam/apps/1111/${FILENAME}", library_capsule = "foreign/library_capsule.jpg", library_hero = "foreign/hero.jpg" };
        var foreign = 0;
        var (_, miss) = await WarmSteam(game, request =>
        {
            var uri = request.RequestUri!;
            if (uri.AbsolutePath.Contains("/foreign/", StringComparison.Ordinal)) Interlocked.Increment(ref foreign);
            if (uri.Host != "api.steampowered.com") return new(HttpStatusCode.NotFound);
            return mismatch switch
            {
                "json" => new(HttpStatusCode.OK) { Content = new StringContent("{") },
                "envelope" => new(HttpStatusCode.OK) { Content = new StringContent("{}") },
                "appid" => SteamItems(new { appid = 1111, assets }),
                "id" => SteamItems(new { appid = game.LaunchTarget, id = "1111", assets }),
                "type" => SteamItems(new { item_type = 1, id = game.LaunchTarget, assets }),
                "path" => SteamItems(new { appid = game.LaunchTarget, assets }),
                "error" => SteamItems(new { appid = game.LaunchTarget, success = 2 }),
                _ => SteamItems(new { assets }, new { assets }),
            };
        });
        Assert.Equal(0, foreign);
        Assert.False(miss);
    }

    [Fact]
    public async Task ItemSelectionSkipsConflictingIdentitiesAndKeepsTheRequestedGame()
    {
        var game = SteamGame(Random.Shared.Next(9300000, 9400000).ToString(), "Zzyq Second Result");
        var wrong = 0;
        var expected = 0;
        var api = 0;
        await WarmSteam(game, request =>
        {
            var uri = request.RequestUri!;
            if (uri.AbsolutePath.Contains("/foreign/", StringComparison.Ordinal)) wrong++;
            if (uri.AbsolutePath.Contains("/correct/", StringComparison.Ordinal)) expected++;
            if (uri.Host != "api.steampowered.com") return new(HttpStatusCode.NotFound);
            api++;
            return SteamItems(
                new { appid = 1111, assets = new { asset_url_format = "steam/apps/1111/${FILENAME}", library_capsule = "foreign/library_capsule.jpg" } },
                new { appid = game.LaunchTarget, assets = new { asset_url_format = "steam/apps/" + game.LaunchTarget + "/${FILENAME}", library_capsule = "correct/library_capsule.jpg" } });
        });
        Assert.Equal(0, wrong);
        Assert.True(expected > 0);
        Assert.Equal(1, api);
    }

    [Fact]
    public async Task TransientMetadataFailureStillAllowsTheNextStageToFindTheBanner()
    {
        var game = SteamGame(Random.Shared.Next(9400000, 9500000).ToString(), "Zzyq Retry Result");
        var banner = await Jpeg(159, 1100, 520);
        var api = 0;
        var (changed, miss) = await WarmSteam(game, request =>
        {
            var uri = request.RequestUri!;
            if (uri.AbsolutePath.EndsWith("/found/library_hero_2x.jpg", StringComparison.Ordinal))
                return new(HttpStatusCode.OK) { Content = new ByteArrayContent(banner) };
            if (uri.Host != "api.steampowered.com") return new(HttpStatusCode.NotFound);
            if (++api == 1) return new(HttpStatusCode.ServiceUnavailable);
            return SteamItems(new { assets = new { asset_url_format = "steam/apps/" + game.LaunchTarget + "/${FILENAME}", library_hero_2x = "found/library_hero_2x.jpg" } });
        });
        Assert.True(changed);
        Assert.False(miss);
        Assert.Equal(2, api);
        Assert.Equal(banner, await File.ReadAllBytesAsync(
            Path.Combine(CoverArtService.CacheRoot, CoverArtService.WideArtFileName(game.Id)), TestContext.Current.CancellationToken));
    }

    [Theory]
    [InlineData("declared")]
    [InlineData("unknown")]
    [InlineData("reset")]
    [InlineData("truncated")]
    public async Task OversizedOrInterruptedMetadataCannotPublishOrSuppressArtwork(string mode)
    {
        var game = SteamGame(Random.Shared.Next(9500000, 9600000).ToString(), "Zzyq Interrupted");
        const int max = 1024 * 1024;
        var streams = new List<ProbeStream>();
        var (_, miss) = await WarmSteam(game, request =>
        {
            if (request.RequestUri!.Host != "api.steampowered.com") return new(HttpStatusCode.NotFound);
            byte[] json = "{\"response\":{\"store_items\":[]}}"u8.ToArray();
            var body = mode is "declared" or "unknown" ? Enumerable.Repeat((byte)' ', max + 256).Concat(json).ToArray() : json;
            var stream = new ProbeStream(body, mode == "reset" ? () => throw new IOException("interrupted") : null);
            streams.Add(stream);
            var content = new StreamContent(stream);
            if (mode == "declared") content.Headers.ContentLength = body.Length;
            if (mode == "truncated") content.Headers.ContentLength = body.Length + 10;
            return new(HttpStatusCode.OK) { Content = content };
        });
        Assert.False(miss);
        Assert.NotEmpty(streams);
        Assert.All(streams, s => Assert.InRange(s.Consumed, 0, mode == "declared" ? 0 : max + 1));
    }

    [Theory]
    [InlineData("absent", false)]
    [InlineData("shared", false)]
    [InlineData("placeholder", false)]
    [InlineData("wide", true)]
    [InlineData("padded", true)]
    [InlineData("truncated", true)]
    [InlineData("classic", true)]
    [InlineData("mirror", true)]
    [InlineData("both", true)]
    public async Task SteamPostersTryEachUrlOnceAndContinuePastNonPortraits(string mode, bool found)
    {
        var game = SteamGame(Random.Shared.Next(9600000, 9700000).ToString(), "Zzyq Fallback");
        var small = await Jpeg(401);
        var large = await Jpeg(402, 400, 600);
        var bad = mode switch
        {
            "wide" or "mirror" => await Jpeg(403, 600, 300),
            "padded" => await Image(BitmapEncoder.JpegEncoderId, 404, 320, 480, 304),
            "truncated" => small[..(small.Length / 2)],
            _ => new byte[870],
        };
        var seen = new List<string>();
        static HttpResponseMessage ImageBytes(byte[] data) => new(HttpStatusCode.OK) { Content = new ByteArrayContent(data) };
        var (changed, miss) = await WarmSteam(game, request =>
        {
            var uri = request.RequestUri!;
            var path = uri.AbsolutePath;
            if (uri.Host == "api.steampowered.com")
            {
                var shared = mode == "shared";
                return SteamItems(new
                {
                    appid = game.LaunchTarget,
                    assets = new
                    {
                        asset_url_format = "steam/apps/" + game.LaunchTarget + "/${FILENAME}",
                        library_capsule_2x = shared ? "library_600x900_2x.jpg" : "hash/hi.jpg",
                        library_capsule = shared ? "library_600x900_2x.jpg" : "hash/lo.jpg",
                    },
                });
            }
            if (path.Contains("library_600x900", StringComparison.Ordinal) || path.Contains("/hash/", StringComparison.Ordinal))
                lock (seen) seen.Add(uri.AbsoluteUri);
            if (path.EndsWith("/hash/hi.jpg", StringComparison.Ordinal))
            {
                if (mode == "both") return ImageBytes(large);
                if (mode is "wide" or "padded" or "truncated" or "placeholder") return ImageBytes(bad);
            }
            if (path.EndsWith("/hash/lo.jpg", StringComparison.Ordinal) && mode is "wide" or "padded" or "truncated")
                return ImageBytes(small);
            if (path.EndsWith("library_600x900_2x.jpg", StringComparison.Ordinal))
            {
                if (mode is "both" or "classic") return ImageBytes(small);
                if (mode == "mirror" && uri.Host == "shared.cloudflare.steamstatic.com") return ImageBytes(bad);
                if (mode == "mirror" && uri.Host == "shared.akamai.steamstatic.com") return ImageBytes(small);
            }
            return new(HttpStatusCode.NotFound);
        });
        Assert.Equal(found, changed);
        Assert.Equal(!found, miss);
        Assert.NotEmpty(seen);
        Assert.Equal(seen.Count, seen.Distinct(StringComparer.Ordinal).Count());
        var path = CoverArtService.TryResolveLocalFile(CoverArtService.ResolvePreferredUrl(game));
        if (found)
        {
            Assert.NotNull(path);
            Assert.Equal(mode == "both" ? large : small, await File.ReadAllBytesAsync(path, TestContext.Current.CancellationToken));
        }
        else Assert.Null(path);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task SteamTitleVerificationRequiresAPortraitAndDoesNotRequestTheSameBannerTwice(bool hasCapsule)
    {
        var suffix = Guid.NewGuid().ToString("N");
        var title = "Zzyq " + new string(suffix.Select(c => (char)('a' + c % 26)).ToArray());
        var game = new GameEntry { Id = "local:search-" + suffix, Title = title, Store = StoreKind.Local, Installed = true };
        var id = Random.Shared.Next(9700000, 9800000).ToString();
        var wide = await Jpeg(411, 640, 320);
        var poster = await Jpeg(412);
        var classic = 0;
        foreach (var template in CoverNames) _cacheFiles.Add(Path.Combine(CoverArtService.CacheRoot, string.Format(template, id)));
        _cacheFiles.Add(Path.Combine(CoverArtService.CacheRoot, CoverArtService.CollisionSafeCacheId(game.Id) + ".jpg"));
        var (changed, miss) = await WarmSteam(game, request =>
        {
            var uri = request.RequestUri!;
            if (uri.Host == "steamcommunity.com")
                return new(HttpStatusCode.OK) { Content = new StringContent($"[{{\"appid\":{id},\"name\":\"{title}\"}}]") };
            if (uri.Host == "api.steampowered.com")
                return SteamItems(new { appid = id, assets = new { asset_url_format = "steam/apps/" + id + "/${FILENAME}", library_capsule = "hash/box.jpg" } });
            if (uri.AbsoluteUri == CoverArtService.SteamPortraitCdnUrl(id))
            {
                classic++;
                return new(HttpStatusCode.OK) { Content = new ByteArrayContent(wide) };
            }
            if (hasCapsule && uri.AbsolutePath.EndsWith("/hash/box.jpg", StringComparison.Ordinal))
                return new(HttpStatusCode.OK) { Content = new ByteArrayContent(poster) };
            return new(HttpStatusCode.NotFound);
        });
        Assert.Equal(1, classic);
        Assert.Equal(hasCapsule, changed);
        Assert.Equal(!hasCapsule, miss);
        Assert.Equal(hasCapsule, CoverArtService.TryResolveLocalFile(CoverArtService.ResolvePreferredUrl(game)) is not null);
    }

    [Fact]
    public async Task AFlatBottomOnlyCountsWhenItReachesTheFullQuarterOfTheJpeg()
    {
        foreach (var rows in new[] { 128, 160, 192, 224 })
        for (var extra = -2; extra <= 2; extra++)
        {
            var height = (4 * rows + 2) / 3 + extra;
            var path = Cover($"edge-{rows}-{height}.jpg");
            var image = await Image(BitmapEncoder.JpegEncoderId, 42, 160, height, rows);
            await File.WriteAllBytesAsync(path, image, TestContext.Current.CancellationToken);
            Assert.Equal(4 * (height - rows) >= height, CoverArtService.IsBannerFillPortrait(path));
        }
    }

    [Fact]
    public async Task ReplacingAJpegWithTheSameByteCountRefreshesTheBannerVerdict()
    {
        var cancellation = TestContext.Current.CancellationToken;
        var art = await Jpeg(54, 160, 241);
        var flat = await Image(BitmapEncoder.JpegEncoderId, null, 160, 241);
        var padding = art.Length - flat.Length;
        Assert.InRange(padding, 4, ushort.MaxValue);
        var comment = new byte[padding];
        comment[0] = 0xff;
        comment[1] = 0xfe;
        System.Buffers.Binary.BinaryPrimitives.WriteUInt16BigEndian(comment.AsSpan(2), (ushort)(padding - 2));
        flat = [.. flat.AsSpan(0, 2), .. comment, .. flat.AsSpan(2)];
        Assert.Equal(art.Length, flat.Length);

        foreach (var ext in new[] { ".jpg", ".JPEG" })
        {
            var path = Cover("replacement" + ext);
            var time = new DateTime(2026, 12, 15, 1, 0, 0, DateTimeKind.Utc);
            foreach (var banner in new[] { true, false, true, false })
            {
                await File.WriteAllBytesAsync(path, banner ? flat : art, cancellation);
                File.SetLastWriteTimeUtc(path, time);
                Assert.Equal(banner, CoverArtService.IsBannerFillPortrait(path));
                Assert.Equal(banner, CoverArtService.IsBannerFillPortrait(path));
                time = time.AddSeconds(2);
            }
        }

        var game = SteamGame("726381");
        var installed = Cover("726381.jpg");
        var stamp = new DateTime(2026, 12, 15, 2, 0, 0, DateTimeKind.Utc);
        await File.WriteAllBytesAsync(installed, flat, cancellation);
        File.SetLastWriteTimeUtc(installed, stamp);
        Assert.True(CoverArtService.IsBannerFillPortrait(installed));
        var stash = CoverArtService.StashComputedCacheFiles(_root, [game], [game]);
        Assert.Single(stash);
        await File.WriteAllBytesAsync(installed, art, cancellation);
        File.SetLastWriteTimeUtc(installed, stamp);
        Assert.False(CoverArtService.IsBannerFillPortrait(installed));
        Assert.Equal(0, CoverArtService.SettleStashedCacheFiles(stash));
        Assert.Equal(art, await File.ReadAllBytesAsync(installed, cancellation));
    }

    private string Cover(string name) => Path.Combine(_root, name);

    // ---- the stash, on its own ----

    [Fact]
    public async Task ARefetchThatFindsNothingPutsTheOldCoverBack()
    {
        var old = await Jpeg(1);
        await File.WriteAllBytesAsync(Cover("1145360.jpg"), old, TestContext.Current.CancellationToken);
        var game = SteamGame("1145360");

        var stashed = CoverArtService.StashComputedCacheFiles(_root, [game], [game]);
        Assert.Single(stashed);
        Assert.False(File.Exists(Cover("1145360.jpg"))); // set aside while the refetch looks

        var restored = CoverArtService.SettleStashedCacheFiles(stashed);

        Assert.Equal(1, restored);
        Assert.Equal(old, await File.ReadAllBytesAsync(Cover("1145360.jpg"), TestContext.Current.CancellationToken));
        Assert.Empty(Directory.GetFiles(_root, "*" + CoverArtService.StashSuffix));
    }

    [Fact]
    public async Task AProvenNewCoverReplacesTheOldOne()
    {
        await File.WriteAllBytesAsync(Cover("1145360.jpg"), await Jpeg(1), TestContext.Current.CancellationToken);
        var game = SteamGame("1145360");
        var stashed = CoverArtService.StashComputedCacheFiles(_root, [game], [game]);

        var fresh = await Jpeg(2);
        await File.WriteAllBytesAsync(Cover("1145360.jpg"), fresh, TestContext.Current.CancellationToken);
        var restored = CoverArtService.SettleStashedCacheFiles(stashed);

        Assert.Equal(0, restored);
        Assert.Equal(fresh, await File.ReadAllBytesAsync(Cover("1145360.jpg"), TestContext.Current.CancellationToken));
        Assert.Empty(Directory.GetFiles(_root, "*" + CoverArtService.StashSuffix));
    }

    [Fact]
    public async Task ANewFileThatIsNotARealPortraitDoesNotReplaceTheOldCover()
    {
        var old = await Jpeg(1);
        await File.WriteAllBytesAsync(Cover("1145360.jpg"), old, TestContext.Current.CancellationToken);
        var game = SteamGame("1145360");
        var stashed = CoverArtService.StashComputedCacheFiles(_root, [game], [game]);

        await File.WriteAllBytesAsync(Cover("1145360.jpg"), new byte[20_000], TestContext.Current.CancellationToken); // a broken download
        CoverArtService.SettleStashedCacheFiles(stashed);

        Assert.Equal(old, await File.ReadAllBytesAsync(Cover("1145360.jpg"), TestContext.Current.CancellationToken));
    }

    [Fact]
    public async Task ACoverAnotherGameAlsoUsesIsNotSetAside()
    {
        await File.WriteAllBytesAsync(Cover("1145360.jpg"), await Jpeg(1), TestContext.Current.CancellationToken);
        var game = SteamGame("1145360");
        var sibling = SteamGame("1145360", "Hades (other edition)", rowId: "steam:other");

        var stashed = CoverArtService.StashComputedCacheFiles(_root, [game], [game, sibling]);

        Assert.Empty(stashed);
        Assert.True(File.Exists(Cover("1145360.jpg")));
    }

    // ---- the real RefetchComputedAsync, against a stub store, in the test data folder ----

    private static readonly string[] CoverNames = ["{0}.jpg", "{0}_2x.jpg", "steam_{0}.jpg", "steam_{0}_2x.jpg"];

    /// <summary>A Steam game with its old covers on disk (two names) under a number only this test uses.</summary>
    private async Task<(GameEntry Game, string[] Paths, byte[] Old)> GameWithOldCovers()
    {
        var id = (7_000_000 + Random.Shared.Next(1, 900_000)).ToString();
        var game = SteamGame(id);
        var old = await Jpeg(11);
        var paths = new List<string>();
        Directory.CreateDirectory(CoverArtService.CacheRoot);
        foreach (var name in CoverNames.Select(n => string.Format(n, id)))
        {
            var path = Path.Combine(CoverArtService.CacheRoot, name);
            _cacheFiles.Add(path);
            _cacheFiles.Add(path + CoverArtService.StashSuffix);
            paths.Add(path);
        }
        await File.WriteAllBytesAsync(paths[0], old, TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(paths[1], old, TestContext.Current.CancellationToken);
        return (game, paths.ToArray(), old);
    }

    private static HttpClient Store(Func<HttpRequestMessage, HttpResponseMessage> answer) =>
        ExoHttp.Create(TimeSpan.FromSeconds(10), new StubHandler(answer));

    [Fact]
    public async Task ARefetchThatFindsANewPortraitLeavesNoOldCoverBesideIt()
    {
        var (game, paths, old) = await GameWithOldCovers();
        var fresh = await Jpeg(12, 600, 900);
        var http = Store(request => request.RequestUri!.Host.EndsWith("steamstatic.com", StringComparison.Ordinal)
            ? new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(fresh) { Headers = { ContentType = new("image/jpeg") } } }
            : new HttpResponseMessage(HttpStatusCode.NotFound));

        await CoverArtService.RefetchComputedAsync([game], [game], http, TestContext.Current.CancellationToken);

        Assert.All(paths, path => Assert.False(File.Exists(path + CoverArtService.StashSuffix), path));
        var left = paths.Where(File.Exists).ToArray();
        Assert.NotEmpty(left); // the new portrait arrived
        foreach (var path in left)
            Assert.NotEqual(old, await File.ReadAllBytesAsync(path, TestContext.Current.CancellationToken)); // and no old cover sits beside it
    }

    [Fact]
    public async Task AnOfflineRefetchChangesNothingOnDisk()
    {
        var (game, paths, old) = await GameWithOldCovers();
        var http = Store(_ => throw new HttpRequestException("offline"));

        // Offline the refetch may fail with the network's own error (the caller reports it): the old covers must be back either way.
        try { await CoverArtService.RefetchComputedAsync([game], [game], http, TestContext.Current.CancellationToken); }
        catch (HttpRequestException) { }

        Assert.Equal(old, await File.ReadAllBytesAsync(paths[0], TestContext.Current.CancellationToken));
        Assert.Equal(old, await File.ReadAllBytesAsync(paths[1], TestContext.Current.CancellationToken));
        Assert.All(paths, path => Assert.False(File.Exists(path + CoverArtService.StashSuffix), path));
    }

    [Fact]
    public async Task StartUpRecoveryWaitsWhileARefetchIsRunning()
    {
        var (game, paths, old) = await GameWithOldCovers();
        var arrived = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var http = ExoHttp.Create(TimeSpan.FromSeconds(30), new AsyncStubHandler(async _ =>
        {
            arrived.TrySetResult();
            await release.Task;
            throw new HttpRequestException("offline");
        }));

        var refetch = CoverArtService.RefetchComputedAsync([game], [game], http, TestContext.Current.CancellationToken);
        await arrived.Task.WaitAsync(TimeSpan.FromSeconds(20), TestContext.Current.CancellationToken);
        // The refetch holds the old covers aside right now: a recovery pass must leave them alone.
        Assert.False(File.Exists(paths[0]));
        Assert.True(File.Exists(paths[0] + CoverArtService.StashSuffix));
        Assert.Equal(0, CoverArtService.RecoverStashedCacheFiles(CoverArtService.CacheRoot));
        Assert.True(File.Exists(paths[0] + CoverArtService.StashSuffix));

        release.SetResult();
        try { await refetch; }
        catch (HttpRequestException) { }
        Assert.Equal(old, await File.ReadAllBytesAsync(paths[0], TestContext.Current.CancellationToken)); // the refetch itself put them back
    }

    // ---- recovery after a crash ----

    [Fact]
    public async Task AStashAfterACrashIsPutBackWhenItsCoverIsMissingOrBrokenAndDeletedWhenItIsGood()
    {
        var lost = await Jpeg(1);
        var good = await Jpeg(2);
        var brokenPlaceholder = new byte[20_000];
        await File.WriteAllBytesAsync(Cover("lost.jpg" + CoverArtService.StashSuffix), lost, TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(Cover("kept.jpg" + CoverArtService.StashSuffix), await Jpeg(3), TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(Cover("kept.jpg"), good, TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(Cover("broken.jpg" + CoverArtService.StashSuffix), await Jpeg(4), TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(Cover("broken.jpg"), brokenPlaceholder, TestContext.Current.CancellationToken);

        var restored = CoverArtService.RecoverStashedCacheFiles(_root);

        Assert.Equal(2, restored);
        Assert.Equal(lost, await File.ReadAllBytesAsync(Cover("lost.jpg"), TestContext.Current.CancellationToken));
        Assert.Equal(good, await File.ReadAllBytesAsync(Cover("kept.jpg"), TestContext.Current.CancellationToken));
        Assert.Equal(await Jpeg(4), await File.ReadAllBytesAsync(Cover("broken.jpg"), TestContext.Current.CancellationToken)); // the stash went back over the broken file
        Assert.Empty(Directory.GetFiles(_root, "*" + CoverArtService.StashSuffix));
    }

    [Fact]
    public async Task TheCacheMaintenanceThatRunsAtStartRecoversWhatACrashLeft()
    {
        var name = "crash-" + Guid.NewGuid().ToString("N") + ".jpg";
        var path = Path.Combine(CoverArtService.CacheRoot, name);
        Directory.CreateDirectory(CoverArtService.CacheRoot);
        _cacheFiles.Add(path);
        _cacheFiles.Add(path + CoverArtService.StashSuffix);
        var kept = await Jpeg(5);
        await File.WriteAllBytesAsync(path + CoverArtService.StashSuffix, kept, TestContext.Current.CancellationToken);

        CoverArtService.ResetCacheMaintenanceStart();
        CoverArtService.StartCacheMaintenanceOnce([]);

        Assert.Equal(kept, await File.ReadAllBytesAsync(path, TestContext.Current.CancellationToken));
        Assert.False(File.Exists(path + CoverArtService.StashSuffix));
    }

    // ---- banners and icons are judged as what they are, not as portraits ----

    [Fact]
    public async Task ARefetchThatFindsANewBannerButNoNewPortraitKeepsTheNewBannerAndRestoresThePortrait()
    {
        var game = SteamGame("1145360");
        var banner = CoverArtService.WideArtFileName(game.Id);
        var oldPortrait = await Jpeg(1);
        await File.WriteAllBytesAsync(Cover("1145360.jpg"), oldPortrait, TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(Cover(banner), await Jpeg(2, 800, 400), TestContext.Current.CancellationToken);
        var stashed = CoverArtService.StashComputedCacheFiles(_root, [game], [game]);
        Assert.Contains(stashed, s => s.Path.EndsWith(banner, StringComparison.OrdinalIgnoreCase));

        var newBanner = await Jpeg(3, 800, 400);
        await File.WriteAllBytesAsync(Cover(banner), newBanner, TestContext.Current.CancellationToken); // only the banner was found
        CoverArtService.SettleStashedCacheFiles(stashed);

        Assert.Equal(newBanner, await File.ReadAllBytesAsync(Cover(banner), TestContext.Current.CancellationToken)); // not put back over
        Assert.Equal(oldPortrait, await File.ReadAllBytesAsync(Cover("1145360.jpg"), TestContext.Current.CancellationToken));
        Assert.Empty(Directory.GetFiles(_root, "*" + CoverArtService.StashSuffix));
    }

    [Fact]
    public async Task StartUpRecoveryKeepsAValidNewBannerAndIconAndRestoresABrokenOne()
    {
        var banner = CoverArtService.WideArtFileName("steam:1145360");
        var icon = GameIconArt.CacheFileName("steam:1145360");
        var newBanner = await Jpeg(4, 800, 400);
        var newIcon = await Image(BitmapEncoder.PngEncoderId, 5, 400, 600);
        await File.WriteAllBytesAsync(Cover(banner), newBanner, TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(Cover(banner + CoverArtService.StashSuffix), await Jpeg(6, 800, 400), TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(Cover(icon), newIcon, TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(Cover(icon + CoverArtService.StashSuffix), await Image(BitmapEncoder.PngEncoderId, 7, 400, 600), TestContext.Current.CancellationToken);
        var oldBanner2 = await Jpeg(8, 800, 400);
        await File.WriteAllBytesAsync(Cover("hero_broken.jpg"), new byte[20_000], TestContext.Current.CancellationToken);
        await File.WriteAllBytesAsync(Cover("hero_broken.jpg" + CoverArtService.StashSuffix), oldBanner2, TestContext.Current.CancellationToken);

        var restored = CoverArtService.RecoverStashedCacheFiles(_root);

        Assert.Equal(1, restored);
        Assert.Equal(newBanner, await File.ReadAllBytesAsync(Cover(banner), TestContext.Current.CancellationToken));
        Assert.Equal(newIcon, await File.ReadAllBytesAsync(Cover(icon), TestContext.Current.CancellationToken));
        Assert.Equal(oldBanner2, await File.ReadAllBytesAsync(Cover("hero_broken.jpg"), TestContext.Current.CancellationToken));
        Assert.Empty(Directory.GetFiles(_root, "*" + CoverArtService.StashSuffix));
    }

    // ---- which games get art ----

    [Theory]
    [InlineData("Blueprint Tycoon")]
    [InlineData("DLC Quest Editor")]
    [InlineData("Shader Wars")]
    public void AnInstalledGameWithAMarkerWordInItsTitleGetsArtWhateverTheStore(string title)
    {
        var steamConfirmed = SteamGame("42", title, "game");
        var steamUnknown = SteamGame("43", title);
        var epic = new GameEntry { Id = "epic:x", Title = title, Store = StoreKind.Epic, Installed = true, Owned = true };
        var gog = new GameEntry { Id = "gog:x", Title = title, Store = StoreKind.Gog, Installed = true, Owned = true };
        var local = new GameEntry { Id = "local:x", Title = title, Store = StoreKind.Local, Installed = true };

        foreach (var game in new[] { steamConfirmed, steamUnknown, epic, gog, local })
        {
            Assert.True(CoverArtService.ShouldWarmLibraryCover(game), game.Id);
            Assert.True(CoverArtService.ShouldWarmWideArt(game), game.Id);
            Assert.True(CoverArtService.ShouldSeekOnlineArt(game, requested: false), game.Id);
        }
    }

    [Fact]
    public void AnUninstalledMarketplaceEntitlementAndAnEngineTitleStaySkipped()
    {
        // An Epic account holds Unreal Marketplace assets it never installed: they never go online for art.
        var asset = new GameEntry { Id = "epic:asset", Title = "Blueprint Starter Kit", Store = StoreKind.Epic, Installed = false, Owned = true };
        Assert.True(CoverArtService.LooksLikeEngineAsset(asset));
        Assert.False(CoverArtService.ShouldSeekOnlineArt(asset, requested: false));
        // The engine's own names stay out even when installed.
        var engine = new GameEntry { Id = "epic:ue", Title = "Unreal Engine 5.4", Store = StoreKind.Epic, Installed = true, Owned = true };
        Assert.True(CoverArtService.LooksLikeEngineAsset(engine));
        Assert.False(CoverArtService.ShouldSeekOnlineArt(engine, requested: false));
    }

    [Fact]
    public void AnEngineMarketplaceAssetIsStillSkippedEvenFromSteam()
    {
        var plugin = SteamGame("44", "Unreal Engine Sample Plugin", "tool", installed: false);
        Assert.False(CoverArtService.ShouldWarmLibraryCover(plugin));
    }

    // The same table is in cloud/covers/test/match.test.mjs (REAL_GAMES and JUNK_RESULTS): the Worker and the Launcher split words alike.
    [Theory]
    [InlineData("Observer: System Redux")]
    [InlineData("Democracy 4")]
    [InlineData("Demonologist")]
    [InlineData("Pandemonium")]
    [InlineData("Tools Up!")]
    [InlineData("DLC Quest")]
    [InlineData("Dr. Demo's Tools")]
    public void ARealGameIsNotJunkInASteamSearchResult(string title)
    {
        Assert.False(CoverArtService.IsJunkStoreName(title, title));
    }

    [Theory]
    [InlineData("Hades Soundtrack", "Hades")]
    [InlineData("Hades Soundtracks", "Hades")]
    [InlineData("Hades - Demo", "Hades")]
    [InlineData("Hades Demos", "Hades")]
    [InlineData("Hades-Demo", "Hades")]
    [InlineData("Hades (Dedicated Server)", "Hades")]
    [InlineData("Hades: Playtest", "Hades")]
    [InlineData("DLC Quest", "Hades")]
    [InlineData("Hades OST", "Hades")]
    [InlineData("Hades SDK", "Hades")]
    [InlineData("Hades Tools", "Hades")]
    [InlineData("Hades/Trailer", "Hades")]
    public void AResultWithAJunkWordTheTitleLacksIsJunk(string result, string wanted)
    {
        Assert.True(CoverArtService.IsJunkStoreName(result, wanted));
    }

    private sealed class StubHandler(Func<HttpRequestMessage, HttpResponseMessage> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) =>
            Task.FromResult(respond(request));
    }

    private sealed class AsyncStubHandler(Func<HttpRequestMessage, Task<HttpResponseMessage>> respond) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) => respond(request);
    }
}
