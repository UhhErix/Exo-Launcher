using ExoLauncher.Helpers;

namespace ExoLauncher.Tests;

public sealed class VersionLabelTests
{
    [Theory]
    [InlineData("4.0.0", "4.0.0")]
    [InlineData("v4.0.0+16da8f0b", "4.0.0")]
    [InlineData(" 4.1.0\r\n", "4.1.0")]
    [InlineData("4.1.0-dev", "4.1.0-dev")]
    [InlineData("v4.1.0-dev+16da8f0b", "4.1.0-dev")]
    [InlineData("3.31.4", "3.31.4")]
    [InlineData("5.0.0", "5.0.0")]
    [InlineData("", "")]
    [InlineData(null, "")]
    public void The_shown_version_is_the_real_one_without_the_v_or_the_build_metadata(string? version, string label) =>
        Assert.Equal(label, VersionLabel.Of(version));
}
