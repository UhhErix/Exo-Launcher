using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class HandOverUiTests
{
    private sealed class FakeClock : IUiHandoverClock
    {
        private readonly object _gate = new();
        private readonly List<(TimeSpan Due, TimeSpan Duration, TaskCompletionSource Tcs)> _waits = new();
        private TimeSpan _now;
        public DateTime UtcNow { get; set; } = new(2026, 12, 14, 12, 0, 0, DateTimeKind.Utc);
        public int DelayCount { get { lock (_gate) return _waits.Count; } }
        public bool HasDelay(TimeSpan duration) { lock (_gate) return _waits.Any(w => w.Duration == duration); }
        public Task Delay(TimeSpan duration, CancellationToken ct)
        {
            var tcs = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            if (ct.IsCancellationRequested) { tcs.TrySetCanceled(ct); return tcs.Task; }
            ct.Register(() => tcs.TrySetCanceled(ct));
            lock (_gate) _waits.Add((_now + duration, duration, tcs));
            return tcs.Task;
        }
        public void Advance(TimeSpan by)
        {
            List<TaskCompletionSource> due = new();
            lock (_gate)
            {
                _now += by;
                var remaining = new List<(TimeSpan, TimeSpan, TaskCompletionSource)>();
                foreach (var wait in _waits)
                {
                    if (wait.Due <= _now) due.Add(wait.Tcs);
                    else remaining.Add(wait);
                }
                _waits.Clear();
                _waits.AddRange(remaining);
            }
            foreach (var tcs in due) tcs.TrySetResult();
        }
    }

    private sealed class FakeProcess
    {
        public int Pid { get; init; }
        public string Pipe { get; init; } = "";
        public string Exe { get; init; } = "";
        public string Snapshot { get; init; } = "";
        public bool Alive { get; set; } = true;
        public bool Promoted { get; set; }
    }

    private sealed class FakeHost : IUiHandoverHost
    {
        private readonly object _gate = new();
        public List<string> Actions { get; } = new();
        public List<string> Logs { get; } = new();
        public List<FakeProcess> Processes { get; } = new();
        public bool OldAlive { get; set; } = true;
        public int OldPid { get; set; } = 100;
        public bool LifecycleBusy { get; set; }
        public string LifecycleReason { get; set; } = "An update is being applied.";
        public bool FailPromote { get; set; }
        public bool RefuseReady { get; set; }
        public Action<string>? OnSendToOld { get; set; }
        public string? YieldData;
        public Action<string>? OnSendToNew { get; set; }
        public Action<string, int>? OnBridgeReady { get; set; }
        public Action? OnBeforePromote { get; set; }
        public int ExistingOldCalls;
        public int ExistingNewCalls;
        public int ClearNativeCalls;
        public int FinishedCalls;
        public int PromotedPid;
        public string? PromotedPipe;
        public bool BridgePromoted;
        public bool BridgeBegun;
        public bool OldUiAlive => OldAlive;
        public int OldUiProcessId => OldPid;
        public bool CanHandOver(out string reason)
        {
            if (LifecycleBusy) { reason = LifecycleReason; Actions.Add("can-hand-over:refused"); return false; }
            reason = "";
            Actions.Add("can-hand-over");
            return true;
        }
        public bool StartNewUi(string exePath, string pipeName, string snapshotJson, out int processId)
        {
            lock (_gate)
            {
                Actions.Add("start:" + pipeName);
                var p = new FakeProcess { Pid = 5000 + Processes.Count + 1, Pipe = pipeName, Exe = exePath, Snapshot = snapshotJson };
                Processes.Add(p);
                processId = p.Pid;
                return true;
            }
        }
        public FakeProcess? ProcessByPid(int pid) { lock (_gate) return Processes.FirstOrDefault(p => p.Pid == pid); }
        public FakeProcess? ProcessByPipe(string pipe) { lock (_gate) return Processes.FirstOrDefault(p => p.Pipe == pipe); }
        public bool IsNewUiAlive(int processId) { lock (_gate) return Processes.Any(p => p.Pid == processId && p.Alive); }
        public void EndNewUi(string pipeName, int processId)
        {
            lock (_gate)
            {
                Actions.Add("end:" + pipeName);
                var p = Processes.FirstOrDefault(x => x.Pipe == pipeName && x.Pid == processId);
                if (p is not null && p.Alive) p.Alive = false;
            }
        }
        public bool TryPromoteNewUi(string pipeName, int processId)
        {
            lock (_gate) Actions.Add("try-promote:" + pipeName);
            OnBeforePromote?.Invoke();
            lock (_gate)
            {
                var p = Processes.FirstOrDefault(x => x.Pipe == pipeName && x.Pid == processId);
                if (FailPromote || p is null || !p.Alive) return false;
                p.Promoted = true;
                PromotedPid = processId;
                PromotedPipe = pipeName;
                return true;
            }
        }
        public bool IsOldUiAlive(int processId) => OldAlive && processId == OldPid;
        public void EndOldUi(string reason)
        {
            lock (_gate)
            {
                Actions.Add("end-old:" + reason);
                if (OldAlive) OldAlive = false;
            }
        }
        public void ExistingExitHandlingForOld(string outcome)
        {
            lock (_gate) { ExistingOldCalls++; Actions.Add("existing-old:" + outcome); }
        }
        public void ExistingExitHandlingForNew(int processId, string pipeName)
        {
            lock (_gate) { ExistingNewCalls++; Actions.Add("existing-new:" + pipeName); }
        }
        public void BridgeBeginHandover() { lock (_gate) { BridgeBegun = true; Actions.Add("bridge-begin"); } }
        public bool BridgeCandidateReady(string pipeName, int processId)
        {
            lock (_gate) Actions.Add("bridge-ready:" + pipeName);
            OnBridgeReady?.Invoke(pipeName, processId);
            return !RefuseReady;
        }
        public void BridgeAbortCandidate(string pipeName) { lock (_gate) Actions.Add("bridge-abort:" + pipeName); }
        public void BridgePromoteCandidate(string pipeName) { lock (_gate) { BridgePromoted = true; Actions.Add("bridge-promote:" + pipeName); } }
        public void ClearNativeStateAfterFailedCandidate() { lock (_gate) { ClearNativeCalls++; Actions.Add("clear-native"); } }
        public void OnHandoverFinished() { lock (_gate) { FinishedCalls++; Actions.Add("finished"); } }
        public void SendToOld(string eventName, object? data)
        {
            lock (_gate)
            {
                Actions.Add("old:" + eventName);
                if (eventName == "ui.handoverYield") YieldData = System.Text.Json.JsonSerializer.Serialize(data);
            }
            OnSendToOld?.Invoke(eventName);
        }
        public void SendToNew(string pipeName, string eventName, object? data)
        {
            lock (_gate) Actions.Add("new:" + eventName);
            OnSendToNew?.Invoke(eventName);
        }
        public void Log(string message) { lock (_gate) Logs.Add(message); }
        public int AliveProcesses { get { lock (_gate) return (OldAlive ? 1 : 0) + Processes.Count(p => p.Alive); } }
        public bool HasAction(string action) { lock (_gate) return Actions.Contains(action); }
        public string[] SnapshotActions() { lock (_gate) return Actions.ToArray(); }
    }

    private static string Snapshot() => "{\"version\":1,\"room\":\"Library\"}";

    private static async Task WaitUntil(Func<bool> condition, string what)
    {
        var deadline = DateTime.UtcNow.AddSeconds(4);
        while (!condition())
        {
            if (DateTime.UtcNow > deadline) throw new TimeoutException(what);
            await Task.Delay(5, TestContext.Current.CancellationToken);
        }
    }

    private static void AutoVerdict(FakeHost host, UiHandover controller)
    {
        host.OnSendToOld = name =>
        {
            if (name == "ui.handoverAsk") controller.OnVerdict(true, null, Snapshot());
        };
    }

    private static void AutoAcks(FakeHost host, UiHandover controller, bool oldExitsOnSwap = true)
    {
        var baseOnOld = host.OnSendToOld;
        host.OnSendToOld = name =>
        {
            baseOnOld?.Invoke(name);
            if (name == "ui.handoverYield")
                controller.OnAck("exo-test", host.OldPid, "yield");
            else if (name == "ui.handoverSwap" && oldExitsOnSwap)
            {
                host.OldAlive = false;
                controller.OnOldExited(host.OldPid);
            }
        };
        host.OnSendToNew = name =>
        {
            if (name == "ui.handoverShow")
            {
                var p = host.Processes.LastOrDefault(x => x.Alive && !x.Promoted);
                if (p is not null) controller.OnAck(p.Pipe, p.Pid, "show");
            }
        };
    }

    private static async Task<FakeProcess> StartAndReady(FakeHost host, UiHandover controller, Task<UiHandoverResult> task)
    {
        await WaitUntil(() => controller.Phase == "ready", "ready phase");
        var p = host.Processes.Last();
        Assert.True(controller.OnNewReady(p.Pipe, p.Pid, UiHandover.ExpectedWireVersion, UiHandover.ExpectedSchemaHash));
        return p;
    }

    private static async Task WaitForSwap(FakeHost host, UiHandover controller, Task<UiHandoverResult> task, FakeClock clock)
    {
        var p = await StartAndReady(host, controller, task);
        await WaitUntil(() => host.HasAction("old:ui.handoverSwap"), "swap message");
        clock.Advance(TimeSpan.FromSeconds(2));
    }

    [Fact]
    public async Task OldExitsDuringVerdictEndsAtOnceAndRunsExistingHandling()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await WaitUntil(() => host.HasAction("old:ui.handoverAsk"), "ask");
        host.OldAlive = false;
        Assert.True(controller.OnOldExited(host.OldPid));
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("old-exited", result.Outcome);
        Assert.Equal(1, host.ExistingOldCalls);
        Assert.DoesNotContain(host.SnapshotActions(), a => a.StartsWith("start:", StringComparison.Ordinal));
        Assert.Equal(1, host.FinishedCalls);
    }

    [Fact]
    public async Task OldExitsDuringReadyWaitThenNewReadyAdoptsWithoutTellingDeadOld()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await WaitUntil(() => controller.Phase == "ready", "ready phase");
        var p = host.Processes.Last();
        host.OldAlive = false;
        Assert.True(controller.OnOldExited(host.OldPid));
        clock.Advance(TimeSpan.FromSeconds(1));
        await Task.Delay(30, TestContext.Current.CancellationToken);
        Assert.False(task.IsCompleted);
        Assert.Equal(0, host.ExistingOldCalls);
        Assert.True(controller.OnNewReady(p.Pipe, p.Pid, UiHandover.ExpectedWireVersion, UiHandover.ExpectedSchemaHash));
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.True(result.Ok, result.Reason);
        Assert.Equal("completed", result.Outcome);
        Assert.Equal(p.Pid, host.PromotedPid);
        Assert.DoesNotContain(host.SnapshotActions(), a => a == "old:ui.handoverYield" || a == "old:ui.handoverShow" || a == "old:ui.handoverSwap");
        Assert.Equal(0, host.ExistingOldCalls);
        Assert.Equal(1, host.AliveProcesses);
    }

    [Fact]
    public async Task OldExitsDuringReadyWaitAndNewDiesRunsExistingOldHandling()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await WaitUntil(() => controller.Phase == "ready", "ready phase");
        var p = host.Processes.Last();
        host.OldAlive = false;
        controller.OnOldExited(host.OldPid);
        Assert.True(controller.OnNewExited(p.Pid));
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal(1, host.ExistingOldCalls);
        Assert.Contains("end:" + p.Pipe, host.SnapshotActions());
        Assert.Equal(0, host.AliveProcesses);
    }

    [Fact]
    public async Task OldExitsDuringReadyWaitAndNewNeverReadyTimesOutThenRunsExistingHandling()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await WaitUntil(() => controller.Phase == "ready", "ready phase");
        host.OldAlive = false;
        controller.OnOldExited(host.OldPid);
        await WaitUntil(() => clock.HasDelay(controller.ReadyTimeout), "ready timer");
        clock.Advance(controller.ReadyTimeout);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("old-exited", result.Outcome);
        Assert.Equal(1, host.ExistingOldCalls);
        Assert.Equal(0, host.AliveProcesses);
    }

    [Fact]
    public async Task NewExitsBeforeReadyLeavesOldUntouchedAndEndsCandidate()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await WaitUntil(() => controller.Phase == "ready", "ready phase");
        var p = host.Processes.Last();
        p.Alive = false;
        Assert.True(controller.OnNewExited(p.Pid));
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("new-exited", result.Outcome);
        Assert.Contains("end:" + p.Pipe, host.SnapshotActions());
        Assert.True(host.OldAlive);
        Assert.Equal(1, host.AliveProcesses);
        Assert.Equal(0, host.PromotedPid);
        Assert.Equal(0, host.ExistingOldCalls);
    }

    [Fact]
    public async Task FailedInitialReplayLeavesTheCurrentInterfaceInCharge()
    {
        var host = new FakeHost { RefuseReady = true };
        var controller = new UiHandover(host, "exo-test", new FakeClock());
        AutoVerdict(host, controller);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        var candidate = await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("replay-failed", result.Outcome);
        Assert.True(host.OldAlive);
        Assert.False(candidate.Alive);
        Assert.False(host.HasAction("old:ui.handoverYield"));
        Assert.True(host.HasAction("bridge-abort:" + candidate.Pipe));
        Assert.Equal(0, host.PromotedPid);
        Assert.Equal(1, host.FinishedCalls);
    }

    [Fact]
    public async Task NewDiesAfterReadyBeforeOldToldAbortsWithOldUntouched()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        host.OnBridgeReady = (_, pid) =>
        {
            var p = host.ProcessByPid(pid)!;
            p.Alive = false;
            Assert.True(controller.OnNewExited(pid));
        };
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("new-exited", result.Outcome);
        Assert.True(host.OldAlive);
        Assert.Equal(1, host.AliveProcesses);
        Assert.DoesNotContain(host.SnapshotActions(), a => a.StartsWith("old:ui.handoverYield", StringComparison.Ordinal));
        Assert.Equal(0, host.PromotedPid);
        Assert.Equal(0, host.ExistingNewCalls);
    }

    [Fact]
    public async Task ARefusedPromotionAfterShowLeavesTheHealthyPrimaryRunning()
    {
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeHost { FailPromote = true };
        var controller = new UiHandover(host, "exo-test", new FakeClock());
        AutoVerdict(host, controller);
        AutoAcks(host, controller);
        var task = controller.HandOverUi("exo-ui.exe", ct);
        var candidate = await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(5), ct);
        Assert.False(result.Ok);
        Assert.Equal("promotion-failed", result.Outcome);
        Assert.True(host.HasAction("new:ui.handoverShow"));
        Assert.False(host.HasAction("old:ui.handoverSwap"));
        Assert.True(host.HasAction("bridge-abort:" + candidate.Pipe));
        Assert.True(host.OldAlive);
        Assert.False(candidate.Alive);
        Assert.False(host.BridgePromoted);
        Assert.Equal(0, host.ExistingOldCalls);
        Assert.Equal(0, host.ExistingNewCalls);
        Assert.Equal(1, host.FinishedCalls);
    }

    [Fact]
    public async Task NewDiesBetweenFlagAndFlipRunsExistingExitHandlingForNew()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        AutoAcks(host, controller, oldExitsOnSwap: false);
        host.OnBeforePromote = () =>
        {
            var p = host.Processes.Last();
            p.Alive = false;
            controller.OnNewExited(p.Pid);
        };
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("new-exited", result.Outcome);
        Assert.Equal(1, host.ExistingNewCalls);
        Assert.Equal(0, host.PromotedPid);
        Assert.Contains(host.SnapshotActions(), a => a.StartsWith("end:", StringComparison.Ordinal));
        Assert.Equal(1, host.FinishedCalls);
    }

    [Fact]
    public async Task HappySequenceShowsNewWhileOldIsStillUpAndRetiresOldAfterPromotion()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        AutoAcks(host, controller);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        var p = await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.True(result.Ok, result.Reason);
        Assert.Equal("completed", result.Outcome);
        var actions = host.SnapshotActions().ToList();
        var yielded = actions.IndexOf("old:ui.handoverYield");
        var show = actions.IndexOf("new:ui.handoverShow");
        var promote = actions.IndexOf("try-promote:" + p.Pipe);
        var swap = actions.IndexOf("old:ui.handoverSwap");
        Assert.True(yielded >= 0 && show > yielded && promote > show && swap > promote, string.Join(",", actions));
        Assert.DoesNotContain("old:ui.handoverShow", actions);
        Assert.Equal($"{{\"pid\":{p.Pid}}}", host.YieldData);
        Assert.Equal(p.Pid, host.PromotedPid);
        Assert.True(host.BridgePromoted);
        Assert.Equal(1, host.AliveProcesses);
        Assert.Equal(1, host.FinishedCalls);
    }

    [Fact]
    public async Task AnInterfaceThatTookOverAnswersTheNextReloadOnItsOwnPipe()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        AutoAcks(host, controller);
        var baseOnOld = host.OnSendToOld;
        host.OnSendToOld = name =>
        {
            if (name == "ui.handoverYield")
                Assert.True(controller.OnAck("exo-test-swap-earlier", host.OldPid, "yield"));
            else baseOnOld?.Invoke(name);
        };
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.True(result.Ok, result.Reason);
        Assert.False(controller.OnAck("exo-test-swap-earlier", host.OldPid + 1000, "yield"));
        Assert.DoesNotContain(host.Logs, l => l.Contains("did not answer in time", StringComparison.Ordinal));
    }
    [Fact]
    public async Task OldIgnoringSwapIsKilledAfterTwoSecondGraceLeavingOneProcess()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        AutoAcks(host, controller, oldExitsOnSwap: false);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        var p = await StartAndReady(host, controller, task);
        await WaitUntil(() => host.HasAction("old:ui.handoverSwap"), "swap message");
        Assert.DoesNotContain(host.SnapshotActions(), a => a.StartsWith("end-old:", StringComparison.Ordinal));
        await WaitUntil(() => clock.HasDelay(controller.OldExitGrace), "old exit grace timer");
        clock.Advance(TimeSpan.FromSeconds(2));
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.True(result.Ok, result.Reason);
        Assert.Contains("end-old:swap", host.SnapshotActions());
        Assert.False(host.OldAlive);
        Assert.Equal(1, host.AliveProcesses);
        Assert.True(host.ProcessByPid(p.Pid)!.Alive);
    }

    [Fact]
    public async Task OldExitsOnSwapDuringRetiringCompletesWithoutKill()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        AutoAcks(host, controller, oldExitsOnSwap: true);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.True(result.Ok);
        Assert.DoesNotContain(host.SnapshotActions(), a => a.StartsWith("end-old:", StringComparison.Ordinal));
        Assert.Equal(1, host.AliveProcesses);
    }

    [Fact]
    public async Task LateHideAckShowsNewAt250msAndStillCompletes()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        AutoAcks(host, controller);
        host.OnSendToOld = name =>
        {
            if (name == "ui.handoverAsk") controller.OnVerdict(true, null, Snapshot());
            else if (name == "ui.handoverSwap") { host.OldAlive = false; controller.OnOldExited(host.OldPid); }
        };
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        var p = await StartAndReady(host, controller, task);
        await WaitUntil(() => clock.HasDelay(controller.AckTimeout), "yield ack timer");
        clock.Advance(TimeSpan.FromMilliseconds(250));
        await WaitUntil(() => host.HasAction("new:ui.handoverShow"), "show message");
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.True(result.Ok, result.Reason);
        Assert.Equal(p.Pid, host.PromotedPid);
        Assert.Equal(1, host.AliveProcesses);
    }

    [Fact]
    public async Task LateShowAckEndsNewAndLeavesOldUntouched()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        host.OnSendToOld = name =>
        {
            if (name == "ui.handoverAsk") controller.OnVerdict(true, null, Snapshot());
            else if (name == "ui.handoverYield") controller.OnAck("exo-test", host.OldPid, "yield");
        };
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await StartAndReady(host, controller, task);
        await WaitUntil(() => host.HasAction("new:ui.handoverShow"), "show message");
        await WaitUntil(() => clock.HasDelay(controller.ShowTimeout), "show ack timer");
        clock.Advance(controller.ShowTimeout);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("show-ack-timeout", result.Outcome);
        var actions = host.SnapshotActions().ToList();
        Assert.DoesNotContain("old:ui.handoverShow", actions);
        Assert.Contains(actions, a => a.StartsWith("end:", StringComparison.Ordinal));
        Assert.DoesNotContain(actions, a => a.StartsWith("try-promote:", StringComparison.Ordinal));
        Assert.True(host.OldAlive);
        Assert.Equal(1, host.AliveProcesses);
        Assert.Equal(0, host.PromotedPid);
    }

    [Fact]
    public async Task OldRefusingAtTheLastMomentEndsNewWithoutPromotion()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        host.OnSendToOld = name =>
        {
            if (name == "ui.handoverAsk") controller.OnVerdict(true, null, Snapshot());
            else if (name == "ui.handoverYield")
                controller.OnAck("exo-test", host.OldPid, "yield-refused");
        };
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("yield-refused", result.Outcome);
        var actions = host.SnapshotActions().ToList();
        Assert.DoesNotContain("old:ui.handoverShow", actions);
        Assert.Contains(actions, a => a.StartsWith("end:", StringComparison.Ordinal));
        Assert.DoesNotContain(actions, a => a.StartsWith("try-promote:", StringComparison.Ordinal));
        Assert.True(host.OldAlive);
        Assert.Equal(0, host.PromotedPid);
        Assert.Equal(1, host.AliveProcesses);
        Assert.Equal(1, host.FinishedCalls);
        Assert.True(host.ClearNativeCalls >= 1);
    }

    [Fact]
    public async Task RevealFailureEndsNewWithoutPromotionAndLeavesOldUntouched()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        host.OnSendToOld = name =>
        {
            if (name == "ui.handoverAsk") controller.OnVerdict(true, null, Snapshot());
            else if (name == "ui.handoverYield") controller.OnAck("exo-test", host.OldPid, "yield");
        };
        host.OnSendToNew = name =>
        {
            if (name == "ui.handoverShow")
            {
                var p = host.Processes.LastOrDefault(x => x.Alive && !x.Promoted);
                if (p is not null) controller.OnAck(p.Pipe, p.Pid, "show-failed");
            }
        };
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("show-failed", result.Outcome);
        Assert.Equal("The new interface could not show its window.", result.Reason);
        var actions = host.SnapshotActions().ToList();
        Assert.DoesNotContain("old:ui.handoverShow", actions);
        Assert.Contains(actions, a => a.StartsWith("end:", StringComparison.Ordinal));
        Assert.DoesNotContain(actions, a => a.StartsWith("try-promote:", StringComparison.Ordinal));
        Assert.DoesNotContain("old:ui.handoverSwap", actions);
        Assert.True(host.OldAlive);
        Assert.Equal(0, host.PromotedPid);
        Assert.Equal(1, host.AliveProcesses);
        Assert.Equal(1, host.FinishedCalls);
        Assert.True(host.ClearNativeCalls >= 1);
    }

    [Theory]
    [InlineData("empty-hash")]
    [InlineData("wrong-pipe")]
    [InlineData("wrong-pid")]
    public async Task ReadyIsAcceptedOnlyOnThatPipeFromThatProcessWithHostSchema(string mode)
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await WaitUntil(() => controller.Phase == "ready", "ready phase");
        var p = host.Processes.Last();
        var accepted = mode switch
        {
            "empty-hash" => controller.OnNewReady(p.Pipe, p.Pid, UiHandover.ExpectedWireVersion, ""),
            "wrong-pipe" => controller.OnNewReady("exo-test-swap-other", p.Pid, UiHandover.ExpectedWireVersion, UiHandover.ExpectedSchemaHash),
            _ => controller.OnNewReady(p.Pipe, p.Pid + 1, UiHandover.ExpectedWireVersion, UiHandover.ExpectedSchemaHash),
        };
        Assert.False(accepted);
        if (mode == "empty-hash")
        {
            var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
            Assert.False(result.Ok);
            Assert.Equal("schema-mismatch", result.Outcome);
        }
        else
        {
            await Task.Delay(30, TestContext.Current.CancellationToken);
            Assert.False(task.IsCompleted);
            AutoAcks(host, controller);
            Assert.True(controller.OnNewReady(p.Pipe, p.Pid, UiHandover.ExpectedWireVersion, UiHandover.ExpectedSchemaHash));
            await WaitUntil(() => host.HasAction("old:ui.handoverSwap"), "swap");
            clock.Advance(TimeSpan.FromSeconds(2));
            var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
            Assert.True(result.Ok, result.Reason);
        }
    }

    [Fact]
    public async Task PipeNameHasRandomPerHandoverPartNotACounter()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        AutoAcks(host, controller);
        var firstTask = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await StartAndReady(host, controller, firstTask);
        var first = await firstTask.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.True(first.Ok);
        var pipe1 = host.Processes[0].Pipe;
        host.OldAlive = true;
        host.OldPid = host.Processes[0].Pid;
        host.Processes[0].Promoted = false;
        AutoVerdict(host, controller);
        AutoAcks(host, controller);
        var secondTask = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await WaitUntil(() => controller.Phase == "ready", "second ready");
        var pipe2 = host.Processes[1].Pipe;
        Assert.NotEqual(pipe1, pipe2);
        Assert.StartsWith("exo-test-swap-", pipe1);
        Assert.Equal(32, pipe1["exo-test-swap-".Length..].Length);
        Assert.Equal(32, pipe2["exo-test-swap-".Length..].Length);
    }

    [Fact]
    public async Task HandoverRefusedWhileUpdateOrRecoveryOwnsLifecycle()
    {
        var clock = new FakeClock();
        var host = new FakeHost { LifecycleBusy = true, LifecycleReason = "An update is being applied." };
        var controller = new UiHandover(host, "exo-test", clock);
        var result = await controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("lifecycle-busy", result.Outcome);
        Assert.Equal("An update is being applied.", result.Reason);
        Assert.DoesNotContain(host.SnapshotActions(), a => a.StartsWith("old:", StringComparison.Ordinal));
        Assert.Equal(0, host.FinishedCalls);
    }

    [Fact]
    public async Task SecondRequestWhileOneRunsIsRefused()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        var first = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await WaitUntil(() => host.HasAction("old:ui.handoverAsk"), "ask");
        var second = await controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        Assert.False(second.Ok);
        Assert.Equal("busy", second.Outcome);
        controller.OnVerdict(false, "A drag is in progress.", null);
        var result = await first.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.Equal("refused", result.Outcome);
        Assert.Equal("A drag is in progress.", result.Reason);
    }

    [Fact]
    public async Task StopDuringVerdictEndsHandoverWithoutStartingAnything()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        using var cts = new CancellationTokenSource();
        var task = controller.HandOverUi("exo-ui.exe", cts.Token);
        await WaitUntil(() => host.HasAction("old:ui.handoverAsk"), "ask");
        cts.Cancel();
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("cancelled", result.Outcome);
        Assert.DoesNotContain(host.SnapshotActions(), a => a.StartsWith("start:", StringComparison.Ordinal));
        Assert.Equal(0, host.PromotedPid);
        Assert.Equal(1, host.FinishedCalls);
        Assert.True(host.OldAlive);
    }

    [Fact]
    public async Task StopDuringReadyWaitEndsCandidateAndNeverPromotes()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        using var cts = new CancellationTokenSource();
        var task = controller.HandOverUi("exo-ui.exe", cts.Token);
        await WaitUntil(() => controller.Phase == "ready", "ready phase");
        var p = host.Processes.Last();
        cts.Cancel();
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("cancelled", result.Outcome);
        Assert.Contains("end:" + p.Pipe, host.SnapshotActions());
        Assert.Equal(0, host.PromotedPid);
        Assert.True(host.OldAlive);
        Assert.Equal(1, host.AliveProcesses);
        Assert.Equal(1, host.FinishedCalls);
    }

    [Fact]
    public async Task NewExitsDuringYieldRunsExistingExitHandlingForNew()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        AutoVerdict(host, controller);
        host.OnSendToOld = name =>
        {
            if (name == "ui.handoverAsk") controller.OnVerdict(true, null, Snapshot());
            else if (name == "ui.handoverYield")
            {
                var p = host.Processes.Last();
                p.Alive = false;
                controller.OnNewExited(p.Pid);
            }
        };
        var task = controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        await StartAndReady(host, controller, task);
        var result = await task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("new-exited", result.Outcome);
        Assert.Equal(1, host.ExistingNewCalls);
        Assert.Equal(0, host.PromotedPid);
    }

    [Fact]
    public void SnapshotValidationEnforcesBoundAndJsonVersion()
    {
        var valid = Snapshot();
        Assert.True(UiSnapshot.IsValid(valid));
        Assert.False(UiSnapshot.IsValid(""));
        Assert.False(UiSnapshot.IsValid("not json"));
        Assert.False(UiSnapshot.IsValid("{}"));
        Assert.False(UiSnapshot.IsValid("{\"version\":\"one\"}"));
        Assert.False(UiSnapshot.IsValid("[]"));
        var huge = "{\"version\":1,\"x\":\"" + new string('a', UiSnapshot.MaxBytes) + "\"}";
        Assert.False(UiSnapshot.IsValid(huge));
    }

    [Fact]
    public async Task InvalidSnapshotFromVerdictIsRefusedAndDoesNotReplaceStoredSnapshot()
    {
        var clock = new FakeClock();
        var host = new FakeHost();
        var controller = new UiHandover(host, "exo-test", clock);
        Assert.True(controller.StoreSnapshot(Snapshot()));
        AutoVerdict(host, controller);
        host.OnSendToOld = name =>
        {
            if (name == "ui.handoverAsk") controller.OnVerdict(true, null, "{\"noVersion\":true}");
        };
        var result = await controller.HandOverUi("exo-ui.exe", TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.Equal("refused", result.Outcome);
        Assert.Equal(Snapshot(), controller.LatestSnapshot);
        Assert.DoesNotContain(host.SnapshotActions(), a => a.StartsWith("start:", StringComparison.Ordinal));
        host.OnSendToOld = _ => controller.StoreSnapshot("bad");
        Assert.False(controller.StoreSnapshot("bad"));
        Assert.Equal(Snapshot(), controller.LatestSnapshot);
    }

    [Fact]
    public void SnapshotFileLivesUnderDataFolderAndIsCleanedOnStartReadAndDelete()
    {
        var dir = Path.Combine(Path.GetTempPath(), "exo-snap-" + Guid.NewGuid().ToString("N"));
        try
        {
            var file = new UiSnapshotFile(dir);
            Assert.Equal(Path.Combine(dir, "ui-handover-snapshot.json"), file.FilePath);
            var p = file.Write(Snapshot());
            Assert.True(File.Exists(p));
            file.Delete();
            Assert.False(File.Exists(p));
            file.Write(Snapshot());
            var leftover = new UiSnapshotFile(dir);
            leftover.CleanupLeftover();
            Assert.False(File.Exists(file.FilePath));
            Parallel.For(0, 20, i =>
            {
                if (i % 2 == 0) file.Write(Snapshot());
                else file.Delete();
            });
            file.Delete();
            Assert.False(File.Exists(file.FilePath));
        }
        finally
        {
            if (Directory.Exists(dir)) ExoLauncher.Helpers.DeletionGate.DeleteDirectory(dir, true);
        }
    }
}
