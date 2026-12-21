use crate::state::{AppState, HostStatus, InputMode};
use exo_kit::{
    Btn, RADIUS_PILL, Segmented, SelectMenuSpec, SelectOption, SelectTrigger, Switch, bad,
    fg_secondary, select_menu_layers, select_trigger,
};
use exo_rpc::{
    ActionResult, CaptureStatusReply, METHOD_CAPTURE_ACT, METHOD_CAPTURE_SETTINGS,
    METHOD_SHELL_PICK_FOLDER, PickFolderReply, format_duration_ms,
};
use rune::{Align, El, Tx, el};
use serde_json::json;

pub const CAPTURES_LAST_SEEN_PREF: &str = "capturesLastSeen";

pub(crate) fn parse_iso_utc_100ns(raw: &str) -> Option<i128> {
    let s = raw.trim();
    if s.len() < 10 || !s.is_ascii() {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let parse_digits = |slice: &str| -> Option<i128> {
        if slice.is_empty() || !slice.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        slice.parse().ok()
    };
    let year: i32 = parse_digits(&s[0..4])?.try_into().ok()?;
    let month: u32 = parse_digits(&s[5..7])?.try_into().ok()?;
    let day: u32 = parse_digits(&s[8..10])?.try_into().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let max_day = exo_rpc::local_time::days_in_month(year, month);
    if !(1..=max_day).contains(&day) {
        return None;
    }
    let days = i128::from(exo_rpc::local_time::civil_to_days(year, month, day));
    if s.len() == 10 {
        return days.checked_mul(864_000_000_000);
    }
    if !matches!(bytes[10], b'T' | b't' | b' ') || s.len() < 19 {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let hour = parse_digits(&s[11..13])?;
    let min = parse_digits(&s[14..16])?;
    let sec = parse_digits(&s[17..19])?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&min) || !(0..=60).contains(&sec) {
        return None;
    }
    let mut rest = &s[19..];
    let mut ticks_100ns: i128 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_len = after_dot.bytes().take_while(|b| b.is_ascii_digit()).count();
        let frac = &after_dot[..frac_len];
        if !frac.is_empty() {
            let mut scaled = 0i128;
            for idx in 0..7 {
                let digit = frac
                    .as_bytes()
                    .get(idx)
                    .map(|b| i128::from(b - b'0'))
                    .unwrap_or(0);
                scaled = scaled * 10 + digit;
            }
            ticks_100ns = scaled;
        }
        rest = &after_dot[frac_len..];
    }
    let tz_offset_100ns: i128 = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else if let Some(sign_byte) = rest.as_bytes().first().copied()
        && (sign_byte == b'+' || sign_byte == b'-')
    {
        let sign = if sign_byte == b'+' { 1i128 } else { -1i128 };
        let tz = &rest[1..];
        let (th, tm) = if let Some((h, m)) = tz.split_once(':') {
            (parse_digits(h)?, parse_digits(m)?)
        } else if tz.len() == 4 {
            (parse_digits(&tz[0..2])?, parse_digits(&tz[2..4])?)
        } else {
            return None;
        };
        if !(0..=23).contains(&th) || !(0..=59).contains(&tm) {
            return None;
        }
        sign.checked_mul(th.checked_mul(3600)?.checked_add(tm.checked_mul(60)?)?)?
            .checked_mul(10_000_000)?
    } else {
        return None;
    };
    let day_100ns = days.checked_mul(864_000_000_000)?;
    let time_100ns = (hour * 3600 + min * 60 + sec).checked_mul(10_000_000)?;
    day_100ns
        .checked_add(time_100ns)?
        .checked_add(ticks_100ns)?
        .checked_sub(tz_offset_100ns)
}

#[derive(Debug)]
struct CaptureWrite {
    row_key: &'static str,
    patch: serde_json::Value,
    undo: serde_json::Value,
}

#[derive(Debug, Default)]
pub struct CapturesUiState {
    writes: std::collections::VecDeque<CaptureWrite>,
    pub(crate) settings_revision: u64,
    pub settings_open_choice: Option<String>,
    pub settings_row_error: Option<(String, String)>,
    pub listening_hotkey: Option<String>,
    pub(crate) saved_hotkey: Option<(&'static str, f64)>,
    pub picking_folder: bool,
    pub recording_since: Option<(std::time::Instant, f64)>,
    pub recording_shown_secs: Option<u64>,
    pub said_hotkeys: Vec<&'static str>,
    pub said_error: Option<String>,
    pub open: bool,
    pub tab: String,
    pub game_filter: Option<String>,
    pub selected_id: Option<String>,
    pub(crate) clips: crate::capture_jobs::ClipTools,
    pub list: Option<exo_rpc::CaptureListReply>,
    pub list_kind: String,
    pub catalog_folder: Option<String>,
    pub capture_folder_gen: u64,
    pub list_gen: u64,
    pub screen_inactive: bool,
    pub unseen_count: usize,
    pub unseen_count_gen: u64,
    pub loading: bool,
    pub loading_more: bool,
    pub list_failed: bool,
    pub view_width: f32,
    pub next_poll: Option<std::time::Instant>,
    pub overlay: Option<crate::captures_viewer::CaptureOverlay>,
    /// The one question a dirty editor asks, with the one destination it will
    /// apply. There is no second place a destination can wait.
    pub prompt: Option<crate::captures_viewer::PromptState>,
    /// Pre-visit watermark for the open Captures page: entries created after
    /// this timestamp are highlighted as New during the current visit.
    pub visit_highlight_after: Option<Option<i128>>,
    /// Capture ids explicitly opened during the current visit so their New pill
    /// clears immediately while other unseen entries stay highlighted.
    pub dismissed_highlights: std::collections::HashSet<String>,
    pub decode_gen: u64,
    pub decode_pending: Option<crate::captures_viewer::PendingDecode>,
    pub decode_worker: Option<crate::captures_viewer::DecodeWorker>,
    pub save_gen: u64,
    pub next_editor_id: u64,
    pub text_read: Option<crate::captures_viewer::TextRead>,
    pub save_worker: Option<crate::captures_viewer::SaveWorker>,
    pub save_jobs: Vec<crate::captures_viewer::SaveOpId>,
    pub save_uploads: Vec<crate::captures_viewer::SaveUpload>,
    /// The destination an accepted Save answer will run once it lands. It is
    /// keyed by its save, so a later reply or prompt can never redirect it.
    pub open_pending_after_save: Option<crate::captures_viewer::PendingAfterSave>,
    pub fullscreen_exit_requests: u64,
    #[cfg(test)]
    pub test_save_uploads: Vec<serde_json::Value>,
    /// A test holds the decode reply so the 2x2 placeholder state is a fixed
    /// fact rather than a race against a fast decoder.
    #[cfg(test)]
    pub hold_decode_in_tests: bool,
}

impl CapturesUiState {
    /// Whether the one question is up.
    pub fn prompt_open(&self) -> bool {
        self.prompt.is_some()
    }

    /// The room or conversation the visible question is asking about.
    pub fn prompt_nav(&self) -> Option<&crate::captures_viewer::PendingNav> {
        match self.prompt.as_ref().map(|p| &p.destination) {
            Some(crate::captures_viewer::Destination::Nav(nav)) => Some(nav),
            _ => None,
        }
    }
}

pub(crate) fn recording_elapsed_ms(s: &AppState) -> Option<f64> {
    let (since, at_ms) = s.media.captures_ui.recording_since?;
    Some(at_ms + since.elapsed().as_secs_f64() * 1000.0)
}

pub(crate) fn recording_elapsed_label(s: &AppState) -> String {
    format_duration_ms(recording_elapsed_ms(s).unwrap_or(0.0))
}

pub(crate) fn capture_key_hint(s: &AppState, action: &str) -> String {
    let cfg = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.settings.as_ref());
    let (keys, fallback) = match action {
        "saveReplay" => (cfg.map(|c| c.save_replay_keys.as_str()), "Ctrl+Alt+F10"),
        "record" => (cfg.map(|c| c.record_keys.as_str()), "Ctrl+Alt+F9"),
        _ => (cfg.map(|c| c.snip_keys.as_str()), "Ctrl+Alt+F8"),
    };
    let taken = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.state.as_ref())
        .is_some_and(|l| {
            l.running
                && !match action {
                    "saveReplay" => l.hotkeys.save_replay,
                    "record" => l.hotkeys.record,
                    _ => l.hotkeys.snip,
                }
        });
    if taken {
        return "Keys in use".into();
    }
    keys_label(keys.unwrap_or(fallback)).replace(" + ", " ")
}

fn keys_label(raw: &str) -> String {
    raw.split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| match p {
            "PrintScreen" | "PrtSc" => "Print Screen",
            "PageUp" | "PgUp" => "Page Up",
            "PageDown" | "PgDn" => "Page Down",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn hotkey_key_name(key: &rune::Key) -> Option<String> {
    let typed = |ch: char| {
        if ch == ' ' {
            Some("Space".to_string())
        } else if ch.is_ascii_alphanumeric() {
            Some(ch.to_ascii_uppercase().to_string())
        } else {
            None
        }
    };
    match key {
        rune::Key::Text(t) => typed(t.chars().next()?),
        rune::Key::Command(ch) => typed(*ch),
        rune::Key::Function(n) if (1..=24).contains(n) => Some(format!("F{n}")),
        rune::Key::Delete => Some("Delete".into()),
        rune::Key::Insert => Some("Insert".into()),
        rune::Key::Home => Some("Home".into()),
        rune::Key::End => Some("End".into()),
        rune::Key::PageUp => Some("PageUp".into()),
        rune::Key::PageDown => Some("PageDown".into()),
        rune::Key::Pause => Some("Pause".into()),
        rune::Key::ScrollLock => Some("ScrollLock".into()),
        _ => None,
    }
}

pub fn hotkey_combo(ev: &rune::KeyEvent) -> Option<String> {
    let key = hotkey_key_name(&ev.key)?;
    let mut parts = Vec::new();
    if ev.mods.ctrl {
        parts.push("Ctrl");
    }
    if ev.mods.alt {
        parts.push("Alt");
    }
    if ev.mods.shift {
        parts.push("Shift");
    }
    if ev.mods.logo {
        parts.push("Win");
    }
    parts.push(&key);
    Some(parts.join("+"))
}

impl CapturesUiState {
    pub(crate) fn stop_listening(&mut self) -> bool {
        let Some(field) = self.listening_hotkey.take() else {
            return false;
        };
        if self
            .settings_row_error
            .as_ref()
            .is_some_and(|(key, _)| *key == field)
        {
            self.settings_row_error = None;
        }
        true
    }

    pub(crate) fn saving_settings(&self) -> bool {
        !self.writes.is_empty()
    }
}

impl AppState {
    pub(crate) fn note_capture_state(&mut self, live: &exo_rpc::CaptureLiveState) {
        let ui = &mut self.media.captures_ui;
        if live.recording {
            let at_ms = live.recording_ms.unwrap_or(0.0).max(0.0);
            let drifted = ui.recording_since.is_none_or(|(since, was)| {
                (was + since.elapsed().as_secs_f64() * 1000.0 - at_ms).abs() > 1500.0
            });
            if drifted {
                ui.recording_since = Some((std::time::Instant::now(), at_ms));
            }
        } else {
            ui.recording_since = None;
            ui.recording_shown_secs = None;
        }
        let mut say: Vec<String> = Vec::new();
        if live.running {
            let cfg = self
                .media
                .capture_status
                .as_ref()
                .and_then(|st| st.settings.as_ref());
            for (name, label, ok, keys) in [
                (
                    "saveReplay",
                    "Save replay",
                    live.hotkeys.save_replay,
                    cfg.map(|c| c.save_replay_keys.clone()),
                ),
                (
                    "record",
                    "Record",
                    live.hotkeys.record,
                    cfg.map(|c| c.record_keys.clone()),
                ),
                (
                    "snip",
                    "Screenshot",
                    live.hotkeys.snip,
                    cfg.map(|c| c.snip_keys.clone()),
                ),
            ] {
                let ui = &mut self.media.captures_ui;
                if ok {
                    ui.said_hotkeys.retain(|n| *n != name);
                } else if !ui.said_hotkeys.contains(&name) {
                    ui.said_hotkeys.push(name);
                    let keys = keys
                        .map(|k| keys_label(&k))
                        .filter(|k| !k.is_empty())
                        .unwrap_or_else(|| "its keys".into());
                    say.push(format!(
                        "Another app already uses {keys}, so {label} has no shortcut. Pick other keys in Capture settings."
                    ));
                }
            }
        }
        let ui = &mut self.media.captures_ui;
        match live.error.as_deref().filter(|e| !e.trim().is_empty()) {
            Some(error) if ui.said_error.as_deref() != Some(error) => {
                ui.said_error = Some(error.to_string());
                say.push(error.to_string());
            }
            Some(_) => {}
            None => ui.said_error = None,
        }
        for text in say {
            self.capture_error("top-capture-btn", "Capture failed", text);
        }
    }

    pub fn capture_tick(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.captures_poll(tx);
        let clock = self.capture_clock_tick(now, tx);
        let video = self.capture_viewer_tick(now, tx);
        clock || video
    }

    fn capture_clock_tick(&mut self, _now: f64, tx: &mut Tx) -> bool {
        let live = self
            .media
            .capture_status
            .as_ref()
            .and_then(|st| st.state.as_ref());
        let recording_ms = live.filter(|l| l.recording).map(|l| l.recording_ms);
        let ui = &mut self.media.captures_ui;
        let Some(at_ms) = recording_ms else {
            ui.recording_since = None;
            ui.recording_shown_secs = None;
            tx.cancel_wake(crate::state::WAKE_CAPTURE_CLOCK);
            return false;
        };
        if !self.chrome.window_focused {
            tx.cancel_wake(crate::state::WAKE_CAPTURE_CLOCK);
            return false;
        }
        if ui.recording_since.is_none() {
            ui.recording_since = Some((std::time::Instant::now(), at_ms.unwrap_or(0.0).max(0.0)));
        }
        let Some(ms) = recording_elapsed_ms(self) else {
            return false;
        };
        let secs = (ms / 1000.0).floor().max(0.0) as u64;
        let until_next = (((secs + 1) as f64 * 1000.0 - ms) / 1000.0).clamp(0.02, 1.0);
        tx.wake_after_key(
            crate::state::WAKE_CAPTURE_CLOCK,
            std::time::Duration::from_secs_f64(until_next),
        );
        let ui = &mut self.media.captures_ui;
        if ui.recording_shown_secs == Some(secs) {
            return false;
        }
        ui.recording_shown_secs = Some(secs);
        true
    }

    pub fn capture_reveal(&mut self, id: &str) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            exo_rpc::METHOD_CAPTURE_REVEAL,
            json!({ "id": id }),
            |s, res: Result<ActionResult, String>| {
                let failed = match res {
                    Ok(r) if r.ok => None,
                    Ok(r) => Some(
                        r.message
                            .unwrap_or_else(|| "Exo couldn’t open the captures folder.".into()),
                    ),
                    Err(_) => Some("Exo couldn’t open the captures folder.".to_string()),
                };
                if let Some(text) = failed {
                    s.capture_error("captures-reveal", "Couldn't open", text);
                }
            },
        );
        #[cfg(not(windows))]
        let _ = id;
    }

    pub fn captures_last_seen_100ns(&self) -> Option<i128> {
        let val = self.settings.ui_prefs.get(CAPTURES_LAST_SEEN_PREF)?;
        if let Some(s) = val.as_str() {
            parse_iso_utc_100ns(s)
        } else {
            val.as_i64().map(|ms| i128::from(ms) * 10_000)
        }
    }

    #[cfg(test)]
    pub fn unseen_capture_count(&self) -> usize {
        self.media.captures_ui.unseen_count
    }

    pub fn refresh_capture_unseen_count(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let generation = self.media.captures_ui.unseen_count_gen.wrapping_add(1);
        self.media.captures_ui.unseen_count_gen = generation;
        let since = self
            .settings
            .ui_prefs
            .get(CAPTURES_LAST_SEEN_PREF)
            .and_then(|v| {
                v.as_str()
                    .map(str::trim)
                    .filter(|s| parse_iso_utc_100ns(s).is_some())
                    .map(str::to_string)
                    .or_else(|| v.as_i64().map(|ms| ms.to_string()))
            });
        let params = match since {
            Some(ts) => json!({ "since": ts }),
            None => json!({}),
        };
        #[cfg(windows)]
        self.call_host_async(
            exo_rpc::METHOD_CAPTURE_UNSEEN_COUNT,
            params,
            move |s, res: Result<exo_rpc::CaptureUnseenCountReply, String>| {
                if let Ok(reply) = res {
                    s.apply_capture_unseen_count(generation, reply);
                }
            },
        );
        #[cfg(not(windows))]
        let _ = params;
    }

    pub(crate) fn apply_capture_unseen_count(
        &mut self,
        generation: u64,
        reply: exo_rpc::CaptureUnseenCountReply,
    ) {
        if !reply.ok || generation != self.media.captures_ui.unseen_count_gen {
            return;
        }
        self.media.captures_ui.unseen_count = reply.count;
    }

    #[cfg(test)]
    pub(crate) fn set_test_host_unseen_count(&mut self, count: usize) {
        let generation = self.media.captures_ui.unseen_count_gen;
        self.apply_capture_unseen_count(
            generation,
            exo_rpc::CaptureUnseenCountReply { ok: true, count },
        );
    }

    pub fn is_capture_highlighted(&self, item: &exo_rpc::CaptureItemDto) -> bool {
        let Some(after) = self.media.captures_ui.visit_highlight_after else {
            return false;
        };
        if self
            .media
            .captures_ui
            .dismissed_highlights
            .contains(&item.id)
        {
            return false;
        }
        let Some(created) = parse_iso_utc_100ns(&item.saved_at) else {
            return false;
        };
        match after {
            Some(last_seen) => created > last_seen,
            None => true,
        }
    }

    pub(crate) fn captures_page_visible(&self) -> bool {
        self.media.captures_ui.open
            && self.room == crate::state::Room::Library
            && !self.capture_overlay_open()
            && !self.has_blocking_modal_for_snip()
            && self.chrome.window_focused
            && !self.media.captures_ui.screen_inactive
    }

    pub fn set_captures_last_seen(&mut self, ts: &str) {
        let trimmed = ts.trim();
        if parse_iso_utc_100ns(trimmed).is_none() {
            return;
        }
        self.media.captures_ui.unseen_count_gen =
            self.media.captures_ui.unseen_count_gen.wrapping_add(1);
        self.settings
            .ui_prefs
            .insert(CAPTURES_LAST_SEEN_PREF.into(), json!(trimmed));
        #[cfg(windows)]
        if self.status != HostStatus::Standalone
            && let Some(rpc) = self.rpc.clone()
        {
            rpc.call_raw(
                exo_rpc::METHOD_SETTINGS_SET,
                &json!({ "uiPrefs": { CAPTURES_LAST_SEEN_PREF: trimmed } }),
                |_| {},
            );
        }
    }

    pub(crate) fn acknowledge_displayed_captures(&mut self, saved_at: &str) {
        if !self.captures_page_visible() {
            return;
        }
        let previous = self.captures_last_seen_100ns();
        if parse_iso_utc_100ns(saved_at).is_some_and(|next| previous.is_none_or(|prev| next > prev))
        {
            self.media
                .captures_ui
                .visit_highlight_after
                .get_or_insert(previous);
            self.set_captures_last_seen(saved_at);
            self.refresh_capture_unseen_count();
        }
    }

    pub(crate) fn dismiss_capture_highlight(&mut self, id: &str) {
        self.media
            .captures_ui
            .dismissed_highlights
            .insert(id.to_string());
    }

    pub(crate) fn apply_capture_library_changed(&mut self) {
        self.refresh_capture_unseen_count();
        let ui = &mut self.media.captures_ui;
        let reload = ui.open || ui.list.is_some() || ui.loading;
        if !ui.open {
            ui.list = None;
            ui.list_kind.clear();
        }
        if reload {
            self.captures_load();
        }
    }

    pub fn capture_hotkey_key(&mut self, ev: &rune::KeyEvent) -> bool {
        let Some(field) = self.media.captures_ui.listening_hotkey.clone() else {
            return false;
        };
        if !self.settings_open
            || self.pc.settings_section.tab() != crate::settings_state::SettingsSection::InGame
            || !self.pc.settings_query.text.trim().is_empty()
            || !capture_present(self)
            || self
                .media
                .capture_status
                .as_ref()
                .is_none_or(|status| status.settings.is_none())
            || ev.key == rune::Key::Tab
        {
            self.media.captures_ui.stop_listening();
            return false;
        }
        let row_key = match field.as_str() {
            "saveReplayKeys" => "saveReplayKeys",
            "recordKeys" => "recordKeys",
            _ => "snipKeys",
        };
        if ev.key == rune::Key::Escape {
            return self.media.captures_ui.stop_listening();
        }
        if matches!(ev.key, rune::Key::Modifier { pressed: true, .. }) {
            return true;
        }
        let Some(combo) = hotkey_combo(ev) else {
            self.media.captures_ui.settings_row_error = Some((
                field,
                "That key can’t be a shortcut. Try another one.".into(),
            ));
            return true;
        };
        self.media.captures_ui.listening_hotkey = None;
        self.capture_save_settings_patch(row_key, json!({ field: combo }));
        true
    }

    fn refresh_capture_microphones(&self) {
        #[cfg(windows)]
        self.call_host_async::<CaptureStatusReply, _>(
            exo_rpc::METHOD_CAPTURE_STATUS,
            json!({}),
            |s, reply| {
                if let Ok(reply) = reply
                    && reply.ok
                    && let Some(fresh) = reply.settings
                    && let Some(current) = s
                        .media
                        .capture_status
                        .as_mut()
                        .and_then(|st| st.settings.as_mut())
                {
                    current.microphones = fresh.microphones;
                }
            },
        );
    }

    pub fn capture_save_settings_patch(&mut self, row_key: &'static str, patch: serde_json::Value) {
        self.answers.clear(&format!("capture-setting:{row_key}"));
        self.media.captures_ui.settings_row_error = None;
        self.media.captures_ui.settings_open_choice = None;
        if self.reconnecting || matches!(self.status, HostStatus::Connecting | HostStatus::Error(_))
        {
            self.answers.stage(
                format!("capture-setting:{row_key}"),
                exo_kit::Answer::failed("Couldn't save", "Reconnect to Exo to save changes."),
            );
            self.media.captures_ui.settings_row_error =
                Some((row_key.into(), "Reconnect to Exo to save changes.".into()));
            return;
        }
        let undo = self.apply_capture_patch(&patch);
        if self.status == HostStatus::Standalone {
            return;
        }
        let ui = &mut self.media.captures_ui;
        ui.settings_revision = ui.settings_revision.wrapping_add(1);
        ui.writes.push_back(CaptureWrite {
            row_key,
            patch,
            undo,
        });
        if ui.writes.len() == 1 {
            self.send_capture_write();
        }
    }

    fn send_capture_write(&self) {
        #[cfg(windows)]
        if let Some(write) = self.media.captures_ui.writes.front() {
            let generation = self.media.captures_ui.capture_folder_gen;
            self.call_current_host(
                METHOD_CAPTURE_SETTINGS,
                write.patch.clone(),
                move |s, res| {
                    s.finish_capture_write(generation, res.ok());
                },
            );
        }
    }

    fn finish_capture_write(&mut self, generation: u64, reply: Option<CaptureStatusReply>) {
        let mut pending = std::mem::take(&mut self.media.captures_ui.writes);
        let Some(first) = pending.pop_front() else {
            return;
        };
        // Rebase newer edits on the current folder's snapshot, never on a stale reply.
        if generation == self.media.captures_ui.capture_folder_gen {
            for write in pending.iter().rev() {
                self.apply_capture_patch(&write.undo);
            }
            if matches!(first.row_key, "saveReplayKeys" | "recordKeys" | "snipKeys")
                && reply.as_ref().is_some_and(|st| st.ok)
            {
                self.media.captures_ui.saved_hotkey =
                    Some((first.row_key, self.wp4_now_secs() + 1.5));
            }
            self.capture_settings_settled(first.row_key, &first.undo, reply);
        }
        for write in &mut pending {
            write.undo = self.apply_capture_patch(&write.patch);
        }
        self.media.captures_ui.writes = pending;
        self.send_capture_write();
    }

    pub(crate) fn cancel_capture_writes(&mut self) {
        let ui = &mut self.media.captures_ui;
        ui.stop_listening();
        ui.picking_folder = false;
        ui.settings_revision = ui.settings_revision.wrapping_add(1);
        let pending = std::mem::take(&mut ui.writes);
        if let Some(first) = pending.front() {
            self.answers.stage(
                format!("capture-setting:{}", first.row_key),
                exo_kit::Answer::failed(
                    "Couldn't save",
                    "Connection lost. Check this setting after reconnecting.",
                ),
            );
            ui.settings_row_error = Some((
                first.row_key.into(),
                "Connection lost. Check this setting after reconnecting.".into(),
            ));
        }
        for write in pending.into_iter().rev() {
            self.apply_capture_patch(&write.undo);
        }
    }

    pub(crate) fn capture_settings_settled(
        &mut self,
        row_key: &str,
        undo: &serde_json::Value,
        reply: Option<CaptureStatusReply>,
    ) {
        let prev_folder =
            crate::captures_viewer::current_capture_status_folder(self).map(str::to_string);
        let failed = match reply.as_ref() {
            Some(st) if st.ok => None,
            Some(st) => Some(st.message.clone()),
            None => Some(None),
        };
        if let Some(message) = failed {
            self.apply_capture_patch(undo);
            let reason = message.unwrap_or_else(|| "Exo couldn’t save that. Try again.".into());
            self.answers.stage(
                format!("capture-setting:{row_key}"),
                exo_kit::Answer::failed("Couldn't save", &reason),
            );
            self.media.captures_ui.settings_row_error = Some((row_key.into(), reason));
        }
        let Some(st) = reply else {
            return;
        };
        let confirmed_ok = st.ok;
        if confirmed_ok
            && self
                .media
                .captures_ui
                .settings_row_error
                .as_ref()
                .is_some_and(|(row, _)| row == row_key)
        {
            self.answers.clear(&format!("capture-setting:{row_key}"));
            self.media.captures_ui.settings_row_error = None;
        }
        if st.settings.is_some() || st.state.is_some() || st.folder.is_some() {
            self.media.capture_status = Some(st);
        }
        if confirmed_ok
            && let Some(next_folder) =
                crate::captures_viewer::current_capture_status_folder(self).map(str::to_string)
        {
            let status_changed = prev_folder
                .as_deref()
                .is_none_or(|pf| !crate::captures_viewer::same_capture_folder(pf, &next_folder));
            let list_differs = self
                .media
                .captures_ui
                .list
                .as_ref()
                .and_then(|l| l.folder.as_deref())
                .is_some_and(|lf| !crate::captures_viewer::same_capture_folder(lf, &next_folder));
            if status_changed || list_differs {
                self.feedback.failed_tiles.clear();
                let ui = &mut self.media.captures_ui;
                ui.list = None;
                ui.catalog_folder = Some(next_folder);
                ui.clips.reset_selection();
                ui.capture_folder_gen = ui.capture_folder_gen.wrapping_add(1);
                ui.list_kind.clear();
                ui.list_gen = ui.list_gen.wrapping_add(1);
                ui.loading = false;
                ui.loading_more = false;
                ui.list_failed = false;
                self.captures_load();
                self.refresh_capture_unseen_count();
            }
        }
    }

    pub(crate) fn apply_capture_patch(&mut self, patch: &serde_json::Value) -> serde_json::Value {
        let mut undo = serde_json::Map::new();
        let Some(cfg) = self
            .media
            .capture_status
            .as_mut()
            .and_then(|st| st.settings.as_mut())
        else {
            return undo.into();
        };
        let text = |key: &str| patch.get(key).and_then(|v| v.as_str());
        let flag = |key: &str| patch.get(key).and_then(|v| v.as_bool());
        let number = |key: &str| patch.get(key).and_then(|v| v.as_i64());
        for (key, slot) in [
            ("replayMode", &mut cfg.replay_mode),
            ("saveReplayKeys", &mut cfg.save_replay_keys),
            ("recordKeys", &mut cfg.record_keys),
            ("snipKeys", &mut cfg.snip_keys),
            ("microphone", &mut cfg.microphone),
        ] {
            if let Some(v) = text(key) {
                undo.insert(key.into(), std::mem::replace(slot, v.to_string()).into());
            }
        }
        for (key, slot) in [
            ("callVoices", &mut cfg.call_voices),
            ("printScreen", &mut cfg.print_screen),
        ] {
            if let Some(v) = flag(key) {
                undo.insert(key.into(), std::mem::replace(slot, v).into());
            }
        }
        for (key, slot) in [
            ("replaySeconds", &mut cfg.replay_seconds),
            ("keepGb", &mut cfg.keep_gb),
            ("keepDays", &mut cfg.keep_days),
        ] {
            if let Some(v) = number(key) {
                undo.insert(key.into(), std::mem::replace(slot, v as i32).into());
            }
        }
        undo.into()
    }

    pub fn capture_pick_folder(&mut self) {
        if self.media.captures_ui.picking_folder || self.status == HostStatus::Standalone {
            return;
        }
        if self.reconnecting || self.status != HostStatus::Connected {
            self.media.captures_ui.settings_row_error = Some((
                "folder".into(),
                "Reconnect to Exo to choose a folder.".into(),
            ));
            return;
        }
        #[cfg(windows)]
        let generation = self.rpc_generation;
        self.media.captures_ui.picking_folder = true;
        self.media.captures_ui.settings_row_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, PickFolderReply>(
                METHOD_SHELL_PICK_FOLDER,
                &json!({ "title": "Choose where captures are saved" }),
                move |res| {
                    handle.update(move |s, _| {
                        if s.rpc_generation != generation || s.reconnecting {
                            return;
                        }
                        s.media.captures_ui.picking_folder = false;
                        match res {
                            Ok(r) if r.ok => {
                                if let Some(path) = r.path {
                                    s.capture_save_settings_patch(
                                        "folder",
                                        json!({ "folder": path }),
                                    );
                                }
                            }
                            Ok(r) if r.cancelled => {}
                            Ok(r) => {
                                s.media.captures_ui.settings_row_error = Some((
                                    "folder".into(),
                                    r.message.unwrap_or_else(|| {
                                        "Exo couldn’t open the folder picker. Try again.".into()
                                    }),
                                ));
                            }
                            Err(_) => {
                                s.media.captures_ui.settings_row_error = Some((
                                    "folder".into(),
                                    "Exo couldn’t open the folder picker. Try again.".into(),
                                ));
                            }
                        }
                    });
                },
            );
        }
    }

    pub fn capture_open_folder(&mut self) {
        self.media.captures_ui.settings_row_error = None;
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if self.rpc.is_none() {
            self.media.captures_ui.settings_row_error = Some((
                "folder".into(),
                "Reconnect to Exo to open the folder.".into(),
            ));
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(
                METHOD_CAPTURE_ACT,
                &json!({ "action": "openFolder" }),
                move |res| {
                    if !res.as_ref().is_ok_and(|r| r.ok) {
                        handle.update(move |s, _| {
                            s.media.captures_ui.settings_row_error = Some((
                                "folder".into(),
                                res.ok().and_then(|r| r.message).unwrap_or_else(|| {
                                    "Exo couldn’t open the captures folder.".into()
                                }),
                            ));
                        });
                    }
                },
            );
        }
    }
}
fn settings_err_for(s: &AppState, row_key: &str) -> Option<String> {
    s.media
        .captures_ui
        .settings_row_error
        .as_ref()
        .filter(|(k, _)| k == row_key)
        .map(|(_, m)| m.clone())
}

fn is_capture_setting_highlighted(s: &AppState, id: &str) -> bool {
    s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id)
}

const REPLAY_LENGTHS: [(&str, &str); 5] = [
    ("30", "30 s"),
    ("60", "1 min"),
    ("120", "2 min"),
    ("300", "5 min"),
    ("600", "10 min"),
];

const KEEP_SIZES: [(&str, &str); 4] = [
    ("0", "No limit"),
    ("25", "25 GB"),
    ("50", "50 GB"),
    ("100", "100 GB"),
];

const KEEP_DAYS: [(&str, &str); 4] = [
    ("0", "Never"),
    ("7", "7 days"),
    ("30", "30 days"),
    ("90", "90 days"),
];

struct CaptureSelect<'a> {
    row_key: &'static str,
    highlight_id: &'static str,
    label: &'static str,
    detail: Option<String>,
    current: String,
    choices: &'a [(&'a str, &'a str)],
}

fn capture_select_row(s: &AppState, spec: CaptureSelect<'_>, disabled: bool) -> El {
    let row_key = spec.row_key;
    let open = s.media.captures_ui.settings_open_choice.as_deref() == Some(row_key);
    let shown = spec
        .choices
        .iter()
        .find(|(v, _)| *v == spec.current)
        .map_or_else(|| spec.current.clone(), |(_, l)| (*l).to_string());
    let err = settings_err_for(s, row_key);
    let choose = move |s: &mut AppState| {
        s.media.captures_ui.settings_open_choice = if open { None } else { Some(row_key.into()) };
        if !open && row_key == "microphone" {
            s.refresh_capture_microphones();
        }
    };
    crate::settings::set_row(
        spec.label,
        spec.detail.as_deref(),
        err.as_deref(),
        is_capture_setting_highlighted(s, spec.highlight_id),
        if let Some(a) = s.answers.get(&format!("capture-setting:{row_key}")) {
            Btn::plain(format!("cap-set-ch-{row_key}"), shown)
                .answer(Some(a))
                .disabled(disabled)
                .on_press(choose)
        } else {
            select_trigger(
                SelectTrigger::new(
                    format!("cap-set-ch-{row_key}"),
                    format!("{shown}, {}", spec.label),
                    shown,
                )
                .open(open)
                .disabled(disabled)
                .gamepad_focus(s.input_mode == InputMode::Gamepad),
                move |s: &mut AppState, _| choose(s),
            )
        },
    )
}

fn microphone_choices(cfg: Option<&exo_rpc::CaptureSettingsDto>) -> Vec<(&str, &str)> {
    // Off (the default) never opens a microphone; "" is whichever Windows uses by default.
    let mut choices = vec![("off", "Off"), ("", "Windows default")];
    if let Some(cfg) = cfg {
        choices.extend(
            cfg.microphones
                .iter()
                .map(|device| (device.id.as_str(), device.name.as_str())),
        );
        if !choices.iter().any(|(id, _)| *id == cfg.microphone) {
            choices.push((&cfg.microphone, "Unavailable microphone"));
        }
    }
    choices
}

pub(crate) fn settings_menu_layers(s: &AppState) -> Vec<El> {
    if s.pc.settings_section.tab() != crate::settings_state::SettingsSection::InGame {
        return Vec::new();
    }
    let Some(row_key) = s.media.captures_ui.settings_open_choice.clone() else {
        return Vec::new();
    };
    let cfg = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.settings.as_ref());
    let Some(cfg) = cfg else {
        return Vec::new();
    };
    let microphones = microphone_choices(Some(cfg));
    let (key, field, current, choices): (&'static str, &'static str, String, &[(&str, &str)]) =
        match row_key.as_str() {
            "length" => (
                "length",
                "replaySeconds",
                cfg.replay_seconds.to_string(),
                &REPLAY_LENGTHS,
            ),
            "gb" => ("gb", "keepGb", cfg.keep_gb.to_string(), &KEEP_SIZES),
            "days" => ("days", "keepDays", cfg.keep_days.to_string(), &KEEP_DAYS),
            "microphone" => (
                "microphone",
                "microphone",
                cfg.microphone.clone(),
                &microphones,
            ),
            _ => return Vec::new(),
        };
    select_menu_layers(SelectMenuSpec {
        id: format!("cap-set-opt-{row_key}"),
        trigger_key: format!("cap-set-ch-{row_key}"),
        selected: current,
        options: choices
            .iter()
            .map(|(v, l)| SelectOption::new(*v, *l))
            .collect(),
        width: if key == "microphone" { 320.0 } else { 200.0 },
        align: Align::End,
        gamepad_focus: s.input_mode == InputMode::Gamepad,
        on_select: std::rc::Rc::new(move |s: &mut AppState, value: &str, _: &mut Tx| {
            let value = if key == "microphone" {
                json!(value)
            } else if let Ok(number) = value.parse::<i32>() {
                json!(number)
            } else {
                return;
            };
            s.capture_save_settings_patch(key, json!({ field: value }));
        }),
        on_dismiss: std::rc::Rc::new(|s: &mut AppState, _: &mut Tx| {
            s.media.captures_ui.settings_open_choice = None;
        }),
    })
}

fn capture_switch_row(
    s: &AppState,
    spec: (&'static str, &'static str, &'static str, &'static str),
    on: bool,
    disabled: bool,
    detail: Option<String>,
    error: Option<String>,
) -> El {
    let (key, row_key, highlight_id, label) = spec;
    let toggle = move |s: &mut AppState| {
        s.capture_save_settings_patch(row_key, json!({(row_key):!on}));
    };
    crate::settings::set_row(
        label,
        detail.as_deref(),
        error.as_deref(),
        is_capture_setting_highlighted(s, highlight_id),
        if let Some(a) = s.answers.get(&format!("capture-setting:{row_key}")) {
            Btn::plain(key, label)
                .answer(Some(a))
                .disabled(disabled)
                .on_press(toggle)
        } else {
            Switch::new(key, label, on)
                .disabled(disabled)
                .on_press(toggle)
        },
    )
}

pub(crate) fn settings_body(s: &AppState) -> Vec<crate::settings_shell::Group> {
    let status = s.media.capture_status.as_ref();
    let live = status.and_then(|st| st.state.as_ref());
    let cfg = status.and_then(|st| st.settings.as_ref());
    if !capture_present(s) {
        return vec![crate::settings_shell::group(
            "Capture",
            vec![crate::settings::set_row(
                "Exo Capture",
                Some("Missing from this install. Reinstall Exo to repair it."),
                None,
                is_capture_setting_highlighted(s, "capture-missing"),
                el(),
            )],
        )];
    }

    let disabled = cfg.is_none();
    let mode = cfg.map(|c| c.replay_mode.as_str()).unwrap_or("games");
    let replay_secs = cfg.map(|c| c.replay_seconds).unwrap_or(60).to_string();

    let call_voices = cfg.is_some_and(|c| c.call_voices);
    let print_screen = cfg.is_some_and(|c| c.print_screen);
    let keep_gb = cfg.map(|c| c.keep_gb).unwrap_or(0).to_string();
    let keep_days = cfg.map(|c| c.keep_days).unwrap_or(0).to_string();

    let mode_error = settings_err_for(s, "mode");
    let mut rec_rows = Vec::new();
    if disabled {
        rec_rows.push(
            exo_kit::row_note("Reading capture settings…", fg_secondary()).key("cap-set-reading"),
        );
    }
    let mode_control = Segmented::new(
        "cap-set-opt-mode",
        "Instant replay",
        mode,
        |s: &mut AppState, value: &str, _: &mut Tx| {
            s.capture_save_settings_patch("mode", json!({"replayMode":value}))
        },
    )
    .option("games", "While playing")
    .option("always", "Always")
    .option("off", "Off")
    .disabled(disabled)
    .build();
    rec_rows.push(crate::settings::set_row(
        "Instant replay",
        Some(match mode {
            "always" => "Keeps the last moments ready to save, whenever Exo is open",
            "off" => "Off: nothing is kept and nothing runs until you record or snip",
            _ => "Keeps the last moments ready to save, only while a game is open",
        }),
        mode_error.as_deref(),
        is_capture_setting_highlighted(s, "capture-replay-mode"),
        if let Some(a) = s.answers.get("capture-setting:mode") {
            use exo_kit::AnswerControl;
            mode_control.answer_feedback(a)
        } else {
            mode_control
        },
    ));

    if mode != "off" {
        let mut detail_parts = Vec::new();
        if let Some(l) = live
            && l.buffering
        {
            match l.replay_retained_ms {
                Some(ms) => detail_parts.push(format!("{} available", format_duration_ms(ms))),
                None => detail_parts.push("Available time is unknown".into()),
            }
        }
        if let (Some(c), Some(l)) = (cfg, live)
            && let Some(lim) = l.replay_limit_seconds
            && lim < c.replay_seconds as f64
        {
            detail_parts.push(format!(
                "Up to {} on this PC",
                format_duration_ms(lim * 1000.0)
            ));
        }
        let detail = (!detail_parts.is_empty()).then(|| detail_parts.join(" · "));
        rec_rows.push(capture_select_row(
            s,
            CaptureSelect {
                row_key: "length",
                highlight_id: "capture-replay-length",
                label: "Replay length",
                detail,
                current: replay_secs,
                choices: &REPLAY_LENGTHS,
            },
            disabled,
        ));
    }

    rec_rows.push(capture_select_row(
        s,
        CaptureSelect {
            row_key: "microphone",
            highlight_id: "capture-microphone",
            label: "Microphone",
            detail: Some("Used for recordings and instant replays".into()),
            current: cfg.map_or_else(|| "off".to_string(), |c| c.microphone.clone()),
            choices: &microphone_choices(cfg),
        },
        disabled,
    ));
    rec_rows.push(capture_switch_row(
        s,
        (
            "cap-set-call",
            "callVoices",
            "capture-voice-chat",
            "Record voice chat",
        ),
        call_voices,
        disabled,
        None,
        settings_err_for(s, "callVoices"),
    ));

    let mut hotkey_rows = Vec::new();
    for (highlight_id, label, field, keys, ok) in [
        (
            "capture-hk-save-replay",
            "Save replay",
            "saveReplayKeys",
            cfg.map(|c| c.save_replay_keys.as_str()).unwrap_or(""),
            live.is_none_or(|l| l.hotkeys.save_replay),
        ),
        (
            "capture-hk-record",
            "Record",
            "recordKeys",
            cfg.map(|c| c.record_keys.as_str()).unwrap_or(""),
            live.is_none_or(|l| l.hotkeys.record),
        ),
        (
            "capture-hk-snip",
            "Screenshot",
            "snipKeys",
            cfg.map(|c| c.snip_keys.as_str()).unwrap_or(""),
            live.is_none_or(|l| l.hotkeys.snip),
        ),
    ] {
        let listening = s.media.captures_ui.listening_hotkey.as_deref() == Some(field);
        let btn_lbl = if listening {
            "Press keys".to_string()
        } else {
            let k = keys_label(keys);
            if k.is_empty() { "Set keys".into() } else { k }
        };
        let err: Option<String> = settings_err_for(s, field)
            .or_else(|| (!ok).then(|| "Another app already uses these keys. Pick others.".into()));
        let detail = listening.then_some("Press the new keys, or Esc to keep these");
        hotkey_rows.push(crate::settings::set_row(
            label,
            detail,
            err.as_deref(),
            is_capture_setting_highlighted(s, highlight_id),
            Btn::quiet(format!("cap-hk-{field}"), btn_lbl.clone())
                .answer(s.answers.get(&format!("capture-setting:{field}")))
                .aria_label(format!("{btn_lbl}, {label} keys"))
                .icon_opt(if listening {
                    Some(el().size(8.0, 8.0).radius(RADIUS_PILL).fill(bad()))
                } else {
                    s.media
                        .captures_ui
                        .saved_hotkey
                        .filter(|(key, _)| *key == field && err.is_none())
                        .map(|_| {
                            exo_kit::image_fade_in(
                                exo_kit::icon_check(16.0, exo_kit::good())
                                    .key(format!("cap-hk-saved-{field}")),
                            )
                        })
                })
                .disabled(disabled)
                .on_press(move |s: &mut AppState| {
                    let ui = &mut s.media.captures_ui;
                    ui.saved_hotkey = None;
                    let closing = ui.listening_hotkey.as_deref() == Some(field);
                    ui.stop_listening();
                    if !closing {
                        ui.listening_hotkey = Some(field.into());
                    }
                })
                .on_key_preview(move |s: &mut AppState, ev, tx| {
                    if s.media.captures_ui.listening_hotkey.as_deref() != Some(field)
                        || matches!(ev.key, rune::Key::Modifier { .. })
                    {
                        return false;
                    }
                    tx.key_repeat() || s.capture_hotkey_key(ev)
                })
                .on_focus_change(move |s: &mut AppState, focused, _| {
                    let ui = &mut s.media.captures_ui;
                    if !focused && ui.listening_hotkey.as_deref() == Some(field) {
                        ui.stop_listening();
                    }
                }),
        ));
    }

    let print_blocked = live.is_some_and(|l| !l.hotkeys.print_screen) && print_screen;
    let prt_err = settings_err_for(s, "printScreen").or_else(|| {
        print_blocked.then(|| {
            "Windows keeps Print Screen for Snipping Tool. Turn that off in Windows Settings > Accessibility > Keyboard."
                .into()
        })
    });
    hotkey_rows.push(capture_switch_row(
        s,
        (
            "cap-set-prtsc",
            "printScreen",
            "capture-print-screen",
            "Print Screen snips",
        ),
        print_screen,
        disabled,
        None,
        prt_err,
    ));

    let folder_detail = cfg
        .map(|c| c.folder.clone())
        .filter(|f| !f.is_empty())
        .or_else(|| status.and_then(|st| st.folder.clone()));
    let folder_err = settings_err_for(s, "folder");
    let picking = s.media.captures_ui.picking_folder;
    let mut storage_rows = vec![crate::settings::set_row(
        "Save to",
        folder_detail.as_deref(),
        folder_err.as_deref(),
        is_capture_setting_highlighted(s, "capture-folder"),
        crate::settings_shell::controls(vec![
            Btn::quiet("cap-set-folder-open", "Open")
                .aria_label("Open capture folder")
                .disabled(disabled)
                .on_press(|s: &mut AppState| s.capture_open_folder()),
            Btn::quiet("cap-set-folder-change", "Change")
                .answer(s.answers.get("capture-setting:folder"))
                .aria_label("Change capture folder")
                .disabled(disabled)
                .busy(picking)
                .on_press(|s: &mut AppState| s.capture_pick_folder()),
        ]),
    )];

    storage_rows.push(capture_select_row(
        s,
        CaptureSelect {
            row_key: "gb",
            highlight_id: "capture-max-storage",
            label: "Max storage",
            detail: None,
            current: keep_gb,
            choices: &KEEP_SIZES,
        },
        disabled,
    ));

    storage_rows.push(capture_select_row(
        s,
        CaptureSelect {
            row_key: "days",
            highlight_id: "capture-auto-delete",
            label: "Auto-delete after",
            detail: None,
            current: keep_days,
            choices: &KEEP_DAYS,
        },
        disabled,
    ));

    vec![
        crate::settings_shell::group("Recording", rec_rows),
        crate::settings_shell::group("Hotkeys", hotkey_rows),
        crate::settings_shell::group("Storage", storage_rows),
    ]
}

pub(crate) fn replay_unavailable_reason(s: &AppState) -> &'static str {
    if !capture_present(s) {
        return "Exo Capture is missing";
    }
    let mode = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.settings.as_ref())
        .map(|c| c.replay_mode.as_str());
    match mode {
        Some("off") => "Replay is off",
        Some("always") => "Not running",
        _ => "Needs a game open",
    }
}

pub(crate) fn capture_present(s: &AppState) -> bool {
    let status = s.media.capture_status.as_ref();
    status
        .and_then(|st| st.state.as_ref())
        .map_or_else(|| status.is_none_or(|st| st.present), |l| l.present)
}

pub(crate) fn replay_length_shown(s: &AppState) -> bool {
    s.media
        .capture_status
        .as_ref()
        .and_then(|st| st.settings.as_ref())
        .is_none_or(|c| c.replay_mode != "off")
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::{CaptureHotkeys, CaptureLiveState, CaptureSettingsDto};

    fn with_settings() -> AppState {
        let mut s = AppState::default();
        s.media.capture_status = Some(CaptureStatusReply {
            ok: true,
            present: true,
            settings: Some(CaptureSettingsDto {
                replay_seconds: 30,
                replay_mode: "games".into(),
                save_replay_keys: "Alt+F10".into(),
                record_keys: "Ctrl+Shift+R".into(),
                snip_keys: "Ctrl+Alt+F8".into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        s
    }

    fn live(save_replay: bool) -> CaptureLiveState {
        CaptureLiveState {
            present: true,
            running: true,
            hotkeys: CaptureHotkeys {
                save_replay,
                record: true,
                snip: true,
                print_screen: true,
            },
            ..Default::default()
        }
    }

    #[test]
    fn the_menu_shows_the_keys_that_are_set_and_says_when_another_app_holds_them() {
        let mut s = with_settings();
        assert_eq!(capture_key_hint(&s, "saveReplay"), "Alt F10");
        assert_eq!(capture_key_hint(&s, "record"), "Ctrl Shift R");
        assert_eq!(capture_key_hint(&s, "snip"), "Ctrl Alt F8");
        s.apply_capture_state(live(false));
        assert_eq!(capture_key_hint(&s, "saveReplay"), "Keys in use");
        assert_eq!(capture_key_hint(&s, "record"), "Ctrl Shift R");
        assert_eq!(
            capture_key_hint(&AppState::default(), "saveReplay"),
            "Ctrl Alt F10"
        );
    }

    #[test]
    fn a_hotkey_another_app_holds_is_said_once_and_again_only_after_it_came_back() {
        let mut s = with_settings();
        s.apply_capture_state(live(false));
        assert_eq!(
            s.answers.get("top-capture-btn").unwrap().reason(),
            Some(
                "Another app already uses Alt + F10, so Save replay has no shortcut. Pick other keys in Capture settings."
            )
        );
        s.answers.clear("top-capture-btn");
        s.apply_capture_state(live(false));
        assert!(s.answers.get("top-capture-btn").is_none());
        assert_eq!(s.media.captures_ui.said_hotkeys, vec!["saveReplay"]);
        s.apply_capture_state(live(true));
        assert!(s.media.captures_ui.said_hotkeys.is_empty());
        s.apply_capture_state(live(false));
        assert!(s.answers.get("top-capture-btn").is_some());
    }

    #[test]
    fn a_state_from_before_the_add_on_runs_claims_no_hotkey_trouble() {
        let mut s = with_settings();
        s.apply_capture_state(CaptureLiveState::default());
        assert!(s.answers.get("top-capture-btn").is_none());
    }

    #[test]
    fn a_capture_error_in_the_state_is_said_once() {
        let mut s = with_settings();
        let mut state = live(true);
        state.error = Some("The captures folder can't be written.".into());
        s.apply_capture_state(state.clone());
        assert_eq!(
            s.answers.get("top-capture-btn").unwrap().reason(),
            Some("The captures folder can't be written.")
        );
        s.answers.clear("top-capture-btn");
        s.apply_capture_state(state);
        assert!(s.answers.get("top-capture-btn").is_none());
    }

    #[test]
    fn hotkey_failure_reaches_capture_with_host_sentence() {
        let mut s = AppState::default();
        s.apply_capture_failed("Recording stopped: the disk is full.");
        assert_eq!(
            s.answers.get("top-capture-btn").unwrap().reason(),
            Some("Recording stopped: the disk is full.")
        );
        s.apply_capture_failed("  ");
        assert_eq!(
            s.answers.get("top-capture-btn").unwrap().reason(),
            Some("Exo Capture couldn’t do that. Try again.")
        );
    }

    #[test]
    fn the_recording_clock_starts_from_the_hosts_elapsed_time_and_clears_when_it_stops() {
        let mut s = with_settings();
        let mut state = live(true);
        state.recording = true;
        state.recording_ms = Some(61_400.0);
        s.apply_capture_state(state.clone());
        assert_eq!(recording_elapsed_label(&s), "1:01");
        let anchored = s.media.captures_ui.recording_since;
        state.recording_ms = Some(61_900.0);
        s.apply_capture_state(state.clone());
        assert_eq!(
            s.media.captures_ui.recording_since, anchored,
            "a host update that agrees with the clock must not restart it"
        );
        state.recording = false;
        s.apply_capture_state(state);
        assert!(s.media.captures_ui.recording_since.is_none());
        assert_eq!(recording_elapsed_label(&s), "0:00");
    }
}
