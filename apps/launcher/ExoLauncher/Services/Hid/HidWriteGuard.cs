namespace ExoLauncher.Services.Hid;

internal readonly record struct HidWriteDecision(bool Allowed, int ShortCount, int LongCount, int ShortLimit, int LongLimit);

internal sealed class HidWriteGuard
{
    internal const int DefaultMaxShortWindow = 48;
    internal const int DefaultMaxLongWindow = 180;
    internal static readonly TimeSpan DefaultShortWindow = TimeSpan.FromSeconds(5);
    internal static readonly TimeSpan DefaultLongWindow = TimeSpan.FromSeconds(60);

    private readonly Lock _gate = new();
    private readonly Dictionary<string, DeviceWindow> _windows = new(StringComparer.Ordinal);
    private readonly long _shortTicks;
    private readonly long _longTicks;
    private readonly int _maxShort;
    private readonly int _maxLong;
    private readonly Func<long> _utcNowTicks;

    private sealed class DeviceWindow
    {
        internal readonly Queue<long> Writes = new();
        internal long LastTick;
        internal bool HasLastTick;
    }

    internal HidWriteGuard(
        TimeSpan? shortWindow = null,
        int maxShort = DefaultMaxShortWindow,
        TimeSpan? longWindow = null,
        int maxLong = DefaultMaxLongWindow,
        Func<long>? utcNowTicks = null)
    {
        var shortTicks = (shortWindow ?? DefaultShortWindow).Ticks;
        var longTicks = (longWindow ?? DefaultLongWindow).Ticks;
        if (shortTicks <= 0) throw new ArgumentOutOfRangeException(nameof(shortWindow));
        if (longTicks < shortTicks) throw new ArgumentOutOfRangeException(nameof(longWindow));
        if (maxShort <= 0) throw new ArgumentOutOfRangeException(nameof(maxShort));
        if (maxLong < maxShort) throw new ArgumentOutOfRangeException(nameof(maxLong));
        _shortTicks = shortTicks;
        _longTicks = longTicks;
        _maxShort = maxShort;
        _maxLong = maxLong;
        _utcNowTicks = utcNowTicks ?? (() => Environment.TickCount64 * TimeSpan.TicksPerMillisecond);
    }

    internal HidWriteDecision TryAcquire(string deviceKey)
    {
        var now = _utcNowTicks();
        var longCutoff = now - _longTicks;
        var shortCutoff = now - _shortTicks;
        lock (_gate)
        {
            if (!_windows.TryGetValue(deviceKey, out var window))
            {
                window = new DeviceWindow();
                _windows[deviceKey] = window;
            }
            var queue = window.Writes;
            if (window.HasLastTick && now < window.LastTick)
            {
                var shift = window.LastTick - now;
                var count = queue.Count;
                for (var i = 0; i < count; i++)
                    queue.Enqueue(queue.Dequeue() - shift);
            }
            window.LastTick = now;
            window.HasLastTick = true;
            while (queue.Count > 0 && queue.Peek() <= longCutoff) queue.Dequeue();
            var longCount = queue.Count;
            var shortCount = 0;
            foreach (var ts in queue)
            {
                if (ts > shortCutoff) shortCount++;
            }
            if (shortCount >= _maxShort || longCount >= _maxLong)
            {
                return new HidWriteDecision(false, shortCount, longCount, _maxShort, _maxLong);
            }
            queue.Enqueue(now);
            return new HidWriteDecision(true, shortCount + 1, longCount + 1, _maxShort, _maxLong);
        }
    }

    internal void Reset(string deviceKey)
    {
        lock (_gate) _windows.Remove(deviceKey);
    }

    internal static string FormatHead(ReadOnlySpan<byte> data, int maxBytes = 8)
    {
        var count = Math.Min(data.Length, maxBytes);
        if (count <= 0) return "-";
        return Convert.ToHexString(data[..count]).ToLowerInvariant();
    }
}
