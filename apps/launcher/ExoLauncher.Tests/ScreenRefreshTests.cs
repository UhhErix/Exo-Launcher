using ExoLauncher.Helpers;

namespace ExoLauncher.Tests;

public sealed class ScreenRefreshTests
{
    [Fact]
    public void ADeviceWindowsDoesNotKnowReportsNoRefreshRate()
    {
        Assert.Equal(0, ScreenRefresh.Current(@"\\.\DISPLAY_EXO_NONE"));
    }
}
