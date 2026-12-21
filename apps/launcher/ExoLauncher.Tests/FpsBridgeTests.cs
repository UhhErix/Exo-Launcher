using System.ComponentModel;
using ExoLauncher.Models;
using ExoLauncher.Services;
using Microsoft.UI.Dispatching;

namespace ExoLauncher.Tests;

[CollectionDefinition("OverlayMonitorHost", DisableParallelization = true)]
public sealed class OverlayMonitorHostCollection
{
}

internal sealed class FakeFpsPlatform : IFpsPlatform
{
    private sealed class Release(Action release) : IDisposable
    {
        public void Dispose() => release();
    }

    public int StaleStops, StaleThread, Starts, Traces, Timers, TraceDisposes, Samplers, Checks, Prompts;
    public int StaleStarted;
    public ManualResetEventSlim StaleDone { get; } = new(false);
    public int Front { get; set; }
    public long Screen { get; set; } = 42;
    public long NowValue { get; set; }
    public bool Allowed { get; set; } = true;
    public int Error { get; set; }
    public List<int> Watched = [];
    public FpsReading Reading = new(142, 118, true);
    public Action Tick = () => { };
    public long Now => NowValue;
    public bool MayTrace() { Checks++; return Allowed; }
    public bool InPerformanceLogUsers() => false;
    public string? Ask(Func<bool> current) { Prompts++; return null; }
    public void StartStaleStop()
    {
        if (Interlocked.Exchange(ref StaleStarted, 1) != 0) return;
        _ = Task.Run(() =>
        {
            try
            {
                StaleStops++;
                StaleThread = Environment.CurrentManagedThreadId;
            }
            finally { StaleDone.Set(); }
        });
    }
    public bool WaitForStaleStop(TimeSpan timeout) =>
        Volatile.Read(ref StaleStarted) == 0 || StaleDone.Wait(timeout);
    public (int Pid, long Screen) Foreground() => (Front, Screen);

    public IFpsTrace Start()
    {
        Starts++;
        if (Error != 0) throw new Win32Exception(Error);
        Traces++;
        return new Trace(this);
    }

    private sealed class Trace(FakeFpsPlatform host) : IFpsTrace
    {
        private bool _disposed;
        public void Watch(IReadOnlyCollection<int> pids) => host.Watched = [.. pids];
        public FpsReading Read(int front, bool withLow) { _ = front; return host.Reading with { Low = withLow ? host.Reading.Low : null }; }
        public void Dispose()
        {
            if (_disposed) return;
            _disposed = true;
            host.Traces--;
            host.TraceDisposes++;
        }
    }

    public IDisposable EveryHalfSecond(Action tick)
    {
        Timers++;
        Tick = tick;
        return new Release(() => Timers--);
    }

    public IFpsSensors Sensors()
    {
        Samplers++;
        return new Sampler(this);
    }

    private sealed class Sampler(FakeFpsPlatform host) : IFpsSensors
    {
        public (int? Use, int? Temperature, long? MemoryBytes) Gpu(bool use, bool temperature, bool memory) { _ = (use, temperature, memory); return (61, null, null); }
        public int? CpuUse() => 33;
        public double? RamGb() => 12.5;
        public (string, int)? LowestBattery() => ("MOUSE", 80);
        public void Dispose() => host.Samplers--;
    }
}

internal sealed class NoopFpsPlatform : IFpsPlatform
{
    public bool MayTrace() => false;
    public bool InPerformanceLogUsers() => false;
    public string? Ask(Func<bool> current) => "unused";
    public (int Pid, long Screen) Foreground() => default;
    public void StartStaleStop() { }
    public bool WaitForStaleStop(TimeSpan timeout) => true;
    public IFpsTrace Start() => throw new InvalidOperationException("unused");
    public IDisposable EveryHalfSecond(Action tick) { _ = tick; return new Empty(); }
    public IFpsSensors Sensors() => throw new InvalidOperationException("unused");
    public long Now => 0;
    private sealed class Empty : IDisposable { public void Dispose() { } }
}

[Collection("OverlayMonitorHost")]
public sealed class FpsBridgeTests : IDisposable
{
    private readonly string? _priorData = Environment.GetEnvironmentVariable(PathHelper.DataDirOverrideVariable);
    private readonly string _dataDir = Path.Combine(Path.GetTempPath(), "exo-fps-bridge-" + Guid.NewGuid().ToString("N"));

    public FpsBridgeTests()
    {
        Directory.CreateDirectory(_dataDir);
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _dataDir);
    }

    public void Dispose()
    {
        Environment.SetEnvironmentVariable(PathHelper.DataDirOverrideVariable, _priorData);
        try { DeletionGate.DeleteDirectory(_dataDir, true); } catch { }
    }

    private const int GamePid = 2_000_000_001;
    private const int ChildPid = 2_000_000_003;

    private static Func<DispatcherQueue> NoQueue => () => throw new InvalidOperationException("No DispatcherQueue needed.");

    private static void ConfigureRunning(WebHostBridge bridge, GameEntry game, int[] pids)
    {
        bridge.InstalledGamesOverride = () => [game];
        bridge.RunStatesOverride = _ => new Dictionary<string, GameRunState> { [game.Id] = new(true, true) };
        bridge.GameProcessIdsOverride = _ => pids;
        bridge.AnyGameRunningOverride = () => true;
        bridge.GameRunningSignalUpdateOverride = (_, _) => { };
    }

    private static GameEntry FixtureGame() => new()
    {
        Id = "epic:fixture", Title = "Fixture Game", Store = StoreKind.Epic, Installed = true, Path = @"C:\Games\Fixture",
    };

    [Fact]
    public void Host_start_stops_the_stale_trace_with_the_monitor_off_and_no_game()
    {
        var platform = new FakeFpsPlatform();
        var services = new AppServices();
        var bridge = new WebHostBridge(services, NoQueue, platform);
        try
        {
            Assert.False(services.Settings.Shared.FpsCounter);
            Assert.True(platform.StaleDone.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
            Assert.Equal(1, platform.StaleStops);
            Assert.NotEqual(Environment.CurrentManagedThreadId, platform.StaleThread);
            ConfigureRunning(bridge, FixtureGame(), [GamePid, ChildPid]);
            bridge.PollRunStatesForTest();
            Assert.Equal((0, 0, 0), (platform.Starts, platform.Traces, platform.Timers));
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public void Host_start_with_the_switch_on_and_a_game_in_front_follows_it_and_detach_disposes_the_trace()
    {
        var platform = new FakeFpsPlatform { Front = GamePid, Screen = 42, Allowed = true };
        var services = new AppServices();
        services.Settings.UpdateProfile(s => s.FpsCounter = true);
        var bridge = new WebHostBridge(services, NoQueue, platform);
        try
        {
            ConfigureRunning(bridge, FixtureGame(), [GamePid, ChildPid]);
            bridge.PollRunStatesForTest();
            Assert.Equal(1, platform.Starts);
            Assert.Equal(1, platform.Traces);
            Assert.Equal(1, platform.Timers);
            Assert.Equal([GamePid, ChildPid], platform.Watched);
            Assert.True(platform.StaleDone.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
            bridge.Detach();
            Assert.Equal(1, platform.TraceDisposes);
            Assert.Equal(0, platform.Timers);
            Assert.Equal(0, platform.Traces);
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public void Dispose_and_detach_both_release_an_active_trace()
    {
        var platform = new FakeFpsPlatform { Front = GamePid };
        var services = new AppServices();
        services.Settings.UpdateProfile(s => s.FpsCounter = true);
        var bridge = new WebHostBridge(services, NoQueue, platform);
        try
        {
            ConfigureRunning(bridge, FixtureGame(), [GamePid, ChildPid]);
            bridge.PollRunStatesForTest();
            Assert.Equal(1, platform.Traces);
            bridge.DisposeFps();
            Assert.Equal(1, platform.TraceDisposes);
            Assert.Equal(0, platform.Timers);
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }
    }

    [Fact]
    public void Both_environment_exit_paths_dispose_the_counter_first()
    {
        var platform = new FakeFpsPlatform { Front = GamePid };
        var services = new AppServices();
        services.Settings.UpdateProfile(s => s.FpsCounter = true);
        var bridge = new WebHostBridge(services, NoQueue, platform);
        try
        {
            ConfigureRunning(bridge, FixtureGame(), [GamePid, ChildPid]);
            bridge.PollRunStatesForTest();
            Assert.Equal(1, platform.Traces);
            (int Traces, int Timers, int Code)? exit = null;
            bridge.StartRestartProcess = () => true;
            bridge.ExitProcess = code => exit = (platform.TraceDisposes, platform.Timers, code);
            Assert.False(bridge.RestartRefused());
            Assert.Equal((1, 0, 0), exit);
        }
        finally
        {
            bridge.Detach();
            services.Shutdown();
        }

        var updatePlatform = new FakeFpsPlatform { Front = GamePid };
        var updateServices = new AppServices();
        updateServices.Settings.UpdateProfile(s => s.FpsCounter = true);
        var updateBridge = new WebHostBridge(updateServices, NoQueue, updatePlatform);
        try
        {
            ConfigureRunning(updateBridge, FixtureGame(), [GamePid, ChildPid]);
            updateBridge.PollRunStatesForTest();
            Assert.Equal(1, updatePlatform.Traces);
            (int Traces, int Timers, int Code)? exit = null;
            updateBridge.ExitProcess = code => exit = (updatePlatform.TraceDisposes, updatePlatform.Timers, code);
            updateBridge.ExitForUpdate();
            Assert.Equal((1, 0, 0), exit);
        }
        finally
        {
            updateBridge.Detach();
            updateServices.Shutdown();
        }
    }
}
