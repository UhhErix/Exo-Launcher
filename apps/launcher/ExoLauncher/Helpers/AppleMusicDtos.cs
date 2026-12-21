using System.Text.Json;
using System.Text.RegularExpressions;

namespace ExoLauncher.Helpers;

internal static partial class AppleMusicDtos
{
    private static readonly Dictionary<string, string> Kinds = new()
    {
        ["songs"] = "track",
        ["library-songs"] = "track",
        ["albums"] = "album",
        ["library-albums"] = "album",
        ["playlists"] = "playlist",
        ["library-playlists"] = "playlist",
        ["artists"] = "artist",
        ["library-artists"] = "artist",
        ["stations"] = "station",
        ["library-playlist-folders"] = "folder",
        ["music-videos"] = "track",
        ["library-music-videos"] = "track",
    };

    internal sealed record ParsedUri(string Type, string Id, bool Library);

    internal static ParsedUri? Parse(string? uri)
    {
        if (string.IsNullOrEmpty(uri)) return null;
        var match = UriPattern().Match(uri);
        return match.Success ? new ParsedUri(match.Groups[1].Value, match.Groups[2].Value, match.Groups[1].Value.StartsWith("library-", StringComparison.Ordinal)) : null;
    }

    [GeneratedRegex("^am:([a-z-]+):(.+)$")]
    private static partial Regex UriPattern();

    [GeneratedRegex("<br\\s*/?>|<[^>]*>", RegexOptions.IgnoreCase)]
    private static partial Regex TagPattern();

    internal static string Text(JsonElement? value, int limit = 300)
    {
        var text = value is { ValueKind: JsonValueKind.String } s ? s.GetString() ?? "" : "";
        return text.Length <= limit ? text : text[..limit];
    }


    internal static string PlainText(string? value, int limit)
    {
        var noBreaks = value ?? "";
        noBreaks = Regex.Replace(noBreaks, "<br\\s*/?>", "\n", RegexOptions.IgnoreCase);
        noBreaks = TagPattern().Replace(noBreaks, "");
        return noBreaks.Length <= limit ? noBreaks : noBreaks[..limit];
    }

    internal const int MaxArtworkUrl = 2048;

    internal static string Artwork(JsonElement? artwork, int size = 240)
    {
        var url = artwork is { ValueKind: JsonValueKind.Object } obj && obj.TryGetProperty("url", out var urlEl)
            ? Text(urlEl, MaxArtworkUrl + 1)
            : artwork is { ValueKind: JsonValueKind.String } ? Text(artwork, MaxArtworkUrl + 1) : "";
        if (url.Length is 0 or > MaxArtworkUrl) return "";
        url = url.Replace("{w}", size.ToString(System.Globalization.CultureInfo.InvariantCulture))
            .Replace("{h}", size.ToString(System.Globalization.CultureInfo.InvariantCulture))
            .Replace("{c}", "bb").Replace("{f}", "jpg");
        return url.StartsWith("https://", StringComparison.Ordinal) ? url : "";
    }

    internal static string Link(string? value)
    {
        var raw = (value ?? "").Length <= 400 ? value ?? "" : value![..400];
        return raw.StartsWith("https://music.apple.com/", StringComparison.Ordinal) ? raw : "";
    }

    private static JsonElement? Member(JsonElement resource, string name) =>
        resource.ValueKind == JsonValueKind.Object && resource.TryGetProperty(name, out var value) ? value : null;

    private static JsonElement? Attributes(JsonElement resource) => Member(resource, "attributes");

    private static string AttrText(JsonElement resource, string name, int limit = 300) =>
        Attributes(resource) is { } attrs ? Text(Member(attrs, name), limit) : "";

    internal static List<JsonElement> Rel(JsonElement resource, string name)
    {
        var rel = Member(resource, "relationships");
        var named = rel is { } r ? Member(r, name) : null;
        var data = named is { } n ? Member(n, "data") : null;
        var list = new List<JsonElement>();
        if (data is { ValueKind: JsonValueKind.Array })
            foreach (var item in data.Value.EnumerateArray()) list.Add(item);
        return list;
    }

    internal static JsonElement? CatalogOf(JsonElement resource) => Rel(resource, "catalog").FirstOrDefault() is { ValueKind: JsonValueKind.Object } catalog ? catalog : null;

    private static string UriOf(JsonElement resource)
    {
        var id = Text(Member(resource, "id"), 160);
        var type = Text(Member(resource, "type"), 60);
        return id.Length > 0 && type.Length > 0 ? "am:" + type + ":" + id : "";
    }

    internal static Dictionary<string, object?>? Card(JsonElement resource)
    {
        if (resource.ValueKind != JsonValueKind.Object || Attributes(resource) is not { } attrs) return null;
        var type = Text(Member(resource, "type"), 60);
        if (!Kinds.TryGetValue(type, out var kind)) return null;
        var sub = kind is "album" or "track" ? AttrText(resource, "artistName", 160)
            : kind == "playlist" ? (AttrText(resource, "curatorName", 160) is { Length: > 0 } curator ? curator
                : DescriptionShort(resource))
            : kind == "station" ? (Member(attrs, "isLive") is { ValueKind: JsonValueKind.True } ? "Live"
                : EditorialShort(attrs))
            : "";
        var image = Artwork(Member(attrs, "artwork")) is { Length: > 0 } own ? own
            : CatalogOf(resource) is { } catalog ? Artwork(Member(Attributes(catalog) ?? default, "artwork")) : "";
        var id = type == "library-music-videos" && CatalogOf(resource) is { } twin
            ? "am:music-videos:" + Text(Member(twin, "id"), 160)
            : UriOf(resource);
        return new Dictionary<string, object?>
        {
            ["uri"] = id,
            ["kind"] = kind,
            ["title"] = AttrText(resource, "name", 200),
            ["subtitle"] = PlainText(sub, 160),
            ["image"] = image,
            ["url"] = Link(Member(attrs, "url") is { ValueKind: JsonValueKind.String } u ? u.GetString() : null),
        };
    }

    private static string DescriptionShort(JsonElement resource)
    {
        var attrs = Attributes(resource);
        var description = attrs is { } a ? Member(a, "description") : null;
        return description is { } d ? Text(Member(d, "short"), 160) : "";
    }

    private static string EditorialShort(JsonElement attributes)
    {
        var notes = Member(attributes, "editorialNotes");
        if (notes is not { } n) return "";
        return Text(Member(n, "short"), 160) is { Length: > 0 } shortText ? shortText : Text(Member(n, "tagline"), 160);
    }

    internal static List<Dictionary<string, object?>> Cards(IEnumerable<JsonElement> resources)
    {
        var cards = new List<Dictionary<string, object?>>();
        foreach (var resource in resources)
            if (Card(resource) is { } card && card["title"] is string { Length: > 0 }) cards.Add(card);
        return cards;
    }

    internal static Dictionary<string, object?>? Track(JsonElement resource, string? fallbackImage, (string Uri, string Name)? fallbackAlbum)
    {
        if (resource.ValueKind != JsonValueKind.Object || Attributes(resource) is not { } attrs) return null;
        var type = Text(Member(resource, "type"), 60);
        var artists = new List<Dictionary<string, object?>>();
        foreach (var artist in Rel(resource, "artists"))
        {
            var name = Attributes(artist) is { } aa ? Text(Member(aa, "name"), 120) : "";
            if (name.Length > 0) artists.Add(new() { ["uri"] = UriOf(artist), ["name"] = name });
        }
        if (artists.Count == 0 && AttrText(resource, "artistName", 120) is { Length: > 0 } artistName)
            artists.Add(new() { ["uri"] = "", ["name"] = artistName });
        Dictionary<string, object?>? album = null;
        var albumResource = Rel(resource, "albums").FirstOrDefault();
        if (albumResource.ValueKind == JsonValueKind.Object)
        {
            var albumName = Text(Member(Attributes(albumResource) ?? default, "name"), 200);
            album = new() { ["uri"] = UriOf(albumResource), ["name"] = albumName.Length > 0 ? albumName : AttrText(resource, "albumName", 200) };
        }
        else if (fallbackAlbum is { } fallback)
        {
            album = new() { ["uri"] = fallback.Uri, ["name"] = fallback.Name };
        }
        var catalog = CatalogOf(resource);
        var duration = Member(attrs, "durationInMillis") is { ValueKind: JsonValueKind.Number } d && d.TryGetInt64(out var ms) ? ms : 0;
        var track = new Dictionary<string, object?>
        {
            ["uri"] = UriOf(resource),
            ["uid"] = type == "library-songs" ? Text(Member(resource, "id"), 100) : "",
            ["title"] = AttrText(resource, "name", 200),
            ["artists"] = artists,
            ["album"] = album,
            ["image"] = Artwork(Member(attrs, "artwork")) is { Length: > 0 } own ? own : fallbackImage ?? "",
            ["durationMs"] = duration,
            ["explicit"] = AttrText(resource, "contentRating", 40) == "explicit",
            ["playable"] = Member(attrs, "playParams") is { ValueKind: JsonValueKind.Object } || type == "library-songs",
            ["url"] = Link(Member(attrs, "url") is { ValueKind: JsonValueKind.String } u ? u.GetString() : null
                ?? (catalog is { } c && Attributes(c) is { } ca && Member(ca, "url") is { ValueKind: JsonValueKind.String } cu ? cu.GetString() : null)),
        };
        if (type == "library-songs") track["inLibrary"] = true;
        return track;
    }

    internal static List<Dictionary<string, object?>> Tracks(IEnumerable<JsonElement> resources, string? fallbackImage = null, (string Uri, string Name)? fallbackAlbum = null)
    {
        var tracks = new List<Dictionary<string, object?>>();
        foreach (var resource in resources)
            if (Track(resource, fallbackImage, fallbackAlbum) is { } track) tracks.Add(track);
        return tracks;
    }

    private static readonly (string Trait, string Label)[] TraitLabels =
    [
        ("atmos", "Dolby Atmos"),
        ("hi-res-lossless", "Hi-Res Lossless"),
        ("lossless", "Lossless"),
    ];

    internal static List<string> Badges(JsonElement? attributes)
    {
        var badges = new List<string>();
        if (attributes is not { ValueKind: JsonValueKind.Object } attrs) return badges;
        var traits = new HashSet<string>(StringComparer.Ordinal);
        if (Member(attrs, "audioTraits") is { ValueKind: JsonValueKind.Array } list)
            foreach (var trait in list.EnumerateArray())
                if (trait.ValueKind == JsonValueKind.String) traits.Add(trait.GetString() ?? "");
        foreach (var (trait, label) in TraitLabels)
        {
            if (!traits.Contains(trait)) continue;
            if (trait == "lossless" && traits.Contains("hi-res-lossless")) continue;
            badges.Add(label);
        }
        if (badges.Count == 0 && traits.Contains("spatial")) badges.Add("Spatial Audio");
        if (Member(attrs, "isMasteredForItunes") is { ValueKind: JsonValueKind.True }) badges.Add("Apple Digital Master");
        return badges;
    }

    internal static Dictionary<string, object?> Header(JsonElement resource, bool wide)
    {
        var attrs = Attributes(resource) ?? default;
        var description = "";
        if (attrs.ValueKind == JsonValueKind.Object)
        {
            var desc = Member(attrs, "description");
            description = desc is { } d ? Text(Member(d, "standard"), 400) is { Length: > 0 } standard ? standard : Text(Member(d, "short"), 400) : "";
            if (description.Length == 0 && Member(attrs, "editorialNotes") is { } notes)
                description = Text(Member(notes, "standard"), 400) is { Length: > 0 } ns ? ns : Text(Member(notes, "short"), 400);
        }
        var banner = "";
        if (attrs.ValueKind == JsonValueKind.Object && Member(attrs, "editorialArtwork") is { } artwork)
        {
            foreach (var key in new[] { "bannerUber", "storeFlowcase", "subscriptionHero" })
            {
                banner = Artwork(Member(artwork, key), 1200);
                if (banner.Length > 0) break;
            }
            if (wide && banner.Length > 0)
                banner = Regex.Replace(banner, "/1200x1200[a-z]*\\.", "/1200x400sr.");
        }
        var type = Text(Member(resource, "type"), 60);
        string subtitle;
        if (attrs.ValueKind == JsonValueKind.Object && type.Contains("albums"))
        {
            var parts = new List<string>();
            if (AttrText(resource, "artistName", 120) is { Length: > 0 } artist) parts.Add(artist);
            if (Member(attrs, "genreNames") is { ValueKind: JsonValueKind.Array } genres && genres.EnumerateArray().FirstOrDefault() is { ValueKind: JsonValueKind.String } genre) parts.Add(genre.GetString() ?? "");
            if (AttrText(resource, "releaseDate", 20) is { Length: >= 4 } date) parts.Add(date[..4]);
            subtitle = string.Join(" \u00b7 ", parts);
        }
        else
        {
            subtitle = AttrText(resource, "curatorName", 160);
        }
        var catalog = CatalogOf(resource);
        return new Dictionary<string, object?>
        {
            ["uri"] = UriOf(resource),
            ["title"] = AttrText(resource, "name", 200),
            ["subtitle"] = subtitle.Length <= 160 ? subtitle : subtitle[..160],
            ["description"] = PlainText(description, 400),
            ["image"] = Artwork(Member(attrs, "artwork"), 544) is { Length: > 0 } own ? own
                : catalog is { } c ? Artwork(Member(Attributes(c) ?? default, "artwork"), 544) : "",
            ["banner"] = wide ? banner : "",
            ["url"] = Link(Member(attrs, "url") is { ValueKind: JsonValueKind.String } u ? u.GetString() : null
                ?? (catalog is { } c2 && Attributes(c2) is { } ca && Member(ca, "url") is { ValueKind: JsonValueKind.String } cu ? cu.GetString() : null)),
            ["badges"] = Badges(attrs.ValueKind == JsonValueKind.Object && Member(attrs, "audioTraits") is { ValueKind: JsonValueKind.Array } ? attrs : catalog is { } c3 ? Attributes(c3) : attrs.ValueKind == JsonValueKind.Object ? attrs : null),
        };
    }

    internal static Dictionary<string, object?>? Shelf(string title, IEnumerable<JsonElement> resources)
    {
        var items = Cards(resources);
        if (items.Count > 20) items = items[..20];
        return items.Count > 0 ? new() { ["title"] = title, ["items"] = items } : null;
    }

    internal static string DateText(string? value) =>
        DateTime.TryParse(value, System.Globalization.CultureInfo.InvariantCulture, System.Globalization.DateTimeStyles.None, out var when)
            ? when.ToString("d MMMM yyyy", System.Globalization.CultureInfo.InvariantCulture)
            : "";

    internal static string Minutes(long totalMs)
    {
        var minutes = (long)Math.Round(totalMs / 60000.0);
        return minutes >= 60 ? $"{minutes / 60} hr {minutes % 60} min" : minutes == 1 ? "1 minute" : $"{minutes} minutes";
    }

    internal static (string Sort, string Filter) SongsQuery(string? query)
    {
        var text = Text(query is null ? null : JsonString(query), 200);
        var bar = text.IndexOf('|');
        var sort = bar < 0 ? "" : text[..bar];
        var known = sort is "added" or "title" or "artist" or "album";
        return (known ? sort : "added", bar < 0 ? "" : text[(bar + 1)..].Trim().ToLowerInvariant());
    }

    private static JsonElement JsonString(string value)
    {
        using var doc = JsonDocument.Parse(JsonSerializer.Serialize(value));
        return doc.RootElement.Clone();
    }
}
