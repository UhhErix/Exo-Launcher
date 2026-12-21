using System.Runtime.InteropServices;
using Microsoft.Web.WebView2.Core;
using Windows.Foundation;
using Windows.UI;

namespace ExoLauncher.Services;

internal sealed class MusicWebHostWindow
{
    private const string WindowClassName = "ExoMusicWebHostWindow";
    private const uint WsOverlappedWindow = 0x00CF0000;
    private const uint WsPopup = 0x80000000;
    private const uint WsClipChildren = 0x02000000;
    private const uint WsExToolWindow = 0x00000080;
    private const uint WsExNoActivate = 0x08000000;
    private const uint WmDestroy = 0x0002;
    private const uint WmSize = 0x0005;
    private const uint WmPowerBroadcast = 0x0218;
    private const uint WmDpiChanged = 0x02E0;
    private const uint WmAppClose = 0x8001;
    private const uint WmAppActivate = 0x8002;
    private const nint PbtApmResumeSuspend = 0x0007;
    private const nint PbtApmResumeAutomatic = 0x0012;
    private const int SwShowNoActivate = 4;
    private const int SwShow = 5;
    private const int SwRestore = 9;
    private const int SmCxScreen = 0;
    private const int SmCyScreen = 1;
    private const int BlackBrush = 4;
    private const int IdcArrow = 32512;
    private const int DwmwaUseImmersiveDarkMode = 20;
    private const int SizeMinimized = 1;
    private const int HiddenWidth = 1280;
    private const int HiddenHeight = 800;
    private const uint MonitorDefaultToNearest = 2;
    private const uint SwpNoSize = 0x0001;
    private const uint SwpNoMove = 0x0002;
    private const uint SwpNoZOrder = 0x0004;
    private const uint SwpNoActivate = 0x0010;
    private const uint EventSystemForeground = 0x0003;
    private const uint EventSystemMoveSizeStart = 0x000A;
    private const uint EventSystemMoveSizeEnd = 0x000B;
    private const uint EventSystemMinimizeEnd = 0x0017;
    private const uint EventObjectLocationChange = 0x800B;
    private const uint WinEventOutOfContext = 0x0000;
    private const int VkLButton = 0x01;

    private delegate nint WndProcDelegate(nint hwnd, uint msg, nint wParam, nint lParam);
    private delegate void WinEventProc(nint hook, uint evt, nint hwnd, int idObject, int idChild, uint thread, uint time);

    private static readonly WndProcDelegate WindowProc = WndProc;
    private static readonly Dictionary<nint, MusicWebHostWindow> Instances = new();
    private static bool _classRegistered;

    private nint _hwnd;
    private readonly nint _ownerHwnd;
    private readonly bool _modal;
    private readonly uint _uiThreadId;
    private readonly Action<Action>? _postUi;
    private (int Left, int Top, int Right, int Bottom)? _lastOwnerRect;
    private bool _ownerMoving;
    private WinEventProc? _ownerEventProc;
    private nint _ownerLocationHook;
    private nint _ownerStateHook;
    private CoreWebView2Controller? _controller;
    private CoreWebView2? _core;
    private IDisposable? _environmentLease;
    private bool _closed;

    internal nint Handle => _hwnd;
    internal nint OwnerHandle => _ownerHwnd;
    internal bool IsModal => _modal;
    internal CoreWebView2Controller? Controller => _controller;
    internal CoreWebView2? Core => _core;
    internal bool IsClosed => _closed || _hwnd == 0;
    internal bool IsMinimized => _hwnd != 0 && Win32Native.IsIconic(_hwnd);

    internal event Action? Closed;
    internal event Action<bool>? MinimizedChanged;
    internal event Action? PowerResumed;

    private MusicWebHostWindow(nint hwnd, nint ownerHwnd = 0, bool modal = false, (int Left, int Top, int Right, int Bottom)? ownerRect = null, Action<Action>? postUi = null)
    {
        _hwnd = hwnd;
        _ownerHwnd = ownerHwnd;
        _modal = modal;
        _uiThreadId = GetCurrentThreadId();
        _postUi = postUi;
        _lastOwnerRect = ownerRect;
        Instances[hwnd] = this;
        if (ownerHwnd != 0) InstallOwnerTracking();
    }

    internal static (int X, int Y, int Width, int Height) ComputePopupRect(
        (int Left, int Top, int Right, int Bottom)? ownerRect,
        (int Left, int Top, int Right, int Bottom) workArea,
        (int Width, int Height)? size = null)
    {
        var workW = Math.Max(800, workArea.Right - workArea.Left);
        var workH = Math.Max(600, workArea.Bottom - workArea.Top);
        var width = Math.Clamp(size?.Width ?? 540, 420, Math.Max(420, workW - 80));
        var height = Math.Clamp(size?.Height ?? 720, 520, Math.Max(520, workH - 80));
        int x;
        int y;
        if (ownerRect is { } owner && owner.Right > owner.Left && owner.Bottom > owner.Top)
        {
            x = owner.Left + ((owner.Right - owner.Left) - width) / 2;
            y = owner.Top + ((owner.Bottom - owner.Top) - height) / 2;
        }
        else
        {
            x = workArea.Left + (workW - width) / 2;
            y = workArea.Top + (workH - height) / 2;
        }
        var maxX = Math.Max(workArea.Left, workArea.Right - width);
        var maxY = Math.Max(workArea.Top, workArea.Bottom - height);
        return (Math.Clamp(x, workArea.Left, maxX), Math.Clamp(y, workArea.Top, maxY), width, height);
    }

    internal static (int X, int Y, int Width, int Height) ClampRectToWorkArea(
        (int Left, int Top, int Right, int Bottom) rect,
        (int Left, int Top, int Right, int Bottom) workArea)
    {
        var workW = Math.Max(320, workArea.Right - workArea.Left);
        var workH = Math.Max(320, workArea.Bottom - workArea.Top);
        var width = Math.Clamp(Math.Max(1, rect.Right - rect.Left), Math.Min(320, workW), workW);
        var height = Math.Clamp(Math.Max(1, rect.Bottom - rect.Top), Math.Min(320, workH), workH);
        var maxX = Math.Max(workArea.Left, workArea.Right - width);
        var maxY = Math.Max(workArea.Top, workArea.Bottom - height);
        return (Math.Clamp(rect.Left, workArea.Left, maxX), Math.Clamp(rect.Top, workArea.Top, maxY), width, height);
    }

    internal static (int X, int Y, int Width, int Height) ComputeFollowedRect(
        (int Left, int Top, int Right, int Bottom) previousOwner,
        (int Left, int Top, int Right, int Bottom) currentOwner,
        (int Left, int Top, int Right, int Bottom) currentPopup,
        (int Left, int Top, int Right, int Bottom) workArea)
    {
        var dx = currentOwner.Left - previousOwner.Left;
        var dy = currentOwner.Top - previousOwner.Top;
        var moved = (currentPopup.Left + dx, currentPopup.Top + dy, currentPopup.Right + dx, currentPopup.Bottom + dy);
        return ClampRectToWorkArea(moved, workArea);
    }

    internal static (int X, int Y) ComputeFollowedPosition(
        (int Left, int Top, int Right, int Bottom) previousOwner,
        (int Left, int Top, int Right, int Bottom) currentOwner,
        (int Left, int Top, int Right, int Bottom) currentPopup,
        (int Left, int Top, int Right, int Bottom) workArea)
    {
        var (x, y, _, _) = ComputeFollowedRect(previousOwner, currentOwner, currentPopup, workArea);
        return (x, y);
    }

    internal static MusicWebHostWindow CreateHidden(int width = HiddenWidth, int height = HiddenHeight, Action<Action>? postUi = null)
    {
        EnsureClassRegistered();
        var hwnd = CreateWindowExW(
            WsExToolWindow | WsExNoActivate,
            WindowClassName,
            "Exo Music Engine",
            WsPopup | WsClipChildren,
            0,
            0,
            Math.Max(1, width),
            Math.Max(1, height),
            0,
            0,
            GetModuleHandleW(null),
            0);
        if (hwnd == 0)
            throw new InvalidOperationException("Failed to create hidden music host window.");
        return new MusicWebHostWindow(hwnd, postUi: postUi);
    }

    internal static MusicWebHostWindow CreatePopup(string title, (int Width, int Height)? size = null, nint ownerHwnd = 0, bool modal = false, Action<Action>? postUi = null)
    {
        EnsureClassRegistered();
        var validOwner = ownerHwnd != 0 && Win32Native.IsWindow(ownerHwnd) ? ownerHwnd : 0;
        (int Left, int Top, int Right, int Bottom)? ownerRect = null;
        if (validOwner != 0 && !Win32Native.IsIconic(validOwner) && Win32Native.GetWindowRect(validOwner, out var rect)
            && rect.Right > rect.Left && rect.Bottom > rect.Top)
        {
            ownerRect = (rect.Left, rect.Top, rect.Right, rect.Bottom);
        }
        var workArea = GetWorkArea(validOwner);
        var (x, y, width, height) = ComputePopupRect(ownerRect, workArea, size);
        var hwnd = CreateWindowExW(
            0,
            WindowClassName,
            title,
            WsOverlappedWindow | WsClipChildren,
            x,
            y,
            width,
            height,
            validOwner,
            0,
            GetModuleHandleW(null),
            0);
        if (hwnd == 0)
            throw new InvalidOperationException("Failed to create music sign-in window.");
        try
        {
            var dark = 1;
            _ = DwmSetWindowAttribute(hwnd, DwmwaUseImmersiveDarkMode, ref dark, sizeof(int));
        }
        catch { }
        return new MusicWebHostWindow(hwnd, validOwner, modal, ownerRect, postUi);
    }

    internal void AttachController(CoreWebView2Controller controller, bool visible, IDisposable? environmentLease = null)
    {
        _controller = controller;
        _core = controller.CoreWebView2;
        _environmentLease = environmentLease;
        try { controller.DefaultBackgroundColor = Color.FromArgb(255, 0, 0, 0); } catch { }
        SyncBounds();
        try { controller.IsVisible = visible; } catch { }
        if (visible && _hwnd != 0 && Win32Native.GetForegroundWindow() == _hwnd)
            try { controller.MoveFocus(CoreWebView2MoveFocusReason.Programmatic); } catch { }
    }

    internal void SetControllerVisible(bool visible)
    {
        if (_controller is not { } controller) return;
        try { controller.IsVisible = visible; } catch { }
    }

    internal void Show(bool activate)
    {
        if (_hwnd == 0) return;
        if (activate)
        {
            Activate();
            SyncBounds();
            return;
        }
        Win32Native.ShowWindow(_hwnd, SwShowNoActivate);
        SyncBounds();
    }

    internal void Activate()
    {
        var hwnd = _hwnd;
        if (hwnd == 0 || _closed) return;
        if (GetCurrentThreadId() != _uiThreadId)
        {
            if (_postUi is not null) _postUi(Activate);
            else try { PostMessageW(hwnd, WmAppActivate, 0, 0); } catch { }
            return;
        }
        if (Win32Native.IsIconic(hwnd)) Win32Native.ShowWindow(hwnd, SwRestore);
        Win32Native.ShowWindow(hwnd, SwShow);
        SetWindowPos(hwnd, 0, 0, 0, 0, 0, SwpNoMove | SwpNoSize);
        if (!ForegroundWatcher.GiveFront(hwnd)) Win32Native.SetForegroundWindow(hwnd);
        BringWindowToTop(hwnd);
        SetFocus(hwnd);
        if (_controller is { } controller)
            try { controller.MoveFocus(CoreWebView2MoveFocusReason.Programmatic); } catch { }
    }

    internal void Close()
    {
        if (_closed) return;
        var hwnd = _hwnd;
        if (hwnd != 0 && GetCurrentThreadId() != _uiThreadId)
        {
            if (_postUi is not null) _postUi(Close);
            else try { PostMessageW(hwnd, WmAppClose, 0, 0); } catch { }
            return;
        }
        _closed = true;
        UninstallOwnerTracking();
        var controller = _controller;
        var lease = Interlocked.Exchange(ref _environmentLease, null);
        _controller = null;
        _core = null;
        if (controller is not null)
        {
            WebViewEnvironmentLifetime.CloseAndRelease(controller);
        }
        if (hwnd != 0)
        {
            _hwnd = 0;
            Instances.Remove(hwnd);
            try { DestroyWindow(hwnd); } catch { }
        }
        try { lease?.Dispose(); } catch { }
        Closed?.Invoke();
    }

    private void InstallOwnerTracking()
    {
        if (_ownerHwnd == 0) return;
        var threadId = Win32Native.GetWindowThreadProcessId(_ownerHwnd, out var processId);
        if (processId == 0 || threadId == 0) return;
        _ownerEventProc = OnOwnerWinEvent;
        _ownerStateHook = SetWinEventHook(
            EventSystemForeground,
            EventSystemMinimizeEnd,
            0,
            _ownerEventProc,
            processId,
            threadId,
            WinEventOutOfContext);
        _ownerLocationHook = SetWinEventHook(
            EventObjectLocationChange,
            EventObjectLocationChange,
            0,
            _ownerEventProc,
            processId,
            threadId,
            WinEventOutOfContext);
    }

    private void UninstallOwnerTracking()
    {
        var locationHook = Interlocked.Exchange(ref _ownerLocationHook, 0);
        if (locationHook != 0) try { UnhookWinEvent(locationHook); } catch { }
        var stateHook = Interlocked.Exchange(ref _ownerStateHook, 0);
        if (stateHook != 0) try { UnhookWinEvent(stateHook); } catch { }
        _ownerEventProc = null;
    }

    private void OnOwnerWinEvent(nint hook, uint evt, nint hwnd, int idObject, int idChild, uint thread, uint time)
    {
        try
        {
            if (_closed || _hwnd == 0 || _ownerHwnd == 0 || hwnd != _ownerHwnd) return;
            if (evt == EventObjectLocationChange)
            {
                if (idObject != 0 || idChild != 0) return;
                FollowOwner();
                return;
            }
            if (evt == EventSystemMoveSizeStart)
            {
                _ownerMoving = true;
                return;
            }
            if (evt == EventSystemMoveSizeEnd)
            {
                _ownerMoving = false;
                FollowOwner();
                if (_modal) Activate();
                return;
            }
            if (evt == EventSystemMinimizeEnd)
            {
                _ownerMoving = false;
                RestoreWithOwner();
                return;
            }
            if (evt == EventSystemForeground)
            {
                if (!_modal || _ownerMoving || Win32Native.IsIconic(_ownerHwnd)) return;
                if ((GetAsyncKeyState(VkLButton) & 0x8000) != 0) return;
                Activate();
            }
        }
        catch { }
    }

    private void FollowOwner()
    {
        if (_hwnd == 0 || _ownerHwnd == 0 || Win32Native.IsIconic(_ownerHwnd) || Win32Native.IsIconic(_hwnd)) return;
        if (!Win32Native.GetWindowRect(_ownerHwnd, out var ownerRaw) || ownerRaw.Right <= ownerRaw.Left || ownerRaw.Bottom <= ownerRaw.Top) return;
        var currentOwner = (ownerRaw.Left, ownerRaw.Top, ownerRaw.Right, ownerRaw.Bottom);
        if (_lastOwnerRect is not { } previousOwner)
        {
            _lastOwnerRect = currentOwner;
            return;
        }
        if (currentOwner.Left == previousOwner.Left && currentOwner.Top == previousOwner.Top)
        {
            _lastOwnerRect = currentOwner;
            return;
        }
        _lastOwnerRect = currentOwner;
        if (!Win32Native.GetWindowRect(_hwnd, out var popupRaw)) return;
        var currentPopup = (popupRaw.Left, popupRaw.Top, popupRaw.Right, popupRaw.Bottom);
        var popupW = Math.Max(1, currentPopup.Right - currentPopup.Left);
        var popupH = Math.Max(1, currentPopup.Bottom - currentPopup.Top);
        var workArea = GetWorkArea(_ownerHwnd);
        var (newX, newY, newW, newH) = ComputeFollowedRect(previousOwner, currentOwner, currentPopup, workArea);
        if (newW != popupW || newH != popupH)
        {
            SetWindowPos(_hwnd, 0, newX, newY, newW, newH, SwpNoZOrder | SwpNoActivate);
            SyncBounds();
        }
        else if (newX != currentPopup.Left || newY != currentPopup.Top)
        {
            SetWindowPos(_hwnd, 0, newX, newY, 0, 0, SwpNoSize | SwpNoZOrder | SwpNoActivate);
        }
    }

    private void RestoreWithOwner()
    {
        if (_hwnd == 0 || _ownerHwnd == 0 || Win32Native.IsIconic(_ownerHwnd)) return;
        if (Win32Native.GetWindowRect(_ownerHwnd, out var ownerRaw) && ownerRaw.Right > ownerRaw.Left && ownerRaw.Bottom > ownerRaw.Top)
        {
            var currentOwner = (ownerRaw.Left, ownerRaw.Top, ownerRaw.Right, ownerRaw.Bottom);
            if (_lastOwnerRect is { } previousOwner && (currentOwner.Left != previousOwner.Left || currentOwner.Top != previousOwner.Top)
                && Win32Native.GetWindowRect(_hwnd, out var popupRaw))
            {
                var currentPopup = (popupRaw.Left, popupRaw.Top, popupRaw.Right, popupRaw.Bottom);
                var popupW = Math.Max(1, currentPopup.Right - currentPopup.Left);
                var popupH = Math.Max(1, currentPopup.Bottom - currentPopup.Top);
                var (newX, newY, newW, newH) = ComputeFollowedRect(previousOwner, currentOwner, currentPopup, GetWorkArea(_ownerHwnd));
                if (newW != popupW || newH != popupH)
                {
                    SetWindowPos(_hwnd, 0, newX, newY, newW, newH, SwpNoZOrder | SwpNoActivate);
                    SyncBounds();
                }
                else
                {
                    SetWindowPos(_hwnd, 0, newX, newY, 0, 0, SwpNoSize | SwpNoZOrder | SwpNoActivate);
                }
            }
            _lastOwnerRect = currentOwner;
        }
        Activate();
    }

    private static (int Left, int Top, int Right, int Bottom) GetWorkArea(nint hwnd)
    {
        var monitor = hwnd != 0 ? Win32Native.MonitorFromWindow(hwnd, MonitorDefaultToNearest) : 0;
        if (monitor != 0)
        {
            var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
            if (GetMonitorInfoW(monitor, ref info) && info.Work.Right > info.Work.Left && info.Work.Bottom > info.Work.Top)
                return (info.Work.Left, info.Work.Top, info.Work.Right, info.Work.Bottom);
        }
        var screenW = Math.Max(800, GetSystemMetrics(SmCxScreen));
        var screenH = Math.Max(600, GetSystemMetrics(SmCyScreen));
        return (0, 0, screenW, screenH);
    }

    private void SyncBounds()
    {
        if (_controller is not { } controller || _hwnd == 0) return;
        try
        {
            if (GetClientRect(_hwnd, out var rect))
            {
                var w = Math.Max(1, rect.Right - rect.Left);
                var h = Math.Max(1, rect.Bottom - rect.Top);
                controller.Bounds = new Rect(0, 0, w, h);
            }
            else
            {
                controller.Bounds = new Rect(0, 0, HiddenWidth, HiddenHeight);
            }
        }
        catch { }
    }

    private static void EnsureClassRegistered()
    {
        if (_classRegistered) return;
        var wc = new WndClassExW
        {
            CbSize = (uint)Marshal.SizeOf<WndClassExW>(),
            LpfnWndProc = Marshal.GetFunctionPointerForDelegate(WindowProc),
            HInstance = GetModuleHandleW(null),
            HCursor = LoadCursorW(0, IdcArrow),
            HbrBackground = GetStockObject(BlackBrush),
            LpszClassName = WindowClassName,
        };
        RegisterClassExW(ref wc);
        _classRegistered = true;
    }

    private static nint WndProc(nint hwnd, uint msg, nint wParam, nint lParam)
    {
        try
        {
            if (Instances.TryGetValue(hwnd, out var host))
            {
                if (msg == WmSize)
                {
                    host.SyncBounds();
                    try { host.MinimizedChanged?.Invoke(wParam == SizeMinimized); } catch { }
                }
                else if (msg == WmDpiChanged && lParam != 0)
                {
                    var suggested = Marshal.PtrToStructure<RectStruct>(lParam);
                    var (x, y, w, h) = ClampRectToWorkArea((suggested.Left, suggested.Top, suggested.Right, suggested.Bottom), GetWorkArea(hwnd));
                    SetWindowPos(hwnd, 0, x, y, w, h, SwpNoZOrder | SwpNoActivate);
                    host.SyncBounds();
                    return 0;
                }
                else if (msg == WmAppClose)
                {
                    host.Close();
                    return 0;
                }
                else if (msg == WmAppActivate)
                {
                    host.Activate();
                    return 0;
                }
                else if (msg == WmPowerBroadcast && (wParam == PbtApmResumeAutomatic || wParam == PbtApmResumeSuspend))
                {
                    try { host.PowerResumed?.Invoke(); } catch { }
                }
                else if (msg == WmDestroy)
                {
                    Instances.Remove(hwnd);
                    host._hwnd = 0;
                    host.UninstallOwnerTracking();
                    if (!host._closed)
                    {
                        host._closed = true;
                        var controller = host._controller;
                        var lease = Interlocked.Exchange(ref host._environmentLease, null);
                        host._controller = null;
                        host._core = null;
                        if (controller is not null)
                        {
                            WebViewEnvironmentLifetime.CloseAndRelease(controller);
                        }
                        try { lease?.Dispose(); } catch { }
                        try { host.Closed?.Invoke(); } catch { }
                    }
                }
            }
        }
        catch { }
        return DefWindowProcW(hwnd, msg, wParam, lParam);
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct WndClassExW
    {
        public uint CbSize;
        public uint Style;
        public nint LpfnWndProc;
        public int CbClsExtra;
        public int CbWndExtra;
        public nint HInstance;
        public nint HIcon;
        public nint HCursor;
        public nint HbrBackground;
        public nint LpszMenuName;
        public string LpszClassName;
        public nint HIconSm;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct RectStruct
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfo
    {
        public int Size;
        public RectStruct Monitor;
        public RectStruct Work;
        public uint Flags;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern ushort RegisterClassExW(ref WndClassExW lpWndClass);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern nint CreateWindowExW(
        uint exStyle,
        string className,
        string windowName,
        uint style,
        int x,
        int y,
        int width,
        int height,
        nint parent,
        nint menu,
        nint instance,
        nint param);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool DestroyWindow(nint hwnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern nint DefWindowProcW(nint hwnd, uint msg, nint wParam, nint lParam);

    [DllImport("user32.dll")]
    private static extern bool GetClientRect(nint hwnd, out RectStruct lpRect);

    [DllImport("user32.dll")]
    private static extern int GetSystemMetrics(int index);

    [DllImport("user32.dll")]
    private static extern bool GetMonitorInfoW(nint monitor, ref MonitorInfo info);

    [DllImport("user32.dll")]
    private static extern bool SetWindowPos(nint hwnd, nint insertAfter, int x, int y, int cx, int cy, uint flags);

    [DllImport("user32.dll")]
    private static extern bool BringWindowToTop(nint hwnd);

    [DllImport("user32.dll")]
    private static extern nint SetFocus(nint hwnd);

    [DllImport("user32.dll")]
    private static extern short GetAsyncKeyState(int vKey);

    [DllImport("user32.dll")]
    private static extern nint SetWinEventHook(uint eventMin, uint eventMax, nint module, WinEventProc callback, uint processId, uint threadId, uint flags);

    [DllImport("user32.dll")]
    private static extern bool UnhookWinEvent(nint hook);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern nint LoadCursorW(nint hInstance, int cursorName);

    [DllImport("user32.dll")]
    private static extern bool PostMessageW(nint hwnd, uint msg, nint wParam, nint lParam);

    [DllImport("kernel32.dll")]
    private static extern uint GetCurrentThreadId();

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern nint GetModuleHandleW(string? moduleName);

    [DllImport("gdi32.dll")]
    private static extern nint GetStockObject(int fnObject);

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(nint hwnd, int attr, ref int attrValue, int attrSize);
}