use crate::clients_gate::clients_step_view;
use crate::settings_state::{backup_day_label, clients_offered, today_utc_ymd};
use crate::state::{AppState, HostStatus, Room};
use exo_kit::{
    BG, Btn, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn, MOTION_IN, MOTION_OUT, PRESS_SCALE,
    PRIMARY_FG, RADIUS_PILL, RADIUS_SMALL, TRANSPARENT, bad, exo_mark, fg_secondary, fg_tertiary,
    floating_panel, focus_ring_color, good, hairline, hover_fill, icon_chat, icon_check,
    icon_chevron_left, icon_close, icon_library, icon_music, icon_search, icon_settings,
    icon_shield, icon_sparkles, modal_card_transition, on_art_fill, placeholder_fill, pressed_fill,
    scaled, scrim_fill, store_logo_or_fallback, type_body, type_detail, type_page_title,
    type_title,
};
use rune::{
    Align, Color, Cursor, El, ScrollFade, ScrollSpec, Side, SpringPair, SurfaceFit, Transition,
    col, el, row, text,
};
use serde_json::json;

use exo_rpc::METHOD_SETTINGS_SET;
#[cfg(windows)]
use exo_rpc::{METHOD_BACKUP_STATUS, METHOD_CLIENTS_STATUS};

pub const STAGES: usize = 4;
pub const STAGE_TITLES: [&str; STAGES] = ["Welcome", "Privacy and stores", "Live tour", "Done"];
const PRIVACY_STAGE: usize = 1;
const TOUR_STAGE: usize = 2;
const DONE_STAGE: usize = 3;
const TRACK_H: f32 = 64.0;

#[derive(Clone, Copy)]
enum TourIcon {
    New,
    Library,
    Search,
    Discord,
    Music,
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

const TOUR_STEPS: [TourStepSpec; 6] = [
    TourStepSpec {
        id: "welcome",
        title: "Welcome to Exo",
        body: "Games, Discord, music, and captures live in one app. Take a short tour through each room, or skip it.",
        hint: Some("You can replay this tour anytime from Settings or Ctrl+K."),
        shortcut: None,
        room: Room::Library,
        anchor: None,
        icon: TourIcon::New,
    },
    TourStepSpec {
        id: "library",
        title: "One library",
        body: "Steam, Epic, GOG, Riot, Xbox, and local installs sit on one poster deck. Hover or use arrow keys and controller sticks to browse, and open the menu on any game for details and properties.",
        hint: None,
        shortcut: Some("Ctrl+1"),
        room: Room::Library,
        anchor: Some(("nav-library", Align::Center)),
        icon: TourIcon::Library,
    },
    TourStepSpec {
        id: "search",
        title: "Jump anywhere in two keystrokes",
        body: "Search launches games, switches rooms, opens any setting, and jumps to any action without touching the mouse.",
        hint: None,
        shortcut: Some("Ctrl+K"),
        room: Room::Library,
        anchor: Some(("search-capsule", Align::Start)),
        icon: TourIcon::Search,
    },
    TourStepSpec {
        id: "discord",
        title: "Built-in Discord client",
        body: "DMs, pinned chats, servers, voice calls, soundboard, and Go Live run natively inside Exo. Active calls float in a compact top-bar island whenever you switch rooms.",
        hint: None,
        shortcut: Some("Ctrl+2"),
        room: Room::Discord,
        anchor: Some(("nav-discord", Align::Center)),
        icon: TourIcon::Discord,
    },
    TourStepSpec {
        id: "music",
        title: "Music and Immersive mode",
        body: "Control Spotify, Apple Music, or YouTube Music from one player with queue and synced lyrics. Press F while listening to fill the screen in Immersive mode.",
        hint: None,
        shortcut: Some("F"),
        room: Room::Music,
        anchor: Some(("nav-music", Align::Center)),
        icon: TourIcon::Music,
    },
    TourStepSpec {
        id: "settings",
        title: "Set up Exo",
        body: "Connect your game stores, adjust text size and capture hotkeys, and replay this tour anytime from Settings \u{203a} About.",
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
                self.load_settings_room();
                self.load_backup_and_clients();
                self.wp4_load_settings_all();
            }
            0 => {
                self.load_backup_and_clients();
                self.wp4_load_backup_status();
                self.wp4_load_clients_status(false);
            }
            _ => {}
        }
    }

    fn setup_go_stage(&mut self, stage: usize) {
        if self.setup.stage == PRIVACY_STAGE && stage > PRIVACY_STAGE {
            #[cfg(windows)]
            self.call_host_async(
                "settings.set",
                json!({ "privacyChoiceMade": true }),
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
        false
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
        2 => "3 hands-on actions".into(),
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
                    count_word(stores.len(), "store", "stores"),
                    "Signatures found on this PC".into(),
                )),
        )
        .child(el().w_full().h(1.0).fill(hairline()))
        .child(
            row()
                .w_full()
                .child(stat_cell(
                    "Private by default".into(),
                    "Nothing changes until you confirm".into(),
                ))
                .child(stat_cell(
                    "~60 seconds".into(),
                    "Guided setup · 5 seconds if skipped".into(),
                )),
        )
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
            text("Your installed games and store accounts, ready in one continuous flow.")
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
        .child(el().w_full().h(1.0).fill(hairline()))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(icon_shield(16.0, good()))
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
                "Exo found a backup from {day}: your settings, collections, custom covers, playtime and notes. You sign in again afterward."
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
        let btn = Btn::quiet(format!("setup-music-{id}"), label)
            .icon(el().child(store_logo_or_fallback(logo, 15.0)))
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

fn privacy_switch(key: &'static str, label: &'static str, on: bool, setting: &'static str) -> El {
    row()
        .key(key)
        .w_full()
        .items_center()
        .gap(12.0)
        .py(6.0)
        .child(text(label).font(type_body()).color(FG).grow(1.0))
        .child(
            exo_kit::Switch::new(key, label, on).on_press(move |s: &mut AppState| {
                let next = match setting {
                    "sendUsageData" => !s.settings.send_usage_data,
                    "sendCrashReports" => !s.settings.send_crash_reports,
                    _ => !s.settings.send_diagnostic_logs,
                };
                s.set_bool_setting(setting, next);
            }),
        )
}

fn privacy_and_stores(s: &AppState) -> El {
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

    let wide = s.chrome.top_bar_width <= 0.0 || s.chrome.top_bar_width >= scaled(1040.0);
    let mut side = col()
        .h_full()
        .gap(14.0)
        .pb(20.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(20.0)))
        .child(
            col()
                .key("setup-privacy-card")
                .w_full()
                .padding(18.0)
                .gap(6.0)
                .child(text("Privacy").font(type_body()).color(FG))
                .child(
                    text("Exo sends nothing unless you turn it on. Each switch is also in Settings › About and privacy.")
                        .font(type_detail())
                        .color(fg_secondary())
                        .wrap(),
                )
                .child(privacy_switch("set-setup-privacy-usage", "Usage data", s.settings.send_usage_data, "sendUsageData"))
                .child(privacy_switch("set-setup-privacy-crash", "Crash reports", s.settings.send_crash_reports, "sendCrashReports"))
                .child(privacy_switch("set-setup-privacy-logs", "Diagnostic logs", s.settings.send_diagnostic_logs, "sendDiagnosticLogs")),
        );

    side = if wide {
        side.w(scaled(440.0))
    } else {
        side.w_full()
    };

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

    side = side.child(setup_apps_card(s));

    let gutter = if s.chrome.top_bar_width > 0.0 {
        exo_kit::page_x(s.chrome.top_bar_width)
    } else {
        32.0
    };
    let content_w = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * gutter).min(scaled(1240.0))
    } else {
        scaled(1240.0)
    };
    let head = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(12.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(20.0)))
        .child(text("Privacy and stores").font(type_page_title()).color(FG))
        .child(
            text("Exo reads each store’s library from this PC. Sign-ins happen only when you press their button.")
                .font(type_body())
                .color(fg_secondary())
                .wrap(),
        )
        .child(list);
    let frame = if wide {
        row().w_full().h_full().gap(32.0).child(head).child(side)
    } else {
        col()
            .w_full()
            .gap(28.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(20.0)))
            .child(head)
            .child(side)
    };
    row().w_full().h_full().justify_center().child(
        el().w_full()
            .max_w(content_w)
            .h_full()
            .pt(28.0)
            .pb(20.0)
            .child(frame),
    )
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
    let all_done = s.setup.states[..DONE_STAGE]
        .iter()
        .all(|st| *st == StageState::Done);
    let title = if all_done {
        "You’re ready to play"
    } else {
        "Setup saved"
    };
    let has_skipped = s.setup.states[..DONE_STAGE].contains(&StageState::Skipped);
    let facts = floating_panel("setup-done-facts", 470.0)
        .padding(20.0)
        .gap(18.0)
        .child(
            row()
                .w_full()
                .gap(24.0)
                .child(done_fact(
                    "Stores and library",
                    format!(
                        "{} · {}",
                        count_word(stores_count(s), "store", "stores"),
                        count_word(s.games.len(), "game", "games"),
                    ),
                ))
                .child(done_fact(
                    "Privacy and stores",
                    count_word(stores_count(s), "store", "stores"),
                )),
        )
        .child(row().w_full().gap(24.0).child(done_fact(
            "Live tour",
            match s.setup.states[TOUR_STAGE] {
                StageState::Done => "3 of 3 actions completed".into(),
                other => state_word(other).to_string(),
            },
        )));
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
                    Btn::quiet("setup-done-settings-open", "Open Settings")
                        .on_press(|s: &mut AppState| s.setup_finish(Room::Settings)),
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
                .child(el().w_full().h(1.0).fill(hairline()))
                .child(footer),
        )
}

fn stores_count(s: &AppState) -> usize {
    store_ids(s).len()
}

fn done_summary(s: &AppState) -> String {
    format!(
        "{} installed across {}. Everything stays editable anytime.",
        count_word(installed_count(s), "game", "games"),
        count_word(stores_count(s), "store", "stores"),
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
        1 => privacy_and_stores(s),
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
        TourIcon::New => icon_sparkles(20.0, FG),
        TourIcon::Library => icon_library(20.0, FG),
        TourIcon::Search => icon_search(20.0, FG),
        TourIcon::Discord => icon_chat(20.0, FG),
        TourIcon::Music => icon_music(20.0, FG),
        TourIcon::Settings => icon_settings(20.0, FG),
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
        icon_close(16.0, fg_secondary()),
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
                .icon(icon_chevron_left(16.0, FG))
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
    let stage = s.setup.return_to.unwrap_or(1).min(STAGES - 1);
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
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_setup_privacy_stage_proof() {
        use exo_kit::proof::{Proof, out_dir, settle};
        let dir = out_dir("exo-setup-proof");
        let mut proof = Proof::new();
        for size in [
            (640.0, 400.0),
            (900.0, 1400.0),
            (1280.0, 800.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
            (3840.0, 2160.0),
        ] {
            let mut s = AppState::default();
            s.chrome.top_bar_width = size.0;
            s.chrome.window_height = size.1;
            s.settings.reduce_motion = true;
            s.setup.open = true;
            s.setup.stage = PRIVACY_STAGE;
            s.setup.states[..PRIVACY_STAGE].fill(StageState::Done);
            let mut rt = Proof::runtime(s, shell::view, size, 1.0);
            settle(&mut rt);
            rt.frame(1.0);
            let path = dir.join(format!(
                "setup-privacy-{}x{}.png",
                size.0 as u32, size.1 as u32
            ));
            proof.save(&mut rt, (size.0 as u32, size.1 as u32), &path);
        }
    }

    #[test]
    fn tour_visits_only_live_rooms() {
        for step in TOUR_STEPS {
            assert!(
                matches!(
                    step.room,
                    Room::Library | Room::Discord | Room::Music | Room::Settings
                ),
                "{}",
                step.title
            );
            assert!(!step.title.contains("Exo AI"), "{}", step.title);
            assert!(!step.body.contains("Exo AI"), "{}", step.body);
        }
    }

    #[test]
    fn setup_plurals_format_singular_and_plural_counts() {
        assert_eq!(count_word(0, "store", "stores"), "0 stores");
        assert_eq!(count_word(1, "store", "stores"), "1 store");
        assert_eq!(count_word(2, "store", "stores"), "2 stores");

        let mut s = AppState::default();
        s.games = vec![exo_rpc::Game {
            id: "steam:1".into(),
            title: "Solo".into(),
            store: "steam".into(),
            installed: true,
            ..Default::default()
        }];
        assert_eq!(
            done_summary(&s),
            "1 game installed across 1 store. Everything stays editable anytime."
        );
    }
}
