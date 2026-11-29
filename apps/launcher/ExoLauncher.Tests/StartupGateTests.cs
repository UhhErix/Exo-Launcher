using ExoLauncher.Helpers;

namespace ExoLauncher.Tests;

public sealed class StartupGateTests
{
    [Fact]
    public async Task WaitAfterUiReadyAsync_releases_promptly_when_ui_signals_ready()
    {
        StartupGate.ResetForTests();
        var ct = TestContext.Current.CancellationToken;
        var waitTask = StartupGate.WaitAfterUiReadyAsync(TimeSpan.Zero, ct, TimeSpan.FromSeconds(10));

        Assert.False(waitTask.IsCompleted);
        StartupGate.SignalUiReady();
        await waitTask.WaitAsync(TimeSpan.FromSeconds(2), ct);

        Assert.True(StartupGate.IsUiReady);
    }

    [Fact]
    public async Task WaitAfterUiReadyAsync_falls_back_after_ceiling_when_headless()
    {
        StartupGate.ResetForTests();
        var ct = TestContext.Current.CancellationToken;

        await StartupGate.WaitAfterUiReadyAsync(TimeSpan.Zero, ct, TimeSpan.FromMilliseconds(40))
            .WaitAsync(TimeSpan.FromSeconds(2), ct);

        Assert.False(StartupGate.IsUiReady);
    }

    [Fact]
    public async Task WaitAfterUiReadyAsync_honors_cancellation()
    {
        StartupGate.ResetForTests();
        var ct = TestContext.Current.CancellationToken;
        using var cts = new CancellationTokenSource();
        var waitTask = StartupGate.WaitAfterUiReadyAsync(TimeSpan.Zero, cts.Token, TimeSpan.FromSeconds(10));

        cts.Cancel();

        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => waitTask.WaitAsync(TimeSpan.FromSeconds(2), ct));
    }
}
