using System.Collections.Concurrent;
using ExoLauncher.Services;
using Xunit;

namespace ExoLauncher.Tests;

public sealed class MusicLevelMonitorTests
{
    [Fact]
    public async Task DoesNotSampleUntilWatchingAndStopsCleanly()
    {
        var reads = 0;
        var emitted = new ConcurrentQueue<(float Peak, bool Available)>();
        using var monitor = new MusicLevelMonitor(
            (peak, available) => emitted.Enqueue((peak, available)),
            () =>
            {
                Interlocked.Increment(ref reads);
                return (true, 0.42f);
            });

        var ct = TestContext.Current.CancellationToken;
        await Task.Delay(80, ct);
        Assert.Equal(0, Volatile.Read(ref reads));
        Assert.Empty(emitted);
        Assert.False(monitor.IsWatching);

        monitor.SetWatching(true);
        Assert.True(monitor.IsWatching);
        await Task.Delay(120, ct);
        Assert.True(Volatile.Read(ref reads) >= 2);
        Assert.Contains(emitted, e => e.Available && MathF.Abs(e.Peak - 0.42f) < 0.001f);

        monitor.SetWatching(false);
        Assert.False(monitor.IsWatching);
        await Task.Delay(60, ct);
        var readsAfterStop = Volatile.Read(ref reads);
        await Task.Delay(100, ct);
        Assert.Equal(readsAfterStop, Volatile.Read(ref reads));
    }

    [Fact]
    public async Task ClampsOutOfRangePeaksAndReportsUnavailableOnce()
    {
        var emitted = new ConcurrentQueue<(float Peak, bool Available)>();
        var step = 0;
        using var monitor = new MusicLevelMonitor(
            (peak, available) => emitted.Enqueue((peak, available)),
            () =>
            {
                var n = Interlocked.Increment(ref step);
                return n switch
                {
                    1 => (true, 1.8f),
                    2 => (true, float.NaN),
                    _ => (false, 0f),
                };
            });

        monitor.SetWatching(true);
        await Task.Delay(220, TestContext.Current.CancellationToken);
        monitor.SetWatching(false);

        var items = emitted.ToArray();
        Assert.Contains(items, e => e.Available && e.Peak == 1f);
        Assert.Contains(items, e => e.Available && e.Peak == 0f);
        Assert.Equal(1, items.Count(e => !e.Available));
    }

    [Fact]
    public async Task SuppressesSteadyPeaksWithinDeadband()
    {
        var emitted = new ConcurrentQueue<(float Peak, bool Available)>();
        var step = 0;
        using var monitor = new MusicLevelMonitor(
            (peak, available) => emitted.Enqueue((peak, available)),
            () =>
            {
                var n = Interlocked.Increment(ref step);
                return n <= 3 ? (true, 0.25f) : (true, 0.55f);
            });

        monitor.SetWatching(true);
        var waited = 0;
        while (emitted.Count < 2 && waited < 5000)
        {
            await Task.Delay(20, TestContext.Current.CancellationToken);
            waited += 20;
        }
        monitor.SetWatching(false);

        var items = emitted.ToArray();
        Assert.Equal(2, items.Length);
        Assert.True(MathF.Abs(items[0].Peak - 0.25f) < 0.001f);
        Assert.True(MathF.Abs(items[1].Peak - 0.55f) < 0.001f);
    }
}
