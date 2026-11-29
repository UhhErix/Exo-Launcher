using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class GiftsBridgePolicyTests
{
    private sealed class FakeTimer
    {
        public int StartCount;
        public int StopCount;
    }

    [Fact]
    public void InitialReadIsDueImmediately()
    {
        var schedule = new WebHostBridge.GiftsReadSchedule();
        var now = new DateTimeOffset(2026, 11, 28, 12, 0, 0, TimeSpan.Zero);

        Assert.True(schedule.ShouldRead(now, force: false));
    }

    [Fact]
    public void SuccessfulReadWaitsFullFreshWindow()
    {
        var schedule = new WebHostBridge.GiftsReadSchedule();
        var t0 = new DateTimeOffset(2026, 11, 28, 12, 0, 0, TimeSpan.Zero);

        schedule.RecordSuccess(t0);

        Assert.False(schedule.ShouldRead(t0 + TimeSpan.FromMinutes(3), force: false));
        Assert.False(schedule.ShouldRead(t0 + WebHostBridge.GiftsFresh - TimeSpan.FromSeconds(1), force: false));
        Assert.True(schedule.ShouldRead(t0 + WebHostBridge.GiftsFresh, force: false));
        Assert.True(schedule.ShouldRead(t0 + TimeSpan.FromSeconds(1), force: true));
    }

    [Fact]
    public void FailedReadUsesShortRetryWindowInsteadOfFullFreshWindow()
    {
        var schedule = new WebHostBridge.GiftsReadSchedule();
        var t0 = new DateTimeOffset(2026, 11, 28, 12, 0, 0, TimeSpan.Zero);

        Assert.InRange(WebHostBridge.GiftsFailureRetry, TimeSpan.FromMinutes(2), TimeSpan.FromMinutes(5));

        schedule.RecordFailure(t0);

        Assert.False(schedule.ShouldRead(t0 + TimeSpan.FromMinutes(1), force: false));
        Assert.False(schedule.ShouldRead(t0 + WebHostBridge.GiftsFailureRetry - TimeSpan.FromSeconds(1), force: false));
        Assert.True(schedule.ShouldRead(t0 + WebHostBridge.GiftsFailureRetry, force: false));
        Assert.True(schedule.ShouldRead(t0 + TimeSpan.FromSeconds(5), force: true));
    }

    [Fact]
    public void SuccessAfterFailureRestoresFullFreshWindowAndFailureAfterSuccessShortensIt()
    {
        var schedule = new WebHostBridge.GiftsReadSchedule();
        var t0 = new DateTimeOffset(2026, 11, 28, 12, 0, 0, TimeSpan.Zero);

        schedule.RecordFailure(t0);
        var retryAt = t0 + WebHostBridge.GiftsFailureRetry;
        Assert.True(schedule.ShouldRead(retryAt, force: false));

        schedule.RecordSuccess(retryAt);
        Assert.False(schedule.ShouldRead(retryAt + WebHostBridge.GiftsFailureRetry, force: false));
        Assert.True(schedule.ShouldRead(retryAt + WebHostBridge.GiftsFresh, force: false));

        var failedLaterAt = retryAt + WebHostBridge.GiftsFresh;
        schedule.RecordFailure(failedLaterAt);
        Assert.True(schedule.ShouldRead(failedLaterAt + WebHostBridge.GiftsFailureRetry, force: false));
    }

    [Fact]
    public void ConcurrentEnsureStartedCreatesAndStartsTimerOnce()
    {
        var ct = TestContext.Current.CancellationToken;
        var gate = new WebHostBridge.GiftsTimerGate<FakeTimer>();
        const int callers = 16;
        using var barrier = new Barrier(callers);
        var results = new FakeTimer?[callers];
        var created = 0;

        var threads = Enumerable.Range(0, callers).Select(i => new Thread(() =>
        {
            barrier.SignalAndWait(ct);
            results[i] = gate.EnsureStarted(
                () =>
                {
                    Interlocked.Increment(ref created);
                    Thread.SpinWait(50_000);
                    return new FakeTimer();
                },
                timer => Interlocked.Increment(ref timer.StartCount));
        }) { IsBackground = true }).ToArray();

        foreach (var thread in threads) thread.Start();
        foreach (var thread in threads) thread.Join();

        Assert.Equal(1, created);
        var first = Assert.IsType<FakeTimer>(results[0]);
        Assert.Equal(1, first.StartCount);
        Assert.All(results, item => Assert.Same(first, item));
    }

    [Fact]
    public void StopStopsCreatedTimerOnceAndBlocksLaterCreation()
    {
        var gate = new WebHostBridge.GiftsTimerGate<FakeTimer>();
        var created = 0;

        var timer = gate.EnsureStarted(
            () =>
            {
                created++;
                return new FakeTimer();
            },
            t => t.StartCount++);

        Assert.NotNull(timer);
        Assert.Equal(1, created);
        Assert.Equal(1, timer.StartCount);

        gate.Stop(t => t.StopCount++);
        gate.Stop(t => t.StopCount++);

        Assert.Equal(1, timer.StopCount);

        var afterStop = gate.EnsureStarted(
            () =>
            {
                created++;
                return new FakeTimer();
            },
            t => t.StartCount++);

        Assert.Null(afterStop);
        Assert.Equal(1, created);
    }

    [Fact]
    public async Task ConcurrentEnsureStartedAndStopNeverLeaksTimer()
    {
        var ct = TestContext.Current.CancellationToken;
        for (var round = 0; round < 64; round++)
        {
            var gate = new WebHostBridge.GiftsTimerGate<FakeTimer>();
            var created = 0;
            var stopped = 0;
            using var start = new ManualResetEventSlim(false);

            var creators = Enumerable.Range(0, 8).Select(_ => Task.Run(() =>
            {
                start.Wait(ct);
                return gate.EnsureStarted(
                    () =>
                    {
                        Interlocked.Increment(ref created);
                        Thread.SpinWait(5_000);
                        return new FakeTimer();
                    },
                    t => Interlocked.Increment(ref t.StartCount));
            }, ct)).ToArray();

            var stopper = Task.Run(() =>
            {
                start.Wait(ct);
                Thread.SpinWait(1_000);
                gate.Stop(t =>
                {
                    Interlocked.Increment(ref t.StopCount);
                    Interlocked.Increment(ref stopped);
                });
            }, ct);

            start.Set();
            await Task.WhenAll([.. creators, stopper]);
            gate.Stop(t =>
            {
                Interlocked.Increment(ref t.StopCount);
                Interlocked.Increment(ref stopped);
            });

            Assert.True(created is 0 or 1, $"Expected at most 1 timer created in round {round}, got {created}.");
            Assert.Equal(created, stopped);
        }
    }
}
