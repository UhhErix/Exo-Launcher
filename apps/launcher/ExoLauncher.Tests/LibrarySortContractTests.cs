using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class LibrarySortContractTests : IDisposable
{
    private readonly string? _prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-sort-" + Guid.NewGuid().ToString("N"));

    public LibrarySortContractTests()
    {
        Directory.CreateDirectory(_dir);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dir);
    }

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _prior);
        try { DeletionGate.DeleteDirectory(_dir, true); } catch { }
    }

    [Fact]
    public void Every_contract_sort_id_is_kept_by_the_host()
    {
        var service = new SettingsService();
        service.Load();
        foreach (var id in ExoWireSchema.LibrarySortIds)
        {
            service.ApplyPatch(sortMode: id);
            Assert.Equal(id, service.Current.SortMode);
        }
        Assert.Equal(["name", "installed", "recent", "played", "size", "store"], ExoWireSchema.LibrarySortIds);
    }

    [Fact]
    public void An_unknown_sort_id_falls_back_to_name()
    {
        var service = new SettingsService();
        service.Load();
        service.ApplyPatch(sortMode: "last-launched");
        Assert.Equal("name", service.Current.SortMode);
    }
}
