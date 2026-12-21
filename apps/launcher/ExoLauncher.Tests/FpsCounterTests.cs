using ExoLauncher.Services;

namespace ExoLauncher.Tests;

public sealed class FpsCounterTests
{
    private const long Frequency = 10_000_000;

    private static long Seconds(double seconds) => (long)(seconds * Frequency);

    private static FpsWindow Frames(double fps, double seconds, out long last, double start = 100)
    {
        var window = new FpsWindow(Frequency);
        last = 0;
        for (var i = 0; i < fps * seconds; i++) window.Add(last = Seconds(start + i / fps));
        return window;
    }

    [Theory]
    [InlineData(30)]
    [InlineData(60)]
    [InlineData(144)]
    [InlineData(240)]
    public void SteadyFrameRateReadsExactly(int fps)
    {
        var window = Frames(fps, 5, out var last);
        Assert.Equal(fps, window.Read(last).Fps);
    }

    [Fact]
    public void OnlyTheLastSecondCounts()
    {
        var window = new FpsWindow(Frequency);
        long t = 0;
        for (var i = 0; i < 600; i++) window.Add(t = Seconds(100 + i / 200.0));
        for (var i = 1; i <= 120; i++) window.Add(t += Seconds(1.0 / 60));
        Assert.Equal(60, window.Read(t).Fps);
    }

    [Fact]
    public void AHitchInsideTheSecondCounts()
    {
        var window = new FpsWindow(Frequency);
        long t = Seconds(100);
        for (var i = 0; i < 300; i++) window.Add(t += Seconds(1.0 / 100));
        t += Seconds(0.9);
        for (var i = 0; i < 10; i++) window.Add(t += Seconds(1.0 / 100));
        Assert.InRange(window.Read(t).Fps, 10, 12);
    }

    [Fact]
    public void WobbleHoldsTheDigitsStill()
    {
        var window = new FpsWindow(Frequency);
        long t = Seconds(100);
        var shown = new HashSet<int>();
        for (var tick = 0; tick < 40; tick++)
        {
            var fps = tick % 2 == 0 ? 143.0 : 145.0;
            for (var i = 0; i < fps / 2; i++) window.Add(t += Seconds((1 + (i % 2 == 0 ? 0.03 : -0.03)) / fps));
            if (tick > 3) shown.Add(window.Read(t).Fps);
        }
        Assert.Single(shown);
        Assert.InRange(shown.Single(), 143, 145);
    }

    [Fact]
    public void ARealDropLandsAtOnce()
    {
        var window = Frames(144, 5, out var t);
        Assert.Equal(144, window.Read(t).Fps);
        for (var i = 0; i < 120; i++) window.Add(t += Seconds(1.0 / 60));
        Assert.Equal(60, window.Read(t).Fps);
    }

    [Fact]
    public void AStalledGameReadsZeroNotItsLastNumber()
    {
        var window = Frames(144, 5, out var last);
        Assert.Equal(144, window.Read(last).Fps);
        Assert.Equal(144, window.Read(last + Seconds(1.5)).Fps);
        var stalled = window.Read(last + Seconds(FpsWindow.StallSeconds + 0.1));
        Assert.Equal(0, stalled.Fps);
        Assert.True(stalled.Seen);
        var t = last + Seconds(5);
        for (var i = 0; i < 120; i++) window.Add(t += Seconds(1.0 / 60));
        Assert.Equal(60, window.Read(t).Fps);
    }

    [Fact]
    public void NoFramesIsNotSeenAndALoneFrameSaysNothing()
    {
        var window = new FpsWindow(Frequency);
        Assert.Equal(new FpsReading(0, null, false), window.Read(Seconds(1)));
        window.Add(Seconds(1));
        var one = window.Read(Seconds(1));
        Assert.Equal(0, one.Fps);
        Assert.True(one.Seen);
    }

    [Fact]
    public void FramesOutOfOrderReadTheSame()
    {
        var window = new FpsWindow(Frequency);
        long newest = 0;
        for (var i = 0; i < 360; i += 2)
        {
            window.Add(Seconds(100 + (i + 1) / 60.0));
            window.Add(Seconds(100 + i / 60.0));
            newest = Seconds(100 + (i + 1) / 60.0);
        }
        Assert.Equal(60, window.Read(newest).Fps);
    }

    [Fact]
    public void TheRingWrapsWithoutLosingTheCount()
    {
        var window = new FpsWindow(Frequency);
        long t = Seconds(100);
        for (var i = 0; i < FpsWindow.Capacity * 3 + 17; i++) window.Add(t += Seconds(1.0 / 500));
        Assert.Equal(500, window.Read(t).Fps);
    }

    [Fact]
    public void OnePercentLowIsTheSlowestFramesNotTheAverage()
    {
        var window = new FpsWindow(Frequency);
        long t = Seconds(100);
        for (var i = 0; i < 1000; i++) window.Add(t += Seconds(i % 100 == 0 ? 0.050 : 0.010));
        Assert.Equal(20, window.Read(t, withLow: true).Low);
    }

    [Fact]
    public void OnePercentLowWaitsForEnoughFrames()
    {
        var window = Frames(60, 1, out var last);
        Assert.Null(window.Read(last, withLow: true).Low);
        Assert.NotNull(Frames(60, 5, out last).Read(last, withLow: true).Low);
    }

    [Fact]
    public void OnePercentLowCostsNothingWithNothingShowingIt()
    {
        var window = Frames(144, 5, out var last);
        Assert.Null(window.Read(last).Low);
        window.Read(last);
        GC.Collect(0, GCCollectionMode.Forced, blocking: true, compacting: false);
        var before = GC.GetAllocatedBytesForCurrentThread();
        for (var i = 0; i < 100; i++) window.Read(last);
        Assert.Equal(0, GC.GetAllocatedBytesForCurrentThread() - before);
    }

    private const long Ms = Frequency / 1000;

    private static void Run(FpsWindow window, ref long t, long longest, long usual, int halfSeconds = 1)
    {
        var end = t + halfSeconds * 500 * Ms;
        window.Add(t += longest);
        while (t + usual <= end) window.Add(t += usual);
        t = end;
    }

    [Fact]
    public void PaceMarksEachHalfSecondByItsLongestFrameAndCountsEachOnce()
    {
        var window = Frames(100, 1, out var t);
        Assert.Equal("", window.Pace());
        foreach (var longest in new[] { 10, 20, 40, 100, 10 }) Run(window, ref t, longest * Ms, 10 * Ms);
        Assert.Equal("0123", window.Pace());
        Assert.Equal("", window.Pace());
        window.Add(t + 10 * Ms);
        Assert.Equal("0", window.Pace());
    }

    [Fact]
    public void AFrameTooShortToSeeIsNoMarkHoweverUnevenItIs()
    {
        var window = Frames(500, 1, out var t);
        window.Pace();
        Run(window, ref t, 6 * Ms, 2 * Ms);
        Run(window, ref t, 9 * Ms, 2 * Ms);
        window.Add(t + 2 * Ms);
        Assert.Equal("02", window.Pace());
    }

    [Fact]
    public void AFreezeLongerThanAHalfSecondIsOneTallMarkWhereItEnds()
    {
        var window = Frames(100, 1, out var t);
        window.Pace();
        Run(window, ref t, 10 * Ms, 10 * Ms, halfSeconds: 2);
        window.Add(t + 10 * Ms);
        Assert.Equal("00", window.Pace());
        window.Add(t += 990 * Ms);
        window.Add(t += 10 * Ms);
        Run(window, ref t, 10 * Ms, 10 * Ms);
        window.Add(t + 10 * Ms);
        Assert.Equal("030", window.Pace());
    }

    [Fact]
    public void PaceNeverReachesBackFurtherThanItsTwelveMarks()
    {
        var window = Frames(100, 1, out var t);
        window.Pace();
        Run(window, ref t, 10 * Ms, 10 * Ms, halfSeconds: 30);
        Assert.Equal(new string('0', FpsWindow.PaceMarks), window.Pace());
    }

    [Fact]
    public void PaceCostsNothingWhileNoHalfSecondHasFinished()
    {
        var window = Frames(144, 5, out _);
        window.Pace();
        window.Pace();
        GC.Collect(0, GCCollectionMode.Forced, blocking: true, compacting: false);
        var before = GC.GetAllocatedBytesForCurrentThread();
        for (var i = 0; i < 100; i++) window.Pace();
        Assert.Equal(0, GC.GetAllocatedBytesForCurrentThread() - before);
    }

    [Fact]
    public void PaceIsOfTheProcessWhoseFramesAreShown()
    {
        var slots = Slots(10, 11);
        Assert.Equal("", slots.Pace());
        long t = Seconds(100);
        for (var i = 0; i < 100; i++) slots.Record(11, PresentKind.Api, t += 10 * Ms);
        slots.Read(t, 10);
        Assert.Equal("", slots.Pace());
        slots.Record(11, PresentKind.Api, t += 100 * Ms);
        for (var i = 0; i < 60; i++) slots.Record(11, PresentKind.Api, t += 10 * Ms);
        slots.Read(t, 10);
        Assert.Equal("3", slots.Pace());
    }
    [Theory]
    [InlineData(0xCA11C036u, (ushort)42, (int)PresentKind.Api)]
    [InlineData(0xCA11C036u, (ushort)55, (int)PresentKind.Api)]
    [InlineData(0xCA11C036u, (ushort)43, (int)PresentKind.None)]
    [InlineData(0x783ACA0Au, (ushort)1, (int)PresentKind.Api)]
    [InlineData(0x783ACA0Au, (ushort)2, (int)PresentKind.None)]
    [InlineData(0x802EC45Au, (ushort)168, (int)PresentKind.Kernel)]
    [InlineData(0x802EC45Au, (ushort)166, (int)PresentKind.Kernel)]
    [InlineData(0x802EC45Au, (ushort)252, (int)PresentKind.Kernel)]
    [InlineData(0x802EC45Au, (ushort)42, (int)PresentKind.None)]
    [InlineData(0x68FDD900u, (ushort)0, (int)PresentKind.None)]
    public void EventsCountByProviderAndId(uint provider, ushort id, int kind) => Assert.Equal((PresentKind)kind, PresentTrace.Classify(provider, id));

    [Fact]
    public void ATestPresentIsNoFrame()
    {
        Assert.True(PresentTrace.OnlyTests(0x1));
        Assert.False(PresentTrace.OnlyTests(0x0));
        Assert.False(PresentTrace.OnlyTests(0x200));
    }

    private static PresentSlots Slots(params int[] pids)
    {
        var slots = new PresentSlots(Frequency);
        slots.Watch(pids);
        return slots;
    }

    private static long Feed(PresentSlots slots, int pid, PresentKind kind, double fps, double seconds = 3, double start = 100)
    {
        long last = 0;
        for (var i = 0; i < fps * seconds; i++) slots.Record(pid, kind, last = Seconds(start + i / fps));
        return last;
    }

    [Fact]
    public void AnotherProcessIsNotCounted()
    {
        var slots = Slots(10);
        var last = Feed(slots, 99, PresentKind.Api, 500);
        Assert.Equal(new FpsReading(0, null, false), slots.Read(last, 10));
    }

    [Fact]
    public void ApiPresentsAreNotCountedTwiceByTheKernel()
    {
        var slots = Slots(10);
        long t = Seconds(100);
        for (var i = 0; i < 360; i++)
        {
            t += Seconds(1.0 / 120);
            slots.Record(10, PresentKind.Api, t);
            slots.Record(10, PresentKind.Kernel, t + Seconds(0.001));
        }
        Assert.Equal(120, slots.Read(t, 10).Fps);
    }

    [Fact]
    public void AVulkanGameCountsByTheKernel()
    {
        var slots = Slots(10);
        var last = Feed(slots, 10, PresentKind.Kernel, 90);
        Assert.Equal(90, slots.Read(last, 10).Fps);
    }

    [Fact]
    public void OneFlipPerPlaneIsOneFrame()
    {
        var slots = Slots(10);
        long t = Seconds(100);
        for (var i = 0; i < 360; i++)
        {
            t += Seconds(1.0 / 120);
            slots.Record(10, PresentKind.Kernel, t);
            slots.Record(10, PresentKind.Kernel, t + 10);
        }
        Assert.Equal(120, slots.Read(t, 10).Fps);
    }

    [Fact]
    public void TheGameInFrontWinsAndRatesAreNeverAdded()
    {
        var slots = Slots(10, 11);
        Feed(slots, 10, PresentKind.Api, 30);
        var last = Feed(slots, 11, PresentKind.Api, 60);
        Assert.Equal(30, slots.Read(last, 10).Fps);
        Assert.Equal(60, slots.Read(last, 11).Fps);
        Assert.Equal(60, slots.Read(last, 12).Fps);
    }

    [Fact]
    public void AfterAPauseFramesFromBeforeItAreForgotten()
    {
        var slots = Slots(10);
        var last = Feed(slots, 10, PresentKind.Api, 60);
        Assert.True(slots.ApiLately(last));
        slots.Watch([]);
        slots.Watch([10]);
        Assert.Equal(new FpsReading(0, null, false), slots.Read(last, 10));
        Assert.False(slots.ApiLately(last));
    }

    [Fact]
    public void AProcessKeptKeepsItsFrames()
    {
        var slots = Slots(10);
        var last = Feed(slots, 10, PresentKind.Api, 60);
        slots.Watch([10, 11]);
        Assert.Equal(60, slots.Read(last, 10).Fps);
        slots.Watch([11]);
        Assert.False(slots.Read(last, 11).Seen);
    }

    [Fact]
    public void RecordingAllocatesNothing()
    {
        var slots = Slots(10, 11, 12);
        Feed(slots, 12, PresentKind.Api, 10);
        GC.Collect(0, GCCollectionMode.Forced, blocking: true, compacting: false);
        var before = GC.GetAllocatedBytesForCurrentThread();
        for (var i = 0; i < 5000; i++)
        {
            slots.Record(99, PresentKind.Api, i);
            slots.Record(12, PresentKind.Api, Seconds(200) + i);
            slots.Record(11, PresentKind.Kernel, Seconds(200) + i * 1000L);
        }
        Assert.Equal(0, GC.GetAllocatedBytesForCurrentThread() - before);
    }

    [Fact]
    public unsafe void NativeLayoutsMatchWindows()
    {
        Assert.Equal(448, sizeof(PresentTrace.EventTraceLogfile));
        Assert.Equal(112, sizeof(PresentTrace.EventRecord));
        Assert.Equal(120, PresentTrace.TraceProperties.NameOffset);
        Assert.Equal(424, (int)System.Runtime.InteropServices.Marshal.OffsetOf<PresentTrace.EventTraceLogfile>(nameof(PresentTrace.EventTraceLogfile.EventRecordCallback)));
        Assert.Equal(28, (int)System.Runtime.InteropServices.Marshal.OffsetOf<PresentTrace.EventTraceLogfile>(nameof(PresentTrace.EventTraceLogfile.ProcessTraceMode)));
        Assert.Equal(96, (int)System.Runtime.InteropServices.Marshal.OffsetOf<PresentTrace.EventRecord>(nameof(PresentTrace.EventRecord.UserData)));
    }

    [Fact]
    public void Elevated_commands_preserve_driver_behavior_and_expose_the_overlay_exit_code()
    {
        static System.Diagnostics.Process? Start(System.Diagnostics.ProcessStartInfo info)
        {
            info.Verb = "";
            info.UseShellExecute = false;
            info.CreateNoWindow = true;
            return System.Diagnostics.Process.Start(info);
        }
        Assert.Null(ElevatedCommands.Run(["exit /b 4"], "Driver", start: Start));
        Assert.Null(ElevatedCommands.Run(["exit /b 4"], out var exitCode, start: Start));
        Assert.Equal(4, exitCode);
    }

    [Fact]
    public void Real_session_consumes_present_events_without_elevation()
    {
        Assert.SkipUnless(Environment.GetEnvironmentVariable("EXO_FPS_LIVE") == "1", "Set EXO_FPS_LIVE=1 to test local ETW permissions.");
        using var identity = System.Security.Principal.WindowsIdentity.GetCurrent();
        Assert.False(new System.Security.Principal.WindowsPrincipal(identity).IsInRole(System.Security.Principal.WindowsBuiltInRole.Administrator));
        Assert.Equal(PresentTrace.WmiInstanceNotFound, PresentTrace.QuerySession());
        Assert.True(PresentTrace.MayTrace());
        Assert.Equal(PresentTrace.WmiInstanceNotFound, PresentTrace.QuerySession());
        var pids = new List<int> { 0, 4 };
        foreach (var process in System.Diagnostics.Process.GetProcessesByName("dwm"))
            using (process) pids.Add(process.Id);
        bool seen;
        using (var trace = PresentTrace.Start(out var error, out _))
        {
            Assert.Equal(0, error);
            Assert.NotNull(trace);
            trace.Watch(pids);
            trace.SwitchKernel(true);
            seen = SpinWait.SpinUntil(() => trace.Read(0).Seen, TimeSpan.FromSeconds(3));
        }
        var query = PresentTrace.QuerySession();
        TestContext.Current.TestOutputHelper?.WriteLine($"Non-elevated start=0, DXGI/D3D9/DxgKrnl enabled, present seen={seen}, query after stop={query}");
        Assert.Equal(PresentTrace.WmiInstanceNotFound, query);
        Assert.True(seen);
    }

    [Fact]
    public void TheRightsGoToThisUserOnThisSessionAndTheseProvidersOnly()
    {
        var script = PresentTrace.AddRightsScript("S-1-5-21-1-2-3-1001");
        Assert.Contains("S-1-5-21-1-2-3-1001", script);
        Assert.Contains("catch { exit 9 }", script);
        Assert.Contains("if (!$etw) { exit 9 }", script);
        string[] ids = [PresentTrace.SessionGuid.ToString(), "ca11c036-0102-4a2d-a6ad-f03cfed5d3c9",
            "783aca0a-790e-4d7f-8451-aa850511c6b9", "802ec45a-1e99-4b83-9920-87c98277ba9d"];
        var calls = ids.Select((id, i) => $"$id = [guid]'{id}'\nif ($etw::EventAccessControl([ref]$id, 2, $bytes, {(i == 0 ? 1187 : 128)}, $true) -ne 0) {{ exit {i + 1} }}");
        Assert.EndsWith(string.Join('\n', calls) + "\nexit 0", script);
        Assert.DoesNotContain("[void]", script);
        Assert.DoesNotContain("0811c1af", script, StringComparison.OrdinalIgnoreCase);
        var line = PresentTrace.AddRightsCommand("S-1-5-21-1-2-3-1001")!;
        Assert.Equal(script, System.Text.Encoding.Unicode.GetString(Convert.FromBase64String(line[(line.LastIndexOf(' ') + 1)..])));
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("Erix")]
    [InlineData("S-1-5-21 & calc")]
    [InlineData("S-1-5-21\"; rm x")]
    [InlineData("S-1-5-21-1\n")]
    public void TheElevatedLinesTakeNothingButASid(string? user)
    {
        Assert.Null(PresentTrace.AddRightsCommand(user));
    }

    [Theory]
    [InlineData(false, 3.0, true)]
    [InlineData(false, 1.0, false)]
    [InlineData(true, 3.0, false)]
    [InlineData(true, 1.0, false)]
    public void TheKernelsEventsComeOnOnlyForAGameThatNeedsThem(bool apiLately, double seconds, bool wanted) => Assert.Equal(wanted, PresentTrace.WantsKernel(apiLately, seconds));

    [Fact]
    public void ItemsAreOnlyWhatExoKnowsOnceEachInTheirOrder()
    {
        Assert.Equal([FpsItems.Low, FpsItems.GpuUse, FpsItems.Clock], FpsItems.Clean([FpsItems.Clock, "nonsense", FpsItems.Low, FpsItems.GpuUse, FpsItems.Low]));
        Assert.Empty(FpsItems.Clean(null));
        Assert.Empty(FpsItems.Clean([]));
    }

    private static readonly DateTime Noon = new(2026, 11, 2, 14, 32, 0);
    private static readonly FpsItems.Sample Sample = new(98, 71, 34, 6.1, 18.2);

    [Fact]
    public void NothingSwitchedOnIsJustTheFps() => Assert.Null(FpsItems.Text([], 142, 96, Sample, Noon));

    private static readonly (string, string?)[] EveryUpscaler =
    [
        ("libxess.dll", "2.1.0"), ("amd_fidelityfx_dx12.dll", "3.1.4"), ("nvngx_dlss.dll", "310.4.0"),
        ("amd_fidelityfx_framegeneration_dx12.dll", "4.0.2"), ("nvngx_dlssg.dll", "310.4.0"),
    ];

    [Theory]
    [InlineData("NVIDIA GeForce RTX 4080", "DLSS 310.4.0", "DLSS FG 310.4.0")]
    [InlineData("NVIDIA GeForce RTX 5090", "DLSS 310.4.0", "DLSS FG 310.4.0")]
    [InlineData("NVIDIA RTX 2000 Ada Generation", "DLSS 310.4.0", "DLSS FG 310.4.0")]
    [InlineData("NVIDIA GeForce RTX 3070", "DLSS 310.4.0", "FSR FG 4.0.2")]
    [InlineData("NVIDIA Quadro RTX 4000", "DLSS 310.4.0", "FSR FG 4.0.2")]
    [InlineData("AMD Radeon RX 7900 XTX", "FSR 3.1.4", "FSR FG 4.0.2")]
    [InlineData("Intel(R) Arc(TM) B580 Graphics", "XeSS 2.1.0", "FSR FG 4.0.2")]
    public void TheUpscalerShownIsTheOneThisCardRuns(string adapter, string upscaler, string frameGen) =>
        Assert.Equal(new FpsItems.Tech(upscaler, frameGen), FpsItems.TechOf(EveryUpscaler, [adapter]));

    [Fact]
    public void ALaptopsDiscreteCardDecidesOverItsIntegratedOne() =>
        Assert.Equal(new FpsItems.Tech("DLSS 310.4.0", "FSR FG 4.0.2"),
            FpsItems.TechOf(EveryUpscaler, ["Intel(R) UHD Graphics 770", "NVIDIA GeForce RTX 3070 Laptop GPU"]));

    [Fact]
    public void AnUpscalerTheCardCantRunIsNeverShown()
    {
        Assert.Equal(default, FpsItems.TechOf([("nvngx_dlss.dll", "310.4.0"), ("nvngx_dlssg.dll", "310.4.0")], ["AMD Radeon RX 6800"]));
        Assert.Equal(new FpsItems.Tech("XeSS", null), FpsItems.TechOf([("libxess.dll", null), ("nvngx_dlss.dll", "310.4.0")], ["AMD Radeon RX 6800"]));
        Assert.Equal(default, FpsItems.TechOf([], ["NVIDIA GeForce RTX 4080"]));
    }

    [Fact]
    public void TheUpscalerItemsSitAfterPacingAndShowNothingUntilKnown()
    {
        var items = FpsItems.Clean([FpsItems.GpuUse, FpsItems.FrameGen, FpsItems.Upscaler, FpsItems.Low]);
        Assert.Equal([FpsItems.Low, FpsItems.Upscaler, FpsItems.FrameGen, FpsItems.GpuUse], items);
        Assert.Equal(" \u00B7 96 LOW \u00B7 DLSS 310.4.0 \u00B7 DLSS FG 310.4.0 \u00B7 98% GPU",
            FpsItems.Text(items, 142, 96, Sample, Noon, new("DLSS 310.4.0", "DLSS FG 310.4.0")));
        Assert.Equal(" \u00B7 96 LOW \u00B7 98% GPU", FpsItems.Text(items, 142, 96, Sample, Noon));
    }

    [Fact]
    public void EveryItemHasItsShortLabelInOrder()
    {
        var all = FpsItems.Clean([FpsItems.Low, FpsItems.FrameTime, FpsItems.GpuUse, FpsItems.GpuTemperature, FpsItems.CpuUse, FpsItems.Vram, FpsItems.Ram]);
        Assert.Equal(" \u00B7 96 LOW \u00B7 7.0 MS \u00B7 98% GPU \u00B7 71\u00B0C \u00B7 34% CPU \u00B7 6.1 VRAM \u00B7 18.2 RAM", FpsItems.Text(all, 142, 96, Sample, Noon));
    }

    [Fact]
    public void TheLowestBatteryShowsItsPercentAndKind()
    {
        var items = FpsItems.Clean([FpsItems.Clock, FpsItems.Battery, FpsItems.Ram]);
        Assert.Equal([FpsItems.Ram, FpsItems.Battery, FpsItems.Clock], items);
        Assert.Equal(" · 82% MOUSE", FpsItems.Text([FpsItems.Battery], 142, null, Sample with { Battery = ("MOUSE", 82) }, Noon));
        Assert.Null(FpsItems.Text([FpsItems.Battery], 142, null, Sample, Noon));
        Assert.Equal("HEADSET", FpsBattery.Kind(null, null, "headset"));
        Assert.Equal("CONTROLLER", FpsBattery.Kind(null, null, "Controller"));
        Assert.Equal("DEVICE", FpsBattery.Kind(null, null, null));
    }

    [Fact]
    public void AValueWindowsDidntGiveIsLeftOutNotGuessed()
    {
        var all = FpsItems.Clean([FpsItems.Low, FpsItems.GpuUse, FpsItems.GpuTemperature, FpsItems.CpuUse, FpsItems.Vram, FpsItems.Ram]);
        Assert.Null(FpsItems.Text(all, 142, null, default, Noon));
        Assert.Null(FpsItems.Text([FpsItems.FrameTime], 0, null, default, Noon));
        Assert.Equal(" \u00B7 71\u00B0C", FpsItems.Text(all, 142, null, new(null, 71, null, null, null), Noon));
    }

    [Fact]
    public void OnlyTheItemsThatNeedTheCardOpenIt()
    {
        Assert.False(FpsItems.NeedsGpu([FpsItems.Low, FpsItems.FrameTime, FpsItems.CpuUse, FpsItems.Ram, FpsItems.Clock]));
        Assert.True(FpsItems.NeedsGpu([FpsItems.GpuUse]));
        Assert.True(FpsItems.NeedsGpu([FpsItems.GpuTemperature]));
        Assert.True(FpsItems.NeedsGpu([FpsItems.Vram]));
    }

    [Fact]
    public void TheTreeFollowsWhatTheGameStartedAndLeavesOutTheRest()
    {
        (int, int, string)[] table =
        [
            (100, 1, "launcher_game.exe"),
            (101, 100, "game.exe"),
            (102, 101, "EasyAntiCheat.exe"),
            (103, 102, "under_anticheat.exe"),
            (104, 101, "steam.exe"),
            (105, 101, "exo.exe"),
            (200, 1, "other.exe"),
        ];
        Assert.Equal([100, 101], GameProcessRegistry.GameTree([100], table, self: 105).Order());
    }

    [Fact]
    public void AGameWhoseLauncherLeftIsItsOwnRoot()
    {
        (int, int, string)[] table = [(101, 100, "game.exe"), (102, 101, "gamehelper.exe")];
        Assert.Equal([101, 102], GameProcessRegistry.GameTree([100, 101], table, self: 1).Order());
    }

    [Theory]
    [InlineData(null, "right")]
    [InlineData("", "right")]
    [InlineData("nonsense", "right")]
    [InlineData("right", "right")]
    [InlineData("left", "left")]
    [InlineData("middle", "middle")]
    public void APositionIsOneOfTheThree(string? value, string position) => Assert.Equal(position, FpsCounter.PositionOf(value));

    [Fact]
    public void PresentSlots_Supports64ProcessesWithLruEviction()
    {
        Assert.Equal(64, PresentSlots.MaxProcesses);
        var slots = new PresentSlots(Frequency);
        slots.Watch(Enumerable.Range(1, 64));
        var last = Feed(slots, 5, PresentKind.Api, 60);
        slots.Watch(Enumerable.Range(1, 70));
        Assert.Equal(64, slots.TrackedCount);
        Assert.Equal(60, slots.Read(last, 5).Fps);
    }

    [Fact]
    public void BuiltInFps_HonoursTheHideSwitchOnlyForFpsAlone()
    {
        var game = new ExoLauncher.Models.GameEntry { Id = "riot:valorant", Title = "VALORANT", Store = ExoLauncher.Models.StoreKind.Riot };
        Assert.True(BuiltInFps.Has(game));
        Assert.False(FpsCounter.ShouldSuppressOverlay(hideOverBuiltIn: false, game, []));
        Assert.True(FpsCounter.ShouldSuppressOverlay(hideOverBuiltIn: true, game, []));
        Assert.False(FpsCounter.ShouldSuppressOverlay(hideOverBuiltIn: true, game, [FpsItems.Low]));
    }

    [Fact]
    public void PresentTrace_KernelStartsSoonerAndFlushesImmediatelyForVulkan()
    {
        long clock = Seconds(100);
        var flushes = 0;
        var kernelOn = false;
        using var trace = PresentTrace.ForTest(() => { }, on => kernelOn = on, () => clock, () => flushes++);
        trace.Watch([10]);
        clock = Seconds(101.6);
        trace.Read(10);
        Assert.True(kernelOn);
        Assert.Equal(1, flushes);
    }
    [Fact]
    public void PresentTrace_Dispose_stops_its_session_once()
    {
        var stops = 0;
        var trace = PresentTrace.ForTest(() => { }, _ => { }, () => 0, stop: () => stops++);
        trace.Watch([10]);
        trace.Dispose();
        trace.Dispose();
        Assert.Equal(1, stops);
    }

    [Fact]
    public void StopStale_checks_the_code_and_never_throws()
    {
        var permission = new PresentTrace.Permission(new(() => (0, 1), (_, _, _) => 0, _ => 0, () => false), () => (null, 0));
        Assert.Equal(0, permission.StopStale(() => 0));
        Assert.Equal(4201, permission.StopStale(() => 4201));
        Assert.Equal(5, permission.StopStale(() => 5));
        Assert.Equal(-1, permission.StopStale(() => throw new InvalidOperationException("no")));
    }

    [Fact]
    public void Retry_backoff_is_bounded_and_access_denied_waits_ten_minutes()
    {
        Assert.Equal(600_000, FpsCounter.RetryDelayMs(PresentTrace.AccessDenied, 1));
        Assert.Equal([2_000, 5_000, 15_000, 60_000, 60_000], Enumerable.Range(1, 5).Select(attempt => FpsCounter.RetryDelayMs(0, attempt)).ToArray());
    }

}
