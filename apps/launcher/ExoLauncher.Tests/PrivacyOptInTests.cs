using ExoLauncher.Helpers;
using ExoLauncher.Models;

namespace ExoLauncher.Tests;

[Collection("Telemetry")]
public sealed class PrivacyOptInTests : IDisposable
{
    private readonly string? _prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-privacy-" + Guid.NewGuid().ToString("N"));
    private readonly Func<bool> _usage = Telemetry.Consent;
    private readonly Func<bool> _crash = CrashReport.Consent;
    private readonly Func<bool> _logs = CrashReport.DiagnosticLogsConsent;
    private readonly Func<string, CancellationToken, Task<int>> _usagePoster = Telemetry.Poster;
    private readonly Func<string, CancellationToken, Task<int>> _crashPoster = CrashReport.Poster;

    public PrivacyOptInTests()
    {
        Directory.CreateDirectory(_dir);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dir);
        Telemetry.ForgetQueuedForTests();
    }

    public void Dispose()
    {
        Telemetry.Consent = _usage;
        CrashReport.Consent = _crash;
        CrashReport.DiagnosticLogsConsent = _logs;
        Telemetry.Poster = _usagePoster;
        CrashReport.Poster = _crashPoster;
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _prior);
        try { DeletionGate.DeleteDirectory(_dir, true); } catch { }
    }

    private static CrashReport.Payload Report() => new("launcher", "3.30.0", "10.0.26300.0", "AppError", "Exo Launcher 3.30.0 Error: AppError");

    [Fact]
    public void ANewSettingsFileAsksForNothing()
    {
        var settings = new AppSettings();
        Assert.False(settings.SendUsageData);
        Assert.False(settings.SendCrashReports);
        Assert.False(settings.SendDiagnosticLogs);
        Assert.False(settings.PrivacyChoiceMade);
    }

    [Fact]
    public async Task WithTheDefaultSettingsNothingIsQueuedSentOrKept()
    {
        var settings = new AppSettings();
        Telemetry.Consent = () => settings.SendUsageData;
        CrashReport.Consent = () => settings.SendCrashReports;
        CrashReport.DiagnosticLogsConsent = () => settings.SendDiagnosticLogs;
        var posts = 0;
        Telemetry.Poster = (_, _) => { posts++; return Task.FromResult(202); };
        CrashReport.Poster = (_, _) => { posts++; return Task.FromResult(202); };

        Telemetry.Track("app.start", ("startup_ms", 1200L));
        await Telemetry.FlushAsync(TestContext.Current.CancellationToken);
        var outcome = await CrashReport.SendOnceAsync(Report(), TestContext.Current.CancellationToken);

        Assert.Equal(SendOutcome.Blocked, outcome);
        Assert.Equal(0, posts);
        Assert.Empty(Telemetry.Sent());
        Assert.Null(Telemetry.TakeBatch().Body);
        Assert.False(File.Exists(Path.Combine(_dir, "telemetry", "queue.jsonl")));
    }

    [Fact]
    public async Task AReportCarriesTheLogOnlyWhenThePlayerTurnedItOn()
    {
        var settings = new AppSettings { SendCrashReports = true };
        CrashReport.Consent = () => settings.SendCrashReports;
        Telemetry.Consent = () => false;
        var recent = CrashReport.RecentLines;
        var stamp = DateTime.UtcNow.ToString("yyyy-MM-ddTHH:mm:ss.fffffffZ", System.Globalization.CultureInfo.InvariantCulture);
        var bodies = new List<string>();
        try
        {
            CrashReport.RecentLines = () => [$"[{stamp}] ERROR Launch: the launch failed"];
            CrashReport.Poster = (body, _) => { bodies.Add(body); return Task.FromResult(202); };

            CrashReport.DiagnosticLogsConsent = () => false;
            await CrashReport.SubmitCoreAsync("Hang", "UI thread stopped responding");

            CrashReport.DiagnosticLogsConsent = () => true;
            await CrashReport.SubmitCoreAsync("CaptureCrash", "Recording stopped");
        }
        finally
        {
            CrashReport.RecentLines = recent;
        }

        Assert.Equal(2, bodies.Count);
        Assert.DoesNotContain("the launch failed", bodies[0], StringComparison.Ordinal);
        Assert.DoesNotContain("Exo's log", bodies[0], StringComparison.Ordinal);
        Assert.Contains("the launch failed", bodies[1], StringComparison.Ordinal);
    }

    [Fact]
    public async Task WithUsageDataOnABatchGoesOut()
    {
        var settings = new AppSettings { SendUsageData = true };
        Telemetry.Consent = () => settings.SendUsageData;
        var bodies = new List<string>();
        Telemetry.Poster = (body, _) => { bodies.Add(body); return Task.FromResult(202); };

        Telemetry.Track("app.start", ("startup_ms", 1200L));
        await Telemetry.FlushAsync(TestContext.Current.CancellationToken);

        Assert.Single(bodies);
        Assert.Contains("app.start", bodies[0], StringComparison.Ordinal);
        Assert.Single(Telemetry.Sent());
    }
}
