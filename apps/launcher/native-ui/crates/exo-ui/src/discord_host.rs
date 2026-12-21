//! The Discord tab hosting the user's own Discord client window.
//!
//! Exo no longer draws Discord: the tab is a stage the guest's real window sits exactly over.
//! The host (ExoLauncher.exe) finds the app, starts it, and does all the window work; this
//! module reports where the stage is, on screen, in physical pixels, and draws what the tab
//! says when the guest isn't there: opening, not installed, or quit by the user.

use crate::state::AppState;
use exo_kit::{BG, FG, SPACE_12};
use rune::{El, Tx, WakeKey, col, el, text};

const CALL_WAKE: WakeKey = WakeKey::new(0x4449_5343_0001);
const DISCOVERY_WAKE: WakeKey = WakeKey::new(13);
const DISCOVERY_RETRY_SECS: f64 = 2.0;
const DISCOVERY_RETRY_MAX_SECS: f64 = 30.0;

fn discovery_retry(unanswered: u32) -> f64 {
    (DISCOVERY_RETRY_SECS * f64::from(1u32 << unanswered.min(4))).min(DISCOVERY_RETRY_MAX_SECS)
}

/// The guest's real window, and what the tab knows about it.
#[derive(Default)]
pub struct HostedDiscord {
    /// The host answered the status call at least once.
    pub asked: bool,
    pub enabled: bool,
    pub phase: String,
    call_started_ms: Option<i64>,
    call_revision: u64,
    call_seconds: u64,
    pub found: bool,
    pub running: bool,
    pub caption_rows: i32,
    pub message: Option<String>,
    /// The stage rectangle last reported, in physical screen pixels.
    pub reported: Option<[i32; 4]>,
    stage_rect: Option<([f32; 4], f32)>,
    bottom_inset: Option<f32>,
    /// The last status poll, and whether the tab is on screen (it is polled while it is).
    last_poll: f64,
    unanswered: u32,
    on_tab: bool,
    waiting_for_call: bool,
    generation: u64,
    refresh: bool,
    pub visible: bool,
}

impl HostedDiscord {
    /// The official app can be shown in the tab.
    pub fn hosting(&self) -> bool {
        self.asked && self.enabled && self.phase != "off"
    }

    pub fn phase_or(&self, fallback: &'static str) -> &str {
        if self.phase.is_empty() {
            fallback
        } else {
            self.phase.as_str()
        }
    }

    fn poll(&mut self, s: &mut AppState, now: f64) {
        #[cfg(not(windows))]
        {
            let _ = (s, now);
        }
        #[cfg(windows)]
        {
            if s.rpc.is_none() {
                return;
            }
            self.last_poll = now;
            s.call_current_host::<serde_json::Value, _>(
                "discord.host.status",
                serde_json::json!({}),
                |s: &mut AppState, res: Result<serde_json::Value, String>| {
                    if let Ok(value) = res
                        && value["ok"] != false
                        && value["phase"]
                            .as_str()
                            .is_some_and(|phase| !phase.is_empty())
                    {
                        s.discord_host.apply_status(&value);
                        s.release_held_unlock();
                    }
                },
            );
        }
    }

    /// What the host answered, into what the tab draws. The one place the shape is read.
    pub fn apply_status(&mut self, value: &serde_json::Value) {
        self.asked = true;
        self.refresh = false;
        self.enabled = value["enabled"].as_bool().unwrap_or(false);
        self.phase = value["phase"].as_str().unwrap_or_default().to_string();
        self.apply_call(value);
        self.found = value["appFound"].as_bool().unwrap_or(false);
        self.running = value["running"].as_bool().unwrap_or(false);
        self.caption_rows = value["captionRows"].as_i64().unwrap_or(0) as i32;
        self.message = value["message"].as_str().map(str::to_string);
    }

    pub(crate) fn apply_call(&mut self, value: &serde_json::Value) -> bool {
        let (Some(revision), Some(started)) = (
            value["callRevision"].as_u64(),
            value["callStartedMs"].as_i64(),
        ) else {
            return false;
        };
        // An earlier status response can arrive after the call-ended event.
        if revision < self.call_revision || started < 0 {
            return false;
        }
        self.call_revision = revision;
        let next = (started > 0).then_some(started);
        if next == self.call_started_ms {
            return false;
        }
        self.call_started_ms = next;
        self.call_seconds = self.elapsed(crate::state::now_unix_ms());
        true
    }

    /// The hosted Discord reports a call in progress.
    pub(crate) fn in_call(&self) -> bool {
        self.call_started_ms.is_some()
    }

    fn elapsed(&self, now_ms: i64) -> u64 {
        self.call_started_ms
            .map_or(0, |start| now_ms.saturating_sub(start).max(0) as u64 / 1000)
    }

    pub(crate) fn tick_call(&mut self, visible: bool, now: f64, tx: &mut Tx) -> bool {
        if !visible || self.call_started_ms.is_none() {
            tx.cancel_wake(CALL_WAKE);
            return false;
        }
        self.tick_call_at(now, crate::state::now_unix_ms(), tx)
    }

    pub(crate) fn tick_call_at(&mut self, now: f64, wall: i64, tx: &mut Tx) -> bool {
        let elapsed = self.elapsed(wall);
        let until = 1000
            - wall
                .saturating_sub(self.call_started_ms.unwrap_or(wall))
                .rem_euclid(1000);
        tx.wake_at_key(CALL_WAKE, now + until as f64 / 1000.0);
        std::mem::replace(&mut self.call_seconds, elapsed) != elapsed
    }

    fn call_time(&self) -> String {
        let t = self.call_seconds;
        if t >= 3600 {
            format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
        } else {
            format!("{:02}:{:02}", t / 60, t % 60)
        }
    }

    pub(crate) fn can_draw_call(&self) -> bool {
        self.hosting() && self.running && self.in_call()
    }

    pub(crate) fn call_min_width(
        &self,
        s: &AppState,
        messages: Option<crate::today::Messages<'_>>,
    ) -> f32 {
        let gap = exo_kit::CAPTION_BUTTON_GAP;
        let controls = if s.discord_voice.controls_available(true) {
            crate::discord_voice::VOICE_W + gap
        } else {
            0.0
        };
        2.0 * exo_kit::CAPTION_CAPSULE_PAD
            + controls
            + messages.map_or(0.0, |m| m.unread_button_width() + gap)
            + self.timer_width()
    }

    fn timer_width(&self) -> f32 {
        rune::text::advance(
            &self.call_time(),
            exo_kit::type_tabular(exo_kit::type_detail()),
        )
        .ceil()
    }

    pub(crate) fn call_pill(
        &self,
        s: &AppState,
        available: f32,
        ground: exo_kit::Ground,
        messages: Option<crate::today::Messages<'_>>,
        bar_w: f32,
    ) -> Option<El> {
        use crate::discord_voice::{VOICE_W, call_people, voice_controls};
        use crate::today::{activity_capsule, swap_content};
        use exo_kit::{CAPTION_CAPSULE_PAD, SPACE_4};
        if !self.can_draw_call() {
            return None;
        }
        let open = s.today.messages_open && messages.is_some();
        let width = if open {
            available
        } else {
            available.min(480.0)
        };
        let buttons = voice_controls(s, true, ground);
        let tight = width < 210.0;
        let gap = if tight { 2.0 } else { SPACE_4 };
        let capsule_pad = CAPTION_CAPSULE_PAD;
        let voice_w = if buttons.is_some() {
            VOICE_W + gap
        } else {
            0.0
        };
        let time = self.call_time();
        let preview = messages.is_some_and(|m| m.preview) || open;
        let room = width - 2.0 * capsule_pad - voice_w;
        let details =
            !open && (s.discord_voice.channel.is_some() || s.discord_voice.people.len() >= 2);
        let open_pad = (8.0 - gap).max(0.0);
        let font = if tight {
            let base = exo_kit::type_tabular(exo_kit::type_detail());
            let font = rune::TextStyle { size: 12.0, ..base };
            let capacity = if messages.is_some() && !open {
                (room - gap - 24.0 - open_pad).max(0.0)
            } else {
                f32::INFINITY
            };
            let wanted = rune::text::advance(&time, font).ceil();
            if capacity > 0.0 && wanted > capacity {
                let size = (12.0 * capacity / wanted).clamp(8.0, 12.0);
                rune::TextStyle { size, ..font }
            } else {
                font
            }
        } else {
            exo_kit::type_tabular(exo_kit::type_label())
        };
        let time_w = rune::text::advance(&time, font).ceil();
        let after_controls = (room - gap - time_w).max(0.0);
        let mut message_w = 0.0;
        let mut message_count_only = false;
        let mut show_message = messages.is_some();
        let message = messages.and_then(|m| {
            let count = m.count_button_width();
            if preview && after_controls >= crate::today::BANNER_MIN_W {
                let width = after_controls.min(m.width(s).max(crate::today::BANNER_MIN_W));
                message_w = width;
                return Some(m.button(s, ground, width, true, false));
            }
            if after_controls < count + open_pad && bar_w < crate::today::MIN_WINDOW_W {
                show_message = false;
                return None;
            }
            message_w = count;
            message_count_only = true;
            Some(m.button(s, ground, count, true, true))
        });
        let header = rune::row().w_full().gap(gap).center_y().children(message);
        let space = if show_message {
            room - message_w - gap
        } else {
            room
        };
        let title = s
            .discord_voice
            .channel
            .as_ref()
            .map(|c| c.name.as_str())
            .filter(|name| !name.trim().is_empty());
        let label = match title {
            Some(name) => format!("In call in {name}, {time}. Open Discord"),
            None => format!("In call, {time}. Open Discord"),
        };
        let show_channel = (!preview || (details && message_w >= crate::today::BANNER_MIN_W))
            && space >= time_w + 40.0;
        let people = (show_channel && details && space >= time_w + 184.0)
            .then(|| call_people(s, 4))
            .flatten();
        let key = crate::bar_modules::Id::Call.focus();
        let (enter, exit) = exo_kit::hover_mark_anim();
        let open = rune::row()
            .key(key)
            .focus_return(key)
            .h(exo_kit::CAPTION_BUTTON_HEIGHT)
            .grow(1.0)
            .w(0.0)
            .min_w(0.0)
            .center_y()
            .gap(gap)
            .pl(if message_count_only { open_pad } else { 0.0 })
            .radius(exo_kit::RADIUS_PILL)
            .hover(exo_kit::hover_fill())
            .press(exo_kit::pressed_fill())
            .hover_motion(enter, exit)
            .press_motion(enter, exit)
            .motion(exo_kit::MOTION_FAST)
            .children(show_channel.then(|| {
                let wide = space >= time_w + 80.0;
                swap_content(
                    rune::row()
                        .key("discord-channel")
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .center_y()
                        .gap(SPACE_4)
                        .children(exo_kit::store_logo_mono("discord", 16.0, FG))
                        .child(
                            el().key("discord-call-live")
                                .size(6.0, 6.0)
                                .radius(3.0)
                                .fill(exo_kit::good()),
                        )
                        .children(wide.then(|| {
                            text(title.unwrap_or("In call").to_owned())
                                .key("discord-call-label")
                                .font(rune::TextStyle {
                                    weight: exo_kit::type_control().weight,
                                    ..exo_kit::type_label()
                                })
                                .color(FG)
                                .truncate()
                                .min_w(0.0)
                                .grow(1.0)
                        }))
                        .children(people),
                )
            }))
            .child(
                text(time)
                    .key("discord-call-time")
                    .font(font)
                    .color(ground.detail_ink()),
            )
            .role("button")
            .label(label.clone())
            .help(label)
            .focusable(true)
            .hit()
            .cursor(rune::Cursor::Pointer)
            .on_press(|s: &mut AppState, tx: &mut Tx| {
                s.close_palette();
                s.close_context_menu();
                s.switch_room_guarded(crate::state::Room::Discord, false, Some(tx));
            });
        let header = header
            .children(Some(exo_kit::focus_rings(open, exo_kit::RADIUS_PILL)))
            .children(buttons.map(|buttons| {
                rune::row()
                    .key("discord-voice-controls")
                    .w(VOICE_W)
                    .center_y()
                    .gap(SPACE_4)
                    .children(buttons)
            }));
        Some(activity_capsule(
            s,
            "discord-call",
            width,
            ground,
            crate::bar_modules::Id::Call.menu(header),
            messages.is_some(),
        ))
    }

    /// Once a second while the tab is on screen or the visible shell awaits startup. Asks
    /// without changing anything here: the answer comes back as its own state change.
    pub fn tick(&mut self, s: &mut AppState, now: f64, tx: &mut Tx) {
        let on_tab = s.window_visible && s.room == crate::state::Room::Discord;
        if self.generation != s.rpc_generation {
            self.generation = s.rpc_generation;
            self.last_poll = 0.0;
            self.refresh = true;
        }
        let waiting = s.window_visible && self.in_call() && !self.can_draw_call();
        let active = on_tab || waiting;
        let entered = (on_tab && !self.on_tab) || (waiting && !self.waiting_for_call);
        self.on_tab = on_tab;
        self.waiting_for_call = waiting;
        if !self.asked || self.refresh || waiting {
            if entered || self.last_poll == 0.0 {
                self.unanswered = 0;
            }
            #[cfg(windows)]
            let connected = s.rpc.is_some();
            #[cfg(not(windows))]
            let connected = false;
            if !s.window_visible || !connected || (!active && self.unanswered >= 2) {
                tx.cancel_wake(DISCOVERY_WAKE);
                return;
            }
            let mut due = if self.last_poll == 0.0 {
                0.5
            } else {
                self.last_poll + discovery_retry(self.unanswered)
            };
            if now >= due {
                if self.last_poll != 0.0 && !entered {
                    self.unanswered = self.unanswered.saturating_add(1);
                }
                self.poll(s, now);
                due = now + discovery_retry(self.unanswered);
            }
            if active || self.last_poll == 0.0 {
                tx.wake_at_key(DISCOVERY_WAKE, due);
            } else {
                tx.cancel_wake(DISCOVERY_WAKE);
            }
            return;
        }
        tx.cancel_wake(DISCOVERY_WAKE);
        let interested = on_tab || (s.window_visible && self.phase == "starting");
        if !interested || now - self.last_poll < 1.0 {
            return;
        }
        self.poll(s, now);
    }

    /// The tab came on screen (or went away): tell the host, which positions or hides the guest.
    pub fn set_visible(&mut self, s: &mut AppState, visible: bool) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if !self.asked {
            return;
        }
        if visible {
            if let Some(rect) = self.reported {
                self.send_bounds(s, rect);
            }
        } else {
            self.send_hide(s);
        }
    }

    /// Exo's window was rebuilt (reopening from the tray makes a new one): the host follows the
    /// new window, or it would keep the guest hidden behind the old one.
    pub fn window_changed(&mut self, s: &mut AppState) {
        if self.visible
            && self.asked
            && self.enabled
            && let Some(rect) = self.reported
        {
            self.send_bounds(s, rect);
        }
    }

    pub fn blocked(&mut self, s: &mut AppState) {
        self.bottom_inset = None;
        self.reported = None;
        self.visible = false;
        if self.asked && self.enabled {
            self.send_hide(s);
        }
    }

    pub fn exposed(&mut self, s: &mut AppState, bottom_inset: f32) {
        if self
            .stage_rect
            .is_some_and(|(_, previous)| bottom_inset > previous)
        {
            self.set_visible(s, false);
        }
        self.bottom_inset = Some(bottom_inset);
        self.present(s);
    }

    pub fn report_stage(&mut self, s: &mut AppState, rect: [f32; 4], bottom_inset: f32) {
        self.stage_rect = Some((rect, bottom_inset));
        self.present(s);
    }

    fn present(&mut self, s: &mut AppState) {
        let Some(([x, y, w, h], bottom_inset)) = self.stage_rect else {
            return;
        };
        if self.bottom_inset != Some(bottom_inset) {
            return;
        }
        let scale = s.window_scale();
        let left = (x * scale).round() as i32;
        let top = (y * scale).round() as i32;
        let right = ((x + w) * scale).round() as i32;
        let bottom = ((y + h) * scale).round() as i32;
        let rect = [left, top, (right - left).max(1), (bottom - top).max(1)];
        let changed = self.reported != Some(rect);
        self.reported = Some(rect);
        if !self.visible {
            self.set_visible(s, s.window_visible);
        } else if changed && self.asked && self.enabled {
            self.send_bounds(s, rect);
        }
    }

    #[cfg(windows)]
    fn send_bounds(&mut self, s: &mut AppState, rect: [i32; 4]) {
        if s.rpc.is_none() {
            return;
        }
        let hwnd = s.pc.owner_hwnd as i64;
        s.call_host_async::<serde_json::Value, _>(
            "discord.host.bounds",
            serde_json::json!({ "x": rect[0], "y": rect[1], "w": rect[2], "h": rect[3], "hwnd": hwnd }),
            |_: &mut AppState, _| {},
        );
    }

    #[cfg(not(windows))]
    fn send_bounds(&mut self, _s: &mut AppState, _rect: [i32; 4]) {}

    #[cfg(windows)]
    fn send_hide(&mut self, s: &mut AppState) {
        if s.rpc.is_none() {
            return;
        }
        s.call_host_async::<serde_json::Value, _>(
            "discord.host.hide",
            serde_json::json!({}),
            |_: &mut AppState, _| {},
        );
    }

    #[cfg(not(windows))]
    fn send_hide(&mut self, _s: &mut AppState) {}

    /// The tab's Open Discord: the user quit it, or it was never found.
    pub fn open(&mut self, s: &mut AppState) {
        #[cfg(windows)]
        {
            if s.rpc.is_none() {
                return;
            }
            s.call_host_async::<serde_json::Value, _>(
                "discord.host.open",
                serde_json::json!({}),
                |s: &mut AppState, res: Result<serde_json::Value, String>| {
                    if res.is_ok() {
                        s.discord_host.phase = "starting".to_string();
                        s.discord_host.last_poll = 0.0;
                    }
                },
            );
        }
        #[cfg(not(windows))]
        {
            let _ = s;
        }
    }

    /// A legacy opt-out stays off until Open Discord is pressed.
    pub fn enable(&mut self, s: &mut AppState) {
        #[cfg(windows)]
        if s.rpc.is_some() {
            s.call_host_async::<serde_json::Value, _>(
                "discord.host.configure",
                serde_json::json!({"enabled": true}),
                |s: &mut AppState, reply: Result<serde_json::Value, String>| {
                    let host = &mut s.discord_host;
                    if let Ok(reply) = reply
                        && reply["ok"] == true
                        && let Some(phase) =
                            reply["status"]["phase"].as_str().filter(|p| !p.is_empty())
                    {
                        host.enabled = true;
                        host.phase = phase.to_string();
                        if let Some(found) = reply["status"]["appFound"].as_bool() {
                            host.found = found;
                        }
                    }
                    host.last_poll = 0.0;
                },
            );
        }
        #[cfg(not(windows))]
        let _ = s;
    }
}

pub fn discover_on_entry(s: &mut AppState) {
    #[cfg(windows)]
    if matches!(s.discord_host.phase.as_str(), "notInstalled" | "failed") && s.rpc.is_some() {
        s.call_host_async::<serde_json::Value, _>(
            "discord.host.status",
            serde_json::json!({ "rediscover": true }),
            |_: &mut AppState, _| {},
        );
    }
    #[cfg(not(windows))]
    let _ = s;
}

/// The Discord tab when the guest's own window is what the user sees.
pub fn view(s: &AppState, bottom_inset: f32) -> El {
    let hosted = &s.discord_host;
    let phase = if hosted.asked && !hosted.enabled {
        "off"
    } else {
        hosted.phase_or("finding")
    };

    let ready = phase == "ready";
    let room = el().w_full().h_full();
    let stage = stage_rect(bottom_inset).key("discord-host-stage").fill(BG);

    if ready {
        return room.child(stage);
    }

    let (title, detail, actions): (&str, String, Vec<El>) = match phase {
        "off" => (
            "Discord hosting is off",
            "Use your desktop app and existing account.".to_string(),
            vec![
                exo_kit::Btn::primary("discord-host-enable", "Open Discord")
                    .on_press(|s: &mut AppState| s.enable_discord_host()),
            ],
        ),
        "starting" => ("Opening Discord…", String::new(), Vec::new()),
        "notInstalled" => (
            "Discord isn't installed",
            "Install the desktop app to use Discord here.".to_string(),
            vec![
                exo_kit::Btn::primary("discord-host-get", "Get Discord")
                    .on_press(|s: &mut AppState| s.wp4_open_url("https://discord.com/download")),
            ],
        ),
        "guestQuit" => (
            "Discord is closed",
            "Open the desktop app to return to your conversations.".to_string(),
            vec![
                exo_kit::Btn::primary("discord-host-open", "Open Discord")
                    .on_press(|s: &mut AppState| s.open_discord_guest()),
            ],
        ),
        "failed" => (
            "Discord didn't open",
            hosted
                .message
                .clone()
                .unwrap_or_else(|| "Its window did not come up.".to_string()),
            vec![
                exo_kit::Btn::primary("discord-host-open", "Try again")
                    .on_press(|s: &mut AppState| s.open_discord_guest()),
            ],
        ),
        _ => ("Opening Discord…", String::new(), Vec::new()),
    };

    let active = hosted.call_started_ms.is_some();
    let tone = if active {
        exo_kit::good()
    } else {
        exo_kit::hex(0xc1b5ff, 1.0)
    };
    let symbol = if active {
        exo_kit::icon_phone_filled(32.0, tone)
    } else {
        exo_kit::icon_chat(32.0, tone)
    };
    let mut content = col()
        .key(format!("discord-host-{phase}"))
        .role("group")
        .label(title)
        .w_full()
        .max_w(exo_kit::scaled(520.0))
        .items_center()
        .gap(exo_kit::scaled(SPACE_12))
        .child(
            el().size(72.0, 72.0)
                .radius(exo_kit::RADIUS_PILL)
                .fill(tone.alpha(0.10))
                .center()
                .a11y_hidden()
                .child(symbol),
        )
        .child(
            text(title)
                .role("heading")
                .font(exo_kit::type_page_title())
                .color(FG)
                .mt(exo_kit::scaled(exo_kit::SPACE_12))
                .wrap(),
        );
    if !detail.is_empty() {
        content = content.child(
            text(detail)
                .font(exo_kit::type_body_on_art())
                .color(exo_kit::fg_secondary_on_glass())
                .max_w(exo_kit::scaled(480.0))
                .wrap(),
        );
    }
    if !actions.is_empty() {
        content = content.child(
            rune::row()
                .mt(exo_kit::scaled(exo_kit::SPACE_16))
                .children(actions),
        );
    }
    room.child(
        stage.child(
            col()
                .w_full()
                .h_full()
                .px(exo_kit::SPACE_24)
                .py(exo_kit::SPACE_24)
                .center()
                .child(content),
        ),
    )
}

pub fn stage_rect(bottom_inset: f32) -> El {
    el().pin(
        Some(0.0),
        Some(exo_kit::TOP_BAR_ROOM_INSET),
        Some(0.0),
        Some(bottom_inset),
    )
}

#[cfg(test)]
mod discovery_tests {
    use super::*;

    #[test]
    fn an_unanswered_host_is_asked_less_and_less_often() {
        let gaps: Vec<f64> = (0..7).map(discovery_retry).collect();
        assert_eq!(gaps, vec![2.0, 4.0, 8.0, 16.0, 30.0, 30.0, 30.0]);
    }
}
