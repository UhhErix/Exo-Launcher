using System.Reflection;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class GameProcessDiagnosticsTests : IDisposable
{
    private static readonly DateTimeOffset T0 = new(2026, 12, 14, 21, 34, 33, TimeSpan.Zero);
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-diag-" + Guid.NewGuid().ToString("N"));
    private readonly List<(string Level, string Message)> _lines = [];

    public GameProcessDiagnosticsTests()
    {
        Directory.CreateDirectory(_root);
        AppLog.TestSink = (level, message) => { lock (_lines) _lines.Add((level, message)); };
        PlaytimeService.ForgetLoaded();
    }

    public void Dispose()
    {
        AppLog.TestSink = null;
        PlaytimeService.SetClock(null);
        PlaytimeService.ForgetLoaded();
        try { DeletionGate.DeleteDirectory(_root, recursive: true); } catch { }
    }

    private List<string> LinesFor(string gameId)
    {
        lock (_lines)
            return _lines.Where(line => line.Level == "INFO" && line.Message.Contains("gameId=" + gameId))
                .Select(line => line.Message).ToList();
    }

    private GameEntry NewGame(string id, StoreKind store = StoreKind.Epic, string launchTarget = "app", string? path = null) => new()
    {
        Id = id, Title = "Diagnostic Game", Store = store, LaunchTarget = launchTarget,
        Installed = true, Path = path ?? _root,
    };

    private GameProcessRegistry NewRegistry(
        Dictionary<int, GameProcessRegistry.ProcessObservation>? observations = null,
        Dictionary<int, GameProcessRegistry.DiagnosticProcess>? diagnostics = null,
        Func<IReadOnlyList<GameProcessRegistry.ProcessObservation>>? snapshot = null,
        Func<IReadOnlyList<ProcessRow>>? rows = null,
        string steamLog = "")
    {
        return new GameProcessRegistry(
            readExecutablePath: null,
            readSteamProcessLog: () => steamLog,
            readSnapshot: snapshot ?? (() => []),
            readProcessRows: rows,
            readProcessObservation: observations is null ? null : pid =>
                observations.TryGetValue(pid, out var observation) ? observation : null,
            readDiagnosticProcess: diagnostics is null ? null : pid =>
                diagnostics.TryGetValue(pid, out var diagnosis) ? diagnosis : new GameProcessRegistry.DiagnosticProcess(pid, OpenErrorType: "ArgumentException"));
    }

    private static ProcessRow Row(int pid, string imageName) =>
        new(pid, 1, imageName, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);

    private static string PathOf(string root, string relative) => Path.Combine(root, relative);

    [Fact]
    public void LaunchLogsTheBoundProcessAndEachRejectionReasonOnce()
    {
        var game = NewGame("epic:diag-launch-bound");
        var boundPath = PathOf(_root, "Game.exe");
        var bound = new GameProcessRegistry.ProcessObservation(100, "Game", boundPath, T0.UtcTicks);
        var registry = NewRegistry(
            observations: new() { [100] = bound },
            diagnostics: new()
            {
                [100] = new GameProcessRegistry.DiagnosticProcess(100, "Game", boundPath, T0.UtcTicks, true),
            });
        registry.ObserveLaunch(game, 100);
        var lines = LinesFor(game.Id);
        var line = Assert.Single(lines, l => l.StartsWith("Launch bind:", StringComparison.Ordinal));
        Assert.Contains("pid=100", line);
        Assert.Contains("name=\"Game\"", line);
        Assert.Contains($"path=\"{boundPath}\"", line);
        Assert.Contains("startTimeRead=true", line);
        Assert.Contains("eligible=true", line);
        Assert.Contains("rule=ok", line);

        void RejectedObservation(string id, GameEntry gameEntry, GameProcessRegistry.ProcessObservation observation, string rule)
        {
            var reg = NewRegistry(observations: new() { [observation.ProcessId] = observation });
            reg.ObserveLaunch(gameEntry, observation.ProcessId);
            var log = Assert.Single(LinesFor(id), l => l.StartsWith("Launch bind:", StringComparison.Ordinal));
            Assert.Contains("eligible=false", log);
            Assert.Contains("rule=" + rule, log);
            Assert.Contains($"pid={observation.ProcessId}", log);
            Assert.Contains("name=\"" + observation.Name + "\"", log);
        }

        var reserved = NewGame("epic:diag-launch-reserved");
        RejectedObservation(reserved.Id, reserved, new(201, "launcher", PathOf(_root, "launcher.exe"), T0.UtcTicks), "reserved name");

        var outside = NewGame("epic:diag-launch-outside");
        RejectedObservation(outside.Id, outside, new(202, "Game", Path.Combine(Path.GetTempPath(), "other", "Game.exe"), T0.UtcTicks), "path not under the game's folder");

        var helper = NewGame("epic:diag-launch-helper");
        RejectedObservation(helper.Id, helper, new(203, "Helper", PathOf(_root, @"_CommonRedist\vc.exe"), T0.UtcTicks), "helper folder");

        var local = NewGame("local:diag-launch-local", StoreKind.Local, PathOf(_root, "Other.exe"));
        RejectedObservation(local.Id, local, new(204, "Game", PathOf(_root, "Game.exe"), T0.UtcTicks), "Local target mismatch");

        var riot = NewGame("riot:diag-launch-riot", StoreKind.Riot, "valorant");
        RejectedObservation(riot.Id, riot, new(205, "Bogus", PathOf(_root, "Bogus.exe"), T0.UtcTicks), "Riot allow-list");

        var steam = NewGame("steam:diag-launch-steam", StoreKind.Steam, "123");
        RejectedObservation(steam.Id, steam, new(206, "Other", Path.Combine(Path.GetTempPath(), "other", "Other.exe"), T0.UtcTicks), "Steam log miss");

        var unreadable = NewGame("epic:diag-launch-unreadable");
        RejectedObservation(unreadable.Id, unreadable, new(207, "Game", null, T0.UtcTicks), "path unreadable");

        void RejectedProcess(string id, string rule, GameProcessRegistry.DiagnosticProcess diagnosis)
        {
            var gameEntry = NewGame(id);
            var reg = NewRegistry(diagnostics: new() { [diagnosis.ProcessId] = diagnosis });
            reg.ObserveLaunch(gameEntry, diagnosis.ProcessId);
            var log = Assert.Single(LinesFor(id), l => l.StartsWith("Launch bind:", StringComparison.Ordinal));
            Assert.Contains("eligible=false", log);
            Assert.Contains("rule=" + rule, log);
        }

        const int deadPid = 2_000_000_001;
        RejectedProcess("epic:diag-launch-exited", "HasExited true",
            new GameProcessRegistry.DiagnosticProcess(deadPid, "Game", PathOf(_root, "Game.exe"), T0.UtcTicks, true, null, true));
        RejectedProcess("epic:diag-launch-exited-threw", "HasExited threw Win32Exception",
            new GameProcessRegistry.DiagnosticProcess(deadPid + 2, "Game", PathOf(_root, "Game.exe"), T0.UtcTicks, true, null, false, "Win32Exception"));
        RejectedProcess("epic:diag-launch-gone", "process gone",
            new GameProcessRegistry.DiagnosticProcess(deadPid + 4, OpenErrorType: "ArgumentException"));
    }

    [Fact]
    public void DroppedBindingLogsTheFailedCheckAndComparedValuesAndStateFlipsLogTheDecider()
    {
        var game = NewGame("epic:diag-drop");
        const int pid = 2_000_000_003;
        var expectedPath = PathOf(_root, "Game.exe");
        var observations = new List<GameProcessRegistry.ProcessObservation>
        {
            new(pid, "Game", expectedPath, T0.UtcTicks),
        };
        var actualPath = PathOf(_root, "OtherGame.exe");
        var diagnostics = new Dictionary<int, GameProcessRegistry.DiagnosticProcess>
        {
            [pid] = new(pid, "Game", actualPath, T0.AddSeconds(5).UtcTicks, true, null, false),
        };
        var registry = NewRegistry(
            diagnostics: diagnostics,
            snapshot: () => observations);
        Assert.True(registry.GetStates([game], underRootOnly: true)[game.Id].IsRunning);

        observations.Clear();
        Assert.False(registry.GetStates([game], underRootOnly: true)[game.Id].IsRunning);
        var lines = LinesFor(game.Id);
        var dropped = Assert.Single(lines, l => l.StartsWith("Binding dropped:", StringComparison.Ordinal));
        Assert.Contains($"pid={pid}", dropped);
        Assert.Contains("reason=path mismatch", dropped);
        Assert.Contains("hasExited=false", dropped);
        Assert.Contains($"expectedStartTicks={T0.UtcTicks}", dropped);
        Assert.Contains($"actualStartTicks={T0.AddSeconds(5).UtcTicks}", dropped);
        Assert.Contains($"expectedPath=\"{expectedPath}\"", dropped);
        Assert.Contains($"actualPath=\"{actualPath}\"", dropped);

        var flips = lines.Where(l => l.StartsWith("State flip:", StringComparison.Ordinal)).ToList();
        Assert.Contains(flips, l => l.Contains("old=false; new=true") && l.Contains($"pid={pid}") && l.Contains("name=\"Game\""));
        Assert.Contains(flips, l => l.Contains("old=true; new=false") && l.Contains($"pid={pid}"));

        var exitedGame = NewGame("epic:diag-drop-exited");
        const int exitedPid = 2_000_000_005;
        var exitedObs = new List<GameProcessRegistry.ProcessObservation>
        {
            new(exitedPid, "Game", expectedPath, T0.UtcTicks),
        };
        var exitedDiagnostics = new Dictionary<int, GameProcessRegistry.DiagnosticProcess>
        {
            [exitedPid] = new(exitedPid, "Game", expectedPath, T0.UtcTicks, true, null, false),
        };
        var exitedRegistry = NewRegistry(diagnostics: exitedDiagnostics, snapshot: () => exitedObs);
        Assert.True(exitedRegistry.GetStates([exitedGame], underRootOnly: true)[exitedGame.Id].IsRunning);
        exitedObs.Clear();
        exitedDiagnostics[exitedPid] = new GameProcessRegistry.DiagnosticProcess(exitedPid, "Game", expectedPath, T0.UtcTicks, true, null, true);
        Assert.False(exitedRegistry.GetStates([exitedGame], underRootOnly: true)[exitedGame.Id].IsRunning);
        var exitedDrop = Assert.Single(LinesFor(exitedGame.Id), l => l.StartsWith("Binding dropped:", StringComparison.Ordinal));
        Assert.Contains("reason=HasExited true", exitedDrop);
        Assert.Contains("hasExited=true", exitedDrop);
    }

    [Fact]
    public void ThousandPollsWithTheSameRejectionLogOneLineAndStateChangesResetDedup()
    {
        var game = NewGame("epic:diag-flood");
        var observations = new List<GameProcessRegistry.ProcessObservation>
        {
            new(400, "launcher", PathOf(_root, "launcher.exe"), T0.UtcTicks),
        };
        var registry = NewRegistry(snapshot: () => observations);
        for (var i = 0; i < 1000; i++)
            Assert.False(registry.GetStates([game], underRootOnly: true)[game.Id].IsRunning);
        var rejected = LinesFor(game.Id).Where(l => l.StartsWith("Process rejected:", StringComparison.Ordinal)).ToList();
        var line = Assert.Single(rejected);
        Assert.Contains("pid=400", line);
        Assert.Contains("name=\"launcher\"", line);
        Assert.Contains("rule=reserved name", line);

        observations.Clear();
        observations.Add(new(2_000_000_009, "Game", PathOf(_root, "Game.exe"), T0.AddSeconds(1).UtcTicks));
        Assert.True(registry.GetStates([game], underRootOnly: true)[game.Id].IsRunning);
        Assert.Contains(LinesFor(game.Id), l => l.StartsWith("State flip:", StringComparison.Ordinal) && l.Contains("old=false; new=true") && l.Contains("pid=2000000009"));

        observations.Clear();
        Assert.False(registry.GetStates([game], underRootOnly: true)[game.Id].IsRunning);
        Assert.Contains(LinesFor(game.Id), l => l.StartsWith("State flip:", StringComparison.Ordinal) && l.Contains("old=true; new=false"));

        observations.Add(new(400, "launcher", PathOf(_root, "launcher.exe"), T0.UtcTicks));
        Assert.False(registry.GetStates([game], underRootOnly: true)[game.Id].IsRunning);
        Assert.False(registry.GetStates([game], underRootOnly: true)[game.Id].IsRunning);
        Assert.Equal(2, LinesFor(game.Id).Count(l => l.StartsWith("Process rejected:", StringComparison.Ordinal)));
    }

    [Fact]
    public async Task StopNothingRunningLogsUnderRootRowsTheirRulesAndUnreadableRows()
    {
        var game = NewGame("epic:diag-stop");
        var rows = new List<ProcessRow>
        {
            Row(501, "SilverPalaceClient-Win64-Shipping.exe"),
            Row(502, "SilverPalaceClient.exe"),
            Row(503, "launcher.exe"),
            Row(504, "Helper.exe"),
            Row(505, "Outside.exe"),
            Row(506, "Gone.exe"),
            Row(507, "NoPath.exe"),
        };
        for (var i = 0; i < 8; i++) rows.Add(Row(510 + i, "Filler" + i + ".exe"));
        var diagnostics = new Dictionary<int, GameProcessRegistry.DiagnosticProcess>
        {
            [501] = new(501, "SilverPalaceClient-Win64-Shipping", PathOf(_root, "Shipping.exe"), T0.UtcTicks, true, null, true),
            [502] = new(502, "SilverPalaceClient", PathOf(_root, "Client.exe"), T0.UtcTicks, true, null, false, "Win32Exception"),
            [503] = new(503, "launcher", PathOf(_root, "launcher.exe"), T0.UtcTicks, true),
            [504] = new(504, "Helper", PathOf(_root, @"_CommonRedist\Helper.exe"), T0.UtcTicks, true),
            [505] = new(505, "Outside", Path.Combine(Path.GetTempPath(), "outside", "Outside.exe"), T0.UtcTicks, true),
            [506] = new(506, OpenErrorType: "ArgumentException"),
            [507] = new(507, "NoPath", null, 0, false),
        };
        for (var i = 0; i < 8; i++)
            diagnostics[510 + i] = new GameProcessRegistry.DiagnosticProcess(510 + i, "Filler" + i, PathOf(_root, $@"_CommonRedist\Filler{i}.exe"), T0.UtcTicks, true);
        var registry = NewRegistry(
            observations: new(),
            diagnostics: diagnostics,
            rows: () => rows);
        var result = await registry.StopAsync(game, TestContext.Current.CancellationToken);
        Assert.False(result.Ok);
        Assert.True(result.NothingRunning);
        Assert.Equal("Exo could not find this game running.", result.Message);

        var line = Assert.Single(LinesFor(game.Id), l => l.StartsWith("Stop nothing running:", StringComparison.Ordinal));
        Assert.Contains($"snapshotRows={rows.Count}", line);
        Assert.Contains("underPath=12", line);
        Assert.Contains("unreadable=2", line);
        Assert.Contains("firstUnreadableException=ArgumentException", line);
        Assert.Contains("pid=501 name=\"SilverPalaceClient-Win64-Shipping\" rule=HasExited true", line);
        Assert.Contains("pid=502 name=\"SilverPalaceClient\" rule=HasExited threw Win32Exception", line);
        Assert.Contains("pid=503 name=\"launcher\" rule=reserved name", line);
        Assert.Contains("pid=504 name=\"Helper\" rule=helper folder", line);
        Assert.Equal(8, line.Split("rule=").Length - 1);
        Assert.DoesNotContain("pid=505", line);

        await registry.StopAsync(game, TestContext.Current.CancellationToken);
        Assert.Single(LinesFor(game.Id), l => l.StartsWith("Stop nothing running:", StringComparison.Ordinal));
    }

    private sealed class NoopDisposable : IDisposable
    {
        public void Dispose() { }
    }

    [Fact]
    public void OutsideAnnouncementLogsTheProcessAndHowLongAgoTheExoSessionEnded()
    {
        var game = NewGame("epic:diag-outside");
        const int pid = 2_000_000_007;
        var path = PathOf(_root, "SilverPalaceClient-Win64-Shipping.exe");
        var observations = new List<GameProcessRegistry.ProcessObservation>
        {
            new(pid, "SilverPalaceClient-Win64-Shipping", path, T0.UtcTicks),
        };
        var diagnostics = new Dictionary<int, GameProcessRegistry.DiagnosticProcess>
        {
            [pid] = new(pid, "SilverPalaceClient-Win64-Shipping", path, T0.UtcTicks, true),
        };
        var registry = NewRegistry(diagnostics: diagnostics, snapshot: () => observations);
        var cleanupCalls = 0;
        var orchestrator = new LaunchOrchestrator(
            [],
            new SettingsService(),
            new DependencyService(),
            achievements: null,
            stopGame: (_, _) => Task.FromResult(new GameStopResult(false, "none.")),
            beginQuietGameSession: _ => new NoopDisposable(),
            missingDependencies: _ => [],
            closeUnusedStoreClients: _ => { Interlocked.Increment(ref cleanupCalls); return Task.CompletedTask; },
            runningGames: registry);
        orchestrator.MarkExoSessionEndedForTest(game.Id, DateTimeOffset.UtcNow.AddSeconds(-20));

        Assert.True(registry.GetStates([game], underRootOnly: true)[game.Id].IsRunning);
        var line = Assert.Single(LinesFor(game.Id), l => l.StartsWith("Launch outside:", StringComparison.Ordinal));
        Assert.Contains($"pid={pid}", line);
        Assert.Contains("name=\"SilverPalaceClient-Win64-Shipping\"", line);
        Assert.Contains($"path=\"{path}\"", line);
        Assert.DoesNotContain("exoSessionEndedAgoSeconds=none", line);
        Assert.Contains("exoSessionEndedAgoSeconds=", line);
    }

    [Fact]
    public void DecisionTableMatchesTheValuesRecordedFrom76d5adee6()
    {
        var epic = NewGame("epic:diag-table");
        var shipping = PathOf(_root, @"epic\Game\Silver Palace Epic\SilverPalace\Binaries\Win64\SilverPalaceClient-Win64-Shipping.exe");
        var eligibility = new (string Name, string? Path, bool Expected)[]
        {
            ("SilverPalaceClient-Win64-Shipping", shipping, true),
            ("launcher", PathOf(_root, "launcher.exe"), false),
            ("Helper", PathOf(_root, @"_CommonRedist\vc.exe"), false),
            ("Game", Path.Combine(Path.GetTempPath(), "elsewhere", "Game.exe"), false),
            ("Decoy", PathOf(_root, @"Tools\Decoy.exe"), true),
            ("LauncherGlobal", PathOf(_root, @"epic\SilverPalaceLauncherGlobal.exe"), true),
            ("Game", null, false),
        };
        foreach (var (name, path, expected) in eligibility)
            Assert.Equal(expected, GameProcessRegistry.IsEligibleExecutableForStop(epic, name, path));

        var riot = NewGame("riot:diag-table", StoreKind.Riot, "valorant");
        Assert.True(GameProcessRegistry.IsEligibleExecutableForStop(riot, "VALORANT-Win64-Shipping", PathOf(_root, "VALORANT-Win64-Shipping.exe")));
        Assert.False(GameProcessRegistry.IsEligibleExecutableForStop(riot, "Bogus", PathOf(_root, "Bogus.exe")));
        var localTarget = PathOf(_root, "Game.exe");
        var local = NewGame("local:diag-table", StoreKind.Local, localTarget);
        Assert.True(GameProcessRegistry.IsEligibleExecutableForStop(local, "Game", localTarget));
        Assert.False(GameProcessRegistry.IsEligibleExecutableForStop(local, "Other", PathOf(_root, "Other.exe")));

        var observations = new List<GameProcessRegistry.ProcessObservation>
        {
            new(1001, "launcher", PathOf(_root, "launcher.exe"), T0.UtcTicks),
            new(1002, "Game", PathOf(_root, "Game.exe"), T0.AddSeconds(1).UtcTicks),
        };
        var registry = NewRegistry(snapshot: () => observations);
        var state = registry.GetStates([epic], underRootOnly: true)[epic.Id];
        Assert.True(state.IsRunning);
        Assert.Equal(T0.AddSeconds(1), registry.StartedAtOf(epic.Id));

        observations.Clear();
        observations.Add(new(1003, "Helper", PathOf(_root, @"_CommonRedist\Helper.exe"), T0.UtcTicks));
        observations.Add(new(1004, "Game", PathOf(_root, "Game.exe"), T0.AddSeconds(2).UtcTicks));
        var registry2 = NewRegistry(snapshot: () => observations);
        Assert.True(registry2.GetStates([epic], underRootOnly: true)[epic.Id].IsRunning);
        Assert.Equal(T0.AddSeconds(2), registry2.StartedAtOf(epic.Id));

        observations.Clear();
        observations.Add(new(1005, "Game", Path.Combine(Path.GetTempPath(), "elsewhere", "Game.exe"), T0.UtcTicks));
        var registry3 = NewRegistry(snapshot: () => observations);
        Assert.False(registry3.GetStates([epic], underRootOnly: true)[epic.Id].IsRunning);
        Assert.Null(registry3.StartedAtOf(epic.Id));

        var rows = new List<ProcessRow>
        {
            Row(1101, "Game.exe"),
            Row(1102, "launcher.exe"),
            Row(1103, "Helper.exe"),
            Row(1104, "Outside.exe"),
            Row(1105, "Decoy.exe"),
            Row(1106, "LauncherGlobal.exe"),
            Row(1107, "Missing.exe"),
        };
        var candidateObservations = new Dictionary<int, GameProcessRegistry.ProcessObservation>
        {
            [1101] = new(1101, "Game", PathOf(_root, "Game.exe"), T0.UtcTicks),
            [1103] = new(1103, "Helper", PathOf(_root, @"_CommonRedist\Helper.exe"), T0.UtcTicks),
            [1104] = new(1104, "Outside", Path.Combine(Path.GetTempPath(), "elsewhere", "Outside.exe"), T0.UtcTicks),
            [1105] = new(1105, "Decoy", PathOf(_root, @"Tools\Decoy.exe"), T0.UtcTicks),
            [1106] = new(1106, "LauncherGlobal", PathOf(_root, @"epic\SilverPalaceLauncherGlobal.exe"), T0.UtcTicks),
        };
        var candidateRegistry = NewRegistry(observations: candidateObservations, rows: () => rows);
        var find = typeof(GameProcessRegistry).GetMethod("FindCandidates", BindingFlags.Instance | BindingFlags.NonPublic)!;
        var found = (System.Collections.IEnumerable)find.Invoke(candidateRegistry, [epic])!;
        var ids = new List<int>();
        foreach (var item in found)
            ids.Add((int)item!.GetType().GetProperty("ProcessId", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic)!.GetValue(item)!);
        Assert.Equal([1101, 1105, 1106], ids.OrderBy(id => id).ToArray());
    }
}
