namespace ExoLauncher.Helpers;

internal readonly record struct FpsReading(int Fps, int? Low, bool Seen);

internal sealed class FpsWindow(long frequency)
{
    internal const int Capacity = 2048;
    internal const double StallSeconds = 2;
    private const double LowSeconds = 10, SnapShare = 0.2, Ease = 0.5, HoldWithin = 0.6, ReadSeconds = 2;
    private const int MinGapsForLow = 100;
    internal const double PaceSeconds = 0.5;
    internal const int PaceMarks = 12;
    private const int MinGapsForUsual = 3;
    private const double Uneven = 1.75, Rough = 3.5, Hitch = 7;
    private const int WriterMargin = 64;

    [ThreadStatic] private static long[]? t_frames;
    [ThreadStatic] private static long[]? t_gaps;

    private readonly long[] _ring = new long[Capacity];
    private long _written;
    private double _smooth;
    private int _shown = -1;
    private int? _low;
    private long _paced, _usual;

    internal void Add(long ticks)
    {
        var at = _written;
        _ring[(int)(at & (Capacity - 1))] = ticks;
        Volatile.Write(ref _written, at + 1);
    }

    internal FpsReading Read(long now, bool withLow = false)
    {
        var written = Volatile.Read(ref _written);
        var available = (int)Math.Min(written, Capacity - WriterMargin);
        if (available == 0) return new(0, null, false);
        var scratch = t_frames ??= new long[Capacity];
        var oldest = _ring[(int)((written - 1) & (Capacity - 1))] - (long)(ReadSeconds * frequency);
        var start = Capacity;
        for (var i = 0; i < available; i++)
        {
            var ticks = _ring[(int)((written - 1 - i) & (Capacity - 1))];
            if (!withLow && ticks < oldest && i > 0) break;
            scratch[--start] = ticks;
        }
        var frames = scratch.AsSpan(start);
        if (!InOrder(frames)) frames.Sort();
        var newest = frames[^1];
        if (withLow) _low = LowOf(frames, frequency) ?? _low;
        if (now - newest > StallSeconds * frequency)
        {
            _smooth = 0;
            _shown = 0;
            return new(0, _low, true);
        }
        return new(Hold(RateOf(frames, frequency)), _low, true);
    }

    internal string Pace()
    {
        var written = Volatile.Read(ref _written);
        var available = (int)Math.Min(written, Capacity - WriterMargin);
        if (available == 0) return "";
        var scratch = t_frames ??= new long[Capacity];
        var start = Capacity;
        for (var i = 0; i < available; i++) scratch[--start] = _ring[(int)((written - 1 - i) & (Capacity - 1))];
        var frames = scratch.AsSpan(start);
        if (!InOrder(frames)) frames.Sort();
        var newest = frames[^1];
        var slot = (long)(PaceSeconds * frequency);
        if (_paced == 0)
        {
            _paced = newest + 1;
            return "";
        }
        if (newest - _paced > PaceMarks * slot) _paced = newest - PaceMarks * slot;
        var at = 0;
        while (at < frames.Length && frames[at] < _paced) at++;
        Span<char> marks = stackalloc char[PaceMarks];
        var count = 0;
        var gaps = t_gaps ??= new long[Capacity];
        while (newest - _paced >= slot && count < PaceMarks)
        {
            var end = _paced + slot;
            var n = 0;
            for (; at < frames.Length && frames[at] < end; at++)
                if (at > 0) gaps[n++] = frames[at] - frames[at - 1];
            marks[count++] = (char)('0' + LevelOf(gaps.AsSpan(0, n)));
            _paced = end;
        }
        return count == 0 ? "" : new string(marks[..count]);
    }

    private int LevelOf(Span<long> gaps)
    {
        if (gaps.Length == 0) return 0;
        gaps.Sort();
        var usual = gaps[gaps.Length / 2];
        if (gaps.Length >= MinGapsForUsual) _usual = usual;
        else if (_usual > 0) usual = _usual;
        var worst = gaps[^1];
        if (usual <= 0 || worst < frequency / 125) return 0;
        var times = worst / (double)usual;
        return times >= Hitch ? 3 : times >= Rough ? 2 : times >= Uneven ? 1 : 0;
    }

    private static bool InOrder(ReadOnlySpan<long> frames)
    {
        for (var i = 1; i < frames.Length; i++)
            if (frames[i] < frames[i - 1]) return false;
        return true;
    }

    private static double RateOf(ReadOnlySpan<long> frames, long frequency)
    {
        var newest = frames[^1];
        var start = newest - frequency;
        var first = frames.Length - 1;
        while (first > 0 && frames[first] > start) first--;
        var span = newest - frames[first];
        return span <= 0 ? 0 : (frames.Length - 1 - first) * (double)frequency / span;
    }

    private static int? LowOf(ReadOnlySpan<long> frames, long frequency)
    {
        var start = frames[^1] - (long)(LowSeconds * frequency);
        var first = frames.Length - 1;
        while (first > 0 && frames[first - 1] >= start) first--;
        var count = frames.Length - 1 - first;
        if (count < MinGapsForLow) return null;
        var gaps = (t_gaps ??= new long[Capacity]).AsSpan(0, count);
        for (var i = 0; i < count; i++) gaps[i] = frames[first + i + 1] - frames[first + i];
        gaps.Sort();
        var slowest = count / 100;
        long sum = 0;
        for (var i = count - slowest; i < count; i++) sum += gaps[i];
        return sum <= 0 ? null : (int)Math.Round(slowest * (double)frequency / sum);
    }

    private int Hold(double rate)
    {
        if (_shown <= 0 || Math.Abs(rate - _smooth) > _smooth * SnapShare)
        {
            _smooth = rate;
            return _shown = (int)Math.Round(rate);
        }
        _smooth += Ease * (rate - _smooth);
        if (Math.Abs(_smooth - _shown) >= HoldWithin) _shown = (int)Math.Round(_smooth);
        return _shown;
    }
}

internal enum PresentKind { None, Api, Kernel }

internal sealed class PresentSlots(long frequency)
{
    internal const int MaxProcesses = 64;
    private readonly long _apiCovers = (long)(FpsWindow.StallSeconds * frequency);
    private readonly long _sameFlip = frequency / 4000;

    private sealed class Slot(int pid, long frequency)
    {
        internal readonly int Pid = pid;
        internal readonly FpsWindow Window = new(frequency);
        internal long LastApi = long.MinValue / 2, LastKernel = long.MinValue / 2;
        internal long LastUsed;
    }

    private Slot[] _slots = [];
    private Slot? _shown;
    private long _useCounter;

    internal int TrackedCount => Volatile.Read(ref _slots).Length;

    internal void Watch(IEnumerable<int> pids)
    {
        var old = Volatile.Read(ref _slots);
        var distinct = pids.Distinct().ToArray();
        IEnumerable<int> chosen = distinct;
        if (distinct.Length > MaxProcesses)
        {
            chosen = distinct
                .Select((pid, index) => (pid, index, lastUsed: Array.Find(old, slot => slot.Pid == pid)?.LastUsed ?? -1L))
                .OrderByDescending(item => item.lastUsed)
                .ThenBy(item => item.index)
                .Take(MaxProcesses)
                .Select(item => item.pid);
        }
        Volatile.Write(ref _slots, chosen
            .Select(pid => Array.Find(old, slot => slot.Pid == pid) ?? new Slot(pid, frequency)).ToArray());
    }

    internal void Record(int pid, PresentKind kind, long ticks)
    {
        foreach (var slot in Volatile.Read(ref _slots))
        {
            if (slot.Pid != pid) continue;
            if (kind == PresentKind.Api) slot.LastApi = ticks;
            else
            {
                if (ticks - slot.LastApi < _apiCovers || ticks - slot.LastKernel < _sameFlip) return;
                slot.LastKernel = ticks;
            }
            Volatile.Write(ref slot.LastUsed, Interlocked.Increment(ref _useCounter));
            slot.Window.Add(ticks);
            return;
        }
    }

    internal bool ApiLately(long now)
    {
        foreach (var slot in Volatile.Read(ref _slots))
            if (now - slot.LastApi < _apiCovers) return true;
        return false;
    }

    internal FpsReading Read(long now, int front, bool withLow = false)
    {
        FpsReading best = default, inFront = default;
        Slot? bestSlot = null, frontSlot = null;
        foreach (var slot in Volatile.Read(ref _slots))
        {
            var reading = slot.Window.Read(now, withLow);
            if (slot.Pid == front)
            {
                inFront = reading;
                frontSlot = slot;
            }
            if (reading.Fps > best.Fps || !best.Seen && reading.Seen)
            {
                best = reading;
                bestSlot = slot;
            }
        }
        _shown = inFront.Fps > 0 ? frontSlot : bestSlot;
        return inFront.Fps > 0 ? inFront : best;
    }

    internal string Pace() => _shown?.Window.Pace() ?? "";
}
