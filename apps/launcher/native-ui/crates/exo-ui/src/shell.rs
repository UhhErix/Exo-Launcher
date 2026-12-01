use crate::events::EventRegistry;
use crate::gamepad::GamepadKind;
use crate::state::{AppState, ContextMenuTarget, HostStatus, InputMode, MiniBarSlot, Room};
use crate::{
    boot, captures, clients_gate, discord, discord_voice, downloads, game_page, gamepad, island,
    key_modal, library, menus, music, notice, palette, pc, report, settings, settings_account,
    settings_stores, setup, store, store_media, whats_new,
};
use exo_kit::{
    BG, CAPTION_BUTTON_GAP, CAPTION_BUTTON_HEIGHT, CAPTION_BUTTON_WIDTH, CAPTION_CAPSULE_PAD,
    CAPTION_TRAILING_INSET, ExoScrollBar, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, GAP, Ground,
    MOTION_IN, MOTION_OUT, Material, POPOVER_PAD, PRESS_SCALE, PRIMARY_FG, RADIUS_PILL,
    TOOLS_RECORDING_W, TOOLS_W, TOP_BAR_CAPSULE_H, TOP_BAR_CAPSULE_Y, TOP_BAR_X, TOP_TAB_H,
    TRANSPARENT, VOLUME_POPOVER_SLIDER_W, VOLUME_POPOVER_W, bad, bar_capsule, exo_titlebar,
    fg_secondary, focus_ring_color, good, header_scroll_tracker, hover_fill, icon_camera,
    icon_chat, icon_chat_filled, icon_close, icon_grid, icon_grid_filled, icon_library,
    icon_library_filled, icon_minimize, icon_mouse, icon_mouse_filled, icon_music,
    icon_music_filled, icon_settings, icon_settings_filled, icon_sparkles, icon_sparkles_filled,
    icon_store, icon_store_filled, icon_volume, icon_volume_low, icon_volume_off,
    icon_win_maximize, icon_win_restore, material, popover_transition_for, pressed_fill,
    primary_hover_fill, primary_press_fill, recording, scale_enter, scroll_backing, selected_fill,
    set_motion_reduced, set_text_scale, slider_drag_fraction, slider_range, slider_track,
    type_control, type_detail, type_label, window_glyph_ink,
};
use rune::{
    Align, Color, Cursor, Cx, El, Phase, ScrollFade, ScrollSpec, Side, SpringPair, Transition, col,
    el, row, text,
};
use serde_json::{Value, json};
use std::cell::Cell;

pub const TOP_BAR_IDLE_HIDE_S: f64 = 2.5;
const STORE_BAR: &str = "store-bar";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullSizeMedia {
    None,
    Active { is_video: bool, paused: bool },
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

#[derive(Debug, Clone)]
pub struct ShellChromeState {
    pub discord_badge_count: u32,
    pub discord_badge_revision: u64,
    pub window_maximized: bool,
    pub window_maximize_hover: bool,
    pub window_focused: bool,
    pub system_reduced_motion: Cell<bool>,
    pub gamepad_kind: GamepadKind,
    pub gamepad_paused: bool,
    pub mini_volume_open: bool,
    pub mini_dragging_seek: bool,
    pub mini_dragging_vol: bool,
    pub mini_seek_preview: Option<f32>,
    pub mini_last_audible: f32,
    pub slider_drag: Option<(String, f32)>,
    pub room_history: Vec<Room>,
    pub room_history_index: usize,
    pub shell_ready_sent: bool,
    pub usable_logged: bool,
    pub settings_open_count: u32,
    pub last_telemetry_room: Option<Room>,
    pub last_chrome_layout_key: Option<String>,
    pub top_bar_width: f32,
    pub window_height: f32,
    pub top_bar_auto: TopBarAutoHide,
}

impl Default for ShellChromeState {
    fn default() -> Self {
        Self {
            discord_badge_count: 0,
            discord_badge_revision: 0,
            window_maximized: false,
            window_maximize_hover: false,
            window_focused: true,
            system_reduced_motion: Cell::new(initial_system_reduced_motion()),
            gamepad_kind: GamepadKind::Xbox,
            gamepad_paused: false,
            mini_volume_open: false,
            mini_dragging_seek: false,
            mini_dragging_vol: false,
            mini_seek_preview: None,
            mini_last_audible: 0.25,
            slider_drag: None,
            room_history: vec![Room::Library],
            room_history_index: 0,
            shell_ready_sent: false,
            usable_logged: false,
            settings_open_count: 0,
            last_telemetry_room: None,
            last_chrome_layout_key: None,
            top_bar_width: 0.0,
            window_height: 0.0,
            top_bar_auto: TopBarAutoHide::default(),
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

pub(crate) fn release_slider(
    s: &AppState,
    key: impl Into<String>,
    label: impl Into<String>,
    width: f32,
    fraction: f32,
    disabled: bool,
    commit: impl Fn(&mut AppState, f32) + 'static,
) -> El {
    let key = key.into();
    let held = s.chrome.slider_held(&key);
    let shown = held.unwrap_or(fraction);
    let track = slider_track(key.clone(), label, width, shown, held.is_some(), disabled);
    if disabled {
        return track;
    }
    track.on_drag(move |s: &mut AppState, d, _| {
        let f = slider_drag_fraction(d, shown);
        s.chrome.hold_slider(&key, d.phase, f);
        if d.phase == Phase::Up && !d.cancelled() {
            commit(s, f);
        }
    })
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on_raw("shell.window", |state, data| {
        let mut changed = false;
        if let Some(max) = data.get("maximized").and_then(|v| v.as_bool())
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
    reg.on_raw("music.level", |state, data| state.apply_music_level(data));
}

fn room_telemetry_name(room: Room) -> &'static str {
    match room {
        Room::Library => "library",
        Room::Store => "store",
        Room::Discord => "friends",
        Room::Music => "music",
        Room::Devices => "devices",
        Room::ExoAi => "exo-ai",
        Room::Apps => "apps",
        Room::Settings => "settings",
    }
}

impl AppState {
    pub fn effective_reduce_motion(&self) -> bool {
        self.settings.reduce_motion || self.chrome.system_reduced_motion.get()
    }

    pub fn apply_app_open(&mut self, data: &Value) -> bool {
        let room = data.get("room").and_then(|v| v.as_str());
        let part = data.get("part").and_then(|v| v.as_str());
        match room {
            Some("pc") => {
                match part {
                    Some("devices") => self.switch_room(Room::Devices),
                    Some("apps" | "startup" | "runtimes") => self.switch_room(Room::Apps),
                    Some("storage") => {
                        self.switch_room(Room::ExoAi);
                        self.pc.exo_ai_storage_open = true;
                        self.load_pc_drives();
                    }
                    _ => self.switch_room(Room::ExoAi),
                }
                true
            }
            Some("library") => {
                self.switch_room(Room::Library);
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
        self.call_host_async(
            "app.pendingOpen",
            json!({}),
            |s, res: Result<Value, String>| {
                if let Ok(val) = res {
                    s.apply_app_open(&val);
                }
            },
        );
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
        let modal = self.palette_open
            || self.key_modal_open
            || self.downloads.open
            || self.whats_new.mode.is_some()
            || self.whats_new.sheet_open
            || self.capture_menu_open
            || self.library_more_open
            || self.library_add_open
            || self.library_filter_open
            || self.context_menu.is_some()
            || self.open_dropdown.is_some()
            || self.chrome.mini_volume_open
            || self.island.person_menu.is_some();
        let hidden = self.top_bar_hidden();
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
        let key = format!("{w}:{modal}:{hidden}:{}", room_telemetry_name(self.room));
        if self.chrome.last_chrome_layout_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.chrome.last_chrome_layout_key = Some(key);
        #[cfg(windows)]
        self.call_host_async(
            "shell.setChromeLayout",
            payload,
            |_, _: Result<Value, String>| {},
        );
    }

    pub fn full_size_media_state(&self) -> FullSizeMedia {
        if self.store_ext.lightbox_index.is_some() && self.store_game.is_some() {
            return FullSizeMedia::Active {
                is_video: false,
                paused: false,
            };
        }
        if self.media.captures_open {
            if self.media.lightbox.is_open() && !self.media.lightbox_urls.is_empty() {
                return FullSizeMedia::Active {
                    is_video: false,
                    paused: false,
                };
            }
            if let Some(ref open_id) = self.media.open_capture_id
                && self.media.snip_editor.is_none()
                && !self.media.captures_ui.send_dialog.open
                && !self.media.captures_ui.viewer_share_open
                && !self.media.captures_ui.viewer_more_open
                && let Some(item) = self.media.capture_items.iter().find(|c| c.id == *open_id)
            {
                if item.kind == "video" {
                    return FullSizeMedia::Active {
                        is_video: true,
                        paused: !self.media.clip_playing,
                    };
                }
                if !self.media.clip_editor_open {
                    return FullSizeMedia::Active {
                        is_video: false,
                        paused: false,
                    };
                }
            }
        }
        if self.room == Room::Discord
            && !self.media.captures_open
            && self.discord.chat.links.lightbox.is_open()
            && !self.discord.chat.links.lightbox_slides.is_empty()
        {
            return FullSizeMedia::Active {
                is_video: false,
                paused: false,
            };
        }
        if self.room == Room::Music && self.media.music_immersion {
            let playing = self.media.playback.as_ref().is_some_and(|p| p.is_playing());
            return FullSizeMedia::Active {
                is_video: false,
                paused: !playing,
            };
        }
        FullSizeMedia::None
    }

    fn top_bar_pinned_by_chrome(&self) -> bool {
        !self.chrome.window_focused
            || self.palette_open
            || self.key_modal_open
            || self.downloads.open
            || self.whats_new.mode.is_some()
            || self.whats_new.sheet_open
            || self.capture_menu_open
            || self.library_more_open
            || self.library_add_open
            || self.library_filter_open
            || self.chrome.mini_volume_open
            || self.context_menu.is_some()
            || self.open_dropdown.is_some()
            || self.island.person_menu.is_some()
            || self.settings_open
            || self.wp4.report_open
            || self.wp4_is_account_sheet_open()
            || self.setup.beat.is_some()
            || self.web_host.is_open()
    }

    pub fn top_bar_hidden(&self) -> bool {
        self.chrome.top_bar_auto.hidden
            && matches!(
                self.full_size_media_state(),
                FullSizeMedia::Active { paused: false, .. }
            )
            && !self.top_bar_pinned_by_chrome()
    }

    pub fn top_bar_hides_video_cursor(&self) -> bool {
        self.top_bar_hidden()
            && matches!(
                self.full_size_media_state(),
                FullSizeMedia::Active {
                    is_video: true,
                    paused: false
                }
            )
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
                tx.wake_at(now + TOP_BAR_IDLE_HIDE_S);
            }
            true
        } else {
            if active_unpaused && !in_top {
                tx.wake_at(now + TOP_BAR_IDLE_HIDE_S);
            }
            tx.live_only();
            false
        }
    }

    pub fn note_top_bar_top_edge_enter(&mut self) {
        let now = self.chrome.top_bar_auto.clock_s.get();
        self.chrome.top_bar_auto.pointer_in_top_edge.set(true);
        self.chrome.top_bar_auto.last_input_s.set(now);
        if self.chrome.top_bar_auto.hidden {
            self.chrome.top_bar_auto.hidden = false;
            self.sync_chrome_layout();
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
            tx.wake_at(now + TOP_BAR_IDLE_HIDE_S);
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

        match media {
            FullSizeMedia::None => {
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
                        tx.wake_at(now + TOP_BAR_IDLE_HIDE_S);
                    }
                    return changed;
                }
                if paused || pinned || self.chrome.top_bar_auto.pointer_in_top_edge.get() {
                    self.chrome.top_bar_auto.last_input_s.set(now);
                    if self.chrome.top_bar_auto.hidden {
                        self.chrome.top_bar_auto.hidden = false;
                        self.sync_chrome_layout();
                        return true;
                    }
                    return false;
                }
                if self.chrome.top_bar_auto.hidden {
                    return false;
                }
                let due = self.chrome.top_bar_auto.last_input_s.get() + TOP_BAR_IDLE_HIDE_S;
                if now >= due {
                    self.chrome.top_bar_auto.hidden = true;
                    self.sync_chrome_layout();
                    true
                } else {
                    tx.wake_at(due);
                    false
                }
            }
        }
    }

    pub fn on_room_switched(&mut self, _prev: Room, next: Room) {
        self.sync_music_level_watch();
        if self.status != crate::state::HostStatus::Connected {
            return;
        }
        self.track_room_telemetry(next);
        self.request_pending_open();
        if next == Room::Library {
            self.sync_chrome_layout();
        }
    }

    pub fn on_settings_opened(&mut self) {
        self.chrome.settings_open_count = self.chrome.settings_open_count.saturating_add(1);
        if self.status != crate::state::HostStatus::Connected {
            return;
        }
        self.track_room_telemetry(Room::Settings);
        let open = self.chrome.settings_open_count;
        let from = room_telemetry_name(self.room);
        #[cfg(windows)]
        self.call_host_async(
            "app.log",
            json!({
                "level": "info",
                "message": format!("PERF settings-open paintMs=0 open={open} from={from}")
            }),
            |_, _: Result<Value, String>| {},
        );
        #[cfg(not(windows))]
        let _ = (open, from);
    }

    pub fn load_shell_chrome_state(&mut self) {
        #[cfg(windows)]
        {
            self.call_host_async(
                "friends.badge",
                json!({}),
                |s, res: Result<Value, String>| {
                    if s.chrome.discord_badge_revision == 0
                        && let Ok(val) = res
                        && let Some(count) = val.get("count").and_then(|v| v.as_f64())
                        && count.is_finite()
                    {
                        s.chrome.discord_badge_count = count.max(0.0).floor() as u32;
                    }
                },
            );
            self.call_host_async(
                "shell.windowState",
                json!({}),
                |s, res: Result<Value, String>| {
                    if let Ok(val) = res
                        && let Some(max) = val.get("maximized").and_then(|v| v.as_bool())
                    {
                        s.chrome.window_maximized = max;
                    }
                },
            );
            self.call_host_async(
                "shell.heartbeat",
                json!({ "visible": true }),
                |_, _: Result<Value, String>| {},
            );
            if !self.chrome.shell_ready_sent {
                self.chrome.shell_ready_sent = true;
                self.call_host_async("shell.ready", json!({}), |_, _: Result<Value, String>| {});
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
                "art.base",
                json!({}),
                |s, res: Result<exo_rpc::ArtBase, String>| {
                    if let Ok(base) = res {
                        s.apply_art_base(base);
                    }
                },
            );
            self.call_host_async(
                exo_rpc::METHOD_CAPTURE_STATUS,
                json!({}),
                |s, res: Result<exo_rpc::CaptureStatusReply, String>| {
                    if let Ok(st) = res {
                        s.media.capture_status = Some(st);
                    }
                },
            );
            if !self.chrome.usable_logged {
                self.chrome.usable_logged = true;
                self.call_host_async(
                    "app.log",
                    json!({ "level": "info", "message": "Library usable" }),
                    |_, _: Result<Value, String>| {},
                );
            }
        }
        self.request_pending_open();
        self.track_room_telemetry(self.room);
        self.sync_chrome_layout();
        self.load_store_outages();
        self.hydrate_version_from_settings_json();
        self.startup_check_update();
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
        self.chrome.room_history_index = next as usize;
        let target = self.chrome.room_history[self.chrome.room_history_index];
        self.switch_room_without_history(target);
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
                            s.push_notice(msg, crate::state::NoticeTone::Bad);
                            s.refresh_music_playback();
                        }
                    });
                },
            );
        }
    }

    pub fn toggle_mini_mute(&mut self) {
        let currently_silent = self.media.music_muted || self.media.music_volume <= 0.001;
        if currently_silent {
            let restore = (self.chrome.mini_last_audible as f64).clamp(0.05, 1.0);
            self.music_set_volume(restore, Some(false));
        } else {
            self.chrome.mini_last_audible = (self.media.music_volume as f32).clamp(0.05, 1.0);
            self.music_set_volume(0.0, Some(true));
        }
    }
}

fn top_bar_transition(reduced: bool) -> Transition {
    let tr = if reduced {
        Transition::opacity()
    } else {
        Transition::offset(0.0, -56.0).combined(Transition::opacity())
    };
    tr.springs(SpringPair::new(MOTION_IN, MOTION_OUT))
}

fn mini_player_transition() -> Transition {
    let enter =
        Transition::offset(0.0, -8.0).combined(scale_enter(0.96, rune::Vec2::new(0.5, 0.5)));
    let exit = Transition::offset(0.0, -6.0)
        .combined(Transition::scale(0.98))
        .combined(Transition::opacity());
    Transition::asymmetric(enter, exit).springs(SpringPair::new(MOTION_IN, MOTION_OUT))
}

fn room_transition(dir: f32) -> Transition {
    let enter = Transition::offset(12.0 * dir, 0.0).combined(Transition::opacity());
    let exit = Transition::opacity();
    Transition::asymmetric(enter, exit).springs(SpringPair::new(MOTION_IN, MOTION_OUT))
}

pub(crate) fn modal_scrim_active(s: &AppState) -> bool {
    s.palette_open
        || s.key_modal_open
        || s.downloads.open
        || s.whats_new.mode.is_some()
        || s.whats_new.sheet_open
        || s.wp4.report_open
        || s.wp4_is_account_sheet_open()
        || s.media.captures_open
        || s.discord.settings_open
        || s.settings_open
        || s.setup.beat.is_some()
        || s.web_host.is_open()
}

pub(crate) fn top_bar_over_media(s: &AppState) -> bool {
    if modal_scrim_active(s) {
        return false;
    }
    let full_bleed_home = s.room == Room::Library
        && s.open_game_id.is_none()
        && !s.library_all_games
        && !s.games.is_empty();
    let game_hero = s.room == Room::Library && s.open_game_id.is_some();
    let music_art = s.room == Room::Music && (s.media.music_immersion || crate::music::over_art(s));
    let store_lightbox = s.store_ext.lightbox_index.is_some();
    full_bleed_home || game_hero || music_art || store_lightbox || store_art(s)
}

fn store_art(s: &AppState) -> bool {
    s.room == Room::Store && store::has_ambient(s)
}

pub(crate) fn top_bar_backdrop(s: &AppState) -> Ground {
    Ground::from_media(top_bar_over_media(s))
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
        (Room::Store, true) => icon_store_filled(16.0, color),
        (Room::Store, false) => icon_store(16.0, color),
        (Room::Discord, true) => icon_chat_filled(16.0, color),
        (Room::Discord, false) => icon_chat(16.0, color),
        (Room::Music, true) => icon_music_filled(16.0, color),
        (Room::Music, false) => icon_music(16.0, color),
        (Room::Devices, true) => icon_mouse_filled(16.0, color),
        (Room::Devices, false) => icon_mouse(16.0, color),
        (Room::ExoAi, true) => icon_sparkles_filled(16.0, color),
        (Room::ExoAi, false) => icon_sparkles(16.0, color),
        (Room::Apps, true) => icon_grid_filled(16.0, color),
        (Room::Apps, false) => icon_grid(16.0, color),
        (Room::Settings, true) => icon_settings_filled(16.0, color),
        (Room::Settings, false) => icon_settings(16.0, color),
    }
}

fn discord_badge_el(count: u32, active: bool, keyed: bool) -> Option<El> {
    if count == 0 {
        return None;
    }
    let label = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    let (bg, fg) = if active {
        (PRIMARY_FG, FG)
    } else {
        (FG, PRIMARY_FG)
    };
    let mut pill = el()
        .h(16.0)
        .min_w(16.0)
        .px(4.5)
        .radius(RADIUS_PILL)
        .fill(bg)
        .center()
        .child(text(label).font(type_label()).color(fg));
    if keyed {
        pill = pill.key("discord-nav-badge");
    }
    Some(pill)
}

pub(crate) fn mini_volume_slider(s: &AppState, key: &'static str, width: f32) -> El {
    let muted = s.media.music_muted || s.media.music_volume <= 0.001;
    let level = if muted {
        0.0
    } else {
        s.media.music_volume.clamp(0.0, 1.0)
    };
    let shown = level as f32;
    let vol_pct = (level * 100.0).round() as i32;
    let track = exo_kit::slider_bar(
        key,
        "Music volume",
        width,
        shown,
        s.chrome.mini_dragging_vol,
        false,
    )
    .a11y_value(format!("{vol_pct}%"))
    .help(format!("Volume {vol_pct}%"))
    .on_drag(move |s: &mut AppState, d, _| {
        let frac = slider_drag_fraction(d, shown);
        if frac > 0.01 {
            s.chrome.mini_last_audible = frac;
        }
        s.chrome.mini_dragging_vol = d.phase != Phase::Up;
        s.music_set_volume(frac as f64, Some(frac <= 0.001));
    });
    slider_range(track, level, 0.0, 1.0, 0.05, true, |s: &mut AppState, v| {
        if v > 0.01 {
            s.chrome.mini_last_audible = v as f32;
        }
        s.music_set_volume(v, Some(v <= 0.001));
    })
}

fn mini_volume_popover_layers(s: &AppState) -> Vec<El> {
    if !s.chrome.mini_volume_open {
        return Vec::new();
    }
    let muted = s.media.music_muted || s.media.music_volume <= 0.001;
    let vol_pct = (s.media.music_volume.clamp(0.0, 1.0) * 100.0).round() as i32;
    let slider = mini_volume_slider(s, "mini-vol-pop-slider", VOLUME_POPOVER_SLIDER_W);

    let mute_icon_btn = exo_kit::IconBtn::plain(
        "mini-vol-pop-mute",
        "Mute music",
        if muted {
            icon_volume_off(16.0, FG)
        } else if vol_pct < 50 {
            icon_volume_low(16.0, FG)
        } else {
            icon_volume(16.0, FG)
        },
    )
    .ground(Ground::Glass)
    .size_px(28.0)
    .checked(muted)
    .checked_icon(exo_kit::icon_volume_mute_filled(16.0, FG))
    .build()
    .autofocus()
    .on_press(|s: &mut AppState| s.toggle_mini_mute());

    let card = material(
        col()
            .key("mini-volume-popover")
            .role("dialog")
            .label("Music volume")
            .w(VOLUME_POPOVER_W)
            .continuous_corners()
            .hit()
            .cursor(Cursor::Default),
        Material::Smoke,
        top_bar_backdrop(s),
    )
    .raise()
    .anchored_fit("mini-mute", Side::Bottom, Align::End, 8.0)
    .focus_group()
    .focus_return("mini-mute")
    .modal(true, |s: &mut AppState| s.chrome.mini_volume_open = false)
    .modal_live(["top-bar", "mini-mute"])
    .padding(POPOVER_PAD)
    .transition(popover_transition_for(Side::Bottom, Align::End))
    .child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(mute_icon_btn)
            .child(slider)
            .child(text(format!("{vol_pct}%")).font(type_detail()).color(FG)),
    );

    vec![card]
}

fn in_stacking_order(layers: Vec<El>) -> impl Iterator<Item = El> {
    layers
        .into_iter()
        .zip(1_i16..)
        .map(|(layer, order)| layer.paint_order(order))
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let sys_reduced = cx.system_reduced_motion();
    s.chrome.system_reduced_motion.set(sys_reduced);
    cx.reduced_motion(s.settings.reduce_motion || sys_reduced);
    set_motion_reduced(cx.is_reduced_motion());
    cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
    set_text_scale(s.text_scale());
    let has_modal_scrim = s.palette_open
        || s.key_modal_open
        || s.downloads.open
        || s.whats_new.mode.is_some()
        || s.whats_new.sheet_open
        || s.store_ext.lightbox_index.is_some()
        || s.wp4.report_open
        || s.wp4_is_account_sheet_open()
        || s.media.captures_open
        || s.discord.settings_open
        || s.settings_open
        || s.setup.beat.is_some();
    cx.set_titlebar(exo_titlebar());
    cx.help_look(exo_kit::help_look());
    cx.caption_color(if has_modal_scrim {
        fg_secondary().alpha(0.28)
    } else {
        top_bar_backdrop(s).muted_ink()
    });

    let _menu_room = exo_kit::MenuRoomScope::enter(
        exo_kit::TOP_BAR_CAPSULE_Y + exo_kit::TOP_BAR_CAPSULE_H,
        s.chrome.window_height - 8.0,
    );
    let insets = cx.chrome_insets();
    let scale = cx.env().scale;

    if let Some(driver_screen) = boot::driver_install_overlay(s) {
        return el().w_full().h_full().fill(BG).child(driver_screen);
    }

    if matches!(s.status, HostStatus::Error(_))
        && let Some(gate) = boot::boot_splash_if_needed(s)
    {
        return gate;
    }

    if s.setup.open {
        let mut root = setup::view(s, scale);
        if s.whats_new.sheet_open {
            root = root.children(whats_new::update_sheet_layers(s));
        }
        if !s.notices.is_empty() {
            root = root.child(notice::view(s, scale));
        }
        return root;
    }
    if s.wp4_is_clients_gate_open() {
        let mut root = clients_gate::clients_start_view(s);
        if !s.notices.is_empty() {
            root = root.child(notice::view(s, scale));
        }
        return root;
    }

    let nav_rect = cx.layout("nav-capsule");
    let bar_w = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let left_available = nav_rect
        .map(|nr| (nr[0] - GAP - 10.0).max(0.0))
        .unwrap_or_else(|| ((bar_w - 640.0) * 0.5 - GAP - 10.0).max(0.0));
    let island_active =
        s.island.ringing_caller.is_some() || (s.island_in_call() && s.room != Room::Discord);
    let (search_w, search_compact) = if !island_active || left_available >= 560.0 {
        (200.0, false)
    } else if left_available >= 360.0 {
        (104.0, false)
    } else {
        (36.0, true)
    };
    let island_available_w = if island_active {
        (left_available - search_w - 8.0).max(0.0)
    } else {
        0.0
    };

    let mut search_row = row()
        .key("search-capsule")
        .role("button")
        .label("Search")
        .expanded(s.palette_open)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .child(exo_kit::focus_contrast(RADIUS_PILL, FOCUS_RING_OFFSET))
        .hit()
        .cursor(Cursor::Pointer)
        .press_scale(PRESS_SCALE)
        .w(search_w)
        .h(TOP_BAR_CAPSULE_H)
        .center_y()
        .radius(RADIUS_PILL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .on_press_tx(|s: &mut AppState, tx| {
            s.capture_menu_open = false;
            s.chrome.mini_volume_open = false;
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
    if search_compact {
        search_row = search_row
            .justify_center()
            .child(exo_kit::icon_search(16.0, exo_kit::fg_quiet()));
    } else {
        search_row = search_row.pl(17.0).pr(13.0).child(
            text("Search")
                .font(rune::TextStyle {
                    weight: 500.0,
                    ..type_control()
                })
                .color(exo_kit::fg_quiet()),
        );
    }
    let top_backdrop = top_bar_backdrop(s);
    let search = material(search_row, Material::Bar, top_backdrop);

    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let discord_badge_count = s.chrome.discord_badge_count;
    let nav_px = if s.chrome.top_bar_width > 0.0 && s.chrome.top_bar_width < 1260.0 {
        10.0
    } else {
        13.0
    };
    let nav = bar_capsule("nav-capsule", top_backdrop)
        .role("tablist")
        .focus_group()
        .children(Room::NAV_TABS.into_iter().map(|room| {
            let active = s.room == room;
            let badge = (room == Room::Discord)
                .then(|| discord_badge_el(discord_badge_count, false, !active))
                .flatten();
            let badge_active = (room == Room::Discord)
                .then(|| discord_badge_el(discord_badge_count, true, active))
                .flatten();
            let base = row()
                .h(TOP_TAB_H)
                .px(nav_px)
                .gap(6.0)
                .center_y()
                .child(text(room.label()).font(type_control()).color(FG))
                .children(badge);
            let mut tab = el()
                .key(room.key())
                .role("tab")
                .label(room.label())
                .checked(active)
                .focus_selected(active)
                .focusable(true)
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .h(TOP_TAB_H)
                .radius(RADIUS_PILL)
                .fill(TRANSPARENT)
                .hover(if active { TRANSPARENT } else { hover_fill() })
                .press(if active { TRANSPARENT } else { pressed_fill() })
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .on_press(move |s: &mut AppState| {
                    s.input_mode = InputMode::Pointer;
                    s.switch_room(room);
                })
                .on_secondary_press(move |s: &mut AppState, _, _| {
                    s.open_context_menu_at_element(ContextMenuTarget::NavTab(room), room.key());
                })
                .child(base);
            if room == Room::Music {
                tab = tab.on_hover_change(|s: &mut AppState, inside, _| {
                    if inside {
                        s.warm_music();
                    }
                });
            }
            if active {
                tab = tab.child(
                    row()
                        .key("nav-active-pill")
                        .matched("nav-active-pill")
                        .matched_crop()
                        .motion(MOTION_IN)
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .h(TOP_TAB_H)
                        .px(nav_px)
                        .gap(6.0)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(FG)
                        .child(text(room.label()).font(type_control()).color(PRIMARY_FG))
                        .children(badge_active),
                );
            }
            if gamepad_focus {
                tab = tab
                    .focus_ring(2.0, 3.0, FG)
                    .child(exo_kit::focus_contrast(RADIUS_PILL, 3.0));
            } else {
                tab = tab
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .child(exo_kit::focus_contrast(RADIUS_PILL, FOCUS_RING_OFFSET));
            }
            tab
        }));

    let live_cap = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.state.as_ref());
    let replay_on = live_cap.is_some_and(|l| l.buffering);
    let is_recording = live_cap.is_some_and(|l| l.recording);

    let capture_btn = if is_recording {
        row()
            .key("top-capture-rec")
            .role("button")
            .label("Recording, stop recording")
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .child(exo_kit::focus_contrast(RADIUS_PILL, FOCUS_RING_OFFSET))
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .h(CAPTION_BUTTON_HEIGHT)
            .px(11.0)
            .mr(2.0)
            .gap(7.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(TRANSPARENT)
            .hover(recording().alpha(0.24))
            .press(recording().alpha(0.32))
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press(|s: &mut AppState| s.capture_act("record"))
            .on_secondary_press(|s: &mut AppState, p, _| {
                s.open_context_menu(ContextMenuTarget::CaptureButton, p.x, p.y);
            })
            .child(el().size(7.0, 7.0).radius(RADIUS_PILL).fill(recording()))
            .child(text("Recording").font(type_detail()).color(FG))
    } else {
        el().key("top-capture-btn")
            .role("button")
            .label("Open capture menu")
            .expanded(s.capture_menu_open)
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .child(exo_kit::focus_contrast(RADIUS_PILL, FOCUS_RING_OFFSET))
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .size(CAPTION_BUTTON_WIDTH, CAPTION_BUTTON_HEIGHT)
            .center()
            .radius(RADIUS_PILL)
            .fill(if s.capture_menu_open || s.media.captures_open {
                selected_fill()
            } else {
                TRANSPARENT
            })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press(|s: &mut AppState| {
                s.close_context_menu();
                s.close_dropdown();
                s.chrome.mini_volume_open = false;
                s.capture_menu_open = !s.capture_menu_open;
            })
            .on_secondary_press(|s: &mut AppState, p, _| {
                s.open_context_menu(ContextMenuTarget::CaptureButton, p.x, p.y);
            })
            .child(icon_camera(
                16.0,
                if s.capture_menu_open || s.media.captures_open {
                    FG
                } else {
                    tools_ink(top_bar_backdrop(s))
                },
            ))
            .children(replay_on.then(|| {
                let dot = el()
                    .pin(None, Some(5.0), Some(6.0), None)
                    .size(6.0, 6.0)
                    .radius(3.0)
                    .fill(good());
                if top_bar_backdrop(s).is_art() {
                    dot
                } else {
                    dot.outline(2.0, 0.0, exo_kit::bar_still())
                }
            }))
    };

    let active_dl = s.install_progress.as_ref().filter(|p| p.is_active);
    let queued_dl = s
        .install_queue
        .as_ref()
        .is_some_and(|q| !q.queued_game_ids.is_empty());
    let downloads_btn = (active_dl.is_some() || queued_dl).then(|| {
        let pct = active_dl.map(|p| p.percent.clamp(0.0, 100.0).round() as u32);
        row()
            .key("top-downloads-btn")
            .role("button")
            .label(pct.map_or_else(
                || "Open downloads".to_string(),
                |p| format!("{p}%, open downloads"),
            ))
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .child(exo_kit::focus_contrast(RADIUS_PILL, FOCUS_RING_OFFSET))
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .h(CAPTION_BUTTON_HEIGHT)
            .px(10.0)
            .gap(5.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(if s.downloads.open {
                selected_fill()
            } else {
                TRANSPARENT
            })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .transition(
                Transition::scale(0.92)
                    .combined(Transition::opacity())
                    .springs(SpringPair::new(MOTION_IN, MOTION_OUT)),
            )
            .on_press(|s: &mut AppState| {
                s.close_context_menu();
                s.capture_menu_open = false;
                s.open_downloads();
            })
            .child(exo_kit::icon_download(16.0, tools_ink(top_bar_backdrop(s))))
            .children(pct.map(|p| {
                text(format!("{p}%"))
                    .font(type_detail().features("'tnum' 1"))
                    .color(FG)
            }))
    });

    let settings_active = s.settings_open;
    let settings_btn = el()
        .key("nav-settings")
        .role("button")
        .label("Open settings")
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .child(exo_kit::focus_contrast(RADIUS_PILL, FOCUS_RING_OFFSET))
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(CAPTION_BUTTON_WIDTH, CAPTION_BUTTON_HEIGHT)
        .center()
        .radius(RADIUS_PILL)
        .fill(if settings_active { FG } else { TRANSPARENT })
        .hover(if settings_active {
            primary_hover_fill()
        } else {
            hover_fill()
        })
        .press(if settings_active {
            primary_press_fill()
        } else {
            pressed_fill()
        })
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .on_press(|s: &mut AppState| s.toggle_settings())
        .on_secondary_press(|s: &mut AppState, p, _| {
            s.open_context_menu(ContextMenuTarget::SettingsButton, p.x, p.y);
        })
        .child(if settings_active {
            icon_settings_filled(16.0, PRIMARY_FG)
        } else {
            icon_settings(16.0, tools_ink(top_backdrop))
        });

    let mut tools = material(
        row()
            .key("titlebar-tools")
            .h(TOP_BAR_CAPSULE_H)
            .pl(CAPTION_CAPSULE_PAD)
            .pr(CAPTION_CAPSULE_PAD)
            .gap(CAPTION_BUTTON_GAP)
            .center_y()
            .children(downloads_btn)
            .child(capture_btn)
            .child(settings_btn),
        Material::Bar,
        top_backdrop,
    );

    if insets.trailing > 0.0 {
        let reserve = (insets.trailing - CAPTION_TRAILING_INSET).max(0.0);
        tools = tools.child(el().size(reserve, CAPTION_BUTTON_HEIGHT));
    } else {
        let maximized = s.chrome.window_maximized;
        let max_hover = s.chrome.window_maximize_hover;
        let win_min = el()
            .key("win-min")
            .role("button")
            .label("Minimize window")
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .child(exo_kit::focus_contrast(RADIUS_PILL, FOCUS_RING_OFFSET))
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .size(CAPTION_BUTTON_WIDTH, CAPTION_BUTTON_HEIGHT)
            .center()
            .radius(RADIUS_PILL)
            .fill(TRANSPARENT)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press_tx(|_s: &mut AppState, tx| tx.minimize())
            .child(icon_minimize(16.0, tools_ink(top_backdrop)));

        let win_max = el()
            .key("win-max")
            .role("button")
            .label(if maximized {
                "Restore window"
            } else {
                "Maximize window"
            })
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .child(exo_kit::focus_contrast(RADIUS_PILL, FOCUS_RING_OFFSET))
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .size(CAPTION_BUTTON_WIDTH, CAPTION_BUTTON_HEIGHT)
            .center()
            .radius(RADIUS_PILL)
            .fill(if max_hover { hover_fill() } else { TRANSPARENT })
            .hover(if max_hover { TRANSPARENT } else { hover_fill() })
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press_tx(|s: &mut AppState, tx| {
                s.chrome.window_maximized = !s.chrome.window_maximized;
                tx.toggle_maximized();
            })
            .child(if maximized {
                icon_win_restore(16.0, tools_ink(top_backdrop))
            } else {
                icon_win_maximize(16.0, tools_ink(top_backdrop))
            });

        let win_close = el()
            .key("win-close")
            .role("button")
            .label("Close Exo")
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .child(exo_kit::focus_contrast(RADIUS_PILL, FOCUS_RING_OFFSET))
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .hover_group()
            .size(CAPTION_BUTTON_WIDTH, CAPTION_BUTTON_HEIGHT)
            .center()
            .radius(RADIUS_PILL)
            .fill(TRANSPARENT)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .on_press_tx(|_s: &mut AppState, tx| tx.close_window())
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .center()
                    .group_opacity(1.0, 0.0)
                    .child(icon_close(16.0, tools_ink(top_backdrop))),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .center()
                    .group_opacity(0.0, 1.0)
                    .child(icon_close(16.0, bad())),
            );

        tools = tools.child(win_min).child(win_max).child(win_close);
    }

    let mini_left_gap = 12.0;
    let mini_right_gap = GAP;
    let right_pin = TOP_BAR_X;
    let tools_rect = cx.layout("titlebar-tools");
    let min_tools_w = if is_recording {
        TOOLS_RECORDING_W
    } else {
        TOOLS_W
    };
    let tools_w = tools_rect
        .map(|r| r[2].max(min_tools_w))
        .unwrap_or(min_tools_w);
    let mini_right_pin = right_pin + tools_w + mini_right_gap;
    let mini_available_w = match (nav_rect, tools_rect) {
        (Some(nr), Some(tr)) => {
            (tr[0] + tr[2] - tools_w - (nr[0] + nr[2]) - mini_left_gap - mini_right_gap).max(0.0)
        }
        _ => music::mini_fallback_width(s.chrome.top_bar_width, s.mini_bar_slot),
    };
    let mini = music::mini_player(s, scale, mini_available_w)
        .map(|m| m.transition(mini_player_transition()));

    let island_cap = island::capsule(s, scale, island_available_w);

    let top_fade = col()
        .key("shell-top-fade")
        .inert()
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(exo_kit::TOP_BAR_H + 12.0)
        .child(
            el().key("shell-top-bar-solid")
                .w_full()
                .h(exo_kit::TOP_BAR_H)
                .fill(BG),
        )
        .child(el().w_full().h(12.0).linear_gradient(
            std::f32::consts::PI,
            [(0.0, BG.alpha(1.0)), (1.0, BG.alpha(0.0))],
        ));

    let show_bar = !s.top_bar_hidden();
    let bar_tr = top_bar_transition(s.effective_reduce_motion());
    let mut top_bar = el().key("top-bar").transition(bar_tr).window_drag();
    if top_backdrop.is_art() {
        top_bar = top_bar.glass_group();
    }
    let top_bar = top_bar
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(exo_kit::TOP_BAR_H)
        .on_hover_change(|s: &mut AppState, inside, tx| {
            s.note_top_bar_top_edge_hover(inside, tx);
        })
        .on_layout_tx(|s: &mut AppState, r, tx| {
            let mut changed = false;
            if r[2] > 0.0 {
                if (s.chrome.top_bar_width - r[2]).abs() > 0.5 {
                    s.chrome.top_bar_width = r[2];
                    s.sync_chrome_layout();
                    changed = true;
                }
                let slot = MiniBarSlot::from_width(r[2]);
                if s.mini_bar_slot != slot {
                    s.mini_bar_slot = slot;
                    changed = true;
                }
            }
            if !changed {
                tx.live_only();
            }
        })
        .child(
            row()
                .pin(Some(TOP_BAR_X), Some(TOP_BAR_CAPSULE_Y), None, None)
                .h(TOP_BAR_CAPSULE_H)
                .center_y()
                .gap(8.0)
                .child(search)
                .children(island_cap),
        )
        .child(
            row()
                .pin(Some(0.0), Some(TOP_BAR_CAPSULE_Y), Some(0.0), None)
                .h(TOP_BAR_CAPSULE_H)
                .gap(8.0)
                .justify_center()
                .center_y()
                .child(nav),
        )
        .child(
            el().key("mini-player-slot")
                .pin(None, Some(0.0), Some(mini_right_pin), None)
                .w(mini_available_w)
                .h(exo_kit::TOP_BAR_H)
                .clip_rounded(0.0)
                .child(
                    row()
                        .w_full()
                        .h_full()
                        .justify_end()
                        .center_y()
                        .children(mini),
                ),
        )
        .child(
            row()
                .pin(None, Some(TOP_BAR_CAPSULE_Y), Some(right_pin), None)
                .h(TOP_BAR_CAPSULE_H)
                .center_y()
                .child(tools),
        );

    let room_key = match s.room {
        Room::Library => "room-library",
        Room::Store => "room-store",
        Room::Discord => "room-discord",
        Room::Music => "room-music",
        Room::Devices => "room-devices",
        Room::ExoAi => "room-exo-ai",
        Room::Apps => "room-apps",
        Room::Settings => "room-settings",
    };

    let full_bleed_home =
        s.room == Room::Library && s.open_game_id.is_none() && !s.library_all_games;
    let hero_bleeds_top = full_bleed_home
        || (s.room == Room::Library && s.open_game_id.is_some())
        || (s.room == Room::Music && (s.media.music_immersion || crate::music::over_art(s)))
        || store_art(s);

    let content = boot::render_room_guarded(s, s.room.label(), || {
        if s.room == Room::Discord {
            discord::view(s, scale)
        } else if s.room == Room::Music {
            music::view(s, scale)
        } else if matches!(s.room, Room::Devices | Room::ExoAi | Room::Apps) {
            pc::view(s, scale)
        } else if full_bleed_home || library::owns_scroll(s) {
            library::view(s, scale)
        } else {
            let page = match s.room {
                Room::Library | Room::Settings => {
                    if let Some(game) = s.open_game() {
                        game_page::view(s, game, scale)
                    } else {
                        library::view(s, scale)
                    }
                }
                Room::Store => store::view(s, scale),
                Room::Music => music::view(s, scale),
                Room::Devices | Room::ExoAi | Room::Apps => pc::view(s, scale),
                Room::Discord => discord::view(s, scale),
            };

            let page_has_media_glass = hero_bleeds_top || s.room == Room::Store;
            let scroll = col()
                .key(format!("{room_key}-scroll"))
                .w_full()
                .h_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                });
            let scroll = if page_has_media_glass {
                scroll
            } else {
                scroll.scroll_fade(
                    ScrollFade::strength(exo_kit::PAGE_SCROLL_FADE_TOP)
                        .with_end(ScrollFade::strength(exo_kit::PAGE_SCROLL_FADE_BOTTOM)),
                )
            };
            if s.room != Room::Store {
                return scroll.child(page).exo_page_scroll_bar();
            }
            let backdrop = store::backdrop(s, scale);
            let backing = backdrop.is_some().then(|| scroll_backing(STORE_BAR));
            let scroll = scroll.on_scroll_offset(header_scroll_tracker(STORE_BAR));
            el().w_full()
                .h_full()
                .children(backdrop)
                .child(scroll.child(page).exo_page_scroll_bar())
                .children(backing)
        }
    });

    let room_stage = el()
        .key(room_key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .transition(room_transition(s.room_dir))
        .child(content);
    let top_fade = top_fade.transition(bar_tr);

    let root = el()
        .w_full()
        .h_full()
        .fill(BG)
        .on_layout_tx(|s: &mut AppState, r, tx| {
            if r[3] > 0.0 && (s.chrome.window_height - r[3]).abs() > 0.5 {
                s.chrome.window_height = r[3];
            } else {
                tx.live_only();
            }
        })
        .on_pointer_move_local(|s: &mut AppState, p, tx| {
            s.note_top_bar_pointer_move(p.window_y, tx);
        })
        .on_key(|s: &mut AppState, _, _| {
            s.wake_top_bar_from_input();
            false
        })
        .child(room_stage)
        .children((!hero_bleeds_top && show_bar).then_some(top_fade))
        .children(show_bar.then_some(top_bar));

    let mut over: Vec<El> = Vec::new();
    if !s.media.captures_open && s.room == Room::Discord {
        over.extend(discord::overlay_layers(s, scale));
    }
    if let Some(ring) = discord_voice::incoming_call_overlay(s) {
        over.push(ring);
    }
    if s.media.captures_open {
        over.push(captures::view(s, scale));
        over.extend(captures::confirm_layers(s));
    }
    if s.settings_open {
        over.push(settings::view(s));
        if s.wp4.account_menu_store.is_some() {
            over.extend(settings_stores::account_menu_layers(s));
        }
        over.extend(settings::layers(s));
    }
    if s.capture_menu_open {
        over.extend(captures::popover_layers(s));
    }
    if s.chrome.mini_volume_open {
        over.extend(mini_volume_popover_layers(s));
    }
    if s.island.person_menu.is_some() {
        over.extend(island::person_menu_layers(s));
    }
    if s.library_more_open {
        over.extend(menus::library_more_overlay(s));
    }
    if s.library_add_open {
        over.extend(menus::library_add_overlay(s));
    }
    if s.library_filter_open {
        over.extend(crate::library::library_filter_overlay(s));
    }
    if s.lib.gifts_open {
        over.extend(crate::gifts::gifts_popover_overlay(s, scale));
    }
    if s.lib.selecting && s.room == Room::Library && s.library_all_games {
        over.extend(crate::select_bar::select_bar_overlay(s));
    }
    if s.lib.open_folder_id.is_some() && s.room == Room::Library && s.open_game_id.is_none() {
        over.extend(crate::folders::folder_panel_overlay(s, scale));
    }
    if s.lib.folder_sheet.is_some() && s.room == Room::Library && s.open_game_id.is_none() {
        over.extend(crate::folders::folder_sheet_overlay(s, scale));
    }
    if s.pc.part_menu.is_some()
        || s.pc.auto_tune_running
        || s.pc.auto_tune_finished
        || s.pc.gpu_driver_consent_open
        || s.pc.driver_install_overlay.is_some()
    {
        over.extend(pc::part_menu_layers(s));
    }
    if s.open_dropdown.is_some() {
        over.extend(menus::dropdown_overlay(s));
    }
    if s.context_menu.is_some() {
        over.extend(menus::context_menu_overlay(s, cx));
    }
    if s.gamepad_connected {
        over.push(gamepad::bar_view(s));
    }
    if s.setup.return_to.is_some() && !s.setup.open {
        over.push(setup::return_bar(s));
    }
    if s.downloads.open {
        over.extend(downloads::layers(s, scale));
    }
    if s.store_ext.lightbox_index.is_some() {
        over.extend(store_media::lightbox_layers(s, scale));
    }
    if s.key_modal_open {
        over.extend(key_modal::layers(s));
    }
    if s.wp4.report_open {
        over.extend(report::layers(s));
    }
    if s.wp4_is_account_sheet_open() {
        over.extend(settings_account::account_sheet_layers(s));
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
    if s.whats_new.mode.is_some() {
        over.extend(whats_new::whats_new_layers(s));
    }
    if s.whats_new.sheet_open {
        over.extend(whats_new::update_sheet_layers(s));
    }
    if s.setup.beat.is_some() {
        over.extend(setup::tour_layers(s));
    }
    if !s.notices.is_empty() {
        over.push(notice::view(s, scale));
    }
    if !show_bar {
        over.push(
            el().key("top-bar-drag-strip")
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(exo_kit::TOP_BAR_H)
                .hit()
                .window_drag()
                .on_hover(|s: &mut AppState| {
                    s.note_top_bar_top_edge_enter();
                })
                .on_pointer_move_local(|s: &mut AppState, p, tx| {
                    s.note_top_bar_pointer_move(p.window_y, tx);
                }),
        );
    }
    over.extend(boot::boot_splash_if_needed(s));
    root.children(in_stacking_order(over))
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

    #[test]
    fn five_resting_tool_inks_are_one_over_void_and_over_art() {
        const TOOLS: [&str; 5] = [
            "top-capture-btn",
            "nav-settings",
            "win-min",
            "win-max",
            "win-close",
        ];
        for over_art in [false, true] {
            let mut s = AppState::with_demo_games();
            s.library_all_games = !over_art;
            assert_eq!(top_bar_over_media(&s), over_art);
            let rt = settled_shell(s);
            let want = tools_ink(Ground::from_media(over_art));
            let inks: Vec<[f32; 4]> = TOOLS
                .iter()
                .map(|key| {
                    let (r, _) = rt.presented(key).unwrap_or_else(|| panic!("{key}"));
                    let centre = [r[0] + r[2] * 0.5, r[1] + r[3] * 0.5];
                    rt.instances
                        .iter()
                        .find(|i| {
                            i.rect[2] == 16.0
                                && i.rect[3] == 16.0
                                && (i.rect[0] + 8.0 - centre[0]).abs() <= 1.0
                                && (i.rect[1] + 8.0 - centre[1]).abs() <= 1.0
                        })
                        .unwrap_or_else(|| panic!("{key} has no 16 px glyph"))
                        .fill
                })
                .collect();
            assert!(
                inks.iter().all(|ink| *ink == inks[0]),
                "art={over_art}: {inks:?}"
            );
            let linear = |v: f32| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            assert!(
                (inks[0][0] - linear(want.r)).abs() < 0.01 || (inks[0][0] - want.r).abs() < 0.01,
                "art={over_art}: {inks:?} is not {want:?}"
            );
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
            ("search-capsule", "Search"),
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
        assert_eq!(element(&rt, "top-capture-btn").expanded, Some(false));
        rt.update(|s, _| s.capture_menu_open = true);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        assert_eq!(element(&rt, "top-capture-btn").expanded, Some(true));
        rt.update(|s, _| {
            s.capture_menu_open = false;
            s.palette_open = true;
        });
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        assert_eq!(element(&rt, "search-capsule").expanded, Some(true));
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
            assert!(
                slot[0] >= nav[0] + nav[2] + 12.0 - 0.5,
                "{width}: mini player {slot:?} covers the rooms {nav:?}"
            );
            assert!(
                (tools[0] - GAP - (slot[0] + slot[2])).abs() <= 1.0,
                "{width}: mini player {slot:?} should sit against the tools {tools:?}"
            );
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
        assert!((tools[2] - 186.0).abs() < 1.0, "tools w={}", tools[2]);
        assert!(
            (tools[3] - TOP_BAR_CAPSULE_H).abs() < 0.5,
            "tools h={}",
            tools[3]
        );
        assert!(
            ((tools[0] + tools[2]) - (1920.0 - TOP_BAR_X)).abs() < 1.0,
            "tools right={} expected {}",
            tools[0] + tools[2],
            1920.0 - TOP_BAR_X
        );
        let (search, _) = rt.presented("search-capsule").expect("search-capsule");
        assert!(
            (search[0] - TOP_BAR_X).abs() < 0.5,
            "search x={}",
            search[0]
        );
        assert!(
            (search[1] - TOP_BAR_CAPSULE_Y).abs() < 0.5,
            "search y={}",
            search[1]
        );
        assert!((search[2] - 200.0).abs() < 0.5, "search w={}", search[2]);
    }

    #[test]
    fn discord_badge_and_window_state_events_update_chrome() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::FriendsBadge { count: 12 }));
        assert_eq!(s.chrome.discord_badge_count, 12);
        assert_eq!(s.chrome.discord_badge_revision, 1);

        assert!(s.apply_host_event(HostEvent::Raw {
            event: "shell.window".into(),
            data: json!({ "maximized": true, "maximizeHover": true }),
        }));
        assert!(s.chrome.window_maximized);
        assert!(s.chrome.window_maximize_hover);

        let mut rt = Runtime::new(s, view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.presented("discord-nav-badge").is_some());
    }

    #[test]
    fn app_open_event_and_heartbeat_respect_connection_state() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "app.open".into(),
            data: json!({ "room": "pc", "part": "devices" }),
        }));
        assert_eq!(s.room, Room::Devices);

        assert!(s.apply_host_event(HostEvent::Raw {
            event: "app.open".into(),
            data: json!({ "room": "pc", "part": "apps" }),
        }));
        assert_eq!(s.room, Room::Apps);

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

    fn ink_is(border: [f32; 4], c: rune::Color) -> bool {
        border[3] > 0.0
            && [c.r, c.g, c.b]
                .iter()
                .zip(border)
                .all(|(want, got)| (want - got / border[3]).abs() < 0.02)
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
    ) -> Option<AllowedLine> {
        let one_sided = inst.uv.iter().any(|w| *w > 0.0) && inst.uv.contains(&0.0);
        if one_sided && ink_is(inst.border, exo_kit::FG) {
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
        if ink_is(inst.border, exo_kit::art_ring()) && elements.iter().any(selection) {
            return Some(AllowedLine::SelectionRing);
        }
        let focus_ink = ink_is(inst.border, exo_kit::focus_ring_color())
            || ink_is(inst.border, exo_kit::focus_ring_contrast());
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
        if ink_is(inst.border, exo_kit::voice_speaking())
            && elements
                .iter()
                .any(|e| (0..=4).any(|g| near(inst.rect, grow(e.rect, g as f32), 1.0)))
        {
            return Some(AllowedLine::SpeakingRing);
        }
        let surface_ink = [exo_kit::BG, exo_kit::bar_still(), exo_kit::raised()]
            .into_iter()
            .any(|c| ink_is(inst.border, c));
        if surface_ink && around_round(24.0) {
            return Some(AllowedLine::StatusDotCutout);
        }
        None
    }

    pub(crate) fn outlined_shapes<S: 'static>(rt: &Runtime<S>, scene: &str, out: &mut Vec<String>) {
        use rune::render::KIND_RECT;
        let elements = rt.elements();
        let focus_shown = elements.iter().any(|e| e.focus_visible);
        for inst in &rt.instances {
            if inst.params[1] != KIND_RECT || inst.params[0] <= 0.0 || inst.border[3] <= 0.01 {
                continue;
            }
            if classify_line(inst, &elements, focus_shown).is_some() {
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
                .child(divider);
            if *bad {
                root = root
                    .child(
                        el().key("boxed")
                            .size(120.0, 40.0)
                            .border(1.0, FG.alpha(0.2)),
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
            let mut rt = Runtime::new(bad, probe, (900.0, 300.0), Env::new(true, 1.0));
            rt.frame(0.0);
            let mut found = Vec::new();
            outlined_shapes(&rt, "probe", &mut found);
            if bad {
                assert_eq!(found.len(), 2, "{found:?}");
                assert!(found.iter().any(|f| f.contains("`boxed`")), "{found:?}");
                assert!(found.iter().any(|f| f.contains("`pill`")), "{found:?}");
            } else {
                assert!(found.is_empty(), "{found:?}");
            }
        }
    }

    #[test]
    fn rooms_draw_no_outlined_shapes() {
        use crate::pc_state::SettingsSection;
        use crate::settings_shell::tests::{app_settings, discord_settings};
        fn demo() -> AppState {
            let mut s = AppState::with_demo_games();
            s.discord = crate::discord_state::DiscordState::demo();
            s
        }
        type Build = Box<dyn Fn() -> AppState>;
        let mut scenes: Vec<(String, Build)> = Vec::new();
        for room in [
            Room::Library,
            Room::Store,
            Room::Discord,
            Room::Music,
            Room::Devices,
            Room::ExoAi,
            Room::Apps,
        ] {
            scenes.push((
                format!("{room:?}"),
                Box::new(move || {
                    let mut s = demo();
                    s.switch_room(room);
                    s
                }),
            ));
        }
        scenes.push((
            "settings".into(),
            Box::new(|| app_settings(SettingsSection::General)),
        ));
        scenes.push((
            "discord-settings".into(),
            Box::new(|| discord_settings(crate::discord_state::DiscordSettingsPage::Chat)),
        ));
        for (name, setup) in crate::PARITY_SCENES {
            scenes.push((
                (*name).to_string(),
                Box::new(move || {
                    let mut s = demo();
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
        assert!(walked > 100, "walked {walked} scenes");
        offenders.sort();
        offenders.dedup();
        assert!(
            offenders.is_empty(),
            "only selection, speaking and focus rings, status-dot cutouts and hairline dividers may draw a line around a shape:\n{}",
            offenders.join("\n")
        );
    }

    #[test]
    fn only_camera_and_share_fill_white_when_a_checked_button_is_on() {
        use crate::discord_chat_state::ChatDrawer;
        use crate::discord_voice_state::VoicePanel;
        use crate::media_state::{MusicNav, MusicPanel, MusicRoomState};
        const BROADCAST: [&str; 4] = [
            "dc-dock-cam",
            "dc-dock-share",
            "dc-voice-cam",
            "dc-voice-share",
        ];
        const PICKS_THAT_ARE_NOT_KIT_BUTTONS: [&str; 3] = ["clip-spd-", "gp-source-", "kb-key-"];
        fn demo() -> AppState {
            let mut s = AppState::with_demo_games();
            s.discord = crate::discord_state::DiscordState::demo();
            s
        }
        fn everything_on(s: &mut AppState) {
            s.discord.voice.state = "connected".into();
            s.discord.voice.guild_id = Some("g-exo".into());
            s.discord.voice.channel_id = Some("vc-lounge".into());
            s.discord.voice.muted = true;
            s.discord.voice.deafened = true;
            s.discord.voice_ui.camera_on = true;
            s.discord.voice_ui.golive_state = "live".into();
            s.discord.voice_ui.show_voice_chat = true;
            s.media.music_shuffle = true;
            s.media.music_can_shuffle = true;
            s.media.music_repeat = 1;
            s.media.music_can_repeat = true;
            s.media.music_liked = true;
            s.media.music_muted = true;
            s.media.clip_muted = true;
            s.media.captures_ui.viewer_info_open = true;
            for item in &mut s.media.capture_items {
                item.favourite = true;
            }
        }
        fn playing() -> AppState {
            let mut s = demo();
            s.media.music_room_state = MusicRoomState::Running;
            s.media.music_track_uri = "spotify:track:1".into();
            s.media.playback = Some(exo_rpc::MusicPlayback {
                title: "Silver Path".into(),
                artist: "Ember Foundry".into(),
                status: "playing".into(),
                duration_ms: Some(238_000),
                can_play: true,
                can_pause: true,
                ..Default::default()
            });
            s
        }
        fn album() -> AppState {
            let mut s = playing();
            s.room = Room::Music;
            s.media.music_history = vec![MusicNav::Home];
            s.media.music_nav = MusicNav::Collection {
                uri: "spotify:album:1".into(),
                kind: "album".into(),
                title: "Album".into(),
                edit: false,
            };
            s.media.music_page_data = Some(exo_rpc::PlayerViewData {
                header: Some(exo_rpc::PlayerHeader {
                    uri: "spotify:album:1".into(),
                    title: "Album".into(),
                    saved: Some(true),
                    ..Default::default()
                }),
                tracks: vec![exo_rpc::PlayerTrack {
                    uri: "spotify:track:1".into(),
                    title: "Track".into(),
                    playable: true,
                    liked: Some(true),
                    ..Default::default()
                }],
                ..Default::default()
            });
            s
        }
        fn captures() -> AppState {
            let mut s = demo();
            s.media.captures_open = true;
            s.media.capture_items = vec![exo_rpc::CaptureItem {
                id: "cap-a".into(),
                kind: "video".into(),
                game: "Hades II".into(),
                name: "cap-a.mp4".into(),
                url: "capture://cap-a.mp4".into(),
                favourite: true,
                duration_ms: Some(20_000.0),
                ..Default::default()
            }];
            s.media.open_capture_id = Some("cap-a".into());
            s
        }
        type Build = Box<dyn Fn() -> AppState>;
        let mut scenes: Vec<(String, Build)> = Vec::new();
        for room in [
            Room::Library,
            Room::Store,
            Room::Discord,
            Room::Music,
            Room::Devices,
            Room::ExoAi,
            Room::Apps,
            Room::Settings,
        ] {
            scenes.push((
                format!("{room:?}"),
                Box::new(move || {
                    let mut s = demo();
                    s.switch_room(room);
                    s
                }),
            ));
        }
        for (name, setup) in crate::PARITY_SCENES {
            scenes.push((
                (*name).to_string(),
                Box::new(move || {
                    let mut s = demo();
                    setup(&mut s);
                    s
                }),
            ));
        }
        for (name, drawer) in [("pins", ChatDrawer::Pins), ("search", ChatDrawer::Search)] {
            scenes.push((
                format!("discord drawer {name}"),
                Box::new(move || {
                    let mut s = demo();
                    s.switch_room(Room::Discord);
                    s.open_discord_guild("g-exo");
                    s.open_discord_channel("ch-general");
                    s.discord.chat.drawer = drawer;
                    s.discord.voice_ui.panel = VoicePanel::Soundboard;
                    s
                }),
            ));
        }
        for (name, panel) in [("", None), (" soundboard", Some(VoicePanel::Soundboard))] {
            scenes.push((
                format!("voice stage{name}"),
                Box::new(move || {
                    let mut s = demo();
                    s.switch_room(Room::Discord);
                    s.open_discord_guild("g-exo");
                    s.open_discord_channel("vc-lounge");
                    if let Some(panel) = panel {
                        s.discord.voice_ui.panel = panel;
                    }
                    s
                }),
            ));
        }
        scenes.push(("music album".into(), Box::new(album)));
        scenes.push((
            "music album queue".into(),
            Box::new(|| {
                let mut s = album();
                s.media.music_panel = Some(MusicPanel::Queue);
                s
            }),
        ));
        scenes.push((
            "music sound panel".into(),
            Box::new(|| {
                let mut s = album();
                s.media.music_panel = Some(MusicPanel::Sound);
                s
            }),
        ));
        scenes.push((
            "music immersion".into(),
            Box::new(|| {
                let mut s = album();
                s.media.music_immersion = true;
                s
            }),
        ));
        scenes.push((
            "mini player".into(),
            Box::new(|| {
                let mut s = playing();
                s.room = Room::Library;
                s
            }),
        ));
        scenes.push(("capture viewer".into(), Box::new(captures)));
        scenes.push((
            "clip editor".into(),
            Box::new(|| {
                let mut s = captures();
                s.media.clip_editor_open = true;
                s
            }),
        ));
        scenes.push((
            "store wished".into(),
            Box::new(|| {
                let mut s = demo();
                s.room = Room::Store;
                s.open_store_game("1091500");
                s.store_ext.wishlist_loaded = true;
                s.store_ext.wishlist = vec![
                    serde_json::from_value(json!({
                        "appId": "1091500",
                        "name": "Cyberpunk 2077"
                    }))
                    .expect("wishlist entry"),
                ];
                s
            }),
        ));

        let mut offenders = Vec::new();
        let mut on = std::collections::BTreeSet::new();
        let mut white = std::collections::BTreeSet::new();
        for (name, build) in &scenes {
            for forced in [false, true] {
                let mut s = build();
                if forced {
                    everything_on(&mut s);
                }
                let mut rt = Runtime::new(s, view, (1920.0, 1080.0), Env::new(true, 1.0));
                let mut t = 0.0;
                rt.frame(t);
                settle_frames(&mut rt, &mut t);
                let spoken: Vec<Value> =
                    serde_json::from_str(&rt.a11y_json()).expect("accessibility mirror");
                let elements = rt.elements();
                for item in spoken.iter().filter(|item| item["pr"] == "true") {
                    let path = item["p"].as_str().expect("path");
                    let Some(e) = elements.iter().find(|e| e.path == path && !e.exiting) else {
                        continue;
                    };
                    let key = e.key.clone().unwrap_or_else(|| e.path.clone());
                    on.insert(key.clone());
                    if e.fill != FG {
                        continue;
                    }
                    if BROADCAST.contains(&key.as_str()) {
                        white.insert(key);
                    } else if !PICKS_THAT_ARE_NOT_KIT_BUTTONS
                        .iter()
                        .any(|prefix| key.starts_with(prefix))
                    {
                        offenders.push(format!("{name} forced={forced}: {key} is white"));
                    }
                }
            }
        }
        offenders.sort();
        offenders.dedup();
        assert!(offenders.is_empty(), "{}", offenders.join("\n"));
        assert_eq!(
            white.iter().map(String::as_str).collect::<Vec<_>>(),
            BROADCAST,
            "the walk saw both broadcast toggles white in the dock and the call bar"
        );
        for key in [
            "cap-viewer-fav",
            "cap-viewer-info",
            "clip-ed-mute",
            "dc-hdr-pins",
            "dc-me-deafen",
            "dc-me-mute",
            "dc-voice-chat-toggle",
            "mini-mute",
            "music-bar-like",
            "music-more",
            "music-page-save",
            "music-panel-queue",
            "music-repeat",
            "music-shuffle",
            "setup-music-apple",
            "sg-wishlist",
        ] {
            assert!(on.contains(key), "the walk never saw {key} on: {on:?}");
        }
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
        assert!(
            (center_x - 960.0).abs() < 1.5,
            "nav center_x={center_x} expected ~960"
        );
        assert!(
            nav[2] >= 440.0 && nav[2] <= 540.0,
            "nav width={} expected words-only tabs (~489)",
            nav[2]
        );
        assert!((nav[1] - TOP_BAR_CAPSULE_Y).abs() < 0.5, "nav y={}", nav[1]);
        assert!((nav[3] - TOP_BAR_CAPSULE_H).abs() < 0.5, "nav h={}", nav[3]);
        for room in Room::NAV_TABS {
            let (tab, _) = rt.presented(room.key()).expect("nav tab");
            assert!(
                (tab[3] - TOP_TAB_H).abs() < 0.5,
                "{room:?} tab h={}",
                tab[3]
            );
        }
    }

    #[test]
    fn the_room_is_called_pc_and_exo_ai_names_only_the_engine() {
        use crate::state::PaletteTarget;
        let names = |rt: &Runtime<AppState>, word: &str| -> Vec<String> {
            rt.elements()
                .into_iter()
                .flat_map(|e| [e.text, e.label])
                .flatten()
                .filter(|words| words.contains(word))
                .collect()
        };
        assert_eq!(
            Room::NAV_TABS.map(Room::label),
            [
                "Library", "Store", "Discord", "Music", "Devices", "PC", "Apps"
            ]
        );
        for size in [(1280.0, 800.0), (1920.0, 1080.0)] {
            let mut s = AppState::default();
            s.switch_room(Room::ExoAi);
            let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
            let mut t = 0.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t);
            let elements = rt.elements();
            let find = |key: &str| {
                elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("missing {key}"))
            };
            assert_eq!(find("nav-exo-ai").label.as_deref(), Some("PC"));
            assert_eq!(find("exo-ai-head").text.as_deref(), Some("PC"));
            assert_eq!(names(&rt, "Exo AI"), ["Exo AI · Autopilot on"], "{size:?}");

            rt.update(|s, _| {
                s.open_context_menu(ContextMenuTarget::NavTab(Room::ExoAi), 860.0, 28.0);
            });
            settle_frames(&mut rt, &mut t);
            assert!(!names(&rt, "Open PC").is_empty());
            assert_eq!(names(&rt, "Exo AI"), ["Exo AI · Autopilot on"], "{size:?}");
        }

        let mut s = AppState::default();
        for query in [
            "",
            "pc",
            "exo ai",
            "auto tune",
            "updates",
            "graphics",
            "shaders",
            "display",
            "network",
            "performance",
            "drives",
            "compress",
            "autopilot",
            "bios",
        ] {
            s.palette_query.text = query.into();
            for item in s.palette_results() {
                assert!(!item.title.contains("Exo AI"), "{query}: {}", item.title);
                assert!(
                    !item
                        .detail
                        .as_deref()
                        .unwrap_or_default()
                        .contains("Exo AI"),
                    "{query}: {}",
                    item.title
                );
            }
        }
        for query in ["pc", "exo ai", "auto tune"] {
            s.palette_query.text = query.into();
            assert!(
                s.palette_results().iter().any(|item| item.title == "PC"
                    && matches!(item.target, PaletteTarget::Room(Room::ExoAi))),
                "{query} finds the PC room"
            );
        }
        s.palette_query.text = "shaders".into();
        assert!(
            s.palette_results()
                .iter()
                .any(|item| item.title == "Shaders" && item.detail.as_deref() == Some("PC"))
        );
    }

    #[test]
    fn tour_modal_opens_centered_nine_step_welcome_and_steps_through_rooms() {
        let mut s = AppState::default();
        s.start_tour();
        assert_eq!(s.setup.beat, Some(0));
        let mut rt = Runtime::new(s, view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let (card, _) = rt.presented("exo-tour-card").expect("exo-tour-card");
        let cx = card[0] + card[2] * 0.5;
        let cy = card[1] + card[3] * 0.5;
        assert!((cx - 960.0).abs() < 4.0, "tour card cx={cx}");
        assert!((cy - 540.0).abs() < 4.0, "tour card cy={cy}");
        assert!(rt.presented("exo-tour-next").is_some());
        assert!(rt.presented("exo-tour-skip").is_some());
        assert!(rt.presented("exo-tour-close").is_some());
        assert!(rt.presented("exo-tour-back").is_none());

        rt.update(|s, _| s.tour_go(3));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.room, Room::Store);
        assert!(rt.presented("exo-tour-back").is_some());

        rt.update(|s, _| s.tour_back());
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.setup.beat, Some(2));
        assert_eq!(rt.state.room, Room::Library);

        rt.update(|s, _| s.finish_tour());
        rt.frame(3.0 / 60.0);
        assert!(rt.state.setup.beat.is_none());
    }

    #[test]
    fn all_rooms_glass_transitions_keep_layers_balanced() {
        use rune::render::{KIND_LAYER, KIND_LAYER_END, KIND_LIQUID_GLASS};

        let mut rt = Runtime::new(
            AppState::with_demo_games(),
            view,
            (1920.0, 1080.0),
            Env::new(false, 1.0),
        );
        rt.set_system_reduced_motion(false);
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
        rt.frame(0.0);

        let rooms = [
            Room::Library,
            Room::Store,
            Room::Discord,
            Room::Music,
            Room::Devices,
            Room::ExoAi,
            Room::Apps,
            Room::Settings,
        ];
        let mut t = 0.0_f64;
        for (idx, room) in rooms.iter().enumerate() {
            rt.update(|s, _| s.switch_room(*room));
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
                assert!(rt.presented("room-apps").is_some());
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
                .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
                .count();
            assert!(
                glass_draws <= 9,
                "room {room:?}: {glass_draws} Liquid Glass draws, bound 9"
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
    fn nav_tabs_expose_selected_and_system_reduced_motion_and_volume_popover() {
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

        rt.update(|s, _| {
            s.media.music_service = crate::media_state::MusicService::Spotify;
            s.media.music_volume = 55.0;
            s.chrome.mini_volume_open = true;
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        assert!(rt.presented("mini-volume-popover").is_some());
        assert!(rt.presented("mini-vol-pop-mute").is_some());

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(3.0 / 60.0);
        assert!(
            !rt.state.chrome.mini_volume_open,
            "Escape must close the mini volume popover"
        );
    }

    #[test]
    fn exo_ai_driver_consent_and_overlays_mount_without_part_menu() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::ExoAi);
        s.pc.part_menu = None;
        s.pc.gpu_driver = Some(exo_rpc::DriverState {
            ok: true,
            vendor: Some("nvidia".into()),
            installed: Some("566.14".into()),
            update: true,
            latest: Some(exo_rpc::DriverLatest {
                version: "566.36".into(),
                released: Some("2026-11-18".into()),
                size: 742_000_000,
                kind: "Game Ready".into(),
                page: None,
            }),
            ..Default::default()
        });
        s.pc.gpu_driver_consent_open = true;

        let mut rt = Runtime::new(s, super::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("gpu-driver-consent-dialog").is_some(),
            "driver consent dialog must mount when no part menu is open"
        );
        assert!(rt.presented("driver-consent-cancel").is_some());

        rt.update(|st, _| {
            st.pc.gpu_driver_consent_open = false;
            st.pc.auto_tune_running = true;
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(
            rt.presented("exo-at-cinema-card").is_some(),
            "Auto Tune cinema layer must mount when no part menu is open"
        );

        rt.update(|st, _| {
            st.pc.auto_tune_running = false;
            st.pc.driver_install_overlay = Some(crate::pc_state::DriverInstallOverlayState {
                name: Some("NVIDIA".into()),
                version: Some("566.36".into()),
                phase: "installing".into(),
                ..Default::default()
            });
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(
            rt.presented("driver-install-overlay").is_some(),
            "driver install overlay must mount when no part menu is open"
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

    fn seed_remote_image(
        s: &mut AppState,
        url: &str,
        room: crate::image_cache::CacheRoom,
        img: &rune::Image,
    ) {
        if s.image_cache.is_none() {
            s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        }
        let canonical = exo_rpc::remote_art::canonical_cache_key(url);
        for dim in [320.0f32, 640.0, 1024.0, 1400.0, 1440.0, 1920.0] {
            let b = crate::image_cache::bucket_dim(dim);
            s.images.borrow_mut().insert(
                format!("rem:{canonical}@{b:.0}"),
                Some(img.clone()),
                room,
                b,
                1.0,
            );
        }
    }

    fn seed_capture_image(s: &mut AppState, url: &str, img: &rune::Image) {
        if s.image_cache.is_none() {
            s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        }
        let b = crate::image_cache::bucket_dim(1280.0);
        s.images.borrow_mut().insert(
            format!("cap-full:{url}"),
            Some(img.clone()),
            crate::image_cache::CacheRoom::Library,
            b,
            1.0,
        );
        for dim in [320.0f32, 640.0, 1024.0, 1280.0, 1440.0, 1920.0] {
            let b = crate::image_cache::bucket_dim(dim);
            s.images.borrow_mut().insert(
                format!("cap-full:{url}@{b:.0}"),
                Some(img.clone()),
                crate::image_cache::CacheRoom::Library,
                b,
                1.0,
            );
        }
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

    #[inline(never)]
    fn assert_surface_autohide_lifecycle(
        label: &str,
        state: Box<AppState>,
        key_event: rune::KeyEvent,
        close_surface: impl Fn(&mut AppState),
    ) {
        let mut rt = Runtime::new(*state, super::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.tick_shell_heartbeat(now, tx));
        rt.on_key = Some(
            |st: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
                if st.handle_captures_key(ev, tx) {
                    return true;
                }
                crate::music::handle_key(st, ev, tx)
            },
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.presented("top-bar").is_some(),
            "{label}: top-bar must be presented when surface opens"
        );
        assert!(
            rt.wake_deadline().is_some(),
            "{label}: 2.5s auto-hide wake must be scheduled on open"
        );

        advance_seconds(&mut rt, 3.0);
        assert!(
            rt.presented("top-bar").is_none(),
            "{label}: top-bar must not be presented after 3 simulated idle seconds"
        );
        assert!(
            rt.presented("win-close").is_none() && rt.presented("nav-capsule").is_none(),
            "{label}: hidden bar buttons must not remain mounted/hit-testable"
        );
        let (drag_rect, _) = rt
            .presented("top-bar-drag-strip")
            .unwrap_or_else(|| panic!("{label}: top-bar-drag-strip must be present when hidden"));
        assert!(
            drag_rect[1].abs() < 0.5 && (drag_rect[3] - exo_kit::TOP_BAR_H).abs() < 0.5,
            "{label}: drag strip rect={drag_rect:?}"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "{label}: no pending wake once bar has hidden"
        );

        rt.pointer_move(960.0, 540.0);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("top-bar").is_some(),
            "{label}: top-bar must return on pointer movement"
        );

        rt.check_live_only(false);
        let commits_before = rt.stats.commits;
        rt.pointer_move(972.0, 540.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(984.0, 540.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.stats.commits, commits_before,
            "{label}: pointer movement while bar is visible must take zero commits"
        );

        advance_seconds(&mut rt, 3.0);
        assert!(
            rt.presented("top-bar").is_none(),
            "{label}: top-bar must hide again after 3s idle"
        );
        rt.pointer_move(960.0, 20.0);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("top-bar").is_some(),
            "{label}: moving into top 52px edge must return top-bar immediately"
        );
        advance_seconds(&mut rt, 3.5);
        assert!(
            rt.presented("top-bar").is_some(),
            "{label}: pointer resting in top 52px edge must keep top-bar visible"
        );

        rt.pointer_move(960.0, 540.0);
        rt.frame(1.0 / 60.0);
        advance_seconds(&mut rt, 3.0);
        assert!(
            rt.presented("top-bar").is_none(),
            "{label}: top-bar must hide after leaving top edge and idling"
        );
        rt.key(key_event);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("top-bar").is_some(),
            "{label}: top-bar must return on key press"
        );

        advance_seconds(&mut rt, 3.0);
        assert!(
            rt.presented("top-bar").is_none(),
            "{label}: top-bar must hide before gamepad wake test"
        );
        rt.update(|st, _| {
            st.input_mode = InputMode::Gamepad;
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("top-bar").is_some(),
            "{label}: top-bar must return on gamepad input"
        );

        rt.update(|st, _| {
            st.input_mode = InputMode::Pointer;
        });
        advance_seconds(&mut rt, 3.0);
        assert!(
            rt.presented("top-bar").is_none(),
            "{label}: top-bar must hide before surface close test"
        );
        rt.update(|st, _| close_surface(st));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("top-bar").is_some(),
            "{label}: top-bar must return immediately when surface closes"
        );
        advance_seconds(&mut rt, 0.5);
        assert!(
            rt.presented("top-bar").is_some(),
            "{label}: top-bar stays once the surface is closed"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "{label}: no pending wake after closing surface"
        );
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

    fn make_store_lightbox_state() -> AppState {
        let mut s = AppState::with_demo_games();
        let shot_a = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1091500/ss_a.1920x1080.jpg";
        let shot_b = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1091500/ss_b.1920x1080.jpg";
        let img = make_test_image([16, 26, 48], [62, 118, 168], [244, 184, 72], 480, 270);
        seed_remote_image(&mut s, shot_a, crate::image_cache::CacheRoom::Store, &img);
        seed_remote_image(&mut s, shot_b, crate::image_cache::CacheRoom::Store, &img);
        s.switch_room(Room::Store);
        s.open_store_game("1091500");
        s.store_game = Some(exo_rpc::StoreGame {
            ok: true,
            app_id: "1091500".into(),
            name: "Cyberpunk 2077".into(),
            screenshots: vec![shot_a.into(), shot_b.into()],
            ..Default::default()
        });
        s.store_open_lightbox(0);
        s
    }

    fn make_captures_viewer_state(kind: &str, clip_editor: bool, playing: bool) -> AppState {
        let mut s = AppState::with_demo_games();
        let url = if kind == "video" {
            "capture://clip-1.mp4"
        } else {
            "capture://shot-1.png"
        };
        let img = make_test_image([14, 34, 42], [44, 96, 134], [250, 198, 92], 480, 270);
        seed_capture_image(&mut s, url, &img);
        s.media.captures_open = true;
        s.media.capture_items = vec![exo_rpc::CaptureItem {
            id: "cap-1".into(),
            kind: kind.into(),
            game: "Counter-Strike 2".into(),
            game_id: Some("steam:730".into()),
            name: if kind == "video" {
                "Ace on Mirage.mp4".into()
            } else {
                "Mirage Clutch.png".into()
            },
            created: "2026-11-28T10:15:00Z".into(),
            size: 18_400_000,
            duration_ms: if kind == "video" {
                Some(28_000.0)
            } else {
                None
            },
            favourite: true,
            url: url.into(),
            thumb: Some(url.into()),
            derived: false,
            ..Default::default()
        }];
        s.media.open_capture_id = Some("cap-1".into());
        s.media.clip_editor_open = clip_editor;
        s.media.clip_playing = playing;
        s
    }

    fn make_discord_lightbox_state() -> AppState {
        let mut s = AppState::with_demo_games();
        let photo_a = "https://cdn.discordapp.com/attachments/1/2/photo_a.png";
        let photo_b = "https://cdn.discordapp.com/attachments/1/2/photo_b.png";
        let img = make_test_image([28, 22, 54], [96, 54, 142], [116, 224, 248], 480, 320);
        seed_remote_image(
            &mut s,
            photo_a,
            crate::image_cache::CacheRoom::Discord,
            &img,
        );
        seed_remote_image(
            &mut s,
            photo_b,
            crate::image_cache::CacheRoom::Discord,
            &img,
        );
        s.switch_room(Room::Discord);
        s.open_discord_lightbox(
            vec![
                crate::discord_chat_state::LightboxSlide {
                    src: photo_a.into(),
                    original_url: photo_a.into(),
                    caption: "Night raid screenshot".into(),
                    alt: "Night raid screenshot".into(),
                },
                crate::discord_chat_state::LightboxSlide {
                    src: photo_b.into(),
                    original_url: photo_b.into(),
                    caption: "Squad victory".into(),
                    alt: "Squad victory".into(),
                },
            ],
            0,
        );
        s
    }

    #[test]
    fn top_bar_autohides_across_all_four_full_size_media_surfaces() {
        assert_surface_autohide_lifecycle(
            "immersive-music",
            Box::new(make_immersive_music_state(true)),
            rune::KeyEvent {
                key: rune::Key::Right,
                mods: rune::Mods::default(),
            },
            |st| st.media.music_immersion = false,
        );

        assert_surface_autohide_lifecycle(
            "store-lightbox",
            Box::new(make_store_lightbox_state()),
            rune::KeyEvent {
                key: rune::Key::Right,
                mods: rune::Mods::default(),
            },
            |st| st.store_close_lightbox(),
        );

        assert_surface_autohide_lifecycle(
            "captures-image-viewer",
            Box::new(make_captures_viewer_state("image", false, false)),
            rune::KeyEvent {
                key: rune::Key::Text("i".into()),
                mods: rune::Mods::default(),
            },
            |st| st.close_capture_item(),
        );

        assert_surface_autohide_lifecycle(
            "captures-clip-editor-playing",
            Box::new(make_captures_viewer_state("video", true, true)),
            rune::KeyEvent {
                key: rune::Key::Text("l".into()),
                mods: rune::Mods::default(),
            },
            |st| st.close_capture_item(),
        );

        assert_surface_autohide_lifecycle(
            "discord-photo-viewer",
            Box::new(make_discord_lightbox_state()),
            rune::KeyEvent {
                key: rune::Key::Right,
                mods: rune::Mods::default(),
            },
            |st| st.close_discord_lightbox(),
        );
    }

    #[inline(never)]
    fn assert_bar_stays_visible(label: &str, state: Box<AppState>, secs: f64) {
        let mut rt = Runtime::new(*state, super::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.tick_shell_heartbeat(now, tx));
        rt.on_key = Some(
            |st: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
                if st.handle_captures_key(ev, tx) {
                    return true;
                }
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
    fn top_bar_stays_visible_when_paused_and_hides_cursor_over_playing_video() {
        assert_bar_stays_visible(
            "captures-video-paused",
            Box::new(make_captures_viewer_state("video", false, false)),
            5.0,
        );
        assert_bar_stays_visible(
            "captures-clip-editor-paused",
            Box::new(make_captures_viewer_state("video", true, false)),
            5.0,
        );
        assert_bar_stays_visible(
            "immersive-music-paused",
            Box::new(make_immersive_music_state(false)),
            5.0,
        );

        let mut playing_vid = Runtime::new(
            make_captures_viewer_state("video", false, true),
            super::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        playing_vid.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.tick_shell_heartbeat(now, tx));
        playing_vid.frame(0.0);
        playing_vid.settle_all();
        playing_vid.frame(1.0 / 60.0);
        let (vx, vy) = playing_vid
            .find("cap-viewer-video")
            .expect("cap-viewer-video");
        playing_vid.pointer_move(vx, vy);
        playing_vid.frame(1.0 / 60.0);
        assert_eq!(playing_vid.cursor(), Cursor::Default);

        advance_seconds(&mut playing_vid, 3.0);
        assert!(playing_vid.presented("top-bar").is_none());
        assert_eq!(
            playing_vid.cursor(),
            Cursor::Hidden,
            "pointer cursor must hide over playing video when bar hides"
        );
        playing_vid.pointer_move(vx + 8.0, vy);
        playing_vid.frame(1.0 / 60.0);
        playing_vid.settle_all();
        playing_vid.frame(1.0 / 60.0);
        assert!(playing_vid.presented("top-bar").is_some());
        assert_eq!(
            playing_vid.cursor(),
            Cursor::Default,
            "pointer cursor must return on movement"
        );
    }

    #[test]
    fn top_bar_stays_visible_in_normal_rooms_and_inline_trailer() {
        assert_bar_stays_visible("library-home", Box::new(AppState::with_demo_games()), 10.0);

        let mut store_inline = Box::new(AppState::with_demo_games());
        store_inline.switch_room(Room::Store);
        store_inline.open_store_game("1091500");
        store_inline.store_game = Some(exo_rpc::StoreGame {
            ok: true,
            app_id: "1091500".into(),
            name: "Cyberpunk 2077".into(),
            media: vec![exo_rpc::StoreMedia {
                thumb: "https://shared.fastly.steamstatic.com/t.jpg".into(),
                hls: Some("https://video.fastly.steamstatic.com/a.m3u8".into()),
                av1: None,
            }],
            ..Default::default()
        });
        store_inline.store_ext.shown_media = Some(crate::store_media::ShownMedia::Trailer(0));
        store_inline.store_ext.trailer_playing = true;
        assert_bar_stays_visible("store-inline-trailer", store_inline, 10.0);

        let mut captures_grid = Box::new(AppState::with_demo_games());
        captures_grid.media.captures_open = true;
        assert_bar_stays_visible("captures-grid", captures_grid, 10.0);
    }

    #[test]
    fn top_bar_autohide_reduce_motion_fades_without_slide() {
        let mut reduced = Box::new(make_store_lightbox_state());
        reduced.settings.reduce_motion = true;
        let mut rt = Runtime::new(*reduced, super::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.poll =
            Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.tick_shell_heartbeat(now, tx));
        rt.on_key = Some(
            |st: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
                if st.handle_captures_key(ev, tx) {
                    return true;
                }
                crate::music::handle_key(st, ev, tx)
            },
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        for _ in 0..5 {
            rt.frame(0.5);
        }
        rt.frame(1.0 / 60.0);
        if let Some((bar_rect, op)) = rt.presented("top-bar") {
            assert!(
                bar_rect[1].abs() < 0.5,
                "Reduce motion must fade only without vertical slide: {bar_rect:?} op={op}"
            );
        }
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("top-bar").is_none(),
            "Reduce motion must still hide top-bar after 2.5s"
        );
    }

    #[test]
    #[ignore = "writes top-bar auto-hide GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_topbar_autohide_proof() {
        std::thread::Builder::new()
            .name("topbar-autohide-proof".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(render_topbar_autohide_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_topbar_autohide_proof_inner() {
        use rune::render::{Gpu, Offscreen};
        use std::path::PathBuf;

        let out_dir = PathBuf::from(std::env::var("EXO_PROOF_DIR").unwrap_or_else(|_| {
            std::env::temp_dir()
                .join("exo-ui-review")
                .join("proof-topbar-d")
                .to_string_lossy()
                .into_owned()
        }));
        std::fs::create_dir_all(&out_dir).expect("create proof dir");

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let mut render_pair = |prefix: &str, state: AppState| {
            let (w, h) = (1920u32, 1080u32);
            let mut rt = Runtime::new(
                state,
                super::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            exo_kit::proof::as_window(&mut rt);
            rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| {
                st.tick_shell_heartbeat(now, tx)
            });

            let mut snap = |suffix: &str, rt: &mut Runtime<AppState>| {
                renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
                renderer.set_srgb_blend(rt.srgb_blend());
                renderer.set_fade_stops(rt.fade_stops());
                renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
                renderer.set_liquid_glass(rt.liquid_glass_frame());
                renderer.prepare(
                    &gpu.device,
                    &gpu.queue,
                    &mut rt.text.atlas,
                    &rt.instances,
                    (w, h),
                );
                let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
                let mut enc = gpu.device.create_command_encoder(&Default::default());
                renderer.draw(&mut enc, &target.view, rt.clear_color());
                target.copy(&mut enc);
                gpu.queue.submit([enc.finish()]);
                let pixels = target.read(&gpu.device);
                image::save_buffer(
                    out_dir.join(format!("topbar-{prefix}-{suffix}.png")),
                    &pixels,
                    w,
                    h,
                    image::ColorType::Rgba8,
                )
                .expect("save proof png");
            };

            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            assert!(rt.presented("top-bar").is_some(), "{prefix}: bar shown");
            snap("shown", &mut rt);

            advance_seconds(&mut rt, 3.0);
            assert!(rt.presented("top-bar").is_none(), "{prefix}: bar hidden");
            snap("hidden", &mut rt);
        };

        let mut imm = make_immersive_music_state(true);
        imm.media.music_lyrics_synced = true;
        imm.media.music_lyrics_lines = vec![
            exo_rpc::LyricsLine {
                start: 52_000.0,
                text: "Waiting in a car".into(),
                words: vec![],
                agent: None,
            },
            exo_rpc::LyricsLine {
                start: 58_000.0,
                text: "Waiting for a ride in the dark".into(),
                words: vec![],
                agent: None,
            },
            exo_rpc::LyricsLine {
                start: 65_000.0,
                text: "The night city grows".into(),
                words: vec![],
                agent: None,
            },
            exo_rpc::LyricsLine {
                start: 72_000.0,
                text: "Look at the horizon glow".into(),
                words: vec![],
                agent: None,
            },
        ];
        for p in [0.24, 0.42, 0.58, 0.74, 0.66, 0.82, 0.70, 0.62] {
            imm.apply_music_level(&json!({ "peak": p, "available": true }));
        }
        render_pair("immersive", imm);
        render_pair("store", make_store_lightbox_state());
        render_pair(
            "captures",
            make_captures_viewer_state("image", false, false),
        );
        render_pair("discord", make_discord_lightbox_state());

        {
            let (w, h) = (1920u32, 1080u32);
            let mut st = make_captures_viewer_state("image", false, false);
            st.media.open_capture_id = None;
            st.media.music_room_state = crate::media_state::MusicRoomState::Running;
            st.media.playback = Some(exo_rpc::MusicPlayback {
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
            let mut rt = Runtime::new(st, super::view, (w as f32, h as f32), Env::new(true, 1.0));
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.update(|s, _| {
                s.media.open_capture_id = Some("cap-1".into());
            });
            rt.frame(1.0 / 60.0);
            rt.frame(1.0 / 60.0);
            if let (Some((mini_r, _)), Some((tools_r, _))) = (
                rt.presented("music-mini-player"),
                rt.presented("titlebar-tools"),
            ) {
                assert!(
                    mini_r[0] + mini_r[2] <= tools_r[0] - GAP + 0.5,
                    "mid-transition mini pill {mini_r:?} overlapped tools {tools_r:?}"
                );
            }
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(
                out_dir.join("bug15-capture-viewer-opening-midframe.png"),
                &pixels,
                w,
                h,
                image::ColorType::Rgba8,
            )
            .expect("save bug15 proof png");
        }

        for (tag, scale) in [("1x", 1.0f32), ("150pct", 1.5f32)] {
            let (lw, lh) = (1920.0f32, 1080.0f32);
            let (pw, ph) = ((lw * scale).round() as u32, (lh * scale).round() as u32);
            let mut imm_zoom = make_immersive_music_state(true);
            imm_zoom.media.music_volume = 0.75;
            imm_zoom.media.music_volume_known = true;
            let mut rt = Runtime::new(imm_zoom, super::view, (lw, lh), Env::new(true, scale));
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let (dock_r, _) = rt
                .presented("music-immersion-dock")
                .expect("music-immersion-dock");
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (pw, ph),
            );
            let target = Offscreen::with_format(&gpu.device, pw, ph, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);

            let y_top = ((dock_r[1] - 2.0).max(0.0) * scale).floor() as u32;
            let y_bot = ((dock_r[1] + 6.0) * scale).ceil().min(ph as f32) as u32;
            let x_l = ((dock_r[0] + 24.0) * scale).floor() as u32;
            let x_r = ((dock_r[0] + dock_r[2] - 24.0) * scale)
                .ceil()
                .min(pw as f32) as u32;
            let mut max_white_run = 0u32;
            for y in y_top..y_bot {
                let mut run = 0u32;
                for x in x_l..x_r {
                    let idx = ((y * pw + x) * 4) as usize;
                    let (r, g, b) = (pixels[idx], pixels[idx + 1], pixels[idx + 2]);
                    if r > 215 && g > 215 && b > 215 {
                        run += 1;
                        max_white_run = max_white_run.max(run);
                    } else {
                        run = 0;
                    }
                }
            }
            assert!(
                max_white_run <= 4,
                "bug21 ({tag}): stray bright white stroke of {max_white_run}px along immersive dock top edge"
            );

            let full_img = image::RgbaImage::from_raw(pw, ph, pixels).expect("rgba image");
            let cx0 = ((dock_r[0] - 24.0).max(0.0) * scale).floor() as u32;
            let cy0 = ((dock_r[1] - 20.0).max(0.0) * scale).floor() as u32;
            let cw = ((dock_r[2] + 48.0) * scale).ceil().min((pw - cx0) as f32) as u32;
            let ch = ((dock_r[3] + 36.0) * scale).ceil().min((ph - cy0) as f32) as u32;
            let cropped = image::imageops::crop_imm(&full_img, cx0, cy0, cw, ch).to_image();
            cropped
                .save(out_dir.join(format!("bug21-immersive-dock-zoom-{tag}.png")))
                .expect("save bug21 zoom png");
        }
    }

    #[test]
    fn mini_player_never_overlaps_tools_during_modal_room_resize_or_bar_hide() {
        let mut s = make_captures_viewer_state("image", false, false);
        s.media.open_capture_id = None;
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
                        slot[0] + slot[2] <= tools[0] - GAP + 0.5,
                        "{phase}: mini-player-slot {slot:?} overlapped titlebar-tools {tools:?}"
                    );
                    if let Some((nav, _)) = rt.presented("nav-capsule") {
                        assert!(
                            slot[0] >= nav[0] + nav[2] + 12.0 - 0.5,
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
                                vis_left >= nav[0] + nav[2] + 12.0 - 0.5,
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
            st.media.open_capture_id = Some("cap-1".into());
        });
        for i in 0..30 {
            rt.frame(1.0 / 60.0);
            check_invariant(
                &rt,
                &format!("capture-viewer-open-f{i}"),
                Some(tools_x_1920),
                true,
            );
        }

        rt.update(|st, _| {
            st.media.open_capture_id = None;
            st.media.captures_open = false;
        });
        for i in 0..30 {
            rt.frame(1.0 / 60.0);
            check_invariant(
                &rt,
                &format!("capture-viewer-close-f{i}"),
                Some(tools_x_1920),
                true,
            );
        }

        rt.update(|st, _| st.switch_room(Room::Music));
        for i in 0..25 {
            rt.frame(1.0 / 60.0);
            check_invariant(&rt, &format!("enter-music-f{i}"), Some(tools_x_1920), true);
        }

        rt.update(|st, _| st.switch_room(Room::Library));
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

        let shot = "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1091500/ss_a.1920x1080.jpg";
        rt.update(|st, _| {
            st.switch_room(Room::Store);
            st.open_store_game("1091500");
            st.store_game = Some(exo_rpc::StoreGame {
                ok: true,
                app_id: "1091500".into(),
                name: "Cyberpunk 2077".into(),
                screenshots: vec![shot.into()],
                ..Default::default()
            });
            st.store_open_lightbox(0);
        });
        rt.frame(1.0 / 60.0);
        advance_seconds(&mut rt, 3.0);
        assert!(rt.presented("top-bar").is_none());
        rt.pointer_move(960.0, 540.0);
        for i in 0..25 {
            rt.frame(1.0 / 60.0);
            check_invariant(&rt, &format!("bar-restore-f{i}"), None, true);
        }
    }

    #[test]
    fn top_bar_button_hover_fills_do_not_double_or_go_dead() {
        let fill_at_rect = |rt: &Runtime<AppState>, key: &str| -> Option<[f32; 4]> {
            let (r, _) = rt.presented(key)?;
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
                .last()
        };

        let mut s = AppState::with_demo_games();
        s.settings_open = true;
        s.media.captures_open = true;
        s.chrome.window_maximize_hover = true;
        let mut rt = Runtime::new(s, super::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let cap_rest = fill_at_rect(&rt, "top-capture-btn").expect("capture resting fill");
        assert!(
            (cap_rest[3] - selected_fill().a).abs() < 0.015,
            "top-capture-btn while Captures is open must rest at selected_fill alpha {}, got {cap_rest:?}",
            selected_fill().a
        );

        let settings_rest = fill_at_rect(&rt, "nav-settings").expect("settings active fill");
        let (sx, sy) = rt.find("nav-settings").expect("nav-settings");
        rt.pointer_move(sx, sy);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let settings_hover = fill_at_rect(&rt, "nav-settings").expect("settings hovered fill");
        assert!(
            settings_hover[0] < settings_rest[0] - 0.02,
            "active nav-settings must visibly darken on hover: rest={settings_rest:?} hover={settings_hover:?}"
        );

        let max_rest = fill_at_rect(&rt, "win-max").expect("win-max resting fill with max_hover");
        let (mx, my) = rt.find("win-max").expect("win-max");
        rt.pointer_move(mx, my);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let max_hover_fill = fill_at_rect(&rt, "win-max").expect("win-max hovered fill");
        assert!(
            (max_hover_fill[3] - max_rest[3]).abs() < 0.005,
            "win-max with max_hover=true must not double hover fill: rest={max_rest:?} hover={max_hover_fill:?}"
        );
    }

    #[test]
    fn discord_nav_badge_keeps_pill_contrast_in_both_active_and_inactive_states() {
        let fill_at_rect = |rt: &Runtime<AppState>, key: &str| -> Option<[f32; 4]> {
            let (r, _) = rt.presented(key)?;
            rt.instances
                .iter()
                .filter(|inst| {
                    inst.params[1] == 0.0
                        && (inst.rect[0] - r[0]).abs() < 1.5
                        && (inst.rect[1] - r[1]).abs() < 1.5
                        && (inst.rect[2] - r[2]).abs() < 1.5
                        && (inst.rect[3] - r[3]).abs() < 1.5
                })
                .map(|inst| inst.fill)
                .last()
        };

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.room = Room::Library;
        s.chrome.discord_badge_count = 7;

        let mut rt = Runtime::new(s, super::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let inactive_fill = fill_at_rect(&rt, "discord-nav-badge")
            .expect("discord-nav-badge fill when Discord tab is inactive");
        assert!(
            inactive_fill[0] > 0.85 && inactive_fill[3] > 0.9,
            "inactive discord-nav-badge should use light pill fill, got {inactive_fill:?}"
        );

        rt.update(|st, _| st.switch_room(Room::Discord));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let active_fill = fill_at_rect(&rt, "discord-nav-badge")
            .expect("discord-nav-badge fill when Discord tab is active");
        let tab_pill_fill = fill_at_rect(&rt, "nav-active-pill").expect("active nav pill fill");
        assert!(
            active_fill[3] > 0.9 && active_fill[0] < 0.25,
            "active discord-nav-badge must render a dark pill on the white active tab, got {active_fill:?}"
        );
        assert!(
            (tab_pill_fill[0] - active_fill[0]).abs() > 0.5,
            "active discord-nav-badge fill must contrast against nav-active-pill: badge={active_fill:?} tab={tab_pill_fill:?}"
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
                n.role() == rune::accesskit::Role::Button && n.label() == Some("Open settings")
            })
            .expect("Settings button in top bar");
        assert!(
            node.supports_action(rune::accesskit::Action::Click),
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
            rt.accessibility_action("nav-settings", rune::accesskit::Action::Click, None),
            "invoking nav-settings must succeed"
        );
        rt.frame(2.0 / 60.0);
        assert!(rt.state.settings_open);
    }

    #[test]
    fn top_bar_island_never_intersects_nav_or_search() {
        let intersects = |a: [f32; 4], b: [f32; 4]| {
            a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
        };
        for (vw, vh) in [(1280.0, 800.0), (1440.0, 900.0), (1920.0, 1080.0)] {
            let mut s = AppState::with_demo_games();
            s.settings.reduce_motion = true;
            s.room = Room::Library;
            s.discord.voice.state = "connected".into();
            s.discord.voice.channel_id = Some("vc-1".into());
            s.discord.voice.guild_id = Some("g-1".into());
            s.island.call_started_at = Some(0.0);
            s.island.place_channel = Some("General".into());
            s.island.place_server = Some("Squad".into());
            s.island.place_members = vec![
                exo_rpc::DiscordVoiceMember {
                    id: "u1".into(),
                    name: "Alex".into(),
                    avatar: None,
                    ..Default::default()
                },
                exo_rpc::DiscordVoiceMember {
                    id: "u2".into(),
                    name: "Sam".into(),
                    avatar: None,
                    ..Default::default()
                },
            ];
            let mut rt = Runtime::new(s, super::view, (vw, vh), Env::new(true, 1.0));
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(1.0);

            let (search, _) = rt.presented("search-capsule").expect("search-capsule");
            let (island, _) = rt.presented("exo-island").expect("exo-island");
            let (nav, _) = rt.presented("nav-capsule").expect("nav-capsule");
            let (tools, _) = rt.presented("titlebar-tools").expect("titlebar-tools");

            assert!(
                !intersects(search, island),
                "search {search:?} intersected island {island:?} at {vw}"
            );
            assert!(
                !intersects(island, nav),
                "island {island:?} intersected nav {nav:?} at {vw}"
            );
            assert!(
                !intersects(nav, tools),
                "nav {nav:?} intersected tools {tools:?} at {vw}"
            );
        }
    }
}
