using System.Runtime.InteropServices;
using System.Security.Principal;

namespace ExoLauncher.Services;

internal sealed class FpsPlatform : IFpsPlatform
{
    private readonly ManualResetEventSlim _staleDone = new(false);
    private int _staleStarted;

    public long Now => Environment.TickCount64;
    public bool MayTrace() => PresentTrace.MayTrace();
    public bool InPerformanceLogUsers()
    {
        try { return PresentTrace.InPerformanceLogUsers(WindowsIdentity.GetCurrent().User?.Value); }
        catch { return false; }
    }
    public void StartStaleStop()
    {
        if (Interlocked.Exchange(ref _staleStarted, 1) != 0) return;
        _ = Task.Run(() =>
        {
            try { PresentTrace.StopStale(); }
            catch (Exception ex) { AppLog.Debug("Overlay monitor: " + ex.Message); }
            finally { _staleDone.Set(); }
        });
    }
    public bool WaitForStaleStop(TimeSpan timeout) =>
        Volatile.Read(ref _staleStarted) == 0 || _staleDone.Wait(timeout);
    public string? Ask(Func<bool> current) => PresentTrace.Access.Ask(current);
    public void Denied(string operation) => PresentTrace.Access.Denied(operation);
    public IFpsTrace Start() => PresentTrace.Start(out var error, out var operation) ?? throw new PresentTrace.TraceError(operation, error);
    public IFpsSensors Sensors() => new Sampler();
    public IDisposable EveryHalfSecond(Action tick) => new Timer(_ => tick(), null, 500, 500);

    public (int Pid, long Screen) Foreground()
    {
        var window = GetForegroundWindow();
        if (window == 0 || GetWindowThreadProcessId(window, out var pid) == 0) return default;
        return ((int)pid, MonitorFromWindow(window, 2));
    }

    private sealed class Sampler : IFpsSensors
    {
        private GpuStats? _gpu;
        private bool _noGpu;
        private long _idle, _kernel, _user;

        public (int? Use, int? Temperature, long? MemoryBytes) Gpu(bool use, bool temperature, bool memory)
        {
            if (_noGpu) return default;
            _gpu ??= GpuStats.Open();
            _noGpu = _gpu is null;
            return _gpu?.Read(use, temperature, memory) ?? default;
        }

        public (string Kind, int Percent)? LowestBattery() => FpsBattery.Lowest();

        public int? CpuUse()
        {
            if (!GetSystemTimes(out var idle, out var kernel, out var user)) return null;
            var seen = _kernel != 0;
            var (idled, all) = (idle - _idle, kernel + user - _kernel - _user);
            (_idle, _kernel, _user) = (idle, kernel, user);
            return seen && all > 0 ? (int)Math.Round(Math.Clamp(1 - idled / (double)all, 0, 1) * 100) : null;
        }

        public double? RamGb()
        {
            var status = new MemoryStatus { Length = (uint)Marshal.SizeOf<MemoryStatus>() };
            return GlobalMemoryStatusEx(ref status) ? (status.TotalPhys - status.AvailPhys) / (double)(1L << 30) : null;
        }

        public void Dispose() => _gpu?.Dispose();
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MemoryStatus { public uint Length, MemoryLoad; public ulong TotalPhys, AvailPhys, TotalPageFile, AvailPageFile, TotalVirtual, AvailVirtual, AvailExtendedVirtual; }

    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
    [DllImport("user32.dll")] private static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
    [DllImport("kernel32.dll")] private static extern bool GetSystemTimes(out long idle, out long kernel, out long user);
    [DllImport("kernel32.dll")] private static extern bool GlobalMemoryStatusEx(ref MemoryStatus status);
}
