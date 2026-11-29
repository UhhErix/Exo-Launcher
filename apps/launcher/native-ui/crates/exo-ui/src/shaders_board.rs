use exo_rpc::ShaderSnapGame;
use rune::{Live, LiveText};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const SHADER_STALL_TIMEOUT_SECS: f64 = 20.0;
pub const SHADER_COMPILE_UNAVAILABLE: &str = "Precompiling is unavailable in this build.";
pub const SHADER_STALLED_LINE: &str = "Not progressing. Try again";
pub const SHADER_NOTHING_TO_COMPILE: &str = "Nothing found to compile";
pub const SHADER_WAITING_LINE: &str = "Waiting for shader engine";
pub const SHADER_PROGRESS_BAR_H: f32 = 3.0;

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

pub struct ShaderLiveBindings {
    pub summary: LiveText,
    pub active_pill: LiveText,
    pub active_sub: LiveText,
    pub bar_rect: Live<[f32; 4]>,
    pub poster_scrim_rect: Live<[f32; 4]>,
    pub bar_width: f32,
    pub poster_size: [f32; 2],
    pub current_fraction: Option<f32>,
}

impl Default for ShaderLiveBindings {
    fn default() -> Self {
        Self {
            summary: LiveText::new(""),
            active_pill: LiveText::new(""),
            active_sub: LiveText::new(""),
            bar_rect: Live::new([0.0, 0.0, 0.0, SHADER_PROGRESS_BAR_H]),
            poster_scrim_rect: Live::new([0.0, 0.0, 0.0, 0.0]),
            bar_width: 0.0,
            poster_size: [0.0, 0.0],
            current_fraction: None,
        }
    }
}

impl ShaderLiveBindings {
    fn set_text_if_changed(slot: &LiveText, next: &str) {
        if slot.get().as_ref() != next {
            slot.set(next);
        }
    }

    pub fn set_summary(&self, next: &str) {
        Self::set_text_if_changed(&self.summary, next);
    }

    pub fn set_active_pill(&self, next: &str) {
        Self::set_text_if_changed(&self.active_pill, next);
    }

    pub fn set_active_sub(&self, next: &str) {
        Self::set_text_if_changed(&self.active_sub, next);
    }

    pub fn set_bar_width(&mut self, width: f32) {
        if width > 0.5 && (self.bar_width - width).abs() > 0.5 {
            self.bar_width = width;
            self.sync_geometry();
        }
    }

    pub fn set_poster_size(&mut self, width: f32, height: f32) {
        if width > 0.5
            && height > 0.5
            && ((self.poster_size[0] - width).abs() > 0.5
                || (self.poster_size[1] - height).abs() > 0.5)
        {
            self.poster_size = [width, height];
            self.sync_geometry();
        }
    }

    pub fn set_fraction(&mut self, fraction: Option<f32>) {
        self.current_fraction = fraction.map(|f| f.clamp(0.0, 1.0));
        self.sync_geometry();
    }

    pub fn sync_geometry(&self) {
        let frac = self.current_fraction.unwrap_or(0.0).clamp(0.0, 1.0);
        let fill_w = (self.bar_width * frac).max(0.0);
        let next_bar = [0.0, 0.0, fill_w, SHADER_PROGRESS_BAR_H];
        if self.bar_rect.get() != next_bar {
            self.bar_rect.set(next_bar);
        }
        let scrim_h = if self.current_fraction.is_some() {
            (self.poster_size[1] * (1.0 - frac)).max(0.0)
        } else {
            0.0
        };
        let next_scrim = [0.0, 0.0, self.poster_size[0], scrim_h];
        if self.poster_scrim_rect.get() != next_scrim {
            self.poster_scrim_rect.set(next_scrim);
        }
    }
}

pub struct ShaderBoardState {
    pub can_compile: bool,
    pub unavailable_reason: Option<String>,
    pub disabled_actions: HashSet<String>,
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
    pub active_waiting_count: usize,
    pub last_stalled_game_id: Option<String>,
    pub last_stalled_was_scan: bool,
    pub requested_compile_ids: HashSet<String>,
    pub game_outcomes: HashMap<String, ShaderGameOutcome>,
    pub driver_cache_line: Option<String>,
    pub live: ShaderLiveBindings,
}

impl Default for ShaderBoardState {
    fn default() -> Self {
        Self {
            can_compile: true,
            unavailable_reason: None,
            disabled_actions: HashSet::new(),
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
            active_waiting_count: 0,
            last_stalled_game_id: None,
            last_stalled_was_scan: false,
            requested_compile_ids: HashSet::new(),
            game_outcomes: HashMap::new(),
            driver_cache_line: None,
            live: ShaderLiveBindings::default(),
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

fn json_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn json_u64(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(|val| {
        val.as_u64()
            .or_else(|| val.as_i64().filter(|&n| n >= 0).map(|n| n as u64))
    })
}

fn hash_str_u64(s: &str) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(1099511628211);
    }
    h
}

fn read_heartbeat(v: &Value) -> Option<u64> {
    for key in ["heartbeat", "heartbeatSeq", "lastActivityMs", "heartbeatAt"] {
        if let Some(val) = v.get(key) {
            if let Some(n) = val.as_u64() {
                return Some(n);
            }
            if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                return Some(hash_str_u64(s));
            }
        }
    }
    None
}

pub fn extract_progress_fingerprint(
    queue: Option<&Value>,
    game: Option<&Value>,
    app: Option<&Value>,
) -> ShaderProgressFingerprint {
    let cur = queue
        .and_then(|q| q.get("current"))
        .filter(|c| c.is_object());
    let current_id = cur
        .and_then(|c| json_str(c, "id"))
        .or_else(|| game.and_then(|g| json_str(g, "id")));
    let stage = cur.and_then(|c| json_str(c, "stage"));
    let stage_text = cur.and_then(|c| json_str(c, "stageText"));
    let done = cur.and_then(|c| json_u64(c, "done"));
    let total = cur.and_then(|c| json_u64(c, "total"));
    let failed = cur.and_then(|c| json_u64(c, "failed"));
    let skipped = cur.and_then(|c| json_u64(c, "skipped"));
    let bytes = cur.and_then(|c| json_u64(c, "bytes").or_else(|| json_u64(c, "bytesDone")));
    let percent = cur
        .and_then(|c| c.get("percent").and_then(Value::as_f64))
        .or_else(|| game.and_then(|g| g.get("percent").and_then(Value::as_f64)));
    let progress_text = cur.and_then(|c| json_str(c, "progressText"));
    let detail = cur.and_then(|c| json_str(c, "detail"));
    let note = cur.and_then(|c| json_str(c, "note"));
    let current_item = cur
        .and_then(|c| json_str(c, "currentItem").or_else(|| json_str(c, "currentShader")))
        .or_else(|| game.and_then(|g| json_str(g, "statusReason")));
    let heartbeat = cur
        .and_then(read_heartbeat)
        .or_else(|| queue.and_then(read_heartbeat))
        .or_else(|| app.and_then(read_heartbeat));

    ShaderProgressFingerprint {
        current_id,
        stage,
        stage_text,
        done,
        total,
        failed,
        skipped,
        bytes,
        percent_tenths: percent.and_then(percent_to_tenths),
        progress_text,
        detail,
        note,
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

impl ShaderBoardState {
    pub fn is_working(&self) -> bool {
        self.work_phase == ShaderWorkPhase::Working
    }

    pub fn is_stalled(&self) -> bool {
        self.work_phase == ShaderWorkPhase::Stalled || self.scan_phase == ShaderScanPhase::Stalled
    }

    pub fn is_scanning(&self) -> bool {
        self.scan_phase == ShaderScanPhase::Scanning
    }

    pub fn is_paused(&self) -> bool {
        self.work_phase == ShaderWorkPhase::Paused
    }

    pub fn is_waiting(&self) -> bool {
        self.work_phase == ShaderWorkPhase::WaitingForProgress
    }

    pub fn set_bar_width(&mut self, width: f32) {
        self.live.set_bar_width(width);
    }

    pub fn set_poster_size(&mut self, width: f32, height: f32) {
        self.live.set_poster_size(width, height);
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
        clean
    }

    pub fn note_compile_requested(&mut self, ids: &[String]) {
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
        self.active_waiting_count = 0;
        self.live.set_fraction(None);
    }

    fn format_driver_cache_line(app: &Value, games_count: usize) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        if let Some(cache) = app.get("cache") {
            let used = json_str(cache, "usedText");
            let limit = json_str(cache, "limitText");
            match (used, limit) {
                (Some(u), Some(l)) => parts.push(format!("Driver cache {u} ({l})")),
                (Some(u), None) => parts.push(format!("Driver cache {u}")),
                _ => {}
            }
        }
        if let Some(driver_line) = app.get("gpu").and_then(|g| json_str(g, "driverLine")) {
            parts.push(driver_line);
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
        let count = self.active_waiting_count + usize::from(self.active_game_id.is_some());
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

    pub fn sync_live_working(&mut self) {
        let pill = self.active_pill_text();
        let sub = self.active_sub_text();
        let summary = self.working_summary_text();
        self.live.set_active_pill(&pill);
        self.live.set_active_sub(&sub);
        self.live.set_summary(&summary);
        let frac = self
            .active_percent
            .filter(|p| p.is_finite())
            .map(|p| (p / 100.0).clamp(0.0, 1.0) as f32)
            .or_else(|| {
                let done = self.active_done?;
                let total = self.active_total.filter(|&t| t > 0)?;
                Some((done as f64 / total as f64).clamp(0.0, 1.0) as f32)
            });
        self.live.set_fraction(frac);
    }

    fn ingest_finished_queue_items(&mut self, queue: &Value) -> bool {
        let mut changed = false;
        let Some(finished) = queue.get("finished").and_then(Value::as_array) else {
            return false;
        };
        for item in finished {
            let Some(id) = json_str(item, "id") else {
                continue;
            };
            let stage = json_str(item, "stage").unwrap_or_default();
            let done = json_u64(item, "done");
            let total = json_u64(item, "total");
            let next_outcome = match stage.as_str() {
                "done" => {
                    if total == Some(0) || (done == Some(0) && total.unwrap_or(0) == 0) {
                        Some(ShaderGameOutcome::NothingFound)
                    } else {
                        done.or(total)
                            .filter(|&n| n > 0)
                            .map(|count| ShaderGameOutcome::Compiled { done: count, total })
                    }
                }
                "failed" => {
                    let msg = json_str(item, "error")
                        .or_else(|| json_str(item, "note"))
                        .map(|m| plain_shader_words(&m))
                        .unwrap_or_else(|| "Compile failed".into());
                    Some(ShaderGameOutcome::Failed(msg))
                }
                _ => None,
            };
            if let Some(outcome) = next_outcome {
                self.requested_compile_ids.remove(&id);
                if self.game_outcomes.get(&id) != Some(&outcome) {
                    self.game_outcomes.insert(id, outcome);
                    changed = true;
                }
            }
        }
        changed
    }

    fn ingest_games_outcomes(&mut self, games: &[ShaderSnapGame]) -> bool {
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

    fn apply_queue_progress_inner(
        &mut self,
        rev: u64,
        queue: Option<&Value>,
        game: Option<&Value>,
        app: Option<&Value>,
        games: Option<&[ShaderSnapGame]>,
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
        if let Some(q) = queue {
            structural |= self.ingest_finished_queue_items(q);
        }
        if let Some(gs) = games {
            structural |= self.ingest_games_outcomes(gs);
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

        let q_running = queue
            .and_then(|q| q.get("running"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let q_compiling = queue
            .and_then(|q| q.get("compiling"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let q_paused = queue
            .and_then(|q| q.get("paused"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let app_status = app.and_then(|a| json_str(a, "status"));
        let any_game_compiling = games
            .map(|gs| gs.iter().any(|g| g.compiling))
            .unwrap_or(false);

        let fp = extract_progress_fingerprint(queue, game, app);
        if let Some(ref cur_id) = fp.current_id {
            self.requested_compile_ids.insert(cur_id.clone());
        }

        let stage_paused = fp.stage.as_deref() == Some("paused");
        let paused = q_paused || stage_paused || app_status.as_deref() == Some("paused");
        let claims_running = !paused
            && (q_running
                || q_compiling
                || app_status.as_deref() == Some("compiling")
                || any_game_compiling
                || fp.current_id.is_some());

        let waiting_count = queue
            .and_then(|q| q.get("waiting"))
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);

        let prev_phase = self.work_phase;
        let prev_active_id = self.active_game_id.clone();
        let prev_waiting_count = self.active_waiting_count;

        if paused {
            self.work_phase = ShaderWorkPhase::Paused;
            self.active_game_id = fp.current_id.clone().or(self.active_game_id.clone());
            self.active_waiting_count = waiting_count;
            self.last_progress_at = None;
            self.live.set_summary("Paused");
            self.live.set_active_pill("Paused");
            self.live.set_active_sub("Paused");
            self.live.set_fraction(None);
            structural |= prev_phase != ShaderWorkPhase::Paused
                || prev_active_id != self.active_game_id
                || prev_waiting_count != waiting_count;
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

        let cur = queue
            .and_then(|q| q.get("current"))
            .filter(|c| c.is_object());
        let next_game_id = fp
            .current_id
            .clone()
            .or_else(|| games.and_then(|gs| gs.iter().find(|g| g.compiling).map(|g| g.id.clone())));
        let next_game_name = cur.and_then(|c| json_str(c, "name")).or_else(|| {
            next_game_id.as_deref().and_then(|id| {
                games.and_then(|gs| gs.iter().find(|g| g.id == id).map(|g| g.name.clone()))
            })
        });

        self.active_game_id = next_game_id;
        self.active_game_name = next_game_name;
        self.active_stage = fp.stage.clone();
        self.active_stage_text = fp.stage_text.clone();
        self.active_done = fp.done;
        self.active_total = fp.total;
        self.active_percent = cur
            .and_then(|c| c.get("percent").and_then(Value::as_f64))
            .or_else(|| game.and_then(|g| g.get("percent").and_then(Value::as_f64)));
        self.active_progress_text = fp.progress_text.clone();
        self.active_time_left = cur.and_then(|c| json_str(c, "time"));
        self.active_waiting_count = waiting_count;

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
            self.sync_live_working();
        } else {
            if self.last_fingerprint.is_none() {
                self.last_fingerprint = Some(fp);
                self.last_progress_at = Some(now);
            }
            if self.work_phase == ShaderWorkPhase::Idle {
                self.work_phase = ShaderWorkPhase::WaitingForProgress;
                self.live.set_summary(SHADER_WAITING_LINE);
                self.live.set_active_pill("Waiting");
                self.live.set_active_sub("Waiting to start");
                self.live.set_fraction(None);
            } else if self.work_phase == ShaderWorkPhase::Working {
                self.sync_live_working();
            }
        }

        structural |= prev_phase != self.work_phase
            || prev_active_id != self.active_game_id
            || prev_waiting_count != self.active_waiting_count;

        ShaderUpdateResult {
            structural,
            wake_at: self.next_wake_at(),
        }
    }

    pub fn apply_progress_event(&mut self, data: &Value, now: f64) -> ShaderUpdateResult {
        let rev = json_u64(data, "rev").unwrap_or(0);
        let queue = data.get("queue");
        let game = data.get("game");
        self.apply_queue_progress_inner(rev, queue, game, None, None, now)
    }

    pub fn apply_snapshot_event(
        &mut self,
        snap: &Value,
        games: &[ShaderSnapGame],
        now: f64,
    ) -> ShaderUpdateResult {
        self.clock_now = now;
        let rev = json_u64(snap, "rev").unwrap_or(0);
        if rev > 0 && self.last_rev > 0 && rev < self.last_rev {
            return ShaderUpdateResult {
                structural: false,
                wake_at: self.next_wake_at(),
            };
        }
        let rev_advanced = rev > self.last_rev;
        let mut structural = false;

        if let Some(app) = snap.get("app") {
            let next_cache_line = Self::format_driver_cache_line(app, games.len());
            if self.driver_cache_line != next_cache_line {
                self.driver_cache_line = next_cache_line;
                structural = true;
            }
            let scanning = rev > 0
                && app
                    .get("scanning")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            let scan_fp = (
                json_str(app, "scanProgress"),
                games.len(),
                json_str(app, "afterUpdateLine"),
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
        }

        let res = self.apply_queue_progress_inner(
            rev,
            snap.get("queue"),
            None,
            snap.get("app"),
            Some(games),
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
                self.live.set_summary(SHADER_STALLED_LINE);
                self.live.set_active_pill("Try again");
                self.live.set_active_sub("Not progressing");
                self.live.set_fraction(None);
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
                if self.work_phase == ShaderWorkPhase::Idle {
                    self.live.set_summary(SHADER_STALLED_LINE);
                }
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
}
