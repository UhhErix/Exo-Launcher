using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class AntiCheatClassTests
{
    private static GameEntry Make(string id, string title, StoreKind store = StoreKind.Steam) =>
        new() { Id = id, Title = title, Store = store, Installed = true, Path = @"C:\Games\Dummy" };

    [Theory]
    [InlineData("riot:valorant", "VALORANT", StoreKind.Riot, "Riot Vanguard")]
    [InlineData("riot:league_of_legends", "League of Legends", StoreKind.Riot, "Riot Vanguard")]
    [InlineData("steam:1938090", "Call of Duty: Modern Warfare 4", StoreKind.Steam, "Ricochet")]
    [InlineData("steam:730", "Counter-Strike 2", StoreKind.Steam, "Valve Anti-Cheat")]
    [InlineData("epic:fortnite", "Fortnite", StoreKind.Epic, "Easy Anti-Cheat")]
    [InlineData("steam:1172470", "Apex Legends", StoreKind.Steam, "Easy Anti-Cheat")]
    [InlineData("steam:359550", "Tom Clancy's Rainbow Six Siege", StoreKind.Steam, "BattlEye")]
    [InlineData("roblox:player", "Roblox", StoreKind.Local, "Hyperion")]
    [InlineData("local:tarkov", "Escape from Tarkov", StoreKind.Local, "BattlEye")]
    [InlineData("steam:2943650", "FragPunk", StoreKind.Steam, "NetEase anti-cheat")]
    public void CompetitivePvpOnlineGamesAllowConfigAndDriverOnlyNeverDllMods(string id, string title, StoreKind store, string acName)
    {
        var game = Make(id, title, store);
        var ac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, [acName], "test");

        var acClass = AntiCheatClass.Classify(game, ac);

        Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, acClass);
        Assert.Equal(DllModPolicy.Disallowed, AntiCheatClass.DllPolicyFor(acClass));
        Assert.False(AntiCheatClass.AllowsAutoInstallDll(acClass));
    }

    [Theory]
    [InlineData("steam:3513350", "Wuthering Waves", "Anti-Cheat Expert")]
    [InlineData("local:genshin", "Genshin Impact", "HoYoKProtect")]
    [InlineData("local:hsr", "Honkai: Star Rail", "HoYoKProtect")]
    [InlineData("local:zzz", "Zenless Zone Zero", "HoYoKProtect")]
    [InlineData("steam:230410", "Warframe", "Warframe anti-cheat")]
    public void OnlineNonCompetitivePveGamesAllowConfigByDefaultAndOptInDllBehindBanRiskConfirmation(string id, string title, string acName)
    {
        var game = Make(id, title);
        var ac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, [acName], "test");

        var acClass = AntiCheatClass.Classify(game, ac);

        Assert.Equal(GameAntiCheatClass.OnlineNonCompetitivePve, acClass);
        Assert.Equal(DllModPolicy.OptInWithBanRiskConfirmation, AntiCheatClass.DllPolicyFor(acClass));
        Assert.False(AntiCheatClass.AllowsAutoInstallDll(acClass));
    }

    [Fact]
    public void OfflineAntiCheatGamesAllowDllWithOneTimeNote()
    {
        var nbaOffline = Make("steam:3472040", "NBA 2K26");
        var officialOffline = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.None, [], AntiCheatCheck.WithoutAntiCheatEvidence);
        Assert.Equal(GameAntiCheatClass.OfflineAntiCheat, AntiCheatClass.Classify(nbaOffline, officialOffline));
        Assert.Equal(DllModPolicy.AllowedWithOfflineNote, AntiCheatClass.DllPolicyFor(GameAntiCheatClass.OfflineAntiCheat));
        Assert.False(AntiCheatClass.AllowsAutoInstallDll(GameAntiCheatClass.OfflineAntiCheat));

        var eldenRing = Make("steam:1245620", "ELDEN RING");
        var eac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Easy Anti-Cheat"], "test");
        Assert.Equal(GameAntiCheatClass.OfflineAntiCheat, AntiCheatClass.Classify(eldenRing, eac));
    }

    [Fact]
    public void UnknownAntiCheatGameTreatedAsCompetitivePvpOnline()
    {
        var mystery = Make("steam:987654", "Unknown Online Game");
        var unknown = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], "test");
        var unknownLabel = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Unknown"], "test");
        var possiblyVac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.PossiblyVac, [AntiCheatCheck.PossiblyVacName], "steam");

        Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, AntiCheatClass.Classify(mystery, unknown, null));
        Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, AntiCheatClass.Classify(mystery, unknownLabel, null));
        Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, AntiCheatClass.Classify(mystery, possiblyVac, null));
        Assert.Equal(DllModPolicy.Disallowed, AntiCheatClass.DllPolicyFor(AntiCheatClass.Classify(mystery, unknown, null)));
        Assert.Equal(DllModPolicy.Disallowed, AntiCheatClass.DllPolicyFor(AntiCheatClass.Classify(mystery, unknownLabel, null)));
    }

    [Fact]
    public void CleanGameWithNoAntiCheatAllowsAllRoutes()
    {
        var control = Make("steam:3669870", "CONTROL Resonant");
        var none = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.None, [], "test");

        var acClass = AntiCheatClass.Classify(control, none);
        Assert.Equal(GameAntiCheatClass.NoAntiCheat, acClass);
        Assert.Equal(DllModPolicy.Allowed, AntiCheatClass.DllPolicyFor(acClass));
        Assert.True(AntiCheatClass.AllowsAutoInstallDll(acClass));
    }

    [Fact]
    public void WireClassMapsAllFourHostContractValues()
    {
        var val = Make("riot:valorant", "VALORANT", StoreKind.Riot);
        var wuwa = Make("steam:3513350", "Wuthering Waves");
        var elden = Make("steam:1245620", "ELDEN RING");
        var clean = Make("steam:3669870", "CONTROL Resonant");
        var unscanned = Make("steam:999991", "Mystery Indie");

        Assert.Equal("competitivePvpOnline", AntiCheatClass.WireClass(val, null));
        Assert.Equal("onlineNonCompetitivePve", AntiCheatClass.WireClass(wuwa, new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Anti-Cheat Expert"], "test")));
        Assert.Equal("offlineAntiCheat", AntiCheatClass.WireClass(elden, new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Easy Anti-Cheat"], "test")));
        Assert.Equal("offlineAntiCheat", AntiCheatClass.WireClass(clean, AntiCheatCheck.Answer.Clean));
        Assert.Equal("unknown", AntiCheatClass.WireClass(unscanned, null));
        Assert.Equal("unknown", AntiCheatClass.WireClass(unscanned, new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.Unreadable)));
    }

    [Fact]
    public void PerGameTableIsConsultedBeforeUnknownAntiCheatFallback()
    {
        (string Id, string Title, string UnknownReason, GameAntiCheatClass ExpectedClass, DllModPolicy ExpectedPolicy)[] cases =
        [
            ("steam:3513350", "Wuthering Waves", AntiCheatCheck.Unreadable, GameAntiCheatClass.OnlineNonCompetitivePve, DllModPolicy.OptInWithBanRiskConfirmation),
            ("steam:3513350", "Wuthering Waves", AntiCheatCheck.OutOfTime, GameAntiCheatClass.OnlineNonCompetitivePve, DllModPolicy.OptInWithBanRiskConfirmation),
            ("local:genshin", "Genshin Impact", AntiCheatCheck.NoInstall, GameAntiCheatClass.OnlineNonCompetitivePve, DllModPolicy.OptInWithBanRiskConfirmation),
            ("steam:1245620", "ELDEN RING", AntiCheatCheck.Unreadable, GameAntiCheatClass.OfflineAntiCheat, DllModPolicy.AllowedWithOfflineNote),
            ("steam:2139460", "Once Human", AntiCheatCheck.Unreadable, GameAntiCheatClass.OnlineNonCompetitivePve, DllModPolicy.OptInWithBanRiskConfirmation),
        ];
        foreach (var (id, title, unknownReason, expectedClass, expectedPolicy) in cases)
        {
            var game = Make(id, title);
            var unknown = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], unknownReason);

            var acClass = AntiCheatClass.Classify(game, unknown);

            Assert.Equal(expectedClass, acClass);
            Assert.Equal(expectedPolicy, AntiCheatClass.DllPolicyFor(acClass));
        }
    }

    [Fact]
    public void ADisplayFallbackCannotOutliveItsRowOrMaskNewEvidence()
    {
        var cases = new (string Title, string Expected)[]
        {
            ("Rusty Lake", "unknown"), ("Rust", "competitivePvpOnline"),
            ("Elden Ring", "offlineAntiCheat"), ("Warframe", "onlineNonCompetitivePve"),
            ("Unlisted", "unknown"), ("Battlefield Test", "competitivePvpOnline"),
        };
        var unknown = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.Unreadable);
        var protectedGame = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, [AntiCheatTree.RiotVanguard], "files");
        foreach (var first in cases)
        foreach (var second in cases)
        {
            var old = Make("local:1", first.Title, StoreKind.Local);
            var next = Make(old.Id, second.Title, StoreKind.Local);
            Assert.Equal(first.Expected, AntiCheatClass.WireClass(old, null));
            Assert.Equal(second.Expected, AntiCheatClass.WireClass(next, unknown));
            Assert.Equal("competitivePvpOnline", AntiCheatClass.WireClass(next, protectedGame));
            Assert.Equal("offlineAntiCheat", AntiCheatClass.WireClass(next, AntiCheatCheck.Answer.Clean));
            Assert.Equal(second.Expected, AntiCheatClass.WireClass(next, null));
            Assert.Equal(first.Expected, AntiCheatClass.WireClass(old, unknown));
            Assert.Equal("competitivePvpOnline", AntiCheatClass.WireClass(Make(old.Id, first.Title, StoreKind.Riot), null));
            Assert.Equal("offlineAntiCheat", AntiCheatClass.WireClass(Make("steam:1245620", first.Title), null));
        }
    }

    [Fact]
    public void UnlistedRecognisedAntiCheatUsesNamedDefaultConstant()
    {
        Assert.Equal(DllModPolicy.OptInWithBanRiskConfirmation, AntiCheatClass.UnlistedAntiCheatDefault);

        var unlisted = Make("steam:999888", "Unlisted Online Co-op");
        var eac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Easy Anti-Cheat"], "files");
        var nonCompMetadata = new LocalGameMetadata([1685, 122], ["action", "rpg", "co-op"]);

        var acClass = AntiCheatClass.Classify(unlisted, eac, nonCompMetadata);
        Assert.Equal(GameAntiCheatClass.OnlineNonCompetitivePve, acClass);
        Assert.Equal(AntiCheatClass.UnlistedAntiCheatDefault, AntiCheatClass.DllPolicyFor(acClass));
        Assert.False(AntiCheatClass.AllowsAutoInstallDll(acClass));
    }

    [Fact]
    public void UnknownOrUnidentifiedAntiCheatLabelsAlwaysStayBlockedForUnlistedGames()
    {
        var unlisted = Make("steam:999887", "Mystery Action Game");
        AntiCheatCheck.Answer[] unknownAnswers =
        [
            new(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.Unreadable),
            new(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.OutOfTime),
            new(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.NoInstall),
            new(AntiCheatCheck.Kind.PossiblyVac, [AntiCheatCheck.PossiblyVacName], "steam"),
            new(AntiCheatCheck.Kind.Found, ["Unknown"], "files"),
            new(AntiCheatCheck.Kind.Found, ["unknown"], "files"),
            new(AntiCheatCheck.Kind.Found, ["Unknown Custom AC"], "files"),
            new(AntiCheatCheck.Kind.Found, [AntiCheatCheck.SteamListed], "steam"),
            new(AntiCheatCheck.Kind.Found, [], "files"),
        ];

        foreach (var answer in unknownAnswers)
        {
            var acClass = AntiCheatClass.Classify(unlisted, answer, null);
            Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, acClass);
            Assert.Equal(DllModPolicy.Disallowed, AntiCheatClass.DllPolicyFor(acClass));
        }
    }

    [Fact]
    public void CompetitiveStoreTagIdsKeepUnlistedGamesBlocked()
    {
        var unlisted = Make("steam:999886", "Unlisted Arena Title");
        var eac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Easy Anti-Cheat"], "files");

        int[] blockingTagIds = [1775, 3878, 5055, 176981, 1718, 1199779];
        foreach (var tagId in blockingTagIds)
        {
            var meta = new LocalGameMetadata([19, tagId], []);
            var acClass = AntiCheatClass.Classify(unlisted, eac, meta);
            Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, acClass);
            Assert.Equal(DllModPolicy.Disallowed, AntiCheatClass.DllPolicyFor(acClass));
        }

        int[] pveTagIds = [19, 122, 1685, 3843, 4182, 29482];
        var pveClass = AntiCheatClass.Classify(unlisted, eac, new LocalGameMetadata(pveTagIds, []));
        Assert.Equal(GameAntiCheatClass.OnlineNonCompetitivePve, pveClass);
        Assert.Equal(DllModPolicy.OptInWithBanRiskConfirmation, AntiCheatClass.DllPolicyFor(pveClass));
    }

    [Fact]
    public void CompetitiveStoreTagAndGenreStringsKeepUnlistedGamesBlockedWithoutFalsePositives()
    {
        var unlisted = Make("steam:999885", "Unlisted Shooter Title");
        var battlEye = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["BattlEye"], "files");

        string[] blockingStrings =
        [
            "PvP",
            "Online PvP",
            "competitive",
            "Competitive Multiplayer",
            "eSports",
            "E-Sports",
            "esport",
            "Battle Royale",
            "battle-royale",
            "MOBA",
            "Action MOBA",
            "Extraction Shooter",
            "extraction-shooter",
        ];
        foreach (var tagOrGenre in blockingStrings)
        {
            var meta = new LocalGameMetadata([], [tagOrGenre]);
            var acClass = AntiCheatClass.Classify(unlisted, battlEye, meta);
            Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, acClass);
            Assert.Equal(DllModPolicy.Disallowed, AntiCheatClass.DllPolicyFor(acClass));
        }

        string[] nonBlockingStrings =
        [
            "PvE",
            "Singleplayer",
            "Co-op",
            "Action RPG",
            "Extreme Sports",
            "Open World",
            "Mob",
            "Souls-like",
        ];
        foreach (var tagOrGenre in nonBlockingStrings)
        {
            var meta = new LocalGameMetadata([], [tagOrGenre]);
            var acClass = AntiCheatClass.Classify(unlisted, battlEye, meta);
            Assert.Equal(GameAntiCheatClass.OnlineNonCompetitivePve, acClass);
            Assert.Equal(DllModPolicy.OptInWithBanRiskConfirmation, AntiCheatClass.DllPolicyFor(acClass));
        }
    }

    [Fact]
    public void CachedStoreItemsJsonReadsLocalTagsWithoutNetworkAndBlocksCompetitiveUnlistedGames()
    {
        var tempDir = Path.Combine(Path.GetTempPath(), "exo-ac-items-" + Guid.NewGuid().ToString("N")[..8]);
        Directory.CreateDirectory(tempDir);
        try
        {
            var itemsFile = Path.Combine(tempDir, "items-v3.json");
            File.WriteAllText(itemsFile, """{"country":"US","items":{"991001":{"tags":[19,1199779]},"991002":{"tags":[19,122,1685]}}}""");

            var extractionTags = AntiCheatClass.ReadCachedStoreItemTags(itemsFile, "991001");
            var pveTags = AntiCheatClass.ReadCachedStoreItemTags(itemsFile, "991002");
            var missingTags = AntiCheatClass.ReadCachedStoreItemTags(itemsFile, "991999");

            Assert.Equal([19, 1199779], extractionTags);
            Assert.Equal([19, 122, 1685], pveTags);
            Assert.Empty(missingTags);

            var eac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Easy Anti-Cheat"], "files");
            Assert.Equal(
                GameAntiCheatClass.CompetitivePvpOnline,
                AntiCheatClass.Classify(Make("steam:991001", "Unlisted Extraction"), eac, new LocalGameMetadata(extractionTags, [])));
            Assert.Equal(
                GameAntiCheatClass.OnlineNonCompetitivePve,
                AntiCheatClass.Classify(Make("steam:991002", "Unlisted Co-op RPG"), eac, new LocalGameMetadata(pveTags, [])));
        }
        finally
        {
            try { ExoLauncher.Helpers.DeletionGate.DeleteDirectory(tempDir, recursive: true); } catch { }
        }
    }

    [Fact]
    public void PerGameTableTakesPrecedenceOverCompetitiveTagHeuristicForListedPveAndOfflineGames()
    {
        var eac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Easy Anti-Cheat"], "files");
        var pvpMeta = new LocalGameMetadata([1775], ["PvP"]);

        Assert.Equal(GameAntiCheatClass.OfflineAntiCheat, AntiCheatClass.Classify(Make("steam:1245620", "ELDEN RING"), eac, pvpMeta));
        Assert.Equal(GameAntiCheatClass.OnlineNonCompetitivePve, AntiCheatClass.Classify(Make("steam:2139460", "Once Human"), eac, pvpMeta));
    }

    [Fact]
    public void RiotGamesStayBlockedRegardlessOfUnknownAnswerOrTableOrTitle()
    {
        var riotFolder = new GameEntry { Id = "steam:3513350", Title = "Wuthering Waves", Store = StoreKind.Steam, Installed = true, Path = @"C:\Riot Games\VALORANT" };
        var riotStore = Make("steam:3513350", "Wuthering Waves", StoreKind.Riot);
        var clean = AntiCheatCheck.Answer.Clean;
        var unknown = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.Unreadable);
        var vanguard = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, [AntiCheatTree.RiotVanguard], "files");

        Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, AntiCheatClass.Classify(riotFolder, clean));
        Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, AntiCheatClass.Classify(riotStore, unknown));
        Assert.Equal(GameAntiCheatClass.CompetitivePvpOnline, AntiCheatClass.Classify(Make("steam:3513350", "Wuthering Waves"), vanguard));
        Assert.Equal(DllModPolicy.Disallowed, AntiCheatClass.DllPolicyFor(AntiCheatClass.Classify(riotStore, clean)));
    }

    [Fact]
    public void WidenedPveAndOfflineTableEntriesClassifyAccurately()
    {
        (string Id, string Title, GameAntiCheatClass Expected)[] cases =
        [
            ("steam:2139460", "Once Human", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("steam:3564740", "Where Winds Meet", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("steam:1599340", "Lost Ark", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("steam:1361210", "Warhammer 40,000: Darktide", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("steam:552500", "Warhammer: Vermintide 2", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("steam:1056640", "Phantasy Star Online 2 New Genesis", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("steam:216150", "MapleStory", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("steam:680420", "OUTRIDERS", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("steam:2668080", "Snowbreak: Containment Zone", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("local:infinity-nikki", "Infinity Nikki", GameAntiCheatClass.OnlineNonCompetitivePve),
            ("steam:2622380", "ELDEN RING NIGHTREIGN", GameAntiCheatClass.OfflineAntiCheat),
            ("steam:1501750", "Lords of the Fallen", GameAntiCheatClass.OfflineAntiCheat),
            ("steam:454650", "DRAGON BALL XENOVERSE 2", GameAntiCheatClass.OfflineAntiCheat),
        ];
        var ac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Easy Anti-Cheat"], "files");
        foreach (var (id, title, expected) in cases)
            Assert.Equal(expected, AntiCheatClass.Classify(Make(id, title), ac));
    }

    [Fact]
    public void BanRiskConfirmationNamesGameAndAntiCheatPlainlyWithoutUnknownLabels()
    {
        var text = AntiCheatClass.BanRiskConfirmation("Wuthering Waves", "Anti-Cheat Expert");
        Assert.Contains("Wuthering Waves", text, StringComparison.Ordinal);
        Assert.Contains("Anti-Cheat Expert", text, StringComparison.Ordinal);
        Assert.Contains("modified files", text, StringComparison.OrdinalIgnoreCase);

        var unknownText = AntiCheatClass.BanRiskConfirmation("Wuthering Waves", AntiCheatCheck.Unreadable);
        Assert.Contains("Wuthering Waves", unknownText, StringComparison.Ordinal);
        Assert.DoesNotContain(AntiCheatCheck.Unreadable, unknownText, StringComparison.OrdinalIgnoreCase);
    }
}
