using System.Collections.Concurrent;
using System.Text;
using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class HostKeptPerfTests
{
    private static GameEntry Game(string id, string title, StoreKind store) => new()
    {
        Id = id,
        Title = title,
        Store = store,
        Installed = true,
        Owned = true,
        Path = @"C:\Games\" + title,
        LaunchTarget = id,
        Status = "Ready",
    };

    private sealed class Counter
    {
        private int _count;
        internal void Add() => Interlocked.Increment(ref _count);
        internal void Reset() => Interlocked.Exchange(ref _count, 0);
        internal int Count => Volatile.Read(ref _count);
    }

    private sealed class CountingAdapter(string id, string displayName, StoreKind store, Counter counter) : IStoreAdapter, IStoreClientPresence
    {
        public StoreKind Store => store;
        public string Id => id;
        public string DisplayName => displayName;
        public bool IsAgentPresent()
        {
            counter.Add();
            Thread.Sleep(40);
            return true;
        }
        public bool IsClientPresent() => IsAgentPresent();
        public Task<AuthResult> AuthenticateAsync(CancellationToken ct = default) => Task.FromResult(new AuthResult { Ok = true });
        public Task<IReadOnlyList<GameEntry>> GetLibraryAsync(CancellationToken ct = default) => Task.FromResult<IReadOnlyList<GameEntry>>([]);
        public Task<InstallResult> InstallAsync(GameEntry game, string? installPath, IProgress<InstallProgress>? progress, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public Task<InstallResult> UpdateAsync(GameEntry game, IProgress<InstallProgress>? progress, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public Task<LaunchResult> LaunchAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) => Task.FromResult(new LaunchResult { Ok = false });
        public Task<InstallResult> UninstallAsync(GameEntry game, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public InstallProgress GetDownloadProgress(string gameId) => new();
        public Task CleanupAfterExitAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) => Task.CompletedTask;
    }

    [Fact]
    public void ControlRepliesTakeThePriorityLaneAndBulkRepliesKeepTheirOrder()
    {
        Assert.True(NamedPipeHostTransport.IsControlReply("shell.heartbeat"));
        Assert.True(NamedPipeHostTransport.IsControlReply("rpc.cancel"));
        Assert.False(NamedPipeHostTransport.IsControlReply("library.get"));

        var transport = new NamedPipeHostTransport("exo-perf-test-" + Guid.NewGuid().ToString("N"), 4096);
        try
        {
            transport.PostJsonUtf8(Encoding.UTF8.GetBytes("{\"id\":\"event-1\"}"));
            transport.PostJsonUtf8(Encoding.UTF8.GetBytes("{\"id\":\"event-2\"}"));
            transport.PostJsonUtf8Control(Encoding.UTF8.GetBytes("{\"id\":\"heartbeat\"}"));

            Assert.True(transport.ControlLane.TryRead(out var priority));
            Assert.Equal("{\"id\":\"heartbeat\"}", Encoding.UTF8.GetString(priority.Buffer, 0, priority.Length));
            priority.Release();
            Assert.False(transport.ControlLane.TryRead(out _));

            var order = new List<string>();
            while (transport.ReliableLane.TryRead(out var frame))
            {
                order.Add(Encoding.UTF8.GetString(frame.Buffer, 0, frame.Length));
                frame.Release();
            }
            Assert.Equal(["{\"id\":\"event-1\"}", "{\"id\":\"event-2\"}"], order);
        }
        finally
        {
            transport.Detach();
        }
    }

    [Fact]
    public async Task StoreMatrixBuildsOnceForEveryCallerAskingAtTheSameTime()
    {
        var counter = new Counter();
        var service = new LibraryService(
            [
                new CountingAdapter("steam", "Steam", StoreKind.Steam, counter),
                new CountingAdapter("epic", "Epic", StoreKind.Epic, counter),
            ],
            new SettingsService(),
            includeMicrosoftStore: false);
        await service.GetLibraryAsync(force: true, ct: TestContext.Current.CancellationToken);
        counter.Reset();

        var builds = await Task.WhenAll(Enumerable.Range(0, 4).Select(_ => Task.Run(() => service.StoreMatrix())));
        Assert.All(builds, matrix => Assert.NotEmpty(matrix));
        Assert.Equal(4, counter.Count);
    }

    [Fact]
    public void InterleavedCoverCachesEachCheckTheirOwnLimit()
    {
        const int cap = 128;
        foreach (var width in new[] { 1, 2, 3, 4, 8 })
        {
            var caches = Enumerable.Range(0, width).Select(_ => new CoverArtService.ArtworkCache<int>(cap)).ToArray();
            for (var i = 0; i < 1024; i++)
            {
                var key = $"game:{i}";
                foreach (var cache in caches)
                {
                    if ((i & 64) == 0) cache.Set(key, i);
                    else Assert.True(cache.TryAdd(key, i));
                    Assert.InRange(cache.Count, 1, cap + (i + 1) % 64);
                }
            }
            foreach (var cache in caches)
            {
                cache.Set("test", 1);
                Assert.False(cache.TryAdd("TEST", 2));
                Assert.True(cache.TryGetValue("Test", out var one));
                Assert.Equal(1, one);
                Assert.True(cache.Remove("Test"));
                Assert.False(cache.TryGetValue("TEST", out _));
            }
        }
    }

    [Fact]
    public async Task ParallelCoverCacheWritesStayBoundedWhenTheWritersFinish()
    {
        const int cap = 256;
        var cache = new CoverArtService.ArtworkCache<string>(cap);
        var writers = Enumerable.Range(0, 8).Select(i => Task.Run(() =>
        {
            for (var j = 0; j < 1024; j++) cache.Set($"{i}:{j}", $"{j}");
        }, TestContext.Current.CancellationToken));
        await Task.WhenAll(writers);
        Assert.InRange(cache.Count, 1, cap);
        Assert.All(cache.Entries, item => Assert.EndsWith(":" + item.Value, item.Key));
    }

    [Fact]
    public void TrimmingDoesNotAllocateASnapshotOfAllArtworkKeys()
    {
        var cache = new ConcurrentDictionary<int, int>();
        const int cap = CoverArtService.CacheEntryCap;
        for (var pass = 0; pass < 2; pass++)
        {
            for (var i = 0; i < cap + 64; i++) cache[i] = i;
            var start = GC.GetAllocatedBytesForCurrentThread();
            var removed = CoverArtService.TrimBounded(cache, cap);
            var allocated = GC.GetAllocatedBytesForCurrentThread() - start;
            Assert.Equal(cap / 4 + 64, removed);
            Assert.Equal(3 * cap / 4, cache.Count);
            if (pass > 0) Assert.InRange(allocated, 0, 4096);
        }
    }

    [Fact]
    public void CoverArtStaticCachesAreTrimmedPastTheirCap()
    {
        var cache = new ConcurrentDictionary<int, int>();
        for (var i = 0; i < 10; i++) cache[i] = i;

        var removed = CoverArtService.TrimBounded(cache, cap: 8);
        Assert.True(removed > 0);
        Assert.InRange(cache.Count, 1, 8);

        Assert.Equal(0, CoverArtService.TrimBounded(cache, cap: 8));
    }
}
