using ExoLauncher.Services.DiscordHost;

namespace ExoLauncher.Tests;

public sealed class DiscordHostQuitTests
{
    [Theory]
    [InlineData(@"C:\Users\player\AppData\Local\Discord\phoenix-2.0.101321\Discord.exe")]
    [InlineData(@"C:\Users\player\AppData\Local\DiscordPTB\phoenix-2.0.1\DiscordPTB.exe")]
    [InlineData(@"C:\Users\player\AppData\Local\DiscordDevelopment\phoenix-2.0.100840\DiscordDevelopment.exe")]
    public void AnExoStartedPhoenixIsAskedToQuitThroughItsSetupFlag(string image)
    {
        var start = DiscordHostEngine.PhoenixQuit(image);
        Assert.NotNull(start);
        Assert.Equal(image, start!.FileName);
        Assert.Equal(new[] { "--phoenix-setup-quit" }, start.ArgumentList);
        Assert.Equal(Path.GetDirectoryName(image), start.WorkingDirectory);
        Assert.False(start.UseShellExecute);
        Assert.True(start.CreateNoWindow);
    }

    [Theory]
    [InlineData("")]
    [InlineData("Discord.exe")]
    [InlineData(@"C:\tools\exo-discord-standin.exe")]
    [InlineData(@"C:\Program Files\Other\Other.exe")]
    public void OnlyAPhoenixImageGetsTheSetupQuit(string image) =>
        Assert.Null(DiscordHostEngine.PhoenixQuit(image));

    [Theory]
    [InlineData(@"C:\Users\player\AppData\Local\Discord\phoenix-2.0.101321\Discord.exe", true)]
    [InlineData(@"C:\Users\player\AppData\Local\DiscordPTB\phoenix-2.0.1\DiscordPTB.exe", true)]
    [InlineData(@"C:\Users\player\AppData\Local\Discord\app-1.0.9273\Discord.exe", false)]
    [InlineData(@"C:\Users\player\AppData\Local\Discord\Discord.exe", false)]
    [InlineData(@"C:\tools\phoenix-1.0\exo-discord-standin.exe", false)]
    [InlineData("", false)]
    public void OnlyAPhoenixInstallIsStartedHiddenInItsTray(string exe, bool hidden) =>
        Assert.Equal(hidden, DiscordHostEngine.StartsHidden(exe));

    [Theory]
    [InlineData(@"C:\Users\player\AppData\Local\Discord\phoenix-2.0.101321\Discord.exe", true)]
    [InlineData(@"C:\Users\player\Desktop\DiscordCanary.exe", true)]
    [InlineData(@"C:\tools\exo-discord-standin.exe", false)]
    [InlineData(@"C:\Program Files\Other\Other.exe", false)]
    [InlineData("", false)]
    public void OnlyADiscordImageCountsAsDiscord(string exe, bool discord) =>
        Assert.Equal(discord, DiscordGuestDiscovery.IsDiscordImage(exe));

    [Fact]
    public void AShownRestoreKeepsEverythingButVisibility()
    {
        var saved = new GuestWindowState
        {
            Hwnd = 7,
            Style = 0x04CF0000,
            ExStyle = 0x00240100,
            ShowCmd = 1,
            Left = 26,
            Top = 26,
            Right = 1946,
            Bottom = 1085,
            Visible = false,
        };
        var shown = GuestWindow.Shown(saved);
        Assert.True(shown.Visible);
        Assert.Equal(saved with { Visible = true, Style = 0x14CF0000 }, shown);
        Assert.Equal(saved, GuestWindow.Hidden(shown));
    }

    [Fact]
    public void AHiddenRestoreKeepsEverythingButVisibility()
    {
        var saved = new GuestWindowState
        {
            Hwnd = 7,
            Style = 0x14CF0000,
            ExStyle = 0x00240100,
            ShowCmd = 1,
            Left = 10,
            Top = 20,
            Right = 30,
            Bottom = 40,
            Visible = true,
        };
        var hidden = GuestWindow.Hidden(saved);
        Assert.False(hidden.Visible);
        Assert.Equal(0, hidden.Style & GuestWindow.WsVisible);
        Assert.Equal(saved with { Visible = false, Style = 0x04CF0000 }, hidden);
    }
}
