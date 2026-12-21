use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_BTNTEXT, GetSysColor};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS, THB_ICON,
    THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, HICON, RegisterWindowMessageW, SM_CXSMICON, WM_COMMAND, WM_NCDESTROY,
};
use windows_core::w;

const TOOLBAR: usize = 1;
const PREVIOUS: u32 = 0x7101;
const TOGGLE: u32 = 0x7102;
const NEXT: u32 = 0x7103;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Buttons {
    playing: bool,
    previous: bool,
    toggle: bool,
    next: bool,
}

impl Buttons {
    pub(crate) fn for_playback(playback: Option<&exo_rpc::MusicPlayback>) -> Self {
        let Some(track) = playback.filter(|p| p.has_track()) else {
            return Self::default();
        };
        let playing = track.is_playing();
        if !playing && !track.status.eq_ignore_ascii_case("paused") {
            return Self::default();
        }
        Self {
            playing,
            previous: track.can_prev,
            toggle: if playing {
                track.can_pause
            } else {
                track.can_play
            },
            next: track.can_next,
        }
    }
}

struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

#[derive(Clone, Copy)]
enum Glyph {
    Previous,
    Play,
    Pause,
    Next,
}

impl Glyph {
    fn draw(self, hwnd: HWND) -> windows_core::Result<Icon> {
        let (size, color) = unsafe {
            let dpi = GetDpiForWindow(hwnd).max(96);
            (
                GetSystemMetricsForDpi(SM_CXSMICON, dpi).clamp(16, 64) as usize,
                GetSysColor(COLOR_BTNTEXT).to_le_bytes(),
            )
        };
        let stride = size.div_ceil(16) * 2;
        let mut mask = vec![0xff; stride * size];
        let mut pixels = vec![0; size * size * 4];
        for y in 0..size {
            for x in 0..size {
                let x16 = (2 * x + 1) * 8 / size;
                let y16 = (2 * y + 1) * 8 / size;
                let half_height = y16.abs_diff(8).min(y16.abs_diff(7));
                let triangle = |x, left, right, height| {
                    (left..right).contains(&x)
                        && half_height * (right - left) < height * (right - x)
                };
                let mark = match self {
                    Self::Previous => {
                        ((3..5).contains(&x16) && (4..12).contains(&y16))
                            || triangle(15 - x16, 3, 10, 4)
                    }
                    Self::Play => triangle(x16, 5, 13, 5),
                    Self::Pause => {
                        ((4..7).contains(&x16) || (9..12).contains(&x16)) && (3..13).contains(&y16)
                    }
                    Self::Next => {
                        ((11..13).contains(&x16) && (4..12).contains(&y16))
                            || triangle(x16, 3, 10, 4)
                    }
                };
                if mark {
                    mask[y * stride + x / 8] &= !(0x80 >> (x % 8));
                    let start = (y * size + x) * 4;
                    pixels[start..start + 4].copy_from_slice(&[color[2], color[1], color[0], 255]);
                }
            }
        }
        unsafe {
            CreateIcon(
                None,
                size as i32,
                size as i32,
                1,
                32,
                mask.as_ptr(),
                pixels.as_ptr(),
            )
            .map(Icon)
        }
    }
}

struct Toolbar {
    state: Cell<Buttons>,
    applied: Cell<Option<Buttons>>,
    icons: [Icon; 4],
    command: Box<dyn Fn(&'static str)>,
}

thread_local! {
    static TOOLBARS: RefCell<HashMap<usize, Rc<Toolbar>>> = RefCell::default();
}

fn taskbar_button_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) })
}

impl Toolbar {
    fn buttons(&self, state: Buttons) -> [THUMBBUTTON; 3] {
        let [previous, play, pause, next] = &self.icons;
        let (toggle, tip) = if state.playing {
            (pause, "Pause")
        } else {
            (play, "Play")
        };
        [
            button(PREVIOUS, previous, "Previous", state.previous),
            button(TOGGLE, toggle, tip, state.toggle),
            button(NEXT, next, "Next", state.next),
        ]
    }

    fn publish(&self, hwnd: HWND) {
        let state = self.state.get();
        let applied = self.applied.get();
        if applied == Some(state) {
            return;
        }
        let buttons = self.buttons(state);
        if publish(hwnd, applied.is_none(), &buttons).is_ok() {
            self.applied.set(Some(state));
        }
    }
}

fn button(id: u32, icon: &Icon, tip: &str, enabled: bool) -> THUMBBUTTON {
    let mut button = THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: id,
        hIcon: icon.0,
        dwFlags: if enabled { THBF_ENABLED } else { THBF_DISABLED },
        ..Default::default()
    };
    for (unit, out) in tip.encode_utf16().zip(&mut button.szTip) {
        *out = unit;
    }
    button
}

fn publish(hwnd: HWND, add: bool, buttons: &[THUMBBUTTON]) -> windows_core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
            list.HrInit()?;
            if add && list.ThumbBarAddButtons(hwnd, buttons).is_ok() {
                return Ok(());
            }
            list.ThumbBarUpdateButtons(hwnd, buttons)
        })();
        CoUninitialize();
        result
    }
}

pub(crate) fn update(hwnd: u64, buttons: Buttons) {
    if hwnd == 0 {
        return;
    }
    let hwnd = HWND(hwnd as *mut _);
    if let Some(toolbar) = current(hwnd) {
        toolbar.state.set(buttons);
        toolbar.publish(hwnd);
    }
}

pub(crate) fn install(
    hwnd: u64,
    command: impl Fn(&'static str) + 'static,
) -> windows_core::Result<()> {
    let hwnd = HWND(hwnd as *mut _);
    if current(hwnd).is_some() {
        return Ok(());
    }
    let toolbar = Rc::new(Toolbar {
        state: Cell::default(),
        applied: Cell::default(),
        icons: [
            Glyph::Previous.draw(hwnd)?,
            Glyph::Play.draw(hwnd)?,
            Glyph::Pause.draw(hwnd)?,
            Glyph::Next.draw(hwnd)?,
        ],
        command: Box::new(command),
    });
    unsafe {
        if !SetWindowSubclass(hwnd, Some(window_proc), TOOLBAR, 0).as_bool() {
            return Err(windows_core::Error::from_thread());
        }
    }
    TOOLBARS.with_borrow_mut(|map| map.insert(hwnd.0 as usize, Rc::clone(&toolbar)));
    toolbar.publish(hwnd);
    Ok(())
}

fn current(hwnd: HWND) -> Option<Rc<Toolbar>> {
    TOOLBARS.with_borrow(|map| map.get(&(hwnd.0 as usize)).cloned())
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if message == WM_NCDESTROY {
        TOOLBARS.with_borrow_mut(|map| map.remove(&(hwnd.0 as usize)));
        unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(window_proc), id);
        }
    } else if message >= 0xc000 && message == taskbar_button_created() {
        if let Some(toolbar) = current(hwnd) {
            toolbar.applied.set(None);
            toolbar.publish(hwnd);
        }
    } else if message == WM_COMMAND
        && (wp.0 >> 16) as u32 == THBN_CLICKED
        && let Some(toolbar) = current(hwnd)
    {
        let state = toolbar.state.get();
        let action = match (wp.0 & 0xffff) as u32 {
            PREVIOUS => state.previous.then_some("previous"),
            TOGGLE => state
                .toggle
                .then_some(if state.playing { "pause" } else { "play" }),
            NEXT => state.next.then_some("next"),
            _ => return unsafe { DefSubclassProc(hwnd, message, wp, lp) },
        };
        if let Some(action) = action {
            (toolbar.command)(action);
        }
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(hwnd, message, wp, lp) }
}

#[cfg(test)]
#[path = "taskbar_tests.rs"]
mod tests;
