//! The window operations a live interface handover needs, behind one small trait.
//!
//! Rune creates the take-over window held: live and drawing while cloaked, out of the taskbar
//! and Alt+Tab. Every operation is asked for with [`HandoverWindow::start`] and answers later
//! through [`HandoverWindow::take_done`], on the interface thread.

use rune::WindowPlacement;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// The window state a take-over interface must be created in.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HeldWindowSpec {
    pub placement: Option<WindowPlacement>,
    pub window_visible: bool,
    pub hidden_to_tray: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub full_screen: bool,
    pub behind: u64,
}

impl HeldWindowSpec {
    /// Whether the window should be visible on screen after reveal. A hidden-to-tray or
    /// minimized window stays hidden/minimized; a handover must not pop Exo open.
    pub(crate) fn reveals_on_screen(&self) -> bool {
        self.window_visible && !self.hidden_to_tray && !self.minimized
    }

    /// Whether the new window appears directly above the old one and takes over its taskbar
    /// entry in a second step.
    pub(crate) fn paired(&self) -> bool {
        self.behind != 0 && self.reveals_on_screen()
    }

    pub(crate) fn options(&self) -> rune::HeldWindowOptions {
        let placement = self.placement.map(|mut p| {
            p.minimized = self.minimized;
            p.maximized = self.maximized || p.maximized;
            p.full_screen = self.full_screen || p.full_screen;
            p
        });
        rune::HeldWindowOptions {
            placement,
            visible: self.window_visible,
            hidden_to_tray: self.hidden_to_tray,
            behind: self.paired().then_some(self.behind as isize),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowOp {
    /// New side: show the held window, taking the focus when asked. A window that appears above
    /// the old one never takes it here.
    Reveal(bool),
    /// New side, paired only: take the taskbar entry, and the focus when asked.
    Finish(bool),
    /// Old side: let this process take the foreground.
    Allow(u32),
    /// Either side: stop presenting this window.
    Retire,
}

pub(crate) type WindowDone = (WindowOp, Result<(), String>);

pub(crate) trait HandoverWindow {
    fn holds_supported(&self) -> bool;
    fn is_drawing(&self) -> bool;
    fn start(&mut self, op: WindowOp);
    fn take_done(&mut self) -> Option<WindowDone>;
}

/// Before the native window exists every operation fails.
#[derive(Default)]
pub(crate) struct Unopened(VecDeque<WindowDone>);

impl HandoverWindow for Unopened {
    fn holds_supported(&self) -> bool {
        rune::holds_supported()
    }

    fn is_drawing(&self) -> bool {
        false
    }

    fn start(&mut self, op: WindowOp) {
        self.0.push_back((op, Err("the window is not open".into())));
    }

    fn take_done(&mut self) -> Option<WindowDone> {
        self.0.pop_front()
    }
}

pub(crate) struct RuneHandoverWindow {
    window: rune::WindowHandle,
    done: Arc<Mutex<VecDeque<WindowDone>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl RuneHandoverWindow {
    pub(crate) fn new(window: rune::WindowHandle, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            window,
            done: Arc::default(),
            wake,
        }
    }
}

impl HandoverWindow for RuneHandoverWindow {
    fn holds_supported(&self) -> bool {
        rune::holds_supported()
    }

    fn is_drawing(&self) -> bool {
        self.window.is_drawing()
    }

    fn start(&mut self, op: WindowOp) {
        let done = self.done.clone();
        let wake = self.wake.clone();
        let finish = move |result: Result<(), rune::RevealError>| {
            if let Ok(mut queue) = done.lock() {
                queue.push_back((op, result.map_err(|e| e.to_string())));
            }
            wake();
        };
        match op {
            WindowOp::Reveal(focus) => self.window.reveal(focus, finish),
            WindowOp::Finish(focus) => self.window.finish_handover(focus, finish),
            WindowOp::Allow(pid) => self.window.allow_foreground(pid, finish),
            WindowOp::Retire => self.window.retire(finish),
        }
    }

    fn take_done(&mut self) -> Option<WindowDone> {
        self.done.lock().ok()?.pop_front()
    }
}

/// A recording double for tests: records every call and can fail each operation.
#[cfg(test)]
pub(crate) struct RecordingHandoverWindow {
    pub calls: Vec<String>,
    pub spec: Option<HeldWindowSpec>,
    pub drawing: bool,
    pub visible: bool,
    pub listed: bool,
    pub focused: bool,
    pub retired: bool,
    pub supported: bool,
    pub fail: Vec<(String, String)>,
    pub done: VecDeque<WindowDone>,
}

#[cfg(test)]
impl RecordingHandoverWindow {
    pub(crate) fn new() -> Self {
        Self {
            calls: Vec::new(),
            spec: None,
            drawing: false,
            visible: false,
            listed: false,
            focused: false,
            retired: false,
            supported: true,
            fail: Vec::new(),
            done: VecDeque::new(),
        }
    }

    pub(crate) fn held(mut self, spec: HeldWindowSpec) -> Self {
        self.spec = Some(spec);
        self.drawing = true;
        self
    }

    pub(crate) fn drawing(mut self) -> Self {
        self.drawing = true;
        self
    }

    pub(crate) fn unsupported(mut self) -> Self {
        self.supported = false;
        self
    }

    pub(crate) fn failing(mut self, call: &str, message: &str) -> Self {
        self.fail.push((call.into(), message.into()));
        self
    }

    pub(crate) fn call_count(&self, name: &str) -> usize {
        self.calls.iter().filter(|c| c.as_str() == name).count()
    }

    fn outcome(&mut self, name: &str) -> Result<(), String> {
        self.calls.push(name.into());
        match self.fail.iter().find(|(call, _)| call == name) {
            Some((_, message)) => Err(message.clone()),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
impl HandoverWindow for RecordingHandoverWindow {
    fn holds_supported(&self) -> bool {
        self.supported
    }

    fn is_drawing(&self) -> bool {
        self.drawing && !self.retired
    }

    fn start(&mut self, op: WindowOp) {
        let spec = self.spec.clone().unwrap_or_default();
        let result = match op {
            WindowOp::Reveal(focus) => {
                let result = self.outcome(&format!("reveal:{focus}"));
                if result.is_ok() {
                    self.visible = spec.reveals_on_screen();
                    self.listed = !spec.paired() && !spec.hidden_to_tray;
                    self.focused = focus;
                }
                result
            }
            WindowOp::Finish(focus) => {
                let result = self.outcome(&format!("finish:{focus}"));
                if result.is_ok() {
                    self.listed = true;
                    self.focused = focus;
                }
                result
            }
            WindowOp::Allow(pid) => self.outcome(&format!("allow:{pid}")),
            WindowOp::Retire => {
                let result = self.outcome("retire");
                self.retired = true;
                self.visible = false;
                self.listed = false;
                self.focused = false;
                self.drawing = false;
                result
            }
        };
        self.done.push_back((op, result));
    }

    fn take_done(&mut self) -> Option<WindowDone> {
        self.done.pop_front()
    }
}

#[cfg(test)]
impl HandoverWindow for std::rc::Rc<std::cell::RefCell<RecordingHandoverWindow>> {
    fn holds_supported(&self) -> bool {
        self.borrow().holds_supported()
    }

    fn is_drawing(&self) -> bool {
        self.borrow().is_drawing()
    }

    fn start(&mut self, op: WindowOp) {
        self.borrow_mut().start(op);
    }

    fn take_done(&mut self) -> Option<WindowDone> {
        self.borrow_mut().take_done()
    }
}
