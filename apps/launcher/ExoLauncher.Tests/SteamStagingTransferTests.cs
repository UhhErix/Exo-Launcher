using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection(SteamTransferCollection.Name)]
public sealed class SteamStagingTransferTests : IDisposable
{
    private const string AppId = "3768760";
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-steam-staging-" + Guid.NewGuid().ToString("N"));

    private void UseManifest(string fixture, string appId = AppId, string log = "content_log.txt")
    {
        Directory.CreateDirectory(Path.Combine(_root, "logs"));
        WriteManifest(appId, File.ReadAllText(Fixture(fixture)));
        WriteLibraryFolders(_root);
        File.Copy(Fixture(log), Path.Combine(_root, "logs", "content_log.txt"), overwrite: true);
    }

    private static void WriteLibraryFolders(string root)
    {
        var apps = Path.Combine(root, "steamapps");
        Directory.CreateDirectory(apps);
        File.WriteAllText(Path.Combine(apps, "libraryfolders.vdf"),
            "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"" +
            root.Replace("\\", "\\\\") + "\"\n\t}\n}\n");
    }

    private void WriteManifest(string appId, string text)
    {
        var apps = Path.Combine(_root, "steamapps");
        Directory.CreateDirectory(apps);
        File.WriteAllText(Path.Combine(apps, $"appmanifest_{appId}.acf"), text);
    }

    private void AppendLog(string line) =>
        File.AppendAllText(Path.Combine(_root, "logs", "content_log.txt"), line + Environment.NewLine);

    private string ManifestPath(string appId = AppId) =>
        Path.Combine(_root, "steamapps", $"appmanifest_{appId}.acf");

    private static string Stamp(DateTime at) => at.ToString("yyyy-MM-dd HH:mm:ss");

    private sealed class Collected : IProgress<InstallProgress>
    {
        private readonly List<InstallProgress> _seen = [];

        public void Report(InstallProgress value)
        {
            lock (_seen) _seen.Add(value);
        }

        public bool SawPhase(InstallPhase phase)
        {
            lock (_seen) return _seen.Any(progress => progress.Phase == phase);
        }

        public InstallProgress Last
        {
            get
            {
                lock (_seen) return _seen.Count == 0 ? new InstallProgress() : _seen[^1];
            }
        }
    }

    private void SetStaged(long staged)
    {
        var path = Path.Combine(_root, "steamapps", $"appmanifest_{AppId}.acf");
        var text = File.ReadAllText(path);
        text = System.Text.RegularExpressions.Regex.Replace(text,
            "\"BytesStaged\"\\s+\"\\d+\"", "\"BytesStaged\"\t\t\"" + staged + "\"");
        File.WriteAllText(path, text);
    }

    private static string Fixture(string name) => Repo.PathOf("ExoLauncher.Tests", "Fixtures", "SteamStaging", name);

    private static void AssertGolden(string name, object reply)
    {
        var actual = NormalizeJson(JsonSerializer.Serialize(reply));
        var path = Fixture(name);
        if (Environment.GetEnvironmentVariable("EXO_UPDATE_STEAM_GOLDEN") == "1")
        {
            File.WriteAllText(path, actual);
            return;
        }
        Assert.Equal(File.ReadAllText(path).Replace("\r\n", "\n"), actual);
    }

    private static string NormalizeJson(string json) =>
        JsonNode.Parse(json)!.ToJsonString(new JsonSerializerOptions
        {
            WriteIndented = true,
            Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        }).Replace("\r\n", "\n") + "\n";

    private static GameEntry Game(bool updateAvailable = false) => new()
    {
        Id = $"steam:{AppId}",
        Title = "007 First Light",
        Store = StoreKind.Steam,
        Installed = true,
        UpdateAvailable = updateAvailable,
        LaunchTarget = AppId,
        Path = @"C:\Steam\steamapps\common\007 First Light",
        SteamAppType = "game",
    };

    private LaunchOrchestrator NewOrchestrator(
        List<string> followed,
        IReadOnlyList<IStoreAdapter>? adapters = null,
        Func<GameEntry, IProgress<InstallProgress>, CancellationToken, Task<SteamFollowResult>>? runSteamFollow = null) =>
        new(
            adapters: adapters ?? [],
            settings: new SettingsService(),
            deps: new DependencyService(),
            achievements: new AchievementService(),
            stopGame: null,
            downloadIntentStore: null,
            readSteamTransfer: appId => SteamAdapter.ObserveTransfer(_root, appId),
            scanSteamTransfers: () => SteamAdapter.ScanTransfers(_root),
            runSteamFollow: runSteamFollow ?? ((game, _, _) =>
            {
                followed.Add(game.Id);
                return Task.FromResult(new SteamFollowResult(SteamFollowOutcome.Idle));
            }));

    [Fact]
    public void ASteamStagingUpdateExoNeverStartedIsListedWithStagedBytes()
    {
        UseManifest("appmanifest_3768760.acf");
        var followed = new List<string>();
        var orchestrator = NewOrchestrator(followed);

        orchestrator.FollowSteamTransfers([Game()]);

        var progress = orchestrator.CurrentProgress;
        Assert.Equal(InstallPhase.Installing, progress.Phase);
        Assert.True(progress.IsActive);
        Assert.Equal(10_682_210_004L, progress.BytesDownloaded);
        Assert.Equal(57_645_409_520L, progress.BytesToDownload);
        Assert.InRange(progress.Percent!.Value, 18.4, 18.6);

        var line = Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        Assert.Equal($"steam:{AppId}", line.GameId);
        Assert.Equal("007 First Light", line.Title);
        Assert.Equal("installing", line.State);
        Assert.True(line.External);
        Assert.False(line.CanPause);
        Assert.Equal([$"steam:{AppId}"], followed);
    }

    [Fact]
    public void TheDownloadsReplyForTheStagingFixtureMatchesTheCheckedInGolden()
    {
        UseManifest("appmanifest_3768760.acf");
        var orchestrator = NewOrchestrator([]);

        orchestrator.FollowSteamTransfers([Game()]);

        var line = Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        using var golden = JsonDocument.Parse(File.ReadAllText(Fixture("downloads-list.json")));
        var want = golden.RootElement.GetProperty("lines")[0];
        Assert.Equal(want.GetProperty("gameId").GetString(), line.GameId);
        Assert.Equal(want.GetProperty("title").GetString(), line.Title);
        Assert.Equal(want.GetProperty("store").GetString(), line.Store);
        Assert.Equal(want.GetProperty("state").GetString(), line.State);
        Assert.Equal(want.GetProperty("canPause").GetBoolean(), line.CanPause);
        Assert.Equal(want.GetProperty("external").GetBoolean(), line.External);
    }

    [Fact]
    public void TheSameUpdateWhileBytesAreStillArrivingIsDownloadingWithDownloadedBytes()
    {
        UseManifest("appmanifest_3768760.downloading.acf");
        var orchestrator = NewOrchestrator([]);

        orchestrator.FollowSteamTransfers([Game()]);

        var progress = orchestrator.CurrentProgress;
        Assert.Equal(InstallPhase.Downloading, progress.Phase);
        Assert.Equal(332_970_592L, progress.BytesDownloaded);
        Assert.Equal(8_418_686_032L, progress.BytesToDownload);
        Assert.Equal("downloading", Assert.Single(orchestrator.DownloadsSnapshot().Lines).State);
    }

    [Fact]
    public void AFinishedUpdateIsGoneFromDownloads()
    {
        UseManifest("appmanifest_3768760.complete.acf");
        var followed = new List<string>();
        var orchestrator = NewOrchestrator(followed);

        orchestrator.FollowSteamTransfers([Game(updateAvailable: true)]);

        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);
        Assert.Empty(followed);
        Assert.False(orchestrator.CurrentProgress.IsActive);
    }

    [Fact]
    public void SteamPausedAndQueuedUpdatesAreListedInDownloadsWithoutStartingAFollow()
    {
        UseManifest("appmanifest_3768760.paused.acf");
        var followed = new List<string>();
        var paused = NewOrchestrator(followed);
        paused.FollowSteamTransfers([Game()]);
        Assert.Equal("paused", Assert.Single(paused.DownloadsSnapshot().Lines).State);
        Assert.Empty(followed);

        UseManifest("appmanifest_3768760.queued.acf");
        var queued = NewOrchestrator(followed);
        queued.FollowSteamTransfers([Game()]);
        Assert.Equal("queued", Assert.Single(queued.DownloadsSnapshot().Lines).State);
        Assert.Empty(followed);
    }

    [Fact]
    public void ExoStartingMidTransferNeedsNoLibraryUpdateAndNoInstalledFlag()
    {
        UseManifest("appmanifest_3768760.acf");
        var followed = new List<string>();
        var orchestrator = NewOrchestrator(followed);
        var installing = new GameEntry
        {
            Id = $"steam:{AppId}",
            Title = "007 First Light",
            Store = StoreKind.Steam,
            Installed = false,
            EntitlementState = EntitlementState.Owned,
            LaunchTarget = AppId,
            SteamAppType = "game",
        };

        orchestrator.FollowSteamTransfers([installing]);

        Assert.Equal("installing", Assert.Single(orchestrator.DownloadsSnapshot().Lines).State);
        Assert.Single(followed);
        Assert.True(SteamAdapter.ObserveTransfer(_root, AppId).IsActive);
    }

    [Fact]
    public void ExosOwnSteamUpdateReadsTheSameStagedCounters()
    {
        var sample = SteamTransferProgress.Resolve(8_418_686_032, 8_418_686_032, 10_682_210_004, 57_645_409_520,
            busy: true,
            baselineDownloaded: 8_418_686_032,
            baselineToDownload: 8_418_686_032,
            baselineStaged: 10_682_210_004,
            baselineToStage: 57_645_409_520,
            stateFlags: 1030);

        Assert.Equal("installing", sample.Phase);
        Assert.Equal(10_682_210_004L, sample.Downloaded);
        Assert.Equal(57_645_409_520L, sample.ToDownload);
        Assert.InRange(sample.Percent!.Value, 18.4, 18.6);
    }

    [Fact]
    public void TailAndManifestReadersHonorByteOffsetsAndEncodingAcrossReplacements()
    {
        var path = ManifestPath();
        Directory.CreateDirectory(Path.Combine(_root, "steamapps"));
        Encoding[] encodings = [new UTF8Encoding(false), Encoding.UTF8, Encoding.Unicode,
            Encoding.BigEndianUnicode, Encoding.UTF32];
        var line = $"[2026-08-10 12:30:41] AppID {AppId} App update changed : Running Update,Staging, \u2603\U0001F30A\r\n";
        foreach (var encoding in encodings)
        foreach (var repeats in new[] { 1, 15, 75, 1400 })
        {
            var text = string.Concat(Enumerable.Repeat(line, repeats));
            File.WriteAllText(path, text, encoding);
            Assert.Equal(text, SteamManifestFile.Read(path).Text);
            var bytes = File.ReadAllBytes(path);
            foreach (var size in new[] { 0, 1, 13, 1024, 96 * 1024 })
            {
                using var stream = new MemoryStream(bytes);
                stream.Position = Math.Max(0, bytes.Length - size);
                using var reader = new StreamReader(stream);
                Assert.Equal(reader.ReadToEnd(), SteamContentLogProgress.ReadTail(path, size));
            }
        }
    }

    [Fact]
    public void AChangedOrTruncatedLogNeverReusesThePreviousTransfer()
    {
        var path = Path.Combine(_root, "logs", "content_log.txt");
        WriteLog($"AppID {AppId} App update changed : Running Update,Downloading,");
        Assert.Equal(SteamLogPhase.Downloading, SteamContentLogProgress.TryReadPhase(_root, AppId).Phase);
        File.Move(path, path + ".old");
        Assert.Equal(SteamTransferLog.Empty, SteamContentLogProgress.TryReadPhase(_root, AppId));
        WriteLog($"AppID {AppId} App update changed : Running Update,Staging,");
        Assert.Equal(SteamLogPhase.Staging, SteamContentLogProgress.TryReadPhase(_root, AppId).Phase);
        using (File.Open(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None))
            Assert.Equal(SteamTransferLog.Empty, SteamContentLogProgress.TryReadPhase(_root, AppId));
        WriteLog($"AppID {AppId} App update changed : ");
        Assert.Empty(SteamContentLogProgress.ParsePhases(File.ReadAllText(path)));
        Assert.Equal(SteamTransferLog.Empty, SteamContentLogProgress.TryReadPhase(_root, AppId));
    }

    [Fact]
    public void EachAppKeepsItsLatestPhaseWhenOtherTransfersInterleave()
    {
        foreach (var (word, expected) in new[]
        {
            ("Downloading", SteamLogPhase.Downloading), ("Staging", SteamLogPhase.Staging),
            ("Committing", SteamLogPhase.Committing), ("Validating", SteamLogPhase.Verifying),
            ("Preallocating", SteamLogPhase.Allocating),
        })
        foreach (var running in new[] { "Update Started", "Update Running", "Update Queued,Update Running" })
        foreach (var newline in new[] { "\r\n", "\n" })
        {
            var text = string.Join(newline,
                "AppID 19 App update changed : Running Update,Stopping,",
                $"AppID 19 App update changed : Running Update,{word},",
                "AppID 190 App update changed : Running Update,Downloading,",
                "AppID 190 update canceled : by user",
                $"[2026-08-10 12:30:41] AppID 19 state changed : {running},",
                "AppID 19 state changed : ",
                "truncated AppID 19 update canceled : by user");
            var all = SteamContentLogProgress.ParsePhases(text);
            var stamp = new DateTimeOffset(new DateTime(2026, 8, 10, 12, 30, 41, DateTimeKind.Local)).ToUniversalTime();
            Assert.Equal(new SteamTransferLog(expected, false, stamp), all["19"]);
            Assert.Equal(new SteamTransferLog(SteamLogPhase.Idle, false), all["190"]);
            foreach (var id in new[] { "19", "190", "1" })
                Assert.Equal(all.GetValueOrDefault(id), SteamContentLogProgress.TryParsePhase(text, id));
        }
    }

    [Fact]
    public void FollowingAFullLogKeepsAllocationsBoundedByAppsInsteadOfEvents()
    {
        var history = string.Concat(Enumerable.Repeat(File.ReadAllText(Fixture("content_log.txt")) + "\n", 48));
        WriteLog(history);
        var expected = SteamContentLogProgress.ParsePhases(history);
        Assert.Equal(SteamLogPhase.Staging, expected[AppId].Phase);
        Assert.Equal(expected[AppId], SteamContentLogProgress.TryReadPhase(_root, AppId));
        var before = GC.GetAllocatedBytesForCurrentThread();
        var phases = SteamContentLogProgress.ParsePhases(history);
        var one = SteamContentLogProgress.TryParsePhase(history, AppId);
        var allocated = GC.GetAllocatedBytesForCurrentThread() - before;
        Assert.Equal(expected, phases);
        Assert.Equal(expected[AppId], one);
        Assert.InRange(allocated, 0, 32 * 1024);
    }

    [Fact]
    public void ReadingManifestFieldsFitsTheTransferScanAllocationBudget()
    {
        var manifest = File.ReadAllText(Fixture("appmanifest_3768760.acf"));
        var expected = SteamTransferScan.ReadFacts(AppId, manifest);
        var before = GC.GetAllocatedBytesForCurrentThread();
        var actual = SteamTransferScan.ReadFacts(AppId, manifest);
        var allocated = GC.GetAllocatedBytesForCurrentThread() - before;
        Assert.Equal(expected, actual);
        Assert.InRange(allocated, 0, 12 * 1024);
    }

    [Fact]
    public void AFollowAndAFullScanAgreeWhileSteamWritesCountersAndFlagsSeparately()
    {
        WriteLibraryFolders(_root);
        foreach (var flags in new[] { SteamStateFlags.FullyInstalled, SteamStateFlags.UpdateRequired, SteamStateFlags.UpdatePaused })
        foreach (var done in new[] { 0, 50, 100 })
        foreach (var staged in new[] { 0, 100 })
        {
            WriteManifest(AppId, $$"""
                "AppState"
                {
                    "appid" "{{AppId}}"
                    "name" "Transfer fixture"
                    "StateFlags" "{{flags}}"
                    "BytesDownloaded" "{{done}}"
                    "BytesToDownload" "100"
                    "BytesStaged" "{{staged}}"
                    "BytesToStage" "100"
                }
                """);
            foreach (var phase in new[] { "Downloading", "Staging", "Committing", "Preallocating", "Validating", "None" })
            {
                WriteLog($"AppID {AppId} App update changed : Running Update,{phase},");
                var scanned = Assert.Single(SteamAdapter.ScanTransfers(_root).Candidates);
                var log = SteamContentLogProgress.TryReadPhase(_root, AppId);
                var expected = SteamAdapter.Classify(scanned.Facts, log);
                Assert.False(scanned.Unreadable);
                Assert.Equal(expected, scanned.Reading);
                Assert.Equal(expected, SteamAdapter.ObserveTransfer(_root, AppId));
            }
        }
    }

    [Fact]
    public void TheContentLogSaysStagingWhenTheManifestCarriesNoStagingBit()
    {
        var log = File.ReadAllText(Fixture("content_log.txt"));

        var staging = SteamContentLogProgress.TryParsePhase(log, AppId);
        Assert.Equal(SteamLogPhase.Staging, staging.Phase);
        Assert.False(staging.Suspended);

        var preempted = SteamContentLogProgress.TryParsePhase(log, "2073850");
        Assert.True(preempted.Suspended);
    }

    [Fact]
    public void ASteamTransferIsFoundWhenAnotherStoreIsTheSelectedSource()
    {
        UseManifest("appmanifest_3768760.acf");
        var orchestrator = NewOrchestrator([]);
        var selected = new GameEntry
        {
            Id = "epic:007-first-light",
            Title = "007 First Light",
            Store = StoreKind.Epic,
            Installed = true,
            Owned = true,
            LaunchTarget = "007-first-light",
        };

        orchestrator.ObserveExternalTransfers([selected]);

        var line = Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        Assert.Equal($"steam:{AppId}", line.GameId);
        Assert.Equal("007 First Light", line.Title);
        Assert.Equal("steam", line.Store);
        Assert.Equal("installing", line.State);
        Assert.Equal("installing", line.Phase);
        Assert.True(line.External);
        Assert.Equal(10_682_210_004L, line.BytesDownloaded);
        Assert.Equal(57_645_409_520L, line.BytesToDownload);
    }

    [Fact]
    public void ASteamTransferForAnAppOutsideTheGameCatalogIsFound()
    {
        UseManifest("appmanifest_228980.acf", appId: "228980");
        var followed = new List<string>();
        var orchestrator = NewOrchestrator(followed);

        orchestrator.ObserveExternalTransfers([]);

        var line = Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        Assert.Equal("steam:228980", line.GameId);
        Assert.Equal("Steamworks Common Redistributables", line.Title);
        Assert.Equal("installing", line.State);
        Assert.Equal(500_000_000L, line.BytesDownloaded);
        Assert.Equal(3_100_000_000L, line.BytesToDownload);
        Assert.Equal(["steam:228980"], followed);
    }

    [Fact]
    public void TheQueuedUpdateFromTheSuppliedLogStaysListedBesideTheRunningOne()
    {
        UseManifest("appmanifest_3768760.acf");
        WriteManifest(QueuedAppId, File.ReadAllText(Fixture("appmanifest_2073850.acf")));
        var followed = new List<string>();
        var orchestrator = NewOrchestrator(followed);

        orchestrator.ObserveExternalTransfers([Game()]);

        var running = Assert.Single(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{AppId}");
        Assert.Equal("installing", running.State);
        var waiting = Assert.Single(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{QueuedAppId}");
        var snapshot = orchestrator.DownloadsSnapshot();
        AssertGolden("downloads-list-two-app.json", WebHostBridge.DownloadsReply(snapshot.Lines, snapshot.Held,
            snapshot.PausedByPlayer,
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase) { [$"steam:{AppId}"] = "007 First Light" },
            autoUpdateGames: true, _ => true));
        Assert.Equal("queued", waiting.State);
        Assert.Equal("THE FINALS", waiting.Title);
        Assert.Equal("steam", waiting.Store);
        Assert.True(waiting.External);
        Assert.False(waiting.CanPause);
        Assert.Equal([$"steam:{AppId}"], followed);

        WriteManifest(QueuedAppId, File.ReadAllText(Fixture("appmanifest_2073850.complete.acf")));
        AppendLog("[2026-12-10 13:02:00] AppID 2073850 App update changed : None");
        orchestrator.ObserveExternalTransfers([Game()]);

        Assert.DoesNotContain(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{QueuedAppId}");
        Assert.Contains(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{AppId}");
    }

    [Fact]
    public void AMerelyAvailableSteamUpdateIsNotListedAsAQueuedTransfer()
    {
        UseManifest("appmanifest_2073850.available.acf", appId: QueuedAppId, log: "content_log.stopped.txt");
        var orchestrator = NewOrchestrator([]);

        orchestrator.ObserveExternalTransfers([]);

        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);
    }

    [Fact]
    public async Task AStoppedStagingFollowDeliversSteamDiskSpaceFailureAndLeavesNoRow()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var failed = new TaskCompletionSource<InstallProgress>(TaskCreationOptions.RunContinuationsAsynchronously);
        var orchestrator = NewOrchestrator([], runSteamFollow: (game, progress, token) =>
            SteamAdapter.FollowAsync(game, progress, token, _root));
        orchestrator.ProgressChanged += progress =>
        {
            if (progress.Phase == InstallPhase.Failed) failed.TrySetResult(progress);
        };

        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Equal("installing", Assert.Single(orchestrator.DownloadsSnapshot().Lines).State);

        UseManifest("appmanifest_3768760.stopped.acf", log: "content_log.stopped.txt");
        var failure = await failed.Task.WaitAsync(TimeSpan.FromSeconds(15), ct);

        Assert.False(failure.IsActive);
        Assert.Equal($"steam:{AppId}", failure.GameId);
        Assert.Contains("Not enough disk space", failure.Status);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);
        Assert.False(SteamAdapter.ObserveTransfer(_root, AppId).IsListed);
    }

    [Fact]
    public async Task ACanceledStagingFollowLeavesNoRowAndNoFailureNotice()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var ended = new TaskCompletionSource<InstallProgress>(TaskCreationOptions.RunContinuationsAsynchronously);
        var failed = 0;
        var orchestrator = NewOrchestrator([], runSteamFollow: (game, progress, token) =>
            SteamAdapter.FollowAsync(game, progress, token, _root));
        orchestrator.ProgressChanged += progress =>
        {
            if (progress.Phase == InstallPhase.Failed) Interlocked.Increment(ref failed);
            if (!progress.IsActive) ended.TrySetResult(progress);
        };

        orchestrator.ObserveExternalTransfers([Game()]);
        UseManifest("appmanifest_3768760.canceled.acf", log: "content_log.canceled.txt");
        var end = await ended.Task.WaitAsync(TimeSpan.FromSeconds(15), ct);

        Assert.NotEqual(InstallPhase.Failed, end.Phase);
        Assert.Equal(0, Volatile.Read(ref failed));
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);
    }

    [Fact]
    public void ASteamRetryAfterAStoppedJobIsListedAgain()
    {
        UseManifest("appmanifest_3768760.stopped.acf", log: "content_log.stopped.txt");
        Assert.False(SteamAdapter.ObserveTransfer(_root, AppId).IsListed);

        UseManifest("appmanifest_3768760.acf");
        var retry = SteamAdapter.ObserveTransfer(_root, AppId);

        Assert.True(retry.IsActive);
        Assert.Equal(SteamTransferState.Staging, retry.State);
        Assert.Equal(10_682_210_004L, retry.Done);
    }

    [Fact]
    public async Task AnExoJobRunningBesideSteamKeepsBothRowsTelemetry()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var adapter = new FixtureEpicAdapter();
        var orchestrator = NewOrchestrator([], adapters: [adapter]);
        var epic = new GameEntry
        {
            Id = "epic:007-on-epic",
            Title = "007 on Epic",
            Store = StoreKind.Epic,
            Owned = true,
            CanInstall = true,
            LaunchTarget = "007-on-epic",
        };

        var job = orchestrator.InstallAsync(epic, outer: ct);
        await adapter.Started.Task.WaitAsync(TimeSpan.FromSeconds(15), ct);
        orchestrator.ObserveExternalTransfers([epic]);

        var epicProgress = orchestrator.CurrentProgress;
        Assert.Equal("epic:007-on-epic", epicProgress.GameId);
        Assert.Equal(InstallPhase.Downloading, epicProgress.Phase);
        Assert.Equal(420_000_000L, epicProgress.BytesDownloaded);

        var lines = orchestrator.DownloadsSnapshot().Lines;
        var steam = Assert.Single(lines, line => line.GameId == $"steam:{AppId}");
        Assert.Equal("installing", steam.State);
        Assert.Equal("installing", steam.Phase);
        Assert.Equal(10_682_210_004L, steam.BytesDownloaded);
        Assert.Equal(57_645_409_520L, steam.BytesToDownload);
        Assert.Equal("running", Assert.Single(lines, line => line.GameId == "epic:007-on-epic").State);

        var reply = WebHostBridge.DownloadsReplyLines(lines,
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["steam:3768760"] = "007 First Light",
                ["epic:007-on-epic"] = "007 on Epic",
            }, _ => true);
        var json = JsonSerializer.Serialize(reply);
        Assert.Contains($"\"bytesDownloaded\":{10_682_210_004L}", json);
        Assert.Contains("\"phase\":\"installing\"", json);
        var snapshot = orchestrator.DownloadsSnapshot();
        AssertGolden("downloads-list-exo-job.json", WebHostBridge.DownloadsReply(snapshot.Lines, snapshot.Held,
            snapshot.PausedByPlayer,
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["steam:3768760"] = "007 First Light",
                ["epic:007-on-epic"] = "007 on Epic",
            }, autoUpdateGames: true, _ => true));

        SetStaged(12_000_000_000);
        orchestrator.ObserveExternalTransfers([epic]);

        var after = orchestrator.DownloadsSnapshot().Lines;
        Assert.Equal(12_000_000_000L, Assert.Single(after, line => line.GameId == $"steam:{AppId}").BytesDownloaded);
        Assert.Equal(epicProgress.GameId, orchestrator.CurrentProgress.GameId);
        Assert.Equal(epicProgress.BytesDownloaded, orchestrator.CurrentProgress.BytesDownloaded);
        var epicLine = Assert.Single(after, line => line.GameId == "epic:007-on-epic");
        Assert.Equal("running", epicLine.State);
        Assert.Null(epicLine.Phase);

        orchestrator.Cancel();
        var result = await job.WaitAsync(TimeSpan.FromSeconds(15), ct);
        Assert.False(result.Ok);
    }

    [Fact]
    public void ALockedManifestTickKeepsTheActiveSteamRow()
    {
        UseManifest("appmanifest_3768760.acf");
        var hold = new TaskCompletionSource<SteamFollowResult>(TaskCreationOptions.RunContinuationsAsynchronously);
        var orchestrator = NewOrchestrator([], runSteamFollow: (_, _, _) => hold.Task);
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Equal("installing", Assert.Single(orchestrator.DownloadsSnapshot().Lines).State);

        for (var i = 0; i < ExternalTransferLedger.MissingScansBeforeRemoval + 1; i++)
        {
            using (new FileStream(ManifestPath(), FileMode.Open, FileAccess.Write, FileShare.None))
            {
                orchestrator.ObserveExternalTransfers([Game()]);
            }
            Assert.Equal($"steam:{AppId}", Assert.Single(orchestrator.DownloadsSnapshot().Lines).GameId);
        }

        var line = Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        Assert.Equal($"steam:{AppId}", line.GameId);
        Assert.Equal("installing", line.State);
        Assert.Equal(10_682_210_004L, line.BytesDownloaded);
        Assert.Equal(57_645_409_520L, line.BytesToDownload);
        hold.SetResult(new SteamFollowResult(SteamFollowOutcome.Idle));
    }

    [Fact]
    public void FollowedProgressRestoresTheDrawerRowAfterAMissingManifest()
    {
        UseManifest("appmanifest_3768760.acf");
        var hold = new TaskCompletionSource<SteamFollowResult>(TaskCreationOptions.RunContinuationsAsynchronously);
        IProgress<InstallProgress>? updates = null;
        var orchestrator = NewOrchestrator([], runSteamFollow: (_, progress, _) =>
        {
            updates = progress;
            return hold.Task;
        });
        orchestrator.ObserveExternalTransfers([Game()]);
        File.Move(ManifestPath(), ManifestPath() + ".gone");
        for (var i = 0; i < ExternalTransferLedger.MissingScansBeforeRemoval; i++)
            orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);
        var changed = 0;
        orchestrator.DownloadQueueChanged += () => changed++;
        Assert.NotNull(updates);
        updates.Report(new InstallProgress
        {
            GameId = Game().Id, Phase = InstallPhase.Downloading, Percent = 37,
            BytesDownloaded = 370, BytesToDownload = 1000,
        });
        var row = Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        Assert.True(row.External);
        Assert.False(row.CanPause);
        Assert.Equal(Game().Title, row.Title);
        Assert.Equal(orchestrator.CurrentProgress.Percent, row.Percent);
        Assert.Equal(1, changed);
        hold.SetResult(new SteamFollowResult(SteamFollowOutcome.Idle));
    }

    [Fact]
    public void AManifestMissingForOneScanKeepsTheRowAndThreeMissingScansInARowRemoveIt()
    {
        UseManifest("appmanifest_3768760.acf");
        var hold = new TaskCompletionSource<SteamFollowResult>(TaskCreationOptions.RunContinuationsAsynchronously);
        var orchestrator = NewOrchestrator([], runSteamFollow: (_, _, _) => hold.Task);
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Equal("installing", Assert.Single(orchestrator.DownloadsSnapshot().Lines).State);

        File.Move(ManifestPath(), ManifestPath() + ".gone");
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Equal("installing", Assert.Single(orchestrator.DownloadsSnapshot().Lines).State);

        File.Move(ManifestPath() + ".gone", ManifestPath());
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Equal("installing", Assert.Single(orchestrator.DownloadsSnapshot().Lines).State);

        File.Move(ManifestPath(), ManifestPath() + ".gone");
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);
        hold.SetResult(new SteamFollowResult(SteamFollowOutcome.Idle));
    }

    [Fact]
    public async Task AFollowKeepsGoingThroughALockedManifestInsteadOfFailingAtOnce()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var seen = new Collected();
        var follow = SteamAdapter.FollowAsync(Game(), seen, ct, _root);

        using (new FileStream(ManifestPath(), FileMode.Open, FileAccess.Write, FileShare.None))
        {
            await Task.Delay(2500, ct);
            Assert.False(follow.IsCompleted, "a locked manifest is no information, not the end of the transfer");
        }

        Assert.True(seen.SawPhase(InstallPhase.Installing), "progress kept arriving while the manifest was locked");
        WriteManifest(AppId, File.ReadAllText(Fixture("appmanifest_3768760.complete.acf")));
        var result = await follow.WaitAsync(TimeSpan.FromSeconds(15), ct);
        Assert.Equal(SteamFollowOutcome.Completed, result.Outcome);
    }

    [Fact]
    public void ANewerStagingEventAfterAStoppedManifestListsTheRetryButAnOlderOneNeverDoes()
    {
        UseManifest("appmanifest_3768760.stopped.acf", log: "content_log.stopped.txt");
        var orchestrator = NewOrchestrator([]);
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);

        AppendLog($"[{Stamp(DateTime.Now.AddDays(-1))}] AppID {AppId} App update changed : Running Update,Staging,");
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);

        File.SetLastWriteTimeUtc(ManifestPath(), DateTime.UtcNow.AddDays(-2));
        AppendLog($"[{Stamp(DateTime.Now.AddMinutes(-1))}] AppID {AppId} App update changed : Running Update,Staging,");
        orchestrator.ObserveExternalTransfers([Game()]);

        var retried = Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        Assert.Equal($"steam:{AppId}", retried.GameId);
        Assert.Equal("installing", retried.State);
    }

    [Fact]
    public void ASchedulerRemovalTakesTheQueuedUpdateOutOfTheDrawer()
    {
        UseManifest("appmanifest_3768760.acf");
        WriteManifest(QueuedAppId, File.ReadAllText(Fixture("appmanifest_2073850.acf")));
        var orchestrator = NewOrchestrator([]);

        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Equal("queued", Assert.Single(orchestrator.DownloadsSnapshot().Lines,
            line => line.GameId == $"steam:{QueuedAppId}").State);

        WriteManifest(QueuedAppId, File.ReadAllText(Fixture("appmanifest_2073850.available.acf")));
        AppendLog($"[{Stamp(DateTime.Now.AddMinutes(-1))}] AppID {QueuedAppId} scheduler finished : removed from schedule (result Canceled, state 0x6)");
        orchestrator.ObserveExternalTransfers([Game()]);

        Assert.DoesNotContain(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{QueuedAppId}");
        Assert.Contains(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{AppId}");
        var facts = Assert.IsType<SteamManifestFacts>(SteamTransferScan.Read(_root, QueuedAppId).Facts);
        Assert.Equal(SteamStateFlags.UpdateRequired | SteamStateFlags.FullyInstalled, facts.StateFlags);
        Assert.True(SteamStateFlags.HasPendingTargetBuild(facts.BuildId, facts.TargetBuildId));
    }

    [Fact]
    public async Task AStagingFollowThatEndsInDiskExhaustionRemovesTheRowAndSaysWhy()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var failed = new TaskCompletionSource<InstallProgress>(TaskCreationOptions.RunContinuationsAsynchronously);
        var failures = 0;
        var orchestrator = NewOrchestrator([], runSteamFollow: (game, progress, token) =>
            SteamAdapter.FollowAsync(game, progress, token, _root));
        orchestrator.ProgressChanged += progress =>
        {
            if (progress.Phase != InstallPhase.Failed) return;
            Interlocked.Increment(ref failures);
            failed.TrySetResult(progress);
        };

        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Equal("installing", Assert.Single(orchestrator.DownloadsSnapshot().Lines).State);

        WriteManifest(AppId, File.ReadAllText(Fixture("appmanifest_3768760.stopped.acf")));
        AppendLog("AppID 3768760 update canceled : Disk space");

        var failure = await failed.Task.WaitAsync(TimeSpan.FromSeconds(15), ct);
        await Task.Delay(1500, ct);

        Assert.Equal($"steam:{AppId}", failure.GameId);
        Assert.Contains("Not enough disk space", failure.Status);
        Assert.Equal(1, Volatile.Read(ref failures));
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);
        Assert.False(SteamAdapter.ObserveTransfer(_root, AppId).IsListed);

        WriteManifest(AppId, File.ReadAllText(Fixture("appmanifest_3768760.downloading.acf")));
        AppendLog("[2026-12-10 13:05:00] AppID 3768760 App update changed : Running Update,Downloading,");
        orchestrator.ObserveExternalTransfers([Game()]);

        var retried = Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        Assert.Equal($"steam:{AppId}", retried.GameId);
        Assert.Equal("downloading", retried.State);
        Assert.Equal(332_970_592L, retried.BytesDownloaded);

        WriteManifest(AppId, File.ReadAllText(Fixture("appmanifest_3768760.complete.acf")));
        AppendLog("[2026-12-10 13:06:00] AppID 3768760 App update changed : None");
    }

    [Fact]
    public async Task AStagingFollowCanceledBySteamLeavesNoRowAndNoFailureNotice()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var ended = new TaskCompletionSource<InstallProgress>(TaskCreationOptions.RunContinuationsAsynchronously);
        var failed = 0;
        var orchestrator = NewOrchestrator([], runSteamFollow: (game, progress, token) =>
            SteamAdapter.FollowAsync(game, progress, token, _root));
        orchestrator.ProgressChanged += progress =>
        {
            if (progress.Phase == InstallPhase.Failed) Interlocked.Increment(ref failed);
            if (!progress.IsActive) ended.TrySetResult(progress);
        };

        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Equal("installing", Assert.Single(orchestrator.DownloadsSnapshot().Lines).State);

        WriteManifest(AppId, File.ReadAllText(Fixture("appmanifest_3768760.canceled.acf")));
        AppendLog("AppID 3768760 update canceled : Priority (Suspended)");

        var end = await ended.Task.WaitAsync(TimeSpan.FromSeconds(15), ct);

        Assert.NotEqual(InstallPhase.Failed, end.Phase);
        Assert.Equal(0, Volatile.Read(ref failed));
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);
        Assert.False(SteamAdapter.ObserveTransfer(_root, AppId).IsListed);
    }

    [Fact]
    public void AQueuedSteamUpdateStaysQueuedWhileTheManifestStillQueuesIt()
    {
        UseManifest("appmanifest_3768760.acf");
        WriteManifest(QueuedAppId, File.ReadAllText(Fixture("appmanifest_2073850.acf")));
        var orchestrator = NewOrchestrator([]);

        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Equal("queued", Assert.Single(orchestrator.DownloadsSnapshot().Lines,
            line => line.GameId == $"steam:{QueuedAppId}").State);

        var filler = string.Concat(Enumerable.Repeat(
            "[2026-12-10 13:00:30] Increasing target number of download connections to 10 (rate was 443.364, now 1268.048)\n",
            2000));
        File.WriteAllText(Path.Combine(_root, "logs", "content_log.txt"),
            filler + "[2026-12-10 13:01:00] AppID 3768760 App update changed : Running Update,Staging,\n");
        orchestrator.ObserveExternalTransfers([Game()]);

        Assert.Equal("queued", Assert.Single(orchestrator.DownloadsSnapshot().Lines,
            line => line.GameId == $"steam:{QueuedAppId}").State);
        Assert.Contains(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{AppId}");

        WriteManifest(QueuedAppId, File.ReadAllText(Fixture("appmanifest_2073850.available.acf")));
        AppendLog("[2026-12-10 13:02:00] AppID 2073850 state changed : Update Required,Fully Installed,");
        orchestrator.ObserveExternalTransfers([Game()]);

        Assert.DoesNotContain(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{QueuedAppId}");
        Assert.Contains(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{AppId}");
    }

    [Fact]
    public async Task AByteOnlySteamChangeIsDeliveredWhileAnExoJobRuns()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var adapter = new FixtureEpicAdapter();
        var hold = new TaskCompletionSource<SteamFollowResult>(TaskCreationOptions.RunContinuationsAsynchronously);
        var orchestrator = NewOrchestrator([], adapters: [adapter],
            runSteamFollow: (_, _, _) => hold.Task);
        var epic = new GameEntry
        {
            Id = "epic:007-on-epic",
            Title = "007 on Epic",
            Store = StoreKind.Epic,
            Owned = true,
            CanInstall = true,
            LaunchTarget = "007-on-epic",
        };

        var job = orchestrator.InstallAsync(epic, outer: ct);
        await adapter.Started.Task.WaitAsync(TimeSpan.FromSeconds(15), ct);
        orchestrator.ObserveExternalTransfers([epic]);
        var epicProgress = orchestrator.CurrentProgress;

        var delivered = 0;
        orchestrator.DownloadQueueChanged += () => Interlocked.Increment(ref delivered);
        SetStaged(30_000_000_000);
        orchestrator.ObserveExternalTransfers([epic]);

        Assert.True(Volatile.Read(ref delivered) > 0,
            "a Steam row whose bytes moved must reach an open Downloads drawer");
        var steam = Assert.Single(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{AppId}");
        Assert.Equal(30_000_000_000L, steam.BytesDownloaded);
        Assert.Equal("installing", steam.State);
        Assert.Equal(57_645_409_520L, steam.BytesToDownload);
        Assert.Equal(epicProgress.GameId, orchestrator.CurrentProgress.GameId);
        Assert.Equal(epicProgress.Percent, orchestrator.CurrentProgress.Percent);
        var epicLine = Assert.Single(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == "epic:007-on-epic");
        Assert.Equal("running", epicLine.State);
        var stagedSnapshot = orchestrator.DownloadsSnapshot();
        AssertGolden("downloads-list-exo-job-staged.json",
            WebHostBridge.DownloadsReply(stagedSnapshot.Lines, stagedSnapshot.Held, stagedSnapshot.PausedByPlayer,
                new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
                {
                    ["steam:3768760"] = "007 First Light",
                    ["epic:007-on-epic"] = "007 on Epic",
                }, autoUpdateGames: true, _ => true));

        hold.SetResult(new SteamFollowResult(SteamFollowOutcome.Idle));
        orchestrator.Cancel();
        await job.WaitAsync(TimeSpan.FromSeconds(15), ct);
    }

    [Fact]
    public async Task AFollowKeepsGoingThroughATruncatedManifestAndDeliversItsRestoredCounters()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var seen = new Collected();
        var follow = SteamAdapter.FollowAsync(Game(), seen, ct, _root);

        File.WriteAllText(ManifestPath(), "");
        await Task.Delay(1200, ct);
        File.WriteAllText(ManifestPath(), "\"AppState\"\n{\n\t\"appid\"");
        await Task.Delay(1200, ct);
        Assert.False(follow.IsCompleted, "a truncated or empty manifest is no information, not the end of the transfer");

        WriteManifest(AppId, File.ReadAllText(Fixture("appmanifest_3768760.acf")));
        SetStaged(20_000_000_000);
        await Task.Delay(1600, ct);
        Assert.False(follow.IsCompleted);
        Assert.False(seen.SawPhase(InstallPhase.Idle), "the gap never read as the end of the transfer");
        Assert.False(seen.SawPhase(InstallPhase.Failed), "the gap never read as a failure");
        Assert.Equal(20_000_000_000L, seen.Last.BytesDownloaded);

        WriteManifest(AppId, File.ReadAllText(Fixture("appmanifest_3768760.complete.acf")));
        var result = await follow.WaitAsync(TimeSpan.FromSeconds(15), ct);
        Assert.Equal(SteamFollowOutcome.Completed, result.Outcome);
    }

    [Fact]
    public async Task ALockOnTheFirstFollowReadIsNoInformationRatherThanTheEnd()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var seen = new Collected();
        Task<SteamFollowResult> follow;
        using (new FileStream(ManifestPath(), FileMode.Open, FileAccess.Write, FileShare.None))
        {
            follow = SteamAdapter.FollowAsync(Game(), seen, ct, _root);
            await Task.Delay(2500, ct);
            Assert.False(follow.IsCompleted, "the first read's lock is no information either");
        }

        await Task.Delay(1600, ct);
        Assert.False(follow.IsCompleted);
        Assert.True(seen.SawPhase(InstallPhase.Installing), "the transfer is still listed once the lock is gone");
        Assert.False(seen.SawPhase(InstallPhase.Idle), "the first lock never read as the end of the transfer");
        Assert.False(seen.SawPhase(InstallPhase.Failed), "the first lock never read as a failure");
        Assert.Equal(10_682_210_004L, seen.Last.BytesDownloaded);

        WriteManifest(AppId, File.ReadAllText(Fixture("appmanifest_3768760.complete.acf")));
        var result = await follow.WaitAsync(TimeSpan.FromSeconds(15), ct);
        Assert.Equal(SteamFollowOutcome.Completed, result.Outcome);
    }

    [Fact]
    public async Task AFollowThatCannotReadTheManifestForTenSecondsLosesTrack()
    {
        var ct = TestContext.Current.CancellationToken;
        UseManifest("appmanifest_3768760.acf");
        var follow = SteamAdapter.FollowAsync(Game(), new Collected(), ct, _root);
        File.WriteAllText(ManifestPath(), "");

        var result = await follow.WaitAsync(TimeSpan.FromSeconds(30), ct);

        Assert.Equal(SteamFollowOutcome.Failed, result.Outcome);
        Assert.Equal(SteamAdapter.LostTrackMessage, result.Message);
    }

    [Fact]
    public void ATruncatedManifestIsNoObservationForTheScanAndTheFollower()
    {
        UseManifest("appmanifest_3768760.acf");
        File.WriteAllText(ManifestPath(), "\"AppState\"\n{\n\t\"appid\"");

        var read = SteamTransferScan.Read(_root, AppId);
        Assert.True(read.Unreadable);
        Assert.Null(read.Facts);

        var candidate = Assert.Single(SteamAdapter.ScanTransfers(_root).Candidates);
        Assert.True(candidate.Unreadable);
        Assert.False(SteamAdapter.ObserveTransfer(_root, AppId).IsListed);
    }

    [Fact]
    public void AManifestWithNoValidTimeIsNeverOlderThanALogEvent()
    {
        var log = new SteamTransferLog(SteamLogPhase.Staging, false, DateTimeOffset.UtcNow.AddMinutes(5));
        var facts = new SteamManifestFacts(AppId, "007 First Light", 6, 8_418_686_032, 8_418_686_032,
            10_682_210_004, 57_645_409_520, "26430236", "27254960", 12);

        Assert.False(SteamAdapter.Classify(facts, log).IsListed,
            "a log line cannot be newer than a manifest time that does not exist");
        Assert.True(SteamAdapter.Classify(facts with { WrittenAt = DateTimeOffset.UtcNow.AddMinutes(-5) }, log).IsListed);
    }

    [Fact]
    public void AManifestStampBefore2000IsNoObservation()
    {
        UseManifest("appmanifest_3768760.acf");
        File.SetLastWriteTimeUtc(ManifestPath(), new DateTime(1999, 12, 31, 23, 59, 59, DateTimeKind.Utc));

        Assert.True(SteamTransferScan.Read(_root, AppId).Unreadable);
        Assert.True(Assert.Single(SteamAdapter.ScanTransfers(_root).Candidates).Unreadable);
        Assert.False(SteamAdapter.ObserveTransfer(_root, AppId).IsListed);
    }

    [Fact]
    public void AReplacedManifestFileCannotMakeAnOlderLogLookNewer()
    {
        UseManifest("appmanifest_3768760.stopped.acf", log: "content_log.stopped.txt");
        var readStamp = DateTimeOffset.UtcNow.AddMinutes(-10);
        File.SetLastWriteTimeUtc(ManifestPath(), readStamp.UtcDateTime);
        WriteLog($"[{Stamp(DateTime.Now.AddMinutes(-15))}] AppID {AppId} App update changed : Running Update,Staging,");
        var replacement = File.ReadAllText(ManifestPath());
        void ReplaceOnFirstRead()
        {
            var reads = 0;
            SteamManifestFile.AfterTextRead = path =>
            {
                if (Interlocked.Exchange(ref reads, 1) == 1) return;
                File.Move(path, path + ".replaced", overwrite: true);
                File.WriteAllText(path, replacement);
                File.SetLastWriteTimeUtc(path, DateTimeOffset.UtcNow.AddMinutes(-20).UtcDateTime);
            };
        }
        try
        {
            ReplaceOnFirstRead();
            var scan = SteamAdapter.ScanTransfers(_root);
            Assert.True(scan.Complete);
            Assert.All(scan.Candidates, candidate => Assert.False(candidate.Reading.IsListed));

            File.SetLastWriteTimeUtc(ManifestPath(), readStamp.UtcDateTime);
            ReplaceOnFirstRead();
            Assert.False(SteamAdapter.ObserveTransfer(_root, AppId).IsListed);

            SteamManifestFile.AfterTextRead = null;
            File.SetLastWriteTimeUtc(ManifestPath(), readStamp.UtcDateTime);
            WriteLog($"[{Stamp(DateTime.Now.AddMinutes(-5))}] AppID {AppId} App update changed : Running Update,Staging,");
            Assert.True(SteamAdapter.ObserveTransfer(_root, AppId).IsListed);
            Assert.Contains(SteamAdapter.ScanTransfers(_root).Candidates, candidate => candidate.Reading.IsListed);
        }
        finally
        {
            SteamManifestFile.AfterTextRead = null;
        }
    }

    [Fact]
    public void AFailedLibraryReadKeepsEveryRowUntilTheLibraryCanBeRead()
    {
        UseManifest("appmanifest_3768760.acf");
        var secondary = Path.Combine(_root, "second-library");
        var secondaryApps = Path.Combine(secondary, "steamapps");
        Directory.CreateDirectory(secondaryApps);
        File.WriteAllText(Path.Combine(secondaryApps, $"appmanifest_{QueuedAppId}.acf"),
            File.ReadAllText(Fixture("appmanifest_2073850.acf")));
        var vdf = Path.Combine(_root, "steamapps", "libraryfolders.vdf");
        File.WriteAllText(vdf,
            "\"libraryfolders\"\n{\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"" +
            secondary.Replace("\\", "\\\\") + "\"\n\t}\n}\n");
        var orchestrator = NewOrchestrator([]);
        orchestrator.ObserveExternalTransfers([Game()]);

        var before = orchestrator.DownloadsSnapshot().Lines;
        Assert.Equal(2, before.Count);
        Assert.Contains(before, line => line.GameId == $"steam:{QueuedAppId}");

        for (var i = 0; i < 4; i++)
        {
            using (new FileStream(vdf, FileMode.Open, FileAccess.Read, FileShare.None))
                orchestrator.ObserveExternalTransfers([Game()]);
            Assert.Equal(before, orchestrator.DownloadsSnapshot().Lines);
        }

        var hidden = Path.Combine(secondary, "steamapps-hidden");
        Directory.Move(secondaryApps, hidden);
        try
        {
            for (var i = 0; i < 4; i++)
            {
                orchestrator.ObserveExternalTransfers([Game()]);
                var kept = Assert.Single(orchestrator.DownloadsSnapshot().Lines,
                    line => line.GameId == $"steam:{QueuedAppId}");
                Assert.Equal(before.Single(line => line.GameId == $"steam:{QueuedAppId}"), kept);
            }
        }
        finally
        {
            Directory.Move(hidden, secondaryApps);
        }

        var vdfText = File.ReadAllText(vdf);
        DeletionGate.DeleteFile(vdf);
        for (var i = 0; i < 4; i++)
        {
            orchestrator.ObserveExternalTransfers([Game()]);
            var kept = Assert.Single(orchestrator.DownloadsSnapshot().Lines,
                line => line.GameId == $"steam:{QueuedAppId}");
            Assert.Equal(before.Single(line => line.GameId == $"steam:{QueuedAppId}"), kept);
        }
        Assert.Equal(SteamManifestReadState.Readable, SteamTransferScan.Read(_root, QueuedAppId).State);
        File.WriteAllText(vdf, vdfText);

        DeletionGate.DeleteFile(Path.Combine(secondaryApps, $"appmanifest_{QueuedAppId}.acf"));
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Contains(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{QueuedAppId}");
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Contains(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{QueuedAppId}");
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.DoesNotContain(orchestrator.DownloadsSnapshot().Lines, line => line.GameId == $"steam:{QueuedAppId}");
    }

    [Fact]
    public void ANewerPlainRunningEventRevivesAStoppedTransferAndAnOlderOneNeverDoes()
    {
        UseManifest("appmanifest_3768760.stopped.acf", log: "content_log.stopped.txt");
        var orchestrator = NewOrchestrator([]);
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);

        AppendLog($"[{Stamp(DateTime.Now.AddDays(-1))}] AppID {AppId} App update changed : Running Update,");
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);

        File.SetLastWriteTimeUtc(ManifestPath(), DateTime.UtcNow.AddDays(-2));
        var stoppingAt = Stamp(DateTime.Now.AddMinutes(-3));
        AppendLog($"[{stoppingAt}] AppID {AppId} update canceled : Priority (Suspended)");
        AppendLog($"[{stoppingAt}] AppID {AppId} App update changed : Running Update,Reconfiguring,Stopping,");
        AppendLog($"[{stoppingAt}] AppID {AppId} App update changed : Running Update,Stopping,");
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);

        AppendLog($"[{stoppingAt}] AppID {AppId} App update changed : None");
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);

        AppendLog($"[{stoppingAt}] AppID {AppId} App update changed : Running Update,Committing,");
        orchestrator.ObserveExternalTransfers([Game()]);
        Assert.Empty(orchestrator.DownloadsSnapshot().Lines);

        AppendLog($"[{Stamp(DateTime.Now.AddMinutes(-1))}] AppID {AppId} App update changed : Running Update,");
        orchestrator.ObserveExternalTransfers([Game()]);

        var retried = Assert.Single(orchestrator.DownloadsSnapshot().Lines);
        Assert.Equal($"steam:{AppId}", retried.GameId);
        Assert.Equal("installing", retried.State);
        Assert.Equal(10_682_210_004L, retried.BytesDownloaded);
        Assert.Equal(57_645_409_520L, retried.BytesToDownload);
        var facts = Assert.IsType<SteamManifestFacts>(SteamTransferScan.Read(_root, AppId).Facts);
        Assert.Equal(12, facts.UpdateResult);
        Assert.Equal(10_682_210_004L, facts.BytesStaged);
    }

    private void WriteLog(string text)
    {
        Directory.CreateDirectory(Path.Combine(_root, "logs"));
        File.WriteAllText(Path.Combine(_root, "logs", "content_log.txt"), text + Environment.NewLine);
    }

    private const string QueuedAppId = "2073850";

    private sealed class FixtureEpicAdapter : IStoreAdapter
    {
        internal readonly TaskCompletionSource Started = new(TaskCreationOptions.RunContinuationsAsynchronously);

        public StoreKind Store => StoreKind.Epic;
        public string Id => "epic";
        public string DisplayName => "Epic";
        public bool IsAgentPresent() => true;
        public Task<AuthResult> AuthenticateAsync(CancellationToken ct = default) => Task.FromResult(new AuthResult());
        public Task<IReadOnlyList<GameEntry>> GetLibraryAsync(CancellationToken ct = default) =>
            Task.FromResult<IReadOnlyList<GameEntry>>([]);

        public async Task<InstallResult> InstallAsync(GameEntry game, string? installPath,
            IProgress<InstallProgress>? progress, CancellationToken ct = default)
        {
            progress?.Report(new InstallProgress
            {
                GameId = game.Id, Phase = InstallPhase.Downloading, Percent = 42,
                BytesDownloaded = 420_000_000, BytesToDownload = 1_000_000_000,
                Status = "Downloading…", CanCancel = true,
            });
            Started.TrySetResult();
            try { await Task.Delay(Timeout.Infinite, ct).ConfigureAwait(false); }
            catch (OperationCanceledException) { }
            return new InstallResult { Ok = false, Message = "Canceled." };
        }

        public Task<InstallResult> UpdateAsync(GameEntry game, IProgress<InstallProgress>? progress, CancellationToken ct = default) =>
            Task.FromResult(new InstallResult { Ok = false, Message = "No update." });

        public Task<LaunchResult> LaunchAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) =>
            Task.FromResult(new LaunchResult { Ok = false, Message = "Not launched." });

        public Task<InstallResult> UninstallAsync(GameEntry game, CancellationToken ct = default) =>
            Task.FromResult(new InstallResult { Ok = true });

        public InstallProgress GetDownloadProgress(string gameId) => new();

        public Task CleanupAfterExitAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) =>
            Task.CompletedTask;
    }

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_root, recursive: true); } catch { }
    }
}
