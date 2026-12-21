using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class TransferControlTests : IDisposable
{
    private readonly string _root = Path.Combine(TestDataDirectory.Root, "transfer-control-" + Guid.NewGuid().ToString("N"));
    private readonly string? _priorDataDir = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);

    private static CancellationToken Ct => TestContext.Current.CancellationToken;

    public TransferControlTests()
    {
        Directory.CreateDirectory(_root);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _root);
    }

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorDataDir);
        try { DeletionGate.DeleteDirectory(_root, recursive: true); } catch { }
    }

    [Theory]
    [InlineData(StoreKind.Epic, "pause", null)]
    [InlineData(StoreKind.Gog, "pause", null)]
    [InlineData(StoreKind.Amazon, "pause", null)]
    [InlineData(StoreKind.Steam, "openStore", "steam://open/downloads")]
    [InlineData(StoreKind.Riot, "none", null)]
    [InlineData(StoreKind.Local, "none", null)]
    [InlineData(StoreKind.Xbox, "none", null)]
    public async Task TheLiveJobGetsItsOwnRouteAndTheDtoCarriesIt(StoreKind store, string control, string? storeUrl)
    {
        var adapter = new FixtureAdapter(store);
        var orchestrator = Orchestrator(adapter);
        var game = Game(store);
        _ = orchestrator.InstallAsync(game, path: _root, outer: Ct);
        await adapter.Started(game.Id).WaitAsync(TimeSpan.FromSeconds(10), Ct);

        var info = orchestrator.TransferControl(game.Id);
        Assert.Equal(control, info.Wire);
        Assert.Equal(storeUrl, info.StoreUrl);

        using var document = JsonDocument.Parse(JsonSerializer.Serialize(WebHostBridge.BuildLibraryResponse(
            [], 0, [], orchestrator.CurrentProgress, [], [], "", [], orchestrator.TransferControl)));
        var progress = document.RootElement.GetProperty("progress");
        Assert.Equal(control, progress.GetProperty("control").GetString());
        Assert.Equal(control == "pause", progress.GetProperty("canPause").GetBoolean());
        Assert.Equal(storeUrl, progress.GetProperty("storeUrl").ValueKind == JsonValueKind.Null
            ? null
            : progress.GetProperty("storeUrl").GetString());

        if (control == "none")
            Assert.False(progress.TryGetProperty("storeUrl", out var url) && url.ValueKind == JsonValueKind.String);

        adapter.Finish(game.Id);
    }

    [Fact]
    public async Task AJobExoRunsPausesByItsEventIdAndComesBackResumable()
    {
        var adapter = new FixtureAdapter(StoreKind.Epic);
        var orchestrator = Orchestrator(adapter);
        var game = Game(StoreKind.Epic);
        _ = orchestrator.InstallAsync(game, path: _root, outer: Ct);
        await adapter.Started(game.Id).WaitAsync(TimeSpan.FromSeconds(10), Ct);
        Assert.Equal("pause", orchestrator.TransferControl(game.Id).Wire);

        var paused = JsonSerializer.Serialize(orchestrator.Pause(game.Id));
        Assert.Contains("\"ok\":true", paused);
        await adapter.Stopped(game.Id).WaitAsync(TimeSpan.FromSeconds(10), Ct);

        var line = Assert.Single(orchestrator.PausedDownloads);
        Assert.Equal(game.Id, line.GameId);
        Assert.True(line.CanResume, "the paused host job offers Resume");
    }

    [Fact]
    public void TheSteamRouteIsTheExactDownloadsPage()
    {
        var info = LaunchOrchestrator.TransferControlFor(StoreKind.Steam, exoRuns: false);
        Assert.Equal("openStore", info.Wire);
        Assert.Equal(LaunchOrchestrator.SteamDownloadsUrl, info.StoreUrl);
        Assert.Equal("steam://open/downloads", info.StoreUrl);
        Assert.Equal("none", LaunchOrchestrator.TransferControlFor(StoreKind.Riot, exoRuns: false).Wire);
        Assert.Equal("pause", LaunchOrchestrator.TransferControlFor(StoreKind.Epic, exoRuns: true).Wire);
    }

    private static GameEntry Game(StoreKind store) => new()
    {
        Id = store.ToString().ToLowerInvariant() + ":fixture",
        Title = "Exo Fixture " + store,
        Store = store,
        Owned = true,
        CanInstall = true,
        EntitlementState = EntitlementState.Owned,
        LaunchTarget = "fixture",
    };

    private LaunchOrchestrator Orchestrator(IStoreAdapter adapter) =>
        new([adapter], new SettingsService(), new DependencyService(),
            new AchievementService([], Path.Combine(_root, "achievements.json"), deferStateLoad: true),
            stopGame: (_, _) => Task.FromResult(new GameStopResult(false, "Exo could not find this game running.", NothingRunning: true)),
            beginQuietGameSession: _ => new Nothing(),
            missingDependencies: _ => [],
            revalidateQueuedGame: (_, _, _) => Task.FromResult<GameEntry?>(null),
            closeUnusedStoreClients: _ => Task.CompletedTask,
            isVendorDownloadRunning: _ => false);

    private sealed class Nothing : IDisposable
    {
        public void Dispose() { }
    }

    private sealed class FixtureAdapter(StoreKind store) : IStoreAdapter, IStoreAccountScope
    {
        public string? GetActiveAccountScope() => "fixture-account";

        private readonly object _gate = new();
        private readonly TaskCompletionSource _started = new(TaskCreationOptions.RunContinuationsAsynchronously);
        private readonly TaskCompletionSource _stopped = new(TaskCreationOptions.RunContinuationsAsynchronously);
        private TaskCompletionSource<InstallResult>? _finish;

        public Task Started(string id) => _started.Task;
        public Task Stopped(string id) => _stopped.Task;

        public void Finish(string id)
        {
            lock (_gate) _finish?.TrySetResult(new InstallResult { Ok = true, Message = "Installed." });
        }

        public StoreKind Store => store;
        public string Id => store.ToString().ToLowerInvariant();
        public string DisplayName => "Fixture";
        public bool IsAgentPresent() => true;
        public Task<AuthResult> AuthenticateAsync(CancellationToken ct = default) => Task.FromResult(new AuthResult());
        public Task<IReadOnlyList<GameEntry>> GetLibraryAsync(CancellationToken ct = default) => Task.FromResult<IReadOnlyList<GameEntry>>([]);

        public async Task<InstallResult> InstallAsync(GameEntry game, string? installPath, IProgress<InstallProgress>? progress, CancellationToken ct = default)
        {
            TaskCompletionSource<InstallResult> finish;
            lock (_gate) _finish = finish = new(TaskCreationOptions.RunContinuationsAsynchronously);
            progress?.Report(new InstallProgress
            {
                GameId = game.Id,
                Phase = InstallPhase.Installing,
                Percent = 40,
                Status = "Installing…",
                CanCancel = false,
            });
            _started.TrySetResult();
            try { return await finish.Task.WaitAsync(ct); }
            catch (OperationCanceledException) { return new InstallResult { Ok = false, Message = "Canceled." }; }
            finally { _stopped.TrySetResult(); }
        }

        public Task<InstallResult> UpdateAsync(GameEntry game, IProgress<InstallProgress>? progress, CancellationToken ct = default) =>
            InstallAsync(game, null, progress, ct);

        public Task<LaunchResult> LaunchAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) =>
            Task.FromResult(new LaunchResult { Ok = true, HandoffOnly = true, Message = "Opened the store." });

        public Task<InstallResult> UninstallAsync(GameEntry game, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = true });
        public InstallProgress GetDownloadProgress(string gameId) => new() { GameId = gameId };
        public Task CleanupAfterExitAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) => Task.CompletedTask;
    }
}
