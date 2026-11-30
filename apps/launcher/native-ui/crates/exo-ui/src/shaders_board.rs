use std::collections::{HashMap, HashSet};

pub const SHADER_STALL_TIMEOUT_SECS: f64 = 20.0;
pub const SHADER_COMPILE_UNAVAILABLE: &str = "Precompiling is unavailable in this build.";
pub const SHADER_STALLED_LINE: &str = "Not progressing. Try again";
pub const SHADER_NOTHING_TO_COMPILE: &str = "Nothing found to compile";
pub const SHADER_WAITING_LINE: &str = "Waiting for shader engine";
pub const SHADER_PROGRESS_BAR_H: f32 = 3.0;
const SHADER_ROUGH: f64 = 1.5;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShaderEstimateInfo {
    pub seconds: f64,
    pub low_seconds: Option<f64>,
    pub learned: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShaderSnapshotGame {
    pub id: String,
    pub name: String,
    pub status: Option<String>,
    pub status_text: Option<String>,
    pub status_reason: Option<String>,
    pub tone: Option<String>,
    pub compiling: bool,
    pub queued: bool,
    pub in_add_all_ready: bool,
    pub pipelines: Option<u64>,
    pub shaders: Option<u64>,
    pub cache_text: Option<String>,
    pub error: Option<String>,
    pub estimate: Option<ShaderEstimateInfo>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShaderQueueCurrent {
    pub id: String,
    pub name: Option<String>,
    pub stage: Option<String>,
    pub stage_text: Option<String>,
    pub done: Option<u64>,
    pub total: Option<u64>,
    pub failed: Option<u64>,
    pub skipped: Option<u64>,
    pub bytes: Option<u64>,
    pub percent: Option<f64>,
    pub progress_text: Option<String>,
    pub detail: Option<String>,
    pub note: Option<String>,
    pub time_left: Option<String>,
    pub current_item: Option<String>,
    pub heartbeat: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShaderFinishedItem {
    pub id: String,
    pub stage: String,
    pub done: Option<u64>,
    pub total: Option<u64>,
    pub error: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShaderQueueSnapshot {
    pub running: bool,
    pub compiling: bool,
    pub paused: bool,
    pub can_start: bool,
    pub current: Option<ShaderQueueCurrent>,
    pub waiting_ids: Vec<String>,
    pub finished: Vec<ShaderFinishedItem>,
    pub heartbeat: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShaderCacheSnapshot {
    pub used_text: Option<String>,
    pub limit_text: Option<String>,
    pub off_message: Option<String>,
    pub old_driver_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShaderSnapshot {
    pub rev: u64,
    pub status: Option<String>,
    pub scanning: bool,
    pub scan_progress: Option<String>,
    pub after_update_line: Option<String>,
    pub driver_line: Option<String>,
    pub heartbeat: Option<u64>,
    pub cache: ShaderCacheSnapshot,
    pub queue: ShaderQueueSnapshot,
    pub games: Option<Vec<ShaderSnapshotGame>>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShaderProgressUpdate {
    pub rev: u64,
    pub queue: ShaderQueueSnapshot,
    pub game_id: Option<String>,
    pub game_percent: Option<f64>,
    pub game_status_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderAddonNotice {
    pub present: bool,
    pub can_compile: Option<bool>,
    pub capability_reason: Option<String>,
}

impl Default for ShaderAddonNotice {
    fn default() -> Self {
        Self {
            present: true,
            can_compile: None,
            capability_reason: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShaderRebuildNotice {
    pub state: String,
    pub ready: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShaderWorkPhase {
    #[default]
    Idle,
    WaitingForProgress,
    Working,
    Paused,
    Stalled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShaderScanPhase {
    #[default]
    Idle,
    WaitingForProgress,
    Scanning,
    Stalled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderGameOutcome {
    Compiled { done: u64, total: Option<u64> },
    NothingFound,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShaderProgressFingerprint {
    pub current_id: Option<String>,
    pub stage: Option<String>,
    pub stage_text: Option<String>,
    pub done: Option<u64>,
    pub total: Option<u64>,
    pub failed: Option<u64>,
    pub skipped: Option<u64>,
    pub bytes: Option<u64>,
    pub percent_tenths: Option<u32>,
    pub progress_text: Option<String>,
    pub detail: Option<String>,
    pub note: Option<String>,
    pub current_item: Option<String>,
    pub heartbeat: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShaderUpdateResult {
    pub structural: bool,
    pub wake_at: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShaderLiveDisplay {
    pub summary: String,
    pub active_pill: String,
    pub active_sub: String,
    pub fraction: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderHeaderAction {
    None,
    Compile {
        disabled: bool,
        ready_ids: Vec<String>,
        can_start_queue: bool,
    },
    StopOnly,
    PauseStop {
        paused: bool,
    },
    Retry {
        show_stop: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderSummaryView {
    None,
    LiveWorking,
    Static(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderTileView {
    pub id: String,
    pub title: String,
    pub raw_name: String,
    pub subtitle: String,
    pub pill: String,
    pub queued: bool,
    pub stalled: bool,
    pub interactive: bool,
    pub live_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderBoardView {
    pub present: bool,
    pub can_compile: bool,
    pub has_games: bool,
    pub scanning: bool,
    pub scan_disabled: bool,
    pub header_action: ShaderHeaderAction,
    pub summary: ShaderSummaryView,
    pub reduced_line: Option<String>,
    pub stalled_line: Option<String>,
    pub cache_off: Option<(String, bool)>,
    pub old_driver_note: Option<(String, bool)>,
    pub error_line: Option<String>,
    pub tiles: Vec<ShaderTileView>,
    pub total_tile_count: usize,
    pub empty_message: Option<String>,
}

pub struct ShaderBoardCore {
    pub present: bool,
    pub can_compile: bool,
    pub unavailable_reason: Option<String>,
    pub disabled_actions: HashSet<String>,
    pub error: Option<String>,
    pub cache_off: Option<String>,
    pub old_driver_note: Option<String>,
    pub queue_can_start: bool,
    pub games: Vec<ShaderSnapshotGame>,
    pub work_phase: ShaderWorkPhase,
    pub scan_phase: ShaderScanPhase,
    pub last_rev: u64,
    pub last_fingerprint: Option<ShaderProgressFingerprint>,
    pub last_progress_at: Option<f64>,
    pub last_scan_fingerprint: Option<(Option<String>, usize, Option<String>)>,
    pub last_scan_at: Option<f64>,
    pub clock_now: f64,
    pub active_game_id: Option<String>,
    pub active_game_name: Option<String>,
    pub active_stage: Option<String>,
    pub active_stage_text: Option<String>,
    pub active_done: Option<u64>,
    pub active_total: Option<u64>,
    pub active_percent: Option<f64>,
    pub active_progress_text: Option<String>,
    pub active_time_left: Option<String>,
    pub active_waiting_ids: Vec<String>,
    pub last_stalled_game_id: Option<String>,
    pub last_stalled_was_scan: bool,
    pub requested_compile_ids: HashSet<String>,
    pub game_outcomes: HashMap<String, ShaderGameOutcome>,
    pub driver_cache_line: Option<String>,
}

impl Default for ShaderBoardCore {
    fn default() -> Self {
        Self {
            present: true,
            can_compile: true,
            unavailable_reason: None,
            disabled_actions: HashSet::new(),
            error: None,
            cache_off: None,
            old_driver_note: None,
            queue_can_start: false,
            games: Vec::new(),
            work_phase: ShaderWorkPhase::Idle,
            scan_phase: ShaderScanPhase::Idle,
            last_rev: 0,
            last_fingerprint: None,
            last_progress_at: None,
            last_scan_fingerprint: None,
            last_scan_at: None,
            clock_now: 0.0,
            active_game_id: None,
            active_game_name: None,
            active_stage: None,
            active_stage_text: None,
            active_done: None,
            active_total: None,
            active_percent: None,
            active_progress_text: None,
            active_time_left: None,
            active_waiting_ids: Vec::new(),
            last_stalled_game_id: None,
            last_stalled_was_scan: false,
            requested_compile_ids: HashSet::new(),
            game_outcomes: HashMap::new(),
            driver_cache_line: None,
        }
    }
}

pub fn format_shader_count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

pub fn shader_count_label(n: u64) -> String {
    if n == 1 {
        "1 shader".into()
    } else {
        format!("{} shaders", format_shader_count(n))
    }
}

pub fn plain_shader_words(raw: &str) -> String {
    let mut out = raw.trim().to_string();
    for (from, to) in [
        ("pipeline state objects", "shaders"),
        ("Pipeline state objects", "Shaders"),
        ("pipeline state object", "shader"),
        ("Pipeline state object", "Shader"),
        ("PSOs", "shaders"),
        ("PSO", "shader"),
        ("pipelines", "shaders"),
        ("Pipelines", "Shaders"),
        ("pipeline", "shader"),
        ("Pipeline", "Shader"),
        ("NDJSON", "messages"),
    ] {
        if out.contains(from) {
            out = out.replace(from, to);
        }
    }
    out
}

pub fn whole_percent(percent: f64) -> Option<u32> {
    if !percent.is_finite() {
        return None;
    }
    let share = (percent / 100.0).clamp(0.0, 1.0);
    let cap = if share < 1.0 { 99 } else { 100 };
    Some(((share * 100.0 + 1e-9).floor() as u32).min(cap))
}

fn percent_to_tenths(percent: f64) -> Option<u32> {
    if !percent.is_finite() {
        return None;
    }
    Some((percent.clamp(0.0, 100.0) * 10.0).round() as u32)
}

fn strip_trademarks(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '®' || chars[i] == '™' {
            i += 1;
            continue;
        }
        if chars[i] == '(' {
            if i + 2 < chars.len()
                && chars[i + 2] == ')'
                && matches!(chars[i + 1].to_ascii_lowercase(), 'r' | 'c')
            {
                i += 3;
                continue;
            }
            if i + 3 < chars.len()
                && chars[i + 3] == ')'
                && chars[i + 1].eq_ignore_ascii_case(&'t')
                && chars[i + 2].eq_ignore_ascii_case(&'m')
            {
                i += 4;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn shader_title(raw: &str) -> String {
    strip_trademarks(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn friendly_shader_status(raw: &str) -> String {
    match raw.trim() {
        "Ready to compile" => "Ready to prepare".into(),
        "Linking pipelines" => "Preparing shaders".into(),
        "Compiling its first launch" => "Preparing shaders for its first launch".into(),
        "Every game is compiled" => "All games are ready".into(),
        other => plain_shader_words(other),
    }
}

struct ShaderSpan {
    low: f64,
    high: f64,
    learned: bool,
}

fn shader_js_round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

fn shader_span(est: &ShaderEstimateInfo, share: f64) -> ShaderSpan {
    let sure = est.learned && est.low_seconds.is_none();
    let low = est.low_seconds.unwrap_or(if sure {
        est.seconds
    } else {
        est.seconds / SHADER_ROUGH
    }) * share;
    let high = if est.low_seconds.is_some() || sure {
        est.seconds
    } else {
        est.seconds * SHADER_ROUGH
    } * share;
    ShaderSpan {
        low,
        high,
        learned: sure,
    }
}

fn shader_minute_text(minutes: i64) -> String {
    let h = minutes / 60;
    let m = minutes % 60;
    if h > 0 {
        if m > 0 {
            format!("{h} h {m} min")
        } else {
            format!("{h} h")
        }
    } else {
        format!("{m} min")
    }
}

fn shader_round_span(seconds: f64) -> String {
    if seconds < 60.0 {
        return "under a minute".into();
    }
    let minutes = seconds / 60.0;
    let step: i64 = if minutes < 10.0 {
        1
    } else if minutes < 60.0 {
        5
    } else if minutes < 600.0 {
        10
    } else {
        60
    };
    let rounded = (shader_js_round(minutes / step as f64) * step).max(step);
    shader_minute_text(rounded)
}

pub fn shader_range_text(low: f64, high: f64) -> String {
    if high < 60.0 {
        return "under a minute".into();
    }
    let minutes = high / 60.0;
    let step: i64 = if minutes < 10.0 {
        1
    } else if minutes < 60.0 {
        5
    } else if minutes < 600.0 {
        30
    } else {
        60
    };
    let top = (shader_js_round(minutes / step as f64) * step).max(step);
    let bottom = shader_js_round(low / 60.0 / step as f64) * step;
    if bottom <= 0 {
        return format!("up to {}", shader_minute_text(top));
    }
    if bottom >= top {
        return format!("about {}", shader_minute_text(top));
    }
    if top < 60 {
        return format!("{bottom}–{}", shader_minute_text(top));
    }
    if bottom % 60 == 0 && top % 60 == 0 {
        format!("{}–{} h", bottom / 60, top / 60)
    } else {
        format!("{}–{}", shader_minute_text(bottom), shader_minute_text(top))
    }
}

pub fn format_shader_estimate(est: &ShaderEstimateInfo) -> String {
    let span = shader_span(est, 1.0);
    if !span.learned {
        shader_range_text(span.low, span.high)
    } else if span.high < 60.0 {
        "under a minute".into()
    } else {
        format!("about {}", shader_round_span(span.high))
    }
}

pub fn resolve_shader_estimate(
    sg: &ShaderSnapshotGame,
    shader_estimates: &HashMap<String, f64>,
) -> Option<ShaderEstimateInfo> {
    sg.estimate.clone().or_else(|| {
        shader_estimates
            .get(&sg.id)
            .copied()
            .map(|seconds| ShaderEstimateInfo {
                seconds,
                low_seconds: None,
                learned: false,
            })
    })
}

pub fn shader_poster_subtitle(
    sg: &ShaderSnapshotGame,
    place: Option<usize>,
    estimate: Option<&ShaderEstimateInfo>,
) -> String {
    let time = if place.is_some() || sg.in_add_all_ready {
        estimate.map(format_shader_estimate)
    } else {
        None
    };
    if let Some(pos) = place {
        let head = if pos == 1 {
            "Next".to_string()
        } else {
            format!("#{pos}")
        };
        return match time {
            Some(t) => format!("{head} · {t}"),
            None => head,
        };
    }
    time.or_else(|| sg.status_text.as_deref().map(friendly_shader_status))
        .unwrap_or_default()
}

fn shader_eta_text(span: ShaderSpan, floor: bool, running: bool) -> Option<String> {
    if span.high <= 0.0 {
        return None;
    }
    let left = if running { " left" } else { "" };
    if floor {
        return (span.low >= 60.0).then(|| format!("over {}{left}", shader_round_span(span.low)));
    }
    if !span.learned {
        return Some(format!("{}{left}", shader_range_text(span.low, span.high)));
    }
    if span.high < 60.0 {
        return Some(format!("under a minute{left}"));
    }
    Some(format!("about {}{left}", shader_round_span(span.high)))
}

fn shader_summary_line(left: usize, working: bool, eta: Option<String>) -> String {
    let games = if left == 1 { "game" } else { "games" };
    match (left, working, eta) {
        (0, _, _) => String::new(),
        (n, true, Some(t)) => format!("Compiling {n} {games}, {t}"),
        (n, true, None) => format!("Compiling {n} {games}"),
        (n, false, Some(t)) => format!("{n} {games} to compile, {t} in all"),
        (n, false, None) => format!("{n} {games} to compile"),
    }
}

pub fn shader_pill(compiling: bool, percent: Option<f64>, queued: bool, good: bool) -> String {
    if compiling {
        return match percent.and_then(whole_percent) {
            Some(pct) => format!("Compiling {pct}%"),
            None => "Compiling".into(),
        };
    }
    if queued {
        return "Queued".into();
    }
    if good {
        return "Up to date".into();
    }
    "Compile".into()
}

pub fn extract_progress_fingerprint(
    queue: &ShaderQueueSnapshot,
    game_id: Option<&str>,
    game_percent: Option<f64>,
    game_status_reason: Option<&str>,
    app_heartbeat: Option<u64>,
) -> ShaderProgressFingerprint {
    let cur = queue.current.as_ref();
    let current_id = cur
        .map(|c| c.id.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| game_id.map(str::to_string).filter(|s| !s.is_empty()));
    let percent = cur.and_then(|c| c.percent).or(game_percent);
    let current_item = cur.and_then(|c| c.current_item.clone()).or_else(|| {
        game_status_reason
            .map(str::to_string)
            .filter(|s| !s.is_empty())
    });
    let heartbeat = cur
        .and_then(|c| c.heartbeat)
        .or(queue.heartbeat)
        .or(app_heartbeat);

    ShaderProgressFingerprint {
        current_id,
        stage: cur.and_then(|c| c.stage.clone()),
        stage_text: cur.and_then(|c| c.stage_text.clone()),
        done: cur.and_then(|c| c.done),
        total: cur.and_then(|c| c.total),
        failed: cur.and_then(|c| c.failed),
        skipped: cur.and_then(|c| c.skipped),
        bytes: cur.and_then(|c| c.bytes),
        percent_tenths: percent.and_then(percent_to_tenths),
        progress_text: cur.and_then(|c| c.progress_text.clone()),
        detail: cur.and_then(|c| c.detail.clone()),
        note: cur.and_then(|c| c.note.clone()),
        current_item,
        heartbeat,
    }
}

pub fn has_progress_payload(fp: &ShaderProgressFingerprint) -> bool {
    fp.current_id.is_some()
        && (fp.done.is_some()
            || fp.total.is_some()
            || fp.bytes.is_some()
            || fp.percent_tenths.is_some()
            || fp.progress_text.is_some()
            || fp.current_item.is_some()
            || fp.heartbeat.is_some()
            || fp.stage.as_deref().is_some_and(|s| {
                matches!(s, "indexing" | "planning" | "materializing" | "warming")
            }))
}

pub fn progress_advanced(
    prev: &ShaderProgressFingerprint,
    next: &ShaderProgressFingerprint,
) -> bool {
    if !has_progress_payload(next) {
        return false;
    }
    if next.current_id != prev.current_id {
        return true;
    }
    if next.done > prev.done {
        return true;
    }
    if next.failed > prev.failed || next.skipped > prev.skipped {
        return true;
    }
    if next.bytes > prev.bytes {
        return true;
    }
    if next.percent_tenths > prev.percent_tenths {
        return true;
    }
    if next.stage != prev.stage && next.stage.is_some() {
        return true;
    }
    if next.stage_text != prev.stage_text && next.stage_text.is_some() {
        return true;
    }
    if next.progress_text != prev.progress_text && next.progress_text.is_some() {
        return true;
    }
    if next.current_item != prev.current_item && next.current_item.is_some() {
        return true;
    }
    if next.heartbeat != prev.heartbeat && next.heartbeat.is_some() {
        return true;
    }
    if next.total != prev.total && next.total.unwrap_or(0) > 0 {
        return true;
    }
    false
}

fn looks_not_supported(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("not supported")
        || lower.contains("unsupported")
        || lower.contains("unknown method")
        || lower.contains("not available in safe mode")
        || lower.contains("not implemented")
        || lower.contains("unavailable")
}

impl ShaderBoardCore {
    pub fn is_working(&self) -> bool {
        self.can_compile && self.work_phase == ShaderWorkPhase::Working
    }

    pub fn is_stalled(&self) -> bool {
        self.work_phase == ShaderWorkPhase::Stalled || self.scan_phase == ShaderScanPhase::Stalled
    }

    pub fn is_scanning(&self) -> bool {
        self.scan_phase == ShaderScanPhase::Scanning
    }

    pub fn is_paused(&self) -> bool {
        self.can_compile && self.work_phase == ShaderWorkPhase::Paused
    }

    pub fn is_waiting(&self) -> bool {
        self.can_compile && self.work_phase == ShaderWorkPhase::WaitingForProgress
    }

    pub fn set_addon(&mut self, addon: &ShaderAddonNotice) -> bool {
        let mut changed = self.present != addon.present;
        self.present = addon.present;
        if let Some(cc) = addon.can_compile {
            changed |= self.set_capability(cc, addon.capability_reason.clone());
        }
        changed
    }

    pub fn set_capability(&mut self, can_compile: bool, reason: Option<String>) -> bool {
        let next_reason = if can_compile {
            None
        } else {
            Some(
                reason
                    .map(|r| plain_shader_words(&r))
                    .filter(|r| !r.is_empty())
                    .unwrap_or_else(|| SHADER_COMPILE_UNAVAILABLE.to_string()),
            )
        };
        let changed = self.can_compile != can_compile || self.unavailable_reason != next_reason;
        self.can_compile = can_compile;
        self.unavailable_reason = next_reason;
        if !can_compile {
            self.disabled_actions.insert("compile".into());
            self.clear_work_state();
        } else {
            self.disabled_actions.remove("compile");
        }
        changed
    }

    pub fn record_action_error(
        &mut self,
        action_key: &str,
        not_supported: bool,
        message: &str,
    ) -> String {
        let clean = plain_shader_words(message);
        let unsupported = not_supported || looks_not_supported(&clean);
        if unsupported {
            let is_compile = action_key == "compile" || action_key.starts_with("game:");
            if is_compile {
                self.set_capability(false, Some(clean.clone()));
            } else {
                self.disabled_actions.insert(action_key.to_string());
            }
        }
        self.error = Some(clean.clone());
        clean
    }

    pub fn record_zero_pipelines(&mut self, id: &str) -> bool {
        if id.is_empty() {
            return false;
        }
        self.requested_compile_ids.remove(id);
        let outcome = ShaderGameOutcome::NothingFound;
        if self.game_outcomes.get(id) != Some(&outcome) {
            self.game_outcomes.insert(id.to_string(), outcome);
            true
        } else {
            false
        }
    }

    pub fn clear_error(&mut self) {
        self.error = None;
    }

    pub fn note_compile_requested(&mut self, ids: &[String]) {
        self.error = None;
        for id in ids {
            if !id.is_empty() {
                self.requested_compile_ids.insert(id.clone());
                self.game_outcomes.remove(id);
            }
        }
        if self.work_phase == ShaderWorkPhase::Stalled {
            self.work_phase = ShaderWorkPhase::Idle;
            self.last_progress_at = None;
            self.last_fingerprint = None;
        }
    }

    pub fn note_scan_requested(&mut self) {
        self.error = None;
        if self.scan_phase == ShaderScanPhase::Stalled {
            self.scan_phase = ShaderScanPhase::Idle;
            self.last_scan_at = None;
            self.last_scan_fingerprint = None;
        }
    }

    pub fn rebase_rev(&mut self) {
        self.last_rev = 0;
    }

    fn clear_work_state(&mut self) {
        self.work_phase = ShaderWorkPhase::Idle;
        self.last_fingerprint = None;
        self.last_progress_at = None;
        self.active_game_id = None;
        self.active_game_name = None;
        self.active_stage = None;
        self.active_stage_text = None;
        self.active_done = None;
        self.active_total = None;
        self.active_percent = None;
        self.active_progress_text = None;
        self.active_time_left = None;
        self.active_waiting_ids.clear();
    }

    fn format_driver_cache_line(
        cache: &ShaderCacheSnapshot,
        driver_line: Option<&str>,
        games_count: usize,
    ) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        match (
            cache.used_text.as_deref().filter(|s| !s.is_empty()),
            cache.limit_text.as_deref().filter(|s| !s.is_empty()),
        ) {
            (Some(u), Some(l)) => parts.push(format!("Driver cache {u} ({l})")),
            (Some(u), None) => parts.push(format!("Driver cache {u}")),
            _ => {}
        }
        if let Some(dl) = driver_line.filter(|s| !s.is_empty()) {
            parts.push(dl.to_string());
        }
        if games_count > 0 {
            let word = if games_count == 1 { "game" } else { "games" };
            parts.push(format!("{games_count} {word} found"));
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" · "))
        }
    }

    pub fn active_pill_text(&self) -> String {
        if let Some(pct) = self.active_percent.and_then(whole_percent) {
            return format!("Compiling {pct}%");
        }
        if let Some(ref st) = self.active_stage_text {
            let clean = plain_shader_words(st);
            if !clean.is_empty() {
                return clean;
            }
        }
        "Compiling".into()
    }

    pub fn active_sub_text(&self) -> String {
        if let (Some(done), Some(total)) = (self.active_done, self.active_total)
            && total > 0
        {
            if let Some(pct) = self.active_percent.and_then(whole_percent) {
                return format!(
                    "{pct}% · {} of {} shaders",
                    format_shader_count(done),
                    format_shader_count(total)
                );
            }
            return format!(
                "{} of {} shaders",
                format_shader_count(done),
                format_shader_count(total)
            );
        }
        if let Some(ref pt) = self.active_progress_text {
            let clean = plain_shader_words(pt);
            if !clean.is_empty() {
                return clean;
            }
        }
        if let Some(pct) = self.active_percent.and_then(whole_percent) {
            return format!("Compiling · {pct}%");
        }
        if let Some(ref st) = self.active_stage_text {
            let clean = plain_shader_words(st);
            if !clean.is_empty() {
                return clean;
            }
        }
        "Compiling shaders".into()
    }

    pub fn working_summary_text(&self) -> String {
        let count = self.active_waiting_ids.len() + usize::from(self.active_game_id.is_some());
        let games = if count <= 1 { "game" } else { "games" };
        let head = if count > 1 {
            format!("Compiling {count} {games}")
        } else {
            "Compiling 1 game".to_string()
        };
        let mut parts = vec![head];
        if let Some(pct) = self.active_percent.and_then(whole_percent) {
            parts.push(format!("{pct}%"));
        }
        if let (Some(done), Some(total)) = (self.active_done, self.active_total)
            && total > 0
        {
            parts.push(format!(
                "{} of {} shaders",
                format_shader_count(done),
                format_shader_count(total)
            ));
        } else if let Some(ref pt) = self.active_progress_text {
            let clean = plain_shader_words(pt);
            if !clean.is_empty() {
                parts.push(clean);
            }
        }
        if let Some(ref left) = self.active_time_left
            && left != "—"
            && !left.is_empty()
        {
            parts.push(left.clone());
        }
        parts.join(" · ")
    }

    pub fn completion_summary_text(&self) -> Option<String> {
        let mut compiled_games = 0usize;
        let mut compiled_shaders = 0u64;
        let mut nothing_games = 0usize;
        for outcome in self.game_outcomes.values() {
            match outcome {
                ShaderGameOutcome::Compiled { done, .. } => {
                    compiled_games += 1;
                    compiled_shaders = compiled_shaders.saturating_add(*done);
                }
                ShaderGameOutcome::NothingFound => {
                    nothing_games += 1;
                }
                ShaderGameOutcome::Failed(_) => {}
            }
        }
        if compiled_games > 0 {
            if compiled_games == 1 {
                Some(format!(
                    "Done · {} compiled",
                    shader_count_label(compiled_shaders)
                ))
            } else {
                Some(format!(
                    "Done · {} compiled across {compiled_games} games",
                    shader_count_label(compiled_shaders)
                ))
            }
        } else if nothing_games > 0 {
            Some(SHADER_NOTHING_TO_COMPILE.into())
        } else {
            None
        }
    }

    pub fn live_display(&self) -> ShaderLiveDisplay {
        match self.work_phase {
            ShaderWorkPhase::Working if self.can_compile => {
                let frac = self
                    .active_percent
                    .filter(|p| p.is_finite())
                    .map(|p| (p / 100.0).clamp(0.0, 1.0) as f32)
                    .or_else(|| {
                        let done = self.active_done?;
                        let total = self.active_total.filter(|&t| t > 0)?;
                        Some((done as f64 / total as f64).clamp(0.0, 1.0) as f32)
                    });
                ShaderLiveDisplay {
                    summary: self.working_summary_text(),
                    active_pill: self.active_pill_text(),
                    active_sub: self.active_sub_text(),
                    fraction: frac,
                }
            }
            ShaderWorkPhase::Paused if self.can_compile => ShaderLiveDisplay {
                summary: "Paused".into(),
                active_pill: "Paused".into(),
                active_sub: "Paused".into(),
                fraction: None,
            },
            ShaderWorkPhase::WaitingForProgress if self.can_compile => ShaderLiveDisplay {
                summary: SHADER_WAITING_LINE.into(),
                active_pill: "Waiting".into(),
                active_sub: "Waiting to start".into(),
                fraction: None,
            },
            ShaderWorkPhase::Stalled => ShaderLiveDisplay {
                summary: SHADER_STALLED_LINE.into(),
                active_pill: "Try again".into(),
                active_sub: "Not progressing".into(),
                fraction: None,
            },
            _ => ShaderLiveDisplay {
                summary: if self.scan_phase == ShaderScanPhase::Stalled {
                    SHADER_STALLED_LINE.into()
                } else {
                    String::new()
                },
                active_pill: String::new(),
                active_sub: String::new(),
                fraction: None,
            },
        }
    }

    fn ingest_finished_queue_items(&mut self, finished: &[ShaderFinishedItem]) -> bool {
        let mut changed = false;
        for item in finished {
            if item.id.is_empty() {
                continue;
            }
            let next_outcome = match item.stage.as_str() {
                "done" => {
                    if item.total == Some(0)
                        || (item.done == Some(0) && item.total.unwrap_or(0) == 0)
                    {
                        Some(ShaderGameOutcome::NothingFound)
                    } else {
                        item.done.or(item.total).filter(|&n| n > 0).map(|count| {
                            ShaderGameOutcome::Compiled {
                                done: count,
                                total: item.total,
                            }
                        })
                    }
                }
                "failed" => {
                    let msg = item
                        .error
                        .as_deref()
                        .or(item.note.as_deref())
                        .map(plain_shader_words)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "Compilation failed. Try again.".into());
                    Some(ShaderGameOutcome::Failed(msg))
                }
                _ => None,
            };
            if let Some(outcome) = next_outcome {
                self.requested_compile_ids.remove(&item.id);
                if self.game_outcomes.get(&item.id) != Some(&outcome) {
                    self.game_outcomes.insert(item.id.clone(), outcome);
                    changed = true;
                }
            }
        }
        changed
    }

    fn ingest_games_outcomes(&mut self, games: &[ShaderSnapshotGame]) -> bool {
        let mut changed = false;
        for g in games {
            if !self.requested_compile_ids.contains(&g.id) {
                continue;
            }
            if g.compiling || g.queued {
                continue;
            }
            let total_known = g.pipelines.or(g.shaders);
            let next_outcome = if total_known == Some(0)
                || g.status_reason
                    .as_deref()
                    .is_some_and(|r| r.to_ascii_lowercase().contains("0 pipeline"))
            {
                Some(ShaderGameOutcome::NothingFound)
            } else if g.status.as_deref() == Some("warmed")
                || g.status_text
                    .as_deref()
                    .is_some_and(|t| matches!(t, "Warmed" | "Precompiled" | "Compiled"))
            {
                if let Some(n) = total_known.filter(|&n| n > 0) {
                    Some(ShaderGameOutcome::Compiled {
                        done: n,
                        total: Some(n),
                    })
                } else {
                    Some(ShaderGameOutcome::NothingFound)
                }
            } else {
                g.error
                    .as_ref()
                    .map(|err| ShaderGameOutcome::Failed(plain_shader_words(err)))
            };
            if let Some(outcome) = next_outcome {
                self.requested_compile_ids.remove(&g.id);
                if self.game_outcomes.get(&g.id) != Some(&outcome) {
                    self.game_outcomes.insert(g.id.clone(), outcome);
                    changed = true;
                }
            }
        }
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_queue_inner(
        &mut self,
        rev: u64,
        queue: &ShaderQueueSnapshot,
        game_id: Option<&str>,
        game_percent: Option<f64>,
        game_status_reason: Option<&str>,
        app_status: Option<&str>,
        app_heartbeat: Option<u64>,
        games_updated: bool,
        now: f64,
    ) -> ShaderUpdateResult {
        self.clock_now = now;
        if rev > 0 && self.last_rev > 0 && rev < self.last_rev {
            return ShaderUpdateResult {
                structural: false,
                wake_at: self.next_wake_at(),
            };
        }
        let rev_advanced = rev > self.last_rev;
        if rev == 0 {
            self.last_rev = 0;
        } else if rev > self.last_rev {
            self.last_rev = rev;
        }

        let mut structural = false;
        if self.queue_can_start != queue.can_start {
            self.queue_can_start = queue.can_start;
            structural = true;
        }
        structural |= self.ingest_finished_queue_items(&queue.finished);
        if games_updated {
            let snapshot_games = self.games.clone();
            structural |= self.ingest_games_outcomes(&snapshot_games);
        }

        if !self.can_compile {
            if self.work_phase != ShaderWorkPhase::Idle {
                self.clear_work_state();
                structural = true;
            }
            return ShaderUpdateResult {
                structural,
                wake_at: self.next_wake_at(),
            };
        }

        let any_game_compiling = self.games.iter().any(|g| g.compiling);
        let fp = extract_progress_fingerprint(
            queue,
            game_id,
            game_percent,
            game_status_reason,
            app_heartbeat,
        );
        if let Some(ref cur_id) = fp.current_id {
            self.requested_compile_ids.insert(cur_id.clone());
        }

        let stage_paused = fp.stage.as_deref() == Some("paused");
        let paused = queue.paused || stage_paused || app_status == Some("paused");
        let claims_running = !paused
            && (queue.running
                || queue.compiling
                || app_status == Some("compiling")
                || any_game_compiling
                || fp.current_id.is_some());

        let prev_phase = self.work_phase;
        let prev_active_id = self.active_game_id.clone();
        let prev_waiting_ids = self.active_waiting_ids.clone();

        if paused {
            self.work_phase = ShaderWorkPhase::Paused;
            self.active_game_id = fp.current_id.clone().or(self.active_game_id.clone());
            self.active_waiting_ids = queue.waiting_ids.clone();
            self.last_progress_at = None;
            structural |= prev_phase != ShaderWorkPhase::Paused
                || prev_active_id != self.active_game_id
                || prev_waiting_ids != self.active_waiting_ids;
            return ShaderUpdateResult {
                structural,
                wake_at: self.next_wake_at(),
            };
        }

        if !claims_running || rev == 0 {
            if self.work_phase != ShaderWorkPhase::Idle {
                self.clear_work_state();
                structural = true;
            }
            return ShaderUpdateResult {
                structural,
                wake_at: self.next_wake_at(),
            };
        }

        let cur = queue.current.as_ref();
        let next_game_id = fp.current_id.clone().or_else(|| {
            self.games
                .iter()
                .find(|g| g.compiling)
                .map(|g| g.id.clone())
        });
        let next_game_name = cur
            .and_then(|c| c.name.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                next_game_id.as_deref().and_then(|id| {
                    self.games
                        .iter()
                        .find(|g| g.id == id)
                        .map(|g| g.name.clone())
                })
            });

        self.active_game_id = next_game_id;
        self.active_game_name = next_game_name;
        self.active_stage = fp.stage.clone();
        self.active_stage_text = fp.stage_text.clone();
        self.active_done = fp.done;
        self.active_total = fp.total;
        self.active_percent = cur.and_then(|c| c.percent).or(game_percent);
        self.active_progress_text = fp.progress_text.clone();
        self.active_time_left = cur.and_then(|c| c.time_left.clone());
        self.active_waiting_ids = queue.waiting_ids.clone();

        let advanced = match self.last_fingerprint.as_ref() {
            Some(prev_fp) => rev_advanced && progress_advanced(prev_fp, &fp),
            None => false,
        };

        if advanced {
            self.last_fingerprint = Some(fp);
            self.last_progress_at = Some(now);
            self.work_phase = ShaderWorkPhase::Working;
            self.last_stalled_game_id = None;
            self.last_stalled_was_scan = false;
        } else {
            if self.last_fingerprint.is_none() {
                self.last_fingerprint = Some(fp);
                self.last_progress_at = Some(now);
            }
            if self.work_phase == ShaderWorkPhase::Idle {
                self.work_phase = ShaderWorkPhase::WaitingForProgress;
            }
        }

        structural |= prev_phase != self.work_phase
            || prev_active_id != self.active_game_id
            || prev_waiting_ids != self.active_waiting_ids;

        ShaderUpdateResult {
            structural,
            wake_at: self.next_wake_at(),
        }
    }

    pub fn apply_progress(
        &mut self,
        update: &ShaderProgressUpdate,
        now: f64,
    ) -> ShaderUpdateResult {
        self.apply_queue_inner(
            update.rev,
            &update.queue,
            update.game_id.as_deref(),
            update.game_percent,
            update.game_status_reason.as_deref(),
            None,
            None,
            false,
            now,
        )
    }

    pub fn apply_snapshot(&mut self, snap: &ShaderSnapshot, now: f64) -> ShaderUpdateResult {
        self.clock_now = now;
        if snap.rev > 0 && self.last_rev > 0 && snap.rev < self.last_rev {
            return ShaderUpdateResult {
                structural: false,
                wake_at: self.next_wake_at(),
            };
        }
        let rev_advanced = snap.rev > self.last_rev;
        let mut structural = false;

        let games_updated = if let Some(ref next_games) = snap.games {
            if self.games != *next_games {
                self.games = next_games.clone();
                structural = true;
            }
            true
        } else {
            false
        };

        if self.cache_off != snap.cache.off_message {
            self.cache_off = snap.cache.off_message.clone();
            structural = true;
        }
        if self.old_driver_note != snap.cache.old_driver_note {
            self.old_driver_note = snap.cache.old_driver_note.clone();
            structural = true;
        }

        let next_cache_line = Self::format_driver_cache_line(
            &snap.cache,
            snap.driver_line.as_deref(),
            self.games.len(),
        );
        if self.driver_cache_line != next_cache_line {
            self.driver_cache_line = next_cache_line;
            structural = true;
        }

        let scanning = snap.rev > 0 && snap.scanning;
        let scan_fp = (
            snap.scan_progress.clone(),
            self.games.len(),
            snap.after_update_line.clone(),
        );
        let prev_scan = self.scan_phase;
        if scanning {
            let scan_advanced = match self.last_scan_fingerprint.as_ref() {
                Some(prev) => {
                    rev_advanced
                        && prev != &scan_fp
                        && (scan_fp.0.is_some() || scan_fp.1 != prev.1 || scan_fp.2.is_some())
                }
                None => false,
            };
            if scan_advanced {
                self.last_scan_fingerprint = Some(scan_fp);
                self.last_scan_at = Some(now);
                self.scan_phase = ShaderScanPhase::Scanning;
                self.last_stalled_was_scan = false;
            } else if self.last_scan_fingerprint.is_none() {
                self.last_scan_fingerprint = Some(scan_fp);
                self.last_scan_at = Some(now);
                if self.scan_phase == ShaderScanPhase::Idle {
                    self.scan_phase = ShaderScanPhase::WaitingForProgress;
                }
            }
        } else {
            self.scan_phase = ShaderScanPhase::Idle;
            self.last_scan_fingerprint = None;
            self.last_scan_at = None;
        }
        structural |= prev_scan != self.scan_phase;

        let res = self.apply_queue_inner(
            snap.rev,
            &snap.queue,
            None,
            None,
            None,
            snap.status.as_deref(),
            snap.heartbeat,
            games_updated,
            now,
        );
        ShaderUpdateResult {
            structural: structural || res.structural,
            wake_at: res.wake_at.or_else(|| self.next_wake_at()),
        }
    }

    pub fn tick(&mut self, now: f64) -> ShaderUpdateResult {
        self.clock_now = now;
        let mut structural = false;

        if matches!(
            self.work_phase,
            ShaderWorkPhase::WaitingForProgress | ShaderWorkPhase::Working
        ) {
            let since = *self.last_progress_at.get_or_insert(now);
            if now - since >= SHADER_STALL_TIMEOUT_SECS {
                self.work_phase = ShaderWorkPhase::Stalled;
                self.last_stalled_game_id = self.active_game_id.clone();
                self.last_stalled_was_scan = false;
                self.last_progress_at = None;
                structural = true;
            }
        }

        if matches!(
            self.scan_phase,
            ShaderScanPhase::WaitingForProgress | ShaderScanPhase::Scanning
        ) {
            let since = *self.last_scan_at.get_or_insert(now);
            if now - since >= SHADER_STALL_TIMEOUT_SECS {
                self.scan_phase = ShaderScanPhase::Stalled;
                self.last_stalled_was_scan = true;
                self.last_scan_at = None;
                structural = true;
            }
        }

        ShaderUpdateResult {
            structural,
            wake_at: self.next_wake_at(),
        }
    }

    pub fn next_wake_at(&self) -> Option<f64> {
        let work_wake = matches!(
            self.work_phase,
            ShaderWorkPhase::WaitingForProgress | ShaderWorkPhase::Working
        )
        .then(|| self.last_progress_at.unwrap_or(self.clock_now) + SHADER_STALL_TIMEOUT_SECS);
        let scan_wake = matches!(
            self.scan_phase,
            ShaderScanPhase::WaitingForProgress | ShaderScanPhase::Scanning
        )
        .then(|| self.last_scan_at.unwrap_or(self.clock_now) + SHADER_STALL_TIMEOUT_SECS);
        match (work_wake, scan_wake) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    pub fn view_model(
        &self,
        estimates: &HashMap<String, f64>,
        rebuild: Option<&ShaderRebuildNotice>,
        visible_limit: usize,
    ) -> ShaderBoardView {
        let can_compile = self.can_compile;
        let working = self.is_working();
        let paused = self.is_paused();
        let waiting = self.is_waiting();
        let stalled = self.is_stalled();
        let scanning = self.is_scanning();
        let active_id = (working || paused || waiting || stalled)
            .then_some(self.active_game_id.as_deref())
            .flatten();

        let ready_ids: Vec<String> = if can_compile {
            self.games
                .iter()
                .filter(|g| g.in_add_all_ready && !g.queued && Some(g.id.as_str()) != active_id)
                .map(|g| g.id.clone())
                .collect()
        } else {
            Vec::new()
        };

        let (tiles, total_tile_count, base_summary) = if !self.present {
            (Vec::new(), 0usize, String::new())
        } else if !can_compile {
            let total_count = self.games.len();
            let list = self
                .games
                .iter()
                .take(visible_limit)
                .map(|sg| {
                    let sub = sg
                        .cache_text
                        .as_deref()
                        .filter(|c| !c.is_empty() && *c != "—")
                        .map(|c| format!("Cache {c}"))
                        .or_else(|| {
                            sg.status_text
                                .as_deref()
                                .filter(|t| !t.is_empty())
                                .map(friendly_shader_status)
                        })
                        .unwrap_or_else(|| "Detected".into());
                    ShaderTileView {
                        id: sg.id.clone(),
                        title: shader_title(&sg.name),
                        raw_name: sg.name.clone(),
                        subtitle: sub,
                        pill: String::new(),
                        queued: false,
                        stalled: false,
                        interactive: false,
                        live_active: false,
                    }
                })
                .collect();
            let summary = self.driver_cache_line.clone().unwrap_or_default();
            (list, total_count, summary)
        } else if !self.games.is_empty() {
            let current = active_id.and_then(|aid| self.games.iter().find(|g| g.id == aid));
            let current_id = current.map(|g| g.id.as_str());
            let waiting_games: Vec<&ShaderSnapshotGame> = self
                .games
                .iter()
                .filter(|g| g.queued && Some(g.id.as_str()) != current_id)
                .collect();
            let mut ready: Vec<&ShaderSnapshotGame> = self
                .games
                .iter()
                .filter(|g| g.in_add_all_ready && !g.queued && Some(g.id.as_str()) != current_id)
                .collect();
            ready.sort_by(|a, b| {
                let ta = resolve_shader_estimate(a, estimates)
                    .map(|e| e.seconds)
                    .unwrap_or(f64::INFINITY);
                let tb = resolve_shader_estimate(b, estimates)
                    .map(|e| e.seconds)
                    .unwrap_or(f64::INFINITY);
                ta.partial_cmp(&tb).unwrap_or(std::cmp::Ordering::Equal)
            });
            let mut rest: Vec<&ShaderSnapshotGame> = self
                .games
                .iter()
                .filter(|g| {
                    Some(g.id.as_str()) != current_id
                        && !g.queued
                        && !g.in_add_all_ready
                        && (self.game_outcomes.contains_key(&g.id)
                            || g.error.is_some()
                            || matches!(g.tone.as_deref(), Some("warn" | "primary")))
                })
                .collect();
            rest.sort_by_key(|g| {
                if self.game_outcomes.contains_key(&g.id) {
                    return 0_u32;
                }
                match g.tone.as_deref() {
                    Some("warn" | "primary") => 1000_u32,
                    Some("good") => 2000,
                    _ => 3000,
                }
            });

            let mut total = ShaderSpan {
                low: 0.0,
                high: 0.0,
                learned: true,
            };
            let mut unknown = 0usize;
            for sg in waiting_games.iter().chain(ready.iter()) {
                if let Some(est) = resolve_shader_estimate(sg, estimates) {
                    let span = shader_span(&est, 1.0);
                    total.low += span.low;
                    total.high += span.high;
                    total.learned &= span.learned;
                } else {
                    unknown += 1;
                }
            }
            let left_count = waiting_games.len() + ready.len();
            let eta = if left_count > 0 {
                shader_eta_text(total, unknown > 0, false)
            } else {
                None
            };
            let summary = if working || stalled {
                String::new()
            } else if paused {
                "Paused".into()
            } else if waiting {
                SHADER_WAITING_LINE.into()
            } else if left_count > 0 {
                shader_summary_line(left_count, false, eta)
            } else {
                self.completion_summary_text().unwrap_or_default()
            };

            let mut ordered: Vec<(&ShaderSnapshotGame, Option<usize>)> = Vec::new();
            if let Some(cur) = current {
                ordered.push((cur, None));
            }
            for (i, sg) in waiting_games.iter().enumerate() {
                ordered.push((sg, Some(i + 1)));
            }
            for sg in &ready {
                ordered.push((sg, None));
            }
            for sg in &rest {
                ordered.push((sg, None));
            }

            let total_count = ordered.len();
            let list = ordered
                .into_iter()
                .take(visible_limit)
                .map(|(sg, place)| {
                    let est = resolve_shader_estimate(sg, estimates);
                    let is_active = Some(sg.id.as_str()) == current_id;
                    if is_active && working {
                        return ShaderTileView {
                            id: sg.id.clone(),
                            title: shader_title(&sg.name),
                            raw_name: sg.name.clone(),
                            subtitle: String::new(),
                            pill: String::new(),
                            queued: true,
                            stalled: false,
                            interactive: true,
                            live_active: true,
                        };
                    }
                    if is_active && stalled {
                        return ShaderTileView {
                            id: sg.id.clone(),
                            title: shader_title(&sg.name),
                            raw_name: sg.name.clone(),
                            subtitle: "Not progressing".into(),
                            pill: "Try again".into(),
                            queued: false,
                            stalled: true,
                            interactive: true,
                            live_active: false,
                        };
                    }
                    if is_active && paused {
                        return ShaderTileView {
                            id: sg.id.clone(),
                            title: shader_title(&sg.name),
                            raw_name: sg.name.clone(),
                            subtitle: "Paused".into(),
                            pill: "Paused".into(),
                            queued: true,
                            stalled: false,
                            interactive: true,
                            live_active: false,
                        };
                    }
                    if is_active && waiting {
                        return ShaderTileView {
                            id: sg.id.clone(),
                            title: shader_title(&sg.name),
                            raw_name: sg.name.clone(),
                            subtitle: "Waiting to start".into(),
                            pill: "Waiting".into(),
                            queued: true,
                            stalled: false,
                            interactive: true,
                            live_active: false,
                        };
                    }
                    if let Some(outcome) = self.game_outcomes.get(&sg.id) {
                        let (subtitle, pill) = match outcome {
                            ShaderGameOutcome::NothingFound => (
                                SHADER_NOTHING_TO_COMPILE.to_string(),
                                "Nothing to compile".to_string(),
                            ),
                            ShaderGameOutcome::Compiled { done, .. } => (
                                format!("Compiled · {}", shader_count_label(*done)),
                                "Compiled".to_string(),
                            ),
                            ShaderGameOutcome::Failed(msg) => {
                                (msg.clone(), "Try again".to_string())
                            }
                        };
                        return ShaderTileView {
                            id: sg.id.clone(),
                            title: shader_title(&sg.name),
                            raw_name: sg.name.clone(),
                            subtitle,
                            pill,
                            queued: false,
                            stalled: false,
                            interactive: true,
                            live_active: false,
                        };
                    }
                    let subtitle = shader_poster_subtitle(sg, place, est.as_ref());
                    let up_to_date = !sg.in_add_all_ready
                        && matches!(sg.tone.as_deref(), Some("good" | "accent"));
                    ShaderTileView {
                        id: sg.id.clone(),
                        title: shader_title(&sg.name),
                        raw_name: sg.name.clone(),
                        subtitle,
                        pill: shader_pill(false, None, sg.queued, up_to_date),
                        queued: sg.queued,
                        stalled: false,
                        interactive: true,
                        live_active: false,
                    }
                })
                .collect();
            (list, total_count, summary)
        } else {
            (Vec::new(), 0usize, String::new())
        };

        let rebuild_summary = rebuild.and_then(|rb| {
            (can_compile
                && !working
                && !stalled
                && !matches!(rb.state.as_str(), "idle" | "done" | ""))
            .then(|| {
                format!(
                    "Getting ready for the new driver · {} of {} {}",
                    rb.ready,
                    rb.total,
                    if rb.total == 1 { "game" } else { "games" }
                )
            })
        });
        let final_summary = rebuild_summary.unwrap_or(base_summary);
        let summary = if working {
            ShaderSummaryView::LiveWorking
        } else if !final_summary.is_empty() {
            ShaderSummaryView::Static(final_summary)
        } else {
            ShaderSummaryView::None
        };

        let header_action = if !self.present || !can_compile {
            ShaderHeaderAction::None
        } else if stalled {
            ShaderHeaderAction::Retry {
                show_stop: !self.last_stalled_was_scan,
            }
        } else if working || paused {
            ShaderHeaderAction::PauseStop { paused }
        } else if waiting {
            ShaderHeaderAction::StopOnly
        } else {
            ShaderHeaderAction::Compile {
                disabled: self.disabled_actions.contains("compile"),
                ready_ids,
                can_start_queue: self.queue_can_start,
            }
        };

        let reduced_line = (self.present && !can_compile).then(|| {
            self.unavailable_reason
                .clone()
                .unwrap_or_else(|| SHADER_COMPILE_UNAVAILABLE.to_string())
        });
        let stalled_line = (self.present && stalled).then(|| SHADER_STALLED_LINE.to_string());
        let cache_off = self.cache_off.as_ref().map(|msg| {
            (
                plain_shader_words(msg),
                self.disabled_actions.contains("cache-limit"),
            )
        });
        let old_driver_note = self
            .old_driver_note
            .as_ref()
            .map(|note| (note.clone(), self.disabled_actions.contains("free-old")));
        let error_line = self
            .error
            .as_ref()
            .filter(|err| can_compile || self.unavailable_reason.as_deref() != Some(err.as_str()))
            .map(|err| plain_shader_words(err));

        let empty_message = if !self.present && tiles.is_empty() {
            Some("Exo Shaders is missing from this install. Reinstall Exo to repair it.".into())
        } else if tiles.is_empty() && !scanning && can_compile {
            Some(if !self.games.is_empty() {
                "All games are ready".into()
            } else {
                "No games found".into()
            })
        } else {
            None
        };

        ShaderBoardView {
            present: self.present,
            can_compile,
            has_games: !self.games.is_empty(),
            scanning,
            scan_disabled: self.disabled_actions.contains("scan"),
            header_action,
            summary,
            reduced_line,
            stalled_line,
            cache_off,
            old_driver_note,
            error_line,
            tiles,
            total_tile_count,
            empty_message,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_game(id: &str, name: &str) -> ShaderSnapshotGame {
        ShaderSnapshotGame {
            id: id.into(),
            name: name.into(),
            status_text: Some("Ready to compile".into()),
            in_add_all_ready: true,
            ..Default::default()
        }
    }

    fn base_snapshot(rev: u64, games: Vec<ShaderSnapshotGame>) -> ShaderSnapshot {
        ShaderSnapshot {
            rev,
            status: Some("idle".into()),
            games: Some(games),
            ..Default::default()
        }
    }

    #[test]
    fn running_flag_without_advancing_progress_waits_then_stalls() {
        let mut core = ShaderBoardCore::default();
        let snap = ShaderSnapshot {
            rev: 1,
            status: Some("compiling".into()),
            queue: ShaderQueueSnapshot {
                running: true,
                compiling: true,
                ..Default::default()
            },
            games: Some(vec![ShaderSnapshotGame {
                compiling: true,
                ..sample_game("g1", "Cyberpunk 2077")
            }]),
            ..Default::default()
        };

        let res = core.apply_snapshot(&snap, 0.0);
        assert!(res.structural);
        assert_eq!(core.work_phase, ShaderWorkPhase::WaitingForProgress);
        assert!(!core.is_working());

        let view = core.view_model(&HashMap::new(), None, 10);
        assert_eq!(
            view.summary,
            ShaderSummaryView::Static(SHADER_WAITING_LINE.into())
        );
        assert_eq!(view.header_action, ShaderHeaderAction::StopOnly);
        assert!(view.stalled_line.is_none());
        assert!(!view.tiles[0].live_active);
        assert_eq!(view.tiles[0].pill, "Waiting");

        let mid = core.tick(10.0);
        assert!(!mid.structural);
        assert_eq!(core.work_phase, ShaderWorkPhase::WaitingForProgress);

        let stalled = core.tick(SHADER_STALL_TIMEOUT_SECS);
        assert!(stalled.structural);
        assert_eq!(core.work_phase, ShaderWorkPhase::Stalled);
        let view_stalled = core.view_model(&HashMap::new(), None, 10);
        assert_eq!(
            view_stalled.stalled_line.as_deref(),
            Some(SHADER_STALLED_LINE)
        );
        assert_eq!(
            view_stalled.header_action,
            ShaderHeaderAction::Retry { show_stop: true }
        );
        assert!(view_stalled.tiles[0].stalled);
        assert!(!view_stalled.tiles[0].live_active);
    }

    #[test]
    fn advancing_progress_enters_working_and_keeps_same_game_ticks_non_structural() {
        let mut core = ShaderBoardCore::default();
        let snap = ShaderSnapshot {
            rev: 1,
            status: Some("compiling".into()),
            queue: ShaderQueueSnapshot {
                running: true,
                compiling: true,
                current: Some(ShaderQueueCurrent {
                    id: "g1".into(),
                    name: Some("Cyberpunk 2077".into()),
                    stage: Some("warming".into()),
                    stage_text: Some("Compiling".into()),
                    done: Some(0),
                    total: Some(1000),
                    percent: Some(0.0),
                    ..Default::default()
                }),
                ..Default::default()
            },
            games: Some(vec![sample_game("g1", "Cyberpunk 2077")]),
            ..Default::default()
        };

        core.apply_snapshot(&snap, 0.0);
        assert_eq!(core.work_phase, ShaderWorkPhase::WaitingForProgress);

        let first_advance = core.apply_progress(
            &ShaderProgressUpdate {
                rev: 2,
                queue: ShaderQueueSnapshot {
                    running: true,
                    compiling: true,
                    current: Some(ShaderQueueCurrent {
                        id: "g1".into(),
                        name: Some("Cyberpunk 2077".into()),
                        stage: Some("warming".into()),
                        stage_text: Some("Compiling".into()),
                        done: Some(100),
                        total: Some(1000),
                        percent: Some(10.0),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            },
            1.0,
        );
        assert!(first_advance.structural);
        assert_eq!(core.work_phase, ShaderWorkPhase::Working);

        let view = core.view_model(&HashMap::new(), None, 10);
        assert_eq!(view.summary, ShaderSummaryView::LiveWorking);
        assert_eq!(
            view.header_action,
            ShaderHeaderAction::PauseStop { paused: false }
        );
        assert!(view.tiles[0].live_active);

        let live = core.live_display();
        assert_eq!(live.active_pill, "Compiling 10%");
        assert_eq!(live.active_sub, "10% · 100 of 1,000 shaders");
        assert_eq!(live.fraction, Some(0.1));

        let second_advance = core.apply_progress(
            &ShaderProgressUpdate {
                rev: 3,
                queue: ShaderQueueSnapshot {
                    running: true,
                    compiling: true,
                    current: Some(ShaderQueueCurrent {
                        id: "g1".into(),
                        name: Some("Cyberpunk 2077".into()),
                        stage: Some("warming".into()),
                        stage_text: Some("Compiling".into()),
                        done: Some(250),
                        total: Some(1000),
                        percent: Some(25.0),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            },
            2.0,
        );
        assert!(!second_advance.structural);
        let live2 = core.live_display();
        assert_eq!(live2.active_pill, "Compiling 25%");
        assert_eq!(live2.active_sub, "25% · 250 of 1,000 shaders");
    }

    #[test]
    fn heartbeat_keeps_long_shader_alive_until_frozen_past_timeout() {
        let mut core = ShaderBoardCore::default();
        let make_prog = |rev: u64, done: u64, hb: u64| ShaderProgressUpdate {
            rev,
            queue: ShaderQueueSnapshot {
                running: true,
                compiling: true,
                current: Some(ShaderQueueCurrent {
                    id: "g1".into(),
                    name: Some("Elden Ring".into()),
                    stage: Some("warming".into()),
                    done: Some(done),
                    total: Some(500),
                    percent: Some((done as f64 / 500.0) * 100.0),
                    current_item: Some("UberShader".into()),
                    heartbeat: Some(hb),
                    ..Default::default()
                }),
                ..Default::default()
            },
            ..Default::default()
        };

        core.apply_snapshot(
            &base_snapshot(1, vec![sample_game("g1", "Elden Ring")]),
            0.0,
        );
        core.apply_progress(&make_prog(2, 10, 1), 1.0);
        core.apply_progress(&make_prog(3, 20, 2), 2.0);
        assert_eq!(core.work_phase, ShaderWorkPhase::Working);

        core.tick(17.0);
        assert_eq!(core.work_phase, ShaderWorkPhase::Working);

        core.apply_progress(&make_prog(4, 20, 3), 18.0);
        core.tick(33.0);
        assert_eq!(core.work_phase, ShaderWorkPhase::Working);

        core.apply_progress(&make_prog(5, 20, 3), 34.0);
        let res = core.tick(38.0);
        assert!(res.structural);
        assert_eq!(core.work_phase, ShaderWorkPhase::Stalled);
    }

    #[test]
    fn reduced_state_without_can_compile_hides_compile_and_shows_cache_info() {
        let mut core = ShaderBoardCore::default();
        core.set_addon(&ShaderAddonNotice {
            present: true,
            can_compile: Some(false),
            capability_reason: Some(SHADER_COMPILE_UNAVAILABLE.into()),
        });
        let snap = ShaderSnapshot {
            rev: 1,
            status: Some("idle".into()),
            driver_line: Some("Driver 576.28".into()),
            cache: ShaderCacheSnapshot {
                used_text: Some("2.4 GB".into()),
                limit_text: Some("managed by driver".into()),
                ..Default::default()
            },
            games: Some(vec![ShaderSnapshotGame {
                id: "g1".into(),
                name: "Cyberpunk 2077".into(),
                cache_text: Some("1.2 GB".into()),
                status_text: Some("Ready to compile".into()),
                ..Default::default()
            }]),
            ..Default::default()
        };
        core.apply_snapshot(&snap, 0.0);

        let view = core.view_model(&HashMap::new(), None, 10);
        assert!(!view.can_compile);
        assert_eq!(view.header_action, ShaderHeaderAction::None);
        assert_eq!(
            view.reduced_line.as_deref(),
            Some(SHADER_COMPILE_UNAVAILABLE)
        );
        assert_eq!(
            view.summary,
            ShaderSummaryView::Static(
                "Driver cache 2.4 GB (managed by driver) · Driver 576.28 · 1 game found".into()
            )
        );
        assert_eq!(view.tiles.len(), 1);
        assert!(!view.tiles[0].interactive);
        assert!(view.tiles[0].pill.is_empty());
        assert_eq!(view.tiles[0].subtitle, "Cache 1.2 GB");
    }

    #[test]
    fn not_supported_disables_control_and_drops_compile_to_reduced_state() {
        let mut core = ShaderBoardCore::default();
        let snap = ShaderSnapshot {
            rev: 1,
            cache: ShaderCacheSnapshot {
                old_driver_note: Some("2.1 GB".into()),
                ..Default::default()
            },
            games: Some(vec![sample_game("g1", "Cyberpunk 2077")]),
            ..Default::default()
        };
        core.apply_snapshot(&snap, 0.0);

        core.record_action_error("free-old", true, "Not supported on this driver.");
        let view = core.view_model(&HashMap::new(), None, 10);
        assert!(view.can_compile);
        assert_eq!(view.old_driver_note, Some(("2.1 GB".into(), true)));
        assert_eq!(
            view.error_line.as_deref(),
            Some("Not supported on this driver.")
        );

        core.record_action_error("compile", true, "Not supported");
        let reduced = core.view_model(&HashMap::new(), None, 10);
        assert!(!reduced.can_compile);
        assert_eq!(reduced.header_action, ShaderHeaderAction::None);
        assert_eq!(reduced.reduced_line.as_deref(), Some("Not supported"));
    }

    #[test]
    fn zero_pipelines_shows_nothing_found_not_compiled() {
        let mut core = ShaderBoardCore::default();
        core.note_compile_requested(&["g1".into()]);
        let snap = ShaderSnapshot {
            rev: 2,
            status: Some("idle".into()),
            queue: ShaderQueueSnapshot {
                finished: vec![ShaderFinishedItem {
                    id: "g1".into(),
                    stage: "done".into(),
                    done: Some(0),
                    total: Some(0),
                    ..Default::default()
                }],
                ..Default::default()
            },
            games: Some(vec![ShaderSnapshotGame {
                id: "g1".into(),
                name: "Cyberpunk 2077".into(),
                status: Some("warmed".into()),
                status_text: Some("Warmed".into()),
                pipelines: Some(0),
                tone: Some("accent".into()),
                ..Default::default()
            }]),
            ..Default::default()
        };
        core.apply_snapshot(&snap, 1.0);

        let view = core.view_model(&HashMap::new(), None, 10);
        assert_eq!(
            core.game_outcomes.get("g1"),
            Some(&ShaderGameOutcome::NothingFound)
        );
        assert_eq!(view.tiles[0].subtitle, SHADER_NOTHING_TO_COMPILE);
        assert_eq!(view.tiles[0].pill, "Nothing to compile");
        assert_eq!(
            view.summary,
            ShaderSummaryView::Static(SHADER_NOTHING_TO_COMPILE.into())
        );
    }

    #[test]
    fn real_completion_shows_done_with_shader_counts() {
        let mut core = ShaderBoardCore::default();
        core.note_compile_requested(&["g1".into()]);
        let snap = ShaderSnapshot {
            rev: 3,
            status: Some("idle".into()),
            queue: ShaderQueueSnapshot {
                finished: vec![ShaderFinishedItem {
                    id: "g1".into(),
                    stage: "done".into(),
                    done: Some(1200),
                    total: Some(1200),
                    ..Default::default()
                }],
                ..Default::default()
            },
            games: Some(vec![ShaderSnapshotGame {
                id: "g1".into(),
                name: "Cyberpunk 2077".into(),
                status: Some("warmed".into()),
                status_text: Some("Warmed".into()),
                pipelines: Some(1200),
                tone: Some("accent".into()),
                ..Default::default()
            }]),
            ..Default::default()
        };
        core.apply_snapshot(&snap, 5.0);

        let view = core.view_model(&HashMap::new(), None, 10);
        assert_eq!(view.tiles[0].subtitle, "Compiled · 1,200 shaders");
        assert_eq!(view.tiles[0].pill, "Compiled");
        assert_eq!(
            view.summary,
            ShaderSummaryView::Static("Done · 1,200 shaders compiled".into())
        );
    }

    #[test]
    fn paused_state_never_trips_stall_timer() {
        let mut core = ShaderBoardCore::default();
        let snap = ShaderSnapshot {
            rev: 1,
            status: Some("paused".into()),
            queue: ShaderQueueSnapshot {
                running: true,
                paused: true,
                current: Some(ShaderQueueCurrent {
                    id: "g1".into(),
                    stage: Some("paused".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            games: Some(vec![sample_game("g1", "Cyberpunk 2077")]),
            ..Default::default()
        };
        core.apply_snapshot(&snap, 0.0);
        assert_eq!(core.work_phase, ShaderWorkPhase::Paused);
        let tick = core.tick(120.0);
        assert!(!tick.structural);
        assert_eq!(core.work_phase, ShaderWorkPhase::Paused);
        let view = core.view_model(&HashMap::new(), None, 10);
        assert_eq!(
            view.header_action,
            ShaderHeaderAction::PauseStop { paused: true }
        );
        assert_eq!(view.summary, ShaderSummaryView::Static("Paused".into()));
    }

    #[test]
    fn stale_rev_is_ignored_until_rebased() {
        let mut core = ShaderBoardCore::default();
        core.apply_snapshot(&base_snapshot(5, vec![sample_game("g1", "Hades II")]), 0.0);
        let stale = core.apply_progress(
            &ShaderProgressUpdate {
                rev: 4,
                queue: ShaderQueueSnapshot {
                    running: true,
                    compiling: true,
                    current: Some(ShaderQueueCurrent {
                        id: "g1".into(),
                        done: Some(10),
                        total: Some(100),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            },
            1.0,
        );
        assert!(!stale.structural);
        assert_eq!(core.work_phase, ShaderWorkPhase::Idle);

        core.rebase_rev();
        let fresh = core.apply_progress(
            &ShaderProgressUpdate {
                rev: 1,
                queue: ShaderQueueSnapshot {
                    running: true,
                    compiling: true,
                    current: Some(ShaderQueueCurrent {
                        id: "g1".into(),
                        done: Some(10),
                        total: Some(100),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            },
            2.0,
        );
        assert!(fresh.structural);
        assert_eq!(core.work_phase, ShaderWorkPhase::WaitingForProgress);
    }

    #[test]
    fn plain_words_strip_internal_shader_jargon() {
        assert_eq!(
            plain_shader_words("1,200 pipelines (PSO) over NDJSON"),
            "1,200 shaders (shader) over messages"
        );
    }
}
