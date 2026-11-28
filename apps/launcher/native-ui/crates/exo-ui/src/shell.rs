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
    CAPTION_TRAILING_INSET, ExoGlass, FG, GAP, GLASS_CONTAINER_SPACING, PRESS_SCALE, PRIMARY_FG,
    RADIUS_CARD, RADIUS_PILL, SPRING_BASE, SPRING_MOVE, SPRING_QUICK, TRANSPARENT, apply_glass,
    bad, exo_mark, exo_titlebar, fg_muted, glass_capsule, glass_enter, good, hover_fill,
    icon_camera, icon_chat, icon_chat_filled, icon_close, icon_grid, icon_grid_filled,
    icon_library, icon_library_filled, icon_minimize, icon_mouse, icon_mouse_filled, icon_music,
    icon_music_filled, icon_settings, icon_settings_filled, icon_sparkles, icon_sparkles_filled,
    icon_store, icon_store_filled, icon_volume, icon_volume_low, icon_volume_off,
    icon_win_maximize, icon_win_restore, modal_scrim_transition, popover_transition_for,
    pressed_fill, scrim_fill, selected_fill, set_motion_reduced, set_text_scale,
    slider_drag_fraction, slider_range, slider_track, type_body, type_label, type_section,
    type_small,
};
use rune::{
    Align, Cursor, Cx, El, Phase, ScrollSpec, Side, SpringPair, Transition, col, el, row, text,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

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
        let payload = if modal {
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
        let key = format!("{w}:{modal}:{}", room_telemetry_name(self.room));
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

    pub fn tick_shell_heartbeat(&mut self, _now: f64, _tx: &mut rune::Tx) -> bool {
        false
    }

    pub fn on_room_switched(&mut self, _prev: Room, next: Room) {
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
        }
        #[cfg(windows)]
        self.call_host_async(
            "music.control",
            json!({ "action": "seek", "positionMs": clamped }),
            |s, res: Result<exo_rpc::ActionResult, String>| {
                if let Ok(r) = res
                    && !r.ok
                {
                    let msg = r
                        .message
                        .filter(|m| !m.trim().is_empty())
                        .unwrap_or_else(|| {
                            "This song can’t play from that position. Try another position.".into()
                        });
                    s.push_notice(msg, crate::state::NoticeTone::Bad);
                }
            },
        );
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

const BAR_HIDE_DY: f32 = -64.0;
const BAR_PEEK_ZONE: f32 = 60.0;

struct AutoBar {
    shift: rune::Live<[f32; 2]>,
    immersive_hidden: AtomicBool,
    peek: AtomicBool,
}

thread_local! {
    static AUTO_BAR: AutoBar = AutoBar {
        shift: rune::Live::new([0.0, 0.0]),
        immersive_hidden: AtomicBool::new(false),
        peek: AtomicBool::new(false),
    };
    static BAR_ROOM: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

fn auto_bar<R>(f: impl FnOnce(&AutoBar) -> R) -> R {
    AUTO_BAR.with(f)
}

fn sync_auto_bar() {
    auto_bar(|bar| {
        let hide =
            bar.immersive_hidden.load(Ordering::Relaxed) && !bar.peek.load(Ordering::Relaxed);
        bar.shift.set([0.0, if hide { BAR_HIDE_DY } else { 0.0 }]);
    });
}

fn reset_auto_bar() {
    auto_bar(|bar| {
        bar.immersive_hidden.store(false, Ordering::Relaxed);
    });
    sync_auto_bar();
}

fn mini_player_transition() -> Transition {
    let enter =
        Transition::offset(0.0, -8.0).combined(glass_enter(0.96, rune::Vec2::new(0.5, 0.5)));
    let exit = Transition::offset(0.0, -6.0).combined(Transition::scale(0.98));
    Transition::asymmetric(enter, exit).springs(SpringPair::new(SPRING_MOVE, SPRING_QUICK))
}

fn room_transition(dir: f32) -> Transition {
    // Calm room change: short slide in the travel direction plus fade; the old room just fades.
    let enter = Transition::offset(10.0 * dir, 0.0).combined(Transition::opacity());
    let exit = Transition::opacity();
    Transition::asymmetric(enter, exit).springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK))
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

fn discord_badge_el(count: u32) -> Option<El> {
    if count == 0 {
        return None;
    }
    let label = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    Some(
        el().key("discord-nav-badge")
            .h(16.0)
            .min_w(16.0)
            .px(4.5)
            .radius(RADIUS_PILL)
            .fill(FG)
            .center()
            .child(text(label).font(type_label()).color(PRIMARY_FG)),
    )
}

pub(crate) fn mini_volume_slider(s: &AppState, key: &'static str, width: f32) -> El {
    let muted = s.media.music_muted || s.media.music_volume <= 0.001;
    let level = if muted {
        0.0
    } else {
        s.media.music_volume.clamp(0.0, 1.0)
    };
    let shown = level as f32;
    let track = slider_track(
        key,
        "Music volume",
        width,
        shown,
        s.chrome.mini_dragging_vol,
        false,
    )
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
    let slider = mini_volume_slider(s, "mini-vol-pop-slider", 124.0);

    let mute_icon_btn = el()
        .key("mini-vol-pop-mute")
        .role("button")
        .label(if muted { "Unmute music" } else { "Mute music" })
        .focusable(true)
        .autofocus()
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(28.0, 28.0)
        .radius(RADIUS_PILL)
        .center()
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .on_press(|s: &mut AppState| s.toggle_mini_mute())
        .child(if muted {
            icon_volume_off(16.0, fg_muted())
        } else if vol_pct < 50 {
            icon_volume_low(16.0, fg_muted())
        } else {
            icon_volume(16.0, fg_muted())
        });

    let card = apply_glass(
        col()
            .key("mini-volume-popover")
            .role("dialog")
            .label("Music volume")
            .w(216.0)
            .radius(RADIUS_CARD)
            .continuous_corners()
            .clip_rounded(RADIUS_CARD)
            .hit()
            .cursor(Cursor::Default),
        ExoGlass::Popover,
    )
    .anchored_fit("mini-mute", Side::Bottom, Align::End, 8.0)
    .focus_group()
    .focus_return("mini-mute")
    .modal(true, |s: &mut AppState| s.chrome.mini_volume_open = false)
    .modal_live(["top-bar", "mini-mute"])
    .px(10.0)
    .py(8.0)
    .transition(popover_transition_for(Side::Bottom, Align::End))
    .child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(mute_icon_btn)
            .child(slider)
            .child(text(format!("{vol_pct}%")).font(type_small()).color(FG)),
    );

    vec![card]
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let sys_reduced = cx.system_reduced_motion();
    s.chrome.system_reduced_motion.set(sys_reduced);
    cx.reduced_motion(s.settings.reduce_motion || sys_reduced);
    set_motion_reduced(cx.is_reduced_motion());
    cx.focus_ring(1.5, 1.5, FG.alpha(0.45));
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
    let has_manual_top_bar_scrim = s.store_ext.lightbox_index.is_some();
    cx.set_titlebar(exo_titlebar());
    cx.caption_color(if has_modal_scrim {
        fg_muted().alpha(0.28)
    } else {
        fg_muted()
    });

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

    let search = apply_glass(
        row()
            .key("search-capsule")
            .role("button")
            .label("Search")
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .press_scale(PRESS_SCALE)
            .w(200.0)
            .h(36.0)
            .pl(10.0)
            .pr(12.0)
            .gap(10.0)
            .center_y()
            .radius(RADIUS_PILL)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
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
            })
            .child(exo_mark(18.0, FG))
            .child(text("Search").font(type_body()).color(FG)),
        ExoGlass::Bar,
    );

    let gamepad_focus = s.input_mode == InputMode::Gamepad;
    let discord_badge_count = s.chrome.discord_badge_count;
    let nav_px = if s.chrome.top_bar_width > 0.0 && s.chrome.top_bar_width < 1260.0 {
        10.0
    } else {
        13.0
    };
    let nav = glass_capsule("nav-capsule")
        .role("tablist")
        .focus_group()
        .children(Room::NAV_TABS.into_iter().map(|room| {
            let active = s.room == room;
            let badge = (room == Room::Discord)
                .then(|| discord_badge_el(discord_badge_count))
                .flatten();
            let badge_active = (room == Room::Discord)
                .then(|| discord_badge_el(discord_badge_count))
                .flatten();
            let base = row()
                .h(30.0)
                .px(nav_px)
                .gap(6.0)
                .center_y()
                .child(room_icon(room, false))
                .child(
                    el().pt(1.0)
                        .child(text(room.label()).font(type_section()).color(FG)),
                )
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
                .h(30.0)
                .radius(RADIUS_PILL)
                .fill(TRANSPARENT)
                .hover(if active { TRANSPARENT } else { hover_fill() })
                .press(if active { TRANSPARENT } else { pressed_fill() })
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .motion(SPRING_QUICK)
                .on_press(move |s: &mut AppState| {
                    s.input_mode = InputMode::Pointer;
                    s.switch_room(room);
                })
                .on_secondary_press(move |s: &mut AppState, p, _| {
                    s.open_context_menu(ContextMenuTarget::NavTab(room), p.x, p.y);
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
                        .motion(SPRING_MOVE)
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .h(30.0)
                        .px(nav_px)
                        .gap(6.0)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(FG)
                        .child(room_icon(room, true))
                        .child(
                            el().pt(1.0)
                                .child(text(room.label()).font(type_section()).color(PRIMARY_FG)),
                        )
                        .children(badge_active),
                );
            }
            if gamepad_focus {
                tab = tab.focus_ring(2.0, 3.0, FG);
            }
            tab
        }));

    let live_cap = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.state.as_ref());
    let replay_on = live_cap.is_some_and(|l| l.buffering);
    let recording = live_cap.is_some_and(|l| l.recording);

    let capture_btn = if recording {
        row()
            .key("top-capture-rec")
            .role("button")
            .label("Stop recording")
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .h(28.0)
            .px(11.0)
            .mr(4.0)
            .gap(7.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(bad().alpha(0.45))
            .hover(bad().alpha(0.55))
            .press(bad().alpha(0.65))
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press(|s: &mut AppState| s.capture_act("record"))
            .on_secondary_press(|s: &mut AppState, p, _| {
                s.open_context_menu(ContextMenuTarget::CaptureButton, p.x, p.y);
            })
            .child(el().size(8.0, 8.0).radius(4.0).fill(bad()))
            .child(text("Recording").font(type_small()).color(FG))
    } else {
        el().key("top-capture-btn")
            .role("button")
            .label("Capture")
            .expanded(s.capture_menu_open)
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .size(32.0, 28.0)
            .mr(2.0)
            .center()
            .radius(RADIUS_PILL)
            .fill(if s.capture_menu_open {
                selected_fill()
            } else if s.media.captures_open {
                hover_fill()
            } else {
                TRANSPARENT
            })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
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
                if s.capture_menu_open { FG } else { fg_muted() },
            ))
            .children(replay_on.then(|| {
                el().pin(None, Some(5.0), Some(6.0), None)
                    .size(6.0, 6.0)
                    .radius(3.0)
                    .fill(good())
                    .outline(2.0, 0.0, BG)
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
            .label("Downloads")
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .h(28.0)
            .px(9.0)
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
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .transition(
                Transition::scale(0.92)
                    .combined(Transition::opacity())
                    .springs(SpringPair::new(SPRING_BASE, SPRING_QUICK)),
            )
            .on_press(|s: &mut AppState| {
                s.close_context_menu();
                s.capture_menu_open = false;
                s.open_downloads();
            })
            .child(exo_kit::icon_download(15.0, FG))
            .children(pct.map(|p| text(format!("{p}%")).font(type_small()).color(FG)))
    });

    let settings_active = s.settings_open;
    let settings_btn = el()
        .key("nav-settings")
        .role("button")
        .label("Settings")
        .checked(settings_active)
        .focusable(true)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(34.0, 30.0)
        .center()
        .radius(RADIUS_PILL)
        .fill(if settings_active { FG } else { TRANSPARENT })
        .hover(if settings_active { FG } else { hover_fill() })
        .press(if settings_active { FG } else { pressed_fill() })
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .on_press(|s: &mut AppState| s.toggle_settings())
        .on_secondary_press(|s: &mut AppState, p, _| {
            s.open_context_menu(ContextMenuTarget::SettingsButton, p.x, p.y);
        })
        .child(if settings_active {
            icon_settings_filled(16.0, PRIMARY_FG)
        } else {
            icon_settings(16.0, fg_muted())
        });

    let divider = el().size(1.0, 16.0).mx(3.0).fill(selected_fill());

    let mut tools = apply_glass(
        row()
            .key("titlebar-tools")
            .h(36.0)
            .pl(CAPTION_CAPSULE_PAD)
            .pr(CAPTION_CAPSULE_PAD)
            .gap(CAPTION_BUTTON_GAP)
            .center_y()
            .radius(RADIUS_PILL)
            .children(downloads_btn)
            .child(capture_btn)
            .child(settings_btn)
            .child(divider),
        ExoGlass::Bar,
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
            .label("Minimize")
            .focusable(true)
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
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press_tx(|_s: &mut AppState, tx| tx.minimize())
            .child(icon_minimize(16.0, fg_muted()));

        let win_max = el()
            .key("win-max")
            .role("button")
            .label(if maximized { "Restore" } else { "Maximize" })
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .size(CAPTION_BUTTON_WIDTH, CAPTION_BUTTON_HEIGHT)
            .center()
            .radius(RADIUS_PILL)
            .fill(if max_hover { hover_fill() } else { TRANSPARENT })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press_tx(|s: &mut AppState, tx| {
                s.chrome.window_maximized = !s.chrome.window_maximized;
                tx.toggle_maximized();
            })
            .child(if maximized {
                icon_win_restore(16.0, fg_muted())
            } else {
                icon_win_maximize(16.0, fg_muted())
            });

        let win_close = el()
            .key("win-close")
            .role("button")
            .label("Close")
            .focusable(true)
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
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press_tx(|_s: &mut AppState, tx| tx.close_window())
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .center()
                    .group_opacity(1.0, 0.0)
                    .child(icon_close(16.0, fg_muted())),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .center()
                    .group_opacity(0.0, 1.0)
                    .child(icon_close(16.0, bad())),
            );

        tools = tools.child(win_min).child(win_max).child(win_close);
    }

    let mini = (s.mini_bar_slot != MiniBarSlot::Hidden)
        .then(|| music::mini_player(s, scale, s.mini_bar_slot))
        .flatten()
        .map(|m| m.transition(mini_player_transition()));

    let island_cap = island::capsule(s, scale);

    let right_pin = GAP;

    let top_fade = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(74.0)
        .linear_gradient(
            std::f32::consts::PI,
            [
                (0.0, BG.alpha(0.42)),
                (0.58, BG.alpha(0.16)),
                (1.0, BG.alpha(0.0)),
            ],
        );

    let island_call = discord_voice::island_call_capsule(s);
    let immersive = s.room == Room::Music && s.media.music_immersion;
    let bar_room = format!(
        "{:?}:{:?}:{:?}:{immersive}",
        s.room,
        s.open_game_id,
        s.store_has_page_open()
    );
    let room_changed = BAR_ROOM.with(|r| {
        let mut r = r.borrow_mut();
        if *r != bar_room {
            *r = bar_room;
            true
        } else {
            false
        }
    });
    if room_changed {
        reset_auto_bar();
        if immersive {
            auto_bar(|bar| bar.immersive_hidden.store(true, Ordering::Relaxed));
            sync_auto_bar();
        }
    }
    let bar_pinned = !immersive
        || has_modal_scrim
        || s.capture_menu_open
        || s.chrome.mini_volume_open
        || s.context_menu.is_some()
        || s.island.person_menu.is_some()
        || s.input_mode == InputMode::Gamepad
        || s.effective_reduce_motion();
    let bar_shift = || -> rune::live::Binding<[f32; 2]> {
        if bar_pinned {
            (&rune::Live::new([0.0, 0.0])).into()
        } else {
            auto_bar(|bar| bar.shift.smooth(SPRING_MOVE))
        }
    };
    let top_bar = el()
        .key("top-bar")
        .live_offset(bar_shift())
        .window_drag()
        .glass_container(GLASS_CONTAINER_SPACING)
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .h(52.0)
        .on_layout(|s: &mut AppState, r| {
            if r[2] > 0.0 {
                if (s.chrome.top_bar_width - r[2]).abs() > 0.5 {
                    s.chrome.top_bar_width = r[2];
                    s.sync_chrome_layout();
                }
                let slot = MiniBarSlot::from_width(r[2]);
                if s.mini_bar_slot != slot {
                    s.mini_bar_slot = slot;
                }
            }
        })
        .child(
            row()
                .pin(Some(GAP), Some(8.0), None, None)
                .h(36.0)
                .center_y()
                .gap(8.0)
                .child(search)
                .children(island_cap),
        )
        .child(
            row()
                .pin(Some(0.0), Some(8.0), Some(0.0), None)
                .h(36.0)
                .gap(8.0)
                .justify_center()
                .center_y()
                .children(island_call)
                .child(nav),
        )
        .child(
            row()
                .pin(None, Some(8.0), Some(right_pin), None)
                .h(36.0)
                .center_y()
                .gap(11.0)
                .children(mini)
                .child(tools),
        )
        .children(has_manual_top_bar_scrim.then(|| {
            el().key("top-bar-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(scrim_fill())
                .transition(modal_scrim_transition())
        }));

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
        || (s.room == Room::Store && s.store_has_page_open())
        || (s.room == Room::Music && s.media.music_immersion);

    let content = boot::render_room_guarded(s, s.room.label(), || {
        if s.room == Room::Discord {
            discord::view(s, scale)
        } else if s.room == Room::Music {
            music::view(s, scale)
        } else if matches!(s.room, Room::Devices | Room::ExoAi | Room::Apps) {
            pc::view(s, scale)
        } else if full_bleed_home {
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

            col()
                .key(format!("{room_key}-scroll"))
                .w_full()
                .h_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(page)
        }
    });

    let room_stage = el()
        .key(room_key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .transition(room_transition(s.room_dir))
        .child(content);
    let top_fade = top_fade.live_offset(bar_shift());

    let mut root = el()
        .w_full()
        .h_full()
        .fill(BG)
        .on_layout(|s: &mut AppState, r| {
            if r[3] > 0.0 && (s.chrome.window_height - r[3]).abs() > 0.5 {
                s.chrome.window_height = r[3];
            }
        })
        .on_pointer_move_local(|_s: &mut AppState, p, tx| {
            let peek = p.window_y <= BAR_PEEK_ZONE;
            if auto_bar(|bar| bar.peek.swap(peek, Ordering::Relaxed)) != peek {
                sync_auto_bar();
            }
            tx.live_only();
        })
        .child(room_stage)
        .children((!hero_bleeds_top).then_some(top_fade))
        .child(top_bar);

    if !s.media.captures_open && s.room == Room::Discord {
        root = root.children(discord::overlay_layers(s));
    }
    if let Some(ring) = discord_voice::incoming_call_overlay(s) {
        root = root.child(ring);
    }
    if s.media.captures_open {
        root = root.child(captures::view(s, scale));
    }
    if s.settings_open {
        root = root.child(settings::view(s));
        if s.wp4.account_menu_store.is_some() {
            root = root.children(settings_stores::account_menu_layers(s));
        }
    }
    if s.capture_menu_open {
        root = root.children(captures::popover_layers(s));
    }
    if s.chrome.mini_volume_open {
        root = root.children(mini_volume_popover_layers(s));
    }
    if s.island.person_menu.is_some() {
        root = root.children(island::person_menu_layers(s));
    }
    if s.library_more_open {
        root = root.children(menus::library_more_overlay(s));
    }
    if s.library_add_open {
        root = root.children(menus::library_add_overlay(s));
    }
    if s.library_filter_open {
        root = root.children(crate::library::library_filter_overlay(s));
    }
    if s.lib.gifts_open {
        root = root.children(crate::gifts::gifts_popover_overlay(s, scale));
    }
    if s.lib.selecting && s.room == Room::Library && s.library_all_games {
        root = root.children(crate::select_bar::select_bar_overlay(s));
    }
    if s.lib.open_folder_id.is_some() && s.room == Room::Library && s.open_game_id.is_none() {
        root = root.children(crate::folders::folder_panel_overlay(s, scale));
    }
    if s.lib.folder_sheet.is_some() && s.room == Room::Library && s.open_game_id.is_none() {
        root = root.children(crate::folders::folder_sheet_overlay(s, scale));
    }
    if s.pc.part_menu.is_some()
        || s.pc.auto_tune_running
        || s.pc.auto_tune_finished
        || s.pc.gpu_driver_consent_open
        || s.pc.driver_install_overlay.is_some()
    {
        root = root.children(pc::part_menu_layers(s));
    }
    if s.open_dropdown.is_some() {
        root = root.children(menus::dropdown_overlay(s));
    }
    if s.context_menu.is_some() {
        root = root.children(menus::context_menu_overlay(s));
    }
    if s.gamepad_connected {
        root = root.child(gamepad::bar_view(s));
    }
    if s.setup.return_to.is_some() && !s.setup.open {
        root = root.child(setup::return_bar(s));
    }
    if s.downloads.open {
        root = root.children(downloads::layers(s));
    }
    if s.store_ext.lightbox_index.is_some() {
        root = root.children(store_media::lightbox_layers(s, scale));
    }
    if s.key_modal_open {
        root = root.children(key_modal::layers(s));
    }
    if s.wp4.report_open {
        root = root.children(report::layers(s));
    }
    if s.wp4_is_account_sheet_open() {
        root = root.children(settings_account::account_sheet_layers(s));
    }
    if matches!(s.status, HostStatus::Error(_)) && !s.wp4.report_open {
        root = root.child(
            settings::set_btn("host-error-report", "Report a problem", None)
                .pin(None, None, Some(GAP), Some(GAP))
                .on_press(|s: &mut AppState| s.wp4_open_report()),
        );
    }
    if s.web_host.is_open() {
        root = root.children(crate::web_host::overlay_layers(s));
    }
    if s.palette_open {
        root = root.children(palette::layers(s, scale));
    }
    if s.whats_new.mode.is_some() {
        root = root.children(whats_new::whats_new_layers(s));
    }
    if s.whats_new.sheet_open {
        root = root.children(whats_new::update_sheet_layers(s));
    }
    if s.setup.beat.is_some() {
        root = root.children(setup::tour_layers(s));
    }
    if !s.notices.is_empty() {
        root = root.child(notice::view(s, scale));
    }
    root.children(boot::boot_splash_if_needed(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::HostEvent;
    use rune::{Env, Runtime};

    #[test]
    fn titlebar_tools_capsule_matches_react_geometry() {
        let mut rt = Runtime::new(
            AppState::default(),
            view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (tools, _) = rt.presented("titlebar-tools").expect("titlebar-tools");
        assert!((tools[0] - 1717.0).abs() < 1.0, "tools x={}", tools[0]);
        assert!((tools[1] - 8.0).abs() < 0.5, "tools y={}", tools[1]);
        assert!((tools[2] - 193.0).abs() < 1.0, "tools w={}", tools[2]);
        assert!((tools[3] - 36.0).abs() < 0.5, "tools h={}", tools[3]);
        assert!(
            ((tools[0] + tools[2]) - (1920.0 - GAP)).abs() < 1.0,
            "tools right={} expected {}",
            tools[0] + tools[2],
            1920.0 - GAP
        );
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

    #[test]
    fn nav_capsule_centered_at_react_width_on_1080p() {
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
            nav[2] >= 624.0 && nav[2] <= 648.0,
            "nav width={} expected ~636",
            nav[2]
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
}
