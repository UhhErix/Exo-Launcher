using ExoLauncher.Adapters;
using ExoLauncher.Adapters.Cli;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways an Epic launch can show Epic's window (the owner's report: Rocket League opened the Epic Games Launcher):
/// - Epic's 0.113 cold start always reveals its main window, so the launcher handoff shows Epic even when the URI is silent;
/// - Legendary knows the title (its install list, which Epic's own installs join through egl-sync) but the route ignored it
///   whenever Epic had a record of the install, so the handoff was taken;
/// - Legendary must be signed in (its own account), or its launch fails; a title it does not know, or an empty title, never goes to it;
/// - a Legendary launch that exits with an error within 10 s hands the title to the URI once (no wait for a game that won't come).
/// </summary>
public sealed class EpicLaunchRouteTests
{
    [Fact]
    public void AnEpicInstallLegendaryKnowsStartsThroughLegendary()
    {
        // Rocket League (Sugar) is on Epic's 0.113 list and in Legendary's installed.json.
        Assert.True(EpicAdapter.UseLegendaryForLaunch(epicInstalled: true, legendaryKnowsTitle: true, legendarySignedIn: true, appName: "Sugar"));
    }

    [Fact]
    public void AnEpicInstallLegendaryDoesNotKnowKeepsTheLauncherHandoff()
    {
        Assert.False(EpicAdapter.UseLegendaryForLaunch(epicInstalled: true, legendaryKnowsTitle: false, legendarySignedIn: true, appName: "Sugar"));
    }

    [Fact]
    public void WithoutEpicLegendaryLaunchesAnyTitleItKnows()
    {
        Assert.True(EpicAdapter.UseLegendaryForLaunch(epicInstalled: false, legendaryKnowsTitle: true, legendarySignedIn: true, appName: "Sugar"));
    }

    [Fact]
    public void ASignedOutLegendaryKeepsTheUriRoute()
    {
        Assert.False(EpicAdapter.UseLegendaryForLaunch(epicInstalled: true, legendaryKnowsTitle: true, legendarySignedIn: false, appName: "Sugar"));
        Assert.False(EpicAdapter.UseLegendaryForLaunch(epicInstalled: false, legendaryKnowsTitle: true, legendarySignedIn: false, appName: "Sugar"));
    }

    [Fact]
    public void AnEmptyTitleIsNeverSentToLegendary()
    {
        Assert.False(EpicAdapter.UseLegendaryForLaunch(epicInstalled: false, legendaryKnowsTitle: true, legendarySignedIn: true, appName: " "));
        Assert.False(EpicAdapter.UseLegendaryForLaunch(epicInstalled: false, legendaryKnowsTitle: true, legendarySignedIn: true, appName: null));
    }

    [Theory]
    [InlineData("""{"account":"UhhErix","games_installed":3}""", true)]
    [InlineData("""{"account":"<not logged in>","games_installed":3}""", false)]
    [InlineData("""{"account":"not logged in","games_installed":3}""", false)]
    [InlineData("""{"account":"<none>","games_installed":0}""", false)]
    [InlineData("""{"account":"none","games_installed":0}""", false)]
    [InlineData("""{"account":null,"games_installed":3}""", false)]
    [InlineData("""{"account":"","games_installed":0}""", false)]
    [InlineData("""{"games_installed":0}""", false)]
    [InlineData("not json", false)]
    [InlineData("", false)]
    public void SignedInIsAnAccountNameInLegendaryStatus(string json, bool expected) =>
        Assert.Equal(expected, EpicAdapter.SignedInFromLegendaryStatus(json));

    [Fact]
    public async Task MissingUserJsonSkipsLegendaryStatusCheckImmediately()
    {
        var dir = Path.Combine(Path.GetTempPath(), "exo-legendary-nouser-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            File.WriteAllText(Path.Combine(dir, "installed.json"), """{"Sugar":{"app_name":"Sugar"}}""");
            var statusInvoked = false;
            var signedIn = await EpicAdapter.LegendarySignedInAsync(
                "legendary.exe",
                TestContext.Current.CancellationToken,
                configFolder: dir,
                runStatus: (_, _, _) =>
                {
                    statusInvoked = true;
                    return Task.FromResult((0, """{"account":"<not logged in>"}""", ""));
                });
            Assert.False(signedIn);
            Assert.False(statusInvoked);
        }
        finally
        {
            try { Helpers.DeletionGate.DeleteDirectory(dir, recursive: true); } catch { }
        }
    }

    [Fact]
    public async Task LegendaryUnavailableFallsThroughToEpicHandoffAndReturnsGamePid()
    {
        var game = new GameEntry
        {
            Id = "epic:Sugar",
            Title = "Fake Epic Game",
            Store = StoreKind.Epic,
            Installed = true,
            Owned = true,
            LaunchTarget = "Sugar",
            Path = @"C:\Games\FakeEpicGame",
        };
        var legendaryTried = false;
        var directTried = false;
        var epicHandoffTried = false;
        var result = await EpicAdapter.LaunchWithRoutesAsync(
            game,
            epic: @"C:\Epic\EpicGamesLauncher.exe",
            legendary: @"C:\Tools\legendary.exe",
            legendaryKnowsTitle: true,
            fallbackRoute: EpicAdapter.EpicFallbackRoute.LauncherHandoff,
            checkLegendarySignedIn: _ => Task.FromResult(false),
            tryLegendaryLaunch: _ =>
            {
                legendaryTried = true;
                return Task.FromResult<int?>(null);
            },
            tryDirectLaunch: _ =>
            {
                directTried = true;
                return Task.FromResult<int?>(null);
            },
            tryEpicLauncherHandoff: _ =>
            {
                epicHandoffTried = true;
                return Task.FromResult<LaunchResult?>(new LaunchResult
                {
                    Ok = true,
                    Message = "Epic game started.",
                    ProcessId = 4242,
                    BackendStarted = "epic",
                });
            },
            TestContext.Current.CancellationToken);

        Assert.False(legendaryTried);
        Assert.False(directTried);
        Assert.True(epicHandoffTried);
        Assert.True(result.Ok);
        Assert.Equal("epic", result.BackendStarted);
        Assert.Equal(4242, result.ProcessId);
    }

    [Fact]
    public async Task LaunchInFlightIgnoresRepeatLaunchForSameGame()
    {
        var gate = new TaskCompletionSource<LaunchResult>(TaskCreationOptions.RunContinuationsAsynchronously);
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var adapter = new BlockingFakeEpicAdapter(entered, gate);
        var settings = new SettingsService();
        var deps = new DependencyService();
        var orchestrator = new LaunchOrchestrator(
            [adapter],
            settings,
            deps,
            achievements: null,
            stopGame: (_, _) => Task.FromResult(new GameStopResult(true, "Stopped.")),
            beginQuietGameSession: _ => new NoopDisposable(),
            missingDependencies: _ => [],
            closeUnusedStoreClients: _ => Task.CompletedTask);
        var game = new GameEntry
        {
            Id = "epic:Sugar",
            Title = "Fake Epic Game",
            Store = StoreKind.Epic,
            Installed = true,
            Owned = true,
            LaunchTarget = "Sugar",
            Path = Path.GetTempPath(),
        };

        var first = orchestrator.LaunchAsync(game, skipDeps: true, TestContext.Current.CancellationToken);
        await entered.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        var second = await orchestrator.LaunchAsync(game, skipDeps: true, TestContext.Current.CancellationToken);
        Assert.False(second.Ok);
        Assert.Contains("already running or starting", second.Message, StringComparison.OrdinalIgnoreCase);
        Assert.Equal(1, adapter.LaunchCalls);

        gate.TrySetResult(new LaunchResult { Ok = true, Message = "Epic game started.", ProcessId = 5151, BackendStarted = "epic" });
        var firstResult = await first.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        Assert.True(firstResult.Ok);
        Assert.Equal(5151, firstResult.ProcessId);
        Assert.Equal(1, adapter.LaunchCalls);

        await orchestrator.StopGameAsync(game, TestContext.Current.CancellationToken).WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
    }

    private sealed class NoopDisposable : IDisposable
    {
        public void Dispose() { }
    }

    private sealed class BlockingFakeEpicAdapter(
        TaskCompletionSource entered,
        TaskCompletionSource<LaunchResult> gate) : IStoreAdapter
    {
        private int _calls;
        public int LaunchCalls => Volatile.Read(ref _calls);
        public string Id => "epic";
        public string DisplayName => "Epic Games";
        public StoreKind Store => StoreKind.Epic;
        public bool IsAgentPresent() => true;
        public bool IsClientPresent() => true;
        public Task<AuthResult> AuthenticateAsync(CancellationToken ct = default) => Task.FromResult(new AuthResult { Ok = true });
        public Task<IReadOnlyList<GameEntry>> GetLibraryAsync(CancellationToken ct = default) => Task.FromResult<IReadOnlyList<GameEntry>>([]);
        public Task<InstallResult> InstallAsync(GameEntry game, string? installDir, IProgress<InstallProgress>? progress, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public Task<InstallResult> UpdateAsync(GameEntry game, IProgress<InstallProgress>? progress, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public Task<InstallResult> UninstallAsync(GameEntry game, CancellationToken ct = default) => Task.FromResult(new InstallResult { Ok = false });
        public InstallProgress GetDownloadProgress(string gameId) => new() { GameId = gameId };
        public Task CleanupAfterExitAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default) => Task.CompletedTask;

        public Task<LaunchResult> LaunchAsync(GameEntry game, LaunchOptions options, CancellationToken ct = default)
        {
            Interlocked.Increment(ref _calls);
            entered.TrySetResult();
            return gate.Task;
        }
    }

    [Theory]
    [InlineData(1, 4, true)]    // an error within 10 s: the URI, once
    [InlineData(1, 10, true)]   // at the limit still counts
    [InlineData(1, 11, false)]  // later than 10 s: the normal wait for the game
    [InlineData(0, 2, false)]   // a clean exit is a handoff that may still start the game
    public void ALegendaryErrorWithinTenSecondsFallsBackToTheUri(int exitCode, int seconds, bool fallBack) =>
        Assert.Equal(fallBack, EpicAdapter.LegendaryFailedEarly(exitCode, TimeSpan.FromSeconds(seconds)));

    [Fact]
    public void TheLegendaryCommandIsLaunchWithoutAVersionCheckAndNoEpicWindow()
    {
        // The command that starts the game: Legendary's own launch, which never starts Epic's launcher.
        Assert.Equal(["launch", "Sugar", "--skip-version-check"], LegendaryCli.LaunchArgs("Sugar"));
    }
}
