using ExoLauncher.Services.Account;
using System.Diagnostics;
using ExoLauncher.Adapters;
using ExoLauncher.Helpers;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

public sealed class AppServices
{
    private readonly CancellationTokenSource _lifetime = new();
    private int _deferredServicesStarted;
    public SettingsService Settings { get; } = new();
    public DependencyService Dependencies { get; } = new();
    public AppUpdateService Updater { get; } = new();
    public HiddenStoreRuntime HiddenStores { get; } = new();
    public AchievementService Achievements { get; } = new();
    public GogAuthService GogAuth { get; } = new();
    public EpicAuthService EpicAuth { get; } = new();
    public GogOwnedLibraryService GogOwnedLibrary { get; } = new();
    /// <summary>The game sheet's Shaders line, read from the Exo Shaders engine.</summary>
    internal ScsKillerStatus Shaders { get; } = new();
    internal ShadersHostService ShadersHost => _shadersHost.Value;
    private readonly Lazy<ShadersHostService> _shadersHost;
    internal HdrHostService HdrHost => _hdrHost.Value;
    private readonly Lazy<HdrHostService> _hdrHost;
    internal HeadlessCaptureService HeadlessCapture => _headlessCapture.Value;
    internal bool IsCaptureBusy => _headlessCapture.IsValueCreated && _headlessCapture.Value.IsCaptureBusy;
    private readonly Lazy<HeadlessCaptureService> _headlessCapture;
    internal HeadlessMusicService HeadlessMusic => _headlessMusic.Value;
    private readonly Lazy<HeadlessMusicService> _headlessMusic;
    internal MusicEngineService MusicEngine => _musicEngine.Value;
    private readonly Lazy<MusicEngineService> _musicEngine;

    /// <summary>The Shaders page's Prepare, for Unreal games.</summary>
    internal ShaderPrepare ShaderPrepare => _shaderPrepare.Value;
    private readonly Lazy<ShaderPrepare> _shaderPrepare;
    /// <summary>The Store room: deals, prices, free games and the wishlist.</summary>
    internal StoreService Store => _store.Value;
    /// <summary>Settings > Downloads applied: holds while playing and outside the download hours, idle auto-updates.</summary>
    internal DownloadPolicy Downloads => _downloads.Value;
    private readonly Lazy<DownloadPolicy> _downloads;

    /// <summary>Compress games: Windows' own file compression for a game's install, by a press or while the PC is idle.</summary>
    internal GameCompressor Compressor => _compressor.Value;
    private readonly Lazy<GameCompressor> _compressor;
    private readonly Lazy<StoreService> _store = new(() => new StoreService(RunningVersion));

    private readonly Lazy<IReadOnlyList<IStoreAdapter>> _adapters;
    private readonly Lazy<LibraryService> _library;
    private readonly Lazy<LaunchOrchestrator> _launcher;
    private readonly Lazy<GameArtworkService> _artwork;

    public IReadOnlyList<IStoreAdapter> Adapters => _adapters.Value;
    public LibraryService Library => _library.Value;
    public LaunchOrchestrator Launcher => _launcher.Value;
    public GameArtworkService Artwork => _artwork.Value;
    public AppServices()
    {
        _shadersHost = new Lazy<ShadersHostService>(() => new ShadersHostService(this));
        _hdrHost = new Lazy<HdrHostService>(() => new HdrHostService(this, _lifetime.Token));
        _headlessCapture = new Lazy<HeadlessCaptureService>(() => new HeadlessCaptureService(this));
        _headlessMusic = new Lazy<HeadlessMusicService>(() => new HeadlessMusicService());
        _musicEngine = new Lazy<MusicEngineService>(() => new MusicEngineService());
        _shaderPrepare = new Lazy<ShaderPrepare>(() => new ShaderPrepare(() => Launcher));
        _downloads = new Lazy<DownloadPolicy>(() => new DownloadPolicy(this));
        _compressor = new Lazy<GameCompressor>(() => new GameCompressor(this));
        _adapters = new Lazy<IReadOnlyList<IStoreAdapter>>(BuildAdapters);
        _library = new Lazy<LibraryService>(BuildLibrary);
        _artwork = new Lazy<GameArtworkService>(() => new GameArtworkService(Library, Settings));
        _launcher = new Lazy<LaunchOrchestrator>(BuildLauncher);
    }

    public void Initialize()
    {
        Settings.Load();
        AccountSyncRuntime.Start(Settings, () => Store);
        // Always overwrite settings.json version with the running build (not a stale 1.0.0).
        Settings.SyncAppVersion(AppVersion);
        // An update kept for after a game is ready again when the game ends (UpdateFlow).
        LeanSignal.Changed += Updater.GameChanged;

        // Adapters, Library, and Launcher are created on first access so the
        // shell can paint before any official-client probing runs.
        AppLog.Info($"Exo Launcher {AppVersion} services initialized; adapters will load on first use.");
    }

    private IReadOnlyList<IStoreAdapter> BuildAdapters()
    {
        if (PackagedSmoke.Enabled) return [new LocalAdapter(Settings)];
        var sw = Stopwatch.StartNew();
        var factories = new (string Name, Func<IStoreAdapter> Factory)[]
        {
            ("steam", () => new SteamAdapter()),
            ("epic", () => new EpicAdapter(EpicAuth)),
            ("gog", () => new GogAdapter(GogAuth, GogOwnedLibrary)),
            ("riot", () => new RiotAdapter()),
            ("xbox", () => new XboxAdapter()),
            ("ea", () => new EaAdapter()),
            ("ubisoft", () => new UbisoftAdapter()),
            ("battlenet", () => new BattleNetAdapter()),
            ("amazon", () => new AmazonAdapter()),
            ("rockstar", () => new RockstarAdapter()),
            ("itch", () => new ItchAdapter()),
            ("minecraft", () => new MinecraftAdapter()),
            ("roblox", () => new RobloxAdapter()),
            ("paradox", () => new ParadoxAdapter()),
            ("wargaming", () => new WargamingAdapter()),
            ("local", () => new LocalAdapter(Settings)),
        };

        var built = new List<IStoreAdapter>(factories.Length);
        var perAdapter = new List<(string Name, double Ms)>();
        foreach (var (name, factory) in factories)
        {
            var t = Stopwatch.StartNew();
            try
            {
                built.Add(factory());
                perAdapter.Add((name, t.Elapsed.TotalMilliseconds));
            }
            catch (Exception ex)
            {
                // A failing adapter constructor must not take down the rest of
                // the store list. Log it and continue with a null-safe gap.
                AppLog.Warn($"Adapter '{name}' constructor failed: {ex.GetType().Name}: {ex.Message}");
                perAdapter.Add((name, t.Elapsed.TotalMilliseconds));
            }
        }

        sw.Stop();
        // Report the slowest three and the total so startup audit is concrete.
        var topSlow = perAdapter.OrderByDescending(x => x.Ms).Take(3)
            .Select(x => $"{x.Name}={x.Ms:F1}ms")
            .ToList();
        AppLog.Info($"Built {built.Count} store adapters in {sw.Elapsed.TotalMilliseconds:F1}ms; slowest: {string.Join(", ", topSlow)}");

        // Wire cross-adapter cache events now that the instances exist.
        GogOwnedLibrary.CacheUpdated += OnGogOwnedLibraryUpdated;
        EpicAdapter.OwnedLibraryCacheUpdated += OnEpicOwnedLibraryUpdated;
        EpicPlaytime.CachedMinutesUpdated += OnEpicPlaytimeUpdated;
        SteamClientReady.ClientReady += OnSteamClientReady;
        SteamSignIn.SteamWebsiteToken.Arrived += OnSteamWebsiteToken;

        return built;
    }

    private LibraryService BuildLibrary()
    {
        var lib = new LibraryService(Adapters, Settings);
        return lib;
    }

    private LaunchOrchestrator BuildLauncher()
    {
        var launcher = new LaunchOrchestrator(
            Adapters,
            Settings,
            Dependencies,
            Achievements,
            revalidateQueuedGame: Library.RevalidateActionGameAsync);
        return launcher;
    }

    /// <summary>
    /// Starts background-only process and filesystem observation after the main
    /// shell has painted. Neither service is required to construct the first
    /// library response, and both remain in-process for the rest of the run.
    /// </summary>
    public void StartDeferredServices()
    {
        if (PackagedSmoke.Enabled) return;
        if (Interlocked.Exchange(ref _deferredServicesStarted, 1) != 0) return;
        _ = Task.Run(() => PlaytimeService.TryAutoSeedRiotHoursAsync(() => Library.RefreshDerivedStateAsync(CancellationToken.None)));
        if (Settings.Current.OnboardingComplete)
            _ = Task.Run(() =>
            {
                LauncherBackup.CloseOffer(PathHelper.AppDataDir);
                BackUpToday(LauncherBackup.Moment.Start);
            });
        Launcher.GameSessionCompleted += ended => _ = Task.Run(() => BackUpToday(LauncherBackup.Moment.GameClosed));
        Downloads.Start();
        ExoComponents.FillInBackground(() => Launcher.HoldReason, _lifetime.Token);
        AntiCheatCheck.ChoseWithoutAntiCheat = game => Settings.SteamWithoutAntiCheat(game.Id);
        var startWithWindows = Settings.Current.StartWithWindows;
        _ = Task.Run(() => StartWithWindows.Apply(startWithWindows));
        DiscordClient.DiscordSession.WatchGames(Launcher, Settings, Library);
        DiscordClient.DiscordSession.WatchPrep(Launcher, ShaderPrepare, Settings, Library);
        _ = Task.Run(async () =>
        {
            try
            {
                await Library.WaitForFirstSnapshotAsync(TimeSpan.FromSeconds(60), _lifetime.Token).ConfigureAwait(false);
                Launcher.ResumeAfterRestart();
            }
            catch (OperationCanceledException) { }
            catch (Exception ex) { AppLog.Warn("Resume after restart failed: " + ex.Message); }
        }, _lifetime.Token);
        _ = Task.Run(async () =>
        {
            if (!_lifetime.IsCancellationRequested && Settings.Shared.StartupMigrationVersion < CurrentStartupMigrationVersion)
            {
                await RunOneTimeStartupMigrationsAsync(_lifetime.Token).ConfigureAwait(false);
            }
        }, _lifetime.Token);
        _ = Task.Run(async () =>
        {
            try
            {
                await Achievements.InitializeAsync(_lifetime.Token).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (_lifetime.IsCancellationRequested) { return; }
            catch (Exception ex) { AppLog.Debug("Deferred achievements init failed: " + ex.GetType().Name); }
        }, _lifetime.Token);
        _ = Task.Run(() =>
        {
            try
            {
                if (_lifetime.IsCancellationRequested) return;
                Library.StartWatchers();
                if (_lifetime.IsCancellationRequested) return;
                HiddenStores.Start();
                AppLog.Info("Deferred store observers ready.");
            }
            catch (Exception ex)
            {
                AppLog.Warn("Deferred store observers failed: " + ex.GetType().Name);
            }
        }, _lifetime.Token);
    }

    /// <summary>
    /// Today's backup of everything the player chose (PlayerData), once setup is done, when LauncherBackup.Due says so for
    /// this moment (at start when today has none; when the last game running closes; at exit when the last is not fresh).
    /// One at a time.
    /// </summary>
    private void BackUpToday(LauncherBackup.Moment moment)
    {
        if (!Settings.Current.OnboardingComplete || HostMode.IsDisposable) return;
        lock (LauncherBackup.Gate)
        {
            try
            {
                var now = DateTimeOffset.UtcNow;
                var written = LauncherBackup.WrittenToday(PathHelper.AppDataDir, LauncherBackup.DefaultFolder, now);
                if (!LauncherBackup.Due(moment, written is not null, Launcher.AnyGameRunning, now - (written ?? DateTimeOffset.MinValue))) return;
                var before = LauncherBackup.LastResult(PathHelper.AppDataDir);
                var outcome = LauncherBackup.BackUpDaily(PathHelper.AppDataDir, LauncherBackup.DefaultFolder, now,
                    typeof(AppServices).Assembly.GetName().Version?.ToString(3) ?? "0", replace: true, LauncherBackup.ThisPc(PathHelper.AppDataDir));
                if (!outcome.Ok) AppLog.Warn("Backup: " + outcome.Message);
                // A stop in the middle of a session is said as it happens, not at the next start.
                LauncherBackup.AnnounceStop(before, LauncherBackup.LastResult(PathHelper.AppDataDir));
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { AppLog.Warn("Backup: " + ex.GetType().Name); }
        }
    }
    public void Shutdown()
    {
        try { _lifetime.Cancel(); } catch { }

        Updater.Exiting();
        PlaytimeService.FlushActiveSessions();
        // At exit, with the sessions just flushed: today's backup holds the whole run, inside the 8 s the installer allows.
        var budget = System.Diagnostics.Stopwatch.StartNew();
        var backup = Task.Run(() => BackUpToday(LauncherBackup.Moment.Exit));
        try { if (!backup.Wait(LauncherBackup.BackupMayWait(budget.Elapsed))) AppLog.Warn("Backup: the backup at exit was still being written as Exo closed."); }
        catch (AggregateException ex) { AppLog.Warn("Backup: at exit: " + ex.InnerException?.GetType().Name); }
        if (_headlessCapture.IsValueCreated) _headlessCapture.Value.Dispose();
        if (_musicEngine.IsValueCreated) _musicEngine.Value.Close();
        if (_downloads.IsValueCreated) _downloads.Value.Dispose();
        Achievements.Dispose();
        HiddenStores.Dispose();
        GogAuth.Dispose();
        EpicAuth.Dispose();
        EpicPlaytime.CachedMinutesUpdated -= OnEpicPlaytimeUpdated;
        EpicAdapter.OwnedLibraryCacheUpdated -= OnEpicOwnedLibraryUpdated;
        SteamClientReady.ClientReady -= OnSteamClientReady;
        SteamSignIn.SteamWebsiteToken.Arrived -= OnSteamWebsiteToken;
        GogOwnedLibrary.CacheUpdated -= OnGogOwnedLibraryUpdated;
        GogOwnedLibrary.Dispose();
        if (_library.IsValueCreated)
        {
            Library.DisposeWatchers();
            LibraryDiskCache.FlushPending(TimeSpan.FromSeconds(2));
        }
        // Last: app.exit is queued and one send gets up to two seconds, never more.
        Helpers.Telemetry.Exit(clean: true);
    }

    private const int CurrentStartupMigrationVersion = 3;

    private async Task RunOneTimeStartupMigrationsAsync(CancellationToken ct)
    {
        var completedCleanly = true;
        try { CompetitiveSync.RestoreLeftovers(); }
        catch (Exception ex) { completedCleanly = false; AppLog.Warn("G-SYNC competitive sync restore failed: " + ex.GetType().Name); }
        if (File.Exists(CompetitiveSync.StatePath)) completedCleanly = false;
        try { GameGraphicsFeatures.RetireFrameCapOverrides(); }
        catch (Exception ex) { completedCleanly = false; AppLog.Warn("Graphics features frame cap retire failed: " + ex.GetType().Name); }
        try
        {
            if (Settings.Current.FrameCap.Count > 0 || Settings.Current.NvidiaGsync == false)
                Settings.UpdateProfile(s => { s.FrameCap = new(StringComparer.OrdinalIgnoreCase); s.NvidiaGsync = null; });
        }
        catch (Exception ex) { completedCleanly = false; AppLog.Warn("Frame cap / G-SYNC settings cleanup failed: " + ex.GetType().Name); }
        try { LegacyProfileDataCleanup.Run(); }
        catch (Exception ex) { completedCleanly = false; AppLog.Debug("Legacy data cleanup failed: " + ex.GetType().Name); }
        try
        {
            await ExoScheduledTaskCleanup.RemoveLeftoversAsync(ct).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { return; }
        catch (Exception ex) { completedCleanly = false; AppLog.Debug("Deferred state migration failed: " + ex.GetType().Name); }

        if (completedCleanly && !ct.IsCancellationRequested)
            Settings.RecordStartupMigrationVersion(CurrentStartupMigrationVersion);
    }

    private void OnGogOwnedLibraryUpdated() => RefreshOwnedStore(Models.StoreKind.Gog);

    private void RefreshOwnedStore(Models.StoreKind store)
    {
        _ = Task.Run(async () =>
        {
            try
            {
                await Library.RefreshStoreAsync(store, _lifetime.Token).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (_lifetime.IsCancellationRequested) { }
            catch (Exception ex) { AppLog.Debug($"{store} owned-library cache refresh failed: {ex.Message}"); }
        });
    }

    private void OnEpicPlaytimeUpdated()
    {
        _ = Task.Run(async () =>
        {
            try
            {
                // Playtime is a derived overlay. Repaint it without re-running
                // any store scan or blocking the startup library response.
                await Library.RefreshDerivedStateAsync().ConfigureAwait(false);
            }
            catch (Exception ex)
            {
                AppLog.Debug("Epic playtime derived refresh failed: " + ex.Message);
            }
        });
    }

    private void OnEpicOwnedLibraryUpdated() => RefreshOwnedStore(Models.StoreKind.Epic);

    /// <summary>The Steam website sign-in's token arrived: the Steam library reads its family with it.</summary>
    private void OnSteamWebsiteToken() => RefreshOwnedStore(Models.StoreKind.Steam);

    /// <summary>A Steam client that was still signing in now answers ownership.</summary>
    private void OnSteamClientReady()
    {
        foreach (var steam in Adapters.OfType<SteamAdapter>())
            steam.InvalidateClientOwnership();
        RefreshOwnedStore(Models.StoreKind.Steam);
    }

    private static readonly Lazy<string> s_appVersion = new(ReadAppVersion);

    /// <summary>The running build's version, read once per process.</summary>
    internal static string RunningVersion => s_appVersion.Value;

    public string AppVersion => s_appVersion.Value;

    private static string ReadAppVersion()
    {
        try
        {
            // Prefer VERSION file next to exe / project
            var candidates = new[]
            {
                Path.Combine(AppContext.BaseDirectory, "VERSION"),
                Path.Combine(AppContext.BaseDirectory, "..", "VERSION"),
                Path.Combine(AppContext.BaseDirectory, "..", "..", "..", "..", "VERSION"),
            };
            foreach (var c in candidates)
            {
                try
                {
                    var full = Path.GetFullPath(c);
                    if (File.Exists(full))
                    {
                        var t = File.ReadAllText(full).Trim();
                        if (!string.IsNullOrWhiteSpace(t)) return t;
                    }
                }
                catch { /* */ }
            }

            try
            {
                var exe = Environment.ProcessPath;
                if (!string.IsNullOrWhiteSpace(exe))
                {
                    var info = FileVersionInfo.GetVersionInfo(exe);
                    var product = info.ProductVersion?.Trim();
                    if (!string.IsNullOrWhiteSpace(product))
                        return product.Split('+', 2)[0].Split('-', 2)[0].Trim();
                }
            }
            catch { /* fall through */ }

            var v = typeof(AppServices).Assembly.GetName().Version;
            return v is null ? "1.0.0" : $"{v.Major}.{v.Minor}.{v.Build}";
        }
        catch { return "1.0.0"; }
    }

    public IStoreAdapter? FindAdapter(StoreKind store) =>
        Adapters.FirstOrDefault(a => a.Store == store);

    public IStoreAdapter? FindAdapterById(string id) =>
        Adapters.FirstOrDefault(a => string.Equals(a.Id, id, StringComparison.OrdinalIgnoreCase));
}
