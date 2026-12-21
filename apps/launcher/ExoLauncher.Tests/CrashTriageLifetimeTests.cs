using ExoLauncher.Services.DiscordHost;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection("Telemetry")]
public sealed class CrashTriageLifetimeTests
{
    [Fact]
    public void CommittedRecoverySurvivesBothNotificationFailuresAndRestartsOnce()
    {
        using var signal = new SerializedAutoResetEvent();
        using var stop = new ManualResetEvent(false);
        var pending = false;
        var logged = false;
        var starts = 0;
        RuneHostSession.ExecuteUiExitHandler(() => true, () => pending = true,
            () => stop.Set(), () => stop.Set(), () => throw new InvalidOperationException(),
            () => { logged = true; throw new IOException(); });
        Assert.True(logged);
        Assert.True(pending);
        RuneHostSession.ExecuteInstallCompletedHandler(() => false, () => signal.Set(), () => stop.Set());
        Assert.False(stop.WaitOne(0));
        if (signal.WaitAny(stop) == 1 && pending) starts++;
        Assert.Equal(1, starts);
    }

    [Fact]
    public void ThrowingExitProbeStopsPendingRecovery()
    {
        var stopped = false;
        Assert.Throws<IOException>(() => RuneHostSession.ExecuteInstallCompletedHandler(
            () => false, () => Assert.Fail("No recovery without an exit"), () => stopped = true, () => throw new IOException()));
        Assert.True(stopped);
    }

    [Fact]
    public void ForegroundUnhookCanDrainAfterTimeout()
    {
        Action? drain = null;
        var disposed = false;
        RuneHostSession.DisposeForegroundWatcher(a => { drain = a; return true; }, () => disposed = true, TimeSpan.Zero);
        Assert.False(disposed);
        Assert.NotNull(drain);
        drain();
        Assert.True(disposed);
    }

    [Fact]
    public void SecondaryInstanceReleasesControlSourceWithoutListener()
    {
        var key = Guid.NewGuid().ToString("N");
        using var primary = Win32SingleInstance.Acquire(key);
        var secondary = Win32SingleInstance.Acquire(key);
        Assert.False(secondary.IsPrimary);
        secondary.Dispose();
        Assert.True(secondary.ControlSourceDisposedForTests);
    }

    [Fact]
    public async Task SetRacingCloseSignalsAtMostOnce()
    {
        var ct = TestContext.Current.CancellationToken;
        using var signal = new SerializedAutoResetEvent();
        using var other = new ManualResetEvent(false);
        var waiter = Task.Run(() => signal.WaitAny(other), ct);
        await Task.WhenAll(Task.Run(signal.Set, ct), Task.Run(signal.Dispose, ct));
        Assert.True(await waiter.WaitAsync(TimeSpan.FromSeconds(5), ct) is -1 or 1);
        Assert.Equal(-1, signal.WaitAny(other));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void BusyOrQueuedSkipsPausedDownloads(bool busy)
    {
        using var policy = new DownloadPolicy(null!)
        {
            BusyForTests = () => busy,
            QueuedForTests = () => !busy,
            PausedForTests = () => throw new InvalidOperationException()
        };
        Assert.True(policy.HasAccountWork());
    }

    [Fact]
    public async Task ConcurrentStartsShareOneAttemptAndRetryWaitsForCleanup()
    {
        var ct = TestContext.Current.CancellationToken;
        using var cleanup = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        var attempts = 0;
        engine.BeforeThreadSetupForTests = () =>
        {
            Interlocked.Increment(ref attempts);
            throw new IOException();
        };
        engine.BeforeCleanupEndsForTests = () =>
        {
            cleanup.Set();
            release.Wait(TimeSpan.FromSeconds(5), ct);
        };
        var first = Task.Run(engine.Start, ct);
        Assert.True(cleanup.Wait(TimeSpan.FromSeconds(5), ct));
        using var joined = new ManualResetEventSlim();
        engine.JoinedAttemptForTests = () => joined.Set();
        var second = Task.Run(engine.Start, ct);
        Assert.True(joined.Wait(TimeSpan.FromSeconds(5), ct));
        Assert.False(first.IsCompleted);
        Assert.False(second.IsCompleted);
        release.Set();
        await Task.WhenAll(first, second).WaitAsync(TimeSpan.FromSeconds(5), ct);
        Assert.Equal(1, attempts);
        engine.Start();
        Assert.Equal(2, attempts);
    }

    [Fact]
    public async Task FailedEnabledAttemptCannotLaunchOnDisabledRetry()
    {
        var ct = TestContext.Current.CancellationToken;
        using var drain = new ManualResetEventSlim();
        using var finished = new ManualResetEventSlim();
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        var applied = new List<bool>();
        engine.ApplySettingsForTests = settings => applied.Add(settings.Enabled);
        engine.BeforeThreadSetupForTests = () =>
        {
            engine.Configure(DiscordHostSettings.Default with { Enabled = true });
            throw new IOException();
        };
        engine.Start();
        engine.Configure(DiscordHostSettings.Default with { Enabled = true });
        engine.BeforeThreadSetupForTests = null;
        engine.PumpForTests = run =>
        {
            drain.Wait(TimeSpan.FromSeconds(5), ct);
            run();
            finished.Set();
        };
        await Task.Run(engine.Start, ct);
        engine.Configure(DiscordHostSettings.Default with { Enabled = true });
        engine.Configure(DiscordHostSettings.Default with { Enabled = false });
        drain.Set();
        Assert.True(finished.Wait(TimeSpan.FromSeconds(5), ct));
        Assert.False(Assert.Single(applied));
    }

    [Fact]
    public async Task DisposeBetweenAssignmentAndStartPreventsThreadEntry()
    {
        var ct = TestContext.Current.CancellationToken;
        using var assigned = new ManualResetEventSlim();
        using var resume = new ManualResetEventSlim();
        using var engine = new DiscordHostEngine(_ => { }, () => false);
        var starts = 0;
        engine.BeforeStartForTests = () =>
        {
            assigned.Set();
            resume.Wait(TimeSpan.FromSeconds(5), ct);
        };
        engine.BeforeThreadSetupForTests = () => { Interlocked.Increment(ref starts); throw new IOException(); };
        var pending = Task.Run(engine.Start, ct);
        Assert.True(assigned.Wait(TimeSpan.FromSeconds(5), ct));
        engine.Dispose();
        resume.Set();
        await pending.WaitAsync(TimeSpan.FromSeconds(5), ct);
        engine.Start();
        Assert.Equal(0, starts);
    }
}
