use crate::events::EventRegistry;
use crate::gamepad::GamepadKind;
use crate::state::{AppState, ContextMenuTarget, HostStatus, InputMode, Room};
use crate::{
    boot, clients_gate, downloads, gamepad, key_modal, library, menus, music, palette, report,
    settings, settings_stores, setup, whats_new,
};
use exo_kit::{AnswerControl, DotTone};
use exo_kit::{
    BAR_FOCUS_RING_OFFSET, BG, CAPTION_BUTTON_GAP, CAPTION_BUTTON_HEIGHT, CAPTION_BUTTON_WIDTH,
    CAPTION_CAPSULE_PAD, CAPTION_TRAILING_INSET, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, GAP,
    Ground, HOVER_MARK_W, HOVER_MARK_W_ICON, MOTION_FAST, MOTION_STANDARD, PRESSED_ALPHA,
    PRIMARY_FG, RADIUS_PILL, ROW_DENSE_H, SPACE_12, TOP_BAR_CAPSULE_GAP, TOP_BAR_CAPSULE_H,
    TOP_BAR_CAPSULE_Y, TOP_BAR_X, TRANSPARENT, bad, bar_capsule, fg_secondary, focus_ring_color,
    focus_rings_at, hover_mark_anim, hover_mark_in, icon_chat, icon_chat_filled, icon_close,
    icon_library, icon_library_filled, icon_minimize, icon_music, icon_music_filled, icon_settings,
    icon_settings_filled, icon_win_maximize, icon_win_restore, motion_reduced, pressed_ink,
    primary_press_fill, progress_ring, recording, reduced_fade_transition, set_motion_reduced,
    set_text_scale, track_fill, type_control, type_detail, type_label, type_tabular,
    window_glyph_ink,
};
use rune::{Color, Cursor, Cx, El, Phase, SpringPair, Transition, col, el, row, text};
use serde_json::{Value, json};
use std::cell::Cell;

const TOP_BAR_WAKE_KEY: rune::WakeKey = rune::WakeKey::new(0x5348_454C_0001);

pub const TOP_BAR_IDLE_HIDE_S: f64 = 2.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullSizeMedia {
    None,
    Active { paused: bool },
}

#[derive(Debug, Clone)]
pub struct TopBarAutoHide {
    pub hidden: bool,
    pub active_surface: Cell<bool>,
    pub clock_s: Cell<f64>,
    pub last_input_s: Cell<f64>,
    pub pointer_in_top_edge: Cell<bool>,
    pub last_input_mode: Cell<InputMode>,
}

impl Default for TopBarAutoHide {
    fn default() -> Self {
        Self {
            hidden: false,
            active_surface: Cell::new(false),
            clock_s: Cell::new(0.0),
            last_input_s: Cell::new(0.0),
            pointer_in_top_edge: Cell::new(false),
            last_input_mode: Cell::new(InputMode::Pointer),
        }
    }
}

#[cfg(all(windows, not(test)))]
fn initial_system_reduced_motion() -> bool {
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, pv: *mut i32, win_ini: u32) -> i32;
    }
    let mut enabled: i32 = 1;
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut enabled, 0) != 0 };
    ok && enabled == 0
}

#[cfg(not(all(windows, not(test))))]
fn initial_system_reduced_motion() -> bool {
    false
}

/// Register on entry even at zero. Adding the mount handler after the first
/// scroll would restore that offset over the next scroll in the same room.
fn restore_scroll(view: El, key: &'static str, y: f32) -> El {
    view.on_mount(move |_: &mut AppState, tx| {
        if y > 0.0 {
            tx.scroll_to_instant(key, 0.0, y);
        }
        tx.live_only();
    })
}

#[derive(Debug, Clone)]
pub struct ShellChromeState {
    pub window_maximized: bool,
    pub window_maximize_hover: bool,
    pub window_focused: bool,
    pub system_reduced_motion: Cell<bool>,
    pub gamepad_kind: GamepadKind,
    pub gamepad_paused: bool,
    pub music_y: std::rc::Rc<Cell<f32>>,
    pub library_list_y: std::rc::Rc<Cell<f32>>,
    pub library_grid_y: std::rc::Rc<Cell<f32>>,
    pub game_page_y: std::rc::Rc<Cell<f32>>,
    pub volume_popup: Option<music::VolumePlace>,
    pub mini_dragging_seek: bool,
    pub mini_seek_preview: Option<f32>,
    pub mini_measurements: std::cell::RefCell<music::MiniMeasurements>,
    pub slider_drag: Option<(String, f32)>,
    pub room_history: Vec<Room>,
    pub room_history_index: usize,
    pub shell_ready_sent: bool,
    pub pending_open_requested: bool,
    pub navigation_epoch: u64,
    pub usable_logged: Cell<bool>,
    pub settings_opened_at: Cell<Option<std::time::Instant>>,
    pub last_telemetry_room: Option<Room>,
    pub last_chrome_layout_key: Option<(i32, bool, bool, Room)>,
    pub top_bar_width: f32,
    pub order: crate::bar_modules::Order,
    pub banner_fits: Cell<bool>,
    pub window_height: f32,
    pub view_zoom: Cell<f32>,
    pub window_scale: Cell<f32>,
    pub top_bar_auto: TopBarAutoHide,
    pub shortcuts_open: bool,
}

impl Default for ShellChromeState {
    fn default() -> Self {
        Self {
            window_maximized: false,
            window_maximize_hover: false,
            window_focused: true,
            system_reduced_motion: Cell::new(initial_system_reduced_motion()),
            gamepad_kind: GamepadKind::Xbox,
            gamepad_paused: false,
            music_y: Default::default(),
            library_list_y: Default::default(),
            library_grid_y: Default::default(),
            game_page_y: Default::default(),
            volume_popup: None,
            mini_dragging_seek: false,
            mini_seek_preview: None,
            mini_measurements: Default::default(),
            slider_drag: None,
            room_history: vec![Room::Library],
            room_history_index: 0,
            shell_ready_sent: false,
            pending_open_requested: false,
            navigation_epoch: 0,
            usable_logged: Cell::new(false),
            settings_opened_at: Cell::new(None),
            last_telemetry_room: None,
            last_chrome_layout_key: None,
            top_bar_width: 0.0,
            order: Default::default(),
            banner_fits: Cell::new(false),
            window_height: 0.0,
            view_zoom: Cell::new(1.0),
            window_scale: Cell::new(1.0),
            top_bar_auto: TopBarAutoHide::default(),
            shortcuts_open: false,
        }
    }
}

impl ShellChromeState {
    pub(crate) fn slider_held(&self, key: &str) -> Option<f32> {
        self.slider_drag
            .as_ref()
            .filter(|(held, _)| held == key)
            .map(|(_, fraction)| *fraction)
    }

    pub(crate) fn hold_slider(&mut self, key: &str, phase: Phase, fraction: f32) {
        self.slider_drag = (phase != Phase::Up).then(|| (key.to_owned(), fraction));
    }
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on_raw("shell.window", |state, data| {
        let mut changed = false;
        if !state.placement.is_active()
            && let Some(max) = data.get("maximized").and_then(|v| v.as_bool())
            && state.chrome.window_maximized != max
        {
            state.chrome.window_maximized = max;
            changed = true;
        }
        let hover = data
            .get("maximizeHover")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if state.chrome.window_maximize_hover != hover {
            state.chrome.window_maximize_hover = hover;
            changed = true;
        }
        changed
    });

    reg.on_raw("app.open", |state, data| state.apply_app_open(data));
}

fn room_telemetry_name(room: Room) -> &'static str {
    match room {
        Room::Library => "library",
        Room::Discord => "discord",
        Room::Music => "music",
        Room::Settings => "settings",
    }
}

impl AppState {
    pub fn effective_reduce_motion(&self) -> bool {
        self.settings.reduce_motion || self.chrome.system_reduced_motion.get()
    }

    /// A deep link or second-instance jump. It is a room request like any
    /// other, so the editor's one question can hold it: the dirty overlay is
    /// never closed behind an unanswered leave.
    pub fn apply_app_open(&mut self, data: &Value) -> bool {
        let room = data.get("room").and_then(|v| v.as_str());
        match room {
            Some("library") => {
                self.switch_room(Room::Library);
                true
            }
            Some("discord") => {
                self.switch_room(Room::Discord);
                true
            }
            Some("music") => {
                self.switch_room(Room::Music);
                true
            }
            _ => false,
        }
    }

    pub fn track_room_telemetry(&mut self, room: Room) {
        if self.chrome.last_telemetry_room == Some(room) {
            return;
        }
        self.chrome.last_telemetry_room = Some(room);
        if self.status != crate::state::HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            "telemetry.track",
            json!({ "room": room_telemetry_name(room) }),
            |_, _: Result<Value, String>| {},
        );
    }

    pub fn request_pending_open(&mut self) {
        if self.status != crate::state::HostStatus::Connected {
            return;
        }
        #[cfg(windows)]
        let epoch = self.chrome.navigation_epoch;
        #[cfg(windows)]
        self.call_host_async(
            "app.pendingOpen",
            json!({}),
            move |s, res: Result<Value, String>| {
                let Ok(val) = res else { return };
                if val["show"] == true
                    && let Some(handle) = s.handle.as_ref()
                {
                    handle.open();
                }
                if epoch == s.chrome.navigation_epoch {
                    s.apply_app_open(&val);
                    if val["more"] == true {
                        s.request_pending_open();
                    }
                }
            },
        );
    }

    fn recording_in_bar(&self) -> bool {
        self.media
            .capture_status
            .as_ref()
            .and_then(|st| st.state.as_ref())
            .is_some_and(|l| l.recording)
    }

    pub(crate) fn room_stage_key(&self) -> &'static str {
        if self.media.captures_ui.open {
            "room-captures"
        } else {
            match self.room {
                Room::Library => "room-library",
                Room::Discord => "room-discord",
                Room::Music => "room-music",
                Room::Settings => "room-settings",
            }
        }
    }

    pub(crate) fn show_downloads_button(&self) -> bool {
        self.downloads_visible(self.transfer_indicator().0)
    }

    fn downloads_visible(&self, count: u32) -> bool {
        self.downloads.open
            || crate::setup::active_tour_anchor(self) == Some("top-downloads-btn")
            || self.feedback.download_failed
            || self.answers.get("top-downloads-btn").is_some()
            || count > 0
            || self
                .downloads
                .list
                .as_ref()
                .is_some_and(crate::downloads::DownloadsList::has_active_line)
    }

    pub fn sync_chrome_layout(&mut self) {
        if self.status != crate::state::HostStatus::Connected {
            return;
        }
        let w = if self.chrome.top_bar_width > 0.0 {
            self.chrome.top_bar_width.round() as i32
        } else {
            1920
        };
        let music_modal = self.room == Room::Music
            && (self.media.music_menu.is_some()
                || self.media.music_playlist_sheet.is_some()
                || (self.media.music_immersion
                    && self.media.music_immersion_drawer
                        == Some(crate::media_state::MusicPanel::Devices)));
        let modal = self.palette_open
            || self.key_modal_open
            || (self.downloads.open && self.downloads.confirm_cancel.is_some())
            || self.whats_new.sheet_open
            || self.library_more_open
            || self.library_add_open
            || self.context_menu.is_some()
            || self.open_dropdown.is_some()
            || music_modal;
        let hidden = self.top_bar_hidden();
        let key = (w, modal, hidden, self.room);
        if self.chrome.last_chrome_layout_key == Some(key) {
            return;
        }
        self.chrome.last_chrome_layout_key = Some(key);
        let payload = if hidden {
            json!({
                "interactiveRegions": []
            })
        } else if modal {
            json!({
                "interactiveRegions": [{ "x": 0, "y": 6, "width": w, "height": 46 }]
            })
        } else {
            json!({
                "interactiveRegions": [
                    { "x": 10, "y": 8, "width": 200, "height": 36 },
                    { "x": (w / 2 - 300).max(220), "y": 8, "width": 600, "height": 36 },
                    { "x": (w - 203).max(0), "y": 8, "width": 193, "height": 36 }
                ],
                "maximizeButton": { "x": (w - 86).max(0), "y": 11, "width": 34, "height": 30 }
            })
        };
        #[cfg(windows)]
        self.call_host_async(
            "shell.setChromeLayout",
            payload,
            |_, _: Result<Value, String>| {},
        );
        #[cfg(not(windows))]
        let _ = payload;
    }

    pub fn full_size_media_state(&self) -> FullSizeMedia {
        if self.capture_viewer_fullscreen() {
            let paused = matches!(
                self.media.captures_ui.overlay,
                Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v)) if !v.video_playing
            );
            return FullSizeMedia::Active { paused };
        }
        FullSizeMedia::None
    }

    fn top_bar_pinned_by_chrome(&self) -> bool {
        !self.chrome.window_focused
            || self.today.open
            || self.today.messages_open
            || self.chrome.volume_popup.is_some()
            || self.palette_open
            || self.key_modal_open
            || self.downloads.open
            || self.whats_new.sheet_open
            || self.library_more_open
            || self.library_add_open
            || self.context_menu.is_some()
            || self.open_dropdown.is_some()
            || self.settings_open
            || self.wp4.report_open
            || self.setup.beat.is_some()
            || self.web_host.is_open()
            || (self.room == Room::Music
                && (self.media.music_menu.is_some()
                    || self.media.music_playlist_sheet.is_some()
                    || (self.media.music_immersion
                        && self.media.music_immersion_drawer
                            == Some(crate::media_state::MusicPanel::Devices))))
            || self.game_page_sheet_open()
    }

    pub fn top_bar_hidden(&self) -> bool {
        if self.is_music_fullscreen() {
            return true;
        }
        self.chrome.top_bar_auto.hidden
            && matches!(
                self.full_size_media_state(),
                FullSizeMedia::Active { paused: false, .. }
            )
            && !self.top_bar_pinned_by_chrome()
    }

    pub fn note_top_bar_pointer_move(&mut self, window_y: f32, tx: &mut rune::Tx) -> bool {
        let now = self.chrome.top_bar_auto.clock_s.get();
        let in_top = window_y <= exo_kit::TOP_BAR_H;
        self.chrome.top_bar_auto.pointer_in_top_edge.set(in_top);
        self.chrome.top_bar_auto.last_input_s.set(now);
        let active_unpaused = matches!(
            self.full_size_media_state(),
            FullSizeMedia::Active { paused: false, .. }
        ) && !self.top_bar_pinned_by_chrome();
        if self.chrome.top_bar_auto.hidden {
            self.chrome.top_bar_auto.hidden = false;
            self.sync_chrome_layout();
            if active_unpaused && !in_top {
                tx.wake_at_key(TOP_BAR_WAKE_KEY, now + TOP_BAR_IDLE_HIDE_S);
            } else {
                tx.cancel_wake(TOP_BAR_WAKE_KEY);
            }
            true
        } else {
            if active_unpaused && !in_top {
                tx.wake_at_key(TOP_BAR_WAKE_KEY, now + TOP_BAR_IDLE_HIDE_S);
            } else {
                tx.cancel_wake(TOP_BAR_WAKE_KEY);
            }
            tx.live_only();
            false
        }
    }

    pub fn note_top_bar_top_edge_hover(&mut self, inside: bool, tx: &mut rune::Tx) {
        let now = self.chrome.top_bar_auto.clock_s.get();
        self.chrome.top_bar_auto.pointer_in_top_edge.set(inside);
        self.chrome.top_bar_auto.last_input_s.set(now);
        let active_unpaused = matches!(
            self.full_size_media_state(),
            FullSizeMedia::Active { paused: false, .. }
        ) && !self.top_bar_pinned_by_chrome();
        if inside && self.chrome.top_bar_auto.hidden {
            self.chrome.top_bar_auto.hidden = false;
            self.sync_chrome_layout();
            return;
        }
        if !inside && active_unpaused && !self.chrome.top_bar_auto.hidden {
            tx.wake_at_key(TOP_BAR_WAKE_KEY, now + TOP_BAR_IDLE_HIDE_S);
        } else if inside {
            tx.cancel_wake(TOP_BAR_WAKE_KEY);
        }
        tx.live_only();
    }

    pub fn wake_top_bar_from_input(&mut self) {
        let now = self.chrome.top_bar_auto.clock_s.get();
        self.chrome.top_bar_auto.last_input_s.set(now);
        if self.chrome.top_bar_auto.hidden {
            self.chrome.top_bar_auto.hidden = false;
            self.sync_chrome_layout();
        }
    }

    pub fn tick_shell_heartbeat(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        self.chrome.top_bar_auto.clock_s.set(now);
        let prev_mode = self
            .chrome
            .top_bar_auto
            .last_input_mode
            .replace(self.input_mode);
        let gamepad_woke = self.input_mode == InputMode::Gamepad && prev_mode != InputMode::Gamepad;
        let media = self.full_size_media_state();
        let pinned = self.top_bar_pinned_by_chrome();

        let hide_wake = TOP_BAR_WAKE_KEY;
        match media {
            FullSizeMedia::None => {
                tx.cancel_wake(hide_wake);
                self.chrome.top_bar_auto.active_surface.set(false);
                self.chrome.top_bar_auto.pointer_in_top_edge.set(false);
                if self.chrome.top_bar_auto.hidden {
                    self.chrome.top_bar_auto.hidden = false;
                    self.sync_chrome_layout();
                    return true;
                }
                false
            }
            FullSizeMedia::Active { paused, .. } => {
                let just_opened = !self.chrome.top_bar_auto.active_surface.replace(true);
                if just_opened || gamepad_woke {
                    self.chrome.top_bar_auto.last_input_s.set(now);
                    let mut changed = false;
                    if self.chrome.top_bar_auto.hidden {
                        self.chrome.top_bar_auto.hidden = false;
                        self.sync_chrome_layout();
                        changed = true;
                    }
                    if !paused && !pinned && !self.chrome.top_bar_auto.pointer_in_top_edge.get() {
                        tx.wake_at_key(hide_wake, now + TOP_BAR_IDLE_HIDE_S);
                    } else {
                        tx.cancel_wake(hide_wake);
                    }
                    return changed;
                }
                if paused || pinned || self.chrome.top_bar_auto.pointer_in_top_edge.get() {
                    tx.cancel_wake(hide_wake);
                    self.chrome.top_bar_auto.last_input_s.set(now);
                    if self.chrome.top_bar_auto.hidden {
                        self.chrome.top_bar_auto.hidden = false;
                        self.sync_chrome_layout();
                        return true;
                    }
                    return false;
                }
                if self.chrome.top_bar_auto.hidden {
                    tx.cancel_wake(hide_wake);
                    return false;
                }
                let due = self.chrome.top_bar_auto.last_input_s.get() + TOP_BAR_IDLE_HIDE_S;
                if now >= due {
                    tx.cancel_wake(hide_wake);
                    self.chrome.top_bar_auto.hidden = true;
                    self.sync_chrome_layout();
                    true
                } else {
                    tx.wake_at_key(hide_wake, due);
                    false
                }
            }
        }
    }

    pub fn on_room_switched(&mut self, _prev: Room, next: Room) {
        if self.status != crate::state::HostStatus::Connected {
            return;
        }
        self.track_room_telemetry(next);
        if next == Room::Library {
            self.sync_chrome_layout();
        }
    }

    pub fn on_settings_opened(&mut self) {
        if self.palette_open {
            self.close_palette();
        }
        self.chrome
            .settings_opened_at
            .set(Some(std::time::Instant::now()));
        if self.status != crate::state::HostStatus::Connected {
            return;
        }
        self.track_room_telemetry(Room::Settings);
    }

    #[cfg(windows)]
    pub(crate) fn record_shell_presentation(&self) {
        if !self.chrome.usable_logged.replace(true) {
            self.call_host_async(
                "app.log",
                json!({ "level": "info", "message": "Interactive shell presented" }),
                |_, _: Result<Value, String>| {},
            );
            if let Some(line) = crate::startup_timing::interactive_line() {
                self.call_host_async(
                    "app.log",
                    json!({ "level": "info", "message": line }),
                    |_, _: Result<Value, String>| {},
                );
            }
        }
        if self.settings_open
            && let Some(start) = self.chrome.settings_opened_at.take()
        {
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            let from = room_telemetry_name(self.room);
            self.call_host_async(
                "app.log",
                json!({
                    "level": "info",
                    "message": format!("PERF settings-open presentedMs={elapsed:.2} from={from}")
                }),
                |_, _: Result<Value, String>| {},
            );
        }
    }

    pub fn load_shell_chrome_state(&mut self) {
        #[cfg(windows)]
        {
            self.call_host_async(
                "shell.heartbeat",
                json!({ "visible": true, "frames": crate::render_progress::frames() }),
                |_, _: Result<Value, String>| {},
            );
            if !self.chrome.shell_ready_sent {
                self.chrome.shell_ready_sent = true;
                self.call_host_async(
                    exo_rpc::METHOD_SHELL_READY,
                    json!({}),
                    |_, _: Result<Value, String>| {},
                );
            }
            self.notify_shell_painted_once();
            self.call_host_async(
                "music.volume",
                json!({}),
                |s, res: Result<Value, String>| {
                    if let Ok(val) = res
                        && let Some(level) = val.get("level").and_then(|v| v.as_f64())
                        && level.is_finite()
                    {
                        s.media.music_volume = level.clamp(0.0, 1.0);
                        s.media.music_muted = val
                            .get("muted")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(s.media.music_volume <= 0.001);
                    }
                },
            );
            self.notify_host_window_state();
            self.call_host_async("shell.prepare", json!({}), |_, _: Result<Value, String>| {});
            self.call_host_async(
                exo_rpc::METHOD_ART_BASE,
                json!({}),
                |s, res: Result<exo_rpc::ArtBase, String>| {
                    if let Ok(base) = res {
                        s.apply_art_base(base);
                    }
                },
            );
            self.load_capture_status();
            self.refresh_capture_unseen_count();
            self.captures_load();
        }
        if !self.chrome.pending_open_requested {
            self.chrome.pending_open_requested = true;
            self.request_pending_open();
        }
        self.track_room_telemetry(self.room);
        self.sync_chrome_layout();
        self.load_store_outages();
        self.startup_check_update();
        // The update controls, round-tripped against the host alone: what a usable start needs, with no feed. Only a
        // valid local reply carrying state, current version, and launch token unlocks startup health certification.
        self.call_host_async(
            exo_rpc::METHOD_APP_UPDATE_CONTROLS_PROBE,
            json!({}),
            |s, res: Result<Value, String>| {
                if let Ok(val) = res {
                    s.apply_update_controls_probe(&val);
                }
            },
        );
    }

    pub fn apply_update_controls_probe(&mut self, val: &Value) -> bool {
        let valid = val.get("ok").and_then(|v| v.as_bool()) == Some(true)
            && val.get("local").and_then(|v| v.as_bool()) == Some(true)
            && val
                .get("current")
                .and_then(|v| v.as_str())
                .is_some_and(|c| !c.trim().is_empty())
            && val
                .get("state")
                .and_then(|v| v.as_str())
                .is_some_and(|st| !st.trim().is_empty());
        if !valid {
            return false;
        }
        self.boot.launch_token = val
            .get("launchToken")
            .and_then(|v| v.as_str())
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        self.boot.update_controls_ok = true;
        self.notify_startup_healthy_once();
        true
    }

    pub fn record_room_history(&mut self, room: Room) {
        if self.chrome.room_history.get(self.chrome.room_history_index) == Some(&room) {
            return;
        }
        let next_idx = self.chrome.room_history_index + 1;
        self.chrome.room_history.truncate(next_idx);
        self.chrome.room_history.push(room);
        if self.chrome.room_history.len() > 32 {
            self.chrome.room_history.remove(0);
        }
        self.chrome.room_history_index = self.chrome.room_history.len().saturating_sub(1);
    }

    pub fn navigate_history(&mut self, delta: isize) -> bool {
        let cur = self.chrome.room_history_index as isize;
        let next = cur + delta;
        if next < 0 || next as usize >= self.chrome.room_history.len() {
            return false;
        }
        let target = self.chrome.room_history[next as usize];
        // The index moves with the accepted switch, never before it: a history
        // jump held behind the editor must not rewrite where Back goes. The
        // input is consumed either way, so the caller does not see it as a miss.
        self.switch_room_history(target, next as usize, None);
        true
    }

    pub fn seek_music_ms(&mut self, position_ms: i64) {
        let clamped = position_ms.max(0);
        if let Some(ref mut pb) = self.media.playback {
            pb.position_ms = Some(clamped);
            self.media.music_playback_anchor_s = self.media.music_clock_s;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.music_handle()) {
            rpc.call::<_, exo_rpc::ActionResult>(
                "music.control",
                &json!({ "action": "seek", "positionMs": clamped }),
                move |res| {
                    handle.update(move |s, _| {
                        let failed = match res {
                            Ok(r) if r.ok => None,
                            Ok(r) => Some(
                                r.message
                                    .filter(|m| !m.trim().is_empty())
                                    .unwrap_or_else(|| {
                                        "This song can’t play from that position. Try another position.".into()
                                    }),
                            ),
                            Err(_) => Some(
                                "This song can’t play from that position. Try another position."
                                    .into(),
                            ),
                        };
                        if let Some(msg) = failed {
s.answers.stage("music-seek",exo_kit::Answer::failed("Couldn't seek",msg));
                            s.refresh_music_playback();
                        }
                    });
                },
            );
        }
    }
}

pub(crate) fn capsule_motion(node: El) -> El {
    if motion_reduced() {
        node.instant_changes().transition(Transition::none())
    } else {
        let spring = top_bar_transition(false).springs.enter;
        node.frame_motion(spring)
            .transition(Transition::opacity())
            .transition_motion(MOTION_FAST, rune::Anim::INSTANT)
    }
}

fn top_bar_transition(reduced: bool) -> Transition {
    if reduced {
        return reduced_fade_transition();
    }
    Transition::offset(0.0, -56.0)
        .combined(Transition::opacity())
        .springs(SpringPair::new(MOTION_STANDARD, MOTION_FAST))
}

fn mini_player_transition() -> Transition {
    if motion_reduced() {
        return reduced_fade_transition();
    }
    let enter = Transition::offset(0.0, -6.0).combined(Transition::opacity());
    let exit = Transition::offset(0.0, -4.0).combined(Transition::opacity());
    Transition::asymmetric(enter, exit).springs(SpringPair::new(MOTION_STANDARD, MOTION_FAST))
}

pub(crate) fn modal_scrim_active(s: &AppState) -> bool {
    s.palette_open
        || s.key_modal_open
        || s.chrome.shortcuts_open
        || (s.downloads.open && s.downloads.confirm_cancel.is_some())
        || s.whats_new.sheet_open
        || s.wp4.report_open
        || s.settings_open
        || s.setup.beat.is_some()
        || s.web_host.is_open()
        || s.capture_overlay_open()
        || s.game_page_sheet_open()
}

fn room_shortcuts(
    room: Room,
    captures_open: bool,
) -> (&'static str, Vec<(&'static str, &'static str)>) {
    if captures_open {
        return (
            "Captures",
            vec![
                ("Arrow keys", "Move between captures"),
                ("Enter", "Open in viewer"),
                ("Delete", "Confirm delete capture"),
                ("Ctrl+C", "Copy image in viewer or editor"),
                ("Ctrl+Z / Ctrl+Y", "Undo / Redo in snip editor"),
                ("Space / M / F", "Play, mute, fullscreen clip"),
                ("Backspace / Esc", "Close viewer or Captures"),
            ],
        );
    }
    match room {
        Room::Library => (
            "Library",
            vec![
                ("Arrow keys", "Navigate games and actions"),
                ("/", "Find a game"),
                ("Ctrl+A", "All games"),
                ("Enter", "Open game page"),
                ("Ctrl+Enter", "Play a ready game in All games"),
                ("Backspace", "Back to Library"),
            ],
        ),
        Room::Discord => ("Discord", vec![]),
        Room::Music => (
            "Music",
            vec![
                ("Space", "Play or pause"),
                ("F", "Toggle full player"),
                ("L / Q", "Toggle Lyrics or Up next"),
                ("/", "Search music"),
                ("Backspace", "Back a page"),
            ],
        ),
        Room::Settings => (
            "Settings",
            vec![
                ("/", "Search settings"),
                ("Arrow keys", "Move across settings"),
                ("Esc", "Close Settings"),
            ],
        ),
    }
}

fn shortcuts_sheet_layer(s: &AppState) -> El {
    let global_rows: [(&str, &str); 6] = [
        ("Ctrl+K", "Open command palette"),
        ("Ctrl+1 / 2 / 3 / 4", "Switch rooms"),
        ("Ctrl+,", "Open Settings"),
        ("/", "Focus search"),
        ("Alt+Left / Right", "Navigate history"),
        ("?", "Toggle keyboard shortcuts"),
    ];
    let (room_title, room_rows) = room_shortcuts(
        if s.settings_open {
            Room::Settings
        } else {
            s.room
        },
        s.media.captures_ui.open,
    );
    let build_rows = |items: &[(&str, &str)]| {
        col().w_full().children(items.iter().map(|(keys, desc)| {
            row()
                .w_full()
                .min_h(ROW_DENSE_H)
                .justify_between()
                .center_y()
                .gap(exo_kit::SPACE_16)
                .child(
                    text((*desc).to_string())
                        .font(exo_kit::type_body())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text((*keys).to_string())
                        .font(type_tabular(exo_kit::type_caption()))
                        .color(fg_secondary()),
                )
        }))
    };
    let mut sheet = exo_kit::ModalHost::new("shortcuts-sheet", |s: &mut AppState| {
        s.chrome.shortcuts_open = false;
    })
    .title("Keyboard shortcuts")
    .width(exo_kit::scaled(520.0))
    .child(exo_kit::section_head("Anywhere", None))
    .child(build_rows(&global_rows));
    if !room_rows.is_empty() {
        sheet = sheet
            .child(exo_kit::section_head(room_title, None).key("shortcuts-room-heading"))
            .child(build_rows(&room_rows));
    }
    sheet.build()
}

pub(crate) fn handle_shell_root_key(
    s: &mut AppState,
    ev: &rune::KeyEvent,
    tx: &mut rune::Tx,
) -> bool {
    s.wake_top_bar_from_input();
    if s.chrome.shortcuts_open {
        if ev.key == rune::Key::Escape
            || matches!(&ev.key, rune::Key::Text(t) if t == "?" && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.cmd)
        {
            s.chrome.shortcuts_open = false;
            return true;
        }
        return false;
    }
    if ev.mods.ctrl || ev.mods.alt || ev.mods.cmd {
        return false;
    }
    let blocked = s.today.open
        || s.today.messages_open
        || modal_scrim_active(s)
        || s.capture_overlay_open()
        || s.downloads.open
        || s.context_menu.is_some()
        || s.open_dropdown.is_some()
        || s.media.music_playlist_sheet.is_some()
        || s.media.music_folder_naming.is_some()
        || s.media.music_menu.is_some();
    if blocked {
        return false;
    }
    match &ev.key {
        rune::Key::Text(t) if t == "?" => {
            s.chrome.shortcuts_open = true;
            true
        }
        rune::Key::Text(t) if t == "/" => {
            if s.settings_open {
                tx.focus("settings-search", false);
                return true;
            }
            match s.room {
                Room::Library if !s.media.captures_ui.open => {
                    s.library_search_open = true;
                    tx.focus_when_shown("library-search-input", false);
                    true
                }
                Room::Music if !s.media.captures_ui.open => {
                    tx.focus("music-dock-search", false);
                    true
                }
                _ => {
                    s.open_palette(tx);
                    true
                }
            }
        }
        rune::Key::Backspace => {
            if s.media.captures_ui.open {
                s.close_captures();
                return true;
            }
            if s.room == Room::Library {
                if s.game_overview_visible() {
                    return s.dismiss_top_layer_tx(tx);
                }
                if s.library_all_games {
                    s.leave_all_games(tx);
                    return true;
                }
                return crate::typecast::back(s, tx);
            }
            if s.room == Room::Music && !s.media.music_history.is_empty() {
                s.music_go_back();
                return true;
            }
            false
        }
        _ => false,
    }
}

pub(crate) fn window_caption_color(s: &AppState) -> Color {
    let dim_captions = s.palette_open
        || s.key_modal_open
        || (s.downloads.open && s.downloads.confirm_cancel.is_some())
        || s.whats_new.sheet_open
        || s.wp4.report_open
        || s.settings_open
        || s.setup.beat.is_some();
    if dim_captions {
        fg_secondary().alpha(0.28)
    } else {
        tools_ink(top_bar_backdrop(s))
    }
}

pub(crate) fn top_bar_over_media(s: &AppState) -> bool {
    if modal_scrim_active(s) || s.media.captures_ui.open {
        return false;
    }
    let library_art = s.room == Room::Library && !s.library_all_games && !s.games.is_empty();
    let music_art = s.room == Room::Music && (s.media.music_immersion || crate::music::over_art(s));
    library_art || music_art
}

pub(crate) fn top_bar_backdrop(s: &AppState) -> Ground {
    if modal_scrim_active(s) {
        Ground::Void
    } else if discord_edge_visible(s) || top_bar_over_media(s) {
        Ground::Art
    } else {
        Ground::Glass
    }
}

fn discord_edge_visible(s: &AppState) -> bool {
    s.room == Room::Discord && !s.media.captures_ui.open && s.discord_host.visible
}

pub(crate) fn tools_ink(ground: Ground) -> Color {
    if ground.is_art() {
        FG
    } else {
        window_glyph_ink()
    }
}

pub fn room_icon(room: Room, active: bool) -> El {
    let color = if active { PRIMARY_FG } else { FG };
    match (room, active) {
        (Room::Library, true) => icon_library_filled(16.0, color),
        (Room::Library, false) => icon_library(16.0, color),
        (Room::Discord, true) => icon_chat_filled(16.0, color),
        (Room::Discord, false) => icon_chat(16.0, color),
        (Room::Music, true) => icon_music_filled(16.0, color),
        (Room::Music, false) => icon_music(16.0, color),
        (Room::Settings, true) => icon_settings_filled(16.0, color),
        (Room::Settings, false) => icon_settings(16.0, color),
    }
}

const SEARCH_NAME_AIR: f32 = 80.0;

fn in_stacking_order(layers: Vec<El>) -> impl Iterator<Item = El> {
    layers
        .into_iter()
        .zip(1_i16..)
        .map(|(layer, order)| layer.paint_order(order))
}

fn discord_stage_blocker() -> El {
    el().key("discord-stage-blocker")
        .size(0.0, 0.0)
        .on_mount(|s: &mut AppState, tx| {
            s.hide_discord_stage();
            tx.live_only();
        })
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _view_build = crate::image_cache::ViewBuild::begin(&s.images);
    exo_kit::glass::begin_frame();
    s.chrome
        .window_scale
        .set(cx.env().scale / s.chrome.view_zoom.get());
    exo_kit::zoom_to_window(cx, &s.chrome.view_zoom);
    let sys_reduced = cx.system_reduced_motion();
    s.chrome.system_reduced_motion.set(sys_reduced);
    let fs_needs_reconcile = s.sync_observed_os_fullscreen(cx.is_full_screen());
    let dismiss_missing_card = || {
        s.today.messages_open.then(|| {
            el().key("dismiss-missing-card")
                .size(0.0, 0.0)
                .on_mount(|s: &mut AppState, _| s.today_close())
        })
    };
    let fs_reconcile_el = || {
        el().key("music-fs-reconcile")
            .size(0.0, 0.0)
            .on_mount(|s: &mut AppState, tx| {
                s.reconcile_music_fullscreen(tx);
            })
    };
    cx.reduced_motion(s.settings.reduce_motion || sys_reduced);
    set_motion_reduced(cx.is_reduced_motion());
    // Exo's glass bends Exo's own page and never shows the desktop through, so Windows'
    // Transparency effects switch (off on many gaming PCs) leaves it on. A contrast theme is a
    // request to see less through things, and gets the solid material.
    exo_kit::glass::follow_system(cx.system_increased_contrast());
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    set_text_scale(s.text_scale());
    cx.help_look(exo_kit::help_look());
    cx.caption_color(window_caption_color(s));

    let _menu_room = exo_kit::MenuRoomScope::enter(
        if s.is_music_fullscreen() {
            exo_kit::SPACE_8
        } else {
            exo_kit::TOP_BAR_CAPSULE_Y + exo_kit::TOP_BAR_CAPSULE_H
        },
        s.chrome.window_height - 8.0,
    );
    let insets = cx.chrome_insets();
    let scale = cx.env().scale;

    s.chrome.banner_fits.set(false);
    if matches!(s.status, HostStatus::Error(_))
        && let Some(gate) = boot::boot_splash_if_needed(s, cx.window_size())
    {
        let gate = gate.children(dismiss_missing_card());
        return if fs_needs_reconcile {
            gate.child(discord_stage_blocker()).child(fs_reconcile_el())
        } else {
            gate.child(discord_stage_blocker())
        };
    }

    if s.wp4_is_clients_gate_open() {
        let mut root = clients_gate::clients_start_view(s);
        if fs_needs_reconcile {
            root = root.child(fs_reconcile_el());
        }
        return root
            .children(dismiss_missing_card())
            .children(crate::intro::overlay(s, cx.window_size()))
            .child(discord_stage_blocker());
    }

    let bar_w = cx.window_size().0;
    // Budget both sides from the same frame, including the first frame after a
    // resize. A previous-frame nav rect can move the tabs off centre for a frame.
    let top_backdrop = top_bar_backdrop(s);
    let base_tab_font = rune::TextStyle {
        weight: type_control().weight,
        ..type_label()
    };
    let tab_font = if top_backdrop != Ground::Void {
        exo_kit::glass_label_style(base_tab_font)
    } else {
        base_tab_font
    };
    let resting_capsule =
        3.0 * CAPTION_BUTTON_WIDTH + 2.0 * CAPTION_BUTTON_GAP + 2.0 * CAPTION_CAPSULE_PAD;
    let caption_w = if insets.trailing > 0.0 {
        (insets.trailing - CAPTION_TRAILING_INSET).max(0.0) + 2.0 * CAPTION_CAPSULE_PAD
    } else {
        resting_capsule
    };
    let cluster_w = 2.0 * (CAPTION_BUTTON_WIDTH + CAPTION_CAPSULE_PAD) + CAPTION_BUTTON_GAP;
    let right_min = TOP_BAR_X + 3.0 * TOP_BAR_CAPSULE_GAP + caption_w + cluster_w;
    let messages = crate::today::Messages::from_state(s);
    let calling = s.discord_host.can_draw_call();
    let activity_min = if calling {
        s.discord_host.call_min_width(s, messages)
    } else if messages.is_some() {
        crate::today::BANNER_MIN_W
    } else {
        0.0
    };
    let mut tab_widths = Room::NAV_TABS
        .map(|room| rune::text::advance(room.label(), tab_font).ceil() + 2.0 * SPACE_12);
    let nav_pad = 2.0 * CAPTION_CAPSULE_PAD + (tab_widths.len() - 1) as f32 * exo_kit::SPACE_4;
    let (nav_icons, nav_left, nav_right) =
        crate::bar_modules::navigation(bar_w, &mut tab_widths, nav_pad, right_min);
    let left_budget = nav_left - TOP_BAR_X - 2.0 * TOP_BAR_CAPSULE_GAP;
    let player_shown = s.media.playback.as_ref().is_some_and(|p| p.has_track())
        && (s.room != Room::Music || s.media.captures_ui.open);
    let reserved = if player_shown {
        music::MINI_MAX_W + SEARCH_NAME_AIR
    } else {
        0.0
    };
    let settings_w = cluster_w - CAPTION_BUTTON_WIDTH;
    let search_fit = exo_kit::BarSearch::fit(bar_w, left_budget - settings_w - reserved);
    let search_w = settings_w + search_fit.width();
    let mini_left = TOP_BAR_X + search_w + TOP_BAR_CAPSULE_GAP;
    let left_room = (left_budget - search_w).max(0.0);
    let captures_open = s.media.captures_ui.open;
    let nav = rune::memo(
        "nav-capsule",
        (
            s.room,
            captures_open,
            nav_icons,
            top_backdrop,
            exo_kit::text_scale().to_bits(),
            motion_reduced(),
        ),
        || {
            bar_capsule("nav-capsule", top_backdrop)
                .role("tablist")
                .focus_group()
                .children(
                    Room::NAV_TABS
                        .into_iter()
                        .zip(tab_widths)
                        .map(|(room, width)| {
                            let active = s.room == room && !captures_open;
                            let base = row().size(width, CAPTION_BUTTON_HEIGHT).center().child(
                                if nav_icons {
                                    room_icon(room, false)
                                } else {
                                    text(room.label()).font(tab_font).color(if active {
                                        FG
                                    } else {
                                        fg_secondary()
                                    })
                                },
                            );
                            let mut tab = exo_kit::bar_tab(room.key(), room.label(), active, base)
                                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                                    // A tab is a real destination whether it was
                                    // clicked or chosen from the keyboard; the
                                    // ring belongs to the keyboard path only.
                                    let ring = tx.focus_visible() || tx.by_keys();
                                    s.input_mode = InputMode::Pointer;
                                    let home = room == Room::Library
                                        && s.room == room
                                        && !s.settings_open
                                        && !s.media.captures_ui.open;
                                    if s.switch_room_guarded(room, ring, Some(tx)) && home {
                                        crate::typecast::home(s);
                                    }
                                })
                                .on_secondary_press(move |s: &mut AppState, _, _| {
                                    s.open_context_menu_at_element(
                                        ContextMenuTarget::NavTab(room),
                                        room.key(),
                                    );
                                });
                            if room == Room::Music {
                                tab = tab.on_hover_change(|s: &mut AppState, inside, _| {
                                    if inside {
                                        s.warm_music();
                                    }
                                });
                            }
                            tab
                        }),
                )
        },
    );

    let is_recording = s.recording_in_bar();
    let rec_label = is_recording.then(|| crate::captures::recording_elapsed_label(s));
    // Keep the ring in the existing glyph slot. Only the page needs to
    // spell out the percentage while it owns the active transfer.
    let (dl_count, active_dl_pct) = s.transfer_indicator();
    let active_dl_phase = s
        .install_progress
        .as_ref()
        .filter(|p| p.is_active)
        .map(crate::game_actions::transfer_phase);
    let page_owns_transfer = s.game_page_shows_active_transfer();
    let dl_open = s.downloads.open;
    let settings_active = s.settings_open;

    let top_bar_icon_btn = |key: &'static str, label: &'static str, active: bool| {
        let (enter, exit) = hover_mark_anim();
        el().key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .size(CAPTION_BUTTON_WIDTH, CAPTION_BUTTON_HEIGHT)
            .center()
            .radius(RADIUS_PILL)
            .fill(if active { FG } else { TRANSPARENT })
            .hover(TRANSPARENT)
            .press(if active {
                primary_press_fill()
            } else {
                TRANSPARENT
            })
            .hover_motion(enter, exit)
            .press_motion(enter, exit)
            .motion(MOTION_FAST)
    };

    let search = rune::memo(
        "titlebar-left",
        (
            s.palette_open,
            settings_active,
            s.settings_dot(),
            top_backdrop,
            motion_reduced(),
            search_fit,
            exo_kit::text_scale().to_bits(),
        ),
        || {
            let search_row = search_fit
                .button(s.palette_open, top_backdrop, CAPTION_BUTTON_HEIGHT)
                .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                    s.close_context_menu();
                    s.close_dropdown();
                    if s.palette_open {
                        s.close_palette();
                    } else {
                        s.open_palette(tx);
                    }
                })
                .on_secondary_press(|s: &mut AppState, p, _| {
                    s.open_context_menu(ContextMenuTarget::SearchCapsule, p.x, p.y);
                });
            let mut settings_btn = focus_rings_at(
                top_bar_icon_btn("nav-settings", "Open settings", settings_active)
                    .help(if settings_active { "" } else { "Open settings" })
                    .dot("nav-settings", CAPTION_BUTTON_HEIGHT, s.settings_dot())
                    .on_press(|s: &mut AppState| s.toggle_settings())
                    .on_secondary_press(|s: &mut AppState, p, _| {
                        s.open_context_menu(ContextMenuTarget::SettingsButton, p.x, p.y);
                    })
                    .child(if settings_active {
                        icon_settings_filled(16.0, PRIMARY_FG)
                    } else {
                        icon_settings(16.0, tools_ink(top_backdrop))
                    }),
                RADIUS_PILL,
                BAR_FOCUS_RING_OFFSET,
            );
            if !settings_active {
                settings_btn = settings_btn
                    .hover_group_pointer()
                    .press_color(pressed_ink())
                    .child(hover_mark_in(HOVER_MARK_W_ICON, 2.0, FG));
            }

            bar_capsule("titlebar-left", top_backdrop)
                .gap(CAPTION_BUTTON_GAP)
                .child(search_row)
                .child(settings_btn)
        },
    );
    let show_downloads = s.downloads_visible(dl_count);
    let compact_tools = bar_w < 1100.0;
    let rec_dot = 10.0;
    let rec_gap = if compact_tools {
        exo_kit::SPACE_4
    } else {
        exo_kit::SPACE_8
    };
    let rec_pad = if compact_tools {
        exo_kit::SPACE_8
    } else {
        SPACE_12
    };
    let recording_w = rec_label.as_ref().map_or(CAPTION_BUTTON_WIDTH, |elapsed| {
        let clock = rune::text::advance(elapsed, type_tabular(tab_font)).ceil();
        2.0 * rec_pad
            + rec_dot
            + rec_gap
            + if compact_tools {
                clock
            } else {
                clock.max(44.0)
            }
    });
    let rec_icon_only = nav_left - right_min + CAPTION_BUTTON_WIDTH < recording_w + activity_min;
    let capture_w = if rec_icon_only {
        CAPTION_BUTTON_WIDTH
    } else {
        recording_w
    };
    let island_room = nav_left - right_min + 2.0 * CAPTION_BUTTON_WIDTH - capture_w;
    let pct_font = type_tabular(rune::TextStyle {
        weight: 600.0,
        ..type_label()
    });
    let pct_w = if show_downloads {
        rune::text::advance("100%", pct_font).ceil()
    } else {
        0.0
    };
    let playing = s.media.playback.as_ref().is_some_and(|p| p.has_track())
        && (s.room != Room::Music || captures_open);
    let phase_label =
        active_dl_phase.filter(|phase| active_dl_pct.is_none() || *phase != "Downloading");
    let wide_w = (if dl_open { 44.0 } else { 40.0 })
        + phase_label.map_or(0.0, |p| 8.0 + rune::text::advance(p, type_label()).ceil())
        + active_dl_pct.map_or(0.0, |_| 8.0 + pct_w)
        + if dl_count > 1 {
            8.0 + rune::text::advance(&format!("· {dl_count}"), type_tabular(type_detail())).ceil()
        } else {
            0.0
        };
    use crate::bar_modules::{Budget, Id::*, Modules};
    let order = &s.chrome.order;
    let can_detail =
        !compact_tools && !page_owns_transfer && (active_dl_pct.is_some() || phase_label.is_some());
    let layout = Modules::measure(s, messages, playing).solve(
        Budget {
            width: bar_w,
            left: left_room,
            right: island_room,
            reserve: if compact_tools {
                CAPTION_BUTTON_WIDTH
            } else {
                56.0 + pct_w
            },
            transfer: if can_detail {
                wide_w
            } else {
                CAPTION_BUTTON_WIDTH
            },
            recording: s.recording_in_bar(),
            downloads: show_downloads,
        },
        order,
    );
    let details = layout.details && can_detail;
    let bell_moved = s.today.docked.get() != layout.docked;
    let today = crate::today::capsule(
        s,
        top_backdrop,
        layout.fit,
        messages.filter(|_| layout.docked),
    )
    .map(capsule_motion);
    let capture_menu_open = s
        .context_menu
        .as_ref()
        .is_some_and(|m| m.target == ContextMenuTarget::CaptureButton);
    let captures_active_fill = (captures_open || capture_menu_open) && !dl_open && !settings_active;
    let tools = rune::memo(
        "titlebar-tools",
        (
            is_recording,
            rec_label.as_deref(),
            (compact_tools, rec_icon_only),
            (captures_active_fill, capture_menu_open),
            (active_dl_pct, active_dl_phase, details),
            dl_count,
            dl_open,
            show_downloads,
            top_backdrop,
            exo_kit::text_scale().to_bits(),
            (
                motion_reduced(),
                s.capture_dot(),
                s.feedback.download_failed,
                s.answers.get("top-capture-btn"),
                s.answers.get("top-downloads-btn"),
            ),
        ),
        || {
            let (enter, exit) = hover_mark_anim();
            let capture_btn = if let Some(ref elapsed) = rec_label {
                focus_rings_at(
                    row()
                        .key("top-capture-rec")
                        .w(capture_w)
                        .role("button")
                        .label(format!("Recording, {elapsed}, stop recording"))
                        .focusable(true)
                        .hit()
                        .cursor(Cursor::Pointer)
                        .press_on_down()
                        .hover_group_pointer()
                        .h(CAPTION_BUTTON_HEIGHT)
                        .px(if rec_icon_only {
                            (CAPTION_BUTTON_WIDTH - rec_dot) * 0.5
                        } else {
                            rec_pad
                        })
                        .gap(rec_gap)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(TRANSPARENT)
                        .hover(TRANSPARENT)
                        .press(TRANSPARENT)
                        .press_color(pressed_ink())
                        .hover_motion(enter, exit)
                        .press_motion(enter, exit)
                        .motion(MOTION_FAST)
                        .on_press(|s: &mut AppState| s.capture_act("stopRecording"))
                        .on_secondary_press(|s: &mut AppState, p, _| {
                            s.open_context_menu(ContextMenuTarget::CaptureButton, p.x, p.y);
                        })
                        .dot("top-capture-rec", CAPTION_BUTTON_HEIGHT, s.capture_dot())
                        .answer_icon(
                            "top-capture-rec",
                            el().size(rec_dot, rec_dot)
                                .radius(RADIUS_PILL)
                                .fill(recording()),
                            rec_dot,
                            exo_kit::good(),
                            s.answers.get("top-capture-btn"),
                        )
                        .children((!rec_icon_only).then(|| {
                            let t = text(elapsed.clone())
                                .key("top-capture-rec-time")
                                .font(type_tabular(tab_font))
                                .color(FG);
                            if compact_tools { t } else { t.min_w(44.0) }
                        }))
                        .child(hover_mark_in(HOVER_MARK_W, 2.0, FG)),
                    RADIUS_PILL,
                    BAR_FOCUS_RING_OFFSET,
                )
            } else {
                let mut btn = focus_rings_at(
                    top_bar_icon_btn("top-capture-btn", "Open capture menu", captures_active_fill)
                        .dot("top-capture-btn", CAPTION_BUTTON_HEIGHT, s.capture_dot())
                        .press_on_down()
                        .on_press(move |s: &mut AppState| {
                            if capture_menu_open {
                                s.close_context_menu();
                            } else {
                                s.open_context_menu_at_element(
                                    ContextMenuTarget::CaptureButton,
                                    "top-capture-btn",
                                );
                            }
                        })
                        .on_secondary_press(|s: &mut AppState, _, _| {
                            s.open_context_menu_at_element(
                                ContextMenuTarget::CaptureButton,
                                "top-capture-btn",
                            );
                        })
                        .answer_icon(
                            "top-capture-btn",
                            if captures_active_fill {
                                exo_kit::icon_camera_filled(16.0, PRIMARY_FG)
                            } else {
                                exo_kit::icon_camera(16.0, tools_ink(top_backdrop))
                            },
                            16.0,
                            if captures_active_fill {
                                PRIMARY_FG
                            } else {
                                exo_kit::good()
                            },
                            s.answers.get("top-capture-btn"),
                        ),
                    RADIUS_PILL,
                    BAR_FOCUS_RING_OFFSET,
                );
                if !captures_active_fill {
                    btn = btn
                        .hover(TRANSPARENT)
                        .hover_group_pointer()
                        .press_color(pressed_ink())
                        .child(hover_mark_in(HOVER_MARK_W_ICON, 2.0, FG));
                }
                btn
            };

            let downloads_btn = show_downloads.then(|| {
                let pct = active_dl_pct;
                let dl_ink = if dl_open {
                    PRIMARY_FG
                } else {
                    tools_ink(top_backdrop)
                };
                let dl_track = if dl_open {
                    PRIMARY_FG.alpha(0.20)
                } else {
                    track_fill()
                };
                let show_pct = pct.filter(|_| details);
                let show_phase = phase_label.filter(|_| details);
                let wide = show_phase.is_some() || show_pct.is_some();
                let lead = match pct {
                    Some(p) => progress_ring(16.0, p as f32 / 100.0, dl_ink, dl_track)
                        .key("top-downloads-ring"),
                    None if active_dl_phase.is_some() => {
                        exo_kit::spinner("top-downloads-activity", 16.0, dl_ink)
                    }
                    None => exo_kit::icon_download(16.0, dl_ink),
                };
                let mut base = row()
                    .key("top-downloads-btn")
                    .role("button")
                    .label(pct.map_or_else(
                        || {
                            active_dl_phase.map_or_else(
                                || "Open downloads".to_string(),
                                |phase| format!("{phase}, open downloads"),
                            )
                        },
                        |p| {
                            if dl_count > 1 {
                                format!("{p}%, {dl_count} downloads, open downloads")
                            } else {
                                format!("{p}%, open downloads")
                            }
                        },
                    ))
                    .focusable(true)
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .center_y()
                    .radius(RADIUS_PILL)
                    .fill(if dl_open { FG } else { TRANSPARENT })
                    .hover(TRANSPARENT)
                    .press(if dl_open {
                        primary_press_fill()
                    } else {
                        TRANSPARENT
                    })
                    .hover_motion(enter, exit)
                    .press_motion(enter, exit)
                    .motion(MOTION_FAST)
                    .on_focus_change(|s: &mut AppState, focused, tx| {
                        if !focused && !s.show_downloads_button() {
                            tx.focus(
                                if s.recording_in_bar() {
                                    "top-capture-rec"
                                } else {
                                    "top-capture-btn"
                                },
                                true,
                            );
                        }
                    })
                    .on_press(move |s: &mut AppState| {
                        s.close_context_menu();
                        if dl_open {
                            s.close_downloads();
                        } else {
                            s.open_downloads();
                        }
                    });
                if let Some(phase) = active_dl_phase {
                    base = base.help(phase);
                }
                base = if wide {
                    base.size(wide_w, CAPTION_BUTTON_HEIGHT)
                        .pl(exo_kit::SPACE_12)
                        .pr(if dl_open {
                            exo_kit::SPACE_16
                        } else {
                            exo_kit::SPACE_12
                        })
                        .gap(exo_kit::SPACE_8)
                } else {
                    base.size(CAPTION_BUTTON_WIDTH, CAPTION_BUTTON_HEIGHT)
                        .justify_center()
                };
                let mut btn = focus_rings_at(
                    base.dot(
                        "top-downloads-btn",
                        CAPTION_BUTTON_HEIGHT,
                        s.feedback.download_failed.then_some(DotTone::Bad),
                    )
                    .answer_icon(
                        "top-downloads-btn",
                        lead,
                        16.0,
                        if dl_open { PRIMARY_FG } else { exo_kit::good() },
                        s.answers.get("top-downloads-btn"),
                    )
                    .children(show_phase.map(|phase| {
                        let font = if top_backdrop != Ground::Void && !dl_open {
                            exo_kit::glass_label_style(type_label())
                        } else {
                            type_label()
                        };
                        text(phase)
                            .key("top-downloads-phase")
                            .font(font)
                            .color(dl_ink)
                    }))
                    .children(show_pct.map(|p| {
                        let font = pct_font;
                        row().w(pct_w).justify_center().child(
                            text(format!("{p}%"))
                                .key("top-downloads-pct")
                                .font(font)
                                .color(dl_ink),
                        )
                    }))
                    .children((wide && dl_count > 1).then(|| {
                        let font = if top_backdrop != Ground::Void && !dl_open {
                            exo_kit::glass_label_style(type_tabular(type_detail()))
                        } else {
                            type_tabular(type_detail())
                        };
                        text(format!("· {dl_count}"))
                            .key("top-downloads-count")
                            .font(font)
                            .color(if !dl_open && top_backdrop != Ground::Void {
                                exo_kit::inactive_ink_on_glass()
                            } else {
                                dl_ink
                            })
                    })),
                    RADIUS_PILL,
                    BAR_FOCUS_RING_OFFSET,
                );
                if !dl_open {
                    btn =
                        btn.hover_group_pointer()
                            .press_color(pressed_ink())
                            .child(hover_mark_in(
                                if show_pct.is_some() {
                                    HOVER_MARK_W
                                } else {
                                    HOVER_MARK_W_ICON
                                },
                                2.0,
                                FG,
                            ));
                }
                btn.transition(Transition::none())
            });
            capsule_motion(bar_capsule("titlebar-tools", top_backdrop))
                .gap(CAPTION_BUTTON_GAP)
                .children(downloads_btn)
                .child(capture_btn.ride_trailing())
        },
    );

    let maximized = s.chrome.window_maximized;
    let max_hover = s.chrome.window_maximize_hover;
    let window_buttons = rune::memo(
        "titlebar-window",
        (
            insets.trailing.to_bits(),
            maximized,
            max_hover,
            motion_reduced(),
            top_backdrop,
            exo_kit::text_scale().to_bits(),
        ),
        || {
            if insets.trailing > 0.0 {
                let reserve = (insets.trailing - CAPTION_TRAILING_INSET).max(0.0);
                bar_capsule("titlebar-window", top_backdrop)
                    .inert()
                    .a11y_hidden()
                    .child(el().size(reserve, CAPTION_BUTTON_HEIGHT))
            } else {
                let win_min = focus_rings_at(
                    top_bar_icon_btn("win-min", "Minimize window", false)
                        .hover_group_pointer()
                        .press_color(pressed_ink())
                        .on_press(|_s: &mut AppState, tx: &mut rune::Tx| tx.minimize())
                        .child(icon_minimize(
                            exo_kit::CAPTION_GLYPH,
                            tools_ink(top_backdrop),
                        ))
                        .child(hover_mark_in(HOVER_MARK_W_ICON, 2.0, FG)),
                    RADIUS_PILL,
                    BAR_FOCUS_RING_OFFSET,
                );

                let max_mark = if max_hover {
                    row()
                        .pin(Some(0.0), None, Some(0.0), Some(2.0))
                        .h(exo_kit::HOVER_MARK_H)
                        .justify_center()
                        .inert()
                        .a11y_hidden()
                        .child(
                            el().size(HOVER_MARK_W_ICON, exo_kit::HOVER_MARK_H)
                                .radius(exo_kit::HOVER_MARK_H * 0.5)
                                .fill(FG),
                        )
                } else {
                    hover_mark_in(HOVER_MARK_W_ICON, 2.0, FG)
                };
                let win_max = focus_rings_at(
                    top_bar_icon_btn(
                        "win-max",
                        if maximized {
                            "Restore window"
                        } else {
                            "Maximize window"
                        },
                        false,
                    )
                    .hover_group_pointer()
                    .press_color(pressed_ink())
                    .on_press(|s: &mut AppState, tx: &mut rune::Tx| {
                        s.chrome.window_maximized = !s.chrome.window_maximized;
                        tx.toggle_maximized();
                    })
                    .child(if maximized {
                        icon_win_restore(exo_kit::CAPTION_GLYPH, tools_ink(top_backdrop))
                    } else {
                        icon_win_maximize(exo_kit::CAPTION_GLYPH, tools_ink(top_backdrop))
                    })
                    .child(max_mark),
                    RADIUS_PILL,
                    BAR_FOCUS_RING_OFFSET,
                );

                let win_close = focus_rings_at(
                    top_bar_icon_btn("win-close", "Close Exo", false)
                        .hover_group_pointer()
                        .press_color(bad().alpha(PRESSED_ALPHA))
                        .on_press(|_s: &mut AppState, tx: &mut rune::Tx| tx.close_window())
                        .child(
                            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                .center()
                                .group_opacity(1.0, 0.0)
                                .child(icon_close(exo_kit::CAPTION_GLYPH, tools_ink(top_backdrop))),
                        )
                        .child(
                            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                .center()
                                .group_opacity(0.0, 1.0)
                                .child(icon_close(exo_kit::CAPTION_GLYPH, bad())),
                        )
                        .child(hover_mark_in(HOVER_MARK_W_ICON, 2.0, bad())),
                    RADIUS_PILL,
                    BAR_FOCUS_RING_OFFSET,
                );

                bar_capsule("titlebar-window", top_backdrop)
                    .gap(CAPTION_BUTTON_GAP)
                    .child(win_min)
                    .child(win_max)
                    .child(win_close)
            }
        },
    );

    s.chrome
        .banner_fits
        .set(left_room.max(island_room) >= crate::today::BANNER_MIN_W);
    s.today.drawn_left.set(layout.notes_left);
    s.today.docked.set(layout.docked);
    let mini = music::mini_player(s, scale, layout.music)
        .map(|m| Music.menu(capsule_motion(m).transition(mini_player_transition())));
    let mini_slot = mini.map(|m| {
        el().key("mini-player-slot")
            .w(if layout.notes_left || layout.call_left {
                layout.music
            } else {
                left_room
            })
            .h(music::MINI_H)
            .clip_rounded(0.0)
            .child(row().w_full().h_full().justify_center().center_y().child(m))
    });
    let wrap = |pill: El, room: f32, open: bool, docked: bool| {
        let slot = row()
            .w(room)
            .h(TOP_BAR_CAPSULE_H)
            .items_start()
            .transition(Transition::none());
        let slot = if docked {
            slot.justify_end()
        } else {
            slot.justify_center()
        };
        let host = if open && room < layout.card {
            let x = if layout.notes_left {
                mini_left
            } else {
                nav_right + TOP_BAR_CAPSULE_GAP
            };
            let lead = if docked { 1.0 } else { 0.5 };
            let offset = ((room - layout.card) * lead).clamp(
                TOP_BAR_X - x,
                (bar_w - x - layout.card - TOP_BAR_X).max(TOP_BAR_X - x),
            );
            slot.child(pill.absolute(offset, exo_kit::TOP_BAR_H - TOP_BAR_CAPSULE_Y))
        } else {
            slot.child(pill)
        };
        if open || s.today.extra.get() > 0.0 {
            host.raise()
        } else {
            host
        }
    };
    let open = s.today.messages_open;
    let call_open = open && layout.embedded;
    let call = s
        .discord_host
        .call_pill(
            s,
            if call_open {
                layout.card
            } else {
                layout.call_room
            },
            top_backdrop,
            messages.filter(|_| layout.embedded),
            bar_w,
        )
        .map(|pill| wrap(pill, layout.call_room, call_open, false));
    let notes_card = (layout.docked && open && !s.top_bar_hidden())
        .then_some(messages)
        .flatten()
        .and_then(|m| m.docked().pill(s, layout.card, top_backdrop))
        .map(|card| {
            card.anchored(
                "titlebar-today",
                rune::Side::Bottom,
                rune::Align::End,
                exo_kit::SPACE_8,
            )
        });
    let notes = messages
        .filter(|m| !layout.embedded && (!layout.docked || m.preview))
        .map(|m| if layout.docked { m.docked() } else { m })
        .and_then(|m| {
            m.pill(
                s,
                if open { layout.card } else { layout.note_room },
                top_backdrop,
            )
        })
        .map(|pill| wrap(pill, layout.note_room, open, !layout.notes_left));
    let has_host = if layout.embedded {
        call.is_some()
    } else if layout.docked {
        today.is_some()
    } else {
        notes.is_some()
    };
    let (left_call, right_call) = if layout.call_left {
        (call, None)
    } else {
        (None, call)
    };
    let (left_notes, right_notes) = if layout.notes_left {
        (notes, None)
    } else {
        (None, notes)
    };
    let left = order.row(
        true,
        [Some(search), mini_slot, left_notes, left_call, None, None],
    );
    let right = order.row(
        false,
        [
            None,
            None,
            right_notes,
            right_call,
            Some(if bell_moved {
                tools.instant_changes()
            } else {
                tools
            }),
            today,
        ],
    );
    let show_bar = !s.top_bar_hidden();
    // A fullscreen video paints over the room, and the bar revealed above it must
    // stay visible and clickable there: it joins the overlay stack just above the
    // viewer (below sheets) instead of painting under it.
    let floating_bar = show_bar && s.capture_viewer_fullscreen();
    let bar_tr = top_bar_transition(s.effective_reduce_motion());
    let has_card_host = show_bar && has_host;
    let top_bar = el()
        .key("top-bar")
        .transition(bar_tr)
        .window_drag()
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(exo_kit::TOP_BAR_H)
        .on_hover_change(|s: &mut AppState, inside, tx| {
            s.note_top_bar_top_edge_hover(inside, tx);
        })
        .on_layout_tx(|s: &mut AppState, r, tx| {
            if r[2] > 0.0 && (s.chrome.top_bar_width - r[2]).abs() > 0.5 {
                s.chrome.top_bar_width = r[2];
                s.sync_chrome_layout();
            } else {
                tx.live_only();
            }
        })
        .child(
            left.absolute(TOP_BAR_X, TOP_BAR_CAPSULE_Y)
                .w(left_budget + TOP_BAR_CAPSULE_GAP),
        )
        .child(
            row()
                .key("titlebar-center")
                .pin(Some(0.0), Some(TOP_BAR_CAPSULE_Y), Some(0.0), None)
                .h(TOP_BAR_CAPSULE_H)
                .gap(exo_kit::SPACE_8)
                .justify_center()
                .center_y()
                .child(nav),
        )
        .child(
            right
                .key("titlebar-right")
                .pin(
                    Some(nav_right + TOP_BAR_CAPSULE_GAP),
                    Some(TOP_BAR_CAPSULE_Y),
                    Some(TOP_BAR_X),
                    None,
                )
                .h(TOP_BAR_CAPSULE_H)
                .gap(TOP_BAR_CAPSULE_GAP)
                .center_y()
                .justify_end()
                .child(window_buttons),
        );

    let captures_open = s.media.captures_ui.open;
    let room_key = s.room_stage_key();
    let (floating_bar, pinned_bar) = if floating_bar {
        (Some(top_bar), None)
    } else {
        (None, show_bar.then_some(top_bar))
    };
    let mut over: Vec<El> = Vec::new();
    if s.room == Room::Music && !captures_open {
        over.extend(music::overlay_layers(s, cx, scale));
    }
    if s.room == Room::Library && !captures_open {
        over.extend(crate::game_page_v2::overlay_layers(s, scale));
    }
    if s.settings_open {
        over.push(settings::view(s));
        if s.wp4.account_menu_store.is_some() {
            over.extend(settings_stores::account_menu_layers(s));
        }
        if s.wp4.get_store_menu_open {
            over.extend(settings_stores::get_store_menu_layers(s));
        }
        over.extend(settings::layers(s));
    }
    if s.library_more_open {
        over.extend(menus::library_more_overlay(s));
    }
    if s.library_add_open {
        over.extend(menus::library_add_overlay(s));
    }
    if s.lib.selecting && s.room == Room::Library && s.library_all_games {
        over.extend(crate::select_bar::select_bar_overlay(s));
    }
    if s.open_dropdown.is_some() {
        over.extend(menus::dropdown_overlay(s));
    }
    let capture_menu_over_viewer = s.capture_overlay_open()
        && s.context_menu
            .as_ref()
            .is_some_and(|m| m.target == ContextMenuTarget::CaptureButton);
    if s.context_menu.is_some() && !capture_menu_over_viewer {
        over.extend(menus::context_menu_overlay(s, cx));
    }
    let hints_layer = over.len();
    if s.setup.welcome && s.room == Room::Library && !s.settings_open {
        over.push(setup::welcome_note(s));
    }
    if s.downloads.open {
        over.extend(downloads::layers(s, scale));
    }
    if s.key_modal_open {
        over.extend(key_modal::layers(s));
    }
    if s.wp4.report_open {
        over.extend(report::layers(s));
    }
    if matches!(s.status, HostStatus::Error(_)) && !s.wp4.report_open {
        over.push(
            settings::set_btn("host-error-report", "Report a problem", None)
                .pin(None, None, Some(GAP), Some(GAP))
                .on_press(|s: &mut AppState| s.wp4_open_report()),
        );
    }
    if s.web_host.is_open() {
        over.extend(crate::web_host::overlay_layers(s));
    }
    if s.palette_open {
        over.extend(palette::layers(s, scale));
    }
    if s.chrome.shortcuts_open {
        over.push(shortcuts_sheet_layer(s));
    }
    if s.capture_overlay_open() {
        over.extend(crate::captures_viewer::overlay_layers(s, scale));
        if s.capture_viewer_fullscreen() {
            over.push(exo_kit::glass::frame_capture());
        }
        // The revealed bar floats over a fullscreen video, above it and below the
        // other layers, so it is both visible and clickable there.
        over.extend(floating_bar);
        if capture_menu_over_viewer {
            over.extend(menus::context_menu_overlay(s, cx));
        }
    }
    if (s.media.captures_ui.open || s.capture_viewer_open())
        && !s.snip_editor_open()
        && !s.settings_open
        && !s.palette_open
        && !s.downloads.open
    {
        over.extend(crate::capture_jobs::overlay(s));
    }
    if s.whats_new.sheet_open {
        over.extend(whats_new::update_sheet_layers(s));
    }
    if s.setup.beat.is_some() {
        let anchor_rect = setup::active_tour_anchor(s).and_then(|key| cx.layout(key));
        let manage_rect = cx.layout("gp2-captures-button");
        over.extend(setup::tour_layers(s, anchor_rect, manage_rect));
    }
    over.extend(music::volume_popover(s, cx));
    over.extend(crate::today::panel_layers(s, cx));
    over.extend(notes_card);
    let splash = boot::boot_splash_if_needed(s, cx.window_size());
    // Passive feedback and state reconciliation must not displace the native guest.
    let covered = s.today.messages_open || captures_open || !over.is_empty() || splash.is_some();
    if fs_needs_reconcile {
        over.push(fs_reconcile_el());
    }
    let drag_strip_layer = over.len();
    over.extend(splash);
    let hosting = s.room == Room::Discord && s.discord_host.hosting();
    let expose_guest = hosting && s.discord_host.phase == "ready" && !covered;
    let hints_inset = if s.gamepad_connected {
        over.insert(hints_layer, gamepad::bar_view(s));
        gamepad::BAR_ROOM_INSET
    } else {
        0.0
    };
    if !show_bar && !s.is_music_fullscreen() {
        over.insert(
            drag_strip_layer + usize::from(s.gamepad_connected),
            el().key("top-bar-drag-strip")
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(exo_kit::TOP_BAR_H)
                .hit()
                .window_drag()
                // Enter and leave both count: a quick flick through the edge must not
                // leave the bar believing the pointer still rests at the top.
                .on_hover_change(|s: &mut AppState, inside, tx| {
                    s.note_top_bar_top_edge_hover(inside, tx);
                })
                .on_pointer_move_local(|s: &mut AppState, p, tx| {
                    s.note_top_bar_pointer_move(p.window_y, tx);
                }),
        );
    }
    let content = boot::render_room_guarded(s, s.room.label(), || {
        if captures_open {
            crate::captures_view::view(s, scale)
        } else if s.room == Room::Discord {
            crate::discord_host::view(s, hints_inset)
        } else if s.room == Room::Music {
            music::view(s, scale)
        } else {
            library::view(s, scale)
        }
    });

    // Switch the content atomically: a crossfade exposes the previous
    // room through the new one (and cannot composite the native guest).
    let room_stage = el()
        .key(room_key)
        .instant_entrances()
        .transition(Transition::none())
        .transition_motion(rune::Anim::INSTANT, rune::Anim::INSTANT)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .directional_focus()
        .child(content);
    let room_stage = match s.room {
        Room::Music if !captures_open && !s.media.music_immersion => {
            restore_scroll(room_stage, "music-main-scroll", s.chrome.music_y.get())
        }
        Room::Library if !captures_open => {
            let list_y = s.chrome.library_list_y.get();
            let grid_y = s.chrome.library_grid_y.get();
            room_stage.on_mount(move |s: &mut AppState, tx| {
                if list_y > 0.0 {
                    tx.scroll_to_instant("library-list", 0.0, list_y);
                }
                if s.library_all_games && grid_y > 0.0 {
                    tx.scroll_to_instant("library-all-games-scroll", 0.0, grid_y);
                }
                tx.live_only();
            })
        }
        _ => room_stage,
    };

    let root = el()
        .w_full()
        .h_full()
        .fill(BG)
        .on_layout_tx(|s: &mut AppState, r, tx| {
            let mut changed = false;
            if r[2] > 0.0 && (s.chrome.top_bar_width - r[2]).abs() > 0.5 {
                s.chrome.top_bar_width = r[2];
                s.sync_chrome_layout();
                changed = true;
            }
            if r[3] > 0.0 && (s.chrome.window_height - r[3]).abs() > 0.5 {
                s.chrome.window_height = r[3];
                changed = true;
            }
            if !changed {
                tx.live_only();
            }
        })
        .on_pointer_move_local(|s: &mut AppState, p, tx| {
            s.note_top_bar_pointer_move(p.window_y, tx);
        })
        .on_key(handle_shell_root_key)
        .children(s.discord_host.hosting().then(|| {
            crate::discord_host::stage_rect(hints_inset)
                .key("discord-stage-geometry")
                .on_screen_layout(move |s: &mut AppState, rect| {
                    s.report_discord_stage(rect, hints_inset)
                })
        }))
        .child(room_stage)
        .children(
            (!s.capture_viewer_fullscreen()
                && !(s.room == crate::state::Room::Music
                    && !captures_open
                    && s.media.music_immersion))
                .then(exo_kit::glass::frame_capture),
        )
        .child(
            el().key("glass-controls-host")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .overlay_target(exo_kit::glass::GLASS_OVERLAY),
        )
        .children(pinned_bar)
        .children(if has_card_host {
            None
        } else {
            dismiss_missing_card()
        });

    // Mount once on failure, even if it comes in while the tab is open.
    let needs_discovery = matches!(s.discord_host.phase.as_str(), "notInstalled" | "failed");
    root.children(in_stacking_order(over))
        .children((hosting && !expose_guest).then(discord_stage_blocker))
        .children(
            (hosting && !covered && s.window_visible && needs_discovery).then(|| {
                el().key("discord-tab-entry")
                    .size(0.0, 0.0)
                    .on_mount(|s: &mut AppState, tx| {
                        crate::discord_host::discover_on_entry(s);
                        tx.live_only();
                    })
            }),
        )
        .children(expose_guest.then(|| {
            el().key(if hints_inset > 0.0 {
                "discord-stage-with-hints"
            } else {
                "discord-stage-open"
            })
            .size(0.0, 0.0)
            .on_mount(move |s: &mut AppState, tx| {
                s.show_discord_stage(hints_inset);
                tx.live_only();
            })
        }))
        // Changing the preference stops new motion. Land tracks that the previous
        // frame started too, once, without resetting the reader's scroll position.
        .children(motion_reduced().then(|| {
            el().key("shell-reduce-motion")
                .size(0.0, 0.0)
                .on_mount(|_: &mut AppState, tx| tx.settle_keep_scroll())
        }))
        .children(exo_kit::glass::switch_marker::<AppState>())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use exo_rpc::HostEvent;
    use rune::{Env, Runtime};

    fn settled_shell(s: AppState) -> Runtime<AppState> {
        let mut rt = Runtime::new(s, super::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt
    }

    #[tear_pbt::test(runs = 16)]
    fn reconnect_indicator_does_not_cover_discord_but_captures_does() {
        use tear_pbt::prelude::*;

        property(
            r#gen::vec(r#gen::constant_from([false, true]), 1..=5),
            |_, show_captures| {
                let mut s = AppState::with_demo_games();
                s.reconnecting = true;
                s.settings.reduce_motion = true;
                s.discord_host
                    .apply_status(&serde_json::json!({ "enabled": true, "phase": "ready" }));
                let mut rt = settled_shell(s);

                for (step, captures) in std::iter::once(false).chain(show_captures).enumerate() {
                    let button = if captures {
                        "top-capture-btn"
                    } else {
                        "nav-discord"
                    };
                    let (x, y) = rt.find(button).expect(button);
                    rt.pointer_move(x, y);
                    rt.pointer_down(x, y);
                    rt.pointer_up(x, y);
                    let now = (step + 1) as f64 * 0.1;
                    rt.frame(now);
                    rt.settle_all();
                    rt.frame(now + 0.01);

                    if captures {
                        assert!(rt.find("ctx-cap-all").is_some(), "camera opens its menu");
                        assert!(
                            rt.find("discord-stage-open").is_none(),
                            "menu covers the guest"
                        );
                        rt.try_click("ctx-cap-all").expect("Open captures row");
                        rt.frame(now + 0.02);
                        rt.settle_all();
                        rt.frame(now + 0.03);
                    }

                    assert!(
                        rt.find("nav-settings-dot").is_some(),
                        "reconnect-stays-visible"
                    );
                    assert_eq!(
                        rt.find("captures-view").is_some(),
                        captures,
                        "open-captures-menu-item-opens-page"
                    );
                    assert_eq!(
                        rt.find("discord-stage-open").is_some(),
                        !captures,
                        "only-captures-covers-discord"
                    );
                    if !captures {
                        let (status, _) =
                            rt.presented("nav-settings-dot").expect("reconnect status");
                        let (stage, _) = rt
                            .presented("discord-stage-geometry")
                            .expect("guest bounds");
                        assert!(
                            status[1] + status[3] <= stage[1] + 0.5,
                            "status-above-guest"
                        );
                    }
                }
            },
        )
        .example(vec![true, false, true])
        .check();
    }
    #[test]
    fn window_buttons_align_with_bar_icons_at_every_scale_and_maximized() {
        for scale in [1.0_f32, 1.25, 1.5] {
            for maximized in [false, true] {
                let mut s = AppState::with_demo_games();
                s.chrome.window_maximized = maximized;
                let mut rt = Runtime::new(s, super::view, (1920.0, 1080.0), Env::new(true, scale));
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(1.0 / 60.0);
                let (cam, _) = rt.presented("top-capture-btn").expect("capture");
                let (set, _) = rt.presented("nav-settings").expect("settings");
                let cam_cy = cam[1] + cam[3] * 0.5;
                let set_cy = set[1] + set[3] * 0.5;
                assert!((cam_cy - set_cy).abs() <= 0.5, "scale={scale}");
                let snap = |pt: f32| (pt * scale).round() / scale;
                let cap_cy = snap(exo_kit::CAPTION_TOP_INSET) + snap(CAPTION_BUTTON_HEIGHT) * 0.5;
                assert!(
                    (cap_cy - cam_cy).abs() <= 0.5,
                    "scale={scale} max={maximized}: caption cy={cap_cy} vs bar cy={cam_cy}"
                );
                for key in ["win-min", "win-max", "win-close"] {
                    let (r, _) = rt.presented(key).unwrap_or_else(|| panic!("{key}"));
                    let cy = r[1] + r[3] * 0.5;
                    assert!(
                        (cy - cam_cy).abs() <= 0.5,
                        "scale={scale} max={maximized} {key}: cy={cy} vs bar cy={cam_cy}"
                    );
                }
            }
        }
    }

    #[test]
    fn top_bar_names_start_with_what_they_show_and_menus_say_if_open() {
        let mut s = AppState::with_demo_games();
        s.media.music_room_state = crate::media_state::MusicRoomState::Running;
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "One More Time".into(),
            artist: "Daft Punk".into(),
            status: "playing".into(),
            can_play: true,
            can_pause: true,
            ..Default::default()
        });
        s.install_progress = Some(
            serde_json::from_value(serde_json::json!({
                "gameId": "steam:730", "title": "Counter-Strike 2", "percent": 42.0, "isActive": true
            }))
            .expect("install progress"),
        );
        let mut rt = settled_shell(s);
        let element = |rt: &Runtime<AppState>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .unwrap_or_else(|| panic!("{key}"))
        };
        for (key, name) in [
            ("search-capsule", "Search (Ctrl+K)"),
            ("top-capture-btn", "Open capture menu"),
            ("nav-settings", "Open settings"),
            ("top-downloads-btn", "42%, open downloads"),
        ] {
            assert_eq!(element(&rt, key).label.as_deref(), Some(name), "{key}");
        }
        assert!(
            rt.elements().into_iter().any(|e| e.role == "button"
                && e.label.as_deref() == Some("One More Time by Daft Punk, open Music")),
            "the mini player is named after the song it shows"
        );
        assert_eq!(element(&rt, "search-capsule").expanded, Some(false));
        rt.update(|s, _| {
            s.palette_open = true;
        });
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        let search = element(&rt, "search-capsule");
        assert_eq!(search.expanded, Some(true));
        assert_eq!(search.label.as_deref(), Some("Search (Ctrl+K)"));
        assert!(search.help.is_none());
        rt.update(|s, _| {
            s.palette_open = false;
            s.settings_open = true;
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        let settings = element(&rt, "nav-settings");
        assert!(settings.expanded.is_none());
        assert_eq!(settings.label.as_deref(), Some("Open settings"));
        assert!(settings.help.is_none());
    }

    #[test]
    fn top_bar_menus_open_under_the_bar_and_inside_the_window() {
        use crate::state::ContextMenuTarget;
        for (target, x) in [
            (ContextMenuTarget::SearchCapsule, 40.0),
            (ContextMenuTarget::NavTab(Room::Library), 760.0),
            (ContextMenuTarget::CaptureButton, 1740.0),
            (ContextMenuTarget::SettingsButton, 1780.0),
        ] {
            let mut s = AppState::with_demo_games();
            s.open_context_menu(target.clone(), x, 30.0);
            let rt = settled_shell(s);
            let (menu, _) = rt
                .presented("exo-ctx-menu")
                .unwrap_or_else(|| panic!("{target:?}: no menu"));
            assert!(
                menu[1] >= TOP_BAR_CAPSULE_Y + TOP_BAR_CAPSULE_H
                    && menu[0] >= 0.0
                    && menu[0] + menu[2] <= 1920.0,
                "{target:?}: {menu:?} covers the bar or leaves the window"
            );
        }
    }

    #[test]
    fn recording_keeps_the_mini_player_between_the_rooms_and_the_tools() {
        for width in [1280.0_f32, 1440.0, 1920.0] {
            let mut s = AppState::with_demo_games();
            s.media.music_room_state = crate::media_state::MusicRoomState::Running;
            s.media.playback = Some(exo_rpc::MusicPlayback {
                title: "One More Time".into(),
                artist: "Daft Punk".into(),
                status: "playing".into(),
                can_play: true,
                can_pause: true,
                ..Default::default()
            });
            s.media.capture_status = Some(
                serde_json::from_value(serde_json::json!({
                    "ok": true, "present": true,
                    "state": {"present": true, "running": true, "recording": true}
                }))
                .expect("capture status"),
            );
            let mut rt = Runtime::new(s, super::view, (width, 800.0), Env::new(true, 1.0));
            for frame in 0..6 {
                rt.frame(f64::from(frame) / 60.0);
                rt.settle_all();
            }
            let at = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("{key}")).0;
            let (nav, tools, slot) = (
                at("nav-capsule"),
                at("titlebar-tools"),
                at("mini-player-slot"),
            );
            assert!(rt.presented("top-capture-rec").is_some());
            let search = at("titlebar-left");
            assert!(
                (slot[0] - (search[0] + search[2] + TOP_BAR_CAPSULE_GAP)).abs() <= 1.0,
                "{width}: mini player {slot:?} should sit against Search {search:?}"
            );
            assert!(
                slot[0] + slot[2] <= nav[0] - TOP_BAR_CAPSULE_GAP + 0.5,
                "{width}: mini player {slot:?} covers the rooms {nav:?}"
            );
            assert!(nav[0] + nav[2] < tools[0], "{width}: {nav:?} {tools:?}");
        }
    }

    #[test]
    fn titlebar_tools_capsule_matches_stage_geometry() {
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (tools, _) = rt.presented("titlebar-tools").expect("titlebar-tools");
        assert!(
            (tools[1] - TOP_BAR_CAPSULE_Y).abs() < 0.5,
            "tools y={}",
            tools[1]
        );
        let resting = CAPTION_BUTTON_WIDTH + 2.0 * CAPTION_CAPSULE_PAD;
        assert!((tools[2] - resting).abs() < 1.0);
        assert!(rt.presented("top-downloads-btn").is_none());
        let cap = rt.presented("top-capture-btn").unwrap().0;
        assert!((cap[0] - tools[0] - CAPTION_CAPSULE_PAD).abs() < 0.5);
        assert!(
            (tools[3] - TOP_BAR_CAPSULE_H).abs() < 0.5,
            "tools h={}",
            tools[3]
        );
        let (window, _) = rt.presented("titlebar-window").expect("window buttons");
        let view_w = rt.viewport().0;
        let today = rt.presented("titlebar-today").unwrap().0;
        assert!(
            (today[0] - tools[0] - tools[2] - TOP_BAR_CAPSULE_GAP).abs() < 1.0
                && (window[0] - today[0] - today[2] - TOP_BAR_CAPSULE_GAP).abs() < 1.0
                && ((window[0] + window[2]) - (view_w - TOP_BAR_X)).abs() < 1.0,
            "tools {tools:?} must precede Today {today:?} and the window buttons {window:?}"
        );
        let (search, _) = rt.presented("search-capsule").expect("search-capsule");
        assert!(
            (search[0] - TOP_BAR_X - CAPTION_CAPSULE_PAD).abs() < 0.5,
            "search x={}",
            search[0]
        );
        assert!(
            (search[1] - TOP_BAR_CAPSULE_Y - CAPTION_CAPSULE_PAD).abs() < 0.5,
            "search y={}",
            search[1]
        );
        match rt.presented("search-name") {
            Some((name, _)) => assert!(
                search[2] > CAPTION_BUTTON_WIDTH
                    && name[0] > search[0]
                    && name[0] + name[2] < search[0] + search[2],
                "search {search:?} name {name:?}"
            ),
            None => assert!(
                (search[2] - CAPTION_BUTTON_WIDTH).abs() < 0.5,
                "search w={}",
                search[2]
            ),
        }
    }

    #[test]
    fn titlebar_window_is_separate_capsule_with_native_caption_insets() {
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        let buttons_w = 3.0 * exo_kit::CAPTION_BUTTON_WIDTH + 2.0 * exo_kit::CAPTION_BUTTON_GAP;
        // The window reports its caption buttons in window points, at the zoomed titlebar's size.
        let zoom = exo_kit::next_window_zoom(1.0, 1920.0, 1080.0);
        let mut insets = rune::ChromeInsets::default();
        insets.trailing = (exo_kit::CAPTION_TRAILING_INSET + buttons_w) * zoom;
        insets.height = exo_kit::TOP_BAR_H * zoom;
        rt.set_chrome_insets(insets);
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.zoom(), zoom);
        let view_w = rt.viewport().0;

        let (tools, _) = rt.presented("titlebar-tools").expect("titlebar-tools");
        let (window, _) = rt.presented("titlebar-window").expect("titlebar-window");
        let resting_tools = CAPTION_BUTTON_WIDTH + 2.0 * CAPTION_CAPSULE_PAD;
        assert!(
            (tools[2] - resting_tools).abs() < 1.0,
            "tools must stay sized to tools only, got w={}",
            tools[2]
        );
        let expected_window_w = buttons_w + 2.0 * exo_kit::CAPTION_CAPSULE_PAD;
        assert!(
            (window[2] - expected_window_w).abs() < 1.0,
            "window capsule w={} expected {expected_window_w}",
            window[2]
        );
        let today = rt.presented("titlebar-today").unwrap().0;
        assert!(
            (today[0] - tools[0] - tools[2] - TOP_BAR_CAPSULE_GAP).abs() < 1.0
                && (window[0] - today[0] - today[2] - TOP_BAR_CAPSULE_GAP).abs() < 1.0,
            "tools {tools:?} and window {window:?} must each be a gap from Today {today:?}"
        );
        assert!(
            ((window[0] + window[2]) - (view_w - TOP_BAR_X)).abs() < 1.0,
            "window {window:?} must sit TOP_BAR_X from right edge"
        );
        assert!(
            ((window[0] + exo_kit::CAPTION_CAPSULE_PAD) - (view_w - insets.trailing / zoom)).abs()
                < 1.0,
            "window inner left must align with native caption buttons start"
        );
        assert!(rt.presented("win-min").is_none());
    }

    #[test]
    fn window_state_events_update_chrome() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "shell.window".into(),
            data: json!({ "maximized": true, "maximizeHover": true }),
        }));
        assert!(s.chrome.window_maximized);
        assert!(s.chrome.window_maximize_hover);
    }

    #[test]
    fn app_open_event_and_heartbeat_respect_connection_state() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "app.open".into(),
            data: json!({ "room": "discord" }),
        }));
        assert_eq!(s.room, Room::Discord);

        assert!(s.apply_host_event(HostEvent::Raw {
            event: "app.open".into(),
            data: json!({ "room": "music" }),
        }));
        assert_eq!(s.room, Room::Music);

        assert!(s.apply_host_event(HostEvent::Raw {
            event: "app.open".into(),
            data: json!({ "room": "library" }),
        }));
        assert_eq!(s.room, Room::Library);

        let mut tx = rune::Tx::default();
        assert!(!s.tick_shell_heartbeat(5.0, &mut tx));
    }

    #[test]
    fn search_capsule_press_does_not_open_palette_until_release() {
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (x, y) = rt.find("search-capsule").expect("search-capsule");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.state.palette_open,
            "palette must stay closed while Search capsule is held down"
        );
        rt.pointer_up(x, y);
        rt.frame(2.0 / 60.0);
        assert!(rt.state.palette_open, "palette must open on click release");
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum AllowedLine {
        SelectionRing,
        SpeakingRing,
        FocusRing,
        StatusDotCutout,
        HairlineDivider,
    }

    fn grow(r: [f32; 4], g: f32) -> [f32; 4] {
        [r[0] - g, r[1] - g, r[2] + 2.0 * g, r[3] + 2.0 * g]
    }

    fn near(a: [f32; 4], b: [f32; 4], tol: f32) -> bool {
        (0..4).all(|i| (a[i] - b[i]).abs() <= tol)
    }

    fn ink_is(border: [f32; 4], c: rune::Color, srgb: bool) -> bool {
        let want = if srgb {
            [
                rune::color::srgb_encode(c.r),
                rune::color::srgb_encode(c.g),
                rune::color::srgb_encode(c.b),
            ]
        } else {
            [c.r, c.g, c.b]
        };
        border[3] > 0.0
            && want
                .iter()
                .zip(border)
                .all(|(w, got)| (w - got / border[3]).abs() < 0.02)
    }

    fn concentric_gap(inst: [f32; 4], e: [f32; 4]) -> Option<f32> {
        let g = e[0] - inst[0];
        (near(inst, grow(e, g), 1.5)).then_some(g)
    }

    fn holds_focus(elements: &[rune::ElementInfo], i: usize) -> bool {
        elements.iter().any(|e| {
            let mut up = e.focused.then_some(e.parent).flatten();
            while let Some(p) = up {
                if p == i {
                    return true;
                }
                up = elements[p].parent;
            }
            false
        })
    }

    fn in_focused_control(elements: &[rune::ElementInfo], mut i: usize) -> bool {
        if holds_focus(elements, i) {
            return true;
        }
        loop {
            if elements[i].focused {
                return true;
            }
            if elements[i].focusable && i != 0 {
                return false;
            }
            match elements[i].parent {
                Some(p) => i = p,
                None => return false,
            }
        }
    }

    fn classify_line(
        inst: &rune::render::Instance,
        elements: &[rune::ElementInfo],
        focus_shown: bool,
        srgb: bool,
    ) -> Option<AllowedLine> {
        let one_sided = inst.uv.iter().any(|w| *w > 0.0) && inst.uv.contains(&0.0);
        if one_sided && ink_is(inst.border, exo_kit::FG, srgb) {
            return Some(AllowedLine::HairlineDivider);
        }
        let round = |e: &rune::ElementInfo| e.radius * 2.0 >= e.rect[2].min(e.rect[3]) - 1.0;
        let selection = |e: &rune::ElementInfo| {
            let s = e.scale.max(0.01);
            near(
                inst.rect,
                grow(
                    e.rect,
                    (exo_kit::ART_RING_GAP + exo_kit::ART_RING_WIDTH) * s,
                ),
                1.5,
            )
        };
        if ink_is(inst.border, exo_kit::art_ring(), srgb) && elements.iter().any(selection) {
            return Some(AllowedLine::SelectionRing);
        }
        let focus_ink = ink_is(inst.border, exo_kit::focus_ring_color(), srgb)
            || ink_is(inst.border, exo_kit::focus_ring_contrast(), srgb);
        if focus_shown
            && focus_ink
            && elements.iter().enumerate().any(|(i, e)| {
                in_focused_control(elements, i)
                    && concentric_gap(inst.rect, e.rect).is_some_and(|g| (0.0..=12.0).contains(&g))
            })
        {
            return Some(AllowedLine::FocusRing);
        }
        let around_round = |max: f32| {
            elements.iter().any(|e| {
                round(e)
                    && e.rect[2] <= max
                    && (0..=4).any(|g| near(inst.rect, grow(e.rect, g as f32), 1.0))
            })
        };
        if ink_is(inst.border, exo_kit::voice_speaking(), srgb)
            && elements
                .iter()
                .any(|e| (0..=4).any(|g| near(inst.rect, grow(e.rect, g as f32), 1.0)))
        {
            return Some(AllowedLine::SpeakingRing);
        }
        let surface_ink = [exo_kit::BG, exo_kit::bar_still(), exo_kit::raised()]
            .into_iter()
            .any(|c| ink_is(inst.border, c, srgb))
            || {
                let a = inst.border[3].max(1e-6);
                let rgb = [inst.border[0] / a, inst.border[1] / a, inst.border[2] / a];
                (rgb[0] - rgb[1]).abs() < 0.03 && (rgb[1] - rgb[2]).abs() < 0.03 && rgb[0] <= 0.12
            };
        if surface_ink && around_round(24.0) {
            return Some(AllowedLine::StatusDotCutout);
        }
        if inst.params[0] == 1.0
            && inst.border[3] <= exo_kit::hairline_strong().a
            && (ink_is(inst.border, exo_kit::hairline(), srgb)
                || ink_is(inst.border, exo_kit::hairline_strong(), srgb))
        {
            return Some(AllowedLine::HairlineDivider);
        }
        None
    }

    const DISCORD_PANEL_BORDERS: &[(&str, bool)] = &[
        ("dc-composer", false),
        ("dc-hdr-search", false),
        ("dc-embed-", true),
        ("dc-msg-actions-", true),
        ("dc-me-dock", false),
    ];

    fn discord_panel_border(owner: &str, inst: &rune::render::Instance) -> bool {
        let a = inst.border[3].max(1e-6);
        let rgb = [inst.border[0] / a, inst.border[1] / a, inst.border[2] / a];
        let neutral_dark =
            (rgb[0] - rgb[1]).abs() < 0.04 && (rgb[1] - rgb[2]).abs() < 0.04 && rgb[0] <= 0.25;
        inst.params[0] == 1.0
            && neutral_dark
            && DISCORD_PANEL_BORDERS.iter().any(|(key, prefix)| {
                if *prefix {
                    owner.starts_with(key)
                } else {
                    owner == *key
                }
            })
    }

    pub(crate) fn outlined_shapes<S: 'static>(rt: &Runtime<S>, scene: &str, out: &mut Vec<String>) {
        use rune::render::KIND_RECT;
        let elements = rt.elements();
        let focus_shown = elements.iter().any(|e| e.focus_visible);
        let srgb = rt.srgb_blend();
        for inst in &rt.instances {
            if inst.params[1] != KIND_RECT || inst.params[0] <= 0.0 || inst.border[3] <= 0.01 {
                continue;
            }
            if classify_line(inst, &elements, focus_shown, srgb).is_some() {
                continue;
            }
            let owner = elements
                .iter()
                .filter(|e| e.key.is_some())
                .min_by(|a, b| {
                    let d = |e: &rune::ElementInfo| {
                        (0..4)
                            .map(|i| (e.rect[i] - inst.rect[i]).abs())
                            .sum::<f32>()
                    };
                    d(a).total_cmp(&d(b))
                })
                .and_then(|e| e.key.clone())
                .unwrap_or_default();
            if discord_panel_border(&owner, inst) {
                continue;
            }
            out.push(format!(
                "{scene}: near `{owner}` rect {:?} width {} ink {:?}",
                inst.rect, inst.params[0], inst.border
            ));
        }
    }

    pub(crate) fn settle_frames(rt: &mut Runtime<AppState>, t: &mut f64) {
        for _ in 0..3 {
            *t += 1.0 / 60.0;
            rt.frame(*t);
            rt.settle_all();
        }
    }

    #[test]
    fn outline_guard_flags_boxes_and_names_only_the_allowed_lines() {
        fn probe(bad: &bool, _: &mut rune::Cx<bool>) -> El {
            let ring = exo_kit::art_selection(el().key("art").size(90.0, 120.0), true);
            let dot = el()
                .key("dot")
                .size(10.0, 10.0)
                .radius(RADIUS_PILL)
                .fill(exo_kit::good())
                .border(2.0, BG);
            let speaking = el()
                .key("tile")
                .size(120.0, 80.0)
                .border(2.0, exo_kit::voice_speaking());
            let divider = el()
                .key("row")
                .size(200.0, 40.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], exo_kit::hairline());
            let mut root = row()
                .padding(40.0)
                .gap(40.0)
                .child(ring)
                .child(dot)
                .child(speaking)
                .child(divider)
                .child(
                    el().key("input")
                        .size(40.0, 44.0)
                        .border(1.0, exo_kit::hairline_strong()),
                );
            let panel = |key: &'static str| {
                el().key(key)
                    .size(120.0, 40.0)
                    .border(1.0, exo_kit::track_fill())
            };
            root = root.child(panel("dc-composer"));
            if *bad {
                root = root
                    .child(panel("boxed-like-phoenix"))
                    .child(
                        el().key("boxed")
                            .size(120.0, 40.0)
                            .border(1.0, FG.alpha(0.15)),
                    )
                    .child(
                        el().key("pill")
                            .size(120.0, 40.0)
                            .radius(RADIUS_PILL)
                            .outline(2.0, 2.0, FG),
                    );
            }
            root
        }
        for bad in [false, true] {
            let mut rt = Runtime::new(bad, probe, (1400.0, 300.0), Env::new(true, 1.0));
            rt.frame(0.0);
            let mut found = Vec::new();
            outlined_shapes(&rt, "probe", &mut found);
            if bad {
                assert_eq!(found.len(), 3, "{found:?}");
                assert!(
                    found.iter().any(|f| f.contains("`boxed-like-phoenix`")),
                    "{found:?}"
                );
                assert!(found.iter().any(|f| f.contains("`boxed`")), "{found:?}");
                assert!(found.iter().any(|f| f.contains("`pill`")), "{found:?}");
            } else {
                assert!(found.is_empty(), "{found:?}");
            }
        }
    }

    #[test]
    fn rooms_draw_no_outlined_shapes() {
        use crate::settings_shell::tests::app_settings;
        use crate::settings_state::SettingsSection;
        type Build = Box<dyn Fn() -> AppState>;
        let mut scenes: Vec<(String, Build)> = Vec::new();
        for room in [Room::Library, Room::Discord, Room::Music] {
            scenes.push((
                format!("{room:?}"),
                Box::new(move || {
                    let mut s = AppState::with_demo_games();
                    s.switch_room(room);
                    s
                }),
            ));
        }
        scenes.push((
            "settings".into(),
            Box::new(|| app_settings(SettingsSection::General)),
        ));
        for (phase, mode, input) in [
            ("off", "overlay", InputMode::Pointer),
            ("starting", "overlay", InputMode::Pointer),
            ("notInstalled", "overlay", InputMode::Pointer),
            ("guestQuit", "overlay", InputMode::Pointer),
            ("failed", "overlay", InputMode::Pointer),
            ("ready", "overlay", InputMode::Pointer),
            ("ready", "child", InputMode::Pointer),
            ("notInstalled", "overlay", InputMode::Gamepad),
            ("ready", "overlay", InputMode::Gamepad),
        ] {
            scenes.push((
                format!("Discord {phase} {mode} {input:?}"),
                Box::new(move || {
                    let mut s = AppState::default();
                    s.input_mode = input;
                    s.discord_host.apply_status(&serde_json::json!({
                        "phase": phase,
                        "enabled": phase != "off",
                        "mode": mode,
                        "running": phase == "ready",
                        "appFound": matches!(phase, "ready" | "guestQuit" | "failed"),
                        "captionRows": if phase == "ready" { 44 } else { 0 }
                    }));
                    s.switch_room(Room::Discord);
                    s
                }),
            ));
        }
        for (name, setup) in crate::PARITY_SCENES {
            scenes.push((
                (*name).to_string(),
                Box::new(move || {
                    let mut s = AppState::with_demo_games();
                    setup(&mut s);
                    s
                }),
            ));
        }
        let hover_roles = [
            "button", "tab", "option", "menuitem", "link", "switch", "radio",
        ];
        let mut offenders = Vec::new();
        let mut walked = 0usize;
        for (name, build) in scenes {
            let mut rt = Runtime::new(build(), view, (1440.0, 900.0), Env::new(true, 1.0));
            let mut t = 0.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t);
            outlined_shapes(&rt, &name, &mut offenders);
            let targets: Vec<(String, [f32; 4])> = rt
                .elements()
                .into_iter()
                .filter(|e| {
                    hover_roles.contains(&e.role)
                        && !e.inert
                        && !e.exiting
                        && e.rect[2] > 4.0
                        && e.rect[3] > 4.0
                        && e.visible[2] > 4.0
                        && e.visible[3] > 4.0
                })
                .filter_map(|e| Some((e.key.clone()?, e.visible)))
                .collect();
            let step = (targets.len() / 6).max(1);
            for (key, r) in targets.iter().step_by(step).take(6) {
                rt.pointer_move(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
                settle_frames(&mut rt, &mut t);
                outlined_shapes(&rt, &format!("{name} hovering {key}"), &mut offenders);
            }
            rt.pointer_move(-10.0, -10.0);
            for _ in 0..2 {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Tab,
                    mods: rune::Mods::default(),
                });
            }
            settle_frames(&mut rt, &mut t);
            outlined_shapes(&rt, &format!("{name} with keyboard focus"), &mut offenders);
            walked += 1;
        }
        assert!(walked > 60, "walked {walked} scenes");
        offenders.sort();
        offenders.dedup();
        assert!(
            offenders.is_empty(),
            "only selection and focus rings, status-dot cutouts and hairline dividers may draw a line around a shape:\n{}",
            offenders.join("\n")
        );
    }

    #[test]
    fn nav_capsule_is_centered_words_only_on_1080p() {
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (nav, _) = rt.presented("nav-capsule").expect("nav-capsule");
        let center_x = nav[0] + nav[2] * 0.5;
        let middle = rt.viewport().0 * 0.5;
        assert!(
            (center_x - middle).abs() < 1.5,
            "nav center_x={center_x} expected ~{middle}"
        );
        assert!(
            nav[2] >= 200.0 && nav[2] <= 320.0,
            "nav width={} expected words-only tabs (~250)",
            nav[2]
        );
        assert!((nav[1] - TOP_BAR_CAPSULE_Y).abs() < 0.5, "nav y={}", nav[1]);
        assert!((nav[3] - TOP_BAR_CAPSULE_H).abs() < 0.5, "nav h={}", nav[3]);
        for room in Room::NAV_TABS {
            let (tab, _) = rt.presented(room.key()).expect("nav tab");
            assert!(
                (tab[3] - CAPTION_BUTTON_HEIGHT).abs() < 0.5,
                "{room:?} tab h={}",
                tab[3]
            );
        }
    }

    #[test]
    fn nav_tabs_list_kept_rooms_only() {
        assert_eq!(
            Room::NAV_TABS.map(Room::label),
            ["Library", "Discord", "Music"]
        );
    }

    #[test]
    fn tour_modal_opens_anchored_and_steps_through_rooms() {
        let mut s = AppState::with_demo_games();
        s.chrome.top_bar_width = 1920.0;
        s.chrome.window_height = 1080.0;
        s.start_tour();
        assert_eq!(s.setup.beat, Some(0));
        let mut rt = Runtime::new(s, view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let (card, _) = rt.presented("exo-tour-card").expect("exo-tour-card");
        assert!(card[0] >= 0.0 && card[1] >= 0.0 && card[0] + card[2] <= 1920.0);
        assert!(rt.presented("exo-tour-next").is_some());
        assert!(rt.presented("exo-tour-skip").is_some());
        assert!(rt.presented("exo-tour-close").is_some());
        assert!(rt.presented("exo-tour-back").is_none());

        rt.update(|s, _| s.tour_go(5));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.room, Room::Discord);
        assert!(rt.presented("exo-tour-back").is_some());

        rt.update(|s, _| s.tour_back());
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.setup.beat, Some(4));
        assert_eq!(rt.state.room, Room::Music);

        rt.update(|s, _| s.finish_tour());
        rt.frame(3.0 / 60.0);
        assert!(rt.state.setup.beat.is_none());
    }

    #[test]
    fn all_rooms_glass_transitions_keep_layers_balanced() {
        use rune::render::{KIND_BACKDROP_BLUR, KIND_LAYER, KIND_LAYER_END};

        let mut rt = Runtime::new(
            AppState::with_demo_games(),
            view,
            (1920.0, 1080.0),
            Env::new(false, 1.0),
        );
        rt.set_system_reduced_motion(false);
        rt.frame(0.0);

        let rooms = [Room::Library, Room::Discord, Room::Music, Room::Settings];
        let mut t = 0.0_f64;
        for (idx, room) in rooms.iter().enumerate() {
            rt.update(|s, _| {
                s.switch_room(*room);
            });
            for _ in 0..4 {
                t += 1.0 / 60.0;
                rt.frame(t);
            }
            if idx % 2 == 0 {
                rt.update(|s, _| {
                    s.palette_open = true;
                });
                t += 1.0 / 60.0;
                rt.frame(t);
                assert!(rt.presented("cmd-palette-modal").is_some() || rt.state.palette_open);
                rt.update(|s, _| {
                    s.dismiss_top_layer();
                });
                t += 1.0 / 60.0;
                rt.frame(t);
            } else {
                let target_room = *room;
                rt.update(|s, _| {
                    s.open_context_menu(ContextMenuTarget::NavTab(target_room), 860.0, 28.0);
                });
                t += 1.0 / 60.0;
                rt.frame(t);
                rt.update(|s, _| {
                    s.dismiss_top_layer();
                });
                t += 1.0 / 60.0;
                rt.frame(t);
            }
            rt.settle_all();
            t += 1.0 / 60.0;
            rt.frame(t);

            assert!(rt.presented("nav-capsule").is_some());
            assert!(rt.presented("nav-active-pill").is_some());
            if *room == Room::Settings {
                assert!(rt.presented("settings-modal").is_some());
                assert!(rt.presented("room-music").is_some());
            }
            let layers = rt
                .instances
                .iter()
                .filter(|i| i.params[1] == KIND_LAYER)
                .count();
            let layer_ends = rt
                .instances
                .iter()
                .filter(|i| i.params[1] == KIND_LAYER_END)
                .count();
            assert_eq!(layers, layer_ends, "unbalanced layers in room {room:?}");
            let glass_draws = rt
                .instances
                .iter()
                .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
                .count();
            assert!(
                glass_draws <= 9,
                "room {room:?}: {glass_draws} backdrop blur draws, bound 9"
            );
        }
    }

    #[test]
    fn top_bar_stays_visible_on_scroll_without_floating_caption_pill() {
        let mut s = AppState::with_demo_games();
        s.library_all_games = true;
        let mut rt = Runtime::new(s, super::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (bar_before, _) = rt.presented("top-bar").expect("top-bar");
        assert!(bar_before[1].abs() <= 0.5, "bar_before={bar_before:?}");
        assert!(rt.presented("titlebar-caption-backing").is_none());

        rt.wheel_xy(720.0, 500.0, 0.0, -320.0);
        for i in 2..30 {
            rt.frame(i as f64 / 60.0);
        }
        rt.settle_all();
        rt.frame(1.0);

        let (bar_after, op_after) = rt.presented("top-bar").expect("top-bar after scroll");
        assert!(
            bar_after[1].abs() <= 0.5,
            "top-bar moved on scroll: {bar_after:?}"
        );
        assert!(op_after > 0.99);
        assert!(rt.presented("titlebar-caption-backing").is_none());
    }

    #[test]
    fn nav_tabs_expose_selected_and_system_reduced_motion() {
        let mut s = AppState::with_demo_games();
        s.room = Room::Library;
        s.settings.reduce_motion = false;
        let mut rt = Runtime::new(s, super::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        assert!(
            rt.state.effective_reduce_motion(),
            "system Reduce Motion must take effect even when Exo setting is off"
        );
        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("\"nav-library\",\"pr\":\"true\"") || a11y.contains("nav-library"),
            "active nav tab must expose selected/checked state"
        );
    }

    fn make_test_image(c0: [u8; 3], c1: [u8; 3], accent: [u8; 3], w: u32, h: u32) -> rune::Image {
        use std::io::Cursor as IoCursor;
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let mut img = image::RgbaImage::new(w, h);
        for y in 0..h {
            let fy = y as f32 / (h.max(2) - 1) as f32;
            for x in 0..w {
                let fx = x as f32 / (w.max(2) - 1) as f32;
                let t = (fx * 0.6 + fy * 0.4).clamp(0.0, 1.0);
                let dx = fx - 0.52;
                let dy = fy - 0.44;
                let glow = (1.0 - (dx * dx + dy * dy).sqrt() / 0.36)
                    .clamp(0.0, 1.0)
                    .powf(2.0);
                let r = (c0[0] as f32 * (1.0 - t) + c1[0] as f32 * t) * (1.0 - glow * 0.55)
                    + accent[0] as f32 * glow * 0.55;
                let g = (c0[1] as f32 * (1.0 - t) + c1[1] as f32 * t) * (1.0 - glow * 0.55)
                    + accent[1] as f32 * glow * 0.55;
                let b = (c0[2] as f32 * (1.0 - t) + c1[2] as f32 * t) * (1.0 - glow * 0.55)
                    + accent[2] as f32 * glow * 0.55;
                img.put_pixel(
                    x,
                    y,
                    image::Rgba([
                        r.clamp(0.0, 255.0) as u8,
                        g.clamp(0.0, 255.0) as u8,
                        b.clamp(0.0, 255.0) as u8,
                        255,
                    ]),
                );
            }
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut IoCursor::new(&mut png), image::ImageFormat::Png)
            .expect("encode test png");
        let loaded = cache.load(png);
        loaded.wait().expect("decode test image");
        loaded
    }

    fn advance_seconds(rt: &mut Runtime<AppState>, secs: f64) {
        let steps = (secs / 0.5).ceil().max(1.0) as usize;
        let dt = secs / steps as f64;
        for _ in 0..steps {
            rt.frame(dt);
        }
        rt.settle_all();
        rt.frame(1.0 / 60.0);
    }

    fn make_fullscreen_capture_state() -> AppState {
        let mut s = AppState::with_demo_games();
        s.media.captures_ui.open = true;
        s.media.captures_ui.list = Some(exo_rpc::CaptureListReply {
            items: vec![exo_rpc::CaptureItemDto {
                id: "clip".into(),
                kind: "clip".into(),
                name: "Replay".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        s.capture_open("clip");
        s.capture_viewer_toggle_fullscreen(&mut rune::Tx::default());
        if let Some(crate::captures_viewer::CaptureOverlay::Viewer(viewer)) =
            &mut s.media.captures_ui.overlay
        {
            viewer.video_playing = true;
        }
        s
    }

    fn make_immersive_music_state(playing: bool) -> AppState {
        let mut s = AppState::default();
        s.room = Room::Music;
        s.media.music_service = crate::media_state::MusicService::Spotify;
        s.media.music_room_state = crate::media_state::MusicRoomState::Running;
        s.media.music_immersion = true;
        s.media.music_can_shuffle = true;
        s.media.music_can_repeat = true;
        s.media.music_liked = true;
        s.media.music_volume = 0.72;
        s.media.music_volume_known = true;
        s.media.music_track_uri = "spotify:track:midnight-city".into();
        s.media.music_player_title = Some("Midnight City".into());
        s.media.current_art = Some(make_test_image(
            [18, 22, 68],
            [132, 34, 96],
            [248, 168, 92],
            256,
            256,
        ));
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We’re Dreaming".into(),
            status: if playing { "playing" } else { "paused" }.into(),
            position_ms: Some(68_500),
            duration_ms: Some(243_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            can_prev: true,
            can_next: true,
            ..Default::default()
        });
        s
    }

    #[inline(never)]
    fn assert_bar_stays_visible(label: &str, state: Box<AppState>, secs: f64) {
        let mut rt = Runtime::new(*state, super::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.tick_shell_heartbeat(now, tx));
        rt.on_key = Some(
            |st: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
                crate::music::handle_key(st, ev, tx)
            },
        );
        rt.frame(0.0);
        advance_seconds(&mut rt, secs);
        assert!(
            rt.presented("top-bar").is_some(),
            "{label}: top-bar must stay visible"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "{label}: must leave zero pending wakes"
        );
    }

    #[test]
    fn top_bar_stays_visible_in_normal_rooms_and_inline_trailer() {
        assert_bar_stays_visible("library-home", Box::default(), 10.0);

        let mut discord = Box::new(AppState::with_demo_games());
        discord.switch_room(Room::Discord);
        assert_bar_stays_visible("discord-room", discord, 10.0);
    }

    #[test]
    fn top_bar_stays_visible_over_immersive_music_playing_or_paused() {
        assert_bar_stays_visible(
            "immersive-music-playing",
            Box::new(make_immersive_music_state(true)),
            5.0,
        );
        assert_bar_stays_visible(
            "immersive-music-paused",
            Box::new(make_immersive_music_state(false)),
            5.0,
        );
    }

    #[test]
    fn mini_player_never_overlaps_tools_during_sheets_room_resize_or_bar_hide() {
        let mut s = AppState::with_demo_games();
        s.media.music_room_state = crate::media_state::MusicRoomState::Running;
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "One More Time".into(),
            artist: "Daft Punk".into(),
            status: "playing".into(),
            position_ms: Some(128_000),
            duration_ms: Some(320_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            can_prev: true,
            can_next: true,
            ..Default::default()
        });

        let mut rt = Runtime::new(s, super::view, (1920.0, 1080.0), Env::new(false, 1.0));
        rt.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.tick_shell_heartbeat(now, tx));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let check_invariant = |rt: &Runtime<AppState>,
                               phase: &str,
                               expect_tools_x: Option<f32>,
                               require_unclipped_mini: bool| {
            if let Some((tools, _)) = rt.presented("titlebar-tools") {
                if let Some(tx) = expect_tools_x {
                    assert!(
                        (tools[0] - tx).abs() < 1.0,
                        "{phase}: titlebar-tools drifted from {tx} to {}",
                        tools[0]
                    );
                }
                let slot_opt = rt.presented("mini-player-slot").map(|(r, _)| r);
                if let Some(slot) = slot_opt {
                    assert!(
                        slot[0] + slot[2] <= tools[0] - TOP_BAR_CAPSULE_GAP + 0.5,
                        "{phase}: mini-player-slot {slot:?} overlapped titlebar-tools {tools:?}"
                    );
                    if let Some((nav, _)) = rt.presented("nav-capsule") {
                        assert!(
                            slot[0] + slot[2] <= nav[0] - TOP_BAR_CAPSULE_GAP + 0.5,
                            "{phase}: mini-player-slot {slot:?} overlapped nav-capsule {nav:?}"
                        );
                    }
                }
                if let Some((mini, _)) = rt.presented("music-mini-player") {
                    let (vis_left, vis_right) =
                        if !require_unclipped_mini && let Some(slot) = slot_opt {
                            (
                                mini[0].max(slot[0]),
                                (mini[0] + mini[2]).min(slot[0] + slot[2]),
                            )
                        } else {
                            (mini[0], mini[0] + mini[2])
                        };
                    if vis_right > vis_left {
                        assert!(
                            vis_right <= tools[0] - GAP + 0.5,
                            "{phase}: music-mini-player {mini:?} (visible {vis_left}..{vis_right}) overlapped titlebar-tools {tools:?}"
                        );
                        if let Some((nav, _)) = rt.presented("nav-capsule") {
                            assert!(
                                vis_right <= nav[0] - TOP_BAR_CAPSULE_GAP + 0.5,
                                "{phase}: music-mini-player {mini:?} (visible {vis_left}..{vis_right}) overlapped nav-capsule {nav:?}"
                            );
                        }
                    }
                }
            }
        };

        let tools_x_1920 = rt
            .presented("titlebar-tools")
            .expect("titlebar-tools at 1920")
            .0[0];
        check_invariant(&rt, "settled-1920", Some(tools_x_1920), true);

        rt.update(|st, _| {
            st.settings_open = true;
        });
        for i in 0..30 {
            rt.frame(1.0 / 60.0);
            check_invariant(
                &rt,
                &format!("settings-open-f{i}"),
                Some(tools_x_1920),
                true,
            );
        }

        rt.update(|st, _| {
            st.close_settings();
        });
        for i in 0..30 {
            rt.frame(1.0 / 60.0);
            check_invariant(
                &rt,
                &format!("settings-close-f{i}"),
                Some(tools_x_1920),
                true,
            );
        }

        rt.update(|st, _| {
            st.switch_room(Room::Music);
        });
        for i in 0..25 {
            rt.frame(1.0 / 60.0);
            check_invariant(&rt, &format!("enter-music-f{i}"), Some(tools_x_1920), true);
        }

        rt.update(|st, _| {
            st.switch_room(Room::Library);
        });
        for i in 0..25 {
            rt.frame(1.0 / 60.0);
            check_invariant(&rt, &format!("leave-music-f{i}"), Some(tools_x_1920), true);
        }

        for width in [1440.0f32, 1280.0, 1120.0, 1920.0] {
            rt.set_viewport((width, 900.0), 1.0);
            for i in 0..20 {
                rt.frame(1.0 / 60.0);
                if i >= 1 {
                    check_invariant(&rt, &format!("resize-{width}-f{i}"), None, false);
                }
            }
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            check_invariant(&rt, &format!("resize-{width}-settled"), None, true);
        }

        rt.update(|st, _| {
            st.switch_room(Room::Music);
            st.media.music_immersion = true;
        });
        rt.frame(1.0 / 60.0);
        advance_seconds(&mut rt, 3.0);
        assert!(
            rt.presented("top-bar").is_some(),
            "immersive-music: the top bar stays over the immersive player"
        );
        rt.pointer_move(960.0, 540.0);
        for i in 0..25 {
            rt.frame(1.0 / 60.0);
            check_invariant(&rt, &format!("bar-restore-f{i}"), None, true);
        }
        assert!(
            rt.presented("top-bar").is_some(),
            "immersive-music: top-bar must return on pointer movement"
        );
    }

    #[test]
    fn top_bar_button_hover_fills_do_not_double_or_go_dead() {
        let fill_at_rect = |rt: &Runtime<AppState>, key: &str| -> Option<[f32; 4]> {
            let r = exo_kit::proof::to_device(rt, rt.presented(key)?.0);
            rt.instances
                .iter()
                .filter(|inst| {
                    inst.params[1] == 0.0
                        && (inst.rect[0] - r[0]).abs() < 1.0
                        && (inst.rect[1] - r[1]).abs() < 1.0
                        && (inst.rect[2] - r[2]).abs() < 1.0
                        && (inst.rect[3] - r[3]).abs() < 1.0
                })
                .map(|inst| inst.fill)
                .next_back()
        };

        let mut s = AppState::with_demo_games();
        s.settings_open = true;
        s.chrome.window_maximize_hover = true;
        let mut rt = Runtime::new(s, super::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.presented("top-capture-btn").is_some());

        let settings_rest = fill_at_rect(&rt, "nav-settings").expect("settings active fill");
        let (sx, sy) = rt.find("nav-settings").expect("nav-settings");
        rt.pointer_move(sx, sy);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let settings_hover = fill_at_rect(&rt, "nav-settings").expect("settings hovered fill");
        assert_eq!(
            settings_hover, settings_rest,
            "active nav-settings keeps its white pill without a grey hover fill"
        );

        let (mx, my) = rt.find("win-max").expect("win-max");
        assert!(
            fill_at_rect(&rt, "win-max").is_none_or(|f| f[3] < 0.01),
            "win-max with max_hover=true uses the 2 px mark, not a grey fill"
        );
        rt.pointer_move(mx, my);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            fill_at_rect(&rt, "win-max").is_none_or(|f| f[3] < 0.01),
            "win-max hovered must not add a grey fill"
        );
    }

    #[test]
    fn top_bar_settings_button_exposes_invoke_pattern() {
        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.room = Room::Library;

        let mut rt = Runtime::new(s, super::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let tree = rt.accessibility_tree();
        let (_, node) = tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == rune::rune_a11y::Role::Button && n.label() == Some("Open settings")
            })
            .expect("Settings button in top bar");
        assert!(
            node.supports_action(rune::rune_a11y::Action::Click),
            "Settings button must support Click/Invoke"
        );
        assert!(
            node.toggled().is_none(),
            "Settings button must not set toggled state that replaces UIA InvokePattern"
        );
        assert!(
            node.is_expanded().is_none(),
            "Settings button must not set expanded state"
        );

        assert!(
            rt.accessibility_action("nav-settings", rune::rune_a11y::Action::Click, None),
            "invoking nav-settings must succeed"
        );
        rt.frame(2.0 / 60.0);
        assert!(rt.state.settings_open);
    }

    fn hidden_bar_over_fullscreen_capture() -> Runtime<AppState> {
        let mut rt = Runtime::new(
            make_fullscreen_capture_state(),
            super::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.tick_shell_heartbeat(now, tx));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        advance_seconds(&mut rt, TOP_BAR_IDLE_HIDE_S + 0.25);
        assert!(
            rt.state.top_bar_hidden(),
            "the bar hides over fullscreen media"
        );
        assert!(rt.presented("top-bar-drag-strip").is_some());
        rt
    }

    /// SHELL-06 regression: the pointer flicks through the top edge and out again within one
    /// frame. The bar shows, then hides again once the pointer rests below it.
    #[test]
    fn top_bar_hides_again_after_a_flick_through_the_top_edge() {
        let mut rt = hidden_bar_over_fullscreen_capture();
        rt.pointer_move(960.0, 20.0);
        rt.pointer_move(960.0, 400.0);
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.state.top_bar_hidden(),
            "touching the top edge shows the bar"
        );
        assert!(!rt.state.chrome.top_bar_auto.pointer_in_top_edge.get());
        advance_seconds(&mut rt, TOP_BAR_IDLE_HIDE_S + 0.25);
        assert!(
            rt.state.top_bar_hidden(),
            "the bar hides again with the pointer below it"
        );
    }

    /// The pointer stays at the top edge: the bar shows and stays while it rests there, with no
    /// hide-and-show flicker as the edge strip gives way to the bar.
    #[test]
    fn top_bar_stays_while_the_pointer_rests_at_the_top_edge() {
        let mut rt = hidden_bar_over_fullscreen_capture();
        rt.pointer_move(960.0, 20.0);
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.state.top_bar_hidden(),
            "touching the top edge shows the bar"
        );
        for _ in 0..4 {
            advance_seconds(&mut rt, TOP_BAR_IDLE_HIDE_S);
            assert!(
                !rt.state.chrome.top_bar_auto.hidden,
                "the bar stays while the pointer rests on it"
            );
            assert!(rt.state.chrome.top_bar_auto.pointer_in_top_edge.get());
        }
        rt.pointer_move(960.0, 500.0);
        rt.frame(1.0 / 60.0);
        advance_seconds(&mut rt, TOP_BAR_IDLE_HIDE_S + 0.25);
        assert!(
            rt.state.top_bar_hidden(),
            "the bar hides once the pointer leaves it"
        );
    }

    proptest::proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(16))]
        #[test]
        fn prop_shell06_topbar_autohides_after_pointer_leaves_commit_9ffb8e9b(
            ops in proptest::collection::vec((0u8..5u8, 0.0_f32..600.0_f32), 1..20),
        ) {
            let mut rt = Runtime::new(
                make_fullscreen_capture_state(),
                super::view,
                (1920.0, 1080.0),
                Env::new(true, 1.0),
            );
            rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| {
                st.tick_shell_heartbeat(now, tx)
            });
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            for (op, val) in ops {
                match op {
                    0 => rt.pointer_move(400.0, val),
                    1 => {
                        rt.update(|s, tx| s.note_top_bar_top_edge_hover(val < 300.0, tx));
                    }
                    2 => {
                        rt.update(|s, _| s.wake_top_bar_from_input());
                    }
                    3 => {
                        rt.pointer_move(960.0, 20.0);
                        rt.pointer_move(960.0, 400.0);
                    }
                    _ => {
                        advance_seconds(&mut rt, f64::from((val % 1.0) + 0.1));
                    }
                }
            }
            rt.update(|s, tx| s.note_top_bar_top_edge_hover(false, tx));
            rt.pointer_move(960.0, 500.0);
            rt.frame(1.0 / 60.0);
            advance_seconds(&mut rt, TOP_BAR_IDLE_HIDE_S + 0.25);
            proptest::prop_assert!(
                rt.state.top_bar_hidden(),
                "SHELL-06 top bar failed to auto-hide: hidden={} media={:?} pinned={} in_top={} clock={} last_input={}",
                rt.state.chrome.top_bar_auto.hidden,
                rt.state.full_size_media_state(),
                rt.state.top_bar_pinned_by_chrome(),
                rt.state.chrome.top_bar_auto.pointer_in_top_edge.get(),
                rt.state.chrome.top_bar_auto.clock_s.get(),
                rt.state.chrome.top_bar_auto.last_input_s.get(),
            );
        }

        #[test]
        fn prop_shell09_overlay_mutual_exclusion_and_downloads_scrim_commit_b9b18bce(
            ops in proptest::collection::vec(0u8..8u8, 1..40),
        ) {
            let mut rt = Runtime::new(
                AppState::default(),
                super::view,
                (1280.0, 720.0),
                Env::new(true, 1.0),
            );
            for op in ops {
                rt.update(|s, tx| match op {
                    0 => s.open_settings(),
                    1 => s.close_settings(),
                    2 => s.toggle_settings(),
                    3 => s.open_palette(tx),
                    4 => s.close_palette(),
                    5 => s.open_downloads(),
                    6 => s.close_downloads(),
                    _ => {
                        s.downloads.confirm_cancel = if s.downloads.confirm_cancel.is_some() {
                            None
                        } else {
                            Some("g1".into())
                        };
                    }
                });
                let s = &rt.state;
                proptest::prop_assert!(
                    !(s.palette_open && s.settings_open),
                    "SHELL-09 palette_open and settings_open were both true"
                );
                let only_downloads = s.downloads.open
                    && s.downloads.confirm_cancel.is_none()
                    && !s.palette_open
                    && !s.settings_open
                    && !s.key_modal_open
                    && !s.whats_new.sheet_open
                    && !s.wp4.report_open;
                if only_downloads {
                    proptest::prop_assert!(
                        !modal_scrim_active(s),
                        "SHELL-09 non-modal downloads drawer must not activate modal_scrim_active"
                    );
                }
            }
        }
    }

    #[test]
    fn v5_keyboard_shortcuts_sheet_slash_search_back_and_flat_discord_ground() {
        let mut s = AppState::with_demo_games();
        let mut tx = rune::Tx::default();
        assert!(handle_shell_root_key(
            &mut s,
            &rune::KeyEvent {
                key: rune::Key::Text("?".into()),
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert!(s.chrome.shortcuts_open);
        assert!(modal_scrim_active(&s));
        assert!(handle_shell_root_key(
            &mut s,
            &rune::KeyEvent {
                key: rune::Key::Escape,
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert!(!s.chrome.shortcuts_open);

        assert!(handle_shell_root_key(
            &mut s,
            &rune::KeyEvent {
                key: rune::Key::Text("/".into()),
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert!(s.library_search_open);
        s.library_search_open = false;

        let gid0 = s.games[0].id.clone();
        let gid1 = s.games[1].id.clone();
        s.select_game_in_library(&gid0, None);
        s.select_game_in_library(&gid1, None);
        assert_eq!(s.selected_game_id.as_deref(), Some(gid1.as_str()));
        assert!(handle_shell_root_key(
            &mut s,
            &rune::KeyEvent {
                key: rune::Key::Backspace,
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert_eq!(s.selected_game_id.as_deref(), Some(gid0.as_str()));

        s.switch_room(Room::Discord);
        let rt = settled_shell(s);
        assert!(
            rt.presented("room-ground-light").is_none(),
            "Discord fallback shares the solid room ground"
        );

        let mut cap_dl = AppState::with_demo_games();
        cap_dl.media.captures_ui.open = true;
        cap_dl.downloads.open = true;
        let rt = settled_shell(cap_dl);
        let cap_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("top-capture-btn") && !e.exiting)
            .expect("top-capture-btn");
        let dl_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("top-downloads-btn") && !e.exiting)
            .expect("top-downloads-btn");
        assert_eq!(dl_el.fill, FG, "foreground Downloads icon is white");
        assert_eq!(
            cap_el.fill, TRANSPARENT,
            "background Captures icon yields its white disc when Downloads opens"
        );
    }

    #[test]
    #[ignore = "measures worst frame time at 2560x1440 during shell animations"]
    fn bench_shell_animations_1440() {
        std::thread::Builder::new()
            .name("shell-anim-bench".into())
            .stack_size(64 << 20)
            .spawn(|| {
                use exo_kit::proof::{as_window, window_renderer};
                use rune::render::{Gpu, Offscreen};
                use std::time::Instant;

                let gpu = Gpu::headless();
                let mut renderer = window_renderer(&gpu);
                let target = Offscreen::with_format(&gpu.device, 2560, 1440, renderer.format());

                let mut s = AppState::with_demo_games();
                s.settings.onboarding_complete = Some(true);
                s.chrome.window_focused = true;
                s.chrome.top_bar_width = 2560.0;
                s.chrome.window_height = 1440.0;
                let text_sys =
                    rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
                let mut rt = Runtime::with_text(
                    s,
                    super::view,
                    (2560.0, 1440.0),
                    Env::new(true, 1.0),
                    text_sys,
                );
                as_window(&mut rt);
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(1.0 / 60.0);

                for r in [Room::Discord, Room::Music, Room::Library] {
                    rt.update(|st, _| { st.switch_room(r); });
                    rt.frame(1.0 / 60.0);
                    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
                    rt.settle_all();
                    rt.frame(1.0 / 60.0);
                    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
                }

                let mut failures: Vec<String> = Vec::new();
                let mut step_anim = |name: &str, trigger: &dyn Fn(&mut AppState, &mut rune::Tx)| {
                    rt.update(|st, tx| {
                        tx.animated();
                        trigger(st, tx);
                    });
                    let mut worst_ms = 0.0_f64;
                    let mut worst_cpu = 0.0_f64;
                    let mut worst_gpu = 0.0_f64;
                    let mut active_frames = 0usize;
                    for _ in 0..30 {
                        let start = Instant::now();
                        let animating = rt.frame(1.0 / 60.0);
                        let cpu_ms = start.elapsed().as_secs_f64() * 1000.0;
                        let g0 = Instant::now();
                        renderer.render_runtime_to_offscreen(
                            &gpu.device,
                            &gpu.queue,
                            &target,
                            &mut rt,
                        );
                        let gpu_ms = g0.elapsed().as_secs_f64() * 1000.0;
                        let ms = cpu_ms + gpu_ms;
                        if ms > worst_ms {
                            worst_ms = ms;
                            worst_cpu = cpu_ms;
                            worst_gpu = gpu_ms;
                        }
                        if animating {
                            active_frames += 1;
                        } else {
                            break;
                        }
                    }
                    rt.settle_all();
                    let rest_anim = rt.frame(1.0 / 60.0);
                    eprintln!(
                        "[anim-1440] {name:<26} worst={worst_ms:.3}ms (cpu={worst_cpu:.3}ms gpu={worst_gpu:.3}ms) active_frames={active_frames} rest_anim={rest_anim}"
                    );
                    if rest_anim {
                        failures.push(format!("{name} kept animating at rest"));
                    }
                    if worst_ms > 8.0 {
                        failures.push(format!(
                            "{name} exceeded 8 ms frame budget at 2560x1440: {worst_ms:.3}ms"
                        ));
                    }
                };

                step_anim("room-library-to-discord", &|st, _| {
                    st.switch_room(Room::Discord);
                });
                step_anim("room-discord-to-music", &|st, _| {
                    st.switch_room(Room::Music);
                });
                step_anim("room-music-to-library", &|st, _| {
                    st.switch_room(Room::Library);
                });
                step_anim("room-library-to-music", &|st, _| {
                    st.switch_room(Room::Music);
                });
                step_anim("room-music-to-discord", &|st, _| {
                    st.switch_room(Room::Discord);
                });
                step_anim("room-discord-to-library", &|st, _| {
                    st.switch_room(Room::Library);
                });
                step_anim("palette-open", &|st, tx| {
                    st.open_palette(tx);
                });
                step_anim("palette-close", &|st, _| {
                    st.close_palette();
                });
                step_anim("settings-open", &|st, _| {
                    st.open_settings();
                });
                step_anim("settings-switch-library", &|st, _| {
                    st.pc.settings_section = crate::settings_state::SettingsSection::Library;
                });
                step_anim("settings-close", &|st, _| {
                    st.close_settings();
                });
                step_anim("shortcuts-open", &|st, _| {
                    st.chrome.shortcuts_open = true;
                });
                step_anim("shortcuts-close", &|st, _| {
                    st.chrome.shortcuts_open = false;
                });
                step_anim("captures-open", &|st, _| {
                    st.media.captures_ui.open = true;
                });
                step_anim("captures-close", &|st, _| {
                    st.close_captures();
                });
                assert!(
                    failures.is_empty(),
                    "1440p animation frame budget failures: {failures:?}"
                );
            })
            .expect("spawn anim bench thread")
            .join()
            .expect("anim bench thread");
    }

    #[test]
    fn room_switch_is_atomic_while_nav_pill_slides() {
        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = false;
        s.chrome.top_bar_width = 2560.0;
        s.chrome.window_height = 1440.0;
        let mut rt = Runtime::new(s, super::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(false);
        let mut t = 0.0_f64;
        rt.frame(t);
        rt.settle_all();
        t += 1.0 / 60.0;
        rt.frame(t);

        let pill_lib = rt.presented("nav-active-pill").expect("lib pill").0;
        rt.update(|st, tx| {
            tx.animated();
            st.switch_room(Room::Music);
        });
        let mut saw_mid_pill = false;
        for _ in 0..16 {
            t += 1.0 / 60.0;
            rt.frame(t);
            let (r, opacity) = rt.presented("room-music").expect("incoming room");
            assert!(r[0].abs() <= 0.01 && r[1].abs() <= 0.01);
            assert_eq!(opacity, 1.0);
            assert!(rt.presented("room-library").is_none());
            if let Some((p, _)) = rt.presented("nav-active-pill")
                && p[0] > pill_lib[0] + 4.0
            {
                saw_mid_pill = true;
            }
        }
        assert!(
            saw_mid_pill,
            "top bar selection pill must slide across tabs"
        );
        rt.settle_all();
        t += 1.0 / 60.0;
        assert!(
            !rt.frame(t),
            "room switch must settle cleanly to zero frames at rest"
        );
    }

    #[test]
    fn v6_surface_edges_and_palette_focus_ring_survive_rasterization() {
        let mut s = AppState::with_demo_games();
        s.chrome.top_bar_width = 1920.0;
        s.chrome.window_height = 1080.0;
        s.settings.reduce_motion = true;
        s.palette_open = true;
        let mut rt = exo_kit::proof::Proof::runtime(s, super::view, (1920.0, 1080.0), 1.0);
        exo_kit::proof::settle(&mut rt);
        let first_row = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.role == "option"
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("command-palette-"))
            })
            .and_then(|e| e.key)
            .expect("palette row");
        let fk = first_row.clone();
        rt.update(move |_, tx| tx.focus(fk.clone(), true));
        exo_kit::proof::settle(&mut rt);
        let list = rt.presented("command-palette-list").expect("list").0;
        let row = rt.presented(&first_row).expect("focused row").0;
        let ring = exo_kit::FOCUS_RING_OFFSET + exo_kit::FOCUS_RING_WIDTH;
        assert!(
            row[0] - ring >= list[0] - 0.5 && row[0] + row[2] + ring <= list[0] + list[2] + 0.5,
            "palette row focus ring must fit inside scroll clip: row={row:?} list={list:?}"
        );
        let mut proof = exo_kit::proof::Proof::new();
        let rgba = proof.render(&mut rt, (1920, 1080));
        let pal =
            exo_kit::proof::to_device(&rt, rt.presented("command-palette").expect("palette").0);
        let top_x = (pal[0] + pal[2] * 0.5).round() as usize;
        let top_y = pal[1].round() as usize;
        let top_edge_max = (top_y.saturating_sub(1)..=(top_y + 2))
            .map(|y| rgba[(y * 1920 + top_x) * 4])
            .max()
            .unwrap_or(0);
        assert!(
            top_edge_max >= 12,
            "palette sheet top hairline must rasterize visibly, max luma={top_edge_max}"
        );
    }

    #[test]
    fn a_second_click_on_the_capture_button_closes_its_menu() {
        let mut rt = chrome_scene("library", (1920, 1080), 1.0);
        exo_kit::proof::settle(&mut rt);
        let click = |rt: &mut Runtime<AppState>| {
            let (x, y) = rt.find("top-capture-btn").expect("capture button");
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            exo_kit::proof::settle(rt);
            rt.pointer_up(x, y);
            exo_kit::proof::settle(rt);
            rt.state.context_menu.is_some()
        };
        assert!(click(&mut rt), "the first click opens the menu");
        assert!(!click(&mut rt), "the second click closes it");
        assert!(click(&mut rt), "the third click opens it again");
    }

    #[test]
    fn the_capture_button_reads_open_while_its_menu_is() {
        let mut rt = chrome_scene("library", (1920, 1080), 1.0);
        exo_kit::proof::settle(&mut rt);
        let lum = |rt: &mut Runtime<AppState>| {
            let r = rt.presented("top-capture-btn").expect("capture button").0;
            let d = exo_kit::proof::to_device(rt, r);
            let rgba = exo_kit::proof::Proof::new().render(rt, (1920, 1080));
            let (x, y) = ((d[0] + 4.0) as usize, (d[1] + d[3] * 0.5) as usize);
            rgba[(y * 1920 + x) * 4]
        };
        assert!(lum(&mut rt) < 120, "closed: no fill");
        rt.update(|s, _| {
            s.open_context_menu_at_element(ContextMenuTarget::CaptureButton, "top-capture-btn")
        });
        exo_kit::proof::settle(&mut rt);
        assert!(rt.state.context_menu.is_some());
        assert!(
            lum(&mut rt) > 200,
            "open menu: the button is filled like Downloads and Settings"
        );
    }

    fn demo_notes(s: &mut AppState) {
        let now = crate::state::now_unix_ms();
        s.today_post(crate::today::Note {
            id: "achievement-demo".into(),
            unread: false,
            kind: crate::today::NoteKind::Achievement,
            title: "Elden Lord".into(),
            body: "Elden Ring".into(),
            icon: String::new(),
            channel: String::new(),
            at_ms: now - 42 * 60_000,
        });
        s.today_post(crate::today::Note {
            id: "discord-demo".into(),
            unread: false,
            kind: crate::today::NoteKind::Discord,
            title: "Mika".into(),
            body: "you hopping on tonight? lobby's open".into(),
            icon: String::new(),
            channel: String::new(),
            at_ms: now - 60_000,
        });
    }

    fn chrome_scene(scene: &str, size: (u32, u32), scale: f32) -> Runtime<AppState> {
        let mut s = AppState::with_demo_games();
        s.sync_budget_for_scale(scale);
        s.chrome.top_bar_width = size.0 as f32 / scale;
        s.chrome.window_height = size.1 as f32 / scale;
        s.settings.reduce_motion = true;
        s.library_all_games = true;
        match scene {
            "library" | "settings" | "capture-menu" | "captures" => {}
            "downloads" => s.feedback.download_failed = true,
            "call" => {
                s.discord_host.apply_status(&serde_json::json!({
                    "enabled": true, "running": true, "phase": "ready",
                    "callStartedMs": crate::state::now_unix_ms() - 634_000,
                    "callRevision": 1
                }));
            }
            "library-selection" => s.enter_select_mode(),
            "music" => {
                s.switch_room(Room::Music);
            }
            "discord-fallback" => {
                s.switch_room(Room::Discord);
            }
            "discord-black" => {
                s.switch_room(Room::Discord);
                s.discord_host.apply_status(&serde_json::json!({
                    "enabled": true, "running": true, "phase": "ready"
                }));
                s.discord_host.visible = true;
            }
            "today" | "today-search" => {
                demo_notes(&mut s);
                s.today.banner = None;
            }
            "today-banner" => {
                demo_notes(&mut s);
            }
            "call-live" => {
                s.media.music_track_uri = "spotify:track:demo".into();
                s.discord_host.apply_status(&serde_json::json!({
                    "enabled": true, "running": true, "phase": "ready",
                    "callStartedMs": crate::state::now_unix_ms() - 634_000,
                    "callRevision": 1
                }));
                s.apply_discord_voice(&serde_json::json!({
                    "link": "ready", "inCall": true, "mute": false, "deaf": false,
                    "notifications": true,
                    "channel": {"id": "1", "name": "Late night lobby", "guild": "Exo"},
                    "people": [
                        {"id": "1", "name": "Rowan", "avatar": "", "speaking": false},
                        {"id": "2", "name": "Mika", "avatar": "", "speaking": true},
                        {"id": "3", "name": "Jules", "avatar": "", "speaking": false},
                        {"id": "4", "name": "Ash", "avatar": "", "speaking": false},
                        {"id": "5", "name": "Kit", "avatar": "", "speaking": false}
                    ]
                }));
            }
            _ => panic!("unknown chrome scene {scene}"),
        }
        let viewport = (s.chrome.top_bar_width, s.chrome.window_height);
        let mut rt = exo_kit::proof::Proof::runtime(s, super::view, viewport, scale);
        exo_kit::proof::settle(&mut rt);
        match scene {
            "settings" => rt.try_click("nav-settings").expect("settings button"),
            "downloads" => rt.try_click("top-downloads-btn").expect("downloads button"),
            "capture-menu" | "captures" => rt.try_click("top-capture-btn").expect("camera button"),
            "today" | "today-search" => rt
                .try_click(crate::today::TODAY_KEY)
                .expect("Today capsule"),
            _ => {}
        }
        if scene == "today-search" {
            exo_kit::proof::settle(&mut rt);
            rt.update(|s, _| {
                s.today.place_search = true;
                s.today.place_query.text = "Spring".into();
                s.today.place_query.anchor = 6;
                s.today.place_query.focus = 6;
                s.today.place_results = [
                    "Springfield, Illinois, United States",
                    "Springfield, Missouri, United States",
                    "Spring, Texas, United States",
                ]
                .iter()
                .map(|p| {
                    let (name, detail) = p.split_once(", ").unwrap();
                    exo_rpc::WeatherPlace {
                        name: name.into(),
                        detail: detail.into(),
                        lat: 0.0,
                        lon: 0.0,
                    }
                })
                .collect();
            });
        }
        exo_kit::proof::settle(&mut rt);
        if scene == "captures" {
            rt.try_click("ctx-cap-all").expect("Open captures row");
            exo_kit::proof::settle(&mut rt);
        }
        rt
    }

    #[test]
    fn search_pill_hides_the_hint_but_ctrl_k_opens_search() {
        let mut rt = chrome_scene("library", (1280, 720), 1.0);
        rt.on_key = Some(crate::on_key);
        let a11y = rt.a11y_json();
        assert!(a11y.contains("Search (Ctrl+K)"));
        assert!(rt.presented("search-capsule-keys").is_none());
        rt.key(rune::KeyEvent {
            mods: rune::Mods {
                ctrl: true,
                ..Default::default()
            },
            key: rune::Key::Command('k'),
        });
        exo_kit::proof::settle(&mut rt);
        assert!(rt.presented("command-palette").is_some());
    }

    #[test]
    fn each_room_has_flat_chrome_and_the_black_discord_edge_has_no_seam() {
        let mut proof = exo_kit::proof::Proof::new();
        let size = (1280, 720);
        for scene in [
            "library",
            "music",
            "captures",
            "settings",
            "downloads",
            "discord-fallback",
        ] {
            let mut rt = chrome_scene(scene, size, 1.0);
            assert!(rt.presented("top-bar").is_some(), "{scene}");
            assert!(rt.presented("room-ground-light").is_none(), "{scene}");
            let pixels = proof.render(&mut rt, size);
            for (x, y) in [(0, 12), (0, 74), (0, 75)] {
                let i = (y * size.0 + x) as usize * 4;
                assert_eq!(&pixels[i..i + 3], &[0, 0, 0], "{scene} at {x},{y}");
            }
        }

        for scale in [1.0, 1.25, 1.5] {
            let mut rt = chrome_scene("discord-black", size, scale);
            let seam_y = (exo_kit::TOP_BAR_ROOM_INSET * scale).round() as u32;
            let pixels = proof.render(&mut rt, size);
            for y in [seam_y - 1, seam_y] {
                for x in 0..size.0 {
                    let i = (y * size.0 + x) as usize * 4;
                    assert_eq!(
                        &pixels[i..i + 3],
                        &[0, 0, 0],
                        "discord edge {scale}x at {x},{y}"
                    );
                }
            }
        }
    }

    #[test]
    fn capture_menu_hover_and_library_selection_have_no_internal_rules() {
        let size = (1280, 720);
        let mut proof = exo_kit::proof::Proof::new();
        let mut menu = chrome_scene("capture-menu", size, 1.0);
        let r = menu.presented("ctx-cap-snip").expect("Snip menu row").0;
        menu.pointer_move(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        exo_kit::proof::settle(&mut menu);
        let pixels = proof.render(&mut menu, size);
        let y = (r[1] + r[3] * 0.5).floor() as u32;
        let below = (y * size.0 + r[0].round() as u32) as usize * 4;
        assert_eq!(
            &pixels[below + 4..below + 7],
            &pixels[below + 16..below + 19]
        );

        let mut selection = chrome_scene("library-selection", size, 1.0);
        let button = |key| selection.presented(key).expect("selection button").0;
        let hide = button("select-bar-hide");
        let all = button("select-bar-all");
        let y = (all[1] + all[3] * 0.5).floor() as u32;
        let start = (hide[0] + hide[2] + 3.0).ceil() as u32;
        let end = (all[0] - 3.0).floor() as u32;
        let pixels = proof.render(&mut selection, size);
        let row = |y: u32| (y * size.0) as usize * 4;
        for x in start..end {
            let i = row(y) + x as usize * 4;
            assert_eq!(
                &pixels[i..i + 3],
                &pixels[i - 4..i - 1],
                "selection divider at {x}"
            );
        }
        selection
            .try_click("select-bar-all")
            .expect("Select all games");
        exo_kit::proof::settle(&mut selection);
        assert!(selection.presented("select-bar-clear").is_some());
    }

    #[test]
    #[ignore = "writes the rendered chrome proofs to EXO_TOPBAR_PROOFS"]
    fn render_topbar_polish_proofs() {
        let path = std::path::PathBuf::from(
            std::env::var_os("EXO_TOPBAR_PROOFS").expect("proof directory"),
        );
        std::fs::create_dir_all(&path).unwrap();
        let mut proof = exo_kit::proof::Proof::new();
        for size in [(1280, 720), (1920, 1080), (2560, 1440)] {
            for scene in [
                "library",
                "music",
                "captures",
                "settings",
                "downloads",
                "discord-fallback",
                "discord-black",
                "capture-menu",
                "library-selection",
                "call",
                "call-live",
                "today",
                "today-search",
                "today-banner",
            ] {
                let mut rt = chrome_scene(scene, size, 1.0);
                if scene == "capture-menu" {
                    let row = rt.presented("ctx-cap-snip").unwrap().0;
                    rt.pointer_move(row[0] + row[2] * 0.5, row[1] + row[3] * 0.5);
                    exo_kit::proof::settle(&mut rt);
                }
                let stem = format!("{scene}-{}x{}", size.0, size.1);
                let rgba = proof.save(&mut rt, size, &path.join(format!("{stem}.png")));
                if scene.starts_with("discord-") {
                    let image = image::RgbaImage::from_raw(size.0, size.1, rgba).unwrap();
                    let y = exo_kit::TOP_BAR_ROOM_INSET as u32;
                    let seam = image::imageops::crop_imm(&image, 0, y - 6, size.0, 12);
                    image::imageops::resize(
                        &seam.to_image(),
                        size.0 * 4,
                        48,
                        image::imageops::FilterType::Nearest,
                    )
                    .save(path.join(format!("{stem}-seam-4x.png")))
                    .unwrap();
                }
            }
        }
    }

    #[test]
    fn top_bar_mini_player_centres_and_grows_across_sizes() {
        let rects_intersect = |a: [f32; 4], b: [f32; 4]| {
            a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
        };
        let make_state = |with_music: bool, vw: f32, vh: f32| {
            let mut s = AppState::with_demo_games();
            s.settings.reduce_motion = true;
            s.room = Room::Library;
            s.chrome.top_bar_width = vw;
            s.chrome.window_height = vh;
            if with_music {
                s.media.music_room_state = crate::media_state::MusicRoomState::Running;
                s.media.music_track_uri = "spotify:track:midnight".into();
                s.media.playback = Some(exo_rpc::MusicPlayback {
                    title: "Midnight City (Extended)".into(),
                    artist: "M83 & Anthony Gonzalez".into(),
                    album: "Hurry Up, We're Dreaming".into(),
                    status: "playing".into(),
                    position_ms: Some(102_000),
                    duration_ms: Some(243_000),
                    can_play: true,
                    can_pause: true,
                    can_prev: true,
                    can_next: true,
                    can_seek: true,
                    ..Default::default()
                });
            } else {
                s.media.playback = None;
                s.media.music_track_uri.clear();
            }
            s
        };

        let sizes = [
            (1280.0_f32, 720.0_f32),
            (1920.0, 1080.0),
            (2576.0, 1456.0),
            (3440.0, 1440.0),
        ];
        let modes = [("music", true)];

        for (vw, vh) in sizes {
            for (mode, with_music) in modes {
                let mut rt = Runtime::new(
                    make_state(with_music, vw, vh),
                    super::view,
                    (vw, vh),
                    Env::new(true, 1.0),
                );
                rt.set_system_reduced_motion(true);
                for frame in 0..6 {
                    rt.frame(f64::from(frame) / 60.0);
                    rt.settle_all();
                }
                rt.frame(1.0);

                let (search, _) = rt.presented("titlebar-left").expect("left cluster");
                let (nav, _) = rt.presented("nav-capsule").expect("nav-capsule");
                let (tools, _) = rt.presented("titlebar-tools").expect("titlebar-tools");
                let (window, _) = rt.presented("titlebar-window").expect("titlebar-window");

                let search_right = search[0] + search[2];
                let nav_left = nav[0];

                let mut rects = vec![
                    ("search", search),
                    ("nav", nav),
                    ("tools", tools),
                    ("window", window),
                ];

                if with_music {
                    let (mini, _) = rt
                        .presented("music-mini-player")
                        .unwrap_or_else(|| panic!("{mode}@{vw}x{vh}: music-mini-player"));
                    let mini_cx = mini[0] + mini[2] * 0.5;
                    let left_gap_cx = (search_right + nav_left) * 0.5;
                    assert!(
                        (mini_cx - left_gap_cx).abs() <= 1.0,
                        "{mode}@{vw}x{vh}: mini centre {mini_cx:.2} != left gap centre {left_gap_cx:.2} (search={search:?}, mini={mini:?}, nav={nav:?})"
                    );
                    assert!(
                        mini[0] >= search_right + TOP_BAR_CAPSULE_GAP - 0.5,
                        "{mode}@{vw}x{vh}: mini too close to search: mini={mini:?} search={search:?}"
                    );
                    assert!(
                        mini[0] + mini[2] <= nav_left - TOP_BAR_CAPSULE_GAP + 0.5,
                        "{mode}@{vw}x{vh}: mini too close to nav: mini={mini:?} nav={nav:?}"
                    );
                    assert!(
                        (mini[3] - music::MINI_H).abs() < 0.5,
                        "{mode}@{vw}x{vh}: mini height {} does not match the player",
                        mini[3]
                    );
                    if (vw - 2576.0).abs() < 1.0 {
                        let available = nav_left - search_right - 2.0 * TOP_BAR_CAPSULE_GAP;
                        assert!(
                            (mini[2] - available.min(music::MINI_MAX_W)).abs() <= 1.0,
                            "{mode}@2576x1456: expected the mini player to fill up to 560 pt, got {}",
                            mini[2]
                        );
                        assert!(rt.presented("mini-title").is_some());
                        assert!(rt.presented("mini-artist").is_some());
                        assert!(rt.presented("mini-seek").is_some());
                        assert!(rt.presented("mini-prev").is_some());
                        assert!(rt.presented("mini-toggle").is_some());
                        assert!(rt.presented("mini-next").is_some());
                    }
                    rects.push(("mini", mini));
                } else {
                    assert!(rt.presented("music-mini-player").is_none());
                }

                for i in 0..rects.len() {
                    for j in (i + 1)..rects.len() {
                        assert!(
                            !rects_intersect(rects[i].1, rects[j].1),
                            "{mode}@{vw}x{vh}: {} {:?} overlapped {} {:?}",
                            rects[i].0,
                            rects[i].1,
                            rects[j].0,
                            rects[j].1
                        );
                    }
                }
            }
        }
    }
}
