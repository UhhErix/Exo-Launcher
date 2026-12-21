using System.Collections.Concurrent;
using System.Diagnostics;
using ExoLauncher.Adapters;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// Finds only executable processes which can be proven to belong to an installed
/// game. Store clients, overlays, anti-cheat, patchers, and services are a hard
/// deny-list even when they happen to be underneath a vendor install directory.
/// </summary>
internal sealed class GameProcessRegistry
{
    private static readonly HashSet<string> DeniedProcessNames = new(StringComparer.OrdinalIgnoreCase)
    {
        "steam", "steamwebhelper", "steamservice", "gameoverlayui", "steamerrorreporter",
        "gameoverlayui64",
        "wallpaper32", "wallpaper64", "wallpaperservice32", "wallpaperservice64", "webwallpaper32", "webwallpaper64",
        "epicgameslauncher", "epicwebhelper", "epiconlineservices", "eosoverlayrenderer-win64-shipping",
        "galaxyclient", "galaxyclientservice", "goggalaxynotifications",
        "riotclientservices", "riotclientux", "riotclientuxrender", "riotclientcrashhandler", "riot client",
        "leagueclient", "leagueclientux", "leagueclientuxrender",
        "xboxpcapp", "gamingapp", "eadesktop", "ubisoftconnect", "ubisoftgamelauncher", "upc", "uplaywebcore",
        "battle.net", "amazon games", "amazongames", "amazongamesui",
        "rockstarservice", "socialclubhelper", "launcherpatcher",
        "vgc", "vgk", "easyanticheat", "easyanticheat_eos", "easyanticheat_eos_setup",
        "beservice", "beservice_x64", "battleye", "battleye_launcher", "eac_launcher",
        "start_protected_game", "start_protected_game64", "eossdk-win64-shipping",
        "crashreportclient", "crashhandler", "crashpad_handler", "unitycrashhandler32",
        "unitycrashhandler64", "unins000", "setup", "updater", "patcher", "launcher",
        "exolauncher", "exoshaders.service", "exocapture",
        "chrome", "chromium", "msedge", "msedgewebview2", "firefox", "brave", "opera", "vivaldi", "playwright",
        "pwsh", "powershell", "node", "dotnet",
    };

    private readonly ConcurrentDictionary<string, ProcessIdentity> _launched =
        new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentDictionary<string, ProcessIdentity> _lastBound =
        new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentDictionary<string, string> _lastBoundName =
        new(StringComparer.OrdinalIgnoreCase);
    private readonly Dictionary<string, HashSet<string>> _loggedDiagnostics = new(StringComparer.OrdinalIgnoreCase);
    private readonly Lock _logGate = new();

    private readonly Func<Process, string?> _readExecutablePath;
    private readonly SteamGameProcessLog _steamProcesses;
    private readonly Func<IReadOnlyList<ProcessObservation>> _snapshot;
    private readonly Func<IReadOnlyList<ProcessRow>> _readProcessRows;
    private readonly Func<int, ProcessObservation?>? _readProcessObservation;
    private readonly Func<int, DiagnosticProcess>? _readDiagnosticProcess;

    internal sealed record DiagnosticProcess(
        int ProcessId,
        string? Name = null,
        string? ExecutablePath = null,
        long StartedUtcTicks = 0,
        bool StartTimeRead = false,
        string? OpenErrorType = null,
        bool HasExitedAnswer = false,
        string? HasExitedErrorType = null,
        string? PathErrorType = null);
    internal readonly record struct ProcessObservation(int ProcessId, string Name, string? ExecutablePath, long StartedUtcTicks)
    {
        /// <summary>The image path as <see cref="ProcessHelper.IsPathUnderRoot"/> normalizes it, once per process.</summary>
        internal string? FullPath { get; } = FullPathOf(ExecutablePath);

        private static string? FullPathOf(string? path)
        {
            if (string.IsNullOrWhiteSpace(path)) return null;
            try { return Path.GetFullPath(path); }
            catch { return null; }
        }
    }

    /// <summary>Raised when an exact game id gains or loses its verified process.</summary>
    internal event Action<string, GameRunState>? StateChanged;

    internal GameProcessRegistry(Func<Process, string?>? readExecutablePath = null, Func<string>? readSteamProcessLog = null,
        Func<IReadOnlyList<ProcessObservation>>? readSnapshot = null,
        Func<IReadOnlyList<ProcessRow>>? readProcessRows = null,
        Func<int, ProcessObservation?>? readProcessObservation = null,
        Func<int, DiagnosticProcess>? readDiagnosticProcess = null)
    {
        _readExecutablePath = readExecutablePath ?? ProcessHelper.TryGetExecutablePath;
        _steamProcesses = new SteamGameProcessLog(readSteamProcessLog);
        _snapshot = readSnapshot ?? CaptureSnapshot;
        _readProcessRows = readProcessRows ?? (() => ProcessSnapshot.Read());
        _readProcessObservation = readProcessObservation;
        _readDiagnosticProcess = readDiagnosticProcess;
    }

    internal static bool IsReservedProcessName(string? processName) =>
        string.IsNullOrWhiteSpace(processName) ||
        DeniedProcessNames.Contains(processName) || ProcessTermination.IsAntiCheat(processName) ||
        ProcessHelper.IsNonGameProcessName(processName);

    /// <summary>
    /// Exo currently has exact install/path and launch contracts only for these
    /// backends. A detected official client is intentionally not enough to
    /// infer that one of its games is safe to inspect or stop.
    /// </summary>
    internal static bool SupportsGameProcessControl(StoreKind store) => store is
        StoreKind.Steam or StoreKind.Epic or StoreKind.Gog or StoreKind.Riot or StoreKind.Local
        or StoreKind.Ea or StoreKind.Ubisoft or StoreKind.Xbox
        or StoreKind.BattleNet or StoreKind.Amazon or StoreKind.Rockstar
        or StoreKind.Itch or StoreKind.Minecraft or StoreKind.Roblox
        or StoreKind.Paradox or StoreKind.Wargaming;

    internal static bool IsEligibleExecutableForStop(
        GameEntry game,
        string? processName,
        string? executablePath)
    {
        if (!SupportsGameProcessControl(game.Store) ||
            !CanInspect(game) || IsReservedProcessName(processName) ||
            string.IsNullOrWhiteSpace(executablePath))
            return false;

        if (game.Store == StoreKind.Local)
        {
            // A portable registration names one executable. Never infer that
            // every .exe under its folder belongs to the game: a broad or
            // accidentally chosen root could otherwise expose unrelated apps.
            if (string.IsNullOrWhiteSpace(game.LaunchTarget))
                return false;
            try
            {
                if (!string.Equals(
                        Path.GetFullPath(executablePath),
                        Path.GetFullPath(game.LaunchTarget),
                        StringComparison.OrdinalIgnoreCase))
                    return false;
            }
            catch { return false; }
        }

        if (game.Store == StoreKind.Riot)
        {
            var allowed = RiotAdapter.GameProcessNames(game.LaunchTarget!);
            if (allowed.Length == 0 || !allowed.Contains(processName!, StringComparer.OrdinalIgnoreCase))
                return false;
        }

        return ProcessHelper.IsPathUnderRoot(executablePath, game.Path!) && !ProcessHelper.IsInHelperFolder(executablePath, game.Path!);
    }

    public GameRunState GetState(GameEntry game, bool discoverExternal = false)
    {
        var wasBound = _launched.ContainsKey(game.Id);
        if (!discoverExternal && !wasBound)
            return default;

        // The UI asks for run state on every projection. When the identity Exo
        // launched still matches, that is already a running verified process —
        // enumerating every process on the machine cannot change the answer.
        if (MatchesLaunchedIdentity(game))
            return new GameRunState(true, true);

        var candidates = FindCandidates(game);
        // Keep the replacement identity after a bootstrap exits. Otherwise the
        // next ordinary projection sees no binding and hides Stop again.
        if (candidates.Count > 0)
        {
            _launched[game.Id] = candidates[0];
            _lastBound[game.Id] = candidates[0];
            _lastBoundName[game.Id] = ProcessHelper.TryReadProcessName(candidates[0].ProcessId) ?? Path.GetFileNameWithoutExtension(candidates[0].ExecutablePath);
        }
        return Report(game.Id, wasBound, new GameRunState(candidates.Count > 0, candidates.Count > 0));
    }

    /// <summary>
    /// One short-lived process snapshot for a library observation batch. With
    /// <paramref name="underRootOnly"/> a Steam game also needs its process inside
    /// its install folder (no Steam process-log lookups), which keeps a frequent
    /// poll down to path comparisons.
    /// </summary>
    internal IReadOnlyDictionary<string, GameRunState> GetStates(IReadOnlyList<GameEntry> games, bool underRootOnly = false)
    {
        var states = new Dictionary<string, GameRunState>(StringComparer.OrdinalIgnoreCase);
        IReadOnlyList<ProcessObservation>? snapshot = null;
        foreach (var game in games)
        {
            states[game.Id] = default;
            if (!CanInspect(game)) continue;
            var wasBound = _launched.ContainsKey(game.Id);
            if (MatchesLaunchedIdentity(game)) { states[game.Id] = new(true, true); continue; }
            snapshot ??= _snapshot();
            // Only Steam can vouch for an image outside the install root;
            // every other store needs the prefix, so skip the full check
            // (and its per-call Directory.Exists) for unrelated processes.
            // The root is normalized once per game, each image once per
            // process: the same test as IsPathUnderRoot, which normalized
            // both for every (game, process) pair on every poll.
            var needsRoot = underRootOnly || game.Store != StoreKind.Steam;
            var root = needsRoot ? ProcessHelper.RootPrefix(game.Path) : null;
            foreach (var observation in snapshot)
            {
                if (needsRoot && (root is null || observation.FullPath is not { } image ||
                        !image.StartsWith(root, StringComparison.OrdinalIgnoreCase)))
                    continue;
                if (!TryReadEligibleIdentity(game, observation, out var identity))
                {
                    LogObservationRejected(game, observation);
                    continue;
                }
                _launched[game.Id] = identity;
                _lastBound[game.Id] = identity;
                _lastBoundName[game.Id] = observation.Name;
                states[game.Id] = new(true, true);
                break;
            }
            Report(game.Id, wasBound, states[game.Id]);
        }
        return states;
    }

    // Only a change of binding is news; a rebind to a replacement process is not.
    private GameRunState Report(string gameId, bool wasBound, GameRunState state)
    {
        if (wasBound == state.IsRunning) return state;
        ResetDiagnosticDedup(gameId);
        LogStateFlip(gameId, wasBound, state);
        try { StateChanged?.Invoke(gameId, state); }
        catch { /* observers must not break process inspection */ }
        return state;
    }

    /// <summary>
    /// What each process was when first seen, by id: a process's image and start
    /// time never change, so a frequent snapshot opens only processes that are new
    /// since the last one. A reused id with another name is read again, and
    /// identities are verified again before Exo acts on them.
    /// </summary>
    private readonly Dictionary<int, ProcessObservation> _seen = new();
    private readonly Lock _seenGate = new();

    private IReadOnlyList<ProcessObservation> CaptureSnapshot()
    {
        var found = new List<ProcessObservation>();
        var live = new HashSet<int>();
        // The run-state poll takes one every 5 s, through every game. ToolHelp's table is each process's id and image
        // name; Process.GetProcesses built a Process and a record per thread for every one of them (295 KB a poll here,
        // 152 KB this way) to read the same two fields. Only a process new since the last one is opened, by id.
        var table = Helpers.BackgroundTrim.ProcessTable();
        using (_seenGate.EnterScope())
        {
            foreach (var (pid, _, file) in table)
            {
                var name = ProcessNameOf(file);
                live.Add(pid);
                // 0 and 4 are the idle process and the kernel.
                if (pid <= 4 || IsReservedProcessName(name)) continue;
                if (!_seen.TryGetValue(pid, out var known) || !string.Equals(known.Name, name, StringComparison.Ordinal))
                {
                    try
                    {
                        using var process = Process.GetProcessById(pid);
                        if (process.HasExited) continue;
                        known = new(pid, name, _readExecutablePath(process), TryReadStartUtcTicks(process));
                    }
                    catch { continue; /* Closing and protected processes may not be readable. */ }
                    _seen[pid] = known;
                }
                found.Add(known);
            }
            foreach (var gone in _seen.Keys.Where(id => !live.Contains(id)).ToList()) _seen.Remove(gone);
        }
        return found;
    }

    /// <summary>A ToolHelp image name ("steam.exe") in Process.ProcessName's form ("steam"), which the deny-list and every
    /// store's process names use.</summary>
    internal static string ProcessNameOf(string imageFile) =>
        imageFile.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? imageFile[..^4] : imageFile;

    private bool MatchesLaunchedIdentity(GameEntry game)
    {
        if (!_launched.TryGetValue(game.Id, out var launched)) return false;
        try
        {
            using var process = Process.GetProcessById(launched.ProcessId);
            if (MatchesIdentity(game, process, launched)) return true;
        }
        catch { /* pid reuse, exit, or denied inspection falls through to a scan */ }

        _launched.TryRemove(game.Id, out _);
        LogBindingDropped(game, launched, null);
        return false;
    }

    /// <summary>
    /// The game's processes now: the process verified for it, everything of its own in its folder, and what those started
    /// (a launcher that hands off, or one that stays while its game runs). Only the tables the run-state poll already takes:
    /// nothing more of the game is opened.
    /// </summary>
    internal IReadOnlyList<int> TreeOf(GameEntry game)
    {
        var roots = new List<int>();
        if (_launched.TryGetValue(game.Id, out var bound)) roots.Add(bound.ProcessId);
        if (CanInspect(game))
            roots.AddRange(_snapshot().Where(seen => IsEligibleExecutableForStop(game, seen.Name, seen.ExecutablePath)).Select(seen => seen.ProcessId));
        return GameTree(roots, Helpers.BackgroundTrim.ProcessTable(), Environment.ProcessId);
    }

    /// <summary>
    /// <paramref name="roots"/> and their descendants in the table, leaving out Exo, stores, overlays and anti-cheat, and
    /// what those started. A parent's id can be reused after it exits, which at worst adds a process that presents nothing.
    /// </summary>
    internal static IReadOnlyList<int> GameTree(IReadOnlyList<int> roots, IReadOnlyList<(int Pid, int Parent, string Name)> table, int self)
    {
        var names = new Dictionary<int, string>();
        foreach (var (pid, _, name) in table) names[pid] = name;
        var pairs = table.Select(row => (row.Pid, row.Parent)).ToArray();
        var tree = new List<int>();
        foreach (var root in roots.Distinct())
        {
            if (!names.ContainsKey(root)) continue;
            tree.Add(root);
            tree.AddRange(Helpers.BackgroundTrim.Descendants(root, pairs, (child, _) =>
                child != self && names.TryGetValue(child, out var name) && !IsReservedProcessName(ProcessNameOf(name))));
        }
        return tree.Distinct().ToArray();
    }

    /// <summary>When the game's verified process started; null if none is bound or its start time could not be read.</summary>
    internal DateTimeOffset? StartedAtOf(string gameId) =>
        _launched.TryGetValue(gameId, out var identity) && identity.StartedUtcTicks > 0
            ? new DateTimeOffset(identity.StartedUtcTicks, TimeSpan.Zero)
            : null;

    public void ObserveLaunch(GameEntry game, int? processId)
    {
        if (processId is not int pid || pid <= 0)
        {
            LogLaunchRejected(game, null, null);
            return;
        }
        if (_readProcessObservation is { } readObservation)
        {
            var observed = readObservation(pid);
            if (observed is not { } seen || !TryReadEligibleIdentity(game, seen, out var seamIdentity))
            {
                LogLaunchRejected(game, pid, observed);
                return;
            }
            var seamWasBound = _launched.ContainsKey(game.Id);
            _launched[game.Id] = seamIdentity;
            _lastBound[game.Id] = seamIdentity;
            _lastBoundName[game.Id] = seen.Name;
            Report(game.Id, seamWasBound, new GameRunState(true, true));
            LogLaunchBound(game, seamIdentity, seen.Name);
            return;
        }
        if (!TryReadEligibleIdentity(game, pid, out var identity))
        {
            LogLaunchRejected(game, pid, null);
            return;
        }
        var wasBound = _launched.ContainsKey(game.Id);
        _launched[game.Id] = identity;
        _lastBound[game.Id] = identity;
        Report(game.Id, wasBound, new GameRunState(true, true));
        LogLaunchBound(game, identity, null);
    }

    public async Task<GameStopResult> StopAsync(GameEntry game, CancellationToken cancellationToken = default)
    {
        var candidates = FindCandidates(game);
        if (candidates.Count == 0)
        {
            LogStopNothingRunning(game);
            return new GameStopResult(false, "Exo could not find this game running.", NothingRunning: true);
        }

        // The close request is graceful first. This reaches windows which do not
        // expose a MainWindowHandle without touching children or store clients.
        // A game gets 20 s to quit: it saves and signs out of its servers as it
        // goes, and one stopped sooner or closed by a hidden window of its own
        // looks crashed to it (Call of Duty then offers safe mode, which resets
        // its settings, at the next start).
        // Its main window first, as its own close button; every window of it only if it is still running 8 s on.
        ProcessHelper.RequestCloseProcesses(candidates.Select(candidate => candidate.ProcessId));
        DateTimeOffset? askAgain = DateTimeOffset.UtcNow + TimeSpan.FromSeconds(8);
        var graceDeadline = DateTimeOffset.UtcNow + TimeSpan.FromSeconds(20);
        while (DateTimeOffset.UtcNow < graceDeadline)
        {
            if (askAgain is { } again && DateTimeOffset.UtcNow >= again)
            {
                askAgain = null;
                ProcessHelper.RequestCloseProcesses(FindStillValid(game, candidates).Select(candidate => candidate.ProcessId), everyWindow: true);
            }
            cancellationToken.ThrowIfCancellationRequested();
            if (FindStillValid(game, candidates).Count == 0 && FindCandidates(game).Count == 0)
            {
                if (_launched.TryRemove(game.Id, out var stoppedBound))
                    LogBindingDropped(game, stoppedBound, "stop closed");
                Report(game.Id, wasBound: true, default);
                return new GameStopResult(true, "Game closed.");
            }
            await Task.Delay(150, cancellationToken).ConfigureAwait(false);
        }

        // Force-stop verified identities and their non-reserved helpers.
        // Never expand Kill to an unfiltered process tree — that bypasses the
        // deny-list for Easy Anti-Cheat / BattlEye / Vanguard children.
        var stubborn = FindStillValid(game, candidates);
        foreach (var candidate in stubborn)
        {
            try
            {
                using var process = Process.GetProcessById(candidate.ProcessId);
                if (!MatchesIdentity(game, process, candidate)) continue;
                if (IsReservedProcessName(process.ProcessName)) continue;
                if (candidate.SteamTracked) ProcessTermination.Kill(process, entireProcessTree: false);
                else ProcessHelper.KillVerifiedGameTree(process, IsReservedProcessName, game.Path);
            }
            catch { /* process may have exited or rejected a non-elevated close */ }
        }

        // Rescan once more — a child may have re-parented; still only under install root.
        var remaining = FindCandidates(game);
        foreach (var candidate in remaining)
        {
            try
            {
                using var process = Process.GetProcessById(candidate.ProcessId);
                if (!MatchesIdentity(game, process, candidate)) continue;
                if (IsReservedProcessName(process.ProcessName)) continue;
                if (candidate.SteamTracked) ProcessTermination.Kill(process, entireProcessTree: false);
                else ProcessHelper.KillVerifiedGameTree(process, IsReservedProcessName, game.Path);
            }
            catch { /* */ }
        }

        var forceDeadline = DateTimeOffset.UtcNow + TimeSpan.FromSeconds(4);
        while (DateTimeOffset.UtcNow < forceDeadline)
        {
            cancellationToken.ThrowIfCancellationRequested();
            if (FindCandidates(game).Count == 0)
            {
                if (_launched.TryRemove(game.Id, out var stoppedBound))
                    LogBindingDropped(game, stoppedBound, "stop closed");
                Report(game.Id, wasBound: true, default);
                return new GameStopResult(true, "Game closed.");
            }
            await Task.Delay(150, cancellationToken).ConfigureAwait(false);
        }
        return new GameStopResult(false, "Could not close the game.");
    }

    private IReadOnlyList<ProcessIdentity> FindCandidates(GameEntry game)
    {
        if (!CanInspect(game)) return Array.Empty<ProcessIdentity>();

        var matches = new List<ProcessIdentity>();
        // Keep the identity observed during Exo's own launch, but treat it as
        // a hint only: PID reuse, a moved executable, or a changed install root
        // immediately invalidates it.
        if (_launched.TryGetValue(game.Id, out var launched))
        {
            try
            {
                using var process = Process.GetProcessById(launched.ProcessId);
                if (MatchesIdentity(game, process, launched))
                    matches.Add(launched);
                else
                {
                    _launched.TryRemove(game.Id, out _);
                    LogBindingDropped(game, launched, null);
                }
            }
            catch
            {
                _launched.TryRemove(game.Id, out _);
                LogBindingDropped(game, launched, null);
            }
        }
        foreach (var row in _readProcessRows())
        {
            if (row.Pid <= 4) continue;
            var name = ProcessSnapshot.StripExe(row.Name);
            if (IsReservedProcessName(name)) continue;
            if (matches.Any(match => match.ProcessId == row.Pid)) continue;
            if (_readProcessObservation is { } readObservation)
            {
                if (readObservation(row.Pid) is { } seen && TryReadEligibleIdentity(game, seen, out var seamIdentity))
                    matches.Add(seamIdentity);
                continue;
            }
            try
            {
                using var process = Process.GetProcessById(row.Pid);
                if (TryReadEligibleIdentity(game, process, out var identity, byId: true))
                    matches.Add(identity);
            }
            catch { /* process exited or module inspection was denied */ }
        }
        return matches;
    }

    private IReadOnlyList<ProcessIdentity> FindStillValid(
        GameEntry game,
        IReadOnlyList<ProcessIdentity> identities) =>
        identities.Where(identity =>
        {
            try
            {
                using var process = Process.GetProcessById(identity.ProcessId);
                return MatchesIdentity(game, process, identity);
            }
            catch { return false; }
        }).ToArray();

    private static bool CanInspect(GameEntry game) =>
        SupportsGameProcessControl(game.Store) &&
        game.Installed &&
        !string.Equals(game.Id, "local:add", StringComparison.OrdinalIgnoreCase) &&
        !string.IsNullOrWhiteSpace(game.Path) &&
        Directory.Exists(game.Path) &&
        (game.Store != StoreKind.Local || LocalAdapter.IsSafePortableRegistrationRoot(game.Path)) &&
        // League's persistent client is not an in-game session. The explicit
        // process-name allow-list below makes Stop appear only after a match has
        // actually launched.
        !(game.Store == StoreKind.Riot && string.IsNullOrWhiteSpace(game.LaunchTarget));

    private bool TryReadEligibleIdentity(GameEntry game, int processId, out ProcessIdentity identity)
    {
        identity = default;
        try
        {
            using var process = Process.GetProcessById(processId);
            return TryReadEligibleIdentity(game, process, out identity, byId: true);
        }
        catch { return false; }
    }

    /// <param name="byId">
    /// The process came from <see cref="Process.GetProcessById(int)"/>, whose
    /// ProcessName walks the whole process table; its name is read from the
    /// image instead. One from <see cref="Process.GetProcesses()"/> already
    /// carries its name.
    /// </param>
    private bool TryReadEligibleIdentity(GameEntry game, Process process, out ProcessIdentity identity, bool byId = false)
    {
        identity = default;
        try
        {
            if (!CanInspect(game) || process.HasExited)
                return false;
        }
        catch { return false; }

        var name = byId ? ProcessHelper.TryReadProcessName(process.Id) : process.ProcessName;
        if (name is null) return false;
        if (IsReservedProcessName(name)) return false;
        return TryReadEligibleIdentity(game, new ProcessObservation(process.Id, name,
            _readExecutablePath(process), TryReadStartUtcTicks(process)), out identity);
    }

    private bool TryReadEligibleIdentity(GameEntry game, ProcessObservation observation, out ProcessIdentity identity)
    {
        identity = default;
        var name = observation.Name;
        if (IsReservedProcessName(name)) return false;
        var executable = observation.ExecutablePath;
        var startedTicks = observation.StartedUtcTicks;
        // Some Steam games unpack a protected runtime outside their original
        // install folder (for example Ubisoft's per-user Rainbow Six runtime).
        // Steam's exact app/PID/start-time handoff proves this association;
        // preserve the real image path for subsequent identity checks.
        var steamTracked = !IsEligibleExecutableForStop(game, name, executable);
        if (steamTracked)
        {
            var installedImage = _steamProcesses.Resolve(game, observation.ProcessId, name, startedTicks);
            if (installedImage is null) return false;
            executable = string.IsNullOrWhiteSpace(executable) ? installedImage : executable;
        }

        // IsEligibleExecutableForStop rejects null/empty paths above; keep the
        // invariant explicit for nullable flow analysis and future callers.
        if (string.IsNullOrWhiteSpace(executable))
            return false;

        // StartTime is often access-denied for elevated/protected game processes.
        // Never drop a valid image path just because start-time is unreadable —
        // that used to make Stop/canStop miss live sessions entirely.
        identity = new ProcessIdentity(observation.ProcessId, startedTicks, Path.GetFullPath(executable), steamTracked);
        return true;
    }

    private void LogOnce(string gameId, string reasonKey, string message)
    {
        lock (_logGate)
        {
            if (!_loggedDiagnostics.TryGetValue(gameId, out var seen))
                _loggedDiagnostics[gameId] = seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            if (!seen.Add(reasonKey)) return;
        }
        AppLog.Info(message);
    }

    private void ResetDiagnosticDedup(string gameId)
    {
        lock (_logGate) _loggedDiagnostics.Remove(gameId);
    }

    private static string DiagnosticValue(string? value) =>
        string.IsNullOrWhiteSpace(value) ? "none" : value.Replace('\r', ' ').Replace('\n', ' ');

    private DiagnosticProcess MeasureDiagnosticProcess(int pid)
    {
        try
        {
            using var process = Process.GetProcessById(pid);
            var exited = false;
            string? exitedError = null;
            try { exited = process.HasExited; }
            catch (Exception ex) { exitedError = ex.GetType().Name; }
            string? name = null;
            try { name = ProcessHelper.TryReadProcessName(pid); } catch { }
            var path = ProcessHelper.TryGetExecutablePath(pid);
            long ticks = 0;
            var startRead = false;
            try { ticks = process.StartTime.ToUniversalTime().Ticks; startRead = true; } catch { }
            return new DiagnosticProcess(pid, name, path, ticks, startRead, null, exited, exitedError);
        }
        catch (Exception ex)
        {
            return new DiagnosticProcess(pid, OpenErrorType: ex.GetType().Name);
        }
    }

    private DiagnosticProcess GetDiagnosticProcess(int pid) =>
        _readDiagnosticProcess is { } read ? read(pid) : MeasureDiagnosticProcess(pid);

    private string? DiagnosticRule(GameEntry game, DiagnosticProcess diagnosis)
    {
        if (diagnosis.OpenErrorType is not null) return "process gone";
        if (diagnosis.HasExitedErrorType is not null) return "HasExited threw " + diagnosis.HasExitedErrorType;
        if (diagnosis.HasExitedAnswer) return "HasExited true";
        if (!CanInspect(game)) return "not inspectable";
        if (diagnosis.Name is null) return "process gone";
        if (IsReservedProcessName(diagnosis.Name)) return "reserved name";
        if (diagnosis.PathErrorType is not null) return "path unreadable";
        var path = diagnosis.ExecutablePath;
        string? failure = null;
        if (string.IsNullOrWhiteSpace(path)) failure = "path unreadable";
        else if (!SupportsGameProcessControl(game.Store)) failure = "not inspectable";
        if (failure is null && game.Store == StoreKind.Local)
        {
            if (string.IsNullOrWhiteSpace(game.LaunchTarget)) failure = "Local target mismatch";
            else
            {
                try
                {
                    if (!string.Equals(Path.GetFullPath(path!), Path.GetFullPath(game.LaunchTarget), StringComparison.OrdinalIgnoreCase))
                        failure = "Local target mismatch";
                }
                catch { failure = "Local target mismatch"; }
            }
        }
        if (failure is null && game.Store == StoreKind.Riot)
        {
            var allowed = RiotAdapter.GameProcessNames(game.LaunchTarget!);
            if (allowed.Length == 0 || !allowed.Contains(diagnosis.Name, StringComparer.OrdinalIgnoreCase))
                failure = "Riot allow-list";
        }
        if (failure is null && !ProcessHelper.IsPathUnderRoot(path!, game.Path!)) failure = "path not under the game's folder";
        if (failure is null && ProcessHelper.IsInHelperFolder(path!, game.Path!)) failure = "helper folder";
        if (failure is null) return null;
        var installed = _steamProcesses.Resolve(game, diagnosis.ProcessId, diagnosis.Name, diagnosis.StartedUtcTicks);
        if (installed is not null) return null;
        if (failure == "path not under the game's folder" && game.Store == StoreKind.Steam) return "Steam log miss";
        return failure;
    }

    private void LogLaunchBound(GameEntry game, ProcessIdentity identity, string? knownName)
    {
        var diagnosis = GetDiagnosticProcess(identity.ProcessId);
        var name = !string.IsNullOrWhiteSpace(knownName) ? knownName : diagnosis.Name;
        if (string.IsNullOrWhiteSpace(name)) name = Path.GetFileNameWithoutExtension(identity.ExecutablePath);
        if (!string.IsNullOrWhiteSpace(name)) _lastBoundName[game.Id] = name;
        var startRead = diagnosis.StartTimeRead || identity.StartedUtcTicks != 0;
        var ticks = identity.StartedUtcTicks != 0 ? identity.StartedUtcTicks.ToString() : (diagnosis.StartedUtcTicks != 0 ? diagnosis.StartedUtcTicks.ToString() : "none");
        LogOnce(game.Id, "launch-bound",
            $"Launch bind: gameId={game.Id}; pid={identity.ProcessId}; name=\"{DiagnosticValue(name)}\"; path=\"{DiagnosticValue(identity.ExecutablePath)}\"; startTimeRead={(startRead ? "true" : "false")}; startTicks={ticks}; eligible=true; rule=ok");
    }

    private void LogLaunchRejected(GameEntry game, int? pid, ProcessObservation? observation)
    {
        var diagnosis = observation is { } observed
            ? new DiagnosticProcess(observed.ProcessId, observed.Name, observed.ExecutablePath, observed.StartedUtcTicks, observed.StartedUtcTicks != 0)
            : (pid is int id && id > 0 ? GetDiagnosticProcess(id) : new DiagnosticProcess(pid ?? 0, OpenErrorType: "process gone"));
        var rule = DiagnosticRule(game, diagnosis) ?? "process gone";
        var startRead = diagnosis.StartTimeRead || diagnosis.StartedUtcTicks != 0;
        var ticks = diagnosis.StartedUtcTicks != 0 ? diagnosis.StartedUtcTicks.ToString() : "none";
        LogOnce(game.Id, rule,
            $"Launch bind: gameId={game.Id}; pid={(pid is > 0 ? pid.Value.ToString() : "none")}; name=\"{DiagnosticValue(diagnosis.Name)}\"; path=\"{DiagnosticValue(diagnosis.ExecutablePath)}\"; startTimeRead={(startRead ? "true" : "false")}; startTicks={ticks}; eligible=false; rule={rule}");
    }

    private void LogBindingDropped(GameEntry game, ProcessIdentity expected, string? forcedReason)
    {
        var diagnosis = forcedReason is null
            ? GetDiagnosticProcess(expected.ProcessId)
            : new DiagnosticProcess(expected.ProcessId, null, null, 0, false, null, false, null, null);
        string reason;
        string hasExited;
        string? actualPath = null;
        string? actualTicks = null;
        if (forcedReason is not null)
        {
            reason = forcedReason;
            hasExited = "not checked";
        }
        else if (diagnosis.OpenErrorType is not null)
        {
            reason = "process gone";
            hasExited = "not readable (" + diagnosis.OpenErrorType + ")";
        }
        else
        {
            hasExited = diagnosis.HasExitedErrorType is not null
                ? "threw " + diagnosis.HasExitedErrorType
                : (diagnosis.HasExitedAnswer ? "true" : "false");
            actualPath = diagnosis.ExecutablePath;
            actualTicks = diagnosis.StartedUtcTicks != 0 ? diagnosis.StartedUtcTicks.ToString() : "none";
            var rule = DiagnosticRule(game, diagnosis);
            if (rule is not null) reason = rule;
            else if (!string.Equals(actualPath, expected.ExecutablePath, StringComparison.OrdinalIgnoreCase)) reason = "path mismatch";
            else if (expected.StartedUtcTicks != 0 && diagnosis.StartedUtcTicks != 0 &&
                     diagnosis.StartedUtcTicks != expected.StartedUtcTicks) reason = "start ticks mismatch";
            else if (diagnosis.Name is null) reason = "process gone";
            else reason = "identity changed";
        }
        LogOnce(game.Id, "drop:" + reason,
            $"Binding dropped: gameId={game.Id}; pid={expected.ProcessId}; reason={reason}; hasExited={hasExited}; expectedStartTicks={expected.StartedUtcTicks}; actualStartTicks={actualTicks ?? "none"}; expectedPath=\"{DiagnosticValue(expected.ExecutablePath)}\"; actualPath=\"{DiagnosticValue(actualPath)}\";");
    }

    private void LogObservationRejected(GameEntry game, ProcessObservation observation)
    {
        if (string.IsNullOrWhiteSpace(game.Path) || observation.FullPath is null ||
            !ProcessHelper.IsPathUnderRoot(observation.FullPath, game.Path))
            return;
        var diagnosis = new DiagnosticProcess(observation.ProcessId, observation.Name, observation.ExecutablePath,
            observation.StartedUtcTicks, observation.StartedUtcTicks != 0);
        var rule = DiagnosticRule(game, diagnosis);
        if (rule is null) return;
        LogOnce(game.Id, rule,
            $"Process rejected: gameId={game.Id}; pid={observation.ProcessId}; name=\"{DiagnosticValue(observation.Name)}\"; path=\"{DiagnosticValue(observation.ExecutablePath)}\"; rule={rule}");
    }

    private void LogStopNothingRunning(GameEntry game)
    {
        IReadOnlyList<ProcessRow> rows;
        try { rows = _readProcessRows(); }
        catch (Exception ex)
        {
            LogOnce(game.Id, "stop-nothing",
                $"Stop nothing running: gameId={game.Id}; snapshotRows=0; underPath=0; unreadable=0; firstUnreadableException={ex.GetType().Name}; processes=[]");
            return;
        }
        var underPath = 0;
        var unreadable = 0;
        string? firstUnreadable = null;
        var entries = new List<string>();
        foreach (var row in rows)
        {
            if (row.Pid <= 4) continue;
            var rowName = ProcessSnapshot.StripExe(row.Name);
            var diagnosis = GetDiagnosticProcess(row.Pid);
            if (diagnosis.OpenErrorType is not null)
            {
                unreadable++;
                firstUnreadable ??= diagnosis.OpenErrorType;
                continue;
            }
            if (diagnosis.PathErrorType is not null || string.IsNullOrWhiteSpace(diagnosis.ExecutablePath))
            {
                unreadable++;
                firstUnreadable ??= diagnosis.PathErrorType ?? "path unreadable";
                continue;
            }
            if (string.IsNullOrWhiteSpace(game.Path) || !ProcessHelper.IsPathUnderRoot(diagnosis.ExecutablePath, game.Path))
                continue;
            underPath++;
            if (entries.Count < 8)
            {
                var name = diagnosis.Name ?? rowName;
                var rule = DiagnosticRule(game, diagnosis) ?? "accepted";
                entries.Add($"pid={row.Pid} name=\"{DiagnosticValue(name)}\" rule={rule}");
            }
        }
        LogOnce(game.Id, "stop-nothing",
            $"Stop nothing running: gameId={game.Id}; snapshotRows={rows.Count}; underPath={underPath}; unreadable={unreadable}; firstUnreadableException={firstUnreadable ?? "none"}; processes=[{string.Join("; ", entries)}]");
    }

    private void LogStateFlip(string gameId, bool wasBound, GameRunState state)
    {
        var identity = _launched.TryGetValue(gameId, out var bound)
            ? bound
            : (_lastBound.TryGetValue(gameId, out var last) ? last : default);
        var hasIdentity = identity.ProcessId > 0;
        string? name = null;
        if (hasIdentity)
        {
            name = _lastBoundName.TryGetValue(gameId, out var knownName)
                ? knownName
                : (ProcessHelper.TryReadProcessName(identity.ProcessId) ?? Path.GetFileNameWithoutExtension(identity.ExecutablePath));
        }
        LogOnce(gameId, $"flip:{wasBound}->{state.IsRunning}",
            $"State flip: gameId={gameId}; old={(wasBound ? "true" : "false")}; new={(state.IsRunning ? "true" : "false")}; pid={(hasIdentity ? identity.ProcessId.ToString() : "none")}; name=\"{DiagnosticValue(name)}\"; path=\"{DiagnosticValue(hasIdentity ? identity.ExecutablePath : null)}\";");
    }

    internal (int ProcessId, string Name, string Path, long StartedUtcTicks)? BoundProcessInfo(string gameId)
    {
        if (!_launched.TryGetValue(gameId, out var identity)) return null;
        var name = _lastBoundName.TryGetValue(gameId, out var knownName)
            ? knownName
            : (ProcessHelper.TryReadProcessName(identity.ProcessId) ?? Path.GetFileNameWithoutExtension(identity.ExecutablePath));
        return (identity.ProcessId, name, identity.ExecutablePath, identity.StartedUtcTicks);
    }

    private static long TryReadStartUtcTicks(Process process)
    {
        try { return process.StartTime.ToUniversalTime().Ticks; }
        catch { return 0; }
    }

    private bool MatchesIdentity(GameEntry game, Process process, ProcessIdentity expected)
    {
        try
        {
            if (process.HasExited || process.Id != expected.ProcessId) return false;
        }
        catch { return false; }
        // Every caller opened the process by id.
        if (!TryReadEligibleIdentity(game, process, out var actual, byId: true)) return false;
        if (!string.Equals(actual.ExecutablePath, expected.ExecutablePath, StringComparison.OrdinalIgnoreCase))
            return false;
        // When either side could not read start-time, path + PID is enough —
        // refusing on 0 vs real ticks left Stop unable to force-close live games.
        if (expected.StartedUtcTicks == 0 || actual.StartedUtcTicks == 0)
            return true;
        return actual.StartedUtcTicks == expected.StartedUtcTicks;
    }

    private readonly record struct ProcessIdentity(int ProcessId, long StartedUtcTicks, string ExecutablePath, bool SteamTracked);
}

internal readonly record struct GameRunState(bool IsRunning, bool CanStop);
/// <param name="NothingRunning">No process of the game was found, so nothing was left to close.</param>
internal readonly record struct GameStopResult(bool Ok, string Message, bool NothingRunning = false);
