using ExoLauncher.Adapters;
using ExoLauncher.Models;

namespace ExoLauncher.Tests;

public sealed class EpicQuietUpdateWatchTests
{
    private static readonly DateTime StartAt = new(2026, 12, 14, 12, 0, 0, DateTimeKind.Utc);

    private static EpicLauncherV2.Installation Record(string version, string? pending = null) =>
        new("Sugar", "9773", "530d", @"C:\Games\rocketleague", null, pending is null, version, pending, "5E5A");

    private static EpicLauncherV2.Installation Partial(string version, string? pending = null) =>
        new("Sugar", "9773", "530d", @"C:\Games\rocketleague", null, false, version, pending, "5E5A");

    private sealed class Watch
    {
        public readonly CancellationTokenSource Cts = new();
        public readonly List<string> Statuses = [];
        public DateTime Now = StartAt;
        public EpicLauncherV2.Installation Start = Record("60.1");
        public EpicLauncherV2.Installation? Current;
        public EpicLauncherV2.DownloadQueue Queue = EpicLauncherV2.DownloadQueue.Idle;
        public EpicAdapter.LatestBuilds.BuildAnswer Answer = EpicAdapter.LatestBuilds.BuildAnswer.Unknown;
        public bool Running = true;
        public bool Unshown;
        public int Sends;
        public int Claims;
        public int ClaimOnPoll;
        public Action<Watch>? Poll;

        public Watch() => Current = Start;

        public TimeSpan Elapsed => Now - StartAt;

        public Task<EpicAdapter.EglWatch> Run()
        {
            var seam = new EpicAdapter.EglUpdateSeam
            {
                Start = Start,
                LauncherWasUnshown = Unshown,
                ReadRecord = () => Current,
                ReadQueue = () => Queue,
                Builds = _ => Answer,
                LauncherRunning = () => Running,
                SendLink = () => Sends++,
                ClaimUnshown = () =>
                {
                    Claims++;
                    return ClaimOnPoll > 0 && Claims >= ClaimOnPoll ? 1 : 0;
                },
                Delay = (wait, _) =>
                {
                    Cts.Token.ThrowIfCancellationRequested();
                    Now += wait;
                    Poll?.Invoke(this);
                    return Task.CompletedTask;
                },
                UtcNow = () => Now,
                ShowStatus = status => Statuses.Add(status),
            };
            return EpicAdapter.RunEglUpdateAsync(seam, Cts.Token);
        }
    }

    [Fact]
    public async Task AnUpdateBehindTheLaunchersDownloadsWaitsThenLandsWithOneAsk()
    {
        var watch = new Watch();
        watch.Poll = world =>
        {
            if (world.Elapsed < TimeSpan.FromMinutes(5))
            {
                world.Queue = EpicLauncherV2.DownloadQueue.Busy;
                world.Current = world.Start;
            }
            else if (world.Elapsed < TimeSpan.FromMinutes(5) + TimeSpan.FromSeconds(6))
            {
                world.Queue = EpicLauncherV2.DownloadQueue.Busy;
                world.Current = Record("60.1", "61");
            }
            else
            {
                world.Queue = EpicLauncherV2.DownloadQueue.Idle;
                world.Current = Record("61");
            }
        };

        var result = await watch.Run();

        Assert.Equal(EpicAdapter.EglUpdateEnd.Landed, result.End);
        Assert.Equal("61", result.Last!.Version);
        Assert.Equal(1, watch.Sends);
        Assert.Contains(EpicAdapter.EglStatusQueued, watch.Statuses);
        Assert.True(watch.Elapsed > TimeSpan.FromMinutes(5));
        Assert.DoesNotContain("Up to date", watch.Statuses);
    }

    [Fact]
    public async Task AnUpdateTheLauncherDropsIsReportedAsStopped()
    {
        var watch = new Watch();
        watch.Poll = world => world.Current = world.Elapsed < TimeSpan.FromSeconds(9)
            ? Record("60.1", "61")
            : Record("60.1");

        var result = await watch.Run();

        Assert.Equal(EpicAdapter.EglUpdateEnd.Stopped, result.End);
        Assert.Equal(1, watch.Sends);
    }

    [Fact]
    public async Task ARepairOfTheSameVersionLands()
    {
        var watch = new Watch();
        watch.Poll = world => world.Current = world.Elapsed < TimeSpan.FromSeconds(9)
            ? Partial("60.1")
            : Record("60.1");

        var result = await watch.Run();

        Assert.Equal(EpicAdapter.EglUpdateEnd.Landed, result.End);
        Assert.True(watch.Elapsed > TimeSpan.FromSeconds(20));
    }

    [Theory]
    [InlineData("Newer", "NotStarted")]
    [InlineData("Current", "Landed")]
    [InlineData("Unknown", "Unconfirmed")]
    public async Task AnUpdateTheLauncherNeverStartsEndsHonestly(string answer, string end)
    {
        var watch = new Watch { Answer = Enum.Parse<EpicAdapter.LatestBuilds.BuildAnswer>(answer) };

        var result = await watch.Run();

        Assert.Equal(Enum.Parse<EpicAdapter.EglUpdateEnd>(end), result.End);
        Assert.Equal(TimeSpan.FromSeconds(63), watch.Elapsed);
    }

    [Fact]
    public async Task OneBusyReadBetweenTwoIdleReadsRestartsTheCount()
    {
        var watch = new Watch { Answer = EpicAdapter.LatestBuilds.BuildAnswer.Newer };
        watch.Poll = world => world.Queue = world.Elapsed > TimeSpan.FromSeconds(60) && world.Elapsed <= TimeSpan.FromSeconds(63)
            ? EpicLauncherV2.DownloadQueue.Busy
            : EpicLauncherV2.DownloadQueue.Idle;

        var result = await watch.Run();

        Assert.Equal(EpicAdapter.EglUpdateEnd.NotStarted, result.End);
        Assert.Equal(TimeSpan.FromSeconds(69), watch.Elapsed);
    }

    [Fact]
    public async Task AQueueThatCannotBeReadForFiveMinutesIsNotCalledPending()
    {
        var watch = new Watch { Queue = EpicLauncherV2.DownloadQueue.Unknown };

        var result = await watch.Run();

        Assert.Equal(EpicAdapter.EglUpdateEnd.Unconfirmed, result.End);
        Assert.Equal(TimeSpan.FromMinutes(5) + TimeSpan.FromSeconds(6), watch.Elapsed);
    }

    [Fact]
    public async Task TheSecondAskIsSentOnceAfterTwentySecondsOfWaiting()
    {
        var watch = new Watch { Answer = EpicAdapter.LatestBuilds.BuildAnswer.Newer };
        watch.Poll = world =>
        {
            if (world.Elapsed > TimeSpan.FromSeconds(30)) world.Current = Record("61");
        };

        var result = await watch.Run();

        Assert.Equal(EpicAdapter.EglUpdateEnd.Landed, result.End);
        Assert.Equal(2, watch.Sends);
    }

    [Fact]
    public async Task ALauncherThePlayerClosedIsNotStartedAgainByTheRetry()
    {
        var watch = new Watch { Answer = EpicAdapter.LatestBuilds.BuildAnswer.Newer };
        watch.Poll = world =>
        {
            if (world.Elapsed > TimeSpan.FromSeconds(18)) world.Running = false;
        };

        var result = await watch.Run();

        Assert.Equal(EpicAdapter.EglUpdateEnd.LauncherClosed, result.End);
        Assert.Equal(1, watch.Sends);
    }

    [Fact]
    public async Task CancellationBeforeTheFirstAskSendsNothing()
    {
        var watch = new Watch();
        watch.Cts.Cancel();

        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => watch.Run());
        Assert.Equal(0, watch.Sends);
        Assert.Empty(watch.Statuses);
    }

    [Fact]
    public async Task CancellationBeforeTheSecondAskDoesNotSendIt()
    {
        var watch = new Watch { Answer = EpicAdapter.LatestBuilds.BuildAnswer.Newer };
        watch.Poll = world =>
        {
            if (world.Elapsed >= TimeSpan.FromSeconds(21)) watch.Cts.Cancel();
        };

        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => watch.Run());
        Assert.Equal(1, watch.Sends);
        Assert.DoesNotContain("Up to date", watch.Statuses);
    }

    [Fact]
    public async Task ALauncherThatExitsEndsAsClosed()
    {
        var watch = new Watch { Answer = EpicAdapter.LatestBuilds.BuildAnswer.Newer };
        watch.Poll = world => world.Running = false;

        Assert.Equal(EpicAdapter.EglUpdateEnd.LauncherClosed, (await watch.Run()).End);
    }

    [Fact]
    public async Task ARecordThatDisappearsEndsAsGone()
    {
        var watch = new Watch { Answer = EpicAdapter.LatestBuilds.BuildAnswer.Newer };
        watch.Poll = world => world.Current = null;

        Assert.Equal(EpicAdapter.EglUpdateEnd.RecordGone, (await watch.Run()).End);
    }

    [Fact]
    public async Task ThreeHoursWithoutAFinishedUpdateEndsAsTimedOut()
    {
        var watch = new Watch { Queue = EpicLauncherV2.DownloadQueue.Busy };

        var result = await watch.Run();

        Assert.Equal(EpicAdapter.EglUpdateEnd.TimedOut, result.End);
        Assert.Equal(TimeSpan.FromHours(3), watch.Elapsed);
    }

    [Fact]
    public async Task AWindowThatAppearsOnALaterPollIsClaimedThen()
    {
        var watch = new Watch { Unshown = true, ClaimOnPoll = 3 };
        watch.Poll = world =>
        {
            if (world.Elapsed > TimeSpan.FromSeconds(30)) world.Current = Record("61");
        };

        var result = await watch.Run();

        Assert.Equal(EpicAdapter.EglUpdateEnd.Landed, result.End);
        Assert.Equal(3, watch.Claims);
    }

    [Fact]
    public async Task NoWindowIsClaimedForALauncherThePlayerAlreadyHad()
    {
        var watch = new Watch();
        watch.Poll = world =>
        {
            if (world.Elapsed > TimeSpan.FromSeconds(30)) world.Current = Record("61");
        };

        await watch.Run();

        Assert.Equal(0, watch.Claims);
    }

    [Theory]
    [InlineData("NotStarted", EpicAdapter.EglNotStartedMessage)]
    [InlineData("Stopped", EpicAdapter.EglStoppedMessage)]
    [InlineData("Unconfirmed", EpicAdapter.EglUnconfirmedMessage)]
    [InlineData("RecordGone", EpicAdapter.EglRecordGoneMessage)]
    [InlineData("LauncherClosed", EpicAdapter.EglLauncherClosedMessage)]
    [InlineData("TimedOut", EpicAdapter.EglTimedOutMessage)]
    public void EveryUnsuccessfulEndReportsFailedWithItsMessage(string end, string message)
    {
        var ending = EpicAdapter.EglUpdateEndingOf(
            new EpicAdapter.EglWatch(Enum.Parse<EpicAdapter.EglUpdateEnd>(end), Record("60.1")), "Rocket League");

        Assert.Equal(InstallPhase.Failed, ending.Phase);
        Assert.False(ending.Ok);
        Assert.Null(ending.Percent);
        Assert.Equal(message, ending.Message);
        Assert.Equal(message, ending.Status);
    }

    [Fact]
    public void ALandedUpdateReportsTheGameUpToDate()
    {
        var ending = EpicAdapter.EglUpdateEndingOf(new EpicAdapter.EglWatch(EpicAdapter.EglUpdateEnd.Landed, Record("61")), "Rocket League");

        Assert.True(ending.Ok);
        Assert.Equal(InstallPhase.Idle, ending.Phase);
        Assert.Null(ending.Percent);
        Assert.Equal("Up to date", ending.Status);
        Assert.Equal("Rocket League is up to date.", ending.Message);
        Assert.Equal(@"C:\Games\rocketleague", ending.Path);
    }

    [Fact]
    public void ABuildListAnswersNewerCurrentOrUnknown()
    {
        var latest = EpicAdapter.LatestBuilds.Parse(
            """{"Windows":[{"app_name":"Sugar","build_version":"61"},{"app_name":"Fortnite","build_version":"42"}]}""",
            new DateTime(2026, 10, 21, 12, 0, 0, DateTimeKind.Utc));
        var before = new DateTime(2026, 10, 21, 4, 0, 0, DateTimeKind.Utc);

        Assert.Equal(EpicAdapter.LatestBuilds.BuildAnswer.Newer, latest.Answer("Sugar", "60", before));
        Assert.Equal(EpicAdapter.LatestBuilds.BuildAnswer.Current, latest.Answer("Sugar", "61", before));
        Assert.Equal(EpicAdapter.LatestBuilds.BuildAnswer.Unknown, latest.Answer("Unknown", "1", before));
        Assert.Equal(EpicAdapter.LatestBuilds.BuildAnswer.Unknown, latest.Answer("Sugar", null, before));
        Assert.Equal(EpicAdapter.LatestBuilds.BuildAnswer.Unknown,
            EpicAdapter.LatestBuilds.Parse("""{"Windows":[]}""", before).Answer("Sugar", "61", before));
        Assert.Equal(EpicAdapter.LatestBuilds.BuildAnswer.Unknown,
            latest.Answer("Sugar", "61", new DateTime(2026, 10, 21, 13, 0, 0, DateTimeKind.Utc)));
    }
}
