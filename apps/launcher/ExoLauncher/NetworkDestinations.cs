namespace ExoLauncher;

/// <summary>
/// Every host Exo's native code sends a request to, each mapped to the row of
/// PRIVACY.md's "Other network requests" table that tells users about it.
/// ExoLauncher.Tests/NetworkDestinationsTests checks three things: every row
/// named here exists in the table, every table row is named here, and every
/// https:// host written in the host's source is either listed here or
/// explicitly classed there as not contacted by native code.
///
/// A new request: list its host here with its PRIVACY.md row (add the row
/// first if none fits), and build its client with <see cref="ExoHttp.Create"/>.
///
/// Out of scope: pages hosted in WebView2 (Spotify's, YouTube Music's and
/// Apple Music's web players, store and Google/Apple sign-in pages) and the
/// pictures Exo's own page loads; those requests are the page's, under the
/// service's own privacy policy, and PRIVACY.md describes them per service.
/// Loopback (the Riot Client's local API) never leaves the PC and is not listed.
/// </summary>
internal static class NetworkDestinations
{
    /// <param name="Host">An exact host, or "*.example.com" for example.com and any subdomain.</param>
    /// <param name="PrivacyRow">The Destination cell of the PRIVACY.md row, verbatim.</param>
    internal sealed record Destination(string Host, string PrivacyRow);

    internal const string UpdateAddress = "Exo's update address (updates.getexo.app, on Exo's Cloudflare account)";
    internal const string ToolReleases = "Store tools: Legendary, gogdl and Nile, from Exo's cache (updates.getexo.app, on Exo's Cloudflare account)";
    internal const string StoreTools = "Epic, GOG, Amazon (through Legendary, gogdl, Nile)";
    internal const string EpicServices = "Epic account and library services";
    internal const string EpicDownloads = "Epic's download hosts (the manifest list from launcher-public-service-prod06.ol.epicgames.com, and the CDN hosts it names)";
    internal const string LegendaryApi = "Legendary's optional content lists (api.legendary.gl)";
    internal const string Gog = "GOG (gameplay.gog.com, api.gog.com, gamesdb.gog.com, galaxy-library.gog.com)";
    internal const string SteamAccount = "Steam sign-in and your account's library (api.steampowered.com)";
    internal const string SteamProfile = "Steam public game list (steamcommunity.com)";
    internal const string CoverArt = "Cover art: Steam CDN and Steam store search, Epic store catalog, GOG, Microsoft Store catalog, and the image servers a store's own data points to";
    internal const string CoverCache = "Exo's cover cache (covers.getexo.app, on Exo's Cloudflare account): a game's title and Steam or GOG id, asked for its portrait when Exo has none";
    internal const string Upscalers = "Vendor upscaler files (NVIDIA DLSS, AMD FidelityFX SDK and Intel XeSS, at compiled-in pinned versions only), from the vendors' own GitHub repositories (raw.githubusercontent.com) and Exo's cache (updates.getexo.app, on Exo's Cloudflare account) as a byte-identical mirror when upstream fails";
    internal const string DiscordLink = "Discord link and top bar (discord.com, cdn.discordapp.com)";
    internal const string MusicArtwork = "Music artwork (Spotify, YouTube Music and Apple Music image servers)";
    internal const string CrashReports = "Crash, freeze and error reports (reports.getexo.app, on Exo's Cloudflare account)";
    internal const string AppTelemetry = "App telemetry (reports.getexo.app, on Exo's Cloudflare account)";
    internal const string UserReports = "Report a problem (reports.getexo.app, on Exo's Cloudflare account)";
    internal const string SteamAchievementStats = "Steam's global achievement percentages (api.steampowered.com)";
    internal const string SpotifyShareLinks = "Spotify share links (spotify.link, spotify.app.link)";
    internal const string LrcLib = "Synced lyrics (LRCLIB, lrclib.net)";
    internal const string EpicGiveaways = "Epic's free games list (store-site-backend-static.ak.epicgames.com)";
    internal const string AppleWeather = "Apple Weather (weatherkit.apple.com)";
    internal const string AppleMaps = "Apple Maps (maps-api.apple.com)";
    internal const string AppleWeatherToken = "Exo's Apple Weather token address (covers.getexo.app/v1/apple-weather/token)";
    internal const string AppleMapsToken = "Exo's Apple Maps token address (covers.getexo.app/v1/apple-maps/token)";
    internal const string AppleMusicApi = "Apple Music (api.music.apple.com) and Exo's Apple Music token address (covers.getexo.app, on Exo's Cloudflare account)";
    internal const string Installers = "Game runtimes and app installers: Microsoft (Visual C++, DirectX, .NET and its release list, XNA, WebView2; GameInput from NuGet's `globalcdn.nuget.org`), Creative (OpenAL, `openal.org`), NVIDIA (PhysX, `us.download.nvidia.com`)";
    internal const string EpicNewLauncher = "Epic's new launcher (Epic Games: launcher-public-service-prod06.ol.epicgames.com and content-download-egs.distro.on.epicgames.com)";
    internal const string GameDetails = "Game details: Steam store (store.steampowered.com, api.steampowered.com), Epic (store-content.ak.epicgames.com), GOG (api.gog.com), Microsoft Store (displaycatalog.mp.microsoft.com) and FreeToGame (www.freetogame.com)";

    internal static readonly Destination[] Hosts =
    [
        // AppUpdateService: Exo's update address (cloud/updates); it sends a release's files from Exo's own copy on Cloudflare.
        new("updates.getexo.app", UpdateAddress),
        // CrashReport: only when the player turned crash reports on (Settings > About > Privacy); cloud/reports.
        new("reports.getexo.app", CrashReports),
        // Telemetry: only when the player turned usage data on (Settings > About > Privacy; Telemetry.cs).
        new("reports.getexo.app", AppTelemetry),
        // UserReport: Settings > About > Report a problem, only on Send; cloud/reports stores it.
        new("reports.getexo.app", UserReports),

        // VerifiedGitHubReleaseDownloader: pinned tool assets (Legendary, gogdl, Nile), read from Exo's cache.
        new("updates.getexo.app", ToolReleases),
        new("raw.githubusercontent.com", Upscalers),
        new("updates.getexo.app", Upscalers),

        // EpicPlaytime: the playtime endpoint.
        new("library-service.live.use1a.on.epicgames.com", EpicServices),
        // LegendaryCli: Epic's own sign-in page and the authorization-code redirect it returns to.
        new("www.epicgames.com", EpicServices),

        // EpicNewLauncherInstaller: Epic's new launcher's installer, for the Game clients card's Fix and for Settings > Epic >
        // Switch to Epic's new launcher (the link sends the download on to Epic's download host).
        new("launcher-public-service-prod06.ol.epicgames.com", EpicNewLauncher),
        new("content-download-egs.distro.on.epicgames.com", EpicNewLauncher),

        // EpicCdn: a game's manifest list (Legendary's own request before every install), then a 256 KB timing probe of that
        // manifest on each CDN host it names, so Legendary downloads from the fastest. Only these hosts are probed.
        new("launcher-public-service-prod06.ol.epicgames.com", EpicDownloads),
        new("epicgames-download1.akamaized.net", EpicDownloads),
        new("*.epicgamescdn.com", EpicDownloads),
        new("download.epicgames.com", EpicDownloads),
        new("fastly-download.epicgames.com", EpicDownloads),
        new("egdownload.fastly-edge.com", EpicDownloads),

        // WebHostBridge.Properties: an installed Epic game's optional content (selective download) list.
        new("api.legendary.gl", LegendaryApi),

        // GogGameplayAchievementProvider, GogOwnedLibraryService.
        new("gameplay.gog.com", Gog),
        new("api.gog.com", Gog),
        new("gamesdb.gog.com", Gog),
        // GogOwnedLibraryService: the owned-games list, with the account's user id in the address and its token.
        new("galaxy-library.gog.com", Gog),



        new("store.steampowered.com", GameDetails),
        new("api.steampowered.com", GameDetails),
        new("api.gog.com", GameDetails),
        new("displaycatalog.mp.microsoft.com", GameDetails),
        new("store-content.ak.epicgames.com", GameDetails),
        new("www.freetogame.com", GameDetails),
        new("store-site-backend-static.ak.epicgames.com", EpicGiveaways),

        // CoverArtService, EpicCatalogArt, MicrosoftStoreArt, SteamOwnershipCatalog.
        new("*.steamstatic.com", CoverArt),
        new("steamcdn-a.akamaihd.net", CoverArt),
        new("store.steampowered.com", CoverArt),
        new("steamcommunity.com", CoverArt),
        // SteamCommunityGames: the account's own public game list, only with its SteamID64 and a public profile.
        new("steamcommunity.com", SteamProfile),
        new("api.steampowered.com", CoverArt),
        // SteamWebApi (Services/SteamSignIn): Exo's own Steam sign-in, then the account's games, Steam Family and achievements with its token.
        new("api.steampowered.com", SteamAccount),
        // AchievementWatch: a game's global unlock percentages, by app id, when its watch starts.
        new("api.steampowered.com", SteamAchievementStats),
        new("*.epicgames.com", CoverArt),
        new("*.unrealengine.com", CoverArt),
        new("api.gog.com", CoverArt),
        // CoverCacheClient: Exo's shared cover cache (cloud/covers) gets the game's title and store id, and answers with an art URL.
        new("covers.getexo.app", CoverCache),
        new("images.gog.com", CoverArt),
        new("*.gog-statics.com", CoverArt),
        new("displaycatalog.mp.microsoft.com", CoverArt),
        new("store-images.s-microsoft.com", CoverArt),
        new("images-eds-ssl.xboxlive.com", CoverArt),
        new("*.riotgames.com", CoverArt),
        new("*.riotcdn.net", CoverArt), // Riot theme manifests and art
        new("*.playvalorant.com", CoverArt),
        new("*.leagueoflegends.com", CoverArt),
        new("*.ubisoft.com", CoverArt),
        new("*.ubi.com", CoverArt),
        new("*.ea.com", CoverArt),
        new("*.origin.com", CoverArt),
        new("*.blizzard.com", CoverArt),
        new("*.battle.net", CoverArt),
        new("discord.com", DiscordLink),
        new("cdn.discordapp.com", DiscordLink),
        // MediaSessionService: the playing song's cover from a web player, for the mini player.
        new("*.googleusercontent.com", MusicArtwork),
        new("*.ggpht.com", MusicArtwork),
        new("*.ytimg.com", MusicArtwork),
        new("*.scdn.co", MusicArtwork),
        new("*.spotifycdn.com", MusicArtwork),
        new("open.spotify.com", MusicArtwork), // a Spotify song's cover from its public oEmbed, when the player names none
        new("*.mzstatic.com", MusicArtwork),
        // SpotifyLinks: a short link's redirect, read from its Location header (the page it names is never fetched).
        new("spotify.link", SpotifyShareLinks),
        new("spotify.app.link", SpotifyShareLinks),
        new("spotify-alternate.app.link", SpotifyShareLinks),
        // SyncedLyrics: the playing YouTube Music song's timed lyrics, when its Lyrics panel opens.
        new("lrclib.net", LrcLib),

        new("weatherkit.apple.com", AppleWeather),
        new("maps-api.apple.com", AppleMaps),
        new("covers.getexo.app", AppleWeatherToken),
        new("covers.getexo.app", AppleMapsToken),
        new("api.music.apple.com", AppleMusicApi),
        new("covers.getexo.app", AppleMusicApi),



        // DependencyService: a game's missing runtimes, after Exo asks, and their download redirects; .NET's release list
        // (builds.dotnet.microsoft.com) when one is needed.
        new("aka.ms", Installers),
        new("*.microsoft.com", Installers),
        new("globalcdn.nuget.org", Installers),
        new("openal.org", Installers),
        new("us.download.nvidia.com", Installers),

    ];

    /// <summary>
    /// Rows whose requests Exo's own code does not make: the store tools and
    /// The store tools are separate programs, and the Steam row says nothing is sent.
    /// </summary>
    internal static readonly string[] RowsWithoutNativeHosts = [StoreTools];

    internal static bool Covers(string pattern, string host) =>
        pattern.StartsWith("*.", StringComparison.Ordinal)
            ? host.Equals(pattern[2..], StringComparison.OrdinalIgnoreCase) ||
              host.EndsWith(pattern[1..], StringComparison.OrdinalIgnoreCase)
            : host.Equals(pattern, StringComparison.OrdinalIgnoreCase);

    internal static bool IsListed(string host) => Hosts.Any(destination => Covers(destination.Host, host));
}
