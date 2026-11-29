using ExoLauncher.Models;
using ExoLauncher.Services;
using ExoLauncher.Services.DiscordClient.Voice;

namespace ExoLauncher.Tests;

public class VoiceLabChainTests
{
    [Fact]
    public void VoiceTierPolicySelectsDefaultAutoTierAndRespectsGameGpuBudget()
    {
        Assert.Equal(VoiceModelTier.FallbackDfn3, VoiceTierPolicy.SelectTier(
            "exo", "auto", baselineReady: true, hqReady: false, voxLockReady: false,
            onlyMyVoiceWithIsolation: false, gameInForeground: false, gpuHeadroomMs: 1.0, cpuLogicalCores: 12));

        Assert.Equal(VoiceModelTier.FallbackDfn3, VoiceTierPolicy.SelectTier(
            "exo", "auto", baselineReady: true, hqReady: true, voxLockReady: false,
            onlyMyVoiceWithIsolation: false, gameInForeground: false, gpuHeadroomMs: 1.0, cpuLogicalCores: 12));

        Assert.Equal(VoiceModelTier.FallbackDfn3, VoiceTierPolicy.SelectTier(
            "exo", "auto", baselineReady: true, hqReady: true, voxLockReady: false,
            onlyMyVoiceWithIsolation: false, gameInForeground: true, gpuHeadroomMs: 0.15, cpuLogicalCores: 16));

        Assert.Equal(VoiceModelTier.DpdfNet48kHr, VoiceTierPolicy.SelectTier(
            "exo", "hq", baselineReady: true, hqReady: true, voxLockReady: false,
            onlyMyVoiceWithIsolation: false, gameInForeground: true, gpuHeadroomMs: 0.25, cpuLogicalCores: 16));

        Assert.Equal(VoiceModelTier.DpdfNetBaseline, VoiceTierPolicy.SelectTier(
            "exo", "cpu", baselineReady: true, hqReady: true, voxLockReady: false,
            onlyMyVoiceWithIsolation: false, gameInForeground: false, gpuHeadroomMs: 2.0, cpuLogicalCores: 16));

        Assert.Equal(VoiceModelTier.VoxLockTse, VoiceTierPolicy.SelectTier(
            "exo", "auto", baselineReady: true, hqReady: true, voxLockReady: true,
            onlyMyVoiceWithIsolation: true, gameInForeground: false, gpuHeadroomMs: 1.0, cpuLogicalCores: 12));

        Assert.Equal(VoiceModelTier.FallbackDfn3, VoiceTierPolicy.SelectTier(
            "exo-dfn3", "auto", baselineReady: true, hqReady: true, voxLockReady: true,
            onlyMyVoiceWithIsolation: false, gameInForeground: false, gpuHeadroomMs: 1.0, cpuLogicalCores: 12));

        Assert.Equal(VoiceModelTier.FallbackDfn3, VoiceTierPolicy.SelectTier(
            "exo", "auto", baselineReady: false, hqReady: false, voxLockReady: false,
            onlyMyVoiceWithIsolation: false, gameInForeground: false, gpuHeadroomMs: 1.0, cpuLogicalCores: 12));

        Assert.True(VoiceTierPolicy.MeetsCpuBudget(3.50));
        Assert.True(VoiceTierPolicy.MeetsCpuBudget(5.50));
        Assert.False(VoiceTierPolicy.MeetsCpuBudget(6.00));
    }

    [Fact]
    public void VoiceProcessingMapsTierIsolationAndLoopbackEcho()
    {
        var def = VoiceProcessing.From(new AppSettings
        {
            DiscordNoiseSuppression = false,
            DiscordNoiseSuppressionKind = "standard",
            DiscordVoiceTier = "cpu",
            DiscordVoiceIsolation = true,
            DiscordLoopbackEchoCancellation = true,
            DiscordPushToTalk = true,
            DiscordPttDelay = 250,
        });
        Assert.Equal("exo", def.Profile);
        Assert.Equal("exo", def.Suppressor);
        Assert.Equal("cpu", def.VoiceTier);
        Assert.True(def.NoiseSuppression);
        Assert.True(def.EchoCancellation);
        Assert.True(def.AutoSensitivity);
        Assert.False(def.VoiceIsolation);
        Assert.False(def.LoopbackEcho);
        Assert.True(def.PushToTalk);
        Assert.Equal(250, def.PttDelay);
    }

    [Fact]
    public void LoopbackEchoReferenceDetectsActiveAndSilentFrames()
    {
        var silence = new float[VoiceAudio.FrameFloats];
        Assert.False(LoopbackEchoReference.HasActiveReference(silence));
        Assert.True(LoopbackEchoReference.FrameDb(silence) <= -99f);

        var active = new float[VoiceAudio.FrameFloats];
        for (var i = 0; i < active.Length; i++) active[i] = 0.05f * MathF.Sin(i * 0.1f);
        Assert.True(LoopbackEchoReference.HasActiveReference(active));
        Assert.InRange(LoopbackEchoReference.FrameDb(active), -35f, -20f);
    }

    [Fact]
    public void VoiceModelsShipBesideExoAndAreNeverFetched()
    {
        Assert.Equal(4, VoiceModels.Bundled.Count);
        Assert.Contains(VoiceModels.TitaNetAsset, VoiceModels.Bundled);
        Assert.Contains(VoiceModels.SileroVadAsset, VoiceModels.Bundled);
        Assert.Equal(VoiceModels.ModelPath(VoiceModels.TitaNetAsset), SpeakerModel.ModelPath);
        foreach (var asset in VoiceModels.Bundled)
        {
            Assert.True(asset.ExpectedSize > 1_000_000);
            Assert.Equal(64, asset.ExpectedSha256.Length);
            Assert.Equal(Path.Combine(AppContext.BaseDirectory, "voice", "models", asset.AssetName), VoiceModels.BundledPath(asset));
            Assert.DoesNotContain(ExoComponents.All, c => string.Equals(Path.GetFileName(c.Location()), asset.AssetName, StringComparison.OrdinalIgnoreCase));
        }
        Assert.Equal(VoiceModels.Bundled.Select(a => a.AssetName).Distinct().Count(), VoiceModels.Bundled.Count);
#if !DEBUG
        Assert.Equal(VoiceModels.BundledPath(VoiceModels.DpdfNetBaselineAsset), VoiceModels.ModelPath(VoiceModels.DpdfNetBaselineAsset));
        var retired = VoiceModels.RetiredDownloads().ToList();
        Assert.Equal(VoiceModels.Bundled.Select(a => Path.Combine(VoiceModels.VoiceDir, a.AssetName)).Concat(VoiceModels.RetiredModelDownloads.Select(n => Path.Combine(VoiceModels.VoiceDir, n))), retired);
        Assert.Equal(VoiceModels.BundledPath(VoiceModels.TitaNetAsset), SpeakerModel.ModelPath);
#endif
    }

    [Fact]
    public void NeuralNoiseSuppressorHandlesMissingModelGracefully()
    {
        var prev = VoiceModels.BaselineModelPath;
        try
        {
            VoiceModels.BaselineModelPath = Path.Combine(Path.GetTempPath(), $"missing-{Guid.NewGuid():N}.onnx");
            Assert.False(VoiceModels.BaselineReady());
            Assert.Null(NeuralNoiseSuppressor.Create(VoiceModelTier.DpdfNetBaseline));
        }
        finally
        {
            VoiceModels.BaselineModelPath = prev;
        }
    }

    [Fact]
    public void SileroVadHandlesMissingModelGracefully()
    {
        var prev = VoiceModels.VadModelPath;
        try
        {
            VoiceModels.VadModelPath = Path.Combine(Path.GetTempPath(), $"missing-vad-{Guid.NewGuid():N}.onnx");
            Assert.False(VoiceModels.VadReady());
            Assert.Null(SileroVad.Create());
        }
        finally
        {
            VoiceModels.VadModelPath = prev;
        }
    }

    [Fact]
    public void VoiceGateUsesSileroVadHysteresisHangoverAndRejectsBleed()
    {
        static float[] AtDb(float db)
        {
            var amp = MathF.Pow(10f, db / 20f);
            var buf = new float[VoiceAudio.FrameFloats];
            for (var i = 0; i < Opus.FrameSamples; i++)
                buf[2 * i] = buf[2 * i + 1] = amp * MathF.Sin(2f * MathF.PI * 220f * i / Opus.SampleRate);
            return buf;
        }

        var gate = new VoiceGate();
        var silence = new float[VoiceAudio.FrameFloats];
        for (var f = 0; f < 30; f++)
            Assert.False(gate.Voiced(silence, automatic: true, -60, before: -80f, speech: -15f, vadProb: 0.01f));

        var clickBleed = AtDb(-42f);
        for (var f = 0; f < 10; f++)
            Assert.False(gate.Voiced(clickBleed, automatic: true, -60, before: -38f, speech: 18f, vadProb: 0.32f));

        var quietMicSpeech = AtDb(-46f);
        Assert.True(gate.Voiced(quietMicSpeech, automatic: true, -60, before: -45f, speech: -2f, vadProb: VoiceGate.VadOpenThreshold));
        Assert.True(gate.Speaking);

        Assert.True(gate.Voiced(quietMicSpeech, automatic: true, -60, before: -45f, speech: -2f, vadProb: 0.30f));
        Assert.True(gate.Speaking);

        for (var f = 0; f < VoiceGate.VadHold; f++)
        {
            Assert.True(gate.Voiced(clickBleed, automatic: true, -60, before: -38f, speech: 18f, vadProb: 0.10f));
            Assert.False(gate.Speaking);
            Assert.Equal(f == VoiceGate.VadHold - 1, gate.Closing);
        }
        Assert.False(gate.Voiced(clickBleed, automatic: true, -60, before: -38f, speech: 18f, vadProb: 0.10f));

        Assert.False(gate.Voiced(silence, automatic: true, -60, before: -80f, speech: 20f, vadProb: 0.99f));

        Assert.False(gate.Voiced(quietMicSpeech, automatic: true, -60, before: -45f, speech: 12f, knock: true, vadProb: 0.50f));
        Assert.True(gate.Voiced(quietMicSpeech, automatic: true, -60, before: -45f, speech: 12f, knock: false, vadProb: 0.90f));

        var manual = new VoiceGate();
        Assert.True(manual.Voiced(AtDb(-30f), automatic: false, threshold: -40, vadProb: 0.0f));
        Assert.False(manual.Voiced(AtDb(-50f), automatic: false, threshold: -40, vadProb: 0.99f) && manual.Speaking);

        var nanFallback = new VoiceGate();
        for (var f = 0; f < 30; f++) nanFallback.Voiced(silence, automatic: true, -60, before: -80f, vadProb: float.NaN);
        Assert.False(nanFallback.Voiced(AtDb(-30f), automatic: true, -60, before: -29.5f, speech: 12f, vadProb: float.NaN));
        Assert.True(nanFallback.Voiced(AtDb(-30f), automatic: true, -60, before: -29.5f, speech: 12f, vadProb: float.NaN));
    }

    [Fact]
    public void VoiceChainLimitsShoutsAfterSpeechLeveler()
    {
        using var chain = new VoiceChain { StepsAside = false };
        var processing = new VoiceProcessing("exo", NoiseSuppression: false, EchoCancellation: false,
            PushToTalk: false, AutoSensitivity: false, Threshold: -60, PttDelay: 0, Focus: false);
        var frame = new float[VoiceAudio.FrameFloats];
        var quietAmp = MathF.Pow(10f, -34f / 20f);
        for (var f = 0; f < 120; f++)
        {
            for (var i = 0; i < Opus.FrameSamples; i++)
            {
                var n = f * Opus.FrameSamples + i;
                var s = quietAmp * MathF.Sin(2f * MathF.PI * 240f * n / Opus.SampleRate);
                frame[2 * i] = frame[2 * i + 1] = s;
            }
            Assert.True(chain.Process(frame, processing, null, systemGain: false));
        }

        var maxPeak = 0f;
        for (var f = 0; f < 10; f++)
        {
            for (var i = 0; i < Opus.FrameSamples; i++)
            {
                var n = f * Opus.FrameSamples + i;
                var s = 0.92f * MathF.Sin(2f * MathF.PI * 300f * n / Opus.SampleRate);
                frame[2 * i] = frame[2 * i + 1] = s;
            }
            Assert.True(chain.Process(frame, processing, null, systemGain: false));
            foreach (var sample in frame) maxPeak = MathF.Max(maxPeak, MathF.Abs(sample));
        }

        var ceiling = MathF.Pow(10f, SoftKneeLimiter.DefaultCeilingDb / 20f);
        Assert.True(maxPeak <= ceiling + 1e-4f, $"Expected output peak <= {ceiling:F4}, got {maxPeak:F4}");
        Assert.True(maxPeak > 0.5f, $"Expected strong limited signal, got {maxPeak:F4}");
        var lookahead = (int)MathF.Round(Opus.SampleRate * SoftKneeLimiter.DefaultLookaheadMs * 0.001f);
        Assert.Equal(lookahead, chain.DelaySamples);

        chain.Mute();
        Array.Clear(frame);
        chain.Process(frame, processing, null, systemGain: false);
        Assert.All(frame[..(lookahead * 2)], s => Assert.Equal(0f, s));
    }

    [Fact]
    public void ExoVoiceMlProcessesRealAudioWhenLabOnnxProvided()
    {
        var path = Environment.GetEnvironmentVariable("EXO_LAB_TEST_ONNX");
        if (string.IsNullOrWhiteSpace(path) || !File.Exists(path)) return;
        var prev = VoiceModels.BaselineModelPath;
        try
        {
            VoiceModels.BaselineModelPath = path;
            if (!VoiceModels.BaselineReady()) Assert.Null(NeuralNoiseSuppressor.Create(VoiceModelTier.DpdfNetBaseline));
            using var suppressor = NeuralNoiseSuppressor.CreateUnverifiedForTests(path);
            Assert.NotNull(suppressor);
            var rng = new Random(42);
            double inEnergy = 0, outEnergy = 0;
            var frame = new float[VoiceAudio.FrameFloats];
            for (var f = 0; f < 40; f++)
            {
                for (var i = 0; i < Opus.FrameSamples; i++)
                {
                    var n = (float)((rng.NextDouble() * 2.0 - 1.0) * 0.08);
                    frame[2 * i] = frame[2 * i + 1] = n;
                    if (f >= 10) inEnergy += n * n;
                }
                suppressor.Process(frame, 100);
                if (f >= 10)
                    for (var i = 0; i < Opus.FrameSamples; i++)
                        outEnergy += frame[2 * i] * frame[2 * i];
            }
            var attenDb = 10.0 * Math.Log10((inEnergy + 1e-12) / (outEnergy + 1e-12));
            Assert.True(attenDb > 20.0, $"Expected >20 dB noise attenuation, got {attenDb:F1} dB");
            Assert.NotNull(suppressor.SpeechDb);
        }
        finally
        {
            VoiceModels.BaselineModelPath = prev;
        }
    }

    [Fact]
    public void SileroVadProcessesRealAudioWhenModelProvided()
    {
        var path = Environment.GetEnvironmentVariable("EXO_LAB_TEST_VAD_ONNX");
        if (string.IsNullOrWhiteSpace(path) || !File.Exists(path)) return;
        var prevVad = VoiceModels.VadModelPath;
        var prevLib = ExoVoiceMl.LibraryPath;
        var prevOrt = ExoVoiceMl.OnnxRuntimePath;
        try
        {
            VoiceModels.VadModelPath = path;
            Assert.True(VoiceModels.VadReady());
            if (Environment.GetEnvironmentVariable("EXO_LAB_TEST_ML_DLL") is { Length: > 0 } ml && File.Exists(ml))
                ExoVoiceMl.LibraryPath = ml;
            if (Environment.GetEnvironmentVariable("EXO_LAB_TEST_ORT_DLL") is { Length: > 0 } ort && File.Exists(ort))
                ExoVoiceMl.OnnxRuntimePath = ort;
            using var vad = SileroVad.Create();
            Assert.NotNull(vad);
            var rng = new Random(7);
            var noise = new float[VoiceAudio.FrameFloats];
            var maxNoiseProb = 0f;
            for (var f = 0; f < 50; f++)
            {
                for (var i = 0; i < Opus.FrameSamples; i++)
                {
                    var s = (float)((rng.NextDouble() * 2.0 - 1.0) * 0.01);
                    noise[2 * i] = noise[2 * i + 1] = s;
                }
                var prob = vad.Process(noise);
                Assert.NotNull(prob);
                maxNoiseProb = MathF.Max(maxNoiseProb, prob.Value);
            }
            Assert.False(vad.Failed);
            Assert.True(maxNoiseProb < VoiceGate.VadOpenThreshold, $"Expected noise prob < {VoiceGate.VadOpenThreshold}, got {maxNoiseProb:F3}");
            vad.Reset();

            using var chain = new VoiceChain { StepsAside = false };
            chain.SetVadForTests(SileroVad.Create());
            var processing = new VoiceProcessing("exo", NoiseSuppression: false, EchoCancellation: false,
                PushToTalk: false, AutoSensitivity: true, Threshold: -60, PttDelay: 0, Focus: false);
            var opened = 0;
            for (var f = 0; f < 40; f++)
            {
                for (var i = 0; i < Opus.FrameSamples; i++)
                {
                    var s = (float)((rng.NextDouble() * 2.0 - 1.0) * 0.01);
                    noise[2 * i] = noise[2 * i + 1] = s;
                }
                if (chain.Process(noise, processing, null, systemGain: false)) opened++;
            }
            Assert.Equal(0, opened);
        }
        finally
        {
            VoiceModels.VadModelPath = prevVad;
            ExoVoiceMl.LibraryPath = prevLib;
            ExoVoiceMl.OnnxRuntimePath = prevOrt;
        }
    }
}
