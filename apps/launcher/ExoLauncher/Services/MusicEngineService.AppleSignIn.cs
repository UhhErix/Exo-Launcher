namespace ExoLauncher.Services;

internal sealed class AppleSignInGate
{
    private readonly Lock _sync = new();
    private Action<Action>? _dispatch;
    private MusicWebHostWindow? _window;
    private TaskCompletionSource? _cancelled;
    private TaskCompletionSource? _windowOpened;
    private bool _inFlight;
    private bool _timedOutOpening;

    internal AppleSignInGate(Action<Action>? dispatch = null)
    {
        _dispatch = dispatch;
    }

    internal void SetDispatcher(Action<Action>? dispatch)
    {
        lock (_sync) _dispatch = dispatch;
    }

    internal bool InFlight
    {
        get { lock (_sync) return _inFlight; }
    }

    internal bool TimedOutOpening
    {
        get { lock (_sync) return _timedOutOpening; }
    }

    internal bool HasOpenWindow
    {
        get
        {
            MusicWebHostWindow? window;
            lock (_sync) window = _window;
            return window is not null && !window.IsClosed;
        }
    }

    internal Task? CancelledTask
    {
        get { lock (_sync) return _cancelled?.Task; }
    }

    internal Task? WindowOpenedTask
    {
        get { lock (_sync) return _windowOpened?.Task; }
    }

    internal bool TryBegin()
    {
        lock (_sync)
        {
            if (_inFlight) return false;
            _inFlight = true;
            _timedOutOpening = false;
            _window = null;
            _cancelled = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            _windowOpened = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            return true;
        }
    }

    internal void AttachWindow(MusicWebHostWindow? window)
    {
        TaskCompletionSource? opened = null;
        lock (_sync)
        {
            if (!_inFlight) return;
            _window = window;
            if (window is not null) opened = _windowOpened;
        }
        try { opened?.TrySetResult(); } catch { }
    }

    internal bool OwnsWindow(MusicWebHostWindow? window)
    {
        lock (_sync) return window is not null && ReferenceEquals(_window, window);
    }

    internal void FocusWindow()
    {
        MusicWebHostWindow? window;
        Action<Action>? dispatch;
        lock (_sync)
        {
            window = _window;
            dispatch = _dispatch;
        }
        if (window is null) return;
        if (dispatch is not null)
        {
            try { dispatch(() => { try { window.Activate(); } catch { } }); } catch { }
            return;
        }
        try { window.Activate(); } catch { }
    }

    internal void CloseWindow()
    {
        MusicWebHostWindow? window;
        Action<Action>? dispatch;
        lock (_sync)
        {
            window = _window;
            dispatch = _dispatch;
        }
        if (window is null) return;
        if (dispatch is not null)
        {
            try { dispatch(() => { try { window.Close(); } catch { } }); } catch { }
            return;
        }
        try { window.Close(); } catch { }
    }

    internal void Cancel(bool timedOutOpening = false)
    {
        TaskCompletionSource? cancelled;
        lock (_sync)
        {
            if (timedOutOpening) _timedOutOpening = true;
            cancelled = _cancelled;
        }
        try { cancelled?.TrySetResult(); } catch { }
    }

    internal void Release()
    {
        lock (_sync)
        {
            _inFlight = false;
            _timedOutOpening = false;
            _window = null;
            _cancelled = null;
            _windowOpened = null;
        }
    }
}

internal sealed partial class MusicEngineService
{
    internal const string AppleSignInOpenPrompt = "Finish signing in in the Apple window";

    private readonly AppleSignInGate _appleSignInGate = new();

    private void FocusAppleSignInWindow()
    {
        ForegroundWatcher.Asked("Apple Music's sign-in window, asked for again");
        _appleSignInGate.FocusWindow();
    }

    private static async Task ObserveFaultsAsync(Task task)
    {
        try { await task.ConfigureAwait(false); } catch { }
    }
}