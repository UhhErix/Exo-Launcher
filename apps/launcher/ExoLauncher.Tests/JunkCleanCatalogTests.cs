using System.Diagnostics;
using ExoLauncher.Helpers;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class JunkCleanCatalogTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "exo-junk-catalog-" + Guid.NewGuid().ToString("N"));
    private readonly List<string> _junctions = [];
    private static readonly DateTime Now = new(2026, 11, 29, 12, 0, 0, DateTimeKind.Utc);

    public JunkCleanCatalogTests()
    {
        Directory.CreateDirectory(_root);
        foreach (var dir in new[] { "Local", "Roaming", "LocalLow", "Profile", "Temp", "Windows", "ProgramData", "PF86", "ExoData", "SteamCustom", "Outside" })
            Directory.CreateDirectory(Path.Combine(_root, dir));
    }

    private JunkEnvironment Env(string? steamCustom = null) => new(
        LocalAppData: Path.Combine(_root, "Local"),
        RoamingAppData: Path.Combine(_root, "Roaming"),
        LocalLowAppData: Path.Combine(_root, "LocalLow"),
        UserProfile: Path.Combine(_root, "Profile"),
        Temp: Path.Combine(_root, "Temp"),
        Windows: Path.Combine(_root, "Windows"),
        ProgramData: Path.Combine(_root, "ProgramData"),
        ProgramFilesX86: Path.Combine(_root, "PF86"),
        ExoDataDir: Path.Combine(_root, "ExoData"),
        SteamRoot: steamCustom);

    private DeletionGate.Policy SandboxPolicy() => new(
        KeptRoots: [Path.Combine(_root, "Documents", "Exo", "Backups")],
        ExoData: Path.Combine(_root, "ExoData"),
        ShaderRoots: [Path.Combine(_root, "Local", "D3DSCache"), Path.Combine(_root, "Local", "NVIDIA")],
        Running: () => [],
        ShaderBusy: () => false);

    private string WriteFile(string relativePath, string content = "payload", DateTime? timestampUtc = null)
    {
        var path = Path.Combine(_root, relativePath);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllText(path, content);
        var ts = timestampUtc ?? Now.AddDays(-5);
        File.SetCreationTimeUtc(path, ts);
        File.SetLastWriteTimeUtc(path, ts);
        return path;
    }

    private bool MakeJunction(string linkPath, string targetPath)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(linkPath)!);
        _junctions.Add(linkPath);
        using var proc = Process.Start(new ProcessStartInfo("cmd", $"/c mklink /J \"{linkPath}\" \"{targetPath}\"")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
        });
        proc?.WaitForExit();
        return Directory.Exists(linkPath) && new DirectoryInfo(linkPath).LinkTarget is not null;
    }

    [Fact]
    public void CatalogRulesAreInspectableAndNeverAutoCleanOptInOrShaderCategories()
    {
        Assert.NotEmpty(JunkCleanCatalog.Categories);
        Assert.NotEmpty(JunkCleanCatalog.Rules);
        foreach (var category in JunkCleanCatalog.Categories)
        {
            Assert.False(string.IsNullOrWhiteSpace(category.Id));
            Assert.False(string.IsNullOrWhiteSpace(category.Name));
            Assert.False(string.IsNullOrWhiteSpace(category.Detail));
            Assert.NotEmpty(JunkCleanCatalog.RulesForCategory(category.Id));
        }

        Assert.Contains(JunkCleanCatalog.Categories, c => c.Id == "devtools" && !c.AutoSafe);
        Assert.False(JunkAutoClean.Auto("devtools"));
        Assert.False(JunkAutoClean.Auto("shaders"));
        Assert.False(JunkAutoClean.Auto("bin"));
        Assert.True(JunkAutoClean.Auto("temp"));
        Assert.True(JunkAutoClean.Auto("crash"));
        Assert.True(JunkAutoClean.Auto("thumbs"));
        Assert.True(JunkAutoClean.Auto("exo"));
        Assert.True(JunkAutoClean.Auto("bin-old"));
        Assert.DoesNotContain(JunkCleanCatalog.Rules, r => r.CategoryId.Contains("shader", StringComparison.OrdinalIgnoreCase));
        Assert.DoesNotContain(JunkCleanCatalog.Rules, r => r.Id.Contains("reg", StringComparison.OrdinalIgnoreCase));
    }

    [Fact]
    public void BrowserRulesCleanOnlyCachesAndPreserveAllAuthCookiesBookmarksAndExtensions()
    {
        var env = Env();
        var policy = SandboxPolicy();

        var caches = new[]
        {
            WriteFile(@"Local\Google\Chrome\User Data\Default\Cache\Cache_Data\f_0001", "1111111111"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\DawnCache\d_01", "2222222222"),
            WriteFile(@"Local\Microsoft\Edge\User Data\Default\Code Cache\js\a.js", "3333333333"),
            WriteFile(@"Local\BraveSoftware\Brave-Browser\User Data\Profile 1\GPUCache\g_01", "4444444444"),
            WriteFile(@"Local\Vivaldi\User Data\Default\DawnWebGPUCache\w_01", "5555555555"),
            WriteFile(@"Roaming\Opera Software\Opera Stable\Cache\Cache_Data\o_01", "6666666666"),
            WriteFile(@"Local\Mozilla\Firefox\Profiles\abc.default-release\cache2\entries\ff1", "7777777777"),
            WriteFile(@"Local\Mozilla\Firefox\Profiles\abc.default-release\startupCache\sc1", "8888888888"),
        };

        var protectedFiles = new[]
        {
            WriteFile(@"Local\Google\Chrome\User Data\Default\Cookies", "secret-cookie"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\Network\Cookies", "secret-net-cookie"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\Login Data", "secret-login"),
            WriteFile(@"Local\Google\Chrome\User Data\Local State", "secret-state"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\Local Storage\leveldb\0001.ldb", "secret-ls"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\Session Storage\0001.log", "secret-ss"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\Sessions\Session_1", "secret-session"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\Bookmarks", "secret-bookmarks"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\History", "secret-history"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\Web Data", "secret-webdata"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\Preferences", "secret-prefs"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\IndexedDB\chrome-extension_vault\01.ldb", "secret-ext"),
            WriteFile(@"Local\Google\Chrome\User Data\Default\Local Extension Settings\abc\01.ldb", "secret-ext-settings"),
            WriteFile(@"Local\Mozilla\Firefox\Profiles\abc.default-release\cookies.sqlite", "ff-cookies"),
            WriteFile(@"Local\Mozilla\Firefox\Profiles\abc.default-release\logins.json", "ff-logins"),
            WriteFile(@"Local\Mozilla\Firefox\Profiles\abc.default-release\key4.db", "ff-keys"),
            WriteFile(@"Local\Mozilla\Firefox\Profiles\abc.default-release\cert9.db", "ff-certs"),
            WriteFile(@"Local\Mozilla\Firefox\Profiles\abc.default-release\places.sqlite", "ff-places"),
            WriteFile(@"Local\Mozilla\Firefox\Profiles\abc.default-release\sessionstore.jsonlz4", "ff-session"),
        };

        var preview = JunkFiles.ScanDetailed(env, Now, autoMode: false, policy: policy)
            .Single(c => c.Id == "browsers");
        Assert.Equal(caches.Length, preview.Files);
        Assert.Equal(caches.Sum(p => new FileInfo(p).Length), preview.Bytes);

        var outcome = JunkFiles.CleanDetailed("browsers", env, Now, autoMode: false, policy: policy);
        Assert.Equal(caches.Length, outcome.FilesDeleted);
        Assert.Equal(preview.Bytes, outcome.BytesReclaimed);
        Assert.All(caches, path => Assert.False(File.Exists(path), path));
        Assert.All(protectedFiles, path => Assert.True(File.Exists(path), path));
    }

    [Fact]
    public void LauncherAndDiscordRulesCleanCachesOnlyAndNeverTouchTokensOrGames()
    {
        var customSteam = Path.Combine(_root, "SteamCustom");
        var env = Env(customSteam);
        var policy = SandboxPolicy();

        var caches = new[]
        {
            WriteFile(@"SteamCustom\appcache\httpcache\s1.bin", "steam-http"),
            WriteFile(@"Local\Steam\htmlcache\Cache\Cache_Data\h1.bin", "steam-html"),
            WriteFile(@"Local\EpicGamesLauncher\Saved\webcache_4430\DawnCache\e1.bin", "epic-web"),
            WriteFile(@"Local\EpicGamesLauncher\Saved\Logs\epic.log", "epic-log"),
            WriteFile(@"Local\Electronic Arts\EA Desktop\cache\ea1.bin", "ea-cache"),
            WriteFile(@"Local\Ubisoft Game Launcher\cache\http2\u1.bin", "ubi-cache"),
            WriteFile(@"ProgramData\Blizzard Entertainment\Battle.net\Cache\b1.bin", "bnet-cache"),
            WriteFile(@"Local\Riot Games\Riot Client\Logs\riot.log", "riot-log"),
            WriteFile(@"Roaming\discord\Cache\Cache_Data\d1.bin", "disc-cache"),
            WriteFile(@"Roaming\discord\Code Cache\js\d2.js", "disc-code"),
            WriteFile(@"Roaming\discord\GPUCache\d3.bin", "disc-gpu"),
            WriteFile(@"Roaming\discord\DawnCache\d4.bin", "disc-dawn"),
        };

        var sensitive = new[]
        {
            WriteFile(@"SteamCustom\userdata\123\config\localconfig.vdf", "steam-user"),
            WriteFile(@"SteamCustom\steamapps\appmanifest_730.acf", "steam-game"),
            WriteFile(@"Local\Riot Games\Riot Client\Data\RiotGamesPrivateSettings.yaml", "riot-token"),
            WriteFile(@"Roaming\discord\Local Storage\leveldb\000003.ldb", "discord-token"),
            WriteFile(@"Roaming\discord\Session Storage\000001.log", "discord-session"),
            WriteFile(@"Roaming\discord\Network\Cookies", "discord-cookie"),
            WriteFile(@"Roaming\discord\Local State", "discord-state"),
            WriteFile(@"Roaming\discord\IndexedDB\https_discord.com_0.indexeddb.leveldb\001.ldb", "discord-idb"),
        };

        var outcome = JunkFiles.CleanDetailed("launchers", env, Now, autoMode: false, policy: policy);
        Assert.Equal(caches.Length, outcome.FilesDeleted);
        Assert.All(caches, path => Assert.False(File.Exists(path), path));
        Assert.All(sensitive, path => Assert.True(File.Exists(path), path));
    }

    [Fact]
    public void DeveloperPackageAndIdeCachesAreOptInAndKeepSettingsStoresAndCredentials()
    {
        var env = Env();
        var policy = SandboxPolicy();

        var caches = new[]
        {
            WriteFile(@"Local\npm-cache\_cacache\index.bin", "npm1"),
            WriteFile(@"Local\pnpm-cache\metadata\pkg.bin", "pnpm1"),
            WriteFile(@"Local\Yarn\Cache\v6\pkg.zip", "yarn1"),
            WriteFile(@"Local\NuGet\v3-cache\feed.dat", "nuget1"),
            WriteFile(@"Temp\NuGetScratch\tmp1.bin", "nuget2"),
            WriteFile(@"Local\pip\cache\http\wheel.whl", "pip1"),
            WriteFile(@"Local\uv\cache\archive\pkg.bin", "uv1"),
            WriteFile(@"Profile\.cargo\registry\cache\index.crates.io\serde-1.0.crate", "cargo1"),
            WriteFile(@"Roaming\Code\Cache\Cache_Data\c1.bin", "vscode1"),
            WriteFile(@"Roaming\Cursor\GPUCache\g1.bin", "cursor1"),
            WriteFile(@"Local\JetBrains\Rider2026\log\idea.log", "jb1"),
        };

        var kept = new[]
        {
            WriteFile(@"Local\pnpm\store\v3\files\active.bin", "pnpm-store"),
            WriteFile(@"Profile\.nuget\packages\xunit\pkg.nupkg", "nuget-pkg"),
            WriteFile(@"Profile\.cargo\bin\cargo.exe", "cargo-bin"),
            WriteFile(@"Profile\.cargo\credentials.toml", "cargo-creds"),
            WriteFile(@"Roaming\Code\User\settings.json", "{}"),
            WriteFile(@"Roaming\Code\User\globalStorage\state.vscdb", "db"),
            WriteFile(@"Roaming\Code\Local Storage\leveldb\001.ldb", "ls"),
        };

        var autoOutcome = JunkFiles.CleanDetailed("devtools", env, Now, autoMode: true, policy: policy);
        Assert.Equal(0, autoOutcome.FilesDeleted);
        Assert.All(caches, path => Assert.True(File.Exists(path), path));

        var manualOutcome = JunkFiles.CleanDetailed("devtools", env, Now, autoMode: false, policy: policy);
        Assert.Equal(caches.Length, manualOutcome.FilesDeleted);
        Assert.All(caches, path => Assert.False(File.Exists(path), path));
        Assert.All(kept, path => Assert.True(File.Exists(path), path));
    }

    [Fact]
    public void NtfsJunctionEscapeInsideOrAboveTargetRootIsRefused()
    {
        var env = Env();
        var policy = SandboxPolicy();
        var outsideSecret = WriteFile(@"Outside\secret.txt", "do-not-delete", Now.AddDays(-10));
        var outsideChrome = Path.Combine(_root, "Outside", "FakeChrome");
        var outsideCacheFile = WriteFile(@"Outside\FakeChrome\Default\Cache\Cache_Data\victim.bin", "do-not-delete", Now.AddDays(-10));
        var normalTemp = WriteFile(@"Temp\old.tmp", "delete-me", Now.AddDays(-5));

        var tempJunction = Path.Combine(_root, "Temp", "linked-outside");
        Assert.SkipUnless(MakeJunction(tempJunction, Path.Combine(_root, "Outside")), "Windows did not create a junction");

        var chromeJunction = Path.Combine(_root, "Local", "Google", "Chrome", "User Data");
        Assert.SkipUnless(MakeJunction(chromeJunction, outsideChrome), "Windows did not create a junction");

        var exoWebViewEscape = Path.Combine(_root, "ExoData", "webview", "EBWebView", "Default", "GPUCache", "escape");
        Assert.SkipUnless(MakeJunction(exoWebViewEscape, Path.Combine(_root, "Outside")), "Windows did not create a junction");

        Assert.False(JunkCleanCatalog.IsContainedWithinRoot(env.Temp, Path.Combine(tempJunction, "secret.txt")));
        Assert.False(JunkCleanCatalog.IsContainedWithinRoot(env.LocalAppData, Path.Combine(chromeJunction, @"Default\Cache\Cache_Data\victim.bin")));
        Assert.False(JunkCleanCatalog.IsContainedWithinRoot(env.ExoDataDir, Path.Combine(exoWebViewEscape, "secret.txt")));
        Assert.NotNull(DeletionGate.Refusal(Path.Combine(exoWebViewEscape, "secret.txt"), clean: true, owners: null, policy));
        Assert.Empty(JunkFiles.BrowserCacheFolders(env.LocalAppData, env.RoamingAppData));

        var tempOutcome = JunkFiles.CleanDetailed("temp", env, Now, autoMode: false, policy: policy);
        Assert.Equal(1, tempOutcome.FilesDeleted);
        Assert.True(tempOutcome.FilesSkippedReparse > 0);
        Assert.False(File.Exists(normalTemp));
        Assert.True(File.Exists(outsideSecret));

        var browserOutcome = JunkFiles.CleanDetailed("browsers", env, Now, autoMode: false, policy: policy);
        Assert.Equal(0, browserOutcome.FilesDeleted);
        Assert.True(File.Exists(outsideCacheFile));

        var exoOutcome = JunkFiles.CleanDetailed("exo", env, Now, autoMode: true, policy: policy);
        Assert.Equal(0, exoOutcome.FilesDeleted);
        Assert.True(exoOutcome.FilesSkippedReparse > 0);
        Assert.True(File.Exists(outsideSecret));
    }

    [Fact]
    public void AgeGuardsDirectoryAgeGuardsAndLockedFilesAreRespectedGracefully()
    {
        var env = Env();
        var policy = SandboxPolicy();

        var oldLoose = WriteFile(@"Temp\old.tmp", "old-bytes", Now.AddDays(-2));
        var freshLoose = WriteFile(@"Temp\fresh.tmp", "fresh-bytes", Now.AddHours(-2));
        var mixedDirOld = WriteFile(@"Temp\active-build\old.obj", "old", Now.AddDays(-3));
        var mixedDirFresh = WriteFile(@"Temp\active-build\new.obj", "new", Now.AddMinutes(-15));
        var staleDirFile = WriteFile(@"Temp\stale-build\old.obj", "stale", Now.AddDays(-3));
        var lockedFile = WriteFile(@"Temp\locked.tmp", "held-open", Now.AddDays(-3));

        var freshCrash = WriteFile(@"Local\CrashDumps\live.dmp", "writing", Now.AddMinutes(-5));
        var oldCrash = WriteFile(@"Local\CrashDumps\old.dmp", "finished", Now.AddHours(-3));

        using var lockStream = new FileStream(lockedFile, FileMode.Open, FileAccess.ReadWrite, FileShare.None);

        var tempPreview = JunkFiles.ScanDetailed(env, Now, autoMode: true, policy: policy).Single(c => c.Id == "temp");
        Assert.Equal(2, tempPreview.Files);
        Assert.Contains(tempPreview.Rules, r => r.RuleId == "sys.user-temp" && r.SkippedLocked == 1 && r.SkippedRecent >= 3);

        var tempClean = JunkFiles.CleanDetailed("temp", env, Now, autoMode: true, policy: policy);
        Assert.Equal(2, tempClean.FilesDeleted);
        Assert.False(File.Exists(oldLoose));
        Assert.False(File.Exists(staleDirFile));
        Assert.True(File.Exists(freshLoose));
        Assert.True(File.Exists(mixedDirOld));
        Assert.True(File.Exists(mixedDirFresh));
        Assert.True(File.Exists(lockedFile));

        var crashAutoClean = JunkFiles.CleanDetailed("crash", env, Now, autoMode: true, policy: policy);
        Assert.Equal(1, crashAutoClean.FilesDeleted);
        Assert.False(File.Exists(oldCrash));
        Assert.True(File.Exists(freshCrash));
    }

    [Fact]
    public void StaleExoRotatedLogsAndWebViewCachesAreCleanedWhileActiveLogCookiesAndSettingsStayProtected()
    {
        var env = Env();
        var policy = SandboxPolicy();
        var activeLog = WriteFile(@"ExoData\logs\app.log", "active", Now.AddDays(-10));
        var freshRotated = WriteFile(@"ExoData\logs\app.log.1", "fresh", Now.AddHours(-2));
        var staleOld = WriteFile(@"ExoData\logs\crash.old", "old-log", Now.AddDays(-3));
        var staleDump = WriteFile(@"ExoData\logs\hang.dmp", "old-dmp", Now.AddDays(-3));
        var settings = WriteFile(@"ExoData\settings.json", "{}", Now.AddDays(-10));
        var staleWebCache = WriteFile(@"ExoData\webview\EBWebView\Default\Cache\Cache_Data\f_01", "web-cache", Now.AddDays(-3));
        var staleEmbeddedGpu = WriteFile(@"ExoData\webview\EBWebView\WV2Profile_Exo\GPUCache\g_01", "gpu-cache", Now.AddDays(-3));
        var staleEpicWeb = WriteFile(@"ExoData\epic-webview\EBWebView\Default\DawnCache\e_01", "epic-gpu", Now.AddDays(-3));
        var freshWebCache = WriteFile(@"ExoData\webview\EBWebView\Default\DawnCache\fresh", "fresh-cache", Now.AddHours(-2));
        var exoCookies = WriteFile(@"ExoData\webview\EBWebView\Default\Cookies", "exo-cookie", Now.AddDays(-10));
        var exoLocalStorage = WriteFile(@"ExoData\webview\EBWebView\Default\Local Storage\leveldb\001.ldb", "exo-ls", Now.AddDays(-10));

        var stale = JunkCleanCatalog.StaleExoLogFiles(env.ExoDataDir, TimeSpan.FromDays(1), Now);
        Assert.Equal(2, stale.Count);
        Assert.Contains(stale, f => f.FullName == staleOld);
        Assert.Contains(stale, f => f.FullName == staleDump);

        Assert.NotNull(DeletionGate.Refusal(activeLog, clean: true, owners: null, policy));
        Assert.NotNull(DeletionGate.Refusal(settings, clean: true, owners: null, policy));
        Assert.NotNull(DeletionGate.Refusal(exoCookies, clean: true, owners: null, policy));
        Assert.NotNull(DeletionGate.Refusal(exoLocalStorage, clean: true, owners: null, policy));
        Assert.Null(DeletionGate.Refusal(staleOld, clean: true, owners: null, policy));
        Assert.Null(DeletionGate.Refusal(staleWebCache, clean: true, owners: null, policy));
        Assert.Null(DeletionGate.Refusal(staleEmbeddedGpu, clean: true, owners: null, policy));

        var preview = JunkFiles.ScanDetailed(env, Now, autoMode: true, policy: policy).Single(c => c.Id == "exo");
        Assert.Equal(5, preview.Files);

        var outcome = JunkFiles.CleanDetailed("exo", env, Now, autoMode: true, policy: policy);
        Assert.Equal(5, outcome.FilesDeleted);
        Assert.Equal(preview.Bytes, outcome.BytesReclaimed);
        Assert.False(File.Exists(staleOld));
        Assert.False(File.Exists(staleDump));
        Assert.False(File.Exists(staleWebCache));
        Assert.False(File.Exists(staleEmbeddedGpu));
        Assert.False(File.Exists(staleEpicWeb));
        Assert.True(File.Exists(activeLog));
        Assert.True(File.Exists(freshRotated));
        Assert.True(File.Exists(freshWebCache));
        Assert.True(File.Exists(exoCookies));
        Assert.True(File.Exists(exoLocalStorage));
        Assert.True(File.Exists(settings));
    }

    [Fact]
    public void WindowsUpdateDeliveryOptimizationAndCrashDumpRulesEnforceStrictAgeGuards()
    {
        var env = Env();
        var policy = SandboxPolicy();

        var oldWuFile = WriteFile(@"Windows\SoftwareDistribution\Download\old-pkg\cab.bin", "wu-old", Now.AddDays(-3));
        var activeWuOld = WriteFile(@"Windows\SoftwareDistribution\Download\active-pkg\old.bin", "wu-a1", Now.AddDays(-3));
        var activeWuNew = WriteFile(@"Windows\SoftwareDistribution\Download\active-pkg\new.bin", "wu-a2", Now.AddMinutes(-20));
        var oldDoFile = WriteFile(@"Windows\ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache\old.do", "do-old", Now.AddDays(-3));
        var freshDoFile = WriteFile(@"ProgramData\Microsoft\Windows\DeliveryOptimization\Cache\fresh.do", "do-fresh", Now.AddHours(-2));

        var minidump = WriteFile(@"Windows\Minidump\010126-1000-01.dmp", "mini", Now.AddDays(-2));
        var minidumpNote = WriteFile(@"Windows\Minidump\readme.txt", "keep", Now.AddDays(-2));
        var memoryDump = WriteFile(@"Windows\MEMORY.DMP", "kernel-dump", Now.AddDays(-2));
        var werLocal = WriteFile(@"Local\Microsoft\Windows\WER\ReportArchive\AppCrash_1\report.wer", "wer1", Now.AddDays(-2));
        var werMachine = WriteFile(@"ProgramData\Microsoft\Windows\WER\ReportQueue\AppCrash_2\report.wer", "wer2", Now.AddDays(-2));

        var autoUpdates = JunkFiles.CleanDetailed("updates", env, Now, autoMode: true, policy: policy);
        Assert.Equal(0, autoUpdates.FilesDeleted);
        Assert.True(File.Exists(oldWuFile));

        var manualUpdates = JunkFiles.CleanDetailed("updates", env, Now, autoMode: false, policy: policy);
        Assert.Equal(2, manualUpdates.FilesDeleted);
        Assert.False(File.Exists(oldWuFile));
        Assert.False(File.Exists(oldDoFile));
        Assert.True(File.Exists(activeWuOld));
        Assert.True(File.Exists(activeWuNew));
        Assert.True(File.Exists(freshDoFile));

        var crashClean = JunkFiles.CleanDetailed("crash", env, Now, autoMode: true, policy: policy);
        Assert.Equal(4, crashClean.FilesDeleted);
        Assert.False(File.Exists(minidump));
        Assert.False(File.Exists(memoryDump));
        Assert.False(File.Exists(werLocal));
        Assert.False(File.Exists(werMachine));
        Assert.True(File.Exists(minidumpNote));
    }

    [Fact]
    public void EmptyDirectoryPruningPreservesFreshEmptyDirsAndPrunesEmptiedStaleDirs()
    {
        var env = Env();
        var policy = SandboxPolicy();

        var freshEmpty = Path.Combine(env.Temp, "fresh-empty");
        Directory.CreateDirectory(freshEmpty);
        Directory.SetCreationTimeUtc(freshEmpty, Now.AddMinutes(-10));
        Directory.SetLastWriteTimeUtc(freshEmpty, Now.AddMinutes(-10));

        var oldEmpty = Path.Combine(env.Temp, "old-empty");
        Directory.CreateDirectory(oldEmpty);
        Directory.SetCreationTimeUtc(oldEmpty, Now.AddDays(-3));
        Directory.SetLastWriteTimeUtc(oldEmpty, Now.AddDays(-3));

        var staleWorkFile = WriteFile(@"Temp\stale-work\old.tmp", "old", Now.AddDays(-3));
        var staleWorkDir = Path.GetDirectoryName(staleWorkFile)!;

        var activeWorkFile = WriteFile(@"Temp\active-work\fresh.tmp", "fresh", Now.AddHours(-2));
        var activeWorkDir = Path.GetDirectoryName(activeWorkFile)!;

        var outcome = JunkFiles.CleanDetailed("temp", env, Now, autoMode: true, policy: policy);
        Assert.Equal(1, outcome.FilesDeleted);
        Assert.True(Directory.Exists(freshEmpty));
        Assert.False(Directory.Exists(oldEmpty));
        Assert.False(Directory.Exists(staleWorkDir));
        Assert.True(Directory.Exists(activeWorkDir));
        Assert.True(File.Exists(activeWorkFile));
    }

    [Fact]
    public void AutoCleanerRunsOnlyWhenIdleAndNothingActiveBlocksIt()
    {
        var clear = new JunkAutoClean.ActivityState(
            IsIdle: true,
            GameRunning: false,
            DownloadActive: false,
            CaptureActive: false,
            CallActive: false,
            InstallOrUpdateActive: false,
            OnBattery: false);

        Assert.True(JunkAutoClean.CanRunNow(clear));
        Assert.False(JunkAutoClean.CanRunNow(clear with { IsIdle = false }));
        Assert.False(JunkAutoClean.CanRunNow(clear with { GameRunning = true }));
        Assert.False(JunkAutoClean.CanRunNow(clear with { DownloadActive = true }));
        Assert.False(JunkAutoClean.CanRunNow(clear with { CaptureActive = true }));
        Assert.False(JunkAutoClean.CanRunNow(clear with { CallActive = true }));
        Assert.False(JunkAutoClean.CanRunNow(clear with { InstallOrUpdateActive = true }));
        Assert.False(JunkAutoClean.CanRunNow(clear with { OnBattery = true }));
    }

    [Fact]
    public void RunningOrUnknownOwnerProcessSkipsRuleInAutoMode()
    {
        var env = Env();
        var policy = SandboxPolicy();
        var chromeCache = WriteFile(@"Local\Google\Chrome\User Data\Default\Cache\Cache_Data\c1", "bytes", Now.AddDays(-3));
        var chromeRule = JunkCleanCatalog.Rules.Single(r => r.Id == "browser.chrome");

        var skipped = JunkCleanCatalog.CleanRule(chromeRule, env, Now, autoMode: true, runningProcesses: ["chrome"], policy: policy);
        Assert.True(skipped.SkippedOwnerRunning);
        Assert.Equal(0, skipped.FilesDeleted);
        Assert.True(File.Exists(chromeCache));

        var unknownPolicy = policy with { Running = () => null };
        var skippedUnknown = JunkCleanCatalog.CleanRule(chromeRule, env, Now, autoMode: true, runningProcesses: null, policy: unknownPolicy);
        Assert.True(skippedUnknown.SkippedOwnerRunning);
        Assert.Equal(0, skippedUnknown.FilesDeleted);
        Assert.True(File.Exists(chromeCache));
    }

    [Fact]
    public void AutoCleanRunCycleStopsWhenQuietEndsAndTracksItemizedBytesWhileSkippingOptInCategories()
    {
        var env = Env();
        var policy = SandboxPolicy();
        var tempFile = WriteFile(@"Temp\stale.tmp", "1234567890", Now.AddDays(-3));
        var crashFile = WriteFile(@"Local\CrashDumps\old.dmp", "abcdefghij", Now.AddHours(-3));
        var thumbFile = WriteFile(@"Local\Microsoft\Windows\Explorer\thumbcache_32.db", "thumb-data", Now.AddHours(-3));
        var npmFile = WriteFile(@"Local\npm-cache\_cacache\pkg.tgz", "opt-in-dev", Now.AddDays(-5));

        var checks = 0;
        var aborted = JunkAutoClean.RunCycle(
            env,
            Now,
            ["temp", "crash", "thumbs"],
            stillQuiet: () => ++checks < 1,
            runningProcesses: [],
            policy: policy);
        Assert.False(aborted.Completed);
        Assert.Equal(1, aborted.FilesDeleted);
        Assert.Equal(10, aborted.BytesReclaimed);
        Assert.Single(aborted.Summaries, s => s.Id == "temp" && s.BytesBefore == 10 && s.BytesReclaimed == 10 && s.FilesDeleted == 1);
        Assert.False(File.Exists(tempFile));
        Assert.True(File.Exists(crashFile));
        Assert.True(File.Exists(thumbFile));

        var completed = JunkAutoClean.RunCycle(
            env,
            Now,
            ["temp", "crash", "thumbs", "devtools", "browsers"],
            stillQuiet: () => true,
            runningProcesses: [],
            policy: policy);
        Assert.True(completed.Completed);
        Assert.Equal(2, completed.FilesDeleted);
        Assert.Equal(20, completed.BytesReclaimed);
        Assert.Contains(completed.Summaries, s => s.Id == "crash" && s.BytesReclaimed == 10 && s.FilesDeleted == 1);
        Assert.Contains(completed.Summaries, s => s.Id == "thumbs" && s.BytesReclaimed == 10 && s.FilesDeleted == 1);
        Assert.DoesNotContain(completed.Summaries, s => s.Id is "devtools" or "browsers");
        Assert.False(File.Exists(crashFile));
        Assert.False(File.Exists(thumbFile));
        Assert.True(File.Exists(npmFile));
    }

    public void Dispose()
    {
        foreach (var link in _junctions)
        {
            if (!Directory.Exists(link)) continue;
            using var rmdir = Process.Start(new ProcessStartInfo("cmd", $"/c rmdir \"{link}\"")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
            });
            rmdir?.WaitForExit();
        }
        if (Directory.Exists(_root))
            DeletionGate.DeleteDirectory(_root, recursive: true);
    }
}
