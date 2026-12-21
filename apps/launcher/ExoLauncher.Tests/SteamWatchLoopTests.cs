using ExoLauncher.Adapters;

namespace ExoLauncher.Tests;

[Collection(SteamTransferCollection.Name)]
public sealed class SteamWatchLoopTests
{
    private static string Fixture(string name) => Repo.PathOf("ExoLauncher.Tests", "Fixtures", "SteamStaging", name);

    [Theory]
    [InlineData(SteamStateFlags.Validating, "verifying")]
    [InlineData(SteamStateFlags.Preallocating, "allocating")]
    public void SteamPreparationDoesNotReuseDownloadedBytes(int stage, string phase)
    {
        var sample = SteamWatchSnapshot.Missing with
        {
            ManifestExists = true, StateFlags = SteamStateFlags.FullyInstalled | stage,
            BytesDownloaded = 1000, BytesToDownload = 1000,
        };
        var tick = new SteamWatchLoop(install: false).Next(sample, liveFolder: false);
        Assert.Equal(phase, tick.Phase);
        Assert.True(tick.HasTelemetry);
        Assert.Null(tick.Percent);
        Assert.Null(tick.BytesToDownload);
        var fallback = SteamTransferProgress.Resolve(1000, 1000, busy: true, stateFlags: sample.StateFlags);
        Assert.Equal(phase, fallback.Phase);
        Assert.Null(fallback.Percent);
    }

    [Fact]
    public void TheWatcherKeepsTheClientsProgressWhileTheManifestStillDescribesTheReadyBuild()
    {
        var ready = File.ReadAllText(Fixture("appmanifest_3768760.ready.acf"));
        var watch = new SteamWatchLoop(install: false);

        var first = watch.Next(SteamWatchReader.Read(ready, manifestExists: true,
            ipcDownloaded: 400_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);
        Assert.Equal("downloading", first.Phase);
        Assert.Equal(40, first.Percent!.Value, 3);
        Assert.Equal(400_000_000L, first.BytesDownloaded);
        Assert.Equal(1_000_000_000L, first.BytesToDownload);
        Assert.True(first.HasTelemetry);
        Assert.Contains("381.5 MB / 953.7 MB", first.Status);

        var second = watch.Next(SteamWatchReader.Read(ready, manifestExists: true,
            ipcDownloaded: 600_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);
        Assert.Equal("downloading", second.Phase);
        Assert.Equal(60, second.Percent!.Value, 3);
        Assert.Equal(600_000_000L, second.BytesDownloaded);
        Assert.Contains("572.2 MB / 953.7 MB", second.Status);

        var complete = File.ReadAllText(Fixture("appmanifest_3768760.complete.acf"));
        var tick = default(SteamWatchTick);
        for (var i = 0; i < 20; i++)
            tick = watch.Next(SteamWatchReader.Read(complete, manifestExists: true,
                ipcDownloaded: 600_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);

        Assert.True(tick.Completed);
        Assert.Equal("completed", tick.Phase);
    }

    [Fact]
    public void TwentyDarkTicksCannotCompleteABuildSteamNeverConfirmed()
    {
        var settled = File.ReadAllText(Fixture("appmanifest_3768760.settled.acf"));
        var complete = File.ReadAllText(Fixture("appmanifest_3768760.complete.acf"));
        var watch = new SteamWatchLoop(install: false);

        var first = watch.Next(SteamWatchReader.Read(settled, manifestExists: true,
            ipcDownloaded: 400_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);
        Assert.Equal("downloading", first.Phase);

        for (var i = 0; i < 20; i++)
        {
            var dark = watch.Next(SteamWatchReader.Read(null, manifestExists: false), liveFolder: false);
            Assert.False(dark.Completed, $"completed at dark tick {i} with no manifest and no client");
            Assert.NotEqual("finalizing", dark.Phase);
        }

        var back = watch.Next(SteamWatchReader.Read(settled, manifestExists: true,
            ipcDownloaded: 600_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);
        Assert.False(back.Completed);
        Assert.Equal("downloading", back.Phase);
        Assert.Equal(600_000_000L, back.BytesDownloaded);
        Assert.Equal(1_000_000_000L, back.BytesToDownload);

        var tick = default(SteamWatchTick);
        for (var i = 0; i < 20; i++)
            tick = watch.Next(SteamWatchReader.Read(complete, manifestExists: true,
                ipcDownloaded: 600_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);

        Assert.True(tick.Completed);
        Assert.Equal("completed", tick.Phase);
    }

    [Fact]
    public void AReadGapNeverTurnsAStillDownloadingUpdateIntoAFinishedOne()
    {
        var settled = File.ReadAllText(Fixture("appmanifest_3768760.settled.acf"));
        var complete = File.ReadAllText(Fixture("appmanifest_3768760.complete.acf"));
        var watch = new SteamWatchLoop(install: false);

        var first = watch.Next(SteamWatchReader.Read(settled, manifestExists: true,
            ipcDownloaded: 400_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);
        Assert.Equal("downloading", first.Phase);
        Assert.Equal(400_000_000L, first.BytesDownloaded);

        var missing = watch.Next(SteamWatchReader.Read(null, manifestExists: false,
            ipcDownloaded: 500_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);
        Assert.False(missing.Completed);
        Assert.Equal("downloading", missing.Phase);
        Assert.Equal(500_000_000L, missing.BytesDownloaded);

        var garbled = watch.Next(SteamWatchReader.Read("<html>not a manifest</html>", manifestExists: true,
            ipcDownloaded: 550_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);
        Assert.False(garbled.Completed);
        Assert.Equal("downloading", garbled.Phase);
        Assert.Equal(550_000_000L, garbled.BytesDownloaded);

        var tick = garbled;
        for (var i = 0; i < 21; i++)
        {
            tick = watch.Next(SteamWatchReader.Read(settled, manifestExists: true,
                ipcDownloaded: 600_000_000 + i * 1_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);
            Assert.False(tick.Completed, $"completed at tick {i} without a finished build");
            Assert.Equal("downloading", tick.Phase);
            Assert.Equal(600_000_000 + i * 1_000_000, tick.BytesDownloaded);
            Assert.Equal(1_000_000_000, tick.BytesToDownload);
        }

        for (var i = 0; i < 20; i++)
            tick = watch.Next(SteamWatchReader.Read(complete, manifestExists: true,
                ipcDownloaded: 621_000_000, ipcToDownload: 1_000_000_000), liveFolder: false);

        Assert.True(tick.Completed);
        Assert.Equal("completed", tick.Phase);
    }

    [Fact]
    public void AClientDownloadOutranksAStaleQueueBit()
    {
        const string queued = "\"AppState\"\n{\n\t\"appid\"\t\t\"3768760\"\n\t\"StateFlags\"\t\t\"1038\"\n}\n";
        var moving = new SteamWatchLoop(install: false).Next(
            SteamWatchReader.Read(queued, manifestExists: true, ipcDownloaded: 100, ipcToDownload: 1_000), liveFolder: false);
        Assert.Equal("downloading", moving.Phase);
        Assert.Equal(100L, moving.BytesDownloaded);
        Assert.Equal(1_000L, moving.BytesToDownload);
        Assert.False(moving.Completed);

        var starting = new SteamWatchLoop(install: false).Next(
            SteamWatchReader.Read(queued, manifestExists: true, ipcDownloaded: 0, ipcToDownload: 1_000), liveFolder: false);
        Assert.Equal("downloading", starting.Phase);
        Assert.Equal(0L, starting.BytesDownloaded);
        Assert.Equal(1_000L, starting.BytesToDownload);
    }

    [Fact]
    public void ACancelledUpdateThatRolledBackToTheOldBuildNeverCompletes()
    {
        var ready = File.ReadAllText(Fixture("appmanifest_3768760.ready.acf"));
        var working = File.ReadAllText(Fixture("appmanifest_3768760.acf"));
        var rollback = File.ReadAllText(Fixture("appmanifest_3768760.cancelled-rollback.acf"));
        var landed = File.ReadAllText(Fixture("appmanifest_3768760.complete.acf"));
        var watch = new SteamWatchLoop(install: false);

        var first = watch.Next(SteamWatchReader.Read(ready, manifestExists: true), liveFolder: false);
        Assert.False(first.Completed);

        var work = watch.Next(SteamWatchReader.Read(working, manifestExists: true), liveFolder: false);
        Assert.Equal("installing", work.Phase);
        Assert.Equal(10_682_210_004L, work.BytesDownloaded);

        for (var i = 0; i < 20; i++)
        {
            var tick = watch.Next(SteamWatchReader.Read(rollback, manifestExists: true), liveFolder: false);
            Assert.False(tick.Completed, $"completed on the cancelled build at tick {i}");
            Assert.NotEqual("finalizing", tick.Phase);
            Assert.Equal("cancelled", tick.Phase);
            Assert.True(tick.HasTelemetry);
            Assert.Null(tick.Percent);
            Assert.Contains("cancel", tick.Status, StringComparison.OrdinalIgnoreCase);
        }

        var tick2 = default(SteamWatchTick);
        for (var i = 0; i < 20; i++)
            tick2 = watch.Next(SteamWatchReader.Read(landed, manifestExists: true), liveFolder: false);

        Assert.True(tick2.Completed);
        Assert.Equal("completed", tick2.Phase);
    }
}
