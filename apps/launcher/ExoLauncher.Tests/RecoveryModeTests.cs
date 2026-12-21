using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class RecoveryModeTests : IDisposable
{
    private const string Previous = "app.previous-0123456789abcdef0123456789abcdef";
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-recover-" + Guid.NewGuid().ToString("N"));

    public RecoveryModeTests() => Directory.CreateDirectory(_root);
    public void Dispose() { try { DeletionGate.DeleteDirectory(_root, true); } catch (IOException) { } }

    private void Build(string folder, string exe, string version)
    {
        var dir = Path.Combine(_root, folder);
        Directory.CreateDirectory(dir);
        File.WriteAllText(Path.Combine(dir, "ExoLauncher.exe"), exe);
        File.WriteAllText(Path.Combine(dir, "VERSION"), version);
    }

    [Fact]
    public void RollingBackPutsTheEarlierBuildBackAndNotesTheFailedOne()
    {
        Build("app", "broken", "0.2.0");
        Build(Previous, "earlier", "0.1.0");

        Assert.Equal(0, RecoveryMode.RollbackAt(_root));

        Assert.Equal("earlier", File.ReadAllText(Path.Combine(_root, "app", "ExoLauncher.exe")));
        Assert.False(Directory.Exists(Path.Combine(_root, Previous)), "the restored payload is no longer a backup");
        var (said, version) = UpdateOutcome.TakeOutcome(_root, "0.1.0");
        Assert.Equal(UpdateOutcome.DidNotInstall, said);
        Assert.Equal("0.2.0", version);
    }

    [Fact]
    public void WithNoEarlierBuildNothingIsTouched()
    {
        Build("app", "current", "0.2.0");
        Assert.Equal(1, RecoveryMode.RollbackAt(_root));
        Assert.Equal("current", File.ReadAllText(Path.Combine(_root, "app", "ExoLauncher.exe")));
        Assert.False(File.Exists(Path.Combine(_root, UpdateOutcome.ResultFile)));
    }

    [Fact]
    public void AnIncompleteEarlierBuildIsNotRestoredOverAWorkingOne()
    {
        Build("app", "current", "0.2.0");
        var incomplete = Path.Combine(_root, Previous);
        Directory.CreateDirectory(incomplete);
        File.WriteAllText(Path.Combine(incomplete, "VERSION"), "0.1.0");
        Assert.Equal(1, RecoveryMode.RollbackAt(_root));
        Assert.Equal("current", File.ReadAllText(Path.Combine(_root, "app", "ExoLauncher.exe")));
        Assert.True(Directory.Exists(incomplete), "it is left for inspection, not deleted");
    }

    [Fact]
    public void TheInstalledVersionComesFromTheInstallNotThisProcess()
    {
        Build("app", "current", "9.8.7");
        Assert.Equal("9.8.7", RecoveryMode.InstalledVersion(_root));
    }
}
