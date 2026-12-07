using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class DriverComponentsTests
{
    private static DriverComponent Of(IReadOnlyList<DriverComponent> components, string key) => components.Single(component => component.Key == key);

    [Fact]
    public void ADesktopKeepsThePlatformFilesOutAndTheLaptopKeepsThem()
    {
        var desktop = DriverComponents.ForThisPc(laptop: false, displayAudio: false);
        var laptop = DriverComponents.ForThisPc(laptop: true, displayAudio: false);

        Assert.False(Of(desktop, "platform").Keep);
        Assert.Null(Of(desktop, "platform").Path);
        Assert.True(Of(laptop, "platform").Keep);
        Assert.Equal("NVPCF", Of(laptop, "platform").Path);
        Assert.DoesNotContain("NVPCF", DriverComponents.UnpackPaths(desktop));
        Assert.Contains("NVPCF", DriverComponents.UnpackPaths(laptop));
    }

    [Fact]
    public void HdAudioIsKeptOnlyWhereAnNvidiaAudioEndpointIsInUse()
    {
        Assert.True(Of(DriverComponents.ForThisPc(laptop: false, displayAudio: true), "hdAudio").Keep);
        Assert.Equal("HDAudio", Of(DriverComponents.ForThisPc(laptop: false, displayAudio: true), "hdAudio").Path);
        var quiet = Of(DriverComponents.ForThisPc(laptop: false, displayAudio: false), "hdAudio");
        Assert.False(quiet.Keep);
        Assert.Null(quiet.Path);
        Assert.Contains("Nothing", quiet.Lose, StringComparison.Ordinal);
        Assert.DoesNotContain("HDAudio", DriverComponents.UnpackPaths(DriverComponents.ForThisPc(laptop: false, displayAudio: false)));
    }

    [Fact]
    public void PhysXIsOfferedAndDroppedUnlessAskedFor()
    {
        var physx = Of(DriverComponents.ForThisPc(laptop: false, displayAudio: false), "physx");
        Assert.False(physx.Keep);
        Assert.True(physx.Changeable);
        Assert.Contains("PhysX", physx.Lose, StringComparison.Ordinal);
    }

    [Fact]
    public void TheDriverAndItsInstallerAreNeverADrop()
    {
        var components = DriverComponents.ForThisPc(laptop: true, displayAudio: true);
        var paths = DriverComponents.UnpackPaths(components);

        Assert.True(Of(components, "display").Keep);
        Assert.False(Of(components, "display").Changeable);
        Assert.True(Of(components, "installer").Keep);
        Assert.Equal(["Display.Driver", "NVI2", "NvApp/Unified_EULA", "HDAudio", "NVPCF"], DriverComponents.Kept(components));
        Assert.Contains("Display.Driver", paths);
        Assert.Contains("setup.exe", paths);
        Assert.Contains("setup.cfg", paths);
    }

    [Fact]
    public void TheAppTelemetryAndCaptureAreNotUnpackedAndSayWhatIsLost()
    {
        var components = DriverComponents.ForThisPc(laptop: false, displayAudio: false);
        var paths = DriverComponents.UnpackPaths(components);

        foreach (var key in new[] { DriverComponents.App, DriverComponents.Telemetry, "shadowPlay", "usbC", "legacy" })
        {
            var component = Of(components, key);
            Assert.False(component.Keep);
            Assert.True(component.Changeable);
            Assert.DoesNotContain(component.Name, paths);
            Assert.True(component.Lose.Length > 20);
        }
    }

    [Fact]
    public void AnOptionalPathMissingFromTheArchiveIsSkippedAndTheInstallProceeds()
    {
        var requests = DriverComponents.Requests(DriverComponents.ForThisPc(laptop: true, displayAudio: true));
        var chosen = DriverComponents.Choose(requests, pattern => pattern != "NVPCF" && pattern != "HDAudio");

        Assert.DoesNotContain("NVPCF", chosen);
        Assert.DoesNotContain("HDAudio", chosen);
        Assert.Contains("Display.Driver", chosen);
        Assert.Contains("setup.exe", chosen);
        Assert.Equal(["setup.exe", "setup.cfg", "EULA.txt", "ListDevices.txt", "Display.Driver", "NVI2", "NvApp/Unified_EULA", "NvApp/PrivacyPolicy", "NvApp/FunctionalConsent_*"], chosen);
    }

    [Fact]
    public void ARequiredPathMissingFromTheArchiveFailsAndNamesIt()
    {
        var requests = DriverComponents.Requests(DriverComponents.ForThisPc(laptop: false, displayAudio: false));

        var missing = Assert.Throws<InvalidDataException>(() => DriverComponents.Choose(requests, pattern => pattern != "Display.Driver"));
        Assert.Equal("The driver package has no Display.Driver.", missing.Message);

        var noInstaller = Assert.Throws<InvalidDataException>(() => DriverComponents.Choose(requests, pattern => pattern != "NVI2"));
        Assert.Contains("NVI2", noInstaller.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void TheArchiveListingMatchesFoldersWildcardsAndEntries()
    {
        string[] entries = ["setup.exe", "Display.Driver/", "Display.Driver/nvapi64.dll", "NvApp/FunctionalConsent_1", "HDAudio/nvhda.inf"];

        Assert.True(DriverComponents.Has(entries, "setup.exe"));
        Assert.True(DriverComponents.Has(entries, "Setup.Exe"));
        Assert.True(DriverComponents.Has(entries, "Display.Driver"));
        Assert.True(DriverComponents.Has(entries, "NvApp/FunctionalConsent_*"));
        Assert.False(DriverComponents.Has(entries, "NvApp/PrivacyPolicy"));
        Assert.False(DriverComponents.Has(entries, "NVPCF"));
    }

    [Fact]
    public void UnpackPathsAreUniqueAndTheLicencePagesAreAlwaysTheirs()
    {
        var paths = DriverComponents.UnpackPaths(DriverComponents.ForThisPc(laptop: true, displayAudio: true));

        Assert.Equal(paths.Count, paths.Distinct(StringComparer.OrdinalIgnoreCase).Count());
        Assert.Contains("NvApp/Unified_EULA", paths);
        Assert.Contains("NvApp/PrivacyPolicy", paths);
        Assert.Contains("NvApp/FunctionalConsent_*", paths);
    }
}
