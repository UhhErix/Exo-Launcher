using System.Runtime.InteropServices;
using ExoLauncher.Helpers;
using Microsoft.Win32.SafeHandles;

namespace ExoLauncher.Services;

internal sealed record JunkEnvironment(
    string LocalAppData,
    string RoamingAppData,
    string LocalLowAppData,
    string UserProfile,
    string Temp,
    string Windows,
    string ProgramData,
    string ProgramFilesX86,
    string ExoDataDir,
    string? SteamRoot = null)
{
    internal static JunkEnvironment Current()
    {
        var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var localLow = Path.Combine(Path.GetDirectoryName(local) ?? local, "LocalLow");
        return new(
            local,
            Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            localLow,
            Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),
            Path.GetTempPath().TrimEnd('\\', '/'),
            Environment.GetFolderPath(Environment.SpecialFolder.Windows),
            Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
            PathHelper.AppDataDir,
            Adapters.SteamInstallation.ResolveRoot());
    }
}

internal sealed record JunkTargetRoot(
    string BoundaryRoot,
    string TargetPath,
    string[]? Patterns = null,
    bool Recursive = true,
    bool SingleFile = false,
    bool PruneEmptyDirs = true);

internal sealed record JunkCleanRule(
    string Id,
    string CategoryId,
    string Name,
    string Description,
    IReadOnlyList<string> Patterns,
    TimeSpan MinAge,
    TimeSpan AutoMinAge,
    bool DirectoryAgeGuard,
    bool AutoSafe,
    IReadOnlyList<string> OwnerProcesses,
    Func<JunkEnvironment, IReadOnlyList<JunkTargetRoot>> ResolveTargets);

internal sealed record JunkCategorySpec(string Id, string Name, string Detail, bool AutoSafe);

internal sealed record JunkRulePreview(
    string RuleId,
    string CategoryId,
    string RuleName,
    long Bytes,
    int Files,
    int SkippedRecent,
    int SkippedProtected,
    int SkippedLocked,
    int SkippedReparse,
    IReadOnlyList<string> MatchedDirectories);

internal sealed record JunkCategoryPreview(
    string Id,
    string Name,
    string Detail,
    long Bytes,
    int Files,
    bool AutoSafe,
    IReadOnlyList<JunkRulePreview> Rules);

internal sealed record JunkRuleCleanResult(
    string RuleId,
    string RuleName,
    long BytesReclaimed,
    int FilesDeleted,
    int FilesSkippedLocked,
    int FilesSkippedProtected,
    int FilesSkippedReparse,
    int FilesSkippedRecent,
    bool SkippedOwnerRunning);

internal sealed record JunkCleanOutcome(
    string CategoryId,
    long BytesReclaimed,
    int FilesDeleted,
    int FilesSkippedLocked,
    int FilesSkippedProtected,
    int FilesSkippedReparse,
    int FilesSkippedRecent,
    IReadOnlyList<JunkRuleCleanResult> Rules);

internal static partial class JunkCleanCatalog
{
    private const uint DeleteAccess = 0x00010000;
    private const uint FileShareAll = 0x7;
    private const uint OpenExisting = 3;
    private const uint FileFlagOpenReparsePoint = 0x00200000;

    internal static readonly string[] ChromiumProfileCacheLeaves =
    [
        @"Cache\Cache_Data",
        @"Code Cache\js",
        @"Code Cache\wasm",
        "GPUCache",
        "DawnCache",
        "DawnGraphiteCache",
        "DawnWebGPUCache",
        "GrShaderCache",
        "GraphiteDawnCache",
        "ShaderCache",
        @"Service Worker\CacheStorage",
        @"Service Worker\ScriptCache",
    ];

    internal static readonly string[] ChromiumRootShaderLeaves =
    [
        "GrShaderCache",
        "GraphiteDawnCache",
        "ShaderCache",
    ];

    internal static readonly string[] DiscordCacheLeaves =
    [
        @"Cache\Cache_Data",
        @"Code Cache\js",
        @"Code Cache\wasm",
        "GPUCache",
        "DawnCache",
        "DawnGraphiteCache",
        "DawnWebGPUCache",
    ];

    internal static readonly string[] IdeCacheLeaves =
    [
        @"Cache\Cache_Data",
        "CachedData",
        @"Code Cache\js",
        @"Code Cache\wasm",
        "GPUCache",
        "DawnCache",
        "DawnGraphiteCache",
        "DawnWebGPUCache",
        "logs",
    ];

    private static readonly string[][] ExtraProtectedSegments =
    [
        ["Local Storage"],
        ["Session Storage"],
        ["Local Extension Settings"],
        ["Sync Extension Settings"],
        ["Extension State"],
        ["IndexedDB"],
        ["Sessions"],
        ["Bookmarks"],
        ["History"],
        ["Web Data"],
        ["Preferences"],
        ["Secure Preferences"],
        ["Network", "Cookies"],
        ["User", "globalStorage"],
        ["User", "workspaceStorage"],
        ["steamapps"],
        ["userdata"],
    ];

    private static readonly HashSet<string> ProtectedSqliteStems = new(StringComparer.OrdinalIgnoreCase)
    {
        "cookies", "places", "favicons", "formhistory", "permissions", "content-prefs", "webappsstore",
    };

    private static readonly HashSet<string> ProtectedJsonStems = new(StringComparer.OrdinalIgnoreCase)
    {
        "logins", "auth", "credentials",
    };

    private static readonly HashSet<string> ProtectedDbStems = new(StringComparer.OrdinalIgnoreCase)
    {
        "key4", "cert9", "key3", "cert8",
    };

    private static readonly HashSet<string> ProtectedTomlStems = new(StringComparer.OrdinalIgnoreCase)
    {
        "credentials", "config",
    };

    internal static readonly IReadOnlyList<JunkCategorySpec> Categories =
    [
        new("temp", "Temporary files", "Left by installers and apps, a day old or more", AutoSafe: true),
        new("crash", "Crash dumps and error reports", "Kept after an app, game, or Windows crash", AutoSafe: true),
        new("thumbs", "Thumbnail and icon cache", "Picture and icon previews Explorer makes again as you browse", AutoSafe: true),
        new("exo", "Exo's old backups and stale caches", "Copies of Exo set aside by an update, stale rotated logs, and old WebView caches", AutoSafe: true),
        new("updates", "Windows Update and Delivery caches", "Old update downloads and Delivery Optimization cache files", AutoSafe: false),
        new("browsers", "Browser caches", "Disposable web, GPU, and worker caches for Chromium, Firefox, Zen, and Opera browsers (keeps logins and cookies)", AutoSafe: false),
        new("launchers", "Game launcher and app caches", "Disposable web caches and logs for Steam, Epic, Battle.net, Ubisoft, EA, Riot, GOG, Spotify, and Discord (keeps games and logins)", AutoSafe: false),
        new("devtools", "Developer and package caches", "Disposable package and IDE caches for npm, pnpm, yarn, NuGet, pip, uv, Cargo, VS Code, Cursor, Windsurf, and JetBrains (keeps projects and settings)", AutoSafe: false),
    ];

    internal static readonly IReadOnlyList<JunkCleanRule> Rules =
    [
        new(
            "sys.user-temp",
            "temp",
            "User temporary files",
            "Temporary files in the user Temp directory, at least a day old",
            ["*"],
            TimeSpan.FromDays(1),
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: true,
            AutoSafe: true,
            [],
            env => SingleDirTarget(env.Temp, env.Temp)),
        new(
            "sys.windows-temp",
            "temp",
            "Windows temporary files",
            "Temporary files in the Windows Temp directory, at least a day old",
            ["*"],
            TimeSpan.FromDays(1),
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: true,
            AutoSafe: true,
            [],
            env => SingleDirTarget(env.Windows, Path.Combine(env.Windows, "Temp"))),
        new(
            "sys.user-crashdumps",
            "crash",
            "App crash dumps",
            "Local user-mode crash dumps written after app crashes",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: true,
            [],
            env => SingleDirTarget(env.LocalAppData, Path.Combine(env.LocalAppData, "CrashDumps"))),
        new(
            "sys.wer-reports",
            "crash",
            "Windows Error Reporting archives",
            "Queued and archived Windows Error Reporting diagnostics",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: true,
            [],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Microsoft\Windows\WER\ReportArchive"));
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Microsoft\Windows\WER\ReportQueue"));
                AddContainedDirectoryTarget(list, env.ProgramData, Path.Combine(env.ProgramData, @"Microsoft\Windows\WER\ReportArchive"));
                AddContainedDirectoryTarget(list, env.ProgramData, Path.Combine(env.ProgramData, @"Microsoft\Windows\WER\ReportQueue"));
                return list;
            }),
        new(
            "sys.minidumps",
            "crash",
            "Windows kernel and minidumps",
            "Windows Minidump files and MEMORY.DMP crash dumps",
            ["*.dmp"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: true,
            [],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.Windows, Path.Combine(env.Windows, "Minidump"), patterns: ["*.dmp"], recursive: false, pruneEmptyDirs: false);
                var memoryDump = Path.Combine(env.Windows, "MEMORY.DMP");
                if (IsContainedExistingFile(env.Windows, memoryDump))
                    list.Add(new(env.Windows, memoryDump, ["MEMORY.DMP"], Recursive: false, SingleFile: true, PruneEmptyDirs: false));
                return list;
            }),
        new(
            "sys.explorer-thumbs",
            "thumbs",
            "Explorer thumbnail and icon cache",
            "Disposable Explorer thumbcache and iconcache database files",
            ["thumbcache_*.db", "iconcache_*.db"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: true,
            [],
            env => SingleDirTarget(env.LocalAppData, Path.Combine(env.LocalAppData, @"Microsoft\Windows\Explorer"), recursive: false, pruneEmptyDirs: false)),
        new(
            "exo.stale-logs",
            "exo",
            "Exo stale rotated logs and dumps",
            "Rotated Exo log files and crash dumps older than a day (keeps active app.log)",
            ["*.log.1", "*.old", "*.dmp"],
            TimeSpan.FromDays(1),
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: false,
            AutoSafe: true,
            [],
            env => SingleDirTarget(env.ExoDataDir, Path.Combine(env.ExoDataDir, "logs"), recursive: false, pruneEmptyDirs: false)),
        new(
            "exo.webview-cache",
            "exo",
            "Exo stale WebView caches",
            "Disposable HTTP, code, and GPU cache files inside Exo's WebView profiles older than a day (keeps cookies, logins, and settings)",
            ["*"],
            TimeSpan.FromDays(1),
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: false,
            AutoSafe: true,
            [],
            env => ResolveExoWebViewCacheTargets(env.ExoDataDir)),
        new(
            "sys.windows-update",
            "updates",
            "Windows Update download cache",
            "Downloaded Windows Update payload files older than a day",
            ["*"],
            TimeSpan.FromDays(1),
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: true,
            AutoSafe: false,
            [],
            env => SingleDirTarget(env.Windows, Path.Combine(env.Windows, @"SoftwareDistribution\Download"))),
        new(
            "sys.delivery-optimization",
            "updates",
            "Delivery Optimization cache",
            "Peer delivery optimization cache files older than a day",
            ["*"],
            TimeSpan.FromDays(1),
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: true,
            AutoSafe: false,
            [],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.Windows, Path.Combine(env.Windows, @"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"));
                AddContainedDirectoryTarget(list, env.ProgramData, Path.Combine(env.ProgramData, @"Microsoft\Windows\DeliveryOptimization\Cache"));
                return list;
            }),
        new(
            "browser.chrome",
            "browsers",
            "Google Chrome cache",
            "Cache, Code Cache, GPUCache, DawnCache, and Service Worker cache only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["chrome"],
            env => ResolveChromiumBrowserTargets(env.LocalAppData, @"Google\Chrome\User Data")),
        new(
            "browser.edge",
            "browsers",
            "Microsoft Edge cache",
            "Cache, Code Cache, GPUCache, DawnCache, and Service Worker cache only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["msedge"],
            env => ResolveChromiumBrowserTargets(env.LocalAppData, @"Microsoft\Edge\User Data")),
        new(
            "browser.brave",
            "browsers",
            "Brave cache",
            "Cache, Code Cache, GPUCache, DawnCache, and Service Worker cache only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["brave"],
            env => ResolveChromiumBrowserTargets(env.LocalAppData, @"BraveSoftware\Brave-Browser\User Data")),
        new(
            "browser.vivaldi",
            "browsers",
            "Vivaldi cache",
            "Cache, Code Cache, GPUCache, DawnCache, and Service Worker cache only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["vivaldi"],
            env => ResolveChromiumBrowserTargets(env.LocalAppData, @"Vivaldi\User Data")),
        new(
            "browser.helium",
            "browsers",
            "Helium cache",
            "Cache, Code Cache, GPUCache, DawnCache, and Service Worker cache only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["helium"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                list.AddRange(ResolveChromiumBrowserTargets(env.LocalAppData, @"imput\Helium\User Data"));
                list.AddRange(ResolveChromiumBrowserTargets(env.LocalAppData, @"Helium\User Data"));
                return list;
            }),
        new(
            "browser.opera",
            "browsers",
            "Opera and Opera GX cache",
            "Cache, Code Cache, GPUCache, DawnCache, and Service Worker cache only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["opera"],
            env => ResolveOperaTargets(env.LocalAppData, env.RoamingAppData)),
        new(
            "browser.firefox",
            "browsers",
            "Mozilla Firefox cache",
            "Firefox cache2 and startupCache only (preserves cookies, logins, bookmarks, and history)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["firefox"],
            env => ResolveGeckoTargets(env.LocalAppData, @"Mozilla\Firefox\Profiles")),
        new(
            "browser.zen",
            "browsers",
            "Zen Browser cache",
            "Zen cache2 and startupCache only (preserves cookies, logins, bookmarks, and history)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["zen"],
            env => ResolveGeckoTargets(env.LocalAppData, @"zen\Profiles")),
        new(
            "launcher.steam",
            "launchers",
            "Steam web and HTTP cache",
            "Steam htmlcache and appcache httpcache only (keeps steamapps and userdata)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["steam", "steamwebhelper"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.ProgramFilesX86, Path.Combine(env.ProgramFilesX86, @"Steam\appcache\httpcache"));
                if (!string.IsNullOrWhiteSpace(env.SteamRoot))
                    AddContainedDirectoryTarget(list, env.SteamRoot, Path.Combine(env.SteamRoot, @"appcache\httpcache"));
                AddCefTargets(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Steam\htmlcache"));
                return DeduplicateTargets(list);
            }),
        new(
            "launcher.epic",
            "launchers",
            "Epic Games Launcher cache and logs",
            "Epic webcache leaves, logs, and crash diagnostics only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["EpicGamesLauncher"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"EpicGamesLauncher\Saved\Logs"));
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"EpicGamesLauncher\Saved\Crashes"));
                var epicSaved = Path.Combine(env.LocalAppData, @"EpicGamesLauncher\Saved");
                if (IsContainedExistingDirectory(env.LocalAppData, epicSaved))
                {
                    foreach (var sub in EnumerateSafeDirectories(epicSaved, "webcache*"))
                        AddCefTargets(list, env.LocalAppData, sub);
                }
                return list;
            }),
        new(
            "launcher.ea",
            "launchers",
            "EA app cache and logs",
            "EA Desktop cache and log files only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["EADesktop", "EABackgroundService"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Electronic Arts\EA Desktop\cache"));
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Electronic Arts\EA Desktop\Logs"));
                return list;
            }),
        new(
            "launcher.ubisoft",
            "launchers",
            "Ubisoft Connect cache and logs",
            "Ubisoft HTTP cache and logs only (keeps savegames)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["upc"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Ubisoft Game Launcher\cache\http2"));
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Ubisoft Game Launcher\logs"));
                return list;
            }),
        new(
            "launcher.battlenet",
            "launchers",
            "Battle.net cache and logs",
            "Battle.net cache, BrowserCache leaves, and logs only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["Battle.net"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.ProgramData, Path.Combine(env.ProgramData, @"Blizzard Entertainment\Battle.net\Cache"));
                AddCefTargets(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Battle.net\BrowserCache"));
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Battle.net\Logs"));
                return list;
            }),
        new(
            "launcher.riot",
            "launchers",
            "Riot Client logs and crashes",
            "Riot Client logs and crash dumps only (keeps auth settings and games)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["RiotClientServices", "RiotClientUx"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Riot Games\Riot Client\Logs"));
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Riot Games\Riot Client\Crashes"));
                return list;
            }),
        new(
            "launcher.gog",
            "launchers",
            "GOG Galaxy web cache",
            "GOG Galaxy webcache directory only",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["GalaxyClient"],
            env => SingleDirTarget(env.ProgramData, Path.Combine(env.ProgramData, @"GOG.com\Galaxy\webcache"))),
        new(
            "launcher.spotify",
            "launchers",
            "Spotify media and browser cache",
            "Spotify disposable cache data only (keeps user settings)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["Spotify"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Spotify\Data"));
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"Spotify\Browser\Cache"));
                return list;
            }),
        new(
            "launcher.discord",
            "launchers",
            "Discord cache",
            "Discord Cache, Code Cache, GPUCache, and DawnCache only (keeps tokens and Local Storage)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromHours(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["Discord", "DiscordPTB", "DiscordCanary"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                foreach (var channel in new[] { "discord", "discordptb", "discordcanary" })
                {
                    var root = Path.Combine(env.RoamingAppData, channel);
                    if (IsContainedExistingDirectory(env.RoamingAppData, root))
                        AddExistingLeaves(list, env.RoamingAppData, root, DiscordCacheLeaves);
                }
                return list;
            }),
        new(
            "dev.npm",
            "devtools",
            "npm cache",
            "Disposable npm HTTP and package tarball cache",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["node"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, "npm-cache"));
                AddContainedDirectoryTarget(list, env.RoamingAppData, Path.Combine(env.RoamingAppData, "npm-cache"));
                return list;
            }),
        new(
            "dev.pnpm",
            "devtools",
            "pnpm metadata cache",
            "Disposable pnpm metadata cache (keeps content-addressable package store)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["node", "pnpm"],
            env => SingleDirTarget(env.LocalAppData, Path.Combine(env.LocalAppData, "pnpm-cache"))),
        new(
            "dev.yarn",
            "devtools",
            "Yarn cache",
            "Disposable Yarn package cache",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["node", "yarn"],
            env => SingleDirTarget(env.LocalAppData, Path.Combine(env.LocalAppData, @"Yarn\Cache"))),
        new(
            "dev.nuget",
            "devtools",
            "NuGet HTTP and scratch cache",
            "NuGet v3 HTTP cache, plugin cache, and temporary scratch files",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["dotnet", "msbuild"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"NuGet\v3-cache"));
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"NuGet\plugins-cache"));
                AddContainedDirectoryTarget(list, env.Temp, Path.Combine(env.Temp, "NuGetScratch"));
                return list;
            }),
        new(
            "dev.pip",
            "devtools",
            "pip and uv cache",
            "Python pip and uv downloaded wheel and HTTP caches",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["python", "uv"],
            env =>
            {
                var list = new List<JunkTargetRoot>();
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"pip\cache"));
                AddContainedDirectoryTarget(list, env.LocalAppData, Path.Combine(env.LocalAppData, @"uv\cache"));
                return list;
            }),
        new(
            "dev.cargo",
            "devtools",
            "Cargo registry tarball cache",
            "Downloaded Cargo crate archive cache (keeps binaries and credentials)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["cargo", "rustc"],
            env => SingleDirTarget(env.UserProfile, Path.Combine(env.UserProfile, @".cargo\registry\cache"))),
        new(
            "dev.ide",
            "devtools",
            "IDE caches and logs",
            "Disposable caches and logs for VS Code, Cursor, Windsurf, and JetBrains IDEs (keeps settings and extensions)",
            ["*"],
            TimeSpan.Zero,
            TimeSpan.FromDays(1),
            DirectoryAgeGuard: false,
            AutoSafe: false,
            ["Code", "Cursor", "Windsurf"],
            env => ResolveIdeTargets(env.LocalAppData, env.RoamingAppData)),
    ];

    internal static IReadOnlyList<JunkCleanRule> RulesForCategory(string categoryId) =>
        Rules.Where(rule => rule.CategoryId.Equals(categoryId, StringComparison.OrdinalIgnoreCase)).ToList();

    internal static IReadOnlyList<JunkTargetRoot> ResolveBrowserTargets(string local, string roaming)
    {
        var list = new List<JunkTargetRoot>();
        foreach (var rel in new[]
        {
            @"BraveSoftware\Brave-Browser\User Data",
            @"Google\Chrome\User Data",
            @"imput\Helium\User Data",
            @"Helium\User Data",
            @"Microsoft\Edge\User Data",
            @"Vivaldi\User Data",
        })
        {
            list.AddRange(ResolveChromiumBrowserTargets(local, rel));
        }
        list.AddRange(ResolveOperaTargets(local, roaming));
        list.AddRange(ResolveGeckoTargets(local, @"Mozilla\Firefox\Profiles"));
        list.AddRange(ResolveGeckoTargets(local, @"zen\Profiles"));
        return DeduplicateTargets(list);
    }

    internal static IReadOnlyList<JunkTargetRoot> ResolveLauncherTargets(string local, string roaming, string programFilesX86, string common, string? steamRoot = null)
    {
        var env = new JunkEnvironment(local, roaming, "", "", "", "", common, programFilesX86, "", steamRoot);
        var list = new List<JunkTargetRoot>();
        foreach (var rule in RulesForCategory("launchers"))
            list.AddRange(rule.ResolveTargets(env));
        return DeduplicateTargets(list);
    }

    internal static IReadOnlyList<JunkTargetRoot> ResolveDeveloperTargets(string local, string roaming, string userProfile, string temp)
    {
        var env = new JunkEnvironment(local, roaming, "", userProfile, temp, "", "", "", "");
        var list = new List<JunkTargetRoot>();
        foreach (var rule in RulesForCategory("devtools"))
            list.AddRange(rule.ResolveTargets(env));
        return DeduplicateTargets(list);
    }

    internal static IReadOnlyList<FileInfo> StaleExoLogFiles(string exoDataDir, TimeSpan minAge, DateTime nowUtc)
    {
        var logsDir = Path.Combine(exoDataDir, "logs");
        if (!IsContainedExistingDirectory(exoDataDir, logsDir)) return [];
        var list = new List<FileInfo>();
        try
        {
            var options = new EnumerationOptions { IgnoreInaccessible = true, AttributesToSkip = FileAttributes.ReparsePoint | FileAttributes.System };
            foreach (var file in new DirectoryInfo(logsDir).EnumerateFiles("*", options))
            {
                if (file.Name.Equals("app.log", StringComparison.OrdinalIgnoreCase)) continue;
                var rotated = file.Name.EndsWith(".log.1", StringComparison.OrdinalIgnoreCase)
                    || file.Name.EndsWith(".old", StringComparison.OrdinalIgnoreCase)
                    || file.Name.EndsWith(".dmp", StringComparison.OrdinalIgnoreCase);
                if (!rotated) continue;
                if (!IsContainedWithinRoot(exoDataDir, file.FullName)) continue;
                if (!MeetsAgeGuard(file, minAge, nowUtc)) continue;
                list.Add(file);
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        return list;
    }

    internal static bool IsProtectedCleanerPath(string path, DeletionGate.Policy? policy = null)
    {
        if (string.IsNullOrWhiteSpace(path)) return true;
        if (DeletionGate.Refusal(path, clean: true, owners: null, policy ?? DeletionGate.Live) is not null)
            return true;
        if (HasProtectedSegment(path)) return true;
        return IsProtectedFileName(Path.GetFileName(path));
    }

    internal static bool IsProtectedFileName(string fileName)
    {
        if (string.IsNullOrWhiteSpace(fileName)) return false;
        if (fileName.Equals(".npmrc", StringComparison.OrdinalIgnoreCase)) return true;
        if (fileName.Equals("app.log", StringComparison.OrdinalIgnoreCase)) return true;
        var ext = Path.GetExtension(fileName);
        var stem = Path.GetFileNameWithoutExtension(fileName);
        if (ext.Equals(".sqlite", StringComparison.OrdinalIgnoreCase) && ProtectedSqliteStems.Contains(stem)) return true;
        if (ext.Equals(".json", StringComparison.OrdinalIgnoreCase) && ProtectedJsonStems.Contains(stem)) return true;
        if (ext.Equals(".db", StringComparison.OrdinalIgnoreCase) && ProtectedDbStems.Contains(stem)) return true;
        if (ext.Equals(".toml", StringComparison.OrdinalIgnoreCase) && ProtectedTomlStems.Contains(stem)) return true;
        if (ext.Equals(".jsonlz4", StringComparison.OrdinalIgnoreCase) && stem.StartsWith("sessionstore", StringComparison.OrdinalIgnoreCase)) return true;
        return false;
    }

    internal static bool IsContainedWithinRoot(string boundaryRoot, string candidatePath)
    {
        if (string.IsNullOrWhiteSpace(boundaryRoot) || string.IsNullOrWhiteSpace(candidatePath))
            return false;
        try
        {
            var normalizedRoot = Path.TrimEndingDirectorySeparator(Path.GetFullPath(boundaryRoot));
            var normalizedCandidate = Path.TrimEndingDirectorySeparator(Path.GetFullPath(candidatePath));
            var relative = Path.GetRelativePath(normalizedRoot, normalizedCandidate);
            if (Path.IsPathFullyQualified(relative)
                || string.Equals(relative, "..", StringComparison.Ordinal)
                || relative.StartsWith(".." + Path.DirectorySeparatorChar, StringComparison.Ordinal)
                || relative.StartsWith(".." + Path.AltDirectorySeparatorChar, StringComparison.Ordinal))
                return false;

            if (!Directory.Exists(normalizedRoot)) return false;
            if ((File.GetAttributes(normalizedRoot) & FileAttributes.ReparsePoint) != 0) return false;
            var rootFinal = FinalPath.Of(normalizedRoot);
            if (string.IsNullOrWhiteSpace(rootFinal)) return false;
            var trimmedRootFinal = Path.TrimEndingDirectorySeparator(rootFinal);

            if (string.Equals(relative, ".", StringComparison.Ordinal))
                return true;

            var current = normalizedRoot;
            foreach (var segment in relative.Split([Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar], StringSplitOptions.RemoveEmptyEntries))
            {
                current = Path.Combine(current, segment);
                if (!Directory.Exists(current) && !File.Exists(current)) return false;
                if ((File.GetAttributes(current) & FileAttributes.ReparsePoint) != 0) return false;
            }

            var candidateFinal = FinalPath.Of(normalizedCandidate);
            if (string.IsNullOrWhiteSpace(candidateFinal)) return false;
            var trimmedCandidateFinal = Path.TrimEndingDirectorySeparator(candidateFinal);
            var expectedFinal = Path.Combine(trimmedRootFinal, relative);
            var rootPrefix = trimmedRootFinal.EndsWith(Path.DirectorySeparatorChar)
                ? trimmedRootFinal
                : trimmedRootFinal + Path.DirectorySeparatorChar;
            return trimmedCandidateFinal.Equals(expectedFinal, StringComparison.OrdinalIgnoreCase)
                && trimmedCandidateFinal.StartsWith(rootPrefix, StringComparison.OrdinalIgnoreCase);
        }
        catch (Exception ex) when (ex is ArgumentException or NotSupportedException or IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    internal static bool MeetsAgeGuard(FileInfo file, TimeSpan minAge, DateTime nowUtc)
    {
        if (minAge <= TimeSpan.Zero) return true;
        var cutoff = nowUtc - minAge;
        return file.LastWriteTimeUtc <= cutoff && file.CreationTimeUtc <= cutoff;
    }

    internal static bool CanDeleteFileNow(string path)
    {
        try
        {
            if (string.IsNullOrWhiteSpace(path) || !File.Exists(path)) return false;
            if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0) return false;
            using var handle = CreateFileW(path, DeleteAccess, FileShareAll, IntPtr.Zero, OpenExisting, FileFlagOpenReparsePoint, IntPtr.Zero);
            return !handle.IsInvalid;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
        {
            return false;
        }
    }

    internal static JunkRulePreview PreviewRule(
        JunkCleanRule rule,
        JunkEnvironment env,
        DateTime nowUtc,
        bool autoMode = false,
        DeletionGate.Policy? policy = null,
        Func<string, bool>? deletableProbe = null)
    {
        var minAge = autoMode ? rule.AutoMinAge : rule.MinAge;
        var targets = rule.ResolveTargets(env);
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var matchedDirs = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        long bytes = 0;
        var files = 0;
        var skippedRecent = 0;
        var skippedProtected = 0;
        var skippedLocked = 0;
        var skippedReparse = 0;
        var probe = deletableProbe ?? CanDeleteFileNow;

        foreach (var target in targets)
        {
            var stats = CollectTargetFiles(target, rule.Patterns, minAge, rule.DirectoryAgeGuard, nowUtc, policy, probe, seen);
            skippedRecent += stats.SkippedRecent;
            skippedProtected += stats.SkippedProtected;
            skippedLocked += stats.SkippedLocked;
            skippedReparse += stats.SkippedReparse;
            if (stats.Files.Count > 0)
            {
                matchedDirs.Add(target.SingleFile ? (Path.GetDirectoryName(target.TargetPath) ?? target.TargetPath) : target.TargetPath);
                foreach (var item in stats.Files)
                {
                    bytes += item.Length;
                    files++;
                }
            }
        }

        return new(
            rule.Id,
            rule.CategoryId,
            rule.Name,
            bytes,
            files,
            skippedRecent,
            skippedProtected,
            skippedLocked,
            skippedReparse,
            matchedDirs.Order(StringComparer.OrdinalIgnoreCase).ToList());
    }

    internal static JunkRuleCleanResult CleanRule(
        JunkCleanRule rule,
        JunkEnvironment env,
        DateTime nowUtc,
        bool autoMode = false,
        IReadOnlyCollection<string>? runningProcesses = null,
        List<string>? failed = null,
        int maxFailed = 100,
        DeletionGate.Policy? policy = null,
        Func<string, bool>? deletableProbe = null)
    {
        var effectivePolicy = policy ?? DeletionGate.Live;
        if (autoMode && rule.OwnerProcesses.Count > 0)
        {
            var activeProcesses = runningProcesses ?? effectivePolicy.Running();
            if (activeProcesses is null || rule.OwnerProcesses.Any(owner => activeProcesses.Contains(owner, StringComparer.OrdinalIgnoreCase)))
                return new(rule.Id, rule.Name, 0, 0, 0, 0, 0, 0, SkippedOwnerRunning: true);
        }

        var minAge = autoMode ? rule.AutoMinAge : rule.MinAge;
        var targets = rule.ResolveTargets(env);
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var probe = deletableProbe ?? CanDeleteFileNow;

        long reclaimed = 0;
        var deleted = 0;
        var skippedLocked = 0;
        var skippedProtected = 0;
        var skippedReparse = 0;
        var skippedRecent = 0;

        foreach (var target in targets)
        {
            var stats = CollectTargetFiles(target, rule.Patterns, minAge, rule.DirectoryAgeGuard, nowUtc, effectivePolicy, probe, seen);
            skippedRecent += stats.SkippedRecent;
            skippedProtected += stats.SkippedProtected;
            skippedLocked += stats.SkippedLocked;
            skippedReparse += stats.SkippedReparse;
            var emptiedParents = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var normalizedTarget = target.SingleFile ? "" : Path.TrimEndingDirectorySeparator(Path.GetFullPath(target.TargetPath));

            foreach (var file in stats.Files)
            {
                if (!IsContainedWithinRoot(target.BoundaryRoot, file.FullName))
                {
                    skippedReparse++;
                    continue;
                }
                if (IsProtectedCleanerPath(file.FullName, effectivePolicy))
                {
                    skippedProtected++;
                    continue;
                }
                var length = file.Length;
                if (!DeletionGate.Clean(file.FullName, null, out _, effectivePolicy))
                {
                    skippedLocked++;
                    if (failed is not null && failed.Count < maxFailed) failed.Add(file.FullName);
                    continue;
                }
                reclaimed += length;
                deleted++;
                if (!target.SingleFile)
                    RecordAncestorDirectories(file.FullName, normalizedTarget, emptiedParents);
            }

            if (target.PruneEmptyDirs && !target.SingleFile && IsContainedExistingDirectory(target.BoundaryRoot, target.TargetPath))
                PruneEmptyDirectories(target.BoundaryRoot, target.TargetPath, keepSelf: true, effectivePolicy, minAge, nowUtc, emptiedParents);
        }

        return new(rule.Id, rule.Name, reclaimed, deleted, skippedLocked, skippedProtected, skippedReparse, skippedRecent, SkippedOwnerRunning: false);
    }

    private sealed record TargetScanStats(
        List<FileInfo> Files,
        int SkippedRecent,
        int SkippedProtected,
        int SkippedLocked,
        int SkippedReparse);

    private static TargetScanStats CollectTargetFiles(
        JunkTargetRoot target,
        IReadOnlyList<string> defaultPatterns,
        TimeSpan minAge,
        bool directoryAgeGuard,
        DateTime nowUtc,
        DeletionGate.Policy? policy,
        Func<string, bool> probe,
        HashSet<string> seen)
    {
        var files = new List<FileInfo>();
        var skippedRecent = 0;
        var skippedProtected = 0;
        var skippedLocked = 0;
        var skippedReparse = 0;

        if (target.SingleFile)
        {
            if (!File.Exists(target.TargetPath))
                return new(files, 0, 0, 0, 0);
            if (!IsContainedWithinRoot(target.BoundaryRoot, target.TargetPath))
                return new(files, 0, 0, 0, 1);
            try
            {
                var info = new FileInfo(target.TargetPath);
                if (!seen.Add(info.FullName)) return new(files, 0, 0, 0, 0);
                if (IsProtectedCleanerPath(info.FullName, policy)) return new(files, 0, 1, 0, 0);
                if (!MeetsAgeGuard(info, minAge, nowUtc)) return new(files, 1, 0, 0, 0);
                if (!probe(info.FullName)) return new(files, 0, 0, 1, 0);
                files.Add(info);
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
            return new(files, skippedRecent, skippedProtected, skippedLocked, skippedReparse);
        }

        if (!Directory.Exists(target.TargetPath))
            return new(files, 0, 0, 0, 0);
        if (!IsContainedWithinRoot(target.BoundaryRoot, target.TargetPath))
            return new(files, 0, 0, 0, 1);

        var patterns = target.Patterns is { Length: > 0 } ? target.Patterns : defaultPatterns;
        var root = new DirectoryInfo(target.TargetPath);
        var shallowOptions = new EnumerationOptions { IgnoreInaccessible = true, AttributesToSkip = FileAttributes.System };

        void EvaluateFile(FileInfo file)
        {
            if (!seen.Add(file.FullName)) return;
            if ((file.Attributes & FileAttributes.ReparsePoint) != 0 || !IsContainedWithinRoot(target.BoundaryRoot, file.FullName))
            {
                skippedReparse++;
                return;
            }
            if (IsProtectedCleanerPath(file.FullName, policy))
            {
                skippedProtected++;
                return;
            }
            if (!MeetsAgeGuard(file, minAge, nowUtc))
            {
                skippedRecent++;
                return;
            }
            if (!probe(file.FullName))
            {
                skippedLocked++;
                return;
            }
            files.Add(file);
        }

        try
        {
            foreach (var pattern in patterns)
                foreach (var file in root.EnumerateFiles(pattern, shallowOptions))
                    EvaluateFile(file);

            if (!target.Recursive)
                return new(files, skippedRecent, skippedProtected, skippedLocked, skippedReparse);

            foreach (var sub in root.EnumerateDirectories("*", shallowOptions))
            {
                if ((sub.Attributes & FileAttributes.ReparsePoint) != 0 || !IsContainedWithinRoot(target.BoundaryRoot, sub.FullName))
                {
                    skippedReparse++;
                    continue;
                }
                if (directoryAgeGuard && minAge > TimeSpan.Zero)
                {
                    var branch = CollectSubtreeFiles(target.BoundaryRoot, sub, patterns, ref skippedReparse);
                    if (branch.Any(file => !MeetsAgeGuard(file, minAge, nowUtc)))
                    {
                        skippedRecent += branch.Count;
                        continue;
                    }
                    foreach (var file in branch) EvaluateFile(file);
                }
                else
                {
                    var branch = CollectSubtreeFiles(target.BoundaryRoot, sub, patterns, ref skippedReparse);
                    foreach (var file in branch) EvaluateFile(file);
                }
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }

        return new(files, skippedRecent, skippedProtected, skippedLocked, skippedReparse);
    }

    private static List<FileInfo> CollectSubtreeFiles(string boundaryRoot, DirectoryInfo start, IReadOnlyList<string> patterns, ref int skippedReparse)
    {
        var collected = new List<FileInfo>();
        var stack = new Stack<DirectoryInfo>();
        stack.Push(start);
        var shallowOptions = new EnumerationOptions { IgnoreInaccessible = true, AttributesToSkip = FileAttributes.System };

        while (stack.TryPop(out var current))
        {
            try
            {
                foreach (var pattern in patterns)
                {
                    foreach (var file in current.EnumerateFiles(pattern, shallowOptions))
                    {
                        if ((file.Attributes & FileAttributes.ReparsePoint) != 0 || !IsContainedWithinRoot(boundaryRoot, file.FullName))
                        {
                            skippedReparse++;
                            continue;
                        }
                        collected.Add(file);
                    }
                }

                foreach (var sub in current.EnumerateDirectories("*", shallowOptions))
                {
                    if ((sub.Attributes & FileAttributes.ReparsePoint) != 0 || !IsContainedWithinRoot(boundaryRoot, sub.FullName))
                    {
                        skippedReparse++;
                        continue;
                    }
                    stack.Push(sub);
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }

        return collected;
    }

    private static void RecordAncestorDirectories(string filePath, string stopRoot, HashSet<string> ancestors)
    {
        var current = Path.GetDirectoryName(filePath);
        while (!string.IsNullOrEmpty(current))
        {
            var normalized = Path.TrimEndingDirectorySeparator(Path.GetFullPath(current));
            if (normalized.Equals(stopRoot, StringComparison.OrdinalIgnoreCase)) break;
            if (!ancestors.Add(normalized)) break;
            current = Path.GetDirectoryName(normalized);
        }
    }

    private static bool MeetsDirectoryAgeGuard(string folder, TimeSpan minAge, DateTime nowUtc)
    {
        if (minAge <= TimeSpan.Zero) return true;
        try
        {
            var info = new DirectoryInfo(folder);
            var cutoff = nowUtc - minAge;
            return info.CreationTimeUtc <= cutoff && info.LastWriteTimeUtc <= cutoff;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    private static void PruneEmptyDirectories(
        string boundaryRoot,
        string folder,
        bool keepSelf,
        DeletionGate.Policy policy,
        TimeSpan minAge,
        DateTime nowUtc,
        HashSet<string> emptiedParents)
    {
        try
        {
            if (!IsContainedWithinRoot(boundaryRoot, folder)) return;
            foreach (var sub in Directory.EnumerateDirectories(folder))
            {
                if ((File.GetAttributes(sub) & FileAttributes.ReparsePoint) != 0) continue;
                PruneEmptyDirectories(boundaryRoot, sub, keepSelf: false, policy, minAge, nowUtc, emptiedParents);
            }
            if (keepSelf || Directory.EnumerateFileSystemEntries(folder).Any()) return;
            var normalized = Path.TrimEndingDirectorySeparator(Path.GetFullPath(folder));
            if (minAge > TimeSpan.Zero && !emptiedParents.Contains(normalized) && !MeetsDirectoryAgeGuard(normalized, minAge, nowUtc))
                return;
            DeletionGate.Clean(folder, null, out _, policy);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    private static bool HasProtectedSegment(string full)
    {
        var parts = full.Split(['\\', '/'], StringSplitOptions.RemoveEmptyEntries);
        foreach (var pattern in ExtraProtectedSegments)
        {
            for (var start = 0; start + pattern.Length <= parts.Length; start++)
            {
                var all = true;
                for (var i = 0; i < pattern.Length; i++)
                {
                    if (!string.Equals(parts[start + i], pattern[i], StringComparison.OrdinalIgnoreCase))
                    {
                        all = false;
                        break;
                    }
                }
                if (all) return true;
            }
        }
        return false;
    }

    private static IReadOnlyList<JunkTargetRoot> SingleDirTarget(string boundaryRoot, string path, bool recursive = true, bool pruneEmptyDirs = true)
    {
        var list = new List<JunkTargetRoot>();
        AddContainedDirectoryTarget(list, boundaryRoot, path, recursive: recursive, pruneEmptyDirs: pruneEmptyDirs);
        return list;
    }

    private static void AddContainedDirectoryTarget(
        List<JunkTargetRoot> list,
        string boundaryRoot,
        string path,
        string[]? patterns = null,
        bool recursive = true,
        bool pruneEmptyDirs = true)
    {
        if (IsContainedExistingDirectory(boundaryRoot, path))
            list.Add(new(boundaryRoot, path, patterns, recursive, SingleFile: false, pruneEmptyDirs));
    }

    private static bool IsContainedExistingDirectory(string boundaryRoot, string path) =>
        !string.IsNullOrWhiteSpace(boundaryRoot)
        && !string.IsNullOrWhiteSpace(path)
        && Directory.Exists(path)
        && IsContainedWithinRoot(boundaryRoot, path);

    private static bool IsContainedExistingFile(string boundaryRoot, string path) =>
        !string.IsNullOrWhiteSpace(boundaryRoot)
        && !string.IsNullOrWhiteSpace(path)
        && File.Exists(path)
        && IsContainedWithinRoot(boundaryRoot, path);

    private static void AddExistingLeaves(List<JunkTargetRoot> target, string boundaryRoot, string profileDir, IReadOnlyList<string> leaves)
    {
        foreach (var leaf in leaves)
        {
            var candidate = Path.Combine(profileDir, leaf);
            if (IsContainedExistingDirectory(boundaryRoot, candidate))
                target.Add(new(boundaryRoot, candidate));
        }
    }

    private static void AddCefTargets(List<JunkTargetRoot> target, string boundaryRoot, string root)
    {
        if (!IsContainedExistingDirectory(boundaryRoot, root)) return;
        AddExistingLeaves(target, boundaryRoot, root, ChromiumProfileCacheLeaves);
        var defaultProfile = Path.Combine(root, "Default");
        if (IsContainedExistingDirectory(boundaryRoot, defaultProfile))
            AddExistingLeaves(target, boundaryRoot, defaultProfile, ChromiumProfileCacheLeaves);
    }

    private static List<JunkTargetRoot> ResolveChromiumBrowserTargets(string local, string relativeUserData)
    {
        var list = new List<JunkTargetRoot>();
        var userData = Path.Combine(local, relativeUserData);
        if (!IsContainedExistingDirectory(local, userData)) return list;
        AddExistingLeaves(list, local, userData, ChromiumRootShaderLeaves);
        foreach (var sub in EnumerateSafeDirectories(userData))
        {
            var name = Path.GetFileName(sub);
            if (name.Equals("Default", StringComparison.OrdinalIgnoreCase)
                || name.StartsWith("Profile ", StringComparison.OrdinalIgnoreCase))
            {
                AddExistingLeaves(list, local, sub, ChromiumProfileCacheLeaves);
            }
        }
        return list;
    }

    private static List<JunkTargetRoot> ResolveOperaTargets(string local, string roaming)
    {
        var list = new List<JunkTargetRoot>();
        foreach (var (boundary, root) in new[]
        {
            (local, Path.Combine(local, @"Opera Software\Opera GX Stable")),
            (roaming, Path.Combine(roaming, @"Opera Software\Opera GX Stable")),
            (local, Path.Combine(local, @"Opera Software\Opera Stable")),
            (roaming, Path.Combine(roaming, @"Opera Software\Opera Stable")),
        })
        {
            if (IsContainedExistingDirectory(boundary, root))
                AddExistingLeaves(list, boundary, root, ChromiumProfileCacheLeaves);
        }
        return list;
    }

    private static List<JunkTargetRoot> ResolveGeckoTargets(string local, string relativeProfiles)
    {
        var list = new List<JunkTargetRoot>();
        var profilesRoot = Path.Combine(local, relativeProfiles);
        if (!IsContainedExistingDirectory(local, profilesRoot)) return list;
        foreach (var profile in EnumerateSafeDirectories(profilesRoot))
            AddExistingLeaves(list, local, profile, ["cache2", "startupCache"]);
        return list;
    }

    private static List<JunkTargetRoot> ResolveExoWebViewCacheTargets(string exoDataDir)
    {
        var list = new List<JunkTargetRoot>();
        if (string.IsNullOrWhiteSpace(exoDataDir) || !IsContainedExistingDirectory(exoDataDir, exoDataDir))
            return list;
        foreach (var hostFolder in new[] { "webview", "epic-webview", "gog-webview", "gifts-webview" })
        {
            var ebWebView = Path.Combine(exoDataDir, hostFolder, "EBWebView");
            if (!IsContainedExistingDirectory(exoDataDir, ebWebView)) continue;
            foreach (var profile in EnumerateSafeDirectories(ebWebView))
            {
                var name = Path.GetFileName(profile);
                if (name.Equals("Default", StringComparison.OrdinalIgnoreCase)
                    || name.StartsWith("WV2Profile_", StringComparison.OrdinalIgnoreCase))
                {
                    AddExistingLeaves(list, exoDataDir, profile, DiscordCacheLeaves);
                }
            }
        }
        return DeduplicateTargets(list);
    }

    private static List<JunkTargetRoot> ResolveIdeTargets(string local, string roaming)
    {
        var list = new List<JunkTargetRoot>();
        foreach (var ide in new[] { "Code", "Code - Insiders", "Cursor", "Windsurf" })
        {
            var ideRoot = Path.Combine(roaming, ide);
            if (IsContainedExistingDirectory(roaming, ideRoot))
                AddExistingLeaves(list, roaming, ideRoot, IdeCacheLeaves);
        }
        var jetbrains = Path.Combine(local, "JetBrains");
        if (IsContainedExistingDirectory(local, jetbrains))
        {
            foreach (var product in EnumerateSafeDirectories(jetbrains))
                AddContainedDirectoryTarget(list, local, Path.Combine(product, "log"));
        }
        return list;
    }

    private static IEnumerable<string> EnumerateSafeDirectories(string root, string pattern = "*")
    {
        try
        {
            return Directory.EnumerateDirectories(root, pattern)
                .Where(dir => (File.GetAttributes(dir) & FileAttributes.ReparsePoint) == 0)
                .ToList();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return [];
        }
    }

    private static List<JunkTargetRoot> DeduplicateTargets(List<JunkTargetRoot> list) =>
        list.DistinctBy(item => item.TargetPath.ToUpperInvariant()).ToList();

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern SafeFileHandle CreateFileW(
        string fileName,
        uint desiredAccess,
        uint shareMode,
        IntPtr securityAttributes,
        uint creationDisposition,
        uint flagsAndAttributes,
        IntPtr templateFile);
}
