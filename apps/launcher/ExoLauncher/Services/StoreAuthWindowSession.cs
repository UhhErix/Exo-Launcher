using ExoLauncher.Adapters;
using Microsoft.UI.Dispatching;

namespace ExoLauncher.Services;

internal sealed class StoreAuthWindowSession : IDisposable
{
    private readonly object _stateGate = new();
    private readonly string _logName;
    private DispatcherQueue? _queue;
    private StoreAuthWindow? _auth;
    private TaskCompletionSource<string>? _codeTcs;
    private bool _disposed;

    internal StoreAuthWindowSession(string logName) => _logName = logName;

    internal bool IsDisposed => _disposed;
    internal DispatcherQueue? Queue => _queue;

    internal void AttachDispatcher(DispatcherQueue queue) => _queue = queue;

    internal static AuthResult Failure(string message) => new()
    {
        Ok = false,
        RequiresUserAction = true,
        Message = message,
    };

    internal async Task<string> CaptureAuthorizationCodeAsync(
        DispatcherQueue queue,
        TimeSpan loginTimeout,
        Func<TaskCompletionSource<string>, StoreAuthWindow.Options> buildOptions,
        CancellationToken ct)
    {
        var readyTcs = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var codeTcs = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);

        void Build()
        {
            try
            {
                CloseWindowCore();
                var auth = new StoreAuthWindow(buildOptions(codeTcs));
                lock (_stateGate)
                {
                    _auth = auth;
                    _codeTcs = codeTcs;
                }
                auth.Closed += () =>
                {
                    lock (_stateGate)
                    {
                        if (ReferenceEquals(_auth, auth)) _auth = null;
                        if (ReferenceEquals(_codeTcs, codeTcs)) _codeTcs = null;
                    }
                    codeTcs.TrySetCanceled();
                };
                _ = StartAsync(auth, readyTcs, codeTcs);
            }
            catch (Exception ex)
            {
                readyTcs.TrySetException(ex);
                codeTcs.TrySetException(ex);
            }
        }

        if (!queue.HasThreadAccess)
        {
            if (!queue.Enqueue(Build))
                throw new InvalidOperationException($"{_logName} UI queue is unavailable.");
        }
        else
            Build();

        var deadline = DateTimeOffset.UtcNow + loginTimeout;
        await readyTcs.Task.WaitAsync(TimeSpan.FromSeconds(30), ct).ConfigureAwait(true);
        var remaining = deadline - DateTimeOffset.UtcNow;
        if (remaining <= TimeSpan.Zero) throw new TimeoutException();
        return await codeTcs.Task.WaitAsync(remaining, ct).ConfigureAwait(true);
    }

    private async Task StartAsync(
        StoreAuthWindow auth,
        TaskCompletionSource<bool> readyTcs,
        TaskCompletionSource<string> codeTcs)
    {
        try
        {
            await auth.StartAsync();
            readyTcs.TrySetResult(true);
        }
        catch (Exception ex)
        {
            AppLog.Warn($"{_logName}: browser could not start: {ex.GetType().Name}: {ex.Message}");
            readyTcs.TrySetException(ex);
            codeTcs.TrySetException(ex);
        }
    }

    internal void CloseWindow()
    {
        var queue = _queue;
        if (queue is null) return;
        if (!queue.HasThreadAccess) queue.Enqueue(CloseWindowCore);
        else CloseWindowCore();
    }

    private void CloseWindowCore()
    {
        StoreAuthWindow? auth;
        lock (_stateGate)
        {
            auth = _auth;
            _auth = null;
        }
        try { auth?.Close(); }
        catch { }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        lock (_stateGate) _codeTcs?.TrySetCanceled();
        CloseWindow();
    }
}
