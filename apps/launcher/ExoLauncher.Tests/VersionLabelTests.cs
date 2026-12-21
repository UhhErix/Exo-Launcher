using System.Reflection;

namespace ExoLauncher.Tests;

public sealed class VersionLabelTests
{
    [Theory]
    [InlineData("0.1.0", "Beta 0.1.0")]
    [InlineData("v0.1.0+16da8f0b", "Beta 0.1.0")]
    [InlineData(" 0.1.0\r\n", "Beta 0.1.0")]
    [InlineData("0.1.1", "Beta 0.1.1")]
    [InlineData("0.2.0", "Beta 0.2.0")]
    [InlineData("0.1.0-dev", "Beta 0.1.0-dev")]
    [InlineData("v0.1.0-dev+16da8f0b", "Beta 0.1.0-dev")]
    [InlineData("Beta 0.1.0", "Beta 0.1.0")]
    [InlineData("0.0.0", "0.0.0")]
    [InlineData("1.0.0", "1.0.0")]
    [InlineData("4.0.0", "4.0.0")]
    [InlineData("v4.0.0+16da8f0b", "4.0.0")]
    [InlineData(" 4.1.0\r\n", "4.1.0")]
    [InlineData("4.1.0-dev", "4.1.0-dev")]
    [InlineData("v4.1.0-dev+16da8f0b", "4.1.0-dev")]
    [InlineData("3.31.4", "3.31.4")]
    [InlineData("5.0.0", "5.0.0")]
    [InlineData("", "")]
    [InlineData(null, "")]
    public void FormatsBetaZeroLineAndLeavesOtherVersionsPlain(string? version, string label) =>
        Assert.Equal(label, VersionLabel.Of(version));

    [Theory]
    [InlineData("0.1.0", "Exo Launcher Beta 0.1.0")]
    [InlineData("0.2.0", "Exo Launcher Beta 0.2.0")]
    [InlineData("1.0.0", "Exo Launcher")]
    [InlineData("4.1.0", "Exo Launcher")]
    public void FormatsProductNameMetadataFromVersion(string version, string expected) =>
        Assert.Equal(expected, VersionLabel.ProductName(version));

    [Fact]
    public void AssemblyVersionAndProductMetadataAgreeWithVersionFile()
    {
        var versionText = File.ReadAllText(Repo.PathOf("VERSION")).Trim();
        Assert.Equal("0.1.0", versionText);
        var asm = typeof(VersionLabel).Assembly;
        var info = asm.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? "";
        Assert.Equal(versionText, info.Split('+')[0]);
        var product = asm.GetCustomAttribute<AssemblyProductAttribute>()?.Product;
        Assert.Equal(VersionLabel.ProductName(versionText), product);
    }
}
