using System.Runtime.InteropServices;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection("Telemetry")]
public sealed class CrashTriageTests : IDisposable
{
    private static readonly DateTime Now = new(2026, 11, 5, 19, 50, 0, DateTimeKind.Utc);
    private static readonly PendingReports.Identity Id = new("3.24.1", "10.0.26300.0", "Erix", @"C:\Users\Erix", "DESKTOP-K3J9");
    private static readonly string[] NoLog = [];
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-crash-triage-" + Guid.NewGuid().ToString("N"));

    public CrashTriageTests() => Directory.CreateDirectory(_dir);

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_dir, recursive: true); } catch { }
    }

    private PendingReports Store() => new(_dir, () => Now, () => Id, () => NoLog);

    private static void ThrowAtBottom() => throw new FormatException("bottom failure C:\\Users\\Erix\\private.txt alice@example.com https://private.example.com/x");

    private static void ExoLevelOne() => ThrowAtBottom();

    private static void ExoLevelTwo() => ExoLevelOne();

    private static void ExoLevelThree() => ExoLevelTwo();

    private static void ThrowInnerExo() => throw new FormatException("inner C:\\Users\\Erix\\secret.txt");

    private static void ThrowOuterWithInner()
    {
        try { ThrowInnerExo(); }
        catch (Exception inner) { throw new InvalidOperationException("outer alice@example.com", inner); }
    }

    private static void ThrowAggregateWithInner()
    {
        Exception inner = Capture(ThrowInnerExo);
        throw new AggregateException("aggregate", inner);
    }

    private static Exception Capture(Action action)
    {
        try { action(); }
        catch (Exception ex) { return ex; }
        throw new InvalidOperationException("no throw");
    }

    private static string[] FrameLines(Exception ex) => CrashBreadcrumb.FormatStack(ex).Split('\n');

    [Fact]
    public void ManagedCrashFramesAreBoundedAndCarryOnlyCode()
    {
        var ex = Capture(ExoLevelThree);
        var stack = CrashBreadcrumb.FormatStack(ex);
        var lines = FrameLines(ex);
        Assert.Contains(lines, line => line.StartsWith("First frame: ", StringComparison.Ordinal) && line.Contains("ThrowAtBottom", StringComparison.Ordinal));
        var exoLine = Assert.Single(lines, line => line.StartsWith("Exo frames: ", StringComparison.Ordinal));
        var frames = exoLine["Exo frames: ".Length..].Split(" | ");
        Assert.Equal(3, frames.Length);
        Assert.Contains(frames, frame => frame.Contains("ThrowAtBottom", StringComparison.Ordinal));
        Assert.Contains(frames, frame => frame.Contains("ExoLevelOne", StringComparison.Ordinal));
        Assert.Contains(frames, frame => frame.Contains("ExoLevelTwo", StringComparison.Ordinal));
        Assert.DoesNotContain("ExoLevelThree", exoLine);
        Assert.DoesNotContain("(", stack);
        Assert.DoesNotContain(":line", stack);
        Assert.DoesNotContain("C:\\Users", stack);
        Assert.DoesNotContain("alice@example.com", stack);
        Assert.DoesNotContain("private.example.com", stack);
    }

    [Fact]
    public void AggregateAndInnerExceptionsReportTheInnermostFrames()
    {
        var inner = Capture(ThrowOuterWithInner);
        var innerStack = CrashBreadcrumb.FormatStack(inner);
        Assert.Contains("Inner exception: FormatException", innerStack);
        Assert.Contains("Inner first frame: ", innerStack);
        Assert.Contains("ThrowInnerExo", innerStack);
        Assert.Contains("Inner Exo frames: ", innerStack);
        Assert.DoesNotContain("C:\\Users", CrashReport.Scrub(innerStack, "Erix", @"C:\Users\Erix", "DESKTOP-K3J9"));

        var aggregate = Capture(ThrowAggregateWithInner);
        var aggregateStack = CrashBreadcrumb.FormatStack(aggregate);
        Assert.Contains("Inner exception: FormatException", aggregateStack);
        Assert.Contains("ThrowInnerExo", aggregateStack);
        var innerExoLine = Assert.Single(aggregateStack.Split('\n'), line => line.StartsWith("Inner Exo frames: ", StringComparison.Ordinal));
        Assert.NotEqual("Inner Exo frames: none", innerExoLine);
        Assert.Contains("ThrowInnerExo", innerExoLine, StringComparison.Ordinal);
    }

    [Fact]
    public void BreadcrumbCarriesHResultThreadFramesAndInnermostWithoutUserData()
    {
        var ex = Capture(ThrowOuterWithInner);
        var line = CrashBreadcrumb.FormatLine("host-domain-unhandled", ex, 25);
        Assert.DoesNotContain('\n', line);
        Assert.True(line.Length <= 512);
        Assert.Contains("source=host-domain-unhandled", line);
        Assert.Contains("type=InvalidOperationException", line);
        Assert.Contains($"hr=0x{ex.HResult:X8}", line);
        Assert.Contains("tid=25", line);
        Assert.Contains("frame=", line);
        Assert.Contains("ThrowOuterWithInner", line);
        Assert.Contains("exo=", line);
        Assert.Contains("inner=FormatException", line);
        Assert.Contains("ThrowInnerExo", line);
        Assert.DoesNotContain("Erix", line);
        Assert.DoesNotContain("C:\\", line);
        Assert.DoesNotContain("alice@example.com", line);
        Assert.DoesNotContain("private.example.com", line);
    }

    [Fact]
    public void ManagedCrashReportCarriesHResultThreadAndReducedFrames()
    {
        var ex = Capture(ThrowOuterWithInner);
        var payload = Store().BuildPayload(ex);
        Assert.Equal("InvalidOperationException", payload.ErrorType);
        Assert.Contains($"hr=0x{ex.HResult:X8}", payload.Excerpt);
        Assert.Contains("tid=", payload.Excerpt);
        Assert.Contains("First frame: ", payload.Excerpt);
        Assert.Contains("Exo frames: ", payload.Excerpt);
        Assert.Contains("ThrowOuterWithInner", payload.Excerpt);
        Assert.Contains("Inner exception: FormatException", payload.Excerpt);
        Assert.Contains("ThrowInnerExo", payload.Excerpt);
        Assert.DoesNotContain(@"C:\Users", payload.Excerpt);
        Assert.DoesNotContain("Erix", payload.Excerpt);
        Assert.DoesNotContain("alice@example.com", payload.Excerpt);
        Assert.DoesNotContain("private.example.com", payload.Excerpt);
        Assert.True(payload.Excerpt.Length <= CrashReport.MaxExcerpt);
    }

    private static void ThrowSameTypeSiteOne() => throw new InvalidOperationException("identical message");

    private static void ThrowSameTypeSiteTwo() => throw new InvalidOperationException("identical message");

    [Fact]
    public void DedupKeyDistinguishesSameTypeDifferentExoFrameAndMergesTheSameCrash()
    {
        var first = Store().BuildPayload(Capture(ThrowSameTypeSiteOne));
        var second = Store().BuildPayload(Capture(ThrowSameTypeSiteTwo));
        var sig1 = CrashReportLimit.SignatureOf(first);
        var sig2 = CrashReportLimit.SignatureOf(second);
        Assert.NotEqual(sig1, sig2);
        Assert.Contains("ThrowSameTypeSiteOne", sig1);
        Assert.Contains("ThrowSameTypeSiteTwo", sig2);

        var statePath = Path.Combine(_dir, "limit.json");
        Assert.True(CrashReportLimiter.TryReserve("InvalidOperationException", sig1, Now, statePath, out var key, "3.24.1"));
        Assert.False(CrashReportLimiter.TryReserve("InvalidOperationException", sig1, Now, statePath, out _, "3.24.1"));
        Assert.True(CrashReportLimiter.TryReserve("InvalidOperationException", sig2, Now, statePath, out _, "3.24.1"));
        Assert.False(string.IsNullOrEmpty(key));
        Assert.DoesNotContain("ThrowSameTypeSiteOne", File.ReadAllText(statePath));
    }

    [Fact]
    public async Task SameCrashOnAnotherThreadKeepsTheSameDedupKey()
    {
        var here = Store().BuildPayload(Capture(ThrowSameTypeSiteOne));
        var there = await Task.Run(() => Store().BuildPayload(Capture(ThrowSameTypeSiteOne)), TestContext.Current.CancellationToken);
        var sigHere = CrashReportLimit.SignatureOf(here);
        var sigThere = CrashReportLimit.SignatureOf(there);
        Assert.Equal(sigHere, sigThere);
        var statePath = Path.Combine(_dir, "same-thread-limit.json");
        Assert.True(CrashReportLimiter.TryReserve("InvalidOperationException", sigHere, Now, statePath, out _, "3.24.1"));
        Assert.False(CrashReportLimiter.TryReserve("InvalidOperationException", sigThere, Now, statePath, out _, "3.24.1"));
    }

    [Fact]
    public async Task PendingReportSentLaterSaysItIsFromAnEarlierRunAndWhen()
    {
        var savedStart = PendingReports.ProcessStartUtc;
        PendingReports.ProcessStartUtc = Now.AddMinutes(5);
        try
        {
            Store().Write(Capture(ThrowSameTypeSiteOne));
            CrashReport.Payload? sent = null;
            var accepted = await Store().SendPendingAsync(payload =>
            {
                sent = payload;
                return Task.FromResult(SendOutcome.Accepted);
            });
            Assert.Equal(1, accepted);
            Assert.NotNull(sent);
            var lines = sent!.Excerpt.Split('\n');
            Assert.StartsWith("Exo Launcher 3.24.1", lines[0]);
            Assert.DoesNotContain("earlier run", lines[0]);
            Assert.Equal("From an earlier run: 2026-11-05 19:50 UTC", lines[1]);
            Assert.Contains("ThrowSameTypeSiteOne", sent.Excerpt);
        }
        finally { PendingReports.ProcessStartUtc = savedStart; }
    }

    private (string Report, string Breadcrumb) Publish(Exception ex)
    {
        var payload = Store().BuildPayload(ex);
        var breadcrumb = CrashBreadcrumb.FormatLine("host-domain-unhandled", ex, 25);
        return (payload.Excerpt, breadcrumb);
    }

    [Fact]
    public void InnerExceptionMessageIsNeverPublished()
    {
        var ex = Capture(() => ThrowSecretInnerOuter());
        var (report, breadcrumb) = Publish(ex);
        Assert.DoesNotContain("INNER-SECRET-VALUE-MUST-NOT-LEAVE", report);
        Assert.DoesNotContain("INNER-SECRET-VALUE-MUST-NOT-LEAVE", breadcrumb);
        Assert.Contains("Inner exception: FormatException", report);
        Assert.Contains("inner=FormatException", breadcrumb);
    }

    private static void ThrowSecretInner() => throw new FormatException("INNER-SECRET-VALUE-MUST-NOT-LEAVE");

    private static void ThrowSecretInnerOuter()
    {
        try { ThrowSecretInner(); }
        catch (Exception inner) { throw new InvalidOperationException("outer clean message", inner); }
    }

    [Fact]
    public void AggregateWithManyInnersAndDeepChainIsBoundedAndInnermostOnly()
    {
        Exception deepest = Capture(ThrowInnerExo);
        Exception chain = deepest;
        for (var i = 0; i < 60; i++) chain = new InvalidOperationException($"level-{i}-secret", chain);
        var inners = Enumerable.Range(0, 300).Select(i => i == 0 ? chain : (Exception)new InvalidOperationException($"extra-inner-{i}-secret")).ToArray();
        var aggregate = new AggregateException("aggregate root", inners);
        var (report, breadcrumb) = Publish(aggregate);
        var stack = CrashBreadcrumb.FormatStack(aggregate);
        Assert.True(report.Length <= CrashReport.MaxExcerpt);
        Assert.True(breadcrumb.Length <= 512);
        Assert.DoesNotContain('\n', breadcrumb);
        Assert.True(stack.Length <= 1250);
        Assert.DoesNotContain("extra-inner-299-secret", report);
        Assert.DoesNotContain("level-59-secret", report);
        Assert.DoesNotContain("INNER", report);
        Assert.Contains("ThrowInnerExo", report);
        Assert.Contains("inner=FormatException", breadcrumb);
    }

    private static void ThrowTimerSite() => throw new InvalidOperationException("timer boom");

    private static void ThrowQueuedSite() => throw new InvalidOperationException("queued boom");

    private static void ThrowExitedSite() => throw new InvalidOperationException("exited boom");

    private sealed class FakeProcessExit
    {
        public event EventHandler? Exited;
        public void Raise() => Exited?.Invoke(this, EventArgs.Empty);
    }

    [Fact]
    public async Task BackgroundTimerTaskAndProcessExitedExceptionsLogOnceAndDispatcherSurvives()
    {
        var warnings = new List<string>();
        BackgroundGuard.ResetForTests();
        BackgroundGuard.Observer.Value = message => { lock (warnings) warnings.Add(message); };
        var controller = Microsoft.UI.Dispatching.DispatcherQueueController.CreateOnDedicatedThread();
        var queue = controller.DispatcherQueue;
        try
        {
            using var timerFired = new ManualResetEventSlim(false);
            using var timer = new Timer(_ =>
            {
                try { BackgroundGuard.Run(ThrowTimerSite); }
                finally { timerFired.Set(); }
            }, null, 10, Timeout.Infinite);
            Assert.True(timerFired.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));

            using var queuedRan = new ManualResetEventSlim(false);
            BackgroundGuard.Queue(() =>
            {
                try { BackgroundGuard.Run(ThrowQueuedSite); }
                finally { queuedRan.Set(); }
            }, TestContext.Current.CancellationToken);
            Assert.True(queuedRan.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));

            using var exitedRan = new ManualResetEventSlim(false);
            var fake = new FakeProcessExit();
            fake.Exited += (_, _) => BackgroundGuard.Run(() =>
            {
                try { ThrowExitedSite(); }
                finally { exitedRan.Set(); }
            });
            await Task.Run(fake.Raise, TestContext.Current.CancellationToken).WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
            Assert.True(exitedRan.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));

            for (var i = 0; i < 2; i++) Assert.Throws<InvalidOperationException>(ThrowTimerSite);
            BackgroundGuard.Run(ThrowTimerSite, TestContext.Current.CancellationToken);
            Assert.True(SpinWait.SpinUntil(() => { lock (warnings) return warnings.Count >= 3; }, TimeSpan.FromSeconds(2)));

            var ran = false;
            Assert.True(queue.TryEnqueue(() => ran = true));
            Assert.True(SpinWait.SpinUntil(() => Volatile.Read(ref ran), TimeSpan.FromSeconds(5)));
            lock (warnings)
            {
                Assert.Equal(3, warnings.Count);
                Assert.Contains(warnings, w => w.Contains("InvalidOperationException", StringComparison.Ordinal) && w.Contains("ThrowTimerSite", StringComparison.Ordinal));
                Assert.Contains(warnings, w => w.Contains("InvalidOperationException", StringComparison.Ordinal) && w.Contains("ThrowQueuedSite", StringComparison.Ordinal));
                Assert.Contains(warnings, w => w.Contains("InvalidOperationException", StringComparison.Ordinal) && w.Contains("ThrowExitedSite", StringComparison.Ordinal));
            }
        }
        finally
        {
            BackgroundGuard.Observer.Value = null;
            BackgroundGuard.ResetForTests();
            await controller.ShutdownQueueAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        }
    }

    [Fact]
    public void MissingMediaSessionIsANormalNotThereResult()
    {
        Assert.True(HeadlessMusicService.IsNotFound(new COMException("Element not found.", unchecked((int)0x80070490))));
        Assert.False(HeadlessMusicService.IsNotFound(new COMException("other", unchecked((int)0x80004005))));
        Assert.False(HeadlessMusicService.IsNotFound(new InvalidOperationException("Element not found.")));
    }

    [Fact]
    public void NativeBreadcrumbNamesManagedTypeOnlyForClrExceptionCode()
    {
        var managed = CrashBreadcrumb.FormatNativeLine(0xE0434352, @"C:\Windows\System32\KERNELBASE.dll", 0xC569A, 42, "ObjectDisposedException");
        Assert.Contains("code=0xE0434352", managed);
        Assert.Contains("managed=ObjectDisposedException", managed);
        Assert.DoesNotContain("Erix", managed);
        var native = CrashBreadcrumb.FormatNativeLine(0xC0000005, @"C:\Windows\System32\ntdll.dll", 0x1234, 42, "ObjectDisposedException");
        Assert.DoesNotContain("managed=", native);
    }
}
