using System.Globalization;
using System.Text.Json;

namespace ExoLauncher.Services;

internal sealed record FreeGame(string Id, string Store, string Title, string Url, long StartsAt, long EndsAt, bool Fresh = false);
internal sealed record FreeGamesReply(bool Ok, string State, bool Enabled, FreeGame[] Now, long NextCheckAt = 0);
internal sealed record FreeGamesSetReply(bool Ok);

internal static class EpicFreeGames
{
    internal const string Host = "store-site-backend-static.ak.epicgames.com";
    internal const string StorePage = "https://store.epicgames.com/free-games";
    private const int Longest = 16;

    internal static Uri Address(string country, string locale) => new(
        $"https://{Host}/freeGamesPromotions?locale={Uri.EscapeDataString(locale)}&country={Uri.EscapeDataString(country)}&allowCountries={Uri.EscapeDataString(country)}");

    internal static (string Country, string Locale) Region(RegionInfo region, CultureInfo culture)
    {
        var country = region.TwoLetterISORegionName;
        var locale = culture.Name;
        return (
            country.Length == 2 && country.All(char.IsAsciiLetterUpper) ? country : "US",
            IsLocale(locale) ? locale : "en-US");
    }

    private static bool IsLocale(string value)
    {
        var parts = value.Split('-');
        return parts.Length is 1 or 2 && parts[0].Length == 2 && parts[0].All(char.IsAsciiLetterLower) &&
            (parts.Length == 1 || parts[1].Length == 2 && parts[1].All(char.IsAsciiLetterUpper));
    }

    internal static (FreeGame[] Now, FreeGame[] Next, bool Settling)? Parse(string json, DateTimeOffset now)
    {
        try
        {
            using var document = JsonDocument.Parse(json);
            if (!Walk(document.RootElement, out var elements, "data", "Catalog", "searchStore", "elements") ||
                elements.ValueKind != JsonValueKind.Array)
                return null;
            var at = now.ToUnixTimeMilliseconds();
            List<FreeGame> current = [], upcoming = [];
            var settling = false;
            foreach (var element in elements.EnumerateArray())
            {
                if (Text(element, "id") is not { Length: 32 } id || !id.All(char.IsAsciiHexDigit)) continue;
                if (Text(element, "title") is not { } title || string.IsNullOrWhiteSpace(title)) continue;
                title = title.Trim();
                if (title.Length > 120) title = title[..120];
                var url = Page(element);
                var placeholder = title.StartsWith("Mystery Game", StringComparison.OrdinalIgnoreCase);
                foreach (var (starts, ends) in Windows(element, "promotionalOffers"))
                {
                    if (starts > at || at >= ends) continue;
                    if (placeholder) settling = true;
                    else current.Add(new(id, "epic", title, url, starts, ends));
                }
                foreach (var (starts, ends) in Windows(element, "upcomingPromotionalOffers"))
                {
                    if (starts > at) upcoming.Add(new(id, "epic", title, url, starts, ends));
                    else if (at < ends) settling = true;
                }
            }
            return (
                [.. current.DistinctBy(game => game.Id).OrderBy(game => game.EndsAt).Take(Longest)],
                [.. upcoming.OrderBy(game => game.StartsAt).Take(Longest)],
                settling);
        }
        catch (JsonException) { return null; }
    }

    private static IEnumerable<(long Starts, long Ends)> Windows(JsonElement element, string kind)
    {
        if (!Walk(element, out var groups, "promotions", kind) || groups.ValueKind != JsonValueKind.Array) yield break;
        foreach (var group in groups.EnumerateArray())
        {
            if (!Walk(group, out var offers, "promotionalOffers") || offers.ValueKind != JsonValueKind.Array) continue;
            foreach (var offer in offers.EnumerateArray())
            {
                if (!Walk(offer, out var percent, "discountSetting", "discountPercentage") ||
                    percent.ValueKind != JsonValueKind.Number || !percent.TryGetInt32(out var left) || left != 0)
                    continue;
                if (Instant(offer, "startDate") is { } starts && Instant(offer, "endDate") is { } ends && starts < ends)
                    yield return (starts, ends);
            }
        }
    }

    private static long? Instant(JsonElement element, string name) =>
        Text(element, name) is { } text &&
        DateTimeOffset.TryParse(text, CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal, out var value)
            ? value.ToUnixTimeMilliseconds() : null;

    private static string Page(JsonElement element)
    {
        var bundle = string.Equals(Text(element, "offerType"), "BUNDLE", StringComparison.Ordinal);
        foreach (var slug in Slugs(element))
        {
            var clean = slug.EndsWith("/home", StringComparison.Ordinal) ? slug[..^5] : slug;
            if (clean.Length is > 0 and <= 120 && clean.All(c => char.IsAsciiLetterLower(c) || char.IsAsciiDigit(c) || c == '-'))
                return $"https://store.epicgames.com/{(bundle ? "bundles" : "p")}/{clean}";
        }
        return StorePage;
    }

    private static IEnumerable<string> Slugs(JsonElement element)
    {
        foreach (var path in new[] { new[] { "catalogNs", "mappings" }, ["offerMappings"] })
        {
            if (!Walk(element, out var mappings, path) || mappings.ValueKind != JsonValueKind.Array) continue;
            foreach (var mapping in mappings.EnumerateArray())
                if (Text(mapping, "pageSlug") is { } slug) yield return slug;
        }
        if (Text(element, "productSlug") is { } product) yield return product;
    }

    private static string? Text(JsonElement element, string name) =>
        element.ValueKind == JsonValueKind.Object && element.TryGetProperty(name, out var value) &&
        value.ValueKind == JsonValueKind.String ? value.GetString() : null;

    private static bool Walk(JsonElement element, out JsonElement found, params string[] path)
    {
        found = element;
        foreach (var name in path)
            if (found.ValueKind != JsonValueKind.Object || !found.TryGetProperty(name, out found)) return false;
        return true;
    }
}

internal sealed class FreeGamesService(
    SettingsService settings, Func<Uri, CancellationToken, Task<string?>> fetch, Func<DateTimeOffset> clock,
    Func<(string Country, string Locale)> region, CancellationToken lifetime = default)
{
    private sealed record Snapshot(
        int Schema, long CheckedAt, string Country, FreeGame[] Now, FreeGame[] Next, string[] Announced, bool Settling = false);
    private const int CacheLimit = 256 * 1024;
    private const int AnnouncedLimit = 64;
    private static readonly TimeSpan Recheck = TimeSpan.FromHours(6);
    private static readonly TimeSpan RetryAfterFailure = TimeSpan.FromMinutes(10);
    private static readonly TimeSpan RecheckWhileSettling = TimeSpan.FromMinutes(5);
    private static string CachePath => Path.Combine(PathHelper.AppDataDir, "free-games.json");
    private readonly Lock _gate = new();
    private Snapshot? _snapshot;
    private bool _loaded;
    private Task<FreeGamesReply>? _flight;
    private DateTimeOffset _retryAt;

    internal FreeGamesSetReply Set(bool? enabled)
    {
        if (enabled is not { } on) return new(false);
        try { settings.UpdateProfile(current => current.FreeGameNotices = on); }
        catch (InvalidOperationException) { return new(false); }
        return new(settings.Shared.FreeGameNotices == on);
    }

    internal FreeGamesSetReply Seen(IReadOnlyCollection<string> ids)
    {
        lock (_gate)
        {
            EnsureLoaded();
            if (_snapshot is not { } entry) return new(true);
            var known = entry.Now.Select(game => game.Id).ToHashSet(StringComparer.Ordinal);
            var added = ids.Where(known.Contains).Except(entry.Announced, StringComparer.Ordinal).ToArray();
            if (added.Length == 0) return new(true);
            _snapshot = entry with { Announced = [.. entry.Announced.Concat(added).TakeLast(AnnouncedLimit)] };
            Save(_snapshot);
            return new(true);
        }
    }

    internal Task<FreeGamesReply> GetAsync(bool force, CancellationToken ct = default)
    {
        lock (_gate)
        {
            if (!settings.Shared.FreeGameNotices) return Task.FromResult(new FreeGamesReply(true, "off", false, []));
            EnsureLoaded();
            var now = clock();
            var place = region();
            var cached = _snapshot is { } entry && entry.Country == place.Country && entry.CheckedAt <= now.ToUnixTimeMilliseconds() ? entry : null;
            if (cached is not null && !force && now.ToUnixTimeMilliseconds() < NextCheck(cached))
                return Task.FromResult(Ready(cached, now));
            if (!force && now < _retryAt)
                return Task.FromResult(cached is not null ? Ready(cached, now) : new FreeGamesReply(false, "unavailable", true, [], _retryAt.ToUnixTimeMilliseconds()));
            if (_flight is null || _flight.IsCompleted) _flight = Task.Run(() => RefreshAsync(place, cached), lifetime);
            return _flight.WaitAsync(ct);
        }
    }

    private static long NextCheck(Snapshot entry)
    {
        var next = entry.CheckedAt + (long)(entry.Settling ? RecheckWhileSettling : Recheck).TotalMilliseconds;
        foreach (var game in entry.Now)
            if (game.EndsAt > entry.CheckedAt) next = Math.Min(next, game.EndsAt);
        foreach (var game in entry.Next)
            if (game.StartsAt > entry.CheckedAt) next = Math.Min(next, game.StartsAt);
        return next;
    }

    private static FreeGamesReply Ready(Snapshot entry, DateTimeOffset now)
    {
        var at = now.ToUnixTimeMilliseconds();
        var live = entry.Now.Where(game => game.StartsAt <= at && at < game.EndsAt)
            .Select(game => game with { Fresh = !entry.Announced.Contains(game.Id, StringComparer.Ordinal) }).ToArray();
        return new(true, "ready", true, live, NextCheck(entry));
    }

    private async Task<FreeGamesReply> RefreshAsync((string Country, string Locale) place, Snapshot? cached)
    {
        (FreeGame[] Now, FreeGame[] Next, bool Settling)? parsed = null;
        try
        {
            var body = await fetch(EpicFreeGames.Address(place.Country, place.Locale), lifetime).ConfigureAwait(false);
            if (body is not null) parsed = EpicFreeGames.Parse(body, clock());
        }
        catch (Exception) { }

        lock (_gate)
        {
            var now = clock();
            if (!settings.Shared.FreeGameNotices) return new(true, "off", false, []);
            if (parsed is not { } lists)
            {
                _retryAt = now + RetryAfterFailure;
                return cached is not null ? Ready(cached, now) : new(false, "unavailable", true, [], _retryAt.ToUnixTimeMilliseconds());
            }
            _retryAt = default;
            var announced = (_snapshot ?? cached)?.Announced ?? [];
            _snapshot = new(1, now.ToUnixTimeMilliseconds(), place.Country, lists.Now, lists.Next, announced, lists.Settling);
            Save(_snapshot);
            return Ready(_snapshot, now);
        }
    }

    private void EnsureLoaded()
    {
        if (_loaded) return;
        _loaded = true;
        try
        {
            using var stream = File.OpenRead(CachePath);
            if (stream.Length > CacheLimit) return;
            var entry = JsonSerializer.Deserialize<Snapshot>(stream, JsonSerializerOptions.Web);
            if (entry is { Schema: 1, Country: not null, Now: not null, Next: not null, Announced: not null } &&
                entry.Now.Concat(entry.Next).All(Valid) && entry.Announced.All(id => id is not null))
                _snapshot = entry;
        }
        catch (Exception) { }
    }

    private static bool Valid(FreeGame? game) =>
        game is { Id: not null, Store: "epic", Title: not null, Url: not null } && game.StartsAt < game.EndsAt &&
        Uri.TryCreate(game.Url, UriKind.Absolute, out var page) && page.Scheme == Uri.UriSchemeHttps &&
        page.Host == "store.epicgames.com";

    private static void Save(Snapshot entry)
    {
        try
        {
            var bytes = JsonSerializer.SerializeToUtf8Bytes(entry, JsonSerializerOptions.Web);
            if (bytes.Length <= CacheLimit) AtomicFile.WriteAllBytes(CachePath, bytes);
        }
        catch (Exception) { }
    }
}