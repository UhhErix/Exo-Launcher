using System.Net.Http.Headers;
using System.Security.Cryptography;
using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal sealed class GameDetailsService : IDisposable
{
    private static readonly TimeSpan StaticTtl = TimeSpan.FromDays(21);
    private static readonly TimeSpan NewsTtl = TimeSpan.FromHours(6);
    private static readonly TimeSpan RetryAfterFailure = TimeSpan.FromHours(1);
    private static readonly TimeSpan MinSpacing = TimeSpan.FromMilliseconds(300);
    private static readonly TimeSpan RequestTimeout = TimeSpan.FromSeconds(8);
    private const int MaxCacheFiles = 512;
    private const int MaxBodyBytes = 2 * 1024 * 1024;

    private static readonly JsonSerializerOptions DiskJson = new(JsonSerializerDefaults.Web);

    private readonly string _cacheDir;
    private readonly string _dataDir;
    private readonly Func<string, CancellationToken, Task<string?>> _fetch;
    private readonly Func<DateTimeOffset> _clock;
    private readonly Func<bool> _networkAllowed;
    private readonly SemaphoreSlim _fetchGate = new(1, 1);
    private readonly object _gate = new();
    private readonly Dictionary<object, string> _readers = new(ReferenceEqualityComparer.Instance);
    private readonly Dictionary<string, CancellationTokenSource> _inflight = new(StringComparer.OrdinalIgnoreCase);
    private DateTimeOffset _lastRequestUtc = DateTimeOffset.MinValue;
    private DateTimeOffset _freeGamesRefreshAt;
    private Dictionary<string, GameDetailsRecord?> _freeGames = new(StringComparer.Ordinal);
    private bool _disposed;

    internal event Action<GameDetailsRecord>? Refreshed;

    internal GameDetailsService(
        string cacheDir,
        Func<string, CancellationToken, Task<string?>>? fetch = null,
        Func<DateTimeOffset>? clock = null,
        Func<bool>? networkAllowed = null,
        string? dataDir = null)
    {
        _cacheDir = cacheDir;
        _dataDir = dataDir ?? Directory.GetParent(cacheDir)?.FullName ?? cacheDir;
        _fetch = fetch ?? DefaultFetchAsync;
        _clock = clock ?? (() => DateTimeOffset.UtcNow);
        _networkAllowed = networkAllowed ?? (() => true);
    }

    private static readonly Lazy<HttpClient> SharedHttp = new(() =>
    {
        var http = ExoHttp.Create(RequestTimeout, new SocketsHttpHandler
        {
            AllowAutoRedirect = false,
            AutomaticDecompression = System.Net.DecompressionMethods.All,
            PooledConnectionLifetime = TimeSpan.FromMinutes(15),
        });
        http.DefaultRequestHeaders.UserAgent.ParseAdd("ExoLauncher/1.0");
        http.DefaultRequestHeaders.Accept.Add(new MediaTypeWithQualityHeaderValue("application/json"));
        return http;
    });

    private static async Task<string?> DefaultFetchAsync(string url, CancellationToken cancellationToken)
    {
        var http = SharedHttp.Value;
        for (var attempt = 0; attempt < 2; attempt++)
        {
            cancellationToken.ThrowIfCancellationRequested();
            try
            {
                using var response = await http.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, cancellationToken).ConfigureAwait(false);
                if ((int)response.StatusCode == 429 || (int)response.StatusCode >= 500)
                {
                    if (attempt == 1) return null;
                    var wait = response.Headers.RetryAfter?.Delta ?? TimeSpan.FromSeconds(1);
                    if (wait > TimeSpan.FromSeconds(5)) wait = TimeSpan.FromSeconds(5);
                    if (wait < TimeSpan.FromMilliseconds(250)) wait = TimeSpan.FromMilliseconds(250);
                    await Task.Delay(wait, cancellationToken).ConfigureAwait(false);
                    continue;
                }
                if (!response.IsSuccessStatusCode) return null;
                return await ExoHttp.ReadBodyLimitedAsync(response.Content, MaxBodyBytes, cancellationToken).ConfigureAwait(false);
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested) { throw; }
            catch (Exception ex) when (ex is HttpRequestException or TaskCanceledException)
            {
                if (attempt == 1) return null;
                await Task.Delay(TimeSpan.FromSeconds(1), cancellationToken).ConfigureAwait(false);
            }
        }
        return null;
    }

    private string CachePathFor(string gameId)
    {
        var slug = string.Concat(gameId.ToLowerInvariant().Select(c =>
            char.IsLetterOrDigit(c) || c is '.' or '-' or '_' ? c.ToString() : "-")).Trim('-');
        if (slug.Length > 72) slug = slug[..72];
        var hash = Convert.ToHexString(SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(gameId)))[..8].ToLowerInvariant();
        return Path.Combine(_cacheDir, slug + "-" + hash + "-details.json");
    }

    private GameDetailsRecord LoadCached(string gameId)
    {
        try
        {
            var path = CachePathFor(gameId);
            if (new FileInfo(path) is { Exists: true, Length: > 0 and <= MaxBodyBytes })
            {
                var record = JsonSerializer.Deserialize<GameDetailsRecord>(File.ReadAllText(path), DiskJson);
                if (record is { Genres: not null, Tags: not null, Modes: not null, Screenshots: not null, News: not null } &&
                    string.Equals(record.Id, gameId, StringComparison.OrdinalIgnoreCase) && record.News.All(item => item is not null)) return record;
            }
        }
        catch {}
        return new GameDetailsRecord { Id = gameId };
    }

    private void SaveCached(GameDetailsRecord record)
    {
        try
        {
            Directory.CreateDirectory(_cacheDir);
            AtomicFile.WriteAllText(CachePathFor(record.Id), JsonSerializer.Serialize(record, DiskJson));
            EvictOverflow();
        }
        catch {}
    }

    private void EvictOverflow()
    {
        try
        {
            var files = Directory.GetFiles(_cacheDir, "*.json");
            if (files.Length <= MaxCacheFiles) return;
            foreach (var file in files
                .Select(f => (Path: f, Written: new FileInfo(f).LastWriteTimeUtc))
                .OrderBy(f => f.Written)
                .Take(files.Length - MaxCacheFiles))
            {
                try { DeletionGate.DeleteFile(file.Path); } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
            }
        }
        catch (IOException) { }
    }

    internal bool IsStaticStale(GameDetailsRecord record) =>
        record.FetchedAtUtc is null || _clock() - record.FetchedAtUtc.Value > StaticTtl;

    internal bool IsNewsStale(GameDetailsRecord record) =>
        SteamAppIdOf(record) is not null &&
        (record.NewsFetchedAtUtc is null || _clock() - record.NewsFetchedAtUtc.Value > NewsTtl);

    private bool FailedRecently(GameDetailsRecord record) =>
        record.AttemptedAtUtc is { } at && _clock() - at < RetryAfterFailure &&
        (record.FetchedAtUtc is null || at > record.FetchedAtUtc.Value) &&
        (record.NewsFetchedAtUtc is null || at > record.NewsFetchedAtUtc.Value);

    internal GameDetailsRecord Get(GameEntry game, IReadOnlyList<AchievementEntry> achievements, object? reader = null)
    {
        ObjectDisposedException.ThrowIf(_disposed, this);
        if (reader is null) SelectPage(this, game.Id);
        var record = LoadCached(game.Id);
        ApplyLocalFacts(record, game, achievements);
        var stale = IsStaticStale(record) || (game.Store == StoreKind.Steam && IsNewsStale(record));
        record.Stale = stale && record.FetchedAtUtc is not null;
        record.Pending = false;
        if (stale && !FailedRecently(record) && _networkAllowed() && StartRefresh(game, reader ?? this))
            record.Pending = true;
        return record;
    }

    internal void SelectPage(object reader, string? gameId)
    {
        lock (_gate)
        {
            if (_disposed) return;
            _readers.Remove(reader, out var previous);
            if (gameId is not null) _readers[reader] = gameId;
            if (previous is null || _readers.Values.Contains(previous, StringComparer.OrdinalIgnoreCase)) return;
            if (_inflight.Remove(previous, out var retired))
                _ = BackgroundGuard.Observe(retired.CancelAsync());
        }
    }

    private bool StartRefresh(GameEntry game, object reader)
    {
        CancellationTokenSource cts;
        lock (_gate)
        {
            if (_disposed || !_readers.TryGetValue(reader, out var expected) ||
                !string.Equals(expected, game.Id, StringComparison.OrdinalIgnoreCase)) return false;
            if (_inflight.ContainsKey(game.Id)) return true;
            cts = new CancellationTokenSource();
            _inflight[game.Id] = cts;
        }
        BackgroundGuard.QueueAsync(async () =>
        {
            try
            {
                var fresh = await RefreshMetadataAsync(game, cts.Token).ConfigureAwait(false);
                if (!cts.IsCancellationRequested) Refreshed?.Invoke(fresh);
            }
            catch (OperationCanceledException) when (cts.IsCancellationRequested) { }
            catch (Exception ex) { AppLog.Debug($"Game details refresh for {game.Id} failed: {ex.GetType().Name}"); }
            finally
            {
                lock (_gate)
                {
                    if (_inflight.TryGetValue(game.Id, out var held) && ReferenceEquals(held, cts))
                        _inflight.Remove(game.Id);
                }
                cts.Dispose();
            }
        });
        return true;
    }

    internal async Task<GameDetailsRecord> RefreshAsync(GameEntry game, IReadOnlyList<AchievementEntry> achievements, CancellationToken cancellationToken)
    {
        var record = await RefreshMetadataAsync(game, cancellationToken).ConfigureAwait(false);
        ApplyLocalFacts(record, game, achievements);
        return record;
    }

    private async Task<GameDetailsRecord> RefreshMetadataAsync(GameEntry game, CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        var record = LoadCached(game.Id);
        record.AttemptedAtUtc = _clock();
        ApplyLocalMetadata(record, game);
        var fetchedFacts = false;
        try
        {
            if (game.Store == StoreKind.Epic && EpicCatalogArt.ProductSlug(game.Title) is { Length: >= 2 } slug &&
                await FetchAsync($"https://store-content.ak.epicgames.com/api/en-US/content/products/{Uri.EscapeDataString(slug)}", cancellationToken).ConfigureAwait(false) is { } epicJson &&
                GameDetailsParsers.ParseEpicProduct(epicJson, game.Title) is { } epic)
            {
                MergeFetched(record, epic, overwriteNews: false);
                fetchedFacts = true;
            }
            if (CoverArtService.GogProductId(game) is { } gogId &&
                await FetchAsync($"https://api.gog.com/products/{gogId}?locale=en-US&expand=description", cancellationToken).ConfigureAwait(false) is { } gogJson &&
                GameDetailsParsers.ParseGogProduct(gogJson) is { } gog)
            {
                MergeFetched(record, gog, overwriteNews: false);
                fetchedFacts = true;
            }
            if (MicrosoftStoreArt.ProductIdFor(game) is { } msId &&
                await FetchAsync(MicrosoftStoreArt.CatalogUrl(msId), cancellationToken).ConfigureAwait(false) is { } msJson &&
                GameDetailsParsers.ParseMicrosoftCatalog(msJson, msId) is { } ms)
            {
                MergeFetched(record, ms, overwriteNews: false);
                fetchedFacts = true;
            }

            var steamAppId = SteamAppIdOf(game) ?? SteamAppIdOf(record);
            if (steamAppId is null && MissingStoreFacts(record) && !string.IsNullOrWhiteSpace(game.Title))
            {
                var searchUrl = $"https://store.steampowered.com/api/storesearch/?term={Uri.EscapeDataString(game.Title.Trim())}&l=english&cc=US";
                if (await FetchAsync(searchUrl, cancellationToken).ConfigureAwait(false) is { } searchJson)
                {
                    var candidates = GameDetailsParsers.ParseStoreSearch(searchJson);
                    if (GameDetailsParsers.TryConfidentSteamMatch(game.Title, candidates, out var matched))
                    {
                        steamAppId = matched;
                        record.SteamAppId = matched;
                    }
                }
            }

            if (steamAppId is not null)
            {
                record.SteamAppId = steamAppId;
                if (IsStaticStale(record) || NeedsStaticFacts(record))
                {
                    if (await FetchAsync($"https://store.steampowered.com/api/appdetails?appids={steamAppId}&l=english&cc=US", cancellationToken).ConfigureAwait(false) is { } detailsJson &&
                        GameDetailsParsers.ParseSteamAppDetails(detailsJson, steamAppId) is { } details)
                    {
                        if (game.Store == StoreKind.Steam) MergeFetched(record, details, overwriteNews: false);
                        else FillGaps(record, details);
                        fetchedFacts = true;
                    }
                    if (game.Store == StoreKind.Steam && await FetchAsync($"https://store.steampowered.com/appreviews/{steamAppId}?json=1&language=en&filter=all&purchase_type=all&num_per_page=0", cancellationToken).ConfigureAwait(false) is { } reviewsJson)
                    {
                        var (label, positive, total) = GameDetailsParsers.ParseSteamReviewsSummary(reviewsJson);
                        if (label is not null)
                        {
                            record.SteamReviewLabel = label;
                            record.SteamReviewPositive = positive;
                            record.SteamReviewTotal = total;
                            if (record.MetacriticScore is null)
                            {
                                record.RatingSource = "Steam reviews";
                                record.RatingSummary = total is { } t && t > 0
                                    ? $"{label} ({positive} of {total} reviews)"
                                    : label;
                            }
                        }
                    }
                }
                if (game.Store == StoreKind.Steam && IsNewsStale(record))
                {
                    if (await FetchAsync($"https://api.steampowered.com/ISteamNews/GetNewsForApp/v0002/?appid={steamAppId}&count=5&maxlength=300", cancellationToken).ConfigureAwait(false) is { } newsJson)
                    {
                        var news = GameDetailsParsers.ParseSteamNews(newsJson);
                        if (news.Count > 0 || record.News.Count == 0)
                        {
                            record.News = news;
                            record.NewsFetchedAtUtc = _clock();
                        }
                    }
                }
            }
            if (game.Store != StoreKind.Steam && MissingStoreFacts(record) &&
                await FreeGameAsync(game.Title, cancellationToken).ConfigureAwait(false) is { } free)
                fetchedFacts |= FillGaps(record, free);
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        cancellationToken.ThrowIfCancellationRequested();
        if (fetchedFacts) record.FetchedAtUtc = _clock();
        record.Stale = false;
        record.Pending = false;
        SaveCached(record);
        return record;
    }

    private static bool NeedsStaticFacts(GameDetailsRecord record) =>
        string.IsNullOrWhiteSpace(record.Description) || string.IsNullOrWhiteSpace(record.Developer);

    private async Task<GameDetailsRecord?> FreeGameAsync(string title, CancellationToken ct)
    {
        var key = CatalogHygiene.NormalizeTitleKey(title);
        if (key.Length < 3) return null;
        await _fetchGate.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (_clock() >= _freeGamesRefreshAt)
            {
                var payload = await FetchCoreAsync("https://www.freetogame.com/api/games?platform=pc", ct).ConfigureAwait(false);
                ct.ThrowIfCancellationRequested();
                var index = GameDetailsParsers.FreeGameIndex(payload);
                if (index.Count > 0) _freeGames = index;
                _freeGamesRefreshAt = _clock() + (index.Count > 0 ? TimeSpan.FromDays(1) : RetryAfterFailure);
            }
            return _freeGames.GetValueOrDefault(key);
        }
        finally { _fetchGate.Release(); }
    }

    private static bool MissingStoreFacts(GameDetailsRecord record) =>
        string.IsNullOrWhiteSpace(record.Description) || string.IsNullOrWhiteSpace(record.Developer) ||
        string.IsNullOrWhiteSpace(record.Publisher) || string.IsNullOrWhiteSpace(record.ReleaseDate) || record.Genres.Count == 0;

    private static bool FillGaps(GameDetailsRecord into, GameDetailsRecord fallback)
    {
        var changed = false;
        string? Fill(string? value, string? alternate)
        {
            if (!string.IsNullOrWhiteSpace(value) || string.IsNullOrWhiteSpace(alternate)) return value;
            changed = true;
            return alternate;
        }
        into.Description = Fill(into.Description, fallback.Description);
        into.Developer = Fill(into.Developer, fallback.Developer);
        into.Publisher = Fill(into.Publisher, fallback.Publisher);
        into.ReleaseDate = Fill(into.ReleaseDate, fallback.ReleaseDate);
        if (into.Genres.Count == 0 && fallback.Genres.Count > 0)
        {
            into.Genres = [.. fallback.Genres];
            changed = true;
        }
        if (changed && (string.IsNullOrWhiteSpace(into.Source) || fallback.Source == "FreeToGame"))
            into.Source = fallback.Source;
        return changed;
    }

    private static string? SteamAppIdOf(GameEntry game)
    {
        if (game.Store != StoreKind.Steam) return null;
        var raw = game.Id.StartsWith("steam:", StringComparison.OrdinalIgnoreCase) ? game.Id["steam:".Length..]
            : game.LaunchTarget?.Trim();
        return ValidSteamAppId(raw);
    }

    private static string? SteamAppIdOf(GameDetailsRecord record) =>
        ValidSteamAppId(record.SteamAppId);

    private static string? ValidSteamAppId(string? id) =>
        id is { Length: > 0 and <= 10 } && id.All(char.IsAsciiDigit) && uint.TryParse(id, out var appId) && appId > 0 ? id : null;

    private static void MergeFetched(GameDetailsRecord into, GameDetailsRecord fetched, bool overwriteNews)
    {
        if (!string.IsNullOrWhiteSpace(fetched.Description)) into.Description = fetched.Description;
        if (!string.IsNullOrWhiteSpace(fetched.Developer)) into.Developer = fetched.Developer;
        if (!string.IsNullOrWhiteSpace(fetched.Publisher)) into.Publisher = fetched.Publisher;
        if (!string.IsNullOrWhiteSpace(fetched.ReleaseDate)) into.ReleaseDate = fetched.ReleaseDate;
        if (!string.IsNullOrWhiteSpace(fetched.StoreUrl)) into.StoreUrl = fetched.StoreUrl;
        if (fetched.Genres.Count > 0) into.Genres = fetched.Genres;
        if (fetched.Tags.Count > 0) into.Tags = fetched.Tags;
        if (fetched.Modes.Count > 0) into.Modes = fetched.Modes;
        if (fetched.MetacriticScore is { } score) into.MetacriticScore = score;
        if (!string.IsNullOrWhiteSpace(fetched.MetacriticUrl)) into.MetacriticUrl = fetched.MetacriticUrl;
        if (!string.IsNullOrWhiteSpace(fetched.RatingSummary) && fetched.RatingSource == "Metacritic")
        {
            into.RatingSummary = fetched.RatingSummary;
            into.RatingSource = fetched.RatingSource;
        }
        else if (!string.IsNullOrWhiteSpace(fetched.RatingSummary) && into.RatingSource != "Metacritic")
        {
            into.RatingSummary = fetched.RatingSummary;
            into.RatingSource = fetched.RatingSource;
        }
        if (!string.IsNullOrWhiteSpace(fetched.ControllerSupport)) into.ControllerSupport = fetched.ControllerSupport;
        into.CloudSaves ??= fetched.CloudSaves;
        if (fetched.Screenshots.Count > 0) into.Screenshots = fetched.Screenshots.ToList();
        if (overwriteNews && fetched.News.Count > 0) into.News = fetched.News;
        if (!string.IsNullOrWhiteSpace(fetched.Source) && into.Source != "FreeToGame") into.Source = fetched.Source;
    }

    private async Task<string?> FetchAsync(string url, CancellationToken cancellationToken)
    {
        await _fetchGate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try { return await FetchCoreAsync(url, cancellationToken).ConfigureAwait(false); }
        finally { _fetchGate.Release(); }
    }

    private async Task<string?> FetchCoreAsync(string url, CancellationToken cancellationToken)
    {
        var wait = _clock() - _lastRequestUtc;
        if (wait < MinSpacing)
            await Task.Delay(MinSpacing - wait, cancellationToken).ConfigureAwait(false);
        _lastRequestUtc = _clock();
        try
        {
            return await _fetch(url, cancellationToken).ConfigureAwait(false);
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested) { throw; }
        catch (Exception ex)
        {
            AppLog.Debug($"Game details fetch failed ({url}): {ex.GetType().Name}");
            return null;
        }
    }

    internal static GameDetailsRecord? LocalEpicFacts(GameEntry game, IEnumerable<string> folders)
    {
        if (!game.Id.StartsWith("epic:", StringComparison.OrdinalIgnoreCase)) return null;
        var artifact = game.Id[5..];
        if (artifact.Length is < 1 or > 240 || artifact.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0) return null;
        foreach (var folder in folders)
        {
            var file = Path.Combine(folder, artifact + ".json");
            try
            {
                if (new FileInfo(file) is not { Exists: true, Length: > 0 and <= 1048576 }) continue;
                if (GameDetailsParsers.ParseLegendary(SteamPlaytime.ReadSharedText(file), game.Title) is { } record)
                    return record;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }
        return null;
    }

    internal void ApplyLocalFacts(GameDetailsRecord record, GameEntry game, IReadOnlyList<AchievementEntry> achievements)
    {
        record.FirstSeenUtc = null;
        record.AddedToLibraryUtc = null;
        record.InstallFolder = game.Installed ? game.Path : null;
        record.InstallSizeBytes = game.Installed ? game.SizeBytes : null;
        record.InstallLastUpdatedUtc = null;
        record.BuildId = null;
        record.LastPlayedUtc = game.LastPlayedUtc;
        record.FirstPlayedUtc = FirstTrackedSessionUtc(game.Id);
        record.PlaytimeLastTwoWeeksMinutes = null;
        record.FriendsWhoOwn = [];
        record.FriendsRecentlyPlayed = [];
        record.AchievementsUnlocked = null;
        record.AchievementsTotal = null;
        record.RecentAchievements = [];

        if (achievements.Count > 0)
        {
            record.AchievementsUnlocked = achievements.Count(e => e.State.Unlocked);
            record.AchievementsTotal = achievements.Count;
            record.RecentAchievements = achievements
                .Where(e => e.State.Unlocked)
                .OrderByDescending(e => e.State.UnlockedAtUtc ?? DateTimeOffset.MinValue)
                .Take(6)
                .Select(e => new GameDetailAchievement
                {
                    Name = e.Definition.Name,
                    GlobalUnlockPercent = e.Definition.GlobalUnlockPercent,
                    UnlockedAtUtc = e.State.UnlockedAtUtc,
                })
                .ToList();
        }

        ApplyLocalMetadata(record, game);
        if (!game.Installed || SteamAppIdOf(game) is not { } steamAppId) return;
        try
        {
            if (SteamInstallation.ResolveRoot() is { } root)
            {
                if (SteamGameProperties.FindManifest(root, steamAppId, ReadLibraryFolders(root), File.Exists) is { } manifestPath)
                {
                    var (buildId, lastUpdated, sizeOnDisk, installDir) = GameDetailsParsers.ParseAcfInstall(File.ReadAllText(manifestPath));
                    if (!string.IsNullOrWhiteSpace(buildId)) record.BuildId = buildId;
                    if (lastUpdated is { } updated) record.InstallLastUpdatedUtc = updated;
                    record.InstallSizeBytes ??= sizeOnDisk;
                    if (string.IsNullOrWhiteSpace(record.InstallFolder) && !string.IsNullOrWhiteSpace(installDir) &&
                        installDir is not ("." or "..") && installDir.IndexOfAny(Path.GetInvalidFileNameChars()) < 0 &&
                        Path.GetDirectoryName(manifestPath) is { } appsFolder)
                        record.InstallFolder = Path.Combine(appsFolder, "common", installDir);
                }
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or FormatException) { }
    }

    private void ApplyLocalMetadata(GameDetailsRecord record, GameEntry game)
    {
        if (game.Store == StoreKind.Epic && NeedsStaticFacts(record) &&
            LocalEpicFacts(game, EpicCatCacheArt.LegendaryMetadataDirs()) is { } local)
            FillGaps(record, local);
        var wikiPath = Path.Combine(_dataDir, "game-wiki.json");
        try
        {
            if (File.Exists(wikiPath))
            {
                var (genres, modes) = GameDetailsParsers.ParseWikiFacts(File.ReadAllText(wikiPath), game.Id);
                if (record.Genres.Count == 0 && genres.Count > 0) record.Genres = genres;
                if (record.Modes.Count == 0 && modes.Count > 0) record.Modes = modes;
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }

        var steamAppId = SteamAppIdOf(game);
        if (steamAppId is null) return;

        var tags = SteamAppInfoNames.TagsOf(steamAppId);
        if (tags.Length > 0)
        {
            if (record.Tags.Count == 0) record.Tags = tags.ToList();
            if (record.Modes.Count == 0)
            {
                var modes = new List<string>();
                if (tags.Contains("single-player")) modes.Add("single-player");
                if (tags.Contains("co-op") || tags.Contains("local co-op")) modes.Add("co-op");
                if (tags.Contains("multiplayer") || tags.Contains("mmo")) modes.Add("multiplayer");
                record.Modes = modes;
            }
        }

        try
        {
            if (SteamInstallation.ResolveRoot() is { } root)
            {
                var app = SteamAppInfoNames.ReadApps(root, new HashSet<uint> { uint.Parse(steamAppId) })
                    .GetValueOrDefault(uint.Parse(steamAppId));
                if (app is not null)
                {
                    if (string.IsNullOrWhiteSpace(record.ControllerSupport))
                    {
                        var support = SteamInputConfig.Support(app);
                        if (support != "none") record.ControllerSupport = support;
                    }
                    record.CloudSaves ??= app.Section("common/category").Value("category_62") is not null;
                    if (string.IsNullOrWhiteSpace(record.Developer))
                        record.Developer = app.Section("extended").Value("developer")?.Trim() is { Length: > 0 } dev ? dev : record.Developer;
                    if (string.IsNullOrWhiteSpace(record.Publisher))
                        record.Publisher = app.Section("extended").Value("publisher")?.Trim() is { Length: > 0 } pub ? pub : record.Publisher;
                }
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or FormatException) { }
    }

    private static string? ReadLibraryFolders(string steamRoot)
    {
        try
        {
            var path = Path.Combine(steamRoot, "steamapps", "libraryfolders.vdf");
            return File.Exists(path) ? File.ReadAllText(path) : null;
        }
        catch (IOException) { return null; }
    }

    private DateTimeOffset? FirstTrackedSessionUtc(string gameId)
    {
        try
        {
            var path = Path.Combine(_dataDir, "playtime.json");
            if (!File.Exists(path)) return null;
            using var doc = JsonDocument.Parse(File.ReadAllText(path));
            if (!doc.RootElement.TryGetProperty("syncedSessions", out var sessions) || sessions.ValueKind != JsonValueKind.Array)
                return null;
            DateTimeOffset? best = null;
            foreach (var session in sessions.EnumerateArray())
            {
                var text = session.GetString();
                if (string.IsNullOrWhiteSpace(text)) continue;
                var split = text.IndexOf('|');
                if (split <= 0 || !text[..split].Equals(gameId, StringComparison.OrdinalIgnoreCase)) continue;
                if (DateTimeOffset.TryParse(text[(split + 1)..], out var at) && (best is null || at < best)) best = at;
            }
            return best;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidOperationException or JsonException) { return null; }
    }

    internal static IReadOnlyDictionary<string, int> LocalCoverage(
        GameDetailsService service,
        IReadOnlyList<GameEntry> games,
        Func<GameEntry, IReadOnlyList<AchievementEntry>> achievementsOf)
    {
        var counts = new Dictionary<string, int>(StringComparer.Ordinal);
        void Bump(string field) => counts[field] = counts.GetValueOrDefault(field) + 1;
        foreach (var game in games)
        {
            var record = new GameDetailsRecord { Id = game.Id, FirstSeenUtc = DateTimeOffset.UtcNow };
            service.ApplyLocalFacts(record, game, achievementsOf(game));
            if (!string.IsNullOrWhiteSpace(record.Description)) Bump(nameof(GameDetailsRecord.Description));
            if (!string.IsNullOrWhiteSpace(record.Developer)) Bump(nameof(GameDetailsRecord.Developer));
            if (!string.IsNullOrWhiteSpace(record.Publisher)) Bump(nameof(GameDetailsRecord.Publisher));
            if (!string.IsNullOrWhiteSpace(record.ReleaseDate)) Bump(nameof(GameDetailsRecord.ReleaseDate));
            if (record.Genres.Count > 0) Bump(nameof(GameDetailsRecord.Genres));
            if (record.Tags.Count > 0) Bump(nameof(GameDetailsRecord.Tags));
            if (record.Modes.Count > 0) Bump(nameof(GameDetailsRecord.Modes));
            if (record.MetacriticScore is not null) Bump(nameof(GameDetailsRecord.MetacriticScore));
            if (record.Screenshots.Count > 0) Bump(nameof(GameDetailsRecord.Screenshots));
            if (!string.IsNullOrWhiteSpace(record.ControllerSupport)) Bump(nameof(GameDetailsRecord.ControllerSupport));
            if (record.CloudSaves is not null) Bump(nameof(GameDetailsRecord.CloudSaves));
            if (record.AchievementsTotal is { } total && total > 0) Bump(nameof(GameDetailsRecord.AchievementsTotal));
            if (record.RecentAchievements.Count > 0 && record.RecentAchievements.Any(a => a.GlobalUnlockPercent is not null)) Bump("AchievementRarity");
            if (record.RecentAchievements.Count > 0 && record.RecentAchievements.Any(a => a.UnlockedAtUtc is not null)) Bump("AchievementUnlockDate");
            if (record.FirstPlayedUtc is not null) Bump(nameof(GameDetailsRecord.FirstPlayedUtc));
            if (record.LastPlayedUtc is not null) Bump(nameof(GameDetailsRecord.LastPlayedUtc));
            if (record.PlaytimeLastTwoWeeksMinutes is not null) Bump(nameof(GameDetailsRecord.PlaytimeLastTwoWeeksMinutes));
            if (!string.IsNullOrWhiteSpace(record.InstallFolder)) Bump(nameof(GameDetailsRecord.InstallFolder));
            if (record.InstallSizeBytes is not null) Bump(nameof(GameDetailsRecord.InstallSizeBytes));
            if (record.InstallLastUpdatedUtc is not null) Bump(nameof(GameDetailsRecord.InstallLastUpdatedUtc));
            if (!string.IsNullOrWhiteSpace(record.BuildId)) Bump(nameof(GameDetailsRecord.BuildId));
            if (record.News.Count > 0) Bump(nameof(GameDetailsRecord.News));
        }
        return counts;
    }

    public void Dispose()
    {
        _disposed = true;
        lock (_gate)
        {
            _readers.Clear();
            foreach (var cts in _inflight.Values) _ = BackgroundGuard.Observe(cts.CancelAsync());
            _inflight.Clear();
        }
    }
}
