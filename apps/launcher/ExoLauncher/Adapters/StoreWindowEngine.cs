using ExoLauncher.Models;

namespace ExoLauncher.Adapters;

/// <summary>
/// What the hider does to a window, over the seam (<see cref="IStoreWindows"/>, <see cref="IStoreProcesses"/>): a window
/// belongs to a store client by its program's path (<see cref="StoreClientIdentity"/>), its kind is chosen by
/// <see cref="StoreWindowRules"/>, a prompt is never hidden, and the style a shell had is put back exactly. Everything the
/// real hider does to a window goes through here, so it has tests that use a fake window source.
/// </summary>
internal sealed class StoreWindowEngine(
    IStoreWindows windows,
    IStoreProcesses processes,
    Func<string, StoreKind?> storeOfName,
    Func<StoreKind, string, bool> belongsToStore,
    Func<StoreKind, bool> isQuiet,
    Func<StoreKind, bool> isSuspended,
    Action<string> log,
    Func<long>? tickMs = null,
    Func<IReadOnlyList<StoreWindowEngine.HiddenWindow>, bool, bool>? journal = null)
{
    internal readonly record struct HiddenWindow(long Handle, int ProcessId, long ExStyle);

    private const long ProgramCacheMs = 5000;

    private sealed record Hidden(long OriginalExStyle, StoreWindowKind Kind, int ProcessId, bool Styled = false);

    private readonly object _gate = new();
    private readonly Func<long> _tick = tickMs ?? (() => Environment.TickCount64);
    private readonly Dictionary<nint, Hidden> _hidden = [];
    private readonly Dictionary<nint, HiddenWindow> _unrestored = [];
    private List<HiddenWindow> _journaled = [];
    private readonly HashSet<nint> _brought = [];
    private readonly HashSet<(StoreKind Store, string Class, StoreWindowKind Kind)> _classesSeen = [];
    private readonly HashSet<string> _unreadable = new(StringComparer.OrdinalIgnoreCase);
    private readonly Dictionary<int, (long Until, string? Name, StoreKind? Store)> _programs = [];

    private static readonly string[] AntiCheatPrefixes = ["EasyAntiCheat", "BEService", "BattlEye", "start_protected_game"];

    /// <summary>
    /// Anti-cheat and Riot's games are never touched, whatever folder they sit in (the lists the close paths already use:
    /// <see cref="StoreClientActivity.AntiCheatProcessNames"/>, <c>RiotCli.IsProtectedProcess</c>).
    /// </summary>
    internal static bool IsExcludedProgram(string name) =>
        Cli.RiotCli.IsProtectedProcess(name) ||
        StoreClientActivity.AntiCheatProcessNames.Contains(name, StringComparer.OrdinalIgnoreCase) ||
        AntiCheatPrefixes.Any(prefix => name.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) ||
        StoreClientActivity.HostedGameProcessNames(StoreKind.Riot).Contains(name, StringComparer.OrdinalIgnoreCase);

    private (string? Name, StoreKind? Store) Program(int processId)
    {
        var now = _tick();
        lock (_gate)
            if (_programs.TryGetValue(processId, out var cached) && now < cached.Until) return (cached.Name, cached.Store);
        var name = processes.NameOf(processId);
        StoreKind? store = null;
        if (name is not null && !IsExcludedProgram(name) && storeOfName(name) is { } candidate)
        {
            var path = processes.PathOf(processId);
            if (path is null)
            {
                lock (_gate)
                    if (_unreadable.Add(name))
                        log($"Store windows: the program path of {name} cannot be read, so it is left alone.");
            }
            else if (belongsToStore(candidate, path)) store = candidate;
        }
        lock (_gate) _programs[processId] = (now + ProgramCacheMs, name, store);
        return (name, store);
    }

    /// <summary>The program's name, kept for a few seconds: the hook sees every window any program makes.</summary>
    internal string? NameOf(int processId) => Program(processId).Name;

    /// <summary>The store whose client this process is (by path), or null.</summary>
    internal StoreKind? StoreOf(int processId) => Program(processId).Store;

    internal bool IsHidden(nint handle)
    {
        lock (_gate) return _hidden.ContainsKey(handle);
    }

    internal int Claim(IReadOnlySet<int> processIds)
    {
        var taken = 0;
        foreach (var window in windows.Enumerate(processIds))
        {
            if (window.Visible || string.IsNullOrWhiteSpace(window.Title)) continue;
            if (StoreOf(window.ProcessId) is not { } store) continue;
            lock (_gate)
            {
                if (_hidden.ContainsKey(window.Handle)) continue;
                if (windows.Read(window.Handle) is not { } fresh) continue;
                if (fresh.ProcessId != window.ProcessId || fresh.Visible || string.IsNullOrWhiteSpace(fresh.Title)) continue;
                if (StoreOf(fresh.ProcessId) is not { } stillStore || stillStore != store) continue;
                if (!isQuiet(store) || isSuspended(store)) continue;
                if (StoreWindowRules.Classify(fresh) != StoreWindowKind.Shell) continue;
                Hide(fresh, StoreWindowKind.Shell);
                taken++;
            }
        }
        return taken;
    }

    /// <summary>One sweep: every window of these processes, each decided on its own.</summary>
    internal void Sweep(IReadOnlySet<int> processIds)
    {
        var all = windows.Enumerate(processIds);
        foreach (var window in all) Handle(window);
        Forget(all);
    }

    internal void Handle(nint handle)
    {
        if (windows.Read(handle) is { } window) Handle(window);
    }

    internal void Handle(StoreWindow window)
    {
        if (StoreOf(window.ProcessId) is not { } store) return;
        var kind = StoreWindowRules.Classify(window);
        lock (_gate)
        {
            if (_classesSeen.Add((store, window.ClassName, kind)))
                log($"Store windows: {store} window class \"{window.ClassName}\" is a {kind}.");
            switch (kind)
            {
                case StoreWindowKind.Prompt:
                    ShowPrompt(window, store);
                    break;
                case StoreWindowKind.Shell or StoreWindowKind.Toast:
                    if (window.Visible && isQuiet(store) && !isSuspended(store)) Hide(window, kind);
                    break;
            }
        }
    }

    private void Hide(StoreWindow window, StoreWindowKind kind)
    {
        if (!_hidden.TryGetValue(window.Handle, out var entry))
        {
            var original = _unrestored.Remove(window.Handle, out var left) && left.ProcessId == window.ProcessId ? left.ExStyle : window.ExStyle;
            _hidden[window.Handle] = entry = new Hidden(original, kind, window.ProcessId, Styled: kind != StoreWindowKind.Shell);
        }
        else if (kind == StoreWindowKind.Shell && entry.Kind != StoreWindowKind.Shell)
        {
            var restyled = (window.ExStyle & StoreWindowRules.WsExToolWindow) == 0;
            _hidden[window.Handle] = entry = entry with
            {
                Kind = kind,
                Styled = false,
                OriginalExStyle = restyled ? window.ExStyle
                    : (entry.OriginalExStyle & ~(StoreWindowRules.WsExToolWindow | StoreWindowRules.WsExNoActivate)) | StoreWindowRules.WsExAppWindow,
            };
        }
        if (!entry.Styled && Journal(durable: true, force: true)) _hidden[window.Handle] = entry = entry with { Styled = true };
        // Off the taskbar (tray overflow only); the style it had is kept to put back.
        if (entry.Styled) windows.SetExStyle(window.Handle, (window.ExStyle | StoreWindowRules.WsExToolWindow) & ~StoreWindowRules.WsExAppWindow);
        windows.Hide(window.Handle);
    }

    /// <summary>A prompt is never hidden. One an older pass hid comes back with its own style; once per window it is brought forward.</summary>
    private void ShowPrompt(StoreWindow window, StoreKind store)
    {
        if (_hidden.Remove(window.Handle, out var was))
        {
            PutBack(window.Handle, was.ProcessId, BackStyle(was, StoreWindowKind.Prompt, window));
            Journal();
            windows.Show(window.Handle);
            _brought.Add(window.Handle);
            windows.BringToFront(window.Handle);
            return;
        }
        if (window.Visible && isQuiet(store) && _brought.Add(window.Handle))
            windows.BringToFront(window.Handle);
    }

    /// <summary>Windows that no longer exist are dropped from what the engine remembers.</summary>
    private void Forget(IReadOnlyList<StoreWindow> seen)
    {
        lock (_gate)
        {
            if (_hidden.Count == 0 && _brought.Count == 0 && _unrestored.Count == 0) return;
            var present = seen.Select(window => window.Handle).ToHashSet();
            var gone = _hidden.Keys.Concat(_unrestored.Keys).Where(h => !present.Contains(h) && windows.Read(h) is null).ToArray();
            foreach (var handle in gone)
            {
                _hidden.Remove(handle);
                _unrestored.Remove(handle);
            }
            if (gone.Length > 0) Journal();
            _brought.RemoveWhere(h => !present.Contains(h) && windows.Read(h) is null);
        }
    }

    /// <summary>
    /// Put a client's windows back (Settings, Open): its main window and what Exo hid come back with their own style;
    /// notifications stay hidden, and a small window the client never showed (Riot's tray window) is not opened.
    /// <paramref name="trusted"/>: the caller already knows these processes are the client (it matched them to the
    /// install it opened), so their program path is not asked again.
    /// </summary>
    internal void Reveal(IReadOnlySet<int> processIds, bool trusted = false)
    {
        foreach (var window in windows.Enumerate(processIds))
        {
            if (!trusted && StoreOf(window.ProcessId) is null) continue;
            var kind = StoreWindowRules.Classify(window);
            if (kind is StoreWindowKind.Toast or StoreWindowKind.Other) continue;
            if (string.IsNullOrWhiteSpace(window.Title)) continue; // untitled surfaces are the client's helpers: blank taskbar entries
            lock (_gate)
            {
                long? recorded = _hidden.Remove(window.Handle, out var was) ? BackStyle(was, kind, window)
                    : _unrestored.Remove(window.Handle, out var left) ? left.ExStyle : null;
                if (kind == StoreWindowKind.Prompt && recorded is null && !window.Visible) continue;
                var style = recorded
                    ?? (kind == StoreWindowKind.Shell ? (window.ExStyle & ~StoreWindowRules.WsExToolWindow) | StoreWindowRules.WsExAppWindow : window.ExStyle);
                if (recorded is { } back)
                {
                    PutBack(window.Handle, window.ProcessId, back);
                    Journal();
                }
                else windows.SetExStyle(window.Handle, style);
                windows.Show(window.Handle);
                windows.BringToFront(window.Handle);
            }
        }
    }

    /// <summary>Every window Exo hid gets its own style back, without changing whether it is visible.</summary>
    internal void RestoreTrackedStyles()
    {
        lock (_gate)
        {
            foreach (var (handle, was) in _hidden.ToArray())
            {
                try
                {
                    if (windows.Read(handle) is { } now) PutBack(handle, was.ProcessId, BackStyle(was, StoreWindowRules.Classify(now), now));
                }
                finally { _hidden.Remove(handle); }
            }
            Journal();
        }
    }

    internal int Recover(IEnumerable<HiddenWindow> left)
    {
        var restored = 0;
        lock (_gate)
        {
            foreach (var entry in left)
            {
                var handle = (nint)entry.Handle;
                if (_hidden.ContainsKey(handle) || (entry.ExStyle & StoreWindowRules.WsExToolWindow) != 0) continue;
                if (windows.Read(handle) is not { } window || window.ProcessId != entry.ProcessId
                    || (window.ExStyle & StoreWindowRules.WsExToolWindow) == 0) continue;
                if (PutBack(handle, entry.ProcessId, entry.ExStyle)) restored++;
            }
            Journal(force: true);
        }
        return restored;
    }

    private static long BackStyle(Hidden was, StoreWindowKind now, StoreWindow window) =>
        was.Kind == StoreWindowKind.Toast && now != StoreWindowKind.Toast
            ? (window.ExStyle & ~(StoreWindowRules.WsExToolWindow | StoreWindowRules.WsExNoActivate)) | StoreWindowRules.WsExAppWindow
            : was.OriginalExStyle;

    private bool PutBack(nint handle, int processId, long exStyle)
    {
        windows.SetExStyle(handle, exStyle);
        var now = windows.Read(handle);
        if (now is null || now.Value.ExStyle == exStyle)
        {
            _unrestored.Remove(handle);
            return now is not null;
        }
        _unrestored[handle] = new HiddenWindow(handle, processId, exStyle);
        return false;
    }

    private bool Journal(bool durable = false, bool force = false)
    {
        if (journal is null) return true;
        List<HiddenWindow> shells =
        [
            .. _hidden.Where(e => e.Value.Kind == StoreWindowKind.Shell)
                .Select(e => new HiddenWindow(e.Key, e.Value.ProcessId, e.Value.OriginalExStyle)),
            .. _unrestored.Values,
        ];
        if (!force && shells.SequenceEqual(_journaled)) return true;
        _journaled = shells;
        return journal(shells, durable);
    }

    /// <summary>A prompt of this client is on screen: a launch waiting on the client needs the player.</summary>
    internal bool PromptVisible(StoreKind store, IReadOnlySet<int> processIds) =>
        windows.Enumerate(processIds).Any(window => window.Visible && StoreOf(window.ProcessId) == store &&
                                                     StoreWindowRules.Classify(window) == StoreWindowKind.Prompt);

    /// <summary>The stores (of those asked about) whose main window is on screen now.</summary>
    internal HashSet<StoreKind> VisibleShells(IReadOnlySet<StoreKind> wanted, IReadOnlySet<int> processIds)
    {
        var visible = new HashSet<StoreKind>();
        foreach (var window in windows.Enumerate(processIds))
        {
            if (!window.Visible || string.IsNullOrWhiteSpace(window.Title)) continue;
            if (StoreOf(window.ProcessId) is { } store && wanted.Contains(store) &&
                StoreWindowRules.Classify(window) == StoreWindowKind.Shell)
                visible.Add(store);
        }
        return visible;
    }
}
