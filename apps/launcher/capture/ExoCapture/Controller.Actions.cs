using System.Text.Json.Nodes;
using ExoCapture.Audio;
using ExoCapture.Capture;
using ExoCapture.Edit;
using ExoCapture.Encode;
using ExoCapture.Gpu;
using ExoCapture.Media;
using ExoCapture.Native;
using ExoCapture.Live;
using ExoCapture.Ui;
using Microsoft.Win32.SafeHandles;

namespace ExoCapture;

internal sealed partial class Controller
{
    // ---------------------------------------------------------------- instant replay


    private JsonNode SaveReplay()
    {
        List<Packet> packets;
        CaptureSession? session;
        GameTarget? game;
        lock (_gate)
        {
            session = _session;
            game = _game;
            if (_config.ReplayMode == "off") throw new CaptureException("Instant replay is off");
            if (session is null && _config.ReplayMode == "games" && _game is null) throw new CaptureException("It runs while a game is open");
            packets = _replay.Take(_config.ReplaySeconds);
        }
        if (session?.VideoTrack is not { } videoTrack || packets.Count(p => p.IsVideo) < 2)
        {
            _ui.Toast("Nothing to save yet", "", ToastMonitor());
            throw new CaptureException("Nothing to save yet");
        }
        var path = NewPath(game?.Title, " clip", ".mp4");
        var start = packets.First(p => p.IsVideo).Time;
        try
        {
            using var clip = new ClipOutput(path);
            using (var writer = new Mp4Writer(clip.Stream, [videoTrack, .. CaptureSession.SoundTracks()], fragmented: false, session.Fps))
            {
                foreach (var p in packets)
                {
                    if (p.Time < start) continue;
                    writer.Write(p.IsVideo ? 0 : p.Track + 1, p.Data, p.Time - start, p.Key);
                }
                writer.Finish();
            }
            clip.Publish();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or Skip)
        {
            Host.Log("Replay save failed: " + ex.Message);
            _ui.Toast("Clip not saved", "The captures folder can't be written.", ToastMonitor());
            throw new CaptureException("The captures folder can't be written.");
        }
        var ms = (packets.Last(p => p.IsVideo).Time - start) / 10_000.0;
        _ui.Toast("Clip saved", $"{ms / 1000:0} s", ToastMonitor());
        Saved(path, "clip", game?.Id, ms, game is not null);
        return State();
    }

    // ---------------------------------------------------------------- recording

    private JsonNode ToggleRecording(bool stopOnly = false, bool hotkey = false)
    {
        Recorder? finishing = null;
        lock (_gate)
        {
            if (_recorder is { } running) finishing = running;
            else if (stopOnly) return State();
            else if (hotkey && !_targeted) throw new CaptureException("Exo Capture is still starting. Try again in a moment.");
            else
            {
                var game = _game;
                var path = NewPath(game?.Title, "", ".mp4");
                CancelClipWork(reason: "recording");
                _recorder = new Recorder(path, game?.Id);
                if (_windows is null) return State();
                if (_session is null)
                {
                    var key = _game is null ? "desktop" : _gameWindow != 0 ? "game:" + _gameWindow : null;
                    if (key is null) { _recorder = null; throw new CaptureException("Recording could not start"); }
                    _replayRestartAt = 0;
                    StartSession(key);
                }
                if (_session is not { } session)
                {
                    _recorder = null;
                    throw new CaptureException(_error ?? "Recording could not start");
                }
                _recorder.Attach(session);
                Host.Log("Recording started.");
                _ui.Toast("Recording", "Stop with " + _config.Hotkeys.GetValueOrDefault("record", "Ctrl+Alt+F9"), ToastMonitor());
            }
        }
        if (finishing is not null) FinishRecording(finishing, null);
        Publish(always: true);
        return State();
    }

    private void FinishRecording(Recorder recorder, string? why)
    {
        lock (_gate)
        {
            if (_recorder != recorder) return;
            _recorder = null;
        }
        if (why is not null) Host.Log("Recording failed: " + why);
        var (path, ms) = recorder.Finish();
        if (_windows is null) return;
        if (why is not null || path is null) Problem(path is null ? "Recording failed" : "Recording stopped early", why);
        if (path is null)
        {
            _ui.Toast("Recording failed", why ?? "", ToastMonitor());
            Publish(always: true);
            return;
        }
        Host.Log($"Recording saved ({ms / 1000:0} s).");
        _ui.Toast("Recording saved", $"{(int)(ms / 60000)}:{(int)(ms / 1000) % 60:00}", ToastMonitor());
        Saved(path, "recording", recorder.GameId, ms, recorder.GameId is not null);
        Publish(always: true);
    }

    // ---------------------------------------------------------------- snips and screenshots

    private int _snipping;
    private static GpuDevice GpuFor(nint monitor) => GpuDevice.ForMonitor(monitor);

    /// <summary>The screens as they are this moment: one SDR picture of the virtual screen, and each HDR screen's own FP16 picture.</summary>
    internal sealed record Frozen(
        Win32.RECT Screen,
        byte[] Bgra,
        List<(nint Monitor, Win32.RECT Rect, byte[] Half, float White, float Peak)> Hdr,
        List<(Win32.RECT Rect, string Reason)> Failed);

    internal readonly record struct CaptureAttempt(string Name, Func<bool> Run);

    internal static bool TryCaptureSteps(ReadOnlySpan<CaptureAttempt> steps, out string? failureReason, Action<string>? log = null)
    {
        List<string>? errors = null;
        foreach (var step in steps)
        {
            try
            {
                if (step.Run())
                {
                    failureReason = null;
                    return true;
                }
                var msg = $"{step.Name}: no frame";
                (errors ??= []).Add(msg);
                log?.Invoke("Snip capture fallback: " + msg);
            }
            catch (Exception ex) when (ex is CaptureException or SharpGen.Runtime.SharpGenException)
            {
                var msg = $"{step.Name}: {ex.Message}";
                (errors ??= []).Add(msg);
                log?.Invoke("Snip capture fallback: " + msg);
            }
        }
        failureReason = errors is { Count: > 0 } ? string.Join("; ", errors) : "no capture path succeeded";
        return false;
    }

    internal static string FormatFreezeFailure(IReadOnlyList<string> reasons)
    {
        if (reasons.Count == 0) return "Couldn't capture the screen.";
        return "Couldn't capture the screen (" + reasons[0] + ").";
    }

    private Frozen Freeze(IReadOnlyList<nint>? onlyMonitors = null)
    {
        var monitors = onlyMonitors ?? Win32.Monitors();
        var screen = onlyMonitors is { Count: 1 } ? Win32.MonitorInfo(onlyMonitors[0]).Monitor : Win32.VirtualScreen();
        if (screen.Width < 2 || screen.Height < 2 || monitors.Count == 0)
            throw new CaptureException("Couldn't capture the screen (no active display).");
        var bgra = new byte[screen.Width * screen.Height * 4];
        var hdr = new List<(nint, Win32.RECT, byte[], float, float)>();
        var failed = new List<(Win32.RECT Rect, string Reason)>();
        var failureReasons = new List<string>();
        var captured = 0;
        foreach (var monitor in monitors)
        {
            var rect = Win32.MonitorInfo(monitor).Monitor;
            var gpu = GpuFor(monitor);
            CaptureAttempt[] steps =
            [
                new("duplication", () => GrabMonitorDuplication(gpu, monitor, rect, screen, bgra, hdr)),
                new("Windows.Graphics.Capture", () => GrabMonitorWgc(gpu, monitor, rect, screen, bgra, hdr)),
                new("GDI", () => GrabMonitorGdiFallback(rect, screen, bgra)),
            ];
            if (TryCaptureSteps(steps, out var reason, Host.Log))
            {
                captured++;
            }
            else
            {
                var detail = reason ?? "capture failed";
                failed.Add((rect, detail));
                failureReasons.Add(detail);
            }
        }
        if (captured == 0)
        {
            var summary = FormatFreezeFailure(failureReasons);
            Host.Log("Snip capture failed: " + string.Join(" | ", failureReasons));
            throw new CaptureException(summary);
        }
        return new Frozen(screen, bgra, hdr, failed);
    }

    private static bool GrabMonitorDuplication(
        GpuDevice gpu,
        nint monitor,
        Win32.RECT rect,
        Win32.RECT screen,
        byte[] bgra,
        List<(nint Monitor, Win32.RECT Rect, byte[] Half, float White, float Peak)> hdr)
    {
        using var source = new DuplicationSource(gpu, monitor, 0, hdr: true, "(screen)");
        if (source.Grab() is not { } texture) return false;
        StoreMonitorPixels(gpu, monitor, rect, screen, bgra, hdr, texture, null);
        return true;
    }

    private static bool GrabMonitorWgc(
        GpuDevice gpu,
        nint monitor,
        Win32.RECT rect,
        Win32.RECT screen,
        byte[] bgra,
        List<(nint Monitor, Win32.RECT Rect, byte[] Half, float White, float Peak)> hdr)
    {
        if (!WgcSource.Available(out var why))
            throw new CaptureException(why ?? "Windows capture unavailable");
        var isHdr = DuplicationSource.MonitorIsHdr(gpu, monitor);
        WgcSource source;
        try
        {
            source = WgcSource.ForMonitor(gpu, monitor, isHdr, cursor: false, "(screen)", TimeSpan.FromMilliseconds(16));
        }
        catch (CaptureException) when (isHdr)
        {
            source = WgcSource.ForMonitor(gpu, monitor, hdr: false, cursor: false, "(screen)", TimeSpan.FromMilliseconds(16));
        }
        using (source)
        {
            var until = Environment.TickCount64 + 500;
            while (Environment.TickCount64 < until)
            {
                if (source.Latest() is { } frame)
                {
                    StoreMonitorPixels(gpu, monitor, rect, screen, bgra, hdr, frame.Texture, frame.Crop);
                    return true;
                }
                Thread.Sleep(5);
            }
        }
        return false;
    }

    private static bool GrabMonitorGdiFallback(Win32.RECT rect, Win32.RECT screen, byte[] bgra)
    {
        if (GrabMonitorGdi(rect) is not { } gdi) return false;
        if (CapturePicture.IsAllBlack(gdi)) throw new CaptureException("GDI returned a black image");
        CopyMonitorBgra(bgra, screen, rect, gdi, rect.Width, rect.Height);
        return true;
    }

    private static void StoreMonitorPixels(
        GpuDevice gpu,
        nint monitor,
        Win32.RECT rect,
        Win32.RECT screen,
        byte[] bgra,
        List<(nint Monitor, Win32.RECT Rect, byte[] Half, float White, float Peak)> hdr,
        Vortice.Direct3D11.ID3D11Texture2D texture,
        Vortice.RawRect? crop)
    {
        var pixels = gpu.Read(texture, out var w, out var h, out var bpp);
        if (crop is { } c)
        {
            var x = Math.Clamp(c.Left, 0, w);
            var y = Math.Clamp(c.Top, 0, h);
            var cw = Math.Min(c.Right - c.Left, w - x);
            var ch = Math.Min(c.Bottom - c.Top, h - y);
            if (cw > 0 && ch > 0 && (x != 0 || y != 0 || cw != w || ch != h))
            {
                pixels = Imaging.Crop(pixels, w, bpp, x, y, cw, ch);
                w = cw;
                h = ch;
            }
        }
        byte[] sdr;
        if (bpp == 8)
        {
            using var output = DuplicationSource.OutputOf(gpu, monitor, out var description);
            var white = Imaging.SdrWhiteNits(monitor);
            var peak = description.MaxLuminance > 0 ? description.MaxLuminance : 1000;
            hdr.Add((monitor, rect, pixels, white, peak));
            sdr = Imaging.ToneMap(pixels, w, h, white, peak);
        }
        else
        {
            sdr = pixels;
        }
        CopyMonitorBgra(bgra, screen, rect, sdr, w, h);
    }

    internal static void CopyMonitorBgra(byte[] bgra, Win32.RECT screen, Win32.RECT rect, byte[] sdr, int w, int h)
    {
        var copyW = Math.Min(w, rect.Width);
        var copyH = Math.Min(h, rect.Height);
        for (var y = 0; y < copyH; y++)
        {
            var srcOff = y * w * 4;
            var dstOff = ((rect.Top - screen.Top + y) * screen.Width + rect.Left - screen.Left) * 4;
            Buffer.BlockCopy(sdr, srcOff, bgra, dstOff, copyW * 4);
            for (var x = 3; x < copyW * 4; x += 4)
                bgra[dstOff + x] = 255;
        }
    }

    private static unsafe byte[]? GrabMonitorGdi(Win32.RECT rect)
    {
        if (rect.Width < 2 || rect.Height < 2) return null;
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
                Width = rect.Width,
                Height = -rect.Height,
                Planes = 1,
                BitCount = 32,
                Compression = 0,
            };
            void* bits;
            dib = Win32.CreateDIBSection(screenDc, &bi, 0, &bits, 0, 0);
            if (dib == 0 || bits is null) return null;
            oldObj = Win32.SelectObject(memDc, dib);
            if (!Win32.CopyBits(memDc, 0, 0, rect.Width, rect.Height, screenDc, rect.Left, rect.Top, 0x00CC0020)) return null;
            var raw = new byte[rect.Width * rect.Height * 4];
            System.Runtime.InteropServices.Marshal.Copy((nint)bits, raw, 0, raw.Length);
            for (var i = 3; i < raw.Length; i += 4) raw[i] = 255;
            return raw;
        }
        finally
        {
            if (oldObj != 0 && memDc != 0) Win32.SelectObject(memDc, oldObj);
            if (dib != 0) Win32.DeleteObject(dib);
            if (memDc != 0) Win32.DeleteDC(memDc);
            Win32.ReleaseDC(0, screenDc);
        }
    }

    internal static bool IsFullscreenForeground(Win32.RECT bounds, Win32.RECT monitor, string? className, bool isZoomed, uint style, Win32.RECT? windowRect = null, bool ownProcess = false)
    {
        if (monitor.Width <= 0 || monitor.Height <= 0) return false;
        if (ownProcess) return false;
        if (className is "Progman" or "WorkerW" or "Shell_TrayWnd" or "Shell_SecondaryTrayWnd") return false;
        var reachesEdges = bounds.Left <= monitor.Left + 2 && bounds.Top <= monitor.Top + 2
            && bounds.Right >= monitor.Right - 2 && bounds.Bottom >= monitor.Bottom - 2;
        if (!reachesEdges) return false;
        var captioned = (style & Win32.WS_CAPTION) == Win32.WS_CAPTION;
        if (isZoomed && captioned && windowRect is { } raw)
        {
            var rawPastMonitor = raw.Left < monitor.Left - 2 || raw.Top < monitor.Top - 2
                || raw.Right > monitor.Right + 2 || raw.Bottom > monitor.Bottom + 2;
            var visibleWithinMonitor = bounds.Left >= monitor.Left - 2 && bounds.Top >= monitor.Top - 2
                && bounds.Right <= monitor.Right + 2 && bounds.Bottom <= monitor.Bottom + 2;
            if (rawPastMonitor && visibleWithinMonitor) return false;
        }
        return true;
    }

    internal static uint[] OwnProcessIds(Config config) =>
        new[] { (uint)Environment.ProcessId, (uint)config.LauncherPid, (uint)config.UiPid }
            .Where(pid => pid != 0).Distinct().ToArray();

    internal static bool IsOwnProcess(uint processId, uint[] ownPids) => ownPids.Contains(processId);

    private bool IsForegroundFullscreenWindow(nint fg, uint[] ownPids)
    {
        if (fg == 0 || Win32.IsIconic(fg) || !Win32.Shown(fg)) return false;
        var ownWindow = IsOwnProcess(Win32.ProcessOf(fg), ownPids);
        var monitor = Win32.MonitorFromWindow(fg, Win32.MONITOR_DEFAULTTONEAREST);
        if (monitor == 0) return false;
        var mi = Win32.MonitorInfo(monitor);
        if (Win32.FrameBounds(fg) is not { } bounds) return false;
        var style = (uint)Win32.GetWindowLongPtr(fg, Win32.GWL_STYLE);
        return IsFullscreenForeground(bounds, mi.Monitor, Win32.ClassName(fg), Win32.IsZoomed(fg), style, Win32.WindowRect(fg), ownWindow);
    }

    private JsonNode Snip()
    {
        if (Interlocked.Exchange(ref _snipping, 1) == 1) return State();
        try
        {
            var game = _game;
            var fg = Win32.GetAncestor(Win32.GetForegroundWindow(), Win32.GA_ROOT);
            var own = (uint)Environment.ProcessId;
            var inGame = (game is not null && _gameWindow != 0 && fg == _gameWindow)
                || IsForegroundFullscreenWindow(fg, OwnProcessIds(_config));
            Frozen frozen;
            try
            {
                frozen = Freeze();
            }
            catch (CaptureException ex)
            {
                _ui.Toast("Couldn't capture the screen", ex.Message, ToastMonitor());
                throw;
            }
            var windows = Win32.TopWindows()
                .Where(w => Win32.Shown(w) && Win32.ProcessOf(w) != own && Win32.ClassName(w) is not ("Progman" or "WorkerW"))
                .Select(w => (w, Bounds: Win32.FrameBounds(w))).Where(x => x.Bounds is not null).Select(x => (x.w, x.Bounds!.Value)).ToList();
            var done = new TaskCompletionSource<SnipChoice?>(TaskCreationOptions.RunContinuationsAsynchronously);
            _ui.Invoke(() =>
            {
                try
                {
                    new SnipOverlay(_ui, frozen.Screen, frozen.Bgra, windows, choice => done.TrySetResult(choice), frozen.Failed, inGame).Show();
                }
                catch (Exception ex)
                {
                    done.TrySetException(ex);
                }
            });
            SnipChoice? chosen;
            try
            {
                chosen = done.Task.WaitAsync(TimeSpan.FromMinutes(5)).GetAwaiter().GetResult();
            }
            catch (TimeoutException)
            {
                return State();
            }
            if (chosen is null) return State();
            if (frozen.Failed.Count > 0 && frozen.Failed.Any(f => chosen.Rect.Left >= f.Rect.Left && chosen.Rect.Top >= f.Rect.Top && chosen.Rect.Right <= f.Rect.Right && chosen.Rect.Bottom <= f.Rect.Bottom))
            {
                var why = frozen.Failed.First(f => chosen.Rect.Left >= f.Rect.Left && chosen.Rect.Top >= f.Rect.Top && chosen.Rect.Right <= f.Rect.Right && chosen.Rect.Bottom <= f.Rect.Bottom).Reason;
                var msg = FormatFreezeFailure([why]);
                _ui.Toast("Couldn't capture that screen", msg, ToastMonitor());
                throw new CaptureException(msg);
            }
            SaveSnip(frozen, chosen, game, inGame, "snip");
            return State();
        }
        finally { Interlocked.Exchange(ref _snipping, 0); }
    }

    private void SaveSnip(Frozen frozen, SnipChoice chosen, GameTarget? game, bool inGame, string kind)
    {
        var s = frozen.Screen;
        var r = chosen.Rect;
        var left = Math.Clamp(r.Left, s.Left, s.Right - 1);
        var top = Math.Clamp(r.Top, s.Top, s.Bottom - 1);
        var right = Math.Clamp(r.Right, left + 1, s.Right);
        var bottom = Math.Clamp(r.Bottom, top + 1, s.Bottom);
        var crop = Imaging.Crop(frozen.Bgra, s.Width, 4, left - s.Left, top - s.Top, right - left, bottom - top);
        // Only a snip inside one HDR screen gets the HDR copy.
        var hdr = frozen.Hdr.FirstOrDefault(m => left >= m.Rect.Left && top >= m.Rect.Top && right <= m.Rect.Right && bottom <= m.Rect.Bottom);
        WritePicture(crop, right - left, bottom - top, hdr.Half is null ? null : Imaging.Crop(hdr.Half, hdr.Rect.Width, 8, left - hdr.Rect.Left, top - hdr.Rect.Top, right - left, bottom - top),
            game, inGame, kind);
    }

    private void WritePicture(byte[] bgra, int width, int height, byte[]? half, GameTarget? game, bool inGame, string kind)
    {
        var path = NewPath(game?.Title, "", ".png");
        JsonObject? extra = null;
        try
        {
            Imaging.SavePng(path, bgra, width, height);
            if (half is not null)
            {
                var hdrPath = Path.ChangeExtension(path, ".jxr");
                try
                {
                    Imaging.SaveJxr(hdrPath, half, width, height);
                    extra = new JsonObject { ["hdr"] = true, ["hdrPath"] = hdrPath };
                }
                catch (Exception ex) { Host.Log("HDR snip: " + ex.Message + "; the plain one is kept."); }
            }
        }
        catch (Exception ex)
        {
            Host.Log("Snip save failed: " + ex.Message);
            Clips.TryDelete(path);
            var copied = false;
            try { Imaging.CopyPixels(bgra, width, height, null); copied = true; }
            catch (Exception copy) { Host.Log("Snip copy: " + copy.Message); }
            _ui.Toast(copied ? "Snip copied, not saved" : "Snip not saved", "The captures folder can't be written.", ToastMonitor());
            throw new CaptureException(copied ? "Snip copied, not saved" : "Snip not saved");
        }
        try { Imaging.CopyImage(path); } catch (Exception ex) { Host.Log("Snip copy: " + ex.Message); }
        if (!inGame && kind == "snip") Win32.AllowSetForegroundWindow(Win32.ASFW_ANY);
        _ui.Toast(kind == "screenshot" ? "Screenshot saved" : "Snip saved", "Copied", ToastMonitor());
        Saved(path, kind, game?.Id, 0, inGame, extra);
    }

    /// <summary>
    /// The game's whole window, as the clip sees it (inside an exclusive full-screen game too, through the session's
    /// source), else the window in front: saved and copied at once, no overlay, the game left in front.
    /// </summary>
    private JsonNode Screenshot()
    {
        var game = _game;
        var session = _session;
        (byte[] Pixels, int Width, int Height, bool Hdr)? picture = null;
        if (game is not null && session is not null && _gameWindow != 0) picture = session.Picture();
        var window = game is not null && _gameWindow != 0 ? _gameWindow : Win32.GetAncestor(Win32.GetForegroundWindow(), Win32.GA_ROOT);
        if (picture is null && window != 0)
        {
            var monitor = Win32.MonitorFromWindow(window, Win32.MONITOR_DEFAULTTONEAREST);
            var gpu = GpuFor(monitor);
            if (GameWindow.FillsMonitor(window, monitor))
            {
                var frozen = Freeze([monitor]);
                SaveSnip(frozen, new SnipChoice(Win32.MonitorInfo(monitor).Monitor, window, monitor, "screen"), game, game is not null, "screenshot");
                return State();
            }
            if (CapturePicture.Grab(gpu, window, 0, timeoutMs: 500) is { } grabbed) picture = (grabbed.Pixels, grabbed.Width, grabbed.Height, false);
        }
        if (picture is not { } p) throw new CaptureException("That window gives no picture; is it minimized?");
        if (p.Hdr)
        {
            var monitor = Win32.MonitorFromWindow(window, Win32.MONITOR_DEFAULTTONEAREST);
            using var output = DuplicationSource.OutputOf(GpuFor(monitor), monitor, out var description);
            var sdr = Imaging.ToneMap(p.Pixels, p.Width, p.Height, Imaging.SdrWhiteNits(monitor), description.MaxLuminance > 0 ? description.MaxLuminance : 1000);
            WritePicture(sdr, p.Width, p.Height, p.Pixels, game, game is not null, "screenshot");
        }
        else WritePicture(p.Pixels, p.Width, p.Height, null, game, game is not null, "screenshot");
        return State();
    }

    // ---------------------------------------------------------------- edits

    private static string Beside(string path, string suffix, string extension)
    {
        var folder = Path.GetDirectoryName(path)!;
        var stem = Path.GetFileNameWithoutExtension(path) + suffix;
        return ClipOutput.Available(folder, stem, extension);
    }

    private JsonNode Trim(JsonNode? p)
    {
        var path = Inside(p.Str("path"));
        using var cancellation = new CancellationTokenSource();
        if (BeginClipWork("trim", cancellation) is { } reason) throw new CaptureException(reason);
        try
        {
            var output = Clips.Trim(path, p.Num("startMs") ?? 0, p.Num("endMs") ?? 0,
                Beside(path, " trim", ".mp4"), aligned: p.Bool("aligned", false), staged: _staged);
            Saved(output, "trim", null, Mp4File.Read(output).DurationMs, false);
            return new JsonObject { ["path"] = output };
        }
        finally
        {
            lock (_gate) _clipWork = null;
        }
    }

    private string? BeginClipWork(string kind, CancellationTokenSource cancellation, string? job = null)
    {
        lock (_gate)
        {
            if (_clipWork is not null) return "Another clip is being prepared.";
            if (_closing) return "Exo is closing.";
            if (kind != "trim" && (_recorder is not null || _game is not null))
                return "Finish your game or recording before exporting.";
            _clipStoppedBy = null;
            _clipWork = (kind, job, cancellation);
            return null;
        }
    }

    private void CancelClipWork(string? kind = null, string? job = null, string reason = "user")
    {
        lock (_gate)
        {
            if (_clipWork is { } work && (kind is null || kind == work.Kind) && (job is null || job == work.Job))
            {
                _clipStoppedBy ??= reason;
                work.Cancellation.Cancel();
            }
        }
    }

    private IClipVideo ClipVideo() => _clipVideo ?? new GpuClipVideo(GpuDevice.Shared());

    private JsonNode Export(JsonNode? p)
    {
        var path = Inside(p.Str("path"));
        var preset = p.Str("preset") ?? "youtube";
        var start = p.Num("startMs") ?? 0;
        var end = p.Num("endMs") ?? 0;
        using var cancellation = new CancellationTokenSource();
        if (BeginClipWork("export", cancellation) is { } reason) throw new CaptureException(reason);
        try
        {
            using var lease = File.Open(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            using var priority = Background();
            var ct = cancellation.Token;
            var aligned = p.Bool("aligned", false);
            var output = preset switch
            {
                "gif" => Clips.Gif(GpuDevice.Shared(), path, start, end, Beside(path, "", ".gif"), ct),
                "webm" => Clips.WebM(GpuDevice.Shared(), path, start, end, Beside(path, "", ".webm"), ct),
                "discord" => Clips.Export(ClipVideo(), path, preset, start, end, Beside(path, " for Discord", ".mp4"), ct, aligned),
                "vertical" => Clips.Export(ClipVideo(), path, preset, start, end, Beside(path, " vertical", ".mp4"), ct, aligned),
                "youtube" => Clips.Export(ClipVideo(), path, preset, start, end, Beside(path, " full", ".mp4"), ct, aligned),
                _ => throw new CaptureException("Unknown export."),
            };
            var ms = output.EndsWith(".mp4", StringComparison.OrdinalIgnoreCase) ? Mp4File.Read(output).DurationMs : 0;
            Saved(output, "export", null, ms, false);
            return new JsonObject { ["path"] = output };
        }
        catch (OperationCanceledException) when (cancellation.IsCancellationRequested)
        {
            throw new CaptureException("Export stopped for a game or recording. Your original is unchanged.");
        }
        finally
        {
            lock (_gate) _clipWork = null;
        }
    }

    private JsonNode ClipStopped()
    {
        lock (_gate)
            return new JsonObject { ["ok"] = false, ["skipped"] = "cancelled", ["reason"] = _clipStoppedBy };
    }

    private static Action<double> ClipProgress(string? job)
    {
        var last = -1;
        void Report(double percent)
        {
            var whole = Math.Clamp((int)percent, 0, 100);
            if (whole <= last) return;
            last = whole;
            if (job is null) Host.Event("concat", new JsonObject { ["percent"] = whole });
            else Host.Event("clip.progress", new JsonObject { ["job"] = job, ["percent"] = whole });
        }
        Report(0);
        return Report;
    }

    private JsonNode Shrink(JsonNode? p)
    {
        using var cts = new CancellationTokenSource();
        if (BeginClipWork("shrink", cts, p.Str("job")) is { } reason)
            return new JsonObject { ["ok"] = false, ["skipped"] = "busy", ["detail"] = reason };
        try
        {
            var progress = p.Str("job") is { } job ? ClipProgress(job) : null;
            using (Background())
                return Clips.Shrink(ClipVideo(), Inside(p.Str("input")), p.Int("targetQuality", 70), _recorder?.FinalPath, cts.Token, progress);
        }
        catch (Skip skip)
        {
            Host.Log("Shrink: " + skip.Reason + ": " + skip.Message);
            return new JsonObject { ["ok"] = false, ["skipped"] = skip.Reason, ["detail"] = skip.Message };
        }
        catch (OperationCanceledException) { return ClipStopped(); }
        catch (CaptureException ex) { return new JsonObject { ["ok"] = false, ["skipped"] = "failed", ["detail"] = ex.Message }; }
        finally
        {
            lock (_gate) _clipWork = null;
        }
    }

    private JsonNode Concat(JsonNode? p)
    {
        using var cts = new CancellationTokenSource();
        if (BeginClipWork("concat", cts, p.Str("job")) is { } reason)
            return new JsonObject { ["ok"] = false, ["skipped"] = "busy", ["detail"] = reason };
        try
        {
            var paths = (p?["paths"] as JsonArray ?? []).Select(x => Inside(x?.GetValue<string>())).ToList();
            var output = Inside(p.Str("output") ?? throw new CaptureException("name the new file"));
            string made;
            using (Background())
                made = Clips.Concat(paths, output, p.Str("mode") ?? "copy", p.Int("width", 1920), p.Int("height", 1080),
                    ClipProgress(p.Str("job")), cts.Token, _staged, _clipVideo);
            Saved(made, "concat", p.Str("game") is { Length: > 0 } g ? g : null, Mp4File.Read(made).DurationMs, false);
            return new JsonObject { ["ok"] = true, ["path"] = made };
        }
        catch (Skip skip) { return new JsonObject { ["ok"] = false, ["skipped"] = skip.Reason, ["detail"] = skip.Message }; }
        catch (OperationCanceledException) { return ClipStopped(); }
        catch (CaptureException ex) { return new JsonObject { ["ok"] = false, ["skipped"] = "failed", ["detail"] = ex.Message }; }
        finally
        {
            lock (_gate) _clipWork = null;
        }
    }

    /// <summary>Long work (exports, shrinking, joins) runs below every game's priority.</summary>
    private static IDisposable Background()
    {
        var thread = Win32.GetCurrentThread();
        Win32.SetThreadPriority(thread, -2 /* LOWEST */);
        return new Restore(thread);
    }

    private sealed class Restore(nint thread) : IDisposable
    {
        public void Dispose() => Win32.SetThreadPriority(thread, 0);
    }

}

/// <summary>A recording: written fragmented to <c>.mp4.part</c> from the next key frame, made plain and named <c>.mp4</c> when it ends.</summary>
internal sealed class Recorder(string finalPath, string? gameId)
{
    internal string FinalPath { get; } = finalPath;
    internal string PartPath { get; } = finalPath + ".part";
    internal string? GameId { get; } = gameId;
    private Mp4Writer? _writer;
    private CaptureSession? _session;
    private long _start = -1, _last;
    private readonly Lock _gate = new();
    internal string? Failed { get; private set; }
    private readonly long _began = Environment.TickCount64;

    internal long ElapsedMs => Environment.TickCount64 - _began;

    internal void Attach(CaptureSession session)
    {
        _session = session;
        session.AddListener(OnPacket);
    }

    private void OnPacket(Packet p)
    {
        lock (_gate)
        {
            if (Failed is not null) return;
            try
            {
                if (_writer is null)
                {
                    if (!p.IsVideo || !p.Key || _session?.VideoTrack is not { } video) return;
                    _writer = new Mp4Writer(PartPath, [video, .. CaptureSession.SoundTracks()], fragmented: true, _session.Fps);
                    _start = p.Time;
                }
                if (p.Time < _start) return;
                _writer.Write(p.IsVideo ? 0 : p.Track + 1, p.Data, p.Time - _start, p.Key);
                if (p.IsVideo) _last = p.Time;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { Failed = ex.Message; }
        }
    }

    /// <summary>The finished file and its length, or null when nothing was written.</summary>
    internal (string? Path, double Ms) Finish()
    {
        _session?.RemoveListener(OnPacket);
        lock (_gate)
        {
            if (_writer is null) return (null, 0);
            try
            {
                using (_writer) _writer.Finish();
                var saved = ClipOutput.PublishRecording(PartPath);
                return (saved, (_last - _start) / 10_000.0);
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                Host.Log("Recording: " + ex.Message + "; it is recovered at the next start.");
                return (null, 0);
            }
        }
    }
}
