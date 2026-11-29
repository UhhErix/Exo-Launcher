using System.Globalization;
using ExoLauncher.Services.DiscordClient.Voice;

namespace ExoLauncher.Tests;

public sealed class HistoricalBugVoicePropertyTests
{
    private readonly record struct GateCase(
        float MicFloorDb,
        float SpeechMarginOverFloorDb,
        float SpeechSnrDb,
        float NoiseMarginOverFloorDb,
        float NoiseSnrDb);

    private readonly record struct LimiterCase(float CeilingDb, float KneeDb, float Amplitude, ulong FrameSeed);
    private readonly record struct NonFiniteCase(float BadSample, int Index);
    private readonly record struct LevelerCase(float TargetDb, float[] Levels);
    private readonly record struct HealthCase(float BadSample, int Idx, bool FailedFlag);

    [Fact(DisplayName = "Prop [923d8635] VoiceGate noisy USB condenser mic opens on scored speech 2.5..10 dB over floor and stays shut on noise")]
    public void VoiceGateNoisyCondenserSpeechVsNoiseProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "923d8635 (#132)",
                "Voice/VoiceGate",
                "Voice cuts out on noisy USB condenser mics",
                "Scored speech (>0 dB SNR) at 2.5..10 dB over the mic floor opens a shut automatic gate after confirmation, while noise-scored frames (<=0 dB SNR) at <6 dB over the mic floor never open it"),
            trials: 400,
            seed: 0x5647_0001UL,
            gen: rng => new GateCase(
                rng.RangeFloat(-58f, -38f),
                rng.RangeFloat(2.5f, 10f),
                rng.RangeFloat(1.5f, 9f),
                rng.RangeFloat(0f, 5.5f),
                rng.RangeFloat(-12f, 0f)),
            shrink: PropShrink.None,
            edgeCases:
            [
                new GateCase(-48f, 3f, 2f, 4f, -2f),
                new GateCase(-52f, 2.5f, 1f, 5.5f, 0f),
                new GateCase(-40f, 5f, 4f, 3f, -5f),
            ],
            check: c =>
            {
                var rng = new PropRng(0x1234UL);
                var cleanedQuiet = rng.SineStereoFrame(VoiceAudio.FrameFloats, -90f);
                var gate = new VoiceGate();
                for (var i = 0; i < 40; i++)
                {
                    gate.Voiced(cleanedQuiet, automatic: true, threshold: -55, before: c.MicFloorDb, speech: -10f);
                }

                var noiseBefore = c.MicFloorDb + c.NoiseMarginOverFloorDb;
                var noiseCleaned = rng.SineStereoFrame(VoiceAudio.FrameFloats, noiseBefore - 5f);
                for (var i = 0; i < 6; i++)
                {
                    var openedNoise = gate.Voiced(noiseCleaned, automatic: true, threshold: -55, before: noiseBefore, speech: c.NoiseSnrDb);
                    if (openedNoise)
                    {
                        return string.Create(CultureInfo.InvariantCulture, $"noise frame (snr={c.NoiseSnrDb:F2}, margin={c.NoiseMarginOverFloorDb:F2}) opened shut gate");
                    }
                }

                var speechBefore = c.MicFloorDb + c.SpeechMarginOverFloorDb;
                var speechCleaned = rng.SineStereoFrame(VoiceAudio.FrameFloats, MathF.Max(-60f, speechBefore - 4f));
                var openedSpeech = false;
                for (var i = 0; i < 4; i++)
                {
                    if (gate.Voiced(speechCleaned, automatic: true, threshold: -55, before: speechBefore, speech: c.SpeechSnrDb))
                    {
                        openedSpeech = true;
                        break;
                    }
                }
                return openedSpeech
                    ? null
                    : string.Create(CultureInfo.InvariantCulture, $"scored speech (snr={c.SpeechSnrDb:F2}, margin={c.SpeechMarginOverFloorDb:F2}, floor={c.MicFloorDb:F2}) failed to open gate");
            });
    }

    [Fact(DisplayName = "Prop [923d8635] MicCatalog normalizes hyphenated aliases so AU-A04TR never mislabels as AU-A04")]
    public void MicCatalogHyphenatedAliasNormalizationProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "923d8635 (#132)",
                "Voice/MicCatalog",
                "Hyphenated mic aliases silently failed to match normalized device names",
                "Arbitrary casing, hyphen/space/underscore permutations of 'Maono AU-A04TR' always resolve to AU-A04TR rather than AU-A04"),
            trials: 500,
            seed: 0x5647_0002UL,
            gen: rng =>
            {
                var sep1 = rng.Choose<string>(["-", " ", "_", "  "]);
                var sep2 = rng.Choose<string>(["-", " ", "_", "--", " _ "]);
                var raw = $"Maono{sep1}AU{sep2}A04TR";
                return rng.RandomCase(raw);
            },
            shrink: PropShrink.None,
            edgeCases: ["Maono AU-A04TR", "au-a04tr", "MAONO_AU_A04TR", "Maono AU A04TR"],
            check: name =>
            {
                var profile = MicCatalog.Describe(new AudioDevices.MicIdentity(name, name, null, null, null, null, 48000));
                if (!profile.Title.Contains("AU-A04TR", StringComparison.OrdinalIgnoreCase))
                {
                    return $"input {name} resolved to {profile.Title} instead of AU-A04TR";
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [dc328fb0] SoftKneeLimiter caps finite shouts at ceiling without clipping")]
    public void SoftKneeLimiterFiniteCeilingProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "dc328fb0 (#182) / 3.11.0",
                "Voice/SoftKneeLimiter",
                "Clip Guard limiter overshoot on loud shouts or gain spikes",
                "For any finite stereo audio frame from silence to +24 dBFS shouts, SoftKneeLimiter outputs strictly finite samples bounded by CeilingLinear"),
            trials: 400,
            seed: 0x5647_0003UL,
            gen: rng => new LimiterCase(
                rng.RangeFloat(-6f, -0.5f),
                rng.RangeFloat(0f, 12f),
                rng.RangeFloat(0f, 16f),
                rng.NextUInt64()),
            shrink: c => PropShrink.Float(c.Amplitude).Select(a => c with { Amplitude = MathF.Abs(a) }),
            edgeCases:
            [
                new LimiterCase(-1f, 6f, 0f, 1UL),
                new LimiterCase(-1f, 6f, 1f, 2UL),
                new LimiterCase(-1f, 6f, 10f, 3UL),
                new LimiterCase(-3f, 0f, 5f, 4UL),
            ],
            check: c =>
            {
                var limiter = new SoftKneeLimiter(48000, c.CeilingDb, c.KneeDb);
                var ceiling = limiter.CeilingLinear + 1e-4f;
                var localRng = new PropRng(c.FrameSeed);
                var frame = new float[512];
                for (var round = 0; round < 3; round++)
                {
                    for (var i = 0; i < frame.Length; i++)
                    {
                        frame[i] = localRng.RangeFloat(-c.Amplitude, c.Amplitude);
                    }
                    limiter.Process(frame);
                    for (var i = 0; i < frame.Length; i++)
                    {
                        if (!float.IsFinite(frame[i]) || MathF.Abs(frame[i]) > ceiling)
                        {
                            return string.Create(CultureInfo.InvariantCulture, $"sample[{i}]={frame[i]} exceeded ceiling {ceiling}");
                        }
                    }
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [dc328fb0] SoftKneeLimiter must never poison output with NaN on non-finite sample injection")]
    public void SoftKneeLimiterNonFinitePoisoningProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "dc328fb0 (#182)",
                "Voice/SoftKneeLimiter",
                "NaN/Inf upstream audio sample poisoning lookahead limiter gain state",
                "Injecting NaN or +/-Infinity into SoftKneeLimiter must never emit NaN/Inf or permanently corrupt subsequent finite frames"),
            trials: 200,
            seed: 0x5647_0004UL,
            gen: rng => new NonFiniteCase(
                rng.Choose<float>([float.NaN, float.PositiveInfinity, float.NegativeInfinity]),
                rng.NextInt(256)),
            shrink: c => PropShrink.Int(c.Index).Where(i => i >= 0 && i < 256).Select(i => c with { Index = i }),
            edgeCases:
            [
                new NonFiniteCase(float.NaN, 0),
                new NonFiniteCase(float.PositiveInfinity, 0),
                new NonFiniteCase(float.NegativeInfinity, 1),
            ],
            check: c =>
            {
                var limiter = new SoftKneeLimiter(48000);
                var frame = new float[256];
                Array.Fill(frame, 0.25f);
                frame[c.Index] = c.BadSample;
                limiter.Process(frame);

                var followUp = new float[256];
                Array.Fill(followUp, 0.25f);
                limiter.Process(followUp);

                for (var i = 0; i < followUp.Length; i++)
                {
                    if (!float.IsFinite(followUp[i]))
                    {
                        return string.Create(CultureInfo.InvariantCulture, $"limiter state poisoned after {c.BadSample} at idx {c.Index}: follow-up sample[{i}]={followUp[i]}");
                    }
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [dc328fb0] SpeechLeveler and AutoGain keep gain bounded across arbitrary finite speech levels")]
    public void SpeechLevelerAndAutoGainBoundsProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "dc328fb0 (#182) / 3.13.2",
                "Voice/SpeechLeveler-AutoGain",
                "Runaway gain boost or NaN divergence on quiet/loud voices",
                "SpeechLeveler.GainDb stays strictly within [-RangeDb, +RangeDb] and AutoGain.Next stays within [-6 dB, +18 dB] across arbitrary finite/edge dB streams"),
            trials: 500,
            seed: 0x5647_0005UL,
            gen: rng => new LevelerCase(
                rng.RangeFloat(-30f, -14f),
                Enumerable.Range(0, 12).Select(_ => rng.EdgeFloat(-100f, 6f)).ToArray()),
            shrink: PropShrink.None,
            edgeCases:
            [
                new LevelerCase(-24f, [-100f, -70f, -45f, -20f, 0f]),
                new LevelerCase(-22f, [float.NaN, float.NegativeInfinity, -30f]),
            ],
            check: c =>
            {
                var leveler = new SpeechLeveler(c.TargetDb);
                var agc = new AutoGain();
                var rng = new PropRng(0x55AAUL);
                foreach (var db in c.Levels)
                {
                    var agcGain = agc.Next(voiced: true, levelDb: db);
                    if (!float.IsFinite(agcGain))
                    {
                        return string.Create(CultureInfo.InvariantCulture, $"AutoGain.Next returned non-finite {agcGain} for levelDb={db}");
                    }
                    var agcDb = 20f * MathF.Log10(agcGain);
                    if (agcDb < -6.05f || agcDb > 18.05f)
                    {
                        return string.Create(CultureInfo.InvariantCulture, $"AutoGain out of [-6, 18] dB: {agcDb:F2}");
                    }
                    if (float.IsFinite(db) && db <= 12f && db >= -100f)
                    {
                        var frame = rng.SineStereoFrame(320, db);
                        leveler.Process(frame, voiced: true);
                        var gDb = leveler.GainDb;
                        if (!float.IsFinite(gDb) || gDb < -SpeechLeveler.RangeDb - 0.05f || gDb > SpeechLeveler.RangeDb + 0.05f)
                        {
                            return string.Create(CultureInfo.InvariantCulture, $"SpeechLeveler.GainDb out of bounds: {gDb}");
                        }
                    }
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [dc328fb0] VoiceChain.CheckSuppressionHealth catches non-finite output and advances fallback tier")]
    public void VoiceChainCheckSuppressionHealthProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "dc328fb0 (#182)",
                "Voice/VoiceChain",
                "Silent audio collapse or NaN output from broken neural suppressor",
                "CheckSuppressionHealth restores original audio and advances FallbackTier whenever output contains NaN/Inf or stage fails"),
            trials: 300,
            seed: 0x5647_0006UL,
            gen: rng => new HealthCase(
                rng.Choose<float>([float.NaN, float.PositiveInfinity, float.NegativeInfinity]),
                rng.NextInt(VoiceAudio.FrameFloats),
                rng.NextBool()),
            shrink: c => PropShrink.Int(c.Idx).Where(i => i >= 0 && i < VoiceAudio.FrameFloats).Select(i => c with { Idx = i }),
            edgeCases:
            [
                new HealthCase(float.NaN, 0, false),
                new HealthCase(float.PositiveInfinity, VoiceAudio.FrameFloats - 1, false),
                new HealthCase(0f, 0, true),
            ],
            check: c =>
            {
                using var chain = new VoiceChain();
                var before = new float[VoiceAudio.FrameFloats];
                Array.Fill(before, 0.2f);
                var after = new float[VoiceAudio.FrameFloats];
                Array.Fill(after, 0.1f);
                if (!c.FailedFlag) after[c.Idx] = c.BadSample;

                var healthy = chain.CheckSuppressionHealth(before, after, c.FailedFlag, "test-stage");
                if (healthy) return "CheckSuppressionHealth returned true on bad output";
                if (chain.FallbackTier < 1) return "FallbackTier did not advance";
                for (var i = 0; i < after.Length; i++)
                {
                    if (after[i] != before[i]) return $"audio not restored at idx {i}";
                }
                return null;
            });
    }

    [Fact(DisplayName = "Prop [dc328fb0] VoiceTierPolicy never selects unready models and normalizes arbitrary tier strings")]
    public void VoiceTierPolicyInvariantsProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "dc328fb0 (#182)",
                "Voice/VoiceTierPolicy",
                "Selecting missing ONNX model tier or unhandled preference string",
                "NormalizeTier always returns cpu|hq|auto; SelectTier never returns DpdfNet48kHr when hqReady=false, never returns VoxLockTse when voxLockReady=false, and never returns DpdfNetBaseline when baselineReady=false"),
            trials: 1000,
            seed: 0x5647_0007UL,
            gen: rng => (
                Suppressor: rng.Choose<string>(["exo", "exo-dfn3", "standard", "", rng.AsciiString(12)]),
                Tier: rng.Choose<string>(["auto", "cpu", "hq", "studio", "48k", "AUTO", "  HQ  ", rng.AdversarialString(16)]),
                BaselineReady: rng.NextBool(),
                HqReady: rng.NextBool(),
                VoxLockReady: rng.NextBool(),
                Isolation: rng.NextBool(),
                GameFg: rng.NextBool(),
                GpuMs: rng.EdgeDouble(-2.0, 5.0),
                Cores: rng.RangeInt(1, 64)),
            shrink: PropShrink.None,
            check: c =>
            {
                var norm = VoiceTierPolicy.NormalizeTier(c.Tier);
                if (norm is not ("cpu" or "hq" or "auto")) return $"unexpected normalized tier: {norm}";
                var selected = VoiceTierPolicy.SelectTier(
                    c.Suppressor, c.Tier, c.BaselineReady, c.HqReady, c.VoxLockReady, c.Isolation, c.GameFg, c.GpuMs, c.Cores);
                if (selected == VoiceModelTier.DpdfNet48kHr && !c.HqReady) return "selected DpdfNet48kHr while hqReady=false";
                if (selected == VoiceModelTier.VoxLockTse && !c.VoxLockReady) return "selected VoxLockTse while voxLockReady=false";
                if (selected == VoiceModelTier.DpdfNetBaseline && !c.BaselineReady) return "selected DpdfNetBaseline while baselineReady=false";
                if (c.Suppressor == "exo-dfn3" && selected != VoiceModelTier.FallbackDfn3) return "exo-dfn3 did not force FallbackDfn3";
                return null;
            });
    }

    [Fact(DisplayName = "Prop [handoff-2026-11-29] MicSense auto-lifts quiet USB condenser mics at -40 dBFS")]
    public void MicSenseQuietCondenserAutoMissingProperty()
    {
        PropTest.ForAll(
            new PropertySpec(
                "handoff-2026-11-29-part2",
                "Voice/MicSense",
                "Quiet USB condenser mic at -40 dBFS receives 0 dB AutoMissing lift due to strict < -40 boundary",
                "After learning 3s of quiet speaking at -45..-36 dBFS, MicSense.AutoMissing() must provide strictly positive gain bounded by AutoGainCapDb"),
            trials: 100,
            seed: 0x5647_0008UL,
            gen: rng => rng.RangeFloat(-45f, -36f),
            shrink: db => PropShrink.Float(db).Where(v => v >= -45f && v <= -36f),
            edgeCases: [-45f, -40f, -38f, -36f],
            check: speechDb =>
            {
                var rng = new PropRng(0xCAFEUL);
                var frame = rng.SineStereoFrame(VoiceAudio.FrameFloats, speechDb);
                var sense = new MicSense();
                for (var i = 0; i < MicSense.Learned + 5; i++)
                {
                    sense.Hear(frame);
                    sense.Judge(speaking: true, shut: false);
                }
                var lift = sense.AutoMissing();
                if (!float.IsFinite(lift) || lift < 0f || lift > MicSense.AutoGainCapDb)
                {
                    return string.Create(CultureInfo.InvariantCulture, $"AutoMissing({speechDb:F2}) out of [0, {MicSense.AutoGainCapDb}]: {lift}");
                }
                if (lift <= 0f)
                {
                    return string.Create(CultureInfo.InvariantCulture, $"quiet mic at {speechDb:F2} dBFS received 0 dB AutoMissing lift (QuietVoiceDb={MicSense.QuietVoiceDb})");
                }
                return null;
            });
    }
}
