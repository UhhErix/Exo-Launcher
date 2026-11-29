using System.IO.Pipes;
using System.Text;
using ExoLauncher.Helpers;
using ExoLauncher.Models;
using ExoLauncher.Services;
using ExoLauncher.Services.DiscordClient.Voice;
using ExoLauncher.Services.Hid;

namespace ExoLauncher.Tests;

public sealed class FormalInvariantsTests
{
    [Fact]
    public void FixedCX01_SoftKneeLimiter_SingleNaNSampleSanitizedAndFutureOutputStaysFinite()
    {
        var limiter = new SoftKneeLimiter();
        var poison = new float[1920];
        Array.Fill(poison, 0.2f);
        poison[0] = float.NaN;
        limiter.Process(poison);

        foreach (var s in poison)
        {
            Assert.True(float.IsFinite(s));
            Assert.True(MathF.Abs(s) <= limiter.CeilingLinear + 1e-6f);
        }

        var clean = new float[1920];
        Array.Fill(clean, 0.25f);
        limiter.Process(clean);
        Array.Fill(clean, 0.25f);
        limiter.Process(clean);

        foreach (var s in clean)
        {
            Assert.True(float.IsFinite(s));
            Assert.True(MathF.Abs(s) <= limiter.CeilingLinear + 1e-6f);
        }
        Assert.InRange(clean[^1], 0.24f, 0.26f);
    }

    [Fact]
    public void FixedCX02_SoftKneeLimiter_SustainedInfinityProducesFiniteBoundedOutput()
    {
        var limiter = new SoftKneeLimiter();
        var infFrame = new float[1920];
        Array.Fill(infFrame, float.PositiveInfinity);
        limiter.Process(infFrame);

        foreach (var s in infFrame)
        {
            Assert.True(float.IsFinite(s));
            Assert.True(MathF.Abs(s) <= limiter.CeilingLinear + 1e-6f);
        }
    }

    [Fact]
    public void FixedCX03_VoiceGate_SingleNaNSampleDoesNotPoisonQuietFloorOrLockGate()
    {
        var gate = new VoiceGate();
        var nanFrame = new float[1920];
        nanFrame[0] = float.NaN;
        gate.Voiced(nanFrame, automatic: true, threshold: -60, before: -30f, speech: 25f);
        Assert.True(float.IsFinite(gate.Level));

        var speechFrame = new float[1920];
        Array.Fill(speechFrame, 0.3f);
        var everOpened = false;
        for (var i = 0; i < 40; i++)
        {
            if (gate.Voiced(speechFrame, automatic: true, threshold: -60, before: -10f, speech: 30f))
                everOpened = true;
        }

        Assert.True(everOpened);
    }

    [Fact]
    public void FixedCX04_LowCutAndVoiceShape_SingleNaNSampleDoesNotPoisonIirState()
    {
        var lowCut = new LowCut();
        var shape = new VoiceShape();

        var frameA = new float[1920];
        frameA[0] = float.NaN;
        lowCut.Process(frameA);
        Assert.All(frameA, s => Assert.True(float.IsFinite(s)));

        var frameB = new float[1920];
        Array.Fill(frameB, 0.2f);
        lowCut.Process(frameB);
        Assert.All(frameB, s => Assert.True(float.IsFinite(s)));

        var shapeA = new float[1920];
        shapeA[0] = float.NaN;
        shape.Process(shapeA);
        Assert.All(shapeA, s => Assert.True(float.IsFinite(s)));

        var shapeB = new float[1920];
        Array.Fill(shapeB, 0.2f);
        shape.Process(shapeB);
        Assert.All(shapeB, s => Assert.True(float.IsFinite(s)));
    }

    [Fact]
    public void FixedCX05_DelayTracker_ResetClearsInputDbAndAudioHistory()
    {
        var tracker = new DelayTracker();
        var priorCall = new float[Opus.FrameSamples];
        for (var i = 0; i < priorCall.Length; i++)
            priorCall[i] = 0.5f * MathF.Sin(2f * MathF.PI * 220f * i / Opus.SampleRate);
        for (var i = 0; i < 4; i++)
            tracker.Add(priorCall, priorCall);

        tracker.Reset();
        Assert.Null(tracker.InputDb);

        var fresh = new DelayTracker();
        var newInput = new float[Opus.FrameSamples];
        for (var i = 0; i < newInput.Length; i++)
            newInput[i] = 0.2f * MathF.Cos(2f * MathF.PI * 500f * i / Opus.SampleRate);

        for (var f = 0; f < 10; f++)
        {
            var outFrame = f < 3 ? priorCall : newInput;
            tracker.Add(newInput, outFrame);
            fresh.Add(newInput, outFrame);
        }

        Assert.Equal(fresh.Samples, tracker.Samples);
        Assert.Equal(fresh.InputDb, tracker.InputDb);
    }

    [Fact]
    public void FixedCX08_AntiCheatCheck_IsRiotDetectsPathEvenWhenLaunchTargetIsEmptyOrWrapper()
    {
        var emptyTarget = new GameEntry
        {
            Id = "local:val",
            Title = "Custom Entry",
            Store = StoreKind.Local,
            Path = @"C:\CustomGames\Val\VALORANT.exe",
            LaunchTarget = "",
        };
        Assert.True(AntiCheatCheck.IsRiot(emptyTarget));

        var wrapperTarget = new GameEntry
        {
            Id = "local:val-wrap",
            Title = "Custom Entry",
            Store = StoreKind.Local,
            Path = @"C:\CustomGames\Val\VALORANT.exe",
            LaunchTarget = @"C:\Tools\wrapper.exe",
        };
        Assert.True(AntiCheatCheck.IsRiot(wrapperTarget));

        var riotRootFolder = new GameEntry
        {
            Id = "local:riot-dir",
            Title = "Custom Entry",
            Store = StoreKind.Local,
            Path = @"C:\Riot Games",
            LaunchTarget = "",
        };
        Assert.True(AntiCheatCheck.IsRiot(riotRootFolder));
    }

    [Fact]
    public void FixedCX09_AntiCheatCheck_RefusedArgumentBlocksNewlineAndEqualsValue()
    {
        Assert.NotNull(AntiCheatCheck.RefusedArgument("-insecure"));
        Assert.NotNull(AntiCheatCheck.RefusedArgument("-fullscreen\n-insecure"));
        Assert.NotNull(AntiCheatCheck.RefusedArgument("-fullscreen\r\n-noeac"));
        Assert.NotNull(AntiCheatCheck.RefusedArgument("-insecure=1"));
        Assert.NotNull(AntiCheatCheck.RefusedArgument("--noeac:true"));
        Assert.Null(AntiCheatCheck.RefusedArgument("-eac=1"));
        Assert.Null(AntiCheatCheck.RefusedArgument("-dx11 -fullscreen"));
    }

    [Theory]
    [InlineData("https://app.exo-launcher.local//mouse/index.html")]
    [InlineData("https://app.exo-launcher.local//pay/checkout.html")]
    [InlineData("https://app.exo-launcher.local/%2fmouse/index.html")]
    [InlineData("https://app.exo-launcher.local/%2fpay/index.html")]
    [InlineData("https://app.exo-launcher.local/%252fmouse/index.html")]
    [InlineData("https://app.exo-launcher.local/a/%2e%2e/mouse/index.html")]
    [InlineData("https://app.exo-launcher.local/mouse")]
    [InlineData("https://app.exo-launcher.local/pay")]
    public void FixedCX10_WebViewTrustPolicy_IsTrustedBridgeSourceRejectsNormalizedMouseAndPayPrefixes(string bypassUri)
    {
        Assert.False(WebViewTrustPolicy.IsTrustedBridgeSource("https://app.exo-launcher.local/mouse/index.html"));
        Assert.False(WebViewTrustPolicy.IsTrustedBridgeSource("https://app.exo-launcher.local/pay/index.html"));
        Assert.False(WebViewTrustPolicy.IsTrustedBridgeSource(bypassUri));
        Assert.True(WebViewTrustPolicy.IsTrustedBridgeSource("https://app.exo-launcher.local/index.html"));
        Assert.True(WebViewTrustPolicy.IsTrustedBridgeSource("https://app.exo-launcher.local/mousepad/index.html"));
    }

    [Fact]
    public void FixedCX11_HidWriteGuard_RejectsInvertedWindowsAndHandlesBackwardClockJumpSafely()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new HidWriteGuard(
            shortWindow: TimeSpan.FromSeconds(60),
            maxShort: 2,
            longWindow: TimeSpan.FromSeconds(5),
            maxLong: 10));
        Assert.Throws<ArgumentOutOfRangeException>(() => new HidWriteGuard(
            shortWindow: TimeSpan.FromSeconds(5),
            maxShort: 10,
            longWindow: TimeSpan.FromSeconds(60),
            maxLong: 5));
        Assert.Throws<ArgumentOutOfRangeException>(() => new HidWriteGuard(
            shortWindow: TimeSpan.Zero,
            maxShort: 2,
            longWindow: TimeSpan.FromSeconds(60),
            maxLong: 10));

        long clock = TimeSpan.FromSeconds(1000).Ticks;
        var guard = new HidWriteGuard(
            shortWindow: TimeSpan.FromSeconds(5),
            maxShort: 2,
            longWindow: TimeSpan.FromSeconds(60),
            maxLong: 10,
            utcNowTicks: () => clock);
        Assert.True(guard.TryAcquire("dev").Allowed);
        Assert.True(guard.TryAcquire("dev").Allowed);

        clock -= TimeSpan.FromSeconds(120).Ticks;
        Assert.False(guard.TryAcquire("dev").Allowed);

        clock += TimeSpan.FromSeconds(6).Ticks;
        Assert.True(guard.TryAcquire("dev").Allowed);
    }

    [Fact]
    public void FixedCX15_UpdateFlow_AllStatesReachableHaveWayOutAndExplicitApplyMatchesPolicy()
    {
        var seen = new HashSet<UpdateFlow.State> { UpdateFlow.State.Idle };
        for (var grew = true; grew;)
        {
            grew = false;
            foreach (var row in UpdateFlow.Table)
                if (seen.Contains(row.From)) grew |= seen.Add(row.To);
        }
        Assert.Equal(Enum.GetValues<UpdateFlow.State>().ToHashSet(), seen);

        foreach (var state in Enum.GetValues<UpdateFlow.State>())
            Assert.Contains(UpdateFlow.Table, row => row.From == state && row.To != state);

        Assert.Equal(
            UpdateFlow.State.Applying,
            UpdateFlow.Next(UpdateFlow.State.Ready, UpdateFlow.Step.Apply, gameRunning: true));
    }

    [Fact]
    public async Task FixedCX16_NamedPipeHostTransport_NewlineInPostJsonStaysSingleNdjsonFrame()
    {
        var ct = TestContext.Current.CancellationToken;
        var pipeName = "exo-formal-inv-" + Guid.NewGuid().ToString("N");
        using var transport = new NamedPipeHostTransport(pipeName);
        transport.Start();

        using var client = new NamedPipeClientStream(".", pipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
        await client.ConnectAsync(5000, ct);

        var init = Encoding.UTF8.GetBytes("{\"id\":1}\n");
        await client.WriteAsync(init, ct);
        await client.FlushAsync(ct);
        await Task.Delay(50, ct);

        transport.PostJson("{\"a\":1}\n{\"b\":2}");
        transport.PostJson("{\"sentinel\":true}");

        using var reader = new StreamReader(client, Encoding.UTF8, leaveOpen: true);
        var line1 = await reader.ReadLineAsync(ct).AsTask().WaitAsync(TimeSpan.FromSeconds(5), ct);
        var line2 = await reader.ReadLineAsync(ct).AsTask().WaitAsync(TimeSpan.FromSeconds(5), ct);

        Assert.Equal("{\"a\":1} {\"b\":2}", line1);
        Assert.Equal("{\"sentinel\":true}", line2);
    }

    [Fact]
    public void P01_P02_SoftKneeLimiter_CeilingAndMonotonicityHoldForAllFiniteWaveforms()
    {
        var limiter = new SoftKneeLimiter();
        var prevGain = float.PositiveInfinity;
        for (var i = 1; i <= 2000; i++)
        {
            var peak = i * 0.01f;
            var g = limiter.TargetGain(peak);
            Assert.True(float.IsFinite(g) && g > 0f && g <= 1f);
            Assert.True(g <= prevGain + 1e-6f);
            Assert.True(peak * g <= limiter.CeilingLinear * 1.00001f);
            prevGain = g;
        }

        var stereo = new float[9600];
        stereo[400] = 15.0f;
        stereo[401] = -12.0f;
        stereo[1200] = 8.0f;
        for (var i = 2000; i < 4000; i += 2)
        {
            stereo[i] = 4.0f * MathF.Sin(i * 0.05f);
            stereo[i + 1] = -4.0f * MathF.Cos(i * 0.07f);
        }
        limiter.Process(stereo);
        foreach (var s in stereo)
        {
            Assert.True(float.IsFinite(s));
            Assert.True(MathF.Abs(s) <= limiter.CeilingLinear + 1e-6f);
        }
    }

    [Fact]
    public void P03_LoudnessMeter_ComputeKWeightingSatisfiesJuryBiboStabilityAcrossSampleRates()
    {
        int[] rates = [8000, 11025, 16000, 22050, 32000, 44100, 48000, 88200, 96000, 192000];
        foreach (var fs in rates)
        {
            LoudnessMeter.ComputeKWeighting(
                fs,
                out _, out _, out _, out var s1a1, out var s1a2,
                out _, out _, out _, out var s2a1, out var s2a2);

            Assert.True(Math.Abs(s1a2) < 1.0 && (1.0 + s1a1 + s1a2) > 0.0 && (1.0 - s1a1 + s1a2) > 0.0);
            Assert.True(Math.Abs(s2a2) < 1.0 && (1.0 + s2a1 + s2a2) > 0.0 && (1.0 - s2a1 + s2a2) > 0.0);
        }
    }

    [Fact]
    public void P06_Overload_FibonacciSettleRunsBoundedAndMonotone()
    {
        var overload = new Overload();
        int[] expected = [1000, 1000, 2000, 3000, 5000, 8000, 13000, 13000];
        for (var cycle = 0; cycle < expected.Length; cycle++)
        {
            for (var i = 0; i < Overload.SlowRuns; i++)
                overload.Add(Overload.SlowMs + 1.0);
            Assert.True(overload.Light);
            Assert.Equal(expected[cycle], overload.SettleRuns);
            var wait = overload.SettleRuns;
            for (var i = 0; i < wait; i++)
                overload.Add(1.0);
            Assert.False(overload.Light);
        }
    }

    [Fact]
    public void P07_AntiCheatCheck_PolicyMatrixEnforcesRiotUnknownAndPlacedInvariants()
    {
        var allChanges = Enum.GetValues<AntiCheatCheck.Change>();
        var riotGame = new GameEntry { Id = "riot:val", Title = "VALORANT", Store = StoreKind.Riot };
        var cleanGame = new GameEntry { Id = "steam:123", Title = "Indie", Store = StoreKind.Steam };

        var answers = new[]
        {
            AntiCheatCheck.Answer.Clean,
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, "Easy Anti-Cheat", "files"),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Found, DlssSwapService.RiotVanguard, "files"),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.PossiblyVac, AntiCheatCheck.PossiblyVacName, "steam"),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.Unreadable),
            new AntiCheatCheck.Answer(AntiCheatCheck.Kind.Unknown, [], AntiCheatCheck.OutOfTime),
        };

        foreach (var ans in answers)
        {
            foreach (var change in allChanges)
            {
                Assert.False(AntiCheatCheck.Allows(riotGame, ans, change, ans.Label));
                if (ans.Kind == AntiCheatCheck.Kind.Unknown || ans.Names.Contains(DlssSwapService.RiotVanguard))
                    Assert.False(AntiCheatCheck.Allows(cleanGame, ans, change, ans.Label));
                if (AntiCheatCheck.CategoryOf(change) == AntiCheatCheck.Category.Placed)
                    Assert.Equal(ans.Kind == AntiCheatCheck.Kind.None, AntiCheatCheck.Allows(cleanGame, ans, change, ans.Label));
            }
        }
    }

    [Fact]
    public void P08_HidServiceAndWriteGuard_EnforceAllowlistAndMonotonicRateBound()
    {
        foreach (var vid in HidService.DriverVendors)
            Assert.False(HidService.Allowed(vid, HidService.FidoUsagePage));
        Assert.False(HidService.Allowed(0x1234, 0xFF00));

        foreach (var usage in new[] { 0x04, 0x05, 0x08 })
        {
            var caps = new HidService.Collection(0x01, usage, [], [], [], 0, 0, 0);
            Assert.True(HidService.IsGameController(caps));
        }

        long now = TimeSpan.FromSeconds(1000).Ticks;
        var guard = new HidWriteGuard(
            shortWindow: TimeSpan.FromSeconds(5),
            maxShort: 4,
            longWindow: TimeSpan.FromSeconds(60),
            maxLong: 10,
            utcNowTicks: () => now);
        var accepted = new List<long>();
        for (var step = 0; step < 80; step++)
        {
            if (step % 6 == 0) now += TimeSpan.FromSeconds(5).Ticks;
            else now += TimeSpan.FromMilliseconds(200).Ticks;
            if (guard.TryAcquire("mouse-1").Allowed)
                accepted.Add(now);
            var inShort = accepted.Count(t => t > now - TimeSpan.FromSeconds(5).Ticks);
            var inLong = accepted.Count(t => t > now - TimeSpan.FromSeconds(60).Ticks);
            Assert.True(inShort <= 4 && inLong <= 10);
        }
    }

    [Fact]
    public void P11_StartupGuardTable_IsDeterministicLiveAndRespectsAntiCheatQuiescence()
    {
        var table = StartupGuard.Table;
        var seen = new HashSet<(GuardState, GuardEvent)>();
        var adj = new Dictionary<GuardState, HashSet<GuardState>>();

        foreach (var row in table)
        {
            Assert.True(seen.Add((row.State, row.Event)));
            if (!adj.TryGetValue(row.State, out var nexts))
                adj[row.State] = nexts = [];
            nexts.Add(row.Next);

            if (row.State is GuardState.AntiCheat or GuardState.Marked or GuardState.Locked)
            {
                Assert.NotEqual(GuardAction.PutOffAgain, row.Action);
                Assert.NotEqual(GuardAction.PutOffAndSwitch, row.Action);
                Assert.NotEqual(GuardAction.ApplySwitch, row.Action);
            }
            if (row.State == GuardState.Locked)
                Assert.Equal(GuardEvent.PutBack, row.Event);
        }

        foreach (var state in Enum.GetValues<GuardState>())
        {
            var visited = new HashSet<GuardState> { state };
            var queue = new Queue<GuardState>();
            queue.Enqueue(state);
            while (queue.Count > 0)
            {
                var cur = queue.Dequeue();
                if (cur == GuardState.Untracked) break;
                if (adj.TryGetValue(cur, out var neighbors))
                {
                    foreach (var n in neighbors)
                        if (visited.Add(n)) queue.Enqueue(n);
                }
            }
            Assert.Contains(GuardState.Untracked, visited);
        }
    }
}
