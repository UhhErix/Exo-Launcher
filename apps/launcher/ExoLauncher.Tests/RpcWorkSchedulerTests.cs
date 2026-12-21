using System.Diagnostics;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class RpcWorkSchedulerTests
{
    [Fact]
    public async Task SlowHandlerFloodDoesNotStarveFastCalls()
    {
        var ct = TestContext.Current.CancellationToken;
        var scheduler = new RpcWorkScheduler(maxTotalHeavy: 6, maxPerLane: 2);
        var releaseSlow = new ManualResetEventSlim(false);
        var slowStarted = new CountdownEvent(4);
        string[] heavyMethods =
        [
            "backup.now",
            "backup.status",
            "library.get",
            "library.refresh",
            "accounts.list",
            "clients.status",
        ];

        var slowTasks = new List<Task<int>>();
        for (var i = 0; i < 30; i++)
        {
            var method = heavyMethods[i % heavyMethods.Length];
            slowTasks.Add(scheduler.RunAsync(method, () =>
            {
                if (slowStarted.CurrentCount > 0)
                {
                    try { slowStarted.Signal(); } catch (InvalidOperationException) { }
                }
                releaseSlow.Wait(TimeSpan.FromSeconds(10), ct);
                return 1;
            }, ct));
        }

        Assert.True(slowStarted.Wait(TimeSpan.FromSeconds(5), ct));

        var fastWatch = Stopwatch.StartNew();
        string[] fastMethods =
        [
            "shell.heartbeat",
            "settings.get",
            "app.log",
            "telemetry.track",
            "game.get",
            "app.pendingOpen",
            "discord.host.status",
            "art.base",
        ];

        var fastTasks = fastMethods.Select(m => scheduler.RunAsync(m, () => m, ct)).ToArray();
        var fastResults = await Task.WhenAll(fastTasks).WaitAsync(TimeSpan.FromSeconds(2), ct);
        fastWatch.Stop();

        Assert.Equal(fastMethods, fastResults);
        Assert.True(fastWatch.Elapsed < TimeSpan.FromSeconds(2), $"Fast calls took {fastWatch.ElapsedMilliseconds} ms");
        Assert.True(scheduler.ActiveHeavyCount <= 6);

        releaseSlow.Set();
        await Task.WhenAll(slowTasks).WaitAsync(TimeSpan.FromSeconds(10), ct);
    }

    [Fact]
    public async Task JammedBackupLaneDoesNotBlockLibraryLane()
    {
        var ct = TestContext.Current.CancellationToken;
        var scheduler = new RpcWorkScheduler(maxTotalHeavy: 6, maxPerLane: 2);
        var releaseBackup = new ManualResetEventSlim(false);
        var backupFilled = new CountdownEvent(2);

        var backupTasks = Enumerable.Range(0, 8).Select(_ => scheduler.RunAsync("backup.now", () =>
        {
            if (backupFilled.CurrentCount > 0)
            {
                try { backupFilled.Signal(); } catch (InvalidOperationException) { }
            }
            releaseBackup.Wait(TimeSpan.FromSeconds(10), ct);
            return "backup";
        }, ct)).ToArray();

        Assert.True(backupFilled.Wait(TimeSpan.FromSeconds(5), ct));

        var libraryTask = scheduler.RunAsync("library.get", () => "library-ok", ct);
        var accountsTask = scheduler.RunAsync("accounts.list", () => "accounts-ok", ct);

        Assert.Equal("library-ok", await libraryTask.WaitAsync(TimeSpan.FromSeconds(2), ct));
        Assert.Equal("accounts-ok", await accountsTask.WaitAsync(TimeSpan.FromSeconds(2), ct));

        releaseBackup.Set();
        await Task.WhenAll(backupTasks).WaitAsync(TimeSpan.FromSeconds(10), ct);
    }

    [Fact]
    public async Task QueuedHeavyCallCancelsWithoutRunningHandler()
    {
        var ct = TestContext.Current.CancellationToken;
        var scheduler = new RpcWorkScheduler(maxTotalHeavy: 2, maxPerLane: 1);
        var releaseFirst = new ManualResetEventSlim(false);
        var firstEntered = new ManualResetEventSlim(false);
        var secondRan = 0;

        var first = scheduler.RunAsync("backup.now", () =>
        {
            firstEntered.Set();
            releaseFirst.Wait(TimeSpan.FromSeconds(10), ct);
            return "first";
        }, ct);

        Assert.True(firstEntered.Wait(TimeSpan.FromSeconds(5), ct));

        using var cts = new CancellationTokenSource();
        var second = scheduler.RunAsync("backup.now", () =>
        {
            Interlocked.Increment(ref secondRan);
            return "second";
        }, cts.Token);

        cts.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => second.WaitAsync(TimeSpan.FromSeconds(2), ct));

        releaseFirst.Set();
        Assert.Equal("first", await first.WaitAsync(TimeSpan.FromSeconds(5), ct));
        Assert.Equal(0, Volatile.Read(ref secondRan));
    }

    [Fact]
    public async Task CoalescedReadsRunOnceAndDoNotCancelOtherWaiters()
    {
        var ct = TestContext.Current.CancellationToken;
        var scheduler = new RpcWorkScheduler(maxTotalHeavy: 4, maxPerLane: 2);
        var gate = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        var invocations = 0;

        Task<string> Call(CancellationToken token) => scheduler.RunAsync("library.get", async _ =>
        {
            Interlocked.Increment(ref invocations);
            return await gate.Task.ConfigureAwait(false);
        }, token, coalesceKey: "library.get");

        using var cancelledCts = new CancellationTokenSource();
        var liveCalls = Enumerable.Range(0, 6).Select(_ => Call(ct)).ToArray();
        var cancelledCall = Call(cancelledCts.Token);

        cancelledCts.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => cancelledCall.WaitAsync(TimeSpan.FromSeconds(2), ct));

        gate.SetResult("snapshot-1");
        var results = await Task.WhenAll(liveCalls).WaitAsync(TimeSpan.FromSeconds(5), ct);

        Assert.Equal(1, Volatile.Read(ref invocations));
        Assert.All(results, value => Assert.Equal("snapshot-1", value));

        var fresh = await scheduler.RunAsync("library.get", () =>
        {
            Interlocked.Increment(ref invocations);
            return "snapshot-2";
        }, ct, coalesceKey: "library.get").WaitAsync(TimeSpan.FromSeconds(2), ct);

        Assert.Equal("snapshot-2", fresh);
        Assert.Equal(2, Volatile.Read(ref invocations));
    }

    [Fact]
    public async Task RetiredAccountReadsCannotOccupyTheLibraryWorkers()
    {
        var ct = TestContext.Current.CancellationToken;
        var scheduler = new RpcWorkScheduler();
        using var retired = CancellationTokenSource.CreateLinkedTokenSource(ct);
        using var release = new ManualResetEventSlim();
        var started = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var count = 0;
        var reads = Enumerable.Range(0, RpcWorkScheduler.DefaultMaxPerLane).Select(_ =>
            scheduler.RunAsync("accounts.list", () =>
            {
                if (Interlocked.Increment(ref count) == RpcWorkScheduler.DefaultMaxPerLane) started.SetResult();
                release.Wait(ct);
                return count;
            }, retired.Token)).ToArray();
        var limit = TimeSpan.FromSeconds(5);
        try
        {
            await started.Task.WaitAsync(limit, ct);
            retired.Cancel();
            var fourth = scheduler.RunAsync("accounts.list", () => Interlocked.Increment(ref count), ct);
            foreach (var method in new[] { "library.get", "library.refresh", "stores.matrix" })
                Assert.Equal(method, await scheduler.RunAsync(method, () => method, ct).WaitAsync(limit, ct));
            Assert.False(fourth.IsCompleted);
            release.Set();
            Assert.Equal(reads.Length + 1, await fourth.WaitAsync(limit, ct));
        }
        finally
        {
            release.Set();
            await Task.WhenAll(reads).WaitAsync(limit, ct);
        }
    }

    [Fact]
    public void CrashReportSubmitReturnsWithoutBlockingCaller()
    {
        var watch = Stopwatch.StartNew();
        for (var i = 0; i < 20; i++)
            CrashReport.Submit("UiError", $"RpcWorkSchedulerTests burst {i}", "ui");
        watch.Stop();

        Assert.True(watch.Elapsed < TimeSpan.FromMilliseconds(250), $"Submit burst took {watch.ElapsedMilliseconds} ms");
    }

    [Theory]
    [InlineData("backup.now", RpcLane.Backup)]
    [InlineData("backup.status", RpcLane.Backup)]
    [InlineData("library.get", RpcLane.Library)]
    [InlineData("stores.matrix", RpcLane.Library)]
    [InlineData("accounts.list", RpcLane.Accounts)]
    [InlineData("clients.status", RpcLane.Library)]
    [InlineData("shell.heartbeat", RpcLane.Fast)]
    [InlineData("settings.get", RpcLane.Fast)]
    [InlineData("app.log", RpcLane.Fast)]
    [InlineData("game.get", RpcLane.Fast)]
    public void LaneClassificationMatchesRpcFamilies(string method, RpcLane expected) =>
        Assert.Equal(expected, RpcWorkScheduler.LaneFor(method));
}