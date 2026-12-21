using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection("OverlayMonitorHost")]
public sealed class FpsGpuSensorsTests
{
    private sealed class Sensors : IFpsSensors
    {
        public List<(bool, bool, bool)> GpuCalls = [];
        public int CpuReads, RamReads, BatteryReads;
        public (int? Use, int? Temperature, long? MemoryBytes) Gpu(bool use, bool temperature, bool memory)
        {
            GpuCalls.Add((use, temperature, memory));
            return (use ? 45 : null, null, memory ? 3L << 30 : null);
        }
        public int? CpuUse() { CpuReads++; return 72; }
        public double? RamGb() { RamReads++; return 17.3; }
        public (string, int)? LowestBattery() { BatteryReads++; return ("MOUSE", BatteryReads == 1 ? 82 : 80); }
        public void Dispose() { }
    }

    [Fact]
    public void A_card_without_temperature_contributes_only_the_requested_readings_it_has()
    {
        var sensors = new Sensors();
        using var sampler = new FpsSampler(sensors);
        var temp = sampler.Read(["gputemp"], 0);
        Assert.Null(temp.GpuTemperature);
        Assert.Null(temp.GpuUse);
        var gpu = sampler.Read(["gpu", "vram"], 1000);
        Assert.Equal(45, gpu.GpuUse);
        Assert.Equal(3.0, gpu.VramGb);
        Assert.Equal([(false, true, false), (true, false, true)], sensors.GpuCalls);
        Assert.Equal((0, 0, 0), (sensors.CpuReads, sensors.RamReads, sensors.BatteryReads));
    }

    [Fact]
    public void The_lowest_battery_is_read_once_a_minute_and_the_card_stays_closed()
    {
        var sensors = new Sensors();
        using var sampler = new FpsSampler(sensors);
        Assert.Null(sampler.Read(["battery", "ram"], 0).Battery);
        Assert.True(SpinWait.SpinUntil(() => sampler.Read(["battery"], 1000).Battery == ("MOUSE", 82), TimeSpan.FromSeconds(5)));
        Assert.Equal(("MOUSE", 82), sampler.Read(["battery", "ram"], 1000).Battery);
        for (long now = 2000; now < 60_000; now += 1000)
            Assert.Equal(("MOUSE", 82), sampler.Read(["battery", "ram"], now).Battery);
        Assert.Equal((0, 60, 1), (sensors.CpuReads, sensors.RamReads, sensors.BatteryReads));
        Assert.Equal(("MOUSE", 82), sampler.Read(["battery", "cpu"], 60_000).Battery);
        Assert.True(SpinWait.SpinUntil(() => sampler.Read(["battery"], 60_001).Battery == ("MOUSE", 80), TimeSpan.FromSeconds(5)));
        Assert.Equal((1, 60, 2), (sensors.CpuReads, sensors.RamReads, sensors.BatteryReads));
        Assert.Empty(sensors.GpuCalls);
    }

    private sealed class BlockingSensors : IFpsSensors
    {
        public ManualResetEventSlim Entered = new(false), Release = new(false);
        public int Calls, Active, MaxActive, Disposes, DisposedWhileReading;
        public (int? Use, int? Temperature, long? MemoryBytes) Gpu(bool use, bool temperature, bool memory) { _ = (use, temperature, memory); return default; }
        public int? CpuUse() => null;
        public double? RamGb() => null;
        public (string, int)? LowestBattery()
        {
            Calls++;
            var active = Interlocked.Increment(ref Active);
            int seen;
            while (active > (seen = Volatile.Read(ref MaxActive))
                && Interlocked.CompareExchange(ref MaxActive, active, seen) != seen) { }
            Entered.Set();
            Release.Wait(TimeSpan.FromSeconds(5));
            Interlocked.Decrement(ref Active);
            return ("MOUSE", 82);
        }
        public void Dispose()
        {
            Disposes++;
            if (Volatile.Read(ref Active) > 0) DisposedWhileReading++;
        }
    }

    [Fact]
    public void Battery_read_is_guarded_across_samplers_and_sensors_wait_for_it()
    {
        var sensors = new BlockingSensors();
        var first = new FpsSampler(sensors);
        try
        {
            Assert.Null(first.Read(["battery"], 0).Battery);
            Assert.True(sensors.Entered.Wait(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken));
            first.Dispose();
            first.Dispose();
            Assert.Equal(0, sensors.Disposes);
            Assert.Null(first.Read(["battery"], 2000).Battery);
            Assert.Equal(1, sensors.Calls);
            var second = new FpsSampler(sensors);
            Assert.Null(second.Read(["battery"], 0).Battery);
            Assert.Equal(1, sensors.Calls);
            Assert.Equal(1, sensors.MaxActive);
            sensors.Release.Set();
            Assert.True(SpinWait.SpinUntil(() => sensors.Active == 0 && sensors.Disposes == 1, TimeSpan.FromSeconds(5)));
            Assert.Equal(0, sensors.DisposedWhileReading);
            Assert.True(SpinWait.SpinUntil(() => second.Read(["battery"], 1001).Battery == ("MOUSE", 82), TimeSpan.FromSeconds(5)));
            Assert.Equal(2, sensors.Calls);
            Assert.Equal(1, sensors.MaxActive);
            second.Dispose();
            Assert.True(SpinWait.SpinUntil(() => sensors.Disposes == 2, TimeSpan.FromSeconds(5)));
            Assert.Equal(0, sensors.DisposedWhileReading);
        }
        finally
        {
            sensors.Release.Set();
            first.Dispose();
        }
    }
}
