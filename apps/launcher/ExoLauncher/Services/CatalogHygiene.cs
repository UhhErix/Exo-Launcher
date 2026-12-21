using System.Buffers;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

/// <summary>
/// The library keeps playable titles. Marketplace junk, engines, and
/// extras stay out unless the user asks for tools.
/// </summary>
internal static class CatalogHygiene
{
    /// <summary>Unreal Marketplace and engine titles by their own names: hidden whether or not anything is installed.</summary>
    private static readonly MarketplaceTerms MarketplaceNeedles = new(
    [
        "actor locker", "auto footstep", "async loading", "ai for npc",
        "metahuman", "loading screen", "unreal engine", "wait for players",
        "sequence manager", "montage sequence", "electric dreams", "code flow",
        "steamworks", "redistributable",
        "quixel", "megascan", "twinmotion", "lyra starter",
        "city sample", "content example", "starter content",
        "vehicle variety", "fab plugin", "unreal marketplace",
    ]);

    /// <summary>
    /// Ordinary words that mark a marketplace asset when nothing is installed, and mean nothing in a game the player has
    /// installed (Blueprint Tycoon, Shader Wars, Editor Simulator are games).
    /// </summary>
    private static readonly MarketplaceTerms MarketplaceWordNeedles = new(
    [
        "plugin", "sample", "starter game", "template", "toolkit", " tool",
        "system c++", "c++", "blueprint", "framework", "editor",
        "optimisation", "optimization", "shader",
    ]);

    private static readonly string[] ToolNeedles =
    [
        "soundtrack", "dedicated server", " server dedicated",
        " - tools", " playtest", "content creator",
        "software development kit", " sdk ", " server ", " dedserver ",
    ];

    private static readonly string[] EpicDropCategories =
    [
        "engine", "engines", "plugin", "plugins", "editor", "editors", "software",
        "assets", "asset", "addons", "digitalextras", "digital extras",
    ];

    /// <summary>
    /// Title words that mark companion content rather than a playable game on an
    /// owned-not-installed shelf. Matched on word boundaries, case-insensitive.
    /// </summary>
    private static readonly string[] OwnedExtraPhrases =
    [
        "bonus content", "artbook", "art book", "soundtrack", "original soundtrack",
        "sdk", "dev kit", "devkit", "development kit", "level editor", "mod tools",
        "modding tools", "mod kit", "modkit", "mod uploader", "benchmark", "test server",
        "public test", "playtest", "dedicated server", "dedserver", "closed beta", "open beta",
        "beta test", "remote console", "redistributable", "redistributables", "demo",
        "digital extras", "making of", "strategy guide",
    ];

    /// <summary>Lower-case letter/digit words; punctuation (including ™ ® : - –) separates words.</summary>
    private static readonly SearchValues<string> WholeExtraPhrases =
        SearchValues.Create(Array.ConvertAll(OwnedExtraPhrases, static phrase => " " + phrase + " "), StringComparison.Ordinal);

    /// <summary>Extras words that are only a marker at the end of a title ("Trailer Park" is a game).</summary>
    private static readonly string[] OwnedExtraSuffixWords =
    [
        "ost", "editor", "server", "trailer", "trailers", "wallpaper", "wallpapers", "tools",
    ];

    /// <summary>
    /// Steam app ids that are Valve/Steamworks plumbing, SDKs, or test apps even
    /// though some carry <c>type=game</c> (480 Spacewar is the Steamworks sample).
    /// </summary>
    private static readonly HashSet<string> SteamNonGameAppIds = new(StringComparer.Ordinal)
    {
        "7", "753", "760", "480", "481", "482", "205", "211", "215", "218", "310", "1007",
        "228980", "243730", "243750", "250820", "1070560", "1391110", "1493710", "1628350",
        "1826330", "1887720", "2180100", "2805730", "4690330",
    };

    public static string NormalizeTitleKey(string? title)
    {
        if (string.IsNullOrWhiteSpace(title)) return "";
        var form = title.Normalize(System.Text.NormalizationForm.FormD);
        var builder = new System.Text.StringBuilder(form.Length);
        foreach (var character in form)
        {
            if (System.Globalization.CharUnicodeInfo.GetUnicodeCategory(character) ==
                System.Globalization.UnicodeCategory.NonSpacingMark)
                continue;
            if (char.IsLetterOrDigit(character)) builder.Append(char.ToLowerInvariant(character));
        }

        return builder.ToString();
    }

    public static bool IsMarketplaceOrEngineTitle(string? title, bool installed = false)
    {
        var t = (title ?? "").ToLowerInvariant();
        if (t.Length == 0) return false;
        var packed = NormalizeTitleKey(title);
        if (packed is "discord" or "epiconlineservices" or "eosoverlay")
            return true;
        var compact = StripSpaces(t);
        return MarketplaceNeedles.Matches(t, compact) ||
               (!installed && MarketplaceWordNeedles.Matches(t, compact));
    }

    public static bool IsToolOrExtraTitle(string? title)
    {
        if (IsDemoTitle(title)) return true;
        var t = (" " + (title ?? "") + " ").ToLowerInvariant();
        foreach (var needle in ToolNeedles)
        {
            if (t.Contains(needle, StringComparison.Ordinal)) return true;
        }

        return false;
    }

    public static bool IsDemoTitle(string? title)
    {
        if (string.IsNullOrEmpty(title)) return false;
        var remaining = title.AsSpan();
        var offset = 0;
        while (remaining.IndexOf("demo", StringComparison.OrdinalIgnoreCase) is var relative && relative >= 0)
        {
            var start = offset + relative;
            var end = start + 4;
            if ((start == 0 || !char.IsLetterOrDigit(title[start - 1])) &&
                (end == title.Length || !char.IsLetterOrDigit(title[end]))) return true;
            offset = end;
            remaining = title.AsSpan(offset);
        }
        return false;
    }

    public static bool IsDedicatedServerTitle(string? title)
    {
        var t = (" " + (title ?? "") + " ").ToLowerInvariant();
        return t.Contains("dedicated server", StringComparison.Ordinal)
               || t.Contains(" server dedicated", StringComparison.Ordinal);
    }

    /// <summary>
    /// Steam type filter. Demos, DLC, advertising, and dedicated servers never
    /// stay. Tools and soundtracks need Show tools; applications remain in the library. Empty type
    /// may stay only on an installed ACF row; uninstalled owned rows need a
    /// real <c>game</c> type.
    /// </summary>
    public static bool KeepSteamType(string? type, bool showTools, bool installed = true)
    {
        var t = (type ?? "").Trim().ToLowerInvariant();
        if (t.Length == 0) return installed;
        if (t is "game") return true;
        if (t is "demo") return false;
        if (t is "dlc" or "advertising") return false;
        if (t is "dedicated server" or "dedicatedserver" or "dedicated_server") return false;
        if (t is "application") return true;
        if (t is "tool" or "music") return showTools;
        return false;
    }

    /// <summary>
    /// Companion content (bonus content, soundtrack, SDK, editor, test server,
    /// wallpaper, trailer, " - Tools" …) on an owned-not-installed shelf.
    /// </summary>
    public static bool IsOwnedExtraTitle(string? title)
    {
        if (string.IsNullOrWhiteSpace(title)) return true;
        var text = title.ToLowerInvariant();
        Span<char> words = text.Length < 256 ? stackalloc char[text.Length + 2] : new char[text.Length + 2];
        var end = 1;
        words[0] = ' ';
        foreach (var ch in text)
        {
            if (char.IsLetterOrDigit(ch)) words[end++] = ch;
            else if (words[end - 1] != ' ') words[end++] = ' ';
        }
        if (end == 1) return true;
        if (words[end - 1] != ' ') words[end++] = ' ';
        if (words[..end].ContainsAny(WholeExtraPhrases)) return true;

        var last = words[..(end - 1)];
        last = last[(last.LastIndexOf(' ') + 1)..];
        foreach (var word in OwnedExtraSuffixWords)
            if (last.SequenceEqual(word)) return true;
        return false;
    }

    public static bool IsSteamNonGameAppId(string? appId) =>
        !string.IsNullOrWhiteSpace(appId) && SteamNonGameAppIds.Contains(appId.Trim());

    /// <summary>
    /// The only Steam rows allowed on the owned-not-installed shelf: appinfo
    /// <c>common/type</c> is exactly <c>game</c>, the app has no
    /// <c>common/parent</c> (companion content), it is not Steamworks plumbing,
    /// and its title is not an extra. Installed rows never use this rule.
    /// </summary>
    public static bool IsOwnedUninstalledSteamGame(string? appId, string? title, string? type, string? parentAppId)
    {
        if (!string.Equals((type ?? "").Trim(), "game", StringComparison.OrdinalIgnoreCase)) return false;
        var parent = (parentAppId ?? "").Trim();
        if (parent.Length > 0 && parent != "0" && !string.Equals(parent, appId?.Trim(), StringComparison.Ordinal))
            return false;
        if (IsSteamNonGameAppId(appId)) return false;
        return !IsOwnedExtraTitle(title);
    }

    public static bool KeepEpicCategories(IReadOnlyList<string> categories)
    {
        if (categories.Count == 0) return false;
        foreach (var category in categories)
        {
            var root = category.Split('/', 2)[0].Trim();
            if (EpicDropCategories.Any(drop => string.Equals(drop, category, StringComparison.OrdinalIgnoreCase) ||
                                               string.Equals(drop, root, StringComparison.OrdinalIgnoreCase)))
                return false;
        }

        return categories.Any(category =>
            string.Equals(category, "game", StringComparison.OrdinalIgnoreCase) ||
            string.Equals(category, "games", StringComparison.OrdinalIgnoreCase));
    }

    /// <summary>
    /// Empty Epic categories are not proof of a game. Installed rows may stay
    /// when the title does not look like an asset pack.
    /// </summary>
    public static bool KeepEpicRow(string? title, IReadOnlyList<string> categories, bool installed = false)
    {
        if (IsMarketplaceOrEngineTitle(title, installed)) return false;
        if (NormalizeTitleKey(title) is "emergence") return false;
        if (IsToolOrExtraTitle(title)) return false;
        if (!installed && IsOwnedExtraTitle(title)) return false;
        if (categories.Count == 0)
            return installed;
        return KeepEpicCategories(categories);
    }

    /// <summary>Steam itself says this row is a game or an application, so a word in its title (Blueprint, Editor, Tool...) proves nothing.</summary>
    public static bool IsConfirmedSteamProduct(GameEntry game) =>
        game.Store == StoreKind.Steam &&
        (string.Equals(game.SteamAppType, "game", StringComparison.OrdinalIgnoreCase) ||
         string.Equals(game.SteamAppType, "application", StringComparison.OrdinalIgnoreCase));

    public static bool KeepLibraryEntry(GameEntry game, bool showTools)
    {
        if (!IsConfirmedSteamProduct(game) && IsMarketplaceOrEngineTitle(game.Title, game.Installed)) return false;
        if (showTools ? IsDemoTitle(game.Title) : IsToolOrExtraTitle(game.Title)) return false;
        if (game.Store == StoreKind.Steam &&
            !KeepSteamType(game.SteamAppType, showTools, game.Installed))
            return false;
        if (IsOwnedNotInstalledShelfRow(game))
        {
            // Owned-not-installed is games only, whatever Show tools says.
            // Steam rows without a manifest path came from the account's
            // license list or the ownership catalog, never from local files.
            return game.Store == StoreKind.Steam
                ? IsOwnedUninstalledSteamGame(game.LaunchTarget, game.Title, game.SteamAppType, game.ParentAppId)
                : !IsOwnedExtraTitle(game.Title);
        }
        return true;
    }

    /// <summary>
    /// A row offered only because the account owns it: not installed and not a
    /// partially installed/manifest-backed row (those carry a path).
    /// </summary>
    private static bool IsOwnedNotInstalledShelfRow(GameEntry game) =>
        !game.Installed &&
        game.Store != StoreKind.Local &&
        string.IsNullOrWhiteSpace(game.Path) &&
        game.EntitlementState != EntitlementState.NotOwned;

    /// <summary>
    /// One row per store id (steam:&lt;appid&gt;, epic:&lt;AppName&gt;). Two apps that
    /// share a title (Prey 2006 and Prey 2017) are two games; rows with no
    /// title are dropped.
    /// </summary>
    public static IReadOnlyList<GameEntry> DeduplicateById(IReadOnlyList<GameEntry> games)
    {
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var kept = new List<GameEntry>(games.Count);
        foreach (var game in games.OrderByDescending(row => row.Installed)
                     .ThenByDescending(row => row.Owned))
        {
            if (NormalizeTitleKey(game.Title).Length == 0 || !seen.Add(game.Id)) continue;
            kept.Add(game);
        }

        return kept;
    }

    /// <summary>
    /// Marketplace needles match with or without spaces so ActorLocker equals
    /// Actor Locker. Leading-space word needles such as " tool" stay exact so
    /// they do not collapse onto Toolkit.
    /// </summary>
    private sealed class MarketplaceTerms(string[] terms)
    {
        private readonly SearchValues<string> _literal = SearchValues.Create(terms, StringComparison.Ordinal);
        private readonly SearchValues<string> _joined = SearchValues.Create(
            terms.Where(term => term.Trim().Any(char.IsWhiteSpace)).Select(StripSpaces).ToArray(),
            StringComparison.Ordinal);

        public bool Matches(string name, string compact) =>
            name.AsSpan().ContainsAny(_literal) || compact.AsSpan().ContainsAny(_joined);
    }

    private static string StripSpaces(string value)
    {
        var length = 0;
        foreach (var c in value)
            if (!char.IsWhiteSpace(c)) length++;
        if (length == value.Length) return value;
        return string.Create(length, value, static (span, text) =>
        {
            var index = 0;
            foreach (var c in text)
                if (!char.IsWhiteSpace(c)) span[index++] = c;
        });
    }
}
