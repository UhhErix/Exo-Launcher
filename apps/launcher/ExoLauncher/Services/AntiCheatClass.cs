using System.Text.Json;
using ExoLauncher.Adapters;
using ExoLauncher.Models;

namespace ExoLauncher.Services;

internal enum GameAntiCheatClass
{
    NoAntiCheat,
    OfflineAntiCheat,
    OnlineNonCompetitivePve,
    CompetitivePvpOnline,
}

internal enum DllModPolicy
{
    Allowed,
    AllowedWithOfflineNote,
    OptInWithBanRiskConfirmation,
    Disallowed,
}

internal sealed record AntiCheatClassRule(
    string? GameId,
    string TitleKey,
    GameAntiCheatClass Class,
    string Notes);

internal sealed record LocalGameMetadata(
    IReadOnlyList<int> SteamTagIds,
    IReadOnlyList<string> TagsAndGenres);

internal static class AntiCheatClass
{
    internal const DllModPolicy UnlistedAntiCheatDefault = DllModPolicy.OptInWithBanRiskConfirmation;

    internal static readonly IReadOnlySet<int> CompetitiveSteamTagIds = new HashSet<int>
    {
        1775,
        3878,
        5055,
        176981,
        1718,
        1199779,
    };

    private const long MaxStoreItemsFileBytes = 16L * 1024 * 1024;
    private static readonly Lock StoreItemsGate = new();
    private static string? _storeItemsPath;
    private static long _storeItemsTicks;
    private static Dictionary<string, int[]> _storeItemTags = new(StringComparer.Ordinal);

    internal static readonly IReadOnlyList<AntiCheatClassRule> PerGameTable =
    [
        new("steam:3513350", "wutheringwaves", GameAntiCheatClass.OnlineNonCompetitivePve, "Online gacha/PvE action RPG (Anti-Cheat Expert)."),
        new("local:wuthering-waves", "wutheringwaves", GameAntiCheatClass.OnlineNonCompetitivePve, "Online gacha/PvE action RPG (Anti-Cheat Expert)."),
        new(null, "genshinimpact", GameAntiCheatClass.OnlineNonCompetitivePve, "Online gacha/PvE action RPG (HoYoKProtect)."),
        new(null, "honkaistarrail", GameAntiCheatClass.OnlineNonCompetitivePve, "Online gacha/PvE RPG (HoYoKProtect)."),
        new(null, "zenlesszonezero", GameAntiCheatClass.OnlineNonCompetitivePve, "Online gacha/PvE action RPG (HoYoKProtect)."),
        new(null, "honkaiimpact3rd", GameAntiCheatClass.OnlineNonCompetitivePve, "Online gacha/PvE action game."),
        new(null, "toweroffantasy", GameAntiCheatClass.OnlineNonCompetitivePve, "Online PvE gacha RPG."),
        new(null, "arknightsendfield", GameAntiCheatClass.OnlineNonCompetitivePve, "Online gacha/PvE action RPG."),
        new(null, "punishinggrayraven", GameAntiCheatClass.OnlineNonCompetitivePve, "Online gacha/PvE action RPG."),
        new("steam:230410", "warframe", GameAntiCheatClass.OnlineNonCompetitivePve, "Online co-op PvE shooter."),
        new("steam:238960", "pathofexile", GameAntiCheatClass.OnlineNonCompetitivePve, "Online PvE action RPG."),
        new("steam:2694490", "pathofexile2", GameAntiCheatClass.OnlineNonCompetitivePve, "Online PvE action RPG."),
        new("steam:553850", "helldivers2", GameAntiCheatClass.OnlineNonCompetitivePve, "Online co-op PvE shooter (nProtect GameGuard)."),
        new("steam:2074920", "thefirstdescendant", GameAntiCheatClass.OnlineNonCompetitivePve, "Online co-op PvE shooter (EAC)."),
        new("steam:2246340", "monsterhunterwilds", GameAntiCheatClass.OnlineNonCompetitivePve, "Online co-op PvE action RPG."),
        new("steam:2139460", "oncehuman", GameAntiCheatClass.OnlineNonCompetitivePve, "Online co-op PvE survival RPG (NetEase anti-cheat, listed in AntiCheatCheck.KnownGames)."),
        new("steam:3564740", "wherewindsmeet", GameAntiCheatClass.OnlineNonCompetitivePve, "Single-player and co-op PvE open-world action RPG (NetEase anti-cheat, listed in AntiCheatCheck.KnownGames)."),
        new("steam:1599340", "lostark", GameAntiCheatClass.OnlineNonCompetitivePve, "Online co-op PvE action MMORPG (Easy Anti-Cheat, verified in Steam appinfo)."),
        new("steam:1361210", "warhammer40000darktide", GameAntiCheatClass.OnlineNonCompetitivePve, "4-player online co-op PvE action game (Easy Anti-Cheat)."),
        new("steam:552500", "warhammervermintide2", GameAntiCheatClass.OnlineNonCompetitivePve, "4-player online co-op PvE action game (Easy Anti-Cheat, with Modded Realm)."),
        new("steam:1056640", "phantasystaronline2newgenesis", GameAntiCheatClass.OnlineNonCompetitivePve, "Online co-op PvE action RPG (nProtect GameGuard)."),
        new("steam:216150", "maplestory", GameAntiCheatClass.OnlineNonCompetitivePve, "Online PvE MMORPG (Nexon Game Security)."),
        new("steam:680420", "outriders", GameAntiCheatClass.OnlineNonCompetitivePve, "Online co-op PvE looter-shooter (Easy Anti-Cheat)."),
        new("steam:2668080", "snowbreakcontainmentzone", GameAntiCheatClass.OnlineNonCompetitivePve, "Online single-player and co-op PvE gacha shooter (Anti-Cheat Expert)."),
        new(null, "infinitynikki", GameAntiCheatClass.OnlineNonCompetitivePve, "Online single-player and co-op PvE open-world adventure game (Anti-Cheat Expert)."),

        new("steam:1245620", "eldenring", GameAntiCheatClass.OfflineAntiCheat, "Single-player/offline-capable title shipping EAC."),
        new("steam:2622380", "eldenringnightreign", GameAntiCheatClass.OfflineAntiCheat, "Single-player and co-op PvE action RPG shipping EAC with offline solo play."),
        new("steam:1888160", "armoredcorevifiresofrubicon", GameAntiCheatClass.OfflineAntiCheat, "Single-player/offline-capable title shipping EAC."),
        new("steam:1501750", "lordsofthefallen", GameAntiCheatClass.OfflineAntiCheat, "Single-player and co-op action RPG shipping EAC with offline mode."),
        new("steam:454650", "dragonballxenoverse2", GameAntiCheatClass.OfflineAntiCheat, "Single-player and co-op action RPG shipping EAC with offline play."),
        new("steam:251570", "7daystodie", GameAntiCheatClass.OfflineAntiCheat, "Official offline/no-EAC launch mode supported."),
        new("steam:976730", "halothemasterchiefcollection", GameAntiCheatClass.OfflineAntiCheat, "Official Anti-Cheat Disabled offline campaign mode supported."),

        new("riot:valorant", "valorant", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (Riot Vanguard)."),
        new("riot:league_of_legends", "leagueoflegends", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP MOBA (Riot Vanguard)."),
        new("riot:teamfighttactics", "teamfighttactics", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP autobattler (Riot Vanguard)."),
        new("riot:lion", "2xko", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP fighting game (Riot Vanguard)."),
        new("steam:1938090", "callofdutymodernwarfare4", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (Activision Ricochet)."),
        new("steam:2000950", "callofdutymodernwarfare", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (Activision Ricochet)."),
        new("steam:1962663", "callofdutywarzone", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP battle royale (Activision Ricochet)."),
        new("steam:730", "counterstrike2", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (VAC)."),
        new(null, "cs2", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (VAC)."),
        new("steam:570", "dota2", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP MOBA (VAC)."),
        new("steam:440", "teamfortress2", GameAntiCheatClass.CompetitivePvpOnline, "Online PvP shooter (VAC)."),
        new(null, "tf2", GameAntiCheatClass.CompetitivePvpOnline, "Online PvP shooter (VAC)."),
        new("steam:1422450", "deadlock", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (VAC)."),
        new(null, "fortnite", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP battle royale (EAC / BattlEye)."),
        new("steam:1172470", "apexlegends", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP battle royale (EAC)."),
        new("steam:359550", "tomclancysrainbowsixsiege", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP tactical shooter (BattlEye)."),
        new(null, "rainbowsixsiege", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP tactical shooter (BattlEye)."),
        new(null, "r6siege", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP tactical shooter (BattlEye)."),
        new("roblox:player", "roblox", GameAntiCheatClass.CompetitivePvpOnline, "Online multiplayer platform (Hyperion)."),
        new(null, "overwatch2", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP hero shooter."),
        new(null, "escapefromtarkov", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP extraction shooter (BattlEye)."),
        new(null, "tarkov", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP extraction shooter (BattlEye)."),
        new("steam:2073620", "arenabreakoutinfinite", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP extraction shooter (ACE)."),
        new("steam:2507950", "deltaforce", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (ACE)."),
        new("steam:2943650", "fragpunk", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (NetEase NeacSafe)."),
        new("steam:2767030", "marvelrivals", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP hero shooter (NetEase NeacSafe)."),
        new("epic:575efd0b5dd54429b035ffc8fe2d36d0", "marvelrivals", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP hero shooter (NetEase NeacSafe)."),
        new("steam:2073850", "thefinals", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (EAC)."),
        new("steam:578080", "pubgbattlegrounds", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP battle royale (BattlEye)."),
        new(null, "pubg", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP battle royale (BattlEye)."),
        new("steam:252490", "rust", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP survival (EAC)."),
        new("steam:381210", "deadbydaylight", GameAntiCheatClass.CompetitivePvpOnline, "Online asymmetric PvP (EAC)."),
        new("epic:Sugar", "rocketleague", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP sports game (EAC)."),
        new("steam:252950", "rocketleague", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP sports game (EAC)."),
        new("steam:3472040", "nba2k26", GameAntiCheatClass.CompetitivePvpOnline, "Online competitive sports game (EAC active unless official offline mode chosen)."),
        new("steam:1085660", "destiny2", GameAntiCheatClass.CompetitivePvpOnline, "Online PvP/PvE shooter (BattlEye)."),
        new("steam:1517290", "battlefield2042", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (EA Javelin)."),
        new("steam:2807960", "battlefield6", GameAntiCheatClass.CompetitivePvpOnline, "Competitive PvP shooter (EA Javelin)."),
        new("steam:1551360", "forzahorizon5", GameAntiCheatClass.CompetitivePvpOnline, "Online racing game."),
    ];

    private static readonly Dictionary<string, GameAntiCheatClass> ById = PerGameTable
        .Where(r => !string.IsNullOrEmpty(r.GameId))
        .GroupBy(r => r.GameId!, StringComparer.OrdinalIgnoreCase)
        .ToDictionary(g => g.Key, g => g.First().Class, StringComparer.OrdinalIgnoreCase);

    private static readonly Dictionary<string, GameAntiCheatClass> ByTitle = PerGameTable
        .GroupBy(r => r.TitleKey, StringComparer.Ordinal)
        .ToDictionary(g => g.Key, g => g.First().Class, StringComparer.Ordinal);

    internal static GameAntiCheatClass? ListedClassFor(GameEntry game)
    {
        if (!string.IsNullOrEmpty(game.Id) && ById.TryGetValue(game.Id, out var byId))
            return byId;
        var title = game.Title.AsSpan();
        Span<char> buffer = title.Length <= 256 ? stackalloc char[title.Length] : new char[title.Length];
        var length = title.ToLowerInvariant(buffer);
        var count = 0;
        for (var i = 0; i < length; i++)
            if (char.IsAsciiLetterOrDigit(buffer[i])) buffer[count++] = buffer[i];
        ReadOnlySpan<char> key = buffer[..count];
        if (!key.IsEmpty && ByTitle.GetAlternateLookup<ReadOnlySpan<char>>().TryGetValue(key, out var byTitle))
            return byTitle;
        if (key.StartsWith("callofduty", StringComparison.Ordinal) || key.StartsWith("battlefield", StringComparison.Ordinal))
            return GameAntiCheatClass.CompetitivePvpOnline;
        return null;
    }

    internal static GameAntiCheatClass Classify(GameEntry game, AntiCheatCheck.Answer antiCheat) =>
        Classify(game, antiCheat, ReadLocalMetadata(game));

    internal static GameAntiCheatClass Classify(GameEntry game, AntiCheatCheck.Answer antiCheat, LocalGameMetadata? localMetadata)
    {
        if (AntiCheatCheck.IsRiot(game) || antiCheat.Names.Contains(AntiCheatTree.RiotVanguard))
            return GameAntiCheatClass.CompetitivePvpOnline;

        if (antiCheat.Kind == AntiCheatCheck.Kind.None)
        {
            return string.Equals(antiCheat.Evidence, AntiCheatCheck.WithoutAntiCheatEvidence, StringComparison.Ordinal)
                ? GameAntiCheatClass.OfflineAntiCheat
                : GameAntiCheatClass.NoAntiCheat;
        }

        if (ListedClassFor(game) is { } listed) return listed;

        if (IsUnknownAntiCheat(antiCheat))
            return GameAntiCheatClass.CompetitivePvpOnline;

        if (HasCompetitiveStoreMetadata(localMetadata))
            return GameAntiCheatClass.CompetitivePvpOnline;

        return ClassForPolicy(UnlistedAntiCheatDefault);
    }

    internal static bool IsUnknownAntiCheat(AntiCheatCheck.Answer antiCheat)
    {
        if (antiCheat.Kind is AntiCheatCheck.Kind.Unknown or AntiCheatCheck.Kind.PossiblyVac)
            return true;
        var label = antiCheat.Label;
        if (string.IsNullOrWhiteSpace(label) || IsUnknownAntiCheatLabel(label))
            return true;
        return antiCheat.Names.Any(IsUnknownAntiCheatLabel);
    }

    internal static bool IsUnknownAntiCheatLabel(string? label)
    {
        if (string.IsNullOrWhiteSpace(label)) return true;
        var trimmed = label.Trim();
        if (AntiCheatCheck.IsUnknownLabel(trimmed)
            || string.Equals(trimmed, "Unknown", StringComparison.OrdinalIgnoreCase)
            || string.Equals(trimmed, AntiCheatCheck.SteamListed, StringComparison.OrdinalIgnoreCase)
            || string.Equals(trimmed, AntiCheatCheck.PossiblyVacName, StringComparison.OrdinalIgnoreCase))
        {
            return true;
        }
        return NormalizeMetadataText(trimmed)
            .Split(' ', StringSplitOptions.RemoveEmptyEntries)
            .Any(token => token == "unknown");
    }

    internal static bool HasCompetitiveStoreMetadata(LocalGameMetadata? metadata)
    {
        if (metadata is null) return false;
        if (metadata.SteamTagIds is { Count: > 0 } && metadata.SteamTagIds.Any(CompetitiveSteamTagIds.Contains))
            return true;
        return metadata.TagsAndGenres is { Count: > 0 } && metadata.TagsAndGenres.Any(IsCompetitiveTagOrGenre);
    }

    internal static bool IsCompetitiveTagOrGenre(string? text)
    {
        if (string.IsNullOrWhiteSpace(text)) return false;
        var normalized = NormalizeMetadataText(text);
        if (normalized.Length == 0) return false;
        var tokens = normalized.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        for (var i = 0; i < tokens.Length; i++)
        {
            var token = tokens[i];
            if (token is "pvp" or "competitive" or "moba" or "esport" or "esports" or "battleroyale" or "extractionshooter")
                return true;
            if (i + 1 < tokens.Length)
            {
                var next = tokens[i + 1];
                if ((token == "battle" && next == "royale")
                    || (token == "extraction" && next == "shooter")
                    || (token == "e" && next is "sport" or "sports"))
                {
                    return true;
                }
            }
        }
        return false;
    }

    private static string NormalizeMetadataText(string text)
    {
        var chars = new char[text.Length];
        var len = 0;
        var prevSpace = true;
        foreach (var c in text)
        {
            if (char.IsLetterOrDigit(c))
            {
                chars[len++] = char.ToLowerInvariant(c);
                prevSpace = false;
            }
            else if (!prevSpace)
            {
                chars[len++] = ' ';
                prevSpace = true;
            }
        }
        while (len > 0 && chars[len - 1] == ' ') len--;
        return new string(chars, 0, len);
    }

    internal static LocalGameMetadata ReadLocalMetadata(GameEntry game)
    {
        var tagIds = new List<int>();
        var appId = AntiCheatCheck.SteamAppId(game)?.ToString(System.Globalization.CultureInfo.InvariantCulture);
        if (appId is not null)
        {
            var itemsPath = StoreItemsFile;
            var cachedStoreTags = ReadCachedStoreItemTags(itemsPath, appId);
            if (cachedStoreTags.Length > 0) tagIds.AddRange(cachedStoreTags);
        }

        var textTags = new List<string>();
        var steamWords = SteamAppTags.For(game);
        if (steamWords.Length > 0) textTags.AddRange(steamWords);

        return new LocalGameMetadata(tagIds, textTags);
    }

    internal static int[] ReadCachedStoreItemTags(string itemsFilePath, string appId)
    {
        if (string.IsNullOrWhiteSpace(itemsFilePath) || string.IsNullOrWhiteSpace(appId))
            return [];
        try
        {
            if (!File.Exists(itemsFilePath)) return [];
            var info = new FileInfo(itemsFilePath);
            if (info.Length <= 0 || info.Length > MaxStoreItemsFileBytes) return [];
            var ticks = info.LastWriteTimeUtc.Ticks;
            lock (StoreItemsGate)
            {
                if (!string.Equals(_storeItemsPath, itemsFilePath, StringComparison.OrdinalIgnoreCase) || _storeItemsTicks != ticks)
                {
                    _storeItemTags = ParseStoreItemTags(itemsFilePath);
                    _storeItemsPath = itemsFilePath;
                    _storeItemsTicks = ticks;
                }
                return _storeItemTags.TryGetValue(appId, out var found) ? found : [];
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
        {
            return [];
        }
    }

    private static Dictionary<string, int[]> ParseStoreItemTags(string itemsFilePath)
    {
        var result = new Dictionary<string, int[]>(StringComparer.Ordinal);
        using var stream = new FileStream(itemsFilePath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        using var doc = JsonDocument.Parse(stream);
        if (!TryGetPropertyIgnoreCase(doc.RootElement, "items", out var items) || items.ValueKind != JsonValueKind.Object)
            return result;
        foreach (var entry in items.EnumerateObject())
        {
            if (entry.Value.ValueKind != JsonValueKind.Object) continue;
            if (!TryGetPropertyIgnoreCase(entry.Value, "tags", out var tags) || tags.ValueKind != JsonValueKind.Array) continue;
            var list = new List<int>();
            foreach (var tag in tags.EnumerateArray())
            {
                if (tag.ValueKind == JsonValueKind.Number && tag.TryGetInt32(out var id) && id > 0)
                    list.Add(id);
            }
            if (list.Count > 0) result[entry.Name] = [.. list];
        }
        return result;
    }

    private static bool TryGetPropertyIgnoreCase(JsonElement obj, string name, out JsonElement value)
    {
        if (obj.TryGetProperty(name, out value)) return true;
        foreach (var prop in obj.EnumerateObject())
        {
            if (string.Equals(prop.Name, name, StringComparison.OrdinalIgnoreCase))
            {
                value = prop.Value;
                return true;
            }
        }
        value = default;
        return false;
    }

    private static GameAntiCheatClass ClassForPolicy(DllModPolicy policy) => policy switch
    {
        DllModPolicy.Allowed => GameAntiCheatClass.NoAntiCheat,
        DllModPolicy.AllowedWithOfflineNote => GameAntiCheatClass.OfflineAntiCheat,
        DllModPolicy.OptInWithBanRiskConfirmation => GameAntiCheatClass.OnlineNonCompetitivePve,
        _ => GameAntiCheatClass.CompetitivePvpOnline,
    };

    private static string UnscannedClass(GameEntry game) =>
        ListedClassFor(game) is { } listed ? ToWire(listed) :
        AntiCheatCheck.Quick(game) is not null ? "competitivePvpOnline" : "unknown";

    internal static string WireClass(GameEntry game, AntiCheatCheck.Answer? cachedAnswer)
    {
        if (AntiCheatCheck.IsRiot(game) || cachedAnswer is { Names: var names } && names.Contains(AntiCheatTree.RiotVanguard))
            return "competitivePvpOnline";

        if (cachedAnswer is null or { Kind: AntiCheatCheck.Kind.Unknown })
            return game.UnscannedDisplayClass ??= UnscannedClass(game);

        if (cachedAnswer is { Kind: AntiCheatCheck.Kind.None } clean)
            return ToWire(Classify(game, clean, null));

        return ListedClassFor(game) is { } listed ? ToWire(listed) : ToWire(Classify(game, cachedAnswer.Value));
    }

    private static string StoreItemsFile => Path.Combine(PathHelper.AppDataDir, "store", "items-v3.json");

    private static string ToWire(GameAntiCheatClass acClass) => acClass switch
    {
        GameAntiCheatClass.NoAntiCheat or GameAntiCheatClass.OfflineAntiCheat => "offlineAntiCheat",
        GameAntiCheatClass.OnlineNonCompetitivePve => "onlineNonCompetitivePve",
        _ => "competitivePvpOnline",
    };

    internal static DllModPolicy DllPolicyFor(GameAntiCheatClass acClass) => acClass switch
    {
        GameAntiCheatClass.NoAntiCheat => DllModPolicy.Allowed,
        GameAntiCheatClass.OfflineAntiCheat => DllModPolicy.AllowedWithOfflineNote,
        GameAntiCheatClass.OnlineNonCompetitivePve => DllModPolicy.OptInWithBanRiskConfirmation,
        _ => DllModPolicy.Disallowed,
    };

    internal static bool AllowsAutoInstallDll(GameAntiCheatClass acClass) =>
        acClass == GameAntiCheatClass.NoAntiCheat;

    internal static string BanRiskConfirmation(string gameTitle, string? antiCheatName)
    {
        var title = string.IsNullOrWhiteSpace(gameTitle) ? "This game" : gameTitle.Trim();
        var ac = IsUnknownAntiCheatLabel(antiCheatName)
            ? "anti-cheat"
            : antiCheatName!.Trim();
        return $"{title} runs {ac}. It may object to modified files and your account could be actioned.";
    }
}
