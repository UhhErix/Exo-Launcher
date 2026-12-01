using System.Text.RegularExpressions;

namespace ExoLauncher.Helpers;

/// <summary>
/// Exo's NVIDIA global profile: every driver setting it writes, per GeForce
/// series, with G-SYNC on for a screen that can run it. Pure: no driver calls,
/// so every value is tested. docs/architecture/gpu-profiles.md has the full table with
/// the reason and source for each value, and the settings Exo leaves alone.
///
/// Built from a real RTX 3070 global profile (driver 617.42), each setting
/// checked against NVIDIA's NvApiDriverSettings.h (github.com/NVIDIA/nvapi,
/// R615 SDK) and NVIDIA Profile Inspector 3.0.2.3's CustomSettingNames.xml /
/// Reference.xml. A null value is the driver's own default: Exo removes the
/// user's value so NVIDIA's (predefined or built-in) one applies.
///
/// Key sources (October 2026):
/// - DLSS on every RTX card, each feature with the newest DLL and the "Custom" model profile
///   (the only one under which a forced letter applies). Super Resolution: NVIDIA's
///   Recommended on RTX 40/50 (M/L/K per mode, fast with FP8), K on RTX 20/30, where M and L
///   cost 15-30% (techspot.com/article/3080-nvidia-dlss-45-vs-40/, hothardware.com/news/nvidia-dlss-45-benchmarked).
///   Ray Reconstruction: F (DLSS 4.5, second-generation transformer) on RTX 20/30, where NVIDIA's
///   own DLSS-RR guide times it equal to or faster than D/E; Recommended (F today) on RTX 40/50.
///   Frame Generation: A, the quality model; C is cheaper and softer.
/// - Shader cache: Unlimited while the cache's drive has at least 50 GB free (a fixed size
///   lets games evict each other's shaders, which then recompile with stutter: Marvel Rivals'
///   whole set alone is ~80 GB); below that the driver's default.
/// </summary>
internal static partial class GpuProfile
{
    /// <summary>The main screen: its name, current refresh rate, and whether the driver says it can run variable refresh.</summary>
    internal sealed record Screen(string? Name, int RefreshHz, bool Vrr, string? GdiName = null);

    /// <summary>
    /// One AMD or Intel setting, in plain words, next to what their driver holds
    /// (<see cref="Current"/>): what to set by hand on a Radeon whose ADLX, or an Intel GPU whose IGCL, doesn't answer.
    /// </summary>
    internal sealed record Item(string Key, string Label, string Value, string Why, string? Current = null);

    internal const uint GsyncFeature = 0x1094F157, GsyncGlobalMode = 0x1094F1F7, GsyncAppMode = 0x1194F158;
    internal const uint GsyncAppState = 0x10A879CF, GsyncAppRequest = 0x10A879AC, VrrControl = 0x10A879CE;
    internal const uint VSync = 0x00A879CF;
    internal const uint FrameRateLimit = 0x10835002, FrameRateLimitSlider = 0x1083500A;
    internal const uint ModelPresetProfile = 0x00634291;
    internal const uint PowerManagement = 0x1057EB71, TextureFilteringQuality = 0x00CE2691;
    internal const uint ShaderCacheSize = 0x00AC8497, CacheUnlimited = 0xFFFFFFFF;
    internal const string LowLatencyUltra = "ultra";

    internal static bool IsNvidiaLowLatencyChoice(string? choice) => choice is LowLatencyOff or LowLatencyOn or LowLatencyUltra;

    /// <summary>Free space the cache's drive needs for the Unlimited cache; below it the driver's default is written.</summary>
    internal const long UnlimitedMinFreeGb = 50;
    // Preset letters are A = 1 ... O = 15; Recommended lets NVIDIA pick per mode (SR/RR).
    internal const uint PresetA = 1, PresetF = 6, PresetK = 11, Recommended = 0x00FFFFFF;

    /// <summary>What the profile is built for: the GeForce series (0 = not one), whether VRR/G-SYNC should stay on, and the Low Latency choice.</summary>
    internal sealed record Variant(int Series, bool Vrr = false, string LowLatency = LowLatencyOn)
    {
        internal bool Rtx => Series >= 20;
        internal bool Fp8 => Series >= 40;
    }

    /// <summary>
    /// Settings in a stock global profile that Exo leaves exactly as they are:
    /// the control panel's own greyed-out hints (it rewrites them), NVIDIA's private
    /// post-processing flags, and Resizable BAR's size limit (a binary value
    /// Exo's backup cannot hold).
    /// </summary>
    internal static readonly uint[] LeftAlone = [0x000F00FF, 0x00666665, 0x00676635, 0x00676869, 0x10C158AD, 0x11112233, 0x11112256];

    /// <param name="Touches">False: Exo neither writes nor resets the setting for that variant.</param>
    private sealed record Rule(uint Id, Func<Variant, uint?> Value, Func<Variant, bool>? Touches = null);

    private static Rule Set(uint id, uint? value) => new(id, _ => value);
    private static Rule Default(uint id) => new(id, _ => null);
    private static Rule Sync(uint id, uint? value) => new(id, _ => value, v => v.Vrr);
    // Never written nor reset: the value stays the player's (or what NVIDIA's app set).
    private static Rule Leave(uint id) => new(id, _ => null, _ => false);

    // Every setting Exo writes. docs/architecture/gpu-profiles.md gives each one's reason and source.
    private static readonly Rule[] Rules =
    [
        // Latency: Off (0/0/default), On (1/0/1, one queued frame), or Ultra (2/1/1).
        new(GraphicsCatalog.LowLatencyState, v => v.LowLatency == LowLatencyOff ? 0u : v.LowLatency == LowLatencyUltra ? 2u : 1u),
        new(GraphicsCatalog.UltraLowLatency, v => v.LowLatency == LowLatencyUltra ? 1u : 0u),
        new(GraphicsCatalog.PreRenderedFrames, v => v.LowLatency == LowLatencyOff ? null : 1u),
        Default(0x10111133),                                       // VR pre-rendered frames

        Sync(GsyncFeature, 1),
        Sync(GsyncGlobalMode, 1),
        Sync(GsyncAppMode, null),
        Sync(VrrControl, 1),
        Sync(GsyncAppState, null), Sync(GsyncAppRequest, null),
        Set(0x1095F16F, 0),                                        // VRR overlay indicator off

        // V-Sync and the frame cap.
        Sync(VSync, null),
        Default(0x005A375C), Default(0x101AE763),                  // tear control Standard, SLI smooth AFR
        Sync(FrameRateLimit, null), Sync(FrameRateLimitSlider, null),
        Sync(0x10835005, null), Sync(0x10835006, null), Sync(0x1083502F, null),
        Set(0x0064B541, 1),                                        // preferred refresh rate: highest available
        Default(0x00666634), Default(0x201F619F), Default(0x20D690F8), Default(0x20FDD1F9),
        Default(0x10D91A4C), Default(0x10115C89), Default(0x10834FFE),

        // Texture filtering Quality with trilinear and anisotropic sample optimizations;
        // anisotropic filtering and antialiasing stay each game's own.
        Set(TextureFilteringQuality, 0), Set(0x002ECAF2, 0), Set(0x0084CD70, 1), Set(0x00E73211, 1),
        Default(0x101E61A9), Default(0x10D2BB16),
        Default(0x0098C1AC), Default(0x107AFC5B), Default(0x107D639D), Default(0x107EFC5B), Default(0x10D773D2),
        Default(0x10D48A85), Default(0x10ECDB82), Default(0x10FC2D9C), Default(0x2089BF6C), Default(0x1034CB89), Default(0x1074C972),

        // Rendering extras: off unless a game or the NVIDIA app turns them on.
        Default(0x00667329), Default(0x1035DB89), Default(0x1075D972), Default(0x00980881), Default(0x00980896),
        Default(0x10444444), Default(0x00ABAC21), Default(0x00ABAC31), Default(0x01ABAC23),
        Default(0x00D5E9C6), Default(0x00D5E9C7), Default(0x105E2A1D),
        Leave(0xB0D384C0), Leave(0xB0CC0875),                      // Smooth Motion: the player's (adds lag when on)

        // System: NVIDIA's per-game Resizable BAR list, global Power management Adaptive (0 per NPI; per-game max is elsewhere),
        // shader cache on while idle, and compute defaults.
        Default(0x000F00BA), Default(0x000F00BB), Default(0x000BFA21),     // rBAR switch, options, v2 switch (616.56+)
        Default(0x00198FFF), Set(0x00EAD189, 3),                   // shader cache on; compile shaders while idle (High: done sooner)
        Default(0x00211020), Default(0x00C63A79), Default(0x00DB3858), Set(PowerManagement, 0), // global power: Adaptive (per-game max is written by GameGraphicsFeatures and GameSettings.Nvidia)
        Default(0x10ECECC9), Default(0x50166C5E), Default(0x20C1221E),
        Default(0x202888C1), Default(0x209DF23E), Default(0x20378242), Default(0x206194D6), Default(0x206C28C4), Default(0x2072C5A3),

        // DLSS on every RTX card: the newest DLL the driver has for each feature and the best preset
        // per feature for the card. "Custom" on every RTX card: under "Recommended" the driver ignores
        // forced letters (Frame Generation C would never apply). GTX cards (no DLSS) are left as they
        // are. Modes and ratios stay the game's.
        // Super Resolution: RTX 40/50 run M and L fast (FP8), so NVIDIA's Recommended picks per mode;
        // RTX 20/30 lack FP8 (M and L cost 15-30%), so K, the best model they run fast.
        // Ray Reconstruction: F (second-generation transformer) runs as fast as D/E on RTX 20/30 (faster
        // on RTX 20, per NVIDIA's DLSS-RR guide); RTX 40/50 get Recommended (F today, newer models later).
        // Frame Generation: A, the quality model, everywhere; RTX 20/30 mods read the same letter.
        new(ModelPresetProfile, v => v.Rtx ? 2u : null),
        new(0x10E41DF3, v => v.Fp8 ? Recommended : v.Rtx ? PresetK : null), // Super Resolution preset
        new(0x10E41E01, v => v.Rtx ? 1u : null),
        new(0x10E41DF7, v => v.Fp8 ? Recommended : v.Rtx ? PresetF : null), // Ray Reconstruction preset
        new(0x10E41E02, v => v.Rtx ? 1u : null),
        new(0x10E41DF1, v => PresetA, v => v.Rtx),                         // Frame Generation preset
        new(0x10E41E03, v => 1u, v => v.Rtx),                              // Frame Generation: newest DLL
        Default(0x10E41E04), Default(0x10AFB768), Default(0x10BD9423), Default(0x10E41DF5), Default(0x10C7D4A2),
        Leave(0x104D6667), Default(0x10308298), Default(0x10E41DF6),       // multi frame count: the player's
        Leave(0x10E41E06), Leave(0x10E41E05), // Streamline overrides (616.56+): the overrides above work without them; NVIDIA's app sets them only per tested game
    ];

    /// <summary>
    /// The GeForce series whose rules fit an adapter (10, 16, 20, 30, 40, 50); null for cards older
    /// than Pascal and anything that isn't one. A newer GeForce than Exo knows gets the newest rules
    /// (it has everything RTX 50 has); workstation RTX cards get their generation's GeForce rules.
    /// </summary>
    internal static int? NvidiaSeries(string adapter)
    {
        if (WorkstationPattern().Match(adapter) is { Success: true } pro)
            return pro.Groups["turing"].Success ? 20 : pro.Groups["ampere"].Success ? 30 : pro.Groups["ada"].Success ? 40 : 50;
        var match = SeriesPattern().Match(adapter);
        if (match.Success)
        {
            var series = int.Parse(match.Groups[1].Value);
            return series is 10 or 16 or 20 or 30 or 40 or 50 ? series : series > 50 && series < 100 ? 50 : null;
        }
        if (TitanPattern().Match(adapter) is { Success: true } titan)
            return titan.Groups[1].Value.Equals("RTX", StringComparison.OrdinalIgnoreCase) ? 20 : 10;
        return null;
    }

    /// <summary>Whether Exo has a rule for the setting, including ones it deliberately never touches for some variants.</summary>
    internal static bool Decides(uint id) => id == ShaderCacheSize || Rules.Any(rule => rule.Id == id);

    /// <summary>
    /// The profile's rules for one card, in two parts: <see cref="Writes"/> (what Exo sets, null = the driver's default) and
    /// <see cref="Skipped"/> (the ids a rule applies to that this driver does not list, so Exo never writes them and the
    /// profile must not say it did).
    /// </summary>
    internal sealed record Plan(IReadOnlyDictionary<uint, uint?> Writes, IReadOnlyList<uint> Skipped);

    /// <summary>
    /// What the profile asks for on <paramref name="variant"/>, split by whether the driver lists the id: only a listed id is
    /// written (the driver refuses any other), and every id a rule touches that it does not list is reported as skipped.
    /// <paramref name="cacheDriveFreeGb"/> is the free space on the shader cache's drive: the cache is Unlimited only with
    /// at least <see cref="UnlimitedMinFreeGb"/> free (a big game fills a small drive), else the driver's default.
    /// </summary>
    internal static Plan NvidiaPlan(Variant variant, long cacheDriveFreeGb, IReadOnlySet<uint> known)
    {
        var applies = Rules.Where(rule => rule.Touches?.Invoke(variant) ?? true).ToList();
        var writes = applies.Where(rule => known.Contains(rule.Id))
            .ToDictionary(rule => rule.Id, rule => rule.Value(variant));
        var skipped = applies.Where(rule => !known.Contains(rule.Id)).Select(rule => rule.Id).ToList();
        if (known.Contains(ShaderCacheSize))
        {
            // Unlimited: at any fixed size a big game evicts the others' shaders (Marvel Rivals fills ~80 GB alone), and Exo Shaders'
            // warmed caches (Phantom Blade Zero: ~348k pipelines) are lost to eviction. Only with room for that (review 2026-11-09).
            writes[ShaderCacheSize] = cacheDriveFreeGb >= UnlimitedMinFreeGb ? CacheUnlimited : null;
        }
        else skipped.Add(ShaderCacheSize);
        return new Plan(writes, skipped);
    }

    /// <summary>Every write of the profile for <paramref name="variant"/>, only for ids the driver lists (<see cref="NvidiaPlan"/>).</summary>
    internal static IReadOnlyDictionary<uint, uint?> Nvidia(Variant variant, long cacheDriveFreeGb, IReadOnlySet<uint> known, IReadOnlyDictionary<uint, uint?> current) =>
        NvidiaPlan(variant, cacheDriveFreeGb, known).Writes;

    internal static bool VrrStaysOn(Variant variant)
    {
        var values = Rules.Where(rule => rule.Id is GsyncFeature or GsyncGlobalMode or GsyncAppMode or VrrControl)
            .Where(rule => rule.Touches?.Invoke(variant) != false)
            .ToDictionary(rule => rule.Id, rule => rule.Value(variant));
        return values.GetValueOrDefault(GsyncFeature) == 1u
            && values.GetValueOrDefault(VrrControl) == 1u
            && values.GetValueOrDefault(GsyncGlobalMode) is 1u or 2u
            && values.GetValueOrDefault(GsyncAppMode) is null or 1u or 2u;
    }

    /// <summary>
    /// One feature the page names, as this driver really has it: <c>on</c> (every id it needs was written and reads back
    /// what Exo set), <c>off</c> (the driver holds something else), or <c>unavailable</c> (an id it needs was skipped
    /// because this driver does not list it, or refused the write: then it is not off, it is not on this driver at all).
    /// </summary>
    internal sealed record Feature(string Key, string Label, string State);

    internal const string FeatureOn = "on", FeatureOff = "off", FeatureUnavailable = "unavailable";

    /// <summary>The ids each feature the page names needs: low latency mode (the CPL state, Ultra off, one pre-rendered frame) and the DLSS presets.</summary>
    internal static readonly (string Key, string Label, uint[] Ids)[] Named =
    [
        ("lowLatency", "Low latency", [GraphicsCatalog.LowLatencyState, GraphicsCatalog.UltraLowLatency, GraphicsCatalog.PreRenderedFrames]),
        ("dlssPresets", "DLSS presets",
            [ModelPresetProfile, GraphicsCatalog.SrPreset, GraphicsCatalog.SrOverride, GraphicsCatalog.RrPreset, GraphicsCatalog.RrOverride, GraphicsCatalog.FgPreset, GraphicsCatalog.FgOverride]),
    ];

    /// <summary>
    /// What the page may say of each feature it names: from the profile's writes, what the driver holds for them, and the ids
    /// the driver skipped or refused. A feature with nothing written for it here (a GTX card's DLSS) is simply left out.
    /// </summary>
    internal static IReadOnlyList<Feature> Features(IReadOnlyDictionary<uint, uint?> writes, IReadOnlyDictionary<uint, uint?> values, IReadOnlyCollection<uint> notTaken)
    {
        var features = new List<Feature>();
        foreach (var (key, label, ids) in Named)
        {
            // A card the feature is not for (a GTX and DLSS) has the driver's default written for all of it: not named here.
            if (!ids.Any(id => writes.GetValueOrDefault(id) is not null || notTaken.Contains(id))) continue;
            // Every id it needs is one Exo asked the driver for, whether it was written or left out.
            var wanted = ids.Where(id => writes.GetValueOrDefault(id) is not null || notTaken.Contains(id)).ToList();
            // What the driver holds decides first: an id it took and holds another value for is off (it is not fully as Exo
            // set it). Only when every id it took holds what Exo set does a skipped or refused id make the feature not
            // available on this driver.
            var written = wanted.Where(writes.ContainsKey).ToList();
            var state =
                written.Any(id => !EqualityComparer<uint?>.Default.Equals(values.GetValueOrDefault(id), writes[id])) ? FeatureOff
                : wanted.Any(notTaken.Contains) ? FeatureUnavailable
                : FeatureOn;
            features.Add(new Feature(key, label, state));
        }
        return features;
    }

    /// <summary>Per-setting breakdown for ProfileTab: what Exo targets, what the driver holds, and any free-space or driver note.</summary>
    internal sealed record SettingDetail(string Key, string Label, string Value, string? Current, string State, string? Note = null);

    /// <summary>Infers live NVIDIA low latency mode even when EnumAvailableSettingIds omits legacy CPL/ULL ids.</summary>
    internal static string? InferNvidiaLowLatency(IReadOnlyDictionary<uint, uint?> values)
    {
        if (values.TryGetValue(GraphicsCatalog.LowLatencyState, out var cpl) && cpl is { } c)
            return c == 2 ? LowLatencyUltra : c == 1 ? LowLatencyOn : LowLatencyOff;
        if (values.TryGetValue(GraphicsCatalog.UltraLowLatency, out var ull) && ull is { } u)
            return u != 0 ? LowLatencyUltra : values.GetValueOrDefault(GraphicsCatalog.PreRenderedFrames) == 1 ? LowLatencyOn : LowLatencyOff;
        if (values.TryGetValue(GraphicsCatalog.PreRenderedFrames, out var prf) && prf is { } p)
            return p == 1 ? LowLatencyOn : LowLatencyOff;
        return null;
    }

    /// <summary>Builds the structured NVIDIA per-setting breakdown for PC › Graphics › Profile.</summary>
    internal static IReadOnlyList<SettingDetail> NvidiaDetails(
        Variant variant,
        long cacheDriveFreeGb,
        IReadOnlyDictionary<uint, uint?> writes,
        IReadOnlyDictionary<uint, uint?> values,
        IReadOnlyCollection<uint> notTaken,
        bool? rebar)
    {
        string StateOf(params uint[] ids)
        {
            var wanted = ids.Where(id => writes.ContainsKey(id) || notTaken.Contains(id)).ToArray();
            if (wanted.Length == 0) return FeatureUnavailable;
            var written = wanted.Where(writes.ContainsKey).ToArray();
            if (written.Any(id => !EqualityComparer<uint?>.Default.Equals(values.GetValueOrDefault(id), writes[id]))) return "changed";
            return wanted.Any(notTaken.Contains) ? FeatureUnavailable : FeatureOn;
        }
        static string LatencyWord(string? mode) => mode switch
        {
            LowLatencyOff => "Off",
            LowLatencyUltra => "Ultra",
            _ => "On",
        };
        static string PowerWord(uint value) => value switch
        {
            0 => "Adaptive",
            1 => "Prefer maximum performance",
            5 => "Optimal power",
            _ => $"Value {value}",
        };
        var liveLatency = InferNvidiaLowLatency(values);
        var limitedCache = cacheDriveFreeGb < UnlimitedMinFreeGb;
        var list = new List<SettingDetail>
        {
            new("lowLatency", "Low latency mode", LatencyWord(variant.LowLatency), liveLatency is null ? null : LatencyWord(liveLatency), StateOf(GraphicsCatalog.LowLatencyState, GraphicsCatalog.UltraLowLatency, GraphicsCatalog.PreRenderedFrames)),
            new("power", "Power management", "Adaptive", values.TryGetValue(PowerManagement, out var pwr) && pwr is { } pv ? PowerWord(pv) : null, StateOf(PowerManagement)),
            new("textureFiltering", "Texture filtering", "Quality", values.TryGetValue(TextureFilteringQuality, out var tf) && tf is { } tv ? (tv == 0 ? "Quality" : tv == 0x14 ? "High performance" : GraphicsCatalog.ValueOf(TextureFilteringQuality, tv)) : null, StateOf(TextureFilteringQuality)),
            new("shaderCache", "Shader cache", limitedCache ? "Driver default" : "Unlimited",
                values.TryGetValue(ShaderCacheSize, out var sc) ? (sc == CacheUnlimited ? "Unlimited" : sc is null ? "Driver default" : GraphicsCatalog.ValueOf(ShaderCacheSize, sc.Value)) : null,
                StateOf(ShaderCacheSize),
                limitedCache ? $"Less than {UnlimitedMinFreeGb} GB free on cache drive ({cacheDriveFreeGb} GB free); left at driver default" : null),
            new("gsync", "G-SYNC / VRR", variant.Vrr ? "On" : "Left as it is",
                values.TryGetValue(GsyncFeature, out var gs) ? (gs == 1 ? "On" : gs == 0 ? "Off" : null) : null,
                StateOf(GsyncFeature, GsyncGlobalMode, GsyncAppMode, VrrControl)),
            new("dlss", "DLSS overrides", variant.Rtx ? (variant.Fp8 ? "Latest · Recommended" : "Latest · Preset K / F / A") : "Driver default (GTX)", null,
                variant.Rtx ? StateOf(ModelPresetProfile, GraphicsCatalog.SrPreset, GraphicsCatalog.RrPreset, GraphicsCatalog.FgPreset) : FeatureOn),
            new("rebar", "Resizable BAR", rebar switch { true => "On", false => "Off", null => "Unavailable" }, null, rebar is true ? FeatureOn : rebar is false ? FeatureOff : FeatureUnavailable),
        };
        return list;
    }

    /// <summary>applied (the driver holds every write), changed (Exo applied it and something moved since), or ready.</summary>
    internal static string Status<TKey, TValue>(IReadOnlyDictionary<TKey, TValue> writes, IReadOnlyDictionary<TKey, TValue> values, bool applied) where TKey : notnull =>
        writes.All(write => EqualityComparer<TValue>.Default.Equals(values.GetValueOrDefault(write.Key), write.Value)) ? "applied" : applied ? "changed" : "ready";

    /// <summary>
    /// What Undo must put back: the first backup's value for every id it already
    /// holds (a re-apply or a switch of variant never overwrites the original),
    /// what the driver holds now for the rest.
    /// </summary>
    internal static Dictionary<TKey, TValue> MergeBackup<TKey, TValue>(IReadOnlyDictionary<TKey, TValue>? earlier, IReadOnlyDictionary<TKey, TValue> now, IEnumerable<TKey> ids) where TKey : notnull
    {
        var merged = earlier is null ? new Dictionary<TKey, TValue>() : new Dictionary<TKey, TValue>(earlier);
        foreach (var id in ids) merged.TryAdd(id, now.TryGetValue(id, out var value) ? value : default!);
        return merged;
    }

    /// <summary>The Radeon profile as what to set in AMD Software, next to what the driver holds: shown only when Exo can't reach ADLX.</summary>
    internal static IReadOnlyList<Item> Amd(IReadOnlyList<(string Label, string Value)> facts)
    {
        string? Now(string label) => facts.FirstOrDefault(fact => fact.Label == label).Value;
        return
        [
            new("antiLag", "Anti-Lag", "On", "The CPU waits for the GPU instead of queueing frames: less input lag in every game, however it starts. Games with Anti-Lag 2 use their own.", Now("Anti-Lag")),
            new("freeSync", "FreeSync", "On", "Variable refresh removes tearing and stutter inside your screen's range. Set it in AMD Software > Display."),
            new("chill", "Radeon Chill", "Off", "Chill lowers the frame rate to save power, which costs frames and responsiveness.", Now("Radeon Chill")),
            new("boost", "Radeon Boost", "Off", "Boost drops the resolution while you move, which blurs motion.", Now("Radeon Boost")),
            new("enhancedSync", "Enhanced Sync", "Off", "Known to stutter."),
            new("vsync", "Wait for Vertical Refresh", VSyncMode(VSyncGameDecides)!, "Each game's own V-Sync setting decides. Fluid Motion Frames needs it off.", Now("Wait for Vertical Refresh")),
            new("fluidMotion", "Fluid Motion Frames", "Off", "Driver frame generation adds lag to every game. Turn it on only in games where you want it.", Now("Fluid Motion Frames")),
            new("rsr", "Radeon Super Resolution", "Off", "Upscales every game from a lower resolution. A game's own FSR looks better.", Now("Radeon Super Resolution")),
            new("ris", "Radeon Image Sharpening", "Off", "Sharpens every game on top of its own sharpening, which adds halos.", Now("Radeon Image Sharpening")),
        ];
    }

    /// <summary>The Intel profile as what to set in Intel Graphics Software: shown only when Exo can't reach IGCL.</summary>
    internal static IReadOnlyList<Item> Intel() =>
        [
            new("lowLatency", "Low latency mode", "On", "Fewer frames wait for the GPU: less input lag. On with boost also keeps the GPU's clock up, which costs power."),
            new("vrr", "Adaptive Sync", "On", "Variable refresh removes tearing and stutter inside your screen's range."),
            new("endurance", "Endurance Gaming", "Off", "Caps frames on battery to save power, which costs frames and responsiveness."),
            new("sharpening", "Sharpening filter", "Off", "Sharpens every game on top of its own sharpening, which adds halos."),
            new("shaders", "Download prebuilt shaders", "On", "The driver fetches Intel's compiled shaders, so games don't compile them while you play."),
        ];

    [GeneratedRegex(@"\b(?:RTX|GTX)\s*(\d{2})\d{2}(?!\d)", RegexOptions.IgnoreCase)]
    private static partial Regex SeriesPattern();

    [GeneratedRegex(@"\bTITAN\s+(RTX|Xp\b|X\s*\(Pascal\))", RegexOptions.IgnoreCase)]
    private static partial Regex TitanPattern();

    // Quadro RTX (Turing), RTX A-series (Ampere), RTX nnnn Ada, RTX PRO (Blackwell).
    [GeneratedRegex(@"\b(?:(?<turing>Quadro\s+RTX)|(?<ampere>RTX\s+A\d{3,4})|(?<ada>RTX\s+\d{4}\s+Ada)|(?<blackwell>RTX\s+PRO\s+\d{4}))\b", RegexOptions.IgnoreCase)]
    private static partial Regex WorkstationPattern();
}
