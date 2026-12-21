using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Models;

namespace ExoLauncher.Tests;

[Collection(SteamTransferCollection.Name)]
public sealed class SteamUpdateWatchTests : IDisposable
{
    private const string AppId = "3768760";
    private const string GameId = "steam:3768760";
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-steam-update-watch-" + Guid.NewGuid().ToString("N"));

    private static string Fixture(string name) => Repo.PathOf("ExoLauncher.Tests", "Fixtures", "SteamStaging", name);

    private void UseManifest(string fixture)
    {
        var apps = Path.Combine(_root, "steamapps");
        Directory.CreateDirectory(apps);
        File.WriteAllText(Path.Combine(apps, $"appmanifest_{AppId}.acf"), File.ReadAllText(Fixture(fixture)));
    }

    private SteamAdapter.AppManifestSnapshot Read() => SteamAdapter.ReadAppManifestSnapshot(_root, AppId);

    private void UseManifestText(string text)
    {
        var apps = Path.Combine(_root, "steamapps");
        Directory.CreateDirectory(apps);
        File.WriteAllText(Path.Combine(apps, $"appmanifest_{AppId}.acf"), text);
    }

    private static string Manifest(string flags, long downloaded, long toDownload) =>
        "\"AppState\"\n{\n\t\"appid\"\t\t\"3768760\"\n\t\"name\"\t\t\"007 First Light\"\n" +
        "\t\"StateFlags\"\t\t\"" + flags + "\"\n" +
        "\t\"buildid\"\t\t\"1\"\n\t\"TargetBuildID\"\t\t\"2\"\n\t\"UpdateResult\"\t\t\"0\"\n" +
        "\t\"BytesToDownload\"\t\t\"" + toDownload + "\"\n" +
        "\t\"BytesDownloaded\"\t\t\"" + downloaded + "\"\n}\n";

    private SteamAdapter.SteamUpdateWatch Watch(bool neededAtStart)
    {
        UseManifest("appmanifest_3768760.ready.acf");
        return new SteamAdapter.SteamUpdateWatch(GameId, Read(), neededAtStart);
    }

    private SteamAdapter.SteamUpdateStep Poll(SteamAdapter.SteamUpdateWatch watch) =>
        watch.Poll(_root, AppId, Read(), liveIpc: false, liveFolder: false);

    [Theory]
    [InlineData("appmanifest_3768760.cancelled-rollback.acf", 3, InstallPhase.Cancelled, "Update cancelled.")]
    [InlineData("appmanifest_3768760.complete.acf", 0, InstallPhase.Completed, "Up to date.")]
    [InlineData("appmanifest_3768760.complete.acf", 12, InstallPhase.Failed, "Not enough disk space for this download.")]
    public async Task TheRequestedUpdatePublishesTheOutcomeOfTheTargetBuild(string settled, int updateResult,
        InstallPhase phase, string status)
    {
        UseManifest("appmanifest_3768760.ready.acf");
        var initial = Read();
        var reports = new Collected();
        using var helper = new SteamProgressWatcher(null, AppId, GameId, reports, install: false);
        var polls = 0;

        var result = await new SteamAdapter().WatchRequestedUpdateAsync(GameId, AppId, _root, initial,
            neededAtStart: true, reports, helper, _ => throw new InvalidOperationException("Unexpected retry."),
            _ =>
            {
                if (++polls == 1) UseManifest("appmanifest_3768760.acf");
                if (polls == 2)
                {
                    var acf = File.ReadAllText(Fixture(settled));
                    UseManifestText(updateResult == 12
                        ? acf.Replace("\"UpdateResult\"\t\t\"0\"", "\"UpdateResult\"\t\t\"12\"")
                        : acf);
                }
                Assert.True(polls <= 22, "The update did not end after twenty settled samples.");
                return Task.CompletedTask;
            },
            TestContext.Current.CancellationToken);

        Assert.Equal(phase == InstallPhase.Completed, result.Ok);
        Assert.Equal(phase, reports.Last.Phase);
        Assert.Equal(status, reports.Last.Status);
        if (!result.Ok)
        {
            Assert.Equal(status, result.Message);
            Assert.DoesNotContain(reports.Events, p => p.Phase == InstallPhase.Completed);
        }
    }

    [Fact]
    public void AnOlderBuildCannotCompleteEvenWhenItsResultIsZero()
    {
        var watch = Watch(neededAtStart: true);
        UseManifest("appmanifest_3768760.acf");
        Assert.Null(Poll(watch).End);

        var rollback = File.ReadAllText(Fixture("appmanifest_3768760.cancelled-rollback.acf"));
        UseManifestText(rollback.Replace("\"UpdateResult\"\t\t\"3\"", "\"UpdateResult\"\t\t\"0\""));
        for (var poll = 0; poll < 20; poll++)
        {
            var step = Poll(watch);
            Assert.Null(step.End);
            Assert.False(step.Decision.Finalizing);
        }
    }

    [Fact]
    public async Task TheRequestedUpdatePublishesCountersOnlyFromReadableManifestSamples()
    {
        UseManifestText(Manifest("4", downloaded: 0, toDownload: 0));
        var initial = Read();
        UseManifestText(Manifest("6", downloaded: 100, toDownload: 1000));
        var reports = new Collected();
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(TestContext.Current.CancellationToken);
        using var helper = new SteamProgressWatcher(null, AppId, GameId, reports, install: false);
        var polls = 0;

        await Assert.ThrowsAsync<OperationCanceledException>(() =>
            new SteamAdapter().WatchRequestedUpdateAsync(GameId, AppId, _root, initial, neededAtStart: true,
                reports, helper, _ => throw new InvalidOperationException("Unexpected retry."),
                _ =>
                {
                    switch (++polls)
                    {
                        case 1:
                            Assert.Equal(100L, reports.Last.BytesDownloaded);
                            UseManifestText(Manifest("garbled", downloaded: 500, toDownload: 1000));
                            break;
                        case 2:
                            Assert.DoesNotContain(reports.Events, p => p.BytesDownloaded == 500 || p.Percent == 50);
                            Assert.Null(Read().BytesDownloaded);
                            UseManifestText(Manifest("6", downloaded: 500, toDownload: 1000));
                            break;
                        default:
                            Assert.Equal(500L, reports.Last.BytesDownloaded);
                            Assert.Equal(1000L, reports.Last.BytesToDownload);
                            stop.Cancel();
                            break;
                    }
                    return Task.CompletedTask;
                }, stop.Token));
    }

    [Fact]
    public void ACancelledRollbackShowsStoppedAndNeverUpToDate()
    {
        var watch = Watch(neededAtStart: false);
        var ended = new List<SteamAdapter.SteamUpdateEnd>();

        void Collect(SteamAdapter.SteamUpdateStep step)
        {
            if (step.End is { } end) ended.Add(end);
        }

        Collect(Poll(watch));
        UseManifest("appmanifest_3768760.acf");
        var working = Poll(watch);
        Collect(working);
        Assert.Null(working.End);
        Assert.False(working.Decision.Completed);

        UseManifest("appmanifest_3768760.cancelled-rollback.acf");
        for (var i = 0; i < 20; i++)
        {
            var tick = Poll(watch);
            Collect(tick);
            Assert.False(tick.Decision.Completed, $"the rolled-back build completed at poll {i}");
            Assert.False(tick.Decision.Finalizing, $"the rolled-back build finalized at poll {i}");
            Assert.False(tick.Busy, $"the rolled-back manifest stayed busy at poll {i}");
        }

        Assert.NotEmpty(ended);
        Assert.All(ended, end =>
        {
            Assert.Equal(InstallPhase.Cancelled, end.Progress.Phase);
            Assert.False(end.Result.Ok);
        });
        Assert.Contains("cancel", ended[0].Progress.Status, StringComparison.OrdinalIgnoreCase);
        Assert.Contains("cancel", ended[0].Result.Message, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain(ended, end => end.Progress.Phase == InstallPhase.Completed ||
                                            end.Result.Ok ||
                                            end.Progress.Status.Contains("Up to date", StringComparison.OrdinalIgnoreCase));
    }

    [Fact]
    public void ASettledNewBuildFinishesTheUpdateRequest()
    {
        var watch = Watch(neededAtStart: false);
        var ended = new List<SteamAdapter.SteamUpdateEnd>();

        UseManifest("appmanifest_3768760.acf");
        Assert.Null(Poll(watch).End);

        UseManifest("appmanifest_3768760.complete.acf");
        for (var i = 0; i < 20; i++)
        {
            var tick = Poll(watch);
            if (tick.End is { } end) ended.Add(end);
        }

        Assert.NotEmpty(ended);
        Assert.All(ended, end =>
        {
            Assert.Equal(InstallPhase.Completed, end.Progress.Phase);
            Assert.True(end.Result.Ok);
        });
        Assert.Equal("Up to date.", ended[^1].Progress.Status);
    }

    [Fact]
    public void AManifestWithNoParsedStateFlagsSuppliesNoByteSample()
    {
        UseManifestText(Manifest("6", downloaded: 400, toDownload: 1000));
        var watch = new SteamAdapter.SteamUpdateWatch(GameId, Read(), neededAtStart: true);

        UseManifestText(Manifest("6", downloaded: 500, toDownload: 1000));
        var moving = Poll(watch);
        Assert.True(moving.LiveBytes);
        Assert.Equal(500L, moving.Done);
        Assert.Equal(1000L, moving.To);

        UseManifestText(Manifest("garbled", downloaded: 500, toDownload: 1000));
        var snapshot = Read();
        Assert.Null(snapshot.StateFlags);
        Assert.Null(snapshot.BytesDownloaded);
        Assert.Null(snapshot.BytesToDownload);
        Assert.Null(snapshot.Name);
        var garbled = Poll(watch);
        Assert.False(garbled.LiveBytes);
        Assert.Null(garbled.Transfer.Percent);
        Assert.Null(garbled.Transfer.Downloaded);
        Assert.Null(garbled.Transfer.ToDownload);

        UseManifestText(Manifest("6", downloaded: 500, toDownload: 1000));
        var restored = Poll(watch);
        Assert.True(restored.LiveBytes);
        Assert.Equal(500L, restored.Done);
        Assert.Equal(1000L, restored.To);
        Assert.Equal(50, restored.Transfer.Percent!.Value, 3);
    }

    [Fact]
    public async Task AHelperCancelledTickReachesTheDrawerAsACancelledResult()
    {
        var ct = TestContext.Current.CancellationToken;
        var seen = new Collected();
        using var watcher = new SteamProgressWatcher(null, AppId, GameId, seen, install: false);
        var loop = new SteamWatchLoop(install: false);
        loop.Next(SteamWatchReader.Read(File.ReadAllText(Fixture("appmanifest_3768760.acf")), manifestExists: true),
            liveFolder: false);
        var tick = loop.Next(SteamWatchReader.Read(File.ReadAllText(Fixture("appmanifest_3768760.cancelled-rollback.acf")),
            manifestExists: true), liveFolder: false);
        using var lines = new StringReader(JsonSerializer.Serialize(new
        {
            GameId, tick.Phase, tick.Percent, tick.BytesDownloaded, tick.BytesToDownload, tick.Status,
            tick.HasTelemetry, Sequence = 7,
        }));

        await watcher.PumpAsync(lines, ct);

        var progress = seen.Last;
        Assert.Equal(InstallPhase.Cancelled, progress.Phase);
        Assert.Equal("Update cancelled.", progress.Status);
        Assert.Null(progress.Percent);
        Assert.Null(progress.BytesDownloaded);
        Assert.False(progress.IsActive);
        Assert.False(progress.CanCancel);

        UseManifest("appmanifest_3768760.ready.acf");
        var result = await new SteamAdapter().WatchRequestedUpdateAsync(GameId, AppId, _root, Read(),
            neededAtStart: true, seen, watcher, _ => throw new InvalidOperationException("Unexpected retry."),
            _ => throw new InvalidOperationException("The update kept polling after Steam cancelled."), ct);
        Assert.False(result.Ok);
        Assert.Equal("Update cancelled.", result.Message);
        Assert.DoesNotContain(seen.Events, p => p.Phase == InstallPhase.Completed);
    }

    [Fact]
    public async Task APreviousRollbackDoesNotCancelTheRetryBeforeItsNewBuildLands()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.cancelled-rollback.acf");
        var initial = Read();
        var reports = new Collected();
        using var watcher = new SteamProgressWatcher(null, AppId, GameId, reports, install: false);
        var loop = new SteamWatchLoop(install: false, initial.Revision);

        SteamWatchTick Sample(long downloaded)
        {
            var path = Path.Combine(_root, "steamapps", $"appmanifest_{AppId}.acf");
            var file = SteamManifestFile.Read(path);
            return loop.Next(SteamWatchReader.Read(file, ipcDownloaded: downloaded, ipcToDownload: 1_000), liveFolder: false);
        }

        var polls = 0;
        var result = await new SteamAdapter().WatchRequestedUpdateAsync(GameId, AppId, _root, initial,
            neededAtStart: true, reports, watcher, _ => throw new InvalidOperationException("Unexpected retry."),
            async _ =>
            {
                switch (++polls)
                {
                    case 1:
                        var downloading = Sample(100);
                        Assert.Equal("downloading", downloading.Phase);
                        Assert.Equal(100L, downloading.BytesDownloaded);
                        var beforeLanding = Sample(1_000);
                        using (var lines = new StringReader(string.Join('\n',
                            new[] { downloading, beforeLanding }.Select((tick, i) => JsonSerializer.Serialize(new
                            {
                                GameId, tick.Phase, tick.Percent, tick.BytesDownloaded, tick.BytesToDownload, tick.Status,
                                tick.HasTelemetry, Sequence = i + 1,
                            })))))
                            await watcher.PumpAsync(lines, ct);
                        break;
                    case 2:
                        UseManifest("appmanifest_3768760.complete.acf");
                        break;
                }
                Assert.True(polls <= 22, "The retry did not end after the build landed.");
            }, ct);

        Assert.DoesNotContain(reports.Events, p => p.Phase == InstallPhase.Cancelled);
        Assert.Null(watcher.StoppedUpdateResult);
        Assert.True(result.Ok, result.Message);
        Assert.Equal(InstallPhase.Completed, reports.Last.Phase);
        Assert.Equal("Up to date.", reports.Last.Status);
        for (var poll = 0; poll < 19; poll++)
            Assert.False(Sample(1_000).Completed);
        Assert.True(Sample(1_000).Completed);
    }

    [Fact]
    public async Task AStoppingReportForThisRequestCanAttributeAnUnchangedRollback()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.cancelled-rollback.acf");
        var initial = Read();
        var logs = Path.Combine(_root, "logs");
        Directory.CreateDirectory(logs);
        var log = Path.Combine(logs, "content_log.txt");
        const string stopping = "[2026-12-10 13:00:18] AppID " + AppId +
                                " App update changed : Running Update,Stopping,\n";
        File.WriteAllText(log, stopping);
        var offset = SteamStoppingLog.Offset(_root);
        var loop = new SteamWatchLoop(install: false, initial.Revision,
            () => SteamStoppingLog.ReportedSince(_root, AppId, offset));
        var file = SteamManifestFile.Read(Path.Combine(_root, "steamapps", $"appmanifest_{AppId}.acf"));
        var sample = SteamWatchReader.Read(file, ipcDownloaded: 1_000, ipcToDownload: 1_000);

        File.AppendAllText(log, stopping.Replace(AppId, "2073850"));
        Assert.NotEqual("cancelled", loop.Next(sample, liveFolder: false).Phase);
        File.AppendAllText(log, stopping);
        Assert.Equal("cancelled", loop.Next(sample, liveFolder: false).Phase);

        var reports = new Collected();
        using var watcher = new SteamProgressWatcher(null, AppId, GameId, reports, install: false);
        var result = await new SteamAdapter().WatchRequestedUpdateAsync(GameId, AppId, _root, initial,
            neededAtStart: true, reports, watcher, _ => throw new InvalidOperationException("Unexpected retry."),
            _ => throw new InvalidOperationException("The request kept polling after Steam stopped."), ct, offset);
        Assert.False(result.Ok);
        Assert.Equal("Update cancelled.", result.Message);
        Assert.Equal(InstallPhase.Cancelled, reports.Last.Phase);
    }

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_root, recursive: true); } catch { }
    }

    private sealed class Collected : IProgress<InstallProgress>
    {
        private readonly List<InstallProgress> _seen = [];

        public IReadOnlyList<InstallProgress> Events
        {
            get { lock (_seen) return _seen.ToArray(); }
        }

        public void Report(InstallProgress value)
        {
            lock (_seen) _seen.Add(value);
        }

        public InstallProgress Last
        {
            get
            {
                lock (_seen) return _seen.Count == 0 ? new InstallProgress() : _seen[^1];
            }
        }
    }
}
