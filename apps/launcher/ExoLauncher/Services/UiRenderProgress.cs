namespace ExoLauncher.Services;

internal static class UiRenderProgress
{
    internal static readonly TimeSpan VisibleHangAfter = TimeSpan.FromSeconds(90);
    internal static readonly TimeSpan HiddenHangAfter = TimeSpan.FromMinutes(10);
    private static readonly TimeSpan HeartbeatSilence = TimeSpan.FromSeconds(30);

    private static readonly Lock Gate = new();
    private static long _frames = -1;
    private static bool _visible = true;
    private static DateTime _drawnAtUtc = DateTime.MinValue;
    private static DateTime _lastSeenUtc = DateTime.MinValue;
    private static long _reportedHangFor = long.MinValue;
    private static bool _everAdvanced;

    internal static bool Advanced { get { lock (Gate) return _everAdvanced; } }

    internal static void BeginSession(DateTime nowUtc)
    {
        lock (Gate)
        {
            _frames = -1;
            _visible = true;
            _drawnAtUtc = nowUtc;
            _lastSeenUtc = DateTime.MinValue;
            _reportedHangFor = long.MinValue;
            _everAdvanced = false;
        }
    }

    internal static void WindowShown(DateTime nowUtc)
    {
        lock (Gate)
        {
            if (_drawnAtUtc == DateTime.MinValue || !_visible)
            {
                _drawnAtUtc = nowUtc;
                _reportedHangFor = long.MinValue;
            }
            _visible = true;
        }
    }

    internal static void Record(long frames, bool visible, DateTime nowUtc, bool resting = false)
    {
        lock (Gate)
        {
            if (_drawnAtUtc == DateTime.MinValue || (!_visible && visible))
            {
                _drawnAtUtc = nowUtc;
                _reportedHangFor = long.MinValue;
            }

            if (frames == 0 && _frames < 0)
            {
                _frames = 0;
            }
            else if (frames > _frames)
            {
                if (_frames >= 0 && frames > 0) _everAdvanced = true;
                _frames = frames;
                _drawnAtUtc = nowUtc;
                _reportedHangFor = long.MinValue;
            }
            else if (resting && ((_frames > 0 && frames > 0) || !visible))
            {
                _drawnAtUtc = nowUtc;
                _reportedHangFor = long.MinValue;
            }

            _visible = visible;
            _lastSeenUtc = nowUtc;
        }
    }

    internal static bool Hang(DateTime nowUtc, out long frames) => Hang(nowUtc, out frames, out _);

    internal static bool Hang(DateTime nowUtc, out long frames, out bool visible)
    {
        lock (Gate)
        {
            frames = _frames;
            visible = _visible;
            if (_lastSeenUtc == DateTime.MinValue || _drawnAtUtc == DateTime.MinValue) return false;
            if (_reportedHangFor == _frames) return false;
            if (nowUtc - _lastSeenUtc > HeartbeatSilence) return false;
            var limit = visible ? VisibleHangAfter : HiddenHangAfter;
            if (nowUtc - _drawnAtUtc < limit) return false;
            _reportedHangFor = _frames;
            return true;
        }
    }

    internal static void ResetForTests()
    {
        lock (Gate)
        {
            _frames = -1;
            _visible = true;
            _drawnAtUtc = DateTime.MinValue;
            _lastSeenUtc = DateTime.MinValue;
            _reportedHangFor = long.MinValue;
            _everAdvanced = false;
        }
    }
}
