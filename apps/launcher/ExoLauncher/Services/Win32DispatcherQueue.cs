using System.Runtime.InteropServices;

namespace Microsoft.UI.Dispatching;

public enum DispatcherQueuePriority
{
    Low = -10,
    Normal = 0,
    High = 10,
}

public delegate void DispatcherQueueHandler();

public sealed class DispatcherQueue
{
    private const uint WmAppDispatch = 0x8001;
    private static readonly IntPtr HwndMessage = new(-3);

    [ThreadStatic]
    private static DispatcherQueue? _current;

    private readonly Lock _gate = new();
    private readonly Queue<DispatcherQueueHandler> _high = new();
    private readonly Queue<DispatcherQueueHandler> _normal = new();
    private readonly Queue<DispatcherQueueHandler> _low = new();
    private readonly int _threadId;
    private IntPtr _hwnd;

    internal DispatcherQueue(int threadId, IntPtr hwnd)
    {
        _threadId = threadId;
        _hwnd = hwnd;
    }

    public bool HasThreadAccess => Environment.CurrentManagedThreadId == _threadId;

    public static DispatcherQueue? GetForCurrentThread() => _current;

    internal static void SetCurrent(DispatcherQueue? queue) => _current = queue;

    public bool TryEnqueue(DispatcherQueueHandler callback) =>
        TryEnqueue(DispatcherQueuePriority.Normal, callback);

    public bool TryEnqueue(DispatcherQueuePriority priority, DispatcherQueueHandler callback)
    {
        if (callback is null) return false;
        lock (_gate)
        {
            if (_hwnd == IntPtr.Zero || !PostMessageW(_hwnd, WmAppDispatch, IntPtr.Zero, IntPtr.Zero))
                return false;
            var queue = priority switch
            {
                DispatcherQueuePriority.High => _high,
                DispatcherQueuePriority.Low => _low,
                _ => _normal,
            };
            queue.Enqueue(callback);
            return true;
        }
    }

    internal void DrainPending()
    {
        while (true)
        {
            DispatcherQueueHandler? work;
            lock (_gate)
            {
                if (!_high.TryDequeue(out work) && !_normal.TryDequeue(out work) && !_low.TryDequeue(out work))
                    return;
            }
            UiGuard.Run(work.Invoke);
        }
    }

    internal void RequestShutdown()
    {
        lock (_gate)
        {
            if (_hwnd == IntPtr.Zero) return;
            PostMessageW(_hwnd, WmAppDispatch, IntPtr.Zero, IntPtr.Zero);
            _hwnd = IntPtr.Zero;
        }
    }

    internal static IntPtr CreateMessageWindow() =>
        CreateWindowExW(0, "STATIC", "", 0, 0, 0, 0, 0, HwndMessage, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);

    internal static void DestroyMessageWindow(IntPtr hwnd)
    {
        if (hwnd != IntPtr.Zero) DestroyWindow(hwnd);
    }

    internal static void RunMessageLoop(DispatcherQueue queue)
    {
        while (GetMessageW(out var msg, IntPtr.Zero, 0, 0) > 0)
        {
            if (msg.Message != WmAppDispatch)
            {
                TranslateMessage(ref msg);
                DispatchMessageW(ref msg);
            }
            queue.DrainPending();
            lock (queue._gate)
            {
                if (queue._hwnd == IntPtr.Zero) break;
            }
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Point
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Msg
    {
        public IntPtr Hwnd;
        public uint Message;
        public IntPtr WParam;
        public IntPtr LParam;
        public uint Time;
        public Point Pt;
        public uint Private;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr CreateWindowExW(
        uint exStyle,
        string className,
        string windowName,
        uint style,
        int x,
        int y,
        int width,
        int height,
        IntPtr parent,
        IntPtr menu,
        IntPtr instance,
        IntPtr param);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DestroyWindow(IntPtr hwnd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern int GetMessageW(out Msg msg, IntPtr hwnd, uint filterMin, uint filterMax);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool TranslateMessage(ref Msg msg);

    [DllImport("user32.dll")]
    private static extern IntPtr DispatchMessageW(ref Msg msg);
}

public sealed class DispatcherQueueController
{
    private readonly TaskCompletionSource _exited;

    private DispatcherQueueController(DispatcherQueue queue, TaskCompletionSource exited)
    {
        DispatcherQueue = queue;
        _exited = exited;
    }

    public DispatcherQueue DispatcherQueue { get; }

    public static DispatcherQueueController CreateOnDedicatedThread()
    {
        var ready = new TaskCompletionSource<DispatcherQueue>(TaskCreationOptions.RunContinuationsAsynchronously);
        var exited = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var thread = new Thread(() =>
        {
            var hwnd = IntPtr.Zero;
            try
            {
                hwnd = DispatcherQueue.CreateMessageWindow();
                if (hwnd == IntPtr.Zero) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
                var queue = new DispatcherQueue(Environment.CurrentManagedThreadId, hwnd);
                DispatcherQueue.SetCurrent(queue);
                ready.SetResult(queue);
                try { DispatcherQueue.RunMessageLoop(queue); }
                finally
                {
                    queue.RequestShutdown();
                    queue.DrainPending();
                }
            }
            catch (Exception ex)
            {
                if (!ready.TrySetException(ex)) CrashBreadcrumb.Record("dispatcher", ex);
            }
            finally
            {
                DispatcherQueue.SetCurrent(null);
                DispatcherQueue.DestroyMessageWindow(hwnd);
                exited.TrySetResult();
            }
        })
        {
            IsBackground = true,
            Name = "Exo Headless STA Dispatcher",
        };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        return new DispatcherQueueController(ready.Task.GetAwaiter().GetResult(), exited);
    }

    public ShutdownAwaitable ShutdownQueueAsync()
    {
        DispatcherQueue.RequestShutdown();
        return new ShutdownAwaitable(_exited.Task);
    }

    public readonly struct ShutdownAwaitable(Task task)
    {
        public Task AsTask() => task;
        public System.Runtime.CompilerServices.TaskAwaiter GetAwaiter() => task.GetAwaiter();
    }
}

public sealed class DispatcherQueueSynchronizationContext(DispatcherQueue dispatcherQueue) : SynchronizationContext
{
    private readonly DispatcherQueue _dispatcherQueue = dispatcherQueue;

    public override void Post(SendOrPostCallback d, object? state) =>
        _dispatcherQueue.TryEnqueue(() => d(state));

    public override void Send(SendOrPostCallback d, object? state)
    {
        if (_dispatcherQueue.HasThreadAccess)
        {
            d(state);
            return;
        }
        using var done = new ManualResetEventSlim(false);
        Exception? error = null;
        if (!_dispatcherQueue.TryEnqueue(() =>
        {
            try { d(state); }
            catch (Exception ex) { error = ex; }
            finally { done.Set(); }
        }))
        {
            return;
        }
        done.Wait();
        if (error is not null) System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(error).Throw();
    }

    public override SynchronizationContext CreateCopy() =>
        new DispatcherQueueSynchronizationContext(_dispatcherQueue);
}
