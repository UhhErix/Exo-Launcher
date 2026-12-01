using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

internal static class UncappedGames
{
    internal static readonly IReadOnlySet<string> GameIds = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
    {
        "riot:valorant", "riot:league_of_legends", "riot:teamfighttactics", "riot:lion", "steam:730", "steam:1172470",
        "steam:359550", "steam:2357570", "steam:578080", "steam:252950", "epic:Sugar", "steam:2767030", "steam:2073850",
        "steam:1422450",
    };

    internal static readonly HashSet<string> TitleKeys = new(StringComparer.Ordinal)
    {
        "fortnite", "valorant", "counterstrike2", "counterstrikeglobaloffensive", "cs2", "apexlegends", "overwatch", "overwatch2",
        "rocketleague", "leagueoflegends", "teamfighttactics", "2xko", "dota2", "marvelrivals", "thefinals", "deadlock",
        "pubg", "pubgbattlegrounds", "playerunknownsbattlegrounds", "haloinfinite", "teamfortress2", "warthunder", "worldoftanks",
        "worldofwarships", "huntshowdown1896", "escapefromtarkov", "arenabreakoutinfinite", "deltaforce", "splitgate",
        "splitgate2", "xdefiant", "smite", "smite2", "paladins", "brawlhalla", "streetfighter6", "tekken8", "mortalkombat1",
        "hearthstone", "strinova", "spectredivide", "arcraiders", "naraka", "narakabladepoint",
    };

    private static readonly string[] Series = ["callofduty", "battlefield", "tomclancysrainbowsixsiege", "rainbowsixsiege"];

    internal static bool ListsTitle(string? title)
    {
        var key = StoreService.TitleKey(title ?? "");
        return key.Length > 0 && (TitleKeys.Contains(key) || Series.Any(series => key.StartsWith(series, StringComparison.Ordinal)));
    }

    internal static bool Lists(string? gameId, string? title, IReadOnlyList<int> steamTags) =>
        gameId is not null && GameIds.Contains(gameId) || ListsTitle(title) || FluidMotionFrames.CompetitiveByTags(steamTags);
}
