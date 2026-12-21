using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection("UpdateStartupHealth")]
public sealed class StartupHealthFactsTests : IDisposable
{
    public void Dispose() => UpdateStartupHealth.ResetForTests();

    [Fact]
    public void OldUiCannotReportHealthyAfterATransportReset()
    {
        UpdateStartupHealth.ResetForTests();
        var stale = UpdateStartupHealth.LaunchToken;
        UpdateStartupHealth.BootstrapServed();
        UpdateStartupHealth.UpdateControlsProbed();
        UpdateStartupHealth.ResetSession();
        UpdateStartupHealth.BootstrapServed();
        UpdateStartupHealth.UpdateControlsProbed();
        Assert.False(UpdateStartupHealth.UiCertifiedHealthy("1", stale, 5, 3));
        Assert.False(UpdateStartupHealth.UiCertifiedHealthy("1", UpdateStartupHealth.LaunchToken, 3, 3));
        Assert.False(UpdateStartupHealth.ReadyToCertify);
        Assert.False(UpdateStartupHealth.ReceiptAttempted);
    }

    [Fact]
    public void NothingAloneMarksAStartHealthy()
    {
        UpdateStartupHealth.ResetForTests();
        Assert.False(UpdateStartupHealth.ReadyToCertify);
    }

    [Fact]
    public void BootstrapWithoutFrameOrUpdateControlsIsNotHealthy()
    {
        UpdateStartupHealth.ResetForTests();
        UpdateStartupHealth.ShellBootstrapped();
        Assert.False(UpdateStartupHealth.ReadyToCertify, "reaching the shell is not a usable start");
    }

    [Fact]
    public void BootstrapAndUpdateControlsWithoutPresentedFrameIsNotHealthy()
    {
        UpdateStartupHealth.ResetForTests();
        UpdateStartupHealth.ShellBootstrapped();
        UpdateStartupHealth.UpdateControlsProbed();
        UpdateStartupHealth.FramePresented(0);
        Assert.False(UpdateStartupHealth.ReadyToCertify, "a render counter at zero means no frame was drawn");
    }

    [Fact]
    public void AllThreeFactsMakeTheStartHealthy()
    {
        UpdateStartupHealth.ResetForTests();
        UpdateStartupHealth.ShellBootstrapped();
        UpdateStartupHealth.FramePresented(1);
        Assert.False(UpdateStartupHealth.ReadyToCertify);
        UpdateStartupHealth.UpdateControlsProbed();
        Assert.True(UpdateStartupHealth.ReadyToCertify);
    }

    [Fact]
    public void AFramesDrawnBeforeTheShellBootstrappedIsTheSplashNotTheShell()
    {
        UpdateStartupHealth.ResetForTests();
        UpdateStartupHealth.FramePresented(3);
        UpdateStartupHealth.UpdateControlsProbed();
        UpdateStartupHealth.ShellBootstrapped();
        Assert.False(UpdateStartupHealth.ReadyToCertify, "the shell was never drawn after it bootstrapped");
        UpdateStartupHealth.FramePresented(4);
        Assert.True(UpdateStartupHealth.ReadyToCertify);
    }

    [Fact]
    public void TheHostsOwnFactsDoNotWriteAReceiptUntilTheInterfaceConfirmsWithLaunchToken()
    {
        var priorNonce = Environment.GetEnvironmentVariable(UpdateStartupHealth.NonceVariable);
        var root = Path.Combine(Path.GetTempPath(), "exo-facts-" + Guid.NewGuid().ToString("N"));
        try
        {
            const string nonce = "fedcba9876543210fedcba9876543210";
            Directory.CreateDirectory(Path.Combine(root, "app"));
            var exe = Path.Combine(root, "app", "ExoLauncher.exe");
            File.WriteAllText(exe, "stub");
            File.WriteAllText(
                Path.Combine(root, "update-pending.json"),
                System.Text.Json.JsonSerializer.Serialize(new { schema = 1, nonce, version = "1.2.3", executable = exe }));
            Environment.SetEnvironmentVariable(UpdateStartupHealth.NonceVariable, nonce);

            UpdateStartupHealth.ResetForTests();
            UpdateStartupHealth.LedgerRootOverride = root;
            UpdateStartupHealth.ReceiptTargetOverride = (root, exe);
            UpdateStartupHealth.ShellBootstrapped();
            UpdateStartupHealth.FramePresented(2);
            UpdateStartupHealth.UpdateControlsProbed();
            Assert.True(UpdateStartupHealth.ReadyToCertify);
            Assert.False(UpdateStartupHealth.ReceiptAttempted, "the host cannot certify on its own");
            Assert.False(UpdateStartupHealth.UiCertifiedHealthy("1.2.3", "wrong-token", frames: 2, bootstrappedFrames: 1));
            Assert.False(UpdateStartupHealth.UiCertifiedHealthy("1.2.3", UpdateStartupHealth.LaunchToken, frames: 2, bootstrappedFrames: null));
            Assert.False(UpdateStartupHealth.ReceiptAttempted);
            Assert.True(UpdateStartupHealth.UiCertifiedHealthy("1.2.3", UpdateStartupHealth.LaunchToken, frames: 2, bootstrappedFrames: 1));
            Assert.True(UpdateStartupHealth.ReceiptAttempted);
        }
        finally
        {
            UpdateStartupHealth.ResetForTests();
            Environment.SetEnvironmentVariable(UpdateStartupHealth.NonceVariable, priorNonce);
            try { DeletionGate.DeleteDirectory(root, true); } catch {}
        }
    }
}

[Collection("UpdateStartupHealth")]
public sealed class UiRenderProgressTests : IDisposable
{
    private static readonly DateTime T0 = new(2026, 12, 10, 12, 0, 0, DateTimeKind.Utc);

    public UiRenderProgressTests() => UiRenderProgress.ResetForTests();
    public void Dispose() => UiRenderProgress.ResetForTests();

    [Fact]
    public void AnAdvancingFrameCounterIsNotAHang()
    {
        UiRenderProgress.Record(1, true, T0);
        UiRenderProgress.Record(60, true, T0.AddSeconds(60));
        UiRenderProgress.Record(120, true, T0.AddSeconds(120));
        Assert.False(UiRenderProgress.Hang(T0.AddSeconds(130), out _));
    }

    [Fact]
    public void AVisibleWindowWhoseFramesStopWhileHeartbeatsKeepComingIsAHang()
    {
        UiRenderProgress.Record(1, true, T0);
        var frozen = T0.AddSeconds(5);
        for (var second = 0; second <= 100; second += 5)
            UiRenderProgress.Record(60, true, frozen.AddSeconds(second));
        var stalled = frozen.AddSeconds(100);
        Assert.True(UiRenderProgress.Hang(stalled, out var frames));
        Assert.Equal(60, frames);
        Assert.False(UiRenderProgress.Hang(stalled.AddSeconds(10), out _), "the same stall is reported once");
    }

    [Fact]
    public void AHiddenWindowUsesTheLongerAllowance()
    {
        UiRenderProgress.Record(1, true, T0);
        var hidden = T0.AddSeconds(5);
        for (var second = 0; second <= (int)UiRenderProgress.HiddenHangAfter.TotalSeconds + 60; second += 30)
            UiRenderProgress.Record(60, false, hidden.AddSeconds(second));
        var justPastVisible = hidden.AddSeconds((int)UiRenderProgress.VisibleHangAfter.TotalSeconds + 30);
        Assert.False(UiRenderProgress.Hang(justPastVisible, out _), "a minimised window draws nothing and is not frozen");
        Assert.True(UiRenderProgress.Hang(hidden.AddSeconds((int)UiRenderProgress.HiddenHangAfter.TotalSeconds + 60), out _));
    }

    [Fact]
    public void HiddenRepliesKeepAnIdleWindowAliveButCannotCertifyStartupOrConcealAStall()
    {
        UiRenderProgress.BeginSession(T0);
        UiRenderProgress.Record(1, true, T0);
        var limit = (int)UiRenderProgress.HiddenHangAfter.TotalSeconds;
        for (var second = 1; second <= limit * 2; ++second)
        {
            var now = T0.AddSeconds(second);
            UiRenderProgress.Record(1, false, now, resting: true);
            Assert.False(UiRenderProgress.Hang(now, out _));
        }
        Assert.False(UiRenderProgress.Advanced);

        var lastReply = T0.AddSeconds(limit * 2);
        for (var second = 1; second <= limit; ++second)
        {
            var now = lastReply.AddSeconds(second);
            UiRenderProgress.Record(1, false, now);
            Assert.Equal(second == limit, UiRenderProgress.Hang(now, out var frames, out var visible));
            Assert.False(visible);
            Assert.Equal(1, frames);
        }

        var restored = lastReply.AddSeconds(limit + 1);
        UiRenderProgress.Record(1, true, restored);
        Assert.False(UiRenderProgress.Hang(restored, out _));
        var stalled = restored + UiRenderProgress.VisibleHangAfter;
        UiRenderProgress.Record(1, true, stalled);
        Assert.True(UiRenderProgress.Hang(stalled, out _, out var shown));
        Assert.True(shown);
    }

    [Fact]
    public void AnInterfaceThatStartsInTheTrayIsAliveWhileItAnswersHiddenPolls()
    {
        UiRenderProgress.BeginSession(T0);
        var limit = (int)UiRenderProgress.HiddenHangAfter.TotalSeconds;
        for (var second = 1; second <= limit * 2; ++second)
        {
            var now = T0.AddSeconds(second);
            UiRenderProgress.Record(0, false, now, resting: true);
            Assert.False(UiRenderProgress.Hang(now, out _));
        }
        Assert.False(UiRenderProgress.Advanced);

        var lastReply = T0.AddSeconds(limit * 2);
        for (var second = 1; second <= limit; ++second)
            UiRenderProgress.Record(0, false, lastReply.AddSeconds(second));
        Assert.True(UiRenderProgress.Hang(lastReply.AddSeconds(limit), out var frames, out var visible));
        Assert.Equal(0, frames);
        Assert.False(visible);
    }

    [Fact]
    public void ASilentProcessIsNotReportedAsARenderHang()
    {
        UiRenderProgress.Record(1, true, T0);
        UiRenderProgress.Record(60, true, T0.AddSeconds(60));
        Assert.False(UiRenderProgress.Hang(T0.AddSeconds(60) + TimeSpan.FromHours(2), out _));
    }

    [Fact]
    public void AFreezeOnTheVeryFirstFramesFromWindowShowIsAHang()
    {
        foreach (var stuck in new long[] { 0, 1 })
        {
            UiRenderProgress.ResetForTests();
            UiRenderProgress.BeginSession(T0);
            var last = T0;
            for (var second = 1; second <= 95; second++)
            {
                last = T0.AddSeconds(second);
                UiRenderProgress.Record(stuck, true, last, resting: stuck == 0);
            }
            Assert.True(
                UiRenderProgress.Hang(last, out var frames),
                $"frames stuck at {stuck} from window show with heartbeats arriving is a frozen renderer");
            Assert.Equal(stuck, frames);
            Assert.False(UiRenderProgress.Hang(last.AddSeconds(1), out _), "the same stall is reported once");
        }
    }

    [Fact]
    public void AnIdleWindowWithPresentedFrameAnsweringUnchangedIsNotAHangUntilItStalls()
    {
        UiRenderProgress.BeginSession(T0);
        UiRenderProgress.Record(5, true, T0.AddSeconds(1), resting: false);
        for (var second = 2; second <= 180; second++)
            UiRenderProgress.Record(5, true, T0.AddSeconds(second), resting: true);
        Assert.False(UiRenderProgress.Hang(T0.AddSeconds(180), out _));

        var stalledStart = T0.AddSeconds(181);
        for (var second = 0; second <= 95; second++)
            UiRenderProgress.Record(5, true, stalledStart.AddSeconds(second), resting: false);
        Assert.True(UiRenderProgress.Hang(stalledStart.AddSeconds(95), out var stalledFrames));
        Assert.Equal(5, stalledFrames);
    }

    [Fact]
    public void ADrawAfterAReportedStallStartsANewOne()
    {
        UiRenderProgress.Record(2, true, T0);
        var frozen = T0.AddSeconds(100);
        UiRenderProgress.Record(2, true, frozen);
        Assert.True(UiRenderProgress.Hang(frozen, out _));
        UiRenderProgress.Record(3, true, frozen.AddSeconds(1));
        Assert.False(UiRenderProgress.Hang(frozen.AddSeconds(2), out _), "the loop is drawing again");
        var frozenAgain = frozen.AddSeconds(100);
        UiRenderProgress.Record(3, true, frozenAgain);
        Assert.True(UiRenderProgress.Hang(frozenAgain, out _));
    }
}
