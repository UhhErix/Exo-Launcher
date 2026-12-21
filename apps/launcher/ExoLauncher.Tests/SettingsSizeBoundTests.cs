using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class SettingsSizeBoundTests : IDisposable
{
    private readonly string? _prior = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "exo-settings-size-" + Guid.NewGuid().ToString("N"));

    public SettingsSizeBoundTests()
    {
        Directory.CreateDirectory(_dir);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dir);
    }

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _prior);
        try { DeletionGate.DeleteDirectory(_dir, true); } catch {}
    }

    [Fact]
    public void ASettingsFileTooLargeToBeSettingsIsQuarantinedInsteadOfRead()
    {
        var path = PathHelper.SettingsPath;
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        var padding = new string('x', (int)SettingsService.MaxSettingsBytes + 1024);
        File.WriteAllText(path, "{\"showLibraryTools\":true,\"padding\":\"" + padding + "\"}");
        Assert.True(new FileInfo(path).Length > SettingsService.MaxSettingsBytes);

        var service = new SettingsService();
        service.Load();

        Assert.False(File.Exists(path));
        Assert.NotEmpty(Directory.GetFiles(_dir, "settings.json.corrupt-*", SearchOption.TopDirectoryOnly));
        Assert.False(service.Current.ShowLibraryTools);
    }

    [Fact]
    public void ARealSettingsFileUnderTheBoundStillLoads()
    {
        var path = PathHelper.SettingsPath;
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllText(path, """{"showLibraryTools":true}""");
        var service = new SettingsService();
        service.Load();
        Assert.True(service.Current.ShowLibraryTools);
    }
}
