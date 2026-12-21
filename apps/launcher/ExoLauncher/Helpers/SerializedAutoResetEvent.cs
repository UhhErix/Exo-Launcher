namespace ExoLauncher.Helpers;

internal sealed class SerializedAutoResetEvent : IDisposable
{
    private readonly AutoResetEvent _event = new(false);
    private readonly ManualResetEvent _closed = new(false);
    private readonly Lock _gate = new();
    private bool _disposed;
    private int _waiters;
    internal int WaiterCountForTests { get { lock (_gate) return _waiters; } }

    public bool Set()
    {
        lock (_gate)
        {
            if (_disposed) return false;
            _event.Set();
            return true;
        }
    }

    public int WaitAny(WaitHandle other)
    {
        lock (_gate)
        {
            if (_disposed) return -1;
            _waiters++;
        }
        try
        {
            return WaitHandle.WaitAny([_closed, other, _event]) - 1;
        }
        catch (ObjectDisposedException)
        {
            return -1;
        }
        finally
        {
            lock (_gate)
            {
                _waiters--;
                if (_waiters == 0 && _disposed) ReleaseHandles();
            }
        }
    }

    private void ReleaseHandles()
    {
        _event.Dispose();
        _closed.Dispose();
    }

    public void Dispose()
    {
        lock (_gate)
        {
            if (_disposed) return;
            _disposed = true;
            _closed.Set();
            if (_waiters == 0) ReleaseHandles();
        }
    }
}
