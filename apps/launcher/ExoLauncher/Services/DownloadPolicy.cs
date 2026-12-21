using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// Settings > Downloads, applied: downloads wait while a game runs and
/// outside the download hours (<see cref="LaunchOrchestrator.Hold"/>), and
/// games from the stores Exo downloads itself (Epic, GOG, Amazon) update by
/// themselves once the PC is really idle (<see cref="PcIdle"/>: nobody at it,
/// nothing playing, no call, no other program at work, no game, not on battery).
/// Steam updates and pauses its own downloads.
/// </summary>
internal sealed class DownloadPolicy : IDisposable
{
    private const string Playing = "playing";
    private const string Hours = "hours";

    private readonly AppServices _services;
    private readonly object _gate = new();
    private Timer? _tick;
    private Timer? _accounts;
    private DateTime _lastUpdateSweep = DateTime.MinValue;

    private int _started;
    private bool _accountsArmed;
    private readonly DateTime _startedAtUtc = DateTime.UtcNow;
    private int _accountArmCount;
    internal Func<AppSettings>? SettingsForTests { get; set; }
    internal Func<bool>? GamePlayingForTests { get; set; }
    internal Action? TickStepForTests { get; set; }
    internal Action? CheckAccountsBodyForTests { get; set; }
    internal Func<bool>? BusyForTests { get; set; }
    internal Func<bool>? QueuedForTests { get; set; }
    internal Func<bool>? PausedForTests { get; set; }
    internal TimeSpan? TickDelayForTests { get; set; }
    internal int AccountArmCountForTests => Volatile.Read(ref _accountArmCount);

    internal DownloadPolicy(AppServices services) => _services = services;

    internal void Start()
    {
        if (Interlocked.Exchange(ref _started, 1) != 0) return;
        var launcher = _services.Launcher;
        launcher.GameLaunched += OnGameLaunched;
        launcher.GameSessionCompleted += OnGameEnded;
        launcher.DownloadQueueChanged += SyncAccountTimer;
        launcher.ProgressChanged += OnDownloadProgress;
        LeanSignal.Changed += OnLeanChanged;
        lock (_gate)
        {
            _tick ??= new Timer(_ => BackgroundGuard.Run(Tick), null, Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
            // A switch made in the store's own app is seen within seconds; armed only while downloads exist.
            _accounts ??= new Timer(_ => BackgroundGuard.Run(CheckAccounts), null, Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
        }
        SyncAccountTimer();
        Apply();
    }

    /// <summary>The settings changed: holds follow them at once.</summary>
    internal void Apply()
    {
        SyncGameHold();
        ApplyHours(CurrentSettings());
        SyncTickTimer();
    }

    internal void StartTimersForTests()
    {
        lock (_gate)
        {
            _tick ??= new Timer(_ => BackgroundGuard.Run(Tick), null, Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
            _accounts ??= new Timer(_ => BackgroundGuard.Run(CheckAccounts), null, Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
        }
    }

    internal void RunTickForTests() => Tick();

    internal bool ArmTickSoonForTests()
    {
        lock (_gate)
        {
            if (_tick is null) return false;
            _tick.Change(10, Timeout.Infinite);
            return true;
        }
    }

    internal void RunCheckAccountsForTests() => CheckAccounts();

    private AppSettings CurrentSettings() => SettingsForTests?.Invoke() ?? _services.Settings.Shared;

    internal static TimeSpan? ComputeNextTickDelay(AppSettings settings, bool gameRunning, DateTime nowLocal, DateTime nowUtc, DateTime lastUpdateSweepUtc)
    {
        if (gameRunning) return TimeSpan.FromSeconds(60);
        TimeSpan? earliest = null;
        if (settings.DownloadHoursStart is not null && settings.DownloadHoursEnd is not null)
        {
            var nextHour = new DateTime(nowLocal.Year, nowLocal.Month, nowLocal.Day, nowLocal.Hour, 0, 0, nowLocal.Kind).AddHours(1);
            var untilBoundary = nextHour - nowLocal;
            if (untilBoundary < TimeSpan.FromSeconds(30)) untilBoundary = TimeSpan.FromSeconds(30);
            earliest = untilBoundary;
        }
        if (settings.AutoUpdateGames)
        {
            var remaining = lastUpdateSweepUtc == DateTime.MinValue
                ? TimeSpan.FromMinutes(10)
                : TimeSpan.FromMinutes(30) - (nowUtc - lastUpdateSweepUtc);
            if (remaining < TimeSpan.FromMinutes(5)) remaining = TimeSpan.FromMinutes(5);
            if (remaining > TimeSpan.FromMinutes(30)) remaining = TimeSpan.FromMinutes(30);
            earliest = earliest is { } e && e < remaining ? e : remaining;
        }
        return earliest;
    }

    private void SyncTickTimer()
    {
        var settings = CurrentSettings();
        var gameRunning = GamePlaying() || GameRunningSignal.Running;
        var next = ComputeNextTickDelay(settings, gameRunning, DateTime.Now, DateTime.UtcNow, _lastUpdateSweep == DateTime.MinValue ? _startedAtUtc : _lastUpdateSweep);
        lock (_gate)
        {
            if (_tick is null) return;
            try
            {
                _tick.Change(TickDelayForTests ?? next ?? Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
            }
            catch (ObjectDisposedException) { }
        }
    }

    private void OnGameLaunched(GameEntry game)
    {
        // Only a game holds downloads: an application or tool started from the Library does not.
        if (_services.Settings.Shared.PauseDownloadsWhilePlaying && HoldsDownloads(game))
            _services.Launcher.Hold(Playing, $"Downloads are paused while you play {game.Title}.");
        SyncTickTimer();
    }

    private void OnGameEnded(GameEntry game)
    {
        // Another game may still run; the next tick releases once none does.
        SyncGameHold();
        SyncTickTimer();
    }

    private void OnLeanChanged()
    {
        SyncGameHold();
        SyncTickTimer();
    }

    private void SyncGameHold()
    {
        if (ShouldHoldForGame(_services.Settings.Shared.PauseDownloadsWhilePlaying, GamePlaying(), GameRunningSignal.Running))
            _services.Launcher.Hold(Playing, "Downloads are paused while a game is running.");
        else
            _services.Launcher.Release(Playing);
    }

    internal static bool ShouldHoldForGame(bool pauseDownloadsWhilePlaying, bool exoGamePlaying, bool externalGameRunning) =>
        pauseDownloadsWhilePlaying && (exoGamePlaying || externalGameRunning);

    /// <summary>A game Exo started still runs or starts (an application or tool it started does not count).</summary>
    private bool GamePlaying() => GamePlayingForTests?.Invoke() ?? _services.Launcher.AnyRunning(HoldsDownloads);

    /// <summary>
    /// Whether playing this pauses downloads: a game does; what Steam calls an application, a tool, a soundtrack or a video
    /// (Wallpaper Engine, a benchmark, an editor), started from the Library, does not. Store apps, Exo's own windows and
    /// programs opened outside Exo never reach here: only Exo's own Play raises GameLaunched.
    /// </summary>
    internal static bool HoldsDownloads(GameEntry game) =>
        game.Store != StoreKind.Steam ||
        (game.SteamAppType?.Trim().ToLowerInvariant() ?? "") is not ("application" or "tool" or "config" or "music" or "video"
            or "series" or "episode" or "hardware" or "advertising" or "dedicated server" or "dedicatedserver" or "dedicated_server");

    private void OnDownloadProgress(InstallProgress _) => SyncAccountTimer();

    internal bool HasAccountWork()
    {
        return (BusyForTests?.Invoke() ?? _services.Launcher.IsBusy)
            || (QueuedForTests?.Invoke() ?? _services.Launcher.HasQueuedJobs)
            || (PausedForTests?.Invoke() ?? _services.Launcher.PausedDownloads.Count > 0);
    }

    private void SyncAccountTimer()
    {
        var active = HasAccountWork();
        lock (_gate)
        {
            if (_accounts is null || active == _accountsArmed) return;
            _accountsArmed = active;
            try
            {
                _accounts.Change(
                    active ? TimeSpan.FromSeconds(5) : Timeout.InfiniteTimeSpan,
                    active ? TimeSpan.FromSeconds(5) : Timeout.InfiniteTimeSpan);
                Interlocked.Increment(ref _accountArmCount);
            }
            catch (ObjectDisposedException) { }
        }
    }

    private void CheckAccounts()
    {
        try
        {
            HostIdleDiagnostics.RecordTick("DownloadPolicy.CheckAccounts");
            if (CheckAccountsBodyForTests is { } body)
            {
                body();
                return;
            }
            var launcher = _services.Launcher;
            if (!HasAccountWork()) return;
            try { launcher.CheckDownloadAccounts(); }
            catch (Exception ex) { AppLog.Debug("Download account check failed: " + ex.Message); }
        }
        finally
        {
            SyncAccountTimer();
        }
    }

    private void Tick()
    {
        HostIdleDiagnostics.RecordTick("DownloadPolicy.Tick");
        try
        {
            TickStepForTests?.Invoke();
            var settings = CurrentSettings();
            SyncGameHold();
            ApplyHours(settings);
            if (settings.AutoUpdateGames) SweepUpdates();
        }
        catch (Exception ex)
        {
            AppLog.Debug("Download policy tick failed: " + ex.Message);
        }
        finally
        {
            SyncTickTimer();
        }
    }

    private void ApplyHours(AppSettings settings)
    {
        if (settings.DownloadHoursStart is not { } start || settings.DownloadHoursEnd is not { } end || InHours(DateTime.Now.Hour, start, end))
        {
            _services.Launcher.Release(Hours);
            return;
        }
        _services.Launcher.Hold(Hours, $"Downloads start at {Clock(start)}, your download hours.");
    }

    /// <summary>9 to 17 is a day window; 1 to 7, or 22 to 6, wraps past midnight.</summary>
    internal static bool InHours(int hour, int start, int end) =>
        start < end ? hour >= start && hour < end : hour >= start || hour < end;

    internal static string Clock(int hour) =>
        new DateTime(2000, 1, 1, hour, 0, 0).ToString("h tt", System.Globalization.CultureInfo.CurrentCulture).Replace(" ", " ");

    /// <summary>Queues the updates Exo downloads itself, at most every 30 minutes, only while idle and nothing else downloads.</summary>
    private void SweepUpdates()
    {
        var launcher = _services.Launcher;
        if (DateTime.UtcNow - _lastUpdateSweep < TimeSpan.FromMinutes(30)) return;
        if (launcher.AnyGameRunning || launcher.HoldReason is not null || !Idle()) return;
        // A paused download waits for the user; it must not turn auto-update off for every other game.
        if (launcher.HasQueuedJobs || launcher.IsBusy) return;
        _lastUpdateSweep = DateTime.UtcNow;
        var paused = launcher.PausedDownloads.Select(p => p.GameId).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var due = _services.Library.PeekCachedLibrary()
            .Where(g => g.Installed && g.UpdateAvailable && LaunchOrchestrator.ExoDownloads(g.Store) && !paused.Contains(g.Id) &&
                        !_services.Settings.AutoUpdateOff(g.Id))
            .ToList();
        if (due.Count == 0) return;
        AppLog.Info($"Auto-update while idle: {due.Count} game(s): {string.Join(", ", due.Select(g => g.Title))}");
        foreach (var game in due)
            BackgroundGuard.QueueAsync(async () =>
            {
                try { await launcher.UpdateAsync(game).ConfigureAwait(false); }
                catch (Exception ex) { AppLog.Info($"Auto-update of {game.Title} failed: {ex.Message}"); }
            });
    }

    /// <summary>
    /// The PC is really idle (<see cref="PcIdle"/>), with Exo's own word on a game running: one it launched, or one the
    /// run-state poll found (a game started from its store and played on a controller is minutes without input, and would
    /// otherwise start PcIdle's two-second sampler for the whole game).
    /// </summary>
    private bool Idle() => PcIdle.Now(() => _services.Launcher.AnyGameRunning || LeanSignal.Active);

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _started, 0) != 0)
        {
            var launcher = _services.Launcher;
            launcher.GameLaunched -= OnGameLaunched;
            launcher.GameSessionCompleted -= OnGameEnded;
            launcher.DownloadQueueChanged -= SyncAccountTimer;
            launcher.ProgressChanged -= OnDownloadProgress;
            LeanSignal.Changed -= OnLeanChanged;
        }
        Timer? tick;
        Timer? accounts;
        lock (_gate)
        {
            _accountsArmed = false;
            tick = _tick;
            accounts = _accounts;
            _tick = _accounts = null;
        }
        tick?.Dispose();
        accounts?.Dispose();
    }
}
