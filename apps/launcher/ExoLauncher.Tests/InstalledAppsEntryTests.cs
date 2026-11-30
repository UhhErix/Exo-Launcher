using System.Text.RegularExpressions;
using ExoLauncher.Services;
using Microsoft.Win32;

namespace ExoLauncher.Tests;

/// <summary>
/// Exo's help link in Windows' Installed apps entry: Exo's own help page (getexo.app/help), not a community server. Setup
/// writes the same value (tools/ExoLauncher.nsi). Could fail: drift, a stale version, another copy's entry rewritten.
/// </summary>
public sealed partial class InstalledAppsEntryTests
{
    [Theory]
    [InlineData("4.1.0", "4.1.0")]
    [InlineData("v4.1.0+16da8f0b", "4.1.0")]
    [InlineData("4.1.0-dev", "4.1.0-dev")]
    public void TheInstalledCopysEntryGetsTheRealVersion(string running, string shown) =>
        Assert.Equal(shown, VersionAfterStart(AppContext.BaseDirectory, running));

    [Fact]
    public void AnotherCopysEntryKeepsItsVersion() =>
        Assert.Equal("0.2 beta", VersionAfterStart(Path.Combine(AppContext.BaseDirectory, "elsewhere"), "4.1.0"));

    private static object? VersionAfterStart(string installLocation, string running)
    {
        var path = @"Software\ExoLauncherTests\" + Guid.NewGuid().ToString("N");
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey(path);
            key.SetValue("UninstallString", "uninstall.exe");
            key.SetValue("InstallLocation", installLocation);
            key.SetValue("DisplayVersion", "0.2 beta");
            InstalledAppsEntry.Write(key, running);
            return key.GetValue("DisplayVersion");
        }
        finally { Registry.CurrentUser.DeleteSubKeyTree(path, throwOnMissingSubKey: false); }
    }

    [Fact]
    public void HelpLinkIsExoHelpPage()
    {
        Assert.Equal("https://getexo.app/help", InstalledAppsEntry.Help);
    }

    [Fact]
    public void SetupWritesTheSameHelpLink()
    {
        var nsi = File.ReadAllText(Repo.PathOf("tools", "ExoLauncher.nsi"));
        var match = HelpDefine().Match(nsi);
        Assert.True(match.Success, "tools/ExoLauncher.nsi has no PRODUCT_HELP define");
        Assert.Equal(InstalledAppsEntry.Help, match.Groups[1].Value);
    }

    // The script is CRLF, so the line may end in \r before \n.
    [GeneratedRegex("""^!define PRODUCT_HELP "([^"]+)"\r?$""", RegexOptions.Multiline)]
    private static partial Regex HelpDefine();
}
