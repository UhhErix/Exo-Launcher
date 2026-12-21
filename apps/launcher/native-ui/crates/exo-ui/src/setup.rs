use crate::settings_state::{backup_day_label, today_utc_ymd};
use crate::state::{AppState, HostStatus, Room};
use exo_kit::{
    ACTION_GAP, BG, Btn, CARD_PAD_LG, CONTROL_GAP, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH,
    INLINE_GAP, IconBtn, MOTION_FAST, RADIUS_PILL, RADIUS_RAISED, RADIUS_SMALL, SPACE_2, SPACE_4,
    SPACE_8, SPACE_12, SPACE_16, SPACE_24, TRANSPARENT, Tag, apply_sheet_motion, bad, divider,
    fg_secondary, floating_panel, focus_ring_color, hairline_strong, hover_mark_anim, icon_camera,
    icon_chat, icon_chevron_left, icon_close, icon_download, icon_folder_plus, icon_library,
    icon_music, icon_search, pressed_ink, scaled, toast_transition, type_body, type_detail,
    type_row_title, type_tabular, type_title,
};
use rune::{Align, Cursor, El, Shadow, Side, col, el, row, text};
use serde_json::json;

#[cfg(windows)]
use exo_rpc::METHOD_BACKUP_STATUS;
use exo_rpc::METHOD_SETTINGS_SET;

/// The first start's note: as wide as the top bar's right end allows.
const WELCOME_W: f32 = 420.0;
const WELCOME_PRIVACY: &str =
    "Usage data and crash reports stay off unless you turn them on in Settings.";
#[derive(Clone, Copy)]
pub enum TourIcon {
    Folders,
    GamePane,
    Search,
    Captures,
    Music,
    Discord,
    Downloads,
}

#[derive(Clone, Copy)]
pub struct TourStepSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub body: &'static str,
    pub shortcut: Option<&'static str>,
    pub room: Room,
    pub anchor: &'static str,
    pub empty_fallback: &'static str,
    pub side: Side,
    pub align: Align,
    pub icon: TourIcon,
}

pub const TOUR_STEPS: [TourStepSpec; 7] = [
    TourStepSpec {
        id: "folders",
        title: "Pin games and make folders",
        body: "In All games, use + to create a folder, add a game or activate a key. Right-click a game to pin it. Open Groups to arrange pins and folders.",
        shortcut: None,
        room: Room::Library,
        anchor: "home-add-btn",
        empty_fallback: "nav-library",
        side: Side::Right,
        align: Align::Start,
        icon: TourIcon::Folders,
    },
    TourStepSpec {
        id: "game-pane",
        title: "Everything for a game sits right here",
        body: "Open a game for Play, achievements and captures. Its settings are further down the page, and the back arrow returns.",
        shortcut: Some("Ctrl+1"),
        room: Room::Library,
        anchor: "gp-actions",
        empty_fallback: "nav-library",
        side: Side::Right,
        align: Align::End,
        icon: TourIcon::GamePane,
    },
    TourStepSpec {
        id: "search",
        title: "Reach anything with Ctrl+K",
        body: "Launch or pin games, open Captures or Downloads, create folders, or jump straight to any setting.",
        shortcut: Some("Ctrl+K"),
        room: Room::Library,
        anchor: "search-capsule",
        empty_fallback: "search-capsule",
        side: Side::Bottom,
        align: Align::Start,
        icon: TourIcon::Search,
    },
    TourStepSpec {
        id: "captures",
        title: "Screenshots and clips",
        body: "Press Ctrl+Alt+F8 anytime to take a screenshot. Click the camera button to browse screenshots and clips or save an instant replay.",
        shortcut: Some("Ctrl+Alt+F8"),
        room: Room::Library,
        anchor: "top-capture-btn",
        empty_fallback: "top-capture-btn",
        side: Side::Bottom,
        align: Align::End,
        icon: TourIcon::Captures,
    },
    TourStepSpec {
        id: "music",
        title: "Music follows you between rooms",
        body: "Use the dock, Sound, and Queue panels here, or press F for the full player. Switch rooms and the mini player stays beside Search.",
        shortcut: Some("F"),
        room: Room::Music,
        anchor: "nav-music",
        empty_fallback: "nav-music",
        side: Side::Bottom,
        align: Align::Center,
        icon: TourIcon::Music,
    },
    TourStepSpec {
        id: "discord",
        title: "Use the official Discord app in its tab",
        body: "Use the official Discord app from the Discord tab. Its window fits inside Exo when hosting is on.",
        shortcut: Some("Ctrl+2"),
        room: Room::Discord,
        anchor: "nav-discord",
        empty_fallback: "nav-discord",
        side: Side::Bottom,
        align: Align::Center,
        icon: TourIcon::Discord,
    },
    TourStepSpec {
        id: "downloads",
        title: "One drawer for every store’s downloads",
        body: "Pause, resume, or reorder installs here. The button is in the bar while something is downloading or waiting. Replay this tour anytime from Settings › About and privacy or Ctrl+K.",
        shortcut: None,
        room: Room::Library,
        anchor: "top-downloads-btn",
        empty_fallback: "top-downloads-btn",
        side: Side::Bottom,
        align: Align::End,
        icon: TourIcon::Downloads,
    },
];

/// The first start has nothing to go through: Exo has already looked for the games, and a note
/// over the library says what it found, that nothing is shared, and offers a backup back when
/// there is one. The tour stays a choice (Ctrl+K).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetupFlow {
    pub loaded: bool,
    /// The first start's note shows over the library, until Done.
    pub welcome: bool,
    pub beat: Option<usize>,
    pub beat_met_at: Option<f64>,
}

impl SetupFlow {
    pub fn first_run() -> Self {
        Self {
            loaded: true,
            welcome: true,
            ..Self::default()
        }
    }
}

impl AppState {
    fn ensure_library_game_selected(&mut self) {
        let valid = self
            .selected_game_id
            .as_deref()
            .is_some_and(|id| self.games.iter().any(|g| g.id == id));
        if valid {
            return;
        }
        let pick = self
            .games
            .iter()
            .find(|g| g.installed)
            .or_else(|| self.games.first())
            .map(|g| g.id.clone());
        self.selected_game_id = pick;
    }

    /// The first start: the note appears, and the host is asked whether a backup waits.
    pub(crate) fn welcome_begin(&mut self) {
        self.setup = SetupFlow::first_run();
        self.load_backup_offer();
    }

    /// Done: the note goes for good, and the host counts onboarding as finished (daily backups
    /// start, the backup offer closes).
    pub fn welcome_done(&mut self) {
        self.setup.welcome = false;
        self.settings.onboarding_complete = Some(true);
        self.ensure_library_game_selected();
        self.setup_persist();
        #[cfg(windows)]
        self.call_host_async(
            "settings.set",
            json!({ "onboardingComplete": true, "privacyChoiceMade": true }),
            |_, _: Result<serde_json::Value, String>| {},
        );
    }

    fn load_backup_offer(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, exo_rpc::BackupStatus>(METHOD_BACKUP_STATUS, &json!({}), move |res| {
                if let Ok(backup) = res {
                    handle.update(move |s, _| s.pc.backup = Some(backup));
                }
            });
        }
    }

    pub fn start_tour(&mut self) {
        self.begin_tour();
    }

    fn begin_tour(&mut self) {
        self.request_destination(
            crate::captures_viewer::Destination::Nav(crate::captures_viewer::PendingNav::Tour {
                start: true,
                step: 0,
            }),
            None,
        );
    }

    pub(crate) fn execute_tour_destination(
        &mut self,
        start: bool,
        step: usize,
        tx: Option<&mut rune::Tx>,
    ) {
        let step = step.min(TOUR_STEPS.len() - 1);
        let room = TOUR_STEPS[step].room;
        if start {
            self.switch_room_tx(room, tx);
            self.palette_open = false;
            self.key_modal_open = false;
            self.settings_open = false;
            self.downloads.open = false;
            self.media.captures_ui.open = false;
            self.close_all_games();
            self.open_all_games();
            self.ensure_library_game_selected();
            self.setup.beat_met_at = None;
            self.setup.beat = Some(0);
            return;
        }
        if self.room != room || self.capture_overlay_open() {
            self.switch_room_tx(room, tx);
        }
        self.setup.beat = Some(step);
        self.setup.beat_met_at = None;
        if room == Room::Library {
            self.library_all_games = step == 0;
            self.ensure_library_game_selected();
        }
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
        let room = TOUR_STEPS[step].room;
        if self.room != room || self.capture_overlay_open() {
            self.request_destination(
                crate::captures_viewer::Destination::Nav(
                    crate::captures_viewer::PendingNav::Tour { start: false, step },
                ),
                None,
            );
            return;
        }
        self.execute_tour_destination(false, step, None);
    }

    pub fn finish_tour(&mut self) {
        self.setup.beat = None;
        self.setup.beat_met_at = None;
        if self.room == Room::Library {
            crate::typecast::home(self);
        }
        self.setup_persist();
    }

    pub fn setup_tick(&mut self, _now: f64) -> bool {
        false
    }

    /// The first start is over: no note at the next start (also after a tour).
    pub fn setup_persist(&self) {
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            let prefs = json!({ "setupProgress": "done", "tourSeen": 1 });
            rpc.call_raw(METHOD_SETTINGS_SET, &json!({ "uiPrefs": prefs }), |_| {});
        }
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
    ids.sort_by(|a, b| {
        store_count(s, b)
            .cmp(&store_count(s, a))
            .then_with(|| a.cmp(b))
    });
    ids
}

fn count_word(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "Steam", "Steam and Epic", "Steam, Riot and Epic", "Steam, Riot, Epic and 2 more".
fn store_list(ids: &[String]) -> String {
    let names: Vec<&str> = ids
        .iter()
        .map(|id| exo_rpc::types::store_label(id))
        .collect();
    match names.as_slice() {
        [] => "your stores".into(),
        [one] => (*one).into(),
        [rest @ .., last] if names.len() <= 3 => format!("{} and {last}", rest.join(", ")),
        _ => format!("{} and {} more", names[..3].join(", "), names.len() - 3),
    }
}

pub fn welcome_title(s: &AppState) -> String {
    if s.games.is_empty() {
        if s.refreshing {
            "Looking for your games…".into()
        } else {
            "Welcome to Exo".into()
        }
    } else {
        format!(
            "Found {} in {}",
            count_word(s.games.len(), "game", "games"),
            store_list(&store_ids(s))
        )
    }
}

/// The first start's note, under the right end of the top bar: what Exo found and that nothing is
/// shared. When a backup waits, the note is that choice (Restore or Start fresh); otherwise Done.
pub fn welcome_note(s: &AppState) -> El {
    let detail_ink = exo_kit::Ground::Glass.detail_ink();
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(SPACE_4)
        .child(
            text(welcome_title(s))
                .font(type_row_title())
                .color(FG)
                .w_full()
                .wrap(),
        )
        .child(
            text(WELCOME_PRIVACY)
                .font(type_detail())
                .color(detail_ink)
                .w_full()
                .wrap(),
        );
    let offer = s.pc.backup.as_ref().and_then(|b| b.offer.as_ref());
    let head = row().w_full().gap(SPACE_16).center_y().child(words);
    let head = if offer.is_some() {
        head
    } else {
        head.child(
            Btn::primary("welcome-done", "Done")
                .compact()
                .on_press(|s: &mut AppState| s.welcome_done()),
        )
    };
    let shell = if exo_kit::glass::liquid() || exo_kit::glass::solid_fallback() {
        exo_kit::material(
            col()
                .key("welcome-note")
                .w(WELCOME_W)
                .hit()
                .cursor(Cursor::Default),
            exo_kit::Material::Bar.shaped(exo_kit::material::Shape::Radius(RADIUS_RAISED)),
            exo_kit::Ground::Glass,
        )
    } else {
        floating_panel("welcome-note", WELCOME_W)
    };
    let mut note = shell
        .pin(
            None,
            Some(exo_kit::TOP_BAR_ROOM_INSET),
            Some(SPACE_24),
            None,
        )
        .padding(SPACE_16)
        .gap(SPACE_12)
        .role("status")
        .label("Welcome to Exo")
        .transition(toast_transition())
        .child(head);
    if let Some(offer) = offer {
        let day = backup_day_label(&offer.day, &today_utc_ymd());
        let (busy, held) = (s.wp4.restore_busy, s.wp4.restore_held);
        let actions = (!held).then(|| {
            row()
                .gap(ACTION_GAP)
                .center_y()
                .child(
                    Btn::primary(
                        "welcome-restore",
                        if busy { "Restoring…" } else { "Restore" },
                    )
                    .compact()
                    .disabled(busy)
                    .on_press(|s: &mut AppState| s.wp4_restore_backup_offer()),
                )
                .child(
                    Btn::quiet("welcome-fresh", "Start fresh")
                        .ground(exo_kit::Ground::Glass)
                        .compact()
                        .disabled(busy)
                        .on_press(|s: &mut AppState| {
                            s.wp4_decline_backup_offer();
                            s.welcome_done();
                        }),
                )
        });
        note = note.child(divider()).child(
            col()
                .key("welcome-backup")
                .w_full()
                .gap(SPACE_8)
                .child(
                    text(format!(
                        "A backup from {day} can bring back your settings, folders, covers and playtime."
                    ))
                    .font(type_body())
                    .color(FG)
                    .w_full()
                    .wrap(),
                )
                .children(s.wp4.restore_message.as_ref().map(|msg| {
                    text(msg.text.clone())
                        .font(type_detail())
                        .color(if msg.error { bad() } else { detail_ink })
                        .w_full()
                        .wrap()
                }))
                .children(actions),
        );
    }
    note
}
fn tour_step_icon(icon: TourIcon) -> El {
    match icon {
        TourIcon::Folders => icon_folder_plus(20.0, FG),
        TourIcon::GamePane => icon_library(20.0, FG),
        TourIcon::Search => icon_search(20.0, FG),
        TourIcon::Captures => icon_camera(20.0, FG),
        TourIcon::Music => icon_music(20.0, FG),
        TourIcon::Discord => icon_chat(20.0, FG),
        TourIcon::Downloads => icon_download(20.0, FG),
    }
}

pub fn tour_anchor_for(s: &AppState, spec: &TourStepSpec) -> &'static str {
    if (spec.room == Room::Library && s.games.is_empty())
        || (spec.anchor == "gp-actions" && s.selected_game().is_none())
    {
        spec.empty_fallback
    } else {
        spec.anchor
    }
}

pub fn active_tour_anchor(s: &AppState) -> Option<&'static str> {
    let raw_step = s.setup.beat?;
    let spec = TOUR_STEPS[raw_step.min(TOUR_STEPS.len() - 1)];
    Some(tour_anchor_for(s, &spec))
}

fn tour_spotlight_scrim(anchor_rect: [f32; 4], vw: f32, vh: f32) -> El {
    let pad = 6.0;
    let x0 = (anchor_rect[0] - pad).clamp(0.0, vw);
    let y0 = (anchor_rect[1] - pad).clamp(0.0, vh);
    let x1 = (anchor_rect[0] + anchor_rect[2] + pad).clamp(x0, vw);
    let y1 = (anchor_rect[1] + anchor_rect[3] + pad).clamp(y0, vh);
    let mid_h = (y1 - y0).max(0.0);
    let scrim = BG.alpha(0.58);
    let mut wrap = el()
        .key("exo-tour-spotlight-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .a11y_hidden();
    if y0 > 0.0 {
        wrap = wrap.child(
            el().key("exo-tour-scrim-top")
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(y0)
                .fill(scrim)
                .inert()
                .a11y_hidden(),
        );
    }
    if y1 < vh {
        wrap = wrap.child(
            el().key("exo-tour-scrim-bottom")
                .pin(Some(0.0), Some(y1), Some(0.0), Some(0.0))
                .fill(scrim)
                .inert()
                .a11y_hidden(),
        );
    }
    if x0 > 0.0 && mid_h > 0.0 {
        wrap = wrap.child(
            el().key("exo-tour-scrim-left")
                .pin(Some(0.0), Some(y0), None, None)
                .w(x0)
                .h(mid_h)
                .fill(scrim)
                .inert()
                .a11y_hidden(),
        );
    }
    if x1 < vw && mid_h > 0.0 {
        wrap = wrap.child(
            el().key("exo-tour-scrim-right")
                .pin(Some(x1), Some(y0), Some(0.0), None)
                .h(mid_h)
                .fill(scrim)
                .inert()
                .a11y_hidden(),
        );
    }
    if x1 > x0 && mid_h > 0.0 {
        wrap = wrap.child(
            el().key("exo-tour-spotlight")
                .pin(Some(x0), Some(y0), None, None)
                .w(x1 - x0)
                .h(mid_h)
                .radius(RADIUS_SMALL + 4.0)
                .box_shadow(Shadow {
                    spread: 1.5,
                    color: FG.alpha(0.5),
                    inset: true,
                    ..Shadow::default()
                })
                .inert()
                .a11y_hidden(),
        );
    }
    wrap
}

pub fn tour_layers(
    s: &AppState,
    anchor_rect: Option<[f32; 4]>,
    manage_rect: Option<[f32; 4]>,
) -> Vec<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(raw_step) = s.setup.beat else {
        return Vec::new();
    };
    let step_idx = raw_step.min(TOUR_STEPS.len() - 1);
    let spec = TOUR_STEPS[step_idx];
    let total = TOUR_STEPS.len();
    let is_first = step_idx == 0;
    let is_last = step_idx + 1 == total;

    let close_btn = IconBtn::plain(
        "exo-tour-close",
        "Close tour",
        icon_close(16.0, fg_secondary()),
    )
    .compact()
    .on_press(|s: &mut AppState| s.finish_tour());

    let header = row()
        .w_full()
        .gap(SPACE_12)
        .center_y()
        .child(tour_step_icon(spec.icon))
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
                .font(type_tabular(type_detail()))
                .color(fg_secondary()),
        )
        .child(close_btn);

    let body = text(spec.body)
        .font(type_body())
        .color(fg_secondary())
        .w_full()
        .wrap();

    let shortcut_row = spec.shortcut.map(|sc| {
        row()
            .key("exo-tour-shortcut")
            .w_full()
            .gap(INLINE_GAP)
            .center_y()
            .child(Tag::new(sc).build())
    });

    let mut dots = row()
        .key("exo-tour-dots")
        .role("tablist")
        .label("Tour steps")
        .focus_group()
        .w_full()
        .justify_center()
        .center_y()
        .gap(SPACE_2);
    for (idx, item) in TOUR_STEPS.iter().enumerate() {
        let active = idx == step_idx;
        let dot_sz = if active { 8.0 } else { 6.0 };
        let (dot_enter, dot_exit) = hover_mark_anim();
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
                .size(28.0, 28.0)
                .radius(RADIUS_PILL)
                .center()
                .fill(TRANSPARENT)
                .hover(TRANSPARENT)
                .press(TRANSPARENT)
                .press_color(pressed_ink())
                .hover_motion(dot_enter, dot_exit)
                .press_motion(dot_enter, dot_exit)
                .motion(MOTION_FAST)
                .on_press(move |s: &mut AppState| s.tour_go(idx))
                .child(
                    el().size(dot_sz, dot_sz)
                        .radius(RADIUS_PILL)
                        .fill(if active { FG } else { hairline_strong() }),
                ),
        );
    }

    let skip_btn = (!is_last).then(|| {
        Btn::quiet("exo-tour-skip", "Skip")
            .compact()
            .on_press(|s: &mut AppState| s.finish_tour())
    });

    let mut actions = row().gap(CONTROL_GAP).center_y();
    if !is_first {
        actions = actions.child(
            Btn::quiet("exo-tour-back", "Back")
                .compact()
                .icon(icon_chevron_left(16.0, FG))
                .on_press(|s: &mut AppState| s.tour_back()),
        );
    }
    let next_label = if is_last { "Done" } else { "Next" };
    let next_btn = Btn::primary("exo-tour-next", next_label)
        .compact()
        .on_press(|s: &mut AppState| s.tour_next());
    actions = actions.child(next_btn);

    let footer = row()
        .w_full()
        .justify_between()
        .center_y()
        .gap(CONTROL_GAP)
        .child(skip_btn.unwrap_or_else(el))
        .child(actions);

    let anchor_key = tour_anchor_for(s, &spec);
    let (side, align) = if anchor_key != spec.anchor && anchor_key == spec.empty_fallback {
        (Side::Bottom, Align::Center)
    } else {
        (spec.side, spec.align)
    };
    let vw = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let vh = if s.chrome.window_height > 0.0 {
        s.chrome.window_height
    } else {
        720.0
    };
    let compact_game_pane = spec.id == "game-pane"
        && manage_rect.is_some_and(|m| m[0] + m[2] + SPACE_16 + scaled(340.0) > vw - SPACE_16);
    let card_w = if compact_game_pane {
        scaled(440.0).min((vw - SPACE_24 * 2.0).max(scaled(300.0)))
    } else {
        scaled(340.0)
    };
    let card_pad = if compact_game_pane {
        SPACE_12
    } else {
        CARD_PAD_LG
    };
    let card_gap = if compact_game_pane { SPACE_8 } else { SPACE_16 };
    let mut card_box = col()
        .key("exo-tour-card")
        .w(card_w)
        .role("dialog")
        .label(spec.title)
        .radius(RADIUS_RAISED)
        .clip_rounded(RADIUS_RAISED)
        .fill(BG)
        .box_shadow(Shadow {
            spread: 1.0,
            color: hairline_strong(),
            inset: true,
            ..Shadow::default()
        })
        .hit()
        .cursor(Cursor::Default)
        .padding(card_pad)
        .gap(card_gap)
        .modal(false, |s: &mut AppState| s.finish_tour())
        .child(header)
        .child(body)
        .children((!compact_game_pane).then_some(shortcut_row).flatten())
        .child(dots)
        .child(footer);

    let mut layers = Vec::with_capacity(2);
    if let Some(rect) = anchor_rect.filter(|r| r[2] > 0.0 && r[3] > 0.0) {
        layers.push(tour_spotlight_scrim(rect, vw, vh));
    } else {
        card_box = card_box.modal_scrim(BG.alpha(0.58));
    }
    let card = if spec.id == "game-pane"
        && let (Some(anchor), Some(manage)) = (
            anchor_rect.filter(|r| r[2] > 0.0 && r[3] > 0.0),
            manage_rect.filter(|r| r[2] > 0.0 && r[3] > 0.0),
        ) {
        let min_x = SPACE_16;
        let anchor_right = anchor[0] + anchor[2];
        let manage_right = manage[0] + manage[2];
        if manage_right + SPACE_16 + card_w <= vw - SPACE_16 {
            let x = (manage_right + SPACE_16)
                .max(anchor_right + SPACE_16)
                .max(min_x)
                .min((vw - card_w - SPACE_16).max(min_x));
            let y = anchor[1]
                .max(exo_kit::TOP_BAR_H + SPACE_16)
                .min((vh - scaled(340.0) - SPACE_16).max(exo_kit::TOP_BAR_H + SPACE_16));
            apply_sheet_motion(card_box).pin(Some(x), Some(y), None, None)
        } else {
            let fits_right = anchor_right + SPACE_16 + card_w <= vw - SPACE_16;
            // The page puts Play and its icon buttons low in the hero;
            // when the card cannot sit to their right, it takes the empty
            // upper-left of the hero rather than covering the action row.
            let x = if fits_right {
                (anchor_right + SPACE_16).max(min_x)
            } else {
                min_x
            };
            let y = if fits_right {
                (manage[1] - scaled(204.0)).max(exo_kit::TOP_BAR_H + SPACE_4)
            } else {
                (anchor[1] - scaled(204.0) - SPACE_16).max(exo_kit::TOP_BAR_H + SPACE_4)
            };
            apply_sheet_motion(card_box).pin(Some(x), Some(y), None, None)
        }
    } else {
        apply_sheet_motion(card_box).anchored(anchor_key, side, align, SPACE_16)
    };
    layers.push(card);
    layers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::GamepadAction;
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
    fn the_first_start_is_a_note_over_the_library_that_says_what_was_found() {
        let mut s = AppState::with_demo_games();
        s.selected_game_id = None;
        let stores = store_ids(&s);
        assert!(!stores.is_empty());
        s.welcome_begin();
        assert!(s.setup.welcome && s.room == Room::Library);
        let title = welcome_title(&s);
        assert!(
            title.starts_with(&format!("Found {} games in ", s.games.len())),
            "{title}"
        );
        assert!(
            title.contains(exo_rpc::types::store_label(&stores[0])),
            "{title}"
        );

        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("welcome-note").is_some());
        assert!(
            rt.presented("welcome-backup").is_none(),
            "no backup offered"
        );
        assert!(rt.presented("library-empty-state").is_none());
        tap_key(&mut rt, "welcome-done", 0.2);
        assert!(!rt.state.setup.welcome);
        assert!(rt.state.selected_game_id.is_some());
        rt.frame(1.0);
        rt.settle_all();
        rt.frame(1.1);
        assert!(rt.presented("welcome-note").is_none());
    }

    #[test]
    fn the_note_counts_while_it_looks_and_names_at_most_three_stores() {
        let mut s = AppState::with_demo_games();
        s.games.clear();
        s.refreshing = true;
        assert_eq!(welcome_title(&s), "Looking for your games…");
        s.refreshing = false;
        assert_eq!(welcome_title(&s), "Welcome to Exo");
        let ids = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(store_list(&ids(&["steam"])), "Steam");
        assert_eq!(
            store_list(&ids(&["steam", "epic", "riot"])),
            format!(
                "Steam, {} and {}",
                exo_rpc::types::store_label("epic"),
                exo_rpc::types::store_label("riot")
            )
        );
        assert!(
            store_list(&ids(&["steam", "epic", "riot", "gog", "xbox"])).ends_with(" and 2 more")
        );
    }

    #[test]
    fn a_backup_on_the_note_ignores_presses_while_it_restores() {
        let mut s = AppState::with_demo_games();
        s.welcome_begin();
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
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("welcome-backup").is_some());
        tap_key(&mut rt, "welcome-fresh", 0.2);
        assert!(
            !rt.state.wp4.restore_held,
            "busy restore decline must not fire"
        );
        assert!(
            rt.state
                .pc
                .backup
                .as_ref()
                .is_some_and(|b| b.offer.is_some())
        );
        assert!(rt.state.setup.welcome);
    }

    #[test]
    fn with_a_backup_the_note_is_that_choice_and_start_fresh_ends_it() {
        let mut s = AppState::with_demo_games();
        s.welcome_begin();
        s.pc.backup = Some(exo_rpc::BackupStatus {
            ok: true,
            offer: Some(exo_rpc::BackupOffer {
                day: "2026-11-01".into(),
                device: "Gaming PC".into(),
                files: 12,
            }),
            ..Default::default()
        });
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("welcome-restore").is_some());
        assert!(
            rt.presented("welcome-done").is_none(),
            "Start fresh is the way out"
        );
        tap_key(&mut rt, "welcome-fresh", 0.2);
        assert!(!rt.state.setup.welcome);
        assert_eq!(rt.state.settings.onboarding_complete, Some(true));
        assert!(
            rt.state
                .pc
                .backup
                .as_ref()
                .is_some_and(|b| b.offer.is_none())
        );
    }
    #[test]
    fn a_start_with_setup_done_or_the_tour_seen_shows_no_note() {
        for prefs in [
            json!({ "setupProgress": "done" }),
            json!({ "tourSeen": 1 }),
            json!({ "setupProgress": "done,pending" }),
        ] {
            let mut s = AppState::with_demo_games();
            s.status = HostStatus::Connected;
            s.apply_settings(exo_rpc::LauncherSettings {
                ui_prefs: prefs.as_object().unwrap().clone().into_iter().collect(),
                ..Default::default()
            });
            assert!(s.setup.loaded && !s.setup.welcome, "{prefs}");
        }
        let mut s = AppState::with_demo_games();
        s.status = HostStatus::Connected;
        s.apply_settings(exo_rpc::LauncherSettings::default());
        assert!(s.setup.welcome);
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
            assert!(!step.body.contains("Immersive mode"), "{}", step.body);
            assert!(
                !step.body.contains("Settings \u{203a} About.")
                    && !step.body.contains("Settings › About,"),
                "{}",
                step.body
            );
        }
    }

    fn rects_intersect(a: [f32; 4], b: [f32; 4]) -> bool {
        let eps = 0.5;
        a[0] + a[2] > b[0] + eps
            && b[0] + b[2] > a[0] + eps
            && a[1] + a[3] > b[1] + eps
            && b[1] + b[3] > a[1] + eps
    }

    #[test]
    fn v7_every_tour_anchor_key_exists_in_the_ui_and_fits_1280() {
        for (vw, vh) in [
            (1280.0f32, 720.0f32),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
        ] {
            let mut s = AppState::with_demo_games();
            s.chrome.top_bar_width = vw;
            s.chrome.window_height = vh;
            s.settings.reduce_motion = true;
            s.start_tour();
            let mut rt = Runtime::new(s, shell::view, (vw, vh), Env::new(true, 1.0));
            for (idx, step) in TOUR_STEPS.iter().enumerate() {
                rt.update(|st, _| st.tour_go(idx));
                rt.frame(idx as f64 * 0.2);
                rt.settle_all();
                rt.frame(idx as f64 * 0.2 + 0.02);
                rt.settle_all();
                rt.frame(idx as f64 * 0.2 + 0.04);
                let (anchor, _) = rt.presented(step.anchor).unwrap_or_else(|| {
                    panic!(
                        "tour step {idx} ({}) anchor '{}' missing in UI at {vw}x{vh}",
                        step.id, step.anchor
                    )
                });
                let (card, _) = rt
                    .presented("exo-tour-card")
                    .unwrap_or_else(|| panic!("missing tour card at step {idx}"));
                assert!(
                    card[0] >= -1.0
                        && card[1] >= -1.0
                        && card[0] + card[2] <= vw + 1.0
                        && card[1] + card[3] <= vh + 1.0,
                    "tour card at step {idx} ({}) overflowed {vw}x{vh}: {card:?}",
                    step.id
                );
                assert!(
                    !rects_intersect(card, anchor),
                    "tour card at step {idx} ({}) overlapped anchor '{}' at {vw}x{vh}: card={card:?} anchor={anchor:?}",
                    step.id,
                    step.anchor
                );
                assert!(
                    rt.presented("exo-tour-spotlight").is_some(),
                    "spotlight frame missing at step {idx} ({}) {vw}x{vh}",
                    step.id
                );
                for pane in [
                    "exo-tour-scrim-top",
                    "exo-tour-scrim-bottom",
                    "exo-tour-scrim-left",
                    "exo-tour-scrim-right",
                ] {
                    if let Some((sr, _)) = rt.presented(pane) {
                        assert!(
                            !rects_intersect(sr, anchor),
                            "scrim {pane} dimmed anchor '{}' at step {idx} {vw}x{vh}: scrim={sr:?} anchor={anchor:?}",
                            step.anchor
                        );
                    }
                }
                if step.id == "game-pane" {
                    // The step points at the hero's controls, so they must be
                    // on screen and clear of the card for the check to mean
                    // anything.
                    let (play, _) = rt.presented("gp2-captures-button").unwrap_or_else(|| {
                        panic!("game-pane tour step must find the page's controls at {vw}x{vh}")
                    });
                    assert!(
                        !rects_intersect(card, play),
                        "game-pane tour card covered the controls at {vw}x{vh}: card={card:?} controls={play:?}"
                    );
                }
                if matches!(step.id, "game-pane" | "search")
                    && let Some((pane, _)) = rt.presented("library-detail-pane")
                {
                    assert!(
                        card[0] >= pane[0] - 1.0,
                        "{} tour card overlapped the game list at {vw}x{vh}: card={card:?} pane={pane:?}",
                        step.id
                    );
                }
            }
        }
    }

    #[test]
    fn replaying_the_tour_teaches_the_official_discord_tab() {
        let mut s = AppState::with_demo_games();
        s.settings.onboarding_complete = Some(true);
        let mut rt = Runtime::new(s, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        tap_key(&mut rt, "nav-settings", 0.1);
        rt.settle_all();
        tap_key(&mut rt, "set-sec-about", 0.2);
        rt.settle_all();
        tap_key(&mut rt, "set-about-tour", 0.3);
        rt.settle_all();
        for step in 1..=5 {
            tap_key(&mut rt, "exo-tour-next", 0.3 + f64::from(step) * 0.1);
            rt.settle_all();
        }
        assert_eq!(rt.state.setup.beat, Some(5));
        let page = crate::settings_host_tests::words(&rt);
        assert!(page.contains("Use the official Discord app in its tab"));
        assert!(!page.contains("Voice calls stay in the top bar"));
    }

    #[test]
    fn tour_points_at_full_page_actions_and_mouse_click_never_shows_focus_ring() {
        let mut s = AppState::with_demo_games();
        s.start_tour();
        let mut rt = Runtime::new(s, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        // Mouse click on Next advances to step 2 (game-pane) without showing a focus ring.
        tap_key(&mut rt, "exo-tour-next", 0.2);
        assert_eq!(rt.state.setup.beat, Some(1));
        assert!(
            !rt.elements().iter().any(|e| e.focus_visible),
            "mouse click on tour Next must not show a focus ring on any button"
        );
        let pane = rt.presented("library-detail-pane").expect("detail pane").0;
        assert!((pane[2] * rt.env().scale - 2560.0).abs() < 1.0);
        assert!(rt.presented("library-list").is_none());
        let card2 = rt.presented("exo-tour-card").expect("step 2 card").0;
        let anchor2 = rt.presented("gp-actions").expect("gp-actions").0;
        assert!(
            !rects_intersect(card2, anchor2),
            "step 2 overlapped gp-actions"
        );
        assert!(
            card2[0] >= 0.0 && card2[0] + card2[2] <= 2560.0,
            "step 2 escaped the window at 2560: card={card2:?}"
        );

        // The search step must leave its anchor clear.
        tap_key(&mut rt, "exo-tour-next", 0.4);
        assert_eq!(rt.state.setup.beat, Some(2));
        assert!(
            !rt.elements().iter().any(|e| e.focus_visible),
            "mouse click must not show a focus ring on exo-tour-close or any tour button"
        );
        let card3 = rt.presented("exo-tour-card").expect("step 3 card").0;
        let anchor3 = rt.presented("search-capsule").expect("search-capsule").0;
        assert!(
            !rects_intersect(card3, anchor3),
            "step 3 overlapped search-capsule"
        );
        assert!(
            card3[0] >= 0.0 && card3[0] + card3[2] <= 2560.0,
            "step 3 escaped the window at 2560: card={card3:?}"
        );
    }

    #[test]
    fn v7_tour_supports_gamepad_navigation_and_closes_settings_on_replay() {
        let mut s = AppState::with_demo_games();
        s.open_settings();
        assert!(s.settings_open);
        s.start_tour();
        assert!(!s.settings_open);
        assert_eq!(s.setup.beat, Some(0));

        let mut tx = rune::Tx::default();
        s.apply_gamepad_action(GamepadAction::Right, &mut tx);
        assert_eq!(s.setup.beat, Some(1));
        s.apply_gamepad_action(GamepadAction::Left, &mut tx);
        assert_eq!(s.setup.beat, Some(0));
        s.apply_gamepad_action(GamepadAction::Confirm, &mut tx);
        assert_eq!(s.setup.beat, Some(1));
        s.apply_gamepad_action(GamepadAction::Back, &mut tx);
        assert_eq!(s.setup.beat, None);
    }

    #[test]
    fn setup_plurals_format_singular_and_plural_counts() {
        assert_eq!(count_word(0, "store", "stores"), "0 stores");
        assert_eq!(count_word(1, "store", "stores"), "1 store");
        assert_eq!(count_word(2, "store", "stores"), "2 stores");
    }
}
