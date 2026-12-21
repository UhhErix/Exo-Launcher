using System.Collections.Concurrent;

namespace ExoLauncher.Adapters;

/// <summary>
/// A Steam app's genres and modes, as the Library's search and Filter menu word them (ui/src/lib/librarySearch.ts ›
/// LIBRARY_TAGS): from appinfo's <c>common/genres</c> (Steam's genre ids) and <c>common/category</c> (its feature ids).
/// Steam's ids have not changed in years; one Exo doesn't know is left out, never guessed.
/// </summary>
internal static class SteamAppTags
{
    /// <summary>The page's order (genres, then modes), so the same app always gives the same string.</summary>
    private static readonly string[] Order =
    [
        "action", "adventure", "rpg", "strategy", "simulation", "racing", "sports", "casual", "indie", "mmo",
        "free to play", "early access", "single-player", "multiplayer", "co-op", "local co-op", "controller",
    ];

    private static readonly Dictionary<int, uint> GenreWords = new()
    {
        [1] = Word("action"), [2] = Word("strategy"), [3] = Word("rpg"), [4] = Word("casual"), [9] = Word("racing"), [18] = Word("sports"), [23] = Word("indie"),
        [25] = Word("adventure"), [28] = Word("simulation"), [29] = Word("mmo"), [37] = Word("free to play"), [70] = Word("early access"),
    };

    /// <summary>Steam's categories: multi-player, single-player, co-op, MMO, shared or split screen, cross-platform
    /// multiplayer, full and partial controller support, online PvP, split-screen PvP, online co-op, split-screen co-op,
    /// LAN PvP, LAN co-op and PvP.</summary>
    private static readonly Dictionary<int, uint> CategoryWords = new()
    {
        [1] = Word("multiplayer"), [2] = Word("single-player"), [9] = Word("co-op"), [20] = Word("mmo") | Word("multiplayer"),
        [24] = Word("local co-op"), [27] = Word("multiplayer"), [28] = Word("controller"), [18] = Word("controller"),
        [36] = Word("multiplayer"), [37] = Word("multiplayer"), [38] = Word("co-op"), [39] = Word("co-op") | Word("local co-op"),
        [47] = Word("multiplayer"), [48] = Word("co-op"), [49] = Word("multiplayer"),
    };

    private static uint Word(string name)
    {
        var bit = Array.IndexOf(Order, name);
        if (bit is < 0 or >= 32) throw new InvalidOperationException(name);
        return 1u << bit;
    }

    internal static uint Genre(int id) => GenreWords.GetValueOrDefault(id);

    internal static uint Category(int id) => CategoryWords.GetValueOrDefault(id);

    // Tens of thousands of apps share a few hundred distinct sets: one string each.
    private static readonly ConcurrentDictionary<uint, string> Interned = new();
    private static readonly ConcurrentDictionary<string, string[]> SplitCache = new(StringComparer.Ordinal);

    /// <summary>The words for these ids, comma-separated in the page's order; "" when none is known.</summary>
    internal static string Words(uint mask)
    {
        if (mask == 0) return "";
        if (Interned.TryGetValue(mask, out var words)) return words;
        return Interned.Count < 4096 ? Interned.GetOrAdd(mask, Join) : Join(mask);
    }

    private static string Join(uint mask)
    {
        return string.Join(',', Order.Where((_, i) => (mask & (1u << i)) != 0));
    }

    internal static string[] Split(string tags) =>
        string.IsNullOrEmpty(tags)
            ? []
            : SplitCache.Count < 4096
                ? SplitCache.GetOrAdd(tags, static t => t.Split(','))
                : tags.Split(',');

    /// <summary>A library card's tags: its Steam app's, or none for a game from another store.</summary>
    internal static string[] For(Models.GameEntry game) =>
        game.Store == Models.StoreKind.Steam && game.Id.StartsWith("steam:", StringComparison.OrdinalIgnoreCase)
            ? SteamAppInfoNames.TagsOf(game.Id.AsSpan("steam:".Length))
            : [];
}
