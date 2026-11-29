use crate::events::{EventRegistry, HostEventKind};
use crate::notice::{NoticeActionKind, NoticeActionSpec, RichNoticeSpec};
use crate::state::{AppState, NoticeTone, Room};
use exo_kit::{
    Btn, ExoGlass, ExoScrollBar, FG, GlassBackdrop, PAGE_GUTTER, RADIUS_PILL, RADIUS_SHEET,
    SPRING_BASE, SPRING_QUICK, TITLEBAR_HEIGHT, activity_bar, apply_glass_over, bad, fg_muted,
    icon_app_window, icon_bell, icon_bell_off, icon_camera, icon_chat, icon_cpu, icon_download,
    icon_film, icon_folder, icon_folder_plus, icon_gamepad, icon_gift, icon_grid, icon_hard_drive,
    icon_hash, icon_headphones, icon_home, icon_info, icon_key, icon_library, icon_link, icon_lock,
    icon_maximize, icon_megaphone, icon_mic, icon_monitor, icon_mouse, icon_music, icon_notes,
    icon_pause, icon_refresh, icon_scissors, icon_screen_share, icon_search, icon_send,
    icon_server, icon_settings, icon_shield, icon_sliders, icon_smile, icon_sparkles, icon_star,
    icon_store, icon_trash, icon_users, icon_volume, icon_volume_low, icon_wrench, icon_zap,
    modal_card_transition, scaled, scrim_fill, selected_fill, type_body, type_section, type_small,
    type_title,
};
use exo_rpc::{HostEvent, UpdateProgress};
use rune::{
    Cursor, El, GrowthSpec, ScrollFade, ScrollSpec, SpringPair, Transition, col, el, row, text,
};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const WHATS_NEW_JSON: &str = include_str!("../../../../contracts/whats-new.json");

fn read_gzip_changelog(path: &std::path::Path) -> Option<String> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = flate2::read::GzDecoder::new(file);
    let mut out = String::new();
    decoder.read_to_string(&mut out).ok()?;
    Some(out)
}

static CHANGELOG_MD: OnceLock<String> = OnceLock::new();
static PARSED_CHANGELOG: OnceLock<Vec<WhatsNewRelease>> = OnceLock::new();
static CHANGELOG_WARMING: AtomicBool = AtomicBool::new(false);

type CachedChangelog = (String, bool, Arc<Vec<WhatsNewRelease>>);
static FULL_CHANGELOG_CACHE: OnceLock<Mutex<Option<CachedChangelog>>> = OnceLock::new();

fn loaded_changelog_md() -> Option<&'static str> {
    CHANGELOG_MD.get().map(String::as_str)
}

fn loaded_parsed_changelog() -> Option<&'static [WhatsNewRelease]> {
    if let Some(parsed) = PARSED_CHANGELOG.get() {
        return Some(parsed.as_slice());
    }
    let md = loaded_changelog_md()?;
    Some(
        PARSED_CHANGELOG
            .get_or_init(|| parse_changelog_md(md))
            .as_slice(),
    )
}

pub fn load_changelog_md() -> &'static str {
    let md = CHANGELOG_MD.get_or_init(|| {
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            for rel in ["wwwroot/changelog.gz", "changelog.gz"] {
                if let Some(text) = read_gzip_changelog(&dir.join(rel)) {
                    return text;
                }
            }
            if let Ok(text) = std::fs::read_to_string(dir.join("CHANGELOG.md")) {
                return text;
            }
            let mut ancestor = Some(dir);
            for _ in 0..8 {
                if let Some(a) = ancestor {
                    if let Ok(text) = std::fs::read_to_string(a.join("CHANGELOG.md")) {
                        return text;
                    }
                    if let Some(text) =
                        read_gzip_changelog(&a.join("ExoLauncher/wwwroot/changelog.gz"))
                    {
                        return text;
                    }
                    ancestor = a.parent();
                }
            }
        }
        if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") {
            let dev_path = std::path::Path::new(manifest_dir).join("../../../CHANGELOG.md");
            if let Ok(text) = std::fs::read_to_string(dev_path) {
                return text;
            }
        }
        String::new()
    });
    let _ = PARSED_CHANGELOG.get_or_init(|| parse_changelog_md(md));
    md
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhatsNewMode {
    Missed,
    All,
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
    pub mode: Option<WhatsNewMode>,
    pub auto_shown: bool,
    pub current_version: Option<String>,
    pub seen_version: Option<String>,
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
            mode: None,
            auto_shown: false,
            current_version: None,
            seen_version: None,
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
    let core = shown.split(['+', '-']).next().unwrap_or(shown);
    let mut parts = core.split('.').map(|part| part.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(4), Some(minor)) => match parts.next().flatten().unwrap_or(0) {
            0 => format!("0.{} beta", minor + 1),
            patch => format!("0.{}.{patch} beta", minor + 1),
        },
        _ => shown.to_string(),
    }
}

pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |v: &str| -> Vec<u32> {
        let head = v
            .split(|c: char| !c.is_ascii_digit() && c != '.')
            .next()
            .unwrap_or("");
        head.split('.')
            .map(|p| p.parse::<u32>().unwrap_or(0))
            .collect()
    };
    let x = parse(a);
    let y = parse(b);
    let len = x.len().max(y.len());
    for i in 0..len {
        let xi = x.get(i).copied().unwrap_or(0);
        let yi = y.get(i).copied().unwrap_or(0);
        if xi != yi {
            return xi.cmp(&yi);
        }
    }
    std::cmp::Ordering::Equal
}

pub fn bundled_releases() -> &'static [WhatsNewRelease] {
    static CACHE: OnceLock<Vec<WhatsNewRelease>> = OnceLock::new();
    CACHE.get_or_init(|| {
        serde_json::from_str::<Value>(WHATS_NEW_JSON)
            .ok()
            .and_then(|v| v.as_array().cloned())
            .map(|arr| arr.iter().filter_map(WhatsNewRelease::from_json).collect())
            .unwrap_or_default()
    })
}

pub fn parse_changelog_md(src: &str) -> Vec<WhatsNewRelease> {
    let mut releases: Vec<WhatsNewRelease> = Vec::new();
    for line in src.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            let ver = rest.split_whitespace().next().unwrap_or("");
            if ver.split('.').count() == 3
                && ver
                    .split('.')
                    .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
            {
                releases.push(WhatsNewRelease {
                    version: ver.to_string(),
                    items: Vec::new(),
                });
            }
        } else if let Some(entry_raw) = line.strip_prefix("- ")
            && let Some(cur) = releases.last_mut()
        {
            let entry = strip_verification_suffix(entry_raw).trim();
            let (title, detail) = if let Some(after) = entry.strip_prefix("**")
                && let Some(end) = after.find("**")
            {
                let t = strip_md_inline(&after[..end]);
                let d = strip_md_inline(after[end + 2..].trim());
                (t.trim_end_matches('.').to_string(), d)
            } else {
                (
                    strip_md_inline(entry).trim_end_matches('.').to_string(),
                    String::new(),
                )
            };
            if !title.is_empty() {
                cur.items.push(WhatsNewItemWire {
                    icon: "New".into(),
                    title,
                    detail,
                });
            }
        }
    }
    releases
        .into_iter()
        .filter(|r| !r.items.is_empty())
        .collect()
}

fn strip_verification_suffix(s: &str) -> &str {
    let trimmed = s.trim_end();
    if let Some(body) = trimmed.strip_suffix('_')
        && let Some(start) = body.rfind('_')
    {
        let tag = &body[start + 1..];
        if tag.starts_with("Verified") || tag.starts_with("Checked") {
            return body[..start].trim_end();
        }
    }
    trimmed
}

fn strip_md_inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '['
            && let Some(close_b) = chars[i + 1..].iter().position(|&c| c == ']')
        {
            let label_end = i + 1 + close_b;
            if label_end + 1 < chars.len()
                && chars[label_end + 1] == '('
                && let Some(close_p) = chars[label_end + 2..].iter().position(|&c| c == ')')
            {
                for &ch in &chars[i + 1..label_end] {
                    if ch != '`' {
                        out.push(ch);
                    }
                }
                i = label_end + 2 + close_p + 1;
                continue;
            }
        }
        if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn missed_releases(version: &str, seen: Option<&str>) -> Vec<WhatsNewRelease> {
    if seen == Some(version) {
        return Vec::new();
    }
    let all = bundled_releases();
    if let Some(prev) = seen {
        all.iter()
            .filter(|r| {
                compare_versions(&r.version, prev) == std::cmp::Ordering::Greater
                    && compare_versions(&r.version, version) != std::cmp::Ordering::Greater
            })
            .cloned()
            .collect()
    } else {
        all.iter()
            .filter(|r| r.version == version)
            .cloned()
            .collect()
    }
}

fn merge_changelog(version: &str, older: &[WhatsNewRelease]) -> Vec<WhatsNewRelease> {
    let mut told: Vec<WhatsNewRelease> = bundled_releases()
        .iter()
        .filter(|r| compare_versions(&r.version, version) != std::cmp::Ordering::Greater)
        .cloned()
        .collect();
    if told.is_empty() {
        told = bundled_releases().to_vec();
    }
    let known: std::collections::HashSet<&str> = told.iter().map(|r| r.version.as_str()).collect();
    let extra: Vec<WhatsNewRelease> = older
        .iter()
        .filter(|r| {
            !known.contains(r.version.as_str())
                && compare_versions(&r.version, version) != std::cmp::Ordering::Greater
        })
        .cloned()
        .collect();
    told.extend(extra);
    told
}

fn full_changelog_cached(version: &str) -> Arc<Vec<WhatsNewRelease>> {
    let parsed = loaded_parsed_changelog();
    let has_older = parsed.is_some();
    let lock = FULL_CHANGELOG_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock()
        && let Some((ref ver, cached_older, ref list)) = *guard
        && ver == version
        && cached_older == has_older
    {
        return Arc::clone(list);
    }
    let built = Arc::new(merge_changelog(version, parsed.unwrap_or(&[])));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some((version.to_string(), has_older, Arc::clone(&built)));
    }
    built
}

#[cfg(test)]
pub fn full_changelog(version: &str) -> Vec<WhatsNewRelease> {
    (*full_changelog_cached(version)).clone()
}

#[cfg(test)]
fn full_changelog_with(version: &str, changelog_md: Option<&str>) -> Vec<WhatsNewRelease> {
    let parsed = changelog_md.map(parse_changelog_md).unwrap_or_default();
    merge_changelog(version, &parsed)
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

    reg.on_raw("versions.new", |state, data| {
        let id = data.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let name = data.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let version = data.get("version").and_then(|v| v.as_str()).unwrap_or("");
        if id.is_empty() || name.is_empty() || version.is_empty() {
            return false;
        }
        let installed = data.get("installed").and_then(|v| v.as_str());
        let page = data
            .get("page")
            .and_then(|v| v.as_str())
            .unwrap_or("drivers")
            .to_string();
        let body = match installed {
            Some(cur) if !cur.is_empty() => format!("Out now. You have {cur}."),
            _ => "Out now.".into(),
        };
        let notice_id = format!("versions-{id}");
        state.push_rich_notice(RichNoticeSpec {
            key_id: Some(notice_id.clone()),
            title: Some(format!("{name} {version}")),
            text: body,
            sticky: Some(true),
            action: Some(NoticeActionSpec {
                label: "Open".into(),
                primary: true,
                danger: false,
                busy: false,
                confirm: None,
                kind: NoticeActionKind::OpenPcPage {
                    notice_key: notice_id,
                    page,
                },
            }),
            ..RichNoticeSpec::default()
        });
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
                s.maybe_auto_open_whats_new();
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
                    primary: true,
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
                    primary: true,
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

    pub fn open_whats_new_all(&mut self) {
        self.whats_new.auto_shown = true;
        self.whats_new.mode = Some(WhatsNewMode::All);
        self.warm_changelog();
        self.sync_mouse_panel_visibility();
    }

    pub(crate) fn warm_changelog(&self) {
        if loaded_changelog_md().is_some() || CHANGELOG_WARMING.swap(true, Ordering::AcqRel) {
            return;
        }
        #[cfg(windows)]
        let handle = self.handle.clone();
        let spawned = std::thread::Builder::new()
            .name("exo-changelog-read".into())
            .spawn(move || {
                load_changelog_md();
                #[cfg(windows)]
                if let Some(handle) = handle {
                    handle.update_if(|s, _| s.whats_new.mode == Some(WhatsNewMode::All));
                }
            });
        if spawned.is_err() {
            CHANGELOG_WARMING.store(false, Ordering::Release);
        }
    }

    pub fn maybe_auto_open_whats_new(&mut self) {
        if self.whats_new.auto_shown
            || self.whats_new.sheet_open
            || !self.whats_new.answered
            || self.setup.open
            || self.palette_open
            || self.key_modal_open
            || self.downloads.open
            || self.room != Room::Library
            || self.open_game_id.is_some()
        {
            return;
        }
        let Some(ver) = self.whats_new.current_version.clone() else {
            return;
        };
        let seen = self.whats_new.seen_version.as_deref();
        if !missed_releases(&ver, seen).is_empty() {
            self.whats_new.auto_shown = true;
            self.whats_new.mode = Some(WhatsNewMode::Missed);
            self.sync_mouse_panel_visibility();
        }
    }

    pub fn close_whats_new(&mut self) {
        self.whats_new.mode = None;
        self.sync_mouse_panel_visibility();
        if let Some(ver) = self.whats_new.current_version.clone()
            && self.whats_new.seen_version.as_deref() != Some(ver.as_str())
        {
            self.whats_new.seen_version = Some(ver.clone());
            #[cfg(windows)]
            self.call_host_async(
                "settings.set",
                json!({ "whatsNewSeen": ver }),
                |_, _: Result<Value, String>| {},
            );
        }
    }

    fn whats_new_releases_shared(&self) -> Option<Arc<Vec<WhatsNewRelease>>> {
        let mode = self.whats_new.mode?;
        let ver = self
            .whats_new
            .current_version
            .as_deref()
            .or_else(|| bundled_releases().first().map(|r| r.version.as_str()))
            .unwrap_or("3.29.0");
        Some(match mode {
            WhatsNewMode::Missed => {
                Arc::new(missed_releases(ver, self.whats_new.seen_version.as_deref()))
            }
            WhatsNewMode::All => full_changelog_cached(ver),
        })
    }

    pub fn hydrate_version_from_settings_json(&mut self) {
        #[cfg(windows)]
        self.call_host_async(
            "settings.get",
            json!({}),
            |s, res: Result<Value, String>| {
                if let Ok(val) = res {
                    if let Some(v) = val.get("appVersion").and_then(|v| v.as_str()) {
                        s.whats_new.current_version = Some(v.to_string());
                    }
                    if let Some(seen) = val.get("whatsNewSeen").and_then(|v| v.as_str()) {
                        s.whats_new.seen_version = Some(seen.to_string());
                    }
                    s.maybe_auto_open_whats_new();
                }
            },
        );
    }
}

fn whats_new_icon_id(name: &str) -> &'static str {
    match name {
        "Library" => "library",
        "Home" => "home",
        "StoreBag" => "store",
        "Chats" => "chat",
        "Forum" => "megaphone",
        "Members" => "users",
        "MusicNotes" => "music",
        "Volume" => "volume",
        "VolumeLow" => "volume_low",
        "Headphones" => "headphones",
        "Mouse" => "mouse",
        "Settings" => "settings",
        "Calibrate" => "sliders",
        "Controller" => "gamepad",
        "Performance" => "zap",
        "FrameGen" => "cpu",
        "GraphicsCard" => "wrench",
        "Download" => "download",
        "AppUpdate" | "Refresh" => "refresh",
        "Drive" | "Compress" => "hard_drive",
        "Folder" => "folder",
        "FolderOpen" => "folder_plus",
        "Monitor" => "monitor",
        "AntiCheat" => "shield",
        "Encrypted" => "lock",
        "Mic" => "mic",
        "Key" => "key",
        "Notes" => "notes",
        "Scissors" => "scissors",
        "Search" => "search",
        "Server" => "server",
        "Trash" | "CleanUp" => "trash",
        "Live" => "screen_share",
        "Record" => "film",
        "ThisPc" => "app_window",
        "Info" => "info",
        "Gift" => "gift",
        "Hash" => "hash",
        "Smile" => "smile",
        "Maximize" => "maximize",
        "LinkPreview" => "link",
        "ImageUpload" | "Cover" => "camera",
        "Suspend" => "pause",
        "Calendar" => "bell",
        "EyeOff" => "bell_off",
        "Mail" => "send",
        "SelectMany" => "grid",
        "Appearance" => "star",
        _ => "sparkles",
    }
}

fn whats_new_icon(name: &str) -> El {
    let sz = 20.0;
    match whats_new_icon_id(name) {
        "library" => icon_library(sz, FG),
        "home" => icon_home(sz, FG),
        "store" => icon_store(sz, FG),
        "chat" => icon_chat(sz, FG),
        "megaphone" => icon_megaphone(sz, FG),
        "users" => icon_users(sz, FG),
        "music" => icon_music(sz, FG),
        "volume" => icon_volume(sz, FG),
        "volume_low" => icon_volume_low(sz, FG),
        "headphones" => icon_headphones(sz, FG),
        "mouse" => icon_mouse(sz, FG),
        "settings" => icon_settings(sz, FG),
        "sliders" => icon_sliders(sz, FG),
        "gamepad" => icon_gamepad(sz, FG),
        "zap" => icon_zap(sz, FG),
        "cpu" => icon_cpu(sz, FG),
        "wrench" => icon_wrench(sz, FG),
        "download" => icon_download(sz, FG),
        "refresh" => icon_refresh(sz, FG),
        "hard_drive" => icon_hard_drive(sz, FG),
        "folder" => icon_folder(sz, FG),
        "folder_plus" => icon_folder_plus(sz, FG),
        "monitor" => icon_monitor(sz, FG),
        "shield" => icon_shield(sz, FG),
        "lock" => icon_lock(sz, FG),
        "mic" => icon_mic(sz, FG),
        "key" => icon_key(sz, FG),
        "notes" => icon_notes(sz, FG),
        "scissors" => icon_scissors(sz, FG),
        "search" => icon_search(sz, FG),
        "server" => icon_server(sz, FG),
        "trash" => icon_trash(sz, FG),
        "screen_share" => icon_screen_share(sz, FG),
        "film" => icon_film(sz, FG),
        "app_window" => icon_app_window(sz, FG),
        "info" => icon_info(sz, FG),
        "gift" => icon_gift(sz, FG),
        "hash" => icon_hash(sz, FG),
        "smile" => icon_smile(sz, FG),
        "maximize" => icon_maximize(sz, FG),
        "link" => icon_link(sz, FG),
        "camera" => icon_camera(sz, FG),
        "pause" => icon_pause(sz, FG),
        "bell" => icon_bell(sz, FG),
        "bell_off" => icon_bell_off(sz, FG),
        "send" => icon_send(sz, FG),
        "grid" => icon_grid(sz, FG),
        "star" => icon_star(sz, FG),
        _ => icon_sparkles(sz, FG),
    }
}

#[derive(Clone)]
enum WhatsNewRow {
    Heading { label: String, first: bool },
    Item(WhatsNewItemWire),
}

fn render_whats_new_row(entry: &WhatsNewRow) -> El {
    let line_h = scaled(13.0) * 1.35;
    match entry {
        WhatsNewRow::Heading { label, first } => el()
            .w_full()
            .pt(if *first { 0.0 } else { 14.0 })
            .pb(4.0)
            .child(
                text(label.clone())
                    .font(type_section().lh(line_h))
                    .color(fg_muted()),
            ),
        WhatsNewRow::Item(item) => {
            let icon_circle = el()
                .size(40.0, 40.0)
                .radius(RADIUS_PILL)
                .fill(selected_fill())
                .center()
                .child(whats_new_icon(&item.icon));
            let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(
                text(item.title.clone())
                    .font(type_section().lh(line_h))
                    .color(FG)
                    .wrap(),
            );
            if !item.detail.is_empty() {
                words = words.child(
                    text(item.detail.clone())
                        .font(type_body().lh(line_h))
                        .color(fg_muted())
                        .wrap(),
                );
            }
            row()
                .w_full()
                .py(6.0)
                .gap(14.0)
                .center_y()
                .child(icon_circle)
                .child(words)
        }
    }
}

fn overlay_room(s: &AppState) -> (f32, f32) {
    let w_room = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * PAGE_GUTTER).max(320.0)
    } else {
        f32::MAX
    };
    let h_room = if s.chrome.window_height > 0.0 {
        (s.chrome.window_height - TITLEBAR_HEIGHT - 2.0 * PAGE_GUTTER).max(260.0)
    } else {
        f32::MAX
    };
    (w_room, h_room)
}

pub fn whats_new_layers(s: &AppState) -> Vec<El> {
    let Some(releases) = s.whats_new_releases_shared() else {
        return Vec::new();
    };
    let upcoming = if s.whats_new.available() || s.whats_new.busy() {
        s.whats_new.upcoming.as_ref()
    } else {
        None
    };
    if releases.is_empty() && upcoming.is_none() {
        return Vec::new();
    }

    let heading = match upcoming {
        Some(up) => format!("Coming in Exo {}", version_label(&up.version)),
        None => "Changelog".into(),
    };

    let mut flat_rows: Vec<WhatsNewRow> = Vec::new();
    let mut section_idx = 0usize;
    let mut push_release = |rel: &WhatsNewRelease| {
        if section_idx > 0 || upcoming.is_none() {
            flat_rows.push(WhatsNewRow::Heading {
                label: version_label(&rel.version),
                first: flat_rows.is_empty(),
            });
        }
        for item in &rel.items {
            flat_rows.push(WhatsNewRow::Item(item.clone()));
        }
        section_idx += 1;
    };
    if let Some(up) = upcoming {
        push_release(up);
    }
    for rel in releases.iter() {
        push_release(rel);
    }

    let rows_arc = Arc::new(flat_rows);
    let row_count = rows_arc.len();
    let list_col = if row_count > 30 {
        let rows_build = Arc::clone(&rows_arc);
        col()
            .key("whats-new-rows")
            .w_full()
            .px(4.0)
            .gap(4.0)
            .growth(GrowthSpec::default())
            .virtual_rows(
                row_count,
                scaled(58.0),
                |_s: &AppState, i| Cow::Owned(format!("wn-row-{i}")),
                move |_s: &AppState, i| {
                    rows_build
                        .get(i)
                        .map(render_whats_new_row)
                        .unwrap_or_else(el)
                },
            )
    } else {
        let mut c = col().key("whats-new-rows").w_full().px(4.0).gap(4.0);
        for (i, entry) in rows_arc.iter().enumerate() {
            c = c.child(render_whats_new_row(entry).key(format!("wn-row-{i}")));
        }
        c
    };

    let mut foot = row().w_full().gap(10.0);
    if upcoming.is_some() {
        let busy = s.whats_new.busy();
        let cont = Btn::secondary("whats-new-continue", "Continue")
            .on_press(|s: &mut AppState| s.close_whats_new())
            .grow(1.0)
            .autofocus();
        let install_label = if busy {
            s.whats_new.status.clone()
        } else {
            "Install update".into()
        };
        let install = Btn::primary("whats-new-install", install_label)
            .busy(busy)
            .on_press(|s: &mut AppState| s.start_app_update_install())
            .grow(1.0);
        foot = foot.child(cont).child(install);
    } else {
        foot = foot.child(
            Btn::primary("whats-new-continue", "Continue")
                .on_press(|s: &mut AppState| s.close_whats_new())
                .grow(1.0)
                .autofocus(),
        );
    }

    let (w_room, h_room) = overlay_room(s);
    let sheet_w = scaled(540.0).min(w_room);
    let sheet_max_h = scaled(760.0).min(h_room);
    let list_max_h = (sheet_max_h - scaled(184.0)).clamp(scaled(140.0), scaled(588.0));

    let mut card_inner = col()
        .w_full()
        .px(36.0)
        .pt(32.0)
        .pb(28.0)
        .gap(20.0)
        .child(
            row()
                .w_full()
                .justify_center()
                .child(text(heading).font(type_title()).color(FG)),
        )
        .child(
            col()
                .key("whats-new-list")
                .w_full()
                .max_h(list_max_h)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(24.0)))
                .child(list_col)
                .amoled_scroll_bar(),
        );

    if upcoming.is_some()
        && let Some(err) = s.whats_new.error_text()
    {
        card_inner = card_inner.child(
            row()
                .w_full()
                .justify_center()
                .child(text(err).font(type_body()).color(bad()).wrap()),
        );
    }

    card_inner = card_inner.child(foot);

    let card = apply_glass_over(
        col()
            .key("whats-new-sheet")
            .w(sheet_w)
            .max_h(sheet_max_h)
            .role("dialog")
            .label("Changelog")
            .radius(RADIUS_SHEET)
            .continuous_corners()
            .clip_rounded(RADIUS_SHEET)
            .hit()
            .cursor(Cursor::Default),
        ExoGlass::Sheet,
        GlassBackdrop::Black,
    )
    .motion(SPRING_BASE)
    .transition(modal_card_transition())
    .modal(true, |s: &mut AppState| s.close_whats_new())
    .modal_live(["top-bar"])
    .modal_scrim(scrim_fill())
    .child(card_inner);

    let host = col()
        .key("whats-new-host")
        .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
        .padding(PAGE_GUTTER)
        .center()
        .transition(Transition::none())
        .child(card);

    vec![host]
}

pub fn update_sheet_layers(s: &AppState) -> Vec<El> {
    if !s.whats_new.sheet_open {
        return Vec::new();
    }
    let (w_room, h_room) = overlay_room(s);
    let card_w = scaled(420.0).min(w_room);
    let version = s
        .whats_new
        .latest
        .as_deref()
        .map(|v| format!("Exo Launcher {}", version_label(v)))
        .unwrap_or_else(|| "Exo Launcher".into());
    let busy = s.whats_new.busy();
    let dismissible = s.whats_new.not_now && !busy;
    let failed_err = (!busy).then(|| s.whats_new.error_text()).flatten();

    let head = col()
        .w_full()
        .items_center()
        .gap(6.0)
        .child(text("Update available").font(type_title()).color(FG))
        .child(text(version).font(type_body()).color(fg_muted()));

    let mut inner = col()
        .w_full()
        .px(36.0)
        .pt(32.0)
        .pb(28.0)
        .gap(20.0)
        .child(head);

    if let Some(ref err) = failed_err {
        inner = inner.child(
            row()
                .w_full()
                .justify_center()
                .child(text(err.clone()).font(type_body()).color(bad()).wrap()),
        );
    }

    if busy {
        let (words, share) = update_words(&s.whats_new.status, s.whats_new.percent);
        inner = inner.child(
            col()
                .key("update-sheet-progress")
                .w_full()
                .gap(8.0)
                .items_center()
                .transition(
                    Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)),
                )
                .child(
                    text(words)
                        .font(type_small().features("'tnum' 1"))
                        .color(fg_muted()),
                )
                .child(activity_bar(share)),
        );
    } else {
        let mut foot = row()
            .key("update-sheet-actions")
            .w_full()
            .gap(10.0)
            .transition(Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)));
        if s.whats_new.not_now {
            foot = foot.child(
                Btn::secondary("update-not-now", "Not now")
                    .on_press(|s: &mut AppState| s.set_aside_update_sheet())
                    .grow(1.0),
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
            .grow(1.0)
            .autofocus(),
        );
        inner = inner.child(foot);
    }

    let base_card = apply_glass_over(
        col()
            .key("update-sheet")
            .w(card_w)
            .max_h(h_room)
            .role("alertdialog")
            .label("Update available")
            .radius(RADIUS_SHEET)
            .continuous_corners()
            .clip_rounded(RADIUS_SHEET)
            .hit()
            .cursor(Cursor::Default)
            .motion(SPRING_BASE)
            .transition(modal_card_transition())
            .child(inner),
        ExoGlass::Sheet,
        GlassBackdrop::Black,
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
        .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
        .padding(PAGE_GUTTER)
        .center()
        .transition(Transition::none())
        .child(card);

    vec![host]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_label_names_the_4_line_as_the_beta_and_leaves_older_releases_alone() {
        assert_eq!(version_label("4.0.0"), "0.1 beta");
        assert_eq!(version_label("v4.0.0+16da8f0b"), "0.1 beta");
        assert_eq!(version_label("4.0.2"), "0.1.2 beta");
        assert_eq!(version_label("4.1.0-dev"), "0.2 beta");
        assert_eq!(version_label("3.31.4"), "3.31.4");
        assert_eq!(version_label("5.0.0"), "5.0.0");
        assert_eq!(version_label(""), "");
    }

    #[test]
    fn compare_versions_orders_semver_and_ignores_suffixes() {
        assert_eq!(
            compare_versions("3.29.0", "3.28.9"),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            compare_versions("3.29.0-dev", "3.29.0"),
            std::cmp::Ordering::Equal
        );
        assert_eq!(
            compare_versions("3.10.0", "3.9.9"),
            std::cmp::Ordering::Greater
        );
    }

    #[test]
    fn missed_releases_filters_between_seen_and_current() {
        assert!(!bundled_releases().is_empty());
        assert!(missed_releases("3.29.0", Some("3.29.0")).is_empty());
        let first = missed_releases("3.29.0", None);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].version, "3.29.0");
        let range = missed_releases("3.29.0", Some("3.27.0"));
        assert!(range.iter().any(|r| r.version == "3.29.0"));
        assert!(range.iter().any(|r| r.version == "3.28.0"));
        assert!(!range.iter().any(|r| r.version == "3.27.0"));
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

    #[test]
    fn versions_new_event_pushes_actionable_notice() {
        let mut s = AppState::default();
        assert!(s.apply_host_event(HostEvent::Raw {
            event: "versions.new".into(),
            data: json!({
                "id": "nvidia",
                "name": "NVIDIA Driver",
                "version": "572.16",
                "installed": "566.36",
                "page": "drivers"
            }),
        }));
        let n = s.notices.back().expect("versions notice");
        assert_eq!(n.title.as_deref(), Some("NVIDIA Driver 572.16"));
        assert_eq!(n.text, "Out now. You have 566.36.");
        assert!(n.action.is_some());
    }

    #[test]
    fn full_changelog_shows_bundled_releases_until_the_older_changelog_lands() {
        let bundled_only = full_changelog_with("3.30.2", None);
        assert!(!bundled_only.is_empty());
        assert!(!bundled_only.iter().any(|r| r.version == "1.0.0"));
        let older = "# Changelog\n\n## 1.0.0 — 2025-01-01\n\n### Added\n- First release\n";
        let with_older = full_changelog_with("3.30.2", Some(older));
        assert_eq!(with_older.len(), bundled_only.len() + 1);
        assert_eq!(with_older.last().map(|r| r.version.as_str()), Some("1.0.0"));
    }

    #[test]
    fn opening_all_releases_warms_the_changelog_off_the_calling_thread() {
        let mut s = AppState::default();
        s.open_whats_new_all();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while loaded_changelog_md().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(loaded_changelog_md().is_some_and(|md| !md.is_empty()));
        assert!(
            full_changelog("3.30.2")
                .iter()
                .any(|r| r.version == "1.0.0")
        );
    }

    #[test]
    fn lazy_changelog_loads_from_repo_and_gzip() {
        load_changelog_md();
        let releases = full_changelog("3.30.2");
        assert!(releases.len() >= 10);
        assert!(releases.iter().any(|r| r.version == "1.0.0"));
        use std::io::Write;
        let tmp =
            std::env::temp_dir().join(format!("exo-changelog-test-{}.gz", std::process::id()));
        {
            let f = std::fs::File::create(&tmp).expect("create temp gz");
            let mut enc = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            enc.write_all(
                "# Changelog\n\n## 2.0.0 — 2026-01-01\n\n### Added\n- Fast path\n".as_bytes(),
            )
            .expect("write gz");
            enc.finish().expect("finish gz");
        }
        let decoded = read_gzip_changelog(&tmp).expect("decode gz");
        let _ = std::fs::remove_file(&tmp);
        let parsed = parse_changelog_md(&decoded);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].version, "2.0.0");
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

    #[test]
    fn full_changelog_cache_reuses_arc_between_calls() {
        load_changelog_md();
        let a = full_changelog_cached("3.30.2");
        let b = full_changelog_cached("3.30.2");
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[test]
    fn whats_new_latest_release_uses_distinct_sensible_icons() {
        let releases = bundled_releases();
        let latest = releases.first().expect("latest release");
        let mut seen = std::collections::HashSet::new();
        for item in &latest.items {
            let icon_id = whats_new_icon_id(&item.icon);
            assert!(
                seen.insert(icon_id),
                "unrelated items in latest release share icon {icon_id}: {}",
                item.title
            );
        }
        assert_ne!(whats_new_icon_id("Live"), whats_new_icon_id("Record"));
        assert_ne!(
            whats_new_icon_id("Performance"),
            whats_new_icon_id("FrameGen")
        );
        assert_ne!(
            whats_new_icon_id("AntiCheat"),
            whats_new_icon_id("Encrypted")
        );
        assert_eq!(whats_new_icon_id("Info"), "info");
    }
}
