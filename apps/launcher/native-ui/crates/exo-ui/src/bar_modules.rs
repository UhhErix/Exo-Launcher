use crate::{
    music,
    state::{AppState, ContextMenuTarget},
    today::{self, BANNER_MIN_W, Fit},
};
use exo_kit::{
    CAPTION_BUTTON_GAP as BUTTON_GAP, CAPTION_BUTTON_WIDTH as BUTTON, TOP_BAR_CAPSULE_GAP as GAP,
};
use rune::El;
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    Search,
    Music,
    Notifications,
    Call,
    Tools,
    Today,
}
use Id::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    Hidden,
    Compact,
    Regular,
    Wide,
    Expanded,
}

#[derive(Clone, Copy, Debug)]
pub struct Module {
    pub id: Id,
    priority: u8,
    compact: f32,
    regular: f32,
    wide: f32,
    expanded: Option<f32>,
}

impl Module {
    fn new(id: Id, priority: u8, compact: f32, regular: f32, wide: f32) -> Self {
        Self {
            id,
            priority,
            compact,
            regular: regular.max(compact),
            wide: wide.max(regular).max(compact),
            expanded: None,
        }
    }
    fn card(mut self, width: f32) -> Self {
        self.expanded = Some(width);
        self
    }
    fn form(self, room: f32) -> Form {
        if room < self.compact || self.wide == 0.0 {
            Form::Hidden
        } else if room < self.regular {
            Form::Compact
        } else if room < self.wide || self.wide == self.regular {
            Form::Regular
        } else {
            Form::Wide
        }
    }
}

#[derive(Clone, Debug)]
pub struct Order {
    ids: [Id; 6],
    sides: Cell<[i8; 6]>,
}
impl Default for Order {
    fn default() -> Self {
        Self {
            ids: [Search, Music, Notifications, Call, Tools, Today],
            sides: Cell::default(),
        }
    }
}
impl Order {
    pub fn movable(&self, id: Id) -> bool {
        self.neighbor(id, true).is_some() || self.neighbor(id, false).is_some()
    }
    pub fn neighbor(&self, id: Id, right: bool) -> Option<Id> {
        let side = self.sides.get()[id as usize];
        if side == 0 {
            return None;
        }
        let i = self.index(id);
        let same = |other: &&Id| self.sides.get()[**other as usize] == side;
        if right {
            self.ids[i + 1..].iter().find(same)
        } else {
            self.ids[..i].iter().rev().find(same)
        }
        .copied()
    }
    fn index(&self, id: Id) -> usize {
        self.ids.iter().position(|x| *x == id).unwrap()
    }
    pub fn shift(&mut self, id: Id, right: bool) {
        if let Some(other) = self.neighbor(id, right) {
            let (a, b) = (self.index(id), self.index(other));
            self.ids.swap(a, b);
        }
    }
    pub fn row(&self, left: bool, mut slots: [Option<El>; 6]) -> El {
        let side = if left { -1 } else { 1 };
        let mut row = rune::row()
            .h(exo_kit::TOP_BAR_CAPSULE_H)
            .center_y()
            .gap(GAP);
        for id in self.ids {
            if self.sides.get()[id as usize] == side
                && let Some(node) = slots[id as usize].take()
            {
                row = row.child(node);
            }
        }
        row
    }
}

impl Id {
    pub fn focus(self) -> &'static str {
        match self {
            Search => "search-capsule",
            Music => "mini-volume",
            Notifications => "today-banner-open",
            Call => "discord-open",
            Tools => "top-capture-btn",
            Today => today::TODAY_KEY,
        }
    }
    pub fn menu(self, node: El) -> El {
        node.hit()
            .on_secondary_press(move |s: &mut AppState, p, _| {
                if s.chrome.order.movable(self) {
                    s.open_context_menu(ContextMenuTarget::Bar(self), p.x, p.y);
                }
            })
            .on_key_preview(move |s: &mut AppState, ev, _| {
                if ev.key != rune::Key::ContextMenu || !s.chrome.order.movable(self) {
                    return false;
                }
                s.open_context_menu_at_element(ContextMenuTarget::Bar(self), self.focus());
                true
            })
    }
}

pub fn navigation(width: f32, tabs: &mut [f32], pad: f32, right_min: f32) -> (bool, f32, f32) {
    let labels = tabs.iter().sum::<f32>() + pad;
    let icons = width < 760.0 || width < labels + 2.0 * (right_min + 2.0 * BUTTON);
    if icons {
        tabs.fill(BUTTON);
    }
    let nav = tabs.iter().sum::<f32>() + pad;
    let left = (width - nav) * 0.5;
    (icons, left, left + nav)
}

#[derive(Clone, Copy)]
pub struct Budget {
    pub width: f32,
    pub left: f32,
    pub right: f32,
    pub reserve: f32,
    pub transfer: f32,
    pub recording: bool,
    pub downloads: bool,
}
#[derive(Clone, Copy)]
pub struct Modules {
    state: Form,
    weather: Module,
    player: Module,
    call: Module,
    notes: Module,
    bell: f32,
}

impl Modules {
    pub fn measure(s: &AppState, messages: Option<today::Messages<'_>>, playing: bool) -> Self {
        let call = s.discord_host.can_draw_call();
        let minimum = if call {
            s.discord_host.call_min_width(s, messages)
        } else {
            0.0
        };
        let preview = messages.is_some_and(|m| m.preview);
        let need = messages.map_or(0.0, |m| m.width(s));
        Self {
            state: if s.today.messages_open {
                Form::Expanded
            } else if preview {
                Form::Wide
            } else {
                Form::Compact
            },
            weather: Module::new(
                Today,
                1,
                today::capsule_width(s, Fit::TimeOnly),
                today::capsule_width(s, Fit::Full),
                0.0,
            )
            .card(today::PANEL_W),
            player: if playing {
                music::bar_module(s)
            } else {
                Module::new(Music, 2, 0.0, 0.0, 0.0)
            },
            call: if call {
                Module::new(Call, 4, minimum, 152.0, 480.0)
            } else {
                Module::new(Call, 4, 0.0, 0.0, 0.0)
            },
            notes: if let Some(m) = messages {
                Module::new(
                    Notifications,
                    if preview { 5 } else { 3 },
                    m.compact(),
                    BANNER_MIN_W,
                    need,
                )
                .card(today::CARD_W)
            } else {
                Module::new(Notifications, 0, 0.0, 0.0, 0.0)
            },
            bell: messages.map_or(0.0, |m| m.bell_width() + BUTTON_GAP),
        }
    }
    pub fn player(compact: f32, regular: f32, wide: f32) -> Module {
        Module::new(Music, 2, compact, regular, wide)
    }
    pub fn solve(self, b: Budget, order: &Order) -> Layout {
        let Self {
            weather,
            player,
            call,
            notes,
            state,
            bell,
        } = self;
        if bell > 0.0 && weather.wide > 0.0 && call.wide == 0.0 {
            let mut with_bell = weather;
            with_bell.compact += bell;
            with_bell.regular += bell;
            with_bell.wide += bell;
            let docked = Self {
                weather: with_bell,
                notes: if notes.priority > call.priority {
                    notes
                } else {
                    Module::new(Notifications, 0, 0.0, 0.0, 0.0)
                },
                bell: 0.0,
                ..self
            }
            .solve(b, order);
            let banner_fits = notes.priority <= call.priority || docked.note_room >= BANNER_MIN_W;
            if docked.fit != Fit::Hidden && banner_fits {
                return Layout {
                    docked: true,
                    card: if state == Form::Expanded {
                        notes
                            .expanded
                            .unwrap_or_default()
                            .min((b.width * 0.5).max(today::CARD_W))
                    } else {
                        0.0
                    },
                    ..docked
                };
            }
        }
        let calling = call.wide > 0.0;
        let notified = notes.wide > 0.0;
        let live = notes.priority > call.priority;
        let cap = (b.width * 0.5).max(BANNER_MIN_W);
        let wanted = notes.wide.min(cap);
        let right = (b.right - if b.downloads { BUTTON } else { -BUTTON_GAP }).max(0.0);
        let clock = weather.compact + GAP;
        let left_capacity = b.left
            - if player.compact > 0.0 {
                player.compact + GAP
            } else {
                0.0
            };
        let call_left = calling && right < call.regular;
        let split = live
            && !call_left
            && wanted > right - clock - if calling { call.compact } else { 0.0 }
            && left_capacity >= BANNER_MIN_W
            && (calling || left_capacity > right - clock);
        let notes_left = split || (notified && (call_left || (!calling && right < BANNER_MIN_W)));
        let embedded = calling && notified && !split;
        let left_min = if call_left {
            call.compact
        } else if notes_left {
            BANNER_MIN_W
        } else {
            0.0
        };
        let left_activity = if call_left {
            b.left
        } else if notes_left {
            wanted.min(if left_capacity >= left_min {
                left_capacity
            } else {
                b.left
            })
        } else {
            0.0
        };
        let music_room = if left_activity > 0.0 {
            (b.left - left_activity - GAP).max(0.0)
        } else {
            b.left
        };
        let music = if player.form(music_room) == Form::Hidden {
            0.0
        } else {
            music_room.min(music::MINI_MAX_W)
        };
        let requested = if call_left || (!calling && notes_left) {
            0.0
        } else if embedded {
            if live { wanted + call.compact } else { 220.0 }
        } else if calling {
            call.regular
        } else if live {
            wanted
        } else if notified {
            notes.regular
        } else {
            0.0
        };
        let demand = requested.min((right - clock).max(if calling {
            call.compact
        } else if notified {
            BANNER_MIN_W
        } else {
            0.0
        }));
        let spare = b.right - demand - GAP;
        let reserve = if live && !b.downloads {
            BUTTON
        } else {
            b.reserve.min((b.right - demand).max(BUTTON))
        };
        let compact_reserve = if b.recording { reserve } else { BUTTON };
        let fit =
            if (player.priority > weather.priority && player.wide > 0.0 && b.left < player.regular)
                || weather.wide == 0.0
                || spare < compact_reserve + weather.compact
            {
                Fit::Hidden
            } else if spare < reserve + weather.regular {
                Fit::TimeOnly
            } else {
                Fit::Full
            };
        let today = match fit {
            Fit::Hidden => 0.0,
            Fit::TimeOnly => clock,
            Fit::Full => weather.regular + GAP,
        };
        let details = b.transfer <= b.right - today - demand;
        let transfer = if !b.downloads {
            -BUTTON_GAP
        } else if details {
            b.transfer
        } else {
            BUTTON
        };
        let slot = (b.right - today - transfer).max(0.0);
        let mut sides = [-1, 0, 0, 0, 1, 0];
        if music > 0.0 {
            sides[player.id as usize] = -1;
        }
        if today > 0.0 {
            sides[weather.id as usize] = 1;
        }
        if calling {
            sides[call.id as usize] = if call_left { -1 } else { 1 };
        }
        if notified && !embedded {
            sides[notes.id as usize] = if notes_left { -1 } else { 1 };
        }
        order.sides.set(sides);
        let note_room = if notes_left { left_activity } else { slot };
        let call_room = if call_left { left_activity } else { slot };
        Layout {
            fit,
            music,
            details,
            embedded,
            call_room,
            note_room,
            card: if state == Form::Expanded {
                notes
                    .expanded
                    .unwrap_or_default()
                    .min(cap.max(today::CARD_W))
            } else {
                0.0
            },
            notes_left,
            call_left,
            docked: false,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub fit: Fit,
    pub music: f32,
    pub details: bool,
    pub embedded: bool,
    pub call_room: f32,
    pub note_room: f32,
    pub card: f32,
    pub notes_left: bool,
    pub call_left: bool,
    pub docked: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn invariant(width: u32, state: u8) -> Layout {
        let w = width as f32;
        let weather = state % 2 == 1;
        let music = (state / 2) % 3;
        let calling = (state / 6) % 2 == 1;
        let message = (state / 12) % 3;
        let count = [0, 3, 30][usize::from(state / 36)];
        let live = message != 0;
        let notes = live || count != 0;
        let mut tabs = [72.0, 76.0, 60.0, 42.0];
        let (_, center, end) = navigation(w, &mut tabs, 20.0, 194.0);
        assert_eq!(center + end, w, "navigation centered");
        let budget = Budget {
            width: w,
            left: center - 90.0,
            right: center - 166.0,
            reserve: 56.0,
            transfer: BUTTON,
            recording: false,
            downloads: false,
        };
        let modules = Modules {
            state: if live { Form::Wide } else { Form::Compact },
            weather: Module::new(Today, 1, 86.0, if weather { 144.0 } else { 86.0 }, 0.0),
            player: if music == 0 {
                Module::new(Music, 2, 0.0, 0.0, 0.0)
            } else {
                Modules::player(60.0, 248.0, if music == 1 { 410.0 } else { 640.0 })
            },
            call: if calling {
                Module::new(Call, 4, 146.0, 152.0, 480.0)
            } else {
                Module::new(Call, 4, 0.0, 0.0, 0.0)
            },
            notes: if notes {
                Module::new(
                    Notifications,
                    if live { 5 } else { 3 },
                    32.0,
                    120.0,
                    [32.0, 152.0, 1570.0][message as usize],
                )
            } else {
                Module::new(Notifications, 0, 0.0, 0.0, 0.0)
            },
            bell: 0.0,
        };
        let order = Order::default();
        let plan = modules.solve(budget, &order);
        assert_eq!(plan, modules.solve(budget, &order), "stable");
        let left = if plan.call_left {
            plan.call_room
        } else if plan.notes_left {
            plan.note_room
        } else {
            0.0
        };
        let right = if calling && !plan.call_left {
            plan.call_room
        } else if notes && !plan.notes_left {
            plan.note_room
        } else {
            0.0
        };
        let clock = match plan.fit {
            Fit::Hidden => 0.0,
            Fit::TimeOnly => 86.0 + GAP,
            Fit::Full => modules.weather.regular + GAP,
        };
        let gap = if left > 0.0 && plan.music > 0.0 {
            GAP
        } else {
            0.0
        };
        assert!(plan.music == 0.0 || plan.music >= 60.0, "compact player");
        assert!(
            plan.music + left + gap + 90.0 <= center,
            "left overlap: {width} {state} {plan:?}"
        );
        assert!(
            right + clock + 164.0 <= center,
            "right overlap: {width} {state} {plan:?}"
        );
        assert!(!notes || plan.note_room >= 32.0, "notification minimum");
        assert!(!calling || plan.call_room >= 146.0, "call minimum");
        if live
            && plan.notes_left
            && !plan.embedded
            && plan.note_room < modules.notes.wide.min(w * 0.5)
        {
            assert!(plan.music <= 60.0, "priority");
        }
        plan
    }

    #[tear_pbt::test(runs = 80)]
    fn generated_bar_budgets() {
        use tear_pbt::prelude::*;
        property(
            (r#gen::i32_range(640..=3840), r#gen::u8_range(0..=107)),
            |_, (w, state)| {
                invariant(w as u32, state);
            },
        )
        .check();
    }

    #[test]
    fn every_width_and_state() {
        for state in 0..108 {
            let mut prev = None;
            let mut prior = None;
            for width in 640..=3840 {
                let p = invariant(width, state);
                let form = (
                    p.fit,
                    p.music >= 248.0,
                    p.music > 0.0,
                    p.notes_left,
                    p.call_left,
                );
                assert!(
                    prior != Some(form) || prev == Some(form),
                    "one pixel reversal {width} {state}"
                );
                prior = prev;
                prev = Some(form);
            }
        }
    }

    #[test]
    fn a_waiting_count_docks_in_the_today_capsule() {
        let none = |id| Module::new(id, 0, 0.0, 0.0, 0.0);
        let modules = |call: bool, live: bool, weather: bool| Modules {
            state: if live { Form::Wide } else { Form::Compact },
            weather: if weather {
                Module::new(Today, 1, 86.0, 144.0, 0.0)
            } else {
                none(Today)
            },
            player: Module::new(Music, 2, 0.0, 0.0, 0.0),
            call: if call {
                Module::new(Call, 4, 146.0, 152.0, 480.0)
            } else {
                Module::new(Call, 4, 0.0, 0.0, 0.0)
            },
            notes: Module::new(Notifications, if live { 5 } else { 3 }, 44.0, 120.0, 300.0),
            bell: 47.0,
        };
        let budget = |w: f32| {
            let mut tabs = [72.0, 76.0, 60.0, 42.0];
            let (_, center, _) = navigation(w, &mut tabs, 20.0, 194.0);
            Budget {
                width: w,
                left: center - 90.0,
                right: center - 166.0,
                reserve: 56.0,
                transfer: BUTTON,
                recording: false,
                downloads: false,
            }
        };
        let order = Order::default();
        let waiting = modules(false, false, true).solve(budget(1920.0), &order);
        assert!(waiting.docked && waiting.fit == Fit::Full, "{waiting:?}");
        assert!(
            !order.movable(Notifications),
            "a docked count is not a module of its own"
        );
        let live = modules(false, true, true).solve(budget(1920.0), &order);
        assert!(live.docked && live.note_room >= BANNER_MIN_W, "{live:?}");
        assert!(
            !modules(true, false, true)
                .solve(budget(1920.0), &order)
                .docked
        );
        assert!(
            !modules(false, false, false)
                .solve(budget(1920.0), &order)
                .docked
        );
        for w in (480..=3840).step_by(20) {
            for live in [false, true] {
                let plan = modules(false, live, true).solve(budget(w as f32), &order);
                assert!(!plan.docked || plan.fit != Fit::Hidden, "{w} {plan:?}");
                assert!(
                    !plan.docked || !live || plan.note_room >= BANNER_MIN_W,
                    "{w}: a live banner keeps its room {plan:?}"
                );
            }
        }
    }
}
