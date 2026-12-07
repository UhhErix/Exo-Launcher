using ExoLauncher.Helpers;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class DriverRestoreTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-driver-kept-" + Guid.NewGuid().ToString("N"));

    public DriverRestoreTests() => Directory.CreateDirectory(_root);

    public void Dispose()
    {
        try { DeletionGate.DeleteDirectory(_root, true); } catch (IOException) { }
    }

    [Fact]
    public void ThisAndOnePreviousInstallerAreKept()
    {
        Assert.Equal(["617.42"], DriverRestore.Prune(["621.12", "621.01", "617.42"], "621.12", keepOne: true));
        Assert.Equal(["621.01", "617.42"], DriverRestore.Prune(["617.42", "621.12", "621.01"], "621.12", keepOne: false));
        Assert.Empty(DriverRestore.Prune(["621.12"], "621.12", keepOne: true));
    }

    [Fact]
    public void AKeptVersionAboveWhatRunsIsNeverTheWayBack()
    {
        Assert.Equal("621.01", DriverRestore.PreviousVersion(["621.12", "621.01", "617.42"], "621.12"));
        Assert.Null(DriverRestore.PreviousVersion(["621.12", "621.01"], "617.42"));
        Assert.Null(DriverRestore.PreviousVersion([], "621.12"));
        Assert.Null(DriverRestore.PreviousVersion(["unpacked", "621.12"], "621.12"));
    }

    [Fact]
    public void WithoutADriverWindowsRecordsTheNewestKeptOneIsOffered()
    {
        Assert.Equal("621.12", DriverRestore.PreviousVersion(["617.42", "621.12"], null));
    }

    [Fact]
    public void AFolderWithoutAnInstallerIsNoWayBack()
    {
        Directory.CreateDirectory(Path.Combine(_root, "621.12"));
        Directory.CreateDirectory(Path.Combine(_root, "621.01"));
        Assert.Null(DriverRestore.Previous(_root, "621.12"));

        File.WriteAllText(Path.Combine(_root, "621.01", "621.01-desktop-win10-win11-64bit-international-dch-whql.exe"), "installer");
        var kept = DriverRestore.Previous(_root, "621.12");
        Assert.NotNull(kept);
        Assert.Equal("621.01", kept!.Version);
        Assert.EndsWith(".exe", kept.Package, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void TheRollbackNamesOneVersionAndItsOwnPackage()
    {
        var folder = Path.Combine(_root, "617.42");
        Directory.CreateDirectory(folder);
        var package = Path.Combine(folder, "617.42-desktop-win10-win11-64bit-international-dch-whql.exe");
        File.WriteAllText(package, "kept");
        Directory.CreateDirectory(Path.Combine(_root, "621.12"));

        Assert.Equal(new DriverRestore.Kept("617.42", package), DriverRestore.Previous(_root, "621.12"));
    }

    [Fact]
    public void AnUnreadableOrMissingFolderReadsAsNoEarlierDriver()
    {
        Assert.Null(DriverRestore.Previous(Path.Combine(_root, "gone"), "621.12"));
        Assert.Empty(DriverRestore.Others(Path.Combine(_root, "gone"), Path.Combine(_root, "621.12"), keepOne: true));
    }

    [Fact]
    public void OthersAreTheVersionFoldersThisInstallDoesNotWriteInto()
    {
        foreach (var version in new[] { "621.12", "621.01", "617.42" }) Directory.CreateDirectory(Path.Combine(_root, version));

        var others = DriverRestore.Others(_root, Path.Combine(_root, "621.12"), keepOne: true);

        Assert.Equal([Path.Combine(_root, "617.42")], others);
    }
}
