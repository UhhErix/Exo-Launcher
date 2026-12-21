using System.Globalization;
using System.Net;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;
using ExoLauncher.Adapters;

namespace ExoLauncher.Services;

internal sealed class GameDetailsRecord
{
    internal GameDetailsRecord Copy() => (GameDetailsRecord)MemberwiseClone();

    public string Id { get; set; } = "";
    [JsonIgnore]
    public bool Ok { get; set; } = true;
    [JsonIgnore]
    public bool Pending { get; set; }
    [JsonIgnore]
    public bool Stale { get; set; }
    public string Source { get; set; } = "";

    [JsonIgnore]
    public DateTimeOffset? FirstSeenUtc { get; set; }
    public DateTimeOffset? FetchedAtUtc { get; set; }
    public DateTimeOffset? NewsFetchedAtUtc { get; set; }
    public DateTimeOffset? AttemptedAtUtc { get; set; }
    public string SteamAppId { get; set; } = "";

    public string? Description { get; set; }
    public string? Developer { get; set; }
    public string? Publisher { get; set; }
    public string? ReleaseDate { get; set; }
    public string? StoreUrl { get; set; }
    public List<string> Genres { get; set; } = [];
    public List<string> Tags { get; set; } = [];
    public List<string> Modes { get; set; } = [];
    public int? MetacriticScore { get; set; }
    public string? MetacriticUrl { get; set; }
    public string? SteamReviewLabel { get; set; }
    public int? SteamReviewPositive { get; set; }
    public int? SteamReviewTotal { get; set; }
    public string? RatingSource { get; set; }
    public string? RatingSummary { get; set; }

    public string? HowLongLabel { get; set; }
    public string? HowLongSource { get; set; }
    public string? HowLongUrl { get; set; }

    public List<string> Screenshots { get; set; } = [];
    public string? ControllerSupport { get; set; }
    public bool? CloudSaves { get; set; }
    public List<GameDetailNews> News { get; set; } = [];

    [JsonIgnore]
    public int? AchievementsUnlocked { get; set; }
    [JsonIgnore]
    public int? AchievementsTotal { get; set; }
    [JsonIgnore]
    public List<GameDetailAchievement> RecentAchievements { get; set; } = [];
    [JsonIgnore]
    public DateTimeOffset? AddedToLibraryUtc { get; set; }
    [JsonIgnore]
    public DateTimeOffset? FirstPlayedUtc { get; set; }
    [JsonIgnore]
    public DateTimeOffset? LastPlayedUtc { get; set; }
    [JsonIgnore]
    public int? PlaytimeLastTwoWeeksMinutes { get; set; }
    [JsonIgnore]
    public string? InstallFolder { get; set; }
    [JsonIgnore]
    public long? InstallSizeBytes { get; set; }
    [JsonIgnore]
    public DateTimeOffset? InstallLastUpdatedUtc { get; set; }
    [JsonIgnore]
    public string? BuildId { get; set; }
    [JsonIgnore]
    public List<string> FriendsWhoOwn { get; set; } = [];
    [JsonIgnore]
    public List<string> FriendsRecentlyPlayed { get; set; } = [];
    [JsonIgnore]
    public string? Message { get; set; }
}

internal sealed class GameDetailNews
{
    public string Title { get; set; } = "";
    public DateTimeOffset? DateUtc { get; set; }
    public string Url { get; set; } = "";
}

internal sealed class GameDetailAchievement
{
    public string Name { get; set; } = "";
    public double? GlobalUnlockPercent { get; set; }
    public DateTimeOffset? UnlockedAtUtc { get; set; }
}

internal static partial class GameDetailsParsers
{
    private static readonly string[] ReleaseFormats =
    [
        "MMM d, yyyy", "d MMM, yyyy", "MMM d yyyy", "yyyy-MM-dd", "yyyy/MM/dd", "d MMM yyyy",
    ];

    internal static string? NormaliseReleaseDate(string? raw)
    {
        var text = raw?.Trim();
        if (string.IsNullOrWhiteSpace(text)) return null;
        foreach (var format in ReleaseFormats)
            if (DateTime.TryParseExact(text, format, CultureInfo.InvariantCulture, DateTimeStyles.None, out var day))
                return day.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
        if (DateTimeOffset.TryParse(text, CultureInfo.InvariantCulture, out var stamp))
            return stamp.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
        return text;
    }

    internal static string StripHtml(string? html, int maxChars)
    {
        if (string.IsNullOrWhiteSpace(html)) return "";
        var text = HtmlTagRegex().Replace(html, " ");
        text = WebUtility.HtmlDecode(text);
        text = WhitespaceRegex().Replace(text, " ").Trim();
        if (text.Length > maxChars)
            text = text[..maxChars].TrimEnd() + "…";
        return text;
    }

    private static string? Str(JsonElement obj, string name) =>
        obj.ValueKind == JsonValueKind.Object && obj.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString()
            : null;

    private static List<string> StrList(JsonElement? array)
    {
        var list = new List<string>();
        if (array is not { ValueKind: JsonValueKind.Array }) return list;
        foreach (var item in array.Value.EnumerateArray())
        {
            var text = item.ValueKind == JsonValueKind.String ? item.GetString()?.Trim() : Str(item, "description") ?? Str(item, "name");
            if (!string.IsNullOrWhiteSpace(text) && !list.Contains(text)) list.Add(text);
        }
        return list;
    }

    internal static List<string> ModesFromSteamCategories(IReadOnlyList<string> categories)
    {
        bool Has(string needle) => categories.Any(c => c.Contains(needle, StringComparison.OrdinalIgnoreCase));
        var modes = new List<string>();
        if (Has("Single-player")) modes.Add("single-player");
        if (Has("Co-op") || Has("Shared/Split")) modes.Add("co-op");
        if (Has("Multi-player") || Has("PvP") || Has("MMO")) modes.Add("multiplayer");
        if (Has("Online")) modes.Add("online");
        return modes;
    }

    internal static GameDetailsRecord? ParseSteamAppDetails(string? json, string appId)
    {
        if (string.IsNullOrWhiteSpace(json)) return null;
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != JsonValueKind.Object ||
                !doc.RootElement.TryGetProperty(appId, out var wrap) || wrap.ValueKind != JsonValueKind.Object ||
                !wrap.TryGetProperty("success", out var ok) || ok.ValueKind != JsonValueKind.True ||
                !wrap.TryGetProperty("data", out var data) || data.ValueKind != JsonValueKind.Object)
                return null;
            var record = new GameDetailsRecord { Source = "Steam store" };
            var shortText = StripHtml(Str(data, "short_description"), 600);
            record.Description = shortText.Length > 0 ? shortText
                : StripHtml(Str(data, "about_the_game"), 6000) is { Length: > 0 } about ? about
                : StripHtml(Str(data, "detailed_description"), 6000) is { Length: > 0 } detailed ? detailed : null;
            record.Developer = JoinNames(data, "developers");
            record.Publisher = JoinNames(data, "publishers");
            if (data.TryGetProperty("release_date", out var release))
                record.ReleaseDate = NormaliseReleaseDate(Str(release, "date"));
            record.StoreUrl = $"https://store.steampowered.com/app/{appId}/";
            if (data.TryGetProperty("genres", out var genres)) record.Genres = StrList(genres);
            var categories = data.TryGetProperty("categories", out var cats) ? StrList(cats) : [];
            record.Tags = categories;
            record.Modes = ModesFromSteamCategories(categories);
            record.ControllerSupport = Str(data, "controller_support")?.ToLowerInvariant()
                ?? (categories.Contains("Full controller support") ? "full"
                    : categories.Contains("Partial controller support") ? "partial" : null);
            record.CloudSaves = categories.Contains("Steam Cloud");
            if (data.TryGetProperty("screenshots", out var shots))
            {
                foreach (var shot in shots.EnumerateArray())
                {
                    var url = Str(shot, "path_full") ?? Str(shot, "path") ?? Str(shot, "path_thumbnail");
                    if (!string.IsNullOrWhiteSpace(url) && !record.Screenshots.Contains(url)) record.Screenshots.Add(url);
                }
            }
            if (data.TryGetProperty("metacritic", out var meta))
            {
                if (Str(meta, "score") is { } scoreText && int.TryParse(scoreText, out var score)) record.MetacriticScore = score;
                else if (meta.TryGetProperty("score", out var scoreEl) && scoreEl.TryGetInt32(out var num)) record.MetacriticScore = num;
                record.MetacriticUrl = Str(meta, "url");
            }
            var reviewsText = StripHtml(Str(data, "reviews"), 220);
            if (reviewsText.Length > 0)
            {
                record.RatingSummary = reviewsText;
                record.RatingSource = "Steam store reviews";
            }
            if (record.MetacriticScore is int metaScore)
            {
                record.RatingSummary = $"{metaScore} on Metacritic";
                record.RatingSource = "Metacritic";
            }
            return record;
        }
        catch (JsonException) { return null; }
    }

    private static string? JoinNames(JsonElement data, string name)
    {
        if (!data.TryGetProperty(name, out var array) || array.ValueKind != JsonValueKind.Array) return null;
        var names = StrList(array);
        return names.Count == 0 ? null : string.Join(", ", names.Take(3));
    }

    internal static (string? Label, int? Positive, int? Total) ParseSteamReviewsSummary(string? json)
    {
        if (string.IsNullOrWhiteSpace(json) || json.TrimStart().StartsWith('<')) return (null, null, null);
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty("query_summary", out var summary) || summary.ValueKind != JsonValueKind.Object)
                return (null, null, null);
            string? label = Str(summary, "review_score_desc");
            int? positive = summary.TryGetProperty("total_positive", out var pos) && pos.TryGetInt32(out var p) ? p : null;
            int? total = summary.TryGetProperty("total_reviews", out var tot) && tot.TryGetInt32(out var t) ? t : null;
            return (label, positive, total);
        }
        catch (JsonException) { return (null, null, null); }
    }

    internal static List<GameDetailNews> ParseSteamNews(string? json)
    {
        var news = new List<GameDetailNews>();
        if (string.IsNullOrWhiteSpace(json)) return news;
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty("appnews", out var appNews) ||
                !appNews.TryGetProperty("newsitems", out var items) || items.ValueKind != JsonValueKind.Array)
                return news;
            foreach (var item in items.EnumerateArray())
            {
                var title = Str(item, "title")?.Trim() ?? "";
                var url = Str(item, "url")?.Trim() ?? "";
                if (title.Length == 0 || url.Length == 0) continue;
                DateTimeOffset? date = item.TryGetProperty("date", out var stamp) && stamp.TryGetInt64(out var unix)
                    ? DateTimeOffset.FromUnixTimeSeconds(unix)
                    : null;
                news.Add(new GameDetailNews { Title = title, Url = url, DateUtc = date });
                if (news.Count >= 5) break;
            }
        }
        catch (JsonException) { }
        return news;
    }

    internal static GameDetailsRecord? ParseGogProduct(string? json)
    {
        if (string.IsNullOrWhiteSpace(json)) return null;
        try
        {
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object || !root.TryGetProperty("id", out _)) return null;
            var record = new GameDetailsRecord { Source = "GOG store" };
            record.ReleaseDate = NormaliseReleaseDate(Str(root, "release_date"));
            root.TryGetProperty("description", out var description);
            var summary = StripHtml(Str(root, "short_description") ?? Str(root, "description") ?? Str(description, "lead"), 600);
            if (summary.Length == 0) summary = StripHtml(Str(description, "full"), 600);
            record.Description = summary.Length > 0 ? summary : null;
            record.Developer = Str(root, "developer");
            record.Publisher = Str(root, "publisher");
            if (root.TryGetProperty("genres", out var genres)) record.Genres = StrList(genres);
            if (Str(root, "slug") is { Length: > 0 } slug)
                record.StoreUrl = $"https://www.gog.com/game/{slug}";
            if (root.TryGetProperty("images", out var images) && images.ValueKind == JsonValueKind.Object)
            {
                foreach (var key in new[] { "background", "logo2x", "logo" })
                {
                    var url = Str(images, key);
                    if (string.IsNullOrWhiteSpace(url)) continue;
                    if (url.StartsWith("//", StringComparison.Ordinal)) url = "https:" + url;
                    if (!record.Screenshots.Contains(url)) record.Screenshots.Add(url);
                }
            }
            return record;
        }
        catch (JsonException) { return null; }
    }

    internal static GameDetailsRecord? ParseLegendary(string? json, string title)
    {
        if (string.IsNullOrWhiteSpace(json)) return null;
        try
        {
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object) return null;
            if (root.TryGetProperty("metadata", out var meta)) root = meta;
            var wanted = CatalogHygiene.NormalizeTitleKey(title);
            if (wanted.Length < 2 || CatalogHygiene.NormalizeTitleKey(Str(root, "title")) != wanted) return null;
            var description = StripHtml(Str(root, "description") ?? Str(root, "longDescription"), 600);
            var developer = Str(root, "developer")?.Trim();
            if (description.Length == 0 && string.IsNullOrEmpty(developer)) return null;
            return new GameDetailsRecord
            {
                Source = "Epic Games Store",
                Description = description.Length == 0 ? null : description,
                Developer = developer,
            };
        }
        catch (JsonException) { return null; }
    }

    internal static GameDetailsRecord? ParseEpicProduct(string? json, string title)
    {
        if (string.IsNullOrWhiteSpace(json)) return null;
        try
        {
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;
            var wanted = CatalogHygiene.NormalizeTitleKey(title);
            if (wanted.Length < 2 || CatalogHygiene.NormalizeTitleKey(Str(root, "productName")) != wanted ||
                !root.TryGetProperty("pages", out var pages) || pages.ValueKind != JsonValueKind.Array) return null;
            foreach (var page in pages.EnumerateArray())
            {
                if (Str(page, "type") != "productHome" ||
                    !page.TryGetProperty("data", out var data) || data.ValueKind != JsonValueKind.Object ||
                    !data.TryGetProperty("about", out var about) || about.ValueKind != JsonValueKind.Object) continue;
                var description = StripHtml(Str(about, "shortDescription"), 600);
                if (description.Length == 0) description = StripHtml(Str(about, "description"), 600);
                var developer = StripHtml(Str(about, "developerAttribution"), 180);
                var publisher = StripHtml(Str(about, "publisherAttribution"), 180);
                if (description.Length == 0 && developer.Length == 0 && publisher.Length == 0) continue;
                return new GameDetailsRecord
                {
                    Source = "Epic Games Store",
                    Description = description.Length == 0 ? null : description,
                    Developer = developer.Length == 0 ? null : developer,
                    Publisher = publisher.Length == 0 ? null : publisher,
                };
            }
        }
        catch (JsonException) { }
        return null;
    }

    internal static Dictionary<string, GameDetailsRecord?> FreeGameIndex(string? json)
    {
        var result = new Dictionary<string, GameDetailsRecord?>(StringComparer.Ordinal);
        if (string.IsNullOrWhiteSpace(json)) return result;
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != JsonValueKind.Array) return result;
            foreach (var item in doc.RootElement.EnumerateArray())
            {
                var key = CatalogHygiene.NormalizeTitleKey(Str(item, "title"));
                if (key.Length < 3) continue;
                if (result.ContainsKey(key))
                {
                    result[key] = null;
                    continue;
                }
                var genre = Str(item, "genre")?.Trim();
                result[key] = new GameDetailsRecord
                {
                    Source = "FreeToGame",
                    Description = StripHtml(Str(item, "short_description"), 600),
                    Developer = Str(item, "developer")?.Trim(),
                    Publisher = Str(item, "publisher")?.Trim(),
                    ReleaseDate = NormaliseReleaseDate(Str(item, "release_date")),
                    Genres = string.IsNullOrEmpty(genre) ? [] : [genre],
                };
            }
        }
        catch (JsonException) { }
        return result;
    }

    internal static GameDetailsRecord? ParseMicrosoftCatalog(string? json, string productId)
    {
        if (string.IsNullOrWhiteSpace(json)) return null;
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty("Product", out var product) || product.ValueKind != JsonValueKind.Object)
                return null;
            var record = new GameDetailsRecord { Source = "Microsoft Store" };
            record.StoreUrl = $"https://www.microsoft.com/en-us/p/{productId}";
            if (product.TryGetProperty("LocalizedProperties", out var locales) &&
                locales.ValueKind == JsonValueKind.Array && locales.GetArrayLength() > 0)
            {
                var locale = locales[0];
                record.Developer = Str(locale, "DeveloperName");
                record.Publisher = Str(locale, "PublisherName");
                var text = StripHtml(Str(locale, "ShortDescription"), 600);
                if (text.Length == 0) text = StripHtml(Str(locale, "ProductDescription"), 600);
                record.Description = text.Length > 0 ? text : null;
                if (locale.TryGetProperty("Images", out var images) && images.ValueKind == JsonValueKind.Array)
                {
                    var shots = new List<(int Rank, string Url)>();
                    foreach (var image in images.EnumerateArray())
                    {
                        var purpose = Str(image, "Purpose") ?? "";
                        var url = Str(image, "Uri") ?? "";
                        if (url.Length == 0) continue;
                        var rank = purpose.Contains("Screenshot", StringComparison.OrdinalIgnoreCase) ? 0
                            : purpose.Contains("SuperHeroArt", StringComparison.OrdinalIgnoreCase) ? 1
                            : purpose.Contains("TitledHeroArt", StringComparison.OrdinalIgnoreCase) ? 2
                            : -1;
                        if (rank >= 0) shots.Add((rank, url));
                    }
                    foreach (var url in shots.OrderBy(s => s.Rank).Select(s => s.Url).Distinct(StringComparer.OrdinalIgnoreCase).Take(6))
                        record.Screenshots.Add(url);
                }
            }
            if (product.TryGetProperty("Properties", out var props) && props.ValueKind == JsonValueKind.Object)
            {
                if (props.TryGetProperty("Categories", out var cats)) record.Genres = StrList(cats);
                record.ReleaseDate = NormaliseReleaseDate(FindDateValue(props));
            }
            return record;
        }
        catch (JsonException) { return null; }
    }

    private static string? FindDateValue(JsonElement obj)
    {
        if (obj.ValueKind != JsonValueKind.Object) return null;
        foreach (var property in obj.EnumerateObject())
        {
            if ((property.Name.Equals("OriginalReleaseDate", StringComparison.OrdinalIgnoreCase) ||
                 property.Name.Equals("ReleaseDate", StringComparison.OrdinalIgnoreCase)) &&
                property.Value.ValueKind == JsonValueKind.String)
                return property.Value.GetString();
        }
        return null;
    }

    internal static (string? BuildId, DateTimeOffset? LastUpdatedUtc, long? SizeOnDisk, string? InstallDir) ParseAcfInstall(string? acfText)
    {
        if (string.IsNullOrWhiteSpace(acfText)) return (null, null, null, null);
        var state = SteamKeyValues.ParseText(acfText).Section("AppState");
        DateTimeOffset? updated = state.Number("LastUpdated") is { } unix && unix > 0
            ? DateTimeOffset.FromUnixTimeSeconds(unix)
            : null;
        return (state.Value("BuildID")?.Trim() is { Length: > 0 } build ? build : null, updated, state.Number("SizeOnDisk"),
            state.Value("installdir")?.Trim() is { Length: > 0 } dir ? dir : null);
    }

    internal static (List<string> Genres, List<string> Modes) ParseWikiFacts(string? json, string gameId)
    {
        var genres = new List<string>();
        var modes = new List<string>();
        if (string.IsNullOrWhiteSpace(json)) return (genres, modes);
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty(gameId, out var entry) ||
                !entry.TryGetProperty("Facts", out var facts) || facts.ValueKind != JsonValueKind.Object)
                return (genres, modes);
            if (facts.TryGetProperty("Genres", out var g)) genres = StrList(g);
            if (facts.TryGetProperty("Modes", out var m))
                modes = StrList(m).Select(NormaliseModeWord).Where(w => w.Length > 0).Distinct(StringComparer.OrdinalIgnoreCase).ToList();
        }
        catch (JsonException) { }
        return (genres, modes);
    }

    private static string NormaliseModeWord(string word) => word.Trim().ToLowerInvariant() switch
    {
        "singleplayer" => "single-player",
        "multiplayer" => "multiplayer",
        _ => word.Trim().ToLowerInvariant(),
    };

    private static readonly string[] JunkWords = ["soundtrack", "ost", "dlc", "demo", "trailer", "playtest", "sdk", "tool", "server", "dedicated"];

    internal static bool TryConfidentSteamMatch(
        string wantedTitle,
        IReadOnlyList<(string AppId, string Name, string Type)> candidates,
        out string appId)
    {
        appId = "";
        var wanted = CatalogHygiene.NormalizeTitleKey(wantedTitle);
        if (wanted.Length < 3) return false;
        string? found = null;
        foreach (var (id, name, type) in candidates)
        {
            if (type.Length > 0 && !type.Equals("app", StringComparison.OrdinalIgnoreCase)) continue;
            if (!uint.TryParse(id, NumberStyles.None, CultureInfo.InvariantCulture, out var value) || value == 0) continue;
            if (CatalogHygiene.NormalizeTitleKey(name) != wanted) continue;
            if (HasJunkWord(name, wantedTitle)) continue;
            if (found is not null) return false;
            found = id;
        }
        if (found is null) return false;
        appId = found;
        return true;
    }

    private static bool HasJunkWord(string candidateName, string wantedTitle)
    {
        static HashSet<string> Words(string text) =>
            Regex.Split(text.ToLowerInvariant().Replace("'", "").Replace("’", ""), @"[^\p{L}\p{N}]+")
                .Where(w => w.Length > 0)
                .Select(w => w.EndsWith('s') && w.Length > 1 ? w[..^1] : w)
                .ToHashSet(StringComparer.Ordinal);
        var wanted = Words(wantedTitle);
        return Words(candidateName).Any(w => JunkWords.Contains(w) && !wanted.Contains(w));
    }

    internal static List<(string AppId, string Name, string Type)> ParseStoreSearch(string? json)
    {
        var results = new List<(string, string, string)>();
        if (string.IsNullOrWhiteSpace(json)) return results;
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (!doc.RootElement.TryGetProperty("items", out var items) || items.ValueKind != JsonValueKind.Array) return results;
            foreach (var item in items.EnumerateArray())
            {
                var id = item.TryGetProperty("id", out var idEl)
                    ? idEl.ValueKind == JsonValueKind.Number ? idEl.GetInt32().ToString(CultureInfo.InvariantCulture) : idEl.GetString()
                    : null;
                var name = Str(item, "name") ?? "";
                var type = Str(item, "type") ?? "";
                if (!string.IsNullOrWhiteSpace(id) && name.Length > 0) results.Add((id, name, type));
            }
        }
        catch (JsonException) { }
        return results;
    }

    [GeneratedRegex("<[^>]+>")]
    private static partial Regex HtmlTagRegex();

    [GeneratedRegex(@"\s+")]
    private static partial Regex WhitespaceRegex();
}
