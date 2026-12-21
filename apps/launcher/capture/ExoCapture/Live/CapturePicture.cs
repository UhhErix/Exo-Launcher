using System.Runtime.InteropServices;
using ExoCapture.Media;
using ExoCapture.Capture;
using ExoCapture.Gpu;
using ExoCapture.Native;
using Vortice.Mathematics;

namespace ExoCapture.Live;

internal static class CapturePicture
{
    internal static bool IsAllBlack(ReadOnlySpan<byte> bgra)
    {
        if (bgra.Length < 4) return true;
        for (var i = 0; i + 2 < bgra.Length; i += 64)
            if (bgra[i] != 0 || bgra[i + 1] != 0 || bgra[i + 2] != 0) return false;
        return bgra[bgra.Length - 4] == 0 && bgra[bgra.Length - 3] == 0 && bgra[bgra.Length - 2] == 0;
    }

    internal static unsafe (byte[] Pixels, int Width, int Height)? GrabWindowViaPrint(nint hwnd)
    {
        if (!Win32.IsWindow(hwnd) || Win32.IsIconic(hwnd) || !Win32.Shown(hwnd)) return null;
        Win32.RECT wr;
        if (!Win32.GetWindowRect(hwnd, &wr) || wr.Width < 2 || wr.Height < 2) return null;
        var fb = Win32.FrameBounds(hwnd);

        var screenDc = Win32.GetDC(0);
        if (screenDc == 0) return null;
        nint memDc = 0, dib = 0, oldObj = 0;
        try
        {
            memDc = Win32.CreateCompatibleDC(screenDc);
            if (memDc == 0) return null;
            var bi = new Win32.BITMAPINFOHEADER
            {
                Size = (uint)sizeof(Win32.BITMAPINFOHEADER),
                Width = wr.Width,
                Height = -wr.Height,
                Planes = 1,
                BitCount = 32,
                Compression = 0,
            };
            void* bits;
            dib = Win32.CreateDIBSection(screenDc, &bi, 0, &bits, 0, 0);
            if (dib == 0 || bits is null) return null;
            oldObj = Win32.SelectObject(memDc, dib);
            new Span<byte>(bits, wr.Width * wr.Height * 4).Clear();
            if (!Win32.PrintWindow(hwnd, memDc, Win32.PW_RENDERFULLCONTENT)) return null;
            Win32.GdiFlush();
            var raw = new byte[wr.Width * wr.Height * 4];
            Marshal.Copy((nint)bits, raw, 0, raw.Length);
            if (IsAllBlack(raw)) return null;
            for (var i = 3; i < raw.Length; i += 4) raw[i] = 255;
            if (fb is { } frame &&
                frame.Left >= wr.Left && frame.Top >= wr.Top &&
                frame.Right <= wr.Right && frame.Bottom <= wr.Bottom &&
                frame.Width >= 2 && frame.Height >= 2 &&
                (frame.Width != wr.Width || frame.Height != wr.Height))
            {
                return (Imaging.Crop(raw, wr.Width, 4, frame.Left - wr.Left, frame.Top - wr.Top, frame.Width, frame.Height), frame.Width, frame.Height);
            }
            return (raw, wr.Width, wr.Height);
        }
        finally
        {
            if (oldObj != 0 && memDc != 0) Win32.SelectObject(memDc, oldObj);
            if (dib != 0) Win32.DeleteObject(dib);
            if (memDc != 0) Win32.DeleteDC(memDc);
            Win32.ReleaseDC(0, screenDc);
        }
    }

    internal static (byte[] Pixels, int Width, int Height) ToSdrBgra(byte[] pixels, int width, int height, int bpp, Win32.RECT? crop, float sdrWhiteNits, float peakNits)
    {
        if (crop is { } c)
        {
            var x = Math.Clamp(c.Left, 0, width);
            var y = Math.Clamp(c.Top, 0, height);
            var cw = Math.Min(c.Width, width - x);
            var ch = Math.Min(c.Height, height - y);
            if (cw <= 0 || ch <= 0) return ([], 0, 0);
            pixels = Imaging.Crop(pixels, width, bpp, x, y, cw, ch);
            width = cw;
            height = ch;
        }
        if (bpp == 8) pixels = Imaging.ToneMap(pixels, width, height, sdrWhiteNits, peakNits);
        return (pixels, width, height);
    }

    private static (byte[] Pixels, int Width, int Height) ToSdrBgra(GpuDevice gpu, nint monitor, byte[] pixels, int width, int height, int bpp, Win32.RECT? crop)
    {
        if (bpp != 8) return ToSdrBgra(pixels, width, height, bpp, crop, 80f, 1000f);
        using var output = DuplicationSource.OutputOf(gpu, monitor, out var desc);
        var peak = desc.MaxLuminance > 0 ? desc.MaxLuminance : 1000f;
        return ToSdrBgra(pixels, width, height, bpp, crop, Imaging.SdrWhiteNits(monitor), peak);
    }

    internal static (byte[] Pixels, int Width, int Height)? Grab(GpuDevice gpu, nint window, nint monitor, int timeoutMs)
    {
        var isWindow = window != 0;
        var at = isWindow ? Win32.MonitorFromWindow(window, Win32.MONITOR_DEFAULTTONEAREST) : monitor;
        if (isWindow && (!Win32.IsWindow(window) || Win32.IsIconic(window) || !Win32.Shown(window))) return null;
        if (isWindow && !WgcSource.Available(out _))
        {
            if (GrabWindowViaPrint(window) is { } printed) return printed;
        }
        try
        {
            using var source = CaptureSources.OpenCaptureSource(gpu, isWindow, isWindow ? window : monitor, cursor: false, TimeSpan.FromMilliseconds(16));
            var until = Environment.TickCount64 + timeoutMs;
            while (true)
            {
                if (source.Latest() is { } frame)
                {
                    var pixels = gpu.Read(frame.Texture, out var w, out var h, out var bpp);
                    Win32.RECT? crop = frame.Crop is { } c ? new Win32.RECT { Left = c.Left, Top = c.Top, Right = c.Right, Bottom = c.Bottom } : null;
                    var (sdr, sw, sh) = ToSdrBgra(gpu, at, pixels, w, h, bpp, crop);
                    for (var i = 3; i < sdr.Length; i += 4) sdr[i] = 255;
                    return sw > 0 && sh > 0 ? (sdr, sw, sh) : null;
                }
                if (Environment.TickCount64 >= until) break;
                Thread.Sleep(10);
            }
        }
        catch (Exception ex) when (ex is CaptureException or SharpGen.Runtime.SharpGenException)
        {
            Host.Log("Capture grab fallback: " + ex.Message);
        }
        return isWindow ? GrabWindowViaPrint(window) : null;
    }
}
