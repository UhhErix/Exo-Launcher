using System.Text.RegularExpressions;

namespace ExoLauncher.Services;

/// <summary>
/// The one list of every file the player's choices live in, inside Exo's data folder. Backup, export and restore read only
/// this list (<see cref="LauncherBackup"/>); <see cref="Sync"/> says how each one reaches the player's other PCs, or why it
/// stays on this PC. Every other file name Exo uses is in <see cref="NotPlayerData"/> with why it is not the player's choice,
/// and a test reads every file name compiled into Exo and fails on one that is in neither list.
///
/// Secrets and tokens are never in a backup: they are sealed for this Windows user and listed under
/// <see cref="Why.Secret"/>.
/// </summary>
internal static class PlayerData
{
    /// <summary>What a backed-up file holds, which decides how it is checked before a restore writes it.</summary>
    internal enum Shape
    {
        /// <summary>One JSON object.</summary>
        JsonObject,
        /// <summary>One JSON array.</summary>
        JsonArray,
        /// <summary>A JSON object or array.</summary>
        Json,
        /// <summary>One JSON object a line; a torn line is dropped.</summary>
        JsonLines,
        /// <summary>A Riot ID (Name#Tag) as plain text.</summary>
        RiotId,
        /// <summary>A PNG or JPEG picture, as its name says.</summary>
        Picture,
        /// <summary>A Windows scheduled task as Windows exports it (XML).</summary>
        TaskXml,
        /// <summary>A Windows shortcut (.lnk), kept as what it does (ShellLinkFile.Link as JSON), never its bytes.</summary>
        Shortcut,
        /// <summary>A game's own settings file as Exo first found it: any bytes.</summary>
        Bytes,
    }

    /// <summary>
    /// One file, or one kind of file, the player's choices live in.
    /// <paramref name="Path"/> is its place in the data folder with forward slashes; a <c>*</c> stands for one file name part
    /// (letters, digits, '.', '-' and '_', starting with a letter or digit). <paramref name="ChosenBySettings"/>: only the
    /// files settings.json names are copied (a picture the cache holds but no setting uses stays out).
    /// <paramref name="Found"/> are the files as Exo's code names them ("path@Type"), for the test that keeps the list whole.
    /// <paramref name="OfThisMachine"/>: an undo record of what Exo wrote into this PC's games; a restore of another PC's backup leaves it out.
    /// </summary>
    internal sealed record PlayerFile(string Path, Shape Shape, long MaxBytes, string Sync, string[] Found, bool ChosenBySettings = false, string? Match = null, bool OfThisMachine = false)
    {
        internal Regex Pattern { get; } = new(Match ?? "^" + Regex.Escape(Path).Replace(@"\*", "[A-Za-z0-9][A-Za-z0-9._-]{0,159}") + @"\z", RegexOptions.CultureInvariant);

        /// <summary>The folder part of the path, when the file name is a pattern.</summary>
        internal string Folder => Path.Contains('/') ? Path[..Path.LastIndexOf('/')] : "";

        internal bool IsBinary => Shape is Shape.Picture or Shape.Bytes;

        internal IEnumerable<(string Path, string Place)> Claims => Found.Select(use => (use[..use.IndexOf('@')], use[(use.IndexOf('@') + 1)..]));
    }

    private const long Small = 4L * 1024 * 1024;
    private const long Large = 64L * 1024 * 1024;

    /// <summary>How a file reaches the player's other PCs (the account sync), or why it stays on this PC.</summary>
    internal static class Sync
    {
        internal const string Settings = "the synced part of the settings item (AccountSyncMap.SyncedSettings), uiPrefs one key at a time";
        internal const string Log = "an item per entry, merged by entry id";
        internal const string Cover = "a cover item per game and its picture when it fits one item";
        internal const string Wishlist = "a wish item per game, a removal as a deletion";
        internal const string Choice = "a choice item, newest wins";
        internal const string ThisPc = "this PC only";
    }

    internal static readonly PlayerFile[] Files =
    [
        new("settings.json", Shape.JsonObject, Small, Sync.Settings, ["settings.json@PathHelper", "settings.json@LauncherBackup"]),
        new("playtime.json", Shape.JsonObject, Large, Sync.Log + " (playtime)", ["playtime.json@PlaytimeService", "playtime.json@LauncherBackup"]),
        new("reported-hours.json", Shape.JsonObject, Small, Sync.Log + " (playtime-seed)", ["reported-hours.json@ReportedHours"]),
        new("riot-ledger/*.jsonl", Shape.JsonLines, Large, Sync.Log + " (riot-ledger)", ["riot-ledger/unassigned.jsonl@RiotLedger"],
            Match: @"^riot-ledger/(?:[0-9a-f]{20}|unassigned)\.jsonl\z"),
        new("riot-id.txt", Shape.RiotId, 1024, Sync.Choice + " (riot-id)", ["riot-id.txt@RiotIdStore"]),
        new("riot-matches.json", Shape.JsonObject, Large, Sync.ThisPc + ": accumulated Riot match durations read on this PC", ["riot-matches.json@RiotLocalMatchHistory"]),
        new("exo-imported-lifetime.json", Shape.JsonObject, Small, Sync.ThisPc + ": the tracker.gg hours from before the ledger, which become a Riot ID's ledger seed when that ID is used", ["exo-imported-lifetime.json@RiotLedger"]),
        new("window-placement.json", Shape.JsonObject, Small, Sync.ThisPc + ": the window's place on this PC's screens", ["window-placement.json@WindowPlacementStore"]),
        new("notes/notes.json", Shape.JsonObject, Small, Sync.ThisPc + ": notes stay on this PC", []),
        new("covers/custom-cover-*", Shape.Picture, GameCoverImageStore.MaxBytes, Sync.Cover, [], ChosenBySettings: true),
        new("covers/folder-art-*", Shape.Picture, FolderArtStore.MaxBytes, Sync.ThisPc + ": a folder picture is too big for one item; the folder itself syncs with the settings", [], ChosenBySettings: true),
        new("installed-games.json", Shape.JsonObject, Small, Sync.ThisPc + ": the games' folders are this PC's", ["installed-games.json@InstalledGameCatalog"]),
        new("store/wishlist-v2.json", Shape.JsonArray, Small, Sync.Wishlist, ["wishlist-v2.json@StoreService"]),
        new("web-client-preferences.json", Shape.JsonObject, 64 * 1024, Sync.Choice + " (music-service); the permission answers stay on this PC", ["web-client-preferences.json@WebClientPreferences"]),
        new("keyboard-backups/*.json", Shape.JsonObject, Small, Sync.ThisPc + ": Wooting keyboard profile backups saved on this PC", []),
        new("keep.json", Shape.JsonObject, Small, Sync.ThisPc + ": what Exo wrote into this PC's games and settings, and what it has seen since, to read back, watch and put back; its paths and ids mean nothing on another PC, and a line the player kept as theirs on one PC is no evidence on another", ["keep.json@Keep"], OfThisMachine: true),
        new("startup-removed/*", Shape.TaskXml, Small, Sync.ThisPc, []),
        new("startup-removed/*/*", Shape.Shortcut, Small, Sync.ThisPc, []),
    ];

    /// <summary>One of the page's choices and where it belongs: <paramref name="Syncs"/> to every PC of the player's, or to this PC, and why.</summary>
    internal sealed record UiPref(string Key, bool Syncs, string Why);

    /// <summary>
    /// The page's own choices Exo keeps in settings.json (AppSettings.UiPrefs, ui/src/lib/uiPrefs.ts), each at most
    /// <see cref="MaxUiPrefBytes"/> of JSON. A key not listed is refused, so a choice never lands somewhere a backup misses.
    /// Every one is backed up; only the choices about the player sync, one key at a time (AccountSyncMap). A choice about this
    /// PC's hardware stays on it: another PC must never install a driver or pick a device because this one did.
    /// </summary>
    internal static readonly UiPref[] UiPrefs =
    [
        new("discord", Syncs: true, "Discord's look, text size and streamer mode: how the player likes Discord"),
        new("discordCamera", Syncs: false, "the camera chosen for Discord: a device id of this PC"),
        new("discordPerformance", Syncs: true, "Discord's Performance mode: a look the player chose"),
        new("driverBranch", Syncs: false, "Game Ready or Studio: decides the driver Exo installs on this PC's GPU"),
        new("wearing", Syncs: false, "the headphones worn on this PC's jack"),
        new("shadersOrder", Syncs: true, "the order the player wants games' shaders built in"),
        new("goLiveQuality", Syncs: false, "Go Live's resolution and rate, which fit this PC's screen and upload"),
        new("goLivePreview", Syncs: true, "whether the player's own stream shows as a tile: a look"),
        new("voiceChat", Syncs: true, "whether the call's chat panel shows: a look"),
        new("discordPinnedDms", Syncs: true, "pinned Discord DM channel ids, in pinned order"),
        new("tourSeen", Syncs: true, "whether the player completed or skipped the guided tour"),
        new("setupProgress", Syncs: false, "per-PC setup stage states: pending, done or skipped, comma separated"),
    ];

    internal static readonly string[] UiPrefKeys = [.. UiPrefs.Select(pref => pref.Key)];

    internal static bool UiPrefSyncs(string key) => UiPrefs.Any(pref => pref.Key == key && pref.Syncs);

    internal const int MaxUiPrefBytes = 16 * 1024;

    /// <summary>The entry a backed-up name belongs to: the first that matches, so an exact name wins over a pattern.</summary>
    internal static PlayerFile? Of(string name)
    {
        // A file half written (.tmp) is never the player's choice.
        if (name.Length == 0 || name.Length > 260 || name.Contains('\\') || name.Contains("..", StringComparison.Ordinal)
            || name.EndsWith(".tmp", StringComparison.OrdinalIgnoreCase)) return null;
        foreach (var file in Files)
        {
            if (!file.Pattern.IsMatch(name)) continue;
            // A pattern's shape is part of its name: a task export is .xml, a shortcut .lnk, a picture .png or .jpg.
            var fits = file.Shape switch
            {
                Shape.TaskXml => name.EndsWith(".xml", StringComparison.Ordinal),
                Shape.Shortcut => name.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase),
                Shape.Picture => name.EndsWith(".png", StringComparison.Ordinal) || name.EndsWith(".jpg", StringComparison.Ordinal),
                _ => true,
            };
            if (fits) return file;
        }
        return null;
    }

    /// <summary>Why a file Exo keeps is not the player's choice.</summary>
    internal enum Why
    {
        /// <summary>A token, key or sign-in, sealed for this Windows user: never in a plain backup.</summary>
        Secret,
        /// <summary>Exo can fetch or work it out again.</summary>
        Cache,
        /// <summary>This PC's own state: a queue, a log, a marker, what a run was doing.</summary>
        ThisPc,
        /// <summary>Another program's file that Exo reads or writes in that program's place.</summary>
        Elsewhere,
        /// <summary>A file an older Exo kept, which this one only removes.</summary>
        Retired,
        /// <summary>A file in what Exo installs or downloads (a tool's manifest, a licence).</summary>
        Shipped,
    }

    /// <summary>
    /// A file Exo's code names that is not the player's choice: its path as the code builds it (the folders named right before
    /// the file), the types that name it, why, and its own reason in a few words.
    /// </summary>
    internal sealed record NotPlayers(string Path, string Places, Why Why, string Reason)
    {
        internal IEnumerable<(string Path, string Place)> Claims => Places.Split(',').Select(place => (Path, place.Trim()));
    }

    /// <summary>Every other file Exo's code names, each with why it is not the player's choice.</summary>
    internal static readonly NotPlayers[] NotPlayerData =
    [
        // Tokens, keys and sign-ins, sealed for this Windows user: never in a plain backup.
        new("account-session.bin", "AccountSessionStore", Why.Secret, "the Exo account session token, sealed with DPAPI"),
        new("auth.json", "GogAuthService", Why.Secret, "GOG's sign-in tokens as Exo keeps them"),
        new("credentials.json", "GogAuthService", Why.Secret, "GOG's refresh token for gogdl"),
        new("gogdl/credentials.json", "GogAuthService", Why.Secret, "gogdl's own copy of the GOG tokens"),
        new("heroic/gog_store/auth.json", "GogAuthService", Why.Secret, "Heroic's GOG sign-in, read to sign in once"),
        new("discord-accounts.bin", "DiscordAccounts", Why.Secret, "the Discord accounts' tokens, sealed with DPAPI"),
        new("discord-client.bin", "DiscordToken", Why.Secret, "the Discord session token, sealed with DPAPI"),
        new("voice/my-voice.bin", "Voiceprint", Why.Secret, "the learned voiceprint, sealed with DPAPI and learned again by itself"),
        new("my-voice-enroll.bin", "VoiceModels", Why.Secret, "the short voice isolation sample, sealed with DPAPI"),
        new("steam-account.bin", "StoreSecretVault", Why.Secret, "the Steam sign-in, sealed with DPAPI"),
        // What Exo fetches or works out again.
        new(".local.jpg", "CoverArtService", Why.Cache, "a store cover saved beside the cache"),
        new(".local_2x.jpg", "CoverArtService", Why.Cache, "a store cover at double size"),
        new("_2x.jpg", "CoverArtService", Why.Cache, "a store picture's double-size copy"),
        new("_card.png", "CoverArtService", Why.Cache, "a cover cut to a card, made again from the cover"),
        new("cover.jpg", "CoverArtService", Why.Cache, "a game's own JPEG cover in its folder, read for art"),
        new("cover.png", "CoverArtService", Why.Cache, "a game's own PNG cover in its folder, read for art"),
        new("icon.png", "CoverArtService", Why.Cache, "a game's own icon in its folder"),
        new("library.jpg", "CoverArtService", Why.Cache, "a game's own library picture in its folder"),
        new("library_600x900.jpg", "CoverArtService", Why.Cache, "Steam's portrait cover in Steam's cache"),
        new("library_600x900_2x.jpg", "CoverArtService", Why.Cache, "Steam's portrait cover at double size"),
        new("library_capsule.jpg", "CoverArtService", Why.Cache, "Steam's capsule picture"),
        new("library_capsule_2x.jpg", "CoverArtService", Why.Cache, "Steam's capsule picture at double size"),
        new("library_header_2x.jpg", "CoverArtService", Why.Cache, "Steam's library header at double size"),
        new("library_hero.jpg", "CoverArtService", Why.Cache, "Steam's hero picture"),
        new("library_hero_2x.jpg", "CoverArtService", Why.Cache, "Steam's hero picture at double size"),
        new("poster.png", "CoverArtService", Why.Cache, "a game's own poster in its folder"),
        new("banner-fill-verdicts.json", "CoverArtService", Why.Cache, "which covers fill a banner, worked out again from the pictures"),
        new("title-steam-map.json", "CoverArtService", Why.Cache, "titles matched to Steam apps for covers"),
        new("cover-misses.json", "CoverMissMemory", Why.Cache, "games no cover was found for, asked again later"),
        new("image.png", "DiscordImages", Why.Cache, "a Discord picture's file name while it is saved"),
        new("achievements.json", "AchievementService", Why.Cache, "achievements read from the stores"),
        new("epic-owned.json", "EpicAdapter", Why.Cache, "the Epic games owned, read again from Epic"),
        new("epic-playtime.json", "EpicPlaytime", Why.Cache, "Epic's own playtime readings"),
        new("foryou-v1.json", "StoreService", Why.Cache, "the Store's picks for you, made again from your library"),
        new("gog-owned.json", "GogOwnedLibraryService", Why.Cache, "the GOG games owned, read again from GOG"),
        new("home-v2.json", "StoreService", Why.Cache, "an older Store home page, removed"),
        new("home-v3.json", "StoreService", Why.Cache, "an older Store home page, removed too"),
        new("home-v4.json", "StoreService", Why.Cache, "the previous Store home page, removed"),
        new("home-v5.json", "StoreService", Why.Cache, "the Store home page as last loaded"),
        new("home.json", "StoreService", Why.Cache, "the first Store home page, removed"),
        new("items-v3.json", "StoreService", Why.Cache, "Steam's public facts about games the Store showed"),
        new("tags-v1.json", "StoreService", Why.Cache, "Steam's tag names"),
        new("titles-v1.json", "StoreService", Why.Cache, "game titles the Store's picks are made from"),
        new("library-cache.json", "PathHelper", Why.Cache, "the library as last scanned, scanned again"),
        new("runtimes-graphics.json", "DependencyService", Why.Cache, "the graphics runtimes found on this PC"),
        new("dotnet-releases.json", "DependencyService", Why.Cache, "Microsoft's .NET release list as fetched"),
        new("steam-app-types.json", "SteamStoreAppTypes", Why.Cache, "which Steam apps are games, demos or tools"),
        new("steam-family.json", "SteamFamilyShares", Why.Cache, "Steam family-shared games as read: ids, names and owners' account ids"),
        new("steam-owned.json", "SteamOwnershipCatalog", Why.Cache, "the Steam games owned, read again from Steam"),
        new("discord/web-build.txt", "DiscordRest", Why.Cache, "Discord's web build number, read again"),
        new("whats-new.json", "AppUpdateService", Why.Cache, "the next version's What's New, fetched with the update"),
        // This PC's own state, or Windows, driver and client values with what they held before: a Windows reinstall resets
        // them, so the way back means nothing on a new install. Optimize's undo data is different: games' files outlive Windows.
        new("account-sync-pending.json", "AccountSyncHost", Why.ThisPc, "changes waiting for a sign-in to sync"),
        new("account-sync.json", "AccountSyncHost,AccountSyncStore", Why.ThisPc, "the sync queue and cursor for the account"),
        new("backup-answered.txt", "LauncherBackup", Why.ThisPc, "this install answered the restore offer"),
        new("backup-device.txt", "LauncherBackup", Why.ThisPc, "this PC's short id in backup names"),
        new("backup-last.json", "LauncherBackup", Why.ThisPc, "how this PC's last backup went, for Settings"),
        new("consent.json", "Telemetry", Why.ThisPc, "the old telemetry answer, no longer read"),
        new("install.json", "Telemetry", Why.ThisPc, "this install's random telemetry id"),
        new("queue.jsonl", "Telemetry", Why.ThisPc, "telemetry events waiting to be sent"),
        new("sent.jsonl", "Telemetry", Why.ThisPc, "telemetry events already sent"),
        new("crash-report-limit.json", "CrashReportLimiter", Why.ThisPc, "how many crash reports went out today"),
        new("device-id.txt", "AccountDevice", Why.ThisPc, "legacy per-folder device id read to map earlier sessions onto this PC"),
        new("download-intents.json", "LaunchOrchestrator", Why.ThisPc, "downloads queued on this PC"),
        new("epic-quiet.json", "EpicQuietSettings", Why.ThisPc, "Epic's settings before Exo quieted them"),
        new("exo-download-pause.json", "GameSessionDownloadPause", Why.ThisPc, "BITS jobs and Windows Update services paused during a game session so they restore after a crash"),
        new("exo-shared.json", "WebViewHostProfile", Why.ThisPc, "marks the shared WebView profile"),
        new("last-exo-version.txt", "WebViewCacheCleaner", Why.ThisPc, "the version whose WebView cache was cleared"),
        new("legacy-task-cleanup-v1.json", "ExoScheduledTaskCleanup", Why.ThisPc, "old scheduled tasks already removed"),
        new("retry.json", "GogOwnedLibraryService", Why.ThisPc, "a GOG library read to try again"),
        new("games.json", "WebHostBridge", Why.ThisPc, "the shader engine's game list and Steam's controller folder file name"),
        new("steam-offline.json", "SteamLoginUsers", Why.ThisPc, "Steam's offline values before Exo set them"),
        new("update-pending.json", "UpdateStartupHealth", Why.ThisPc, "an update waiting for its health check"),
        new("update-result.json", "UpdateOutcome", Why.ThisPc, "how the last update went"),
        new("launch-handoff.json", "UpdateHandOff", Why.ThisPc, "a launch handed to the next Exo across an update"),
        new("staged-update.json", "AppUpdateService", Why.ThisPc, "the update installer kept for after a game"),
        new("skipped-update.json", "AppUpdateService", Why.ThisPc, "the update that did not take, not offered again by itself"),
        new("delta-failed.json", "AppUpdateService", Why.ThisPc, "the version whose file-level update failed, so its next try uses the installer"),
        new("app-file-hashes.json", "AppFileHashes,AppUpdateService", Why.Cache, "the SHA-256 of each installed app file, for the next file-level update"),
        // Another program's files that Exo reads or writes in that program's place.
        new("GameUserSettings.ini", "EpicPlaytime", Why.Elsewhere, "an Unreal game's own settings"),
        new("Settings.json", "DependencyService", Why.Elsewhere, "an anti-cheat's own settings file"),
        new("results.txt", "DependencyService", Why.Elsewhere, "a runtime installer's results"),
        new("RiotLocalMachine.ini", "RiotAccounts", Why.Elsewhere, "the Riot client's machine settings"),
        new("update-status.json", "RiotProductMetadata", Why.Elsewhere, "the Riot client's update status"),
        new("achievement_progress.json", "SteamLibraryCacheAchievementProvider", Why.Elsewhere, "Steam's achievement progress cache"),
        new("connection_log.txt", "SteamOutage", Why.Elsewhere, "Steam's connection log"),
        new("steamui_login.txt", "SteamOutage", Why.Elsewhere, "Steam's sign-in log"),
        new("gameprocess_log.txt", "SteamGameProcessLog", Why.Elsewhere, "Steam's game process log"),
        new("gameprocess_log.previous.txt", "SteamGameProcessLog", Why.Elsewhere, "Steam's previous game process log"),
        new("logs/gameprocess_log.txt", "SteamGameProcessLog", Why.Elsewhere, "Steam's game process log in its logs folder"),
        new("logs/bootstrap_log.txt", "SteamClientUpdate", Why.Elsewhere, "Steam's bootstrap log"),
        new("logs/content_log.txt", "SteamContentLogProgress,WebHostBridge", Why.Elsewhere, "Steam's download log"),
        new("config.ini", "WebHostBridge", Why.Elsewhere, "a Steam controller or RE Engine game config file"),
        new("version.json", "WebHostBridge", Why.Elsewhere, "the Epic SDK's version file in a game"),
        new("installed.json", "EpicAdapter,NileCli,NileJobEvidence,WebHostBridge", Why.Elsewhere, "Legendary's, Nile's and a driver package's installed list"),
        new("assets.json", "EpicAdapter", Why.Elsewhere, "Legendary's asset list"),
        new("user.json", "EpicAccounts,EpicLegendaryAchievementProvider,EpicPlaytime,NileCli", Why.Elsewhere, "Legendary's and Nile's signed-in user"),
        new("legendary/user.json", "EpicLegendaryAchievementProvider,EpicPlaytime", Why.Elsewhere, "Legendary's user file in its folder"),
        new("ExoLauncher/legendary/user.json", "EpicPlaytime", Why.Elsewhere, "Legendary's user file in Exo's copy of its folder"),
        new("installations.jsonl", "EpicLauncherV2,EpicClassicManifests,LibraryWatchers", Why.Elsewhere, "the Epic launcher's installations list"),
        new("Epic/UnrealEngineLauncher/LauncherInstalled.dat", "EpicClassicManifests", Why.Elsewhere, "the classic Epic launcher's installed list"),
        new("cache/prod/catalog-cache.json", "EpicCatCacheArt,EpicLauncherV2", Why.Elsewhere, "the Epic launcher's catalog cache"),
        new("cache/prod/engines-cache.json", "EpicLauncherV2", Why.Elsewhere, "the Epic launcher's engines cache"),
        new("cache/prod/tools-cache.json", "EpicLauncherV2", Why.Elsewhere, "the Epic launcher's tools cache"),
        new("download/history.json", "EpicLauncherV2", Why.Elsewhere, "the Epic launcher's download history"),
        new("settings/app-settings.json", "EpicQuietSettings", Why.Elsewhere, "the Epic launcher's app settings"),
        new("current_user.json", "NileCli", Why.Elsewhere, "Nile's signed-in Amazon user"),
        new("library.json", "AmazonAdapter,GogAdapter,LocalOwnedSources,NileCli,NileJobEvidence", Why.Elsewhere, "the Amazon, GOG and other clients' library files"),
        new("gog/library.json", "GogAdapter", Why.Elsewhere, "the GOG library in Heroic's folder"),
        new("heroic/gog_store/library.json", "GogAdapter", Why.Elsewhere, "Heroic's GOG library"),
        new("heroic/store_cache/gog_library.json", "GogdlCli", Why.Elsewhere, "Heroic's GOG library cache"),
        new("galaxy-2.0.db", "GogGalaxySqlite", Why.Elsewhere, "GOG Galaxy's database"),
        new("ownership.json", "GogOwnedLibraryService,LocalOwnedSources", Why.Elsewhere, "a client's list of owned games"),
        new("butler.db", "ItchButlerDb", Why.Elsewhere, "the itch app's database"),
        new("itch/db/butler.db", "ItchButlerDb", Why.Elsewhere, "the itch app's database in its folder"),
        new("entitlements.json", "LocalOwnedSources", Why.Elsewhere, "a client's entitlements file"),
        new("game-data.json", "LocalOwnedSources", Why.Elsewhere, "a client's game data file"),
        new("launcher_accounts.json", "LocalOwnedSources", Why.Elsewhere, "a launcher's accounts file"),
        new("LocalState/library.json", "LocalOwnedSources", Why.Elsewhere, "a Store app's library in its LocalState"),
        new("LocalState/owned.json", "LocalOwnedSources", Why.Elsewhere, "a Store app's owned list in its LocalState"),
        new("title.json", "LocalOwnedSources", Why.Elsewhere, "a client's title file"),
        new("titles.json", "LocalOwnedSources", Why.Elsewhere, "a client's titles file"),
        new("fuel.json", "OfficialInstalledLibraries", Why.Elsewhere, "an Amazon game's fuel file"),
        new("install.dat", "OfficialInstalledLibraries", Why.Elsewhere, "a client's install record"),
        new("game_info.xml", "OfficialInstalledLibraries", Why.Elsewhere, "a game's info file from its client"),
        new("wgc_gameinfo.xml", "OfficialInstalledLibraries", Why.Elsewhere, "a Wargaming game's info file"),
        new("index.json", "MainWindow", Why.Elsewhere, "Exo Capture's index of clips"),
        new("settings.json", "MainWindow", Why.Elsewhere, "Exo Capture's own settings and NVIDIA Overlay's settings.json"),
        new(".product.db", "AntiCheatCheck", Why.Elsewhere, "names Exo looks for in a game's folder to recognise anti-cheat; Exo never writes them"),
        new("ACE-Base.dat", "AntiCheatCheck", Why.Elsewhere, "names Exo looks for in a game's folder to recognise anti-cheat; Exo never writes them"),
        new("equ8_conf.json", "AntiCheatCheck", Why.Elsewhere, "names Exo looks for in a game's folder to recognise anti-cheat; Exo never writes them"),
        // What an older Exo kept, which this one only removes.
        new("auth.bin", "LegacyProfileDataCleanup", Why.Retired, "the 3.4 account's session"),
        new("cider-api.bin", "LegacyProfileDataCleanup", Why.Retired, "the old Cider key"),
        new("device-profiles.json", "LegacyProfileDataCleanup", Why.Retired, "old device profiles"),
        new("devices-last-good.json", "LegacyProfileDataCleanup", Why.Retired, "old devices' last good state"),
        new("discover-us-v1.json", "LegacyProfileDataCleanup", Why.Retired, "an old Discover page"),
        new("exo-profile-state.json", "LegacyProfileDataCleanup", Why.Retired, "an old profile state"),
        new("gg-deals.bin", "LegacyProfileDataCleanup", Why.Retired, "the old GG.deals key"),
        new("igdb-twitch-access.bin", "LegacyProfileDataCleanup", Why.Retired, "the old IGDB access token"),
        new("igdb-twitch-client-id.bin", "LegacyProfileDataCleanup", Why.Retired, "the old IGDB client id"),
        new("igdb-twitch-client-secret.bin", "LegacyProfileDataCleanup", Why.Retired, "the old IGDB client secret"),
        new("igdb-twitch-refresh.bin", "LegacyProfileDataCleanup", Why.Retired, "the old IGDB refresh token"),
        new("igdb-twitch-until.bin", "LegacyProfileDataCleanup", Why.Retired, "the old IGDB token's expiry"),
        new("itad.bin", "LegacyProfileDataCleanup", Why.Retired, "the old IsThereAnyDeal key"),
        new("itch-api.bin", "LegacyProfileDataCleanup", Why.Retired, "the old itch.io key"),
        new("items-v1.json", "StoreService", Why.Retired, "the first Store facts file"),
        new("items-v2.json", "StoreService", Why.Retired, "the second Store facts file"),
        new("mouse-profiles.json", "LegacyProfileDataCleanup", Why.Retired, "the old mouse profiles file"),
        new("openmouse-games.json", "LegacyProfileDataCleanup", Why.Retired, "the old OpenMouse game links"),
        new("openxbl.bin", "LegacyProfileDataCleanup", Why.Retired, "the old OpenXBL key"),
        new("spotify-client-id.bin", "LegacyProfileDataCleanup", Why.Retired, "the old Spotify client id"),
        new("spotify-queries.json", "LegacyProfileDataCleanup", Why.Retired, "old Spotify searches"),
        new("spotify-tokens.bin", "LegacyProfileDataCleanup", Why.Retired, "the old Spotify tokens"),
        new("steam-web-api.bin", "LegacyProfileDataCleanup", Why.Retired, "the old Steam Web API key"),
        new("steamgriddb.bin", "LegacyProfileDataCleanup", Why.Retired, "the old SteamGridDB key"),
        new("store-metadata.json", "LegacyProfileDataCleanup", Why.Retired, "old store metadata"),
        new("tracker-id-destiny2.txt", "LegacyProfileDataCleanup", Why.Retired, "an old Destiny 2 tracker id"),
        new("tracker-id-r6siege.txt", "LegacyProfileDataCleanup", Why.Retired, "an old Rainbow Six tracker id"),
        new("xbox-signin.bin", "LegacyProfileDataCleanup", Why.Retired, "the old Xbox sign-in"),
        // Files in what Exo installs or downloads.
        new("files.json", "AppFiles,AppUpdateService", Why.Shipped, "a release's file list, read from the update address for a file-level update"),
        new("payload-manifest.json", "AppUpdateService", Why.Shipped, "the installer's list of the app folder's files"),
        new("payload-manifest.json", "AppFiles", Why.Shipped, "the installer's list of the app folder's files"),
        new("LICENSE.txt", "WebExtensionManifest", Why.Shipped, "an extension's licence"),
        new("SOURCE.txt", "WebExtensionManifest", Why.Shipped, "an extension's source note"),
        new("manifest.json", "WebExtensions", Why.Shipped, "an extension's manifest"),
        new("Assets/Overlay/sample-icon.png", "AchievementIconCache", Why.Shipped, "the sample achievement icon Exo ships"),
        new("oauth-clients.json", "NativeAuthProviders", Why.ThisPc, "optional official OAuth client IDs configured for native provider sign-in"),    ];

    /// <summary>Every (path, type) the two lists claim.</summary>
    internal static IEnumerable<(string Path, string Place)> AllClaims() =>
        Files.SelectMany(file => file.Claims).Concat(NotPlayerData.SelectMany(entry => entry.Claims));

    /// <summary>How many entries claim a file as the code at that type names it (one is right).</summary>
    internal static int Claims(string path, string place) => AllClaims().Count(claim => claim.Path == path && claim.Place == place);
}
