use crate::settings_state::SettingsSection;
use crate::state::{AppState, Room};
use exo_kit::{
    FG, GAP, MOTION_FAST, MOTION_STANDARD, Material, SPACE_4, SPACE_8, SPACE_12, SPACE_16, Tag,
    fg_secondary, icon_gamepad, motion_reduced, reduced_fade_transition, type_detail,
};
use rune::{El, SpringPair, Transition, row, text};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const STICK_DEADZONE_NORM: f32 = 0.28;
pub const DIR_INITIAL_DELAY_MS: u64 = 340;
pub const DIR_REPEAT_MS: u64 = 105;

static WINDOW_FOCUSED: AtomicBool = AtomicBool::new(true);
static WINDOW_FOCUS_GEN: AtomicU64 = AtomicU64::new(0);

pub fn set_window_focused(focused: bool) {
    if WINDOW_FOCUSED.swap(focused, Ordering::AcqRel) != focused {
        WINDOW_FOCUS_GEN.fetch_add(1, Ordering::AcqRel);
    }
}

pub fn is_window_focused() -> bool {
    WINDOW_FOCUSED.load(Ordering::Acquire)
}

pub fn window_focus_gen() -> u64 {
    WINDOW_FOCUS_GEN.load(Ordering::Acquire)
}

pub(crate) fn decode_dpad_axes(buttons: u16) -> (i8, i8) {
    let dx = match (buttons & 0x0004 != 0, buttons & 0x0008 != 0) {
        (true, false) => -1,
        (false, true) => 1,
        _ => 0,
    };
    let dy = match (buttons & 0x0001 != 0, buttons & 0x0002 != 0) {
        (true, false) => -1,
        (false, true) => 1,
        _ => 0,
    };
    (dx, dy)
}

pub(crate) fn should_emit_gamepad_sample(
    focused_before: bool,
    gen_before: u64,
    focused_after: bool,
    gen_after: u64,
    last_seen_gen: u64,
) -> bool {
    focused_before && focused_after && gen_before == gen_after && gen_after == last_seen_gen
}

pub fn stick_direction(lx: i16, ly: i16) -> (i8, i8) {
    let nx = (lx as f32) / 32767.0;
    let ny = (ly as f32) / 32767.0;
    if nx.hypot(ny) < STICK_DEADZONE_NORM {
        return (0, 0);
    }
    if nx.abs() >= ny.abs() {
        (if nx > 0.0 { 1 } else { -1 }, 0)
    } else {
        (0, if ny > 0.0 { -1 } else { 1 })
    }
}

pub fn combine_dir(dpad_dx: i8, dpad_dy: i8, stick_lx: i16, stick_ly: i16) -> (i8, i8) {
    if dpad_dx != 0 {
        (dpad_dx, 0)
    } else if dpad_dy != 0 {
        (0, dpad_dy)
    } else {
        stick_direction(stick_lx, stick_ly)
    }
}

fn dir_to_action(dir: (i8, i8)) -> Option<GamepadAction> {
    match dir {
        (-1, 0) => Some(GamepadAction::Left),
        (1, 0) => Some(GamepadAction::Right),
        (0, -1) => Some(GamepadAction::Up),
        (0, 1) => Some(GamepadAction::Down),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DirRepeater {
    held: (i8, i8),
    last_fire: Option<Instant>,
    repeated: bool,
}

impl DirRepeater {
    pub fn reset(&mut self) {
        self.held = (0, 0);
        self.last_fire = None;
        self.repeated = false;
    }

    pub fn step(&mut self, dir: (i8, i8), now: Instant) -> Option<GamepadAction> {
        if dir == (0, 0) {
            self.reset();
            return None;
        }
        if dir != self.held {
            self.held = dir;
            self.last_fire = Some(now);
            self.repeated = false;
            return dir_to_action(dir);
        }
        let wait_ms = if self.repeated {
            DIR_REPEAT_MS
        } else {
            DIR_INITIAL_DELAY_MS
        };
        if self
            .last_fire
            .is_some_and(|t| now.duration_since(t) >= Duration::from_millis(wait_ms))
        {
            self.last_fire = Some(now);
            self.repeated = true;
            return dir_to_action(dir);
        }
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GamepadKind {
    #[default]
    Xbox,
    PlayStation,
    Nintendo,
}

pub fn detect_gamepad_kind(device_name: &str) -> GamepadKind {
    let lower = device_name.to_ascii_lowercase();
    if lower.contains("dualsense")
        || lower.contains("dualshock")
        || lower.contains("playstation")
        || lower.contains("sony")
    {
        GamepadKind::PlayStation
    } else if lower.contains("nintendo")
        || lower.contains("switch")
        || lower.contains("joy-con")
        || lower.contains("pro controller")
    {
        GamepadKind::Nintendo
    } else {
        GamepadKind::Xbox
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GamepadGlyphs {
    pub confirm: &'static str,
    pub back: &'static str,
    pub action: &'static str,
    pub search: &'static str,
    pub view: &'static str,
    pub prev_room: &'static str,
    pub next_room: &'static str,
    pub prev_tab: &'static str,
    pub next_tab: &'static str,
    pub menu: &'static str,
}

pub fn gamepad_labels(kind: GamepadKind) -> GamepadGlyphs {
    match kind {
        GamepadKind::Xbox => GamepadGlyphs {
            confirm: "A",
            back: "B",
            action: "X",
            search: "Y",
            view: "View",
            prev_room: "LB",
            next_room: "RB",
            prev_tab: "LT",
            next_tab: "RT",
            menu: "Menu",
        },
        GamepadKind::PlayStation => GamepadGlyphs {
            confirm: "Cross",
            back: "Circle",
            action: "Square",
            search: "Triangle",
            view: "Create",
            prev_room: "L1",
            next_room: "R1",
            prev_tab: "L2",
            next_tab: "R2",
            menu: "Options",
        },
        GamepadKind::Nintendo => GamepadGlyphs {
            confirm: "A",
            back: "B",
            action: "Y",
            search: "X",
            view: "-",
            prev_room: "L",
            next_room: "R",
            prev_tab: "ZL",
            next_tab: "ZR",
            menu: "+",
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamepadAction {
    Connected(bool),
    PrevRoom,
    NextRoom,
    PrevTab,
    NextTab,
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    QuickPlay,
    Search,
    Settings,
}

pub fn hints_for(kind: GamepadKind, room: Room, overlay_open: bool) -> Vec<(String, &'static str)> {
    let g = gamepad_labels(kind);
    if overlay_open {
        return vec![
            (g.confirm.into(), "Select"),
            (g.action.into(), "Play"),
            (g.back.into(), "Back"),
            (g.view.into(), "Search"),
            (g.menu.into(), "Settings"),
        ];
    }
    if room == Room::Settings {
        return vec![
            (format!("{}/{}", g.prev_tab, g.next_tab), "Sections"),
            (g.confirm.into(), "Select"),
            (g.back.into(), "Close"),
            (g.view.into(), "Search"),
        ];
    }
    if room == Room::Music {
        return vec![
            (format!("{}/{}", g.prev_room, g.next_room), "Rooms"),
            (format!("{}/{}", g.prev_tab, g.next_tab), "Tabs"),
            (g.action.into(), "Play/Pause"),
            (g.back.into(), "Back"),
            (g.view.into(), "Search"),
        ];
    }
    vec![
        (format!("{}/{}", g.prev_room, g.next_room), "Rooms"),
        (
            g.confirm.into(),
            if room == Room::Library {
                "Open"
            } else {
                "Select"
            },
        ),
        (g.back.into(), "Back"),
        (g.view.into(), "Search"),
        (g.menu.into(), "Settings"),
    ]
}

fn gamepad_bar_transition() -> Transition {
    if motion_reduced() {
        return reduced_fade_transition();
    }
    Transition::offset(0.0, 8.0)
        .combined(Transition::opacity())
        .springs(SpringPair::new(MOTION_STANDARD, MOTION_FAST))
}

const BAR_HEIGHT: f32 = 36.0;
pub const BAR_ROOM_INSET: f32 = BAR_HEIGHT + GAP;

pub fn bar_view(s: &AppState) -> El {
    let overlay_open = s.palette_open
        || s.key_modal_open
        || s.downloads.open
        || s.library_all_games
        || s.whats_new.sheet_open;

    let bar_transition = gamepad_bar_transition();

    let backdrop = crate::shell::top_bar_backdrop(s);
    if s.chrome.gamepad_paused {
        return exo_kit::material(
            row()
                .key("gamepad-bar")
                .role("complementary")
                .label("Controller shortcuts")
                .pin(None, None, Some(GAP), Some(GAP))
                .h(BAR_HEIGHT)
                .px(SPACE_16)
                .gap(SPACE_8)
                .center_y()
                .transition(bar_transition)
                .child(icon_gamepad(16.0, FG))
                .child(
                    text("Controller Lab · navigation paused · Esc to exit")
                        .font(type_detail())
                        .color(fg_secondary()),
                ),
            Material::Bar,
            backdrop,
        );
    }

    let detected = std::env::var("EXO_GAMEPAD_GLYPHS")
        .ok()
        .map(|name| detect_gamepad_kind(&name))
        .unwrap_or(s.chrome.gamepad_kind);
    let room = if s.settings_open {
        Room::Settings
    } else {
        s.room
    };
    let hints = if s.setup.beat.is_some() {
        let g = gamepad_labels(detected);
        vec![
            ("D-Pad".into(), "Step"),
            (g.confirm.into(), "Next"),
            (g.back.into(), "Skip"),
        ]
    } else if room == Room::Library
        && s.browsing_games()
        && !s.lib.selecting
        && !s.palette_open
        && !s.downloads.open
        && !s.key_modal_open
    {
        let g = gamepad_labels(detected);
        vec![
            (g.confirm.into(), "Open"),
            (g.action.into(), "Play"),
            (g.back.into(), "Back"),
            (g.view.into(), "Search"),
            (g.menu.into(), "Game menu"),
        ]
    } else {
        hints_for(detected, room, overlay_open)
    };
    exo_kit::material(
        row()
            .key("gamepad-bar")
            .role("complementary")
            .label("Controller shortcuts")
            .pin(None, None, Some(GAP), Some(GAP))
            .h(BAR_HEIGHT)
            .px(SPACE_12)
            .gap(SPACE_12)
            .center_y()
            .transition(bar_transition)
            .child(icon_gamepad(16.0, FG))
            .children(hints.into_iter().map(|(keys, label)| {
                row()
                    .gap(SPACE_4)
                    .center_y()
                    .child(Tag::new(keys).build())
                    .child(text(label).font(type_detail()).color(fg_secondary()))
            })),
        Material::Bar,
        backdrop,
    )
}

pub fn cycle_room_subtab(s: &mut AppState, delta: isize) {
    if s.settings_open {
        let all = SettingsSection::TABS;
        let cur = all
            .iter()
            .position(|&sec| sec == s.pc.settings_section.tab())
            .unwrap_or(0);
        let next = (cur as isize + delta).rem_euclid(all.len() as isize) as usize;
        s.pc.settings_section = all[next];
        return;
    }
    if s.media.captures_ui.open {
        let tabs = ["all", "clips", "screenshots"];
        let active = if s.media.captures_ui.tab.is_empty() {
            "all"
        } else {
            s.media.captures_ui.tab.as_str()
        };
        let cur = tabs.iter().position(|&t| t == active).unwrap_or(0);
        let next = (cur as isize + delta).rem_euclid(tabs.len() as isize) as usize;
        s.captures_set_tab(tabs[next]);
        return;
    }
    if s.room == Room::Library && !s.settings_open && !s.downloads.open {
        if s.browsing_games() {
            crate::typecast::home(s);
        } else {
            s.open_all_games();
        }
        return;
    }
    if s.room == Room::Music {
        // Cycle the tabs the dock actually shows (New/Radio only when they exist, library
        // sections included) so the shoulder buttons always land on a highlighted tab.
        let tabs = crate::music::dock_tab_items(s);
        if !tabs.is_empty() {
            let active = crate::music::dock_tab_selected(s);
            let cur = tabs
                .iter()
                .position(|(value, _)| *value == active)
                .unwrap_or(0);
            let next = (cur as isize + delta).rem_euclid(tabs.len() as isize) as usize;
            crate::music::activate_dock_tab(s, tabs[next].0);
        }
    }
}

#[cfg(windows)]
pub fn start_polling(on_action: impl Fn(GamepadAction) + Send + 'static) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, PCWSTR};

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct XInputGamepad {
        buttons: u16,
        left_trigger: u8,
        right_trigger: u8,
        thumb_lx: i16,
        thumb_ly: i16,
        thumb_rx: i16,
        thumb_ry: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct XInputState {
        packet_number: u32,
        gamepad: XInputGamepad,
    }

    type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

    const BTN_START: u16 = 0x0010;
    const BTN_BACK: u16 = 0x0020;
    const LB: u16 = 0x0100;
    const RB: u16 = 0x0200;
    const BTN_A: u16 = 0x1000;
    const BTN_B: u16 = 0x2000;
    const BTN_X: u16 = 0x4000;
    const BTN_Y: u16 = 0x8000;
    const TRIGGER_THRESHOLD: u8 = 128;

    std::thread::Builder::new()
        .name("exo-gamepad".into())
        .spawn(move || {
            let dll: Vec<u16> = OsStr::new("xinput1_4.dll\0").encode_wide().collect();
            let Ok(module) = (unsafe { LoadLibraryW(PCWSTR(dll.as_ptr())) }) else {
                return;
            };
            let proc =
                unsafe { GetProcAddress(module, PCSTR(c"XInputGetState".as_ptr().cast::<u8>())) };
            let Some(raw_fn) = proc else {
                return;
            };
            let get_state: XInputGetStateFn = unsafe { std::mem::transmute(raw_fn) };

            let mut connected = false;
            let mut active_slot: u32 = 0;
            let mut idle_probes: u32 = 0;
            let mut was_focused = is_window_focused();
            let mut last_seen_gen = window_focus_gen();
            let mut prev_buttons: u16 = 0;
            let mut prev_lt = false;
            let mut prev_rt = false;
            let mut repeater = DirRepeater::default();
            let mut last_packet: u32 = 0;
            let mut last_activity = Instant::now();

            loop {
                let focused_before = is_window_focused();
                let gen_before = window_focus_gen();
                if !focused_before {
                    was_focused = false;
                    last_seen_gen = gen_before;
                    idle_probes = 0;
                    prev_buttons = 0;
                    prev_lt = false;
                    prev_rt = false;
                    repeater.reset();
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }

                let mut state = XInputState::default();
                let mut found = false;
                if connected {
                    if unsafe { get_state(active_slot, &mut state) } == 0 {
                        found = true;
                    } else {
                        for slot in 0..4u32 {
                            if slot != active_slot && unsafe { get_state(slot, &mut state) } == 0 {
                                active_slot = slot;
                                found = true;
                                break;
                            }
                        }
                    }
                } else {
                    let (probe_slots, _) = disconnected_probe_plan(idle_probes);
                    for slot in 0..probe_slots {
                        if unsafe { get_state(slot, &mut state) } == 0 {
                            active_slot = slot;
                            found = true;
                            break;
                        }
                    }
                }

                if found != connected {
                    connected = found;
                    idle_probes = 0;
                    prev_buttons = state.gamepad.buttons;
                    prev_lt = state.gamepad.left_trigger >= TRIGGER_THRESHOLD;
                    prev_rt = state.gamepad.right_trigger >= TRIGGER_THRESHOLD;
                    repeater.reset();
                    last_packet = state.packet_number;
                    last_activity = Instant::now();
                    on_action(GamepadAction::Connected(connected));
                }

                if !connected {
                    let (_, sleep_ms) = disconnected_probe_plan(idle_probes);
                    idle_probes = idle_probes.saturating_add(1);
                    std::thread::sleep(Duration::from_millis(sleep_ms));
                    continue;
                }

                let b = state.gamepad.buttons;
                let lt = state.gamepad.left_trigger >= TRIGGER_THRESHOLD;
                let rt = state.gamepad.right_trigger >= TRIGGER_THRESHOLD;
                let focused_after = is_window_focused();
                let gen_after = window_focus_gen();
                if !was_focused
                    || !should_emit_gamepad_sample(
                        focused_before,
                        gen_before,
                        focused_after,
                        gen_after,
                        last_seen_gen,
                    )
                {
                    was_focused = focused_after;
                    last_seen_gen = gen_after;
                    prev_buttons = b;
                    prev_lt = lt;
                    prev_rt = rt;
                    repeater.reset();
                    last_packet = state.packet_number;
                    std::thread::sleep(Duration::from_millis(16));
                    continue;
                }

                let pressed = b & !prev_buttons;
                prev_buttons = b;

                if lt && !prev_lt {
                    on_action(GamepadAction::PrevTab);
                }
                if rt && !prev_rt {
                    on_action(GamepadAction::NextTab);
                }
                prev_lt = lt;
                prev_rt = rt;

                if pressed & LB != 0 {
                    on_action(GamepadAction::PrevRoom);
                }
                if pressed & RB != 0 {
                    on_action(GamepadAction::NextRoom);
                }
                if pressed & BTN_A != 0 {
                    on_action(GamepadAction::Confirm);
                }
                if pressed & BTN_B != 0 {
                    on_action(GamepadAction::Back);
                }
                if pressed & BTN_X != 0 {
                    on_action(GamepadAction::QuickPlay);
                }
                if pressed & (BTN_Y | BTN_BACK) != 0 {
                    on_action(GamepadAction::Search);
                }
                if pressed & BTN_START != 0 {
                    on_action(GamepadAction::Settings);
                }

                let (dpad_dx, dpad_dy) = decode_dpad_axes(b);
                let dir = combine_dir(
                    dpad_dx,
                    dpad_dy,
                    state.gamepad.thumb_lx,
                    state.gamepad.thumb_ly,
                );

                let now = Instant::now();
                if state.packet_number != last_packet || b != 0 || lt || rt || dir != (0, 0) {
                    last_packet = state.packet_number;
                    last_activity = now;
                }
                if let Some(act) = repeater.step(dir, now) {
                    on_action(act);
                }

                let poll_ms = if now.duration_since(last_activity) >= Duration::from_secs(2) {
                    100
                } else {
                    16
                };
                std::thread::sleep(Duration::from_millis(poll_ms));
            }
        })
        .ok();
}

pub(crate) fn disconnected_probe_plan(idle_probes: u32) -> (u32, u64) {
    let slots = if idle_probes < 4 || idle_probes.is_multiple_of(4) {
        4
    } else {
        1
    };
    let sleep_ms = match idle_probes {
        0..=3 => 500,
        4..=11 => 1000,
        _ => 2000,
    };
    (slots, sleep_ms)
}

#[cfg(not(windows))]
pub fn start_polling(_on_action: impl Fn(GamepadAction) + Send + 'static) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media_state::MusicNav;

    #[test]
    fn disconnected_probe_plan_backs_off_empty_slots_and_interval() {
        assert_eq!(disconnected_probe_plan(0), (4, 500));
        assert_eq!(disconnected_probe_plan(3), (4, 500));
        assert_eq!(disconnected_probe_plan(4), (4, 1000));
        assert_eq!(disconnected_probe_plan(5), (1, 1000));
        assert_eq!(disconnected_probe_plan(8), (4, 1000));
        assert_eq!(disconnected_probe_plan(12), (4, 2000));
        assert_eq!(disconnected_probe_plan(13), (1, 2000));
        assert_eq!(disconnected_probe_plan(15), (1, 2000));
        assert_eq!(disconnected_probe_plan(16), (4, 2000));
    }

    #[test]
    fn gamepad_hints_match_react() {
        let settings_hints = hints_for(GamepadKind::Xbox, Room::Settings, false);
        assert_eq!(settings_hints[0], ("LT/RT".into(), "Sections"));
        let overlay_hints = hints_for(GamepadKind::Xbox, Room::Library, true);
        assert_eq!(overlay_hints[1], ("X".into(), "Play"));
        let ps_music = hints_for(GamepadKind::PlayStation, Room::Music, false);
        assert_eq!(ps_music[0], ("L1/R1".into(), "Rooms"));
        assert_eq!(ps_music[1], ("L2/R2".into(), "Tabs"));
        assert_eq!(ps_music[2], ("Square".into(), "Play/Pause"));
        assert_eq!(
            detect_gamepad_kind("DualSense Wireless Controller"),
            GamepadKind::PlayStation
        );
        assert_eq!(
            detect_gamepad_kind("Nintendo Switch Pro Controller"),
            GamepadKind::Nintendo
        );
        assert_eq!(
            detect_gamepad_kind("Xbox Wireless Controller"),
            GamepadKind::Xbox
        );
    }

    #[test]
    fn cycle_room_subtab_cycles_settings_captures_and_music() {
        let mut s = AppState::default();
        s.media.captures_ui.open = true;
        s.media.captures_ui.tab = "all".into();
        cycle_room_subtab(&mut s, 1);
        assert_eq!(s.media.captures_ui.tab, "clips");
        cycle_room_subtab(&mut s, -1);
        assert_eq!(s.media.captures_ui.tab, "all");
        s.media.captures_ui.open = false;

        s.room = Room::Music;
        s.media.music_nav = MusicNav::Home;
        let tabs = crate::music::dock_tab_items(&s);
        assert!(tabs.len() >= 2);
        cycle_room_subtab(&mut s, 1);
        assert_eq!(
            crate::music::dock_tab_selected(&s),
            tabs[1].0,
            "LB lands on the next tab the dock shows, not a hardcoded page"
        );
        cycle_room_subtab(&mut s, -1);
        assert_eq!(crate::music::dock_tab_selected(&s), "home");
        // The hidden duplicate tabs never come back through the shoulder buttons.
        s.media.music_browse_duplicate = Some(true);
        assert!(
            !crate::music::dock_tab_items(&s)
                .iter()
                .any(|(v, _)| *v == "new")
        );
        cycle_room_subtab(&mut s, 1);
        assert_ne!(crate::music::dock_tab_selected(&s), "new");
    }

    #[test]
    fn stick_direction_uses_radial_deadzone_and_dominant_axis() {
        assert_eq!(stick_direction(0, 0), (0, 0));
        assert_eq!(stick_direction(6000, 6000), (0, 0));
        assert_eq!(stick_direction(7000, 20000), (0, -1));
        assert_eq!(stick_direction(-7000, -20000), (0, 1));
        assert_eq!(stick_direction(22000, 10000), (1, 0));
        assert_eq!(stick_direction(-22000, -10000), (-1, 0));
    }

    #[test]
    fn dir_repeater_honors_initial_delay_then_repeat_cadence() {
        let mut rep = DirRepeater::default();
        let t0 = Instant::now();
        assert_eq!(rep.step((1, 0), t0), Some(GamepadAction::Right));
        assert_eq!(rep.step((1, 0), t0 + Duration::from_millis(180)), None);
        assert_eq!(rep.step((1, 0), t0 + Duration::from_millis(339)), None);
        let t1 = t0 + Duration::from_millis(DIR_INITIAL_DELAY_MS);
        assert_eq!(rep.step((1, 0), t1), Some(GamepadAction::Right));
        assert_eq!(rep.step((1, 0), t1 + Duration::from_millis(80)), None);
        let t2 = t1 + Duration::from_millis(DIR_REPEAT_MS);
        assert_eq!(rep.step((1, 0), t2), Some(GamepadAction::Right));
        assert_eq!(rep.step((0, 0), t2 + Duration::from_millis(16)), None);
        assert_eq!(
            rep.step((0, 1), t2 + Duration::from_millis(32)),
            Some(GamepadAction::Down)
        );
    }

    #[test]
    fn v7_gamepad_quickplay_in_music_does_not_launch_library_game() {
        let mut s = AppState::with_demo_games();
        s.room = Room::Music;
        let mut tx = rune::Tx::default();
        s.apply_gamepad_action(GamepadAction::QuickPlay, &mut tx);
        assert!(
            s.feedback.invoked.is_none(),
            "QuickPlay in Music must not launch a Library game"
        );
    }

    #[test]
    fn v7_gamepad_captures_owns_dpad_and_back_without_moving_library() {
        let mut s = AppState::with_demo_games();
        let initial_game = s.selected_game_id.clone();
        s.media.captures_ui.open = true;
        s.media.captures_ui.list = Some(exo_rpc::CaptureListReply {
            ok: true,
            present: true,
            items: ["c1", "c2", "c3", "c4", "c5"]
                .into_iter()
                .map(|id| exo_rpc::CaptureItemDto {
                    id: id.into(),
                    kind: "screenshot".into(),
                    game: "Elden Ring".into(),
                    name: id.into(),
                    ..Default::default()
                })
                .collect(),
            total: 5,
            screenshots: 5,
            ..Default::default()
        });
        s.media.captures_ui.selected_id = Some("c1".into());
        let mut tx = rune::Tx::default();

        s.apply_gamepad_action(GamepadAction::Right, &mut tx);
        assert_eq!(s.media.captures_ui.selected_id.as_deref(), Some("c2"));
        assert_eq!(
            s.selected_game_id, initial_game,
            "Library selection must not move while Captures is open"
        );

        s.apply_gamepad_action(GamepadAction::Down, &mut tx);
        assert_eq!(s.media.captures_ui.selected_id.as_deref(), Some("c5"));
        assert_eq!(s.selected_game_id, initial_game);

        s.apply_gamepad_action(GamepadAction::Back, &mut tx);
        assert!(!s.media.captures_ui.open, "Back must close Captures");
    }

    #[test]
    fn dpad_stays_on_the_game_until_back_returns_to_the_filmstrip() {
        let mut s = AppState::with_demo_games();
        let initial_game = s.selected_game_id.clone();
        let mut tx = rune::Tx::default();
        for action in [
            GamepadAction::Right,
            GamepadAction::Down,
            GamepadAction::Left,
        ] {
            s.apply_gamepad_action(action, &mut tx);
            assert_eq!(s.selected_game_id, initial_game);
        }
        s.apply_gamepad_action(GamepadAction::Back, &mut tx);
        assert!(crate::typecast::active(&s));
        s.apply_gamepad_action(GamepadAction::Down, &mut tx);
        assert_ne!(s.selected_game_id, initial_game);
    }
}
