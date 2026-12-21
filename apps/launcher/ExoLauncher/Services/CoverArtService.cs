using System.Collections.Concurrent;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// Cover art: download to disk; prefer virtual-host URLs for the UI (lightweight, many tiles).
/// Steam / Epic portrait CDNs are safe first-paint stand-ins while the disk cache warms.
/// Uncached with no official CDN → null → UI title plate.
/// </summary>
public static partial class CoverArtService
{
    // Keep first paint clear of speculative cover downloads. Search explicitly
    // opts out because those results were requested by the user just now.
    internal static readonly TimeSpan FirstPaintCoverWarmDelay = TimeSpan.FromMilliseconds(50);
    internal const int BackgroundWarmConcurrency = 4;
    internal const int RequestedWarmConcurrency = 4;
    internal const int RequestedWarmNotificationBatchSize = 4;

    internal enum ArtworkWarmIntent
    {
        Library,
        UserRefetch,
    }

    private static readonly HttpClient CoverHttp = CreateCoverHttpClient();
    private static readonly SemaphoreSlim BackgroundArtworkGate = new(BackgroundWarmConcurrency, BackgroundWarmConcurrency);
    private static readonly SemaphoreSlim RequestedArtworkGate = new(RequestedWarmConcurrency, RequestedWarmConcurrency);
    private static int _cacheMaintenanceStarted;
    private static readonly object CacheMaintenanceGate = new();
    private static GameEntry[] _activeCacheMaintenanceLibrary = [];
    private static readonly HashSet<string> CacheImageExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".jpg", ".jpeg", ".png", ".webp", ".gif",
    };

    public static string CacheRoot => Path.Combine(PathHelper.AppDataDir, "covers");

    /// <summary>Legacy cache URL host. Native tiles resolve this back to a local file.</summary>
    public const string VirtualHost = "covers.exo-launcher.local";

    /// <summary>Virtual-host base URL emitted for large cache files (CSP-allowlisted).</summary>
    public static string VirtualHostOrigin => $"https://{VirtualHost}";

    /// <summary>Steam 404 placeholders are ~870B JPEGs — never treat those as covers.</summary>
    public const int MinCoverBytes = 12_000;

    /// Vertical Steam library posters only (2:3). Prefer 2x so tiles and sheets
    /// stay sharp; 1x is the fallback when 2x 404s. Never header/capsule —
    /// those are landscape and look bad on portrait cards.
    private static readonly string[] SteamPosterTemplates =
    [
        "https://cdn.cloudflare.steamstatic.com/steam/apps/{0}/library_600x900_2x.jpg",
        "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{0}/library_600x900_2x.jpg",
        "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{0}/library_600x900_2x.jpg",
        "https://steamcdn-a.akamaihd.net/steam/apps/{0}/library_600x900_2x.jpg",
        "https://cdn.cloudflare.steamstatic.com/steam/apps/{0}/library_600x900.jpg",
        "https://cdn.akamai.steamstatic.com/steam/apps/{0}/library_600x900.jpg",
        "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{0}/library_600x900.jpg",
        "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{0}/library_600x900.jpg",
        "https://steamcdn-a.akamaihd.net/steam/apps/{0}/library_600x900.jpg",
    ];

    /// Newer Steam apps publish portrait art as hashed library_capsule under
    /// store_item_assets — classic …/library_600x900.jpg often 404s even when
    /// the official 600×900 poster exists.
    private static readonly string[] SteamLibraryCapsuleCdnPrefixes =
    [
        "https://shared.akamai.steamstatic.com/store_item_assets/",
        "https://shared.fastly.steamstatic.com/store_item_assets/",
        "https://shared.cloudflare.steamstatic.com/store_item_assets/",
    ];

    /// Hard titles search often misses (Epic exclusives still on Steam CDN, short names, etc.).
    /// Key = NormalizeTitleKey. Value = Steam app id used only for cover art.
    private static readonly Dictionary<string, string> SeedTitleSteamIds = new(StringComparer.OrdinalIgnoreCase)
    {
        // Epic store / short-name titles where Steam search often returns empty,
        // but library_600x900 art still lives on steamstatic CDN.
        ["rocket league"] = "252950",
        ["meccha chameleon"] = "4704690",
        ["mecha chameleon"] = "4704690",
        ["beast of reincarnation"] = "2001760",
        ["wuthering waves"] = "3513350",
        ["wuwa"] = "3513350",
        ["nba 2k26"] = "3472040",
        ["nba2k26"] = "3472040",
        ["nba 2k25"] = "2878980",
        ["nba2k25"] = "2878980",
        ["wwe 2k25"] = "2878960",
        ["wwe2k25"] = "2878960",
        ["grand theft auto v"] = "271590",
        ["gta v"] = "271590",
        ["gta 5"] = "271590",
        ["gtav"] = "271590",
        ["red dead redemption 2"] = "1174180",
        ["rdr2"] = "1174180",
        ["cyberpunk 2077"] = "1091500",
        ["elden ring"] = "1245620",
        ["hades"] = "1145360",
        ["hades ii"] = "1145350",
        ["hades 2"] = "1145350",
        ["among us"] = "945360",
        ["fall guys"] = "1904540",
        ["the witcher 3 wild hunt"] = "292030",
        ["witcher 3"] = "292030",
        ["assassins creed valhalla"] = "2208920",
        ["assassins creed odyssey"] = "812140",
        ["control"] = "870780",
        ["death stranding"] = "1850570",
        ["death stranding directors cut"] = "1850570",
        ["horizon zero dawn"] = "1151640",
        ["horizon forbidden west complete edition"] = "2420110",
        ["horizon forbidden west"] = "2420110",
        ["god of war"] = "1593500",
        ["god of war ragnarok"] = "2322010",
        ["marvels spider man remastered"] = "1817070",
        ["spider man remastered"] = "1817070",
        ["ghost of tsushima directors cut"] = "2215430",
        ["ghost of tsushima"] = "2215430",
        ["star wars jedi fallen order"] = "1172380",
        ["star wars jedi survivor"] = "1774580",
        ["it takes two"] = "1426210",
        ["a plague tale innocence"] = "752590",
        ["a plague tale requiem"] = "1182900",
        ["metro exodus"] = "412020",
        ["borderlands 3"] = "397540",
        ["outer wilds"] = "753640",
        ["subnautica"] = "264710",
        ["deep rock galactic"] = "548430",
        ["no mans sky"] = "275850",
        ["palworld"] = "1623730",
        ["helldivers 2"] = "553850",
        ["baldurs gate 3"] = "1086940",
        ["bg3"] = "1086940",
        ["black myth wukong"] = "2358720",
        ["monster hunter wilds"] = "2246340",
        ["destiny 2"] = "1085660",
        ["warframe"] = "230410",
        ["path of exile"] = "238960",
        ["path of exile 2"] = "2694490",
        ["diablo iv"] = "2344520",
        ["overwatch 2"] = "2357570",
        ["apex legends"] = "1172470",
        ["pubg battlegrounds"] = "578080",
        ["playerunknowns battlegrounds"] = "578080",
        ["dota 2"] = "570",
        ["counter strike 2"] = "730",
        ["cs2"] = "730",
        ["team fortress 2"] = "440",
        ["terraria"] = "105600",
        ["stardew valley"] = "413150",
        ["sea of thieves"] = "1172620",
        ["forza horizon 5"] = "1551360",
        ["forza horizon 4"] = "1293830",
        ["halo infinite"] = "1240440",
        ["gears 5"] = "1097840",
        ["microsoft flight simulator"] = "1250410",
        ["flight simulator"] = "1250410",
        ["the finals"] = "2073850",
        ["delta force"] = "2507950",
        ["marvel rivals"] = "2767030",
        ["schedule i"] = "3164500",
        ["peak"] = "3527290",
        ["repo"] = "3241660",
        ["inzoi"] = "2456740",
        ["split fiction"] = "2001120",
        ["clair obscur expedition 33"] = "1903340",
        ["expedition 33"] = "1903340",
        ["kingdom come deliverance 2"] = "1771300",
        ["stalker 2 heart of chornobyl"] = "1643320",
        ["indiana jones and the great circle"] = "2677660",
        ["south of midnight"] = "1934570",
        ["doom the dark ages"] = "3017860",
        ["assasins creed shadows"] = "3159330",
        ["assassins creed shadows"] = "3159330",
        ["silent hill 2"] = "2124490",
        ["silent hill 2 remake"] = "2124490",
        ["metaphor refantazio"] = "2679460",
        ["ff7 rebirth"] = "2909400",
        ["final fantasy vii rebirth"] = "2909400",
        ["dragon age the veilguard"] = "1845910",
        ["space marine 2"] = "2183900",
        ["warhammer 40000 space marine 2"] = "2183900",
    };

    private static readonly ConcurrentDictionary<string, byte> WarmInFlight = new(StringComparer.OrdinalIgnoreCase);
    private static readonly object QualityUpgradeGate = new();
    internal static readonly TimeSpan PortraitQualityRetry = TimeSpan.FromDays(1);
    private static readonly TimeSpan PortraitNoGainRetry = TimeSpan.FromDays(30);
    internal static readonly TimeSpan HeroQualityRetry = TimeSpan.FromDays(1);
    private static readonly TimeSpan HeroNoGainRetry = TimeSpan.FromDays(30);
    private static readonly Lock WriterLock = new();
    private static readonly Dictionary<string, (int Users, SemaphoreSlim? Queue)> ArtworkWriters =
        new(StringComparer.OrdinalIgnoreCase);
    private static readonly ArtworkCache<(long Len, long Mtime, int W, int H)> ImageSizeCache = new();
    private static readonly ArtworkCache<(long Len, long Mtime, bool Ok)> ImageHeaderCache = new();
    private static readonly SteamTitleMap TitleSteamMap = new();
    private const string GameTitleBindingPrefix = "@title:";
    /// <summary>Steam app ids whose CDN posters 404'd — do not keep dead URLs on tiles.</summary>
    private static readonly ArtworkCache<byte> DeadSteamCdn = new();
    /// <summary>Hashed library_capsule CDN URLs from GetItems — first-paint that actually 200s.</summary>
    private static readonly ArtworkCache<string> SteamCapsuleCdn = new();
    /// <summary>Steam community icon hashes from GetItems, used only when no poster exists.</summary>
    private static readonly ArtworkCache<string> SteamCommunityIcon = new();
    /// <summary>Titles already reported as having no portrait; keeps the log to one line each.</summary>
    private static readonly ArtworkCache<byte> NoArtLogged = new();

    internal const int CacheEntryCap = 4096;

    internal sealed class ArtworkCache<T>(int capacity = CacheEntryCap)
    {
        private readonly ConcurrentDictionary<string, T> _entries = new(StringComparer.OrdinalIgnoreCase);
        private readonly Lock _trim = new();
        private int _writes;

        public int Count => _entries.Count;
        public IEnumerable<KeyValuePair<string, T>> Entries => _entries;
        public bool TryGetValue(string key, [MaybeNullWhen(false)] out T value) => _entries.TryGetValue(key, out value);
        public bool Remove(string key) => _entries.TryRemove(key, out _);

        public void Set(string key, T value)
        {
            _entries[key] = value;
            CheckSize();
        }

        public bool TryAdd(string key, T value)
        {
            if (!_entries.TryAdd(key, value)) return false;
            CheckSize();
            return true;
        }

        private void CheckSize()
        {
            if ((Interlocked.Increment(ref _writes) & 63) != 0) return;
            lock (_trim) TrimBounded(_entries, capacity);
        }
    }

    internal static int TrimBounded<TKey, TValue>(ConcurrentDictionary<TKey, TValue> cache, int cap = CacheEntryCap) where TKey : notnull
    {
        var count = cache.Count;
        if (count <= cap) return 0;
        var excess = count - (cap * 3 / 4);
        var removed = 0;
        foreach (var entry in cache)
            if (cache.TryRemove(entry) && ++removed == excess) break;
        return removed;
    }

    private readonly record struct CacheFileMeta(long Length, long LastWriteTimeUtcTicks);
    private sealed record CoverCacheSnapshot(string Root, Dictionary<string, CacheFileMeta> Files);

    public static IReadOnlyList<GameEntry> WithCovers(IEnumerable<GameEntry> games)
    {
        var list = games as IReadOnlyList<GameEntry> ?? games.ToList();
        if (list.Count == 0) return Array.Empty<GameEntry>();
        var cacheFiles = SnapshotCacheFiles();
        var result = new GameEntry[list.Count];
        for (var i = 0; i < list.Count; i++)
            result[i] = WithCover(list[i], cacheFiles);
        return result;
    }

    public static GameEntry WithCover(GameEntry g) => WithCover(g, cacheFiles: null);

    private static GameEntry WithCover(GameEntry g, CoverCacheSnapshot? cacheFiles)
    {
        var preferred = ResolvePreferredUrl(g, cacheFiles);

        if (!string.IsNullOrWhiteSpace(preferred))
        {
            if (string.Equals(preferred, g.CoverUrl, StringComparison.Ordinal))
                return g;
            return CloneWithCover(g, preferred, CoverSourceFor(g, preferred));
        }

        // Official portrait CDN while disk cache warms — Steam library_600x900,
        // or Epic/Riot tall art from the local EGL catalog / seeded URLs.
        var provisional = ProvisionalStorePosterUrl(g);
        if (provisional is not null)
            return CloneWithCover(g, provisional, CoverSourceFor(g, provisional));

        if (!string.IsNullOrWhiteSpace(g.CoverUrl) &&
            g.CoverUrl.StartsWith(VirtualHostOrigin + "/", StringComparison.OrdinalIgnoreCase) &&
            TryResolveLocalFile(g.CoverUrl, cacheFiles) is null)
            return CloneWithCover(g, coverUrl: null, coverSource: null);

        if (!string.IsNullOrWhiteSpace(g.CoverUrl) && !IsUiLoadableCoverUrl(g.CoverUrl))
            return CloneWithCover(g, coverUrl: null, coverSource: null);

        return g;
    }

    private static CoverCacheSnapshot SnapshotCacheFiles()
    {
        var root = Path.TrimEndingDirectorySeparator(CacheRoot);
        var files = new Dictionary<string, CacheFileMeta>(StringComparer.OrdinalIgnoreCase);
        try
        {
            if (!Directory.Exists(root)) return new CoverCacheSnapshot(root, files);
            var entries = new System.IO.Enumeration.FileSystemEnumerable<(string Name, long Length, long Mtime)>(
                root,
                (ref System.IO.Enumeration.FileSystemEntry entry) =>
                    (entry.FileName.ToString(), entry.Length, entry.LastWriteTimeUtc.Ticks))
            {
                ShouldIncludePredicate = (ref System.IO.Enumeration.FileSystemEntry entry) => !entry.IsDirectory,
            };
            foreach (var (name, length, mtime) in entries)
            {
                if (!string.IsNullOrEmpty(name))
                    files[name] = new CacheFileMeta(length, mtime);
            }
        }
        catch { /* per-file fallback would behave identically when empty/unreadable */ }
        return new CoverCacheSnapshot(root, files);
    }

    private static CacheFileMeta? ReadImageMeta(string path)
    {
        try
        {
            var file = new FileInfo(path);
            return file.Exists ? new(file.Length, file.LastWriteTimeUtc.Ticks) : null;
        }
        catch (Exception ex) when (ex is ArgumentException or IOException or UnauthorizedAccessException or NotSupportedException)
        {
            return null;
        }
    }

    /// Immediate official portrait URL for search / first paint. Disk cache +
    /// virtual host still win via <see cref="ResolvePreferredUrl"/> when present.
    public static string? ProvisionalStorePosterUrl(GameEntry g)
    {
        var steam = ProvisionalSteamPosterUrl(g);
        if (steam is not null) return steam;
        var epic = ProvisionalEpicPosterUrl(g);
        if (epic is not null) return epic;
        if (g.Store == StoreKind.Gog && IsAllowlistedCdnCover(g.CoverUrl))
            return g.CoverUrl;
        return null;
    }

    /// Immediate official Steam portrait URL (library_600x900) for search / first paint.
    /// Disk cache + virtual host still win via <see cref="ResolvePreferredUrl"/> when present.
    public static string? ProvisionalSteamPosterUrl(GameEntry g)
    {
        var appId = CardArtAppId(g) ?? MappedSteamAppId(g);
        if (appId is null || DeadSteamCdn.TryGetValue(appId, out _)) return null;
        if (SteamCapsuleCdn.TryGetValue(appId, out var hashed) &&
            !string.IsNullOrWhiteSpace(hashed) &&
            IsOfficialSteamPortraitCdn(hashed))
            return hashed;
        return SteamPortraitCdnUrl(appId);
    }

    public static string SteamPortraitCdnUrl(string appId) =>
        string.Format(SteamPosterTemplates[0], appId);

    /// Epic Games Store tall art for Epic/Riot titles. EGL catcache first so a
    /// friend's Fortnite cover is the local catalog, not a network scrape.
    public static string? ProvisionalEpicPosterUrl(GameEntry g)
    {
        if (g.Store is not StoreKind.Epic and not StoreKind.Riot) return null;
        var local = EpicCatCacheArt.FindPortraitUrl(g.Title, g.LaunchTarget, EpicArtifactSuffix(g));
        if (IsOfficialEpicPortraitCdn(local)) return local;
        var seed = EpicCatalogArt.TrySeedPortraitUrl(g.Title);
        if (IsOfficialEpicPortraitCdn(seed)) return seed;
        return IsOfficialEpicPortraitCdn(g.CoverUrl) ? g.CoverUrl : null;
    }

    /// <summary>True for official Steam portrait CDN paths (not heroes / wide capsules).</summary>
    public static bool IsOfficialSteamPortraitCdn(string? url)
    {
        if (!TryParseHttpsDefaultPort(url, out var uri) || !IsSteamImageHost(uri)) return false;
        var path = uri.AbsolutePath;
        if (path.Contains("library_hero", StringComparison.OrdinalIgnoreCase) ||
            path.EndsWith("/header.jpg", StringComparison.OrdinalIgnoreCase) ||
            path.Contains("capsule_231", StringComparison.OrdinalIgnoreCase) ||
            path.Contains("capsule_184", StringComparison.OrdinalIgnoreCase) ||
            path.Contains("capsule_616", StringComparison.OrdinalIgnoreCase) ||
            path.Contains("capsule_sm", StringComparison.OrdinalIgnoreCase))
            return false;
        return path.Contains("library_600x900", StringComparison.OrdinalIgnoreCase)
               || path.Contains("library_capsule", StringComparison.OrdinalIgnoreCase);
    }

    public static bool IsAllowlistedCdnCover(string? url)
    {
        if (!TryParseHttpsDefaultPort(url, out _)) return false;
        if (IsOfficialSteamPortraitCdn(url) || IsOfficialEpicPortraitCdn(url)) return true;
        return HttpsHostIs(url, "ddragon.leagueoflegends.com")
               || HttpsHostIs(url, "images.gog-statics.com", "gog-statics.com")
               || HttpsHostIs(url, "riotgames.com", "playvalorant.com", "leagueoflegends.com")
               || HttpsHostIs(url, "store-images.s-microsoft.com", "images-eds-ssl.xboxlive.com")
               || HttpsHostIs(url, "ubisoft.com", "ubi.com")
               || HttpsHostIs(url, "ea.com", "origin.com")
               || HttpsHostIs(url, "blizzard.com", "battle.net");
    }

    private static bool HttpsHostIs(string? url, params string[] hosts)
    {
        if (!TryParseHttpsDefaultPort(url, out var uri)) return false;
        foreach (var host in hosts)
        {
            if (HostMatches(uri, host)) return true;
        }
        return false;
    }

    private static bool TryParseHttpsDefaultPort(string? value, out Uri uri)
    {
        uri = null!;
        if (string.IsNullOrWhiteSpace(value) ||
            !Uri.TryCreate(value, UriKind.Absolute, out var parsed) ||
            !parsed.Scheme.Equals(Uri.UriSchemeHttps, StringComparison.OrdinalIgnoreCase) ||
            !parsed.IsDefaultPort ||
            !string.IsNullOrEmpty(parsed.UserInfo) ||
            string.IsNullOrWhiteSpace(parsed.IdnHost))
            return false;
        uri = parsed;
        return true;
    }

    private static bool HostMatches(Uri uri, string host) =>
        uri.IdnHost.Equals(host, StringComparison.OrdinalIgnoreCase) ||
        uri.IdnHost.EndsWith("." + host, StringComparison.OrdinalIgnoreCase);

    /// The Riot Client's local API names the theme manifest; only its CDN is fetched.
    private static bool IsRiotThemeManifestUrl([System.Diagnostics.CodeAnalysis.NotNullWhen(true)] string? url) =>
        TryParseHttpsDefaultPort(url, out var uri) && HostMatches(uri, "riotcdn.net");

    private static bool IsSteamImageHost(Uri uri) =>
        HostMatches(uri, "steamstatic.com") ||
        uri.IdnHost.Equals("steamcdn-a.akamaihd.net", StringComparison.OrdinalIgnoreCase);

    internal static bool IsApprovedArtworkDownloadUrl(string? url)
    {
        if (!TryParseHttpsDefaultPort(url, out var uri)) return false;
        if (IsSteamImageHost(uri)) return true;
        return HostMatches(uri, "epicgames.com") ||
               HostMatches(uri, "unrealengine.com") ||
               HostMatches(uri, "gog-statics.com") ||
               HostMatches(uri, "riotgames.com") ||
               HostMatches(uri, "riotcdn.net") ||
               HostMatches(uri, "playvalorant.com") ||
               HostMatches(uri, "leagueoflegends.com") ||
               HostMatches(uri, "store-images.s-microsoft.com") ||
               HostMatches(uri, "images-eds-ssl.xboxlive.com") ||
               HostMatches(uri, "ubisoft.com") ||
               HostMatches(uri, "ubi.com") ||
               HostMatches(uri, "ea.com") ||
               HostMatches(uri, "origin.com") ||
               HostMatches(uri, "blizzard.com") ||
               HostMatches(uri, "battle.net");
    }

    /// Best available art for a game: official native cache → validated local folder art.
    public static string? ResolvePreferredUrl(GameEntry g) =>
        ResolvePreferredUrl(g, cacheFiles: null);

    private static readonly string[] CoverCandidateExts = [".jpg", ".png", ".jpeg", ".webp"];
    private static readonly string[] LocalFolderCoverNames =
    [
        "cover.jpg", "cover.png", "library.jpg", "poster.png",
        "icon.png", "cover.jpeg", "game.ico", "icon.ico",
    ];

    private static string? ResolvePreferredUrl(GameEntry g, CoverCacheSnapshot? cacheFiles)
    {
        // Gather every portrait file this game could use, then pick the sharpest.
        // Landscape art has a separate hero_* cache and ResolveWideArtUrl path.
        var root = cacheFiles?.Root ?? Path.TrimEndingDirectorySeparator(CacheRoot);
        string? bestName = null;
        double bestRank = 0;

        void ConsiderFile(string fileName)
        {
            CacheFileMeta? meta = null;
            if (cacheFiles is not null)
            {
                if (!cacheFiles.Files.TryGetValue(fileName, out var file)) return;
                meta = file;
            }
            if (string.Equals(fileName, bestName, StringComparison.OrdinalIgnoreCase)) return;
            var rank = PortraitRank(Path.Combine(root, fileName), meta);
            if (rank > bestRank)
            {
                bestName = fileName;
                bestRank = rank;
            }
        }

        // Steam cache (native app id, or mapped Steam id for Epic/etc. covers only).
        // Read-only: the Steam library-cache import and landscape discard run
        // once inside the serialized warm (DownloadSteamPosterAsync).
        var appId = CardArtAppId(g) ?? MappedSteamAppId(g);
        if (appId is not null)
        {
            ConsiderFile(appId + ".jpg");
            ConsiderFile(appId + "_2x.jpg");
        }

        // Riot ships no public cover endpoint; its art arrives from the Epic
        // catalog warm and is cached under the product id.
        if (g.Store == StoreKind.Riot)
        {
            var productId = RiotProductId(g);
            if (!string.IsNullOrWhiteSpace(productId))
            {
                foreach (var safe in CacheIdentityCandidates(productId))
                {
                    foreach (var ext in CoverCandidateExts)
                        ConsiderFile("riot_" + safe + ext);
                    ConsiderFile("riot_" + safe + "_card.png");
                }
            }
        }

        // Per-id cache slug — also where portrait art fetched by title lands,
        // so a Steam title with only hero art can still gain a real poster.
        foreach (var slug in CacheIdentityCandidates(g.Id))
        {
            foreach (var ext in CoverCandidateExts)
                ConsiderFile(slug + ext);
        }

        // GOG product art from the official GOG cache.
        if (g.Store == StoreKind.Gog)
        {
            var gogId = GogProductId(g);
            if (gogId is not null)
                ConsiderFile("gog_" + gogId + ".jpg");
        }

        if (bestName is null)
        {
            ConsiderFile(GameIconArt.CacheFileName(g.Id));
            if (appId is not null)
            {
                var steamId = "steam:" + appId;
                if (!string.Equals(g.Id, steamId, StringComparison.OrdinalIgnoreCase))
                    ConsiderFile(GameIconArt.CacheFileName(steamId));
            }
        }

        if (bestName is not null && VirtualArtUrl(bestName) is { } preferred) return preferred;

        // 4) Local install folder art
        if (!string.IsNullOrWhiteSpace(g.Path) && Directory.Exists(g.Path))
        {
            foreach (var name in LocalFolderCoverNames)
            {
                var hit = Path.Combine(g.Path, name);
                if (!IsValidImageFile(hit) && !hit.EndsWith(".ico", StringComparison.OrdinalIgnoreCase))
                    continue;
                if (hit.EndsWith(".ico", StringComparison.OrdinalIgnoreCase) && !File.Exists(hit))
                    continue;
                try
                {
                    if (!File.Exists(hit)) continue;
                    var isIco = hit.EndsWith(".ico", StringComparison.OrdinalIgnoreCase);
                    if (!isIco && !IsPortraitCover(hit)) continue;

                    Directory.CreateDirectory(root);
                    var safe = isIco
                        ? GameIconArt.CacheFileName(g.Id)
                        : "local_" + Convert.ToHexString(
                            System.Security.Cryptography.SHA256.HashData(
                                System.Text.Encoding.UTF8.GetBytes(hit.ToLowerInvariant())))[..16]
                          + Path.GetExtension(hit);
                    var dest = Path.Combine(root, safe);
                    if (!File.Exists(dest) || !IsPortraitCover(dest))
                    {
                        if (isIco)
                        {
                            if (!GameIconArt.TryWritePlateFromImage(hit, dest))
                                continue;
                        }
                        else
                            CopyImage(hit, dest);
                    }
                    var destInfo = new FileInfo(dest);
                    if (destInfo.Exists && cacheFiles is not null)
                        cacheFiles.Files[safe] = new CacheFileMeta(destInfo.Length, destInfo.LastWriteTimeUtc.Ticks);
                    if (!IsPortraitCover(dest))
                    {
                        DiscardIfLandscape(dest);
                        cacheFiles?.Files.Remove(safe);
                        continue;
                    }
                    var url = PreferLocalArt(dest, safe);
                    if (url is not null) return url;
                }
                catch { /* try next */ }
            }
        }

        return null;
    }

    private static string? MappedSteamAppId(GameEntry g)
    {
        // A native port is no Steam game: its title ("Star Fox 64 (Starship)") binds an unrelated one.
        if (g.Store is StoreKind.Minecraft or StoreKind.Roblox || Adapters.RecompInstallations.For(g) is not null) return null;
        var titleKeys = TitleLookupKeys(g.Title);
        if (TitleSteamMap.Find(g, titleKeys) is { } exact) return exact;
        // Prefix seed match only: "grand theft auto v epic" → "grand theft auto v"
        // Avoid short substring traps (e.g. "control" inside unrelated titles).
        string? partial = null;
        var partialLen = 0;
        foreach (var key in titleKeys)
        {
            foreach (var (seedKey, seedId) in SeedTitleSteamIds)
            {
                if (!IsUsableAppId(seedId) || seedKey.Length < 6) continue;
                if (key.StartsWith(seedKey, StringComparison.Ordinal) || seedKey.StartsWith(key, StringComparison.Ordinal))
                {
                    if (seedKey.Length > partialLen)
                    {
                        partialLen = seedKey.Length;
                        partial = seedId;
                    }
                }
            }
        }
        return partial;
    }

    /// Exact catalog identity already established by the native store id,
    /// the resolved cover URL, or Exo's persisted title-to-Steam art binding.
    /// This never performs a live title search and must not be used as proof
    /// that the user owns a Steam license.
    internal static string GameTitleBindingKey(string gameId) =>
        GameTitleBindingPrefix + gameId;

    internal static string NormalizedTitleBinding(string title)
    {
        var cleaned = CleanSearchTitle(title);
        var normalized = NormalizeTitleKey(cleaned);
        return string.IsNullOrWhiteSpace(normalized)
            ? NormalizeTitleKey(SplitCamelTitle(title))
            : normalized;
    }

    private static void InvalidateSlugPortrait(string gameId)
    {
        foreach (var slug in CacheIdentityCandidates(gameId))
        {
            foreach (var extension in new[] { ".jpg", ".png", ".jpeg", ".webp" })
                TryDelete(Path.Combine(CacheRoot, slug + extension));
        }
    }

    /// Map keys for a title: raw normalize plus camel/digit-split so
    /// <c>ForzaHorizon5</c> hits the same seed as <c>Forza Horizon 5</c>.
    private static string[] TitleLookupKeys(string title)
    {
        var key = NormalizeTitleKey(title);
        if (string.IsNullOrWhiteSpace(key)) return [];
        var expanded = SplitCamelTitle(title);
        if (ReferenceEquals(expanded, title)) return [key];
        var split = NormalizeTitleKey(expanded);
        if (string.IsNullOrWhiteSpace(split) || split.Equals(key, StringComparison.Ordinal))
            return [key];
        return [key, split];
    }

    private static bool IsUsableAppId(string? id)
    {
        if (string.IsNullOrEmpty(id) || id == "0") return false;
        foreach (var c in id)
            if (!char.IsDigit(c)) return false;
        return true;
    }

    internal static string? GogProductId(GameEntry g)
    {
        if (g.Store != StoreKind.Gog) return null;
        if (g.Id.StartsWith("gog:", StringComparison.OrdinalIgnoreCase))
        {
            var id = g.Id["gog:".Length..];
            if (id.All(char.IsDigit)) return id;
        }
        if (!string.IsNullOrWhiteSpace(g.LaunchTarget) && g.LaunchTarget.All(char.IsDigit))
            return g.LaunchTarget;
        return null;
    }

    private static string NormalizeTitleKey(string title)
    {
        var lower = title.ToLowerInvariant();
        Span<char> kept = lower.Length <= 256 ? stackalloc char[lower.Length] : new char[lower.Length];
        var length = 0;
        foreach (var c in lower)
            if (char.IsLetterOrDigit(c) || c == ' ') kept[length++] = c;
        return length == lower.Length ? lower.Trim(' ') : new string(kept[..length].Trim(' '));
    }

    /// <summary>How long a failed Steam title lookup stays blocked before retry.</summary>
    internal static readonly TimeSpan NegativeTitleMapTtl = TimeSpan.FromHours(18);

    /// <summary>True when a negative map value should still block Steam title retries.</summary>
    internal static bool IsActiveNegativeCache(string value, DateTimeOffset? at = null)
    {
        if (string.IsNullOrEmpty(value) || !value.StartsWith("0:", StringComparison.Ordinal) ||
            !long.TryParse(value.AsSpan(2), System.Globalization.NumberStyles.None,
                System.Globalization.CultureInfo.InvariantCulture, out var unix)) return false;
        var now = (at ?? DateTimeOffset.UtcNow).ToUnixTimeSeconds();
        return unix <= now && unix > now - (long)NegativeTitleMapTtl.TotalSeconds;
    }

    /// True when the cover URL is a local cache file, a virtual-host cache name,
    /// or an official Steam/Epic/GOG/Riot portrait CDN.
    public static bool IsUiLoadableCoverUrl(string? url)
    {
        if (string.IsNullOrWhiteSpace(url)) return false;
        if (url.StartsWith("data:image/", StringComparison.OrdinalIgnoreCase)) return true;
        if (url.StartsWith("blob:", StringComparison.OrdinalIgnoreCase)) return true;
        if (url.StartsWith(VirtualHostOrigin + "/", StringComparison.OrdinalIgnoreCase))
        {
            var rest = url[(VirtualHostOrigin.Length + 1)..];
            return rest.Length > 0
                   && !rest.Contains("..", StringComparison.Ordinal)
                   && !rest.Contains('/')
                   && !rest.Contains('\\');
        }
        // Classic /steam/apps/{id}/library_600x900.jpg is a first-paint guess that
        // 404s on newer titles. Search used to treat it as resolved art and skip
        // the hashed library_capsule warm — leave it allowlisted, not loadable.
        if (IsProvisionalSteamPosterCdn(url)) return false;
        if (IsAllowlistedCdnCover(url)) return true;
        return false;
    }

    /// Unhashed Steam library_600x900 CDN. Safe to show, not safe to treat as done.
    public static bool IsProvisionalSteamPosterCdn(string? url)
    {
        if (!IsOfficialSteamPortraitCdn(url) || url is null) return false;
        if (url.Contains("store_item_assets", StringComparison.OrdinalIgnoreCase)) return false;
        if (url.Contains("library_capsule", StringComparison.OrdinalIgnoreCase)) return false;
        return url.Contains("library_600x900", StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>Official Epic portrait CDN hosts used by catalog keyImages.</summary>
    public static bool IsOfficialEpicPortraitCdn(string? url)
    {
        return TryParseHttpsDefaultPort(url, out var uri) &&
               (HostMatches(uri, "epicgames.com") || HostMatches(uri, "unrealengine.com"));
    }

    private static string? EpicArtifactSuffix(GameEntry g)
    {
        if (g.Id.StartsWith("epic:", StringComparison.OrdinalIgnoreCase))
        {
            var suffix = g.Id["epic:".Length..].Trim();
            return suffix.Length > 0 ? suffix : null;
        }
        return null;
    }

    /// Virtual-host filename for grid tiles (fast JSON). Never inlines posters into RPC.
    public static string? PreferLocalArt(string path, string virtualFileName)
    {
        if (path.EndsWith(".png", StringComparison.OrdinalIgnoreCase))
        {
            var sibling = PortraitRank(Path.ChangeExtension(path, ".jpg"));
            if (sibling > 0 && sibling >= PortraitRank(path) &&
                VirtualArtUrl(Path.ChangeExtension(virtualFileName, ".jpg")) is { } jpeg)
                return jpeg;
        }

        return IsValidImageFile(path) ? VirtualArtUrl(virtualFileName) : null;
    }

    private static string? VirtualArtUrl(string virtualFileName)
    {
        var safeName = Path.GetFileName(virtualFileName);
        if (string.IsNullOrWhiteSpace(safeName)) return null;
        var url = $"{VirtualHostOrigin}/{safeName}";
        return IsUiLoadableCoverUrl(url) ? url : null;
    }

    /// Maps a virtual-host cover URL back to the on-disk cache file so native
    /// surfaces can paint the same poster the library shows.
    public static string? TryResolveLocalFile(string? url) =>
        TryResolveLocalFile(url, cacheFiles: null);

    private static string? TryResolveLocalFile(string? url, CoverCacheSnapshot? cacheFiles)
    {
        if (string.IsNullOrWhiteSpace(url)) return null;
        if (url.StartsWith(VirtualHostOrigin + "/", StringComparison.OrdinalIgnoreCase))
        {
            var rest = url[(VirtualHostOrigin.Length + 1)..];
            if (rest.Length == 0 || rest.Contains("..", StringComparison.Ordinal) ||
                rest.Contains('/') || rest.Contains('\\'))
                return null;
            if (cacheFiles is not null)
                return cacheFiles.Files.ContainsKey(rest) ? Path.Combine(cacheFiles.Root, rest) : null;
            var path = Path.Combine(CacheRoot, rest);
            return File.Exists(path) ? path : null;
        }

        try
        {
            if (Path.IsPathFullyQualified(url) && File.Exists(url))
                return url;
        }
        catch { }

        return null;
    }

    private static IReadOnlyList<string> SteamHeroCdnUrls(string appId) =>
    [
        $"https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{appId}/library_hero_2x.jpg",
        $"https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{appId}/library_hero.jpg",
        $"https://cdn.cloudflare.steamstatic.com/steam/apps/{appId}/library_hero_2x.jpg",
        $"https://cdn.cloudflare.steamstatic.com/steam/apps/{appId}/library_hero.jpg",
        $"https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{appId}/page_bg_raw.jpg",
        $"https://cdn.cloudflare.steamstatic.com/steam/apps/{appId}/page_bg_raw.jpg",
    ];

    /// Cache file for landscape store art. The UI builds the same virtual-host
    /// name from the game id, so banners need no extra bridge field.
    // The React shell historically computes this legacy name synchronously.
    // Keep it readable for existing installs while every native-only cache key
    // below uses CollisionSafeCacheId. A future DTO migration can move heroes
    // without breaking offline caches or old packaged shells.
    public static string WideArtFileName(string gameId) => "hero_" + LegacySanitizeId(gameId) + ".jpg";

    /// <summary>A card that goes by a game it holds has that game's banner, in that game's file: the page names the same one.</summary>
    private static string WideArtFileName(GameEntry g) => WideArtFileName(g.Includes is [var named, ..] ? "steam:" + named.AppId : g.Id);

    /// <summary>Banners crop, never letterbox, so wide art has to be clearly landscape.</summary>
    public const double MinWideAspect = 1.2;

    /// <summary>True when the file is real landscape art (not a poster, not a sliver).</summary>
    public static bool IsWideArt(string path)
    {
        var size = ReadImageSize(path);
        if (size is null) return false;
        var (w, h) = size.Value;
        if (w < 400 || h < 140) return false;
        return w / (double)h >= MinWideAspect;
    }

    public static bool IsFullResHeroArt(string path)
    {
        var size = ReadImageSize(path);
        if (size is null) return false;
        var (w, h) = size.Value;
        if (w < 960 || h < 420) return false;
        return w / (double)h >= MinWideAspect;
    }

    /// <summary>Virtual-host URL for this title's cached landscape art, else null.</summary>
    public static string? ResolveWideArtUrl(GameEntry g)
    {
        var name = WideArtFileName(g);
        var path = Path.Combine(CacheRoot, name);
        if (!IsValidImageFile(path) || !IsWideArt(path)) return null;
        return PreferLocalArt(path, name);
    }

    /// Banners only ever show what the user is actually on: installed titles. Everything else falls back to the washed portrait in the UI.
    public static bool ShouldWarmWideArt(GameEntry game)
    {
        if (string.Equals(game.Id, "local:add", StringComparison.OrdinalIgnoreCase)) return false;
        if (LooksLikeEngineAsset(game)) return false;
        return game.Installed;
    }

    /// Tiles are 2:3. Anything wider than this is hero art, and either cropping
    /// or letterboxing it looks stretched, so it is not used as a cover at all.
    public const double MaxCoverAspect = 0.90;

    /// <summary>Read pixel dimensions from the file header (no imaging dependency).</summary>
    public static (int Width, int Height)? ReadImageSize(string path) => ReadImageSize(path, null);

    private static (int Width, int Height)? ReadImageSize(string path, CacheFileMeta? meta)
    {
        try
        {
            if ((meta ?? ReadImageMeta(path)) is not { } file) return null;
            var (len, mtime) = file;
            if (ImageSizeCache.TryGetValue(path, out var cached) &&
                cached.Len == len && cached.Mtime == mtime)
                return (cached.W, cached.H);

            // Temporary download/comparison files get a fresh GUID name each
            // time; caching them would only grow the dictionary.
            void Remember(int w, int h)
            {
                if (IsTemporaryCacheName(Path.GetFileName(path))) return;
                ImageSizeCache.Set(path, (len, mtime, w, h));
            }

            using var fs = File.OpenRead(path);
            using var br = new BinaryReader(fs);
            var sig = br.ReadBytes(8);
            if (sig.Length < 8) return null;

            // PNG: IHDR width/height are big-endian at a fixed offset.
            if (sig[0] == 0x89 && sig[1] == 0x50 && sig[2] == 0x4E && sig[3] == 0x47)
            {
                fs.Position = 16;
                var w = ReadBigEndianInt32(br);
                var h = ReadBigEndianInt32(br);
                if (w > 0 && h > 0)
                {
                    Remember(w, h);
                    return (w, h);
                }
                return null;
            }

            // GIF: logical screen width/height are little-endian after the signature.
            if (sig[0] == (byte)'G' && sig[1] == (byte)'I' && sig[2] == (byte)'F' &&
                sig[3] == (byte)'8' && (sig[4] == (byte)'7' || sig[4] == (byte)'9') && sig[5] == (byte)'a')
            {
                var w = sig[6] | (sig[7] << 8);
                var h = br.ReadUInt16();
                if (w > 0 && h > 0)
                {
                    Remember(w, h);
                    return (w, h);
                }
                return null;
            }

            // WebP: RIFF....WEBP + VP8X / VP8  chunk. GOG vertical covers are often webp.
            if (sig[0] == (byte)'R' && sig[1] == (byte)'I' && sig[2] == (byte)'F' && sig[3] == (byte)'F')
            {
                fs.Position = 8;
                var four = br.ReadBytes(4);
                if (four.Length == 4 && four[0] == (byte)'W' && four[1] == (byte)'E'
                    && four[2] == (byte)'B' && four[3] == (byte)'P')
                {
                    var chunk = br.ReadBytes(4);
                    _ = br.ReadInt32();
                    if (chunk.Length == 4)
                    {
                        int w = 0, h = 0;
                        var tag = System.Text.Encoding.ASCII.GetString(chunk);
                        if (tag == "VP8X")
                        {
                            _ = br.ReadBytes(4);
                            var wMinus = br.ReadByte() | (br.ReadByte() << 8) | (br.ReadByte() << 16);
                            var hMinus = br.ReadByte() | (br.ReadByte() << 8) | (br.ReadByte() << 16);
                            w = wMinus + 1;
                            h = hMinus + 1;
                        }
                        else if (tag == "VP8 ")
                        {
                            _ = br.ReadBytes(3);
                            if (br.ReadByte() == 0x9D && br.ReadByte() == 0x01 && br.ReadByte() == 0x2A)
                            {
                                w = br.ReadUInt16() & 0x3FFF;
                                h = br.ReadUInt16() & 0x3FFF;
                            }
                        }
                        if (w > 0 && h > 0)
                        {
                            Remember(w, h);
                            return (w, h);
                        }
                    }
                }
            }

            // JPEG: walk SOF markers. Prefer the largest frame — many Steam/Epic
            // posters embed an 88×132 (or similar) EXIF thumbnail before the real
            // 600×900 SOF; returning the thumb made real portraits look like
            // landscape (or tiny) and get discarded.
            if (sig[0] == 0xFF && sig[1] == 0xD8)
            {
                fs.Position = 2;
                int bestW = 0, bestH = 0;
                while (fs.Position < fs.Length - 8)
                {
                    if (br.ReadByte() != 0xFF) continue;
                    var marker = br.ReadByte();
                    while (marker == 0xFF) marker = br.ReadByte();
                    if (marker is 0xD8 or 0x01 || (marker >= 0xD0 && marker <= 0xD7)) continue;
                    // Start-of-scan is followed by entropy-coded bytes rather
                    // than ordinary length-prefixed segments. The frame size
                    // has already appeared by then; walking compressed bytes as
                    // markers can seek past EOF and discard a valid result.
                    if (marker is 0xDA or 0xD9) break;
                    var length = (br.ReadByte() << 8) | br.ReadByte();
                    if (length < 2) break;
                    var isSof = marker is >= 0xC0 and <= 0xCF
                                && marker is not 0xC4 and not 0xC8 and not 0xCC;
                    if (isSof)
                    {
                        br.ReadByte(); // precision
                        var h = (br.ReadByte() << 8) | br.ReadByte();
                        var w = (br.ReadByte() << 8) | br.ReadByte();
                        if (w > 0 && h > 0 && (long)w * h > (long)bestW * bestH)
                        {
                            bestW = w;
                            bestH = h;
                        }
                        var remain = length - 2 - 5; // payload left after precision+h+w
                        if (remain > 0) fs.Position += remain;
                        continue;
                    }
                    fs.Position += length - 2;
                }
                if (bestW > 0 && bestH > 0)
                {
                    Remember(bestW, bestH);
                    return (bestW, bestH);
                }
            }
        }
        catch
        {
            // Unreadable header — treat as unknown rather than failing the cover.
        }
        return null;
    }

    private static int ReadBigEndianInt32(BinaryReader br)
    {
        var b = br.ReadBytes(4);
        return b.Length < 4 ? 0 : (b[0] << 24) | (b[1] << 16) | (b[2] << 8) | b[3];
    }

    /// Tiles render around 300px wide on a scaled display, so anything narrower
    /// than this is being upscaled and looks soft.
    public const int MinCoverWidth = 500;

    public static bool IsSharpEnough(string path)
    {
        var size = ReadImageSize(path);
        return size is null || size.Value.Width >= MinCoverWidth;
    }

    /// Best cover for a tile: the highest-ranked portrait poster. Landscape
    /// hero/header art is reserved for <see cref="ResolveWideArtUrl"/>.
    public static string? PickBestArt(IEnumerable<string> paths)
    {
        string? best = null;
        double bestRank = 0;
        HashSet<string>? seen = null;
        foreach (var path in paths)
        {
            if (best is not null)
            {
                if (string.Equals(path, best, StringComparison.OrdinalIgnoreCase)) continue;
                seen ??= new HashSet<string>(StringComparer.OrdinalIgnoreCase) { best };
                if (!seen.Add(path)) continue;
            }
            var rank = PortraitRank(path);
            if (rank > bestRank)
            {
                best = path;
                bestRank = rank;
            }
        }
        return best;
    }

    private static double PortraitRank(string path, CacheFileMeta? meta = null)
    {
        meta ??= ReadImageMeta(path);
        if (meta is null || !IsValidImageFile(path, meta)) return 0;
        var rank = CoverRankFromSize(ReadImageSize(path, meta));
        return rank > 0 && !IsBannerFillPortrait(path, meta) ? rank : 0;
    }

    /// <summary>Higher is better among portrait files (sharper / taller).</summary>
    public static double CoverRank(string path) => CoverRankFromSize(ReadImageSize(path));

    private static double CoverRankFromSize((int Width, int Height)? size)
    {
        if (size is not { Width: > 0, Height: > 0 } image) return 0;
        var (w, h) = image;
        var aspect = w / (double)h;
        if (aspect > MaxCoverAspect) return 0;
        // Once the aspect is appropriate, pixels determine quality. A filename
        // suffix must never make a 600x900 cache beat the publisher's 1200x1800.
        double shape = aspect <= 0.75 ? 3000 : 2500;
        return shape * 1_000_000 + (long)w * h;
    }

    /// <summary>True when the file is a 2:3 (or taller) poster. Unknown size = no.</summary>
    public static bool IsPortraitCover(string path)
    {
        var size = ReadImageSize(path);
        if (size is null) return false;
        return size.Value.Width / (double)size.Value.Height <= MaxCoverAspect;
    }

    /// Steam fabricates a library_capsule for apps that never shipped portrait
    /// art by letterboxing the landscape banner into a 600x900 frame over a
    /// smooth gradient fill — a valid poster file that is mostly empty. The
    /// fill trails to the bottom edge with near-zero local detail, so a long
    /// run of smooth rows ending at the bottom marks it. Store capsules are
    /// always JPEG; Exo's own plated-icon fallbacks (flat margins by design)
    /// are PNG and skip the check.
    public static bool IsBannerFillPortrait(string path) =>
        IsBannerFillPortrait(path, null);

    private static bool IsBannerFillPortrait(string path, CacheFileMeta? meta)
    {
        try
        {
            if (!IsJpegName(path)) return false;
            if (IsTemporaryCacheName(Path.GetFileName(path))) return DetectBannerFill(path);
            if ((meta ?? ReadImageMeta(path)) is not { } file) return false;
            var verdicts = BannerFillVerdicts.Value;
            if (verdicts.TryGetValue(path, out var cached) && cached.File == file) return cached.Fill;
            var verdict = DetectBannerFill(path);
            verdicts.Set(path, new(file, verdict));
            ScheduleVerdictSave();
            return verdict;
        }
        catch { return false; }
    }

    private static bool IsJpegName(string path) => path.EndsWith(".jpg", StringComparison.OrdinalIgnoreCase) ||
        path.EndsWith(".jpeg", StringComparison.OrdinalIgnoreCase);

    private static void ForgetImage(string path)
    {
        ImageSizeCache.Remove(path);
        ImageHeaderCache.Remove(path);
        if (IsJpegName(path) && BannerFillVerdicts.Value.Remove(path)) ScheduleVerdictSave();
    }

    private static void DeleteImage(string path)
    {
        DeletionGate.DeleteFile(path);
        ForgetImage(path);
    }

    private static void MoveImage(string source, string destination)
    {
        File.Move(source, destination, overwrite: true);
        ForgetImage(source);
        ForgetImage(destination);
    }

    private static void CopyImage(string source, string destination)
    {
        File.Copy(source, destination, overwrite: true);
        ForgetImage(destination);
    }

    // A replacement JPEG can have the same length. Match the size and header caches' write-time check
    // and keep just the latest result per path across starts.
    private const int VerdictLimit = 20_000;
    private readonly record struct BannerVerdict(CacheFileMeta File, bool Fill);
    private static string BannerFillVerdictPath => Path.Combine(CacheRoot, "banner-fill-verdicts.json");

    private static readonly Lazy<ArtworkCache<BannerVerdict>> BannerFillVerdicts = new(() =>
    {
        var verdicts = new ArtworkCache<BannerVerdict>(VerdictLimit);
        try
        {
            if (File.Exists(BannerFillVerdictPath) &&
                JsonSerializer.Deserialize<Dictionary<string, BannerVerdict>>(File.ReadAllText(BannerFillVerdictPath)) is { } saved)
                foreach (var (key, value) in saved.Take(VerdictLimit)) verdicts.Set(key, value);
        }
        catch { /* A damaged verdict file only costs a re-decode. */ }
        return verdicts;
    });

    private static int _verdictSaveQueued;

    private static void ScheduleVerdictSave()
    {
        if (Interlocked.Exchange(ref _verdictSaveQueued, 1) == 1) return;
        BackgroundGuard.QueueAsync(async () =>
        {
            await Task.Delay(TimeSpan.FromSeconds(5)).ConfigureAwait(false);
            Interlocked.Exchange(ref _verdictSaveQueued, 0);
            try
            {
                // Entries for files that no longer exist are dropped on save.
                var live = BannerFillVerdicts.Value.Entries
                    .Where(entry => File.Exists(entry.Key))
                    .ToDictionary(entry => entry.Key, entry => entry.Value, StringComparer.OrdinalIgnoreCase);
                Directory.CreateDirectory(CacheRoot);
                await AtomicFile.WriteAllTextAsync(BannerFillVerdictPath, JsonSerializer.Serialize(live)).ConfigureAwait(false);
            }
            catch (Exception ex) { AppLog.Debug("Cover verdicts could not be saved: " + ex.GetType().Name); }
        });
    }

    private static bool DetectBannerFill(string path)
    {
        var size = ReadImageSize(path);
        if (size is null) return false;
        var (width, height) = size.Value;
        if (width < 64 || height < 160 ||
            !DimensionsAreSafe(width, height, MaximumDecodedImageSide) ||
            !HasCompleteImageContainer(path)) return false;

        IWicBitmapDecoder? decoder = null;
        IWicBitmapSource? frame = null;
        IWicFormatConverter? converter = null;
        var buffer = IntPtr.Zero;
        try
        {
            if (WicFactory.Value is not { } factory) return false;
            if (factory.CreateDecoderFromFilename(
                    path, IntPtr.Zero, GenericRead, WicDecodeMetadataCacheOnDemand,
                    out decoder) < 0 || decoder is null) return false;
            if (decoder.GetFrame(0, out frame) < 0 || frame is null) return false;
            var pixelFormat = WicPixelFormat32BppBgra;
            if (factory.CreateFormatConverter(out converter) < 0 || converter is null) return false;
            if (converter.Initialize(
                    frame, ref pixelFormat, WicBitmapDitherTypeNone, IntPtr.Zero,
                    0, WicBitmapPaletteTypeCustom) < 0) return false;

            var stride = checked(width * 4);
            buffer = Marshal.AllocHGlobal(stride);
            var rowBytes = new byte[stride];
            // Only the last quarter needs to be smooth for a banner. Read those rows top-to-bottom so
            // the JPEG decoder can continue forward; walking backwards restarts some decoders.
            // A jump over 24 in the sum of neighbouring channel differences is detail in the artwork.
            // Rounding up preserves the threshold on images whose height isn't divisible by four.
            for (var row = height - (height + 3) / 4; row < height; row++)
            {
                var rect = new WicRect(0, row, width, 1);
                if (converter.CopyPixels(ref rect, checked((uint)stride), checked((uint)stride), buffer) < 0) return false;
                Marshal.Copy(buffer, rowBytes, 0, stride);
                for (var i = 4; i < stride; i += 4)
                {
                    var delta = Math.Abs(rowBytes[i] - rowBytes[i - 4]) +
                                Math.Abs(rowBytes[i + 1] - rowBytes[i - 3]) +
                                Math.Abs(rowBytes[i + 2] - rowBytes[i - 2]);
                    if (delta > 24) return false;
                }
            }
            return true;
        }
        catch { return false; }
        finally
        {
            if (buffer != IntPtr.Zero) Marshal.FreeHGlobal(buffer);
            ReleaseCom(converter);
            ReleaseCom(frame);
            ReleaseCom(decoder);
        }
    }

    /// Delete a confirmed landscape file from a portrait-cache slot.
    /// Unknown-size files are left untouched.
    public static void DiscardIfLandscape(string path)
    {
        try
        {
            if (!IsValidImageFile(path)) return;
            var size = ReadImageSize(path);
            if (size is null || size.Value.Height <= 0) return;
            if (size.Value.Width / (double)size.Value.Height > MaxCoverAspect)
                DeleteImage(path);
        }
        catch
        {
            // Cache cleanup is best effort; selection still rejects the file.
        }
    }

    public static bool IsValidImageFile(string path) => IsValidImageFile(path, null);

    private static bool IsValidImageFile(string path, CacheFileMeta? meta)
    {
        try
        {
            if (string.IsNullOrWhiteSpace(path) || (meta ?? ReadImageMeta(path)) is not { } file) return false;
            var (len, mtime) = file;
            if (len < MinCoverBytes || len > 8 * 1024 * 1024) return false;
            // Every cover refresh asks this of each candidate file, several
            // times per game; the header only changes when the file does.
            if (ImageHeaderCache.TryGetValue(path, out var cached) &&
                cached.Len == len && cached.Mtime == mtime)
                return cached.Ok;
            bool ok;
            using (var fs = File.OpenRead(path))
            {
                Span<byte> header = stackalloc byte[12];
                var n = fs.Read(header);
                ok = n >= 3 && IsCoverImageBytes(header[..n]);
            }
            if (!IsTemporaryCacheName(Path.GetFileName(path)))
                ImageHeaderCache.Set(path, (len, mtime, ok));
            return ok;
        }
        catch
        {
            return false;
        }
    }

    internal const int MaximumDecodedImageSide = 8_192;
    internal const long MaximumDecodedPixelsPerFrame = 40_000_000;
    internal const long MaximumDecodedPixelsTotal = 80_000_000;
    internal const uint MaximumDecodedFrames = 300;

    /// Validates the complete encoded payload with Windows Imaging Component.
    /// Header dimensions are checked first so a tiny decompression-bomb header
    /// never reaches a codec. CopyPixels then forces every accepted frame to be
    /// decoded before a file can be promoted into Exo-owned storage.
    internal static bool TryFullyDecodeImage(
        string path,
        int maximumSide,
        out (int Width, int Height) dimensions)
    {
        dimensions = default;
        if (maximumSide <= 0 || maximumSide > MaximumDecodedImageSide) return false;
        var headerSize = ReadImageSize(path);
        if (headerSize is null || !DimensionsAreSafe(headerSize.Value.Width, headerSize.Value.Height, maximumSide))
            return false;
        if (!HasCompleteImageContainer(path)) return false;

        IWicBitmapDecoder? decoder = null;
        try
        {
            if (WicFactory.Value is not { } factory) return false;
            var decoderResult = factory.CreateDecoderFromFilename(
                    path,
                    IntPtr.Zero,
                    GenericRead,
                    WicDecodeMetadataCacheOnDemand,
                    out decoder);
            if (decoderResult < 0 || decoder is null) return false;
            var frameCountResult = decoder.GetFrameCount(out var frameCount);
            if (frameCountResult < 0 ||
                frameCount is 0 or > MaximumDecodedFrames)
                return false;

            long totalPixels = 0;
            var widest = 0;
            var tallest = 0;
            for (uint index = 0; index < frameCount; index++)
            {
                IWicBitmapSource? frame = null;
                IWicFormatConverter? converter = null;
                try
                {
                    var frameResult = decoder.GetFrame(index, out frame);
                    if (frameResult < 0 || frame is null) return false;
                    var sizeResult = frame.GetSize(out var width, out var height);
                    if (sizeResult < 0 ||
                        width > int.MaxValue || height > int.MaxValue ||
                        !DimensionsAreSafe((int)width, (int)height, maximumSide))
                        return false;

                    var pixels = checked((long)width * height);
                    totalPixels = checked(totalPixels + pixels);
                    if (totalPixels > MaximumDecodedPixelsTotal) return false;
                    widest = Math.Max(widest, (int)width);
                    tallest = Math.Max(tallest, (int)height);

                    var converterResult = factory.CreateFormatConverter(out converter);
                    if (converterResult < 0 || converter is null) return false;
                    var pixelFormat = WicPixelFormat32BppBgra;
                    var initializeResult = converter.Initialize(
                            frame,
                            ref pixelFormat,
                            WicBitmapDitherTypeNone,
                            IntPtr.Zero,
                            0,
                            WicBitmapPaletteTypeCustom);
                    if (initializeResult < 0) return false;

                    var stride = checked(width * 4);
                    var rowsPerCopy = Math.Max(1u, Math.Min(height, (4u * 1024 * 1024) / stride));
                    var bufferSize = checked(stride * rowsPerCopy);
                    var buffer = Marshal.AllocHGlobal(checked((int)bufferSize));
                    try
                    {
                        for (uint y = 0; y < height; y += rowsPerCopy)
                        {
                            var rowCount = Math.Min(rowsPerCopy, height - y);
                            var rect = new WicRect(0, checked((int)y), checked((int)width), checked((int)rowCount));
                            var copyResult = converter.CopyPixels(
                                    ref rect,
                                    stride,
                                    checked(stride * rowCount),
                                    buffer);
                            if (copyResult < 0) return false;
                        }
                    }
                    finally
                    {
                        Marshal.FreeHGlobal(buffer);
                    }
                }
                finally
                {
                    ReleaseCom(converter);
                    ReleaseCom(frame);
                }
            }

            if (widest <= 0 || tallest <= 0) return false;
            dimensions = (widest, tallest);
            return true;
        }
        catch
        {
            return false;
        }
        finally
        {
            ReleaseCom(decoder);
        }
    }

    private static bool DimensionsAreSafe(int width, int height, int maximumSide) =>
        width > 0 && height > 0 && width <= maximumSide && height <= maximumSide &&
        (long)width * height <= MaximumDecodedPixelsPerFrame;

    private static bool HasCompleteImageContainer(string path)
    {
        try
        {
            using var stream = new FileStream(
                path,
                FileMode.Open,
                FileAccess.Read,
                FileShare.Read,
                4 * 1024,
                FileOptions.SequentialScan);
            if (stream.Length < 12) return false;
            Span<byte> header = stackalloc byte[12];
            stream.ReadExactly(header);

            if (header[0] == 0x89 && header[1] == 0x50 && header[2] == 0x4E && header[3] == 0x47)
            {
                Span<byte> tail = stackalloc byte[12];
                stream.Position = stream.Length - tail.Length;
                stream.ReadExactly(tail);
                return tail[0] == 0 && tail[1] == 0 && tail[2] == 0 && tail[3] == 0 &&
                       tail[4] == (byte)'I' && tail[5] == (byte)'E' &&
                       tail[6] == (byte)'N' && tail[7] == (byte)'D';
            }

            if (header[0] == 0xFF && header[1] == 0xD8)
            {
                var tailLength = checked((int)Math.Min(64, stream.Length));
                var tail = new byte[tailLength];
                stream.Position = stream.Length - tailLength;
                stream.ReadExactly(tail);
                for (var index = tail.Length - 2; index >= 0; index--)
                {
                    if (tail[index] == 0xFF && tail[index + 1] == 0xD9) return true;
                }
                return false;
            }

            if (header[0] == (byte)'G' && header[1] == (byte)'I' && header[2] == (byte)'F')
            {
                stream.Position = stream.Length - 1;
                return stream.ReadByte() == 0x3B;
            }

            if (header[0] == (byte)'R' && header[1] == (byte)'I' &&
                header[2] == (byte)'F' && header[3] == (byte)'F' &&
                header[8] == (byte)'W' && header[9] == (byte)'E' &&
                header[10] == (byte)'B' && header[11] == (byte)'P')
            {
                var declared = BitConverter.ToUInt32(header[4..8]);
                return (ulong)declared + 8 == (ulong)stream.Length;
            }

            return false;
        }
        catch
        {
            return false;
        }
    }

    private static void ReleaseCom(object? value)
    {
        if (value is null || !Marshal.IsComObject(value)) return;
        try { _ = Marshal.FinalReleaseComObject(value); }
        catch { }
    }

    private const uint GenericRead = 0x80000000;
    private const int WicDecodeMetadataCacheOnDemand = 0;
    private const int WicBitmapDitherTypeNone = 0;
    private const int WicBitmapPaletteTypeCustom = 0;
    private static readonly Guid WicImagingFactoryClsid = new("cacaf262-9370-4615-a13b-9f5539da4c0a");

    // The WIC factory is free-threaded; one instance serves every decode.
    private static readonly Lazy<IWicImagingFactory?> WicFactory = new(() =>
    {
        try
        {
            var factoryType = Type.GetTypeFromCLSID(WicImagingFactoryClsid, throwOnError: true);
            return Activator.CreateInstance(factoryType!) as IWicImagingFactory;
        }
        catch
        {
            return null;
        }
    });
    private static readonly Guid WicPixelFormat32BppBgra = new("6fddc324-4e03-4bfe-b185-3d77768dc90f");

    [StructLayout(LayoutKind.Sequential)]
    private readonly struct WicRect(int x, int y, int width, int height)
    {
        public readonly int X = x;
        public readonly int Y = y;
        public readonly int Width = width;
        public readonly int Height = height;
    }

    [ComImport]
    [Guid("ec5ec8a9-c395-4314-9c77-54d7a935ff70")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IWicImagingFactory
    {
        [PreserveSig]
        int CreateDecoderFromFilename(
            [MarshalAs(UnmanagedType.LPWStr)] string fileName,
            IntPtr vendor,
            uint desiredAccess,
            int metadataOptions,
            [MarshalAs(UnmanagedType.Interface)] out IWicBitmapDecoder decoder);

        void CreateDecoderFromStream();
        void CreateDecoderFromFileHandle();
        void CreateComponentInfo();
        void CreateDecoder();
        void CreateEncoder();
        void CreatePalette();

        [PreserveSig]
        int CreateFormatConverter([MarshalAs(UnmanagedType.Interface)] out IWicFormatConverter converter);
    }

    [ComImport]
    [Guid("9edde9e7-8dee-47ea-99df-e6faf2ed44bf")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IWicBitmapDecoder
    {
        void QueryCapability();
        void Initialize();
        void GetContainerFormat();
        void GetDecoderInfo();
        void CopyPalette();
        void GetMetadataQueryReader();
        void GetPreview();
        void GetColorContexts();
        void GetThumbnail();

        [PreserveSig]
        int GetFrameCount(out uint count);

        [PreserveSig]
        int GetFrame(uint index, [MarshalAs(UnmanagedType.Interface)] out IWicBitmapSource frame);
    }

    [ComImport]
    [Guid("00000120-a8f2-4877-ba0a-fd2b6645fb94")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IWicBitmapSource
    {
        [PreserveSig]
        int GetSize(out uint width, out uint height);

        void GetPixelFormat();
        void GetResolution();
        void CopyPalette();

        [PreserveSig]
        int CopyPixels(ref WicRect rect, uint stride, uint bufferSize, IntPtr buffer);
    }

    [ComImport]
    [Guid("00000301-a8f2-4877-ba0a-fd2b6645fb94")]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IWicFormatConverter
    {
        [PreserveSig]
        int GetSize(out uint width, out uint height);

        void GetPixelFormat();
        void GetResolution();
        void CopyPalette();

        [PreserveSig]
        int CopyPixels(ref WicRect rect, uint stride, uint bufferSize, IntPtr buffer);

        [PreserveSig]
        int Initialize(
            [MarshalAs(UnmanagedType.Interface)] IWicBitmapSource source,
            ref Guid destinationFormat,
            int dither,
            IntPtr palette,
            double alphaThresholdPercent,
            int paletteTranslate);

        void CanConvert();
    }

    /// <summary>The Steam app whose art a card wears: its own, or that of the game it holds and goes by (SteamGameHubs).</summary>
    private static string? CardArtAppId(GameEntry g) => g.Includes is [var named, ..] ? named.AppId : SteamAppId(g);

    public static string? SteamAppId(GameEntry g)
    {
        if (g.Store != StoreKind.Steam) return null;
        if (!string.IsNullOrWhiteSpace(g.LaunchTarget) && g.LaunchTarget.All(char.IsDigit))
            return g.LaunchTarget;
        if (g.Id.StartsWith("steam:", StringComparison.OrdinalIgnoreCase))
        {
            var id = g.Id["steam:".Length..];
            if (id.All(char.IsDigit)) return id;
        }
        return null;
    }

    /// <summary>Pull app id from steamstatic / steamcdn library poster URLs.</summary>
    public static string? ExtractSteamAppIdFromUrl(string? url)
    {
        if (!TryParseHttpsDefaultPort(url, out var uri) || !IsSteamImageHost(uri)) return null;
        // …/steam/apps/123456/library_600x900…
        const string marker = "/apps/";
        var path = uri.AbsolutePath;
        var i = path.IndexOf(marker, StringComparison.OrdinalIgnoreCase);
        if (i < 0) return null;
        var start = i + marker.Length;
        var end = start;
        while (end < path.Length && char.IsDigit(path[end])) end++;
        if (end <= start) return null;
        return path[start..end];
    }

    public static string? RiotProductId(GameEntry g)
    {
        if (g.Store != StoreKind.Riot) return null;
        if (!string.IsNullOrWhiteSpace(g.LaunchTarget)) return g.LaunchTarget;
        if (g.Id.StartsWith("riot:", StringComparison.OrdinalIgnoreCase))
            return g.Id["riot:".Length..];
        return null;
    }

    public static Task WarmCacheAsync(
        IEnumerable<GameEntry> games,
        Action? onBatchDone = null,
        bool requested = false,
        bool deferForFirstPaint = false,
        IReadOnlyCollection<GameEntry>? activeLibrary = null,
        CancellationToken cancellationToken = default)
    {
        // An explicit refetch always tries again, and its outcome resets the background backoff.
        var list = games as IReadOnlyCollection<GameEntry> ?? games.ToList();
        if (requested) foreach (var game in list) LibraryWarmBackoff.Remove(game.Id);
        return WarmCacheCoreAsync(
            list,
            requested ? ArtworkWarmIntent.UserRefetch : ArtworkWarmIntent.Library,
            onBatchDone,
            deferForFirstPaint,
            activeLibrary,
            cancellationToken);
    }

    private static readonly ArtworkCache<DateTimeOffset> LibraryWarmBackoff = new();
    private static readonly TimeSpan LibraryWarmMissBackoff = TimeSpan.FromHours(6);

    internal static List<GameEntry> WarmCandidates(
        IReadOnlyList<GameEntry> games, ArtworkWarmIntent intent, CancellationToken cancellationToken)
    {
        var candidates = new List<GameEntry>();
        var now = DateTimeOffset.UtcNow;
        CoverCacheSnapshot? cacheFiles = null;
        foreach (var game in games)
        {
            cancellationToken.ThrowIfCancellationRequested();
            if (intent == ArtworkWarmIntent.Library &&
                LibraryWarmBackoff.TryGetValue(game.Id, out var until) && until > now) continue;
            if (games.Count >= 8) cacheFiles ??= SnapshotCacheFiles();
            if (NeedsWarm(game, intent, cacheFiles)) candidates.Add(game);
        }
        return candidates;
    }

    private static Task WarmCacheCoreAsync(
        IEnumerable<GameEntry> games,
        ArtworkWarmIntent intent,
        Action? onBatchDone,
        bool deferForFirstPaint,
        IReadOnlyCollection<GameEntry>? activeLibrary,
        CancellationToken cancellationToken)
    {
        var list = games
            .Where(g => !string.Equals(g.Id, "local:add", StringComparison.OrdinalIgnoreCase))
            .ToList();
        if (list.Count == 0) return Task.CompletedTask;

        if (intent == ArtworkWarmIntent.Library)
        {
            // A single-store warm targets a few rows; maintenance must still
            // protect every library title's cache files.
            var active = activeLibrary?.ToArray() ?? list.ToArray();
            lock (CacheMaintenanceGate)
                _activeCacheMaintenanceLibrary = active;
            StartCacheMaintenanceOnce(active);
        }

        return Task.Run(async () =>
        {
            try
            {
                if (deferForFirstPaint && intent == ArtworkWarmIntent.Library)
                    await Task.Delay(FirstPaintCoverWarmDelay, cancellationToken).ConfigureAwait(false);

                Directory.CreateDirectory(CacheRoot);
                // A visible title with a poster but no banner remains a candidate;
                // a title with every applicable cache file does no work at all.
                // A background miss is not retried every freshness cycle: a title
                // with no fetchable art waits before its next attempt.
                var candidates = WarmCandidates(list, intent, cancellationToken);
                if (candidates.Count == 0) return;
                var changedSinceNotify = 0;
                // Requested search results can publish incrementally, but still
                // map a small batch instead of serialising the result set per title.
                // A whole-library background warm publishes once when it settles.
                var notifyEvery = intent == ArtworkWarmIntent.Library
                    ? int.MaxValue
                    : RequestedWarmNotificationBatchSize;
                var anyChanged = 0;

                void NotifyMaybe(bool changed)
                {
                    if (!changed) return;
                    if (Interlocked.Increment(ref changedSinceNotify) < notifyEvery) return;
                    if (Interlocked.Exchange(ref changedSinceNotify, 0) == 0) return;
                    try { onBatchDone?.Invoke(); } catch { /* */ }
                }

                AppLog.Info($"Cover warm queued for {candidates.Count} titles. intent={intent.ToString().ToLowerInvariant()} deferred={deferForFirstPaint.ToString().ToLowerInvariant()}");
                using var misses = CoverMissMemory.Default.BeginBatch();
                await RunBoundedWarmAsync(candidates, intent, async (g, token) =>
                {
                    var changed = false;
                    var skipped = false;
                    await RunSerializedArtworkOperationAsync(g.Id, async () =>
                    {
                        // A warm that held the gate first may have finished this
                        // title (or backed it off) while this one waited.
                        if (!NeedsWarm(g, intent) ||
                            (intent == ArtworkWarmIntent.Library &&
                             LibraryWarmBackoff.TryGetValue(g.Id, out var until) && until > DateTimeOffset.UtcNow))
                        {
                            skipped = true;
                            return;
                        }
                        changed = await WarmOneAsync(CoverHttp, g, intent, token).ConfigureAwait(false);
                    }, token).ConfigureAwait(false);
                    if (intent == ArtworkWarmIntent.Library && !skipped)
                    {
                        if (changed || !NeedsWarm(g, intent)) LibraryWarmBackoff.Remove(g.Id);
                        else LibraryWarmBackoff.Set(g.Id, DateTimeOffset.UtcNow + LibraryWarmMissBackoff);
                    }
                    if (changed) Interlocked.Exchange(ref anyChanged, 1);
                    NotifyMaybe(changed);
                }, cancellationToken).ConfigureAwait(false);
                TitleSteamMap.Save();
                if (Volatile.Read(ref anyChanged) != 0)
                    NotifyOwnedArtworkWrite();
                if (Interlocked.Exchange(ref changedSinceNotify, 0) > 0)
                    try { onBatchDone?.Invoke(); } catch { /* */ }
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
            {
                throw;
            }
            catch (Exception ex)
            {
                AppLog.Warn("Cover warm failed: " + ex.Message);
            }
        }, cancellationToken);
    }

    internal static Task RunBoundedWarmAsync(IEnumerable<GameEntry> games, ArtworkWarmIntent intent,
        Func<GameEntry, CancellationToken, Task> operation, CancellationToken cancellationToken,
        SemaphoreSlim? concurrencyGate = null)
    {
        var concurrency = intent switch
        {
            ArtworkWarmIntent.UserRefetch => RequestedWarmConcurrency,
            _ => BackgroundWarmConcurrency,
        };
        var gate = concurrencyGate ?? (intent switch
        {
            ArtworkWarmIntent.UserRefetch => RequestedArtworkGate,
            _ => BackgroundArtworkGate,
        });
        return Parallel.ForEachAsync(games.DistinctBy(game => game.Id, StringComparer.OrdinalIgnoreCase),
            new ParallelOptions { MaxDegreeOfParallelism = concurrency, CancellationToken = cancellationToken },
            async (game, token) =>
            {
                if (!WarmInFlight.TryAdd(game.Id, 0)) return;
                var entered = false;
                try
                {
                    await gate.WaitAsync(token).ConfigureAwait(false);
                    entered = true;
                    await operation(game, token).ConfigureAwait(false);
                }
                finally
                {
                    WarmInFlight.TryRemove(game.Id, out _);
                    if (entered) gate.Release();
                }
            });
    }

    private static Task EnterArtworkAsync(string gameId, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        SemaphoreSlim queue;
        lock (WriterLock)
        {
            if (ArtworkWriters.TryAdd(gameId, (1, null))) return Task.CompletedTask;
            var current = ArtworkWriters[gameId];
            // Count the waiter before unlocking. Allocate a queue only for a contended id.
            queue = current.Queue ?? new SemaphoreSlim(0, 1);
            ArtworkWriters[gameId] = (current.Users + 1, queue);
        }
        return WaitAsync(gameId, queue, ct);

        static async Task WaitAsync(string id, SemaphoreSlim queue, CancellationToken ct)
        {
            try { await queue.WaitAsync(ct).ConfigureAwait(false); }
            catch
            {
                LeaveArtwork(id, entered: false);
                throw;
            }
        }
    }

    private static void LeaveArtwork(string gameId, bool entered = true)
    {
        lock (WriterLock)
        {
            if (!ArtworkWriters.Remove(gameId, out var current))
                throw new InvalidOperationException("Artwork writer was not registered.");
            if (current.Users == 1)
            {
                current.Queue?.Dispose();
                return;
            }
            ArtworkWriters.Add(gameId, (current.Users - 1, current.Queue));
            // Only a writer hands off a permit. A cancelled waiter just drops its reference.
            if (entered) current.Queue!.Release();
        }
    }

    /// Serializes refetch, Library warm and banner writers for the same game.
    internal static async Task RunSerializedArtworkOperationAsync(
        string gameId,
        Func<Task> operation,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(operation);
        if (string.IsNullOrWhiteSpace(gameId)) throw new ArgumentException("Missing game id.", nameof(gameId));
        await EnterArtworkAsync(gameId, cancellationToken).ConfigureAwait(false);
        try { await operation().ConfigureAwait(false); }
        finally { LeaveArtwork(gameId); }
    }

    internal const string StashSuffix = ".exo-prev";

    /// <summary>Refetches in progress: a stash is only recovered at startup when none is running.</summary>
    private static readonly Lock RecoveryGate = new();
    private static int _refetchesRunning;

    /// Sets aside (renames, never deletes) only the cache names computed from the selected source identities, so a refetch
    /// can look for new art without losing the old. Names also used by another active game are protected, as are uploaded
    /// profile/custom pictures and the title map. Each stash remembers which game it came from. Pair every call with
    /// <see cref="SettleStashedCacheFiles"/>.
    internal static IReadOnlyList<(string GameId, string Path, string Stash)> StashComputedCacheFiles(
        string cacheRoot,
        IEnumerable<GameEntry> targets,
        IEnumerable<GameEntry> activeLibrary)
    {
        var stashed = new List<(string GameId, string Path, string Stash)>();
        if (string.IsNullOrWhiteSpace(cacheRoot)) return stashed;
        var targetRows = (targets ?? Array.Empty<GameEntry>()).ToArray();
        if (targetRows.Length == 0) return stashed;
        var targetIds = targetRows.Select(row => row.Id).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var protectedByOtherGames = (activeLibrary ?? Array.Empty<GameEntry>())
            .Where(row => !targetIds.Contains(row.Id))
            .SelectMany(ComputedCacheFileNames)
            .ToHashSet(StringComparer.OrdinalIgnoreCase);
        var taken = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        try
        {
            var root = Path.GetFullPath(cacheRoot).TrimEnd(
                Path.DirectorySeparatorChar,
                Path.AltDirectorySeparatorChar) + Path.DirectorySeparatorChar;
            foreach (var row in targetRows)
            foreach (var name in ComputedCacheFileNames(row).OrderBy(value => value, StringComparer.OrdinalIgnoreCase))
            {
                if (!IsSafeCacheFileName(name) || IsNeverEvictCacheName(name) ||
                    protectedByOtherGames.Contains(name) || !taken.Add(name))
                    continue;
                var path = Path.GetFullPath(Path.Combine(root, name));
                if (!path.StartsWith(root, StringComparison.OrdinalIgnoreCase)) continue;
                try
                {
                    var stash = path + StashSuffix;
                    // An interrupted download can leave a partial file beside the only usable copy.
                    var previous = File.Exists(stash);
                    if (File.Exists(path))
                    {
                        if (!previous || IsValidStashedArt(path)) MoveImage(path, stash);
                    }
                    else if (!previous) continue;
                    stashed.Add((row.Id, path, stash));
                }
                catch { /* an in-use exact file stays where it is and stays valid */ }
            }
        }
        catch { /* cache absence/path failure is a clean no-op */ }
        return stashed;
    }

    private enum StashedArt { Portrait, Banner, Icon }

    private static StashedArt StashedArtKind(string path)
    {
        var name = Path.GetFileName(path);
        if (name.StartsWith("hero_", StringComparison.OrdinalIgnoreCase)) return StashedArt.Banner;
        return GameIconArt.IsCacheFileName(name) ? StashedArt.Icon : StashedArt.Portrait;
    }

    /// Is this file valid art of its own kind: a portrait for a cover, landscape art for a banner (hero_*), a readable image for
    /// an icon plate (icon_*). Banners and icons can never pass the portrait test, so they get their own.
    internal static bool IsValidStashedArt(string path)
    {
        var usable = StashedArtKind(path) switch
        {
            StashedArt.Banner => IsValidImageFile(path) && IsWideArt(path),
            StashedArt.Icon => true,
            _ => PortraitRank(path) > 0,
        };
        return usable && TryFullyDecodeImage(path, MaximumDecodedImageSide, out _);
    }

    private static bool HasReplacementPortrait(GameEntry game) =>
        TryResolveLocalFile(ResolvePreferredUrl(game)) is { } path &&
        StashedArtKind(path) == StashedArt.Portrait && IsValidStashedArt(path);

    /// After a refetch, per game: when it has any valid new portrait (<paramref name="hasNewPortrait"/>, or a file under one
    /// of its own stashed names), all its stashes are deleted, so the old cover can never come back beside the new one and
    /// win. Otherwise every stash is put back, so a failed or offline refetch never leaves a game without the art it had.
    /// Returns how many were put back.
    internal static int SettleStashedCacheFiles(
        IEnumerable<(string GameId, string Path, string Stash)> stashed,
        Func<string, bool>? hasNewPortrait = null)
    {
        var restored = 0;
        // Per game and per kind of art: a new banner says nothing about the portrait, and the other way round.
        foreach (var group in stashed.GroupBy(s => (Id: s.GameId.ToLowerInvariant(), Kind: StashedArtKind(s.Path))))
        {
            var fresh = false;
            try
            {
                fresh = group.Any(s => IsValidStashedArt(s.Path)) ||
                        (group.Key.Kind == StashedArt.Portrait && (hasNewPortrait?.Invoke(group.First().GameId) ?? false));
            }
            catch (Exception ex)
            {
                AppLog.Debug("Cover replacement check failed: " + ex.GetType().Name);
            }
            foreach (var (_, path, stash) in group)
            {
                try
                {
                    if (fresh)
                    {
                        DeletionGate.DeleteFile(stash);
                        continue;
                    }
                    MoveImage(stash, path);
                    restored++;
                }
                catch (Exception ex)
                {
                    AppLog.Debug("Cover stash settle failed: " + ex.GetType().Name);
                }
            }
        }
        return restored;
    }

    /// At startup, a stash a crashed refetch left behind: put back when its cover is missing or is not a valid portrait (the
    /// same test the normal settle step uses), deleted when a valid cover is there (the refetch had already replaced it).
    /// Does nothing while a refetch is running.
    internal static int RecoverStashedCacheFiles(string cacheRoot)
    {
        if (string.IsNullOrWhiteSpace(cacheRoot) || !Directory.Exists(cacheRoot)) return 0;
        lock (RecoveryGate)
        {
            if (_refetchesRunning > 0) return 0;
            return RecoverOrphans(cacheRoot);
        }
    }

    private static int RecoverOrphans(string cacheRoot)
    {
        var restored = 0;
        try
        {
            foreach (var stash in Directory.EnumerateFiles(cacheRoot, "*" + StashSuffix))
            {
                try
                {
                    var original = stash[..^StashSuffix.Length];
                    var name = Path.GetFileName(original);
                    if (!IsSafeCacheFileName(name) || IsNeverEvictCacheName(name)) continue;
                    if (IsValidStashedArt(original)) DeletionGate.DeleteFile(stash);
                    else
                    {
                        MoveImage(stash, original);
                        restored++;
                    }
                }
                catch (Exception ex)
                {
                    AppLog.Debug("Cover stash recovery failed: " + ex.GetType().Name);
                }
            }
        }
        catch (Exception ex)
        {
            AppLog.Debug("Cover stash recovery failed: " + ex.GetType().Name);
        }
        return restored;
    }

    /// Exact, serialized refetch for one visual card. It never clears a custom
    /// override; callers expose Reset separately when the custom cover is active.
    public static Task RefetchComputedAsync(
        IEnumerable<GameEntry> targets,
        IEnumerable<GameEntry> activeLibrary,
        CancellationToken ct = default) =>
        RefetchComputedAsync(targets, activeLibrary, CoverHttp, ct);

    internal static async Task RefetchComputedAsync(
        IEnumerable<GameEntry> targets,
        IEnumerable<GameEntry> activeLibrary,
        HttpClient http,
        CancellationToken ct)
    {
        var byId = new Dictionary<string, GameEntry>(StringComparer.OrdinalIgnoreCase);
        foreach (var row in targets ?? Array.Empty<GameEntry>()) byId.TryAdd(row.Id, row);
        var rows = byId.Values.OrderBy(row => row.Id, StringComparer.OrdinalIgnoreCase).ToArray();
        if (rows.Length == 0) return;

        var acquired = 0;
        try
        {
            foreach (var row in rows)
            {
                await EnterArtworkAsync(row.Id, ct).ConfigureAwait(false);
                acquired++;
            }

            var anyChanged = false;
            using var misses = CoverMissMemory.Default.BeginBatch();
            lock (RecoveryGate) _refetchesRunning++;
            try
            {
                var stashed = StashComputedCacheFiles(CacheRoot, rows, activeLibrary);
                try
                {
                    foreach (var row in rows)
                    {
                        ct.ThrowIfCancellationRequested();
                        ClearArtworkResolutionState(row);
                        CoverMissMemory.Default.Forget(row.Id);
                        anyChanged |= await WarmOneAsync(http, row, ArtworkWarmIntent.UserRefetch, ct).ConfigureAwait(false);
                    }
                }
                finally
                {
                    SettleStashedCacheFiles(stashed, id => HasReplacementPortrait(byId[id]));
                }
            }
            finally
            {
                lock (RecoveryGate) _refetchesRunning--;
            }
            TitleSteamMap.Save();
            if (anyChanged) NotifyOwnedArtworkWrite();
        }
        finally
        {
            while (acquired > 0) LeaveArtwork(rows[--acquired].Id);
        }
    }

    private static IReadOnlySet<string> ComputedCacheFileNames(GameEntry game)
    {
        var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        AddIdentityCacheNames(
            names,
            game.Id,
            game.Store,
            game.LaunchTarget,
            ExtractSteamAppIdFromUrl(game.CoverUrl));
        var steamId = CardArtAppId(game) ?? MappedSteamAppId(game);
        if (steamId is not null)
        {
            names.Add(steamId + ".jpg");
            names.Add(steamId + "_2x.jpg");
            names.Add("steam_" + steamId + ".jpg");
            names.Add("steam_" + steamId + "_2x.jpg");
            names.Add(GameIconArt.CacheFileName("steam:" + steamId));
        }
        return names;
    }

    private static void ClearArtworkResolutionState(GameEntry game)
    {
        NoArtLogged.Remove(game.Id);
        var steamId = CardArtAppId(game);
        if (steamId is null)
        {
            steamId = MappedSteamAppId(game);
            TitleSteamMap.ForgetMiss(TitleLookupKeys(game.Title));
        }
        if (steamId is not null) DeadSteamCdn.Remove(steamId);
    }

    private static HttpClient CreateCoverHttpClient()
    {
        var http = ExoHttp.Create(TimeSpan.FromSeconds(12), new CoverNetworkWatch(new SocketsHttpHandler
        {
            AllowAutoRedirect = false,
            AutomaticDecompression = System.Net.DecompressionMethods.All,
            PooledConnectionLifetime = TimeSpan.FromMinutes(15),
        }));
        http.DefaultRequestHeaders.TryAddWithoutValidation(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) ExoLauncher/1.0");
        http.DefaultRequestHeaders.TryAddWithoutValidation("Accept", "image/*,application/json,*/*");
        return http;
    }

    internal static async Task<bool> DownloadValidatedImageAsync(
        HttpClient http,
        string url,
        string destination,
        int minimumBytes,
        int maximumBytes,
        CancellationToken cancellationToken,
        bool portraitOnly = false)
    {
        ArgumentNullException.ThrowIfNull(http);
        if (minimumBytes < 0 || maximumBytes <= 0 || minimumBytes > maximumBytes ||
            !IsApprovedArtworkDownloadUrl(url) ||
            !Uri.TryCreate(url, UriKind.Absolute, out var current))
            return false;

        const int maximumRedirects = 5;
        for (var redirect = 0; redirect <= maximumRedirects; redirect++)
        {
            cancellationToken.ThrowIfCancellationRequested();
            using var request = new HttpRequestMessage(HttpMethod.Get, current);
            if (HostMatches(current, "epicgames.com") || HostMatches(current, "unrealengine.com"))
            {
                request.Headers.TryAddWithoutValidation(
                    "User-Agent",
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) ExoLauncher/1.0");
                request.Headers.TryAddWithoutValidation("Referer", "https://store.epicgames.com/");
                request.Headers.TryAddWithoutValidation("Accept", "image/avif,image/webp,image/*,*/*;q=0.8");
            }

            using var response = await http.SendAsync(
                    request,
                    HttpCompletionOption.ResponseHeadersRead,
                    cancellationToken)
                .ConfigureAwait(false);
            var finalUri = response.RequestMessage?.RequestUri ?? current;
            if (!IsApprovedArtworkDownloadUrl(finalUri.AbsoluteUri)) return false;

            if (IsRedirectStatus(response.StatusCode))
            {
                if (redirect == maximumRedirects || response.Headers.Location is null) return false;
                var next = response.Headers.Location.IsAbsoluteUri
                    ? response.Headers.Location
                    : new Uri(finalUri, response.Headers.Location);
                if (!IsApprovedArtworkDownloadUrl(next.AbsoluteUri)) return false;
                current = next;
                continue;
            }

            if (!response.IsSuccessStatusCode) return false;
            var declaredLength = response.Content.Headers.ContentLength;
            if (declaredLength < minimumBytes || declaredLength > maximumBytes) return false;

            var destinationDirectory = Path.GetDirectoryName(destination);
            if (string.IsNullOrWhiteSpace(destinationDirectory)) return false;
            Directory.CreateDirectory(destinationDirectory);
            var extension = Path.GetExtension(destination);
            var temporary = Path.Combine(
                destinationDirectory,
                "~" + Path.GetFileNameWithoutExtension(destination) + "." + Guid.NewGuid().ToString("N") +
                ".tmp" + extension);
            try
            {
                using var readDeadline = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
                readDeadline.CancelAfter(TimeSpan.FromSeconds(15));
                await using (var input = await response.Content.ReadAsStreamAsync(readDeadline.Token).ConfigureAwait(false))
                using (var body = new ByteBudgetStream(input, maximumBytes, leaveOpen: true))
                await using (var output = new FileStream(
                                 temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None,
                                 16 * 1024, FileOptions.Asynchronous | FileOptions.SequentialScan))
                {
                    await body.CopyToAsync(output, 64 * 1024, readDeadline.Token).ConfigureAwait(false);
                    if (declaredLength is { } expected && body.Position != expected)
                    {
                        CoverNetworkWatch.Current.Value?.Mark();
                        return false;
                    }
                    if (body.Position < minimumBytes) return false;
                    // Cache files are re-downloadable; no need to force them to disk.
                    await output.FlushAsync(readDeadline.Token).ConfigureAwait(false);
                }

                cancellationToken.ThrowIfCancellationRequested();
                if (!TryFullyDecodeImage(temporary, MaximumDecodedImageSide, out var size)) return false;
                if (portraitOnly && (CoverRankFromSize(size) == 0 || IsBannerFillPortrait(temporary))) return false;
                await OptimizeDownloadedArtworkAsync(temporary, size, portraitOnly, cancellationToken).ConfigureAwait(false);
                cancellationToken.ThrowIfCancellationRequested();
                MoveImage(temporary, destination);
                return true;
            }
            catch (OperationCanceledException) when (!cancellationToken.IsCancellationRequested)
            {
                CoverNetworkWatch.Current.Value?.Mark();
                return false;
            }
            catch (InvalidDataException) { return false; }
            catch (Exception ex) when (ex is IOException or HttpRequestException)
            {
                CoverNetworkWatch.Current.Value?.Mark();
                throw;
            }
            finally
            {
                TryDelete(temporary);
            }
        }
        return false;
    }

    private static bool IsRedirectStatus(System.Net.HttpStatusCode status) =>
        status is System.Net.HttpStatusCode.MovedPermanently or
            System.Net.HttpStatusCode.Found or
            System.Net.HttpStatusCode.SeeOther or
            System.Net.HttpStatusCode.TemporaryRedirect or
            System.Net.HttpStatusCode.PermanentRedirect;

    internal static async Task<bool> WarmOneAsync(
        HttpClient http,
        GameEntry g,
        ArtworkWarmIntent intent,
        CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        // Set before any request, so a network failure anywhere in this warm is seen by the miss decision below.
        var network = new CoverNetworkWatch.WarmFlag();
        CoverNetworkWatch.Current.Value = network;
        var hadPortrait = CachedPortrait(g) is not null;
        var hadWide = ResolveWideArtUrl(g) is not null;
        var upgraded = hadPortrait && await UpgradeCachedPortraitAsync(http, g, cancellationToken).ConfigureAwait(false);

        var hasPortrait = hadPortrait;
        if (!hasPortrait)
        {
            // A game whose search found nothing in the last day is not searched again (CoverMissMemory); "Find cover" clears it.
            var now = DateTimeOffset.UtcNow;
            if (!CoverMissMemory.Default.Suppressed(g.Id, now))
            {
                _ = await WarmPortraitAsync(http, g, intent != ArtworkWarmIntent.Library, cancellationToken)
                    .ConfigureAwait(false);
                hasPortrait = CachedPortrait(g) is not null;
                if (hasPortrait) CoverMissMemory.Default.Forget(g.Id);
                // Only a store's answer of "no match" is a miss; a failed request is retried on the next warm.
                else if (!network.Failed) CoverMissMemory.Default.Remember(g.Id, now);
            }
        }
        if (!hasPortrait)
            LogNoArt(g);

        // Best-effort, and only after the poster: banners never hold the library.
        var hasWide = hadWide;
        if (!hasWide)
        {
            _ = await WarmWideArtAsync(
                    http,
                    g,
                    intent == ArtworkWarmIntent.UserRefetch,
                    cancellationToken)
                .ConfigureAwait(false);
            hasWide = ResolveWideArtUrl(g) is not null;
        }
        var sharperWide = hadWide &&
            (await UpgradeRiotHeroAsync(http, g, cancellationToken).ConfigureAwait(false) ||
             await UpgradeCachedHeroAsync(http, g, cancellationToken).ConfigureAwait(false));
        var cleanerWide = hadWide && await CleanCachedHeroAsync(http, g, cancellationToken).ConfigureAwait(false);
        return upgraded || sharperWide || cleanerWide || (!hadPortrait && hasPortrait) || (!hadWide && hasWide);
    }

    private static async Task<bool> WarmPortraitAsync(
        HttpClient http,
        GameEntry g,
        bool requested,
        CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        // Minecraft and Roblox have official Microsoft Store posters. A Steam
        // title search for "Roblox" binds junk and would skip that catalog.
        if (g.Store is StoreKind.Minecraft or StoreKind.Roblox)
        {
            if (await DownloadMicrosoftStorePortraitAsync(http, g, cancellationToken).ConfigureAwait(false))
                return true;
            return TryExtractGameIcon(g);
        }

        // An installed Xbox game names its Store product in MicrosoftGame.config;
        // that official poster beats a Steam title search.
        if (g.Store == StoreKind.Xbox &&
            await DownloadMicrosoftStorePortraitAsync(http, g, cancellationToken).ConfigureAwait(false))
            return true;

        // Steam native app id
        var appId = CardArtAppId(g);
        if (appId is not null)
        {
            var ok = await DownloadSteamPosterAsync(http, appId, g, cancellationToken).ConfigureAwait(false);
            if (ok) DeadSteamCdn.Remove(appId);
            else if (CoverNetworkWatch.Current.Value is not { Failed: true }) DeadSteamCdn.Set(appId, 0);
            // Steam had no portrait poster (only 3:1 hero art) — ask Epic's
            // catalog for the publisher's real box art instead.
            if (!ok || !HasPortraitArt(appId))
                ok |= await DownloadEpicPortraitAsync(http, g, requested, cancellationToken).ConfigureAwait(false);
            return ok;
        }

        // A native port (Ship of Harkinian): no store sells it and a Steam title search finds the wrong game, so it keeps its own icon.
        if (Adapters.RecompInstallations.For(g) is not null)
            return TryExtractGameIcon(g);

        // Mapped Steam CDN art for every other store (covers only). Seed map
        // first, then live title search — that is what fills Xbox / EA / GOG /
        // Ubisoft / Battle.net / Amazon / Rockstar / local tiles.
        var mapped = MappedSteamAppId(g);
        // Exo's shared cover cache first: one lookup for everyone. A miss, an undecided or an unreachable cache falls through to
        // this PC's own searches below (a cache miss is never final; CoverMissMemory is what stops the repeats).
        if (mapped is null && await TryCoverCacheAsync(http, g, cancellationToken).ConfigureAwait(false) == CoverCacheClient.Outcome.Hit)
            return true;
        mapped ??= await ResolveSteamAppIdByTitleAsync(http, g, cancellationToken).ConfigureAwait(false);
        if (mapped is not null)
        {
            var ok = await DownloadSteamPosterAsync(http, mapped, g, cancellationToken).ConfigureAwait(false);
            if (ok)
            {
                TitleSteamMap.Bind(g, mapped);
                DeadSteamCdn.Remove(mapped);
                return true;
            }
            if (CoverNetworkWatch.Current.Value is not { Failed: true }) DeadSteamCdn.Set(mapped, 0);
        }

        if (await DownloadMicrosoftStorePortraitAsync(http, g, cancellationToken).ConfigureAwait(false))
            return true;

        // Riot: Epic portrait first (fast when catcache hits), then theme card.
        if (g.Store == StoreKind.Riot)
        {
            var epic = await DownloadEpicPortraitAsync(http, g, requested, cancellationToken).ConfigureAwait(false);
            if (epic) return true;
            if (await DownloadRiotThemeArtAsync(http, g, cancellationToken).ConfigureAwait(false)) return true;
            return TryExtractGameIcon(g);
        }

        var downloaded = await DownloadGogArtAsync(http, g, cancellationToken).ConfigureAwait(false);

        // Local folder files
        if (!string.IsNullOrWhiteSpace(g.Path) && Directory.Exists(g.Path))
            _ = WithCover(g);

        if (!downloaded)
            downloaded = await DownloadEpicPortraitAsync(http, g, requested, cancellationToken).ConfigureAwait(false);

        if (!downloaded)
            downloaded = TryExtractGameIcon(g);

        return downloaded;
    }

    /// Portrait from Exo's cover cache (CoverCacheClient): the cache's allowlisted URL, downloaded into the game's
    /// per-id slug and checked as a portrait. Hit when it is downloaded and is a portrait; otherwise the cache's outcome
    /// (art that is not a portrait or cannot be downloaded counts as Unknown, so the Launcher's own lookups still run).
    private static async Task<CoverCacheClient.Outcome> TryCoverCacheAsync(HttpClient http, GameEntry g, CancellationToken cancellationToken)
    {
        var answer = await CoverCacheClient.LookupAsync(http, g, cancellationToken, DateTimeOffset.UtcNow).ConfigureAwait(false);
        if (answer.Outcome != CoverCacheClient.Outcome.Hit) return answer.Outcome;
        var dest = Path.Combine(CacheRoot, SanitizeId(g.Id) + ".jpg");
        DiscardIfLandscape(dest);
        if (!await TryDownloadAnyAsync(http, [answer.Url!], dest, cancellationToken).ConfigureAwait(false))
            return CoverCacheClient.Outcome.Unknown;
        if (IsPortraitCover(dest))
        {
            AppLog.Info($"Cover: shared cache art for '{g.Title}'.");
            return CoverCacheClient.Outcome.Hit;
        }
        DiscardIfLandscape(dest);
        return CoverCacheClient.Outcome.Unknown;
    }

    /// Landscape art for banners, cached as <c>hero_&lt;id&gt;.jpg</c>. Store art
    /// only — a title with none keeps the UI's washed-poster fallback.
    internal static async Task<bool> WarmWideArtAsync(
        HttpClient http,
        GameEntry g,
        bool requested,
        CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        if (!requested && !ShouldWarmWideArt(g)) return false;

        var dest = Path.Combine(CacheRoot, WideArtFileName(g));
        if (IsValidImageFile(dest) && IsFullResHeroArt(dest)) return true;
        if (!IsValidImageFile(dest) || !IsWideArt(dest)) TryDelete(dest);

        var pass = new WideArtPass(dest);
        var found = false;
        try
        {
            found = await FindWideArtAsync(http, g, dest, pass, cancellationToken).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Wide art failed for '{g.Title}': {ex.Message}");
        }
        finally
        {
            found |= pass.Settle();
        }

        if (found && (pass.Verified || pass.Restored) && CoverNetworkWatch.Current.Value is not { Failed: true })
            MarkHeroTextDone(g);
        return found;
    }

    private static async Task<bool> FindWideArtAsync(
        HttpClient http,
        GameEntry g,
        string dest,
        WideArtPass pass,
        CancellationToken cancellationToken)
    {
        var appId = CardArtAppId(g) ?? MappedSteamAppId(g);
        if (appId is not null)
        {
            if (await ImportSteamHeroAsync(appId, dest, ["library_hero_2x.jpg"], pass, cancellationToken).ConfigureAwait(false)) return true;
            var steamWide = await ResolveSteamWideUrlsAsync(http, appId, cancellationToken).ConfigureAwait(false);
            if (await TryDownloadWideAsync(http, steamWide.Concat(SteamHeroCdnUrls(appId)).Where(IsDoubleHeroUrl), dest, pass, cancellationToken).ConfigureAwait(false) ||
                await ImportSteamHeroAsync(appId, dest, null, pass, cancellationToken).ConfigureAwait(false) ||
                await TryDownloadWideAsync(http, steamWide.Where(url => !IsDoubleHeroUrl(url)), dest, pass, cancellationToken).ConfigureAwait(false) ||
                await TryDownloadWideAsync(http, SteamHeroCdnUrls(appId).Where(url => !IsDoubleHeroUrl(url)), dest, pass, cancellationToken).ConfigureAwait(false) ||
                await ImportSteamHeroAsync(appId, dest, ["library_header_2x.jpg"], pass, cancellationToken).ConfigureAwait(false))
                return true;
        }

        // Riot's own theme manifest names the art its client shows.
        if (g.Store == StoreKind.Riot &&
            await DownloadRiotWideArtAsync(http, g, dest, pass, cancellationToken).ConfigureAwait(false))
            return true;

        // Epic wide key images: offline entitlement catalog first, then the store.
        if (g.Store is StoreKind.Epic or StoreKind.Riot)
        {
            var local = EpicCatCacheArt.FindWideUrl(g.Title, g.LaunchTarget, EpicArtifactSuffix(g));
            if (local is not null &&
                await TryDownloadWideAsync(http, [local], dest, pass, cancellationToken).ConfigureAwait(false))
                return true;

            var catalog = await EpicCatalogArt
                .FindWideUrlAsync(
                    http,
                    g.Title,
                    new[] { g.LaunchTarget, EpicArtifactSuffix(g) },
                    cancellationToken)
                .ConfigureAwait(false);
            if (catalog is not null &&
                await TryDownloadWideAsync(http, [catalog], dest, pass, cancellationToken).ConfigureAwait(false))
                return true;
        }

        if (g.Store == StoreKind.Gog)
        {
            var gog = await GogWideUrlsAsync(http, g, cancellationToken).ConfigureAwait(false);
            if (await TryDownloadWideAsync(http, gog, dest, pass, cancellationToken).ConfigureAwait(false))
                return true;
        }

        // The Microsoft Store's own key art (Roblox, Minecraft, Xbox games).
        if (MicrosoftStoreArt.ProductIdFor(g) is { Length: > 0 } productId)
        {
            using var response = await http.GetAsync(MicrosoftStoreArt.CatalogUrl(productId), cancellationToken).ConfigureAwait(false);
            if (response.IsSuccessStatusCode &&
                await TryDownloadWideAsync(http, MicrosoftStoreArt.WideUrlsFromCatalog(await response.Content.ReadAsStringAsync(cancellationToken).ConfigureAwait(false)), dest, pass, cancellationToken).ConfigureAwait(false))
                return true;
        }

        return false;
    }

    private static async Task<bool> ImportSteamHeroAsync(string appId, string dest, string[]? names, WideArtPass pass, CancellationToken cancellationToken) =>
        TryImportSteamLibraryHero(appId, dest, names) && await pass.AcceptAsync(dest, cancellationToken).ConfigureAwait(false);

    /// Download landscape art and keep it only when it really is landscape.
    private static async Task<bool> TryDownloadWideAsync(
        HttpClient http,
        IEnumerable<string> urls,
        string dest,
        WideArtPass pass,
        CancellationToken cancellationToken)
    {
        var temp = dest + ".hero-tmp." + Guid.NewGuid().ToString("N");
        string? fallback = null;
        try
        {
            foreach (var url in urls)
            {
                if (string.IsNullOrWhiteSpace(url)) continue;
                if (!await TryDownloadAnyAsync(http, [url], temp, cancellationToken).ConfigureAwait(false)) continue;
                if (IsFullResHeroArt(temp))
                {
                    if (!await pass.AcceptAsync(temp, cancellationToken).ConfigureAwait(false)) continue;
                    MoveImage(temp, dest);
                    return true;
                }
                if (fallback is null && IsWideArt(temp) && pass.TakesFallbacks && !(IsValidImageFile(dest) && IsWideArt(dest)))
                {
                    fallback = dest + ".hero-fb." + Guid.NewGuid().ToString("N");
                    MoveImage(temp, fallback);
                    continue;
                }
                TryDelete(temp);
            }
            if (fallback is not null && File.Exists(fallback))
            {
                MoveImage(fallback, dest);
                return true;
            }
            return false;
        }
        finally
        {
            TryDelete(temp);
            if (fallback is not null) TryDelete(fallback);
        }
    }

    /// Steam already stores library_hero locally for anything opened in Steam; a game it only listed keeps just its
    /// header (<paramref name="names"/> asks for that, the last resort when the network has no hero).
    private static bool TryImportSteamLibraryHero(string appId, string dest, string[]? names = null)
    {
        if (!IsUsableAppId(appId)) return false;
        try
        {
            var steamRoot = TryFindSteamInstallPath();
            if (steamRoot is null) return false;
            var root = Path.Combine(steamRoot, "appcache", "librarycache", appId);
            if (!Directory.Exists(root)) return false;

            foreach (var name in names ?? ["library_hero_2x.jpg", "library_hero.jpg"])
            {
                foreach (var src in Directory.EnumerateFiles(root, name, SearchOption.AllDirectories))
                {
                    if (new FileInfo(src).Length < MinCoverBytes) continue;
                    Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
                    CopyImage(src, dest);
                    if (IsWideArt(dest))
                    {
                        AppLog.Info($"Banner: local Steam hero art for app {appId}.");
                        return true;
                    }
                    TryDelete(dest);
                }
            }
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Local Steam hero import fail for {appId}: {ex.Message}");
        }
        return false;
    }

    private static async Task<IReadOnlyList<string>> GogWideUrlsAsync(
        HttpClient http,
        GameEntry g,
        CancellationToken cancellationToken)
    {
        var gogId = GogProductId(g);
        if (gogId is null) return Array.Empty<string>();
        var urls = new List<string>();

        try
        {
            using var v2 = await http.GetAsync(
                    "https://api.gog.com/v2/games/" + gogId,
                    cancellationToken)
                .ConfigureAwait(false);
            if (v2.IsSuccessStatusCode)
            {
                var json = await v2.Content.ReadAsStringAsync(cancellationToken).ConfigureAwait(false);
                urls.AddRange(ParseGogV2BackgroundUrls(json));
            }
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("GOG v2 background fail: " + ex.Message);
        }

        try
        {
            using var resp = await http.GetAsync(
                    "https://api.gog.com/products/" + gogId,
                    cancellationToken)
                .ConfigureAwait(false);
            if (resp.IsSuccessStatusCode)
            {
                var json = await resp.Content.ReadAsStringAsync(cancellationToken).ConfigureAwait(false);
                using var doc = JsonDocument.Parse(json);
                if (doc.RootElement.TryGetProperty("images", out var images))
                {
                    foreach (var key in new[] { "background", "galaxyBackground" })
                    {
                        if (!images.TryGetProperty(key, out var el) ||
                            el.ValueKind != JsonValueKind.String)
                            continue;
                        var path = el.GetString();
                        if (string.IsNullOrWhiteSpace(path)) continue;
                        if (path.StartsWith("//", StringComparison.Ordinal)) path = "https:" + path;
                        if (IsAllowlistedCdnCover(path)) urls.Add(path);
                    }
                }
            }
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("GOG background API fail: " + ex.Message);
        }

        return urls;
    }

    /// <summary>GOG Galaxy v2 background hrefs with {formatter} expanded to a banner.</summary>
    internal static IReadOnlyList<string> ParseGogV2BackgroundUrls(string json)
    {
        var urls = new List<string>();
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty("_links", out var links))
                return urls;
            foreach (var key in new[] { "backgroundImage", "galaxyBackgroundImage" })
            {
                if (!links.TryGetProperty(key, out var node)) continue;
                var href = node.TryGetProperty("href", out var h) ? h.GetString() : null;
                if (string.IsNullOrWhiteSpace(href)) continue;
                foreach (var fmt in new[] { "_bg_crop_1920x655", "" })
                {
                    var url = href.Replace("{formatter}", fmt, StringComparison.Ordinal);
                    if (url.Contains("{formatter}", StringComparison.Ordinal)) continue;
                    if (!IsAllowlistedCdnCover(url)) continue;
                    urls.Add(url);
                    if (url.EndsWith(".webp", StringComparison.OrdinalIgnoreCase))
                        urls.Add(url[..^5] + ".jpg");
                }
            }
        }
        catch
        {
            // Malformed payload — caller tries the next source.
        }
        return urls;
    }

    private static async Task<bool> DownloadRiotWideArtAsync(
        HttpClient http,
        GameEntry g,
        string dest,
        WideArtPass pass,
        CancellationToken cancellationToken)
    {
        var product = RiotProductId(g);
        if (string.IsNullOrWhiteSpace(product)) return false;
        try
        {
            var manifestUrl = await RiotThemeManifestUrlAsync(http, product, cancellationToken).ConfigureAwait(false);
            if (manifestUrl is null) return false;

            using var resp = await http.GetAsync(manifestUrl, cancellationToken).ConfigureAwait(false);
            if (!resp.IsSuccessStatusCode) return false;
            var json = await resp.Content.ReadAsStringAsync(cancellationToken).ConfigureAwait(false);

            using var doc = JsonDocument.Parse(json);
            var urls = ReadThemeWideImages(doc.RootElement)
                .Select(relative => new Uri(new Uri(manifestUrl), relative).AbsoluteUri)
                .ToList();
            if (urls.Count == 0) return false;

            if (!await TryDownloadWideAsync(http, urls, dest, pass, cancellationToken).ConfigureAwait(false)) return false;
            File.WriteAllText(RiotHeroDone(product), "1");
            AppLog.Info($"Banner: Riot theme art for '{g.Title}'.");
            return true;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Riot wide theme art failed for '{g.Title}': {ex.Message}");
            return false;
        }
    }

    /// <summary>Landscape theme art keys the Riot client uses for its own backgrounds, the textless page background first.</summary>
    internal static IReadOnlyList<string> ReadThemeWideImages(JsonElement root)
    {
        var list = new List<string>();

        void Add(JsonElement parent, string key)
        {
            if (!parent.TryGetProperty(key, out var el) || el.ValueKind != JsonValueKind.String)
                return;
            if (el.GetString() is { Length: > 0 } value && !list.Contains(value, StringComparer.Ordinal))
                list.Add(value);
        }

        if (root.TryGetProperty("product_details", out var details) && details.ValueKind == JsonValueKind.Object)
            Add(details, "background_image");
        if (root.TryGetProperty("game_library", out var lib) && lib.ValueKind == JsonValueKind.Object)
        {
            foreach (var key in new[] { "background_image", "game_background_image", "hero_image" })
                Add(lib, key);
        }
        foreach (var key in new[] { "background_image", "splash_image", "product_image" })
            Add(root, key);
        return list;
    }

    private static async Task<string?> RiotThemeManifestUrlAsync(HttpClient http, string product, CancellationToken cancellationToken)
    {
        using (var api = Adapters.Riot.RiotClientApi.TryConnect())
        {
            var local = api is null
                ? null
                : await api.GetThemeManifestUrlAsync(product, Adapters.Cli.RiotCli.DefaultPatchline, cancellationToken).ConfigureAwait(false);
            if (IsRiotThemeManifestUrl(local)) return local;
        }

        using var resp = await http.GetAsync(RiotProductConfigUrl(product), cancellationToken).ConfigureAwait(false);
        if (!resp.IsSuccessStatusCode) return null;
        using var doc = JsonDocument.Parse(await resp.Content.ReadAsStringAsync(cancellationToken).ConfigureAwait(false));
        var url = ReadProductConfigThemeManifest(doc.RootElement, product, Adapters.Cli.RiotCli.DefaultPatchline);
        return IsRiotThemeManifestUrl(url) ? url : null;
    }

    internal static string RiotProductConfigUrl(string product) =>
        "https://clientconfig.rpg.riotgames.com/api/v1/config/public?namespace=keystone.products." +
        Uri.EscapeDataString(product) + ".patchlines";

    internal static string? ReadProductConfigThemeManifest(JsonElement root, string product, string patchline)
    {
        if (root.ValueKind != JsonValueKind.Object ||
            !root.TryGetProperty("keystone.products." + product + ".patchlines." + patchline, out var line) ||
            line.ValueKind != JsonValueKind.Object ||
            !line.TryGetProperty("metadata", out var metadata) ||
            metadata.ValueKind != JsonValueKind.Object ||
            !metadata.TryGetProperty("default", out var region) ||
            region.ValueKind != JsonValueKind.Object)
            return null;
        foreach (var key in new[] { "default_theme_manifest", "theme_manifest" })
        {
            if (region.TryGetProperty(key, out var el) && el.ValueKind == JsonValueKind.String && el.GetString() is { Length: > 0 } url)
                return url;
        }
        return null;
    }

    internal static string RiotHeroStamp(string product) =>
        Path.Combine(CacheRoot, "hero-riot-v1-" + SanitizeId(product) + ".stamp");

    internal static string RiotHeroDone(string product) =>
        Path.Combine(CacheRoot, "hero-riot-v1-" + SanitizeId(product) + ".done");

    internal static bool NeedsRiotClientHero(GameEntry game)
    {
        if (!ShouldWarmWideArt(game) || RiotProductId(game) is not { Length: > 0 } product) return false;
        var path = Path.Combine(CacheRoot, WideArtFileName(game));
        if (!IsValidImageFile(path) || !IsWideArt(path)) return false;
        return !File.Exists(RiotHeroDone(product)) && !Recent(RiotHeroStamp(product), HeroQualityRetry);
    }

    internal static async Task<bool> UpgradeRiotHeroAsync(HttpClient http, GameEntry game, CancellationToken ct)
    {
        if (!NeedsRiotClientHero(game) || RiotProductId(game) is not { Length: > 0 } product) return false;
        lock (QualityUpgradeGate)
        {
            if (!NeedsRiotClientHero(game)) return false;
            try { File.WriteAllText(RiotHeroStamp(product), "1"); }
            catch { return false; }
        }
        var dest = Path.Combine(CacheRoot, WideArtFileName(game));
        var pass = new WideArtPass(dest);
        try { return await DownloadRiotWideArtAsync(http, game, dest, pass, ct).ConfigureAwait(false); }
        finally { pass.Discard(); }
    }

    /// One honest line per title Exo could not find a poster for, so the log
    /// says which stores actually have nothing rather than hiding the gap.
    private static void LogNoArt(GameEntry g)
    {
        if (!NoArtLogged.TryAdd(g.Id, 0)) return;
        AppLog.Info($"Cover: no portrait for '{g.Title}' ({g.Store}) — {PortraitGapReason(g)}.");
    }

    private static string PortraitGapReason(GameEntry g)
    {
        var appId = CardArtAppId(g) ?? MappedSteamAppId(g);
        if (appId is not null)
            return $"Steam app {appId} publishes no portrait poster and the local Steam cache has none";
        if (g.Store is StoreKind.Epic or StoreKind.Riot)
            return EpicCatalogArt.IsBlocked
                ? "no tall key image in the local Epic catalog, and Epic store lookups are paused"
                : "no tall key image in the local Epic catalog or the Epic store";
        if (g.Store == StoreKind.Gog)
            return "the GOG product API returned no vertical cover";
        if (g.Installed && GameIconArt.FindExecutable(g) is not null)
            return "no store portrait; the executable icon is the fallback";
        return "no Steam title match and the store publishes no portrait Exo can key";
    }

    private static void TryDelete(string path)
    {
        try
        {
            if (File.Exists(path)) DeleteImage(path);
        }
        catch { /* */ }
    }

    /// Library tiles that should get a disk cover. Engine plugins and the
    /// Add-portable row never go online.
    public static bool ShouldWarmLibraryCover(GameEntry game)
    {
        if (string.Equals(game.Id, "local:add", StringComparison.OrdinalIgnoreCase))
            return false;
        if (string.Equals(game.Title, "Add portable game", StringComparison.OrdinalIgnoreCase))
            return false;
        if (LooksLikeEngineAsset(game)) return false;
        return game.Installed || SteamAppId(game) is not null;
    }

    private static bool NeedsWarm(GameEntry game, ArtworkWarmIntent intent, CoverCacheSnapshot? cacheFiles = null)
    {
        if (intent == ArtworkWarmIntent.Library && !ShouldWarmLibraryCover(game)) return false;
        var current = CachedPortrait(game, cacheFiles);
        if (current is null) return true;
        if ((CardArtAppId(game) ?? MappedSteamAppId(game)) is { } appId &&
            CanUpgradePortrait(appId, current, cacheFiles)) return true;
        if (NeedsHeroQualityUpgrade(game)) return true;
        if (NeedsRiotClientHero(game)) return true;
        if (NeedsHeroTextCheck(game)) return true;
        return (intent == ArtworkWarmIntent.UserRefetch || ShouldWarmWideArt(game)) && ResolveWideArtUrl(game) is null;
    }

    /// <summary>Official GOG statics already on the row, never an invented {id}_product_tile URL.</summary>
    internal static IReadOnlyList<string> GogCoverCandidateUrls(GameEntry g)
    {
        var list = new List<string>();
        var raw = g.CoverUrl;
        if (string.IsNullOrWhiteSpace(raw)) return list;
        if (raw.StartsWith("//", StringComparison.Ordinal))
            raw = "https:" + raw;
        if (!IsAllowlistedCdnCover(raw)) return list;
        list.Add(raw);
        if (raw.EndsWith(".webp", StringComparison.OrdinalIgnoreCase))
            list.Add(raw[..^5] + ".jpg");
        return list;
    }

    /// <summary>GOG Galaxy v2 image hrefs with {formatter} expanded to a tall cover.</summary>
    internal static IReadOnlyList<string> ParseGogV2CoverUrls(string json)
    {
        var urls = new List<string>();
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty("_links", out var links))
                return urls;
            foreach (var key in new[] { "boxArtImage", "image" })
            {
                if (!links.TryGetProperty(key, out var node)) continue;
                var href = node.TryGetProperty("href", out var h) ? h.GetString() : null;
                if (string.IsNullOrWhiteSpace(href)) continue;
                foreach (var fmt in new[] { "_glx_vertical_cover", "_product_tile_256_2x", "" })
                {
                    var url = href.Replace("{formatter}", fmt, StringComparison.Ordinal);
                    if (url.Contains("{formatter}", StringComparison.Ordinal)) continue;
                    urls.Add(url);
                    if (url.EndsWith(".webp", StringComparison.OrdinalIgnoreCase))
                        urls.Add(url[..^5] + ".jpg");
                }
            }
        }
        catch
        {
            // Malformed payload — caller tries the next source.
        }
        return urls;
    }

    internal static bool IsCoverImageBytes(ReadOnlySpan<byte> bytes)
    {
        if (bytes.Length < 3) return false;
        if (bytes[0] == (byte)'<') return false;
        if (bytes[0] == 0xFF && bytes[1] == 0xD8) return true;
        if (bytes.Length >= 4 && bytes[0] == 0x89 && bytes[1] == 0x50) return true;
        return bytes.Length >= 12 && bytes[0] == (byte)'R' && bytes[8] == (byte)'W';
    }

    private static async Task<bool> DownloadGogArtAsync(
        HttpClient http,
        GameEntry g,
        CancellationToken cancellationToken)
    {
        var gogId = GogProductId(g);
        if (gogId is null) return false;

        var dest = Path.Combine(CacheRoot, "gog_" + gogId + ".jpg");
        if (IsValidImageFile(dest) && IsPortraitCover(dest))
            return true;
        DiscardIfLandscape(dest);

        if (await TryDownloadAnyAsync(http, GogCoverCandidateUrls(g), dest, cancellationToken).ConfigureAwait(false))
        {
            if (IsPortraitCover(dest)) return true;
            DiscardIfLandscape(dest);
        }

        try
        {
            using var v2 = await http.GetAsync(
                    "https://api.gog.com/v2/games/" + gogId,
                    cancellationToken)
                .ConfigureAwait(false);
            if (v2.IsSuccessStatusCode)
            {
                var json = await v2.Content.ReadAsStringAsync(cancellationToken).ConfigureAwait(false);
                if (await TryDownloadAnyAsync(http, ParseGogV2CoverUrls(json), dest, cancellationToken).ConfigureAwait(false))
                {
                    if (IsPortraitCover(dest)) return true;
                    DiscardIfLandscape(dest);
                }
            }
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("GOG v2 cover fail: " + ex.Message);
        }

        try
        {
            using var resp = await http.GetAsync(
                    "https://api.gog.com/products/" + gogId,
                    cancellationToken)
                .ConfigureAwait(false);
            if (!resp.IsSuccessStatusCode) return false;
            var json = await resp.Content.ReadAsStringAsync(cancellationToken).ConfigureAwait(false);
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty("images", out var images)) return false;
            foreach (var key in new[] { "logo2x", "logo", "icon", "sidebarIcon2x", "sidebarIcon" })
            {
                if (!images.TryGetProperty(key, out var el)) continue;
                var path = el.GetString();
                if (string.IsNullOrWhiteSpace(path)) continue;
                if (path.StartsWith("//", StringComparison.Ordinal))
                    path = "https:" + path;
                if (!await TryDownloadAnyAsync(http, new[] { path }, dest, cancellationToken).ConfigureAwait(false))
                    continue;
                if (IsPortraitCover(dest)) return true;
                DiscardIfLandscape(dest);
            }
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("GOG cover API fail: " + ex.Message);
        }

        return false;
    }

    /// Engine plugins, sample projects, and editor tools are entitlements, not
    /// games; they never need cover art and must not be looked up online.
    private static readonly string[] NonGameTitleMarkers =
    [
        "plugin", "sample", "starter game", "template", "toolkit", " tool",
        "system c++", "blueprint", "component", "framework", "editor",
        "optimisation", "optimization", "shader", "unreal engine",
    ];

    public static bool LooksLikeEngineAsset(string title) =>
        CatalogHygiene.IsMarketplaceOrEngineTitle(title)
        || NonGameTitleMarkers.Any(m => (title ?? "").Contains(m, StringComparison.OrdinalIgnoreCase));

    /// The same filter for a library row. A row Steam itself calls a game (or application) is a real product, whatever its
    /// title says. The marker words (blueprint, editor, tool, template...) only prove something on an entitlement the account
    /// holds but has not installed (an Unreal Marketplace asset): a game the player has installed, from any store, is real
    /// whatever its name says. Engine and marketplace titles by their own names (Unreal Engine, Quixel...) stay out.
    public static bool LooksLikeEngineAsset(GameEntry game)
    {
        if (CatalogHygiene.IsConfirmedSteamProduct(game)) return false;
        return game.Installed
            ? CatalogHygiene.IsMarketplaceOrEngineTitle(game.Title, installed: true)
            : LooksLikeEngineAsset(game.Title);
    }

    /// <summary>Online art is worth a request only for titles Exo actually shows.</summary>
    internal static bool ShouldSeekOnlineArt(GameEntry g, bool requested)
    {
        if (LooksLikeEngineAsset(g)) return false;
        // Installed / installable titles, Riot's small catalog, or a
        // user search hit. Engine assets never reach here.
        return requested || g.Installed || g.CanInstall || g.Owned ||
               g.Store == StoreKind.Riot;
    }

    /// <summary>True when a real portrait poster is already cached for this app id.</summary>
    private static bool HasPortraitArt(string appId)
    {
        foreach (var name in new[] { appId + ".jpg", appId + "_2x.jpg" })
        {
            var path = Path.Combine(CacheRoot, name);
            if (!IsValidImageFile(path) || !IsPortraitCover(path)) continue;
            if (IsBannerFillPortrait(path))
            {
                // A padded composite is not portrait art — drop it so the
                // fallback chain (Epic, the Steam CDN) can produce a real
                // cover instead of the banner sliver.
                TryDelete(path);
                continue;
            }
            return true;
        }
        return false;
    }

    /// <summary>The cached portrait eligible to suppress a fetch or be checked for a quality upgrade.</summary>
    private static (string Path, int Width)? CachedPortrait(GameEntry game, CoverCacheSnapshot? cacheFiles = null)
    {
        var path = TryResolveLocalFile(ResolvePreferredUrl(game, cacheFiles), cacheFiles);
        if (path is null) return null;
        var meta = cacheFiles is not null && cacheFiles.Files.TryGetValue(Path.GetFileName(path), out var entry)
            ? entry : ReadImageMeta(path);
        if (meta is null || ReadImageSize(path, meta) is not { } size ||
            size.Width / (double)size.Height > MaxCoverAspect || IsBannerFillPortrait(path, meta))
            return null;
        return (path, size.Width);
    }

    internal const int SharpHeroWidth = 3840;

    internal static string HeroQualityStamp(string appId) =>
        Path.Combine(CacheRoot, "hero-v1-" + appId + ".stamp");

    internal static string HeroNoGainStamp(string appId) =>
        Path.Combine(CacheRoot, "hero-v1-" + appId + ".nogain");

    private static bool Recent(string stamp, TimeSpan window) =>
        File.Exists(stamp) && DateTime.UtcNow - File.GetLastWriteTimeUtc(stamp) < window;

    private static bool IsDoubleHeroUrl(string url) => url.Contains("library_hero_2x", StringComparison.Ordinal);

    internal static bool NeedsHeroQualityUpgrade(GameEntry game)
    {
        if (!ShouldWarmWideArt(game)) return false;
        var appId = CardArtAppId(game) ?? MappedSteamAppId(game);
        if (appId is null) return false;
        var path = Path.Combine(CacheRoot, WideArtFileName(game));
        if (!IsValidImageFile(path) || !IsWideArt(path)) return false;
        if (ReadImageSize(path) is not { } size || size.Width >= SharpHeroWidth) return false;
        return !Recent(HeroNoGainStamp(appId), HeroNoGainRetry) && !Recent(HeroQualityStamp(appId), HeroQualityRetry);
    }

    internal static async Task<bool> UpgradeCachedHeroAsync(HttpClient http, GameEntry game, CancellationToken ct)
    {
        if (!NeedsHeroQualityUpgrade(game)) return false;
        var appId = CardArtAppId(game) ?? MappedSteamAppId(game);
        if (appId is null) return false;
        var dest = Path.Combine(CacheRoot, WideArtFileName(game));
        lock (QualityUpgradeGate)
        {
            if (!NeedsHeroQualityUpgrade(game)) return false;
            try { File.WriteAllText(HeroQualityStamp(appId), "1"); }
            catch { return false; }
        }
        var before = ReadImageSize(dest);
        var temporary = Path.Combine(CacheRoot, "~hero-" + appId + "-" + Guid.NewGuid().ToString("N") + ".jpg");
        try
        {
            var got = TryImportSteamLibraryHero(appId, temporary, ["library_hero_2x.jpg"]);
            var noneListed = false;
            if (!got)
            {
                var assets = IsUsableAppId(appId) ? await SteamItemAssetsAsync(http, appId, ct).ConfigureAwait(false) : null;
                noneListed = assets is not null && !assets.ContainsKey("library_hero_2x");
                var urls = SteamAssetUrls(assets, ["library_hero_2x"]).Concat(SteamHeroCdnUrls(appId).Where(IsDoubleHeroUrl));
                got = await TryDownloadAnyAsync(http, urls, temporary, ct).ConfigureAwait(false);
            }
            if (!got || !IsWideArt(temporary) || ReadImageSize(temporary) is not { } after || (before is { } was && after.Width <= was.Width) ||
                await ArtHasTextAsync(temporary, ct).ConfigureAwait(false) == true)
            {
                if (got || noneListed)
                {
                    try { File.WriteAllText(HeroNoGainStamp(appId), "1"); }
                    catch (IOException) { }
                    catch (UnauthorizedAccessException) { }
                }
                return false;
            }
            MoveImage(temporary, dest);
            AppLog.Info($"Banner: Steam's double-size hero for app {appId}.");
            return true;
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            TryDelete(HeroQualityStamp(appId));
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Banner quality upgrade failed: " + ex.GetType().Name);
            return false;
        }
        finally { TryDelete(temporary); }
    }

    private static string PortraitQualityName(string appId) => "quality-v1-" + appId + ".stamp";
    private static string PortraitQualityStamp(string appId) => Path.Combine(CacheRoot, PortraitQualityName(appId));

    /// <summary>Written when a fetched poster was no sharper than the cached one.</summary>
    private static string PortraitNoGainName(string appId) => "quality-v1-" + appId + ".nogain";
    private static string PortraitNoGainStamp(string appId) => Path.Combine(CacheRoot, PortraitNoGainName(appId));

    /// <summary>Steam's portrait tops out at 600x900; 300x450 capsules are worth replacing.</summary>
    private const int PortraitUpgradeTargetWidth = 600;

    internal static bool NeedsPortraitQualityUpgrade(GameEntry game) =>
        (CardArtAppId(game) ?? MappedSteamAppId(game)) is { } appId &&
        CanUpgradePortrait(appId, CachedPortrait(game));

    private static bool CanUpgradePortrait(
        string appId, (string Path, int Width)? current, CoverCacheSnapshot? cacheFiles = null)
    {
        if (current is not { Width: < PortraitUpgradeTargetWidth } portrait ||
            IsNeverEvictCacheName(Path.GetFileName(portrait.Path))) return false;
        if (cacheFiles is null)
            return !Recent(PortraitNoGainStamp(appId), PortraitNoGainRetry) &&
                   !Recent(PortraitQualityStamp(appId), PortraitQualityRetry);

        var now = DateTime.UtcNow.Ticks;
        bool Fresh(string name, TimeSpan retry) =>
            cacheFiles.Files.TryGetValue(name, out var file) && now - file.LastWriteTimeUtcTicks < retry.Ticks;
        return !Fresh(PortraitNoGainName(appId), PortraitNoGainRetry) &&
               !Fresh(PortraitQualityName(appId), PortraitQualityRetry);
    }

    internal static async Task<bool> UpgradeCachedPortraitAsync(HttpClient http, GameEntry game, CancellationToken ct)
    {
        var appId = CardArtAppId(game) ?? MappedSteamAppId(game);
        if (appId is null || !CanUpgradePortrait(appId, CachedPortrait(game))) return false;
        double previousRank;
        lock (QualityUpgradeGate)
        {
            if (CachedPortrait(game) is not { } before || !CanUpgradePortrait(appId, before)) return false;
            previousRank = CoverRank(before.Path);
            try { File.WriteAllText(PortraitQualityStamp(appId), "1"); }
            catch { return false; }
        }
        var dest = Path.Combine(CacheRoot, appId + ".jpg");
        var dest2x = Path.Combine(CacheRoot, appId + "_2x.jpg");
        var temporary = Path.Combine(CacheRoot, "~quality-" + appId + "-" + Guid.NewGuid().ToString("N") + ".jpg");
        var local1x = temporary + ".local.jpg";
        var local2x = temporary + ".local_2x.jpg";
        try
        {
            // Use the store client's original file first, without decoding or
            // recompressing it into a second, lower-quality thumbnail.
            TryCopyLocalSteamLibraryCapsule(appId, local2x, local1x);
            var localBest = PickBestArt([local2x, local1x]);
            if (localBest is not null &&
                ReadImageSize(localBest) is { Width: >= PortraitUpgradeTargetWidth } &&
                CoverRank(localBest) > previousRank)
            {
                MoveImage(localBest, dest2x);
                SyncSlugPortrait(appId, game.Id, dest2x, dest);
                AppLog.Info($"Cover: sharper local Steam library cache poster for app {appId}.");
                return true;
            }
            var urls = await ResolveSteamLibraryCapsuleUrlsAsync(http, appId, ct, highResolutionOnly: true).ConfigureAwait(false);
            var candidates = urls.Concat(SteamPosterTemplates.Where(url => url.Contains("_2x", StringComparison.Ordinal))
                .Select(url => string.Format(url, appId)));
            if (!await TryDownloadAnyAsync(http, candidates, temporary, ct).ConfigureAwait(false)) return false;
            if (PortraitRank(temporary) <= previousRank)
            {
                // The store has nothing sharper; do not download it again tomorrow.
                try { File.WriteAllText(PortraitNoGainStamp(appId), "1"); }
                catch { /* the daily stamp still limits retries */ }
                return false;
            }
            MoveImage(temporary, dest2x);
            SyncSlugPortrait(appId, game.Id, dest2x, dest);
            AppLog.Debug($"Cover: sharper Steam portrait for app {appId}.");
            return true;
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            TryDelete(PortraitQualityStamp(appId));
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Cover quality upgrade failed: " + ex.GetType().Name);
            return false;
        }
        finally { TryDelete(temporary); TryDelete(local1x); TryDelete(local2x); }
    }

    private static async Task<bool> DownloadMicrosoftStorePortraitAsync(
        HttpClient http,
        GameEntry g,
        CancellationToken cancellationToken)
    {
        var productId = MicrosoftStoreArt.ProductIdFor(g);
        if (string.IsNullOrWhiteSpace(productId)) return false;
        try
        {
            cancellationToken.ThrowIfCancellationRequested();
            var dest = Path.Combine(CacheRoot, SanitizeId(g.Id) + ".jpg");
            if (IsValidImageFile(dest) && IsPortraitCover(dest) && IsSharpEnough(dest))
                return true;
            DiscardIfLandscape(dest);

            using var response = await http.GetAsync(
                    MicrosoftStoreArt.CatalogUrl(productId),
                    cancellationToken)
                .ConfigureAwait(false);
            if (!response.IsSuccessStatusCode) return false;
            var json = await response.Content.ReadAsStringAsync(cancellationToken).ConfigureAwait(false);
            var urls = MicrosoftStoreArt.PortraitUrlsFromCatalog(json);
            if (urls.Count == 0) return false;
            if (!await TryDownloadAnyAsync(http, urls, dest, cancellationToken).ConfigureAwait(false))
                return false;
            if (!IsPortraitCover(dest))
            {
                DiscardIfLandscape(dest);
                return false;
            }
            AppLog.Info($"Cover: Microsoft Store portrait for '{g.Title}'.");
            return true;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Microsoft Store portrait failed for '{g.Title}': {ex.Message}");
            return false;
        }
    }

    /// Publisher box art from Epic's public catalog, matched on exact title.
    private static async Task<bool> DownloadEpicPortraitAsync(
        HttpClient http,
        GameEntry g,
        bool requested,
        CancellationToken cancellationToken)
    {
        // Only titles the user can actually see. An Epic account carries every
        // Unreal Marketplace entitlement it has ever claimed — asking about all
        // 143 of them in one burst is what got this machine refused by Epic.
        if (!ShouldSeekOnlineArt(g, requested)) return false;
        try
        {
            cancellationToken.ThrowIfCancellationRequested();
            var dest = Path.Combine(CacheRoot, EpicArtFileName(g));
            if (IsValidImageFile(dest) && IsPortraitCover(dest) && IsSharpEnough(dest))
                return true;
            DiscardIfLandscape(dest);

            var url = IsOfficialEpicPortraitCdn(g.CoverUrl) ? g.CoverUrl : null;
            url ??= EpicCatCacheArt.FindPortraitUrl(g.Title, g.LaunchTarget, EpicArtifactSuffix(g));
            if (!IsOfficialEpicPortraitCdn(url))
                url = await EpicCatalogArt.FindPortraitUrlAsync(
                        http,
                        g.Title,
                        new[] { g.LaunchTarget, EpicArtifactSuffix(g) },
                        cancellationToken)
                    .ConfigureAwait(false);
            cancellationToken.ThrowIfCancellationRequested();
            if (url is null)
            {
                AppLog.Debug($"No Epic portrait art for '{g.Title}'.");
                return false;
            }
            if (!await TryDownloadAnyAsync(http, new[] { url }, dest, cancellationToken).ConfigureAwait(false))
            {
                AppLog.Warn($"Epic portrait download failed for '{g.Title}'.");
                return false;
            }
            if (!IsPortraitCover(dest))
            {
                DiscardIfLandscape(dest);
                AppLog.Debug($"Epic art for '{g.Title}' was landscape; discarded.");
                return false;
            }
            AppLog.Info($"Cover: Epic portrait art for '{g.Title}'.");
            return true;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Epic portrait art failed: " + ex.Message);
            return false;
        }
    }

    /// Official Riot art, resolved through the running client's own metadata:
    /// product-metadata gives a theme manifest URL, and the manifest names the
    /// product card image the client itself displays.
    private static async Task<bool> DownloadRiotThemeArtAsync(
        HttpClient http,
        GameEntry g,
        CancellationToken cancellationToken)
    {
        var product = RiotProductId(g);
        if (string.IsNullOrWhiteSpace(product)) return false;
        var dest = Path.Combine(CacheRoot, "riot_" + SanitizeId(product) + "_card.png");
        if (IsValidImageFile(dest) && IsPortraitCover(dest)) return true;
        DiscardIfLandscape(dest);

        try
        {
            using var api = Adapters.Riot.RiotClientApi.TryConnect();
            if (api is null) return false;

            var manifestUrl = await api
                .GetThemeManifestUrlAsync(product, Adapters.Cli.RiotCli.DefaultPatchline, cancellationToken)
                .ConfigureAwait(false);
            if (!IsRiotThemeManifestUrl(manifestUrl)) return false;

            using var resp = await http.GetAsync(manifestUrl, cancellationToken).ConfigureAwait(false);
            if (!resp.IsSuccessStatusCode) return false;
            var json = await resp.Content.ReadAsStringAsync(cancellationToken).ConfigureAwait(false);

            using var doc = JsonDocument.Parse(json);
            var relative = ReadThemeImage(doc.RootElement);
            if (string.IsNullOrWhiteSpace(relative)) return false;

            var absolute = new Uri(new Uri(manifestUrl), relative).AbsoluteUri;
            if (!await TryDownloadAnyAsync(http, new[] { absolute }, dest, cancellationToken).ConfigureAwait(false))
                return false;
            if (!IsPortraitCover(dest))
            {
                DiscardIfLandscape(dest);
                AppLog.Debug($"Cover: Riot theme art for '{g.Title}' was landscape; discarded.");
                return false;
            }
            AppLog.Info($"Cover: Riot theme portrait art for '{g.Title}'.");
            return true;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Riot theme art failed for '{g.Title}': {ex.Message}");
            return false;
        }
    }

    private static string? ReadThemeImage(JsonElement root)
    {
        if (root.TryGetProperty("game_library", out var lib) &&
            lib.ValueKind == JsonValueKind.Object)
        {
            foreach (var key in new[] { "product_card_image", "game_card_image" })
            {
                if (lib.TryGetProperty(key, out var el) && el.GetString() is { Length: > 0 } v)
                    return v;
            }
        }
        foreach (var key in new[] { "splash_image", "product_image" })
        {
            if (root.TryGetProperty(key, out var el) && el.GetString() is { Length: > 0 } v)
                return v;
        }
        return null;
    }

        private static string EpicArtFileName(GameEntry g)
    {
        if (g.Store == StoreKind.Riot)
        {
            var product = RiotProductId(g);
            if (!string.IsNullOrWhiteSpace(product))
                return "riot_" + SanitizeId(product) + ".jpg";
        }
        return SanitizeId(g.Id) + ".jpg";
    }

    private static async Task<bool> DownloadSteamPosterAsync(
        HttpClient http,
        string appId,
        GameEntry g,
        CancellationToken cancellationToken)
    {
        var dest2x = Path.Combine(CacheRoot, appId + "_2x.jpg");
        var dest = Path.Combine(CacheRoot, appId + ".jpg");
        PurgeTinyCover(dest2x);
        PurgeTinyCover(dest);
        PurgeTinyCover(Path.Combine(CacheRoot, "steam_" + appId + ".jpg"));
        var gameId = g.Id;

        if (HasPortraitArt(appId))
        {
            SyncSlugPortrait(appId, gameId, dest2x, dest);
            return true;
        }

        // Instant: Steam client already cached the capsule.
        if (TryCopyLocalSteamLibraryCapsule(appId, dest2x, dest) && HasPortraitArt(appId))
        {
            AppLog.Info($"Cover: local Steam library cache for app {appId}.");
            SyncSlugPortrait(appId, gameId, dest2x, dest);
            return true;
        }

        // The first classic URL and the store's ranked list run together, each with its own destination.
        var first = SteamPortraitCdnUrl(appId);
        var tried = new HashSet<string>(StringComparer.Ordinal) { first };
        var primary = await Task.WhenAll(
            TryDownloadAnyAsync(http, [first], dest, cancellationToken, portraitOnly: true),
            DownloadListedAsync()).ConfigureAwait(false);

        if (primary.Contains(true) ||
            await TryDownloadAnyAsync(http, Mirrors(true), dest2x, cancellationToken, portraitOnly: true).ConfigureAwait(false) ||
            await TryDownloadAnyAsync(http, Mirrors(false), dest, cancellationToken, portraitOnly: true).ConfigureAwait(false))
        {
            SyncSlugPortrait(appId, gameId, dest2x, dest);
            return true;
        }
        return await TrySteamIconPlateAsync(http, appId, g, cancellationToken).ConfigureAwait(false);

        async Task<bool> DownloadListedAsync()
        {
            var urls = await ResolveSteamLibraryCapsuleUrlsAsync(http, appId, cancellationToken).ConfigureAwait(false);
            return await TryDownloadAnyAsync(http, urls.Where(tried.Add), dest2x, cancellationToken, portraitOnly: true).ConfigureAwait(false);
        }

        IEnumerable<string> Mirrors(bool doubleSize) => SteamPosterTemplates
            .Where(t => t.Contains("_2x", StringComparison.Ordinal) == doubleSize)
            .Select(t => string.Format(t, appId))
            .Where(tried.Add);
    }

    private static bool TryExtractGameIcon(GameEntry g)
    {
        try
        {
            var dest = Path.Combine(CacheRoot, GameIconArt.CacheFileName(g.Id));
            if (GameIconArt.IsValidPlate(dest)) return true;
            Directory.CreateDirectory(CacheRoot);
            if (!GameIconArt.TryExtract(g, dest)) return false;
            AppLog.Info($"Cover: executable icon for '{g.Title}' ({g.Store}).");
            return GameIconArt.IsValidPlate(dest);
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Icon extract failed for '{g.Title}': {ex.Message}");
            return false;
        }
    }

    private static async Task<bool> TrySteamIconPlateAsync(
        HttpClient http,
        string appId,
        GameEntry g,
        CancellationToken cancellationToken)
    {
        var dest = Path.Combine(CacheRoot, GameIconArt.CacheFileName(g.Id));
        if (GameIconArt.IsValidPlate(dest)) return true;
        Directory.CreateDirectory(CacheRoot);

        if (TryImportLocalSteamIcon(appId, dest))
        {
            AppLog.Info($"Cover: Steam cache icon for app {appId}.");
            return true;
        }

        if (!SteamCommunityIcon.TryGetValue(appId, out var hash) || string.IsNullOrWhiteSpace(hash))
            await ResolveSteamLibraryCapsuleUrlsAsync(http, appId, cancellationToken).ConfigureAwait(false);
        if (SteamCommunityIcon.TryGetValue(appId, out hash) && !string.IsNullOrWhiteSpace(hash))
        {
            var url =
                "https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps/"
                + appId + "/" + hash + ".jpg";
            var tmp = dest + ".src";
            try
            {
                if (await TryDownloadLooseAsync(http, url, tmp, cancellationToken).ConfigureAwait(false) &&
                    GameIconArt.TryWritePlateFromImage(tmp, dest))
                {
                    AppLog.Info($"Cover: Steam community icon for app {appId}.");
                    return true;
                }
            }
            finally
            {
                TryDelete(tmp);
            }
        }

        return TryExtractGameIcon(g);
    }

    private static bool TryImportLocalSteamIcon(string appId, string dest)
    {
        try
        {
            var steamRoot = TryFindSteamInstallPath();
            if (steamRoot is null) return false;
            var root = Path.Combine(steamRoot, "appcache", "librarycache", appId);
            if (!Directory.Exists(root)) return false;
            string? best = null;
            long bestLen = 0;
            foreach (var path in Directory.EnumerateFiles(root, "*.jpg", SearchOption.AllDirectories))
            {
                var name = Path.GetFileName(path);
                if (!name.Contains("icon", StringComparison.OrdinalIgnoreCase) &&
                    name.Length < 40)
                    continue;
                // Hashed community icons are 40-char sha1 names; tiny files still plate.
                var len = new FileInfo(path).Length;
                if (len < 200 || len > 2 * 1024 * 1024) continue;
                if (len > bestLen) { best = path; bestLen = len; }
            }
            if (best is null) return false;
            return GameIconArt.TryWritePlateFromImage(best, dest);
        }
        catch
        {
            return false;
        }
    }

    private static async Task<bool> TryDownloadLooseAsync(
        HttpClient http,
        string url,
        string dest,
        CancellationToken cancellationToken = default)
    {
        try
        {
            return await DownloadValidatedImageAsync(
                    http,
                    url,
                    dest,
                    minimumBytes: 200,
                    maximumBytes: 2 * 1024 * 1024,
                    cancellationToken)
                .ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Loose cover fetch fail {ArtworkLogLabel(url)}: {ex.Message}");
            return false;
        }
    }

    private static void SyncSlugPortrait(string appId, string gameId, string dest2x, string dest)
    {
        // Native Steam rows resolve the canonical numeric files directly.
        // Writing steam_<appid>.jpg was a full third copy of the same poster.
        if (gameId.Equals("steam:" + appId, StringComparison.OrdinalIgnoreCase)) return;

        var best = PickBestArt([dest2x, dest]);
        if (best is null) return;
        try
        {
            CopyImage(best, Path.Combine(CacheRoot, SanitizeId(gameId) + ".jpg"));
        }
        catch { /* */ }
    }

    private static void PurgeTinyCover(string path)
    {
        try
        {
            if (!File.Exists(path)) return;
            if (new FileInfo(path).Length < MinCoverBytes)
                DeleteImage(path);
        }
        catch { /* */ }
    }

    /// Public for tests — builds CDN URLs from GetItems asset fields.
    public static IReadOnlyList<string> BuildSteamLibraryCapsuleUrls(
        string? assetUrlFormat, string? capsule2x, string? capsule1x)
    {
        var list = new List<string>();
        if (string.IsNullOrWhiteSpace(assetUrlFormat)) return list;
        foreach (var file in new[] { capsule2x, capsule1x })
        {
            if (string.IsNullOrWhiteSpace(file)) continue;
            var relative = assetUrlFormat.Replace("${FILENAME}", file, StringComparison.Ordinal);
            foreach (var prefix in SteamLibraryCapsuleCdnPrefixes)
                list.Add(prefix + relative);
        }
        return list;
    }

    private static async Task<IReadOnlyList<string>> ResolveSteamLibraryCapsuleUrlsAsync(
        HttpClient http,
        string appId,
        CancellationToken cancellationToken = default,
        bool highResolutionOnly = false)
    {
        if (!IsUsableAppId(appId) || await SteamItemAssetsAsync(http, appId, cancellationToken).ConfigureAwait(false) is not { } assets)
            return Array.Empty<string>();
        if (assets.TryGetValue("community_icon", out var hash)) SteamCommunityIcon.Set(appId, hash);
        var built = BuildSteamLibraryCapsuleUrls(assets.GetValueOrDefault("asset_url_format"), assets.GetValueOrDefault("library_capsule_2x"),
            highResolutionOnly ? null : assets.GetValueOrDefault("library_capsule"));
        if (built.Count > 0) SteamCapsuleCdn.Set(appId, built[0]);
        return built;
    }

    /// <summary>A Steam game's landscape art from its item service, widest first: library hero, header, main capsule.</summary>
    private static async Task<IReadOnlyList<string>> ResolveSteamWideUrlsAsync(HttpClient http, string appId, CancellationToken cancellationToken) =>
        IsUsableAppId(appId)
            ? SteamAssetUrls(
                await SteamItemAssetsAsync(http, appId, cancellationToken).ConfigureAwait(false),
                ["raw_page_background", "library_hero_2x", "library_hero", "page_background", "screenshot_0", "screenshot_1", "header_2x", "main_capsule_2x"])
            : Array.Empty<string>();

    private static List<string> SteamAssetUrls(Dictionary<string, string>? assets, string[] kinds)
    {
        var list = new List<string>();
        if (assets is null || !assets.TryGetValue("asset_url_format", out var format)) return list;
        foreach (var kind in kinds)
            if (assets.TryGetValue(kind, out var file))
                foreach (var prefix in SteamLibraryCapsuleCdnPrefixes)
                    list.Add(prefix + format.Replace("${FILENAME}", file, StringComparison.Ordinal));
        return list;
    }

    private static async Task<JsonDocument?> SteamArtworkJsonAsync(HttpClient http, string url, CancellationToken ct)
    {
        const int limit = 1024 * 1024;
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(ct);
        deadline.CancelAfter(http.Timeout);
        using var response = await http.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, deadline.Token).ConfigureAwait(false);
        if (response.StatusCode is System.Net.HttpStatusCode.NotFound or System.Net.HttpStatusCode.Gone) return null;
        response.EnsureSuccessStatusCode();
        var length = response.Content.Headers.ContentLength;
        if (length > limit) throw new InvalidDataException("Steam artwork metadata exceeds its size limit.");
        using var body = new ByteBudgetStream(await response.Content.ReadAsStreamAsync(deadline.Token).ConfigureAwait(false), limit);
        var doc = await JsonDocument.ParseAsync(body, new() { AllowDuplicateProperties = false }, deadline.Token).ConfigureAwait(false);
        if (length is null || length == body.Position) return doc;
        doc.Dispose();
        throw new InvalidDataException("Incomplete Steam artwork metadata.");
    }

    private static async Task<Dictionary<string, string>?> SteamItemAssetsAsync(HttpClient http, string appId, CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        var warm = CoverNetworkWatch.Current.Value;
        if (warm?.Steam is { } cached && cached.AppId == appId) return cached.Assets;
        var input = $"{{\"ids\":[{{\"appid\":{appId}}}],\"context\":{{\"language\":\"english\",\"country_code\":\"US\",\"steam_realm\":1}},\"data_request\":{{\"include_assets\":true,\"include_screenshots\":true}}}}";
        var url =
            "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json="
            + Uri.EscapeDataString(input);
        try
        {
            using var doc = await SteamArtworkJsonAsync(http, url, cancellationToken).ConfigureAwait(false);
            var assets = doc is null ? null : ReadSteamItemAssets(doc.RootElement, appId);
            if (warm is not null) warm.Steam = new(appId, assets);
            return assets;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested) { throw; }
        catch (Exception ex) when (ex is JsonException or InvalidOperationException or InvalidDataException or KeyNotFoundException
            or IOException or HttpRequestException or OperationCanceledException)
        {
            warm?.Mark();
            AppLog.Debug($"Steam art list unavailable for app {appId}: {ex.GetType().Name}");
            return null;
        }
    }

    private static Dictionary<string, string>? ReadSteamItemAssets(JsonElement root, string appId)
    {
        var items = root.GetProperty("response").GetProperty("store_items");
        if (items.GetArrayLength() == 0) return null;
        foreach (var item in items.EnumerateArray())
        {
            if (item.ValueKind != JsonValueKind.Object ||
                (item.TryGetProperty("item_type", out var type) && type.ToString() != "0") ||
                (item.TryGetProperty("success", out var result) && result.ToString() != "1") ||
                (item.TryGetProperty("appid", out var app) && app.ToString() != appId) ||
                (item.TryGetProperty("id", out var id) && id.ToString() != appId) ||
                !item.TryGetProperty("assets", out var assets) || assets.ValueKind != JsonValueKind.Object) continue;
            var format = assets.TryGetProperty("asset_url_format", out var template) ? template.GetString() : null;
            var matchesPath = format?.StartsWith("steam/apps/" + appId + "/", StringComparison.Ordinal) == true;
            if (!matchesPath && format?.StartsWith("steam/apps/", StringComparison.Ordinal) == true) continue;
            if (app.ValueKind == JsonValueKind.Undefined && id.ValueKind == JsonValueKind.Undefined &&
                (items.GetArrayLength() != 1 || !matchesPath)) continue;
            var names = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (var asset in assets.EnumerateObject())
                if (asset.Value.ValueKind == JsonValueKind.String && asset.Value.GetString() is { Length: > 0 } value) names[asset.Name] = value;
            if (item.TryGetProperty("screenshots", out var shots) &&
                shots.TryGetProperty("all_ages_screenshots", out var allAges) &&
                allAges.ValueKind == JsonValueKind.Array)
            {
                var idx = 0;
                foreach (var shot in allAges.EnumerateArray())
                {
                    if (idx >= 2) break;
                    if (shot.TryGetProperty("filename", out var fn) && fn.ValueKind == JsonValueKind.String && fn.GetString() is { Length: > 0 } path)
                    {
                        names[$"screenshot_{idx}"] = path;
                        idx++;
                    }
                }
            }
            return names;
        }
        throw new InvalidDataException("No Steam item matched the requested app.");
    }

    public static async Task<bool> WarmBannerAsync(GameEntry game, CancellationToken cancellationToken)
    {
        var dest = Path.Combine(CacheRoot, WideArtFileName(game));
        if (IsValidImageFile(dest) && IsFullResHeroArt(dest)) return false;
        await EnterArtworkAsync(game.Id, cancellationToken).ConfigureAwait(false);
        try { return !(IsValidImageFile(dest) && IsFullResHeroArt(dest)) && await WarmWideArtAsync(CoverHttp, game, requested: true, cancellationToken).ConfigureAwait(false); }
        finally { LeaveArtwork(game.Id); }
    }

    /// Copy Steam's already-downloaded portrait (library_600x900 or
    /// library_capsule) into Exo's cover cache. Works offline on any PC that
    /// has opened the title in Steam — no CDN, no Exo disk cache required.
    public static bool TryImportSteamLibraryCachePoster(
        string appId, string dest2x, string dest, string? steamRoot = null)
    {
        if (!IsUsableAppId(appId) || string.IsNullOrWhiteSpace(dest)) return false;
        try
        {
            steamRoot = string.IsNullOrWhiteSpace(steamRoot)
                ? TryFindSteamInstallPath()
                : steamRoot;
            if (steamRoot is null) return false;
            var root = Path.Combine(steamRoot, "appcache", "librarycache", appId);
            if (!Directory.Exists(root)) return false;

            DiscardIfLandscape(dest);
            if (!string.IsNullOrWhiteSpace(dest2x))
                DiscardIfLandscape(dest2x);

            string? src1x = null;
            string? src2x = null;
            var src1xRank = 0;
            var src2xRank = 0;
            foreach (var path in Directory.EnumerateFiles(root, "*.jpg", SearchOption.AllDirectories))
            {
                var name = Path.GetFileName(path);
                var rank = SteamLibraryCachePosterRank(name);
                // A banner-fill capsule would be copied, then deleted by
                // HasPortraitArt, then copied again on the next lookup.
                if (rank == 0 || !IsValidImageFile(path) || !IsPortraitCover(path) ||
                    IsBannerFillPortrait(path)) continue;
                if (name.Contains("_2x", StringComparison.OrdinalIgnoreCase))
                {
                    if (rank > src2xRank) { src2x = path; src2xRank = rank; }
                }
                else if (rank > src1xRank)
                {
                    src1x = path;
                    src1xRank = rank;
                }
            }

            var copied = false;
            if (src2x is not null && !string.IsNullOrWhiteSpace(dest2x))
            {
                Directory.CreateDirectory(Path.GetDirectoryName(dest2x)!);
                CopyImage(src2x, dest2x);
                copied = true;
            }
            if (src1x is not null)
            {
                Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
                CopyImage(src1x, dest);
                copied = true;
            }
            if (!IsPortraitCover(dest) && !IsPortraitCover(dest2x))
                copied |= TryImportHashedSteamPortrait(root, dest);

            DiscardIfLandscape(dest);
            if (!string.IsNullOrWhiteSpace(dest2x))
                DiscardIfLandscape(dest2x);
            // Callers log: the quality check copies into temporary files that
            // are compared and thrown away, which is not an import.
            return copied && (IsPortraitCover(dest) || IsPortraitCover(dest2x));
        }
        catch (Exception ex)
        {
            AppLog.Debug($"Local Steam library cache fail for {appId}: {ex.Message}");
            return false;
        }
    }

    private static int SteamLibraryCachePosterRank(string fileName)
    {
        if (fileName.Equals("library_600x900_2x.jpg", StringComparison.OrdinalIgnoreCase)) return 5;
        if (fileName.Equals("library_capsule_2x.jpg", StringComparison.OrdinalIgnoreCase)) return 4;
        if (fileName.Equals("library_600x900.jpg", StringComparison.OrdinalIgnoreCase)) return 3;
        if (fileName.Equals("library_capsule.jpg", StringComparison.OrdinalIgnoreCase)) return 2;
        if (fileName.Contains("library_hero", StringComparison.OrdinalIgnoreCase) ||
            fileName.Contains("header", StringComparison.OrdinalIgnoreCase) ||
            fileName.Contains("icon", StringComparison.OrdinalIgnoreCase) ||
            fileName.Contains("logo", StringComparison.OrdinalIgnoreCase))
            return 0;
        if (fileName.Contains("library_600x900", StringComparison.OrdinalIgnoreCase)) return 3;
        if (fileName.Contains("library_capsule", StringComparison.OrdinalIgnoreCase)) return 1;
        return 0;
    }

    /// Newer Steam librarycache folders only keep a hashed .jpg plus header.
    /// If that hashed file is already a portrait poster, use it offline.
    private static bool TryImportHashedSteamPortrait(string root, string dest)
    {
        try
        {
            string? best = null;
            long bestLen = 0;
            foreach (var path in Directory.EnumerateFiles(root, "*.jpg", SearchOption.AllDirectories))
            {
                var name = Path.GetFileName(path);
                if (SteamLibraryCachePosterRank(name) != 0) continue;
                if (name.Contains("header", StringComparison.OrdinalIgnoreCase) ||
                    name.Contains("library_hero", StringComparison.OrdinalIgnoreCase) ||
                    name.Contains("icon", StringComparison.OrdinalIgnoreCase) ||
                    name.Contains("logo", StringComparison.OrdinalIgnoreCase))
                    continue;
                var info = new FileInfo(path);
                if (info.Length < MinCoverBytes || !IsPortraitCover(path) || IsBannerFillPortrait(path)) continue;
                if (info.Length > bestLen)
                {
                    best = path;
                    bestLen = info.Length;
                }
            }
            if (best is null) return false;
            Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
            CopyImage(best, dest);
            if (!IsPortraitCover(dest))
            {
                DiscardIfLandscape(dest);
                return false;
            }
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// Steam client already caches official library_capsule art locally — use it
    /// when the network path is blocked and classic CDN 404s.
    private static bool TryCopyLocalSteamLibraryCapsule(string appId, string dest2x, string dest) =>
        TryImportSteamLibraryCachePoster(appId, dest2x, dest);

    internal static readonly System.Threading.AsyncLocal<string?> SteamRootOverride = new();

    private static string? TryFindSteamInstallPath()
    {
        if (SteamRootOverride.Value is { } root) return root;
        try
        {
            using var cu = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(@"Software\Valve\Steam");
            var path = cu?.GetValue("SteamPath") as string;
            if (!string.IsNullOrWhiteSpace(path) && Directory.Exists(path))
                return path.Replace('/', Path.DirectorySeparatorChar);
        }
        catch { /* */ }
        try
        {
            using var lm = Microsoft.Win32.Registry.LocalMachine.OpenSubKey(@"SOFTWARE\WOW6432Node\Valve\Steam");
            var path = lm?.GetValue("InstallPath") as string;
            if (!string.IsNullOrWhiteSpace(path) && Directory.Exists(path))
                return path;
        }
        catch { /* */ }
        foreach (var candidate in new[]
                 {
                     Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "Steam"),
                     Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Steam"),
                 })
        {
            if (Directory.Exists(candidate)) return candidate;
        }
        return null;
    }

    /// Resolve Steam app id for cover art: seed map → community SearchApps → storesearch.
    private static async Task<string?> ResolveSteamAppIdByTitleAsync(
        HttpClient http,
        GameEntry g,
        CancellationToken cancellationToken)
    {
        var keys = TitleLookupKeys(g.Title);
        if (keys.Length == 0) return null;
        if (TitleSteamMap.Find(g, keys) is { } known) return known;
        if (TitleSteamMap.Suppressed(keys, DateTimeOffset.UtcNow)) return null;

        try
        {
            var searchTitle = CleanSearchTitle(g.Title);
            if (string.IsNullOrWhiteSpace(searchTitle)) return null;
            var acceptScore = AcceptSteamTitleScore(searchTitle);
            var scoreKey = keys[^1];

            // SearchApps is more reliable than storesearch. Only try a shorter query when it differs.
            var (best, score) = await SearchSteamTitlesAsync(http, searchTitle, scoreKey, false, cancellationToken).ConfigureAwait(false);
            if (score < acceptScore)
                (best, score) = await SearchSteamTitlesAsync(http, searchTitle, scoreKey, true, cancellationToken).ConfigureAwait(false);
            if (score < acceptScore)
            {
                var words = searchTitle.Split(' ', StringSplitOptions.RemoveEmptyEntries);
                if (words.Length > 3)
                    (best, score) = await SearchSteamTitlesAsync(http, string.Join(' ', words, 0, 3), scoreKey, false, cancellationToken).ConfigureAwait(false);
            }

            if (best is null || score < acceptScore ||
                !await SteamPosterExistsAsync(http, best, cancellationToken).ConfigureAwait(false))
            {
                if (CoverNetworkWatch.Current.Value is not { Failed: true })
                    TitleSteamMap.RememberMiss(keys[0], DateTimeOffset.UtcNow);
                return null;
            }

            TitleSteamMap.Bind(g, best, keys);
            return best;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            AppLog.Debug("Steam title search fail: " + ex.Message);
            return null;
        }
    }

    private static readonly string[] EditionLabels =
    [
        " - Deluxe Edition", " Deluxe Edition", " - Ultimate Edition", " Ultimate Edition",
        " - Gold Edition", " Gold Edition",
        " - Game of the Year Edition", " Game of the Year Edition", " Game of the Year", " GOTY",
        " - Standard Edition", " Standard Edition", " (Epic)", " (Steam)", " (GOG)",
        " - Director's Cut", " Director's Cut", " Complete Edition", " Definitive Edition",
        " Remastered", " Enhanced Edition", " Anniversary Edition",
        " - Premium Edition", " Premium Edition",
        " - Windows Edition", " Windows Edition",
        " - Legendary Edition", " Legendary Edition",
    ];

    internal static string CleanSearchTitle(string title)
    {
        if (title.AsSpan().ContainsAny('™', '®', '©'))
            title = title.Replace("™", "", StringComparison.Ordinal)
                .Replace("®", "", StringComparison.Ordinal)
                .Replace("©", "", StringComparison.Ordinal);
        var searchTitle = SplitCamelTitle(title);
        foreach (var junk in EditionLabels)
        {
            var idx = searchTitle.IndexOf(junk, StringComparison.OrdinalIgnoreCase);
            if (idx > 0) searchTitle = searchTitle[..idx].Trim();
        }
        if (!searchTitle.Contains("  ", StringComparison.Ordinal)) return searchTitle.Trim(' ');
        return string.Join(' ', searchTitle.Split(' ', StringSplitOptions.RemoveEmptyEntries));
    }

    /// Xbox / camel folder names: ForzaHorizon5 → Forza Horizon 5, HaloInfinite → Halo Infinite.
    /// Splits lower→Upper and letter↔digit.
    internal static string SplitCamelTitle(string title)
    {
        if (string.IsNullOrEmpty(title)) return title;
        var spaces = 0;
        for (var i = 1; i < title.Length; i++)
            if (NeedsSpace(title[i - 1], title[i])) spaces++;
        if (spaces == 0) return title;
        return string.Create(title.Length + spaces, title, static (dest, text) =>
        {
            var index = 0;
            dest[index++] = text[0];
            for (var i = 1; i < text.Length; i++)
            {
                if (NeedsSpace(text[i - 1], text[i])) dest[index++] = ' ';
                dest[index++] = text[i];
            }
        });

        static bool NeedsSpace(char prev, char next) =>
            (char.IsUpper(next) && char.IsLower(prev)) ||
            (char.IsLetter(prev) && char.IsDigit(next)) ||
            (char.IsDigit(prev) && char.IsLetter(next));
    }

    /// <summary>Steam title map accept score: 82 for 2+ token titles, 90 for short names.</summary>
    internal static int AcceptSteamTitleScore(string searchTitle)
    {
        var tokens = searchTitle.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        return tokens.Length >= 2 ? 82 : 90;
    }

    private static async Task<(string? Id, int Score)> SearchSteamTitlesAsync(
        HttpClient http,
        string term,
        string titleNorm,
        bool store,
        CancellationToken cancellationToken)
    {
        (string? Id, int Score) best = (null, -1);
        try
        {
            var q = Uri.EscapeDataString(term.Trim());
            var url = store
                ? $"https://store.steampowered.com/api/storesearch/?term={q}&l=english&cc=US"
                : $"https://steamcommunity.com/actions/SearchApps/{q}";
            using var doc = await SteamArtworkJsonAsync(http, url, cancellationToken).ConfigureAwait(false);
            if (doc is null) return best;
            var items = store ? doc.RootElement.GetProperty("items") : doc.RootElement;
            foreach (var item in items.EnumerateArray())
            {
                if (store && item.TryGetProperty("type", out var type) &&
                    !string.Equals(type.GetString(), "app", StringComparison.OrdinalIgnoreCase))
                    continue;
                if (!item.TryGetProperty(store ? "id" : "appid", out var idEl)) continue;
                var id = idEl.ValueKind == JsonValueKind.Number ? idEl.GetInt32().ToString() : idEl.GetString();
                if (!IsUsableAppId(id) || !item.TryGetProperty("name", out var nameEl) ||
                    nameEl.GetString() is not { Length: > 0 } name || IsJunkStoreName(name, term)) continue;
                var score = ScoreTitleMatch(titleNorm, NormalizeTitleKey(name));
                if (score > best.Score) best = (id, score);
            }
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception ex)
        {
            CoverNetworkWatch.Current.Value?.Mark();
            AppLog.Debug($"Steam {(store ? "storesearch" : "SearchApps")} failed: {ex.GetType().Name}");
        }
        return best;
    }

    private static readonly HashSet<string> JunkStoreWords = new(StringComparer.Ordinal)
    {
        "soundtrack", "ost", "dlc", "server", "dedicated", "demo", "trailer", "playtest", "sdk", "tool",
    };

    /// A store search result that is not the game itself: it has a junk word as a whole word (plural too) that the title being
    /// looked up does not have. The Worker's isJunkName (cloud/covers/src/match.js) splits words the same way and both test
    /// files hold the same table: "Observer: System Redux", "Democracy 4", "DLC Quest" and "Tools Up!" are games; "Hades
    /// Soundtrack" and "Hades Demos" are not Hades.
    internal static bool IsJunkStoreName(string name, string wantedTitle)
    {
        var wanted = StoreNameWords(wantedTitle).Select(JunkBase).Where(b => b is not null).ToHashSet(StringComparer.Ordinal);
        return StoreNameWords(name).Select(JunkBase).Any(b => b is not null && !wanted.Contains(b));
    }

    /// <summary>Lower case, apostrophes dropped, anything that is not a letter or digit splits (match.js junkWords).</summary>
    private static IEnumerable<string> StoreNameWords(string? text) =>
        System.Text.RegularExpressions.Regex.Split((text ?? "").ToLowerInvariant().Replace("'", "").Replace("\u2019", ""), @"[^\p{L}\p{N}]+")
            .Where(word => word.Length > 0);

    private static string? JunkBase(string word) =>
        JunkStoreWords.Contains(word) ? word
        : word.EndsWith('s') && JunkStoreWords.Contains(word[..^1]) ? word[..^1]
        : null;

    private static async Task<bool> SteamPosterExistsAsync(
        HttpClient http,
        string appId,
        CancellationToken cancellationToken)
    {
        var destination = Path.Combine(CacheRoot, appId + ".jpg");
        if (await TryDownloadAnyAsync(http, [SteamPortraitCdnUrl(appId)], destination, cancellationToken, portraitOnly: true)
                .ConfigureAwait(false)) return true;
        var urls = await ResolveSteamLibraryCapsuleUrlsAsync(http, appId, cancellationToken).ConfigureAwait(false);
        return await TryDownloadAnyAsync(http, urls.Distinct(StringComparer.Ordinal),
            Path.Combine(CacheRoot, appId + "_2x.jpg"), cancellationToken, portraitOnly: true).ConfigureAwait(false);
    }

    internal static int ScoreTitleMatch(string want, string got)
    {
        if (string.IsNullOrEmpty(want) || string.IsNullOrEmpty(got)) return 0;
        if (want == got) return 100;
        var compactWant = want.Replace(" ", "", StringComparison.Ordinal);
        var compactGot = got.Replace(" ", "", StringComparison.Ordinal);
        if (compactWant.Length >= 8 && compactWant == compactGot) return 100;
        // An edition of the same game ("Origins" → "Origins Gold Edition") scores high; a sequel or an expansion
        // ("Dying Light" → "Dying Light 2") does not, so only edition words may follow the shorter title.
        var minLen = Math.Min(want.Length, got.Length);
        if (minLen >= 10 && (EditionTail(got, want) || EditionTail(want, got)))
            return 92;
        // Substring-only matches are weak (short titles collide) — never persist these.
        if (got.Contains(want, StringComparison.Ordinal) || want.Contains(got, StringComparison.Ordinal))
            return 50;
        // Token overlap
        var wa = want.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var ga = got.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        if (wa.Length == 0 || ga.Length == 0) return 0;
        var hit = wa.Count(t => ga.Contains(t));
        return (int)(100.0 * hit / Math.Max(wa.Length, ga.Length));
    }

    private static readonly HashSet<string> EditionWords = new(StringComparer.Ordinal)
    {
        "edition", "gold", "deluxe", "goty", "game", "of", "the", "year", "complete", "definitive", "remastered",
        "remaster", "enhanced", "anniversary", "ultimate", "standard", "premium", "collection", "directors", "cut",
        "legendary", "windows", "steam", "gog", "epic",
    };

    /// <summary><paramref name="shorter"/> is the whole of <paramref name="longer"/> plus only edition words.</summary>
    private static bool EditionTail(string longer, string shorter) =>
        longer.Length > shorter.Length + 1 &&
        longer.StartsWith(shorter, StringComparison.Ordinal) &&
        longer[shorter.Length] == ' ' &&
        longer[(shorter.Length + 1)..].Split(' ').All(EditionWords.Contains);

    private static async Task<bool> TryDownloadAnyAsync(
        HttpClient http,
        IEnumerable<string> urls,
        string dest,
        CancellationToken cancellationToken = default,
        bool portraitOnly = false)
    {
        foreach (var url in urls)
        {
            try
            {
                if (await DownloadValidatedImageAsync(
                        http,
                        url,
                        dest,
                        MinCoverBytes,
                        8 * 1024 * 1024,
                        cancellationToken,
                        portraitOnly)
                    .ConfigureAwait(false))
                    return true;
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
            {
                throw;
            }
            catch (Exception ex)
            {
                AppLog.Debug($"Cover fetch fail {ArtworkLogLabel(url)}: {ex.Message}");
            }
        }
        return false;
    }

    private static readonly ConcurrentDictionary<string, string> CollisionSafeIdCache = new(StringComparer.Ordinal);

    internal static string CollisionSafeCacheId(string id)
    {
        if (CollisionSafeIdCache.TryGetValue(id, out var cached))
            return cached;
        var readable = LegacySanitizeId(id);
        if (readable.Length > 48) readable = readable[..48];
        if (readable.Length == 0) readable = "item";
        Span<byte> hashBytes = stackalloc byte[32];
        var utf8Len = Encoding.UTF8.GetByteCount(id);
        byte[]? rented = null;
        Span<byte> utf8 = utf8Len <= 256
            ? stackalloc byte[utf8Len]
            : (rented = System.Buffers.ArrayPool<byte>.Shared.Rent(utf8Len)).AsSpan(0, utf8Len);
        try
        {
            Encoding.UTF8.GetBytes(id, utf8);
            SHA256.HashData(utf8, hashBytes);
        }
        finally
        {
            if (rented is not null) System.Buffers.ArrayPool<byte>.Shared.Return(rented);
        }
        var hex = Convert.ToHexStringLower(hashBytes[..8]);
        var result = string.Concat(readable, "_", hex);
        if (CollisionSafeIdCache.Count < 20_000)
            CollisionSafeIdCache.TryAdd(id, result);
        return result;
    }

    private static string SanitizeId(string id) => CollisionSafeCacheId(id);

    private static IEnumerable<string> CacheIdentityCandidates(string id)
    {
        var current = CollisionSafeCacheId(id);
        yield return current;
        var legacy = LegacySanitizeId(id);
        if (!legacy.Equals(current, StringComparison.OrdinalIgnoreCase))
            yield return legacy;
    }

    private static string ArtworkLogLabel(string value)
    {
        if (!Uri.TryCreate(value, UriKind.Absolute, out var uri)) return "invalid-uri";
        return uri.IdnHost + uri.AbsolutePath;
    }

    internal static string LegacySanitizeId(string id) =>
        string.Create(id.Length, id, static (dst, src) =>
        {
            for (var i = 0; i < src.Length; i++)
                dst[i] = char.IsLetterOrDigit(src[i]) ? src[i] : '_';
        });

    private static string? CoverSourceFor(GameEntry g, string? coverUrl = null)
    {
        if (GameIconArt.IsCacheUrl(coverUrl) || GameIconArt.IsCacheFileName(Path.GetFileName(coverUrl)))
            return "icon";
        if (SteamAppId(g) is not null || MappedSteamAppId(g) is not null)
            return "steam";
        return g.Store switch
        {
            StoreKind.Steam => "steam",
            StoreKind.Epic => "epic",
            StoreKind.Gog => "gog",
            StoreKind.Riot => "riot",
            StoreKind.Local => "local",
            _ => g.CoverSource,
        };
    }

    private static GameEntry CloneWithCover(
        GameEntry g,
        string? coverUrl,
        string? coverSource) => new()
    {
        Id = g.Id,
        Title = g.Title,
        Store = g.Store,
        Installed = g.Installed,
        Owned = g.Owned,
        FamilyShared = g.FamilyShared,
        SharedBy = g.SharedBy,
        EntitlementState = g.EntitlementState,
        UpdateAvailable = g.UpdateAvailable,
        CanInstall = g.CanInstall,
        Path = g.Path,
        CoverUrl = coverUrl,
        CoverSource = coverSource,
        ArtRevision = g.ArtRevision,
        PlaytimeMinutes = g.PlaytimeMinutes,
        PlaytimeKind = g.PlaytimeKind,
        PlaytimeSeedMinutes = g.PlaytimeSeedMinutes,
        SizeBytes = g.SizeBytes,
        Status = g.Status,
        Deps = g.Deps,
        LaunchNote = g.LaunchNote,
        LaunchTarget = g.LaunchTarget,
        ParentAppId = g.ParentAppId,
        Includes = g.Includes,
        SteamAppType = g.SteamAppType,
        LastPlayedUtc = g.LastPlayedUtc,
        CanonicalTitleKey = g.CanonicalTitleKey,
        SelectedVariantId = g.SelectedVariantId,
        Variants = g.Variants,
    };
}
