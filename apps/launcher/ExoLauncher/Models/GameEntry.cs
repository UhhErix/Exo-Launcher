namespace ExoLauncher.Models;

public enum StoreKind
{
    Local,
    Steam,
    Epic,
    Gog,
    Riot,
    Xbox,
    Ea,
    Ubisoft,
    BattleNet,
    Amazon,
    Rockstar,
    Itch,
    Minecraft,
    Roblox,
    Paradox,
    Wargaming
}

/// <summary>
/// Current-account entitlement truth. Unknown preserves legacy adapters that
/// have not established this boundary; Unverified and NotOwned are explicit
/// states and must never fall through to Play/Update/Install.
/// </summary>
public enum EntitlementState
{
    Unknown,
    Owned,
    Unverified,
    NotOwned,
}

public enum PlaytimeKind
{
    Exact = 0,
    LowerBound = 1,
    Estimated = 2,
    Tracked = 3,
}

/// <summary>A game a card holds besides or under its own name: its Steam app and Steam's name for it (SteamGameHubs).</summary>
public sealed record IncludedGame(string AppId, string Title);

/// <summary>Canonical game model shared by adapters and the UI.</summary>
public sealed class GameEntry
{
    public required string Id { get; init; }
    public required string Title { get; init; }
    public required StoreKind Store { get; init; }
    internal string? UnscannedDisplayClass;
    public bool Installed { get; init; }
    public bool Owned { get; init; } = true;
    /// <summary>Steam Family / borrowed license. Playable through Steam, not in GetOwnedGames.</summary>
    public bool FamilyShared { get; init; }
    /// <summary>Who shares a <see cref="FamilyShared"/> game ("Sam", "Sam and Alex"), when Steam's family names them.</summary>
    public string? SharedBy { get; init; }
    public EntitlementState EntitlementState { get; init; } = EntitlementState.Unknown;
    public bool UpdateAvailable { get; init; }
    public bool CanInstall { get; init; }
    public string? Path { get; init; }
    public string? CoverUrl { get; init; }
    /// <summary>Verified cover provenance: steam | epic | gog | riot | local.</summary>
    public string? CoverSource { get; init; }
    /// <summary>
    /// Process-local cache generation for this visual card. It is not synced or
    /// persisted; the WebView uses it only to stop reusing stale decoded art.
    /// </summary>
    [System.Text.Json.Serialization.JsonIgnore]
    public long ArtRevision { get; init; }
    /// <summary>Total playtime in minutes when known.</summary>
    public int? PlaytimeMinutes { get; init; }
    public PlaytimeKind PlaytimeKind { get; init; } = PlaytimeKind.Exact;
    public int? PlaytimeSeedMinutes { get; init; }
    /// <summary>Install size in bytes when known.</summary>
    public long? SizeBytes { get; init; }
    public string Status { get; init; } = "Ready";
    public IReadOnlyList<string> Deps { get; init; } = Array.Empty<string>();
    /// <summary>Honest one-line note about what launch/install actually does for this store.</summary>
    public string LaunchNote { get; init; } = string.Empty;
    /// <summary>Store-specific launch target (app id, product id, exe path).</summary>
    public string? LaunchTarget { get; init; }
    /// <summary>
    /// Steam parent app id when this row is DLC, a soundtrack, or another
    /// child. Empty means the row is its own parent for library dedup.
    /// </summary>
    public string? ParentAppId { get; init; }
    /// <summary>The games one Steam app holds (SteamGameHubs), newest first: the first names the card and lends it its art.</summary>
    public IReadOnlyList<IncludedGame>? Includes { get; init; }
    /// <summary>Steam appinfo <c>common/type</c> when known. Empty on ACF-only rows.</summary>
    public string? SteamAppType { get; init; }
    /// <summary>UTC last played when known (user prefs or store metadata).</summary>
    public DateTimeOffset? LastPlayedUtc { get; init; }
    /// <summary>
    /// Stable, display-only key used to group exact title matches from different
    /// stores. It is never an account identifier and must not be used for a
    /// launch, install, achievement, or playtime lookup.
    /// </summary>
    public string? CanonicalTitleKey { get; init; }
    /// <summary>
    /// The exact store entry currently projected into this backwards-compatible
    /// top-level row. It always equals <see cref="Id"/> for grouped cards.
    /// </summary>
    public string? SelectedVariantId { get; init; }
    /// <summary>
    /// Other exact store entries represented by this visual card. These entries
    /// are presentation metadata only; callers must resolve their id through
    /// the library before performing a store action.
    /// </summary>
    public IReadOnlyList<GameVariant> Variants { get; init; } = Array.Empty<GameVariant>();

    /// <summary>
    /// Copy of every property with new playtime readings. Hand-written clones
    /// dropped fields (ParentAppId broke store-title dedup); add new properties here.
    /// </summary>
    internal GameEntry WithPlaytime(
        int? playtimeMinutes,
        DateTimeOffset? lastPlayedUtc,
        PlaytimeKind playtimeKind = PlaytimeKind.Exact,
        int? playtimeSeedMinutes = null) => new()
    {
        Id = Id,
        Title = Title,
        Store = Store,
        Installed = Installed,
        Owned = Owned,
        FamilyShared = FamilyShared,
        SharedBy = SharedBy,
        EntitlementState = EntitlementState,
        UpdateAvailable = UpdateAvailable,
        CanInstall = CanInstall,
        Path = Path,
        CoverUrl = CoverUrl,
        CoverSource = CoverSource,
        ArtRevision = ArtRevision,
        PlaytimeMinutes = playtimeMinutes,
        PlaytimeKind = playtimeKind,
        PlaytimeSeedMinutes = playtimeSeedMinutes,
        SizeBytes = SizeBytes,
        Status = Status,
        Deps = Deps,
        LaunchNote = LaunchNote,
        LaunchTarget = LaunchTarget,
        ParentAppId = ParentAppId,
        Includes = Includes,
        SteamAppType = SteamAppType,
        LastPlayedUtc = lastPlayedUtc,
        CanonicalTitleKey = CanonicalTitleKey,
        SelectedVariantId = SelectedVariantId,
        Variants = Variants,
    };

    /// <summary>Primary action the UI should offer: play | install | update | none.</summary>
    public string PrimaryAction
    {
        get
        {
            if (string.Equals(Id, "local:add", StringComparison.OrdinalIgnoreCase))
                return "install";
            if (EntitlementState == EntitlementState.NotOwned)
                return "none";
            if (EntitlementState == EntitlementState.Unverified && !Installed)
                return "none";
            if (Installed && UpdateAvailable) return "update";
            if (Installed) return "play";
            if (CanInstall || Owned) return "install";
            return "none";
        }
    }
}

/// <summary>
/// A store-specific source behind a canonical library card. Every id, launch
/// target, install path, and state remains source-specific so cross-store cards
/// never turn into a synthetic game that an adapter cannot safely act on.
/// </summary>
public sealed record GameVariant
{
    public required string Id { get; init; }
    public required StoreKind Store { get; init; }
    public bool Installed { get; init; }
    public bool Owned { get; init; }
    public bool FamilyShared { get; init; }
    public string? SharedBy { get; init; }
    public EntitlementState EntitlementState { get; init; } = EntitlementState.Unknown;
    public bool UpdateAvailable { get; init; }
    public bool CanInstall { get; init; }
    public string? Path { get; init; }
    public string? LaunchTarget { get; init; }
    public string? SteamAppType { get; init; }
    public string? ParentAppId { get; init; }
    public int? PlaytimeMinutes { get; init; }
    public PlaytimeKind PlaytimeKind { get; init; } = PlaytimeKind.Exact;
    public DateTimeOffset? LastPlayedUtc { get; init; }
    public string Status { get; init; } = "Ready";
    public string PrimaryAction =>
        EntitlementState == EntitlementState.NotOwned ? "none" :
        EntitlementState == EntitlementState.Unverified && !Installed ? "none" :
        Installed && UpdateAvailable ? "update" :
        Installed ? "play" :
        CanInstall || Owned ? "install" : "none";

    internal int? PlaytimeSeedMinutes { get; init; }
    internal long? SizeBytes { get; init; }
    internal IReadOnlyList<string>? Deps { get; init; }
    internal string? LaunchNote { get; init; }
    internal IReadOnlyList<IncludedGame>? Includes { get; init; }

    internal static GameVariant FromGame(GameEntry game) => new()
    {
        Id = game.Id,
        Store = game.Store,
        Installed = game.Installed,
        Owned = game.Owned,
        FamilyShared = game.FamilyShared,
        SharedBy = game.SharedBy,
        EntitlementState = game.EntitlementState,
        UpdateAvailable = game.UpdateAvailable,
        CanInstall = game.CanInstall,
        Path = game.Path,
        LaunchTarget = game.LaunchTarget,
        SteamAppType = game.SteamAppType,
        ParentAppId = game.ParentAppId,
        PlaytimeMinutes = game.PlaytimeMinutes,
        PlaytimeKind = game.PlaytimeKind,
        LastPlayedUtc = game.LastPlayedUtc,
        Status = game.Status,
        PlaytimeSeedMinutes = game.PlaytimeSeedMinutes,
        SizeBytes = game.SizeBytes,
        Deps = game.Deps,
        LaunchNote = game.LaunchNote,
        Includes = game.Includes,
    };

    internal GameEntry ToGameEntry(GameEntry card, bool includeSiblings = false) => new()
    {
        Id = Id,
        Title = card.Title,
        Store = Store,
        Installed = Installed,
        Owned = Owned,
        FamilyShared = FamilyShared,
        SharedBy = SharedBy,
        EntitlementState = EntitlementState,
        UpdateAvailable = UpdateAvailable,
        CanInstall = CanInstall,
        Path = Path,
        CoverUrl = card.CoverUrl,
        CoverSource = card.CoverSource,
        ArtRevision = card.ArtRevision,
        PlaytimeMinutes = PlaytimeMinutes,
        PlaytimeKind = PlaytimeKind,
        PlaytimeSeedMinutes = PlaytimeSeedMinutes,
        SizeBytes = SizeBytes,
        Status = Status,
        Deps = Deps ?? [],
        LaunchNote = LaunchNote ?? string.Empty,
        LaunchTarget = LaunchTarget,
        ParentAppId = ParentAppId,
        Includes = Includes,
        SteamAppType = SteamAppType,
        LastPlayedUtc = LastPlayedUtc,
        CanonicalTitleKey = card.CanonicalTitleKey,
        SelectedVariantId = Id,
        Variants = includeSiblings ? card.Variants : [],
    };
}

public sealed class DependencyInfo
{
    public required string Id { get; init; }
    public required string Name { get; init; }
    public required string Status { get; init; }
    public string Detail { get; init; } = string.Empty;
    public bool CanOfferInstall { get; init; }
    public string? OfficialUrl { get; init; }
}

public sealed class LaunchResult
{
    public bool Ok { get; init; }
    public string Message { get; init; } = string.Empty;
    public int? ProcessId { get; init; }
    public string? BackendStarted { get; init; }
    /// <summary>When true, agent opened but title launch is not fully wired (phase-2 honesty).</summary>
    public bool HandoffOnly { get; init; }
    /// <summary>Missing runtimes — UI should prompt Install (consent) before retrying with skipDeps.</summary>
    public bool NeedsDependencies { get; init; }
    public IReadOnlyList<DependencyInfo> MissingDependencies { get; init; } = Array.Empty<DependencyInfo>();
    /// <summary>The store's servers are down and it plays this game in its own offline mode after a restart Exo asks about ("steam").</summary>
    public string? OfflineStore { get; init; }
    public string? Reason { get; init; }

    public LaunchResult WithReason(string reason) => new()
    {
        Ok = Ok, Message = Message, ProcessId = ProcessId, BackendStarted = BackendStarted,
        HandoffOnly = HandoffOnly, NeedsDependencies = NeedsDependencies,
        MissingDependencies = MissingDependencies, OfflineStore = OfflineStore, Reason = reason,
    };
}

public sealed record InstallResult
{
    public bool Ok { get; init; }
    public string Message { get; init; } = string.Empty;
    public string? Path { get; init; }
    public bool HandoffOnly { get; init; }
    /// <summary>A folder this install created and left unfinished: removed on Cancel, kept on Pause so it can resume.</summary>
    public string? PartialPath { get; init; }
    public bool Queued { get; init; }
    public bool NeedsDependencies { get; init; }
    public IReadOnlyList<DependencyInfo> MissingDependencies { get; init; } = Array.Empty<DependencyInfo>();
}

public enum InstallPhase
{
    Idle,
    Preparing,
    Downloading,
    Installing,
    Finalizing,
    Completed,
    Failed,
    Cancelled,
    Verifying,
    Patching,
    Allocating
}

public sealed class InstallProgress
{
    private static long _sequence;
    [System.Text.Json.Serialization.JsonIgnore]
    internal long Sequence { get; init; } = Interlocked.Increment(ref _sequence);
    public string GameId { get; init; } = string.Empty;
    public InstallPhase Phase { get; init; } = InstallPhase.Idle;
    public double? Percent { get; init; }
    /// <summary>Downloaded bytes for the current download phase. Null means unknown; zero can be a valid reading.</summary>
    public long? BytesDownloaded { get; init; }
    /// <summary>Total bytes this job, when the store reports them.</summary>
    public long? BytesToDownload { get; init; }
    /// <summary>Bytes per second when known.</summary>
    public double? BytesPerSecond { get; init; }
    public string Status { get; init; } = string.Empty;
    public bool CanCancel { get; init; } = true;
    public bool IsActive => Phase is InstallPhase.Preparing or InstallPhase.Downloading
        or InstallPhase.Installing or InstallPhase.Finalizing or InstallPhase.Verifying
        or InstallPhase.Patching or InstallPhase.Allocating;
}

public sealed class AppSettings
{
    /// <summary>Always on. Not in Settings.</summary>
    public bool CloseStoreClientsAfterLaunch { get; set; } = true;
    /// <summary>Always on. Prompt for missing redistributables on launch or install.</summary>
    public bool AutoInstallRedistributables { get; set; } = true;
    /// <summary>Always on. Not in Settings.</summary>
    public bool MinimizeWhilePlaying { get; set; } = true;
    /// <summary>Always true. Not a user toggle.</summary>
    public bool AntiCheatSafeMode { get; set; } = true;
    /// <summary>When true, Exo keeps motion short. When false, Exo plays its animations even if Windows reduce-animations is on.</summary>
    public bool ReduceMotion { get; set; }
    /// <summary>Always on. Chrome hides until an edge hover; pin insets the page.</summary>
    public bool FramelessMode { get; set; } = true;
    public bool FramelessPinTop { get; set; }
    public bool FramelessPinSide { get; set; }
    /// <summary>Shell text color: "white" or "grey".</summary>
    public string TextColour { get; set; } = "white";
    /// <summary>Shell text size: "small", "normal" or "large".</summary>
    public string TextSize { get; set; } = "normal";
    /// <summary>The page's background palette (Settings › General › Background): "black", "near", "grey" (the default), "windows" or "graphite".</summary>
    public string Background { get; set; } = "black";
    /// <summary>
    /// The choices the page makes and Exo keeps for it (Discord's look and streamer mode, the driver branch, the headphones
    /// worn, the Shaders order, Go Live's quality, ...), by key. Only the keys in <see cref="ExoLauncher.Services.PlayerData.UiPrefKeys"/>
    /// are kept.
    /// </summary>
    public Dictionary<string, System.Text.Json.JsonElement> UiPrefs { get; set; } = new(StringComparer.Ordinal);
    public string AppVersion { get; set; } = "1.0.0";
    /// <summary>Usage data is sent only after the player turns it on, in Settings › About and privacy › Privacy or the first run's privacy step.</summary>
    public bool SendUsageData { get; set; }
    /// <summary>Crash, freeze and error reports are sent only after the player turns them on; while off, one is only logged on this PC.</summary>
    public bool SendCrashReports { get; set; }
    /// <summary>A crash report may carry the scrubbed log lines around the error; Exo has no separate log upload.</summary>
    public bool SendDiagnosticLogs { get; set; }
    /// <summary>The player has answered the first run's privacy step, so it is not asked again.</summary>
    public bool PrivacyChoiceMade { get; set; }
    /// <summary>Optional override; null = auto <c>%LOCALAPPDATA%\ExoLauncher\Games</c>.</summary>
    public string? DefaultInstallRoot { get; set; }
    /// <summary>Always true — in-app update checks on start.</summary>
    public bool CheckForUpdates { get; set; } = true;
    /// <summary>Library sort: name | installed | recent | played | size | store.</summary>
    public string SortMode { get; set; } = "installed";
    /// <summary>Preferred exact store source for each canonical multi-store game. Local to this PC.</summary>
    public Dictionary<string, string> PreferredGameSources { get; set; } = new(StringComparer.Ordinal);
    /// <summary>Recently launched game ids (newest first, capped).</summary>
    public List<string> Recent { get; set; } = new();
    /// <summary>Last played timestamps by game id (ISO).</summary>
    public Dictionary<string, string> LastPlayed { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>True after the first-run launcher setup flow.</summary>
    public bool OnboardingComplete { get; set; }
    /// <summary>Per-game launch extras (args / cwd / admin). Never applied to anti-cheat titles.</summary>
    public Dictionary<string, GameLaunchOverride> LaunchOverrides { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>
    /// Exo-owned custom cover file names keyed by exact library source id.
    /// Device-local by design; account sync never reads this dictionary.
    /// </summary>
    public Dictionary<string, string> CustomCoverImages { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>Show demos, soundtracks, and tools on the library shelf.</summary>
    public bool ShowLibraryTools { get; set; }
    /// <summary>Exo's achievement pop-ups over the game when one unlocks.</summary>
    public bool AchievementBanners { get; set; } = true;
    /// <summary>How loud a banner's sound plays, 0 (silent) to 100.</summary>
    public int AchievementVolume { get; set; } = 60;
    public bool AchievementInClips { get; set; }
    public bool FpsCounter { get; set; }
    public string FpsCounterPosition { get; set; } = "right";
    public string FpsCounterSize { get; set; } = "regular";
    public List<string> FpsCounterItems { get; set; } = [];
    public bool FpsCounterHideOverBuiltIn { get; set; }
    public string? CaptureMicrophone { get; set; }
    public bool DiscordHostEnabled { get; set; } = true;
    public string? DiscordHostMode { get; set; }
    public string? DiscordHostAppPath { get; set; }
    /// <summary>Downloads Exo runs itself (Epic, GOG, Amazon) pause while a game runs and resume after it.</summary>
    public bool PauseDownloadsWhilePlaying { get; set; } = true;
    /// <summary>The PC stays awake while Exo downloads or installs a game or update, or warms shaders (<see cref="ExoLauncher.Helpers.KeepAwake"/>).</summary>
    public bool KeepAwakeDownloads { get; set; } = true;
    /// <summary>Download hours: downloads start only from this hour (0-23) until <see cref="DownloadHoursEnd"/>; null = any time.</summary>
    public int? DownloadHoursStart { get; set; }
    public int? DownloadHoursEnd { get; set; }
    /// <summary>
    /// Store clients (Steam, Epic) stay quiet: their notifications, sounds and pop-ups off, kept off, and put back exactly as they
    /// were when this is switched off (<see cref="ExoLauncher.Adapters.StoreQuietPass"/>, <see cref="ExoLauncher.Adapters.EpicQuietSettings"/>).
    /// </summary>
    public bool StoreClientsQuiet { get; set; } = true;
    /// <summary>Games from Epic, GOG and Amazon update by themselves while the PC is idle.</summary>
    public bool AutoUpdateGames { get; set; } = true;
    /// <summary>
    /// An earlier Exo hosted Lucid with itself (3.25 and before); read once by the move to Exo EQ
    /// (<see cref="ExoLauncher.Services.LucidRetire"/>), which then turns it off for good.
    /// </summary>
    public bool StartLucidWithExo { get; set; }
    /// <summary>Apps whose start with Windows Exo turned off (<see cref="ExoLauncher.Helpers.StartupApps"/>); one turned back on stays on.</summary>
    public List<string> StartupHandedToExo { get; set; } = [];
    /// <summary>Exo opens when Windows starts (the current user's Run key, <see cref="ExoLauncher.Services.StartWithWindows"/>); off until the player turns it on.</summary>
    public bool StartWithWindows { get; set; }
    public bool FreeGameNotices { get; set; } = true;
    public string WeatherMode { get; set; } = "auto";
    public string? WeatherPlaceName { get; set; }
    public string? WeatherPlaceDetail { get; set; }
    public double? WeatherPlaceLat { get; set; }
    public double? WeatherPlaceLon { get; set; }

    public bool CloseToTray { get; set; } = true;
    /// <summary>
    /// Retired with Exo's own OpenMouse bridge, read once by
    /// <see cref="ExoLauncher.Services.MouseBridgeRetirement"/> and then
    /// cleared: "exo" means Use Exo's bridge had stopped the OpenMouse Bridge app.
    /// </summary>
    public string? MouseBridge { get; set; }
    /// <summary>Retired: the OpenMouse Bridge app's Windows sign-in entry as Exo removed it.</summary>
    public string? MouseBridgeAppAutostart { get; set; }
    /// <summary>Retired: the OpenMouse Bridge app Exo stopped.</summary>
    public string? MouseBridgeAppPath { get; set; }
    /// <summary>Games hidden from the Library (card ids): out of its grid and Continue; Library's Hidden view lists them.</summary>
    public List<string> HiddenGames { get; set; } = [];
    /// <summary>
    /// Steam games (card ids) set to "Launch without anti-cheat" in Properties: Play starts Steam's own entry without it
    /// (NBA 2K26's "without EAC (offline only)"), and the game then counts as one without anti-cheat
    /// (<see cref="ExoLauncher.Services.AntiCheatCheck.WithoutAntiCheatLaunch"/>).
    /// </summary>
    public List<string> SteamWithoutAntiCheat { get; set; } = [];
    /// <summary>Games the player keeps out of Update games automatically (game ids): they update only when the player presses Update.</summary>
    public List<string> AutoUpdateOff { get; set; } = [];
    /// <summary>
    /// Each installed Steam game's overlay switch as Exo set it, by app id: "on" or "off", with "?" until
    /// Steam has it and "!" once the player changed it in Steam (<see cref="ExoLauncher.Adapters.SteamOverlayConfig.Plan"/>).
    /// </summary>
    public Dictionary<string, string> SteamOverlay { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>
    /// Pre-Exo <c>OverlayAppEnable</c> value per Steam account and app (<c>"&lt;accountId&gt;/&lt;appId&gt;"</c> -&gt; <c>"1"</c>,
    /// <c>"0"</c>, or <c>""</c> when the key was absent before Exo touched <c>localconfig.vdf</c>), so Exo can cleanly reverse its edits.
    /// </summary>
    public Dictionary<string, string> SteamOverlayPrior { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>
    /// Devices > controller > Sound in Windows: controllers' own speakers and microphones as Windows audio devices.
    /// Off by default: Exo turns them off whenever a controller connects, so Windows never switches your sound to one.
    /// </summary>
    public bool ControllerSound { get; set; }
    /// <summary>
    /// Steam Input values Exo wrote, by app id: "prior>set", so letting go puts the prior value back exactly; "!" once
    /// the player changed it in Steam (<see cref="ExoLauncher.Adapters.SteamInputConfig.Plan"/>).
    /// </summary>
    public Dictionary<string, string> SteamInput { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>
    /// Games that aren't Steam's, sent through Steam Input from their Properties (they read Xbox controllers only), by
    /// Exo game id: each starts as a Steam shortcut (<see cref="ExoLauncher.Adapters.SteamShortcuts"/>).
    /// </summary>
    public List<string> ThroughSteam { get; set; } = [];
    /// <summary>The shortcuts Exo added for them, by game id: "&lt;Steam's app id&gt;:&lt;stamp&gt;", with "!" after it once the player changed its Steam Input in Steam.</summary>
    public Dictionary<string, string> SteamShortcuts { get; set; } = new(StringComparer.OrdinalIgnoreCase);
    public Dictionary<string, System.Text.Json.JsonElement> SteamAccounts { get; set; } = new(StringComparer.Ordinal);
    /// <summary>A PlayStation controller has been on this PC while Exo ran: Properties offers Steam Input for games that aren't Steam's.</summary>
    public bool PlayStationPadSeen { get; set; }
    /// <summary>Exo has put Steam on its Beta Update (once; a player who leaves it in Steam stays off it).</summary>
    public bool SteamBetaJoined { get; set; }
    /// <summary>One-time startup cleanup/migration watermark already completed on this PC.</summary>
    public int StartupMigrationVersion { get; set; }
}

/// <summary>User-supplied launch extras for one library id.</summary>
public sealed class GameLaunchOverride
{
    public string? ExtraArgs { get; set; }
    public string? WorkingDirectory { get; set; }
    public bool RunAsAdmin { get; set; }

    public bool IsEmpty =>
        string.IsNullOrWhiteSpace(ExtraArgs) &&
        string.IsNullOrWhiteSpace(WorkingDirectory) &&
        !RunAsAdmin;
}
