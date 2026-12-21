using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class LibraryStoreRefreshTests : IDisposable
{
    private readonly string _dir = Directory.CreateTempSubdirectory("exo-lib-refresh-").FullName;

    public void Dispose() => DeletionGate.DeleteDirectory(_dir, recursive: true);

    private class Fake(string id, StoreKind store, Func<IReadOnlyList<GameEntry>> rows) : IStoreAdapter
    {
        public int Reads;
        public StoreKind Store => store;
        public string Id => id;
        public string DisplayName => id;
        public bool IsAgentPresent() => true;
        public Task<AuthResult> AuthenticateAsync(CancellationToken ct = default) => Task.FromResult(new AuthResult { Ok = true });
        public Task<IReadOnlyList<GameEntry>> GetLibraryAsync(CancellationToken ct = default)
        {
            Reads++;
            return Task.FromResult(rows());
        }
        public Task<InstallResult> InstallAsync(GameEntry game, string? installPath, IProgress<InstallProgress>? progress, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public Task<InstallResult> UpdateAsync(GameEntry game, IProgress<InstallProgress>? progress, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public Task<LaunchResult> LaunchAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) => Task.FromResult(new LaunchResult { Ok = false });
        public Task<InstallResult> UninstallAsync(GameEntry game, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public InstallProgress GetDownloadProgress(string gameId) => new();
        public Task CleanupAfterExitAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) => Task.CompletedTask;
    }

    private sealed class ClosedSteam(Func<IReadOnlyList<GameEntry>> rows)
        : Fake("steam", StoreKind.Steam, rows), IInstalledSteamManifestSource, IStoreAccountScope, IAuthoritativeOwnershipSource
    {
        public IReadOnlySet<string>? Owned;
        public string? GetActiveAccountScope() => "account-a";
        public IReadOnlySet<string>? LastAuthoritativeOwnedAppIds => Owned;
    }

    private GameEntry Steam(string appId, string title, bool installed, bool family = false) => new()
    {
        Id = "steam:" + appId,
        Title = title,
        Store = StoreKind.Steam,
        Installed = installed,
        Owned = true,
        FamilyShared = family,
        EntitlementState = EntitlementState.Owned,
        Path = installed ? Directory.CreateDirectory(Path.Combine(_dir, appId)).FullName : null,
        LaunchTarget = appId,
        SteamAppType = "game",
        CanInstall = !installed,
        Status = installed ? "Ready" : "Not installed",
    };

    [Fact]
    public async Task Refreshing_one_store_keeps_the_other_stores_games_that_are_not_installed()
    {
        var ct = TestContext.Current.CancellationToken;
        var catalog = new SteamOwnershipCatalog(Path.Combine(_dir, "steam-owned.json"));
        var steam = new ClosedSteam(() =>
        [
            Steam("10", "Installed Game", installed: true),
            Steam("20", "Family Game", installed: false, family: true),
            Steam("30", "Bought Game", installed: false),
        ])
        { Owned = new HashSet<string> { "10", "30" } };
        var epic = new Fake("epic", StoreKind.Epic, () => [new GameEntry
        {
            Id = "epic:one", Title = "Epic Game", Store = StoreKind.Epic, Installed = false, Owned = true, Status = "Not installed",
        }]);
        var service = new LibraryService([steam, epic], new SettingsService(), catalog, includeMicrosoftStore: false);

        var open = await service.GetLibraryAsync(force: true, fullScan: true, ct: ct);
        Assert.Equal(["epic:one", "steam:10", "steam:20", "steam:30"], open.Select(game => game.Id).Order());

        steam.Owned = null;
        var closed = await service.GetLibraryAsync(force: true, fullScan: true, ct: ct);
        Assert.Equal(["epic:one", "steam:10", "steam:20", "steam:30"], closed.Select(game => game.Id).Order());
        var installed = Assert.Single(closed, game => game.Id == "steam:10");
        Assert.True(installed.Owned);
        Assert.Equal(EntitlementState.Owned, installed.EntitlementState);
        Assert.Contains("last verified", installed.LaunchNote, StringComparison.Ordinal);
        var reads = steam.Reads;
        var refreshed = await service.RefreshStoreAsync(StoreKind.Epic, ct);
        Assert.Equal(reads, steam.Reads);
        Assert.Equal(["epic:one", "steam:10", "steam:20", "steam:30"], refreshed.Select(game => game.Id).Order());
        Assert.All(refreshed.Where(game => game.Store == StoreKind.Steam && !game.Installed), game => Assert.True(game.Owned));
    }
}