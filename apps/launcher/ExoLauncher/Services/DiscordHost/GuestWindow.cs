using System.Runtime.InteropServices;

namespace ExoLauncher.Services.DiscordHost;

internal sealed record GuestWindowState
{
    public long Hwnd { get; init; }
    public int Style { get; init; }
    public int ExStyle { get; init; }
    public long Parent { get; init; }
    public long Owner { get; init; }
    public int ShowCmd { get; init; }
    public int PlacementFlags { get; init; }
    public int MinX { get; init; }
    public int MinY { get; init; }
    public int MaxX { get; init; }
    public int MaxY { get; init; }
    public int Left { get; init; }
    public int Top { get; init; }
    public int Right { get; init; }
    public int Bottom { get; init; }
    public int NormalLeft { get; init; }
    public int NormalTop { get; init; }
    public int NormalRight { get; init; }
    public int NormalBottom { get; init; }
    public bool Visible { get; init; }
}

internal readonly record struct CaptionProbe(int Rows, int HitAtTop, int HitAtButtons, int Dpi);

internal readonly record struct ProcessThrottle(bool EcoQos, int Priority);

internal static class GuestWindow
{
    internal const int GwlStyle = -16;
    internal const int GwlExStyle = -20;
    internal const int GwlpHwndParent = -8;
    internal const int GwOwner = 4;
    internal const int GwHwndPrev = 3;
    internal const int GwHwndNext = 2;
    internal static readonly nint HwndTop = 0;
    internal static readonly nint HwndTopmost = -1;
    internal static readonly nint HwndNotTopmost = -2;
    internal const int WsExTopmost = 0x00000008;

    internal const int WsChild = 0x4000_0000;
    internal const int WsPopup = unchecked((int)0x8000_0000);
    internal const int WsCaption = 0x00C0_0000;
    internal const int WsThickFrame = 0x0004_0000;
    internal const int WsSysMenu = 0x0008_0000;
    internal const int WsMinimizeBox = 0x0002_0000;
    internal const int WsMaximizeBox = 0x0001_0000;
    internal const int WsVisible = 0x1000_0000;
    internal const int WsMinimize = 0x2000_0000;
    internal const int WsMaximize = 0x0100_0000;
    internal const int WsClipSiblings = 0x0400_0000;
    internal const int WsClipChildren = 0x0200_0000;
    internal const int WsDisabled = 0x0800_0000;

    internal const int WsExAppWindow = 0x0004_0000;
    internal const int WsExToolWindow = 0x0000_0080;
    internal const int WsExWindowEdge = 0x0000_0100;
    internal const int WsExNoRedirectionBitmap = 0x0020_0000;
    internal const int WsExNoActivate = 0x0800_0000;

    internal const int HtClient = 1;
    internal const int HtCaption = 2;
    internal const int HtMinButton = 8;
    internal const int HtMaxButton = 9;
    internal const int HtTop = 12;
    internal const int HtTopLeft = 13;
    internal const int HtTopRight = 14;
    internal const int HtBorder = 18;
    internal const int HtClose = 20;

    internal const int SwHide = 0;
    internal const int SwShowNormal = 1;
    internal const int SwShowMinimized = 2;
    internal const int SwShowMaximized = 3;
    internal const int SwShowNoActivate = 4;
    internal const int SwMinimize = 6;
    internal const int SwShowMinNoActivate = 7;
    internal const int SwShowNa = 8;
    internal const int SwRestore = 9;

    internal const uint SwpNoSize = 0x0001;
    internal const uint SwpNoMove = 0x0002;
    internal const uint SwpNoZOrder = 0x0004;
    internal const uint SwpNoActivate = 0x0010;
    internal const uint SwpFrameChanged = 0x0020;
    internal const uint SwpShowWindow = 0x0040;
    internal const uint SwpNoOwnerZOrder = 0x0200;
    internal const uint SwpAsyncWindowPos = 0x4000;

    private const int FrameStyles = WsCaption | WsThickFrame | WsSysMenu | WsMinimizeBox | WsMaximizeBox;
    private const int HostedStyles = FrameStyles | WsChild | WsPopup | WsMaximize | WsMinimize;
    private const int HostedExStyles = WsExAppWindow | WsExToolWindow | WsExTopmost;

    internal static (int Style, int ExStyle) EmbeddedStyles(int style, int exStyle, DiscordEmbedMode mode)
    {
        var stripped = style & ~(FrameStyles | WsMaximize | WsMinimize | WsVisible);
        var nextStyle = mode == DiscordEmbedMode.Child
            ? (stripped & ~WsPopup) | WsChild
            : stripped & ~WsChild;
        var nextEx = (exStyle & ~WsExAppWindow) | WsExToolWindow;
        return (nextStyle, nextEx);
    }

    internal static GuestWindowState? Capture(nint hwnd)
    {
        if (hwnd == 0 || !IsWindow(hwnd))
            return null;
        var style = (int)GetWindowLongPtrW(hwnd, GwlStyle);
        var exStyle = (int)GetWindowLongPtrW(hwnd, GwlExStyle);
        var placement = new WindowPlacement { Length = Marshal.SizeOf<WindowPlacement>() };
        if (!GetWindowPlacement(hwnd, ref placement))
            return null;
        if (!GetWindowRect(hwnd, out var rect))
            return null;
        return new GuestWindowState
        {
            Hwnd = hwnd,
            Style = style,
            ExStyle = exStyle,
            Parent = (style & WsChild) != 0 ? GetParent(hwnd) : 0,
            Owner = GetWindow(hwnd, GwOwner),
            ShowCmd = placement.ShowCmd,
            PlacementFlags = placement.Flags,
            MinX = placement.MinPosition.X,
            MinY = placement.MinPosition.Y,
            MaxX = placement.MaxPosition.X,
            MaxY = placement.MaxPosition.Y,
            Left = rect.Left,
            Top = rect.Top,
            Right = rect.Right,
            Bottom = rect.Bottom,
            NormalLeft = placement.Normal.Left,
            NormalTop = placement.Normal.Top,
            NormalRight = placement.Normal.Right,
            NormalBottom = placement.Normal.Bottom,
            Visible = IsWindowVisible(hwnd),
        };
    }

    internal static bool Apply(nint hwnd, GuestWindowState saved, DiscordEmbedMode mode, nint container, GuestPlacement place, bool visible)
    {
        if (!ApplyFrame(hwnd, saved, mode, container))
            return false;
        PlaceGuest(hwnd, mode, place);
        if (mode == DiscordEmbedMode.Overlay)
            ClipCaptionRow(hwnd, place);
        ShowWindow(hwnd, visible ? SwShowNoActivate : SwHide);
        return true;
    }

    internal static bool ApplyFrame(nint hwnd, GuestWindowState saved, DiscordEmbedMode mode, nint container)
    {
        if (IsIconic(hwnd) || IsZoomed(hwnd))
            ShowWindow(hwnd, SwRestore);
        if (!HideTaskbarButton(hwnd))
            return false;
        var (style, exStyle) = EmbeddedStyles(saved.Style, saved.ExStyle, mode);
        exStyle = (exStyle & ~WsExTopmost) | ((int)GetWindowLongPtrW(hwnd, GwlExStyle) & WsExTopmost);
        if (((int)GetWindowLongPtrW(hwnd, GwlStyle) & WsChild) == 0)
            SetWindowLongPtrW(hwnd, GwlpHwndParent, 0);
        SetWindowLongPtrW(hwnd, GwlStyle, (nint)style);
        SetWindowLongPtrW(hwnd, GwlExStyle, (nint)exStyle);

        if (mode == DiscordEmbedMode.Child)
        {
            if (container == 0)
                return false;
            if (SetParent(hwnd, container) == 0 && GetParent(hwnd) != container)
                return false;
            SetWindowRgn(hwnd, 0, true);
        }
        else if (SetParent(hwnd, 0) == 0 && GetParent(hwnd) != 0)
        {
            return false;
        }

        return true;
    }

    internal static bool HideTaskbarButton(nint hwnd)
    {
        ShowWindow(hwnd, SwHide);
        var current = (int)GetWindowLongPtrW(hwnd, GwlExStyle);
        var hidden = (current & ~WsExAppWindow) | WsExToolWindow;
        if (current != hidden)
        {
            SetWindowLongPtrW(hwnd, GwlExStyle, (nint)hidden);
            RefreshFrame(hwnd);
        }
        DeleteTaskbarTab(hwnd);
        return ((int)GetWindowLongPtrW(hwnd, GwlExStyle) & (WsExAppWindow | WsExToolWindow)) == WsExToolWindow;
    }

    internal static void EnsureTaskbarHidden(nint hwnd)
    {
        if (hwnd == 0 || !IsWindow(hwnd))
            return;
        var current = (int)GetWindowLongPtrW(hwnd, GwlExStyle);
        var hidden = (current & ~WsExAppWindow) | WsExToolWindow;
        if (current != hidden)
        {
            SetWindowLongPtrW(hwnd, GwlExStyle, (nint)hidden);
            RefreshFrame(hwnd);
            DeleteTaskbarTab(hwnd);
        }
    }

    internal static void DeleteTaskbarTab(nint hwnd) => InvokeTaskbarList(hwnd, deleteTab: true);

    internal static void AddTaskbarTab(nint hwnd) => InvokeTaskbarList(hwnd, deleteTab: false);

    private static unsafe void InvokeTaskbarList(nint hwnd, bool deleteTab)
    {
        if (hwnd == 0 || !IsWindow(hwnd))
            return;
        var hrInit = CoInitializeEx(0, 2);
        var uninit = hrInit is 0 or 1;
        nint list = 0;
        try
        {
            var clsid = ClsidTaskbarList;
            var iid = IidTaskbarList;
            if (CoCreateInstance(ref clsid, 0, 1, ref iid, out list) != 0 || list == 0)
                return;
            var vtable = *(nint**)list;
            var hrTaskbar = ((delegate* unmanaged[Stdcall]<nint, int>)vtable[3])(list);
            if (hrTaskbar != 0)
                return;
            if (deleteTab)
                ((delegate* unmanaged[Stdcall]<nint, nint, int>)vtable[5])(list, hwnd);
            else
                ((delegate* unmanaged[Stdcall]<nint, nint, int>)vtable[4])(list, hwnd);
        }
        catch
        {
        }
        finally
        {
            if (list != 0)
            {
                var vtable = *(nint**)list;
                ((delegate* unmanaged[Stdcall]<nint, uint>)vtable[2])(list);
            }
            if (uninit)
                Ole32CoUninitialize();
        }
    }

    private static readonly Guid ClsidTaskbarList = new("56FDF344-FD6D-11d0-958A-006097C9A090");
    private static readonly Guid IidTaskbarList = new("56FDF342-FD6D-11d0-958A-006097C9A090");

    private static void RefreshFrame(nint hwnd) =>
        SetWindowPos(hwnd, 0, 0, 0, 0, 0, SwpNoSize | SwpNoMove | SwpNoZOrder | SwpNoActivate | SwpFrameChanged);

    internal static void PlaceGuest(nint hwnd, DiscordEmbedMode mode, GuestPlacement place)
    {
        var (x, y) = mode == DiscordEmbedMode.Child ? (0, -place.CaptionRows) : (place.GuestX, place.GuestY);
        SetWindowPos(hwnd, 0, x, y, place.W, place.H + place.CaptionRows,
            SwpNoZOrder | SwpNoActivate | SwpNoOwnerZOrder | SwpFrameChanged | SwpAsyncWindowPos);
    }

    internal static void ClipCaptionRow(nint hwnd, GuestPlacement place)
    {
        var rows = Math.Max(0, place.CaptionRows);
        var region = CreateRectRgn(0, rows, Math.Max(1, place.W), Math.Max(rows + 1, place.H + rows));
        if (region != 0)
            SetWindowRgn(hwnd, region, true);
    }

    internal static void ClearCaptionClip(nint hwnd) => SetWindowRgn(hwnd, 0, true);

    internal const int ParkedX = -30000;
    internal const int ParkedY = -30000;

    internal static void ParkOffScreen(nint hwnd)
    {
        if (hwnd == 0 || IsWindowVisible(hwnd) || ((int)GetWindowLongPtrW(hwnd, GwlStyle) & WsChild) != 0)
            return;
        SetWindowPos(hwnd, 0, ParkedX, ParkedY, 0, 0,
            SwpNoSize | SwpNoZOrder | SwpNoActivate | SwpNoOwnerZOrder | SwpAsyncWindowPos);
    }

    internal static GuestWindowState Hidden(GuestWindowState saved) =>
        saved with { Visible = false, Style = saved.Style & ~WsVisible };

    internal static GuestWindowState Shown(GuestWindowState saved) =>
        saved with { Visible = true, Style = saved.Style | WsVisible };

    internal static bool Restore(nint hwnd, GuestWindowState saved)
    {
        if (hwnd == 0 || !IsWindow(hwnd))
            return false;
        ShowWindow(hwnd, SwHide);
        SetWindowRgn(hwnd, 0, true);
        var child = ((int)GetWindowLongPtrW(hwnd, GwlStyle) & WsChild) != 0;
        var parent = (nint)saved.Parent;
        if (child && GetParent(hwnd) != parent)
            SetParent(hwnd, parent);
        SetWindowLongPtrW(hwnd, GwlStyle, (nint)(saved.Style & ~WsVisible));
        var topmost = IsTopmost(hwnd);
        var savedTopmost = (saved.ExStyle & WsExTopmost) != 0;
        var exStyle = (saved.ExStyle & ~WsExTopmost) | (topmost ? WsExTopmost : 0);
        SetWindowLongPtrW(hwnd, GwlExStyle, (nint)exStyle);
        if ((saved.Style & WsChild) == 0)
            SetWindowLongPtrW(hwnd, GwlpHwndParent, (nint)saved.Owner);
        else if (GetParent(hwnd) != parent)
            SetParent(hwnd, parent);
        RefreshFrame(hwnd);
        var placement = new WindowPlacement
        {
            Length = Marshal.SizeOf<WindowPlacement>(),
            Flags = saved.PlacementFlags,
            ShowCmd = !saved.Visible ? SwHide
                : saved.ShowCmd is SwShowNormal or SwShowMinimized or SwShowMaximized
                    or SwShowNoActivate or SwMinimize or SwShowMinNoActivate or SwShowNa or SwRestore
                    ? saved.ShowCmd
                    : SwShowNormal,
            MinPosition = new Point { X = saved.MinX, Y = saved.MinY },
            MaxPosition = new Point { X = saved.MaxX, Y = saved.MaxY },
            Normal = new Rect
            {
                Left = saved.NormalLeft,
                Top = saved.NormalTop,
                Right = saved.NormalRight,
                Bottom = saved.NormalBottom,
            },
        };
        if (!SetWindowPlacement(hwnd, ref placement))
            return false;
        var flags = SwpNoActivate | SwpNoOwnerZOrder | SwpFrameChanged | SwpAsyncWindowPos;
        if (topmost == savedTopmost)
            flags |= SwpNoZOrder;
        SetWindowPos(hwnd, savedTopmost ? HwndTopmost : HwndNotTopmost,
            saved.Left, saved.Top, saved.Right - saved.Left, saved.Bottom - saved.Top, flags);
        if (!saved.Visible)
            ShowWindow(hwnd, SwHide);
        else if (saved.ShowCmd == SwShowMaximized)
            ShowWindow(hwnd, SwShowMaximized);
        else if (saved.ShowCmd is SwShowMinimized or SwMinimize or SwShowMinNoActivate)
            ShowWindow(hwnd, SwMinimize);
        else
            ShowWindow(hwnd, SwShowNoActivate);

        if (saved.Visible && (saved.ExStyle & WsExToolWindow) == 0 && (saved.Style & WsChild) == 0)
            AddTaskbarTab(hwnd);

        var settling = System.Diagnostics.Stopwatch.StartNew();
        do
        {
            if (VerifyRestored(hwnd, saved))
                return true;
            Thread.Sleep(10);
        } while (settling.ElapsedMilliseconds < 125 && IsWindow(hwnd));
        return false;
    }

    internal static bool IsTopmost(nint hwnd) =>
        ((int)GetWindowLongPtrW(hwnd, GwlExStyle) & WsExTopmost) != 0;

    private static bool VerifyRestored(nint hwnd, GuestWindowState saved) =>
        Capture(hwnd) is { } restored && ((restored.ExStyle ^ saved.ExStyle) & HostedExStyles) == 0 &&
        restored.Visible == saved.Visible && restored.Parent == saved.Parent && restored.Owner == saved.Owner &&
        (saved.Visible
            ? ((restored.Style ^ saved.Style) & HostedStyles) == 0 &&
              restored.ShowCmd == saved.ShowCmd && WithinTwoPixels(restored.Left, saved.Left) &&
              WithinTwoPixels(restored.Top, saved.Top) && WithinTwoPixels(restored.Right, saved.Right) &&
              WithinTwoPixels(restored.Bottom, saved.Bottom)
            : ((restored.Style ^ saved.Style) & HostedStyles & ~(WsMaximize | WsMinimize)) == 0);

    private static bool WithinTwoPixels(int actual, int expected) => Math.Abs((long)actual - expected) <= 2;

    private static int ScaleDip(int dip, int dpi) => (dip * dpi + 48) / 96;

    internal static int DefaultCaptionRows(int dpi) => ScaleDip(32, dpi);

    internal static CaptionProbe MeasureCaptionRow(nint hwnd)
    {
        return MeasureCaptionRow(hwnd, (int)GetDpiForWindow(hwnd));
    }

    internal static CaptionProbe MeasureCaptionRow(nint hwnd, int dpi)
    {
        if (!GetWindowRect(hwnd, out var rect))
            return new CaptionProbe(0, 0, 0, dpi);
        var width = Math.Max(1, rect.Right - rect.Left);
        var height = Math.Max(1, rect.Bottom - rect.Top);
        var limit = Math.Min(height, ScaleDip(64, dpi) + 1);
        var leadingBorder = ScaleDip(16, dpi);
        var middle = rect.Left + width / 2;
        var client = new Point { X = 0, Y = 0 };
        if (!ClientToScreen(hwnd, ref client))
            return new CaptionProbe(0, 0, 0, dpi);
        var clientTop = Math.Max(rect.Top, client.Y);
        var rows = 0;
        foreach (var x in new[] { middle, rect.Left + width / 4, rect.Left + (width * 3) / 4 })
            rows = Math.Max(rows, CaptionRowsAt(hwnd, clientTop, x, limit, leadingBorder));
        if (rows == 0)
            return new CaptionProbe(0, 0, 0, dpi);
        var atTop = HitTest(hwnd, middle, clientTop + rows / 2);
        var buttons = 0;
        var zone = Math.Max(ScaleDip(24, dpi), rows * 46 / 44);
        for (var slot = 0; slot < 3 && buttons == 0; slot++)
        {
            var bx = rect.Right - zone / 2 - zone * slot;
            var hit = HitTest(hwnd, Math.Max(rect.Left, bx), clientTop + rows / 2);
            if (hit is HtClose or HtMaxButton or HtMinButton)
                buttons = hit;
        }
        return new CaptionProbe(rows, atTop, buttons, dpi);
    }

    private static int CaptionRowsAt(nint hwnd, int top, int x, int limit, int leadingBorder)
    {
        var first = -1;
        for (var y = 0; y < limit; y++)
        {
            var hit = HitTest(hwnd, x, top + y);
            if (hit == HtCaption)
            {
                if (first < 0)
                    first = y;
                continue;
            }
            if (first >= 0)
                return hit == 0 ? 0 : y;
            if (y >= leadingBorder || hit is not (HtTop or HtTopLeft or HtTopRight or HtBorder))
                break;
        }
        return 0;
    }

    internal static int HitTestForTest(nint hwnd, int y)
    {
        if (!GetWindowRect(hwnd, out var rect))
            return -1;
        var client = new Point { X = 0, Y = 0 };
        _ = ClientToScreen(hwnd, ref client);
        return HitTest(hwnd, rect.Left + 1, Math.Max(rect.Top, client.Y) + y);
    }

    private static int HitTest(nint hwnd, int screenX, int screenY)
    {
        var packed = ((screenY & 0xFFFF) << 16) | (screenX & 0xFFFF);
        var result = SendMessageTimeout(hwnd, WmNcHitTest, 0, (nint)packed, SmtoAbortIfHung, 100u, out var answer);
        return result == 0 ? 0 : unchecked((int)(long)answer);
    }

    internal const uint WmNcHitTest = 0x0084;
    internal const uint WmClose = 0x0010;
    internal const uint WmQuit = 0x0012;
    internal const uint WmSetRedraw = 0x000B;
    private const uint SmtoAbortIfHung = 0x0002;

    internal static List<GuestWindowInfo> VisibleTopLevel()
    {
        var found = new List<GuestWindowInfo>();
        EnumWindows((hwnd, _) =>
        {
            if (!IsWindowVisible(hwnd))
                return true;
            var className = ClassName(hwnd);
            if (className.Length == 0)
                return true;
            GetWindowThreadProcessId(hwnd, out var pid);
            var exe = ProcessImageName(pid);
            found.Add(new GuestWindowInfo(hwnd, (int)pid, className, exe));
            return true;
        }, 0);
        return found;
    }

    internal static List<GuestWindowInfo> HiddenTopLevel(string className)
    {
        var found = new List<GuestWindowInfo>();
        EnumWindows((hwnd, _) =>
        {
            if (IsWindowVisible(hwnd) || !ClassName(hwnd).Equals(className, StringComparison.Ordinal))
                return true;
            GetWindowThreadProcessId(hwnd, out var pid);
            found.Add(new GuestWindowInfo(hwnd, (int)pid, className, ProcessImageName(pid)));
            return true;
        }, 0);
        return found;
    }

    internal static List<GuestWindowInfo> TopLevelForPid(int pid)
    {
        var found = new List<GuestWindowInfo>();
        if (pid <= 0)
            return found;
        EnumWindows((hwnd, _) =>
        {
            if (GetAncestor(hwnd, GaRoot) != hwnd)
                return true;
            GetWindowThreadProcessId(hwnd, out var owner);
            if ((int)owner != pid)
                return true;
            var className = ClassName(hwnd);
            if (className.Length == 0)
                return true;
            found.Add(new GuestWindowInfo(hwnd, pid, className, ProcessImageName(owner)));
            return true;
        }, 0);
        return found;
    }

    internal static string ClassName(nint hwnd)
    {
        var buffer = new System.Text.StringBuilder(256);
        return GetClassNameW(hwnd, buffer, buffer.Capacity) > 0 ? buffer.ToString() : string.Empty;
    }

    internal static string WindowTitle(nint hwnd)
    {
        var length = GetWindowTextLengthW(hwnd);
        if (length <= 0)
            return string.Empty;
        var buffer = new System.Text.StringBuilder(Math.Min(length + 1, 512));
        return GetWindowTextW(hwnd, buffer, buffer.Capacity) > 0 ? buffer.ToString() : string.Empty;
    }

    internal static string ProcessImageName(uint pid)
    {
        if (pid == 0)
            return string.Empty;
        var handle = OpenProcess(0x1000, false, (int)pid);
        if (handle == 0)
            return string.Empty;
        try
        {
            var buffer = new char[1024];
            var size = buffer.Length;
            return QueryFullProcessImageNameW(handle, 0, buffer, ref size)
                ? new string(buffer, 0, size)
                : string.Empty;
        }
        catch
        {
            return string.Empty;
        }
        finally
        {
            CloseHandle(handle);
        }
    }

    internal static bool IsCloaked(nint hwnd)
    {
        if (hwnd == 0 || !IsWindow(hwnd))
            return false;
        return DwmGetWindowAttribute(hwnd, DwmwaCloaked, out var cloaked, sizeof(int)) == 0 && cloaked != 0;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Rect
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct WindowPlacement
    {
        public int Length;
        public int Flags;
        public int ShowCmd;
        public Point MinPosition;
        public Point MaxPosition;
        public Rect Normal;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Point
    {
        public int X;
        public int Y;
    }

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool IsWindow(nint hwnd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool IsWindowVisible(nint hwnd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool IsIconic(nint hwnd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool IsZoomed(nint hwnd);

    [DllImport("user32.dll", SetLastError = true)]
    internal static extern nint SetParent(nint hwnd, nint parent);

    [DllImport("user32.dll")]
    internal static extern nint GetParent(nint hwnd);

    [DllImport("user32.dll")]
    internal static extern nint GetWindow(nint hwnd, int cmd);

    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
    internal static extern nint GetWindowLongPtrW(nint hwnd, int index);

    [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW", SetLastError = true)]
    internal static extern nint SetWindowLongPtrW(nint hwnd, int index, nint value);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool SetWindowPos(nint hwnd, nint insertAfter, int x, int y, int cx, int cy, uint flags);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool GetWindowRect(nint hwnd, out Rect rect);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool GetClientRect(nint hwnd, out Rect rect);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool ShowWindow(nint hwnd, int cmd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool SetForegroundWindow(nint hwnd);

    [DllImport("user32.dll")]
    internal static extern nint GetForegroundWindow();

    [DllImport("user32.dll")]
    internal static extern nint WindowFromPoint(Point point);

    [DllImport("user32.dll")]
    internal static extern nint GetAncestor(nint hwnd, uint flags);

    [DllImport("gdi32.dll")]
    internal static extern nint CreateRectRgn(int left, int top, int right, int bottom);

    [DllImport("user32.dll")]
    internal static extern int GetWindowRgnBox(nint hwnd, ref Rect rect);

    [DllImport("user32.dll", SetLastError = true)]
    internal static extern int SetWindowRgn(nint hwnd, nint region, [MarshalAs(UnmanagedType.Bool)] bool redraw);

    [DllImport("user32.dll")]
    internal static extern uint GetWindowThreadProcessId(nint hwnd, out uint pid);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool EnumWindows(EnumWindowsProc callback, nint param);

    [DllImport("user32.dll", EntryPoint = "GetClassNameW", CharSet = CharSet.Unicode)]
    internal static extern int GetClassNameW(nint hwnd, [Out] System.Text.StringBuilder name, int max);

    [DllImport("user32.dll")]
    internal static extern int GetWindowTextLengthW(nint hwnd);

    [DllImport("user32.dll", EntryPoint = "GetWindowTextW", CharSet = CharSet.Unicode)]
    internal static extern int GetWindowTextW(nint hwnd, [Out] System.Text.StringBuilder text, int max);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool PostMessageW(nint hwnd, uint message, nint wparam, nint lparam);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool PostThreadMessageW(uint threadId, uint message, nint wparam, nint lparam);

    [DllImport("user32.dll")]
    internal static extern nint SendMessageTimeout(nint hwnd, uint message, nint wparam, nint lparam, uint flags, uint timeout, out nint result);

    [DllImport("user32.dll")]
    internal static extern uint GetDpiForWindow(nint hwnd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool GetWindowPlacement(nint hwnd, ref WindowPlacement placement);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool SetWindowPlacement(nint hwnd, ref WindowPlacement placement);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool ClientToScreen(nint hwnd, ref Point point);

    [DllImport("dwmapi.dll")]
    private static extern int DwmGetWindowAttribute(nint hwnd, int attribute, out int value, int size);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern nint OpenProcess(uint access, [MarshalAs(UnmanagedType.Bool)] bool inherit, int pid);

    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool CloseHandle(nint handle);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    internal static extern bool QueryFullProcessImageNameW(nint process, uint flags, [Out] char[] name, ref int size);

    [DllImport("kernel32.dll", SetLastError = true)]
    internal static extern uint WaitForSingleObject(nint handle, uint milliseconds);

    internal delegate bool EnumWindowsProc(nint hwnd, nint param);

    internal const uint GaRoot = 2;
    private const int DwmwaCloaked = 14;

    internal const uint WmTimer = 0x0113;
    private const uint WmAppQuit = 0x8000 + 0x52;
    [ThreadStatic]
    private static uint _lastTimerId;

    internal static void CoInitialize()
    {
        _ = CoInitializeEx(0, 2);
    }

    internal static void CoUninitialize() => Ole32CoUninitialize();

    internal static nint CreateMessageWindow()
    {
        var className = "ExoDiscordHostMessage";
        var instance = GetModuleHandleW(null);
        var wc = new WndClassEx
        {
            Size = (uint)Marshal.SizeOf<WndClassEx>(),
            Style = 0,
            WndProc = MessageProcAddress,
            Instance = instance,
            ClassName = className,
        };
        RegisterClassExW(ref wc);
        return CreateWindowExW(0, className, string.Empty, 0, 0, 0, 0, 0, HwndMessage, 0, instance, 0);
    }

    internal static nint CreateContainer()
    {
        var className = "ExoDiscordHostContainer";
        var instance = GetModuleHandleW(null);
        var wc = new WndClassEx
        {
            Size = (uint)Marshal.SizeOf<WndClassEx>(),
            Style = 0,
            WndProc = MessageProcAddress,
            Instance = instance,
            ClassName = className,
        };
        RegisterClassExW(ref wc);
        const int popup = unchecked((int)0x8000_0000);
        const int clipChildren = 0x0200_0000;
        return CreateWindowExW(WsExToolWindow | WsExNoActivate, className, "Discord", popup | clipChildren,
            0, 0, 1, 1, 0, 0, instance, 0);
    }

    internal static void SetTimer(nint hwnd, uint id, int milliseconds) =>
        _ = SetTimerNative(hwnd, id, (uint)milliseconds, 0);

    internal static void KillTimer(nint hwnd, uint id) => _ = KillTimerNative(hwnd, id);

    internal static bool PumpMessage(nint unused, out uint message)
    {
        _ = unused;
        if (GetMessageW(out var msg, 0, 0, 0) <= 0)
        {
            message = 0;
            return false;
        }
        message = msg.Message;
        _lastTimerId = msg.Message == WmTimer ? (uint)msg.WParam : 0;
        if (message == WmTimer)
            return true;
        TranslateMessage(msg);
        DispatchMessageW(msg);
        return message != WmAppQuit;
    }

    internal static uint TimerId() => _lastTimerId;

    internal static uint GetCurrentThreadId() => GetCurrentThreadIdNative32();

    internal static bool DestroyWindow(nint hwnd) => DestroyWindowNative(hwnd);

    internal static bool TryProcessIdentity(int pid, out GuestProcessIdentity identity)
    {
        var handle = OpenProcess(0x1000, false, pid);
        try
        {
            if (handle != 0 && GetProcessTimes(handle, out var creation, out _, out _, out _))
            {
                identity = new(pid, creation);
                return true;
            }
            identity = default;
            return false;
        }
        finally
        {
            if (handle != 0)
                CloseHandle(handle);
        }
    }

    [DllImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetProcessTimes(nint handle, out long creation, out long exit, out long kernel, out long user);

    internal static bool ProcessHasExited(GuestProcessIdentity process)
    {
        const int invalidParameter = 87;
        var handle = OpenProcess(0x1000, false, process.Pid);
        if (handle == 0)
            return Marshal.GetLastWin32Error() == invalidParameter;
        try
        {
            return GetProcessTimes(handle, out var creation, out var exit, out _, out _) &&
                (creation != process.Created || exit != 0);
        }
        finally
        {
            CloseHandle(handle);
        }
    }

    internal static bool SetProcessThrottled(GuestProcessIdentity process, bool on)
    {
        var handle = OpenProcess(0x0100 | 0x0200 | 0x1000, false, process.Pid);
        if (handle == 0)
            return false;
        try
        {
            if (!GetProcessTimes(handle, out var creation, out _, out _, out _) || creation != process.Created)
                return false;
            var state = new ProcessPowerThrottling
            {
                Version = 1,
                ControlMask = 0x1,
                StateMask = on ? 0x1u : 0u,
            };
            var eco = SetProcessInformation(handle, 4, ref state,
                Marshal.SizeOf<ProcessPowerThrottling>());
            var priority = SetPriorityClass(handle, on ? 0x0000_4000u : 0x0000_0020u);
            return eco && priority && QueryThrottle(handle) ==
                new ProcessThrottle(on, on ? 0x4000 : 0x20);
        }
        finally
        {
            CloseHandle(handle);
        }
    }

    internal static ProcessThrottle QueryThrottle(int pid)
    {
        var handle = OpenProcess(0x0400 | 0x1000, false, pid);
        if (handle == 0)
            return new ProcessThrottle(false, 0);
        try
        {
            return QueryThrottle(handle);
        }
        finally
        {
            CloseHandle(handle);
        }
    }

    private static ProcessThrottle QueryThrottle(nint handle)
    {
        var state = new ProcessPowerThrottling { Version = 1 };
        if (!GetProcessInformation(handle, 4, ref state, Marshal.SizeOf<ProcessPowerThrottling>()))
            return default;
        return new ProcessThrottle((state.StateMask & 0x1) != 0, (int)GetPriorityClass(handle));
    }

    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    private struct ThreadEntry
    {
        public uint Size;
        public uint Usage;
        public uint ThreadId;
        public uint OwnerPid;
        public int BasePriority;
        public int DeltaPriority;
        public uint Flags;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern nint CreateToolhelp32Snapshot(uint flags, uint pid);

    [DllImport("kernel32.dll", EntryPoint = "Thread32First", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool Thread32First(nint snapshot, ref ThreadEntry entry);

    [DllImport("kernel32.dll", EntryPoint = "Thread32Next", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool Thread32Next(nint snapshot, ref ThreadEntry entry);

    [StructLayout(LayoutKind.Sequential)]
    private struct ProcessPowerThrottling
    {
        public uint Version;
        public uint ControlMask;
        public uint StateMask;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct WndClassEx
    {
        public uint Size;
        public uint Style;
        public nint WndProc;
        public int ClassExtra;
        public int WindowExtra;
        public nint Instance;
        public nint Icon;
        public nint Cursor;
        public nint Background;
        public string? MenuName;
        public string ClassName;
        public nint SmallIcon;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Msg
    {
        public nint Hwnd;
        public uint Message;
        public nint WParam;
        public nint LParam;
        public uint Time;
        public int X;
        public int Y;
    }

    private static readonly nint HwndMessage = unchecked((nint)(-3));

    private static nint MessageProc(nint hwnd, uint message, nint wparam, nint lparam) =>
        DefWindowProcW(hwnd, message, wparam, lparam);

    internal delegate nint WndProcDelegate(nint hwnd, uint message, nint wparam, nint lparam);
    internal delegate void WinEventProc(nint hook, uint evt, nint hwnd, int idObject, int idChild, uint thread, uint time);

    private static readonly WndProcDelegate MessageProcPointer = MessageProc;
    private static readonly nint MessageProcAddress = Marshal.GetFunctionPointerForDelegate(MessageProcPointer);

    internal const uint EventSystemForeground = 0x0003;
    internal const uint EventSystemMinimizeStart = 0x0016;
    internal const uint EventSystemMinimizeEnd = 0x0017;
    internal const uint EventObjectReorder = 0x8004;
    internal const uint EventObjectLocationChange = 0x800B;
    internal const uint WineventOutOfContext = 0x0000;

    internal static nint SetWinEventHook(uint min, uint max, nint module, WinEventProc proc, uint pid, uint thread, uint flags) =>
        SetWinEventHookNative(min, max, module, proc, pid, thread, flags);

    internal static bool UnhookWinEvent(nint hook) => UnhookWinEventNative(hook);

    [DllImport("user32.dll", EntryPoint = "SetWinEventHook", SetLastError = true)]
    private static extern nint SetWinEventHookNative(uint min, uint max, nint module, WinEventProc proc, uint pid, uint thread, uint flags);

    [DllImport("user32.dll", EntryPoint = "UnhookWinEvent")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnhookWinEventNative(nint hook);

    [DllImport("ole32.dll", EntryPoint = "CoCreateInstance")]
    private static extern int CoCreateInstance(ref Guid clsid, nint outer, uint clsContext, ref Guid iid, out nint instance);

    [DllImport("ole32.dll", EntryPoint = "CoInitializeEx")]
    private static extern int CoInitializeEx(nint reserved, uint coInit);

    [DllImport("ole32.dll", EntryPoint = "CoUninitialize")]
    private static extern void Ole32CoUninitialize();

    [DllImport("kernel32.dll", EntryPoint = "GetCurrentThreadId")]
    internal static extern uint GetCurrentThreadIdNative32();

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, EntryPoint = "GetModuleHandleW")]
    private static extern nint GetModuleHandleW(string? name);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "RegisterClassExW")]
    private static extern ushort RegisterClassExW(ref WndClassEx wc);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "CreateWindowExW")]
    private static extern nint CreateWindowExW(int exStyle, string className, string windowName, int style,
        int x, int y, int w, int h, nint parent, nint menu, nint instance, nint param);

    [DllImport("user32.dll", EntryPoint = "DefWindowProcW")]
    private static extern nint DefWindowProcW(nint hwnd, uint message, nint wparam, nint lparam);

    [DllImport("user32.dll", EntryPoint = "SetTimer")]
    private static extern nint SetTimerNative(nint hwnd, uint id, uint interval, nint callback);

    [DllImport("user32.dll", EntryPoint = "KillTimer")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool KillTimerNative(nint hwnd, uint id);

    [DllImport("user32.dll", EntryPoint = "GetMessageW")]
    private static extern int GetMessageW(out Msg msg, nint hwnd, uint min, uint max);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool TranslateMessage(in Msg msg);

    [DllImport("user32.dll", EntryPoint = "DispatchMessageW")]
    private static extern nint DispatchMessageW(in Msg msg);

    [DllImport("user32.dll", EntryPoint = "DestroyWindow")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DestroyWindowNative(nint hwnd);

    [DllImport("kernel32.dll", EntryPoint = "SetProcessInformation", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetProcessInformation(nint process, int infoClass, ref ProcessPowerThrottling state, int size);

    [DllImport("kernel32.dll", EntryPoint = "GetProcessInformation", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetProcessInformation(nint process, int infoClass, ref ProcessPowerThrottling state, int size);

    [DllImport("kernel32.dll", EntryPoint = "SetPriorityClass", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetPriorityClass(nint process, uint priority);

    [DllImport("kernel32.dll", EntryPoint = "GetPriorityClass", SetLastError = true)]
    private static extern uint GetPriorityClass(nint process);

}

internal readonly record struct GuestWindowInfo(nint Hwnd, int Pid, string ClassName, string ExePath);
