using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class RestorePointTests
{
    [Fact]
    public void TheElevatedStepsOneWordIsTheOutcome()
    {
        Assert.Equal(RestorePoint.Outcome.Made, RestorePoint.Read("made"));
        Assert.Equal(RestorePoint.Outcome.Recent, RestorePoint.Read("recent"));
        Assert.Equal(RestorePoint.Outcome.Off, RestorePoint.Read("off"));
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("yes")]
    [InlineData("YES")]
    public void AnythingElseIsAFailure(string? word) => Assert.Equal(RestorePoint.Outcome.Failed, RestorePoint.Read(word));

    [Fact]
    public void APointMadeOrAlreadyStandingLetsTheChangeGoAhead()
    {
        Assert.Null(RestorePoint.Problem(RestorePoint.Outcome.Made));
        Assert.Null(RestorePoint.Problem(RestorePoint.Outcome.Recent));
    }

    [Fact]
    public void SystemRestoreOffIsSaidPlainly()
    {
        var problem = RestorePoint.Problem(RestorePoint.Outcome.Off);
        Assert.NotNull(problem);
        Assert.Contains("System Restore is off", problem, StringComparison.Ordinal);
        Assert.Contains("no restore point was made", problem, StringComparison.Ordinal);
    }

    [Fact]
    public void ADeclinedOrFailedPointIsNeverPretended()
    {
        Assert.Contains("permission was declined", RestorePoint.Problem(RestorePoint.Outcome.Declined)!, StringComparison.Ordinal);
        Assert.Contains("didn't make a restore point", RestorePoint.Problem(RestorePoint.Outcome.Failed)!, StringComparison.Ordinal);
        Assert.Null(RestorePoint.Problem(RestorePoint.Outcome.Made));
        Assert.Null(RestorePoint.Problem(RestorePoint.Outcome.Recent));
    }

    [Fact]
    public void APointFromTheLastDayStandsForANewOne()
    {
        var now = new DateTime(2026, 12, 7, 12, 0, 0, DateTimeKind.Utc);
        Assert.True(RestorePoint.Standing(now, now.AddHours(-23)));
        Assert.False(RestorePoint.Standing(now, now.AddHours(-25)));
        Assert.False(RestorePoint.Standing(now, null));
        Assert.False(RestorePoint.Standing(now, now.AddMinutes(5)));
    }

    [Fact]
    public void ADeclinedOrFailedPointSaysTheKeptInstallerIsTheWayBack()
    {
        foreach (var outcome in (RestorePoint.Outcome[])[RestorePoint.Outcome.Off, RestorePoint.Outcome.Declined, RestorePoint.Outcome.Failed])
        {
            var message = RestorePoint.NoPointMessage(outcome, keptPrevious: true);
            Assert.NotNull(message);
            Assert.Contains("No restore point was made; the previous driver installer is kept so you can go back", message, StringComparison.Ordinal);
        }

        Assert.Null(RestorePoint.NoPointMessage(RestorePoint.Outcome.Made, keptPrevious: true));
        Assert.Null(RestorePoint.NoPointMessage(RestorePoint.Outcome.Recent, keptPrevious: false));
    }

    [Fact]
    public void WithoutAnEarlierInstallerTheMessageNamesWindowsOwnRollBack()
    {
        var message = RestorePoint.NoPointMessage(RestorePoint.Outcome.Off, keptPrevious: false);

        Assert.NotNull(message);
        Assert.Contains("System Restore is off", message, StringComparison.Ordinal);
        Assert.Contains("no earlier driver installer is kept", message, StringComparison.Ordinal);
        Assert.Contains("Device Manager", message, StringComparison.Ordinal);
    }

    [Fact]
    public void TheRestorePointStepSaysUpFrontWhenWindowsWillAskTwice()
    {
        Assert.Null(RestorePoint.AskTwice(windowsAsks: false));
        var notice = RestorePoint.AskTwice(windowsAsks: true);
        Assert.NotNull(notice);
        Assert.Contains("Windows will ask for permission twice", notice, StringComparison.Ordinal);
        Assert.Contains("once to make the restore point", notice, StringComparison.Ordinal);
        Assert.Contains("once to install the driver", notice, StringComparison.Ordinal);
        Assert.Equal("Making a restore point.", RestorePoint.RestoreStep);
    }

    [Fact]
    public void TheStepAsksWindowsForTheModifySettingsPointAndWritesOneWord()
    {
        var step = RestorePoint.Step(Path.Combine(Path.GetTempPath(), "exo-test.restore"), "Exo Launcher: before a driver", "MODIFY_SETTINGS");

        Assert.Contains("-NoProfile", step, StringComparison.Ordinal);
        Assert.Contains("-EncodedCommand", step, StringComparison.Ordinal);
        Assert.Contains("powershell.exe", step, StringComparison.OrdinalIgnoreCase);
    }
}
