use crate::plate_backdrop::Source;
use exo_kit::{hex, set_text_scale, type_control, type_tabular};
use rune::{Align, App, Cx, El, OverlayHandle, OverlaySpec, el, row, text};
use serde::Deserialize;
use std::sync::OnceLock;

pub(crate) const MARGIN: f32 = 8.0;
const TITLE: &str = "Exo overlay monitor";
const MARKS: usize = 12;
const MARK_W: f32 = 2.0;
const MARK_GAP: f32 = 3.0;
const MARK_H: [f32; 4] = [2.0, 6.0, 10.0, 14.0];
const TRACE_GAP: f32 = 8.0;
static HANDLE: OnceLock<RuneWindow> = OnceLock::new();

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reading {
    #[serde(default)]
    fps: Option<i32>,
    #[serde(default)]
    extra: Option<String>,
    screen: isize,
    position: String,
    in_clips: bool,
    #[serde(default)]
    trace: Option<String>,
    #[serde(default)]
    size: Option<String>,
}

impl Reading {
    fn marks(&self) -> impl Iterator<Item = usize> + '_ {
        let trace = self.trace.as_deref().unwrap_or_default().as_bytes();
        trace[trace.len().saturating_sub(MARKS)..]
            .iter()
            .map(|level| match level {
                b'1'..=b'3' => usize::from(level - b'0'),
                _ => 0,
            })
    }

    fn trace_width(&self, scale: f32) -> f32 {
        match self.marks().count() {
            0 => 0.0,
            n => (n as f32 * (MARK_W + MARK_GAP) - MARK_GAP + TRACE_GAP) * scale,
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        fps: Option<i32>,
        position: &str,
        screen: isize,
        in_clips: bool,
    ) -> Self {
        Self {
            fps,
            extra: None,
            screen,
            position: position.into(),
            in_clips,
            trace: None,
            size: None,
        }
    }

    /// The plate's size from Settings, on top of Exo's text size.
    fn size_scale(&self) -> f32 {
        match self.size.as_deref() {
            Some("small") => 0.8,
            Some("large") => 1.3,
            _ => 1.0,
        }
    }

    fn align(&self) -> Align {
        match self.position.as_str() {
            "left" => Align::Start,
            "middle" => Align::Center,
            _ => Align::End,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PlatePlacement {
    pub visible: bool,
    pub right: bool,
    pub screen: isize,
    pub bottom: f32,
}

fn placement_for(reading: &Reading, scale: f32) -> PlatePlacement {
    if reading.fps.is_some() && reading.screen != 0 {
        PlatePlacement {
            visible: true,
            right: reading.align() == Align::End,
            screen: reading.screen,
            bottom: MARGIN + (30.0 * scale).ceil(),
        }
    } else {
        PlatePlacement::default()
    }
}

pub(crate) fn current_placement() -> PlatePlacement {
    HANDLE.get().map(RuneWindow::placement).unwrap_or_default()
}

#[derive(Clone, Default)]
pub(crate) struct Plate {
    reading: Reading,
    words: String,
    size: (f32, f32),
    scale: f32,
    glass: bool,
    backdrop: Option<rune::Pixels>,
    solid: bool,
}

impl Plate {
    fn show_solid(&mut self) -> bool {
        !std::mem::replace(&mut self.solid, true)
    }

    fn behind(&mut self, region: crate::plate_backdrop::Region) -> bool {
        if !self.glass || self.words.is_empty() {
            return false;
        }
        match &self.backdrop {
            Some(pixels) => {
                let resized = pixels.size() != (region.width, region.height);
                pixels.set(region.width, region.height, region.rgba);
                resized
            }
            None => {
                self.backdrop = Some(rune::Pixels::from_rgba(
                    region.width,
                    region.height,
                    region.rgba,
                ));
                true
            }
        }
    }

    fn apply(&mut self, reading: Reading, scale: f32) -> bool {
        let Some(fps) = reading.fps else {
            *self = Self::default();
            return false;
        };
        if self.reading.fps == reading.fps
            && self.reading.extra == reading.extra
            && self.reading.trace == reading.trace
            && scale == self.scale
        {
            self.reading = reading;
            return false;
        }
        let extra = reading.extra.as_deref().unwrap_or_default();
        self.words = format!("{fps} FPS{extra}");
        set_text_scale(scale);
        let font = type_tabular(type_control());
        let measured = rune::text::advance(&self.words, font);
        let reserve = rune::text::advance("000 FPS", font) + rune::text::advance(extra, font);
        let width = (measured.max(reserve) + reading.trace_width(scale) + 24.0 * scale).ceil();
        let same_parts = self
            .reading
            .extra
            .as_deref()
            .unwrap_or_default()
            .matches('·')
            .count()
            == extra.matches('·').count()
            && self.reading.marks().count() == reading.marks().count();
        self.size = (
            if same_parts && scale == self.scale {
                self.size.0.max(width)
            } else {
                width
            },
            (30.0 * scale).ceil(),
        );
        self.scale = scale;
        self.reading = reading;
        true
    }
}

pub(crate) trait OverlayCalls {
    fn show(&self);
    fn hide(&self);
    fn set_align(&self, align: Align, inset: f32);
    fn set_display(&self, screen: isize);
    fn resize(&self, size: (f32, f32));
    fn set_exclude_from_capture(&self, exclude: bool);
    fn set_text_scale(&self, scale: f32);
}

pub(crate) trait OverlayWindow {
    fn update(&self, f: impl FnOnce(&mut Plate, &dyn OverlayCalls) -> bool + Send + 'static);
    fn set_placement(&self, placement: PlatePlacement);
    fn set_backdrop(&self, source: Option<(isize, Source)>);
}

struct RuneWindow {
    handle: OverlayHandle<Plate>,
    placement: std::sync::Mutex<PlatePlacement>,
    backdrop: std::sync::Mutex<Option<((isize, Source), crate::plate_backdrop::Reader)>>,
}

impl RuneWindow {
    fn placement(&self) -> PlatePlacement {
        *self
            .placement
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

struct RuneCalls<'a>(&'a OverlayHandle<Plate>);

impl OverlayCalls for RuneCalls<'_> {
    fn show(&self) {
        self.0.show();
    }
    fn hide(&self) {
        self.0.hide();
    }
    fn set_align(&self, align: Align, inset: f32) {
        self.0.set_align(align, inset);
    }
    fn set_display(&self, screen: isize) {
        #[cfg(windows)]
        self.0
            .set_display(rune::DisplayTarget::Native(rune::NativeDisplayId::Windows(
                screen,
            )));
        #[cfg(not(windows))]
        let _ = screen;
    }
    fn resize(&self, size: (f32, f32)) {
        self.0.resize(size);
    }
    fn set_exclude_from_capture(&self, exclude: bool) {
        self.0.set_exclude_from_capture(exclude);
    }
    fn set_text_scale(&self, scale: f32) {
        exo_kit::set_text_scale(scale);
    }
}

impl OverlayWindow for RuneWindow {
    fn update(&self, f: impl FnOnce(&mut Plate, &dyn OverlayCalls) -> bool + Send + 'static) {
        let handle = self.handle.clone();
        self.handle
            .update_if(move |plate, _| f(plate, &RuneCalls(&handle)));
    }
    fn set_placement(&self, placement: PlatePlacement) {
        *self
            .placement
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = placement;
    }
    fn set_backdrop(&self, source: Option<(isize, Source)>) {
        let mut reader = self
            .backdrop
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if reader.as_ref().map(|(on, _)| *on) == source {
            return;
        }
        *reader = None;
        let Some((screen, from)) = source else { return };
        let (handle, late) = (self.handle.clone(), self.handle.clone());
        *reader = crate::plate_backdrop::Reader::start(
            screen,
            from,
            TITLE,
            move |region| {
                handle.update_if(move |plate, _| plate.behind(region));
            },
            move || {
                late.update_if(|plate, _| plate.show_solid());
            },
        )
        .map(|reader| ((screen, from), reader));
        if reader.is_none() {
            self.handle.update_if(|plate, _| plate.show_solid());
        }
    }
}

fn view(s: &Plate, _: &mut Cx<Plate>) -> El {
    plate_view(s)
}

fn plate_view(s: &Plate) -> El {
    if s.words.is_empty() {
        return el();
    }
    set_text_scale(s.scale);
    let radius = s.size.1 * 0.5;
    let font = type_tabular(type_control());
    let plate = el()
        .key("fps-plate")
        .size(s.size.0, s.size.1)
        .center()
        .radius(radius);
    let line = |font| {
        let words = text(s.words.clone()).font(font).color(hex(0xffffff, 1.0));
        if s.reading.marks().next().is_none() {
            return words;
        }
        let marks = s.reading.marks().map(|level| {
            el().size(MARK_W * s.scale, MARK_H[level] * s.scale)
                .radius(MARK_W * s.scale * 0.5)
                .fill(hex(0xffffff, if level == 0 { 0.6 } else { 1.0 }))
        });
        row()
            .center_y()
            .gap(TRACE_GAP * s.scale)
            .child(
                row()
                    .key("fps-trace")
                    .center_y()
                    .gap(MARK_GAP * s.scale)
                    .children(marks),
            )
            .child(words)
    };
    let Some(behind) = s.backdrop.as_ref().filter(|_| exo_kit::glass::liquid()) else {
        if s.glass && !s.solid && exo_kit::glass::liquid() {
            return el();
        }
        return plate
            .fill(hex(0x000000, 1.0))
            .box_shadow(rune::Shadow {
                spread: 1.0,
                color: exo_kit::hairline_strong(),
                inset: true,
                ..rune::Shadow::default()
            })
            .child(line(font));
    };
    exo_kit::glass::begin_frame();
    let whole = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    plate
        .clip_rounded(radius)
        .child(
            whole()
                .key("fps-plate-behind")
                .pixels_fit(behind, rune::SurfaceFit::Stretch),
        )
        .child(exo_kit::glass::frame_capture())
        .child(exo_kit::glass::surface(
            whole().key("fps-plate-glass").radius(radius),
            false,
        ))
        .child(line(exo_kit::glass_label_style(font)))
}

fn spec() -> OverlaySpec<Plate> {
    let base = crate::game_overlay::window(TITLE, (96.0, 30.0), view, MARGIN);
    if exo_kit::glass::liquid() {
        base.compositor(rune::compose::StatelessCompositor::new(
            exo_kit::glass::compositor(),
        ))
    } else {
        base
    }
}

pub fn install<S: 'static>(app: &mut App<S>) {
    let _ = HANDLE.set(RuneWindow {
        handle: app.overlay(spec(), Plate::default()),
        placement: std::sync::Mutex::new(PlatePlacement::default()),
        backdrop: std::sync::Mutex::new(None),
    });
}

pub fn present(reading: Reading, scale: f32) {
    #[cfg(test)]
    if let Some(window) = TEST_WINDOW.with(|cell| cell.borrow().clone()) {
        present_on(window.as_ref(), reading, scale);
        return;
    }
    let Some(window) = HANDLE.get() else { return };
    present_on(window, reading, scale);
}

pub(crate) fn present_on<W: OverlayWindow + ?Sized>(window: &W, reading: Reading, scale: f32) {
    let scale = scale * reading.size_scale();
    window.set_placement(placement_for(&reading, scale));
    let glass = (reading.fps.is_some() && reading.screen != 0 && exo_kit::glass::liquid())
        .then_some((
            reading.screen,
            if reading.in_clips {
                Source::WindowUnder
            } else {
                Source::Screen
            },
        ));
    window.update(move |plate, calls| {
        let showing = plate.reading.fps.is_some();
        if reading.fps.is_none() || reading.screen == 0 {
            if showing {
                calls.hide();
                *plate = Plate::default();
            }
            return false;
        }
        if plate.reading.screen != reading.screen {
            calls.set_display(reading.screen);
        }
        if !showing || plate.reading.in_clips != reading.in_clips {
            calls.set_exclude_from_capture(!reading.in_clips);
        }
        if !showing || plate.reading.align() != reading.align() {
            calls.set_align(reading.align(), MARGIN);
        }
        if scale != plate.scale {
            calls.set_text_scale(scale);
        }
        let size = plate.size;
        let mut changed = plate.apply(reading, scale);
        if plate.size != size {
            calls.resize(plate.size);
        }
        plate.glass = glass.is_some();
        if !plate.glass && plate.backdrop.take().is_some() {
            changed = true;
        }
        if !showing {
            calls.show();
        }
        changed
    });
    window.set_backdrop(glass);
}

pub(crate) fn warn_reading(error: &serde_json::Error) {
    #[cfg(test)]
    READING_WARNINGS.with(|count| count.set(count.get() + 1));
    eprintln!("fps.reading ignored: {error}");
}

#[cfg(test)]
thread_local! {
    static READING_WARNINGS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_reading_warnings() {
    READING_WARNINGS.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn reading_warnings() -> usize {
    READING_WARNINGS.with(|count| count.get())
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Call {
    Show,
    Hide,
    SetAlign(Align, f32),
    SetDisplay(isize),
    Resize((f32, f32)),
    SetExcludeFromCapture(bool),
    SetTextScale(f32),
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct RecordingWindow {
    plate: std::cell::RefCell<Plate>,
    calls: std::cell::RefCell<Vec<Call>>,
    placement: std::cell::Cell<PlatePlacement>,
    backdrop: std::cell::Cell<Option<(isize, Source)>>,
}

#[cfg(test)]
impl RecordingWindow {
    pub(crate) fn new() -> std::rc::Rc<Self> {
        std::rc::Rc::new(Self::default())
    }

    fn record(&self, call: Call) {
        self.calls.borrow_mut().push(call);
    }

    pub(crate) fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    pub(crate) fn clear(&self) {
        self.calls.borrow_mut().clear();
    }

    pub(crate) fn words(&self) -> String {
        self.plate.borrow().words.clone()
    }

    pub(crate) fn plate(&self) -> Plate {
        self.plate.borrow().clone()
    }

    pub(crate) fn showing(&self) -> bool {
        self.plate.borrow().reading.fps.is_some()
    }

    pub(crate) fn placement(&self) -> PlatePlacement {
        self.placement.get()
    }

    pub(crate) fn backdrop(&self) -> Option<(isize, Source)> {
        self.backdrop.get()
    }
}

#[cfg(test)]
impl OverlayCalls for RecordingWindow {
    fn show(&self) {
        self.record(Call::Show);
    }
    fn hide(&self) {
        self.record(Call::Hide);
    }
    fn set_align(&self, align: Align, inset: f32) {
        self.record(Call::SetAlign(align, inset));
    }
    fn set_display(&self, screen: isize) {
        self.record(Call::SetDisplay(screen));
    }
    fn resize(&self, size: (f32, f32)) {
        self.record(Call::Resize(size));
    }
    fn set_exclude_from_capture(&self, exclude: bool) {
        self.record(Call::SetExcludeFromCapture(exclude));
    }
    fn set_text_scale(&self, scale: f32) {
        self.record(Call::SetTextScale(scale));
        exo_kit::set_text_scale(scale);
    }
}

#[cfg(test)]
impl OverlayWindow for RecordingWindow {
    fn update(&self, f: impl FnOnce(&mut Plate, &dyn OverlayCalls) -> bool + Send + 'static) {
        let mut plate = self.plate.borrow_mut();
        let _ = f(&mut plate, self);
    }
    fn set_placement(&self, placement: PlatePlacement) {
        self.placement.set(placement);
    }
    fn set_backdrop(&self, source: Option<(isize, Source)>) {
        self.backdrop.set(source);
    }
}

#[cfg(test)]
thread_local! {
    static TEST_WINDOW: std::cell::RefCell<Option<std::rc::Rc<RecordingWindow>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn with_test_window<R>(
    window: &std::rc::Rc<RecordingWindow>,
    f: impl FnOnce() -> R,
) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_WINDOW.with(|cell| {
                cell.borrow_mut().take();
            });
        }
    }
    TEST_WINDOW.with(|cell| {
        *cell.borrow_mut() = Some(window.clone());
    });
    let _reset = Reset;
    f()
}

#[cfg(all(windows, any(test, feature = "dev-preview")))]
pub mod probe {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{FILETIME, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect, IsWindowVisible};
    use windows::core::{HSTRING, PCWSTR};

    fn cpu_ms() -> f64 {
        let mut times = [FILETIME::default(); 4];
        let [made, left, kernel, user] = &mut times;
        let _ = unsafe { GetProcessTimes(GetCurrentProcess(), made, left, kernel, user) };
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        (ticks(times[2]) + ticks(times[3])) as f64 / 10_000.0
    }

    fn window() -> ([i32; 4], bool) {
        let Ok(found) = (unsafe { FindWindowW(PCWSTR::null(), &HSTRING::from(TITLE)) }) else {
            return ([0; 4], false);
        };
        let mut rect = RECT::default();
        let _ = unsafe { GetWindowRect(found, &mut rect) };
        (
            [rect.left, rect.top, rect.right, rect.bottom],
            unsafe { IsWindowVisible(found) }.as_bool(),
        )
    }

    fn glass(out: String) -> (bool, (u32, u32), u32, u32) {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(plate) = HANDLE.get() {
            plate.handle.update(move |plate, _| {
                if let Some((w, h, rgba)) = plate.backdrop.as_ref().and_then(rune::Pixels::to_rgba)
                {
                    let _ = image::save_buffer(
                        format!("{out}.behind.png"),
                        &rgba,
                        w,
                        h,
                        image::ColorType::Rgba8,
                    );
                }
                let _ = tx.send((
                    plate.backdrop.is_some(),
                    plate
                        .backdrop
                        .as_ref()
                        .map(rune::Pixels::size)
                        .unwrap_or_default(),
                    exo_kit::glass::glass_draws_last_frame(),
                    exo_kit::glass::fallback_draws_last_frame(),
                ));
            });
        }
        rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default()
    }

    pub fn run(out: &str) {
        let spec = rune::AppSpec::new("Exo overlay check", (320.0, 200.0), || (), |_, _| el());
        let mut app = App::new(spec).args(Vec::<String>::new()).windowless();
        install(&mut app);
        let quit = app.handle();
        let out = out.to_string();
        std::thread::spawn(move || {
            let screen = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }
                .0 as isize;
            let reading = |fps: i32, in_clips: bool| Reading {
                fps: Some(fps),
                extra: Some(" · 7.0 MS".into()),
                screen,
                position: "right".into(),
                in_clips,
                trace: Some("000100200030".into()),
                size: None,
            };
            let start = Instant::now();
            let mut fps = 140;
            while start.elapsed() < Duration::from_secs(3) {
                present(reading(fps, false), 1.0);
                fps += 1;
                std::thread::sleep(Duration::from_millis(250));
            }
            let (rect, visible) = window();
            let (behind, size, drawn, fallback) = glass(out.clone());
            let seen = std::env::var_os("EXO_OVERLAY_PLATE_SEEN").is_some();
            if seen && let Some(plate) = HANDLE.get() {
                plate.handle.set_exclude_from_capture(false);
            }
            let _ = std::fs::write(
                &out,
                serde_json::json!({
                    "rect": rect, "visible": visible, "behind": behind,
                    "behindSize": [size.0, size.1], "glassDraws": drawn, "fallbackDraws": fallback,
                })
                .to_string(),
            );
            let before = cpu_ms();
            std::thread::sleep(Duration::from_secs(if seen { 4 } else { 0 }));
            let busy = cpu_ms() - before;
            present(
                Reading {
                    fps: None,
                    extra: None,
                    screen,
                    position: "right".into(),
                    in_clips: false,
                    trace: None,
                    size: None,
                },
                1.0,
            );
            std::thread::sleep(Duration::from_millis(400));
            let (_, still) = window();
            let _ = std::fs::write(
                format!("{out}.after"),
                serde_json::json!({ "visibleAfterHide": still, "cpuMsWhileRepainting": busy })
                    .to_string(),
            );
            quit.quit();
        });
        app.run();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use exo_kit::proof::{Proof, out_dir, settle};
    use tear_pbt::prelude::*;

    const SCREEN: (f32, f32) = (1280.0, 180.0);
    const EXTRAS: [&str; 9] = [
        "118 LOW",
        "7.0 MS",
        "61% GPU",
        "71°C",
        "34% CPU",
        "6.1 VRAM",
        "18.2 RAM",
        "82% MOUSE",
        "2:32 PM",
    ];

    fn empty_view(_: &(), _: &mut Cx<()>) -> El {
        el()
    }

    fn text_guard() -> rune::Runtime<()> {
        Proof::runtime((), empty_view, (10.0, 10.0), 1.0)
    }

    fn sample(position: &str, fps: i32, mask: usize) -> Reading {
        let extra = EXTRAS
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .map(|(_, word)| format!(" · {word}"))
            .collect::<String>();
        Reading {
            fps: Some(fps),
            position: position.into(),
            screen: 42,
            in_clips: false,
            extra: (!extra.is_empty()).then_some(extra),
            trace: None,
            size: None,
        }
    }

    fn resize_size(calls: &[Call]) -> (f32, f32) {
        calls
            .iter()
            .find_map(|call| match call {
                Call::Resize(size) => Some(*size),
                _ => None,
            })
            .expect("plate resized")
    }

    #[test]
    fn position_left_middle_right_sets_start_center_end_at_eight() {
        let _text = text_guard();
        for (position, align) in [
            ("left", Align::Start),
            ("middle", Align::Center),
            ("right", Align::End),
        ] {
            let window = RecordingWindow::new();
            present_on(window.as_ref(), sample(position, 142, 0), 1.0);
            let calls = window.calls();
            assert!(
                calls.contains(&Call::SetAlign(align, MARGIN)),
                "{position}: {calls:?}"
            );
        }
    }

    #[test]
    fn first_reading_sets_display_resize_and_show_in_order_and_screen_change_displays_again() {
        let _text = text_guard();
        let window = RecordingWindow::new();
        let mut reading = sample("right", 142, 0);
        reading.screen = 42;
        present_on(window.as_ref(), reading.clone(), 1.0);
        let calls = window.calls();
        let display = calls
            .iter()
            .position(|call| *call == Call::SetDisplay(42))
            .expect("set_display");
        let resize = calls
            .iter()
            .position(|call| matches!(call, Call::Resize(_)))
            .expect("resize");
        let show = calls
            .iter()
            .position(|call| *call == Call::Show)
            .expect("show");
        assert!(display < resize, "{calls:?}");
        assert!(resize < show, "{calls:?}");
        assert_eq!(resize_size(&calls).1, 30.0);
        assert!(calls.contains(&Call::SetTextScale(1.0)));
        window.clear();
        reading.screen = 43;
        present_on(window.as_ref(), reading.clone(), 1.0);
        assert_eq!(window.calls(), vec![Call::SetDisplay(43)]);
        window.clear();
        present_on(window.as_ref(), reading, 1.0);
        assert!(window.calls().is_empty());
    }

    #[test]
    fn no_fps_none_or_zero_screen_hides_and_only_once_while_showing() {
        let _text = text_guard();
        let window = RecordingWindow::new();
        present_on(window.as_ref(), sample("right", 142, 0), 1.0);
        window.clear();
        present_on(
            window.as_ref(),
            Reading::for_test(None, "right", 42, false),
            1.0,
        );
        assert_eq!(window.calls(), vec![Call::Hide]);
        window.clear();
        present_on(
            window.as_ref(),
            Reading::for_test(None, "right", 42, false),
            1.0,
        );
        assert!(window.calls().is_empty());
        present_on(window.as_ref(), sample("right", 142, 0), 1.0);
        window.clear();
        let mut zero = sample("right", 142, 0);
        zero.screen = 0;
        present_on(window.as_ref(), zero, 1.0);
        assert_eq!(window.calls(), vec![Call::Hide]);
    }

    #[test]
    fn in_clips_flip_excludes_and_includes_capture() {
        let _text = text_guard();
        let window = RecordingWindow::new();
        let mut reading = sample("right", 142, 0);
        reading.in_clips = false;
        present_on(window.as_ref(), reading.clone(), 1.0);
        assert!(window.calls().contains(&Call::SetExcludeFromCapture(true)));
        window.clear();
        reading.in_clips = true;
        present_on(window.as_ref(), reading.clone(), 1.0);
        assert_eq!(window.calls(), vec![Call::SetExcludeFromCapture(false)]);
        window.clear();
        present_on(window.as_ref(), reading, 1.0);
        assert!(window.calls().is_empty());
    }

    #[test]
    fn text_scale_grows_the_plate_and_keeps_the_eight_pixel_margin() {
        let _text = text_guard();
        let one = RecordingWindow::new();
        present_on(one.as_ref(), sample("right", 142, 7), 1.0);
        let calls_one = one.calls();
        let size_one = resize_size(&calls_one);
        assert!(calls_one.contains(&Call::SetAlign(Align::End, MARGIN)));
        let big = RecordingWindow::new();
        present_on(big.as_ref(), sample("right", 142, 7), 1.5);
        let calls_big = big.calls();
        let size_big = resize_size(&calls_big);
        assert!(size_big.0 > size_one.0);
        assert!(size_big.1 > size_one.1);
        assert!(calls_big.contains(&Call::SetAlign(Align::End, MARGIN)));
        assert!(calls_big.contains(&Call::SetTextScale(1.5)));
    }

    #[test]
    fn the_size_setting_scales_the_plate_with_the_text_size() {
        let _text = text_guard();
        let size_for = |size: Option<&str>, text: f32| {
            let window = RecordingWindow::new();
            let mut reading = sample("right", 142, 7);
            reading.size = size.map(str::to_string);
            present_on(window.as_ref(), reading, text);
            let calls = window.calls();
            assert!(calls.contains(&Call::SetAlign(Align::End, MARGIN)));
            resize_size(&calls)
        };
        let regular = size_for(None, 1.0);
        let small = size_for(Some("small"), 1.0);
        let large = size_for(Some("large"), 1.0);
        assert!(
            small.1 < regular.1 && regular.1 < large.1,
            "{small:?} {regular:?} {large:?}"
        );
        assert!(small.0 < regular.0 && regular.0 < large.0);
        assert_eq!(size_for(Some("regular"), 1.0), regular);
        assert!(
            size_for(Some("large"), 1.14).1 > large.1,
            "the text size still counts"
        );
    }

    #[test]
    fn unchanged_reading_makes_no_window_calls() {
        let _text = text_guard();
        let window = RecordingWindow::new();
        let reading = sample("right", 142, 3);
        present_on(window.as_ref(), reading.clone(), 1.0);
        window.clear();
        present_on(window.as_ref(), reading, 1.0);
        assert!(window.calls().is_empty());
    }

    #[test]
    fn position_and_item_changes_reach_the_window_on_the_next_reading() {
        let _text = text_guard();
        let window = RecordingWindow::new();
        let mut reading = sample("right", 142, 0);
        present_on(window.as_ref(), reading.clone(), 1.0);
        assert_eq!(window.words(), "142 FPS");
        window.clear();
        reading.position = "left".into();
        reading.extra = Some(" · 118 LOW".into());
        present_on(window.as_ref(), reading.clone(), 1.0);
        let calls = window.calls();
        assert!(
            calls.contains(&Call::SetAlign(Align::Start, MARGIN)),
            "{calls:?}"
        );
        assert!(calls.iter().any(|call| matches!(call, Call::Resize(_))));
        assert_eq!(window.words(), "142 FPS · 118 LOW");
        window.clear();
        reading.position = "middle".into();
        present_on(window.as_ref(), reading, 1.0);
        assert_eq!(window.calls(), vec![Call::SetAlign(Align::Center, MARGIN)]);
    }

    #[test]
    fn window_is_not_created_or_shown_before_the_first_visible_reading() {
        let _text = text_guard();
        let window = RecordingWindow::new();
        assert!(window.calls().is_empty());
        assert!(!window.showing());
        assert!(window.words().is_empty());
        present_on(window.as_ref(), Reading::default(), 1.0);
        assert!(window.calls().is_empty());
        present_on(
            window.as_ref(),
            Reading::for_test(Some(142), "right", 0, false),
            1.0,
        );
        assert!(window.calls().is_empty());
        present_on(window.as_ref(), sample("right", 142, 0), 1.0);
        assert_eq!(
            window.calls().iter().filter(|c| **c == Call::Show).count(),
            1
        );
        assert!(window.showing());
        window.clear();
        present_on(window.as_ref(), sample("right", 143, 0), 1.0);
        assert!(!window.calls().contains(&Call::Show));
    }

    #[test]
    fn host_fixture_reading_reaches_the_plate_through_the_real_event_handler() {
        let fixture = include_str!("../../../../ExoLauncher.Tests/Fixtures/fps-reading.json");
        let parsed: serde_json::Value = serde_json::from_str(fixture).expect("fixture json");
        assert_eq!(parsed["event"], "fps.reading");
        let window = RecordingWindow::new();
        let mut rt = Proof::runtime(
            crate::state::AppState::with_demo_games(),
            crate::shell::view,
            (1280.0, 800.0),
            1.0,
        );
        with_test_window(&window, || {
            rt.update(|s, _| {
                s.apply_host_event(exo_rpc::HostEvent::Raw {
                    event: parsed["event"].as_str().unwrap().into(),
                    data: parsed["data"].clone(),
                });
            });
        });
        assert_eq!(window.words(), "100 FPS · 95 LOW · 10.0 MS");
        let mut plate_rt = Proof::runtime(window.plate(), view, (400.0, 60.0), 1.0);
        plate_rt.frame(0.0);
        let rendered = plate_rt
            .elements()
            .into_iter()
            .find_map(|element| element.text)
            .expect("plate text");
        assert_eq!(rendered, "100 FPS · 95 LOW · 10.0 MS");
        let minimal: Reading =
            serde_json::from_str(r#"{"fps":142,"screen":42,"position":"right","inClips":false}"#)
                .expect("optional fields");
        assert!(minimal.extra.is_none());
    }

    #[test]
    fn unreadable_reading_warns_once_until_a_reading_parses_again() {
        let fixture = include_str!("../../../../ExoLauncher.Tests/Fixtures/fps-reading.json");
        let parsed: serde_json::Value = serde_json::from_str(fixture).expect("fixture json");
        reset_reading_warnings();
        let window = RecordingWindow::new();
        let mut state = crate::state::AppState::with_demo_games();
        let bad = serde_json::json!({"fps":"nope","screen":42,"position":"right","inClips":false});
        for _ in 0..2 {
            state.apply_host_event(exo_rpc::HostEvent::Raw {
                event: "fps.reading".into(),
                data: bad.clone(),
            });
        }
        assert_eq!(reading_warnings(), 1);
        with_test_window(&window, || {
            state.apply_host_event(exo_rpc::HostEvent::Raw {
                event: "fps.reading".into(),
                data: parsed["data"].clone(),
            });
        });
        assert_eq!(window.words(), "100 FPS · 95 LOW · 10.0 MS");
        state.apply_host_event(exo_rpc::HostEvent::Raw {
            event: "fps.reading".into(),
            data: bad,
        });
        assert_eq!(reading_warnings(), 2);
    }

    #[test]
    fn plate_paints_one_solid_black_pill_with_no_edge() {
        let mut rt = Proof::runtime(Plate::default(), view, SCREEN, 1.0);
        rt.update(|s, _| {
            s.apply(sample("right", 142, 7), 1.0);
        });
        rt.frame(0.0);
        let elements = rt.elements();
        let filled = elements
            .iter()
            .filter(|element| element.effective_fill.is_some())
            .collect::<Vec<_>>();
        assert_eq!(filled.len(), 1);
        assert_eq!(filled[0].key.as_deref(), Some("fps-plate"));
        let fill = filled[0].effective_fill.expect("black fill");
        assert_eq!((fill.r, fill.g, fill.b, fill.a), (0.0, 0.0, 0.0, 1.0));
        assert!(
            elements
                .iter()
                .all(|element| element.border_color.is_none())
        );
    }

    fn traced(trace: &str) -> Reading {
        Reading {
            trace: Some(trace.into()),
            ..sample("right", 142, 0)
        }
    }

    fn marks(rt: &rune::Runtime<Plate>) -> Vec<[f32; 4]> {
        rt.elements()
            .into_iter()
            .filter(|e| e.effective_fill.is_some() && e.key.as_deref() != Some("fps-plate"))
            .map(|e| e.rect)
            .collect()
    }

    #[test]
    fn a_trace_is_twelve_marks_before_the_words_and_a_longer_frame_stands_taller() {
        let mut rt = Proof::runtime(Plate::default(), view, SCREEN, 1.0);
        rt.update(|s, _| {
            s.apply(sample("right", 142, 0), 1.0);
        });
        rt.frame(0.5);
        let plain = rt.state.size.0;
        assert!(rt.presented("fps-trace").is_none() && marks(&rt).is_empty());
        rt.update(|s, _| {
            assert!(s.apply(traced("000100200030"), 1.0));
        });
        rt.frame(0.5);
        let plate = rt.presented("fps-plate").unwrap().0;
        let wide = rt.state.size.0;
        assert_eq!(wide - plain, 12.0 * 2.0 + 11.0 * 3.0 + 8.0);
        let drawn = marks(&rt);
        assert_eq!(
            drawn.iter().map(|m| m[3]).collect::<Vec<_>>(),
            [2.0, 2.0, 2.0, 6.0, 2.0, 2.0, 10.0, 2.0, 2.0, 2.0, 14.0, 2.0]
        );
        let middle = plate[1] + plate[3] / 2.0;
        let words = rt
            .elements()
            .into_iter()
            .find(|e| e.text.is_some())
            .expect("words")
            .rect;
        for (i, mark) in drawn.iter().enumerate() {
            assert_eq!(mark[2], 2.0);
            assert!((mark[1] + mark[3] / 2.0 - middle).abs() < 0.01, "{mark:?}");
            assert!(mark[0] + mark[2] <= words[0] - 8.0 + 0.01, "{mark:?}");
            if i > 0 {
                assert_eq!(mark[0] - drawn[i - 1][0], 5.0);
            }
        }
        assert!((drawn[11][0] + 2.0 + 8.0 - words[0]).abs() < 0.01);
        assert!(words[0] + words[2] - drawn[0][0] <= wide - 24.0 + 0.01);
        rt.update(|s, _| {
            assert!(
                !s.apply(traced("000100200030"), 1.0),
                "same marks, no layout"
            );
            assert!(s.apply(traced("001002000300"), 1.0));
        });
        rt.frame(0.5);
        assert_eq!(rt.state.size.0, wide);
        rt.update(|s, _| {
            assert!(s.apply(sample("right", 142, 0), 1.0));
        });
        rt.frame(0.5);
        assert_eq!(rt.state.size.0, plain);
        assert!(marks(&rt).is_empty());
    }

    #[test]
    fn a_trace_the_host_never_sends_draws_flat_marks_not_a_broken_plate() {
        let odd: Reading = serde_json::from_str(
            r#"{"fps":142,"screen":42,"position":"right","inClips":false,"trace":"9x-10000000000000003"}"#,
        )
        .expect("reading");
        assert_eq!(
            odd.marks().collect::<Vec<_>>(),
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3]
        );
        let mut rt = Proof::runtime(Plate::default(), view, SCREEN, 2.0);
        rt.update(|s, _| {
            s.apply(odd, 1.0);
        });
        rt.frame(0.0);
        assert_eq!(marks(&rt).len(), 12);
    }

    #[test]
    fn real_plate_shows_only_the_selected_readings_in_order() {
        let mut rt = Proof::runtime(Plate::default(), view, SCREEN, 1.0);
        for mask in 0usize..512 {
            let input = sample("right", 142, mask);
            rt.update(|s, _| {
                s.apply(input, 1.0);
            });
            rt.frame(0.5);
            let elements = rt.elements();
            let text = elements
                .iter()
                .find_map(|e| e.text.as_deref())
                .expect("monitor line");
            let words = text.split(" · ").collect::<Vec<_>>();
            assert_eq!(words[0], "142 FPS");
            assert_eq!(words.len(), 1 + mask.count_ones() as usize);
            for (i, item) in EXTRAS.iter().enumerate() {
                assert_eq!(words.contains(item), mask & (1 << i) != 0);
            }
            if mask == 7 {
                assert_eq!(text, "142 FPS · 118 LOW · 7.0 MS · 61% GPU");
            }
        }
    }

    #[tear_pbt::test(runs = 32)]
    fn digits_and_repeated_samples_keep_the_plate_still() {
        let rate = r#gen::constant_from([0, 8, 11, 88, 99, 100, 111, 142, 888, 999]);
        property(r#gen::vec(rate, 1..=10), |_cx, readings: Vec<i32>| {
            let mut rt = Proof::runtime(Plate::default(), view, SCREEN, 1.0);
            let mut width = None;
            for fps in readings {
                let reading = sample("right", fps, 7);
                rt.update_if(|s, _| s.apply(reading.clone(), 1.0));
                rt.frame(0.5);
                let w = rt.presented("fps-plate").unwrap().0[2];
                assert_eq!(*width.get_or_insert(w), w, "fixed plate width");
                assert!(rt.elements().iter().any(|e| {
                    e.text
                        .as_deref()
                        .is_some_and(|v| v.starts_with(&format!("{fps} FPS")))
                }));
                assert!(
                    !rt.update_if(|s, _| s.apply(reading, 1.0)),
                    "duplicate must not lay out"
                );
            }
        })
        .check();
    }

    struct Scene {
        plate: Plate,
        bright: bool,
    }

    fn scene(position: &str, bright: bool) -> Scene {
        let mut plate = Plate::default();
        plate.apply(sample(position, 142, 7), 1.0);
        Scene { plate, bright }
    }

    fn over_game(s: &Scene, _: &mut Cx<Scene>) -> El {
        let x = match s.plate.reading.align() {
            Align::Start => MARGIN,
            Align::Center => (SCREEN.0 - s.plate.size.0) / 2.0,
            _ => SCREEN.0 - MARGIN - s.plate.size.0,
        };
        el().size(SCREEN.0, SCREEN.1)
            .fill(hex(if s.bright { 0xf4fcff } else { 0x070814 }, 1.0))
            .child(el().absolute(x, MARGIN).child(plate_view(&s.plate)))
    }

    #[test]
    #[ignore = "GPU proof for review on the render machine"]
    fn overlay_monitor_over_bright_and_dark_games() {
        let mut proof = Proof::new();
        let dir = out_dir("exo-proof-overlay");
        for position in ["right", "middle", "left"] {
            for (bright, sky) in [(true, "bright"), (false, "dark")] {
                let mut rt = Proof::runtime(scene(position, bright), over_game, SCREEN, 1.0);
                settle(&mut rt);
                proof.save(
                    &mut rt,
                    (SCREEN.0 as u32, SCREEN.1 as u32),
                    &dir.join(format!("monitor-{position}-{sky}.png")),
                );
            }
        }
        for (bright, sky) in [(true, "bright"), (false, "dark")] {
            let mut plate = Plate::default();
            plate.apply(traced("000100200030"), 1.0);
            let mut rt = Proof::runtime(Scene { plate, bright }, over_game, SCREEN, 1.0);
            settle(&mut rt);
            proof.save(
                &mut rt,
                (SCREEN.0 as u32, SCREEN.1 as u32),
                &dir.join(format!("monitor-pace-{sky}.png")),
            );
        }
    }

    fn region(width: u32, height: u32, shade: u8) -> crate::plate_backdrop::Region {
        crate::plate_backdrop::Region {
            width,
            height,
            rgba: [shade, shade, shade, 255].repeat((width * height) as usize),
        }
    }

    fn keys(plate: Plate) -> Vec<String> {
        let mut rt = Proof::runtime(plate, view, SCREEN, 1.0);
        rt.frame(0.0);
        rt.elements().into_iter().filter_map(|e| e.key).collect()
    }

    #[test]
    fn amoled_paints_the_meter_without_reading_the_game_or_screen() {
        let _text = text_guard();
        exo_kit::glass::uninstall();
        let window = RecordingWindow::new();
        for in_clips in [false, true, false] {
            let mut reading = sample("right", 142, 0);
            reading.in_clips = in_clips;
            present_on(window.as_ref(), reading, 1.0);
            assert_eq!(window.backdrop(), None);
            let plate = window.plate();
            assert!(!plate.glass && plate.backdrop.is_none());
            assert_eq!(keys(plate), ["fps-plate"]);
        }
    }

    #[test]
    fn glass_reads_the_screen_out_of_clips_and_the_window_under_it_in_clips() {
        let _text = text_guard();
        let _glass = exo_kit::glass::compositor();
        let window = RecordingWindow::new();
        let shown = sample("right", 142, 0);
        let screen = shown.screen;
        assert!(!shown.in_clips);
        present_on(window.as_ref(), shown.clone(), 1.0);
        assert_eq!(window.backdrop(), Some((screen, Source::Screen)));

        let mut clipped = shown.clone();
        clipped.in_clips = true;
        present_on(window.as_ref(), clipped, 1.0);
        assert_eq!(
            window.backdrop(),
            Some((screen, Source::WindowUnder)),
            "a plate that is part of clips reads the game under it, never its own screen"
        );

        present_on(window.as_ref(), shown, 1.0);
        assert_eq!(window.backdrop(), Some((screen, Source::Screen)));
        present_on(
            window.as_ref(),
            Reading::for_test(None, "right", screen, false),
            1.0,
        );
        assert_eq!(window.backdrop(), None);
        exo_kit::glass::uninstall();
    }

    #[test]
    fn the_plate_waits_unseen_for_its_pixels_and_stays_glass_in_clips() {
        let _text = text_guard();
        let _glass = exo_kit::glass::compositor();
        let window = RecordingWindow::new();
        let shown = sample("right", 142, 0);
        present_on(window.as_ref(), shown.clone(), 1.0);
        assert!(
            keys(window.plate()).is_empty(),
            "no pixels yet: nothing, never a black plate that turns to glass"
        );
        window.update(|plate, _| {
            assert!(plate.show_solid(), "pixels are late");
            assert!(!plate.show_solid(), "only once");
            false
        });
        assert_eq!(keys(window.plate()), ["fps-plate"], "late pixels: solid");

        window.update(|plate, _| {
            assert!(plate.behind(region(100, 30, 200)), "the first pixels");
            assert!(
                !plate.behind(region(100, 30, 90)),
                "new pixels of the same size repaint without a rebuild"
            );
            assert!(plate.behind(region(120, 30, 90)), "a resized plate");
            false
        });
        let glass = keys(window.plate());
        assert!(
            glass.iter().any(|key| key == "fps-plate-behind"),
            "{glass:?}"
        );
        assert!(
            glass.iter().any(|key| key == "fps-plate-glass"),
            "{glass:?}"
        );
        let mut rt = Proof::runtime(window.plate(), view, SCREEN, 1.0);
        rt.frame(0.0);
        let filled = rt
            .elements()
            .iter()
            .filter(|element| element.effective_fill.is_some())
            .count();
        assert_eq!(filled, 0, "nothing solid sits behind the words on glass");

        let mut clipped = shown.clone();
        clipped.in_clips = true;
        present_on(window.as_ref(), clipped, 1.0);
        window.update(|plate, _| {
            assert!(
                !plate.behind(region(120, 30, 40)),
                "the window under the plate repaints the same glass"
            );
            false
        });
        assert!(
            keys(window.plate())
                .iter()
                .any(|key| key == "fps-plate-glass")
        );
        present_on(
            window.as_ref(),
            Reading::for_test(None, "right", shown.screen, false),
            1.0,
        );
        window.update(|plate, _| {
            assert!(
                !plate.behind(region(100, 30, 200)),
                "pixels for a hidden plate are dropped"
            );
            false
        });
        assert!(keys(window.plate()).is_empty());
        exo_kit::glass::uninstall();
    }

    #[derive(Default)]
    struct Behind {
        plate: Plate,
        art: Option<rune::Pixels>,
    }

    const ART: (u32, u32) = (640, 120);

    fn art(kind: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity((ART.0 * ART.1 * 4) as usize);
        for y in 0..ART.1 {
            for x in 0..ART.0 {
                let stripe = ((x + y * 2) / 22) % 5;
                let px = match kind {
                    "bright" => [244 - (stripe as u8) * 6, 250, 255],
                    "dark" => {
                        if (x % 97 < 3) && (y % 41 < 3) {
                            [255, 240, 200]
                        } else {
                            [7 + stripe as u8 * 3, 8, 20]
                        }
                    }
                    _ => [
                        [228, 60, 48],
                        [250, 190, 40],
                        [36, 120, 240],
                        [20, 20, 28],
                        [240, 240, 236],
                    ][stripe as usize],
                };
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        out
    }

    const PLATE_AT: (f32, f32) = (400.0, 44.0);

    fn over_art(s: &Behind, _: &mut Cx<Behind>) -> El {
        let mut root = el().size(ART.0 as f32, ART.1 as f32);
        if let Some(art) = &s.art {
            root = root.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(art, rune::SurfaceFit::Stretch),
            );
        }
        root.child(
            el().absolute(PLATE_AT.0, PLATE_AT.1)
                .child(plate_view(&s.plate)),
        )
    }

    #[test]
    fn spec_leaves_liquid_glass_off_when_amoled() {
        exo_kit::glass::uninstall();
        let _ = spec();
        assert!(!exo_kit::glass::liquid());
        assert!(!exo_kit::glass::floats());
    }

    #[test]
    #[ignore = "GPU proof for review on the render machine"]
    fn glass_overlay_monitor_over_a_game() {
        use rune::tooling::HeadlessStepperConfig;
        let dir = out_dir("exo-proof-overlay");
        let size = (ART.0 as f32, ART.1 as f32);
        let mut spec = rune::AppSpec::new("Overlay monitor", size, Behind::default, over_art);
        spec.fonts = exo_kit::FONTS;
        spec.families = exo_kit::FONT_FAMILIES;
        let mut step = App::new(spec)
            .effect_compositor(exo_kit::glass::compositor())
            .headless_stepper(HeadlessStepperConfig {
                size: Some(size),
                scale: 1.0,
                gpu_timestamps: false,
                ..Default::default()
            })
            .unwrap();
        let looks = [
            (sample("right", 142, 7), ""),
            (traced("000100200030"), "-pace"),
        ];
        for (kind, (reading, look)) in ["busy", "bright", "dark"]
            .into_iter()
            .flat_map(|kind| looks.iter().map(move |look| (kind, look)))
        {
            let whole = art(kind);
            let mut plate = Plate::default();
            plate.apply(reading.clone(), 1.0);
            plate.glass = true;
            let (w, h) = (plate.size.0 as u32, plate.size.1 as u32);
            let (x0, y0) = (PLATE_AT.0 as u32, PLATE_AT.1 as u32);
            let mut cut = Vec::with_capacity((w * h * 4) as usize);
            for y in y0..y0 + h {
                let from = ((y * ART.0 + x0) * 4) as usize;
                cut.extend_from_slice(&whole[from..from + (w * 4) as usize]);
            }
            plate.behind(crate::plate_backdrop::Region {
                width: w,
                height: h,
                rgba: cut,
            });
            *step.state_mut() = Behind {
                plate,
                art: Some(rune::Pixels::from_rgba(ART.0, ART.1, whole)),
            };
            for _ in 0..5 {
                step.runtime_mut().invalidate();
                step.step_frame().unwrap();
                step.runtime_mut().settle_all();
            }
            let frame = step.read_rgba_buffer().unwrap();
            rune::render::write_png(
                &dir.join(format!("monitor-glass-{kind}{look}.png")),
                frame.width,
                frame.height,
                &frame.bytes,
            )
            .unwrap();
        }
        exo_kit::glass::uninstall();
    }
}
