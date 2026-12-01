use crate::clients_gate::clients_step_view;
use crate::settings_account::account_step_view;
use crate::settings_state::{
    backup_day_label, clients_offered, format_bytes_short, junk_total_bytes, junk_worth,
    leftover_summary_words, today_utc_ymd,
};
use crate::state::{AppState, HostStatus, Room};
use exo_kit::{
    BG, Btn, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn, MOTION_IN, MOTION_OUT, PRESS_SCALE,
    PRIMARY_FG, RADIUS_COVER, RADIUS_PILL, RADIUS_SMALL, Switch, TRANSPARENT, bad, exo_mark,
    fg_secondary, fg_tertiary, floating_panel, focus_ring_color, good, hairline, hover_fill,
    icon_chat, icon_check, icon_chevron_left, icon_close, icon_gamepad, icon_headphones,
    icon_keyboard, icon_library, icon_microphone, icon_mouse, icon_music, icon_search,
    icon_settings, icon_shield, icon_sparkles, icon_store, modal_card_transition, on_art_fill,
    placeholder_fill, pressed_fill, progress_bar_fill, scaled, scrim_fill, store_logo_or_fallback,
    type_body, type_detail, type_page_title, type_title,
};
use rune::{
    Align, Color, Cursor, El, ScrollFade, ScrollSpec, Side, SpringPair, SurfaceFit, Transition,
    col, el, row, text,
};
use serde_json::json;
use std::collections::VecDeque;

use exo_rpc::METHOD_SETTINGS_SET;
#[cfg(windows)]
use exo_rpc::{
    METHOD_BACKUP_STATUS, METHOD_CLIENTS_STATUS, METHOD_SYSTEM_TUNING, SystemTuningState,
};

pub const STAGES: usize = 6;
pub const STAGE_TITLES: [&str; STAGES] = [
    "Welcome",
    "Accounts & stores",
    "Devices",
    "PC defaults",
    "Live tour",
    "Done",
];
const ACCOUNT_STAGE: usize = 1;
const TOUR_STAGE: usize = 4;
const DONE_STAGE: usize = 5;
const TRACK_H: f32 = 64.0;

#[derive(Clone, Copy)]
enum TourIcon {
    New,
    Library,
    Search,
    Store,
    Discord,
    Music,
    Devices,
    ExoAi,
    Settings,
}

#[derive(Clone, Copy)]
struct TourStepSpec {
    id: &'static str,
    title: &'static str,
    body: &'static str,
    hint: Option<&'static str>,
    shortcut: Option<&'static str>,
    room: Room,
    anchor: Option<(&'static str, Align)>,
    icon: TourIcon,
}

const TOUR_STEPS: [TourStepSpec; 9] = [
    TourStepSpec {
        id: "welcome",
        title: "Welcome to Exo",
        body: "Games, chat, music, devices and Windows settings live in one app. Take a short tour through each room, or skip it.",
        hint: Some("You can replay this tour anytime from Settings or Ctrl+K."),
        shortcut: None,
        room: Room::Library,
        anchor: None,
        icon: TourIcon::New,
    },
    TourStepSpec {
        id: "library",
        title: "One library",
        body: "Steam, Epic, GOG, Riot, Xbox, and local installs sit on one poster deck. Hover or use arrow keys and controller sticks to browse, and open the menu on any game for details, upscalers, and properties.",
        hint: None,
        shortcut: Some("Ctrl+1"),
        room: Room::Library,
        anchor: Some(("nav-library", Align::Center)),
        icon: TourIcon::Library,
    },
    TourStepSpec {
        id: "search",
        title: "Jump anywhere in two keystrokes",
        body: "Search launches games, switches rooms, opens any setting, and pulls up your notes without touching the mouse.",
        hint: None,
        shortcut: Some("Ctrl+K"),
        room: Room::Library,
        anchor: Some(("search-capsule", Align::Start)),
        icon: TourIcon::Search,
    },
    TourStepSpec {
        id: "store",
        title: "Store, wishlist, and gifts",
        body: "Explore trending shelves, inspect game pages and specs, track your wishlist, and claim waiting store gifts in one place.",
        hint: None,
        shortcut: Some("Ctrl+2"),
        room: Room::Store,
        anchor: Some(("nav-store", Align::Center)),
        icon: TourIcon::Store,
    },
    TourStepSpec {
        id: "discord",
        title: "Built-in Discord client",
        body: "DMs, pinned chats, servers, voice calls, soundboard, and Go Live run natively inside Exo. Active calls float in a compact top-bar island whenever you switch rooms.",
        hint: None,
        shortcut: Some("Ctrl+3"),
        room: Room::Discord,
        anchor: Some(("nav-discord", Align::Center)),
        icon: TourIcon::Discord,
    },
    TourStepSpec {
        id: "music",
        title: "Music and Immersive mode",
        body: "Control Spotify, Apple Music, or YouTube Music from one player with queue, EQ, and synced lyrics. Press F while listening to fill the screen in Immersive mode.",
        hint: None,
        shortcut: Some("F"),
        room: Room::Music,
        anchor: Some(("nav-music", Align::Center)),
        icon: TourIcon::Music,
    },
    TourStepSpec {
        id: "devices",
        title: "Devices in one place",
        body: "Tune Exo Mouse, Wooting rapid trigger, headset EQ and controller stick calibration in one room.",
        hint: None,
        shortcut: Some("Ctrl+5"),
        room: Room::Devices,
        anchor: Some(("nav-devices", Align::Center)),
        icon: TourIcon::Devices,
    },
    TourStepSpec {
        id: "exoai",
        title: "PC and Apps",
        body: "Run Auto tune, update GPU and chipset drivers, inspect shaders and storage, or switch to Apps to clean leftovers and Windows startup clutter.",
        hint: None,
        shortcut: Some("Ctrl+6"),
        room: Room::ExoAi,
        anchor: Some(("nav-exo-ai", Align::Center)),
        icon: TourIcon::ExoAi,
    },
    TourStepSpec {
        id: "settings",
        title: "Set up Exo",
        body: "Connect your game stores, sync Riot hours automatically, customize text size or Liquid Glass, and replay this tour anytime from Settings \u{203a} About.",
        hint: None,
        shortcut: Some("Ctrl+,"),
        room: Room::Library,
        anchor: Some(("nav-settings", Align::End)),
        icon: TourIcon::Settings,
    },
];
const KNOWN_STORES: [&str; 9] = [
    "steam",
    "epic",
    "gog",
    "riot",
    "xbox",
    "ea",
    "ubisoft",
    "battlenet",
    "roblox",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StageState {
    #[default]
    Pending,
    Done,
    Skipped,
}

impl StageState {
    fn pref(self) -> &'static str {
        match self {
            StageState::Pending => "pending",
            StageState::Done => "done",
            StageState::Skipped => "skipped",
        }
    }

    fn parse(raw: &str) -> Self {
        match raw {
            "done" => StageState::Done,
            "skipped" => StageState::Skipped,
            _ => StageState::Pending,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetupFlow {
    pub loaded: bool,
    pub open: bool,
    pub stage: usize,
    pub states: [StageState; STAGES],
    pub beat: Option<usize>,
    pub beat_met_at: Option<f64>,
    pub tour_from_setup: bool,
    pub return_to: Option<usize>,
    pub picks: Option<Vec<String>>,
    pub applying: bool,
    pub runtimes: crate::setup_runtimes::SetupRuntimes,
}

impl SetupFlow {
    pub fn first_run() -> Self {
        Self {
            loaded: true,
            open: true,
            ..Self::default()
        }
    }

    pub fn apply_pref(&mut self, raw: &str) {
        for (i, part) in raw.split(',').take(STAGES).enumerate() {
            self.states[i] = StageState::parse(part.trim());
        }
        self.stage = self.resume_index();
    }

    fn to_pref(&self) -> String {
        self.states
            .iter()
            .map(|st| st.pref())
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn resume_index(&self) -> usize {
        self.states[..DONE_STAGE]
            .iter()
            .position(|st| *st != StageState::Done)
            .unwrap_or(DONE_STAGE)
    }
}

impl AppState {
    pub fn setup_resume(&mut self) {
        self.palette_open = false;
        self.setup.open = true;
        self.setup.beat = None;
        self.setup.beat_met_at = None;
        self.setup.return_to = None;
        self.setup.stage = self.setup.resume_index();
        self.setup_enter_stage();
        self.setup_persist(false);
    }

    pub(crate) fn setup_enter_stage(&mut self) {
        match self.setup.stage {
            1 => {
                self.load_pc_devices();
                self.load_settings_room();
                self.load_backup_and_clients();
                self.wp4_load_settings_all();
                self.wp4_load_cleanup();
                self.setup_load_runtimes();
            }
            0 => {
                self.load_pc_devices();
                self.load_settings_room();
                self.wp4_load_backup_status();
                self.wp4_load_clients_status(false);
                self.wp4_load_account_overview();
            }
            2 => self.load_pc_devices(),
            3 => {
                self.load_pc_exo_ai();
                self.load_pc_drives();
                self.load_settings_room();
                self.wp4_load_cleanup();
            }
            _ => {}
        }
    }

    fn setup_go_stage(&mut self, stage: usize) {
        if self.setup.stage == ACCOUNT_STAGE && stage > ACCOUNT_STAGE {
            #[cfg(windows)]
            self.call_host_async(
                "exoAccount.markAsked",
                json!({}),
                |_, _: Result<serde_json::Value, String>| {},
            );
        }
        self.setup.stage = stage.min(DONE_STAGE);
        self.setup_enter_stage();
        self.setup_persist(false);
    }

    pub fn setup_go(&mut self, stage: usize) {
        self.setup.open = true;
        self.setup_go_stage(stage);
    }

    pub fn setup_go_complete(&mut self) {
        self.setup.states[..TOUR_STAGE + 1].fill(StageState::Done);
        self.setup_go(DONE_STAGE);
    }

    pub fn setup_back(&mut self) {
        self.setup_go_stage(self.setup.stage.saturating_sub(1));
    }

    pub fn setup_next(&mut self) {
        let stage = self.setup.stage;
        if stage == TOUR_STAGE {
            self.setup_start_beats();
            return;
        }
        if stage < DONE_STAGE {
            self.setup.states[stage] = StageState::Done;
        }
        self.setup_go_stage(stage + 1);
    }

    pub fn setup_skip_stage(&mut self) {
        let stage = self.setup.stage;
        if stage == TOUR_STAGE {
            self.setup.states[TOUR_STAGE] = StageState::Skipped;
            self.setup_go_stage(DONE_STAGE);
            return;
        }
        if stage < TOUR_STAGE {
            self.setup.states[stage] = StageState::Skipped;
        }
        self.setup_go_stage(stage + 1);
    }

    pub fn setup_skip_all(&mut self) {
        for st in self.setup.states[..DONE_STAGE].iter_mut() {
            if *st == StageState::Pending {
                *st = StageState::Skipped;
            }
        }
        self.setup.open = false;
        self.setup.beat = None;
        self.room = Room::Library;
        self.setup_persist(true);
    }

    pub fn setup_finish(&mut self, room: Room) {
        self.setup.open = false;
        if room == Room::Settings {
            self.open_settings();
        } else {
            self.room = room;
        }
        self.setup_persist(true);
    }

    pub fn setup_return(&mut self) {
        self.setup.open = true;
        self.setup.stage = self.setup.return_to.take().unwrap_or(2);
        self.setup_enter_stage();
    }

    fn load_backup_and_clients(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let h1 = handle.clone();
            rpc.call::<_, exo_rpc::BackupStatus>(METHOD_BACKUP_STATUS, &json!({}), move |res| {
                if let Ok(backup) = res {
                    h1.update(move |s, _| s.pc.backup = Some(backup));
                }
            });
            rpc.call::<_, exo_rpc::ClientsStatus>(METHOD_CLIENTS_STATUS, &json!({}), move |res| {
                if let Ok(clients) = res {
                    handle.update(move |s, _| s.pc.clients = Some(clients));
                }
            });
        }
    }

    pub fn setup_open_device(&mut self, id: String) {
        self.setup.return_to = Some(2);
        self.setup.open = false;
        self.pc.selected_device_id = Some(id);
        self.switch_room(Room::Devices);
        self.load_pc_devices();
    }

    fn setup_start_beats(&mut self) {
        self.setup.tour_from_setup = true;
        self.begin_tour();
    }

    pub fn start_tour(&mut self) {
        self.setup.tour_from_setup = false;
        self.begin_tour();
    }

    fn begin_tour(&mut self) {
        self.palette_open = false;
        self.key_modal_open = false;
        self.open_game_id = None;
        self.store_game = None;
        self.setup.open = false;
        self.setup.return_to = None;
        self.setup.beat_met_at = None;
        self.setup.beat = Some(0);
        self.switch_room(Room::Library);
    }

    pub fn setup_beat_skip(&mut self) {
        self.tour_next();
    }

    pub fn tour_next(&mut self) {
        let Some(step) = self.setup.beat else {
            return;
        };
        if step + 1 >= TOUR_STEPS.len() {
            self.finish_tour();
            return;
        }
        self.tour_go(step + 1);
    }

    pub fn tour_back(&mut self) {
        let Some(step) = self.setup.beat else {
            return;
        };
        if step > 0 {
            self.tour_go(step - 1);
        }
    }

    pub fn tour_go(&mut self, index: usize) {
        let step = index.min(TOUR_STEPS.len() - 1);
        self.setup.beat = Some(step);
        self.setup.beat_met_at = None;
        let room = TOUR_STEPS[step].room;
        if self.room != room {
            self.switch_room(room);
        }
        if room == Room::Devices {
            self.pc.selected_device_id = None;
            self.load_pc_devices();
        }
    }

    pub fn finish_tour(&mut self) {
        let completed_all = self.setup.beat.is_some_and(|b| b + 1 >= TOUR_STEPS.len());
        self.setup.beat = None;
        self.setup.beat_met_at = None;
        if std::mem::take(&mut self.setup.tour_from_setup) {
            self.setup.states[TOUR_STAGE] = if completed_all {
                StageState::Done
            } else {
                StageState::Skipped
            };
            self.setup.open = true;
            self.setup.stage = DONE_STAGE;
        }
        self.setup_persist(true);
    }

    pub fn setup_tick(&mut self, _now: f64) -> bool {
        let mut changed = false;
        if self.setup.stage == 3
            && self.setup.picks.is_none()
            && let Some(tuning) = self.pc.tuning.as_ref()
        {
            self.setup.picks = Some(
                tuning
                    .items
                    .iter()
                    .filter(|item| !item.opt_in)
                    .map(|item| item.key.clone())
                    .collect(),
            );
            changed = true;
        }
        changed
    }

    pub fn effective_setup_picks(&self) -> Vec<String> {
        if let Some(ref picks) = self.setup.picks {
            return picks.clone();
        }
        let Some(ref tuning) = self.pc.tuning else {
            return Vec::new();
        };
        let active: Vec<String> = tuning
            .items
            .iter()
            .filter(|i| i.on)
            .map(|i| i.key.clone())
            .collect();
        if !active.is_empty() {
            active
        } else {
            tuning.items.iter().map(|i| i.key.clone()).collect()
        }
    }

    pub fn toggle_setup_pick(&mut self, key: &str) {
        if self.setup.picks.is_none() {
            self.setup.picks = Some(self.effective_setup_picks());
        }
        let picks = self.setup.picks.get_or_insert_with(Vec::new);
        if let Some(pos) = picks.iter().position(|k| k == key) {
            picks.remove(pos);
        } else {
            picks.push(key.to_string());
        }
    }

    pub fn apply_setup_picks(&mut self) {
        if self.setup.applying {
            return;
        }
        let picks = self.effective_setup_picks();
        let Some(tuning) = self.pc.tuning.as_ref() else {
            return;
        };
        let queue: VecDeque<(String, bool)> = tuning
            .items
            .iter()
            .filter(|item| picks.contains(&item.key) != item.on)
            .map(|item| (item.key.clone(), picks.contains(&item.key)))
            .collect();
        if queue.is_empty() {
            self.notice = Some("Nothing to change: these match what’s already on.".into());
            return;
        }
        self.setup.applying = true;
        self.run_setup_tuning(queue);
    }

    fn run_setup_tuning(&mut self, mut queue: VecDeque<(String, bool)>) {
        let Some((key, on)) = queue.pop_front() else {
            self.setup.applying = false;
            self.notice = Some("Windows settings applied from setup.".into());
            return;
        };
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let action = if on { "on" } else { "off" };
            rpc.call::<_, SystemTuningState>(
                METHOD_SYSTEM_TUNING,
                &json!({ "action": action, "item": key }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(tuning) => {
                            s.pc.tuning = Some(tuning);
                            s.run_setup_tuning(queue);
                        }
                        Err(err) => {
                            eprintln!("exo-ui: setup tuning failed: {err}");
                            s.setup.applying = false;
                            s.notice = Some("Couldn’t apply Windows settings. Try again.".into());
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        {
            let _ = (key, on, queue);
            self.setup.applying = false;
        }
    }

    pub fn setup_persist(&self, tour_seen: bool) {
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            let mut prefs = json!({ "setupProgress": self.setup.to_pref() });
            if tour_seen {
                prefs["tourSeen"] = json!(1);
            }
            rpc.call_raw(METHOD_SETTINGS_SET, &json!({ "uiPrefs": prefs }), |_| {});
        }
        #[cfg(not(windows))]
        let _ = tour_seen;
    }
}

fn gpu_label(s: &AppState) -> String {
    s.pc.system_about
        .as_ref()
        .and_then(|a| a.gpu.clone())
        .or_else(|| s.pc.gpu_short_name.clone())
        .unwrap_or_else(|| "This PC".into())
}

fn store_count(s: &AppState, id: &str) -> usize {
    s.games
        .iter()
        .filter(|g| {
            g.store.eq_ignore_ascii_case(id)
                || g.stores.iter().any(|st| st.eq_ignore_ascii_case(id))
        })
        .count()
}

fn store_ids(s: &AppState) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for game in &s.games {
        let id = if game.store.is_empty() {
            game.stores.first().cloned().unwrap_or_default()
        } else {
            game.store.clone()
        };
        if !id.is_empty() && !ids.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
            ids.push(id.to_ascii_lowercase());
        }
    }
    ids
}

fn installed_count(s: &AppState) -> usize {
    s.games.iter().filter(|g| g.installed).count()
}

fn device_count(s: &AppState) -> usize {
    s.pc.devices.as_ref().map_or(0, |d| d.devices.len())
}

fn count_word(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn stage_sub(s: &AppState, stage: usize) -> String {
    match stage {
        0 => "Instant local scan".into(),
        1 => format!(
            "{} · {}",
            count_word(store_ids(s).len(), "store", "stores"),
            count_word(s.games.len(), "game", "games"),
        ),
        2 => match device_count(s) {
            0 => "Looking for devices".into(),
            n => count_word(n, "device", "devices"),
        },
        3 => gpu_label(s),
        4 => "3 hands-on actions".into(),
        _ => "Summary".into(),
    }
}

fn track_cell(s: &AppState, i: usize) -> El {
    let state = s.setup.states[i];
    let current = i == s.setup.stage;
    let pill = if current {
        None
    } else {
        match state {
            StageState::Done => Some(("Done", good().alpha(0.16), good())),
            StageState::Skipped => Some(("Skipped", fg_tertiary().alpha(0.2), fg_secondary())),
            StageState::Pending => None,
        }
    };
    let (dot_fill, dot_text) = match state {
        StageState::Done => (good(), BG),
        _ if current => (FG, PRIMARY_FG),
        _ => (fg_tertiary().alpha(0.18), fg_secondary()),
    };
    let dot = el()
        .size(22.0, 22.0)
        .radius(11.0)
        .fill(dot_fill)
        .center()
        .child(if state == StageState::Done {
            icon_check(12.0, dot_text)
        } else {
            text(format!("{}", i + 1))
                .font(type_detail())
                .color(dot_text)
        });
    let title_color = if current || state == StageState::Done {
        FG
    } else {
        fg_secondary()
    };
    let mut title_row = row().w_full().min_w(0.0).gap(6.0).center_y().child(
        text(STAGE_TITLES[i])
            .font(type_body())
            .color(title_color)
            .truncate()
            .shrink(),
    );
    if let Some((label, fill, color)) = pill {
        title_row = title_row.child(
            row()
                .h(18.0)
                .px(7.0)
                .radius(RADIUS_PILL)
                .fill(fill)
                .center_y()
                .child(text(label).font(type_detail()).color(color)),
        );
    }
    let labels = col()
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(title_row)
        .child(
            text(stage_sub(s, i))
                .font(type_detail())
                .color(fg_secondary())
                .truncate(),
        );
    let content = row()
        .w_full()
        .grow(1.0)
        .gap(10.0)
        .px(14.0)
        .center_y()
        .child(dot)
        .child(labels);
    let mut underline = el()
        .w_full()
        .h(2.0)
        .fill(if state == StageState::Done && !current {
            good()
        } else {
            hairline()
        });
    if current {
        underline = underline.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(FG)
                .matched("setup-stage-underline")
                .motion(MOTION_IN),
        );
    }
    col()
        .key(format!("setup-stage-{i}"))
        .role("tab")
        .label(STAGE_TITLES[i])
        .checked(current)
        .focus_selected(current)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .grow(1.0)
        .min_w(0.0)
        .h(TRACK_H)
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .on_press(move |s: &mut AppState| s.setup_go(i))
        .child(content)
        .child(underline)
}

fn track(s: &AppState) -> El {
    let mut tabs = row()
        .grow(1.0)
        .min_w(0.0)
        .h(TRACK_H)
        .gap(6.0)
        .role("tablist")
        .label("Setup stages")
        .focus_group();
    for i in 0..STAGES {
        tabs = tabs.child(track_cell(s, i));
    }
    let bar = row()
        .w_full()
        .h(TRACK_H)
        .pl(24.0)
        .pr(150.0)
        .gap(6.0)
        .center_y()
        .fill(BG)
        .child(
            row()
                .w(150.0)
                .gap(8.0)
                .center_y()
                .child(exo_mark(18.0, FG))
                .child(text("Exo").font(type_body()).color(FG))
                .child(text("Setup").font(type_body()).color(fg_secondary())),
        )
        .child(tabs)
        .child(
            Btn::quiet("setup-track-skip", "Skip setup")
                .on_press(|s: &mut AppState| s.setup_skip_all())
                .ml(12.0),
        );
    col()
        .w_full()
        .child(bar)
        .child(el().w_full().h(1.0).fill(hairline()))
}

fn pill(label: impl Into<String>, tint: Color, color: Color) -> El {
    row().child(
        row()
            .h(22.0)
            .px(9.0)
            .radius(RADIUS_PILL)
            .fill(tint)
            .center_y()
            .child(text(label.into()).font(type_detail()).color(color)),
    )
}

fn device_glyph(dev: &exo_rpc::PeripheralCard, size: f32) -> El {
    match dev.kind.as_str() {
        "keyboard" => icon_keyboard(size, fg_secondary()),
        "controller" => icon_gamepad(size, fg_secondary()),
        "audio" if is_microphone(dev) => icon_microphone(size, fg_secondary()),
        "audio" => icon_headphones(size, fg_secondary()),
        _ => icon_mouse(size, fg_secondary()),
    }
}

fn is_microphone(dev: &exo_rpc::PeripheralCard) -> bool {
    [dev.name.as_str(), dev.model.as_deref().unwrap_or("")]
        .iter()
        .any(|v| v.to_ascii_lowercase().contains("mic"))
}

fn device_maker_model(dev: &exo_rpc::PeripheralCard) -> String {
    [dev.maker.as_deref(), dev.model.as_deref()]
        .into_iter()
        .flatten()
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn bay_facts(dev: &exo_rpc::PeripheralCard) -> Vec<(&'static str, String)> {
    let mut facts = Vec::new();
    let kind_label = match dev.kind.as_str() {
        "mouse" => "Mouse · DPI, polling, profiles",
        "keyboard" => "Keyboard · rapid trigger, layouts",
        "headset" | "audio" => "Audio · output, Exo EQ",
        "microphone" => "Microphone · gain, voice cleanup",
        "controller" => "Controller · deadzone, calibration",
        _ => "Device · live profile",
    };
    facts.push(("Role", kind_label.into()));
    if let Some(c) = dev.connection.clone().filter(|c| !c.is_empty()) {
        facts.push(("Connection", c));
    }
    if let Some(b) = dev.battery {
        facts.push((
            "Battery",
            format!("{}%", (b * if b <= 1.0 { 100.0 } else { 1.0 }).round()),
        ));
    }
    if let Some(hz) = dev.polling_hz {
        facts.push(("Polling rate", format!("{hz} Hz")));
    }
    if let Some(l) = dev.layout.clone().filter(|v| !v.is_empty()) {
        facts.push(("Layout", l));
    }
    if let Some(c) = dev.color.clone().filter(|v| !v.is_empty()) {
        facts.push(("Color", c));
    }
    facts
}

fn stat_cell(value: String, caption: String) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .px(18.0)
        .py(14.0)
        .gap(4.0)
        .child(text(value).font(type_page_title()).color(FG).wrap())
        .child(
            text(caption)
                .font(type_detail())
                .color(fg_secondary())
                .wrap(),
        )
}

fn cover_pool(s: &AppState, scale: f32, installed_only: bool) -> Vec<rune::Image> {
    let mut games: Vec<_> = s
        .games
        .iter()
        .filter(|g| g.cover_url.is_some() && (!installed_only || g.installed))
        .collect();
    games.sort_by_key(|g| !g.installed);
    games
        .into_iter()
        .filter_map(|g| s.cover_image(g, scale))
        .take(24)
        .collect()
}

fn mosaic(s: &AppState, scale: f32) -> El {
    let covers = cover_pool(s, scale, false);
    let mut columns = row()
        .pin(Some(-160.0), Some(-160.0), Some(-160.0), Some(-160.0))
        .gap(12.0)
        .rotate(-0.14);
    for col_idx in 0..8usize {
        let mut column = col().grow(1.0).min_w(0.0).gap(12.0);
        for row_idx in 0..3usize {
            let idx = col_idx * 3 + row_idx;
            let mut cover = el()
                .w_full()
                .h(380.0)
                .radius(RADIUS_SMALL)
                .fill(fg_tertiary().alpha(0.12));
            if !covers.is_empty() {
                cover = cover.pixels_fit(covers[idx % covers.len()].pixels(), SurfaceFit::Fill);
            }
            column = column.child(cover);
        }
        columns = columns.child(column);
    }
    columns
}

fn welcome(s: &AppState, scale: f32) -> El {
    let installed = installed_count(s);
    let stores = store_ids(s);
    let devices =
        s.pc.devices
            .as_ref()
            .map(|d| d.devices.clone())
            .unwrap_or_default();
    let device_names = devices
        .iter()
        .take(5)
        .map(|d| d.name.clone())
        .collect::<Vec<_>>()
        .join(" · ");
    let gpu = gpu_label(s);
    let cpu =
        s.pc.system_about
            .as_ref()
            .and_then(|a| a.cpu.clone().or_else(|| a.processor.clone()))
            .unwrap_or_default();

    let shade = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(BG.alpha(0.80));

    let stats = col()
        .w(560.0)
        .child(
            row()
                .w_full()
                .child(stat_cell(
                    format!("{installed} installed"),
                    format!(
                        "{} indexed across {}",
                        count_word(s.games.len(), "game", "games"),
                        count_word(stores.len(), "store", "stores"),
                    ),
                ))
                .child(stat_cell(
                    count_word(devices.len(), "device", "devices"),
                    if device_names.is_empty() {
                        "Checking USB and audio".into()
                    } else {
                        device_names.clone()
                    },
                )),
        )
        .child(el().w_full().h(1.0).fill(hairline()))
        .child(row().w_full().child(stat_cell(gpu, cpu)).child(stat_cell(
            "~90 seconds".into(),
            "Guided setup · 5 seconds if skipped".into(),
        )))
        .child(el().w_full().h(1.0).fill(hairline()));

    let copy = col()
        .pin(Some(56.0), None, None, Some(56.0))
        .w(640.0)
        .gap(18.0)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(exo_mark(26.0, FG))
                .child(pill("Local scan complete", good().alpha(0.16), good())),
        )
        .child(text("Welcome to Exo").font(type_page_title()).color(FG))
        .child(
            text("Your installed games, store accounts, connected gear and PC defaults, ready in one continuous flow.")
                .font(type_body())
                .color(fg_secondary())
                .wrap(),
        )
        .child(stats)
        .child(
            row()
                .gap(10.0)
                .pt(6.0)
                .child(
                    Btn::primary("setup-start", "Start setup")
                        .on_press(|s: &mut AppState| s.setup_next()),
                )
                .child(
                    Btn::quiet("setup-welcome-skip", "Skip setup")
                        .on_press(|s: &mut AppState| s.setup_skip_all()),
                ),
        );

    let mut found_chips = row().gap(8.0).flex_wrap();
    for id in stores.iter().take(6) {
        found_chips = found_chips.child(
            row()
                .h(30.0)
                .px(10.0)
                .gap(6.0)
                .center_y()
                .radius(RADIUS_PILL)
                .fill(on_art_fill())
                .child(store_logo_or_fallback(id, 14.0))
                .child(
                    text(format!(
                        "{} · {}",
                        exo_rpc::types::store_label(id),
                        store_count(s, id)
                    ))
                    .font(type_detail())
                    .color(FG),
                ),
        );
    }
    let mut device_row = row().w_full().gap(8.0);
    for dev in devices.iter().take(5) {
        let photo =
            s.pc.device_images
                .get(&dev.id)
                .and_then(|u| s.device_image(u, scale));
        let media = match photo {
            Some(img) => el()
                .w_full()
                .h(64.0)
                .pixels_fit(img.pixels(), SurfaceFit::Fit),
            None => el()
                .w_full()
                .h(64.0)
                .center()
                .child(device_glyph(dev, 28.0)),
        };
        device_row = device_row.child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .padding(10.0)
                .gap(6.0)
                .radius(RADIUS_SMALL)
                .fill(on_art_fill())
                .child(media)
                .child(text(dev.name.clone()).font(type_detail()).color(FG).wrap()),
        );
    }
    let found = floating_panel("setup-found", 470.0)
        .pin(None, None, Some(24.0), Some(24.0))
        .padding(20.0)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Found on this PC").font(type_body()).color(FG))
                .child(pill("Read-only", fg_tertiary().alpha(0.2), fg_secondary())),
        )
        .child(found_chips)
        .child(device_row)
        .child(el().w_full().h(1.0).fill(hairline()))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(icon_shield(14.0, good()))
                .child(
                    text("Nothing downloads, installs, or changes on your PC or hardware until you confirm.")
                        .font(type_detail())
                        .color(fg_secondary())
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );

    el().w_full()
        .h_full()
        .child(mosaic(s, scale))
        .child(shade)
        .child(copy)
        .child(found)
}

fn store_row(s: &AppState, id: &str) -> El {
    let count = store_count(s, id);
    let state = if count > 0 {
        pill(
            format!(
                "Found · {count} {}",
                if count == 1 { "game" } else { "games" }
            ),
            good().alpha(0.16),
            good(),
        )
    } else {
        pill(
            "Not found on this PC",
            fg_tertiary().alpha(0.2),
            fg_secondary(),
        )
    };
    row()
        .w_full()
        .h(56.0)
        .px(4.0)
        .gap(12.0)
        .center_y()
        .child(store_logo_or_fallback(id, 22.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(exo_rpc::types::store_label(id))
                        .font(type_body())
                        .color(FG),
                )
                .child(
                    text(if count > 0 {
                        if count == 1 {
                            "1 game on this PC".into()
                        } else {
                            format!("{count} games on this PC")
                        }
                    } else {
                        "Install or sign in there, then run setup again".into()
                    })
                    .font(type_detail())
                    .color(fg_secondary())
                    .wrap(),
                ),
        )
        .child(state)
}

fn setup_restore_card(s: &AppState) -> Option<El> {
    let offer = s.pc.backup.as_ref()?.offer.as_ref()?;
    let today = today_utc_ymd();
    let day = backup_day_label(&offer.day, &today);
    let busy = s.wp4.restore_busy;
    let held = s.wp4.restore_held;
    let mut card = col()
        .key("setup-restore-card")
        .w_full()
        .padding(18.0)
        .gap(10.0)
        .child(text("Backup found").font(type_body()).color(FG))
        .child(
            text(format!(
                "Exo found a backup from {day}: your settings, library folders, collections, custom covers, playtime and notes. You sign in again afterward."
            ))
            .font(type_detail())
            .color(fg_secondary())
            .wrap(),
        );
    let mut actions = row().gap(8.0).center_y();
    let restore_btn = Btn::primary(
        "setup-restore-now",
        if busy { "Restoring…" } else { "Restore data" },
    )
    .disabled(busy || held)
    .on_press(|s: &mut AppState| s.wp4_restore_backup_offer());
    actions = actions.child(restore_btn);
    if !held {
        actions = actions.child(
            Btn::quiet("setup-restore-decline", "Start fresh")
                .disabled(busy)
                .on_press(|s: &mut AppState| s.wp4_decline_backup_offer()),
        );
    }
    card = card.child(actions);
    if let Some(ref msg) = s.wp4.restore_message {
        card = card.child(
            text(msg.text.clone())
                .font(type_detail())
                .color(if msg.error { bad() } else { fg_secondary() })
                .wrap(),
        );
    }
    Some(card)
}

fn setup_apps_card(s: &AppState) -> El {
    let active = s
        .wp4
        .web_prefs
        .as_ref()
        .and_then(|p| p.music_service.as_deref())
        .unwrap_or(s.media.music_service.id());
    let saving = s.wp4.web_prefs_saving;
    let choices = [
        ("spotify", "Spotify", "spotify"),
        ("apple", "Apple Music", "apple-music"),
        ("youtube", "YouTube Music", "youtube"),
    ];
    let mut tiles = row().w_full().gap(8.0);
    for (id, label, logo) in choices {
        let selected = active == id;
        let btn = if selected {
            Btn::primary(format!("setup-music-{id}"), label)
        } else {
            Btn::quiet(format!("setup-music-{id}"), label)
        }
        .icon(store_logo_or_fallback(logo, 15.0))
        .checked(selected)
        .disabled(saving)
        .on_press(move |s: &mut AppState| s.wp4_set_web_music_service(id))
        .grow(1.0);
        tiles = tiles.child(btn);
    }
    let mut card = col()
        .key("setup-apps-card")
        .w_full()
        .padding(18.0)
        .gap(10.0)
        .child(text("Music").font(type_body()).color(FG))
        .child(tiles);
    if let Some(ref err) = s.wp4.web_prefs_error {
        card = card.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
    }
    card
}

fn setup_cleanup_card(s: &AppState) -> Option<El> {
    let shown: Vec<&exo_rpc::ReplacedApp> = s
        .wp4
        .replaced_apps
        .iter()
        .filter(|app| s.wp4.replaced_listed.contains(&app.id))
        .collect();
    let has_junk =
        junk_worth(&s.wp4.junk_items) || s.wp4.junk_done.is_some() || s.wp4.junk_error.is_some();
    if shown.is_empty() && !has_junk {
        return None;
    }
    let mut card = col()
        .key("setup-cleanup-card")
        .w_full()
        .padding(18.0)
        .gap(10.0)
        .child(text("Clean up").font(type_body()).color(FG));

    for app in shown {
        let gone = !app.installed && app.leftovers == 0;
        let amount = format_bytes_short(app.bytes);
        let detail = if !app.installed && !gone {
            Some(format!(
                "Left behind: {}",
                leftover_summary_words(&app.found)
            ))
        } else {
            None
        };
        let err = s.wp4.replaced_errors.get(&app.id);
        let busy_other = s.wp4.replaced_busy.as_deref().is_some_and(|b| b != app.id);
        let confirming = s.wp4.replaced_confirm.as_deref() == Some(app.id.as_str());
        let id = app.id.clone();
        let name = app.name.clone();
        let ctrl = if gone {
            text("Removed").font(type_detail()).color(good())
        } else if confirming {
            let question = if app.installed {
                "Remove app?"
            } else {
                "Clear files?"
            };
            row()
                .gap(6.0)
                .center_y()
                .child(
                    Btn::quiet(format!("setup-clean-cancel-{id}"), "Cancel")
                        .on_press(|s: &mut AppState| s.wp4.replaced_confirm = None),
                )
                .child(
                    Btn::destructive(format!("setup-clean-go-{id}"), question)
                        .aria_label(format!("{question} {}", app.name))
                        .disabled(busy_other)
                        .on_press(move |s: &mut AppState| {
                            s.wp4_remove_replaced_app(id.clone(), name.clone())
                        }),
                )
        } else {
            let label = if app.installed {
                "Remove app"
            } else {
                "Clear files"
            };
            let mut r = row().gap(8.0).center_y();
            if app.installed && !amount.is_empty() {
                r = r.child(text(amount).font(type_detail()).color(fg_secondary()));
            }
            r.child(
                Btn::destructive(format!("setup-clean-{id}"), label)
                    .aria_label(format!("{label} {}", app.name))
                    .disabled(busy_other)
                    .on_press(move |s: &mut AppState| {
                        s.wp4.replaced_confirm = Some(id.clone());
                    }),
            )
        };
        let mut left = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(app.name.clone()).font(type_detail()).color(FG));
        if let Some(d) = detail {
            left = left.child(text(d).font(type_detail()).color(fg_secondary()).wrap());
        }
        if let Some(e) = err {
            left = left.child(text(e.clone()).font(type_detail()).color(bad()).wrap());
        }
        card = card.child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(10.0)
                .child(left)
                .child(ctrl),
        );
    }

    if has_junk {
        let total = format_bytes_short(junk_total_bytes(&s.wp4.junk_items));
        let mut left = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text("Junk files").font(type_detail()).color(FG));
        if s.wp4.junk_done.is_none() {
            left = left.child(
                text(total.clone())
                    .font(type_detail())
                    .color(fg_secondary()),
            );
        }
        if let Some(ref err) = s.wp4.junk_error {
            left = left.child(text(err.clone()).font(type_detail()).color(bad()).wrap());
        }
        let ctrl = if let Some(ref done) = s.wp4.junk_done {
            text(done.clone()).font(type_detail()).color(good())
        } else if s.wp4.junk_confirm {
            row()
                .gap(6.0)
                .center_y()
                .child(
                    Btn::quiet("setup-junk-cancel", "Cancel")
                        .on_press(|s: &mut AppState| s.wp4.junk_confirm = false),
                )
                .child(
                    Btn::destructive("setup-junk-go", format!("Delete {total}?"))
                        .disabled(s.wp4.junk_busy)
                        .on_press(|s: &mut AppState| s.wp4_clean_setup_junk()),
                )
        } else {
            Btn::destructive("setup-junk-clean", "Clean")
                .disabled(s.wp4.junk_busy)
                .on_press(|s: &mut AppState| s.wp4.junk_confirm = true)
        };
        card = card.child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(10.0)
                .child(left)
                .child(ctrl),
        );
    }

    Some(card)
}

fn accounts(s: &AppState) -> El {
    let found = store_ids(s);
    let mut list = col().w_full();
    let mut seen: Vec<String> = Vec::new();
    for id in found.iter().map(String::as_str).chain(KNOWN_STORES) {
        if seen.iter().any(|x| x == id) {
            continue;
        }
        seen.push(id.to_string());
        list = list
            .child(store_row(s, id))
            .child(el().w_full().h(1.0).fill(hairline()));
    }

    let mut side = col()
        .w(440.0)
        .h_full()
        .gap(14.0)
        .pb(20.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(20.0)))
        .child(
            col()
                .key("setup-account-card")
                .w_full()
                .padding(18.0)
                .gap(10.0)
                .child(text("Exo account").font(type_body()).color(FG))
                .child(account_step_view(s)),
        );

    if let Some(restore) = setup_restore_card(s) {
        side = side.child(restore);
    }

    if clients_offered(s.pc.clients.as_ref(), s.wp4.clients_failed) {
        side = side.child(
            col()
                .key("setup-clients-card")
                .w_full()
                .padding(18.0)
                .gap(10.0)
                .child(text("Game stores").font(type_body()).color(FG))
                .child(clients_step_view(s)),
        );
    }

    if let Some(runtimes) = crate::setup_runtimes::card_view(s) {
        side = side.child(runtimes);
    }

    side = side.child(setup_apps_card(s));

    if let Some(cleanup) = setup_cleanup_card(s) {
        side = side.child(cleanup);
    }

    row()
        .w_full()
        .h_full()
        .px(32.0)
        .pt(28.0)
        .gap(32.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .gap(12.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(20.0)))
                .child(text("Accounts & stores").font(type_page_title()).color(FG))
                .child(
                    text("Exo reads each store’s library from this PC. Sign-ins happen only when you press their button.")
                        .font(type_body())
                        .color(fg_secondary())
                        .wrap(),
                )
                .child(list),
        )
        .child(side)
}

fn bay(s: &AppState, i: usize, dev: &exo_rpc::PeripheralCard, fact_rows: usize, scale: f32) -> El {
    let photo =
        s.pc.device_images
            .get(&dev.id)
            .and_then(|u| s.device_image(u, scale));
    let media = match photo {
        Some(img) => el()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pixels_fit(img.pixels(), SurfaceFit::Fit),
        None => el()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .child(device_glyph(dev, 140.0)),
    };
    let mut facts = col()
        .w_full()
        .gap(8.0)
        .min_h(fact_rows as f32 * 22.0 + fact_rows.saturating_sub(1) as f32 * 8.0);
    for (label, value) in bay_facts(dev) {
        facts = facts.child(
            row()
                .w_full()
                .justify_between()
                .gap(12.0)
                .center_y()
                .child(text(label).font(type_detail()).color(fg_secondary()))
                .child(text(value).font(type_detail()).color(FG)),
        );
    }
    let maker_model = device_maker_model(dev);
    let mut head = row().w_full().justify_between().center_y().child(
        text(format!("{:02} · {}", i + 1, dev.kind))
            .font(type_detail())
            .color(fg_secondary()),
    );
    if let Some(conn) = dev.connection.clone().filter(|c| !c.is_empty()) {
        head = head.child(pill(conn, fg_tertiary().alpha(0.2), fg_secondary()));
    }
    let id = dev.id.clone();
    col()
        .key(format!("setup-bay-{i}"))
        .role("button")
        .label(format!("Open {}", dev.name))
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .grow(1.0)
        .min_w(0.0)
        .padding(18.0)
        .gap(10.0)
        .radius(RADIUS_COVER)
        .fill(BG)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .on_press(move |s: &mut AppState| s.setup_open_device(id.clone()))
        .child(head)
        .child(media)
        .child(el().w_full().h(1.0).fill(hairline()))
        .child(text(dev.name.clone()).font(type_body()).color(FG).wrap())
        .child(
            text(maker_model)
                .font(type_detail())
                .color(fg_secondary())
                .wrap()
                .min_h(18.0),
        )
        .child(facts)
}

fn devices(s: &AppState, scale: f32) -> El {
    let devices =
        s.pc.devices
            .as_ref()
            .map(|d| d.devices.clone())
            .unwrap_or_default();
    let body = if devices.is_empty() {
        el().w_full().grow(1.0).center().child(
            text(if s.pc.devices_loading {
                "Looking for devices…"
            } else {
                "No devices found on this PC yet. Connect one, then press Continue."
            })
            .font(type_body())
            .color(fg_secondary()),
        )
    } else {
        let mut bays = row().w_full().grow(1.0).gap(16.0);
        let fact_rows = devices
            .iter()
            .take(5)
            .map(|d| bay_facts(d).len())
            .max()
            .unwrap_or(0);
        for (i, dev) in devices.iter().take(5).enumerate() {
            bays = bays.child(bay(s, i, dev, fact_rows, scale));
        }
        bays
    };
    col()
        .w_full()
        .h_full()
        .px(32.0)
        .pt(28.0)
        .pb(24.0)
        .gap(18.0)
        .child(text("Devices").font(type_page_title()).color(FG))
        .child(
            text("Exo checked these on this PC. Each one opens its own settings, where nothing is written until you confirm.")
                .font(type_body())
                .color(fg_secondary())
                .wrap(),
        )
        .child(body)
}

fn fact(label: &str, value: String) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            text(label.to_string())
                .font(type_detail())
                .color(fg_secondary()),
        )
        .child(text(value).font(type_body()).color(FG).wrap())
}

fn spec_card(key: &'static str, title: &str, name: String, tag: String, facts: Vec<El>) -> El {
    let mut facts_row = row().w_full().gap(16.0);
    for f in facts {
        facts_row = facts_row.child(f);
    }
    let mut head = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(text(title.to_string()).font(type_body()).color(FG));
    if !tag.is_empty() {
        head = head.child(pill(tag, fg_tertiary().alpha(0.2), fg_secondary()));
    }
    col()
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .padding(18.0)
        .gap(12.0)
        .child(head)
        .child(text(name).font(type_title()).color(FG).wrap())
        .child(facts_row)
}

fn pc_cards(s: &AppState) -> El {
    let about = s.pc.system_about.clone().unwrap_or_default();
    let display = about.display.clone().or_else(|| s.pc.screen_label.clone());
    let gpu_name = about
        .gpu
        .clone()
        .or_else(|| s.pc.gpu_short_name.clone())
        .unwrap_or_else(|| "Checking graphics".into());
    let cpu_name = about
        .cpu
        .clone()
        .or_else(|| about.processor.clone())
        .unwrap_or_else(|| "Checking processor".into());
    let gpu = spec_card(
        "setup-card-gpu",
        "Graphics",
        gpu_name,
        display.clone().unwrap_or_default(),
        vec![
            fact(
                "Memory",
                about
                    .memory_gb
                    .map(|g| format!("{g:.0} GB"))
                    .unwrap_or_else(|| "Checking".into()),
            ),
            fact(
                "Display",
                display.clone().unwrap_or_else(|| "Checking".into()),
            ),
            fact(
                "Windows",
                about
                    .windows_version
                    .clone()
                    .unwrap_or_else(|| "Checking".into()),
            ),
        ],
    );
    let cpu = spec_card(
        "setup-card-cpu",
        "Processor",
        cpu_name,
        "CPU".into(),
        vec![
            fact(
                "RAM",
                match (about.memory_gb.or(about.ram_gb), about.memory_type.clone()) {
                    (Some(g), Some(t)) => format!("{g:.0} GB {t}"),
                    (Some(g), None) => format!("{g:.0} GB"),
                    _ => "Checking".into(),
                },
            ),
            fact(
                "Motherboard",
                about
                    .motherboard
                    .clone()
                    .unwrap_or_else(|| "Checking".into()),
            ),
            fact(
                "Windows",
                about.windows.clone().unwrap_or_else(|| "Checking".into()),
            ),
        ],
    );
    let drive = s.pc.drives.as_ref().and_then(|d| d.drives.first().cloned());
    let (disk_name, disk_tag) = match &drive {
        Some(d) => (d.model.clone(), d.kind.clone()),
        None => ("Checking drives".into(), String::new()),
    };
    let volumes = drive
        .as_ref()
        .map(|d| d.volumes.clone())
        .unwrap_or_default();
    let total: f64 = volumes.iter().map(|v| v.total_gb).sum();
    let free: f64 = volumes.iter().map(|v| v.free_gb).sum();
    let used_frac = if total > 0.0 {
        ((total - free) / total).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let disk_bar = progress_bar_fill(used_frac);
    let mut disk_head = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(text("Storage").font(type_body()).color(FG));
    if !disk_tag.is_empty() {
        disk_head = disk_head.child(pill(disk_tag, fg_tertiary().alpha(0.2), fg_secondary()));
    }
    let mut disk = col()
        .key("setup-card-disk")
        .grow(1.0)
        .min_w(0.0)
        .padding(18.0)
        .gap(12.0)
        .child(disk_head)
        .child(text(disk_name).font(type_title()).color(FG).wrap())
        .child(disk_bar);
    if total > 0.0 {
        disk = disk.child(
            text(format!("{free:.0} GB free of {total:.0} GB"))
                .key("setup-disk-free")
                .font(type_detail())
                .color(fg_secondary()),
        );
    }
    let net_name = about
        .network
        .clone()
        .unwrap_or_else(|| "Checking network".into());
    let net = spec_card(
        "setup-card-net",
        "Network & Windows",
        net_name,
        about
            .network_mbps
            .map(|m| format!("{m:.0} Mbps"))
            .unwrap_or_default(),
        vec![
            fact(
                "Windows",
                about.windows.clone().unwrap_or_else(|| "Checking".into()),
            ),
            fact(
                "Exo",
                about
                    .version
                    .clone()
                    .or_else(|| s.pc.update_check.as_ref().and_then(|u| u.current.clone()))
                    .map(|v| crate::whats_new::version_label(&v))
                    .unwrap_or_else(|| "Checking".into()),
            ),
        ],
    );

    col()
        .min_w(0.0)
        .gap(14.0)
        .child(row().w_full().gap(14.0).child(gpu).child(cpu))
        .child(row().w_full().gap(14.0).child(disk).child(net))
}

fn pc_defaults(s: &AppState) -> El {
    let tuning_items =
        s.pc.tuning
            .as_ref()
            .map(|t| t.items.clone())
            .unwrap_or_default();
    let picks = s.effective_setup_picks();
    let mut list = col().w_full().gap(0.0);
    if tuning_items.is_empty() {
        list = list.child(
            text("Checking Windows settings…")
                .font(type_detail())
                .color(fg_secondary()),
        );
    }
    for item in tuning_items.iter() {
        let on = picks.contains(&item.key);
        let key = item.key.clone();
        list = list.child(
            row()
                .w_full()
                .py(12.0)
                .gap(12.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(item.label.clone()).font(type_body()).color(FG).wrap())
                        .child(
                            text(item.detail.clone())
                                .font(type_detail())
                                .color(fg_secondary())
                                .wrap(),
                        ),
                )
                .child(
                    Switch::new(format!("setup-pick-{}", item.key), item.label.clone(), on)
                        .on_press(move |s: &mut AppState| s.toggle_setup_pick(&key)),
                ),
        );
        list = list.child(el().w_full().h(1.0).fill(hairline()));
    }
    let count = picks.len();
    let total = tuning_items.len();
    let panel = floating_panel("setup-picks", 560.0)
        .padding(22.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Selected optimizations").font(type_body()).color(FG))
                .child(pill(
                    format!("{count} of {total}"),
                    fg_tertiary().alpha(0.2),
                    FG,
                )),
        )
        .child(
            text("Toggle each item. Nothing runs until you click Apply.")
                .font(type_detail())
                .color(fg_secondary())
                .wrap(),
        )
        .child(list)
        .child(
            row()
                .w_full()
                .pt(6.0)
                .justify_between()
                .center_y()
                .child(
                    Btn::quiet("setup-picks-later", "Skip for now")
                        .on_press(|s: &mut AppState| s.setup_skip_stage()),
                )
                .child(
                    Btn::primary("setup-picks-apply", format!("Apply selected ({count})"))
                        .disabled(s.setup.applying)
                        .on_press(|s: &mut AppState| s.apply_setup_picks()),
                ),
        );
    row()
        .w_full()
        .h_full()
        .px(32.0)
        .pt(28.0)
        .gap(24.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(16.0)
                .child(
                    text("Best defaults for this PC")
                        .font(type_page_title())
                        .color(FG),
                )
                .child(
                    text("Live readings from this PC. Every change is reversible in the PC room.")
                        .font(type_body())
                        .color(fg_secondary())
                        .wrap(),
                )
                .child(pc_cards(s)),
        )
        .child(panel)
}

fn tour_stage(s: &AppState, scale: f32) -> El {
    let games: Vec<_> = s.games.iter().filter(|g| g.installed).take(16).collect();
    let covers = cover_pool(s, scale, false);
    let hero_name = games
        .first()
        .map_or("Library".to_string(), |g| g.title.clone());
    let mut grid = col().w_full().grow(1.0).min_h(0.0).gap(12.0);
    for line_idx in 0..2usize {
        let mut line = row().w_full().grow(1.0).min_h(0.0).gap(12.0);
        for col_idx in 0..8usize {
            let mut cover = el()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .radius(RADIUS_SMALL)
                .fill(fg_tertiary().alpha(0.12));
            if !covers.is_empty() {
                let img = &covers[(line_idx * 8 + col_idx) % covers.len()];
                cover = cover.pixels_fit(img.pixels(), SurfaceFit::Fill);
            }
            line = line.child(cover);
        }
        grid = grid.child(line);
    }
    let room = col()
        .w_full()
        .h_full()
        .child(
            col()
                .w_full()
                .px(32.0)
                .pt(28.0)
                .gap(12.0)
                .child(
                    row().child(
                        row()
                            .h(24.0)
                            .px(10.0)
                            .radius(RADIUS_PILL)
                            .fill(FG)
                            .center_y()
                            .child(text("Last played").font(type_detail()).color(BG)),
                    ),
                )
                .child(text(hero_name).font(type_page_title()).color(FG))
                .child(
                    text(format!(
                        "{} installed · {}",
                        installed_count(s),
                        count_word(stores_count(s), "store", "stores"),
                    ))
                    .font(type_detail())
                    .color(fg_secondary()),
                ),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(32.0)
                .pt(20.0)
                .pb(20.0)
                .child(grid),
        );
    let first = TOUR_STEPS[0];
    let card = floating_panel("setup-tour-coach", 408.0)
        .pin(None, Some(20.0), Some(24.0), None)
        .padding(20.0)
        .gap(14.0)
        .child(text(first.title).font(type_page_title()).color(FG).wrap())
        .child(
            text(first.body)
                .font(type_body())
                .color(fg_secondary())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .h(40.0)
                .px(12.0)
                .radius(RADIUS_SMALL)
                .fill(on_art_fill())
                .center_y()
                .justify_between()
                .child(
                    text("Interactive room tour")
                        .font(type_detail())
                        .color(fg_secondary()),
                )
                .child(pill(
                    format!("1 / {}", TOUR_STEPS.len()),
                    fg_tertiary().alpha(0.2),
                    fg_secondary(),
                )),
        )
        .child(
            row().w_full().justify_end().center_y().child(
                Btn::quiet("setup-tour-skip", "Skip tour")
                    .on_press(|s: &mut AppState| s.setup_skip_stage()),
            ),
        );
    el().w_full().h_full().child(room).child(card)
}

fn state_word(st: StageState) -> &'static str {
    match st {
        StageState::Done => "Done",
        StageState::Skipped => "Skipped",
        StageState::Pending => "Not started",
    }
}

fn done_fact(label: &str, value: String) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(
            text(label.to_string())
                .font(type_detail())
                .color(fg_secondary()),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().size(6.0, 6.0).radius(3.0).fill(good()))
                .child(text(value).font(type_body()).color(FG).wrap()),
        )
}

fn done(s: &AppState, scale: f32) -> El {
    let all_done = s.setup.states[..5].iter().all(|st| *st == StageState::Done);
    let title = if all_done {
        "You’re ready to play"
    } else {
        "Setup saved"
    };
    let has_skipped = s.setup.states[..5].contains(&StageState::Skipped);
    let devices =
        s.pc.devices
            .as_ref()
            .map(|d| d.devices.clone())
            .unwrap_or_default();
    let mut strip = row().w_full().grow(1.0).min_h(0.0).gap(12.0);
    for dev in devices.iter().take(5) {
        let photo =
            s.pc.device_images
                .get(&dev.id)
                .and_then(|u| s.device_image(u, scale));
        let media = match photo {
            Some(img) => el()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .pixels_fit(img.pixels(), SurfaceFit::Fit),
            None => el()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .child(device_glyph(dev, 96.0)),
        };
        let mut name_row = row().w_full().gap(8.0).center_y().child(
            text(dev.name.clone())
                .font(type_body())
                .color(FG)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
        if let Some(conn) = dev.connection.clone().filter(|c| !c.is_empty()) {
            name_row = name_row.child(pill(conn, fg_tertiary().alpha(0.2), fg_secondary()));
        }
        let maker_model = device_maker_model(dev);
        let sub = if maker_model.is_empty() {
            dev.kind.clone()
        } else {
            maker_model
        };
        strip = strip.child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .padding(16.0)
                .gap(8.0)
                .radius(RADIUS_COVER)
                .fill(BG)
                .child(media)
                .child(name_row)
                .child(text(sub).font(type_detail()).color(fg_secondary()).wrap()),
        );
    }
    let facts = floating_panel("setup-done-facts", 470.0)
        .padding(20.0)
        .gap(18.0)
        .child(
            row()
                .w_full()
                .gap(24.0)
                .child(done_fact(
                    "Stores & library",
                    format!(
                        "{} · {}",
                        count_word(stores_count(s), "store", "stores"),
                        count_word(s.games.len(), "game", "games"),
                    ),
                ))
                .child(done_fact(
                    "Devices",
                    format!("{} set up or found", device_count(s)),
                )),
        )
        .child(
            row()
                .w_full()
                .gap(24.0)
                .child(done_fact(
                    "PC defaults",
                    match s.setup.states[3] {
                        StageState::Skipped => "Skipped".into(),
                        _ => format!("{} applied", s.setup.picks.as_ref().map_or(0, Vec::len)),
                    },
                ))
                .child(done_fact(
                    "Live tour",
                    match s.setup.states[4] {
                        StageState::Done => "3 of 3 actions completed".into(),
                        other => state_word(other).to_string(),
                    },
                )),
        );
    let copy = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(16.0)
        .child(pill(
            if all_done {
                "Setup complete"
            } else {
                "Setup paused"
            },
            good().alpha(0.16),
            good(),
        ))
        .child(text(title).font(type_page_title()).color(FG))
        .child(
            text(done_summary(s))
                .font(type_body())
                .color(fg_secondary())
                .wrap(),
        )
        .child(
            row()
                .gap(10.0)
                .pt(6.0)
                .child(
                    Btn::primary("setup-done-library", "Open Library")
                        .on_press(|s: &mut AppState| s.setup_finish(Room::Library)),
                )
                .child(
                    Btn::quiet("setup-done-devices", "Open Devices")
                        .on_press(|s: &mut AppState| s.setup_finish(Room::Devices)),
                ),
        );
    let hero = row()
        .w_full()
        .grow(1.2)
        .min_h(0.0)
        .px(56.0)
        .gap(32.0)
        .center_y()
        .child(copy)
        .child(facts);
    let mut footer = row()
        .w_full()
        .h(64.0)
        .px(24.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            text(if has_skipped {
                "Skipped steps stay under Settings › Setup."
            } else {
                "Nothing is left to set up. Settings › Setup stays available."
            })
            .font(type_detail())
            .color(fg_secondary()),
        )
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    Btn::quiet("setup-done-replay", "Replay interactive tour")
                        .on_press(|s: &mut AppState| s.start_tour()),
                )
                .child(
                    Btn::quiet("setup-done-settings", "Settings › Setup")
                        .on_press(|s: &mut AppState| s.setup_finish(Room::Settings)),
                ),
        );
    if has_skipped {
        footer = footer.child(
            Btn::quiet("setup-done-resume", "Resume skipped steps")
                .on_press(|s: &mut AppState| s.setup_resume()),
        );
    }
    el().w_full()
        .h_full()
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .child(mosaic(s, scale)),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG.alpha(0.82)),
        )
        .child(
            col()
                .w_full()
                .h_full()
                .child(hero)
                .child(
                    col()
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .px(56.0)
                        .pb(20.0)
                        .child(strip),
                )
                .child(el().w_full().h(1.0).fill(hairline()))
                .child(footer),
        )
}

fn stores_count(s: &AppState) -> usize {
    store_ids(s).len()
}

fn done_summary(s: &AppState) -> String {
    let defaults = if s.setup.states[3] == StageState::Skipped {
        "PC defaults skipped".to_string()
    } else {
        format!(
            "{} applied",
            count_word(
                s.setup.picks.as_ref().map_or(0, Vec::len),
                "PC default",
                "PC defaults",
            )
        )
    };
    format!(
        "{} installed across {}, {} set up or found, and {}. Everything stays editable anytime.",
        count_word(installed_count(s), "game", "games"),
        count_word(stores_count(s), "store", "stores"),
        count_word(device_count(s), "device", "devices"),
        defaults
    )
}

fn footer(s: &AppState) -> El {
    let stage = s.setup.stage;
    let next = if stage + 1 < STAGES {
        STAGE_TITLES[stage + 1]
    } else {
        "Library"
    };
    let note = if stage == DONE_STAGE {
        String::new()
    } else {
        format!("Stage {} of {STAGES} · Next: {next}", stage + 1)
    };
    let mut actions = row().gap(10.0).center_y();
    if stage > 0 && stage < DONE_STAGE {
        actions = actions
            .child(Btn::quiet("setup-back", "Go back").on_press(|s: &mut AppState| s.setup_back()));
    }
    if stage < TOUR_STAGE {
        actions = actions.child(
            Btn::quiet("setup-skip-step", "Skip step")
                .on_press(|s: &mut AppState| s.setup_skip_stage()),
        );
    }
    if stage == TOUR_STAGE {
        actions = actions.child(
            Btn::quiet("setup-skip-tour-step", "Skip live tour")
                .on_press(|s: &mut AppState| s.setup_skip_stage()),
        );
    }
    if stage < DONE_STAGE {
        let label = match stage {
            0 => "Start setup",
            TOUR_STAGE => "Start tour",
            _ => "Continue",
        };
        actions = actions.child(
            Btn::primary("setup-continue", label).on_press(|s: &mut AppState| s.setup_next()),
        );
    }
    row()
        .w_full()
        .h(64.0)
        .px(24.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text(note).font(type_detail()).color(fg_secondary())),
        )
        .child(actions)
}

pub fn view(s: &AppState, scale: f32) -> El {
    let body = match s.setup.stage {
        0 => welcome(s, scale),
        1 => accounts(s),
        2 => devices(s, scale),
        3 => pc_defaults(s),
        TOUR_STAGE => tour_stage(s, scale),
        _ => done(s, scale),
    };
    let mut root = col()
        .w_full()
        .h_full()
        .fill(BG)
        .child(track(s))
        .child(
            col().w_full().grow(1.0).min_h(0.0).clip_rounded(0.0).child(
                el().key(format!("setup-stage-body-{}", s.setup.stage))
                    .w_full()
                    .h_full()
                    .transition(
                        Transition::opacity().springs(SpringPair::new(MOTION_IN, MOTION_OUT)),
                    )
                    .child(body),
            ),
        )
        .child(el().w_full().h(1.0).fill(hairline()));
    if s.setup.stage != 0 && s.setup.stage != DONE_STAGE {
        root = root.child(footer(s));
    }
    if s.setup.stage == DONE_STAGE {
        root = root.child(el());
    }
    root
}

fn tour_step_icon(icon: TourIcon) -> El {
    match icon {
        TourIcon::New | TourIcon::ExoAi => icon_sparkles(18.0, FG),
        TourIcon::Library => icon_library(18.0, FG),
        TourIcon::Search => icon_search(18.0, FG),
        TourIcon::Store => icon_store(18.0, FG),
        TourIcon::Discord => icon_chat(18.0, FG),
        TourIcon::Music => icon_music(18.0, FG),
        TourIcon::Devices => icon_mouse(18.0, FG),
        TourIcon::Settings => icon_settings(18.0, FG),
    }
}

pub fn tour_layers(s: &AppState) -> Vec<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(raw_step) = s.setup.beat else {
        return Vec::new();
    };
    let step_idx = raw_step.min(TOUR_STEPS.len() - 1);
    let spec = TOUR_STEPS[step_idx];
    let total = TOUR_STEPS.len();
    let is_first = step_idx == 0;
    let is_last = step_idx + 1 == total;

    let scrim_color = if spec.anchor.is_none() {
        scrim_fill()
    } else {
        BG.alpha(0.48)
    };

    let badge = el()
        .size(32.0, 32.0)
        .radius(RADIUS_PILL)
        .fill(FG.alpha(0.08))
        .center()
        .child(tour_step_icon(spec.icon));

    let close_btn = IconBtn::plain(
        "exo-tour-close",
        "Skip tour",
        icon_close(14.0, fg_secondary()),
    )
    .compact()
    .on_press(|s: &mut AppState| s.finish_tour());

    let header = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(badge)
        .child(
            text(spec.title)
                .font(type_title())
                .color(FG)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
        .child(
            text(format!("{} / {}", step_idx + 1, total))
                .font(type_detail())
                .color(fg_secondary()),
        )
        .child(close_btn);

    let body = text(spec.body)
        .font(type_body())
        .color(fg_secondary())
        .wrap();

    let meta = (spec.shortcut.is_some() || spec.hint.is_some()).then(|| {
        let mut r = row().w_full().gap(8.0).center_y();
        if let Some(sc) = spec.shortcut {
            r = r.child(
                el().h(24.0)
                    .px(8.0)
                    .radius(RADIUS_PILL)
                    .fill(placeholder_fill())
                    .center()
                    .child(text(sc).font(type_detail()).color(FG)),
            );
        }
        if let Some(hint) = spec.hint {
            r = r.child(
                text(hint)
                    .font(type_detail())
                    .color(fg_secondary())
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            );
        }
        r
    });

    let mut dots = row()
        .key("exo-tour-dots")
        .role("tablist")
        .label("Tour steps")
        .focus_group()
        .w_full()
        .justify_center()
        .center_y()
        .gap(2.0);
    for (idx, item) in TOUR_STEPS.iter().enumerate() {
        let active = idx == step_idx;
        let dot_sz = if active { 8.4 } else { 6.0 };
        dots = dots.child(
            el().key(format!("exo-tour-dot-{}", item.id))
                .role("tab")
                .label(format!("Step {}: {}", idx + 1, item.title))
                .checked(active)
                .focus_selected(active)
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .size(28.0, 28.0)
                .radius(RADIUS_PILL)
                .center()
                .fill(TRANSPARENT)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .on_press(move |s: &mut AppState| s.tour_go(idx))
                .child(
                    el().size(dot_sz, dot_sz)
                        .radius(RADIUS_PILL)
                        .fill(if active { FG } else { FG.alpha(0.18) }),
                ),
        );
    }

    let skip_btn = Btn::quiet("exo-tour-skip", "Skip tour")
        .compact()
        .on_press(|s: &mut AppState| s.finish_tour());

    let mut actions = row().gap(8.0).center_y();
    if !is_first {
        actions = actions.child(
            Btn::quiet("exo-tour-back", "Go back")
                .compact()
                .icon(icon_chevron_left(14.0, FG))
                .on_press(|s: &mut AppState| s.tour_back()),
        );
    }

    let next_label = if is_first {
        "Start tour"
    } else if is_last {
        "Finish tour"
    } else {
        "Next"
    };
    let next_btn = Btn::primary("exo-tour-next", next_label)
        .compact()
        .on_press(|s: &mut AppState| s.tour_next());
    actions = actions.child(next_btn);

    let footer = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(skip_btn)
        .child(actions);

    let mut card = exo_kit::material(
        col()
            .key("exo-tour-card")
            .w(scaled(408.0))
            .role("dialog")
            .label(spec.title)
            .continuous_corners()
            .hit()
            .cursor(Cursor::Default)
            .padding(20.0)
            .gap(14.0)
            .motion(MOTION_IN)
            .transition(modal_card_transition())
            .modal(false, |s: &mut AppState| s.finish_tour())
            .modal_scrim(scrim_color)
            .child(header)
            .child(body)
            .children(meta)
            .child(dots)
            .child(footer),
        exo_kit::Material::Raised,
        exo_kit::Ground::Void,
    );

    let positioned = if let Some((anchor_key, align)) = spec.anchor {
        card = card.anchored(anchor_key, Side::Bottom, align, 16.0);
        card
    } else {
        el().key("exo-tour-center")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .child(card)
    };

    vec![positioned]
}

pub fn return_bar(s: &AppState) -> El {
    let stage = s.setup.return_to.unwrap_or(2).min(STAGES - 1);
    floating_panel("setup-return", 300.0)
        .pin(None, Some(76.0), Some(24.0), None)
        .h(48.0)
        .px(16.0)
        .gap(12.0)
        .center_y()
        .transition(
            Transition::offset(0.0, 8.0)
                .combined(Transition::opacity())
                .springs(SpringPair::new(MOTION_IN, MOTION_OUT)),
        )
        .child(
            text(format!("Setup paused on {}", STAGE_TITLES[stage]))
                .font(type_detail())
                .color(FG),
        )
        .child(
            Btn::primary("setup-return-btn", "Back to setup")
                .on_press(|s: &mut AppState| s.setup_return()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media_state::MusicService;
    use crate::shell;
    use rune::{Env, Runtime};

    fn tap_key(rt: &mut Runtime<AppState>, key: &str, t: f64) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(t);
        rt.settle_all();
        rt.frame(t + 1.0 / 60.0);
    }

    #[test]
    fn primary_button_keeps_light_fill_when_hovered() {
        let mut s = AppState::with_demo_games();
        s.setup.open = true;
        s.setup.stage = 0;
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (rect, _) = rt.presented("setup-start").expect("setup-start");
        let cx = rect[0] + rect[2] * 0.5;
        let cy = rect[1] + rect[3] * 0.5;
        rt.pointer_move(cx, cy);
        for i in 2..=12 {
            rt.frame(i as f64 / 60.0);
        }
        rt.settle_all();
        rt.frame(0.5);

        let hovered_fill = rt
            .instances
            .iter()
            .find(|inst| {
                (inst.rect[0] - rect[0]).abs() <= 1.5
                    && (inst.rect[1] - rect[1]).abs() <= 1.5
                    && (inst.rect[2] - rect[2]).abs() <= 1.5
                    && (inst.rect[3] - rect[3]).abs() <= 1.5
                    && inst.fill[3] > 0.5
            })
            .map(|inst| inst.fill)
            .expect("rendered setup-start button fill");
        let luma = 0.2126 * hovered_fill[0] + 0.7152 * hovered_fill[1] + 0.0722 * hovered_fill[2];
        assert!(
            hovered_fill[3] > 0.75 && luma > 0.65,
            "hovered primary setup button must keep a light fill for dark text readability, got {hovered_fill:?}"
        );
    }

    #[test]
    fn disabled_setup_controls_ignore_clicks() {
        let mut s = AppState::with_demo_games();
        s.setup.open = true;
        s.setup.stage = 1;
        s.pc.backup = Some(exo_rpc::BackupStatus {
            ok: true,
            offer: Some(exo_rpc::BackupOffer {
                day: "2026-11-01".into(),
                device: "Gaming PC".into(),
                files: 12,
            }),
            ..Default::default()
        });
        s.wp4.restore_busy = true;
        s.wp4.web_prefs_saving = true;
        s.media.music_service = MusicService::YouTube;
        s.wp4.junk_busy = true;
        s.wp4.junk_items = vec![exo_rpc::JunkItem {
            id: "temp".into(),
            name: "Temp".into(),
            bytes: 2 * 1024 * 1024 * 1024,
            ..Default::default()
        }];
        let mut rt = Runtime::new(s, shell::view, (1280.0, 1400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        tap_key(&mut rt, "setup-restore-decline", 0.2);
        assert!(
            !rt.state.wp4.restore_held,
            "busy restore decline must not fire"
        );
        tap_key(&mut rt, "setup-music-spotify", 0.3);
        assert_eq!(
            rt.state.media.music_service,
            MusicService::YouTube,
            "busy music selector must not fire"
        );
        tap_key(&mut rt, "setup-junk-clean", 0.4);
        assert!(
            !rt.state.wp4.junk_confirm,
            "busy junk clean must not arm confirm"
        );

        rt.update(|s, _| {
            s.setup.stage = 3;
            s.setup.applying = true;
            s.pc.tuning = Some(exo_rpc::SystemTuningState {
                items: vec![exo_rpc::TuningItem {
                    key: "game_mode".into(),
                    label: "Game Mode".into(),
                    detail: "Windows Game Mode".into(),
                    on: true,
                    ..Default::default()
                }],
                ..Default::default()
            });
        });
        rt.frame(0.5);
        rt.settle_all();
        rt.frame(0.6);
        tap_key(&mut rt, "setup-picks-apply", 0.7);
        assert_eq!(rt.state.setup.stage, 3, "busy apply button must not fire");
    }

    #[test]
    fn tour_calls_the_room_pc() {
        let step = TOUR_STEPS
            .iter()
            .find(|step| step.room == Room::ExoAi)
            .expect("PC step");
        assert_eq!(step.title, "PC and Apps");
        for step in TOUR_STEPS {
            assert!(!step.title.contains("Exo AI"), "{}", step.title);
            assert!(!step.body.contains("Exo AI"), "{}", step.body);
        }
    }

    #[test]
    fn setup_plurals_format_singular_and_plural_counts() {
        assert_eq!(count_word(0, "store", "stores"), "0 stores");
        assert_eq!(count_word(1, "store", "stores"), "1 store");
        assert_eq!(count_word(2, "store", "stores"), "2 stores");
        assert_eq!(count_word(1, "device", "devices"), "1 device");

        let mut s = AppState::default();
        s.games = vec![exo_rpc::Game {
            id: "steam:1".into(),
            title: "Solo".into(),
            store: "steam".into(),
            installed: true,
            ..Default::default()
        }];
        s.pc.devices = Some(exo_rpc::DevicesListReply {
            ok: true,
            devices: vec![exo_rpc::PeripheralCard {
                id: "d1".into(),
                name: "Mouse".into(),
                kind: "mouse".into(),
                ..Default::default()
            }],
        });
        s.setup.picks = Some(vec!["game_mode".into()]);
        assert_eq!(
            done_summary(&s),
            "1 game installed across 1 store, 1 device set up or found, and 1 PC default applied. Everything stays editable anytime."
        );
    }
}
