using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class AppUpdateDeltaRustTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "ExoLauncher-rust-delta-" + Guid.NewGuid().ToString("N"));

    public AppUpdateDeltaRustTests() => Directory.CreateDirectory(_root);

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_root, recursive: true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
    }

    private const string VerifiedDigest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    private AppUpdateService.DeltaApply Apply(string root) => new(root, Path.Combine(root, "app.incoming-" + new string('a', 31) + "b"),
        Path.Combine(root, "app.incoming-" + new string('a', 31) + "bsetup"), "4.0.1", Path.Combine(root, "updates"), 4321, VerifiedDigest);

    [Fact]
    public void NativeInstallerIsResolvedOnlyWhenItSitsInTheAppFolder()
    {
        Assert.Null(AppUpdateService.ResolveNativeInstallerPath(_root));
        Assert.Null(AppUpdateService.ResolveNativeInstallerPath(Path.Combine(_root, "missing")));

        var exe = Path.Combine(_root, AppUpdateService.NativeInstallerName);
        File.WriteAllBytes(exe, [0x4D, 0x5A]);
        Assert.Equal(Path.GetFullPath(exe), AppUpdateService.ResolveNativeInstallerPath(_root));
        Assert.Equal(Path.GetFullPath(exe), AppUpdateService.ResolveNativeInstallerPath(Path.TrimEndingDirectorySeparator(_root) + Path.DirectorySeparatorChar));

        DeletionGate.DeleteFile(exe);
        Directory.CreateDirectory(exe);
        Assert.Null(AppUpdateService.ResolveNativeInstallerPath(_root));
    }

    [Fact]
    public void NativeSwapArgsNameTheStagedFoldersTheManifestAndThePid()
    {
        var apply = Apply(_root);
        Directory.CreateDirectory(apply.Incoming);
        File.WriteAllText(Path.Combine(apply.Incoming, "payload-manifest.json"), "{}");
        var manifest = AppUpdateService.DeltaManifestPath(apply);
        Assert.Equal(Path.Combine(apply.Incoming, "payload-manifest.json"), manifest);

        var start = AppUpdateService.BuildNativeDeltaSwapArgs(apply, Path.Combine(_root, AppUpdateService.NativeInstallerName), manifest);
        Assert.Equal(Path.Combine(_root, AppUpdateService.NativeInstallerName), start.FileName);
        Assert.False(start.UseShellExecute);
        Assert.True(start.CreateNoWindow);
        Assert.False(start.ErrorDialog);
        Assert.Equal(apply.InstallRoot, start.WorkingDirectory);
        Assert.Equal(["--swap-staged", apply.InstallRoot, "--incoming", apply.Incoming, "--manifest", manifest,
            "--manifest-sha256", VerifiedDigest, "--setup", apply.Setup,
            "--version", "4.0.1", "--updates", apply.UpdatesDirectory, "--wait-pid", "4321"], start.ArgumentList);
        Assert.DoesNotContain("-File", start.ArgumentList);
        Assert.False(start.Environment.ContainsKey("EXO_SILENT_INSTALL"));
    }

    [Fact]
    public void TheWindowToHoldAPictureOfIsNamedOnlyWhenThereIsOne()
    {
        var apply = Apply(_root);
        var installer = Path.Combine(_root, AppUpdateService.NativeInstallerName);
        var held = AppUpdateService.BuildNativeDeltaSwapArgs(apply, installer, "files.json", pictureOf: 132456);
        Assert.Equal(["--handover", "132456"], held.ArgumentList.TakeLast(2));
        Assert.DoesNotContain("--handover", AppUpdateService.BuildNativeDeltaSwapArgs(apply, installer, "files.json").ArgumentList);
    }

    [Fact]
    public void TheManifestDigestComesFromTheVerifiedReleaseNotTheFileOnDisk()
    {
        var apply = Apply(_root);
        Directory.CreateDirectory(apply.Incoming);
        var staged = Path.Combine(apply.Incoming, "payload-manifest.json");
        File.WriteAllText(staged, "{}");
        var replaced = AppUpdateService.BuildNativeDeltaSwapArgs(apply, Path.Combine(_root, AppUpdateService.NativeInstallerName),
            AppUpdateService.DeltaManifestPath(apply));
        File.WriteAllText(staged, """{"schema":1,"version":"4.0.1","files":[]}""");
        var unchanged = AppUpdateService.BuildNativeDeltaSwapArgs(apply, Path.Combine(_root, AppUpdateService.NativeInstallerName),
            AppUpdateService.DeltaManifestPath(apply));
        Assert.Equal(VerifiedDigest, replaced.ArgumentList[replaced.ArgumentList.ToList().IndexOf("--manifest-sha256") + 1]);
        Assert.Equal(replaced.ArgumentList, unchanged.ArgumentList);
    }

    [Fact]
    public void ADownloadedManifestIsUsedWhenTheStagedFolderHasNone()
    {
        var apply = Apply(_root);
        Directory.CreateDirectory(apply.UpdatesDirectory);
        File.WriteAllText(Path.Combine(apply.UpdatesDirectory, "files.json"), "{}");
        Assert.Equal(Path.Combine(apply.UpdatesDirectory, "files.json"), AppUpdateService.DeltaManifestPath(apply));

        Directory.CreateDirectory(apply.Incoming);
        File.WriteAllText(Path.Combine(apply.Incoming, "payload-manifest.json"), "{}");
        Assert.Equal(Path.Combine(apply.Incoming, "payload-manifest.json"), AppUpdateService.DeltaManifestPath(apply));
    }
}
