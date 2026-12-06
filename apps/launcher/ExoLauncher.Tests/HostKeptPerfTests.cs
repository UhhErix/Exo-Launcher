using System.Collections.Concurrent;
using System.Text;
using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services;
using ExoLauncher.Services.Account;
using ExoLauncher.Services.DiscordClient;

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
    public async Task PasskeyStatusIsSharedWhileFreshAndAskedAgainAfterAMutation()
    {
        var dir = Directory.CreateTempSubdirectory("exo-passkey-perf-").FullName;
        try
        {
            ExoAccountService.InvalidatePasskeyStatus();
            var first = await ExoAccountService.PasskeyStatusAsync(dir);
            var second = await ExoAccountService.PasskeyStatusAsync(dir);
            Assert.Same(first, second);

            ExoAccountService.InvalidatePasskeyStatus();
            var third = await ExoAccountService.PasskeyStatusAsync(dir);
            Assert.NotSame(first, third);
            Assert.Equal(first.Supported, third.Supported);
        }
        finally
        {
            ExoAccountService.InvalidatePasskeyStatus();
            DeletionGate.DeleteDirectory(dir, recursive: true);
        }
    }

    [Fact]
    public async Task DiscordMessagePagesShareOneFlightAndDieOnAChange()
    {
        var clock = new DateTime(2026, 1, 1, 0, 0, 0, DateTimeKind.Utc);
        var pages = new DiscordRest.SharedPages(TimeSpan.FromSeconds(8), () => clock);
        var calls = 0;
        var kept = new DiscordRest.Reply(null, null);
        var gate = new TaskCompletionSource<DiscordRest.Reply>(TaskCreationOptions.RunContinuationsAsynchronously);
        Task<DiscordRest.Reply> Fetch()
        {
            Interlocked.Increment(ref calls);
            return gate.Task;
        }

        var first = pages.Get("channel-1|", Fetch);
        var second = pages.Get("channel-1|", Fetch);
        Assert.Same(first, second);
        gate.SetResult(kept);
        Assert.Same(kept, await first);
        Assert.Equal(1, Volatile.Read(ref calls));

        Assert.Same(kept, await pages.Get("channel-1|", () => { Interlocked.Increment(ref calls); return Task.FromResult(kept); }));
        Assert.Equal(1, Volatile.Read(ref calls));

        pages.Forget("channel-1");
        Assert.Equal(0, pages.Count);
        Assert.Same(kept, await pages.Get("channel-1|", () => { Interlocked.Increment(ref calls); return Task.FromResult(kept); }));
        Assert.Equal(2, Volatile.Read(ref calls));

        clock = clock.AddSeconds(9);
        Assert.Same(kept, await pages.Get("channel-1|", () => { Interlocked.Increment(ref calls); return Task.FromResult(kept); }));
        Assert.Equal(3, Volatile.Read(ref calls));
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
