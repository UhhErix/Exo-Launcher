using System.Diagnostics;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;
using ExoLauncher.Models;
using ExoLauncher.Services;
using ExoLauncher.Services.DiscordHost;

namespace ExoLauncher.Tests;

[Collection("Telemetry")]
public sealed class CrashTriageRound2Tests : IDisposable
{
    private static readonly DateTime Now = new(2026, 11, 5, 19, 50, 0, DateTimeKind.Utc);
    private static readonly PendingReports.Identity Id = new("3.24.1", "10.0.26300.0", "Erix", @"C:\Users\Erix", "DESKTOP-K3J9");
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-crash-r2-" + Guid.NewGuid().ToString("N"));

    public CrashTriageRound2Tests() => Directory.CreateDirectory(_dir);

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_dir, recursive: true); } catch { }
    }

    private PendingReports Store() => new(_dir, () => Now, () => Id, () => []);

    private static Exception Capture(Action action)
    {
        try { action(); }
        catch (Exception ex) { return ex; }
        throw new InvalidOperationException("no throw");
    }

    private static void ThrowChosen(Exception ex) => throw ex;

    private static void ThrowRunSite() => throw new InvalidOperationException("run");
    private static void ThrowQueueSite() => throw new InvalidOperationException("queue");
    private static void ThrowQueueAsyncSite() => throw new InvalidOperationException("queue async");
    private static void ThrowDetachSite() => throw new InvalidOperationException("detach");
    private static void ThrowObserveSite() => throw new InvalidOperationException("observe");

    [Fact]
    public void FirstChanceHandlerAllocatesNothingAndNeverThrows()
    {
        var sample = new InvalidOperationException("x");
        Assert.Null(Record.Exception(() =>
        {
            for (var i = 0; i < 100; i++) Program.OnFirstChanceException(null, new System.Runtime.ExceptionServices.FirstChanceExceptionEventArgs(sample));
            CrashBreadcrumb.RememberFirstChance(null);
        }));

        static void Loop(int count)
        {
            for (var i = 0; i < count; i++)
            {
                try { throw new InvalidOperationException("loop"); }
                catch { }
            }
        }

        EventHandler<System.Runtime.ExceptionServices.FirstChanceExceptionEventArgs> handler = Program.OnFirstChanceException;
        EventHandler<System.Runtime.ExceptionServices.FirstChanceExceptionEventArgs> noop = static (_, _) => { };
        AppDomain.CurrentDomain.FirstChanceException += noop;
        Loop(300);
        var before = GC.GetAllocatedBytesForCurrentThread();
        Loop(10_000);
        var withNoop = GC.GetAllocatedBytesForCurrentThread() - before;
        AppDomain.CurrentDomain.FirstChanceException -= noop;
        CrashBreadcrumb.ResetManagedTypesForTests();
        AppDomain.CurrentDomain.FirstChanceException += handler;
        Loop(300);
        before = GC.GetAllocatedBytesForCurrentThread();
        Loop(10_000);
        var withHandler = GC.GetAllocatedBytesForCurrentThread() - before;
        AppDomain.CurrentDomain.FirstChanceException -= handler;
        Assert.Equal(typeof(InvalidOperationException), CrashBreadcrumb.LastFirstChanceTypeForTests);
        Assert.True(withHandler - withNoop <= 4 * 1024,
            $"first-chance handler allocated {withHandler - withNoop} bytes over 10,000 throws versus a no-op subscriber (tolerance 4 KiB; both include the runtime's own event args)");
    }

    private static void ThrowFatalForTest() => throw new FormatException("fatal");

    [Fact]
    public void ProgramFatalHandlerWinsOverLaterFirstChanceInNativeLine()
    {
        var previousLog = CrashBreadcrumb.LogWriter;
        var previousReport = CrashBreadcrumb.ReportRecorder;
        CrashBreadcrumb.ResetManagedTypesForTests();
        CrashBreadcrumb.LogWriter = _ => { };
        CrashBreadcrumb.ReportRecorder = (_, _) => { };
        try
        {
            var fatal = Capture(ThrowFatalForTest);
            Program.OnUnhandledException(null, new UnhandledExceptionEventArgs(fatal, true));
            Program.OnFirstChanceException(null, new System.Runtime.ExceptionServices.FirstChanceExceptionEventArgs(new InvalidOperationException("later")));
            var line = CrashBreadcrumb.FormatNativeLine(
                unchecked((uint)0xE0434352), "KERNELBASE.dll", 0xC569A, 263992, CrashBreadcrumb.LastFirstChanceTypeForTests);
            Assert.Contains("managed=FormatException", line);
            Assert.DoesNotContain("InvalidOperationException", line);
        }
        finally
        {
            CrashBreadcrumb.LogWriter = previousLog;
            CrashBreadcrumb.ReportRecorder = previousReport;
            CrashBreadcrumb.ResetManagedTypesForTests();
        }
    }

    [Fact]
    public void ExpectedShutdownIsSilentButCancellationAndRealFailureLogSeparately()
    {
        BackgroundGuard.ResetForTests();
        var warnings = new List<string>();
        BackgroundGuard.Observer.Value = message => { lock (warnings) warnings.Add(message); };
        try
        {
            BackgroundGuard.Run(() => ThrowChosen(new OperationCanceledException()), new CancellationToken(true));
            Assert.Empty(warnings);
            Assert.Equal(0, BackgroundGuard.LoggedCountForTests);
            BackgroundGuard.Run(() => ThrowChosen(new OperationCanceledException()), TestContext.Current.CancellationToken);
            BackgroundGuard.Run(() => ThrowChosen(new TaskCanceledException()), TestContext.Current.CancellationToken);
            Assert.StartsWith("Background work cancelled: ", Assert.Single(warnings));
            warnings.Clear();
            BackgroundGuard.Run(() => ThrowChosen(new InvalidOperationException("real")), TestContext.Current.CancellationToken);
            Assert.Single(warnings);
            Assert.Contains("InvalidOperationException", warnings[0], StringComparison.Ordinal);
            Assert.Contains("ThrowChosen", warnings[0], StringComparison.Ordinal);
        }
        finally { BackgroundGuard.ResetForTests(); }
    }

    [Fact]
    public void DedupLogCapClearsAndExpiredEntryLogsAgain()
    {
        BackgroundGuard.ResetForTests();
        long now = 0;
        BackgroundGuard.Clock = () => now;
        try
        {
            for (var i = 0; i < 256; i++) Assert.True(BackgroundGuard.Track("key" + i));
            Assert.False(BackgroundGuard.Track("key0"));
            Assert.True(BackgroundGuard.Track("key256"));
            Assert.True(BackgroundGuard.Track("key0"));
            now += 601_000;
            Assert.True(BackgroundGuard.Track("key256"));
            Assert.False(BackgroundGuard.Track("key256"));
        }
        finally { BackgroundGuard.ResetForTests(); }
    }

    [Fact]
    public async Task BackgroundGuardWrappersCatchLogOnceAndCarryOn()
    {
        BackgroundGuard.ResetForTests();
        var warnings = new List<string>();
        BackgroundGuard.Observer.Value = message => { lock (warnings) warnings.Add(message); };
        try
        {
            BackgroundGuard.Run(ThrowRunSite, TestContext.Current.CancellationToken);
            using (var done = new ManualResetEventSlim(false))
            {
                BackgroundGuard.Queue(() => { try { ThrowQueueSite(); } finally { done.Set(); } }, TestContext.Current.CancellationToken);
                Assert.True(done.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
            }
            using (var done = new ManualResetEventSlim(false))
            {
                BackgroundGuard.QueueAsync(async () => { try { await Task.Yield(); ThrowQueueAsyncSite(); } finally { done.Set(); } }, TestContext.Current.CancellationToken);
                Assert.True(done.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
            }
            using (var done = new ManualResetEventSlim(false))
            {
                BackgroundGuard.Detach(async () => { try { await Task.Yield(); ThrowDetachSite(); } finally { done.Set(); } }, TestContext.Current.CancellationToken);
                Assert.True(done.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
            }
            await BackgroundGuard.Observe(Task.Run(ThrowObserveSite, TestContext.Current.CancellationToken), TestContext.Current.CancellationToken);
            BackgroundGuard.Run(ThrowRunSite, TestContext.Current.CancellationToken);
            Assert.True(SpinWait.SpinUntil(() => { lock (warnings) return warnings.Count >= 5; }, TimeSpan.FromSeconds(5)));
            lock (warnings)
            {
                Assert.Equal(5, warnings.Count);
                foreach (var site in new[] { "ThrowRunSite", "ThrowQueueSite", "ThrowQueueAsyncSite", "ThrowDetachSite", "ThrowObserveSite" })
                    Assert.Contains(warnings, warning => warning.Contains(site, StringComparison.Ordinal));
            }
        }
        finally { BackgroundGuard.ResetForTests(); }
    }

    [Fact]
    public void DownloadPolicyTimerFailureStillRearmsNextTickAndAccountCheck()
    {
        using var policy = new DownloadPolicy(null!);
        policy.SettingsForTests = () => new AppSettings();
        policy.GamePlayingForTests = () => false;
        policy.BusyForTests = () => true;
        policy.StartTimersForTests();
        using var ran = new ManualResetEventSlim(false);
        var ticks = 0;
        policy.TickDelayForTests = TimeSpan.FromMilliseconds(20);
        policy.TickStepForTests = () =>
        {
            if (Interlocked.Increment(ref ticks) == 2)
            {
                policy.TickDelayForTests = null;
                ran.Set();
            }
            throw new InvalidOperationException("injected tick failure");
        };
        Assert.True(policy.ArmTickSoonForTests());
        Assert.True(ran.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
        policy.CheckAccountsBodyForTests = () => throw new InvalidOperationException("injected accounts failure");
        var before = policy.AccountArmCountForTests;
        Assert.Throws<InvalidOperationException>(() => policy.RunCheckAccountsForTests());
        Assert.True(policy.AccountArmCountForTests > before);
    }

    [Fact]
    public async Task WatcherErrorHandlerThatThrowsLogsOnceAndStillSchedulesRescan()
    {
        BackgroundGuard.ResetForTests();
        var warnings = new List<string>();
        BackgroundGuard.Observer.Value = message => { lock (warnings) warnings.Add(message); };
        try
        {
            var root = Path.Combine(_dir, "watchroot");
            Directory.CreateDirectory(root);
            using var watchers = new LibraryWatchers(() => new[] { (Path: root, Store: (StoreKind?)StoreKind.Epic) });
            watchers.RefreshRoots();
            Assert.True(watchers.IsWatching(root));
            var rescanned = new TaskCompletionSource<StoreKind?>(TaskCreationOptions.RunContinuationsAsynchronously);
            watchers.Changed += store => rescanned.TrySetResult(store);
            watchers.ErrorCleanupForTests = () => throw new InvalidOperationException("error cleanup boom");
            watchers.RaiseWatcherErrorForTests(new IOException("overflow"));
            await rescanned.Task.WaitAsync(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken);
            Assert.True(watchers.IsWatching(root));
            Assert.Single(warnings);
            Assert.Contains("InvalidOperationException", warnings[0], StringComparison.Ordinal);
            watchers.ErrorCleanupForTests = null;
        }
        finally { BackgroundGuard.ResetForTests(); }
    }

    [Fact]
    public void ThrowingTrayNotificationStillLeavesAWaitArmed()
    {
        BackgroundGuard.ResetForTests();
        var warnings = new List<string>();
        BackgroundGuard.Observer.Value = message => { lock (warnings) warnings.Add(message); };
        try
        {
            TrayIcons.ResetWatchForTests();
            using var fired = new ManualResetEventSlim();
            using var warned = new ManualResetEventSlim();
            BackgroundGuard.Observer.Value = message => { lock (warnings) warnings.Add(message); warned.Set(); };
            Assert.True(TrayIcons.ArmForTests("Software"));
            var original = TrayIcons.WaitForTests;
            Assert.NotNull(original);
            var calls = 0;
            TrayIcons.NotificationHookForTests = () =>
            {
                if (Interlocked.Increment(ref calls) == 1) throw new InvalidOperationException("notify boom");
                fired.Set();
            };
            TrayIcons.RaiseNotificationForTests();
            Assert.True(warned.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
            Assert.NotNull(TrayIcons.WaitForTests);
            Assert.NotSame(original, TrayIcons.WaitForTests);
            TrayIcons.RaiseNotificationForTests();
            Assert.True(fired.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
            Assert.Contains("InvalidOperationException", Assert.Single(warnings), StringComparison.Ordinal);
        }
        finally
        {
            TrayIcons.ResetWatchForTests();
            BackgroundGuard.ResetForTests();
        }
    }

    [Fact]
    public void LateDispatcherCallbackAfterCloseTimeoutRecordsNoCrash()
    {
        var previous = UiGuard.Record;
        var records = new List<Exception>();
        UiGuard.Record = ex => records.Add(ex);
        var hwnd = Microsoft.UI.Dispatching.DispatcherQueue.CreateMessageWindow();
        Assert.NotEqual(0, hwnd);
        var queue = new Microsoft.UI.Dispatching.DispatcherQueue(Environment.CurrentManagedThreadId + 1000, hwnd);
        var service = new MusicEngineService();
        service.Attach(queue, (_, _) => { });
        try
        {
            service.Close();
            queue.DrainPending();
            Assert.Empty(records);
        }
        finally
        {
            UiGuard.Record = previous;
            Microsoft.UI.Dispatching.DispatcherQueue.DestroyMessageWindow(hwnd);
        }
    }

    [Fact]
    public async Task BlockedAutoResetWaiterIsWokenByDisposeWithoutException()
    {
        var signal = new SerializedAutoResetEvent();
        using var other = new ManualResetEventSlim(false);
        var ct = TestContext.Current.CancellationToken;
        var waiters = Enumerable.Range(0, 2).Select(_ => Task.Run(() => signal.WaitAny(other.WaitHandle), ct)).ToArray();
        Assert.True(SpinWait.SpinUntil(() => signal.WaiterCountForTests == 2, TimeSpan.FromSeconds(5)));
        signal.Dispose();
        Assert.Equal(new[] { -1, -1 }, await Task.WhenAll(waiters).WaitAsync(TimeSpan.FromSeconds(5), ct));
        Assert.Equal(-1, signal.WaitAny(other.WaitHandle));
        Assert.False(signal.Set());
        other.Set();
        var second = new SerializedAutoResetEvent();
        Assert.Equal(0, second.WaitAny(other.WaitHandle));
        second.Dispose();
    }

    [Fact]
    public async Task FailedMusicManagerLoadIsRetriedOnNextPlaybackReadAndPublishesState()
    {
        BackgroundGuard.ResetForTests();
        var fp = new HeadlessMusicService.PlaybackFingerprint(
            "spotify", "playing", "Midnight City", "M83", "Hurry Up", 12_000, 240_000, true, true, true, true, true);
        var dto = HeadlessMusicService.BuildPlaybackDto(
            fp.Provider, fp.Status, fp.Title, fp.Artist, fp.Album, fp.PositionMs, fp.DurationMs,
            fp.CanPlay, fp.CanPause, fp.CanPrev, fp.CanNext, fp.CanSeek);
        var attempts = 0;
        var firstAttempt = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var pushed = new TaskCompletionSource<JsonElement>(TaskCreationOptions.RunContinuationsAsynchronously);
        using var svc = new HeadlessMusicService(
            managerReadyOverride: () =>
            {
                if (Interlocked.Increment(ref attempts) == 1)
                {
                    firstAttempt.TrySetResult();
                    return Task.FromResult(false);
                }
                return Task.FromResult(true);
            },
            snapshotOverride: _ => Task.FromResult<(object?, HeadlessMusicService.PlaybackFingerprint?)>((dto, fp)));
        Action? changed = null;
        var subscriptions = 0;
        svc.SubscribeForTests = callback => { changed = callback; subscriptions++; };
        svc.Attach((name, data) =>
        {
            if (name == "music.playback" && data is not null)
                pushed.TrySetResult(JsonSerializer.SerializeToElement(data));
        }, () => false);
        await firstAttempt.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        await svc.PlaybackAsync();
        await svc.PlaybackAsync();
        Assert.NotNull(changed);
        Assert.Equal(1, subscriptions);
        changed();
        var state = await pushed.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        Assert.Equal(2, attempts);
        Assert.Equal("Midnight City", state.GetProperty("title").GetString());
    }

    [Fact]
    public void MusicSessionSelectionTreatsNotFoundAsNoSessionAndLogsOtherErrorsOnce()
    {
        BackgroundGuard.ResetForTests();
        var warnings = new List<string>();
        BackgroundGuard.Observer.Value = message => { lock (warnings) warnings.Add(message); };
        try
        {
            HeadlessMusicService.SessionSelectionForTests = _ => throw new COMException("Element not found.", unchecked((int)0x80070490));
            Assert.Null(HeadlessMusicService.SelectSessionForTests());
            Assert.Empty(warnings);

            HeadlessMusicService.SessionSelectionForTests = _ => throw new COMException("other", unchecked((int)0x80004005));
            using var svc = new HeadlessMusicService(
                managerReadyOverride: () => Task.FromResult(false),
                snapshotOverride: _ => Task.FromResult<(object?, HeadlessMusicService.PlaybackFingerprint?)>((null, null)));
            svc.Attach((_, _) => { }, () => false);
            svc.HookSessionForTests();
            Assert.True(svc.HasHookedSessionForTests);
            svc.NotifyCurrentSessionChangedForTests();
            svc.NotifyCurrentSessionChangedForTests();
            Assert.Single(warnings);
            Assert.Contains("COMException", warnings[0], StringComparison.Ordinal);
            Assert.True(svc.HasHookedSessionForTests);
        }
        finally
        {
            HeadlessMusicService.SessionSelectionForTests = null;
            BackgroundGuard.ResetForTests();
        }
    }

    [Fact]
    public void ThrowingUiExitDependencyStillStopsTheSessionAndInstallFailureSignalsStop()
    {
        var stopped = false;
        var failedStop = false;
        Assert.Throws<InvalidOperationException>(() => RuneHostSession.ExecuteUiExitHandler(
            () => true,
            () => throw new InvalidOperationException("handover failed"),
            () => stopped = true,
            () => failedStop = true));
        Assert.False(stopped);
        Assert.True(failedStop);

        failedStop = false;
        Assert.Throws<InvalidOperationException>(() => RuneHostSession.ExecuteUiExitHandler(
            () => throw new InvalidOperationException("exit check failed"),
            () => { },
            () => stopped = true,
            () => failedStop = true));
        Assert.True(failedStop);

        failedStop = false;
        stopped = false;
        RuneHostSession.ExecuteUiExitHandler(() => false, () => { }, () => stopped = true, () => failedStop = true);
        Assert.True(stopped);
        Assert.False(failedStop);

        var installStop = false;
        Assert.Throws<InvalidOperationException>(() => RuneHostSession.ExecuteInstallCompletedHandler(
            () => false,
            () => throw new InvalidOperationException("recover signal failed"),
            () => installStop = true));
        Assert.True(installStop);
        installStop = false;
        RuneHostSession.ExecuteInstallCompletedHandler(() => true, () => { }, () => installStop = true);
        Assert.False(installStop);
    }

    [Fact]
    public void FailedEngineThreadSetupSignalsReadyPublishesFailureAndAllowsRetry()
    {
        var attempts = 0;
        var engine = new DiscordHostEngine(_ => { }, () => false);
        try
        {
            engine.BeforeThreadSetupForTests = () => { Interlocked.Increment(ref attempts); throw new InvalidOperationException("setup boom"); };
            var sw = Stopwatch.StartNew();
            engine.Start();
            sw.Stop();
            Assert.True(sw.Elapsed < TimeSpan.FromSeconds(2.5), $"Start blocked {sw.Elapsed.TotalSeconds:F1}s on a dead thread");
            Assert.Equal("failed", engine.Status.Phase);
            engine.Start();
            Assert.Equal(2, attempts);
            Assert.Equal("failed", engine.Status.Phase);
            engine.Dispose();
            Assert.False(engine.ThreadAliveForTests);
            engine.Dispose();
            Assert.False(engine.ThreadAliveForTests);
        }
        finally { engine.Dispose(); }
    }

    [Fact]
    public void EngineDisposeUsesOneReleaseBudgetForABlockedThread()
    {
        var ct = TestContext.Current.CancellationToken;
        using var gate = new ManualResetEventSlim(false);
        var thread = new Thread(() => gate.Wait(TimeSpan.FromSeconds(30), ct)) { IsBackground = true };
        thread.Start();
        var engine = new DiscordHostEngine(_ => { }, () => false);
        try
        {
            engine.AttachThreadForTests(thread);
            var sw = Stopwatch.StartNew();
            engine.Dispose();
            sw.Stop();
            Assert.True(sw.Elapsed < TimeSpan.FromSeconds(3.5), $"dispose waited {sw.Elapsed.TotalSeconds:F1}s; the exit budget is 2s total");
            Assert.True(engine.ThreadAliveForTests);
            gate.Set();
            Assert.True(thread.Join(TimeSpan.FromSeconds(5)));
            engine.Dispose();
            Assert.False(engine.ThreadAliveForTests);
        }
        finally
        {
            gate.Set();
            engine.Dispose();
        }
    }

    [Fact]
    public void SingleInstanceDisposeStopsWaitingAtTwoSecondsAndListenerReleasesItsControlSource()
    {
        var ct = TestContext.Current.CancellationToken;
        var key = "r2p8-" + Guid.NewGuid().ToString("N");
        var instance = Win32SingleInstance.Acquire(key);
        var entered = new ManualResetEventSlim(false);
        using var release = new ManualResetEventSlim(false);
        try
        {
            instance.SetActivationHandler(_ => { entered.Set(); release.Wait(TimeSpan.FromSeconds(10), ct); });
            using (var client = new NamedPipeClientStream(".", "exo-launcher-activate-" + key, PipeDirection.Out, PipeOptions.None))
            {
                client.Connect(2000);
                var payload = Win32SingleInstance.EncodeArgs(["hello"]);
                client.Write(payload, 0, payload.Length);
                client.Flush();
            }
            Assert.True(entered.Wait(TimeSpan.FromSeconds(5), ct));
            var sw = Stopwatch.StartNew();
            instance.Dispose();
            sw.Stop();
            Assert.True(sw.Elapsed < TimeSpan.FromSeconds(2.7), $"Dispose waited {sw.Elapsed.TotalSeconds:F1}s with a blocked listener");
            Assert.False(instance.ControlSourceDisposedForTests);
            release.Set();
            Assert.True(SpinWait.SpinUntil(() => instance.ListenerForTests?.IsCompleted == true, TimeSpan.FromSeconds(5)));
            Assert.True(SpinWait.SpinUntil(() => instance.ControlSourceDisposedForTests, TimeSpan.FromSeconds(5)));
        }
        finally
        {
            release.Set();
        }
    }

    private static void ThrowLongMessageSite() => throw new InvalidOperationException(new string('x', 5000) + "\nExo frames: Forged.Frame");

    private static void ThrowSameSiteA() => throw new InvalidOperationException("same");

    [Fact]
    public async Task OlderPendingReportIsLabelledOnceWithExactMinuteOnSecondLineAndNativeKeyIsStable()
    {
        var savedStart = PendingReports.ProcessStartUtc;
        PendingReports.ProcessStartUtc = Now.AddMinutes(5);
        try
        {
            var nativeLine = CrashBreadcrumb.FormatNativeLine(
                0xE0434352, @"C:\Windows\System32\KERNELBASE.dll", 0xC569A, 42, "FormatException");
            var native = CrashReport.NativePayload("NativeException_0xE0434352", nativeLine, "4.2.0", "10.0.26300.0", Now);
            Store().Add(native);
            var sent = new List<CrashReport.Payload>();
            Assert.Equal(0, await Store().SendPendingAsync(payload =>
            {
                sent.Add(payload);
                return Task.FromResult(SendOutcome.Failed);
            }));
            Assert.Equal(0, await Store().SendPendingAsync(payload =>
            {
                sent.Add(payload);
                return Task.FromResult(SendOutcome.Failed);
            }));
            Assert.Equal(2, sent.Count);
            foreach (var payload in sent)
            {
                var lines = payload.Excerpt.Split('\n');
                Assert.Equal(nativeLine, lines[2]);
                Assert.Equal("From an earlier run: 2026-11-05 19:50 UTC", lines[1]);
                Assert.Equal(1, payload.Excerpt.Split("From an earlier run:").Length - 1);
            }
            Assert.Equal(CrashReportLimit.SignatureOf(native), CrashReportLimit.SignatureOf(sent[0]));
            Assert.Equal(CrashReportLimit.KeyOf("NativeException_0xE0434352", CrashReportLimit.SignatureOf(native)),
                CrashReportLimit.KeyOf("NativeException_0xE0434352", CrashReportLimit.SignatureOf(sent[0])));
        }
        finally { PendingReports.ProcessStartUtc = savedStart; }
    }

    [Fact]
    public async Task SameRunPendingReportIsNotLabelledEarlier()
    {
        var savedStart = PendingReports.ProcessStartUtc;
        PendingReports.ProcessStartUtc = Now.AddMinutes(-1);
        try
        {
            Store().Write(Capture(ThrowSameSiteA));
            CrashReport.Payload? sent = null;
            Assert.Equal(1, await Store().SendPendingAsync(payload =>
            {
                sent = payload;
                return Task.FromResult(SendOutcome.Accepted);
            }));
            Assert.NotNull(sent);
            Assert.DoesNotContain("From an earlier run:", sent!.Excerpt);
            Assert.StartsWith("Exo Launcher 3.24.1", sent.Excerpt);
        }
        finally { PendingReports.ProcessStartUtc = savedStart; }
    }

    [Fact]
    public void DedupKeyIgnoresForgedMessageFrameLineAndNormalizesCompilerGeneratedFrames()
    {
        static CrashReport.Payload Excerpt(string frame) => new("launcher", "4.2.0", "10.0", "InvalidOperationException",
            "Stack summary:\nExo frames: Forged.Vendor.Frame") { Site = frame };

        Assert.Equal(CrashReportLimit.SignatureOf(Excerpt("ExoLauncher.A.<Foo>d__12.MoveNext")),
            CrashReportLimit.SignatureOf(Excerpt("ExoLauncher.A.<Foo>d__99.MoveNext")));
        Assert.Equal(CrashReportLimit.SignatureOf(Excerpt("ExoLauncher.A.<>c__DisplayClass5_0.<Bar>b__3")),
            CrashReportLimit.SignatureOf(Excerpt("ExoLauncher.A.<>c__DisplayClass9_1.<Bar>b__7")));
        var state = CrashReportLimit.SignatureOf(Excerpt("ExoLauncher.A.<Foo>d__12.MoveNext"));
        var closure = CrashReportLimit.SignatureOf(Excerpt("ExoLauncher.A.<>c__DisplayClass5_0.<Bar>b__3"));
        var local = CrashReportLimit.SignatureOf(Excerpt("ExoLauncher.A.<Foo>g__Local|7_0"));
        Assert.Contains("ExoLauncher.A.Foo", state, StringComparison.Ordinal);
        Assert.DoesNotContain("d__12", state, StringComparison.Ordinal);
        Assert.Contains("ExoLauncher.A.Bar", closure, StringComparison.Ordinal);
        Assert.DoesNotContain("DisplayClass", closure, StringComparison.Ordinal);
        Assert.Contains("ExoLauncher.A.Foo.Local", local, StringComparison.Ordinal);

        var signature = CrashReportLimit.SignatureOf(Excerpt("ExoLauncher.Real.Frame"));
        Assert.Contains("ExoLauncher.Real.Frame", signature, StringComparison.Ordinal);
        Assert.DoesNotContain("Forged", signature, StringComparison.Ordinal);

        var payload = Store().BuildPayload(Capture(ThrowLongMessageSite));
        var payloadSignature = CrashReportLimit.SignatureOf(payload);
        Assert.Contains("ThrowLongMessageSite", payloadSignature, StringComparison.Ordinal);
        Assert.DoesNotContain("Forged", payloadSignature, StringComparison.Ordinal);
    }

    [Fact]
    public void LongMessageStillKeepsStructuredExoFramesLineInReport()
    {
        var payload = Store().BuildPayload(Capture(ThrowLongMessageSite));
        Assert.Contains(payload.Excerpt.Split('\n'), line => line.StartsWith("Exo frames:", StringComparison.Ordinal) && line.Contains("ThrowLongMessageSite", StringComparison.Ordinal));
        Assert.True(payload.Excerpt.Length <= CrashReport.MaxExcerpt);
    }

    [Fact]
    public async Task OldPendingFileWithoutFrameLinesStillParsesSendsOnceAndIsDeleted()
    {
        var oldExcerpt = "Exo Launcher 4.1.0 · Windows 10.0.26300.0 · 2026-11-05 19:50 UTC\n" +
            "Error (crash): InvalidOperationException: old failure\n" +
            "hr=0x80131509 tid=4\n" +
            "   at ExoLauncher.Old.Work()";
        var name = Now.Ticks.ToString("D19") + "-000001.json";
        var path = Path.Combine(_dir, name);
        File.WriteAllText(path, new JsonObject
        {
            ["app"] = "launcher",
            ["version"] = "4.1.0",
            ["osBuild"] = "10.0.26300.0",
            ["errorType"] = "InvalidOperationException",
            ["excerpt"] = oldExcerpt,
            ["sends"] = 0,
        }.ToJsonString());
        var sent = 0;
        var accepted = await Store().SendPendingAsync(payload =>
        {
            sent++;
            Assert.Contains("Error (crash): InvalidOperationException", payload.Excerpt);
            Assert.DoesNotContain("old failure", payload.Excerpt);
            return Task.FromResult(SendOutcome.Accepted);
        });
        Assert.Equal(1, sent);
        Assert.Equal(1, accepted);
        Assert.Empty(Directory.GetFiles(_dir, "*.json"));
    }

    private static void ThrowBreadcrumbLongMessage() => throw new FormatException(new string('m', 3000));

    [Fact]
    public void BreadcrumbBoundsFieldsDropsWholeTrailingFieldsAndMarksTruncation()
    {
        var ex = Capture(() => throw new AggregateException(Capture(ThrowBreadcrumbLongMessage)));
        var line = CrashBreadcrumb.FormatLine("host-domain-unhandled", ex, 7);
        Assert.True(line.Length <= 512);
        Assert.EndsWith(" trunc", line, StringComparison.Ordinal);
        Assert.Contains("source=host-domain-unhandled", line, StringComparison.Ordinal);
        Assert.Contains("type=AggregateException", line, StringComparison.Ordinal);
        Assert.Contains("hr=0x", line, StringComparison.Ordinal);
        Assert.Contains("tid=7", line, StringComparison.Ordinal);
        Assert.Contains("frame=", line, StringComparison.Ordinal);
        Assert.Contains("exo=", line, StringComparison.Ordinal);
        Assert.DoesNotContain("msg=", line, StringComparison.Ordinal);
        foreach (var token in line.Split(' ', StringSplitOptions.RemoveEmptyEntries))
        {
            Assert.False(token == "msg=" || token == "innerexo=" || token == "innerframe=" || token == "inner=" || token.EndsWith("=", StringComparison.Ordinal), $"cut field in '{line}'");
        }
    }
}
