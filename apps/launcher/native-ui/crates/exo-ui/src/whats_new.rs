use crate::events::{EventRegistry, HostEventKind};
use crate::notice::{NoticeActionKind, NoticeActionSpec, RichNoticeSpec};
use crate::state::{AppState, NoticeTone};
use exo_kit::{
    Btn, CONTROL_GAP, ExoScrollBar, FG, Ground, MOTION_IN, MOTION_OUT, Material, PAGE_X, TOP_BAR_H,
    UPDATE_SHEET_W, activity_bar, bad, compact_scroll_fade, fg_secondary, material,
    modal_card_transition, scaled, scrim_fill, type_body, type_detail, type_dialog_title,
    type_row_title,
};
use exo_rpc::{HostEvent, UpdateProgress};
use rune::{Cursor, El, ScrollSpec, SpringPair, Transition, col, row, text};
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
    pub state: Option<String>,
    pub message: Option<String>,
    pub problem: Option<String>,
    pub offer_on_open: bool,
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
            offer_on_open: v
                .get("offerOnOpen")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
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
    pub dismissed_notice: bool,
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
            dismissed_notice: false,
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
        if self.phase() == UpdatePhase::Failed && !self.dismissed_notice {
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
        if self.phase() == UpdatePhase::Waiting && !self.dismissed_notice {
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
            .rfind(|c: char| !c.is_ascii_digit() && c != '.')
            .map(|i| i + 1)
            .unwrap_or(0);
        let num = &prefix[num_start..];
        if !num.is_empty() {
            return (format!("Downloading · {num} MB"), None);
        }
    }
    ("Downloading".into(), None)
}

pub fn version_label(version: &str) -> String {
    let shown = version.trim().trim_start_matches('v');
    shown
        .split_once('+')
        .map_or(shown, |(core, _)| core)
        .to_string()
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on(HostEventKind::AppUpdateState, |state, ev| {
        let HostEvent::AppUpdateState(s) = ev else {
            return false;
        };
        state.accept_update_host_state(&s.state);
        state.sync_update_notices();
        true
    });

    reg.on(HostEventKind::UpdateProgress, |state, ev| {
        let HostEvent::UpdateProgress(p) = ev else {
            return false;
        };
        state.accept_update_progress(p);
        state.sync_update_notices();
        true
    });
}

impl AppState {
    pub fn accept_update_host_state(&mut self, next: &str) {
        if !is_valid_update_state(next) {
            return;
        }
        self.whats_new.host_state = next.to_string();
        self.whats_new.dismissed_notice = false;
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

    pub fn apply_update_check_json(&mut self, val: &Value, allow_sheet: bool) {
        let r = AppUpdateReply::from_json(val);
        if let Some(st) = r.state.as_deref() {
            self.accept_update_host_state(st);
        }
        self.whats_new.problem = r.problem;
        if r.ok && r.update_available {
            self.whats_new.latest = r.latest;
            self.whats_new.upcoming = r.upcoming;
            self.whats_new.not_now = r.not_now;
            if allow_sheet {
                self.whats_new.sheet_open = r.offer_on_open;
            }
        }
    }

    pub fn startup_check_update(&mut self) {
        self.whats_new.host_state = "checking".into();
        self.whats_new.answered = false;
        self.whats_new.boot_hold_active = true;
        #[cfg(windows)]
        self.call_host_async(
            "app.checkUpdate",
            json!({}),
            |s, res: Result<Value, String>| {
                s.whats_new.boot_hold_active = false;
                s.whats_new.answered = true;
                match res {
                    Ok(val) => {
                        let r = AppUpdateReply::from_json(&val);
                        if let Some(st) = r.state.as_deref() {
                            s.accept_update_host_state(st);
                        }
                        s.whats_new.problem = r.problem;
                        if r.ok && r.update_available {
                            s.whats_new.latest = r.latest;
                            s.whats_new.upcoming = r.upcoming;
                            s.whats_new.not_now = r.not_now;
                            s.whats_new.sheet_open = r.offer_on_open;
                        }
                    }
                    Err(_) => {
                        if s.whats_new.host_state == "checking" {
                            s.whats_new.host_state = "idle".into();
                        }
                    }
                }
                s.sync_update_notices();
            },
        );
    }

    pub fn manual_check_update(&mut self) {
        if self.whats_new.installing || self.whats_new.busy() {
            self.push_notice("An update is already being installed.", NoticeTone::Neutral);
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            "app.checkUpdate",
            json!({ "manual": true }),
            |s, res: Result<Value, String>| match res {
                Ok(val) => {
                    let r = AppUpdateReply::from_json(&val);
                    if let Some(st) = r.state.as_deref() {
                        s.accept_update_host_state(st);
                    }
                    s.whats_new.sheet_open =
                        sheet_after_check(s.whats_new.sheet_open, r.ok, r.update_available);
                    if !r.ok || (!r.update_available && !r.already_latest) {
                        let msg = r
                            .message
                            .unwrap_or_else(|| "Couldn’t check for updates. Try again.".into());
                        s.push_notice(msg, NoticeTone::Bad);
                        return;
                    }
                    if r.update_available {
                        let latest = r.latest.clone();
                        let msg = r.message.unwrap_or_else(|| {
                            format!(
                                "Version {} is available.",
                                latest.as_deref().unwrap_or("new")
                            )
                        });
                        s.whats_new.message = Some(msg);
                        s.whats_new.latest = latest;
                        s.whats_new.upcoming = r.upcoming;
                        s.sync_update_notices();
                    } else {
                        s.whats_new.message = None;
                        s.whats_new.latest = None;
                        let msg = r.message.unwrap_or_else(|| "You’re up to date.".into());
                        s.push_notice(msg, NoticeTone::Good);
                    }
                }
                Err(_) => {
                    s.push_notice("Couldn’t check for updates. Try again.", NoticeTone::Bad);
                }
            },
        );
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
        self.sync_update_notices();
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
                s.sync_update_notices();
            },
        );
    }

    pub fn set_aside_update_sheet(&mut self) {
        self.whats_new.sheet_open = false;
        self.sync_update_notices();
    }

    pub fn sync_update_notices(&mut self) {
        if let Some(problem) = self.whats_new.problem.clone() {
            self.push_rich_notice(RichNoticeSpec {
                key_id: Some("app-update-problem".into()),
                title: Some("Update failed".into()),
                text: problem,
                tone: NoticeTone::Bad,
                sticky: Some(true),
                ..RichNoticeSpec::default()
            });
        } else {
            self.dismiss_notice_by_key("app-update-problem");
        }

        if self.whats_new.sheet_open {
            self.dismiss_notice_by_key("app-update");
            return;
        }

        if self.whats_new.busy() {
            let (words, share) = update_words(&self.whats_new.status, self.whats_new.percent);
            let title = self
                .whats_new
                .latest
                .as_deref()
                .map(|v| format!("Exo {}", version_label(v)))
                .unwrap_or_else(|| "Updating Exo".into());
            self.push_rich_notice(RichNoticeSpec {
                key_id: Some("app-update".into()),
                title: Some(title),
                text: words,
                progress: Some(share),
                sticky: Some(true),
                lasting: true,
                ..RichNoticeSpec::default()
            });
        } else if let Some(err) = self.whats_new.error_text() {
            self.push_rich_notice(RichNoticeSpec {
                key_id: Some("app-update".into()),
                title: Some("Update failed".into()),
                text: err,
                tone: NoticeTone::Bad,
                sticky: Some(true),
                action: Some(NoticeActionSpec {
                    label: "Try again".into(),
                    danger: false,
                    busy: false,
                    confirm: None,
                    kind: NoticeActionKind::InstallAppUpdate,
                }),
                ..RichNoticeSpec::default()
            });
        } else if let Some(wait) = self.whats_new.waiting_text() {
            self.push_rich_notice(RichNoticeSpec {
                key_id: Some("app-update".into()),
                title: Some("Update ready".into()),
                text: wait,
                tone: NoticeTone::Good,
                sticky: Some(true),
                ..RichNoticeSpec::default()
            });
        } else if self.whats_new.available()
            && let Some(ref latest) = self.whats_new.latest
        {
            self.push_rich_notice(RichNoticeSpec {
                key_id: Some("app-update".into()),
                title: Some(format!("Exo {}", version_label(latest))),
                text: "Update available.".into(),
                sticky: Some(true),
                action: Some(NoticeActionSpec {
                    label: "Install update".into(),
                    danger: false,
                    busy: false,
                    confirm: None,
                    kind: NoticeActionKind::InstallAppUpdate,
                }),
                ..RichNoticeSpec::default()
            });
        } else {
            self.dismiss_notice_by_key("app-update");
        }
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

fn notes_block(release: &WhatsNewRelease, cap: f32) -> Option<El> {
    if release.items.is_empty() {
        return None;
    }
    let mut rows = col().w_full().min_w(0.0).gap(12.0);
    for (index, item) in release.items.iter().enumerate() {
        rows = rows.child(
            col()
                .key(format!("update-note-{index}"))
                .w_full()
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(item.title.clone())
                        .font(type_row_title())
                        .color(FG)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text(item.detail.clone())
                        .font(type_detail())
                        .color(fg_secondary())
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
        .map(|v| format!("Exo Launcher {}", version_label(v)))
        .unwrap_or_else(|| "Exo Launcher".into());
    let busy = s.whats_new.busy();
    let dismissible = s.whats_new.not_now && !busy;
    let failed_err = (!busy).then(|| s.whats_new.error_text()).flatten();

    let mut inner = col()
        .w_full()
        .pl(20.0)
        .pr(20.0)
        .pt(20.0)
        .pb(16.0)
        .child(text("Update available").font(type_dialog_title()).color(FG))
        .child(
            text(version)
                .font(type_body())
                .color(fg_secondary())
                .mt(7.0),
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
        inner = inner.child(col().w_full().mt(14.0).child(notes));
    }

    if let Some(ref err) = failed_err {
        inner = inner.child(
            text(err.clone())
                .font(type_body())
                .color(bad())
                .w_full()
                .mt(10.0)
                .wrap(),
        );
    }

    if busy {
        let (words, share) = update_words(&s.whats_new.status, s.whats_new.percent);
        inner = inner.child(
            col()
                .key("update-sheet-progress")
                .w_full()
                .mt(18.0)
                .gap(8.0)
                .transition(Transition::opacity().springs(SpringPair::new(MOTION_OUT, MOTION_OUT)))
                .child(
                    text(words)
                        .font(type_detail().features("'tnum' 1"))
                        .color(fg_secondary()),
                )
                .child(activity_bar(share)),
        );
    } else {
        let mut foot = row()
            .key("update-sheet-actions")
            .w_full()
            .mt(18.0)
            .gap(CONTROL_GAP)
            .justify_end()
            .transition(Transition::opacity().springs(SpringPair::new(MOTION_OUT, MOTION_OUT)));
        if s.whats_new.not_now {
            foot = foot.child(
                Btn::quiet("update-not-now", "Not now")
                    .ground(Ground::Glass)
                    .on_press(|s: &mut AppState| s.set_aside_update_sheet()),
            );
        }
        foot = foot.child(
            Btn::primary(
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
            .motion(MOTION_IN)
            .transition(modal_card_transition())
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
        .transition(Transition::none())
        .child(card);

    vec![host]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_label_is_the_real_version_without_the_v_or_the_build_metadata() {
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
            version: "4.3.0".into(),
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
        s.whats_new.latest = Some("4.3.0".into());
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
        assert_eq!(current["version"], "4.2.0");
        let items = current["items"].as_array().expect("items");
        assert!(!items.is_empty(), "4.2.0 has notes");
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
        assert!(words.iter().any(|w| w == "Note 1"));
        assert!(words.iter().any(|w| w == "What note 1 does."));
        assert!(words.iter().any(|w| w == "Note 7"));
        assert!(words.iter().any(|w| w == "What note 7 does."));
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
            s.whats_new.latest = Some("4.3.0".into());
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
        s.whats_new.latest = Some("4.1.0".into());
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
}
