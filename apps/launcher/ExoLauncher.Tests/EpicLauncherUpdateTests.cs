using ExoLauncher.Adapters;

namespace ExoLauncher.Tests;

/// <summary>Updating a game Epic's new launcher installed: what its install log says, and the link that asks it to update.</summary>
public sealed class EpicLauncherUpdateTests
{
    // Rocket League as the launcher left it: Exo's Legendary had patched the files, but the launcher's newest line
    // still carried the update it started (pendingVersion), so Exo showed Update forever.
    [Fact]
    public void AnUpdateTheLauncherStartedIsPendingUntilItsLineSaysItLanded()
    {
        var dir = Path.Combine(Path.GetTempPath(), "exo-eglv2-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            File.WriteAllLines(Path.Combine(dir, "installations.jsonl"), [
                """{"version":1}""",
                """{"installationId":"5E5A","complete":true,"dir":"C:\\Games\\rocketleague","namespace":"9773","itemId":"530d","artifactId":"Sugar","version":"++Prime+Update60-CL-529371"}""",
                """{"installationId":"5E5A","complete":false,"dir":"C:\\Games\\rocketleague","namespace":"9773","itemId":"530d","artifactId":"Sugar","version":"++Prime+Update60-CL-529371","pendingVersion":"++Prime+Update60.1-CL-530866"}""",
            ]);
            var pending = Assert.Single(EpicLauncherV2.ReadInstallations(dir));
            Assert.Equal(("5E5A", "++Prime+Update60.1-CL-530866", false), (pending.Id, pending.PendingVersion, pending.UpToDate));

            File.AppendAllLines(Path.Combine(dir, "installations.jsonl"), [
                """{"installationId":"5E5A","complete":true,"dir":"C:\\Games\\rocketleague","namespace":"9773","itemId":"530d","artifactId":"Sugar","version":"++Prime+Update60.1-CL-530866"}""",
            ]);
            var landed = Assert.Single(EpicLauncherV2.ReadInstallations(dir));
            Assert.True(landed.UpToDate);
            Assert.Equal("++Prime+Update60.1-CL-530866", landed.Version);
        }
        finally { DeletionGate.DeleteDirectory(dir, recursive: true); }
    }

    [Fact]
    public void TheLauncherIsAskedForItsOwnUpdateCheckWithoutRaisingItsWindow()
    {
        var silent = EpicAdapter.BuildEpicActionUris("Sugar", "9773", "530d", "updatecheck", silent: true).ToArray();
        Assert.Equal("com.epicgames.launcher://apps/9773%3A530d%3ASugar?action=updatecheck&silent=true", silent[0]);
        Assert.All(silent, link => Assert.EndsWith("&silent=true", link));
        Assert.Equal(["com.epicgames.launcher://apps/Sugar?action=updatecheck&silent=true"],
            EpicAdapter.BuildEpicActionUris("Sugar", null, null, "updatecheck", silent: true));

        Assert.Empty(EpicAdapter.BuildEpicActionUris("Sugar", "9773", "530d", "update"));
        Assert.Empty(EpicAdapter.BuildEpicActionUris("Sugar", "9773", "530d", "update", silent: true));
        Assert.All(EpicAdapter.BuildEpicActionUris("Sugar", "9773", "530d", "updatecheck"), link => Assert.DoesNotContain("silent", link));
        Assert.All(EpicAdapter.BuildEpicActionUris("Sugar", "9773", "530d", "uninstall"), link => Assert.DoesNotContain("silent", link));
    }

    private static EpicLauncherV2.Installation Record(string version, string? pending = null) =>
        new("Sugar", "9773", "530d", @"C:\Games\rocketleague", null, pending is null, version, pending, "5E5A");

    private static EpicLauncherV2.Installation Partial(string version, string? pending = null) =>
        new("Sugar", "9773", "530d", @"C:\Games\rocketleague", null, false, version, pending, "5E5A");

    private static EpicAdapter.EglPoll Poll(bool worked = false, string? pendingSeen = null,
        EpicLauncherV2.DownloadQueue queue = EpicLauncherV2.DownloadQueue.Idle, bool twoIdle = false,
        EpicAdapter.LatestBuilds.BuildAnswer builds = EpicAdapter.LatestBuilds.BuildAnswer.Unknown,
        int seconds = 0, double unknownSeconds = 0) =>
        new(worked, pendingSeen, queue, twoIdle, TimeSpan.FromSeconds(unknownSeconds), () => builds, TimeSpan.FromSeconds(seconds));

    private static EpicAdapter.EglUpdate Step(EpicLauncherV2.Installation start, EpicLauncherV2.Installation now,
        EpicAdapter.EglPoll poll) => EpicAdapter.EglUpdateStep(start, now, poll);

    [Fact]
    public void AnUpdateWaitingBehindTheLaunchersOtherDownloadsIsNotCalledDone()
    {
        var start = Record("60.1");
        Assert.Equal(EpicAdapter.EglUpdate.Waiting, Step(start, Record("60.1"), Poll(builds: EpicAdapter.LatestBuilds.BuildAnswer.Newer, seconds: 3)));
        Assert.Equal(EpicAdapter.EglUpdate.Queued, Step(start, Record("60.1"), Poll(queue: EpicLauncherV2.DownloadQueue.Busy, seconds: 3)));
        Assert.Equal(EpicAdapter.EglUpdate.Queued, Step(start, Record("60.1"), Poll(queue: EpicLauncherV2.DownloadQueue.Busy, seconds: 300)));
        Assert.Equal(EpicAdapter.EglUpdate.Working,
            Step(start, Record("60.1", "61"), Poll(worked: true, pendingSeen: "61", queue: EpicLauncherV2.DownloadQueue.Busy, seconds: 310)));
        Assert.Equal(EpicAdapter.EglUpdate.Working, Step(start, Record("60.1", "61"), Poll(worked: true, pendingSeen: "61", seconds: 320)));
        Assert.Equal(EpicAdapter.EglUpdate.Landed, Step(start, Record("61"), Poll(worked: true, pendingSeen: "61", seconds: 350)));
        Assert.Equal(EpicAdapter.EglUpdate.Landed, Step(start, Record("61"), Poll(seconds: 6)));
    }

    [Fact]
    public void AnUpdateTheLauncherNeverBeginsIsReportedAsNotStarted()
    {
        var start = Record("60.1");
        var wait = (int)EpicAdapter.EglStartWait.TotalSeconds;
        var newer = EpicAdapter.LatestBuilds.BuildAnswer.Newer;
        Assert.Equal(EpicAdapter.EglUpdate.Waiting, Step(start, Record("60.1"), Poll(twoIdle: true, builds: newer, seconds: wait)));
        Assert.Equal(EpicAdapter.EglUpdate.NotStarted, Step(start, Record("60.1"), Poll(twoIdle: true, builds: newer, seconds: wait + 1)));
        Assert.Equal(EpicAdapter.EglUpdate.Waiting, Step(start, Record("60.1"), Poll(twoIdle: false, builds: newer, seconds: wait + 1)));
        Assert.Equal(EpicAdapter.EglUpdate.Unconfirmed, Step(start, Record("60.1"), Poll(twoIdle: true, seconds: wait + 1)));
        Assert.Equal(EpicAdapter.EglUpdate.Landed,
            Step(start, Record("60.1"), Poll(twoIdle: true, builds: EpicAdapter.LatestBuilds.BuildAnswer.Current, seconds: wait + 1)));
        Assert.Equal(EpicAdapter.EglUpdate.Queued,
            Step(start, Record("60.1"), Poll(queue: EpicLauncherV2.DownloadQueue.Busy, builds: newer, seconds: wait + 1)));
        Assert.Equal(EpicAdapter.EglUpdate.Waiting,
            Step(start, Record("60.1"), Poll(queue: EpicLauncherV2.DownloadQueue.Unknown, unknownSeconds: 299, seconds: wait + 1)));
        Assert.Equal(EpicAdapter.EglUpdate.Unconfirmed,
            Step(start, Record("60.1"), Poll(queue: EpicLauncherV2.DownloadQueue.Unknown, unknownSeconds: 301, seconds: wait + 1)));
    }

    [Fact]
    public void AnUpdateAlreadyUnderWayIsFollowedUntilItsVersionLands()
    {
        var start = Record("60", "60.1");
        Assert.Equal(EpicAdapter.EglUpdate.Working,
            Step(start, Record("60", "60.1"), Poll(worked: true, pendingSeen: "60.1", queue: EpicLauncherV2.DownloadQueue.Busy, seconds: 3)));
        Assert.Equal(EpicAdapter.EglUpdate.Landed, Step(start, Record("60.1"), Poll(worked: true, pendingSeen: "60.1", seconds: 6)));
    }

    [Fact]
    public void AnUpdateThatStoppedIsNotCalledDoneAndAQueueThatIsBusyMayStillRunIt()
    {
        var start = Record("60", "60.1");
        Assert.Equal(EpicAdapter.EglUpdate.Stopped, Step(start, Record("60"), Poll(worked: true, pendingSeen: "60.1", seconds: 30)));
        Assert.Equal(EpicAdapter.EglUpdate.Queued,
            Step(start, Record("60"), Poll(worked: true, pendingSeen: "60.1", queue: EpicLauncherV2.DownloadQueue.Busy, seconds: 30)));
    }

    [Fact]
    public void ARepairOfTheSameVersionStillLands()
    {
        var start = Record("60.1");
        Assert.Equal(EpicAdapter.EglUpdate.Working, Step(start, Partial("60.1"), Poll(seconds: 3)));
        Assert.Equal(EpicAdapter.EglUpdate.Waiting, Step(start, Record("60.1"), Poll(worked: true, seconds: 6)));
        Assert.Equal(EpicAdapter.EglUpdate.Landed, Step(start, Record("60.1"), Poll(worked: true, seconds: 21)));
    }

    [Fact]
    public void TheLaunchersQueueIsBusyIdleOrUnknown()
    {
        var dir = Path.Combine(Path.GetTempPath(), "exo-eglv2-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(Path.Combine(dir, "download"));
        try
        {
            var queue = Path.Combine(dir, "download", "queue.json");
            Assert.Equal(EpicLauncherV2.DownloadQueue.Idle, EpicLauncherV2.ReadDownloadQueue(dir));
            File.WriteAllText(queue, """{"version":1,"operations":[]}""");
            Assert.Equal(EpicLauncherV2.DownloadQueue.Idle, EpicLauncherV2.ReadDownloadQueue(dir));
            File.WriteAllText(queue, """{"version":1,"operations":[{"kind":"install"},{"kind":"update"}]}""");
            Assert.Equal(EpicLauncherV2.DownloadQueue.Busy, EpicLauncherV2.ReadDownloadQueue(dir));
            File.WriteAllText(queue, """{"version":1,"operations":[{"kind":"upd""");
            Assert.Equal(EpicLauncherV2.DownloadQueue.Unknown, EpicLauncherV2.ReadDownloadQueue(dir));
            File.WriteAllText(queue, """{"version":1,"operations":7}""");
            Assert.Equal(EpicLauncherV2.DownloadQueue.Unknown, EpicLauncherV2.ReadDownloadQueue(dir));
            File.WriteAllText(queue, """{"version":1}""");
            Assert.Equal(EpicLauncherV2.DownloadQueue.Unknown, EpicLauncherV2.ReadDownloadQueue(dir));
        }
        finally { DeletionGate.DeleteDirectory(dir, recursive: true); }
    }
}
