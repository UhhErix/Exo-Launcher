using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class UpdatePictureTests : IDisposable
{
    private const string Ready = @"Local\ExoLauncher.HandoverReady.77";

    public void Dispose() => UpdatePicture.ResetForTests();

    [Fact]
    public void TheHeldEventIsNamedAsTheInstallerNamesIt()
    {
        Assert.Equal(@"Local\ExoLauncher.Handover.4242", UpdatePicture.HeldEventName(4242));
    }

    [Fact]
    public void OnlyTheInstallersReadyNameIsKeptAndNothingExoStartsInheritsIt()
    {
        Environment.SetEnvironmentVariable(UpdatePicture.ReadyVariable, Ready);
        UpdatePicture.Capture();
        Assert.Null(Environment.GetEnvironmentVariable(UpdatePicture.ReadyVariable));
        Assert.Equal(Ready, UpdatePicture.TakeReady());
        Assert.Null(UpdatePicture.TakeReady());

        foreach (var made in new[] { @"Global\ExoLauncher.HandoverReady.77", @"Local\ExoLauncher.HandoverReady.",
                     @"Local\ExoLauncher.HandoverReady.7a", @"Local\ExoLauncher.HandoverReady.12345678901", "", null })
        {
            UpdatePicture.Capture(_ => made);
            Assert.Null(UpdatePicture.TakeReady());
        }
    }

    [Fact]
    public void APictureIsHeldOnlyOfAWindowOnScreen()
    {
        Assert.Equal(7, UpdatePicture.Window(7, _ => true, _ => false));
        Assert.Equal(0, UpdatePicture.Window(0, _ => true, _ => false));
        Assert.Equal(0, UpdatePicture.Window(7, _ => false, _ => false));
        Assert.Equal(0, UpdatePicture.Window(7, _ => true, _ => true));
    }

    [Fact]
    public void OnlyTheInterfaceHandedTheNameCarriesIt()
    {
        var exe = Path.Combine(Path.GetTempPath(), "exo-app-dir", "exo-ui.exe");
        var first = RuneHostSession.BuildUiStartInfo(exe, "exo-dev-1", updateReady: Ready);
        Assert.Equal(Ready, first.Environment[UpdatePicture.ReadyVariable]);
        var later = RuneHostSession.BuildUiStartInfo(exe, "exo-dev-1");
        Assert.False(later.Environment.ContainsKey(UpdatePicture.ReadyVariable));
    }

    [Fact]
    public void SetupIsToldTheWindowOnlyWhenThereIsOne()
    {
        var held = AppUpdateService.BuildInstallerStart(@"C:\u\Setup.exe", @"C:\u", @"C:\Exo", pictureOf: 4242);
        Assert.Equal(["/UPDATE", @"/ROOT=C:\Exo", "/HANDOVER=4242"], held.ArgumentList);
        Assert.False(held.UseShellExecute);
        Assert.False(held.Environment.ContainsKey("EXO_SILENT_INSTALL"));
        var plain = AppUpdateService.BuildInstallerStart(@"C:\u\Setup.exe", @"C:\u", @"C:\Exo");
        Assert.Equal(["/UPDATE", @"/ROOT=C:\Exo"], plain.ArgumentList);
    }

    [Fact]
    public void TheHeldEventIsMadeForAWindowAndTheInstallerCanSetIt()
    {
        Assert.Null(UpdatePicture.HeldEvent(0));
        nint window = 900_000_000 + Environment.ProcessId % 100_000;
        using var held = UpdatePicture.HeldEvent(window);
        Assert.NotNull(held);
        Assert.False(held!.WaitOne(0));
        using (var opened = EventWaitHandle.OpenExisting(UpdatePicture.HeldEventName(window)))
            opened.Set();
        Assert.True(held.WaitOne(0));
    }
}