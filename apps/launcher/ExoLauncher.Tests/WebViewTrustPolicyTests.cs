using ExoLauncher.Helpers;

namespace ExoLauncher.Tests;

public sealed class WebViewTrustPolicyTests
{
    [Theory]
    [InlineData("https://app.exo-launcher.local/mouse-panel.html")]
    [InlineData("https://app.exo-launcher.local/")]
    public void TrustedAppOriginIsAccepted(string source) =>
        Assert.True(WebViewTrustPolicy.IsTrustedAppUri(source));

    [Theory]
    [InlineData("https://app.exo-launcher.local.evil.test/index.html")]
    [InlineData("http://app.exo-launcher.local/index.html")]
    [InlineData("https://app.exo-launcher.local:8443/index.html")]
    [InlineData("https://user@app.exo-launcher.local/index.html")]
    [InlineData("https://shaders.exo-launcher.local/index.html")]
    [InlineData("https://mouse.exo-launcher.local/index.html")]
    [InlineData("")]
    [InlineData(null)]
    public void UntrustedOriginsAreRefused(string? source) =>
        Assert.False(WebViewTrustPolicy.IsTrustedAppUri(source));

    [Fact]
    public void ExoMouseHasItsOwnOrigin() =>
        Assert.False(WebViewTrustPolicy.IsTrustedAppUri("https://" + WebViewTrustPolicy.MouseHost + "/index.html"));
}
