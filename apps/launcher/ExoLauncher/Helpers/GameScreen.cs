using System.Collections.Concurrent;
using System.Runtime.InteropServices;

namespace ExoLauncher.Helpers;

internal static class GameScreen
{
    internal readonly record struct Rect(int Left, int Top, int Right, int Bottom);

    internal readonly record struct Window(IntPtr Handle, int Pid, Rect Frame, bool Visible = true, bool Minimized = false, bool Tool = false)
    {
        internal long Area => Math.Max(0L, Frame.Right - Frame.Left) * Math.Max(0L, Frame.Bottom - Frame.Top);
        internal bool Shows => Visible && !Minimized && !Tool && Frame.Right - Frame.Left >= SmallestWidth && Frame.Bottom - Frame.Top >= SmallestHeight;
    }

    private const int SmallestWidth = 160, SmallestHeight = 120;
    private static readonly ConcurrentDictionary<string, IntPtr> Last = new(StringComparer.Ordinal);

    internal static Window? Pick(IEnumerable<Window> windows, IReadOnlyCollection<int> tree, IntPtr front)
    {
        Window? best = null;
        foreach (var window in windows)
        {
            if (!window.Shows || !tree.Contains(window.Pid)) continue;
            if (window.Handle == front) return window;
            if (best is not { } largest || window.Area > largest.Area) best = window;
        }
        return best;
    }

    internal static IntPtr Choose(IntPtr window, IntPtr last, IntPtr primary) => window != 0 ? window : last != 0 ? last : primary;

    internal static IntPtr Track(IDictionary<string, IntPtr> last, string game, IntPtr window, Func<IntPtr, bool> exists, IntPtr primary)
    {
        if (window != 0) last[game] = window;
        return Choose(window, last.TryGetValue(game, out var kept) && exists(kept) ? kept : 0, primary);
    }

    internal static Window? Find(IReadOnlyCollection<int> tree, IntPtr front)
    {
        if (tree.Count == 0) return null;
        var windows = new List<Window>();
        EnumWindows((hwnd, _) =>
        {
            try
            {
                GetWindowThreadProcessId(hwnd, out var pid);
                if (tree.Contains((int)pid) && GetWindowRect(hwnd, out var frame))
                    windows.Add(new(hwnd, (int)pid, frame, IsWindowVisible(hwnd), IsIconic(hwnd), (GetWindowLongW(hwnd, GwlExStyle) & WsExToolWindow) != 0));
            }
            catch (Exception ex) { AppLog.Debug("Game window check: " + ex.GetType().Name); }
            return true;
        }, IntPtr.Zero);
        return Pick(windows, tree, front);
    }

    internal static IntPtr Of(string game, Window? window) =>
        Track(Last, game, window is { } found ? MonitorFromWindow(found.Handle, MonitorDefaultToNearest) : 0, Exists, Primary());

    internal static IntPtr Primary() => MonitorFromPoint(0, MonitorDefaultToPrimary);

    private static bool Exists(IntPtr monitor)
    {
        var info = new MonitorInfo { Size = Marshal.SizeOf<MonitorInfo>() };
        return GetMonitorInfoW(monitor, ref info);
    }

    private const int GwlExStyle = -20, WsExToolWindow = 0x80;
    private const uint MonitorDefaultToPrimary = 1, MonitorDefaultToNearest = 2;
    private delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);

    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfo { public int Size; public Rect Monitor, Work; public uint Flags; }

    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern int GetWindowLongW(IntPtr hwnd, int index);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] private static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
    [DllImport("user32.dll")] private static extern IntPtr MonitorFromPoint(long point, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool GetMonitorInfoW(IntPtr monitor, ref MonitorInfo info);
}
