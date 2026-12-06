namespace ExoLauncher.Services;

internal sealed class FpsTicker : IDisposable
{
    internal readonly record struct Line(int Fps, string? Items);
    internal readonly record struct Look(Line? Line, uint NextMs, IntPtr Screen = default);

    private readonly Func<Look> _read;
    private readonly Timer _timer;
    private int _running;
    private int _disposed;

    internal FpsTicker(Func<Look> read, Func<string> position)
    {
        _ = position;
        _read = read;
        _timer = new Timer(_ => Tick(), null, 500, Timeout.Infinite);
    }

    internal void Touch()
    {
        if (Volatile.Read(ref _disposed) != 0) return;
        try { _timer.Change(0, Timeout.Infinite); } catch (ObjectDisposedException) { }
    }

    private void Tick()
    {
        if (Volatile.Read(ref _disposed) != 0 || Interlocked.Exchange(ref _running, 1) == 1) return;
        uint next;
        try
        {
            next = _read().NextMs;
        }
        catch
        {
            next = 1000;
        }
        finally
        {
            Volatile.Write(ref _running, 0);
        }
        if (Volatile.Read(ref _disposed) != 0) return;
        try { _timer.Change(Math.Max(250, (int)next), Timeout.Infinite); } catch (ObjectDisposedException) { }
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
        _timer.Dispose();
    }
}
