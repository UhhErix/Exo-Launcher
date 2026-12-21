//! A stand-in for Discord's own desktop client window in the discord-host tests.
//!
//! It is deliberately shaped like Phoenix: a native top-level window whose class is
//! "Zed::Window", created with WS_EX_NOREDIRECTIONBITMAP and presented through
//! DirectComposition (a composition surface on a composition target), with a custom title
//! bar of its own, buttons included, drawn inside its client area: the strip the host must
//! clip away. --render gdi makes the plain GDI variant, a window with a redirection surface
//! like any other. Nothing here touches Discord: the window is Exo's own test guest.
//!
//! The caption strip is filled with pure magenta (#FF00FF) so a test can count its pixels in
//! a capture of Exo: no magenta inside Exo's window means no caption row is showing there.
//!
//! Messages it answers besides the usual ones:
//!   WM_APP + 1  quit (the tray's Quit)
//!   WM_APP + 2  toggle a silent WASAPI render stream (an ACTIVE audio session: busy)
//!   WM_APP + 3  log the current state and styles (also writes --state-file)
//!   WM_APP + 4  hide / show toggle (for scripted proofs)

use std::cell::RefCell;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionSurface, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Dxgi::IDXGISurface1;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT,
    ScreenToClient, SetBkMode, SetTextColor, TRANSPARENT, TextOutW, UpdateWindow, ValidateRect,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, w};

const WM_APP_QUIT: u32 = WM_APP + 1;
const WM_APP_BUSY: u32 = WM_APP + 2;
const WM_APP_STATE: u32 = WM_APP + 3;
const WM_APP_TOGGLE_HIDE: u32 = WM_APP + 4;
const WM_APP_SPAWN_AUDIO_CHILD: u32 = WM_APP + 5;
const WM_APP_SET_DPI: u32 = WM_APP + 6;
const WM_APP_CLAMP_RESTORE: u32 = WM_APP + 7;
const WM_APP_SPAWN_IDLE_CHILD: u32 = WM_APP + 8;
const WM_TRAY: u32 = WM_APP + 10;
const TRAY_QUIT: usize = 1;

static RESIZE_BORDER: AtomicBool = AtomicBool::new(false);
static CLAMP_RESTORE: AtomicBool = AtomicBool::new(false);
static HOLD_WINDOW_POS: AtomicBool = AtomicBool::new(false);

const WS_EX_NOREDIRECTIONBITMAP: u32 = 0x0020_0000;

/// The stand-in's own caption row, in pixels at 100%. Everything above this line in the
/// client area is what Exo clips away.
const TITLEBAR_AT_96: f32 = 44.0;

// The palette the stand-in draws with (0xRRGGBB).
const MAGENTA: u32 = 0xff00ff;
const RAIL: u32 = 0x1e1f22;
const PANEL: u32 = 0x2b2d31;
const FG: u32 = 0xf2f3f5;
const SECOND: u32 = 0x949ba4;
const ACCENT: u32 = 0x5865f2;
const HAIR: u32 = 0x1f2023;

struct Args {
    class: String,
    title: String,
    render_dcomp: bool,
    close_tray: bool,
    tray: bool,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    titlebar: f32,
    log: Option<PathBuf>,
    hwnd_file: Option<PathBuf>,
    busy_on_start: bool,
    state_file: Option<PathBuf>,
    maximized: bool,
    /// <summary>Keep a redirection surface, so this PC's screen captures can see the
    /// composition content. Phoenix itself, and the default here, has none.</summary>
    redirection: bool,
    /// No window at all: a helper process holding one silent audio session, like a call's audio
    /// child. Exits when the process in --owner does.
    audio_only: bool,
    owner: u32,
    start_minimized: bool,
    setup_quit: bool,
}

impl Args {
    fn parse() -> Args {
        let mut a = Args {
            class: "Zed::Window".into(),
            title: "Discord".into(),
            render_dcomp: std::env::var_os("EXO_DISCORD_STANDIN_GDI").is_none(),
            close_tray: true,
            tray: true,
            x: 120,
            y: 120,
            w: 1100,
            h: 720,
            titlebar: TITLEBAR_AT_96,
            log: None,
            hwnd_file: None,
            busy_on_start: false,
            state_file: None,
            maximized: false,
            redirection: false,
            audio_only: false,
            owner: 0,
            start_minimized: false,
            setup_quit: false,
        };
        let raw: Vec<String> = std::env::args().skip(1).collect();
        let mut i = 0;
        while i < raw.len() {
            let key = raw[i].as_str();
            let mut val = || {
                i += 1;
                raw.get(i).cloned().unwrap_or_default()
            };
            match key {
                "--class" => a.class = val(),
                "--title" => a.title = val(),
                "--render" => a.render_dcomp = val() != "gdi",
                "--close" => a.close_tray = val() != "exit",
                "--no-tray" => a.tray = false,
                "--x" => a.x = val().parse().unwrap_or(a.x),
                "--y" => a.y = val().parse().unwrap_or(a.y),
                "--w" => a.w = val().parse().unwrap_or(a.w),
                "--h" => a.h = val().parse().unwrap_or(a.h),
                "--titlebar" => a.titlebar = val().parse().unwrap_or(a.titlebar),
                "--log" => a.log = Some(PathBuf::from(val())),
                "--hwnd-file" => a.hwnd_file = Some(PathBuf::from(val())),
                "--state-file" => a.state_file = Some(PathBuf::from(val())),
                "--busy-on-start" => a.busy_on_start = true,
                "--maximized" => a.maximized = true,
                "--redirection" => a.redirection = true,
                "--audio-only" => a.audio_only = true,
                "--owner" => a.owner = val().parse().unwrap_or(0),
                "--start-minimized" => a.start_minimized = true,
                "--phoenix-setup-quit" => a.setup_quit = true,
                _ => {}
            }
            i += 1;
        }
        a
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn log_slot() -> &'static Mutex<Option<File>> {
    static SLOT: OnceLock<Mutex<Option<File>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn init_log(path: Option<&PathBuf>) {
    if let Some(p) = path
        && let Ok(f) = OpenOptions::new().create(true).append(true).open(p)
    {
        *log_slot().lock().unwrap() = Some(f);
    }
}

fn log_json(entry: &str) {
    if let Ok(mut guard) = log_slot().lock()
        && let Some(f) = guard.as_mut()
    {
        let _ = writeln!(f, "{{\"t\":{},{}}}", now_ms(), entry);
        let _ = f.flush();
    }
}

/// A DirectComposition composition surface, drawn through its GDI device context: the shape
/// Phoenix's window has (content that never touches a redirection surface).
struct Presenter {
    device: IDCompositionDevice,
    surface: IDCompositionSurface,
    visual: IDCompositionVisual,
    width: u32,
    height: u32,
    frames_drawn: u64,
}

impl Presenter {
    fn new(hwnd: HWND, width: u32, height: u32) -> Result<Presenter, String> {
        unsafe {
            // A composition surface needs a device built on a DXGI device; the drawing itself
            // goes through the surface's GDI device context.
            let d3d = Self::d3d11_device(hwnd)?;
            let dxgi: windows::Win32::Graphics::Dxgi::IDXGIDevice =
                d3d.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
            let device: IDCompositionDevice = DCompositionCreateDevice(&dxgi)
                .map_err(|e| format!("DCompositionCreateDevice: {e}"))?;
            let target = device
                .CreateTargetForHwnd(hwnd, true)
                .map_err(|e| format!("CreateTargetForHwnd: {e}"))?;
            let root = device
                .CreateVisual()
                .map_err(|e| format!("CreateVisual root: {e}"))?;
            let surface = Self::make_surface(&device, width, height)?;
            let visual = device
                .CreateVisual()
                .map_err(|e| format!("CreateVisual: {e}"))?;
            visual
                .SetContent(&surface)
                .map_err(|e| format!("SetContent: {e}"))?;
            root.AddVisual(&visual, true, None::<&IDCompositionVisual>)
                .map_err(|e| format!("AddVisual: {e}"))?;
            target.SetRoot(&root).map_err(|e| format!("SetRoot: {e}"))?;
            device.Commit().map_err(|e| format!("Commit: {e}"))?;
            Ok(Presenter {
                device,
                surface,
                visual,
                width: width.max(1),
                height: height.max(1),
                frames_drawn: 0,
            })
        }
    }

    /// The adapter that drives the monitor the window is on: DirectComposition presents on the
    /// window's own output, and a device on another adapter composites to nothing.
    fn adapter_for(hwnd: HWND) -> Option<windows::Win32::Graphics::Dxgi::IDXGIAdapter> {
        use windows::Win32::Graphics::Dxgi::CreateDXGIFactory1;
        use windows::Win32::Graphics::Dxgi::IDXGIFactory1;
        unsafe {
            let mut rc = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rc);
            let cx = (rc.left + rc.right) / 2;
            let cy = (rc.top + rc.bottom) / 2;
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let _ = &factory;
            let mut index = 0;
            loop {
                let Ok(adapter) = factory.EnumAdapters1(index) else {
                    return None;
                };
                let mut out_index = 0;
                loop {
                    let Ok(output) = adapter.EnumOutputs(out_index) else {
                        break;
                    };
                    if let Ok(desc) = output.GetDesc() {
                        let b = desc.DesktopCoordinates;
                        if cx >= b.left && cx < b.right && cy >= b.top && cy < b.bottom {
                            return adapter.cast().ok();
                        }
                    }
                    out_index += 1;
                }
                index += 1;
            }
        }
    }

    fn d3d11_device(
        hwnd: HWND,
    ) -> Result<windows::Win32::Graphics::Direct3D11::ID3D11Device, String> {
        use windows::Win32::Graphics::Direct3D::{
            D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP,
            D3D_FEATURE_LEVEL_11_0,
        };
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_SINGLETHREADED,
            D3D11_SDK_VERSION, D3D11CreateDevice,
        };
        unsafe {
            let mut device = None;
            let mut level = D3D_FEATURE_LEVEL_11_0;
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED;
            let adapter = Self::adapter_for(hwnd);
            if let Some(a) = &adapter
                && let Ok(desc) = a.GetDesc()
            {
                let name = String::from_utf16_lossy(&desc.Description)
                    .trim_end_matches('\0')
                    .to_string();
                log_json(&format!(
                    "\"event\":\"adapter\",\"name\":\"{}\",\"vendor\":{}",
                    name.replace('"', "'"),
                    desc.VendorId
                ));
            }
            let mut result = D3D11CreateDevice(
                adapter.as_ref(),
                if adapter.is_some() {
                    D3D_DRIVER_TYPE_UNKNOWN
                } else {
                    D3D_DRIVER_TYPE_HARDWARE
                },
                Default::default(),
                flags,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut level),
                None,
            );
            if result.is_err() {
                result = D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    Default::default(),
                    flags,
                    Some(&[D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    Some(&mut level),
                    None,
                );
            }
            result.map_err(|e| format!("D3D11CreateDevice: {e}"))?;
            device.ok_or_else(|| "no d3d device".to_string())
        }
    }

    fn make_surface(
        device: &IDCompositionDevice,
        width: u32,
        height: u32,
    ) -> Result<IDCompositionSurface, String> {
        unsafe {
            device
                .CreateSurface(
                    width.max(1),
                    height.max(1),
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_IGNORE,
                )
                .map_err(|e| format!("CreateSurface: {e}"))
        }
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let (w, h) = (width.max(1), height.max(1));
        if w == self.width && h == self.height {
            return Ok(());
        }
        unsafe {
            let surface = Self::make_surface(&self.device, w, h)?;
            self.visual
                .SetContent(&surface)
                .map_err(|e| format!("SetContent(resize): {e}"))?;
            self.device.Commit().map_err(|e| format!("Commit: {e}"))?;
            self.surface = surface;
        }
        self.width = w;
        self.height = h;
        Ok(())
    }

    /// Draws one frame and commits it to DWM. The closure gets the surface's device context,
    /// in surface pixels.
    fn draw(&mut self, f: impl FnOnce(windows::Win32::Graphics::Gdi::HDC, u32, u32)) {
        unsafe {
            let mut offset = POINT { x: 0, y: 0 };
            let dxgi: IDXGISurface1 = match self.surface.BeginDraw(None, &mut offset) {
                Ok(s) => s,
                Err(e) => {
                    log_json(&format!(
                        "\"event\":\"begin-draw-failed\",\"error\":\"{e}\""
                    ));
                    return;
                }
            };
            match dxgi.GetDC(false) {
                Ok(hdc) => {
                    f(hdc, self.width, self.height);
                    // Proves the frame landed in the composition surface, separately from
                    // whether this PC's DWM shows that surface on screen.
                    if self.frames_drawn < 3 {
                        use windows::Win32::Graphics::Gdi::GetPixel;
                        let px = GetPixel(hdc, 2, 2);
                        log_json(&format!("\"event\":\"surface-pixel\",\"color\":{}", px.0));
                    }
                    let _ = dxgi.ReleaseDC(None);
                }
                Err(e) => log_json(&format!("\"event\":\"get-dc-failed\",\"error\":\"{e}\"")),
            }
            self.frames_drawn += 1;
            let ended = self.surface.EndDraw();
            let committed = self
                .device
                .Commit()
                .and_then(|_| self.device.WaitForCommitCompletion());
            if ended.is_err() || committed.is_err() {
                log_json(&format!(
                    "\"event\":\"present-failed\",\"end\":\"{:?}\",\"commit\":\"{:?}\"",
                    ended, committed
                ));
            }
        }
    }
}

struct App {
    hwnd: HWND,
    args: Args,
    dpi: u32,
    title_h: f32,
    frames: u64,
    clicks: u32,
    typed: String,
    ime: String,
    busy: bool,
    hidden_to_tray: bool,
    started: Instant,
    audio: Option<audio::SilentStream>,
    tray_added: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static PRESENTER: RefCell<Option<Presenter>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|slot| slot.borrow_mut().as_mut().map(f))
}

fn colorref(hex: u32) -> COLORREF {
    // COLORREF is 0x00BBGGRR.
    let r = (hex >> 16) & 0xff;
    let g = (hex >> 8) & 0xff;
    let b = hex & 0xff;
    COLORREF(r | (g << 8) | (b << 16))
}

fn text_at(hdc: windows::Win32::Graphics::Gdi::HDC, x: i32, y: i32, hex: u32, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        SetTextColor(hdc, colorref(hex));
        SetBkMode(hdc, TRANSPARENT);
        let _ = TextOutW(hdc, x, y, &units);
    }
}

/// One frame of the stand-in's look, on any device context. The top `title_h` rows are the
/// guest's own caption row, in magenta: the host must never let a pixel of it into Exo.
fn paint(hdc: windows::Win32::Graphics::Gdi::HDC, app: &App, w: i32, h: i32) {
    let scale = app.dpi as f32 / 96.0;
    let title_h = app.title_h as i32;
    unsafe {
        let fill = |hex: u32, x: i32, y: i32, w: i32, h: i32| {
            let brush = CreateSolidBrush(colorref(hex));
            let rc = RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            FillRect(hdc, &rc, brush);
            let _ = DeleteObject(brush.into());
        };
        // The caption row: title, drag area and the three window buttons.
        fill(MAGENTA, 0, 0, w, title_h);
        fill(HAIR, 0, title_h - 1, w, 1);
        let zone = (46.0 * scale) as i32;
        for (index, label) in ["_", "[]", "X"].iter().enumerate() {
            let x = w - zone * (3 - index as i32) + zone / 2 - 6;
            text_at(hdc, x, title_h / 2 - 8, 0xffffff, label);
        }
        text_at(
            hdc,
            34,
            title_h / 2 - 9,
            0xffffff,
            "Discord  -  stand-in guest (Zed::Window)",
        );
        // Body: a mock Discord layout so the window is unmistakably the guest.
        fill(0x313338, 0, title_h, w, h - title_h);
        let rail_w = (72.0 * scale) as i32;
        let side_w = (240.0 * scale) as i32;
        fill(RAIL, 0, title_h, rail_w, h - title_h);
        fill(PANEL, rail_w, title_h, side_w, h - title_h);
        for i in 0..3 {
            let y = title_h + (18.0 * scale) as i32 + i * (52.0 * scale) as i32;
            fill(
                ACCENT,
                (16.0 * scale) as i32,
                y,
                (40.0 * scale) as i32,
                (40.0 * scale) as i32,
            );
        }
        let mut row_y = title_h + (20.0 * scale) as i32;
        for name in ["general", "memes", "voice-lounge", "dev-log"] {
            text_at(hdc, rail_w + 16, row_y, SECOND, name);
            row_y += (30.0 * scale) as i32;
        }
        let content_x = rail_w + side_w;
        text_at(hdc, content_x + 20, title_h + 16, FG, "# general");
        let lines = [
            "Lia   hey, the launcher is hosting this window now",
            "Max   and my own title bar is hidden, as asked",
            "Cam   mouse, keys and resize still land here",
        ];
        let mut ly = title_h + (58.0 * scale) as i32;
        for line in lines {
            text_at(hdc, content_x + 20, ly, SECOND, line);
            ly += (26.0 * scale) as i32;
        }
        // A live ticker: proves the guest keeps presenting frames.
        let tick = ((now_ms() / 16) % 240) as i32;
        fill(ACCENT, content_x + 20, ly + 10, tick * 2, 4);
        let status = format!(
            "frame {}  dpi {}  {}x{}  clicks {}  typed \"{}\"{}",
            app.frames,
            app.dpi,
            w,
            h,
            app.clicks,
            app.typed,
            if app.ime.is_empty() {
                String::new()
            } else {
                format!("  ime \"{}\"", app.ime)
            }
        );
        text_at(hdc, content_x + 20, ly + 22, SECOND, &status);
        // The composer, where typed text and IME composition show up.
        let composer_y = h - (46.0 * scale) as i32;
        fill(
            PANEL,
            content_x + 16,
            composer_y,
            w - content_x - 32,
            (32.0 * scale) as i32,
        );
        text_at(
            hdc,
            content_x + 28,
            composer_y + 8,
            FG,
            &format!("Message #general  {}", app.typed),
        );
        if app.busy {
            text_at(hdc, content_x + 28, composer_y - 22, ACCENT, "in a call");
        }
    }
}

fn render(app: &mut App) {
    if app.frames == 0 {
        log_json("\"event\":\"first-render\"");
    }
    let t0 = Instant::now();
    if app.args.render_dcomp {
        let hwnd = app.hwnd;
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut client);
        }
        let (w, h) = (client.right.max(1), client.bottom.max(1));
        let dpi = app.dpi;
        let title_h = app.title_h;
        let frames = app.frames;
        let clicks = app.clicks;
        let typed = app.typed.clone();
        let ime = app.ime.clone();
        let busy = app.busy;
        PRESENTER.with(|slot| {
            let mut guard = slot.borrow_mut();
            if guard.is_none() {
                match Presenter::new(hwnd, w as u32, h as u32) {
                    Ok(p) => {
                        log_json(&format!(
                            "\"event\":\"presenter\",\"w\":{w},\"h\":{h},\"createdMs\":{}",
                            t0.elapsed().as_millis()
                        ));
                        *guard = Some(p);
                    }
                    Err(e) => {
                        log_json(&format!(
                            "\"event\":\"presenter-failed\",\"error\":\"{}\"",
                            e.replace('"', "'")
                        ));
                        return;
                    }
                }
            }
            let Some(presenter) = guard.as_mut() else {
                return;
            };
            if let Err(e) = presenter.resize(w as u32, h as u32) {
                log_json(&format!(
                    "\"event\":\"resize-failed\",\"error\":\"{}\"",
                    e.replace('"', "'")
                ));
            }
            presenter.draw(|hdc, w, h| {
                let snapshot = App {
                    hwnd,
                    args: Args {
                        class: String::new(),
                        title: String::new(),
                        render_dcomp: true,
                        close_tray: true,
                        tray: false,
                        x: 0,
                        y: 0,
                        w: 0,
                        h: 0,
                        titlebar: TITLEBAR_AT_96,
                        log: None,
                        hwnd_file: None,
                        busy_on_start: false,
                        state_file: None,
                        maximized: false,
                        redirection: false,
                        audio_only: false,
                        owner: 0,
                        start_minimized: false,
                        setup_quit: false,
                    },
                    dpi,
                    title_h,
                    frames,
                    clicks,
                    typed: typed.clone(),
                    ime: ime.clone(),
                    busy,
                    hidden_to_tray: false,
                    started: Instant::now(),
                    audio: None,
                    tray_added: false,
                };
                paint(hdc, &snapshot, w as i32, h as i32);
            });
        });
        app.frames += 1;
        let elapsed = t0.elapsed().as_millis();
        if app.frames == 1 || elapsed > 40 {
            log_json(&format!(
                "\"event\":\"frame\",\"n\":{},\"ms\":{elapsed}",
                app.frames
            ));
        }
        return;
    }
    unsafe {
        let _ = InvalidateRect(Some(app.hwnd), None, false);
    }
}

fn gdi_paint(app: &mut App) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(app.hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(app.hwnd, &mut rc);
        let snapshot = App {
            hwnd: app.hwnd,
            args: Args {
                class: String::new(),
                title: String::new(),
                render_dcomp: false,
                close_tray: true,
                tray: false,
                x: 0,
                y: 0,
                w: 0,
                h: 0,
                titlebar: TITLEBAR_AT_96,
                log: None,
                hwnd_file: None,
                busy_on_start: false,
                state_file: None,
                maximized: false,
                audio_only: false,
                owner: 0,
                redirection: false,
                start_minimized: false,
                setup_quit: false,
            },
            dpi: app.dpi,
            title_h: app.title_h,
            frames: app.frames,
            clicks: app.clicks,
            typed: app.typed.clone(),
            ime: app.ime.clone(),
            busy: app.busy,
            hidden_to_tray: false,
            started: Instant::now(),
            audio: None,
            tray_added: false,
        };
        paint(hdc, &snapshot, rc.right, rc.bottom);
        app.frames += 1;
        let _ = EndPaint(app.hwnd, &ps);
    }
}

fn add_tray(hwnd: HWND, app: &mut App) {
    if !app.args.tray || app.tray_added {
        return;
    }
    unsafe {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_TIP | NIF_ICON,
            uCallbackMessage: WM_TRAY,
            ..Default::default()
        };
        let tip = "Discord stand-in".encode_utf16().collect::<Vec<u16>>();
        for (i, c) in tip.iter().take(127).enumerate() {
            nid.szTip[i] = *c;
        }
        nid.hIcon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        let ok = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        app.tray_added = ok;
        log_json(&format!("\"event\":\"tray-add\",\"ok\":{ok}"));
    }
}

fn remove_tray(hwnd: HWND) {
    unsafe {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn quit_app() {
    with_app(|app| {
        log_json(&format!(
            "\"event\":\"quit\",\"hwnd\":{},\"frames\":{},\"clicks\":{},\"typed\":\"{}\"",
            app.hwnd.0 as isize,
            app.frames,
            app.clicks,
            app.typed.replace('"', "'")
        ));
        remove_tray(app.hwnd);
        unsafe { PostQuitMessage(0) };
    });
}

fn state_json(app: &App) -> String {
    let mut rc = RECT::default();
    let mut client = RECT::default();
    unsafe {
        let _ = GetWindowRect(app.hwnd, &mut rc);
        let _ = GetClientRect(app.hwnd, &mut client);
    }
    let style = unsafe { GetWindowLongW(app.hwnd, GWL_STYLE) } as u32;
    let ex = unsafe { GetWindowLongW(app.hwnd, GWL_EXSTYLE) } as u32;
    let parent = unsafe { GetParent(app.hwnd) }
        .map(|h| h.0 as isize)
        .unwrap_or(0);
    let visible = unsafe { IsWindowVisible(app.hwnd) }.as_bool();
    format!(
        "\"event\":\"state\",\"hwnd\":{},\"style\":{},\"ex\":{},\"parent\":{},\"visible\":{},\"rect\":[{},{},{},{}],\"client\":[{},{}],\"dpi\":{},\"titleH\":{},\"frames\":{},\"clicks\":{},\"typed\":\"{}\",\"ime\":\"{}\",\"busy\":{},\"hiddenToTray\":{}",
        app.hwnd.0 as isize,
        style,
        ex,
        parent,
        visible,
        rc.left,
        rc.top,
        rc.right,
        rc.bottom,
        client.right,
        client.bottom,
        app.dpi,
        app.title_h,
        app.frames,
        app.clicks,
        app.typed.replace('"', "'"),
        app.ime.replace('"', "'"),
        app.busy,
        app.hidden_to_tray
    )
}

fn write_state_file(app: &App) {
    if let Some(path) = &app.args.state_file {
        let _ = std::fs::write(path, format!("{{{}}}\n", state_json(app)));
    }
}

fn key_down(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    unsafe { (GetKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let dcomp = with_app(|app| app.args.render_dcomp).unwrap_or(false);
                if dcomp {
                    // No redirection surface: the surface is the window's content, and
                    // BeginPaint/EndPaint only has to validate the region.
                    with_app(render);
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    let _ = EndPaint(hwnd, &ps);
                } else {
                    with_app(gdi_paint);
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                let w = (lparam.0 & 0xffff) as u32;
                let h = ((lparam.0 >> 16) & 0xffff) as u32;
                with_app(|app| {
                    log_json(&format!(
                        "\"event\":\"size\",\"w\":{w},\"h\":{h},\"dpi\":{}",
                        app.dpi
                    ));
                    if app.args.render_dcomp {
                        render(app);
                    } else {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                });
                LRESULT(0)
            }
            WM_WINDOWPOSCHANGING => {
                let pos = &mut *(lparam.0 as *mut WINDOWPOS);
                if CLAMP_RESTORE.load(Ordering::Relaxed) && pos.x == 120 {
                    pos.x += 12;
                }
                if pos.flags.contains(SWP_NOMOVE) && pos.flags.contains(SWP_NOSIZE) {
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                if let Some(Some(log)) = with_app(|app| app.args.log.clone())
                    && log.with_extension("hold").exists()
                    && !HOLD_WINDOW_POS.swap(true, Ordering::Relaxed)
                {
                    let _ = std::fs::write(log.with_extension("entered"), []);
                    while !log.with_extension("resume").exists() {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_NCCALCSIZE if RESIZE_BORDER.load(Ordering::Relaxed) => LRESULT(0),
            WM_DPICHANGED | WM_APP_SET_DPI => {
                let dpi = (wparam.0 & 0xffff) as u32;
                let suggested = lparam.0 as *const RECT;
                with_app(|app| {
                    app.dpi = dpi;
                    app.title_h = (app.args.titlebar * dpi as f32 / 96.0).round();
                });
                if msg == WM_APP_SET_DPI {
                    let _ = SetPropW(
                        hwnd,
                        w!("ExoStandInDpi"),
                        Some(windows::Win32::Foundation::HANDLE(
                            dpi as usize as *mut c_void,
                        )),
                    );
                }
                if !suggested.is_null() {
                    let r = *suggested;
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                with_app(|app| {
                    log_json(&format!(
                        "\"event\":\"dpi\",\"dpi\":{},\"titleH\":{}",
                        app.dpi, app.title_h
                    ));
                    if app.args.render_dcomp {
                        render(app);
                        let _ = ValidateRect(Some(hwnd), None);
                    } else {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                });
                LRESULT(0)
            }
            WM_NCHITTEST => {
                // The guest's own caption row, hit-tested the way Phoenix's is: the host
                // measures its height by probing down from the top until HTCLIENT.
                let mut pt = POINT {
                    x: (lparam.0 as i16) as i32,
                    y: ((lparam.0 >> 16) as i16) as i32,
                };
                let _ = ScreenToClient(hwnd, &mut pt);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let title_h = with_app(|a| a.title_h).unwrap_or(TITLEBAR_AT_96) as i32;
                // Outside the client area is the frame's own business (its caption included),
                // exactly as a real window answers.
                if pt.y < 0 || pt.y >= rc.bottom || pt.x < 0 || pt.x >= rc.right {
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                if RESIZE_BORDER.load(Ordering::Relaxed)
                    && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0
                    && pt.y < (6.0 * title_h as f32 / 40.0).round() as i32
                {
                    return LRESULT(HTTOP as isize);
                }
                if pt.y < title_h {
                    let w = rc.right;
                    let zone = (46.0 * (title_h as f32 / TITLEBAR_AT_96)).max(30.0) as i32;
                    if pt.x >= w - zone {
                        return LRESULT(HTCLOSE as isize);
                    }
                    if pt.x >= w - zone * 2 {
                        return LRESULT(HTMAXBUTTON as isize);
                    }
                    if pt.x >= w - zone * 3 {
                        return LRESULT(HTMINBUTTON as isize);
                    }
                    return LRESULT(HTCAPTION as isize);
                }
                LRESULT(HTCLIENT as isize)
            }
            WM_SYSCOMMAND => {
                let cmd = wparam.0 & 0xfff0;
                if cmd == SC_CLOSE as usize {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONUP => {
                with_app(|app| {
                    app.clicks += 1;
                    log_json(&format!(
                        "\"event\":\"click\",\"clicks\":{},\"ctrl\":{},\"shift\":{},\"alt\":{}",
                        app.clicks,
                        key_down(VK_CONTROL),
                        key_down(VK_SHIFT),
                        key_down(VK_MENU)
                    ));
                    if app.args.render_dcomp {
                        render(app);
                    } else {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                });
                LRESULT(0)
            }
            WM_CHAR => {
                with_app(|app| {
                    if let Some(ch) = char::from_u32(wparam.0 as u32) {
                        if ch == '\u{8}' {
                            app.typed.pop();
                        } else if ch >= ' ' {
                            app.typed.push(ch);
                        }
                        log_json(&format!(
                            "\"event\":\"char\",\"len\":{},\"typed\":\"{}\"",
                            app.typed.len(),
                            app.typed.replace('"', "'")
                        ));
                    }
                    if app.args.render_dcomp {
                        render(app);
                    } else {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN => {
                with_app(|app| {
                    log_json(&format!(
                        "\"event\":\"keydown\",\"vk\":{},\"ctrl\":{},\"shift\":{},\"alt\":{}",
                        wparam.0,
                        key_down(VK_CONTROL),
                        key_down(VK_SHIFT),
                        key_down(VK_MENU)
                    ));
                    let _ = app;
                });
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_IME_COMPOSITION => {
                let mut signal = String::new();
                if (lparam.0 & 0x800) != 0 {
                    signal = read_composition(hwnd, 0x800).unwrap_or_default();
                } else if (lparam.0 & 0x10) != 0 {
                    signal = read_composition(hwnd, 0x10).unwrap_or_default();
                }
                with_app(|app| {
                    app.ime = signal;
                    log_json(&format!(
                        "\"event\":\"ime\",\"text\":\"{}\"",
                        app.ime.replace('"', "'")
                    ));
                    if app.args.render_dcomp {
                        render(app);
                    } else {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                });
                LRESULT(0)
            }
            WM_SHOWWINDOW => {
                let mut rc = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rc);
                let frames = with_app(|app| app.frames).unwrap_or(0);
                log_json(&format!(
                    "\"event\":\"show\",\"shown\":{},\"frames\":{frames},\"rect\":[{},{},{},{}]",
                    wparam.0 != 0,
                    rc.left,
                    rc.top,
                    rc.right,
                    rc.bottom
                ));
                if wparam.0 != 0 {
                    with_app(|app| {
                        if app.args.render_dcomp {
                            render(app);
                            let _ = ValidateRect(Some(hwnd), None);
                        } else {
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    });
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                let exit = with_app(|app| !app.args.close_tray).unwrap_or(false);
                if exit {
                    quit_app();
                } else {
                    // ShowWindow sends WM_SHOWWINDOW back into this window: it must run with the
                    // app state released, or the nested with_app panics on the RefCell.
                    with_app(|app| app.hidden_to_tray = true);
                    log_json("\"event\":\"close-hidden-to-tray\"");
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                LRESULT(0)
            }
            WM_APP_QUIT => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_APP_BUSY => {
                with_app(|app| {
                    app.busy = !app.busy;
                    if app.busy {
                        app.audio = audio::SilentStream::start().ok();
                        if app.audio.is_none() {
                            log_json("\"event\":\"busy-start-failed\"");
                        }
                    } else {
                        app.audio = None;
                    }
                    log_json(&format!("\"event\":\"busy\",\"busy\":{}", app.busy));
                    if app.args.render_dcomp {
                        render(app);
                    } else {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                });
                LRESULT(0)
            }
            WM_APP_STATE => {
                with_app(|app| {
                    log_json(&state_json(app));
                    write_state_file(app);
                });
                LRESULT(0)
            }
            WM_APP_TOGGLE_HIDE => {
                let visible = IsWindowVisible(hwnd).as_bool();
                // Outside the borrow: ShowWindow calls back into this window.
                let _ = ShowWindow(hwnd, if visible { SW_HIDE } else { SW_SHOW });
                log_json(&format!(
                    "\"event\":\"toggle-hide\",\"nowVisible\":{}",
                    !visible
                ));
                LRESULT(0)
            }
            WM_APP_SPAWN_AUDIO_CHILD | WM_APP_SPAWN_IDLE_CHILD => {
                spawn_audio_child(msg == WM_APP_SPAWN_IDLE_CHILD);
                LRESULT(0)
            }
            WM_APP_CLAMP_RESTORE => {
                CLAMP_RESTORE.store(wparam.0 != 0, Ordering::Relaxed);
                LRESULT(0)
            }
            WM_TRAY => {
                let event = lparam.0 as u32 & 0xffff;
                if event == WM_RBUTTONUP {
                    let mut pt = POINT { x: 0, y: 0 };
                    let _ = GetCursorPos(&mut pt);
                    let menu = CreatePopupMenu().unwrap_or_default();
                    let label: Vec<u16> = "Quit Discord stand-in\0".encode_utf16().collect();
                    let _ = AppendMenuW(menu, MF_STRING, TRAY_QUIT, PCWSTR(label.as_ptr()));
                    let _ = SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_LEFTBUTTON,
                        pt.x,
                        pt.y,
                        Some(0),
                        hwnd,
                        None,
                    );
                    let _ = DestroyMenu(menu);
                    if cmd.0 as usize == TRAY_QUIT {
                        log_json("\"event\":\"tray-quit\"");
                        let _ = PostMessageW(Some(hwnd), WM_APP_QUIT, WPARAM(0), LPARAM(0));
                    }
                } else if event == WM_LBUTTONUP {
                    log_json("\"event\":\"tray-click\"");
                }
                LRESULT(0)
            }
            WM_TIMER => {
                with_app(|app| {
                    if app.hidden_to_tray || !IsWindowVisible(app.hwnd).as_bool() {
                        return;
                    }
                    if app.args.render_dcomp {
                        render(app);
                    } else {
                        let _ = InvalidateRect(Some(app.hwnd), None, false);
                    }
                });
                LRESULT(0)
            }
            WM_DESTROY => {
                with_app(|app| {
                    log_json(&format!("\"event\":\"destroy\",\"frames\":{}", app.frames));
                    remove_tray(app.hwnd);
                });
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn read_composition(hwnd: HWND, flag: u32) -> Option<String> {
    use windows::Win32::UI::Input::Ime::{
        GCS_COMPSTR, GCS_RESULTSTR, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext,
    };
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.0.is_null() {
            return None;
        }
        let which = if flag == 0x800 {
            GCS_RESULTSTR
        } else {
            GCS_COMPSTR
        };
        let len = ImmGetCompositionStringW(himc, which, None, 0);
        let mut out = None;
        if len > 0 {
            let mut buf = vec![0u8; len as usize];
            let got = ImmGetCompositionStringW(
                himc,
                which,
                Some(buf.as_mut_ptr() as *mut c_void),
                len as u32,
            );
            if got > 0 {
                buf.truncate(got as usize);
                let units: Vec<u16> = buf
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect();
                out = Some(String::from_utf16_lossy(&units));
            }
        }
        let _ = ImmReleaseContext(hwnd, himc);
        out
    }
}

pub fn run() {
    let mut args = Args::parse();
    RESIZE_BORDER.store(
        std::env::var_os("EXO_DISCORD_STANDIN_RESIZE_BORDER").is_some(),
        Ordering::Relaxed,
    );
    if args.log.is_none()
        && let Ok(path) = std::env::var("EXO_DISCORD_STANDIN_LOG")
        && !path.is_empty()
    {
        args.log = Some(PathBuf::from(path));
    }
    init_log(args.log.as_ref());
    if args.setup_quit {
        quit_other_instances(&args.class);
        return;
    }
    if args.audio_only {
        run_audio_only(&args);
        return;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if let Some(delay) = std::env::var("EXO_DISCORD_STANDIN_DELAY_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(delay.min(10_000)));
    }
    let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let class_u: Vec<u16> = args.class.encode_utf16().chain(Some(0)).collect();
    let title_u: Vec<u16> = args.title.encode_utf16().chain(Some(0)).collect();
    let wc = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinst.into(),
        lpszClassName: PCWSTR(class_u.as_ptr()),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        ..Default::default()
    };
    unsafe {
        let atom = RegisterClassW(&wc);
        if atom == 0 {
            log_json(&format!(
                "\"event\":\"register-failed\",\"err\":{}",
                windows::Win32::Foundation::GetLastError().0
            ));
            return;
        }
    }
    // Phoenix: WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_NOREDIRECTIONBITMAP (0x240100), and an
    // overlapped window with every frame style, so stripping the frame is observable. The GDI
    // variant has a redirection surface instead.
    let ex = if args.render_dcomp && !args.redirection {
        WINDOW_EX_STYLE(WS_EX_NOREDIRECTIONBITMAP) | WS_EX_APPWINDOW | WS_EX_WINDOWEDGE
    } else {
        WS_EX_APPWINDOW | WS_EX_WINDOWEDGE
    };
    // Shown only after the composition target has its first frame (Phoenix, and every
    // DirectComposition app, sets its content up before the window is ever visible).
    let mut style = WS_OVERLAPPEDWINDOW | WS_CLIPSIBLINGS;
    if args.maximized {
        style |= WS_MAXIMIZE;
    }
    let hwnd = unsafe {
        CreateWindowExW(
            ex,
            PCWSTR(class_u.as_ptr()),
            PCWSTR(title_u.as_ptr()),
            style,
            args.x,
            args.y,
            args.w,
            args.h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
    };
    let Ok(hwnd) = hwnd else {
        log_json(&format!("\"event\":\"create-failed\",\"err\":{}", unsafe {
            windows::Win32::Foundation::GetLastError().0
        }));
        return;
    };
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let title_h = (args.titlebar * dpi as f32 / 96.0).round();
    let mut app = App {
        hwnd,
        dpi,
        title_h,
        frames: 0,
        clicks: 0,
        typed: String::new(),
        ime: String::new(),
        busy: false,
        hidden_to_tray: false,
        started: Instant::now(),
        audio: None,
        tray_added: false,
        args,
    };
    if app.args.busy_on_start {
        app.audio = audio::SilentStream::start().ok();
        app.busy = app.audio.is_some();
    }
    let class_name = app.args.class.clone();
    let render_dcomp = app.args.render_dcomp;
    let hwnd_file = app.args.hwnd_file.clone();
    let state_file = app.args.state_file.clone();
    APP.with(|slot| *slot.borrow_mut() = Some(app));

    with_app(|app| {
        let mut rc = RECT::default();
        let (style_now, ex_now);
        unsafe {
            let _ = GetWindowRect(hwnd, &mut rc);
            style_now = GetWindowLongW(hwnd, GWL_STYLE);
            ex_now = GetWindowLongW(hwnd, GWL_EXSTYLE);
        }
        log_json(&format!(
            "\"event\":\"create\",\"hwnd\":{},\"class\":\"{}\",\"dcomp\":{},\"style\":{},\"ex\":{},\"rect\":[{},{},{},{}],\"dpi\":{},\"titleH\":{}",
            hwnd.0 as isize,
            class_name,
            render_dcomp,
            style_now,
            ex_now,
            rc.left,
            rc.top,
            rc.right,
            rc.bottom,
            app.dpi,
            app.title_h
        ));
        if let Some(p) = hwnd_file.clone() {
            let _ = std::fs::write(&p, format!("{}\n", hwnd.0 as isize));
        }
        add_tray(hwnd, app);
        if let Some(p) = state_file.clone() {
            let _ = std::fs::write(&p, format!("{{{}}}\n", state_json(app)));
        }
    });
    unsafe {
        with_app(|app| {
            if app.args.render_dcomp {
                render(app);
            }
        });
        if with_app(|app| app.args.start_minimized).unwrap_or(false) {
            log_json("\"event\":\"start-hidden\"");
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = UpdateWindow(hwnd);
        SetTimer(Some(hwnd), 1, 33, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    with_app(|app| {
        log_json(&format!(
            "\"event\":\"exit\",\"elapsedMs\":{},\"frames\":{}",
            app.started.elapsed().as_millis(),
            app.frames
        ));
        remove_tray(app.hwnd);
    });
}

/// A windowless helper: one silent WASAPI render session, alive while the process in --owner is.
/// The host's Core Audio probe sees this process in an ACTIVE session, the shape of a voice
/// call's audio child spawned after the guest's window was hosted.
/// Starts the windowless helper as this process's own child, after hosting: the case the
/// host's per-attach pid snapshot used to miss.
fn spawn_audio_child(idle: bool) {
    let Ok(exe) = std::env::current_exe() else {
        log_json("\"event\":\"audio-child-failed\",\"err\":\"no exe\"");
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--audio-only")
        .arg("--owner")
        .arg(std::process::id().to_string());
    if idle {
        cmd.env("EXO_DISCORD_STANDIN_IDLE_CHILD", "1");
    }
    if let Some(Some(log)) = with_app(|app| app.args.log.clone()) {
        let mut child_log = log.into_os_string();
        child_log.push(".child.log");
        cmd.arg("--log").arg(child_log);
    }
    match cmd.spawn() {
        Ok(child) => log_json(&format!("\"event\":\"audio-child\",\"pid\":{}", child.id())),
        Err(e) => log_json(&format!("\"event\":\"audio-child-failed\",\"err\":\"{e}\"")),
    }
}

fn run_audio_only(args: &Args) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let idle = std::env::var_os("EXO_DISCORD_STANDIN_IDLE_CHILD").is_some();
    let stream = (!idle).then(audio::SilentStream::start);
    log_json(&format!(
        "\"event\":\"audio-only\",\"started\":{},\"pid\":{}",
        stream.as_ref().is_some_and(Result::is_ok),
        std::process::id()
    ));
    let _stream = stream;
    let owner = args.owner;
    let started = Instant::now();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !idle && started.elapsed() >= std::time::Duration::from_secs(6)
            || (owner != 0 && !process_alive(owner))
        {
            break;
        }
    }
    log_json("\"event\":\"audio-only-exit\"");
}

fn quit_other_instances(class: &str) {
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::core::BOOL;
    struct Ctx {
        class: Vec<u16>,
        image: Option<String>,
        own: u32,
        asked: u32,
    }
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut Ctx) };
        let mut buf = [0u16; 256];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        if n <= 0 || buf[..n as usize] != ctx.class[..] {
            return BOOL(1);
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 || pid == ctx.own {
            return BOOL(1);
        }
        let same = match (&ctx.image, image_of(pid)) {
            (Some(own), Some(other)) => own.eq_ignore_ascii_case(&other),
            _ => false,
        };
        if same {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_QUIT, WPARAM(0), LPARAM(0));
            }
            ctx.asked += 1;
        }
        BOOL(1)
    }
    let own = unsafe { GetCurrentProcessId() };
    let mut ctx = Ctx {
        class: class.encode_utf16().collect(),
        image: image_of(own),
        own,
        asked: 0,
    };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    log_json(&format!("\"event\":\"setup-quit\",\"asked\":{}", ctx.asked));
}

fn image_of(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn process_alive(pid: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let alive = windows::Win32::System::Threading::GetExitCodeProcess(handle, &mut code)
            .is_ok()
            && code == 259;
        let _ = CloseHandle(handle);
        alive
    }
}

pub mod audio {
    //! A silent WASAPI render stream, so the host's Core Audio session probe sees this
    //! process in a call-like ACTIVE session (the stand-in's busy).

    use super::*;
    use windows::Win32::Media::Audio::{
        AUDCLNT_SHAREMODE_SHARED, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, eConsole, eRender,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

    pub struct SilentStream {
        stop: std::sync::Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    unsafe impl Send for SilentStream {}

    struct SendClient(IAudioClient);
    struct SendRender(IAudioRenderClient);
    unsafe impl Send for SendClient {}
    unsafe impl Send for SendRender {}
    impl SendClient {
        fn padding(&self) -> u32 {
            unsafe { self.0.GetCurrentPadding().unwrap_or(0) }
        }
        fn stop(&self) {
            unsafe {
                let _ = self.0.Stop();
            }
        }
    }
    impl SendRender {
        fn silence(&self, frames: u32) {
            unsafe {
                if let Ok(ptr) = self.0.GetBuffer(frames)
                    && !ptr.is_null()
                {
                    std::ptr::write_bytes(ptr, 0, frames as usize * 4);
                    let _ = self.0.ReleaseBuffer(frames, 0);
                }
            }
        }
    }

    impl SilentStream {
        pub fn start() -> Result<SilentStream, String> {
            unsafe {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                        .map_err(|e| format!("enumerator: {e}"))?;
                let device = enumerator
                    .GetDefaultAudioEndpoint(eRender, eConsole)
                    .map_err(|e| format!("endpoint: {e}"))?;
                let client: IAudioClient = device
                    .Activate::<IAudioClient>(CLSCTX_ALL, None)
                    .map_err(|e| format!("activate: {e}"))?;
                let format = client
                    .GetMixFormat()
                    .map_err(|e| format!("mix format: {e}"))?;
                let hr = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 200_0000, 0, format, None);
                if hr.is_err() {
                    return Err(format!("initialize: {hr:?}"));
                }
                let buffer_frames = client
                    .GetBufferSize()
                    .map_err(|e| format!("buffer size: {e}"))?;
                let render: IAudioRenderClient = client
                    .GetService()
                    .map_err(|e| format!("render client: {e}"))?;
                client.Start().map_err(|e| format!("start: {e}"))?;
                let stop = std::sync::Arc::new(AtomicBool::new(false));
                let stop2 = stop.clone();
                let client2 = SendClient(client.clone());
                let render2 = SendRender(render.clone());
                let thread = std::thread::Builder::new()
                    .name("standin-busy-audio".into())
                    .spawn(move || {
                        while !stop2.load(Ordering::Relaxed) {
                            let avail = buffer_frames.saturating_sub(client2.padding());
                            if avail > 0 {
                                render2.silence(avail);
                            }
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        }
                        client2.stop();
                    })
                    .map_err(|e| format!("spawn: {e}"))?;
                log_json(&format!(
                    "\"event\":\"busy-audio\",\"frames\":{buffer_frames}"
                ));
                Ok(SilentStream {
                    stop,
                    thread: Some(thread),
                })
            }
        }
    }

    impl Drop for SilentStream {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}
