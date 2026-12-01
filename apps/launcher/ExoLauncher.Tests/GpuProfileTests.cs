using ExoLauncher.Helpers;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

/// <summary>
/// Ways Exo's GPU profile could go wrong silently:
/// - a card is read as the wrong series (a Ti, SUPER or laptop name, a TITAN,
///   a GTX 900 or workstation card taken for a GeForce 10-50), so it gets
///   DLSS settings it cannot run or the wrong model;
/// - a forced DLSS letter is written under the "Recommended" model profile,
///   where the driver ignores it;
/// - the Streamline overrides are forced on (or reset) for every game, which
///   swaps plug-ins NVIDIA's app replaces only per tested game;
/// - a setting in a real global profile is not decided (neither written nor
///   deliberately left alone);
/// - the frame cap is not under the refresh rate, or not Reflex's;
/// - G-SYNC is missing a switch (full screen and windowed, driver V-Sync, the
///   cap), or No G-SYNC leaves variable refresh, a forced V-Sync or a cap on;
/// - an id the driver does not list is written (it refuses the whole apply);
/// - the shader cache is made smaller than what the user had;
/// - "Applied" shows while the driver holds something else, or a re-apply or
///   a switch of variant overwrites the first backup so Undo cannot get back
///   to the start;
/// - a Radeon or Intel GPU Exo can't reach is told something other than Anti-Lag on (always on, the user's choice), or a frame cap without its fps.
/// </summary>
public sealed class GpuProfileTests
{
    // Every setting id in the RTX 3070 global profile (driver 617.42) the profile was built from, as Profile Inspector exported it.
    private static readonly uint[] Rtx3070Global =
    [
        390467, 983226, 983227, 983295, 1675263, 2166816, 3066610, 5912412, 6505105, 6600001, 6710836, 6710885, 6714153, 6776373,
        6776937, 8102046, 8703344, 9963649, 9963670, 10011052, 11041231, 11250721, 11250737, 11306135, 12991097, 13510289, 14019014,
        14019015, 14366808, 15151633, 15389065, 28027939, 269553971, 269573257, 270198627, 270426537, 271895433, 271965065, 272909380,
        273507943, 274197361, 274606621, 276089202, 276158834, 276495451, 276652957, 276757595, 277041150, 277041152, 277041154,
        277041157, 277041158, 277041162, 277041199, 278196567, 278196727, 278262127, 279476652, 279476686, 279476687, 279951208,
        280859683, 281106605, 281531554, 282245910, 282364549, 282555346, 282663500, 283385329, 283385331, 283385333, 283385334,
        283385335, 283385345, 283385346, 283385347, 283385348, 283958146, 283962569, 284962204, 286335539, 286335574, 294973784,
        538927519, 539527361, 540508738, 543266006, 543959236, 544392611, 545898348, 547222078, 549528094, 550932728, 553505273,
        1343646814, 2966161525,
    ];

    // A driver that lists every id (newer drivers); tests that need a shorter list pass their own.
    private static readonly HashSet<uint> Every = [.. Rtx3070Global, 0xB0D384C0, 0x10308298, 0x000BFA21, StreamlineOverride, 0x10E41E05];

    private const uint SrPreset = 0x10E41DF3, RrPreset = 0x10E41DF7, FgPreset = 0x10E41DF1, SrOverride = 0x10E41E01, FgOverride = 0x10E41E03;
    private const uint StreamlineOverride = 0x10E41E06;
    private const uint LowLatency = 0x0005F543, UltraLowLatency = 0x10835000, PreRendered = 0x007BA09E;

    private static readonly Dictionary<uint, uint?> Nothing = [];

    private static IReadOnlyDictionary<uint, uint?> Profile(int series, long freeGb = 500, IReadOnlySet<uint>? known = null, Dictionary<uint, uint?>? current = null) =>
        GpuProfile.Nvidia(new GpuProfile.Variant(series), freeGb, known ?? Every, current ?? Nothing);

    [Theory]
    [InlineData("NVIDIA GeForce RTX 3070", 30)]
    [InlineData("NVIDIA GeForce RTX 3070Ti", 30)]
    [InlineData("NVIDIA GeForce GTX 1080 Ti", 10)]
    [InlineData("NVIDIA GeForce GTX 1050", 10)]
    [InlineData("NVIDIA GeForce GTX 1660 SUPER", 16)]
    [InlineData("NVIDIA GeForce RTX 2060", 20)]
    [InlineData("NVIDIA GeForce RTX 4090 Laptop GPU", 40)]
    [InlineData("NVIDIA GeForce RTX 5070 Ti", 50)]
    [InlineData("NVIDIA TITAN RTX", 20)]
    [InlineData("NVIDIA TITAN Xp", 10)]
    [InlineData("NVIDIA GeForce GTX 970", null)]
    [InlineData("NVIDIA GeForce GTX TITAN X", null)]
    [InlineData("NVIDIA RTX A4000", 30)]
    [InlineData("NVIDIA Quadro RTX 5000", 20)]
    [InlineData("NVIDIA RTX 4000 Ada Generation", 40)]
    [InlineData("NVIDIA RTX PRO 6000 Blackwell Workstation Edition", 50)]
    [InlineData("NVIDIA GeForce RTX 6080", 50)]
    [InlineData("NVIDIA GeForce MX450", null)]
    [InlineData("AMD Radeon RX 7900 XTX", null)]
    public void ReadsTheSeriesFromTheName(string adapter, int? series) => Assert.Equal(series, GpuProfile.NvidiaSeries(adapter));

    [Theory]
    [InlineData("""{"driver":61742,"gsync":true,"before":{}}""", true)]
    [InlineData("""{"driver":61742,"gsync":false,"before":{}}""", false)]
    [InlineData("""{"driver":61742,"before":{}}""", false)]
    [InlineData("not json", false)]
    public void OnlyABackupFromTheGsyncProfileIsMovedOff(string backup, bool gsync) => Assert.Equal(gsync, GpuProfileService.WasGsync(backup));

    [Fact]
    public void EverySettingOfARealGlobalProfileIsDecided()
    {
        foreach (var series in new[] { 10, 16, 20, 30, 40, 50 })
            {
                var writes = Profile(series);
                // Decided: written, or a rule that keeps it the player's (Smooth Motion, frame generation on GTX), or left alone.
                Assert.All(Rtx3070Global, id => Assert.True(writes.ContainsKey(id) || GpuProfile.Decides(id) || GpuProfile.LeftAlone.Contains(id), $"0x{id:X8} undecided"));
                Assert.DoesNotContain(GpuProfile.LeftAlone, writes.ContainsKey);
            }
    }

    [Fact]
    public void GsyncIsOnForAVariableRefreshScreenAndSyncAndCapAreLeftToGames()
    {
        var writes = GpuProfile.Nvidia(new GpuProfile.Variant(30, Vrr: true), 500, Every, Nothing);
        Assert.Equal(1u, writes[GpuProfile.GsyncFeature]);
        Assert.Equal(1u, writes[GpuProfile.GsyncGlobalMode]);
        Assert.Null(writes[GpuProfile.GsyncAppMode]);
        Assert.Equal(1u, writes[GpuProfile.VrrControl]);
        Assert.Null(writes[GpuProfile.VSync]);
        Assert.Null(writes[GpuProfile.FrameRateLimit]);
        Assert.Null(writes[GpuProfile.FrameRateLimitSlider]);
    }

    [Fact]
    public void WithoutAVariableRefreshScreenNoSyncOrCapSettingIsWrittenOrReset()
    {
        foreach (var series in new[] { 0, 10, 16, 20, 30, 40, 50 })
        {
            var plan = GpuProfile.NvidiaPlan(new GpuProfile.Variant(series, Vrr: false), 500, Every);
            uint[] sync =
            [
                GpuProfile.GsyncFeature, GpuProfile.GsyncGlobalMode, GpuProfile.GsyncAppMode, GpuProfile.VrrControl, GpuProfile.GsyncAppState,
                GpuProfile.GsyncAppRequest, GpuProfile.VSync, GpuProfile.FrameRateLimit, GpuProfile.FrameRateLimitSlider, 0x10835005, 0x10835006, 0x1083502F,
            ];
            Assert.All(sync, id => Assert.DoesNotContain(id, plan.Writes.Keys));
            Assert.All(sync, id => Assert.DoesNotContain(id, plan.Skipped));
            Assert.All(sync, id => Assert.True(GpuProfile.Decides(id)));
        }
    }

    [Fact]
    public void TheGlobalProfileNeverCapsOrForcesVSyncOnAnySeriesOrScreen()
    {
        foreach (var series in new[] { 0, 10, 16, 20, 30, 40, 50 })
            foreach (var vrr in new[] { false, true })
                foreach (var latency in new[] { GpuProfile.LowLatencyOff, GpuProfile.LowLatencyOn, GpuProfile.LowLatencyUltra })
                {
                    var writes = GpuProfile.Nvidia(new GpuProfile.Variant(series, vrr, latency), 500, Every, Nothing);
                    foreach (var id in new uint[] { GpuProfile.VSync, GpuProfile.FrameRateLimit, GpuProfile.FrameRateLimitSlider, 0x10835005, 0x10835006, 0x1083502F })
                        Assert.Null(writes.GetValueOrDefault(id));
                    if (latency != GpuProfile.LowLatencyUltra) Assert.Equal(0u, writes[UltraLowLatency]);
                }
    }

    [Fact]
    public void LowLatencyIsOnNotUltra()
    {
        var writes = Profile(16);
        Assert.Equal(1u, writes[LowLatency]);
        Assert.Equal(0u, writes[UltraLowLatency]);
        Assert.Equal(1u, writes[PreRendered]);
        Assert.False(writes.ContainsKey(0xB0D384C0));           // Smooth Motion is the player's: never touched
    }

    [Fact]
    public void NeverWritesAnIdTheDriverDoesNotList()
    {
        var known = new HashSet<uint>(Every);
        known.Remove(GpuProfile.FrameRateLimit);
        known.Remove(FgPreset);
        known.Remove(LowLatency);
        var writes = Profile(40, known: known);
        Assert.All(writes.Keys, id => Assert.Contains(id, known));
    }

    [Fact]
    public void DlssFollowsTheSeries()
    {
        foreach (var rtxSeries in new[] { 20, 30, 40, 50 })
        {
            var rtx = Profile(rtxSeries);
            var fp8 = rtxSeries >= 40;
            Assert.Equal(fp8 ? 0x00FFFFFFu : 11u, rtx[SrPreset]); // Recommended on RTX 40/50, K before
            Assert.Equal(fp8 ? 0x00FFFFFFu : 6u, rtx[RrPreset]);  // Recommended (F today) on RTX 40/50, F before
            Assert.Equal(2u, rtx[GpuProfile.ModelPresetProfile]); // Custom: forced letters apply only under it
            Assert.Equal(1u, rtx[FgPreset]);                      // A, the quality preset
            Assert.Equal(1u, rtx[SrOverride]);                    // newest DLLs
            Assert.Equal(1u, rtx[FgOverride]);
            // Streamline overrides are never written or reset: NVIDIA's app sets them per game.
            Assert.False(rtx.ContainsKey(StreamlineOverride));
            Assert.False(rtx.ContainsKey(0x10E41E05));
            Assert.True(GpuProfile.Decides(StreamlineOverride));
        }
        foreach (var gtx in new[] { 10, 16, 0 })
        {
            var writes = Profile(gtx);
            Assert.All(new[] { SrPreset, RrPreset, SrOverride, GpuProfile.ModelPresetProfile }, id => Assert.Null(writes[id]));
            Assert.False(writes.ContainsKey(FgPreset));
            Assert.False(writes.ContainsKey(FgOverride));
        }
    }

    // Ways the shader cache can go wrong: Unlimited on a drive with no room (a game fills it and the disk runs out); a cap
    // on a drive with room (other games' shaders are evicted); a driver default written where room is plenty.
    [Fact]
    public void ShaderCacheIsUnlimitedOnlyWithFiftyGigabytesFree()
    {
        Assert.Equal(GpuProfile.CacheUnlimited, Profile(30, freeGb: 500)[GpuProfile.ShaderCacheSize]);
        Assert.Equal(GpuProfile.CacheUnlimited, Profile(30, freeGb: 50)[GpuProfile.ShaderCacheSize]);
        // Short of 50 GB the driver's default is written (null), whatever the cache was before.
        Assert.Null(Profile(30, freeGb: 49)[GpuProfile.ShaderCacheSize]);
        Assert.Null(Profile(30, freeGb: 20, current: new() { [GpuProfile.ShaderCacheSize] = GpuProfile.CacheUnlimited })[GpuProfile.ShaderCacheSize]);
        Assert.Null(Profile(30, freeGb: 0)[GpuProfile.ShaderCacheSize]);
    }

    [Fact]
    public void StatusComparesEveryValue()
    {
        var writes = GpuProfile.Nvidia(new GpuProfile.Variant(30, Vrr: true), 500, Every, Nothing);
        var held = new Dictionary<uint, uint?>(writes);
        Assert.Equal("applied", GpuProfile.Status(writes, held, applied: true));
        Assert.Equal("applied", GpuProfile.Status(writes, held, applied: false));

        // A driver update turned G-SYNC back off.
        var moved = new Dictionary<uint, uint?>(held) { [GpuProfile.GsyncFeature] = 0u };
        Assert.Equal("changed", GpuProfile.Status(writes, moved, applied: true));
        Assert.Equal("ready", GpuProfile.Status(writes, moved, applied: false));

        // "Driver default" is the profile's value: an id the driver holds nothing for matches.
        var plain = Profile(30);
        Assert.Equal("applied", GpuProfile.Status(plain, plain.Where(write => write.Value is not null).ToDictionary(), applied: true));
    }

    [Fact]
    public void ReapplyAndVariantSwitchKeepTheFirstBackup()
    {
        var first = GpuProfile.MergeBackup(null, new Dictionary<uint, uint?> { [1] = 60, [2] = null }, [1u, 2u]);
        Assert.Equal(new Dictionary<uint, uint?> { [1] = 60, [2] = null }, first);
        // After apply the driver holds Exo's values; a re-apply with one new id keeps the originals.
        var again = GpuProfile.MergeBackup(first, new Dictionary<uint, uint?> { [1] = 157, [2] = 1, [3] = 7 }, [1u, 2u, 3u]);
        Assert.Equal(new Dictionary<uint, uint?> { [1] = 60, [2] = null, [3] = 7 }, again);
    }

    [Fact]
    public void AmdAndIntelOutOfReachAreShownNotWritten()
    {
        var amd = GpuProfile.Amd([("Anti-Lag", "Off"), ("Radeon Chill", "On"), ("Wait for Vertical Refresh", "Always on")]);
        var intel = GpuProfile.Intel();
        Assert.Equal("Off", amd.Single(item => item.Key == "antiLag").Current);
        Assert.Equal("On", amd.Single(item => item.Key == "antiLag").Value);
        Assert.DoesNotContain(amd, item => item.Key == "frameCap");
        Assert.Equal("Off, unless application specifies", amd.Single(item => item.Key == "vsync").Value);
        Assert.Equal("Always on", amd.Single(item => item.Key == "vsync").Current);
        Assert.DoesNotContain(intel, item => item.Key == "frameCap");
        Assert.Equal("Off", intel.Single(item => item.Key == "endurance").Value);
        Assert.All(intel, item => Assert.Null(item.Current));
    }

    [Theory]
    [InlineData(10)]
    [InlineData(30)]
    [InlineData(50)]
    public void GlobalProfileKeepsAdaptivePowerAndQualityTextureFiltering(int series)
    {
        var profile = Profile(series);
        Assert.Equal(0u, profile[GpuProfile.PowerManagement]);          // global power: Adaptive (per-game max is written by GameGraphicsFeatures and GameSettings.Nvidia)
        Assert.Equal(0u, profile[GpuProfile.TextureFilteringQuality]);  // texture filtering: Quality
        Assert.Equal(3u, profile[0x00EAD189]);                          // compile shaders while idle: High
        Assert.Null(profile[0x10D2BB16]);                               // anisotropic filtering stays the game's own
        Assert.Null(profile[0x000F00BA]);                               // Resizable BAR: NVIDIA's per-game list, old switch
        Assert.Null(profile[0x000BFA21]);                               // and the v2 switch (616.56+)
    }

    [Fact]
    public void GsyncStaysOnAndSupportsLowLatencyChoicesAndDetails()
    {
        var vrrWrites = GpuProfile.Nvidia(new GpuProfile.Variant(30, Vrr: true, LowLatency: GpuProfile.LowLatencyUltra), 40, Every, Nothing);
        Assert.Equal(1u, vrrWrites[GpuProfile.GsyncFeature]);
        Assert.Equal(1u, vrrWrites[GpuProfile.GsyncGlobalMode]);
        Assert.Null(vrrWrites[GpuProfile.GsyncAppMode]);
        Assert.Equal(1u, vrrWrites[GpuProfile.VrrControl]);
        Assert.Equal(2u, vrrWrites[LowLatency]);
        Assert.Equal(1u, vrrWrites[UltraLowLatency]);
        Assert.Equal(1u, vrrWrites[PreRendered]);
        Assert.Null(vrrWrites[GpuProfile.ShaderCacheSize]); // < 50 GB free defaults shader cache

        var offWrites = GpuProfile.Nvidia(new GpuProfile.Variant(30, Vrr: false, LowLatency: GpuProfile.LowLatencyOff), 100, Every, Nothing);
        Assert.Equal(0u, offWrites[LowLatency]);
        Assert.Equal(0u, offWrites[UltraLowLatency]);
        Assert.Null(offWrites[PreRendered]);

        // Readback infers Low Latency even when EnumAvailableSettingIds omits legacy CPL/ULL ids.
        Assert.Equal(GpuProfile.LowLatencyOn, GpuProfile.InferNvidiaLowLatency(new Dictionary<uint, uint?> { [PreRendered] = 1u }));
        Assert.Equal(GpuProfile.LowLatencyUltra, GpuProfile.InferNvidiaLowLatency(new Dictionary<uint, uint?> { [LowLatency] = 2u }));

        var details = GpuProfile.NvidiaDetails(new GpuProfile.Variant(30, Vrr: true, LowLatency: GpuProfile.LowLatencyOn), 40, vrrWrites, vrrWrites, [], rebar: true);
        Assert.Equal("On", details.Single(d => d.Key == "rebar").Value);
        Assert.Contains("Less than 50 GB free", details.Single(d => d.Key == "shaderCache").Note);
        Assert.Equal("On", details.Single(d => d.Key == "gsync").Value);
        Assert.Equal("Left as it is", GpuProfile.NvidiaDetails(new GpuProfile.Variant(30), 100, offWrites, offWrites, [], rebar: true).Single(d => d.Key == "gsync").Value);
        Assert.Equal("Adaptive", details.Single(d => d.Key == "power").Value);
        Assert.Equal("Quality", details.Single(d => d.Key == "textureFiltering").Value);
    }

    [Theory]
    [InlineData(0u, "Adaptive", "on")]
    [InlineData(1u, "Prefer maximum performance", "changed")]
    [InlineData(5u, "Optimal power", "changed")]
    [InlineData(7u, "Value 7", "changed")]
    public void PowerManagementNamesTargetAndCurrentApart(uint live, string current, string state)
    {
        var writes = GpuProfile.Nvidia(new GpuProfile.Variant(30, Vrr: false, LowLatency: GpuProfile.LowLatencyOn), 100, Every, Nothing);
        var values = new Dictionary<uint, uint?>(writes) { [GpuProfile.PowerManagement] = live };
        var power = GpuProfile.NvidiaDetails(new GpuProfile.Variant(30, Vrr: false, LowLatency: GpuProfile.LowLatencyOn), 100, writes, values, [], rebar: true)
            .Single(d => d.Key == "power");
        Assert.Equal("Adaptive", power.Value);
        Assert.Equal(current, power.Current);
        Assert.Equal(state, power.State);
    }

    [Fact]
    public void Nvidia_profile_leaves_vrr_on_only_for_a_variable_refresh_screen()
    {
        foreach (var series in new[] { 0, 10, 16, 20, 30, 40, 50 })
        {
            Assert.True(GpuProfile.VrrStaysOn(new GpuProfile.Variant(series, Vrr: true)));
            Assert.False(GpuProfile.VrrStaysOn(new GpuProfile.Variant(series, Vrr: false)));
        }
    }

    [Fact]
    public void TheVariableRefreshListsForOtherCardsSayOn()
    {
        Assert.Equal("On", GpuProfile.Amd([]).Single(item => item.Key == "freeSync").Value);
        Assert.Equal("On", GpuProfile.Intel().Single(item => item.Key == "vrr").Value);
    }
}
