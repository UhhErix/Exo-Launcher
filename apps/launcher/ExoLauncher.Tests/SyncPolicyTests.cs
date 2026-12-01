using ExoLauncher.Helpers;
using ExoLauncher.Models;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class SyncPolicyTests
{
    private const uint VSync = 0x00A879CF, Cap = 0x10835002, LowLatency = 0x0005F543, Ultra = 0x10835000, PreRendered = 0x007BA09E;
    private const uint VSyncOn = 0x47814940, VSyncOff = 0x08416747;

    public static TheoryData<double> Refreshes => [60, 75, 100, 120, 144, 164, 165, 180, 200, 240, 280, 360, 480, 500, 540, 600, 720, 59.94, 143.98, 164.9, 239.76];

    private static SyncPolicy.Facts Facts(string title, GameAntiCheatClass antiCheat = GameAntiCheatClass.NoAntiCheat, bool profile = false,
        string? id = null, int[]? tags = null, string? choice = null) => new(id, title, tags ?? [], antiCheat, profile, choice);

    private static Dictionary<uint, uint?> Written(SyncClass syncClass, bool vrr, double refresh, FrameGenKind frameGen = FrameGenKind.None) =>
        SyncPolicy.NvidiaValues(syncClass, vrr, refresh, frameGen).ToDictionary(value => value.Id, value => value.Value);

    [Fact]
    public void ThePlayersChoiceBeatsTheListTheAntiCheatClassAndTheProfile()
    {
        Assert.Equal(SyncClass.Synced, SyncPolicy.Decide(Facts("VALORANT", GameAntiCheatClass.CompetitivePvpOnline, choice: SyncPolicy.OverrideSynced)));
        Assert.Equal(SyncClass.Uncapped, SyncPolicy.Decide(Facts("Hell is Us", profile: true, choice: SyncPolicy.OverrideUncapped)));
        Assert.Equal(SyncClass.Unclassified, SyncPolicy.Decide(Facts("Counter-Strike 2", profile: true, choice: SyncPolicy.OverrideLeaveAlone)));
    }

    [Fact]
    public void TheListThenTheProfileDecideAndTheAntiCheatClassDoesNotUncap()
    {
        Assert.Equal(SyncClass.Uncapped, SyncPolicy.Decide(Facts("Counter-Strike 2", profile: true)));
        Assert.Equal(SyncClass.Synced, SyncPolicy.Decide(Facts("Unlisted Arena", GameAntiCheatClass.CompetitivePvpOnline, profile: true)));
        Assert.Equal(SyncClass.Unclassified, SyncPolicy.Decide(Facts("Unlisted Arena", GameAntiCheatClass.CompetitivePvpOnline)));
        Assert.Equal(SyncClass.Synced, SyncPolicy.Decide(Facts("Hell is Us", profile: true)));
        Assert.Equal(SyncClass.Synced, SyncPolicy.Decide(Facts("Wuthering Waves", GameAntiCheatClass.OnlineNonCompetitivePve, profile: true)));
        Assert.Equal(SyncClass.Unclassified, SyncPolicy.Decide(Facts("Warframe", GameAntiCheatClass.OnlineNonCompetitivePve)));
        Assert.Equal(SyncClass.Unclassified, SyncPolicy.Decide(Facts("Indie Raster")));
        Assert.Equal(SyncClass.Unclassified, SyncPolicy.Decide(Facts("")));
    }

    [Fact]
    public void SteamsCompetitiveTagsUncapAGameUnlessItIsPlayedAloneFirst()
    {
        Assert.Equal(SyncClass.Uncapped, SyncPolicy.Decide(Facts("Unlisted Arena", profile: true, tags: [1775, 4182])));
        Assert.Equal(SyncClass.Synced, SyncPolicy.Decide(Facts("Elden Ring", profile: true, tags: [4182, 1775])));
    }

    [Fact]
    public void AnAntiCheatExoCannotNameIsNotUncapped()
    {
        var game = new GameEntry { Id = "steam:999001", Title = "Unlisted Online", Store = StoreKind.Steam, Installed = true };
        var unknown = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], "unknown");
        var possiblyVac = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.PossiblyVac, [AntiCheatCheck.PossiblyVacName], "steam");
        Assert.Equal(SyncClass.Synced, SyncPolicy.Decide(SyncPolicy.FactsFor(game, unknown, hasProfile: true)));
        Assert.Equal(SyncClass.Unclassified, SyncPolicy.Decide(SyncPolicy.FactsFor(game, possiblyVac, hasProfile: false)));
    }

    [Theory]
    [InlineData("steam:1551360", "Forza Horizon 5")]
    [InlineData("steam:1085660", "Destiny 2")]
    [InlineData("steam:252490", "Rust")]
    [InlineData("steam:381210", "Dead by Daylight")]
    [InlineData("roblox:player", "Roblox")]
    [InlineData("steam:3472040", "NBA 2K26")]
    public void ACompetitiveClassThatIsNotOnTheUncappedListStaysCapped(string id, string title)
    {
        var game = new GameEntry { Id = id, Title = title, Store = StoreKind.Steam, Installed = true };
        var found = new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, ["Easy Anti-Cheat"], "files");
        Assert.Equal(SyncClass.Unclassified, SyncPolicy.Decide(SyncPolicy.FactsFor(game, found, hasProfile: false)));
        Assert.Equal(SyncClass.Synced, SyncPolicy.Decide(SyncPolicy.FactsFor(game, found, hasProfile: true)));
    }

    [Theory]
    [InlineData("riot:valorant", "VALORANT")]
    [InlineData(null, "Valorant")]
    [InlineData("riot:league_of_legends", "League of Legends")]
    [InlineData("riot:teamfighttactics", "Teamfight Tactics")]
    [InlineData("riot:lion", "2XKO")]
    [InlineData("steam:730", "Counter-Strike 2")]
    [InlineData(null, "Counter-Strike: Global Offensive")]
    [InlineData(null, "CS2")]
    [InlineData(null, "Fortnite")]
    [InlineData("steam:1172470", "Apex Legends")]
    [InlineData(null, "Apex Legends\u2122")]
    [InlineData("steam:2357570", "Overwatch\u00ae 2")]
    [InlineData(null, "Overwatch")]
    [InlineData(null, "Overwatch 2")]
    [InlineData("steam:359550", "Tom Clancy's Rainbow Six Siege")]
    [InlineData(null, "Tom Clancy's Rainbow Six\u00ae Siege X")]
    [InlineData(null, "Rainbow Six Siege")]
    [InlineData("steam:578080", "PUBG: BATTLEGROUNDS")]
    [InlineData(null, "PUBG")]
    [InlineData(null, "PLAYERUNKNOWN'S BATTLEGROUNDS")]
    [InlineData("steam:252950", "Rocket League")]
    [InlineData("epic:Sugar", "Rocket League\u00ae")]
    [InlineData("steam:2767030", "Marvel Rivals")]
    [InlineData(null, "Marvel Rivals")]
    [InlineData("steam:2073850", "THE FINALS")]
    [InlineData(null, "The Finals")]
    [InlineData("steam:1422450", "Deadlock")]
    [InlineData(null, "Deadlock")]
    public void EveryListedCompetitiveTitleIsUncappedInEveryStoreSpelling(string? id, string title)
    {
        Assert.Equal(SyncClass.Uncapped, SyncPolicy.Decide(Facts(title, profile: true, id: id)));
        Assert.Equal(SyncClass.Uncapped, SyncPolicy.Decide(Facts(title, id: id)));
    }

    [Theory]
    [InlineData(60, 57)]
    [InlineData(75, 72)]
    [InlineData(100, 97)]
    [InlineData(120, 116)]
    [InlineData(144, 138)]
    [InlineData(164, 156)]
    [InlineData(165, 157)]
    [InlineData(180, 171)]
    [InlineData(200, 189)]
    [InlineData(240, 225)]
    [InlineData(280, 259)]
    [InlineData(360, 327)]
    [InlineData(480, 423)]
    [InlineData(500, 439)]
    [InlineData(540, 469)]
    [InlineData(600, 514)]
    [InlineData(720, 600)]
    [InlineData(59.94, 56)]
    [InlineData(143.98, 137)]
    [InlineData(164.9, 156)]
    [InlineData(239.76, 224)]
    public void TheSyncedCapIsTheLowerOfReflexsValueAndThreeUnderRefresh(double refresh, int cap)
    {
        var hz = Math.Floor(refresh);
        Assert.Equal((uint)Math.Min(Math.Floor(hz * 3600 / (hz + 3600)), hz - 3), SyncPolicy.SyncedCap(refresh));
        Assert.Equal((uint)cap, SyncPolicy.SyncedCap(refresh));
    }

    [Theory]
    [MemberData(nameof(Refreshes))]
    public void ASyncedGameGetsVSyncOnTheCapAndLowLatencyOnNeverUltra(double refresh)
    {
        Assert.Equal(new Dictionary<uint, uint?>
        {
            [VSync] = VSyncOn, [Cap] = SyncPolicy.SyncedCap(refresh), [LowLatency] = 1, [Ultra] = 0, [PreRendered] = 1,
        }, Written(SyncClass.Synced, vrr: true, refresh));
    }

    [Theory]
    [MemberData(nameof(Refreshes))]
    public void NothingForAnUncappedOrUnclassifiedGameCapsForcesVSyncOnOrWritesUltra(double refresh)
    {
        Assert.Equal(new Dictionary<uint, uint?> { [VSync] = VSyncOff, [Cap] = 0, [LowLatency] = 1, [Ultra] = 0, [PreRendered] = 1 },
            Written(SyncClass.Uncapped, vrr: true, refresh));
        Assert.Empty(Written(SyncClass.Unclassified, vrr: true, refresh));
        foreach (var syncClass in new[] { SyncClass.Uncapped, SyncClass.Unclassified })
            foreach (var frameGen in Enum.GetValues<FrameGenKind>())
            {
                var values = Written(syncClass, vrr: true, refresh, frameGen);
                Assert.Equal(0u, values.GetValueOrDefault(Cap) ?? 0);
                Assert.NotEqual(VSyncOn, values.GetValueOrDefault(VSync));
                Assert.NotEqual(1u, values.GetValueOrDefault(Ultra));
                Assert.NotEqual(2u, values.GetValueOrDefault(LowLatency));
            }
    }

    [Theory]
    [MemberData(nameof(Refreshes))]
    public void AScreenWithoutVariableRefreshGetsNoSyncWrites(double refresh)
    {
        foreach (var syncClass in Enum.GetValues<SyncClass>())
            foreach (var frameGen in Enum.GetValues<FrameGenKind>())
                Assert.Empty(Written(syncClass, vrr: false, refresh, frameGen));
    }

    [Theory]
    [InlineData(null, false)]
    [InlineData(59186u, false)]
    [InlineData(61663u, false)]
    [InlineData(61664u, true)]
    [InlineData(62140u, true)]
    public void DynamicMultiFrameGenerationTakesACapAndVSyncOnlyFromTheDriverThatAddedThem(uint? driver, bool normal)
    {
        var values = Written(SyncClass.Synced, vrr: true, 164, SyncPolicy.ForDriver(FrameGenKind.DynamicMfg, driver));

        Assert.Equal(normal ? VSyncOn : null, values.GetValueOrDefault(VSync));
        Assert.Equal(normal ? 156u : null, values.GetValueOrDefault(Cap));
        Assert.Equal(1u, values[LowLatency]);
        foreach (var other in new[] { FrameGenKind.None, FrameGenKind.Fsr, FrameGenKind.Other })
            Assert.Equal(other, SyncPolicy.ForDriver(other, driver));
    }

    [Theory]
    [InlineData("NVIDIA GeForce RTX 5080", 61663u, false)]
    [InlineData("NVIDIA GeForce RTX 5080", 62140u, true)]
    [InlineData("NVIDIA GeForce RTX 4070", 62140u, false)]
    [InlineData("NVIDIA GeForce RTX 3070", 62140u, false)]
    public void ControlResonantsFrameGenerationDecidesItsSyncedValues(string gpu, uint driver, bool synced)
    {
        var folder = Path.Combine(Path.GetTempPath(), "exo-sync-control-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(folder);
        try
        {
            File.WriteAllBytes(Path.Combine(folder, "CONTROLResonant.exe"), [0x4D, 0x5A]);
            var game = new GameEntry { Id = "local:control", Title = "CONTROL Resonant", Store = StoreKind.Local, Installed = true, Path = folder };
            var pc = new GameSettings.Pc("nvidia", null, 16, TopRefresh: 164, Gpu: gpu, Vrr: true, NvidiaDriver: driver);

            var values = GameSettings.For(game, pc)!.Sync!.Select(value => value.Id).ToList();

            Assert.Equal(synced, values.Contains(VSync));
            Assert.Equal(synced, values.Contains(Cap));
        }
        finally { DeletionGate.DeleteDirectory(folder, recursive: true); }
    }

    [Fact]
    public void OnlyTheFiveAllowedSettingsAreEverNamed()
    {
        Assert.Equal([VSync, Cap, LowLatency, Ultra, PreRendered], SyncPolicy.NvidiaIds);
        foreach (var syncClass in Enum.GetValues<SyncClass>())
            foreach (var frameGen in Enum.GetValues<FrameGenKind>())
                Assert.All(Written(syncClass, vrr: true, 165, frameGen).Keys, id => Assert.Contains(id, SyncPolicy.NvidiaIds));
    }
}
