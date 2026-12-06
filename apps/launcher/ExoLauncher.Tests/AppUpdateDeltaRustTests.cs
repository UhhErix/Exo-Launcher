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

    private AppUpdateService.DeltaApply Apply(string root) => new(root, Path.Combine(root, "app.incoming-" + new string('a', 31) + "b"),
        Path.Combine(root, "app.incoming-" + new string('a', 31) + "bsetup"), "4.0.1", Path.Combine(root, "updates"), 4321);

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
        Assert.Equal(["--swap-staged", apply.InstallRoot, "--incoming", apply.Incoming, "--manifest", manifest, "--setup", apply.Setup,
            "--version", "4.0.1", "--updates", apply.UpdatesDirectory, "--wait-pid", "4321"], start.ArgumentList);
        Assert.DoesNotContain("-File", start.ArgumentList);
        Assert.False(start.Environment.ContainsKey("EXO_SILENT_INSTALL"));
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
