#[allow(unused_imports)]
use exo_kit::PixelsExt;
use exo_kit::{
    ACHIEVEMENT_HOLD_SECS, ACHIEVEMENT_ICON, ACHIEVEMENT_POPUP_H, BG, CONTROL_GAP, MOTION_FAST,
    MOTION_STANDARD, NOTICE_SCREEN_MARGIN, NOTICE_W, OVERLAY_EXIT as EXIT,
    OVERLAY_SETTLE as SETTLE, RADIUS_SMALL_ART, Toast, fg_secondary, hairline, icon_trophy,
    motion_reduced, reduced_fade_transition, set_motion_reduced, set_text_scale,
};
use rune::{
    App, Availability, Cx, DisplayTarget, El, OverlayHandle, OverlaySpec, Pixels, Shadow,
    SpringPair, SurfaceFit, Transition, Tx, col, el,
};
use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const WINDOW_NAME: &str = "Exo achievement";
pub const MAX_VISIBLE: usize = 2;
pub const QUEUE_MAX: usize = 8;
const ICON_SOURCE_MAX: u32 = 256;
const ICON_DATA_MAX: usize = 1_400_000;

static HANDLE: OnceLock<OverlayHandle<OverlayState>> = OnceLock::new();

#[derive(Clone, Debug, Default, PartialEq)]
pub struct IconPixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Popup {
    pub name: String,
    pub game: String,
    pub percent: Option<f64>,
    pub icon: Option<IconPixels>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub reduce_motion: bool,
    pub text_scale: f32,
    pub in_clips: bool,
}

struct Shown {
    id: u64,
    popup: Popup,
    icon: Option<Pixels>,
    until: Instant,
}

#[derive(Debug, Default, PartialEq)]
pub struct Step {
    pub changed: bool,
    pub show: bool,
    pub hide: bool,
    pub rows: Option<usize>,
    pub wake: Option<Duration>,
}

pub struct OverlayState {
    shown: Vec<Shown>,
    waiting: VecDeque<Popup>,
    next_id: u64,
    rows: usize,
    shrink_at: Option<Instant>,
    hold: Duration,
    reduce_motion: bool,
    text_scale: f32,
    top_margin: f32,
    handle: Option<OverlayHandle<OverlayState>>,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self {
            shown: Vec::new(),
            waiting: VecDeque::new(),
            next_id: 1,
            rows: 0,
            shrink_at: None,
            hold: Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS),
            reduce_motion: false,
            text_scale: 1.0,
            top_margin: NOTICE_SCREEN_MARGIN,
            handle: None,
        }
    }
}

impl OverlayState {
    #[cfg(test)]
    pub fn visible(&self) -> usize {
        self.shown.len()
    }

    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    pub fn idle(&self) -> bool {
        self.shown.is_empty() && self.waiting.is_empty() && self.rows == 0
    }

    pub fn push(&mut self, popup: Popup, now: Instant) -> Step {
        if self.waiting.len() >= QUEUE_MAX {
            self.waiting.pop_front();
        }
        self.waiting.push_back(popup);
        self.step(now)
    }

    pub fn step(&mut self, now: Instant) -> Step {
        let was_empty = self.shown.is_empty();
        let before = self.shown.len();
        self.shown.retain(|s| s.until > now);
        let mut changed = self.shown.len() != before;
        while self.shown.len() < MAX_VISIBLE
            && let Some(popup) = self.waiting.pop_front()
        {
            let icon = popup.icon.as_ref().map(|i| {
                let pixels = Pixels::new();
                pixels.set(i.width, i.height, i.rgba.clone());
                pixels
            });
            self.shown.push(Shown {
                id: self.next_id,
                popup,
                icon,
                until: now + self.hold,
            });
            self.next_id += 1;
            changed = true;
        }
        let want = self.shown.len();
        let mut rows = None;
        if want > self.rows {
            self.rows = want;
            self.shrink_at = None;
            rows = Some(want);
        } else if want == self.rows || want == 0 {
            self.shrink_at = None;
        } else {
            match self.shrink_at {
                None => self.shrink_at = Some(now + SETTLE),
                Some(at) if at <= now => {
                    self.rows = want;
                    self.shrink_at = None;
                    rows = Some(want);
                }
                Some(_) => {}
            }
        }
        if want == 0 {
            self.rows = 0;
        }
        let next = self
            .shown
            .iter()
            .map(|s| s.until)
            .chain(self.shrink_at)
            .min();
        Step {
            changed,
            show: was_empty && want > 0,
            hide: !was_empty && want == 0,
            rows,
            wake: next.map(|at| at.saturating_duration_since(now)),
        }
    }
}

pub fn window_size(rows: usize, text_scale: f32) -> (f32, f32) {
    let rows = rows.clamp(1, MAX_VISIBLE) as f32;
    (
        NOTICE_W * text_scale,
        rows * ACHIEVEMENT_POPUP_H * text_scale + (rows - 1.0) * CONTROL_GAP,
    )
}

pub fn detail_line(popup: &Popup) -> String {
    let game = popup.game.trim();
    let share = popup
        .percent
        .filter(|p| p.is_finite() && *p > 0.0 && *p <= 100.0)
        .map(|p| {
            if p < 10.0 {
                format!("{p:.1}% of players")
            } else {
                format!("{p:.0}% of players")
            }
        });
    match (game.is_empty(), share) {
        (false, Some(share)) => format!("{game} · {share}"),
        (false, None) => game.to_string(),
        (true, Some(share)) => share,
        (true, None) => String::new(),
    }
}

pub fn icon_side(source: (u32, u32), text_scale: f32, display_scale: f32) -> f32 {
    let wanted = ACHIEVEMENT_ICON * text_scale;
    let native = source.0.min(source.1) as f32 / display_scale.max(0.5);
    wanted.min(native).max(1.0)
}

pub fn decode_icon(data_url: &str) -> Option<IconPixels> {
    if data_url.len() > ICON_DATA_MAX || !data_url.starts_with("data:image/") {
        return None;
    }
    let bytes = exo_rpc::base64::decode(data_url.split_once("base64,")?.1)?;
    let decoded = image::load_from_memory(&bytes).ok()?;
    let decoded = if decoded.width().max(decoded.height()) > ICON_SOURCE_MAX {
        decoded.thumbnail(ICON_SOURCE_MAX, ICON_SOURCE_MAX)
    } else {
        decoded
    };
    let rgba = decoded.to_rgba8();
    (rgba.width() > 0 && rgba.height() > 0).then(|| IconPixels {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

fn transition() -> Transition {
    if motion_reduced() {
        return reduced_fade_transition();
    }
    Transition::asymmetric(
        Transition::offset(0.0, -8.0).combined(Transition::opacity()),
        Transition::offset(0.0, -4.0).combined(Transition::opacity()),
    )
    .springs(SpringPair::new(MOTION_STANDARD, MOTION_FAST))
}

fn icon(shown: &Shown, text_scale: f32, display_scale: f32) -> El {
    let slot = ACHIEVEMENT_ICON * text_scale;
    let slot = el().size(slot, slot).center();
    match &shown.icon {
        Some(pixels) => {
            let side = icon_side(pixels.size(), text_scale, display_scale);
            slot.child(
                el().size(side, side)
                    .radius(RADIUS_SMALL_ART)
                    .clip_rounded(RADIUS_SMALL_ART)
                    .pixels_fit(pixels, SurfaceFit::Fill),
            )
        }
        None => slot
            .radius(RADIUS_SMALL_ART)
            .fill(BG)
            .box_shadow(Shadow {
                spread: 1.0,
                color: hairline(),
                inset: true,
                ..Shadow::default()
            })
            .child(icon_trophy(20.0, fg_secondary())),
    }
}

fn card(shown: &Shown, text_scale: f32, display_scale: f32) -> El {
    Toast::new(
        format!("achievement-{}", shown.id),
        shown.popup.name.clone(),
    )
    .alone()
    .icon(icon(shown, text_scale, display_scale))
    .note("Achievement unlocked")
    .body(detail_line(&shown.popup))
    .build()
    .w_full()
    .h(ACHIEVEMENT_POPUP_H * text_scale)
    .transition(transition())
}

pub fn view(s: &OverlayState, cx: &mut Cx<OverlayState>) -> El {
    let reduced = s.reduce_motion || cx.system_reduced_motion();
    cx.reduced_motion(reduced);
    set_motion_reduced(reduced);
    set_text_scale(s.text_scale);
    let display_scale = cx.env().scale;
    col()
        .key("achievement-stack")
        .w_full()
        .h_full()
        .gap(CONTROL_GAP)
        .motion(MOTION_STANDARD)
        .children(
            s.shown
                .iter()
                .map(|shown| card(shown, s.text_scale, display_scale)),
        )
}

fn carry_out(s: &mut OverlayState, step: Step, tx: &mut Tx) -> bool {
    if let Some(handle) = &s.handle {
        if let Some(rows) = step.rows {
            handle.resize(window_size(rows, s.text_scale));
        }
        if step.show {
            handle.show();
        }
        if step.hide {
            handle.fade_out(EXIT);
        }
    }
    if let Some(wake) = step.wake {
        tx.wake_after(wake);
    }
    step.changed
}

fn poll(s: &mut OverlayState, _clock: f64, tx: &mut Tx) -> bool {
    if s.idle() {
        return false;
    }
    let step = s.step(Instant::now());
    carry_out(s, step, tx)
}

pub fn spec() -> OverlaySpec<OverlayState> {
    crate::game_overlay::window(WINDOW_NAME, window_size(1, 1.0), view, NOTICE_SCREEN_MARGIN)
        .poll(poll)
        .animate_reveal()
}

pub fn install<S: 'static>(app: &mut App<S>) -> OverlayHandle<OverlayState> {
    let handle = app.overlay(spec(), OverlayState::default());
    let own = handle.clone();
    handle.update(move |s, _| s.handle = Some(own));
    let _ = HANDLE.set(handle.clone());
    handle
}

#[cfg(test)]
thread_local! {
    pub(crate) static PRESENT_ATTEMPTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

trait PopupCalls {
    fn show(&self);
    fn resize(&self, size: (f32, f32));
    fn fade_out(&self, duration: Duration);
    fn place(&self, margin: f32);
    fn wake_after(&self, wake: Duration);
}

trait PopupWindow {
    fn set_exclude_from_capture(&self, exclude: bool);
    fn set_display(&self, display: DisplayTarget);
    fn update(&self, f: impl FnOnce(&mut OverlayState, &dyn PopupCalls) -> bool + Send + 'static);
}

struct RunePopup {
    handle: OverlayHandle<OverlayState>,
}

struct RunePopupCalls<'a> {
    handle: &'a OverlayHandle<OverlayState>,
    tx: std::cell::RefCell<&'a mut Tx>,
}

impl PopupCalls for RunePopupCalls<'_> {
    fn show(&self) {
        self.handle.show();
    }
    fn resize(&self, size: (f32, f32)) {
        self.handle.resize(size);
    }
    fn fade_out(&self, duration: Duration) {
        self.handle.fade_out(duration);
    }
    fn place(&self, margin: f32) {
        self.handle.place(rune::ScreenEdge::Top, margin);
    }
    fn wake_after(&self, wake: Duration) {
        self.tx.borrow_mut().wake_after(wake);
    }
}

impl PopupWindow for RunePopup {
    fn set_exclude_from_capture(&self, exclude: bool) {
        self.handle.set_exclude_from_capture(exclude);
    }
    fn set_display(&self, display: DisplayTarget) {
        self.handle.set_display(display);
    }
    fn update(&self, f: impl FnOnce(&mut OverlayState, &dyn PopupCalls) -> bool + Send + 'static) {
        let handle = self.handle.clone();
        self.handle.update_if(move |s, tx| {
            let calls = RunePopupCalls {
                handle: &handle,
                tx: std::cell::RefCell::new(tx),
            };
            f(s, &calls)
        });
    }
}

pub(crate) fn popup_top_margin(
    plate: crate::fps_overlay::PlatePlacement,
    screen: Option<isize>,
) -> f32 {
    if plate.visible && plate.right && screen.is_some_and(|s| s != 0 && s == plate.screen) {
        plate.bottom + crate::fps_overlay::MARGIN
    } else {
        NOTICE_SCREEN_MARGIN
    }
}

pub fn present(popup: Popup, look: Look) -> bool {
    #[cfg(test)]
    PRESENT_ATTEMPTS.set(PRESENT_ATTEMPTS.get() + 1);
    let Some(handle) = HANDLE.get() else {
        return false;
    };
    if handle.availability() == Availability::Unavailable {
        return false;
    }
    send(handle, popup, look, None);
    true
}

fn send(handle: &OverlayHandle<OverlayState>, popup: Popup, look: Look, hold: Option<Duration>) {
    let (display, screen) = match foreground_display() {
        Some((display, screen)) => (Some(display), Some(screen)),
        None => (None, None),
    };
    send_on(
        &RunePopup {
            handle: handle.clone(),
        },
        popup,
        look,
        hold,
        display,
        screen,
        crate::fps_overlay::current_placement(),
    );
}

fn send_on(
    surface: &impl PopupWindow,
    popup: Popup,
    look: Look,
    hold: Option<Duration>,
    display: Option<DisplayTarget>,
    screen: Option<isize>,
    placement: crate::fps_overlay::PlatePlacement,
) {
    surface.set_exclude_from_capture(!look.in_clips);
    if let Some(display) = display {
        surface.set_display(display);
    }
    surface.update(move |s, calls| {
        let was_idle = s.idle();
        s.reduce_motion = look.reduce_motion;
        s.text_scale = look.text_scale;
        if let Some(hold) = hold {
            s.hold = hold;
        }
        let step = s.push(popup, Instant::now());
        if was_idle && !s.idle() {
            let margin = popup_top_margin(placement, screen);
            if margin != s.top_margin {
                s.top_margin = margin;
                calls.place(margin);
            }
        }
        if let Some(rows) = step.rows {
            calls.resize(window_size(rows, s.text_scale));
        }
        if step.show {
            calls.show();
        }
        if step.hide {
            calls.fade_out(EXIT);
        }
        if let Some(wake) = step.wake {
            calls.wake_after(wake);
        }
        step.changed
    });
}

#[cfg(windows)]
fn foreground_display() -> Option<(DisplayTarget, isize)> {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromWindow};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() {
        return None;
    }
    let monitor = unsafe { MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY) };
    (!monitor.is_invalid()).then_some((
        DisplayTarget::Native(rune::NativeDisplayId::Windows(monitor.0 as isize)),
        monitor.0 as isize,
    ))
}

#[cfg(not(windows))]
fn foreground_display() -> Option<(DisplayTarget, isize)> {
    None
}

#[cfg(all(windows, any(test, feature = "dev-preview")))]
pub mod probe {
    use super::*;
    use serde_json::{Value, json};
    use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessId, GetProcessTimes,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowDisplayAffinity, GetWindowLongPtrW,
        GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };
    use windows_core::BOOL;

    struct Own {
        all: Vec<isize>,
        overlay: Vec<isize>,
    }

    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let own = unsafe { &mut *(data.0 as *mut Own) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == unsafe { GetCurrentProcessId() } {
            own.all.push(hwnd.0 as isize);
            let mut title = [0u16; 64];
            let len = unsafe { GetWindowTextW(hwnd, &mut title) }.max(0) as usize;
            if String::from_utf16_lossy(&title[..len]) == WINDOW_NAME {
                own.overlay.push(hwnd.0 as isize);
            }
        }
        BOOL(1)
    }

    fn own_windows() -> Own {
        let mut own = Own {
            all: Vec::new(),
            overlay: Vec::new(),
        };
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut own as *mut Own as isize)) };
        own
    }

    fn cpu_ms() -> f64 {
        let (mut made, mut left, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let _ = unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut made,
                &mut left,
                &mut kernel,
                &mut user,
            )
        };
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        (ticks(kernel) + ticks(user)) as f64 / 10_000.0
    }

    fn describe(hwnd: isize) -> Value {
        let hwnd = HWND(hwnd as *mut _);
        let mut rect = RECT::default();
        let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
        let mut affinity = 0u32;
        let _ = unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..MONITORINFO::default()
        };
        let _ = unsafe {
            GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info)
        };
        json!({
            "exStyle": unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32,
            "visible": unsafe { IsWindowVisible(hwnd) }.as_bool(),
            "rect": [rect.left, rect.top, rect.right, rect.bottom],
            "displayAffinity": affinity,
            "dpi": unsafe { GetDpiForWindow(hwnd) },
            "work": [info.rcWork.left, info.rcWork.top, info.rcWork.right, info.rcWork.bottom],
            "monitor": [info.rcMonitor.left, info.rcMonitor.top, info.rcMonitor.right, info.rcMonitor.bottom],
        })
    }

    fn wait_for(limit: Duration, mut done: impl FnMut() -> bool) -> f64 {
        let start = Instant::now();
        while !done() && start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
        start.elapsed().as_secs_f64() * 1000.0
    }

    fn sample(name: &str) -> Popup {
        Popup {
            name: name.into(),
            game: "Overlay check".into(),
            percent: Some(3.2),
            icon: None,
        }
    }

    pub fn run(out: &str) {
        let spec = rune::AppSpec::new("Exo overlay check", (320.0, 200.0), || (), |_, _| el());
        let mut app = App::new(spec).args(Vec::<String>::new()).windowless();
        let handle = install(&mut app);
        let quit = app.handle();
        let out = out.to_string();
        if let Some(path) = std::env::var_os("EXO_OVERLAY_UNLOCKS") {
            let events: Vec<exo_rpc::AchievementUnlockedEvent> =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            std::thread::spawn(move || {
                let mut shell = crate::state::AppState::default();
                shell.chrome.window_focused = false;
                let start = Instant::now();
                for event in events {
                    shell.apply_host_event(exo_rpc::HostEvent::AchievementUnlocked(event));
                }
                let (tx, rx) = std::sync::mpsc::channel();
                handle.update(move |s, _| {
                    let cards = s
                        .shown
                        .iter()
                        .map(|row| {
                            json!({
                                "title":row.popup.name, "icon":row.icon.is_some(),
                                "hold":s.hold.as_secs_f64(),
                            })
                        })
                        .collect::<Vec<_>>();
                    let _ = tx.send(cards);
                });
                let cards = rx.recv_timeout(Duration::from_secs(12)).unwrap_or_default();
                let visible = || {
                    own_windows()
                        .overlay
                        .iter()
                        .any(|h| unsafe { IsWindowVisible(HWND(*h as *mut _)).as_bool() })
                };
                wait_for(Duration::from_secs(12), visible);
                let shown = own_windows().overlay.first().map(|h| describe(*h));
                wait_for(Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS + 8.0), || {
                    !visible()
                });
                let report = json!({"cards":cards,"shown":shown,"hidden":!visible(),
                    "elapsed":start.elapsed().as_secs_f64(),"hold":ACHIEVEMENT_HOLD_SECS});
                let _ = std::fs::write(out, report.to_string());
                quit.quit();
            });
            app.run();
            return;
        }
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            let look = Look {
                reduce_motion: false,
                text_scale: 1.0,
                in_clips: false,
            };
            let hold = Some(Duration::from_millis(2500));
            let idle_before = own_windows();
            let front_before = unsafe { GetForegroundWindow() }.0 as isize;
            let cpu_before = cpu_ms();
            send(&handle, sample("First check"), look.clone(), hold);
            let show_ms = wait_for(Duration::from_secs(8), || {
                own_windows()
                    .overlay
                    .iter()
                    .any(|h| unsafe { IsWindowVisible(HWND(*h as *mut _)) }.as_bool())
            });
            std::thread::sleep(Duration::from_millis(150));
            let one = own_windows();
            let one_row = one.overlay.first().map(|h| describe(*h));
            let surface = handle.surface_description();
            let capture = format!("{:?}", handle.capture_exclusion());
            send(&handle, sample("Second check"), look.clone(), hold);
            send(&handle, sample("Third check"), look.clone(), hold);
            std::thread::sleep(Duration::from_millis(250));
            let two = own_windows();
            let two_rows = two.overlay.first().map(|h| describe(*h));
            let front_shown = unsafe { GetForegroundWindow() }.0 as isize;
            let hide_ms = wait_for(Duration::from_secs(12), || own_windows().overlay.is_empty());
            std::thread::sleep(Duration::from_millis(200));
            let idle_after = own_windows();
            let cpu_after = cpu_ms();
            send(&handle, sample("Fourth check"), look.clone(), hold);
            let show_again_ms =
                wait_for(Duration::from_secs(8), || !own_windows().overlay.is_empty());
            wait_for(Duration::from_secs(12), || own_windows().overlay.is_empty());
            let idle_last = own_windows();
            let report = json!({
                "idleBefore": { "overlayWindows": idle_before.overlay.len(), "ownWindows": idle_before.all.len() },
                "shown": {
                    "overlayWindows": one.overlay.len(),
                    "ownWindows": one.all.len(),
                    "showMs": show_ms,
                    "showAgainMs": show_again_ms,
                    "oneRow": one_row,
                    "twoRows": two_rows,
                    "overlayWindowsWithTwo": two.overlay.len(),
                    "surface": surface,
                    "captureExclusion": capture,
                    "foregroundUnchanged": front_before == front_shown,
                },
                "idleAfter": {
                    "overlayWindows": idle_after.overlay.len(),
                    "ownWindows": idle_after.all.len(),
                    "surface": handle.surface_description(),
                    "goneAfterMs": hide_ms,
                    "ownWindowsAfterSecondRun": idle_last.all.len(),
                    "overlayWindowsAfterSecondRun": idle_last.overlay.len(),
                },
                "expected": {
                    "oneRowPoints": window_size(1, 1.0),
                    "twoRowsPoints": window_size(2, 1.0),
                    "marginPoints": NOTICE_SCREEN_MARGIN,
                },
                "cpuMsWholeRun": cpu_after - cpu_before,
            });
            let _ = std::fs::write(
                &out,
                serde_json::to_string_pretty(&report).unwrap_or_default(),
            );
            quit.quit();
        });
        app.run();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Align, OverlayInput, ScreenEdge};

    fn popup(name: &str) -> Popup {
        Popup {
            name: name.into(),
            game: "Hades II".into(),
            percent: Some(3.24),
            icon: None,
        }
    }

    #[test]
    fn nothing_exists_until_a_pop_up_is_due_and_nothing_is_left_after() {
        let t0 = Instant::now();
        let mut s = OverlayState::default();
        assert!(s.idle());
        assert_eq!(s.step(t0), Step::default(), "an idle step asks for nothing");
        let step = s.push(popup("First"), t0);
        assert!(step.show && !step.hide && step.changed);
        assert_eq!(step.rows, Some(1));
        assert_eq!(
            step.wake,
            Some(Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS))
        );
        let mid = s.step(t0 + Duration::from_secs(2));
        assert!(!mid.changed && !mid.show && !mid.hide && mid.rows.is_none());
        assert_eq!(
            mid.wake,
            Some(Duration::from_secs(3)),
            "one wake, at expiry"
        );
        let end = s.step(t0 + Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS));
        assert!(end.hide && end.changed && !end.show);
        assert_eq!(end.wake, None, "no timer outlives the pop-up");
        assert!(s.idle());
        assert_eq!(s.step(t0 + Duration::from_secs(60)), Step::default());
    }

    #[test]
    fn a_burst_shows_two_and_queues_the_rest_in_order() {
        let t0 = Instant::now();
        let mut s = OverlayState::default();
        for name in ["A", "B", "C", "D"] {
            s.push(popup(name), t0);
        }
        assert_eq!((s.visible(), s.waiting()), (2, 2));
        let names = |s: &OverlayState| -> Vec<String> {
            s.shown.iter().map(|x| x.popup.name.clone()).collect()
        };
        assert_eq!(names(&s), ["A", "B"]);
        let next = s.step(t0 + Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS));
        assert!(next.changed && !next.hide && !next.show);
        assert_eq!(names(&s), ["C", "D"]);
        assert_eq!(s.waiting(), 0);
        let end = s.step(t0 + Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS * 2.0));
        assert!(end.hide);
        assert!(s.idle());
    }

    #[test]
    fn the_queue_is_bounded_and_drops_the_oldest_waiting() {
        let t0 = Instant::now();
        let mut s = OverlayState::default();
        for i in 0..(MAX_VISIBLE + QUEUE_MAX + 5) {
            s.push(popup(&format!("n{i}")), t0);
        }
        assert_eq!(s.visible(), MAX_VISIBLE);
        assert_eq!(s.waiting(), QUEUE_MAX);
        assert_eq!(s.waiting.back().map(|p| p.name.as_str()), Some("n14"));
    }

    #[test]
    fn the_window_grows_at_once_and_shrinks_after_the_stack_settles() {
        let t0 = Instant::now();
        let mut s = OverlayState::default();
        assert_eq!(s.push(popup("A"), t0).rows, Some(1));
        let second = s.push(popup("B"), t0 + Duration::from_secs(2));
        assert_eq!(second.rows, Some(2));
        assert!(!second.show, "already on screen");
        let first_gone = s.step(t0 + Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS));
        assert_eq!((s.visible(), first_gone.rows), (1, None));
        assert_eq!(first_gone.wake, Some(SETTLE));
        let settled = s.step(t0 + Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS) + SETTLE);
        assert_eq!(settled.rows, Some(1));
    }

    #[test]
    fn the_window_is_exactly_the_stack() {
        assert_eq!(window_size(1, 1.0), (NOTICE_W, ACHIEVEMENT_POPUP_H));
        assert_eq!(
            window_size(2, 1.0),
            (NOTICE_W, ACHIEVEMENT_POPUP_H * 2.0 + CONTROL_GAP)
        );
        assert_eq!(window_size(9, 1.0), window_size(MAX_VISIBLE, 1.0));
        let (w, h) = window_size(1, 1.14);
        assert!(
            (w - NOTICE_W * 1.14).abs() < 0.01 && (h - ACHIEVEMENT_POPUP_H * 1.14).abs() < 0.01
        );
    }

    #[test]
    fn the_overlay_is_click_through_out_of_clips_and_gives_its_window_back() {
        let spec = spec();
        assert_eq!(spec.name, WINDOW_NAME);
        assert_eq!(spec.size, window_size(1, 1.0));
        assert!(!spec.interactive);
        assert_eq!(spec.options.input, OverlayInput::None);
        assert_eq!(spec.options.keys, rune::KeyPolicy::None);
        assert!(spec.options.exclude_from_capture);
        assert!(!spec.options.prewarm, "nothing is made before a pop-up");
        assert!(!spec.options.follow_pointer);
        assert_eq!(
            spec.options.placement, None,
            "edge placement keeps it in the work area"
        );
        assert_eq!((spec.edge, spec.align), (ScreenEdge::Top, Align::End));
        assert_eq!(spec.margin, NOTICE_SCREEN_MARGIN);
        assert_eq!(spec.inset, NOTICE_SCREEN_MARGIN);
    }

    #[test]
    fn an_icon_is_never_drawn_larger_than_its_pixels() {
        assert_eq!(icon_side((64, 64), 1.0, 1.0), ACHIEVEMENT_ICON);
        assert_eq!(icon_side((64, 64), 1.0, 1.5), ACHIEVEMENT_ICON);
        assert_eq!(icon_side((64, 64), 1.0, 2.0), 32.0);
        assert_eq!(icon_side((256, 256), 1.14, 3.0), ACHIEVEMENT_ICON * 1.14);
        assert_eq!(icon_side((32, 64), 1.0, 1.0), 32.0);
    }

    #[test]
    fn the_detail_line_shows_rarity_only_when_the_host_has_it() {
        let mut p = popup("x");
        assert_eq!(detail_line(&p), "Hades II · 3.2% of players");
        p.percent = Some(48.3);
        assert_eq!(detail_line(&p), "Hades II · 48% of players");
        p.percent = None;
        assert_eq!(detail_line(&p), "Hades II");
        p.percent = Some(f64::NAN);
        assert_eq!(detail_line(&p), "Hades II");
        p.game = "  ".into();
        p.percent = Some(0.6);
        assert_eq!(detail_line(&p), "0.6% of players");
    }

    #[test]
    fn only_a_small_inline_picture_decodes() {
        assert!(decode_icon("https://example.com/a.png").is_none());
        assert!(decode_icon("data:image/png;base64,AAAA").is_none());
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            400,
            200,
            image::Rgba([10, 20, 30, 255]),
        ))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("png");
        let url = format!("data:image/png;base64,{}", exo_rpc::base64::encode(&png));
        let icon = decode_icon(&url).expect("decodes");
        assert_eq!((icon.width, icon.height), (256, 128));
        assert_eq!(icon.rgba.len(), 256 * 128 * 4);
    }

    static BRIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    const SCREEN: (f32, f32) = (640.0, 240.0);

    fn over_a_game(s: &OverlayState, cx: &mut Cx<OverlayState>) -> El {
        let (w, h) = window_size(s.shown.len(), s.text_scale);
        let bright = BRIGHT.load(std::sync::atomic::Ordering::Relaxed);
        let mut game = el().size(SCREEN.0, SCREEN.1).fill(exo_kit::BG);
        if bright {
            let tiles = [0xffffff, 0xffcc00, 0x00d4ff, 0xff2d55, 0xf5f5f7, 0x00ff88];
            for (i, tile) in tiles.iter().cycle().take(16).enumerate() {
                game = game.child(
                    el().absolute((i % 8) as f32 * 80.0, (i / 8) as f32 * 120.0)
                        .size(80.0, 120.0)
                        .fill(exo_kit::hex(*tile, 1.0)),
                );
            }
        }
        game.child(
            el().absolute(SCREEN.0 - w - NOTICE_SCREEN_MARGIN, NOTICE_SCREEN_MARGIN)
                .size(w, h)
                .child(view(s, cx)),
        )
    }

    fn sample_icon() -> IconPixels {
        let mut rgba = Vec::with_capacity(64 * 64 * 4);
        for y in 0..64u32 {
            for x in 0..64u32 {
                let ring = ((x as i32 - 32).pow(2) + (y as i32 - 32).pow(2)) < 24 * 24;
                rgba.extend_from_slice(if ring {
                    &[236, 196, 92, 255]
                } else {
                    &[38, 44, 66, 255]
                });
            }
        }
        IconPixels {
            width: 64,
            height: 64,
            rgba,
        }
    }

    #[test]
    fn the_pop_up_reads_over_a_dark_and_a_bright_game() {
        use exo_kit::proof::{Proof, out_dir, settle};
        let mut proof = Proof::new();
        let dir = out_dir("exo-proof-overlay");
        for (bright, scale, file) in [
            (false, 1.0, "achievement-over-dark-100.png"),
            (false, 2.0, "achievement-over-dark-200.png"),
            (true, 1.0, "achievement-over-bright-100.png"),
            (true, 2.0, "achievement-over-bright-200.png"),
        ] {
            BRIGHT.store(bright, std::sync::atomic::Ordering::Relaxed);
            let mut s = OverlayState::default();
            let t0 = Instant::now();
            s.push(
                Popup {
                    name: "Death Dealer".into(),
                    game: "Hades II".into(),
                    percent: Some(3.24),
                    icon: Some(sample_icon()),
                },
                t0,
            );
            s.push(
                Popup {
                    name: "A very long achievement name that has to end in an ellipsis".into(),
                    game: "The Longest Game Title In The Whole Library, Definitive Edition".into(),
                    percent: None,
                    icon: None,
                },
                t0,
            );
            let mut rt = Proof::runtime(s, over_a_game, SCREEN, scale);
            settle(&mut rt);
            let px = (
                (SCREEN.0 * scale).round() as u32,
                (SCREEN.1 * scale).round() as u32,
            );
            proof.save(&mut rt, px, &dir.join(file));
            let stack = rt
                .elements()
                .into_iter()
                .find(|e| e.path.ends_with("achievement-stack"))
                .expect("stack");
            let (w, h) = window_size(2, 1.0);
            assert!(
                (stack.rect[2] - w).abs() < 0.5 && (stack.rect[3] - h).abs() < 0.5,
                "the stack fills its window exactly: {:?}",
                stack.rect
            );
            for e in rt.elements() {
                if e.text.as_deref().is_some_and(|t| !t.is_empty()) {
                    assert!(
                        e.rect[0] >= stack.rect[0]
                            && e.rect[0] + e.rect[2] <= stack.rect[0] + stack.rect[2] + 0.5
                            && e.rect[1] >= stack.rect[1]
                            && e.rect[1] + e.rect[3] <= stack.rect[1] + stack.rect[3] + 0.5,
                        "{:?} stays inside the window: {:?}",
                        e.text,
                        e.rect
                    );
                }
            }
            if scale != 1.0 {
                continue;
            }
            for c in proof.text_contrasts(&mut rt, px, 0.0) {
                assert!(
                    c.ratio >= c.needs,
                    "{file}: {:?} reads at {:.2}, needs {:.1}",
                    c.words,
                    c.ratio,
                    c.needs
                );
            }
        }
    }

    #[test]
    fn with_no_overlay_installed_the_caller_falls_back() {
        assert!(!present(
            popup("x"),
            Look {
                reduce_motion: false,
                text_scale: 1.0,
                in_clips: false
            }
        ));
    }

    #[derive(Default)]
    struct RecordingPopup {
        state: std::cell::RefCell<OverlayState>,
        places: std::cell::RefCell<Vec<f32>>,
    }

    impl RecordingPopup {
        fn margin(&self) -> f32 {
            self.state.borrow().top_margin
        }
    }

    impl PopupCalls for RecordingPopup {
        fn show(&self) {}
        fn resize(&self, _: (f32, f32)) {}
        fn fade_out(&self, _: Duration) {}
        fn place(&self, margin: f32) {
            self.places.borrow_mut().push(margin);
        }
        fn wake_after(&self, _: Duration) {}
    }

    impl PopupWindow for RecordingPopup {
        fn set_exclude_from_capture(&self, _: bool) {}
        fn set_display(&self, _: DisplayTarget) {}
        fn update(
            &self,
            f: impl FnOnce(&mut OverlayState, &dyn PopupCalls) -> bool + Send + 'static,
        ) {
            let mut state = self.state.borrow_mut();
            let _ = f(&mut state, self);
        }
    }

    fn empty_view(_: &(), _: &mut Cx<()>) -> El {
        el()
    }

    fn placed_margin(reading: crate::fps_overlay::Reading, screen: Option<isize>) -> f32 {
        let plate = crate::fps_overlay::RecordingWindow::new();
        crate::fps_overlay::present_on(plate.as_ref(), reading, 1.0);
        let placement = plate.placement();
        let target = RecordingPopup::default();
        send_on(
            &target,
            popup("A"),
            Look {
                reduce_motion: true,
                text_scale: 1.0,
                in_clips: true,
            },
            None,
            None,
            screen,
            placement,
        );
        target.margin()
    }

    #[test]
    fn popup_sits_below_the_monitor_only_when_it_is_at_top_right_on_the_same_screen() {
        let _rt = exo_kit::proof::Proof::runtime((), empty_view, (10.0, 10.0), 1.0);
        let right = placed_margin(
            crate::fps_overlay::Reading::for_test(Some(142), "right", 42, false),
            Some(42),
        );
        assert_eq!(
            right,
            crate::fps_overlay::MARGIN + 30.0 + crate::fps_overlay::MARGIN
        );
        for (position, reading) in [
            (
                "left",
                crate::fps_overlay::Reading::for_test(Some(142), "left", 42, false),
            ),
            (
                "middle",
                crate::fps_overlay::Reading::for_test(Some(142), "middle", 42, false),
            ),
            (
                "hidden fps",
                crate::fps_overlay::Reading::for_test(None, "right", 42, false),
            ),
            ("hidden screen", crate::fps_overlay::Reading::default()),
        ] {
            assert_eq!(
                placed_margin(reading, Some(42)),
                NOTICE_SCREEN_MARGIN,
                "{position}"
            );
        }
        assert_eq!(
            placed_margin(
                crate::fps_overlay::Reading::for_test(Some(142), "right", 42, false),
                Some(77)
            ),
            NOTICE_SCREEN_MARGIN
        );
        assert_eq!(
            placed_margin(
                crate::fps_overlay::Reading::for_test(Some(142), "right", 42, false),
                None
            ),
            NOTICE_SCREEN_MARGIN
        );
    }

    #[test]
    fn popup_offset_is_fixed_while_showing_and_readings_do_not_move_it() {
        let _rt = exo_kit::proof::Proof::runtime((), empty_view, (10.0, 10.0), 1.0);
        let plate = crate::fps_overlay::RecordingWindow::new();
        crate::fps_overlay::present_on(
            plate.as_ref(),
            crate::fps_overlay::Reading::for_test(Some(142), "right", 42, false),
            1.0,
        );
        let target = RecordingPopup::default();
        let look = Look {
            reduce_motion: true,
            text_scale: 1.0,
            in_clips: true,
        };
        send_on(
            &target,
            popup("A"),
            look.clone(),
            None,
            None,
            Some(42),
            plate.placement(),
        );
        assert_eq!(*target.places.borrow(), vec![46.0]);
        crate::fps_overlay::present_on(plate.as_ref(), crate::fps_overlay::Reading::default(), 1.0);
        crate::fps_overlay::present_on(
            plate.as_ref(),
            crate::fps_overlay::Reading::for_test(Some(100), "right", 77, false),
            1.0,
        );
        crate::fps_overlay::present_on(
            plate.as_ref(),
            crate::fps_overlay::Reading::for_test(Some(100), "left", 77, false),
            1.0,
        );
        assert_eq!(*target.places.borrow(), vec![46.0]);
        send_on(
            &target,
            popup("B"),
            look.clone(),
            None,
            None,
            Some(77),
            plate.placement(),
        );
        assert_eq!(*target.places.borrow(), vec![46.0]);
        assert_eq!(target.margin(), 46.0);
        let later = Instant::now() + Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS + 1.0);
        target.state.borrow_mut().step(later);
        assert!(target.state.borrow().idle());
        send_on(
            &target,
            popup("C"),
            look.clone(),
            None,
            None,
            Some(77),
            plate.placement(),
        );
        assert_eq!(*target.places.borrow(), vec![46.0, 20.0]);
        assert_eq!(target.margin(), 20.0);
        crate::fps_overlay::present_on(
            plate.as_ref(),
            crate::fps_overlay::Reading::for_test(Some(100), "left", 77, false),
            1.0,
        );
        assert_eq!(*target.places.borrow(), vec![46.0, 20.0]);
        let later = Instant::now() + Duration::from_secs_f64(ACHIEVEMENT_HOLD_SECS + 1.0);
        target.state.borrow_mut().step(later);
        assert!(target.state.borrow().idle());
        send_on(
            &target,
            popup("D"),
            look,
            None,
            None,
            Some(77),
            plate.placement(),
        );
        assert_eq!(*target.places.borrow(), vec![46.0, 20.0]);
    }
}
