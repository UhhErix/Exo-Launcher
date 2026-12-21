using System.Text.Json;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection("OverlayMonitorHost")]
public sealed class FpsSessionTests
{
    private sealed class Release(Action release) : IDisposable
    {
        public void Dispose() => release();
    }

    private sealed class Fake : IFpsPlatform
    {
        public AppSettings Settings = new();
        public List<FpsCounter.Status> States = [];
        public List<FpsCounter.Line> Lines = [];
        public int Traces, Timers, Samplers, Checks, Prompts, Starts, Reads, PerfChecks, StaleStops, TraceDisposes;
        public int BatteryReads, BatteryActive, BatteryMax;
        public bool BlockBattery, DisposedDuringBatteryRead;
        public ManualResetEventSlim BatteryEntered = new(false);
        public ManualResetEventSlim BatteryRelease = new(false);
        public bool BlockStaleStop, StaleStarted;
        public ManualResetEventSlim StaleRelease = new(false);
        public ManualResetEventSlim StaleDone = new(false);
        public int Front = 10;
        public long Screen = 42;
        public long Now { get; set; }
        public PresentTrace.Permission? Permission;
        public bool Allowed = true;
        public bool InPerf;
        public Func<string?> Prompt = () => null;
        public int Error, WatchError, KernelError;
        public Exception? ForegroundError;
        public string StartOperation = "real start";
        public string KernelOperation = "provider enable DxgKrnl";
        public List<string> Warnings = [];
        public Action Tick = () => throw new InvalidOperationException();
        public List<int> Pids = [];
        public FpsReading Reading = new(142, 118, true);
        public string Paced = "";
        public FpsCounter Counter() => new(() => Settings, apply => apply(Settings), this, States.Add, Lines.Add, () => { }, Warnings.Add);
        public bool MayTrace() { Checks++; return Permission?.MayTrace() ?? Allowed; }
        public bool InPerformanceLogUsers() { PerfChecks++; return InPerf; }
        public void StartStaleStop()
        {
            StaleStarted = true;
            _ = Task.Run(() =>
            {
                try { StopStale(); }
                finally { StaleDone.Set(); }
            });
        }
        public bool WaitForStaleStop(TimeSpan timeout) => !StaleStarted || StaleDone.Wait(timeout);
        private void StopStale()
        {
            StaleStops++;
            if (BlockStaleStop) StaleRelease.Wait(TimeSpan.FromSeconds(5));
        }
        public Action? Joining, DelayFirst;
        public string? Ask(Func<bool> current)
        {
            var number = Interlocked.Increment(ref Prompts);
            if (Permission is null) return Prompt();
            var checks = 0;
            return Permission.Ask(() =>
            {
                if (number == 2) Joining?.Invoke();
                if (number == 1 && ++checks == 2) DelayFirst?.Invoke();
                return current();
            });
        }
        public void Denied(string operation) => Permission?.Denied(operation);
        public (int, long) Foreground() => ForegroundError is { } error ? throw error : (Front, Screen);

        public IFpsTrace Start()
        {
            Starts++;
            if (Error != 0) throw new PresentTrace.TraceError(StartOperation, Error);
            Traces++;
            return new Trace(this);
        }

        private sealed class Trace(Fake host) : IFpsTrace
        {
            public void Watch(IReadOnlyCollection<int> pids)
            {
                if (host.WatchError != 0) throw new PresentTrace.TraceError("provider enable DXGI", host.WatchError);
                host.Pids = [.. pids];
            }
            public FpsReading Read(int front, bool withLow)
            {
                if (host.KernelError != 0) throw new PresentTrace.TraceError(host.KernelOperation, host.KernelError);
                Assert.Equal(host.Front, front);
                return host.Reading with { Low = withLow ? host.Reading.Low : null };
            }
            public string Pace()
            {
                var paced = host.Paced;
                host.Paced = "";
                return paced;
            }
            public void Dispose()
            {
                host.Traces--;
                host.TraceDisposes++;
            }
        }

        public IDisposable EveryHalfSecond(Action tick)
        {
            Timers++;
            Tick = tick;
            return new Release(() => Timers--);
        }

        public IFpsSensors Sensors()
        {
            Samplers++;
            return new Sampler(this);
        }

        private sealed class Sampler(Fake host) : IFpsSensors
        {
            public (int? Use, int? Temperature, long? MemoryBytes) Gpu(bool use, bool temperature, bool memory)
            {
                Assert.True(use);
                Assert.False(temperature);
                Assert.False(memory);
                host.Reads++;
                return (61, null, null);
            }
            public int? CpuUse() => 34;
            public double? RamGb() => 12.3;
            public (string, int)? LowestBattery()
            {
                host.BatteryReads++;
                var active = Interlocked.Increment(ref host.BatteryActive);
                int seen;
                while (active > (seen = Volatile.Read(ref host.BatteryMax))
                    && Interlocked.CompareExchange(ref host.BatteryMax, active, seen) != seen) { }
                host.BatteryEntered.Set();
                if (host.BlockBattery) host.BatteryRelease.Wait(TimeSpan.FromSeconds(5));
                Interlocked.Decrement(ref host.BatteryActive);
                return ("MOUSE", 82);
            }
            public void Dispose()
            {
                if (host.BatteryActive > 0) host.DisposedDuringBatteryRead = true;
                host.Samplers--;
            }
        }

        public void Idle() => Assert.Equal((0, 0, 0), (Traces, Timers, Samplers));
    }

    private static PresentTrace.Probe Probe(Func<int> start, Func<bool>? active = null) =>
        new(() => (start(), 42), (_, _, _) => 0, _ => 0, active ?? (() => false));

    [Theory]
    [InlineData(0)]
    [InlineData(183)]
    [InlineData(5)]
    public void Snapshots_share_one_probe_until_permission_is_requested(int result)
    {
        int probes = 0;
        var f = new Fake();
        f.Permission = new(Probe(() => { probes++; return result; }), () => { result = 0; return (null, 0); });
        using var counter = f.Counter();
        for (var i = 0; i < 50; i++)
            Assert.Equal(result != 0, counter.Configure(new()).NeedsPermission);
        Assert.Equal(1, probes);
        var denied = result != 0;
        Assert.False(counter.Configure(new(On: true)).NeedsPermission);
        Assert.Equal(denied ? 2 : 1, probes);
        Assert.Equal(denied ? 1 : 0, f.Prompts);
    }

    [Theory]
    [InlineData(3, null, 0, "Windows couldn’t grant permission to count frames.")]
    [InlineData(0, null, 0, null)]
    [InlineData(0, null, 1450, "Windows couldn’t start counting frames. Try again.")]
    [InlineData(0, null, 5, "Windows granted permission, but still refused to start counting. Signing out and back in may fix it.")]
    [InlineData(0, "Windows' permission was declined, so nothing changed.", 5, "Windows' permission was declined, so nothing changed.")]
    public void Permission_request_reports_the_step_and_probe_outcome(int exit, string? error, int after, string? expected)
    {
        var result = PresentTrace.AccessDenied;
        var f = new Fake { Permission = new(Probe(() => result), () => { result = after; return (error, exit); }) };
        using var counter = f.Counter();
        var status = counter.Configure(new(On: true));
        Assert.Equal(1, f.Prompts);
        Assert.Equal(expected, status.Message);
        Assert.Equal(expected == null ? "on" : "refused", status.State);
    }

    [Theory]
    [InlineData(false, "This account doesn’t have permission to count frames yet.")]
    [InlineData(true, "Sign out of Windows and back in to turn this on.")]
    public void A_saved_switch_without_permission_says_so_after_a_restart(bool inGroup, string message)
    {
        var f = new Fake { Allowed = false, InPerf = inGroup };
        f.Settings.FpsCounter = true;
        using var counter = f.Counter();
        var status = counter.Configure(new());
        Assert.Equal(("refused", true, message, !inGroup), (status.State, status.On, status.Message, status.NeedsPermission));
        f.Allowed = true;
        status = counter.Configure(new());
        Assert.Equal(("on", null), (status.State, status.Message));
    }

    [Fact]
    public void A_saved_switch_is_not_called_refused_while_an_old_session_is_still_being_stopped()
    {
        var f = new Fake { Allowed = false, BlockStaleStop = true };
        f.Settings.FpsCounter = true;
        using var counter = f.Counter();
        f.StartStaleStop();
        Assert.Equal("on", counter.Configure(new()).State);
        f.StaleRelease.Set();
        Assert.True(f.StaleDone.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
        Assert.Equal("refused", counter.Configure(new()).State);
    }

    [Fact]
    public void A_denied_start_requires_another_prompt_even_after_a_successful_probe()
    {
        var f = new Fake { Permission = new(Probe(() => 0), () => (null, 0)), Error = PresentTrace.AccessDenied };
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        Assert.Equal("Windows refused permission to count frames.", f.States.Last().Message);
        Assert.True(f.States.Last().NeedsPermission);
        counter.Configure(new(On: false));
        f.Error = 0;
        Assert.Equal("on", counter.Configure(new(On: true)).State);
        Assert.Equal(1, f.Prompts);
    }

    [Theory]
    [InlineData(2, "DXGI")]
    [InlineData(3, "D3D9")]
    [InlineData(4, "DxgKrnl")]
    public void Partial_provider_grant_is_retried_in_this_process_and_after_restart(int step, string provider)
    {
        string[] ids = ["ca11c036-0102-4a2d-a6ad-f03cfed5d3c9", "783aca0a-790e-4d7f-8451-aa850511c6b9", "802ec45a-1e99-4b83-9920-87c98277ba9d"];
        foreach (var restart in new[] { false, true })
        {
            var f = new Fake();
            var complete = false;
            int grants = 0, stops = 0;
            var toggles = new List<(Guid, bool)>();
            PresentTrace.Permission NewPermission() => new(new(() => (0, 42), (handle, id, enable) =>
            {
                Assert.Equal(42UL, handle);
                toggles.Add((id, enable));
                return !complete && enable && id == Guid.Parse(ids[step - 2]) ? 5 : 0;
            }, _ => { stops++; return 0; }, () => false), () => (null, (complete = ++grants > 1) ? 0 : step), f.Warnings.Add);
            f.Permission = NewPermission();
            using var counter = f.Counter();
            Assert.True(counter.Configure(new()).NeedsPermission);
            Assert.Equal($"Overlay monitor: probe: enable {provider} returned 5.", Assert.Single(f.Warnings));
            Assert.Equal(1, stops);
            var refused = counter.Configure(new(On: true));
            Assert.Equal("refused", refused.State);
            Assert.True(refused.NeedsPermission);
            Assert.Equal($"Overlay monitor: grant step {step} returned {step}.", f.Warnings[1]);
            Assert.Equal(2, f.Warnings.Count);
            Assert.Equal(1, stops);
            counter.Configure(new(On: false));
            if (restart) f.Permission = NewPermission();
            toggles.Clear();
            Assert.Equal("on", counter.Configure(new(On: true)).State);
            Assert.Equal(2, grants);
            Assert.True(complete);
            Assert.Equal(ids.SelectMany(id => new[] { (Guid.Parse(id), true), (Guid.Parse(id), false) }), toggles.TakeLast(6));
            counter.Follow([Game()]);
            f.Tick();
            Assert.Equal(142, Assert.Single(f.Lines).Fps);
        }
    }

    [Theory]
    [InlineData("real start")]
    [InlineData("consumer open")]
    [InlineData("provider enable DXGI")]
    [InlineData("provider enable DxgKrnl")]
    public void Every_real_denial_warns_once_then_retry_counts(string operation)
    {
        var f = new Fake { StartOperation = operation };
        if (operation == "provider enable DXGI") f.WatchError = 5;
        else if (operation == "provider enable DxgKrnl") f.KernelError = 5;
        else f.Error = 5;
        f.Permission = new(Probe(() => 0), () => { f.Error = f.WatchError = f.KernelError = 0; return (null, 0); });
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        if (f.KernelError == 5) f.Tick();
        Assert.Equal($"Overlay monitor: {operation} returned 5.", Assert.Single(f.Warnings));
        Assert.Equal("refused", f.States.Last().State);
        Assert.True(f.States.Last().NeedsPermission);
        f.Idle();
        Assert.Equal("on", counter.Configure(new(On: true)).State);
        Assert.Equal(1, f.Prompts);
        counter.Follow([Game()]);
        f.Tick();
        Assert.Equal(142, Assert.Single(f.Lines).Fps);
    }

    [Fact]
    public void An_unrelated_access_denied_does_not_take_the_permission_away()
    {
        var f = new Fake();
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        f.Tick();
        f.ForegroundError = new System.ComponentModel.Win32Exception(PresentTrace.AccessDenied);
        f.Tick();
        Assert.Equal("Overlay monitor: update returned 5.", Assert.Single(f.Warnings));
        Assert.DoesNotContain(f.States, state => state.State == "refused");
        Assert.Equal(("on", false), (counter.Configure(new()).State, counter.Configure(new()).NeedsPermission));
        Assert.Equal(0, f.Prompts);
    }

    [Theory]
    [InlineData("provider enable DxgKrnl")]
    [InlineData("provider disable DxgKrnl")]
    public void A_denied_kernel_switch_while_counting_is_named_and_refused(string operation)
    {
        var f = new Fake { KernelOperation = operation };
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        f.Tick();
        f.KernelError = PresentTrace.AccessDenied;
        f.Tick();
        Assert.Equal($"Overlay monitor: {operation} returned 5.", Assert.Single(f.Warnings));
        Assert.Equal("refused", f.States.Last().State);
    }

    [Fact]
    public void Unexpected_grant_error_logs_type_and_number_only()
    {
        var error = new InvalidOperationException("private account");
        var f = new Fake { Allowed = false, Prompt = () => throw error };
        using var counter = f.Counter();
        Assert.Equal("Windows couldn’t grant permission to count frames.", counter.Configure(new(On: true)).Message);
        Assert.Equal($"Overlay monitor: Ask InvalidOperationException returned {error.HResult}.", Assert.Single(f.Warnings));
    }

    [Theory]
    [InlineData(5, "Windows granted permission, but still refused to start counting. Signing out and back in may fix it.")]
    [InlineData(1450, "Windows couldn’t start counting frames. Try again.")]
    public void Failed_probe_uses_the_code_for_the_sentence_and_warning(int code, string sentence)
    {
        var warnings = new List<string>();
        var access = new PresentTrace.Permission(Probe(() => code), () => (null, 0), warnings.Add);
        Assert.Equal(sentence, access.Ask(() => true));
        Assert.False(access.MayTrace());
        Assert.Equal($"Overlay monitor: probe: start returned {code}.", Assert.Single(warnings));
    }

    [Fact]
    public void Only_an_active_local_session_skips_the_probe()
    {
        var permission = new PresentTrace.Permission(Probe(() => throw new InvalidOperationException(), () => true), () => (null, 0));
        Assert.True(permission.MayTrace());
    }

    [Fact]
    public void Probe_disable_and_stop_failures_preserve_the_first_error_and_retry_only_our_handle()
    {
        foreach (var disable in new[] { 0, 5 })
        {
            var warnings = new List<string>();
            var handles = new List<ulong>();
            var probe = new PresentTrace.Probe(() => (0, 77), (_, _, on) => on ? 0 : disable,
                handle => { handles.Add(handle); return handles.Count == 1 ? 1450 : 0; }, () => false);
            var permission = new PresentTrace.Permission(probe, () => (null, 0), warnings.Add);
            var sentence = permission.Ask(() => true);
            Assert.Equal(disable == 5 ? "Windows granted permission, but still refused to start counting. Signing out and back in may fix it."
                : "Windows couldn’t start counting frames. Try again.", sentence);
            Assert.False(permission.MayTrace());
            if (disable == 5) Assert.Equal("Overlay monitor: probe: disable DXGI returned 5.", warnings[0]);
            Assert.Equal("Overlay monitor: probe: stop returned 1450.", warnings.Last());
            Assert.Equal(disable == 5 ? 2 : 1, warnings.Count);
            using var trace = permission.Start(() =>
            {
                Assert.Equal([77UL, 77UL], handles);
                return (PresentTrace.ForTest(() => { }, _ => { }, () => 0), 0, "real start");
            }, out var error, out _);
            Assert.Equal(0, error);
            Assert.NotNull(trace);
            Assert.Equal(0, permission.StopStale(() => throw new InvalidOperationException("foreign session")));
        }
    }

    [Fact]
    public async Task Blocked_stale_stop_keeps_status_and_start_bounded()
    {
        var access = new PresentTrace.Permission(Probe(() => 0), () => (null, 0));
        using var entered = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        var ct = TestContext.Current.CancellationToken;
        var stale = Task.Run(() => access.StopStale(() =>
        {
            entered.Set();
            release.Wait(TimeSpan.FromSeconds(10), ct);
            return 0;
        }), ct);
        try
        {
            Assert.True(entered.Wait(TimeSpan.FromSeconds(5), ct));
            await Task.Delay(2050, ct);
            var blocked = Task.Run(() =>
            {
                Assert.False(access.MayTrace());
                Assert.Null(access.Start(() => throw new InvalidOperationException(), out var code, out _));
                Assert.Equal(PresentTrace.Busy, code);
            }, ct);
            await blocked.WaitAsync(TimeSpan.FromSeconds(1), ct);
        }
        finally { release.Set(); await stale; }
        Assert.True(access.MayTrace());
        using var trace = access.Start(() => (PresentTrace.ForTest(() => { }, _ => { }, () => 0), 0, "real start"), out var error, out _);
        Assert.Equal(0, error);
        Assert.NotNull(trace);
        Assert.Equal(0, access.StopStale(() => throw new InvalidOperationException("new trace")));
    }

    [Fact]
    public async Task Quick_off_on_joins_the_grant_and_late_first_completion_cannot_override_denial()
    {
        using var entered = new ManualResetEventSlim();
        using var joined = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        using var finishFirst = new ManualResetEventSlim();
        var ct = TestContext.Current.CancellationToken;
        var f = new Fake();
        int grants = 0, result = 5;
        f.Permission = new(Probe(() => result), () =>
        {
            Interlocked.Increment(ref grants);
            entered.Set();
            release.Wait(TimeSpan.FromSeconds(10), ct);
            result = 0;
            return (null, 0);
        });
        f.Joining = joined.Set;
        f.DelayFirst = () => finishFirst.Wait(TimeSpan.FromSeconds(10), ct);
        using var counter = f.Counter();
        var first = Task.Run(() => counter.Configure(new(On: true)), ct);
        Assert.True(entered.Wait(TimeSpan.FromSeconds(5), ct));
        counter.Configure(new(On: false));
        var second = Task.Run(() => counter.Configure(new(On: true)), ct);
        try
        {
            Assert.True(joined.Wait(TimeSpan.FromSeconds(5), ct));
            release.Set();
            Assert.Equal("on", (await second.WaitAsync(TimeSpan.FromSeconds(5), ct)).State);
            Assert.Equal(1, grants);
            f.Error = 5;
            counter.Follow([Game()]);
            Assert.True(f.States.Last().NeedsPermission);
        }
        finally { release.Set(); finishFirst.Set(); await first; await second; }
        Assert.True(counter.Configure(new()).NeedsPermission);
        Assert.Equal("refused", f.States.Last().State);
    }

    [Fact]
    public async Task Disposed_counter_discards_grant_before_cache_write()
    {
        using var entered = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        var ct = TestContext.Current.CancellationToken;
        int result = 5;
        var f = new Fake { Permission = new(Probe(() => result), () =>
        {
            entered.Set();
            release.Wait(TimeSpan.FromSeconds(10), ct);
            result = 0;
            return (null, 0);
        }) };
        using var counter = f.Counter();
        var request = Task.Run(() => counter.Configure(new(On: true)), ct);
        Assert.True(entered.Wait(TimeSpan.FromSeconds(5), ct));
        counter.Dispose();
        release.Set();
        await request;
        Assert.False(f.Permission.MayTrace());
        Assert.Equal("waiting", Assert.Single(f.States).State);
    }

    [Fact]
    public void Timed_out_grant_stays_single_until_the_process_finishes()
    {
        using var release = new ManualResetEventSlim();
        using var finished = new ManualResetEventSlim();
        var ct = TestContext.Current.CancellationToken;
        var warnings = new List<string>();
        int grants = 0;
        var permission = new PresentTrace.Permission(Probe(() => 0), () =>
        {
            Interlocked.Increment(ref grants);
            release.Wait(TimeSpan.FromSeconds(5), ct);
            finished.Set();
            return (null, 0);
        }, warnings.Add, TimeSpan.FromMilliseconds(150));
        try
        {
            for (int i = 0; i < 2; i++)
                Assert.Equal("Windows didn't finish the change in time. Try again.", permission.Ask(() => true));
            Assert.Equal(1, grants);
            Assert.Equal("Overlay monitor: grant timeout returned 1460.", warnings[0]);
        }
        finally { release.Set(); Assert.True(finished.Wait(TimeSpan.FromSeconds(5), ct)); }
    }

    [Fact]
    public async Task A_grant_that_fails_is_logged_once_whoever_waits_and_the_next_request_works()
    {
        using var release = new ManualResetEventSlim();
        var ct = TestContext.Current.CancellationToken;
        var warnings = new System.Collections.Concurrent.ConcurrentQueue<string>();
        var error = new InvalidOperationException("private account");
        int grants = 0;
        var permission = new PresentTrace.Permission(Probe(() => 0), () =>
        {
            if (Interlocked.Increment(ref grants) > 2) return (null, 0);
            release.Wait(TimeSpan.FromSeconds(10), ct);
            throw error;
        }, warnings.Enqueue, TimeSpan.FromMilliseconds(150));
        var fault = $"Overlay monitor: grant InvalidOperationException returned {error.HResult}.";

        for (int i = 0; i < 2; i++)
            Assert.Equal("Windows didn't finish the change in time. Try again.", permission.Ask(() => true));
        Assert.Equal("Overlay monitor: grant timeout returned 1460.", Assert.Single(warnings));
        release.Set();
        for (int i = 0; i < 250 && warnings.Count < 2; i++) await Task.Delay(20, ct);
        Assert.Equal(["Overlay monitor: grant timeout returned 1460.", fault], warnings);
        Assert.Equal(1, grants);

        release.Reset();
        int entered = 0;
        string? Join() => permission.Ask(() => { Interlocked.Increment(ref entered); return true; });
        var waiters = new[] { Task.Run(Join, ct), Task.Run(Join, ct) };
        for (int i = 0; i < 250 && Volatile.Read(ref entered) < 2; i++) await Task.Delay(20, ct);
        Assert.Equal(2, Volatile.Read(ref entered));
        release.Set();
        foreach (var waiter in waiters)
            Assert.Equal("Windows couldn’t grant permission to count frames.", await waiter.WaitAsync(TimeSpan.FromSeconds(5), ct));
        Assert.Equal(2, grants);
        Assert.Equal(2, warnings.Count(w => w == fault));
        Assert.Equal(3, warnings.Count);

        Assert.Null(permission.Ask(() => true));
        Assert.True(permission.MayTrace());
        Assert.Equal(3, warnings.Count);
    }

    [Fact]
    public async Task A_request_during_cleanup_is_refused_with_a_warning()
    {
        var warnings = new List<string>();
        var access = new PresentTrace.Permission(Probe(() => 0), () => (null, 0), warnings.Add);
        using var entered = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        var ct = TestContext.Current.CancellationToken;
        var stale = Task.Run(() => access.StopStale(() =>
        {
            entered.Set();
            release.Wait(TimeSpan.FromSeconds(10), ct);
            return 0;
        }), ct);
        try
        {
            Assert.True(entered.Wait(TimeSpan.FromSeconds(5), ct));
            Assert.Equal("Windows couldn’t start counting frames. Try again.", access.Ask(() => true));
            Assert.Equal("Overlay monitor: stale stop returned 170.", Assert.Single(warnings));
        }
        finally { release.Set(); await stale; }
        Assert.Null(access.Ask(() => true));
        Assert.Single(warnings);
    }

    [Fact]
    public async Task A_retained_probe_session_that_hangs_on_stop_does_not_hold_the_start()
    {
        using var entered = new ManualResetEventSlim();
        using var release = new ManualResetEventSlim();
        var ct = TestContext.Current.CancellationToken;
        int stops = 0;
        var probe = new PresentTrace.Probe(() => (0, 77), (_, _, _) => 0, _ =>
        {
            if (Interlocked.Increment(ref stops) == 1) return 1450;
            entered.Set();
            release.Wait(TimeSpan.FromSeconds(10), ct);
            return 0;
        }, () => false);
        var access = new PresentTrace.Permission(probe, () => (null, 0), _ => { }, staleWait: TimeSpan.FromMilliseconds(150));
        Assert.False(access.MayTrace());
        try
        {
            var blocked = Task.Run(() =>
            {
                Assert.Null(access.Start(() => throw new InvalidOperationException(), out var code, out var operation));
                Assert.Equal((PresentTrace.Busy, "stale stop"), (code, operation));
            }, ct);
            await blocked.WaitAsync(TimeSpan.FromSeconds(2), ct);
            Assert.True(entered.IsSet);
            Assert.Null(access.Start(() => throw new InvalidOperationException(), out var again, out _));
            Assert.Equal(PresentTrace.Busy, again);
        }
        finally { release.Set(); }
        PresentTrace? trace = null;
        var error = PresentTrace.Busy;
        for (int i = 0; i < 100 && trace is null; i++)
        {
            trace = access.Start(() => (PresentTrace.ForTest(() => { }, _ => { }, () => 0), 0, "real start"), out error, out _);
            if (trace is null) await Task.Delay(20, ct);
        }
        using (trace)
        {
            Assert.Equal(0, error);
            Assert.NotNull(trace);
        }
        Assert.Equal(2, stops);
    }
    private static FpsCounter.Game Game(string title = "Hades", int pid = 10) =>
        new(new GameEntry { Id = "steam:" + pid, Title = title, Store = StoreKind.Steam }, [pid, pid + 1]);

    [Fact]
    public void OffNoGameBackgroundAndSuppressedNeverStartAnything()
    {
        var f = new Fake();
        f.Settings.FpsCounterHideOverBuiltIn = true;
        using var counter = f.Counter();
        Assert.Equal("off", counter.Configure(new()).State);
        counter.Follow([Game()]);
        Assert.Equal(1, f.Checks);
        var on = counter.Configure(new(On: true));
        Assert.True(on.HideOverBuiltIn);
        Assert.True(on.On);
        Assert.Equal("on", on.State);
        Assert.Equal(0, f.Prompts);
        counter.Follow([]);
        counter.Follow([Game(pid: 20)]);
        counter.Follow([Game("Rocket League")]);
        f.Idle();
        Assert.Equal(0, f.Starts);
        Assert.Empty(f.Lines);
        counter.Configure(new(Items: ["low"]));
        counter.Follow([Game("Rocket League")]);
        f.Tick();
        Assert.Equal(" · 118 LOW", Assert.Single(f.Lines).Extra);
        Assert.Equal(0, f.Samplers);
        counter.Follow([]);
        f.Idle();
        Assert.Null(f.Lines.Last().Fps);
    }

    [Fact]
    public void Every_state_reaches_the_ui_with_its_sentence_and_settings()
    {
        var f = new Fake { Allowed = false };
        using var counter = f.Counter();
        f.Settings.FpsCounterPosition = "left";
        f.Settings.FpsCounterItems = ["gpu", "low", "nonsense"];
        var off = counter.Configure(new());
        Assert.Equal(("off", false, null, "left"), (off.State, off.On, off.Message, off.Position));
        Assert.Equal(["low", "gpu"], off.Items);
        Assert.False(off.HideOverBuiltIn);
        Assert.True(off.NeedsPermission);
        f.Prompt = () => "Windows' permission was declined, so nothing changed.";
        var refused = counter.Configure(new(On: true));
        Assert.Equal(("refused", true, "Windows' permission was declined, so nothing changed."), (refused.State, refused.On, refused.Message));
        Assert.True(refused.NeedsPermission);
        Assert.True(f.Settings.FpsCounter);
        using (var payload = JsonDocument.Parse(ExoBridgeProtocol.SerializeEventUtf8("fps.state", refused)))
        {
            var data = payload.RootElement.GetProperty("data");
            Assert.Equal("refused", data.GetProperty("state").GetString());
            Assert.True(data.GetProperty("on").GetBoolean());
            Assert.Equal("Windows' permission was declined, so nothing changed.", data.GetProperty("message").GetString());
            Assert.Equal("left", data.GetProperty("position").GetString());
            Assert.Equal(["low", "gpu"], data.GetProperty("items").EnumerateArray().Select(item => item.GetString()!).ToArray());
            Assert.False(data.GetProperty("hideOverBuiltIn").GetBoolean());
            Assert.True(data.GetProperty("needsPermission").GetBoolean());
        }
        f.Prompt = () => null;
        f.Allowed = true;
        var on = counter.Configure(new(On: true));
        Assert.Equal(("on", true, null), (on.State, on.On, on.Message));
        Assert.False(on.NeedsPermission);
        f.Idle();
        var offAgain = counter.Configure(new(On: false));
        Assert.Equal(("off", false, null), (offAgain.State, offAgain.On, offAgain.Message));
        Assert.Equal(["waiting", "refused", "on", "off"], f.States.Select(s => s.State));
        f.Idle();
    }

    [Fact]
    public void RefusalAndRetryAreReportedOnceWithoutAProbeSession()
    {
        var f = new Fake { Allowed = false };
        using var counter = f.Counter();
        f.Prompt = () =>
        {
            Assert.Equal("waiting", counter.Configure(new(On: true)).State);
            return "Windows' permission was declined, so nothing changed.";
        };
        var result = counter.Configure(new(On: true));
        Assert.True(result.On);
        Assert.Equal("refused", result.State);
        Assert.Contains("declined", result.Message);
        Assert.True(f.Settings.FpsCounter);
        Assert.Equal(["waiting", "refused"], f.States.Select(s => s.State));
        Assert.Equal(result.Message, counter.Configure(new()).Message);
        counter.Follow([Game()]);
        Assert.Equal(1, f.Prompts);
        f.Prompt = () => null;
        Assert.True(counter.Configure(new(On: true)).On);
        Assert.Equal(2, f.Prompts);
        Assert.Equal(0, f.Starts);
        f.Idle();
    }

    [Fact]
    public void SwitchingOffDuringConsentWinsAndWindowsErrorsNeverShowAFalseOn()
    {
        var f = new Fake { Allowed = false };
        using var counter = f.Counter();
        f.Prompt = () => counter.Configure(new(On: false)).Message;
        Assert.Equal("off", counter.Configure(new(On: true)).State);
        Assert.False(f.Settings.FpsCounter);
        f.Allowed = true;
        f.Error = PresentTrace.AccessDenied;
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        f.Idle();
        Assert.Equal("refused", f.States.Last().State);
        Assert.True(f.Settings.FpsCounter);
    }

    [Fact]
    public void Non_access_denied_start_error_keeps_the_switch_and_retries_until_success()
    {
        var f = new Fake { Error = 183 };
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        Assert.True(f.Settings.FpsCounter);
        Assert.Equal("on", f.States.Last().State);
        Assert.Equal((1, 0, 1), (f.Starts, f.Traces, f.Timers));
        f.Now = FpsCounter.RetryDelayMs(0, 1) - 1;
        f.Tick();
        Assert.Equal(1, f.Starts);
        f.Error = 0;
        f.Now = FpsCounter.RetryDelayMs(0, 1);
        f.Tick();
        Assert.Equal(2, f.Starts);
        Assert.Equal(1, f.Traces);
        f.Tick();
        Assert.Equal(142, Assert.Single(f.Lines).Fps);
        Assert.DoesNotContain(f.States, state => state.State == "refused");
        counter.Configure(new(On: false));
        f.Idle();
    }

    [Fact]
    public void Access_denied_keeps_the_switch_on_and_shows_refused()
    {
        var f = new Fake { Error = PresentTrace.AccessDenied };
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        Assert.True(f.Settings.FpsCounter);
        Assert.Equal("refused", f.States.Last().State);
        Assert.Contains("refused permission", f.States.Last().Message);
        f.Idle();
        f.Error = 0;
        Assert.Equal("on", counter.Configure(new(On: true)).State);
        Assert.True(f.Settings.FpsCounter);
        f.Idle();
    }

    [Fact]
    public void Member_of_perf_group_who_must_sign_out_is_not_asked()
    {
        var f = new Fake { Allowed = false, InPerf = true };
        using var counter = f.Counter();
        Assert.False(counter.Configure(new()).NeedsPermission);
        var result = counter.Configure(new(On: true));
        Assert.Equal("refused", result.State);
        Assert.Equal("Sign out of Windows and back in to turn this on.", result.Message);
        Assert.Equal(0, f.Prompts);
        Assert.True(f.Settings.FpsCounter);
        Assert.False(result.NeedsPermission);
        f.Idle();
    }

    [Fact]
    public async Task A_blocking_battery_read_does_not_delay_lines_or_settings_and_runs_one_at_a_time()
    {
        var f = new Fake { BlockBattery = true };
        using var counter = f.Counter();
        counter.Configure(new(On: true, Items: ["battery"]));
        counter.Follow([Game()]);
        f.Tick();
        Assert.True(f.BatteryEntered.Wait(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken));
        Assert.Equal(1, f.BatteryReads);
        var first = Assert.Single(f.Lines);
        Assert.Equal(142, first.Fps);
        Assert.Null(first.Extra);
        f.Reading = new(100, null, true);
        f.Now = 500;
        f.Tick();
        Assert.Equal(2, f.Lines.Count);
        Assert.Equal(100, f.Lines.Last().Fps);
        Assert.Null(f.Lines.Last().Extra);
        var change = await Task.Run(() => counter.Configure(new(Position: "left")))
            .WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.Equal("left", change.Position);
        f.Now = 1000;
        f.Tick();
        Assert.Equal(1, f.BatteryReads);
        Assert.Equal(1, f.BatteryActive);
        Assert.Equal(1, f.BatteryMax);
        f.BatteryRelease.Set();
        Assert.True(SpinWait.SpinUntil(() => f.BatteryActive == 0, TimeSpan.FromSeconds(5)));
        f.Reading = new(120, null, true);
        Assert.True(SpinWait.SpinUntil(() =>
        {
            f.Now += 1000;
            f.Tick();
            return f.Lines.Last().Extra == " \u00B7 82% MOUSE";
        }, TimeSpan.FromSeconds(5)));
        Assert.Equal(120, f.Lines.Last().Fps);
        Assert.Equal(1, f.BatteryMax);
        counter.Configure(new(On: false));
        Assert.True(SpinWait.SpinUntil(() => f.Samplers == 0, TimeSpan.FromSeconds(5)));
        f.Idle();
    }

    [Fact]
    public async Task Resetting_items_while_a_battery_read_runs_never_starts_a_second_read_or_disposes_live_sensors()
    {
        var f = new Fake { BlockBattery = true };
        using var counter = f.Counter();
        counter.Configure(new(On: true, Items: ["battery"]));
        counter.Follow([Game()]);
        f.Tick();
        Assert.True(f.BatteryEntered.Wait(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken));
        Assert.Equal(1, f.BatteryReads);
        counter.Configure(new(Items: ["battery", "clock"]));
        counter.Follow([Game()]);
        f.Now = 1000;
        f.Tick();
        Assert.Equal(1, f.BatteryReads);
        Assert.Equal(1, f.BatteryActive);
        Assert.Equal(1, f.BatteryMax);
        Assert.False(f.DisposedDuringBatteryRead);
        f.BatteryRelease.Set();
        Assert.True(SpinWait.SpinUntil(() => f.BatteryActive == 0 && f.Samplers == 1, TimeSpan.FromSeconds(5)));
        Assert.False(f.DisposedDuringBatteryRead);
        Assert.True(SpinWait.SpinUntil(() =>
        {
            f.Now += 1000;
            f.Tick();
            return f.Lines.Last().Extra?.Contains("82% MOUSE") == true;
        }, TimeSpan.FromSeconds(5)));
        Assert.Equal(2, f.BatteryReads);
        Assert.Equal(1, f.BatteryMax);
        Assert.False(f.DisposedDuringBatteryRead);
        counter.Configure(new(On: false));
        Assert.True(SpinWait.SpinUntil(() => f.Samplers == 0, TimeSpan.FromSeconds(5)));
        f.Idle();
    }

    [Fact]
    public void With_the_battery_item_off_the_battery_is_never_read()
    {
        var f = new Fake { BlockBattery = true };
        using var counter = f.Counter();
        counter.Configure(new(On: true, Items: ["cpu", "ram"]));
        counter.Follow([Game()]);
        f.Tick();
        Assert.Equal((0, 0, 0), (f.BatteryReads, f.BatteryActive, f.BatteryMax));
        Assert.Contains("34% CPU", f.Lines.Last().Extra!);
        counter.Configure(new(On: false));
        f.Idle();
    }

    [Fact]
    public void Dispose_stops_an_active_trace_and_timer()
    {
        var f = new Fake();
        var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        Assert.Equal(1, f.Traces);
        counter.Dispose();
        counter.Dispose();
        Assert.Equal(1, f.TraceDisposes);
        f.Idle();
    }

    [Fact]
    public void Foreground_in_the_reported_game_tree_is_traced_watching_only_its_tree()
    {
        var f = new Fake { Front = 10, Screen = 42 };
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        Assert.Equal(1, f.Traces);
        Assert.Equal([10, 11], f.Pids);
        f.Tick();
        Assert.Equal(142, Assert.Single(f.Lines).Fps);
    }

    [Theory]
    [InlineData("mstsc")]
    [InlineData("vlc")]
    [InlineData("mpv")]
    [InlineData("OtherGame-Win64-Shipping")]
    [InlineData("EpicGamesLauncher")]
    public void Foreground_outside_the_reported_game_tree_is_never_traced(string name)
    {
        var f = new Fake { Front = 99, Screen = 42 };
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        Assert.True(f.Starts == 0 && f.Traces == 0 && f.Timers == 0, name);
        Assert.Empty(f.Lines);
        f.Idle();
    }

    [Fact]
    public void Watch_access_denied_disposes_the_trace_and_timer_and_refuses()
    {
        var f = new Fake { WatchError = PresentTrace.AccessDenied };
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        Assert.Equal(1, f.TraceDisposes);
        Assert.Equal(0, f.Traces);
        Assert.Equal(0, f.Timers);
        Assert.Equal("refused", f.States.Last().State);
        Assert.True(f.Settings.FpsCounter);
        f.Idle();
    }

    [Fact]
    public void Watch_other_error_disposes_the_trace_and_timer_and_keeps_the_switch_on()
    {
        var f = new Fake { WatchError = 183 };
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        counter.Follow([Game()]);
        Assert.Equal(1, f.TraceDisposes);
        Assert.Equal(0, f.Traces);
        Assert.Equal(0, f.Timers);
        Assert.Equal("on", f.States.Last().State);
        Assert.True(f.Settings.FpsCounter);
        f.Idle();
    }

    [Fact]
    public async Task Stale_stop_finishes_before_a_trace_starts_and_never_stops_it()
    {
        var f = new Fake { BlockStaleStop = true, Front = 10 };
        using var counter = f.Counter();
        counter.Configure(new(On: true));
        f.StartStaleStop();
        var follow = Task.Run(() => counter.Follow([Game()]), TestContext.Current.CancellationToken);
        await Task.Delay(50, TestContext.Current.CancellationToken);
        Assert.Equal(0, f.Starts);
        Assert.Equal(0, f.Traces);
        f.StaleRelease.Set();
        await follow.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        Assert.Equal(1, f.Starts);
        Assert.Equal(1, f.Traces);
        Assert.Equal(0, f.TraceDisposes);
        f.Tick();
        Assert.Equal(142, Assert.Single(f.Lines).Fps);
        counter.Configure(new(On: false));
        f.Idle();
    }

    [Fact]
    public void Saved_on_monitor_with_no_rights_refuses_on_start_without_asking()
    {
        var f = new Fake { Allowed = false, Error = PresentTrace.AccessDenied };
        f.Settings.FpsCounter = true;
        using var counter = f.Counter();
        var loaded = counter.Configure(new());
        Assert.True(loaded.On);
        Assert.True(loaded.NeedsPermission);
        counter.Follow([Game()]);
        Assert.Equal(0, f.Prompts);
        Assert.Equal("refused", f.States.Last().State);
        Assert.Contains("refused permission", f.States.Last().Message);
        Assert.True(f.Settings.FpsCounter);
        f.Idle();
    }

    [Fact]
    public void The_plate_size_is_saved_and_rides_the_line_only_when_it_is_not_regular()
    {
        var f = new Fake { Reading = new(100, 95, true) };
        using var counter = f.Counter();
        Assert.Equal("regular", counter.Configure(new(On: true)).Size);
        counter.Follow([Game()]);
        f.Now = 500;
        f.Tick();
        Assert.Null(Assert.Single(f.Lines).Size);
        using (var plain = JsonDocument.Parse(ExoBridgeProtocol.SerializeEventUtf8("fps.reading", f.Lines.Last())))
            Assert.False(plain.RootElement.GetProperty("data").TryGetProperty("size", out _));
        Assert.Equal("large", counter.Configure(new(Size: "large")).Size);
        Assert.Equal("large", f.Settings.FpsCounterSize);
        counter.Follow([Game()]);
        f.Now = 1000;
        f.Tick();
        Assert.Equal("large", f.Lines.Last().Size);
        using (var large = JsonDocument.Parse(ExoBridgeProtocol.SerializeEventUtf8("fps.reading", f.Lines.Last())))
            Assert.Equal("large", large.RootElement.GetProperty("data").GetProperty("size").GetString());
        Assert.Equal("regular", counter.Configure(new(Size: "huge")).Size);
        Assert.Equal("regular", f.Settings.FpsCounterSize);
        counter.Follow([]);
        f.Idle();
    }

    [Fact]
    public void Frame_pacing_rides_the_line_as_twelve_marks_and_a_steady_game_publishes_nothing_new()
    {
        var f = new Fake { Reading = new(100, 95, true) };
        using var counter = f.Counter();
        counter.Configure(new(On: true, Items: ["pace"]));
        counter.Follow([Game()]);
        f.Now = 500;
        f.Tick();
        var first = Assert.Single(f.Lines);
        Assert.Equal("000000000000", first.Trace);
        Assert.Null(first.Extra);
        f.Now = 1000;
        f.Paced = "0";
        f.Tick();
        Assert.Single(f.Lines);
        f.Now = 1500;
        f.Paced = "13";
        f.Tick();
        Assert.Equal("000000000013", f.Lines.Last().Trace);
        using var payload = JsonDocument.Parse(ExoBridgeProtocol.SerializeEventUtf8("fps.reading", f.Lines.Last()));
        Assert.Equal("000000000013", payload.RootElement.GetProperty("data").GetProperty("trace").GetString());
        Assert.Equal(0, f.Samplers);
        counter.Configure(new(Items: []));
        counter.Follow([Game()]);
        f.Now = 2000;
        f.Tick();
        Assert.Null(f.Lines.Last().Trace);
        using var plain = JsonDocument.Parse(ExoBridgeProtocol.SerializeEventUtf8("fps.reading", f.Lines.Last()));
        Assert.False(plain.RootElement.GetProperty("data").TryGetProperty("trace", out _));
        counter.Follow([]);
        f.Idle();
    }

    [Fact]
    public void An_unseen_game_stays_hidden_and_a_stall_clears_the_last_frame_numbers()
    {
        var f = new Fake { Reading = default };
        using var counter = f.Counter();
        counter.Configure(new(On: true, Items: ["low", "frametime"]));
        counter.Follow([Game()]);
        f.Tick();
        Assert.Empty(f.Lines);
        f.Reading = new(100, 95, true);
        f.Now = 500;
        f.Tick();
        var live = Assert.Single(f.Lines);
        Assert.Equal(" · 95 LOW · 10.0 MS", live.Extra);
        var fixture = File.ReadAllText(Repo.PathOf("ExoLauncher.Tests", "Fixtures", "fps-reading.json"));
        Assert.Equal(fixture, System.Text.Encoding.UTF8.GetString(ExoBridgeProtocol.SerializeEventUtf8("fps.reading", live)));
        using var payload = JsonDocument.Parse(ExoBridgeProtocol.SerializeEventUtf8("fps.reading", live));
        var data = payload.RootElement.GetProperty("data");
        Assert.Equal(100, data.GetProperty("fps").GetInt32());
        Assert.Equal("right", data.GetProperty("position").GetString());
        Assert.False(data.GetProperty("inClips").GetBoolean());
        Assert.Equal(42, data.GetProperty("screen").GetInt64());
        f.Reading = new(0, 95, true);
        f.Now = 1500;
        f.Tick();
        Assert.Equal(0, f.Lines.Last().Fps);
        Assert.Null(f.Lines.Last().Extra);
        f.Reading = default;
        f.Tick();
        Assert.Equal(2, f.Lines.Count);
        counter.Follow([]);
        using var hidden = JsonDocument.Parse(ExoBridgeProtocol.SerializeEventUtf8("fps.reading", f.Lines.Last()));
        Assert.False(hidden.RootElement.GetProperty("data").TryGetProperty("fps", out _));
        f.Idle();
    }

    [Fact]
    public void FollowsForegroundTreeAndReleasesEveryResourceIncludingLateCallbacks()
    {
        var f = new Fake { Front = 21 };
        using var counter = f.Counter();
        var change = JsonSerializer.Deserialize<FpsCounter.Change>(
            """{"on":true,"position":"left","items":["gpu","frametime","low","junk","gpu"],"hideOverBuiltIn":true}""",
            ExoBridgeProtocol.JsonOptions)!;
        counter.Configure(change);
        counter.Follow([Game(), Game(pid: 20)]);
        Assert.Equal([20, 21], f.Pids);
        f.Tick();
        Assert.Equal(["low", "frametime", "gpu"], f.Settings.FpsCounterItems);
        Assert.Equal(new FpsCounter.Line(142, " · 118 LOW · 7.0 MS · 61% GPU", 42, "left", false), Assert.Single(f.Lines));
        Assert.Equal((1, 1, 1), (f.Traces, f.Timers, f.Samplers));
        f.Now = 500;
        f.Tick();
        Assert.Single(f.Lines);
        counter.Refresh();
        f.Tick();
        Assert.Equal(2, f.Lines.Count);
        Assert.Equal(f.Lines[0], f.Lines[1]);
        f.Reading = new(100, 85, true);
        f.Tick();
        Assert.Equal(" · 118 LOW · 7.0 MS · 61% GPU", f.Lines.Last().Extra);
        Assert.Equal(100, f.Lines.Last().Fps);
        Assert.Equal(1, f.Reads);
        f.Screen = 43;
        f.Settings.AchievementInClips = true;
        f.Now = 1000;
        f.Tick();
        Assert.Equal(new FpsCounter.Line(100, " · 85 LOW · 10.0 MS · 61% GPU", 43, "left", true), f.Lines.Last());
        Assert.Equal(2, f.Reads);
        var stale = f.Tick;
        f.Front = 10;
        f.Tick();
        f.Idle();
        Assert.Null(f.Lines.Last().Fps);
        counter.Follow([Game()]);
        stale();
        Assert.Equal(2, f.Reads);
        f.Tick();
        counter.Configure(new(On: false));
        f.Idle();
        f.Tick();
        Assert.Null(f.Lines.Last().Fps);
    }
}
