//! A model of how Exo hosts Discord's window in its Discord tab: where the guest's window goes,
//! when it is shown, when Windows is allowed to throttle it, and what its window styles are at
//! every moment.
//!
//! It is the same set of rules the host's engine applies (`DiscordHostEngine`, `GuestWindow` and
//! `DiscordHostPolicy` in the C# host): the guest is placed over the tab's content rectangle
//! with its caption row cut away above it, it is shown only while the tab is the room on screen
//! and Exo is not minimized, it is put in EcoQoS only while it is not in a call and either a game
//! runs or it has been hidden long enough, and it is given back as an ordinary top-level window
//! with the styles it had whenever hosting stops: the feature is turned off, Exo exits, or the
//! user interface dies.
//!
//! The model exists to run long random sequences of those events (tab switches, resizes,
//! minimize/maximize, DPI changes, calls starting and ending, a game starting, the guest quitting
//! and restarting, the toggle, a crash, waiting) and check the invariants the owner cares about
//! after every single step.

/// How the guest's window is hosted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbedMode {
    /// A top-level window kept exactly over the tab, its caption row cut away with a region.
    Overlay,
    /// Reparented into a container window the custodian owns, with the row clipped by it.
    Child,
}

/// The guest's own window state as the app had it, before Exo touched anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedWindow {
    pub style: u32,
    pub ex_style: u32,
    pub parent: i64,
    pub rect: [i32; 4],
}

/// The constants that matter for the invariants, named as Windows names them.
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;

/// How long the guest must be hidden and quiet before the policy throttles it.
pub const HIDDEN_GRACE_SECONDS: i64 = 60;

/// One thing that can happen to the tab, the guest or Exo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The Discord tab became the room on screen, with this content rectangle (physical pixels).
    TabShown {
        rect: [i32; 4],
    },
    /// Another room is on screen.
    TabHidden,
    /// Exo's window was resized or snapped: a new content rectangle.
    Resize {
        rect: [i32; 4],
    },
    Minimize,
    Restore,
    Maximize,
    /// The display scale changed between monitors: the guest's caption row is re-measured.
    DpiChanged {
        caption_rows: i32,
    },
    /// The user quit Discord themselves.
    GuestExit,
    /// Discord started again (the tab's Open Discord).
    GuestRestart,
    ToggleOff,
    ToggleOn,
    /// A call started (true) or ended (false): the guest's audio is active.
    Busy {
        busy: bool,
    },
    /// A game Exo launched or detected started or ended.
    Game {
        running: bool,
    },
    /// exo-ui.exe was killed: no cleanup code of its own ran, and the host is gone.
    UiCrash,
    /// Exo exited normally.
    ExoExit,
    /// Time passes: the hidden grace period is measured in seconds.
    Wait {
        seconds: i32,
    },
}

/// What the engine would be doing now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub shown: bool,
    pub visible: bool,
    pub rect: [i32; 4],
    pub style: u32,
    pub ex_style: u32,
    pub parent: i64,
    pub hosted: bool,
    pub throttled: bool,
}

/// The model's whole state.
pub struct HostModel {
    mode: EmbedMode,
    enabled: bool,
    /// The guest's window exists (the user is running Discord).
    guest_running: bool,
    /// The tab is the room on screen.
    tab_shown: bool,
    exo_minimized: bool,
    /// A call is running: never throttle.
    busy: bool,
    /// A game Exo launched or detected is running.
    game_running: bool,
    /// Exo is gone (a crash or a normal exit): nothing is hosted after that.
    ended: bool,
    content: [i32; 4],
    caption_rows: i32,
    saved: SavedWindow,
    /// Where the guest's window is and how it is styled right now (None: the guest is gone).
    style: u32,
    ex_style: u32,
    parent: i64,
    rect: [i32; 4],
    visible: bool,
    hosted: bool,
    throttled: bool,
    clock: i64,
    hidden_since: Option<i64>,
}

/// The container window's id in child mode (the custodian owns a real one).
const CONTAINER: i64 = 7;
const DESKTOP: i64 = 0;

impl HostModel {
    pub fn new(mode: EmbedMode, saved: SavedWindow, content: [i32; 4], caption_rows: i32) -> Self {
        Self {
            mode,
            enabled: true,
            guest_running: true,
            tab_shown: true,
            exo_minimized: false,
            busy: false,
            game_running: false,
            ended: false,
            content,
            caption_rows,
            saved,
            style: saved.style,
            ex_style: saved.ex_style,
            parent: saved.parent,
            rect: saved.rect,
            // The app's own window on screen is the app's business; the model tracks what Exo shows.
            visible: false,
            hosted: false,
            throttled: false,
            clock: 0,
            hidden_since: None,
        }
    }

    pub fn step(&mut self, event: Event) {
        self.clock += 1;
        match event {
            Event::TabShown { rect } => {
                self.tab_shown = true;
                self.content = rect;
            }
            Event::TabHidden => self.tab_shown = false,
            Event::Resize { rect } => self.content = rect,
            Event::Maximize => self.exo_minimized = false,
            Event::Minimize => self.exo_minimized = true,
            Event::Restore => self.exo_minimized = false,
            Event::DpiChanged { caption_rows } => {
                self.caption_rows = caption_rows.max(0);
                if self.hosted && self.wants_visible() {
                    self.place();
                }
            }
            Event::GuestExit => {
                // Its window is gone, so nothing of Exo's styling survives on it either; the
                // app's next window starts from its own state, as a new window does.
                self.guest_running = false;
                self.give_back();
            }
            Event::GuestRestart => {
                self.guest_running = true;
                self.visible = false;
                self.hosted = false;
                // A restarted guest has its own window, untouched, until Exo hosts it again.
                self.style = self.saved.style;
                self.ex_style = self.saved.ex_style;
                self.parent = self.saved.parent;
                self.rect = self.saved.rect;
            }
            Event::ToggleOff => {
                self.enabled = false;
                self.give_back();
            }
            Event::ToggleOn => self.enabled = true,
            Event::Busy { busy } => self.busy = busy,
            Event::Game { running } => self.game_running = running,
            Event::UiCrash | Event::ExoExit => {
                self.ended = true;
                self.give_back();
            }
            Event::Wait { seconds } => self.clock += i64::from(seconds.max(0)),
        }
        self.settle();
    }

    /// The engine's tick: host, place, show or hide, and settle the throttle policy.
    fn settle(&mut self) {
        if self.ended || !self.enabled || !self.guest_running {
            self.throttled = false;
            self.hidden_since = None;
            return;
        }
        if !self.hosted {
            self.hosted = true;
            let (style, ex_style) =
                embedded_styles(self.saved.style, self.saved.ex_style, self.mode);
            self.style = style;
            self.ex_style = ex_style;
            self.parent = match self.mode {
                EmbedMode::Child => CONTAINER,
                EmbedMode::Overlay => DESKTOP,
            };
        }
        if self.wants_visible() {
            self.place();
            self.visible = true;
        } else {
            self.visible = false;
        }
        self.settle_throttle();
    }

    /// The throttle policy: a call always wins, a game throttles even behind the tab, a shown
    /// guest is never throttled, and a hidden one is throttled after the grace period.
    fn settle_throttle(&mut self) {
        if !self.hosted {
            self.throttled = false;
            self.hidden_since = None;
            return;
        }
        if self.busy {
            self.hidden_since = None;
            self.throttled = false;
            return;
        }
        if self.game_running {
            self.throttled = true;
            return;
        }
        if self.visible {
            self.hidden_since = None;
            self.throttled = false;
            return;
        }
        let since = *self.hidden_since.get_or_insert(self.clock);
        self.throttled = self.clock - since >= HIDDEN_GRACE_SECONDS;
    }

    fn wants_visible(&self) -> bool {
        self.enabled
            && self.guest_running
            && self.hosted
            && !self.ended
            && self.tab_shown
            && !self.exo_minimized
    }

    /// The window rectangle: the content rectangle plus the caption row above it.
    fn place(&mut self) {
        let [x, y, w, h] = self.content;
        self.rect = [
            x,
            y - self.caption_rows,
            w.max(1),
            h.max(1) + self.caption_rows,
        ];
    }

    fn give_back(&mut self) {
        self.visible = false;
        self.hosted = false;
        self.throttled = false;
        self.hidden_since = None;
        self.style = self.saved.style;
        self.ex_style = self.saved.ex_style;
        self.parent = self.saved.parent;
        self.rect = self.saved.rect;
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            shown: self.tab_shown && !self.exo_minimized && !self.ended,
            visible: self.visible,
            rect: self.rect,
            style: self.style,
            ex_style: self.ex_style,
            parent: self.parent,
            hosted: self.hosted,
            throttled: self.throttled,
        }
    }

    /// The guest's *content* on screen: its window minus the caption row it is offset by.
    pub fn content_on_screen(&self) -> [i32; 4] {
        [
            self.rect[0],
            self.rect[1] + self.caption_rows,
            self.rect[2],
            self.rect[3] - self.caption_rows,
        ]
    }

    /// The tab's content rectangle as the model last knew it.
    pub fn content(&self) -> [i32; 4] {
        self.content
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn game_running(&self) -> bool {
        self.game_running
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    pub fn params(&self) -> (i32, EmbedMode, SavedWindow) {
        (self.caption_rows, self.mode, self.saved)
    }
}

/// The styles the guest gets while hosted: its own frame styles gone (Exo must never show a
/// second set of window controls), no taskbar button of its own, and a child in child mode.
pub fn embedded_styles(style: u32, ex_style: u32, mode: EmbedMode) -> (u32, u32) {
    let stripped = style
        & !(WS_CAPTION
            | WS_THICKFRAME
            | WS_SYSMENU
            | WS_MINIMIZEBOX
            | WS_MAXIMIZEBOX
            | 0x0100_0000
            | 0x2000_0000);
    let next_style = match mode {
        EmbedMode::Child => (stripped & !0x8000_0000) | WS_CHILD,
        EmbedMode::Overlay => stripped & !WS_CHILD,
    };
    let next_ex = (ex_style & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW;
    (next_style, next_ex)
}

/// The window styles `Phoenix` was measured with, and the saved state the tests host.
pub const PHOENIX_STYLE: u32 = 0x15CF_0000;
pub const PHOENIX_EX: u32 = 0x0024_0100;

pub fn phoenix_saved() -> SavedWindow {
    SavedWindow {
        style: PHOENIX_STYLE,
        ex_style: PHOENIX_EX,
        parent: DESKTOP,
        rect: [100, 80, 1400, 900],
    }
}
