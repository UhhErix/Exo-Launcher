using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class HostIdleDiagnosticsTests
{
    [Fact]
    public void ReadHandlesByTypeEnumeratesCurrentProcessHandles()
    {
        var counts = HostIdleDiagnostics.ReadHandlesByType(out var total);
        Assert.True(total > 20, $"Expected > 20 handles, saw {total}");
        Assert.True(counts.ContainsKey("Event") || counts.ContainsKey("File") || counts.ContainsKey("Thread"));
        Assert.True(counts.Values.Sum() >= total);
    }

    [Fact]
    public void SnapshotActiveTimersSeesArmedTimer()
    {
        using var timer = new Timer(_ => { }, new object(), TimeSpan.FromMinutes(10), TimeSpan.FromMinutes(10));
        var timers = HostIdleDiagnostics.SnapshotActiveTimers();
        Assert.NotEmpty(timers);
        Assert.Contains(timers, t => t.PeriodMs == 600_000);
    }

    [Fact]
    public void TryParseCliArgsParsesDurationAndOutputPath()
    {
        Assert.True(HostIdleDiagnostics.IsDiagCommand(["--diag-idle", "45", "--diag-out", "C:\\tmp\\d.json"]));
        Assert.True(HostIdleDiagnostics.TryParseCliArgs(["--diag-idle=45", "--diag-out=C:\\tmp\\d.json"], out var sec, out var path));
        Assert.Equal(45, sec);
        Assert.Equal("C:\\tmp\\d.json", path);
        Assert.False(HostIdleDiagnostics.IsDiagCommand(["--startup"]));
    }

    [Fact]
    public async Task CaptureAsyncRecordsTicksWorkItemsMemoryAndHandles()
    {
        var ct = TestContext.Current.CancellationToken;
        var captureTask = HostIdleDiagnostics.CaptureAsync(TimeSpan.FromMilliseconds(250), ct);
        await Task.Delay(40, ct);
        HostIdleDiagnostics.RecordTick("Test.Tick");
        HostIdleDiagnostics.RecordTick("Test.Tick");
        HostIdleDiagnostics.RecordWorkItem("rpc:test.ping");
        var report = await captureTask;

        Assert.True(report.DurationSeconds >= 0.2);
        Assert.True(report.Handles.StartTotal > 0);
        Assert.True(report.Handles.EndTotal > 0);
        Assert.True(report.Memory.EndPrivateMB > 0);
        Assert.Contains(report.Timers.Ticks, t => t.Source == "Test.Tick" && t.Count >= 2);
        Assert.Contains(report.ThreadPool.WorkItemsBySource, w => w.Source == "rpc:test.ping" && w.Count >= 1);
    }

    [Fact]
    public void IdleWakeupSchedulesNeverRunFasterThanThirtySeconds()
    {
        var nowLocal = new DateTime(2026, 12, 8, 14, 15, 0, DateTimeKind.Local);
        var nowUtc = new DateTime(2026, 12, 8, 20, 15, 0, DateTimeKind.Utc);

        var idleAutoUpdate = DownloadPolicy.ComputeNextTickDelay(
            new AppSettings { AutoUpdateGames = true, DownloadHoursStart = null, DownloadHoursEnd = null },
            gameRunning: false,
            nowLocal,
            nowUtc,
            nowUtc);
        Assert.NotNull(idleAutoUpdate);
        Assert.True(idleAutoUpdate.Value >= TimeSpan.FromMinutes(5));

        var idleNoPolicy = DownloadPolicy.ComputeNextTickDelay(
            new AppSettings { AutoUpdateGames = false, DownloadHoursStart = null, DownloadHoursEnd = null },
            gameRunning: false,
            nowLocal,
            nowUtc,
            nowUtc);
        Assert.Null(idleNoPolicy);

        var idleWithHours = DownloadPolicy.ComputeNextTickDelay(
            new AppSettings { AutoUpdateGames = false, DownloadHoursStart = 1, DownloadHoursEnd = 6 },
            gameRunning: false,
            nowLocal,
            nowUtc,
            nowUtc);
        Assert.NotNull(idleWithHours);
        Assert.Equal(TimeSpan.FromMinutes(45), idleWithHours.Value);

    }
}
