using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class HandOverProcessTests
{
    private sealed class FakeTarget : IUiProcessTarget
    {
        public int Id { get; set; } = 4242;
        public bool Exited { get; set; }
        public int? Code { get; set; }
        public bool Disposed { get; private set; }
        public bool HasExited => Exited;
        public int? ExitCode => Exited ? Code : null;
        public void DisposeProcess() { Disposed = true; }
    }

    private sealed class FakeSeam : IUiProcessSeam
    {
        public Queue<bool> KillResults { get; } = new();
        public Queue<bool> WaitResults { get; } = new();
        public bool ThrowKill { get; set; }
        public bool ThrowWait { get; set; }
        public int KillCalls;
        public int WaitCalls;
        public List<TimeSpan> Timeouts { get; } = new();
        public List<string> Deleted { get; } = new();
        public bool KillTree(IUiProcessTarget process)
        {
            KillCalls++;
            if (ThrowKill) throw new InvalidOperationException("kill failed");
            return KillResults.Count > 0 ? KillResults.Dequeue() : true;
        }
        public bool WaitForExit(IUiProcessTarget process, TimeSpan timeout)
        {
            WaitCalls++;
            Timeouts.Add(timeout);
            if (ThrowWait) throw new InvalidOperationException("wait failed");
            return WaitResults.Count > 0 ? WaitResults.Dequeue() : false;
        }
        public void DeleteFile(string path) { Deleted.Add(path); }
    }

    [Fact]
    public void EndKillsTreeWaitsTwoSecondsDeletesFileAndDisposes()
    {
        var target = new FakeTarget();
        var seam = new FakeSeam();
        seam.KillResults.Enqueue(true);
        seam.WaitResults.Enqueue(true);
        var warnings = new List<string>();
        var ender = new UiProcessEnder(seam, warnings.Add);
        Assert.True(ender.End(target, "pipe-a", "snap.json", "test"));
        Assert.Equal(1, seam.KillCalls);
        Assert.Equal(1, seam.WaitCalls);
        Assert.Equal(TimeSpan.FromSeconds(2), Assert.Single(seam.Timeouts));
        Assert.Equal(["snap.json"], seam.Deleted);
        Assert.True(target.Disposed);
        Assert.Empty(warnings);
    }

    [Fact]
    public void EndRetriesOnceWarnsWithPidAndPipeAndKeepsFileWhenProcessLives()
    {
        var target = new FakeTarget();
        var seam = new FakeSeam();
        seam.KillResults.Enqueue(false);
        seam.KillResults.Enqueue(false);
        seam.WaitResults.Enqueue(false);
        seam.WaitResults.Enqueue(false);
        var warnings = new List<string>();
        var ender = new UiProcessEnder(seam, warnings.Add);
        Assert.False(ender.End(target, "pipe-b", "snap.json", "candidate"));
        Assert.Equal(2, seam.KillCalls);
        Assert.Equal(2, seam.WaitCalls);
        Assert.Empty(seam.Deleted);
        Assert.True(target.Disposed);
        Assert.Contains(warnings, w => w.Contains("pid=4242", StringComparison.Ordinal) && w.Contains("pipe-b", StringComparison.Ordinal));
    }

    [Fact]
    public void EndSurvivesThrowingKillAndWaitAndStillRetries()
    {
        var target = new FakeTarget();
        var seam = new FakeSeam { ThrowKill = true, ThrowWait = true };
        var warnings = new List<string>();
        var ender = new UiProcessEnder(seam, warnings.Add);
        Assert.False(ender.End(target, "pipe-c", "snap.json", "candidate"));
        Assert.Equal(2, seam.KillCalls);
        Assert.Equal(2, seam.WaitCalls);
        Assert.Empty(seam.Deleted);
        Assert.True(target.Disposed);
        Assert.Contains(warnings, w => w.Contains("kill threw", StringComparison.Ordinal));
        Assert.Contains(warnings, w => w.Contains("wait threw", StringComparison.Ordinal));
        Assert.Contains(warnings, w => w.Contains("still alive", StringComparison.Ordinal) && w.Contains("pipe-c", StringComparison.Ordinal));
    }

    [Fact]
    public void EndUsesBoundedWaitAndDeletesOnlyAfterConfirmedExit()
    {
        var target = new FakeTarget();
        var seam = new FakeSeam();
        seam.WaitResults.Enqueue(false);
        seam.WaitResults.Enqueue(true);
        var warnings = new List<string>();
        var ender = new UiProcessEnder(seam, warnings.Add) { KillWait = TimeSpan.FromSeconds(2) };
        Assert.True(ender.End(target, "pipe-d", "snap.json", "slow"));
        Assert.Equal(2, seam.WaitCalls);
        Assert.All(seam.Timeouts, t => Assert.Equal(TimeSpan.FromSeconds(2), t));
        Assert.Equal(["snap.json"], seam.Deleted);
        Assert.True(target.Disposed);
    }

    [Fact]
    public void EndSkipsKillWhenAlreadyExited()
    {
        var target = new FakeTarget { Exited = true, Code = 0 };
        var seam = new FakeSeam();
        var ender = new UiProcessEnder(seam, _ => { });
        Assert.True(ender.End(target, "pipe-e", "snap.json", "dead"));
        Assert.Equal(0, seam.KillCalls);
        Assert.Equal(0, seam.WaitCalls);
        Assert.Equal(["snap.json"], seam.Deleted);
        Assert.True(target.Disposed);
    }

    [Fact]
    public void LifecycleRulesRefuseHandoverDuringUpdateOrRecoveryAndDeferRecovery()
    {
        Assert.True(RuneHostSession.HandoverAllowedByLifecycle(false, false, false, ExoLauncher.Services.UpdateFlow.State.Idle, false, out _));
        Assert.False(RuneHostSession.HandoverAllowedByLifecycle(false, false, false, ExoLauncher.Services.UpdateFlow.State.Restarting, false, out var reason1));
        Assert.Contains("update", reason1, StringComparison.OrdinalIgnoreCase);
        Assert.False(RuneHostSession.HandoverAllowedByLifecycle(false, false, true, ExoLauncher.Services.UpdateFlow.State.Idle, false, out var reason2));
        Assert.Contains("restart", reason2, StringComparison.OrdinalIgnoreCase);
        Assert.False(RuneHostSession.HandoverAllowedByLifecycle(false, false, false, ExoLauncher.Services.UpdateFlow.State.Applying, false, out _));
        Assert.False(RuneHostSession.HandoverAllowedByLifecycle(false, false, false, ExoLauncher.Services.UpdateFlow.State.Idle, true, out var reason3));
        Assert.Contains("already running", reason3, StringComparison.OrdinalIgnoreCase);
        Assert.True(RuneHostSession.RecoveryDefersForLifecycle(true, false, ExoLauncher.Services.UpdateFlow.State.Idle));
        Assert.True(RuneHostSession.RecoveryDefersForLifecycle(false, true, ExoLauncher.Services.UpdateFlow.State.Idle));
        Assert.True(RuneHostSession.RecoveryDefersForLifecycle(false, false, ExoLauncher.Services.UpdateFlow.State.Applying));
        Assert.False(RuneHostSession.RecoveryDefersForLifecycle(false, false, ExoLauncher.Services.UpdateFlow.State.Idle));
        Assert.True(RuneHostSession.RecoveryRunsOnSurvivor(true, true));
        Assert.False(RuneHostSession.RecoveryRunsOnSurvivor(false, true));
        Assert.False(RuneHostSession.RecoveryRunsOnSurvivor(true, false));
    }

    [Fact]
    public void RecoveryDeferredDuringHandoverDoesNotStartASecondInterfaceAndRunsOnceOnSurvivor()
    {
        var starts = 0;
        var handoverRunning = true;
        var deferred = false;
        for (var signal = 0; signal < 2; signal++)
        {
            if (RuneHostSession.RecoveryDefersForLifecycle(handoverRunning, false, ExoLauncher.Services.UpdateFlow.State.Idle))
                deferred = true;
            else
                starts++;
        }
        Assert.Equal(0, starts);
        Assert.True(deferred);
        handoverRunning = false;
        var survivorAlive = true;
        Assert.True(RuneHostSession.RecoveryRunsOnSurvivor(survivorAlive, deferred));
        Assert.Equal(0, starts);
        Assert.Equal(0, starts);
    }

    [Fact]
    public void StderrBuffersStaySeparatePerProcess()
    {
        var oldProcess = new UiStderrBuffer();
        var newProcess = new UiStderrBuffer();
        oldProcess.Add("old line");
        newProcess.Add("new line");
        Assert.Equal(["old line"], oldProcess.SnapshotAndClear());
        Assert.Equal(["new line"], newProcess.Snapshot());
        Assert.Empty(oldProcess.Snapshot());
    }

    [Fact]
    public void SnapshotRestartTrackerClearsOnceAfterPoisonAndKeepsAfterHealthy()
    {
        var tracker = new UiSnapshotRestartTracker();
        tracker.Started(10, usedSnapshot: true);
        Assert.True(tracker.UsedSnapshot(10));
        Assert.True(tracker.NoteExit(10, 7));
        Assert.False(tracker.NoteExit(10, 7));
        tracker.Started(20, usedSnapshot: false);
        Assert.False(tracker.UsedSnapshot(20));
        Assert.False(tracker.NoteExit(20, 7));
        tracker.Started(30, usedSnapshot: true);
        tracker.Healthy(30);
        Assert.False(tracker.UsedSnapshot(30));
        Assert.False(tracker.NoteExit(30, 7));
        tracker.Started(40, usedSnapshot: true);
        Assert.False(tracker.NoteExit(40, 0));
        Assert.False(tracker.UsedSnapshot(40));
    }
}
