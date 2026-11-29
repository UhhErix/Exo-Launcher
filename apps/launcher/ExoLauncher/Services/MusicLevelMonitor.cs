using System.Runtime.InteropServices;
using ExoLauncher.Helpers;

namespace ExoLauncher.Services;

internal sealed class MusicLevelMonitor : IDisposable
{
    private const int SamplePeriodMs = 66;
    private const float PeakDeadband = 0.015f;
    private readonly Action<float, bool> _onLevel;
    private readonly Func<(bool Available, float Peak)> _reader;
    private readonly object _gate = new();
    private readonly Timer _timer;
    private volatile bool _watching;
    private volatile bool _disposed;
    private int _ticking;
    private bool _reportedUnavailable;
    private bool _hasLastPeak;
    private float _lastPeak;
    private CoreAudioInterop.IMMDeviceEnumerator? _enumerator;
    private CoreAudioInterop.IMMDevice? _endpoint;
    private CoreAudioInterop.IAudioMeterInformation? _meter;

    internal MusicLevelMonitor(
        Action<float, bool> onLevel,
        Func<(bool Available, float Peak)>? reader = null)
    {
        _onLevel = onLevel;
        _reader = reader ?? ReadDefaultRenderPeak;
        _timer = new Timer(_ => Tick(), null, Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
    }

    internal bool IsWatching => _watching;

    internal void SetWatching(bool on)
    {
        if (_disposed) return;
        lock (_gate)
        {
            if (_disposed) return;
            if (_watching == on) return;
            _watching = on;
            _reportedUnavailable = false;
            _hasLastPeak = false;
            if (on)
            {
                _timer.Change(TimeSpan.Zero, TimeSpan.FromMilliseconds(SamplePeriodMs));
            }
            else
            {
                _timer.Change(Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan);
                ReleaseComLocked();
            }
        }
    }

    private void Tick()
    {
        if (_disposed || !_watching) return;
        if (Interlocked.Exchange(ref _ticking, 1) != 0) return;
        try
        {
            if (_disposed || !_watching) return;
            var (available, rawPeak) = _reader();
            if (_disposed || !_watching) return;
            if (!available)
            {
                if (!_reportedUnavailable)
                {
                    _reportedUnavailable = true;
                    _hasLastPeak = false;
                    _onLevel(0f, false);
                }
                return;
            }
            _reportedUnavailable = false;
            var peak = float.IsFinite(rawPeak) ? Math.Clamp(rawPeak, 0f, 1f) : 0f;
            if (_hasLastPeak && MathF.Abs(peak - _lastPeak) < PeakDeadband)
            {
                return;
            }
            _hasLastPeak = true;
            _lastPeak = peak;
            _onLevel(peak, true);
        }
        catch
        {
            if (!_disposed && _watching && !_reportedUnavailable)
            {
                _reportedUnavailable = true;
                try { _onLevel(0f, false); } catch { }
            }
        }
        finally
        {
            Interlocked.Exchange(ref _ticking, 0);
        }
    }

    private (bool Available, float Peak) ReadDefaultRenderPeak()
    {
        lock (_gate)
        {
            if (_disposed || !_watching) return (false, 0f);
            if (!EnsureMeterLocked()) return (false, 0f);
            try
            {
                if (_meter!.GetPeakValue(out var peak) >= 0)
                    return (true, peak);
            }
            catch (COMException)
            {
            }
            ReleaseComLocked();
            if (!EnsureMeterLocked()) return (false, 0f);
            try
            {
                if (_meter!.GetPeakValue(out var retryPeak) >= 0)
                    return (true, retryPeak);
            }
            catch (COMException)
            {
            }
            ReleaseComLocked();
            return (false, 0f);
        }
    }

    private bool EnsureMeterLocked()
    {
        if (_meter is not null) return true;
        try
        {
            _enumerator ??= (CoreAudioInterop.IMMDeviceEnumerator)new CoreAudioInterop.MMDeviceEnumeratorComObject();
            if (_enumerator.GetDefaultAudioEndpoint(
                    CoreAudioInterop.EDataFlow.ERender,
                    CoreAudioInterop.ERole.EMultimedia,
                    out var endpoint) < 0 || endpoint is null)
            {
                ReleaseComLocked();
                return false;
            }
            _endpoint = endpoint;
            var iid = typeof(CoreAudioInterop.IAudioMeterInformation).GUID;
            if (endpoint.Activate(ref iid, CoreAudioInterop.ClsctxAll, IntPtr.Zero, out var obj) < 0 ||
                obj is not CoreAudioInterop.IAudioMeterInformation meter)
            {
                ReleaseComLocked();
                return false;
            }
            _meter = meter;
            return true;
        }
        catch (Exception ex) when (ex is COMException or InvalidCastException)
        {
            ReleaseComLocked();
            return false;
        }
    }

    private void ReleaseComLocked()
    {
        ReleaseCom(_meter);
        ReleaseCom(_endpoint);
        ReleaseCom(_enumerator);
        _meter = null;
        _endpoint = null;
        _enumerator = null;
    }

    private static void ReleaseCom(object? obj)
    {
        if (obj is not null && Marshal.IsComObject(obj))
        {
            try { Marshal.ReleaseComObject(obj); } catch { }
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        lock (_gate)
        {
            if (_disposed) return;
            _disposed = true;
            _watching = false;
            try { _timer.Change(Timeout.InfiniteTimeSpan, Timeout.InfiniteTimeSpan); } catch { }
            try { _timer.Dispose(); } catch { }
            ReleaseComLocked();
        }
    }
}
