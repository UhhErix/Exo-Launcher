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
    public void TheStepAsksWindowsForTheModifySettingsPointAndWritesOneWord()
    {
        var step = RestorePoint.Step(Path.Combine(Path.GetTempPath(), "exo-test.restore"), "Exo Launcher: before a driver", "MODIFY_SETTINGS");

        Assert.Contains("-NoProfile", step, StringComparison.Ordinal);
        Assert.Contains("-EncodedCommand", step, StringComparison.Ordinal);
        Assert.Contains("powershell.exe", step, StringComparison.OrdinalIgnoreCase);
    }
}
