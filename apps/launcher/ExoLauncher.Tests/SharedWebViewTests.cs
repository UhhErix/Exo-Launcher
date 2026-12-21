namespace ExoLauncher.Tests;

/// <summary>
/// The shared WebView2 folder (L1), where people's sign-ins live: anything joining it passes the spec's argument string
/// byte for byte, and WebView2 refuses an app whose options differ from the running group's. Ways it could fail:
/// Launcher's own arguments drift from the spec (a flag added to the builder only), so it can never join; a test port or
/// a person's own WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS changes the string and Launcher joins anyway (WebView2 then
/// refuses the whole group); a port in the wrong place or of the wrong size is taken as the spec's test form.
/// </summary>
public sealed class SharedWebViewTests
{
    [Fact]
    public void SharedProfileWaitsForWebViewsBeforeMovingSignIns()
    {
        var root = Directory.CreateTempSubdirectory("exo-webview-").FullName;
        var data = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
        var shared = Environment.GetEnvironmentVariable(WebViewHostProfile.SharedFolderOverrideVariable);
        var args = Environment.GetEnvironmentVariable("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS");
        try
        {
            Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, root);
            Environment.SetEnvironmentVariable(WebViewHostProfile.SharedFolderOverrideVariable, Path.Combine(root, "shared"));
            Environment.SetEnvironmentVariable("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", null);
            var own = WebViewHostProfile.OwnUserDataFolder;
            Directory.CreateDirectory(own);
            File.WriteAllText(Path.Combine(own, "Local State"), "fixture");

            Assert.False(WebViewEnvironmentFactory.JoinShared(() => [null]));
            Assert.False(WebViewEnvironmentFactory.JoinShared(() => [$"--user-data-dir=\"{own.ToUpperInvariant()}\""]));
            Assert.False(File.Exists(WebViewHostProfile.SharedMarker));
            Assert.True(File.Exists(Path.Combine(own, "Local State")));

            Assert.True(WebViewEnvironmentFactory.JoinShared(() => ["--user-data-dir=elsewhere"]));
            Assert.True(File.Exists(WebViewHostProfile.SharedMarker));
            Assert.False(Directory.Exists(own));
            Assert.Equal("fixture", File.ReadAllText(Path.Combine(WebViewHostProfile.SharedUserDataFolder, "Local State")));
        }
        finally
        {
            Environment.SetEnvironmentVariable("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", args);
            Environment.SetEnvironmentVariable(WebViewHostProfile.SharedFolderOverrideVariable, shared);
            Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, data);
            DeletionGate.DeleteDirectory(root, recursive: true);
        }
    }

    [Fact]
    public void DebugPortOptInOnlyAppliesToDebugBuilds()
    {
        var arguments = WebViewHostProfile.AdditionalBrowserArguments(null, "true", "9444");
#if DEBUG
        Assert.Equal("--remote-debugging-port=9444 " + WebViewHostProfile.SharedArguments, arguments);
#else
        Assert.Equal(WebViewHostProfile.SharedArguments, arguments);
#endif
    }

    [Fact]
    public void LaunchersOwnArgumentsWithNoSwitchJoinTheSharedFolder()
    {
        var own = WebViewHostProfile.AdditionalBrowserArguments(null, null, null);
        Assert.Equal(WebViewHostProfile.SharedArguments, own);
        Assert.True(WebViewHostProfile.MayJoinShared(own));
    }

    [Fact]
    public void EdgeNeverListsExosPagesAsAltTabTabs()
    {
        var disabled = WebViewHostProfile.AdditionalBrowserArguments(null, null, null)
            .Split(' ')
            .Single(arg => arg.StartsWith("--disable-features=", StringComparison.Ordinal))["--disable-features=".Length..]
            .Split(',');
        Assert.Contains("msWindowTabManagerPublic", disabled);
    }

    [Fact]
    public void AJointTestRunPutsThePortFirstAndStillJoins()
    {
        var withPort = WebViewHostProfile.AdditionalBrowserArguments("--remote-debugging-port=9333", null, null);
        Assert.Equal("--remote-debugging-port=9333 " + WebViewHostProfile.SharedArguments, withPort);
        Assert.True(WebViewHostProfile.MayJoinShared(withPort));
    }

    [Theory]
    [InlineData("--disable-gpu")]
    [InlineData("--lang=de")]
    [InlineData("--remote-debugging-port=9333 --disable-gpu")]
    public void AnyOtherSwitchKeepsLauncherInItsOwnFolder(string extra) =>
        Assert.False(WebViewHostProfile.MayJoinShared(WebViewHostProfile.AdditionalBrowserArguments(extra, null, null)));

    [Theory]
    [InlineData("--remote-debugging-port=93 ")]
    [InlineData("--remote-debugging-port=933333 ")]
    [InlineData("--remote-debugging-port=abcd ")]
    [InlineData(" ")]
    public void OnlyTheSpecsTestFormJoins(string prefix) =>
        Assert.False(WebViewHostProfile.MayJoinShared(prefix + WebViewHostProfile.SharedArguments));

    [Fact]
    public void TheSpecStringAloneWithAnythingAfterItDoesNotJoin() =>
        Assert.False(WebViewHostProfile.MayJoinShared(WebViewHostProfile.SharedArguments + " --disable-gpu"));
}
