use crate::events::{EventRegistry, HostEventKind};
use crate::state::AppState;
use exo_kit::Answer;
use exo_kit::{
    ACTION_GAP, Btn, CLOSE_OPTICAL_INSET, CONTROL_GAP, ExoScrollBar, FG, Ground, MOTION_STANDARD,
    Material, PAGE_X, SHEET_PAD, SPACE_2, SPACE_8, SPACE_12, SPACE_16, TOP_BAR_H, UPDATE_SHEET_W,
    activity_bar, art_fade_transition, bad, close_group, compact_scroll_fade, fg_secondary,
    material, scaled, scrim_fill, sheet_transition, type_body, type_detail, type_page_title,
    type_row_title, type_tabular,
};
use exo_rpc::{HostEvent, UpdateProgress};
use rune::{Cursor, El, ScrollSpec, col, row, text};
use serde_json::{Value, json};

pub const BOOT_HOLD_SECS: f64 = 0.8;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WhatsNewItemWire {
    pub icon: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WhatsNewRelease {
    pub version: String,
    pub items: Vec<WhatsNewItemWire>,
}

impl WhatsNewRelease {
    pub fn from_json(v: &Value) -> Option<Self> {
        let version = v.get("version").and_then(|s| s.as_str())?.to_string();
        let items = v
            .get("items")
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|it| WhatsNewItemWire {
                        icon: it
                            .get("icon")
                            .and_then(|s| s.as_str())
                            .unwrap_or("New")
                            .to_string(),
                        title: it
                            .get("title")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        detail: it
                            .get("detail")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Self { version, items })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatePhase {
    Checking,
    Idle,
    Available,
    Installing,
    Restarting,
    Failed,
    Waiting,
}

#[derive(Debug, Clone, Default)]
pub struct AppUpdateReply {
    pub ok: bool,
    pub update_available: bool,
    pub already_latest: bool,
    pub latest: Option<String>,
    pub current: Option<String>,
    pub state: Option<String>,
    pub message: Option<String>,
    pub problem: Option<String>,
    pub not_now: bool,
    pub staged: bool,
    pub installed: bool,
    pub should_exit: bool,
    pub upcoming: Option<WhatsNewRelease>,
}

impl AppUpdateReply {
    pub fn from_json(v: &Value) -> Self {
        Self {
            ok: v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false),
            update_available: v
                .get("updateAvailable")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
            already_latest: v
                .get("alreadyLatest")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
            latest: v
                .get("latest")
                .and_then(|s| s.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string()),
            current: v
                .get("current")
                .and_then(|s| s.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string()),
            state: v
                .get("state")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string()),
            message: v
                .get("message")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string()),
            problem: v
                .get("problem")
                .and_then(|s| s.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string()),
            not_now: v.get("notNow").and_then(|b| b.as_bool()).unwrap_or(false),
            staged: v.get("staged").and_then(|b| b.as_bool()).unwrap_or(false),
            installed: v
                .get("installed")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
            should_exit: v
                .get("shouldExit")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
            upcoming: v.get("upcoming").and_then(WhatsNewRelease::from_json),
        }
    }
}

#[derive(Debug, Clone)]
pub struct WhatsNewState {
    pub host_state: String,
    pub answered: bool,
    pub asking: bool,
    pub installing: bool,
    pub boot_hold_active: bool,
    pub latest: Option<String>,
    pub upcoming: Option<WhatsNewRelease>,
    pub sheet_open: bool,
    pub not_now: bool,
    pub message: Option<String>,
    pub problem: Option<String>,
    pub percent: Option<f64>,
    pub status: String,
}

impl Default for WhatsNewState {
    fn default() -> Self {
        Self {
            host_state: "idle".into(),
            answered: true,
            asking: false,
            installing: false,
            boot_hold_active: false,
            latest: None,
            upcoming: None,
            sheet_open: false,
            not_now: false,
            message: None,
            problem: None,
            percent: None,
            status: "Preparing…".into(),
        }
    }
}

impl WhatsNewState {
    pub fn for_host_pipe() -> Self {
        Self {
            host_state: "checking".into(),
            answered: false,
            boot_hold_active: true,
            ..Self::default()
        }
    }

    pub fn phase(&self) -> UpdatePhase {
        if self.answered || self.host_state != "checking" {
            update_phase(&self.host_state, self.latest.is_some(), self.asking)
        } else {
            UpdatePhase::Checking
        }
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.phase(),
            UpdatePhase::Installing | UpdatePhase::Restarting
        )
    }

    pub fn available(&self) -> bool {
        matches!(
            self.phase(),
            UpdatePhase::Available | UpdatePhase::Failed | UpdatePhase::Waiting
        )
    }

    pub fn error_text(&self) -> Option<String> {
        if self.phase() == UpdatePhase::Failed {
            Some(
                self.message
                    .clone()
                    .unwrap_or_else(|| "The update didn’t install. Try again.".into()),
            )
        } else {
            None
        }
    }

    pub fn waiting_text(&self) -> Option<String> {
        if self.phase() == UpdatePhase::Waiting {
            Some(self.message.clone().unwrap_or_else(|| {
                "Your update is ready and goes in after your game, the next time Exo opens.".into()
            }))
        } else {
            None
        }
    }

    pub fn holds_boot(&self) -> bool {
        self.boot_hold_active && self.phase() == UpdatePhase::Checking
    }
}

pub fn is_valid_update_state(state: &str) -> bool {
    matches!(
        state,
        "idle"
            | "checking"
            | "downloading"
            | "waitingForGame"
            | "ready"
            | "applying"
            | "restarting"
            | "failed"
    )
}

pub fn update_phase(state: &str, offered: bool, asking: bool) -> UpdatePhase {
    match state {
        "checking" => UpdatePhase::Checking,
        "downloading" | "applying" => UpdatePhase::Installing,
        "restarting" => UpdatePhase::Restarting,
        "waitingForGame" => UpdatePhase::Waiting,
        "ready" => {
            if asking {
                UpdatePhase::Installing
            } else {
                UpdatePhase::Waiting
            }
        }
        "failed" => UpdatePhase::Failed,
        _ => {
            if offered {
                UpdatePhase::Available
            } else {
                UpdatePhase::Idle
            }
        }
    }
}

pub fn sheet_after_check(sheet: bool, ok: bool, update_available: bool) -> bool {
    sheet && ok && update_available
}

pub fn update_words(status: &str, percent: Option<f64>) -> (String, Option<f32>) {
    let downloading = status.starts_with("Preparing") || status.starts_with("Downloading");
    if !downloading {
        return ("Installing".into(), None);
    }
    if let Some(p) = percent
        && p.is_finite()
    {
        let clamped = p.clamp(0.0, 100.0);
        return (
            format!("Downloading · {}%", clamped.round() as i32),
            Some((clamped / 100.0) as f32),
        );
    }
    if let Some(mb_pos) = status.find(" MB") {
        let prefix = &status[..mb_pos];
        let num_start = prefix
            .char_indices()
            .rev()
            .find(|&(_, c)| !c.is_ascii_digit() && c != '.')
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        let num = &prefix[num_start..];
        if !num.is_empty() {
            return (format!("Downloading · {num} MB"), None);
        }
    }
    ("Downloading".into(), None)
}

pub fn version_label(version: &str) -> String {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(rest) = trimmed
        .strip_prefix("Beta ")
        .or_else(|| trimmed.strip_prefix("beta "))
    {
        let clean = rest.trim_start().trim_start_matches(['v', 'V']);
        let core = clean.split_once('+').map_or(clean, |(c, _)| c);
        return format!("Beta {core}");
    }
    let shown = trimmed.trim_start_matches(['v', 'V']);
    let shown = shown.split_once('+').map_or(shown, |(c, _)| c);
    let core = shown.split('-').next().unwrap_or(shown);
    let mut parts = core.split('.').map(|part| part.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(0), Some(minor)) if minor > 0 || parts.next().flatten().unwrap_or(0) > 0 => {
            format!("Beta {shown}")
        }
        _ => shown.to_string(),
    }
}

fn parse_version_parts(text: &str) -> Option<Vec<u64>> {
    let trimmed = text.trim();
    let body = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let mut parts = Vec::new();
    let mut current: u64 = 0;
    let mut digits = 0usize;
    for ch in body.chars() {
        if ch.is_ascii_digit() {
            digits += 1;
            if digits > 18 {
                return None;
            }
            current = current * 10 + u64::from(ch as u8 - b'0');
        } else if ch == '.' && digits > 0 {
            parts.push(current);
            current = 0;
            digits = 0;
        } else {
            break;
        }
    }
    if digits > 0 {
        parts.push(current);
    }
    (!parts.is_empty()).then_some(parts)
}

pub(crate) fn running_version_is_newer(current: Option<&str>, latest: Option<&str>) -> bool {
    let (Some(cur), Some(lat)) = (
        current.and_then(parse_version_parts),
        latest.and_then(parse_version_parts),
    ) else {
        return false;
    };
    let len = cur.len().max(lat.len());
    for i in 0..len {
        let a = cur.get(i).copied().unwrap_or(0);
        let b = lat.get(i).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on(HostEventKind::AppUpdateState, |state, ev| {
        let HostEvent::AppUpdateState(s) = ev else {
            return false;
        };
        state.accept_update_host_state(&s.state);
        true
    });

    reg.on(HostEventKind::UpdateProgress, |state, ev| {
        let HostEvent::UpdateProgress(p) = ev else {
            return false;
        };
        state.accept_update_progress(p);
        true
    });
}

impl AppState {
    pub fn accept_update_host_state(&mut self, next: &str) {
        if !is_valid_update_state(next) {
            return;
        }
        self.whats_new.host_state = next.to_string();
        self.app_update_state = next.to_string();
    }

    pub fn accept_update_progress(&mut self, p: UpdateProgress) {
        if !self.whats_new.installing && !self.whats_new.busy() {
            return;
        }
        self.whats_new.percent = p.percent.filter(|v| v.is_finite() && *v >= 0.0);
        if !p.status.trim().is_empty() {
            self.whats_new.status = p.status;
        }
    }

    fn receive_update_check(&mut self, val: &Value) -> AppUpdateReply {
        let r = AppUpdateReply::from_json(val);
        self.pc.checking_update = false;
        self.pc.update_check = Some(exo_rpc::UpdateCheckReply {
            ok: r.ok,
            already_latest: r.already_latest,
            update_available: r.update_available,
            latest: r.latest.clone(),
            current: r.current.clone(),
            message: r.message.clone(),
            state: r.state.clone(),
            staged: val.get("staged").and_then(Value::as_bool),
        });
        if let Some(st) = r.state.as_deref() {
            self.accept_update_host_state(st);
        }
        r
    }

    pub fn apply_update_check_json(&mut self, val: &Value, _allow_sheet: bool) {
        let r = self.receive_update_check(val);
        self.whats_new.problem = r.problem;
        if r.ok && r.update_available {
            self.whats_new.latest = r.latest;
            self.whats_new.upcoming = r.upcoming;
            self.whats_new.not_now = r.not_now;
        }
    }

    pub fn startup_check_update(&mut self) {
        if self.handover.take_over {
            return;
        }
        self.whats_new.host_state = "checking".into();
        self.whats_new.answered = false;
        self.whats_new.boot_hold_active = true;
        self.pc.checking_update = true;
        #[cfg(windows)]
        self.call_current_host(
            exo_rpc::METHOD_APP_CHECK_UPDATE,
            json!({}),
            |s, res: Result<Value, String>| {
                s.whats_new.boot_hold_active = false;
                s.whats_new.answered = true;
                s.pc.checking_update = false;
                match res {
                    Ok(val) => s.apply_update_check_json(&val, true),
                    Err(_) => {
                        if s.whats_new.host_state == "checking" {
                            s.whats_new.host_state = "idle".into();
                        }
                    }
                }
            },
        );
    }

    pub(crate) fn apply_manual_update_check_reply(&mut self, val: &Value) {
        let r = self.receive_update_check(val);
        self.whats_new.sheet_open =
            sheet_after_check(self.whats_new.sheet_open, r.ok, r.update_available);
        if !r.ok || (!r.update_available && !r.already_latest) {
            // Keep a failed check on the check action so it can be retried.
            if self.whats_new.phase() == UpdatePhase::Failed && self.whats_new.latest.is_none() {
                self.accept_update_host_state("idle");
            }
            let msg = r
                .message
                .unwrap_or_else(|| "Couldn’t check for updates. Try again.".into());
            self.answers
                .stage("set-check-upd", Answer::failed("Couldn't check", msg));
            return;
        }
        if r.update_available {
            let latest = r.latest.clone();
            let msg = r.message.unwrap_or_else(|| match latest.as_deref() {
                Some(v) if !v.is_empty() => format!("{} is available.", version_label(v)),
                _ => "A new version is available.".into(),
            });
            self.whats_new.message = Some(msg);
            self.whats_new.latest = latest;
            self.whats_new.upcoming = r.upcoming;
        } else {
            self.whats_new.message = None;
            self.whats_new.latest = None;
            if !running_version_is_newer(r.current.as_deref(), r.latest.as_deref()) {
                self.answers
                    .stage("set-check-upd", Answer::done("Up to date"));
            }
        }
    }

    pub fn manual_check_update(&mut self) {
        if self.whats_new.installing || self.whats_new.busy() {
            return;
        }
        if self.pc.checking_update {
            return;
        }
        self.answers.clear("set-check-upd");
        #[cfg(windows)]
        if self.rpc.is_some() {
            self.pc.checking_update = true;
            self.call_current_host(
                exo_rpc::METHOD_APP_CHECK_UPDATE,
                json!({ "manual": true }),
                |s, res: Result<Value, String>| match res {
                    Ok(val) => s.apply_manual_update_check_reply(&val),
                    Err(_) => {
                        s.pc.checking_update = false;
                        s.answers.stage(
                            "set-check-upd",
                            Answer::failed(
                                "Couldn't check",
                                "Couldn’t check for updates. Try again.",
                            ),
                        );
                    }
                },
            );
        }
    }

    pub fn start_app_update_install(&mut self) {
        let phase = self.whats_new.phase();
        if self.whats_new.installing
            || self.whats_new.busy()
            || (self.whats_new.latest.is_none()
                && phase != UpdatePhase::Available
                && phase != UpdatePhase::Failed
                && phase != UpdatePhase::Waiting)
        {
            return;
        }
        self.whats_new.installing = true;
        self.whats_new.asking = true;
        self.whats_new.percent = None;
        self.whats_new.status = "Preparing…".into();
        #[cfg(windows)]
        self.call_host_async(
            "app.installUpdate",
            json!({}),
            |s, res: Result<Value, String>| {
                s.whats_new.asking = false;
                s.whats_new.installing = false;
                match res {
                    Ok(val) => {
                        let r = AppUpdateReply::from_json(&val);
                        if r.not_now {
                            s.whats_new.not_now = true;
                        }
                        if let Some(st) = r.state.as_deref() {
                            s.accept_update_host_state(st);
                        }
                        if r.ok && r.staged {
                            s.whats_new.sheet_open = false;
                            s.whats_new.message = Some(r.message.unwrap_or_else(|| {
                                "Your update is ready and goes in after your game, the next time Exo opens."
                                    .into()
                            }));
                        } else if r.ok && (r.should_exit || r.installed) {
                            s.whats_new.percent = None;
                            s.whats_new.status = "Restarting…".into();
                            s.whats_new.message =
                                Some(r.message.unwrap_or_else(|| "Restarting…".into()));
                        } else if r.already_latest {
                            s.whats_new.message = None;
                            s.whats_new.latest = None;
                            s.whats_new.sheet_open = false;
                        } else {
                            s.whats_new.message = Some(
                                r.message
                                    .unwrap_or_else(|| "The update didn’t install. Try again.".into()),
                            );
                        }
                    }
                    Err(_) => {
                        s.whats_new.not_now = true;
                        s.whats_new.host_state = "failed".into();
                        s.whats_new.message =
                            Some("The update didn’t install. Try again.".into());
                    }
                }
            },
        );
    }

    pub fn set_aside_update_sheet(&mut self) {
        self.whats_new.sheet_open = false;
    }
}

fn overlay_room(s: &AppState) -> (f32, f32) {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * PAGE_X).max(320.0)
    } else {
        f32::MAX
    };
    let h_room = if s.chrome.window_height > 0.0 {
        (s.chrome.window_height - TOP_BAR_H - 2.0 * PAGE_X).max(260.0)
    } else {
        f32::MAX
    };
    (w_room, h_room)
}

fn scrub_release_copy(raw: &str) -> String {
    raw.replace("Exo is Stage", "One quiet look")
        .replace(
            "on Void, with Exo's own icons and Katagami.",
            "on pure black, with Exo's own custom icons.",
        )
        .replace("Void", "pure black")
        .replace("Katagami", "Exo's custom icons")
}

fn notes_block(release: &WhatsNewRelease, cap: f32) -> Option<El> {
    if release.items.is_empty() {
        return None;
    }
    let mut rows = col().w_full().min_w(0.0).pr(SPACE_16).gap(SPACE_12);
    for (index, item) in release.items.iter().enumerate() {
        let title = scrub_release_copy(&item.title);
        let detail = scrub_release_copy(&item.detail);
        rows = rows.child(
            col()
                .key(format!("update-note-{index}"))
                .w_full()
                .min_w(0.0)
                .gap(SPACE_2)
                .child(text(title).font(type_row_title()).color(FG).w_full().wrap())
                .child(
                    text(detail)
                        .font(type_detail())
                        .color(exo_kit::glass::floating_ink(fg_secondary()))
                        .w_full()
                        .wrap(),
                ),
        );
    }
    Some(
        col()
            .key("update-notes")
            .role("list")
            .label(format!("What's new in {}", version_label(&release.version)))
            .w_full()
            .min_w(0.0)
            .max_h(cap)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(compact_scroll_fade())
            .child(rows)
            .exo_scroll_bar(),
    )
}

pub fn update_sheet_layers(s: &AppState) -> Vec<El> {
    if !s.whats_new.sheet_open {
        return Vec::new();
    }
    let (w_room, h_room) = overlay_room(s);
    let card_w = scaled(UPDATE_SHEET_W).min(w_room);
    let version = s
        .whats_new
        .latest
        .as_deref()
        .map(|v| format!("Exo {}", version_label(v)))
        .unwrap_or_else(|| "Exo".into());
    let busy = s.whats_new.busy();
    let dismissible = s.whats_new.not_now && !busy;
    let failed_err = (!busy).then(|| s.whats_new.error_text()).flatten();

    let header = row()
        .key("update-sheet-header")
        .w_full()
        .gap(CONTROL_GAP)
        .center_y()
        .justify_between()
        .child(
            text("Update available")
                .role("heading")
                .font(type_page_title())
                .color(FG)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children(dismissible.then(|| {
            close_group("update-close", "Close update sheet", |s: &mut AppState| {
                s.set_aside_update_sheet()
            })
            .mr(-CLOSE_OPTICAL_INSET)
        }));

    let mut inner = col().w_full().padding(SHEET_PAD).child(header).child(
        text(version)
            .font(type_body())
            .color(exo_kit::glass::floating_ink(fg_secondary()))
            .mt(SPACE_8),
    );

    if !busy
        && let Some(ref release) = s.whats_new.upcoming
        && let Some(notes) = notes_block(
            release,
            if h_room > 1000.0 {
                360.0
            } else {
                (h_room - 250.0).max(120.0)
            },
        )
    {
        inner = inner.child(col().w_full().mt(SPACE_16).child(notes));
    }

    if let Some(ref err) = failed_err {
        inner = inner.child(
            text(err.clone())
                .font(type_body())
                .color(bad())
                .w_full()
                .mt(SPACE_12)
                .wrap(),
        );
    }

    if busy {
        let (words, share) = update_words(&s.whats_new.status, s.whats_new.percent);
        inner = inner.child(
            col()
                .key("update-sheet-progress")
                .w_full()
                .mt(SPACE_16)
                .gap(SPACE_8)
                .transition(art_fade_transition())
                .child(
                    text(words)
                        .font(type_tabular(type_detail()))
                        .color(exo_kit::glass::floating_ink(fg_secondary())),
                )
                .child(activity_bar(share)),
        );
    } else {
        let mut foot = row()
            .key("update-sheet-actions")
            .w_full()
            .mt(SPACE_16)
            .gap(ACTION_GAP)
            .justify_end()
            .center_y()
            .transition(art_fade_transition());
        if s.whats_new.not_now {
            foot = foot.child(
                Btn::quiet("update-not-now", "Not now")
                    .ground(Ground::Glass)
                    .on_press(|s: &mut AppState| s.set_aside_update_sheet()),
            );
        }
        foot = foot.child(
            Btn::floating_primary(
                "update-now",
                if failed_err.is_some() {
                    "Try again"
                } else {
                    "Install update"
                },
            )
            .on_press(|s: &mut AppState| s.start_app_update_install())
            .autofocus(),
        );
        inner = inner.child(foot);
    }

    let base_card = material(
        col()
            .key("update-sheet")
            .w(card_w)
            .max_h(h_room)
            .role("alertdialog")
            .label("Update available")
            .continuous_corners()
            .hit()
            .cursor(Cursor::Default)
            .motion(MOTION_STANDARD)
            .transition(sheet_transition())
            .child(inner),
        Material::Dialog,
        Ground::Void,
    );

    let card = if dismissible {
        base_card
            .modal(true, |s: &mut AppState| s.set_aside_update_sheet())
            .modal_live(["top-bar"])
            .modal_scrim(scrim_fill())
    } else {
        base_card
            .focusable(true)
            .modal_trap()
            .modal_live(["top-bar"])
            .modal_scrim(scrim_fill())
    };

    let host = col()
        .key("update-sheet-host")
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .padding(PAGE_X)
        .center()
        .transition(exo_kit::glass_host_transition())
        // Invisible holder: it appears at once, the card and dim inside fade themselves.
        .motion_intent(rune::MotionIntent::CUT)
        .child(card);

    vec![host]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_label_formats_beta_zero_line_and_leaves_other_versions_plain() {
        assert_eq!(version_label("0.1.0"), "Beta 0.1.0");
        assert_eq!(version_label("v0.1.0+16da8f0b"), "Beta 0.1.0");
        assert_eq!(version_label(" 0.1.0\r\n"), "Beta 0.1.0");
        assert_eq!(version_label("0.1.1"), "Beta 0.1.1");
        assert_eq!(version_label("0.2.0"), "Beta 0.2.0");
        assert_eq!(version_label("0.1.0-dev"), "Beta 0.1.0-dev");
        assert_eq!(version_label("v0.1.0-dev+16da8f0b"), "Beta 0.1.0-dev");
        assert_eq!(version_label("Beta 0.1.0"), "Beta 0.1.0");
        assert_eq!(version_label("0.0.0"), "0.0.0");
        assert_eq!(version_label("1.0.0"), "1.0.0");
        assert_eq!(version_label("4.0.0"), "4.0.0");
        assert_eq!(version_label("v4.0.0+16da8f0b"), "4.0.0");
        assert_eq!(version_label(" 4.1.0\r\n"), "4.1.0");
        assert_eq!(version_label("4.1.0-dev"), "4.1.0-dev");
        assert_eq!(version_label("v4.1.0-dev+16da8f0b"), "4.1.0-dev");
        assert_eq!(version_label("3.31.4"), "3.31.4");
        assert_eq!(version_label("5.0.0"), "5.0.0");
        assert_eq!(version_label(""), "");
    }

    #[test]
    fn update_phase_and_words_match_react_contract() {
        assert_eq!(
            update_phase("checking", false, false),
            UpdatePhase::Checking
        );
        assert_eq!(
            update_phase("downloading", true, false),
            UpdatePhase::Installing
        );
        assert_eq!(update_phase("ready", true, true), UpdatePhase::Installing);
        assert_eq!(update_phase("ready", true, false), UpdatePhase::Waiting);
        assert_eq!(update_phase("idle", true, false), UpdatePhase::Available);
        assert_eq!(update_phase("idle", false, false), UpdatePhase::Idle);

        let (w, share) = update_words("Downloading update", Some(54.2));
        assert_eq!(w, "Downloading · 54%");
        assert!((share.unwrap() - 0.542).abs() < 0.001);

        let (w2, share2) = update_words("Downloading 18.5 MB", None);
        assert_eq!(w2, "Downloading · 18.5 MB");
        assert!(share2.is_none());

        let (w3, share3) = update_words("Applying update", Some(100.0));
        assert_eq!(w3, "Installing");
        assert!(share3.is_none());
    }

    fn release_with(count: usize) -> WhatsNewRelease {
        WhatsNewRelease {
            version: "0.1.1".into(),
            items: (0..count)
                .map(|i| WhatsNewItemWire {
                    icon: "New".into(),
                    title: format!("Note {}", i + 1),
                    detail: format!("What note {} does.", i + 1),
                })
                .collect(),
        }
    }

    fn sheet_runtime(upcoming: Option<WhatsNewRelease>) -> rune::Runtime<AppState> {
        let mut s = AppState::default();
        s.whats_new.sheet_open = true;
        s.whats_new.latest = Some("0.1.1".into());
        s.whats_new.not_now = true;
        s.whats_new.upcoming = upcoming;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt
    }

    #[test]
    fn the_shipped_release_notes_read_as_the_release_ships() {
        let list: Value =
            serde_json::from_str(include_str!("../../../../contracts/whats-new.json"))
                .expect("contracts/whats-new.json parses");
        let current = &list[0];
        assert_eq!(current["version"], "0.1.0");
        let items = current["items"].as_array().expect("items");
        assert!(!items.is_empty(), "0.1.0 has notes");
        for item in items {
            let title = item["title"].as_str().unwrap_or("");
            let detail = item["detail"].as_str().unwrap_or("");
            assert!(!title.is_empty(), "a note has a title");
            assert!(!detail.is_empty(), "{title} has a detail");
            assert!(detail.ends_with('.'), "{title} reads as one sentence");
            assert!(!item["icon"].as_str().unwrap_or("").is_empty());
        }
    }

    #[test]
    fn the_update_sheet_lists_every_note_the_release_carries() {
        let rt = sheet_runtime(Some(release_with(7)));
        assert!(rt.find("update-notes").is_some(), "notes list on screen");
        for index in 0..7 {
            assert!(
                rt.find(&format!("update-note-{index}")).is_some(),
                "note {index} on screen"
            );
        }
        let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(words.iter().any(|w| w == "Exo Beta 0.1.1"), "{words:?}");
        assert!(words.iter().any(|w| w == "Note 1"));
        assert!(words.iter().any(|w| w == "What note 1 does."));
        assert!(words.iter().any(|w| w == "Note 7"));
        assert!(words.iter().any(|w| w == "What note 7 does."));
        let a11y = rt.a11y_json();
        assert!(a11y.contains("What's new in Beta 0.1.1"), "{a11y}");
    }

    #[test]
    fn a_found_update_takes_the_check_button_s_place_and_the_sheet_names_it() {
        let mut s = crate::settings_host_tests::about();
        s.apply_manual_update_check_reply(&json!({
            "ok": true,
            "updateAvailable": true,
            "current": "0.1.0",
            "latest": "0.1.1"
        }));
        assert_eq!(
            s.whats_new.message.as_deref(),
            Some("Beta 0.1.1 is available.")
        );
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("set-install-upd").is_some());
        assert!(rt.find("set-check-upd").is_none());
        rt.update(|s, _| s.whats_new.sheet_open = true);
        rt.frame(0.1);
        rt.settle_all();
        rt.frame(0.2);
        let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(words.iter().any(|w| w == "Exo Beta 0.1.1"), "{words:?}");
    }

    #[test]
    fn the_update_sheet_has_no_notes_list_without_a_release() {
        let rt = sheet_runtime(None);
        assert!(rt.find("update-sheet").is_some());
        assert!(rt.find("update-notes").is_none());
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_update_sheet_notes_proof() {
        use exo_kit::proof::{Proof, out_dir, settle};
        let dir = out_dir("exo-update-sheet-proof");
        let mut proof = Proof::new();
        for (size, scale) in [
            ((640.0, 400.0), 1.0),
            ((900.0, 1400.0), 1.0),
            ((1280.0, 800.0), 1.0),
            ((1920.0, 1080.0), 1.0),
            ((2560.0, 1440.0), 1.0),
            ((3440.0, 1440.0), 1.0),
            ((3840.0, 2160.0), 1.0),
        ] {
            let mut s = AppState::default();
            s.chrome.top_bar_width = size.0;
            s.chrome.window_height = size.1;
            s.settings.reduce_motion = true;
            s.whats_new.sheet_open = true;
            s.whats_new.latest = Some("0.1.1".into());
            s.whats_new.not_now = true;
            s.whats_new.upcoming = Some(release_with(7));
            let mut rt = Proof::runtime(s, crate::shell::view, size, scale);
            settle(&mut rt);
            rt.frame(1.0);
            let physical = (
                (size.0 * scale).round() as u32,
                (size.1 * scale).round() as u32,
            );
            let path = dir.join(format!(
                "sheet-update-notes-{}x{}.png",
                size.0 as u32, size.1 as u32
            ));
            proof.save(&mut rt, physical, &path);
        }
    }

    #[test]
    fn mandatory_update_sheet_refuses_escape_and_optional_sheet_dismisses() {
        let mut s = AppState::default();
        s.whats_new.sheet_open = true;
        s.whats_new.latest = Some("0.1.1".into());
        s.whats_new.not_now = false;

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(2.0 / 60.0);
        assert!(
            rt.state.whats_new.sheet_open,
            "mandatory update sheet must not dismiss on Escape"
        );

        rt.update(|st, _| st.whats_new.not_now = true);
        rt.frame(3.0 / 60.0);
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(4.0 / 60.0);
        assert!(
            !rt.state.whats_new.sheet_open,
            "optional update sheet should dismiss on Escape"
        );
    }

    #[test]
    fn newer_running_version_does_not_show_update_toast() {
        assert!(running_version_is_newer(Some("0.2.0"), Some("0.1.0")));
        assert!(running_version_is_newer(Some("v0.2.0+dev"), Some("v0.1.0")));
        assert!(!running_version_is_newer(Some("0.1.0"), Some("0.1.0")));
        assert!(!running_version_is_newer(Some("0.0.9"), Some("0.1.0")));

        let mut s = AppState::default();
        s.apply_manual_update_check_reply(&json!({
            "ok": true,
            "alreadyLatest": true,
            "updateAvailable": false,
            "current": "0.2.0",
            "latest": "0.1.0",
            "message": "You have Beta 0.2.0, which is newer than the latest release (Beta 0.1.0)."
        }));
        assert!(s.answers.get("set-check-upd").is_none());

        s.apply_app_update_check_reply(exo_rpc::UpdateCheckReply {
            ok: true,
            already_latest: true,
            update_available: false,
            current: Some("0.2.0".into()),
            latest: Some("0.1.0".into()),
            message: Some(
                "You have Beta 0.2.0, which is newer than the latest release (Beta 0.1.0).".into(),
            ),
            ..Default::default()
        });
        assert!(s.answers.get("set-check-upd").is_none());
        assert!(s.pc.update_check.is_some());

        s.apply_manual_update_check_reply(&json!({
            "ok": true,
            "alreadyLatest": true,
            "updateAvailable": false,
            "current": "0.1.0",
            "latest": "0.1.0",
            "message": "You're up to date (Beta 0.1.0)."
        }));
        assert_eq!(
            s.answers.get("set-check-upd").unwrap().words(),
            "Up to date"
        );
    }

    #[test]
    fn v7_update_sheet_scrubs_internal_codenames_and_renders_close_button() {
        assert_eq!(scrub_release_copy("Exo is Stage"), "One quiet look");
        assert_eq!(
            scrub_release_copy(
                "Library, Discord, Music and Settings share one quiet look on Void, with Exo's own icons and Katagami."
            ),
            "Library, Discord, Music and Settings share one quiet look on pure black, with Exo's own custom icons."
        );

        let mut s = AppState::default();
        s.whats_new.sheet_open = true;
        s.whats_new.latest = Some("0.1.0".into());
        s.whats_new.not_now = true;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        let (x, y) = rt.find("update-close").expect("update-close button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
        assert!(!rt.state.whats_new.sheet_open);
    }
}
