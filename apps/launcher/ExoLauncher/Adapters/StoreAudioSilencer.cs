using System.Runtime.InteropServices;
using ExoLauncher.Models;
using IAudioSessionControl = ExoLauncher.Helpers.CoreAudioInterop.IAudioSessionControl;
using IAudioSessionControl2 = ExoLauncher.Helpers.CoreAudioInterop.IAudioSessionControl2;
using IAudioSessionManager2 = ExoLauncher.Helpers.CoreAudioInterop.IAudioSessionManager2;
using IAudioSessionNotification = ExoLauncher.Helpers.CoreAudioInterop.IAudioSessionNotification;

namespace ExoLauncher.Adapters;

/// <summary>
/// Mutes only the vendor-client audio sessions Exo owns for an active operation.
/// It deliberately does not touch games, overlays, services, anti-cheat, or the
/// system-wide notification policy. Every session Exo changes is remembered and
/// restored when the operation ends, the store is surfaced, or Exo shuts down.
/// </summary>
internal sealed class StoreAudioSilencer : IDisposable
{
    internal static readonly TimeSpan ActiveSweepInterval = TimeSpan.FromMilliseconds(250);
    internal static readonly TimeSpan IdleSweepInterval = TimeSpan.FromSeconds(5);

    private static readonly IReadOnlyDictionary<StoreKind, string[]> s_processNames =
        new Dictionary<StoreKind, string[]>
        {
            [StoreKind.Steam] = ["steam", "steamwebhelper", "steamerrorreporter"],
            [StoreKind.Epic] = ["EpicGamesLauncher", "EpicWebHelper"],
            [StoreKind.Gog] = ["GalaxyClient", "GOG Galaxy Notifications"],
            [StoreKind.Riot] = ["Riot Client", "RiotClientUx", "RiotClientUxRender"],
            [StoreKind.Xbox] = ["XboxPcApp", "GamingApp"],
            [StoreKind.Ea] = ["EADesktop"],
            [StoreKind.Ubisoft] = ["UbisoftConnect", "upc", "UplayWebCore"],
            [StoreKind.BattleNet] = ["Battle.net"],
            [StoreKind.Amazon] = ["Amazon Games", "AmazonGames", "AmazonGamesUI"],
            [StoreKind.Rockstar] = ["Launcher", "LauncherPatcher"],
            [StoreKind.Itch] = ["itch"],
            [StoreKind.Minecraft] = ["MinecraftLauncher"],
            [StoreKind.Roblox] = ["RobloxPlayerLauncher"],
            [StoreKind.Paradox] = ["Paradox Launcher", "ParadoxLauncher"],
            [StoreKind.Wargaming] = ["wgc"],
        };

    private readonly Func<StoreKind, bool> _shouldMute;
    private readonly Func<List<IAudioSessionManager2>> _getActiveManagers;
    private readonly Func<IAudioSessionControl2, string> _readProcessName;
    private readonly Action<string> _logWarn;
    private readonly ManualResetEventSlim _wake = new(false);
    private readonly SessionCreatedNotification _sessionCreatedNotification;
    private readonly object _gate = new();
    private readonly HashSet<string> _exoMuted = new(StringComparer.Ordinal);
    private Thread? _thread;
    private CancellationTokenSource? _cts;
    private int _loggedAudioError;
    private bool _started;
    private bool _disposed;

    public StoreAudioSilencer(Func<StoreKind, bool> shouldMute)
        : this(shouldMute, null, null, null)
    {
    }

    internal StoreAudioSilencer(
        Func<StoreKind, bool> shouldMute,
        Func<List<IAudioSessionManager2>>? getActiveManagers,
        Func<IAudioSessionControl2, string>? readProcessName = null,
        Action<string>? logWarn = null)
    {
        _shouldMute = shouldMute ?? throw new ArgumentNullException(nameof(shouldMute));
        _getActiveManagers = getActiveManagers ?? GetActiveSessionManagers;
        _readProcessName = readProcessName ?? ProcessName;
        _logWarn = logWarn ?? AppLog.Warn;
        _sessionCreatedNotification = new SessionCreatedNotification(() =>
        {
            try { _wake.Set(); } catch { }
        });
    }

    public void Start()
    {
        lock (_gate)
        {
            if (_disposed) return;
            _started = true;
        }
    }

    private void EnsureWorkerStartedLocked()
    {
        if (_disposed || _thread is not null) return;
        _cts = new CancellationTokenSource();
        _thread = new Thread(Run)
        {
            IsBackground = true,
            Name = "exo-store-audio-guard",
        };
        _thread.SetApartmentState(ApartmentState.MTA);
        _thread.Start();
    }

    /// <summary>Request a prompt rescan after an operation/suspension change.</summary>
    public void Refresh()
    {
        try
        {
            lock (_gate)
            {
                if (_disposed) return;
                if (_started && _thread is null) EnsureWorkerStartedLocked();
            }
            _wake.Set();
        }
        catch (ObjectDisposedException) { /* shutdown raced the runtime timer */ }
        catch (Exception ex) { LogAudioErrorOnce("refresh worker", ex); }
    }

    public void Dispose()
    {
        Thread? thread;
        CancellationTokenSource? cts;
        lock (_gate)
        {
            if (_disposed) return;
            _disposed = true;
            thread = _thread;
            cts = _cts;
            _thread = null;
            _cts = null;
        }

        try { cts?.Cancel(); } catch { }
        try { _wake.Set(); } catch { }
        try { thread?.Join(2000); } catch { }
        try { cts?.Dispose(); } catch { }
        try { _wake.Dispose(); } catch { }
    }

    private void Run()
    {
        var initialized = false;
        var notificationManagers = new List<IAudioSessionManager2>();
        var nextEndpointRefresh = DateTimeOffset.MinValue;
        try
        {
            initialized = CoreAudioInterop.CoInitializeEx(IntPtr.Zero, CoreAudioInterop.CoinitMultithreaded) >= 0;
            // Enumerate first, then subscribe. Core Audio documents that the
            // callback only reports sessions created after registration.
            try { Sweep(); } catch (Exception ex) { LogAudioErrorOnce("initial sweep", ex); }
            while (!(_cts?.IsCancellationRequested ?? true))
            {
                HostIdleDiagnostics.RecordTick("StoreAudioSilencer.Loop");
                var allowedNames = ActiveProcessNames();
                var shouldEnumerate = ShouldEnumerateSessions(allowedNames.Count, _exoMuted.Count);
                if (shouldEnumerate)
                {
                    // Audio endpoint changes are not delivered through the session
                    // manager. Rebind all active render endpoints as recovery; new
                    // sessions on an already-bound endpoint use the immediate COM
                    // callback below.
                    if (DateTimeOffset.UtcNow >= nextEndpointRefresh)
                    {
                        try { RebindSessionNotifications(notificationManagers); }
                        catch (Exception ex) { LogAudioErrorOnce("rebind session notifications", ex); }
                        nextEndpointRefresh = DateTimeOffset.UtcNow + TimeSpan.FromSeconds(1);
                    }
                    try { Sweep(allowedNames); }
                    catch (Exception ex) { LogAudioErrorOnce("sweep", ex); }
                }
                try
                {
                    if (shouldEnumerate)
                        _wake.Wait(ActiveSweepInterval);
                    else
                        _wake.Wait(Timeout.Infinite);
                    _wake.Reset();
                }
                catch (ObjectDisposedException)
                {
                    break;
                }
            }
        }
        catch (Exception ex)
        {
            LogAudioErrorOnce("worker loop", ex);
        }
        finally
        {
            // This is the only path that restores a mute. It runs both when the
            // scope ends and when Exo exits, and only addresses keys Exo muted.
            try { RestoreAll(); } catch { /* best effort during shutdown */ }
            try { UnregisterSessionNotifications(notificationManagers); } catch { }
            if (initialized)
            {
                try { CoreAudioInterop.CoUninitialize(); } catch { }
            }
        }
    }

    private void LogAudioErrorOnce(string stage, Exception ex)
    {
        if (Interlocked.Exchange(ref _loggedAudioError, 1) != 0) return;
        _logWarn($"StoreAudioSilencer: {stage} failed (hr=0x{ex.HResult:X8}, {ex.GetType().Name}): {ex.Message}");
    }

    internal static bool ShouldEnumerateSessions(int activeProcessNameCount, int ownedMuteCount) =>
        activeProcessNameCount > 0 || ownedMuteCount > 0;

    private void Sweep() => Sweep(ActiveProcessNames());

    private void Sweep(HashSet<string> allowedNames)
    {
        // At idle there is nothing to mute or restore. Avoid constructing Core
        // Audio endpoint/session COM graphs until an Exo operation is active.
        if (!ShouldEnumerateSessions(allowedNames.Count, _exoMuted.Count)) return;
        var sessions = GetSessions();
        try
        {
            var live = new HashSet<string>(StringComparer.Ordinal);
            foreach (var session in sessions)
            {
                if (!TryGetSessionKey(session.Control, out var key)) continue;
                live.Add(key);

                var shouldMute = allowedNames.Contains(_readProcessName(session.Control));
                try
                {
                    if (shouldMute)
                    {
                        if (_exoMuted.Contains(key))
                        {
                            // Clients can replace/reset an endpoint session while
                            // retaining its instance id. Keep Exo-owned sessions
                            // silent for the whole scope instead of assuming the
                            // first SetMute call remains in force forever.
                            session.Volume.GetMute(out var stillMuted);
                            if (!stillMuted)
                                session.Volume.SetMute(true, ref CoreAudioInterop.EventContext);
                            continue;
                        }
                        session.Volume.GetMute(out var wasMuted);
                        if (wasMuted) continue; // Exo never claims ownership of someone else's mute.
                        session.Volume.SetMute(true, ref CoreAudioInterop.EventContext);
                        _exoMuted.Add(key);
                    }
                    else if (_exoMuted.Remove(key))
                    {
                        // The user opened/surfaced this store or Exo's operation ended.
                        session.Volume.SetMute(false, ref CoreAudioInterop.EventContext);
                    }
                }
                catch (Exception ex)
                {
                    LogAudioErrorOnce("session mute", ex);
                }
            }

            // A vanished session cannot be restored and no longer consumes an
            // audio resource. Remove its stale key without touching any PID.
            _exoMuted.RemoveWhere(key => !live.Contains(key));
        }
        finally
        {
            ReleaseSessions(sessions);
        }
    }

    private HashSet<string> ActiveProcessNames()
    {
        var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var (store, storeNames) in s_processNames)
        {
            try
            {
                if (!_shouldMute(store)) continue;
            }
            catch
            {
                continue;
            }
            names.UnionWith(storeNames);
        }
        return names;
    }

    private void RestoreAll()
    {
        if (_exoMuted.Count == 0) return;
        var sessions = GetSessions();
        try
        {
            foreach (var session in sessions)
            {
                if (!TryGetSessionKey(session.Control, out var key) || !_exoMuted.Contains(key)) continue;
                try { session.Volume.SetMute(false, ref CoreAudioInterop.EventContext); }
                catch (Exception ex) { LogAudioErrorOnce("restore mute", ex); }
            }
            _exoMuted.Clear();
        }
        finally
        {
            ReleaseSessions(sessions);
        }
    }

    private static string ProcessName(IAudioSessionControl2 control)
    {
        try
        {
            control.GetProcessId(out var pid);
            if (pid == 0) return string.Empty;
            return ProcessHelper.TryReadProcessName(unchecked((int)pid)) ?? string.Empty;
        }
        catch { return string.Empty; }
    }

    private static bool TryGetSessionKey(IAudioSessionControl2 control, out string key)
    {
        try
        {
            control.GetSessionInstanceIdentifier(out var id);
            key = string.IsNullOrWhiteSpace(id) ? string.Empty : id;
            return key.Length > 0;
        }
        catch
        {
            key = string.Empty;
            return false;
        }
    }

    private List<CoreAudioInterop.AudioSessionEntry> GetSessions()
    {
        var managers = _getActiveManagers();
        try
        {
            // result owns the COM reference.
            return CoreAudioInterop.EnumerateSessions(managers, ex => LogAudioErrorOnce("enumerate sessions", ex));
        }
        finally
        {
            foreach (var manager in managers) Release(manager);
        }
    }

    private void RebindSessionNotifications(List<IAudioSessionManager2> notificationManagers)
    {
        UnregisterSessionNotifications(notificationManagers);
        foreach (var manager in _getActiveManagers())
        {
            try
            {
                Marshal.ThrowExceptionForHR(manager.RegisterSessionNotification(_sessionCreatedNotification));
                notificationManagers.Add(manager);
            }
            catch (Exception ex)
            {
                LogAudioErrorOnce("register session notification", ex);
                Release(manager);
            }
        }
    }

    private void UnregisterSessionNotifications(List<IAudioSessionManager2> notificationManagers)
    {
        foreach (var manager in notificationManagers)
        {
            try { manager.UnregisterSessionNotification(_sessionCreatedNotification); }
            catch { /* the device may have been unplugged */ }
            Release(manager);
        }
        notificationManagers.Clear();
    }

    private static List<IAudioSessionManager2> GetActiveSessionManagers()
    {
        // result owns the COM reference.
        /* one endpoint may disappear during enumeration */
        return CoreAudioInterop.ActivateSessionManagers(CoreAudioInterop.EDataFlow.ERender);
    }

    private static void ReleaseSessions(IEnumerable<CoreAudioInterop.AudioSessionEntry> sessions)
    {
        foreach (var session in sessions) Release(session.Base);
    }

    /* best effort */
    private static void Release(object? value) => CoreAudioInterop.ReleaseCom(value);

    [ComVisible(true)]
    private sealed class SessionCreatedNotification(Action wake) : IAudioSessionNotification
    {
        // COM can invoke this from an AudioSrv-owned thread. Do no COM work or
        // audio mutation here; the dedicated MTA worker will enumerate safely.
        public int OnSessionCreated(IAudioSessionControl newSession)
        {
            try { wake(); } catch { /* never throw through the COM callback */ }
            return 0;
        }
    }


}
