use crate::events::{EventRegistry, HostEventKind};
use crate::state::AppState;
use exo_kit::{
    ACTION_GAP, BG, Btn, CLOSE_OPTICAL_INSET, CONTROL_GAP, ConfirmDialog, DRAWER_PAD, DRAWER_W,
    ExoScrollBar, FG, INLINE_GAP, IconBtn, LoadingState, PRIMARY_FG, RADIUS_COVER, RADIUS_PILL,
    RADIUS_SMALL, RADIUS_SMALL_ART, ROW_H, SECTION_GAP_COMPACT, SPACE_2, SPACE_8, SPACE_12,
    SPACE_16, SPACE_24, SPACE_48, TOP_BAR_H, TRANSPARENT, apply_drawer_motion, art_image, bad,
    close_group, compact_scroll_fade, fg_secondary, focus_rings, hairline, icon_chevron_down,
    icon_chevron_up, icon_close, icon_pause, icon_play, list_item_motion, section_head, track_fill,
    type_body, type_display, type_page_title, type_row_title, type_tabular, type_title, warn,
};
use exo_kit::{DropPlacement, DropReorder, ReorderAction, ReorderAxis};
use exo_rpc::{ActionResult, HostEvent, InstallProgress};
use rune::{Cursor, Edge, El, Key, Phase, ScrollSpec, Shape, canvas, col, el, row, text};
use serde_json::{Value, json};
use std::collections::VecDeque;

const NOW_COVER_W: f32 = 60.0;
const NOW_COVER_H: f32 = 90.0;
const ROW_COVER_W: f32 = 32.0;
const ROW_COVER_H: f32 = 48.0;
const MAX_FINISHED: usize = 10;
const MAX_SPEED_SAMPLES: usize = 60;
const SPARKLINE_H: f32 = 40.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DownloadLine {
    pub game_id: String,
    pub title: String,
    pub store: String,
    pub state: String,
    pub can_pause: bool,
    pub can_resume: Option<bool>,
    pub pause_reason: Option<String>,
    pub needs_account: bool,
    pub pause_setting: Option<String>,
    pub external: bool,
    pub auto_update: bool,
    /// An external transfer's own phase and counters: the row's telemetry, not the
    /// page's single progress record, which belongs to Exo's own running job.
    pub phase: Option<String>,
    pub percent: f64,
    pub bytes_downloaded: u64,
    pub bytes_to_download: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FinishedDownload {
    pub game_id: String,
    pub title: String,
    pub completed_at_secs: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DownloadsList {
    pub lines: Vec<DownloadLine>,
    pub paused_by_player: bool,
    pub held: Option<String>,
}

impl DownloadsList {
    pub fn from_json(v: &Value) -> Self {
        let lines = v
            .get("lines")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|item| DownloadLine {
                        game_id: item
                            .get("gameId")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        title: item
                            .get("title")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        store: item
                            .get("store")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        state: item
                            .get("state")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        can_resume: item.get("canResume").and_then(Value::as_bool),
                        pause_reason: item
                            .get("pauseReason")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        pause_setting: item
                            .get("pauseSetting")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        needs_account: item
                            .get("needsAccount")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        can_pause: item
                            .get("canPause")
                            .and_then(|b| b.as_bool())
                            .unwrap_or(false),
                        external: item
                            .get("external")
                            .and_then(|b| b.as_bool())
                            .unwrap_or(false),
                        auto_update: item
                            .get("autoUpdate")
                            .and_then(|b| b.as_bool())
                            .unwrap_or(false),
                        phase: item
                            .get("phase")
                            .and_then(|s| s.as_str())
                            .map(|s| s.to_string()),
                        percent: item.get("percent").and_then(|n| n.as_f64()).unwrap_or(0.0),
                        bytes_downloaded: item
                            .get("bytesDownloaded")
                            .and_then(|n| n.as_u64())
                            .unwrap_or(0),
                        bytes_to_download: item
                            .get("bytesDownloaded")
                            .and_then(Value::as_u64)
                            .and_then(|_| item.get("bytesToDownload"))
                            .and_then(|n| n.as_u64())
                            .unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            lines,
            paused_by_player: v
                .get("pausedByPlayer")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
            held: v
                .get("held")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string()),
        }
    }

    pub(crate) fn has_active_line(&self) -> bool {
        self.lines.iter().any(|line| {
            is_running_state(&line.state)
                || matches!(line.state.as_str(), "queued" | "paused" | "failed")
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProgressDisplaySig {
    game_id: String,
    percent: Option<i32>,
    phase: String,
    status: Option<String>,
    speed: Option<String>,
    eta: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DownloadsState {
    pub open: bool,
    pub loading: bool,
    pub list: Option<DownloadsList>,
    pub finished: Vec<FinishedDownload>,
    pub busy_key: Option<String>,
    pub confirm_cancel: Option<String>,
    pub error: Option<String>,
    pub speed_history: VecDeque<u64>,
    pub speed_history_game: Option<String>,
    pub queue_reorder: DropReorder,
    list_request: u64,
    progress_revision: u64,
    verifying_game: Option<String>,
    last_progress_sig: Option<ProgressDisplaySig>,
    stopped_steam_transfer: Option<(String, String)>,
    /// Games whose transfer began while they were not installed: their finish is a new install.
    new_installs: Vec<String>,
}

impl Default for DownloadsState {
    fn default() -> Self {
        Self {
            open: false,
            loading: false,
            list: None,
            finished: Vec::new(),
            busy_key: None,
            confirm_cancel: None,
            error: None,
            speed_history: VecDeque::new(),
            speed_history_game: None,
            queue_reorder: DropReorder::new(ReorderAxis::Vertical),
            list_request: 0,
            progress_revision: 0,
            verifying_game: None,
            last_progress_sig: None,
            stopped_steam_transfer: None,
            new_installs: Vec::new(),
        }
    }
}

impl DownloadsState {
    fn record_stopped_steam_transfer(&mut self, p: &InstallProgress) {
        let Some(id) = p.game_id.as_ref().filter(|id| id.starts_with("steam:")) else {
            return;
        };
        if p.phase == "cancelled" {
            self.stopped_steam_transfer = p.status.clone().map(|status| (id.clone(), status));
        } else if self
            .stopped_steam_transfer
            .as_ref()
            .is_some_and(|(game, _)| game == id)
        {
            self.stopped_steam_transfer = None;
        }
    }

    pub fn record_speed_sample(&mut self, p: &InstallProgress) {
        if !p.is_active || p.phase == "completed" {
            self.speed_history.clear();
            self.speed_history_game = None;
            return;
        }
        let gid = p.game_id.as_deref().filter(|s| !s.is_empty());
        if self.speed_history_game.as_deref() != gid {
            self.speed_history.clear();
            self.speed_history_game = gid.map(str::to_string);
        }
        if self.speed_history.len() >= MAX_SPEED_SAMPLES {
            self.speed_history.pop_front();
        }
        self.speed_history.push_back(p.bytes_per_second);
    }
}

pub fn format_speed(bytes_per_second: Option<f64>) -> Option<String> {
    let bps = bytes_per_second?;
    if !bps.is_finite() || bps <= 0.0 {
        return None;
    }
    if bps >= 1_048_576.0 {
        Some(format!("{:.1} MB/s", bps / 1_048_576.0))
    } else {
        Some(format!("{} KB/s", (bps / 1024.0).round() as u64))
    }
}

pub fn format_bytes_progress(done: u64, total: u64) -> Option<String> {
    if total == 0 {
        return None;
    }
    let done = done.min(total) as f64;
    let total = total as f64;
    if total >= 1_073_741_824.0 {
        Some(format!(
            "{:.1} of {:.1} GB",
            done / 1_073_741_824.0,
            total / 1_073_741_824.0
        ))
    } else if total >= 1_048_576.0 {
        Some(format!(
            "{:.1} of {:.1} MB",
            done / 1_048_576.0,
            total / 1_048_576.0
        ))
    } else {
        Some(format!(
            "{} of {} KB",
            (done / 1024.0).round() as u64,
            (total / 1024.0).round() as u64
        ))
    }
}

pub fn format_eta(done: u64, total: u64, bytes_per_second: u64) -> Option<String> {
    if bytes_per_second == 0 || total <= done {
        return None;
    }
    let rem = total - done;
    let secs = rem.div_ceil(bytes_per_second);
    if secs < 60 {
        Some(format!("{secs} sec left"))
    } else {
        let total_mins = secs.div_ceil(60);
        if total_mins < 60 {
            Some(format!("{total_mins} min left"))
        } else {
            let hrs = total_mins / 60;
            let mins = total_mins % 60;
            if mins == 0 {
                Some(format!("{hrs} hr left"))
            } else {
                Some(format!("{hrs} hr {mins} min left"))
            }
        }
    }
}

fn format_finished_ago(elapsed_secs: f64) -> String {
    let secs = elapsed_secs.max(0.0);
    if secs < 60.0 {
        "Finished just now".into()
    } else if secs < 3600.0 {
        format!("Finished {} min ago", (secs / 60.0).floor() as u64)
    } else if secs < 86_400.0 {
        format!("Finished {} hr ago", (secs / 3600.0).floor() as u64)
    } else {
        "Finished earlier".into()
    }
}

pub fn store_display_name(store: &str) -> &str {
    match store {
        "steam" => "Steam",
        "epic" => "Epic",
        "gog" => "GOG",
        "amazon" => "Amazon",
        "riot" => "Riot",
        "xbox" => "Xbox",
        "ea" => "EA",
        "ubisoft" => "Ubisoft",
        "battlenet" => "Battle.net",
        other => other,
    }
}

fn is_running_state(state: &str) -> bool {
    matches!(
        state,
        "running"
            | "downloading"
            | "installing"
            | "verifying"
            | "staging"
            | "patching"
            | "allocating"
            | "preparing"
            | "finalizing"
    )
}

fn store_downloads_button(key: impl Into<String>, store: &str) -> Option<El> {
    if store != "steam" {
        return None;
    }
    Some(
        Btn::plain(key, "Open Steam downloads")
            .pad_x(0.0)
            .on_press(|s: &mut AppState| {
                #[cfg(windows)]
                s.call_host_async::<Value, _>("steam.downloads", json!({}), |_, _| {});
                #[cfg(not(windows))]
                let _ = s;
            }),
    )
}

pub fn register_events(reg: &mut EventRegistry) {
    reg.on(HostEventKind::InstallQueue, |state, _| {
        if state.downloads.open {
            state.load_downloads();
        }
        state.downloads.open
    });
    reg.on(HostEventKind::InstallProgress, |state, ev| {
        let HostEvent::InstallProgress(p) = ev else {
            return false;
        };
        state.downloads.progress_revision += 1;
        let answered = state.apply_transfer_result(&p);
        state.downloads.record_speed_sample(&p);
        state.downloads.record_stopped_steam_transfer(&p);
        if p.phase == "completed" {
            state.record_finished_download(&p);
        } else if p.is_active
            && let Some(gid) = p.game_id.as_deref()
        {
            state.downloads.finished.retain(|f| f.game_id != gid);
            let installed = state.games.iter().any(|g| g.id == gid && g.installed);
            if !installed && !state.downloads.new_installs.iter().any(|g| g == gid) {
                state.downloads.new_installs.push(gid.to_owned());
            }
        } else if let Some(gid) = p.game_id.as_deref() {
            state.downloads.new_installs.retain(|g| g != gid);
        }
        if !state.downloads.open {
            return answered;
        }
        if !p.is_active {
            if let (Some(list), Some(id)) = (&mut state.downloads.list, p.game_id.as_deref()) {
                list.lines
                    .retain(|line| line.game_id != id || !is_running_state(&line.state));
            }
            state.downloads.last_progress_sig = None;
            state.load_downloads();
            return true;
        }
        let sig = ProgressDisplaySig {
            game_id: p.game_id.clone().unwrap_or_default(),
            percent: crate::game_actions::transfer_percent(&p).map(|p| p.round() as i32),
            phase: p.phase.clone(),
            status: p.status.clone(),
            speed: format_speed(Some(p.bytes_per_second as f64)),
            eta: format_eta(p.bytes_downloaded, p.bytes_to_download, p.bytes_per_second),
        };
        let changed = state.downloads.last_progress_sig.as_ref() != Some(&sig);
        state.downloads.last_progress_sig = Some(sig);
        changed || answered
    });
}

impl AppState {
    fn record_finished_download(&mut self, p: &InstallProgress) {
        let Some(game_id) = p.game_id.as_deref().filter(|id| !id.is_empty()) else {
            return;
        };
        let title = self
            .downloads
            .list
            .as_ref()
            .and_then(|l| l.lines.iter().find(|line| line.game_id == game_id))
            .map(|line| line.title.clone())
            .filter(|t| !t.is_empty())
            .or_else(|| {
                self.games
                    .iter()
                    .find(|g| g.id == game_id)
                    .map(|g| g.title.clone())
            })
            .unwrap_or_else(|| game_id.to_string());
        self.downloads.finished.retain(|f| f.game_id != game_id);
        self.downloads.finished.insert(
            0,
            FinishedDownload {
                game_id: game_id.to_string(),
                title,
                completed_at_secs: self.now_secs(),
            },
        );
        self.downloads.finished.truncate(MAX_FINISHED);
        let seen_new = self.downloads.new_installs.iter().any(|g| g == game_id);
        self.downloads.new_installs.retain(|g| g != game_id);
        let installed = self.games.iter().any(|g| g.id == game_id && g.installed);
        if seen_new || !installed {
            let title = self.downloads.finished[0].title.clone();
            self.today_ready_note(game_id, &title);
        }
    }

    fn apply_transfer_result(&mut self, p: &InstallProgress) -> bool {
        let Some(game_id) = p.game_id.as_deref().filter(|id| !id.is_empty()) else {
            return false;
        };
        let key = format!("game:{game_id}");
        let verifying = self.downloads.verifying_game.as_deref() == Some(game_id);
        if p.is_active {
            self.downloads.verifying_game =
                crate::game_actions::verifying_files(p).then(|| game_id.to_owned());
        } else if verifying {
            self.downloads.verifying_game = None;
        }
        if p.phase == "completed" {
            self.answers.clear(&key);
            self.answers.stage(
                "top-downloads-btn",
                exo_kit::Answer::done(if verifying { "Verified" } else { "Installed" }),
            );
            return true;
        }
        if p.phase != "failed" {
            if (p.is_active || p.phase == "cancelled") && self.answers.get(&key).is_some() {
                self.answers.clear(&key);
                return true;
            }
            return false;
        }
        let text = p
            .status
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if verifying {
                    "The file check didn’t finish. Try again.".into()
                } else {
                    "The install or update didn’t finish. Try again from Downloads.".into()
                }
            });
        self.feedback.download_failed = !self.downloads.open;
        self.game_failed(
            game_id,
            if verifying {
                "Couldn't verify"
            } else {
                "Couldn't install"
            },
            text,
        );
        true
    }

    pub fn open_downloads(&mut self) {
        self.close_context_menu();
        self.close_dropdown();
        if self.settings_open {
            self.hide_settings();
        }
        if self.palette_open {
            self.close_palette();
        }
        self.library_more_open = false;
        self.library_add_open = false;
        self.feedback.download_failed = false;
        self.downloads.open = true;
        self.downloads.error = None;
        self.downloads.last_progress_sig = None;
        self.load_downloads();
        self.load_install_progress();
    }

    pub fn close_downloads(&mut self) {
        self.downloads.open = false;
        self.downloads.confirm_cancel = None;
        self.downloads.last_progress_sig = None;
    }

    pub fn load_downloads(&mut self) {
        self.downloads.loading = true;
        self.downloads.list_request += 1;
        #[cfg(windows)]
        let request = self.downloads.list_request;
        #[cfg(windows)]
        self.call_host_async(
            "downloads.list",
            json!({}),
            move |s, res: Result<Value, String>| {
                if s.downloads.list_request != request {
                    return;
                }
                s.downloads.loading = false;
                match res {
                    Ok(val) => {
                        s.downloads.list = Some(DownloadsList::from_json(&val));
                        s.downloads.error = None;
                    }
                    Err(_) => {
                        s.downloads.error = Some("Unable to load downloads. Try again.".into());
                    }
                }
            },
        );
    }

    fn load_install_progress(&mut self) {
        #[cfg(windows)]
        let revision = self.downloads.progress_revision;
        #[cfg(windows)]
        self.call_host_async(
            "game.progress",
            json!({}),
            move |s, res: Result<InstallProgress, String>| {
                if let Ok(progress) = res
                    && revision == s.downloads.progress_revision
                {
                    s.install_progress = progress.is_active.then_some(progress);
                }
            },
        );
    }

    fn run_download_action(&mut self, key: String, method: &'static str, params: Value) {
        self.downloads.busy_key = Some(key);
        self.downloads.error = None;
        #[cfg(windows)]
        self.call_host_async(method, params, |s, res: Result<ActionResult, String>| {
            s.downloads.busy_key = None;
            match res {
                Ok(reply) => {
                    if !reply.ok {
                        s.downloads.error = Some(
                            reply
                                .message
                                .filter(|m| !m.trim().is_empty())
                                .unwrap_or_else(|| {
                                    "Unable to change the download. Try again.".into()
                                }),
                        );
                    }
                }
                Err(_) => {
                    s.downloads.error = Some("Unable to change the download. Try again.".into());
                }
            }
            s.load_downloads();
        });
        #[cfg(not(windows))]
        let _ = (method, params);
    }

    pub fn downloads_pause_all(&mut self) {
        self.run_download_action("all".into(), "downloads.pauseAll", json!({}));
    }

    pub fn downloads_resume_all(&mut self) {
        self.run_download_action("all".into(), "downloads.resumeAll", json!({}));
    }

    pub fn downloads_move(&mut self, game_id: String, by: i32) {
        if by == 0 {
            return;
        }
        let key = game_id.clone();
        self.run_download_action(key, "downloads.move", json!({ "id": game_id, "by": by }));
    }

    pub fn finish_downloads_queue_drag(&mut self) {
        let Some(ReorderAction::Move { from, to }) = self.downloads.queue_reorder.finish() else {
            return;
        };
        let Some(list) = self.downloads.list.as_mut() else {
            return;
        };
        let queued_positions: Vec<usize> = list
            .lines
            .iter()
            .enumerate()
            .filter_map(|(idx, l)| (l.state == "queued").then_some(idx))
            .collect();
        let (Some(&from_pos), Some(&to_pos)) =
            (queued_positions.get(from), queued_positions.get(to))
        else {
            return;
        };
        let item = list.lines.remove(from_pos);
        let gid = item.game_id.clone();
        list.lines.insert(to_pos, item);
        self.downloads_move(gid, to as i32 - from as i32);
    }

    pub fn downloads_dequeue(&mut self, game_id: String) {
        let key = game_id.clone();
        self.run_download_action(key, "game.dequeue", json!({ "id": game_id }));
    }

    pub fn downloads_resume(&mut self, game_id: String) {
        let key = game_id.clone();
        self.run_download_action(key, "game.resumeDownload", json!({ "id": game_id }));
    }

    pub fn downloads_pause(&mut self, game_id: String) {
        let key = game_id.clone();
        self.run_download_action(key, "game.pauseInstall", json!({ "id": game_id }));
    }

    pub fn downloads_cancel(&mut self, game_id: String) {
        let key = game_id.clone();
        self.run_download_action(key, "game.cancelInstall", json!({ "id": game_id }));
    }
}

fn cover_art(s: &AppState, game_id: &str, w: f32, h: f32, radius: f32, scale: f32) -> El {
    let art = s
        .games
        .iter()
        .find(|g| g.id == game_id)
        .and_then(|g| s.cover_image_sized(g, h, scale));
    el().key(format!("dl-art-{game_id}"))
        .size(w, h)
        .child(art_image(art.as_ref().map(|img| img.pixels()), radius))
}

fn speed_sparkline(samples: &VecDeque<u64>, width: f32) -> Option<El> {
    if samples.len() < 2 {
        return None;
    }
    let peak = samples.iter().copied().max().unwrap_or(0);
    if peak == 0 {
        return None;
    }
    let w = width.max(64.0);
    let h = SPARKLINE_H;
    let pad_y = 3.0;
    let span_y = (h - pad_y * 2.0).max(1.0);
    let n = samples.len();
    let step_x = w / (n - 1) as f32;
    let peak_f = peak as f32;
    let mut line_pts = Vec::with_capacity(n);
    for (i, &bps) in samples.iter().enumerate() {
        let x = i as f32 * step_x;
        let norm = (bps as f32 / peak_f).clamp(0.0, 1.0);
        let y = pad_y + (1.0 - norm) * span_y;
        line_pts.push([x, y]);
    }
    let mut area_pts = Vec::with_capacity(n + 2);
    area_pts.push([0.0, h]);
    area_pts.extend_from_slice(&line_pts);
    area_pts.push([w, h]);
    let shape = Shape::new()
        .view_box(w, h)
        .fill(area_pts, FG.alpha(0.08))
        .stroke(line_pts, 1.5, FG);
    Some(
        el().key("dl-sparkline")
            .w_full()
            .h(h)
            .inert()
            .a11y_hidden()
            .child(canvas(shape).size(w, h)),
    )
}

fn progress_line(key: impl rune::IntoMemoKey, fraction: f32, height: f32) -> El {
    let frac = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    el().key(key)
        .w_full()
        .h(height)
        .radius(1.0)
        .clip_rounded(1.0)
        .role("progressbar")
        .label("Progress")
        .range_value(f64::from(frac), 0.0, 1.0)
        .fill(track_fill())
        .child(el().w_frac(frac).h_full().radius(1.0).fill(FG))
}

fn drawer_section_head(title: &str, action: Option<El>) -> El {
    section_head(title, action).mt(SECTION_GAP_COMPACT)
}

/// The telemetry a row shows. An external transfer carries its own phase and
/// counters; Exo's own rows read the page's single progress record.
fn line_progress(line: &DownloadLine, global: Option<&InstallProgress>) -> Option<InstallProgress> {
    if let Some(live) = global.filter(|p| p.game_id.as_deref() == Some(line.game_id.as_str()))
        && (!line.external || live.is_active)
    {
        return Some(live.clone());
    }
    if let Some(phase) = line.phase.clone().or_else(|| {
        (line.state != "running" && is_running_state(&line.state)).then(|| line.state.clone())
    }) {
        return Some(InstallProgress {
            game_id: Some(line.game_id.clone()),
            phase,
            percent: line.percent,
            bytes_downloaded: line.bytes_downloaded,
            bytes_to_download: line.bytes_to_download,
            is_active: is_running_state(&line.state),
            ..Default::default()
        });
    }
    None
}

fn now_card(
    s: &AppState,
    scale: f32,
    line: &DownloadLine,
    busy: bool,
    progress: Option<&InstallProgress>,
) -> El {
    let percent = progress.and_then(crate::game_actions::transfer_percent);
    let bytes_text =
        progress.and_then(|p| format_bytes_progress(p.bytes_downloaded, p.bytes_to_download));
    let eta = progress
        .and_then(|p| format_eta(p.bytes_downloaded, p.bytes_to_download, p.bytes_per_second));
    let subtitle = match bytes_text {
        Some(bytes) => bytes,
        None => {
            let store = store_display_name(&line.store);
            let status = progress
                .and_then(|p| p.status.as_deref())
                .map(str::trim)
                .filter(|st| !st.is_empty());
            match status {
                Some(st) if !store.is_empty() => format!("{store} · {st}"),
                Some(st) => st.to_string(),
                None => store.to_string(),
            }
        }
    };
    let subtitle = if line.can_pause {
        subtitle
    } else {
        let hint = match line.store.as_str() {
            "steam" => "Steam controls pausing",
            "riot" => "Riot manages this install",
            "local" => "File copies can’t pause",
            _ => "This stage can’t pause",
        };
        if subtitle.is_empty() || subtitle == store_display_name(&line.store) {
            hint.into()
        } else {
            format!("{hint} · {subtitle}")
        }
    };
    let phase = progress
        .map(crate::game_actions::transfer_phase)
        .unwrap_or("Preparing");
    let status_line = match (percent.map(f64::round), eta) {
        (Some(pct), Some(left)) => format!("{phase} · {pct:.0}%, {left}"),
        (Some(pct), None) => format!("{phase} · {pct:.0}%"),
        (None, _) => phase.into(),
    };

    let mut actions = row().center_y().mr(-SPACE_8).my(-SPACE_8);
    if line.can_pause {
        let gid = line.game_id.clone();
        actions = actions.child(
            IconBtn::plain(
                format!("dl-pause-{}", line.game_id),
                format!("Pause {}", line.title),
                icon_pause(20.0, FG),
            )
            .tip(format!("Pause {}", line.title))
            .disabled(busy)
            .on_press(move |s: &mut AppState| s.downloads_pause(gid.clone())),
        );
    }
    if !line.can_pause
        && let Some(btn) = store_downloads_button(format!("dl-store-{}", line.game_id), &line.store)
    {
        actions = actions.child(btn);
    }
    if !line.external {
        let gid_stop = line.game_id.clone();
        actions = actions.child(
            IconBtn::plain(
                format!("dl-stop-{}", line.game_id),
                if phase == "Verifying" {
                    format!("Cancel verification of {}", line.title)
                } else {
                    format!("Cancel download of {}", line.title)
                },
                icon_close(20.0, FG),
            )
            .tip(format!("Cancel {}", line.title))
            .disabled(busy)
            .on_press(move |s: &mut AppState| {
                s.downloads.confirm_cancel = Some(gid_stop.clone());
            }),
        );
    }

    row()
        .key(format!("dl-row-{}", line.game_id))
        .w_full()
        .gap(SPACE_16)
        .pt(SPACE_8)
        .pb(SPACE_16)
        .child(cover_art(
            s,
            &line.game_id,
            NOW_COVER_W,
            NOW_COVER_H,
            RADIUS_COVER,
            scale,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .min_h(NOW_COVER_H)
                .py(SPACE_2)
                .gap(SPACE_12)
                .justify_between()
                .child(
                    col()
                        .w_full()
                        .min_w(0.0)
                        .child(
                            text(line.title.clone())
                                .font(type_title())
                                .color(FG)
                                .truncate(),
                        )
                        .child(
                            text(subtitle)
                                .font(type_tabular(type_body()))
                                .color(fg_secondary())
                                .truncate(),
                        ),
                )
                .child(
                    col()
                        .w_full()
                        .child(percent.map_or_else(
                            || {
                                exo_kit::activity_bar(None)
                                    .key(format!("dl-activity-{}", line.game_id))
                            },
                            |pct| {
                                progress_line(
                                    format!("dl-progress-{}", line.game_id),
                                    (pct / 100.0) as f32,
                                    2.0,
                                )
                            },
                        ))
                        .child(
                            row()
                                .w_full()
                                .mt(SPACE_8)
                                .justify_between()
                                .center_y()
                                .child(
                                    text(status_line)
                                        .font(type_tabular(type_body()))
                                        .color(fg_secondary())
                                        .min_w(0.0)
                                        .truncate(),
                                )
                                .child(actions),
                        ),
                ),
        )
}

fn compact_row(
    s: &AppState,
    scale: f32,
    key: String,
    game_id: &str,
    title: &str,
    detail: String,
    trailing: El,
) -> El {
    list_item_motion(
        row()
            .key(key)
            .w_full()
            .h(ROW_H)
            .gap(SPACE_16)
            .center_y()
            .child(cover_art(
                s,
                game_id,
                ROW_COVER_W,
                ROW_COVER_H,
                RADIUS_SMALL_ART,
                scale,
            ))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(
                        text(title.to_string())
                            .font(type_row_title())
                            .color(FG)
                            .truncate(),
                    )
                    .child(
                        text(detail)
                            .font(type_tabular(type_body()))
                            .color(fg_secondary())
                            .truncate(),
                    ),
            )
            .child(trailing),
    )
}

fn account_recovery(s: &AppState, line: &DownloadLine, busy: bool) -> El {
    let store = line.store.clone();
    let switch = store == "steam"
        || crate::settings_state::account_name(&store, s.wp4.store_accounts.as_ref()).is_some()
        || s.wp4
            .stores
            .iter()
            .any(|row| row.store == store && row.signed_in);
    let label = if switch { "Switch account" } else { "Sign in" };
    Btn::plain(format!("dl-account-{}", line.game_id), label)
        .pad_x(0.0)
        .aria_label(format!("{label} · {}", store_display_name(&store)))
        .disabled(busy || s.wp4.store_busy.contains_key(&store))
        .on_press(move |s: &mut AppState| {
            s.close_downloads();
            s.pc.settings_section = crate::settings_state::SettingsSection::Library;
            s.open_settings();
            s.wp4.reveal = Some(format!("set-store-row-{store}"));
            if switch {
                s.wp4.account_menu_confirm_id = None;
                s.wp4.account_menu_store = Some(store.clone());
            } else {
                s.wp4_connect_store(store.clone(), store_display_name(&store).to_owned());
            }
        })
}

fn drawer_width(s: &AppState) -> f32 {
    if s.chrome.top_bar_width > 0.0 {
        DRAWER_W.min(s.chrome.top_bar_width)
    } else {
        DRAWER_W
    }
}

fn live_row(s: &AppState, lines: &[DownloadLine]) -> Option<DownloadLine> {
    let p = s.install_progress.as_ref().filter(|p| p.is_active)?;
    let id = p.game_id.as_deref().filter(|id| !id.is_empty())?;
    if lines
        .iter()
        .any(|l| l.game_id == id && is_running_state(&l.state))
    {
        return None;
    }
    let game = s.games.iter().find(|g| g.id == id);
    let existing = lines.iter().find(|l| l.game_id == id);
    Some(DownloadLine {
        game_id: id.into(),
        title: existing
            .map(|l| l.title.clone())
            .or_else(|| game.map(|g| g.title.clone()))
            .unwrap_or_else(|| id.into()),
        store: id
            .split_once(':')
            .map_or_else(|| game.map_or("", |g| g.store.as_str()), |(store, _)| store)
            .into(),
        state: "running".into(),
        external: !p.can_cancel && !p.can_pause,
        can_pause: p.can_pause,
        ..Default::default()
    })
}

pub fn layers(s: &AppState, scale: f32) -> Vec<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Void);
    let list = s.downloads.list.as_ref();
    let lines = list.map(|l| l.lines.as_slice()).unwrap_or(&[]);
    let live = live_row(s, lines);
    let lines: Vec<_> = live
        .iter()
        .chain(
            lines
                .iter()
                .filter(|l| live.as_ref().is_none_or(|p| p.game_id != l.game_id)),
        )
        .collect();
    let busy_all = s.downloads.busy_key.as_deref() == Some("all");
    let paused_by_player = list.is_some_and(|l| l.paused_by_player);

    let running: Vec<&DownloadLine> = lines
        .iter()
        .copied()
        .filter(|l| is_running_state(&l.state))
        .collect();
    let queued: Vec<&DownloadLine> = lines
        .iter()
        .copied()
        .filter(|l| l.state == "queued")
        .collect();
    let paused: Vec<&DownloadLine> = lines
        .iter()
        .copied()
        .filter(|l| l.state == "paused")
        .collect();
    let finished = &s.downloads.finished;

    let lead_running = running.first().copied();
    let lead_progress = lead_running.and_then(|line| {
        s.install_progress
            .as_ref()
            .filter(|p| p.game_id.as_deref() == Some(line.game_id.as_str()))
    });

    let held_reason = list
        .and_then(|l| l.held.as_deref())
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .or_else(|| paused_by_player.then_some("Paused by you"));

    let mut body = Vec::new();
    body.push(
        row()
            .key("dl-header")
            .w_full()
            .gap(CONTROL_GAP)
            .center_y()
            .justify_between()
            .child(
                text("Downloads")
                    .role("heading")
                    .font(type_page_title())
                    .color(FG)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                close_group("dl-close", "Close downloads", |s: &mut AppState| {
                    s.close_downloads()
                })
                .mr(-CLOSE_OPTICAL_INSET),
            ),
    );

    if let Some(ref err) = s.downloads.error {
        body.push(
            row()
                .w_full()
                .mt(SPACE_16)
                .gap(SPACE_12)
                .center_y()
                .child(
                    text(err.clone())
                        .font(type_body())
                        .color(bad())
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    Btn::plain("dl-retry", "Try again")
                        .pad_x(0.0)
                        .on_press(|s: &mut AppState| s.load_downloads()),
                ),
        );
    }

    if let Some((_, status)) = &s.downloads.stopped_steam_transfer {
        body.push(
            text(status.clone())
                .key("dl-steam-stopped")
                .w_full()
                .mt(SPACE_16)
                .font(type_body())
                .color(fg_secondary())
                .wrap(),
        );
    }

    if lines.is_empty() && list.is_none() && (s.downloads.loading || s.downloads.error.is_none()) {
        body.push(
            el().w_full()
                .py(SPACE_48)
                .child(LoadingState::new("dl-loading", "Loading downloads…").build()),
        );
    } else if list.is_some() && lines.is_empty() && finished.is_empty() {
        body.push(el().w_full().mt(SPACE_48).child(crate::desktop::invitation(
            "dl-empty",
            exo_kit::icon_download(SPACE_24, FG),
            "Nothing downloading",
            "Game installs and updates appear here.",
            vec![],
        )));
    }
    let w = drawer_width(s);
    if let Some(prog) = lead_progress
        && let Some(pct) = crate::game_actions::transfer_percent(prog)
    {
        let pct_i = pct.round() as u32;
        let speed = format_speed(Some(prog.bytes_per_second as f64));
        let eta = format_eta(
            prog.bytes_downloaded,
            prog.bytes_to_download,
            prog.bytes_per_second,
        );
        let mut right_meta = col().pb(SPACE_8).items_end();
        if let Some(spd) = speed {
            right_meta = right_meta.child(text(spd).font(type_tabular(type_row_title())).color(FG));
        }
        if let Some(left) = eta {
            right_meta = right_meta.child(
                text(left)
                    .font(type_tabular(type_body()))
                    .color(fg_secondary()),
            );
        }
        body.push(
            row()
                .key("dl-headline")
                .w_full()
                .mt(SPACE_16)
                .justify_between()
                .items_end()
                .child(
                    text(format!("{pct_i}%"))
                        .font(type_tabular(type_display()))
                        .color(FG),
                )
                .child(right_meta),
        );
        if let Some(spark) = speed_sparkline(&s.downloads.speed_history, w - DRAWER_PAD * 2.0) {
            body.push(el().w_full().mt(SPACE_12).child(spark));
        }
        body.push(el().w_full().mt(SPACE_16).child(progress_line(
            "dl-overall-progress",
            (pct / 100.0) as f32,
            4.0,
        )));
    }

    if let Some(held) = held_reason {
        body.push(
            row()
                .key("dl-held")
                .w_full()
                .mt(SPACE_16)
                .gap(INLINE_GAP)
                .center_y()
                .child(el().size(8.0, 8.0).radius(RADIUS_PILL).fill(warn()))
                .child(
                    text(held.to_string())
                        .font(type_row_title())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }

    if !lines.is_empty() {
        let primary_action = if paused_by_player {
            Some(
                Btn::primary("dl-resume-all", "Resume all")
                    .icon(icon_play(16.0, PRIMARY_FG))
                    .busy(busy_all)
                    .on_press(|s: &mut AppState| s.downloads_resume_all()),
            )
        } else if running.iter().any(|l| !l.external) || queued.iter().any(|l| !l.external) {
            Some(
                Btn::primary("dl-pause-all", "Pause all")
                    .icon(icon_pause(16.0, PRIMARY_FG))
                    .busy(busy_all)
                    .on_press(|s: &mut AppState| s.downloads_pause_all()),
            )
        } else {
            None
        };
        if let Some(btn) = primary_action {
            body.push(
                row()
                    .w_full()
                    .mt(SPACE_24)
                    .gap(ACTION_GAP)
                    .center_y()
                    .child(btn),
            );
        }
    }

    if !running.is_empty() {
        body.push(drawer_section_head("Now", None));
        for line in running {
            let busy = s.downloads.busy_key.as_deref() == Some(line.game_id.as_str());
            let prog = line_progress(line, s.install_progress.as_ref());
            body.push(now_card(s, scale, line, busy, prog.as_ref()));
        }
    }

    if !queued.is_empty() {
        let total = queued.len();
        body.push(drawer_section_head("Up next", None));
        for (i, line) in queued.into_iter().enumerate() {
            let busy = s.downloads.busy_key.as_deref() == Some(line.game_id.as_str());
            let mut detail = store_display_name(&line.store).to_string();
            if !line.external
                && let Some(reason) = held_reason
            {
                detail.push_str(" · ");
                detail.push_str(reason);
            }
            if busy {
                detail.push_str(" · Updating…");
            }
            let mut acts = row().center_y().mr(-SPACE_8);
            if line.external {
                if let Some(btn) =
                    store_downloads_button(format!("dl-store-{}", line.game_id), &line.store)
                {
                    acts = acts.child(btn);
                }
            } else {
                if total > 1 {
                    let gid_up = line.game_id.clone();
                    let gid_dn = line.game_id.clone();
                    acts = acts
                        .child(
                            IconBtn::plain(
                                format!("dl-up-{}", line.game_id),
                                format!("Move {} up in the queue", line.title),
                                icon_chevron_up(16.0, FG),
                            )
                            .tip("Move up")
                            .disabled(i == 0 || busy)
                            .on_press(move |s: &mut AppState| s.downloads_move(gid_up.clone(), -1)),
                        )
                        .child(
                            IconBtn::plain(
                                format!("dl-dn-{}", line.game_id),
                                format!("Move {} down in the queue", line.title),
                                icon_chevron_down(16.0, FG),
                            )
                            .tip("Move down")
                            .disabled(i + 1 == total || busy)
                            .on_press(move |s: &mut AppState| s.downloads_move(gid_dn.clone(), 1)),
                        );
                }
                let gid_rm = line.game_id.clone();
                acts = acts.child(
                    IconBtn::plain(
                        format!("dl-rm-{}", line.game_id),
                        format!("Remove {} from the queue", line.title),
                        icon_close(20.0, FG),
                    )
                    .tip(format!("Remove {}", line.title))
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| s.downloads_dequeue(gid_rm.clone())),
                );
            }
            let mut row_el = compact_row(
                s,
                scale,
                format!("dl-row-{}", line.game_id),
                &line.game_id,
                &line.title,
                detail,
                acts,
            );
            if total > 1 && !busy && !line.external {
                let dragging_this = s.downloads.queue_reorder.dragging() == Some(i);
                let placement = s.downloads.queue_reorder.placement();
                let indicator_top =
                    matches!(placement, Some(DropPlacement::Before(idx)) if idx == i);
                let indicator_bottom =
                    matches!(placement, Some(DropPlacement::After(idx)) if idx == i);
                let gid_key = line.game_id.clone();
                row_el = focus_rings(
                    row_el
                        .radius(RADIUS_SMALL)
                        .focusable(true)
                        .hit()
                        .cursor(if dragging_this {
                            Cursor::Grabbing
                        } else {
                            Cursor::Grab
                        })
                        .opacity(if dragging_this { 0.55 } else { 1.0 })
                        .drag_threshold(6.0)
                        .on_drag(move |s: &mut AppState, d, _| match d.phase {
                            Phase::Down => {
                                s.downloads.queue_reorder.start(i);
                            }
                            Phase::Move => {
                                let target_f = i as f32 + d.dy / ROW_H;
                                let target_idx = (target_f.floor() as isize)
                                    .clamp(0, total.saturating_sub(1) as isize)
                                    as usize;
                                let local_y =
                                    (target_f - target_idx as f32).clamp(0.0, 1.0) * ROW_H;
                                s.downloads
                                    .queue_reorder
                                    .hover_item(target_idx, local_y, ROW_H, false);
                            }
                            Phase::Up => {
                                if d.cancelled() {
                                    s.downloads.queue_reorder.cancel();
                                } else {
                                    s.finish_downloads_queue_drag();
                                }
                            }
                        })
                        .on_key(move |s: &mut AppState, ev, _| {
                            if !ev.mods.alt {
                                return false;
                            }
                            match ev.key {
                                Key::Up if i > 0 => {
                                    s.downloads_move(gid_key.clone(), -1);
                                    true
                                }
                                Key::Down if i + 1 < total => {
                                    s.downloads_move(gid_key.clone(), 1);
                                    true
                                }
                                _ => false,
                            }
                        }),
                    RADIUS_SMALL,
                );
                if indicator_top {
                    row_el = row_el.child(
                        el().pin(Some(0.0), Some(0.0), Some(0.0), None)
                            .h(2.0)
                            .radius(1.0)
                            .fill(FG)
                            .inert()
                            .a11y_hidden(),
                    );
                } else if indicator_bottom {
                    row_el = row_el.child(
                        el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                            .h(2.0)
                            .radius(1.0)
                            .fill(FG)
                            .inert()
                            .a11y_hidden(),
                    );
                }
            }
            body.push(row_el);
        }
    }

    if !paused.is_empty() {
        body.push(drawer_section_head("Paused", None));
        for line in paused {
            let busy = s.downloads.busy_key.as_deref() == Some(line.game_id.as_str());
            let mut detail = store_display_name(&line.store).to_string();
            let pause = s.install_queue.as_ref().and_then(|queue| {
                queue
                    .paused_downloads
                    .iter()
                    .find(|p| p.game_id == line.game_id)
            });
            let reason = line
                .pause_reason
                .as_deref()
                .or_else(|| pause.map(|p| p.reason.as_str()))
                .map(str::trim)
                .filter(|reason| !reason.is_empty());
            if let Some(why) = reason.or(held_reason) {
                detail.push_str(" · ");
                detail.push_str(why);
            }
            if busy {
                detail.push_str(" · Updating…");
            }
            let mut acts = row().center_y().mr(-SPACE_8);
            if line.external {
                if let Some(btn) =
                    store_downloads_button(format!("dl-store-{}", line.game_id), &line.store)
                {
                    acts = acts.child(btn);
                }
            } else {
                let gid_res = line.game_id.clone();
                let gid_rm = line.game_id.clone();
                let can_resume = line
                    .can_resume
                    .or_else(|| pause.map(|p| p.can_resume))
                    .unwrap_or(false);
                if can_resume {
                    acts = acts.child(
                        IconBtn::plain(
                            format!("dl-resume-{}", line.game_id),
                            format!("Resume {}", line.title),
                            icon_play(20.0, FG),
                        )
                        .tip(format!("Resume {}", line.title))
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| s.downloads_resume(gid_res.clone())),
                    );
                } else if line.needs_account {
                    acts = acts.child(account_recovery(s, line, busy));
                } else if let Some(entry) = line.pause_setting.as_deref().and_then(|key| {
                    crate::settings_state::SETTINGS_INDEX
                        .iter()
                        .find(|e| e.id == key)
                }) {
                    acts = acts.child(
                        Btn::plain(format!("dl-setting-{}", line.game_id), "Settings")
                            .pad_x(0.0)
                            .on_press(move |s: &mut AppState| {
                                s.close_downloads();
                                s.open_settings();
                                s.wp4_jump_to_setting(entry);
                            }),
                    );
                }
                acts = acts.child(
                    IconBtn::plain(
                        format!("dl-prm-{}", line.game_id),
                        format!("Cancel {}", line.title),
                        icon_close(20.0, FG),
                    )
                    .tip(format!("Cancel {}", line.title))
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| s.downloads_dequeue(gid_rm.clone())),
                );
            }
            body.push(compact_row(
                s,
                scale,
                format!("dl-row-{}", line.game_id),
                &line.game_id,
                &line.title,
                detail,
                acts,
            ));
        }
    }

    if !finished.is_empty() {
        let clear_btn = Btn::plain("dl-clear-done", "Clear")
            .pad_x(0.0)
            .on_press(|s: &mut AppState| s.downloads.finished.clear());
        body.push(drawer_section_head("Done", Some(clear_btn)));
        let now = s.now_secs();
        for item in finished {
            let detail = format_finished_ago(now - item.completed_at_secs);
            let gid = item.game_id.clone();
            let play = Btn::plain(format!("dl-play-{}", item.game_id), "Play")
                .pad_x(0.0)
                .on_press(move |s: &mut AppState| {
                    s.close_downloads();
                    s.launch_game(&gid);
                });
            body.push(compact_row(
                s,
                scale,
                format!("dl-done-{}", item.game_id),
                &item.game_id,
                &item.title,
                detail,
                play,
            ));
        }
    }

    let scroll_body = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(compact_scroll_fade())
        .child(col().w_full().padding(DRAWER_PAD).children(body))
        .exo_scroll_bar();

    let glass = exo_kit::glass::floats();
    let drawer = apply_drawer_motion(
        el().key("downloads-sheet")
            .role("dialog")
            .label("Downloads")
            .pin(None, Some(0.0), Some(0.0), Some(0.0))
            .w(w)
            .fill(if glass { TRANSPARENT } else { BG })
            .hit()
            .cursor(Cursor::Default)
            .modal_tx(true, |s: &mut AppState, _| s.close_downloads())
            .modal_live(["top-bar"])
            .focus_return("top-downloads-btn")
            .children((!glass).then(|| {
                el().pin(Some(0.0), Some(0.0), None, Some(0.0))
                    .w(1.0)
                    .fill(hairline())
                    .inert()
                    .a11y_hidden()
            }))
            .child(scroll_body),
        Edge::Trailing,
    );
    let drawer = if glass {
        exo_kit::material(
            drawer,
            exo_kit::Material::Dialog.shaped(exo_kit::Shape::Square),
            exo_kit::Ground::Void,
        )
    } else {
        drawer
    };

    let host = el()
        .key("downloads-sheet-host")
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .transition(exo_kit::glass_host_transition())
        // Invisible holder: it appears at once, the card and dim inside fade themselves.
        .motion_intent(rune::MotionIntent::CUT)
        .child(exo_kit::scrim_layer("downloads-sheet-dim", 0.0))
        .child(drawer);

    let confirm = s.downloads.confirm_cancel.as_ref().and_then(|id| {
        let line = lines
            .iter()
            .find(|l| l.game_id == *id && is_running_state(&l.state))?;
        let verifying = line_progress(line, s.install_progress.as_ref())
            .as_ref()
            .is_some_and(crate::game_actions::verifying_files);
        Some(cancel_dialog(id.clone(), &line.title, verifying))
    });
    let mut out = vec![host];
    out.extend(confirm);
    out
}

fn cancel_dialog(game_id: String, title: &str, verifying: bool) -> El {
    ConfirmDialog::new(
        "dl-cancel",
        if verifying {
            format!("Stop verifying {title}?")
        } else {
            format!("Cancel the download of {title}?")
        },
        if verifying {
            "Stop verification"
        } else {
            "Cancel download"
        },
        |s: &mut AppState, _| s.downloads.confirm_cancel = None,
        move |s: &mut AppState, _| {
            s.downloads.confirm_cancel = None;
            s.downloads_cancel(game_id.clone());
        },
    )
    .body(if verifying {
        "The file check will stop."
    } else {
        "The download stops and what has downloaded so far is thrown away."
    })
    .cancel_label(if verifying {
        "Keep verifying"
    } else {
        "Keep downloading"
    })
    .destructive(true)
    .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::HostStatus;
    use exo_rpc::InstallQueueEvent;

    fn text_of(rt: &rune::Runtime<AppState>) -> String {
        rt.elements()
            .iter()
            .flat_map(|e| e.text.clone().into_iter().chain(e.label.clone()))
            .collect::<Vec<_>>()
            .join(" ")
    }

    const STAGING_LIST: &str =
        include_str!("../../../../ExoLauncher.Tests/Fixtures/SteamStaging/downloads-list.json");
    const TWO_APP_LIST: &str = include_str!(
        "../../../../ExoLauncher.Tests/Fixtures/SteamStaging/downloads-list-two-app.json"
    );
    const EXO_JOB_LIST: &str = include_str!(
        "../../../../ExoLauncher.Tests/Fixtures/SteamStaging/downloads-list-exo-job.json"
    );
    const EXO_JOB_STAGED_LIST: &str = include_str!(
        "../../../../ExoLauncher.Tests/Fixtures/SteamStaging/downloads-list-exo-job-staged.json"
    );

    /// The words of one row, found by the key of its element path (or its own key).
    fn row_text(rt: &rune::Runtime<AppState>, key: &str) -> String {
        let marker = format!("/{key}");
        rt.elements()
            .iter()
            .filter(|e| {
                e.path.contains(&marker) || e.path.ends_with(key) || e.key.as_deref() == Some(key)
            })
            .flat_map(|e| e.text.clone().into_iter().chain(e.label.clone()))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn queued_transfer(s: &mut AppState, id: &str) {
        s.install_queue = Some(exo_rpc::events::InstallQueueEvent {
            queued_game_ids: vec![id.to_owned()],
            ..Default::default()
        });
    }

    fn open_downloads_by_button(rt: &mut rune::Runtime<AppState>) {
        let (x, y) = rt
            .find("top-downloads-btn")
            .expect("Downloads button for an active transfer");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
        rt.settle_all();
        rt.frame(0.1);
        assert!(rt.state.downloads.open);
    }

    #[test]
    fn downloads_button_follows_snapshot_lines_without_a_progress_event() {
        for state in ["running", "queued", "paused", "verifying", "failed"] {
            let mut s = AppState::with_demo_games();
            s.downloads.list = Some(DownloadsList::from_json(&json!({"lines": [
                {"gameId":"steam:1","title":"One","store":"steam","state":state}
            ]})));
            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1920.0, 1080.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            assert!(rt.presented("top-downloads-btn").is_some(), "{state}");
        }
        for lines in [
            None,
            Some(json!({"lines": []})),
            Some(json!({"lines": [
                {"gameId":"steam:1","title":"One","store":"steam","state":"completed"}
            ]})),
        ] {
            let mut s = AppState::with_demo_games();
            s.downloads.list = lines.map(|v| DownloadsList::from_json(&v));
            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1920.0, 1080.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            assert!(rt.presented("top-downloads-btn").is_none());
        }
    }

    #[tear_pbt::test(runs = 12)]
    fn followed_steam_progress_survives_a_missing_snapshot_row() {
        use tear_pbt::prelude::*;

        property(
            r#gen::vec(r#gen::constant_from([1, 22, 37, 86, 99]), 1..=5),
            |_, samples| {
                let mut s = AppState::with_demo_games();
                queued_transfer(&mut s, "steam:3768760");
                s.settings.reduce_motion = true;
                s.room = crate::state::Room::Music;
                s.downloads.list = Some(DownloadsList::default());
                let mut rt = rune::Runtime::new(
                    s,
                    crate::shell::view,
                    (1920.0, 1080.0),
                    rune::Env::new(true, 1.0),
                );
                rt.frame(0.0);
                rt.settle_all();
                open_downloads_by_button(&mut rt);
                for (step, percent) in samples.into_iter().enumerate() {
                    rt.update(move |s, _| {
                        s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                            game_id: Some("steam:3768760".into()),
                            phase: "downloading".into(),
                            percent: f64::from(percent),
                            control: exo_rpc::TransferControl::OpenStore,
                            is_active: true,
                            ..Default::default()
                        }));
                    });
                    rt.frame(0.2 + step as f64 / 10.0);
                    rt.settle_all();
                    let row = row_text(&rt, "dl-row-steam:3768760");
                    let bar = row_text(&rt, "top-downloads-pct");
                    assert_eq!(bar, format!("{percent}%"));
                    assert!(row.contains(&bar), "missing live progress: {row}");
                    assert!(row.contains("Steam controls pausing"), "{row}");
                    assert!(rt.presented("dl-store-steam:3768760").is_some());
                    assert!(rt.presented("dl-empty").is_none());
                }
                rt.update(|s, _| {
                    s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                        game_id: Some("steam:3768760".into()),
                        phase: "completed".into(),
                        ..Default::default()
                    }));
                });
                rt.frame(1.0);
                rt.settle_all();
                assert!(rt.presented("dl-row-steam:3768760").is_none());
                assert!(rt.presented("dl-done-steam:3768760").is_some());
            },
        )
        .example(vec![1])
        .check();
    }

    #[test]
    fn both_kinds_of_steam_row_explain_where_to_pause() {
        let mut s = AppState::with_demo_games();
        s.downloads.list = Some(DownloadsList::from_json(&json!({"lines": [
            {"gameId":"steam:1","title":"One","store":"steam","state":"running","canPause":false},
            {"gameId":"steam:2","title":"Two","store":"steam","state":"downloading","external":true,
             "phase":"downloading","percent":57.0,"bytesDownloaded":570,"bytesToDownload":1000}
        ]})));
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        open_downloads_by_button(&mut rt);
        for id in ["steam:1", "steam:2"] {
            let row = row_text(&rt, &format!("dl-row-{id}"));
            assert!(row.contains("Steam controls pausing"), "{row}");
            assert!(rt.presented(&format!("dl-pause-{id}")).is_none());
            assert!(rt.presented(&format!("dl-store-{id}")).is_some());
        }
        assert!(rt.presented("dl-stop-steam:1").is_some());
        assert!(rt.presented("dl-stop-steam:2").is_none());
    }

    #[tear_pbt::test(runs = 32)]
    fn titlebar_download_count_tracks_queue_changes_at_the_same_percent() {
        use tear_pbt::prelude::*;

        property(
            r#gen::vec(r#gen::constant_from([0, 1, 2, 3, 4, 5]), 1..=6),
            |_, queue_sizes| {
                let mut s = AppState::with_demo_games();
                s.settings.reduce_motion = true;
                s.room = crate::state::Room::Music;
                s.install_progress = Some(InstallProgress {
                    game_id: Some("steam:10".into()),
                    phase: "downloading".into(),
                    percent: 42.0,
                    is_active: true,
                    ..Default::default()
                });
                let mut rt = rune::Runtime::new(
                    s,
                    crate::shell::view,
                    (1920.0, 1080.0),
                    rune::Env::new(true, 1.0),
                );
                rt.frame(0.0);
                rt.settle_all();
                assert!(rt.presented("top-downloads-count").is_none());

                for (step, queued) in queue_sizes.into_iter().enumerate() {
                    let event = InstallQueueEvent {
                        queued_game_ids: (0..queued)
                            .map(|id| format!("steam:queued-{id}"))
                            .collect(),
                        ..Default::default()
                    };
                    rt.update(move |state, _| {
                        state.apply_host_event(exo_rpc::HostEvent::InstallQueue(event));
                    });
                    rt.frame((step + 1) as f64 / 60.0);
                    rt.settle_all();
                    assert!(rt.presented("top-downloads-ring").is_some());
                    assert_eq!(row_text(&rt, "top-downloads-pct"), "42%");
                    let count = row_text(&rt, "top-downloads-count");
                    if queued == 0 {
                        assert!(count.is_empty(), "one active download has no count pill");
                    } else {
                        assert_eq!(count, format!("· {}", queued + 1));
                    }
                }

                let (x, y) = rt.find("top-downloads-btn").expect("downloads bar button");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(1.0);
                rt.settle_all();
                assert!(rt.presented("downloads-sheet").is_some());
            },
        )
        .example(vec![0, 1, 3, 0])
        .check();
    }

    #[test]
    fn paused_snapshot_offers_store_recovery_instead_of_a_dead_resume() {
        let mut s = AppState::with_demo_games();
        s.downloads.list = Some(DownloadsList::from_json(&json!({"lines":[
            {"gameId":"epic:1","title":"One","store":"epic","state":"paused","canResume":false,
             "pauseReason":"Waiting for your Epic account","needsAccount":true},
            {"gameId":"epic:2","title":"Two","store":"epic","state":"paused","canResume":true,
             "pauseReason":"Paused by you"},
            {"gameId":"epic:3","title":"Three","store":"epic","state":"paused","canResume":false,
             "pauseReason":"Waiting for game to close","pauseSetting":"downloads-pause-playing"}
        ]})));
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        open_downloads_by_button(&mut rt);
        for (id, reason) in [
            (1, "Waiting for your Epic account"),
            (2, "Paused by you"),
            (3, "Waiting for game to close"),
        ] {
            let row = row_text(&rt, &format!("dl-row-epic:{id}"));
            assert!(row.contains(reason), "{row}");
            assert_eq!(
                rt.presented(&format!("dl-resume-epic:{id}")).is_some(),
                id == 2
            );
        }
        assert!(rt.presented("dl-setting-epic:3").is_some());
        #[cfg(windows)]
        let host = crate::host_recorder::RecordingHost::start();
        #[cfg(windows)]
        host.attach(&mut rt.state);
        rt.try_click("dl-account-epic:1")
            .expect("store account recovery");
        assert!(rt.state.settings_open);
        assert!(!rt.state.downloads.open);
        #[cfg(windows)]
        assert!(
            host.sent()
                .iter()
                .any(|(m, p)| m == "stores.auth" && p["store"] == "epic")
        );
    }

    #[test]
    fn phase_and_activity_follow_indeterminate_work_in_the_bar_and_drawer() {
        let mut s = AppState::with_demo_games();
        s.room = crate::state::Room::Music;
        s.downloads.list = Some(DownloadsList::from_json(&json!({"lines":[
            {"gameId":"epic:1","title":"One","store":"epic","state":"running","canPause":true}
        ]})));
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        open_downloads_by_button(&mut rt);
        for (i, (phase, label)) in [
            ("downloading", "Downloading"),
            ("verifying", "Verifying"),
            ("patching", "Patching"),
            ("allocating", "Preparing"),
        ]
        .into_iter()
        .enumerate()
        {
            rt.update(move |s, _| {
                s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                    game_id: Some("epic:1".into()),
                    phase: phase.into(),
                    is_active: true,
                    ..Default::default()
                }));
            });
            rt.frame(0.2 + i as f64 / 10.0);
            rt.settle_all();
            for key in ["dl-row-epic:1", "top-downloads-btn"] {
                let shown = row_text(&rt, key);
                assert!(shown.contains(label) && !shown.contains("0%"), "{shown}");
            }
            assert!(rt.presented("dl-activity-epic:1").is_some());
            assert!(rt.presented("top-downloads-activity").is_some());
        }
        rt.update(|s, _| {
            s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                game_id: Some("epic:1".into()),
                phase: "verifying".into(),
                is_active: true,
                bytes_downloaded: 25,
                bytes_to_download: 200,
                ..Default::default()
            }));
        });
        rt.frame(0.8);
        rt.settle_all();
        assert_eq!(row_text(&rt, "top-downloads-pct"), "13%");
        assert_eq!(row_text(&rt, "top-downloads-phase"), "Verifying");
        assert!(row_text(&rt, "dl-row-epic:1").contains("Verifying · 13%"));
        assert!(rt.presented("dl-activity-epic:1").is_none());
        rt.try_click("dl-stop-epic:1").expect("stop verification");
        rt.frame(1.0);
        rt.settle_all();
        assert!(text_of(&rt).contains("Stop verifying One?"));
        assert!(!text_of(&rt).contains("Cancel the download of One?"));
    }

    fn open_steam_update_in_drawer() -> (rune::Runtime<AppState>, String) {
        let mut s = AppState::with_demo_games();
        s.games[0].id = "steam:3768760".into();
        s.games[0].installed = true;
        s.games[0].update_available = true;
        s.bump_library_revision();
        let game_id = s.games[0].id.clone();
        s.open_game_page(&game_id);
        s.downloads.list = Some(DownloadsList::default());
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.01);
        let (x, y) = rt.find("gp-update").expect("Update button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.03);
        rt.settle_all();
        assert_eq!(
            rt.state.feedback.invoked,
            Some(format!("{}:{game_id}", exo_rpc::METHOD_GAME_UPDATE))
        );
        rt.update(|s, _| queued_transfer(s, &game_id));
        exo_kit::proof::settle(&mut rt);
        open_downloads_by_button(&mut rt);
        (rt, game_id)
    }

    #[test]
    fn steam_update_outcome_is_rendered_in_the_open_downloads_drawer() {
        for (phase, status) in [
            ("cancelled", "Update cancelled."),
            ("completed", "Up to date."),
        ] {
            let (mut rt, game_id) = open_steam_update_in_drawer();

            rt.update(|s, _| {
                s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                    game_id: Some(game_id.clone()),
                    phase: phase.into(),
                    status: Some(status.into()),
                    ..Default::default()
                }));
            });
            rt.frame(0.2);
            rt.settle_all();
            if phase == "cancelled" {
                assert!(row_text(&rt, "dl-steam-stopped").contains(status));
                assert!(!text_of(&rt).contains("Up to date."));
                assert!(rt.state.downloads.finished.is_empty());
            } else {
                assert!(rt.presented("dl-steam-stopped").is_none());
                assert_eq!(rt.state.downloads.finished[0].game_id, game_id);
                assert!(text_of(&rt).contains("Finished just now"));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires Bun, .NET and tools/node_modules for the Steam transfer regressions"]
    fn steam_retry_and_ipc_only_landing_render_in_the_open_downloads_drawer() {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let launcher = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let validated = Command::new("bun")
            .current_dir(&launcher)
            .env("EXO_STEAM_DRAWER_TEST", "1")
            .args([
                "test",
                "tools/steam-transfer.pbt.test.ts",
                "-t",
                "IPC alone starts the pending build that completes on the twentieth settled tick",
            ])
            .output()
            .expect("run the IPC-only landing oracle");
        assert!(
            validated.status.success(),
            "{}",
            String::from_utf8_lossy(&validated.stderr)
        );
        let log = String::from_utf8_lossy(&validated.stderr);
        let ticks = log
            .lines()
            .find_map(|line| line.strip_prefix("steam-drawer-ticks: "))
            .expect("the oracle did not emit Steam transfer ticks");
        let ipc_only: Vec<Value> =
            serde_json::from_str(ticks).expect("oracle-validated Steam transfer ticks");
        assert_eq!(ipc_only.len(), 22);

        let probe = launcher
            .join("tools/SteamTransferProbe/bin/Release/net11.0-windows/SteamTransferProbe.dll");
        let acf = |flags, build, target, result, downloaded| {
            json!({"kind": "acf", "app": "3768760", "flags": flags, "build": build, "target": target,
                   "result": result, "downloaded": downloaded, "toDownload": downloaded, "staged": 0, "toStage": 0})
        };
        let ipc = |done| json!({"kind": "ipc", "downloaded": done, "toDownload": 1000});
        let mut steps = vec![acf(4, "1", "1", 3, 0), ipc(100), ipc(1000)];
        steps.extend((0..20).map(|_| acf(4, "2", "2", 0, 1000)));
        let retry = {
            let mut child = Command::new("dotnet")
                .arg(&probe)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("start the Steam transfer probe");
            writeln!(
                child.stdin.take().unwrap(),
                "{}",
                json!({ "sequence": steps })
            )
            .unwrap();
            let output = child.wait_with_output().expect("probe output");
            assert!(output.status.success());
            let reply: Value =
                serde_json::from_slice(&output.stdout).expect("Steam transfer ticks");
            let ticks = reply["steps"]
                .as_array()
                .unwrap_or_else(|| panic!("{reply}"));
            assert_eq!(ticks.len(), steps.len());
            ticks
                .iter()
                .map(|step| step["tick"].clone())
                .collect::<Vec<_>>()
        };

        for ticks in [retry, ipc_only] {
            let (mut rt, game_id) = open_steam_update_in_drawer();

            for (index, tick) in ticks.iter().enumerate() {
                rt.update(|s, _| {
                    s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                        game_id: Some(game_id.clone()),
                        phase: tick["phase"].as_str().unwrap().into(),
                        status: tick["status"].as_str().map(str::to_owned),
                        percent: tick["percent"].as_f64().unwrap_or_default(),
                        bytes_downloaded: tick["done"].as_u64().unwrap_or_default(),
                        bytes_to_download: tick["total"].as_u64().unwrap_or_default(),
                        ..Default::default()
                    }));
                });
                rt.frame(0.2 + index as f64 * 0.01);
                rt.settle_all();
                assert!(rt.presented("dl-steam-stopped").is_none(), "{tick}");
                assert_eq!(
                    text_of(&rt).contains("Finished just now"),
                    index + 1 == ticks.len(),
                    "{tick}"
                );
            }
        }
    }

    #[test]
    fn a_steam_staging_update_steam_started_renders_in_downloads_then_leaves_when_it_finishes() {
        let mut s = AppState::with_demo_games();
        // The row carries its own phase and counters: the drawer needs no progress
        // record for a transfer Exo only follows.
        s.downloads.list = Some(DownloadsList::from_json(
            &serde_json::from_str(STAGING_LIST).expect("host reply"),
        ));
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("dl-row-steam:3768760").is_none(),
            "closed drawer"
        );
        open_downloads_by_button(&mut rt);

        assert!(rt.state.downloads.open);
        assert!(
            rt.presented("dl-row-steam:3768760").is_some(),
            "a Steam staging update must have a row"
        );
        let text = text_of(&rt);
        assert!(text.contains("007 First Light"), "{text}");
        assert!(text.contains("Installing"), "{text}");
        assert!(text.contains("9.9 of 53.7 GB"), "staged bytes: {text}");
        assert!(
            rt.presented("dl-stop-steam:3768760").is_none(),
            "Exo must not offer to cancel a transfer it did not start"
        );
        assert!(rt.presented("dl-pause-steam:3768760").is_none());
        assert!(rt.presented("dl-store-steam:3768760").is_some());
        assert!(
            rt.presented("dl-pause-all").is_none(),
            "Pause all pauses Exo's own downloads, not Steam's"
        );

        rt.update(|st, _| {
            let mut list =
                DownloadsList::from_json(&serde_json::from_str(STAGING_LIST).expect("host reply"));
            let line = &mut list.lines[0];
            line.state = "downloading".into();
            line.phase = Some("downloading".into());
            line.percent = 3.954_608_059_645_4;
            line.bytes_downloaded = 332_970_592;
            line.bytes_to_download = 8_418_686_032;
            st.downloads.list = Some(list);
            st.install_progress = Some(InstallProgress {
                game_id: Some("steam:3768760".into()),
                phase: "downloading".into(),
                percent: 3.95,
                bytes_downloaded: 332_970_592,
                bytes_to_download: 8_418_686_032,
                is_active: true,
                ..Default::default()
            });
        });
        rt.frame(0.2);
        rt.settle_all();
        let text = text_of(&rt);
        assert!(text.contains("0.3 of 7.8 GB"), "downloaded bytes: {text}");
        assert!(!text.contains("Installing"), "{text}");

        rt.update(|st, _| {
            st.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                game_id: Some("steam:3768760".into()),
                phase: "completed".into(),
                percent: 100.0,
                is_active: false,
                ..Default::default()
            }));
            st.downloads.list = Some(DownloadsList::default());
            st.install_progress = None;
        });
        rt.frame(0.3);
        rt.settle_all();
        rt.frame(0.4);
        assert!(rt.presented("dl-row-steam:3768760").is_none());
        assert!(rt.presented("dl-headline").is_none());
        assert!(rt.presented("dl-done-steam:3768760").is_some());
    }

    /// An Exo job running beside Steam owns the page's single progress record; the
    /// Steam row must still show its own phase and staged counters, and only it may
    /// change when Steam stages more.
    #[test]
    fn an_exo_job_beside_steam_keeps_both_rows_telemetry() {
        let mut s = AppState::with_demo_games();
        s.downloads.list = Some(DownloadsList::from_json(
            &serde_json::from_str(EXO_JOB_LIST).expect("host reply"),
        ));
        s.install_progress = Some(InstallProgress {
            game_id: Some("epic:007-on-epic".into()),
            phase: "downloading".into(),
            percent: 42.0,
            bytes_downloaded: 420_000_000,
            bytes_to_download: 1_000_000_000,
            is_active: true,
            status: Some("Downloading.".into()),
            ..Default::default()
        });
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        open_downloads_by_button(&mut rt);

        assert!(rt.presented("dl-row-steam:3768760").is_some());
        assert!(rt.presented("dl-row-epic:007-on-epic").is_some());
        let steam = row_text(&rt, "dl-row-steam:3768760");
        assert!(steam.contains("Installing"), "{steam}");
        assert!(steam.contains("9.9 of 53.7 GB"), "{steam}");
        assert!(!steam.contains("42%"), "the Exo job's progress: {steam}");
        let epic = row_text(&rt, "dl-row-epic:007-on-epic");
        assert!(epic.contains("400.5 of 953.7 MB"), "{epic}");
        assert!(epic.contains("42%"), "{epic}");
        assert!(!epic.contains("Installing"), "{epic}");

        // Only the staged bytes move, as Steam stages the update: the Steam row
        // follows and the Epic job's row is untouched.
        rt.update(|st, _| {
            let list = st.downloads.list.as_mut().expect("host reply");
            let line = list
                .lines
                .iter_mut()
                .find(|line| line.game_id == "steam:3768760")
                .expect("steam row");
            line.bytes_downloaded = 30_000_000_000;
            line.percent = 52.04;
        });
        rt.frame(0.3);
        rt.settle_all();
        let steam_after = row_text(&rt, "dl-row-steam:3768760");
        assert!(steam_after.contains("27.9 of 53.7 GB"), "{steam_after}");
        assert!(steam_after.contains("Installing"), "{steam_after}");
        assert_eq!(row_text(&rt, "dl-row-epic:007-on-epic"), epic);
    }

    #[test]
    fn a_steam_update_whose_client_reports_progress_shows_its_bytes_not_preparing() {
        let mut s = AppState::with_demo_games();
        s.downloads.list = Some(DownloadsList {
            lines: vec![DownloadLine {
                game_id: "steam:3768760".into(),
                title: "007 First Light".into(),
                store: "steam".into(),
                state: "running".into(),
                can_pause: true,
                external: false,
                auto_update: true,
                ..Default::default()
            }],
            paused_by_player: false,
            held: None,
        });
        s.install_progress = Some(InstallProgress {
            game_id: Some("steam:3768760".into()),
            phase: "downloading".into(),
            percent: 40.0,
            bytes_downloaded: 400_000_000,
            bytes_to_download: 1_000_000_000,
            is_active: true,
            status: Some("Downloading.".into()),
            ..Default::default()
        });
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        open_downloads_by_button(&mut rt);

        let row = row_text(&rt, "dl-row-steam:3768760");
        assert!(row.contains("381.5 of 953.7 MB"), "{row}");
        assert!(!row.contains("Preparing"), "{row}");

        rt.update(|st, _| {
            st.install_progress = Some(InstallProgress {
                game_id: Some("steam:3768760".into()),
                phase: "downloading".into(),
                percent: 60.0,
                bytes_downloaded: 600_000_000,
                bytes_to_download: 1_000_000_000,
                is_active: true,
                status: Some("Downloading.".into()),
                ..Default::default()
            });
        });
        rt.frame(0.3);
        rt.settle_all();
        let row = row_text(&rt, "dl-row-steam:3768760");
        assert!(row.contains("572.2 of 953.7 MB"), "{row}");
        assert!(!row.contains("Preparing"), "{row}");
    }

    /// The preempted app from Steam's own log ("Update Queued, (Suspended)") waits in
    /// "Up next" with Steam's controls, beside the transfer Steam is running.
    #[test]
    fn a_queued_steam_update_from_steams_log_sits_in_up_next_with_steam_controls() {
        let mut s = AppState::with_demo_games();
        s.downloads.list = Some(DownloadsList::from_json(
            &serde_json::from_str(TWO_APP_LIST).expect("host reply"),
        ));
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        open_downloads_by_button(&mut rt);

        let text = text_of(&rt);
        assert!(text.contains("Now"), "{text}");
        assert!(text.contains("Up next"), "{text}");
        let running = row_text(&rt, "dl-row-steam:3768760");
        assert!(running.contains("007 First Light"), "{running}");
        assert!(running.contains("Installing"), "{running}");
        assert!(running.contains("9.9 of 53.7 GB"), "{running}");
        let waiting = row_text(&rt, "dl-row-steam:2073850");
        assert!(waiting.contains("THE FINALS"), "{waiting}");
        assert!(waiting.contains("Steam"), "{waiting}");
        assert!(rt.presented("dl-store-steam:2073850").is_some());
        assert!(
            rt.presented("dl-rm-steam:2073850").is_none(),
            "Exo must not offer to remove Steam's queued update"
        );
        assert!(rt.presented("dl-pause-steam:2073850").is_none());
        assert!(rt.presented("dl-progress-steam:2073850").is_none());

        // Steam drops it from its schedule: the row is gone, the running one stays.
        rt.update(|st, _| {
            let mut list =
                DownloadsList::from_json(&serde_json::from_str(TWO_APP_LIST).expect("host reply"));
            list.lines.retain(|line| line.game_id != "steam:2073850");
            st.downloads.list = Some(list);
        });
        rt.frame(0.4);
        rt.settle_all();
        assert!(rt.presented("dl-row-steam:2073850").is_none());
        assert!(rt.presented("dl-row-steam:3768760").is_some());
    }

    #[test]
    fn drawer_distinguishes_verifying_and_installing_with_phase_progress() {
        for (phase, status, label) in [
            ("installing", "Verifying files…", "Verifying"),
            ("installing", "Steam is verifying files…", "Verifying"),
            ("verifying", "", "Verifying"),
            ("installing", "", "Installing"),
        ] {
            let mut s = AppState::with_demo_games();
            s.downloads.list = Some(DownloadsList::from_json(&serde_json::json!({
                "lines":[{"gameId":"epic:fixture","title":"Testing","store":"epic","state":"running"}]
            })));
            s.install_progress = Some(InstallProgress {
                game_id: Some("epic:fixture".into()),
                is_active: true,
                phase: phase.into(),
                status: Some(status.into()),
                bytes_downloaded: 55 * 1024 * 1024,
                bytes_to_download: 100 * 1024 * 1024,
                ..Default::default()
            });
            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1280., 800.),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.);
            rt.settle_all();
            open_downloads_by_button(&mut rt);
            let line = row_text(&rt, "dl-row-epic:fixture");
            assert!(line.contains(label) && line.contains("55%"), "{line}");
            assert_eq!(rt.state.transfer_indicator().1, Some(55));
        }
    }

    #[test]
    fn player_hold_explains_why_queued_jobs_wait_without_hiding_followed_steam() {
        let mut s = AppState::with_demo_games();
        let mut list = DownloadsList::from_json(&serde_json::from_str(STAGING_LIST).unwrap());
        list.paused_by_player = true;
        list.held = Some("Paused by you".into());
        list.lines.push(DownloadLine {
            game_id: "epic:fixture".into(),
            title: "Waiting".into(),
            store: "epic".into(),
            state: "queued".into(),
            ..Default::default()
        });
        list.lines.push(DownloadLine {
            game_id: "epic:review".into(),
            title: "Review".into(),
            store: "epic".into(),
            state: "paused".into(),
            ..Default::default()
        });
        s.install_queue = Some(exo_rpc::events::InstallQueueEvent {
            paused_downloads: vec![exo_rpc::events::PausedDownloadItem {
                game_id: "epic:review".into(),
                reason: "Reconnect the original account".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        s.downloads.list = Some(list);
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280., 800.),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.);
        rt.settle_all();
        open_downloads_by_button(&mut rt);
        assert!(row_text(&rt, "dl-row-steam:3768760").contains("Installing"));
        assert!(rt.find("dl-store-steam:3768760").is_some());
        assert!(rt.find("dl-resume-all").is_some());
        assert!(row_text(&rt, "dl-held").contains("Paused by you"));
        assert!(row_text(&rt, "dl-row-epic:review").contains("Reconnect the original account"));
    }

    #[test]
    fn steam_paused_and_queued_external_lines_offer_steam_not_exo_controls() {
        let mut s = AppState::with_demo_games();
        s.downloads.list = Some(DownloadsList {
            lines: vec![
                DownloadLine {
                    game_id: "steam:3768760".into(),
                    title: "007 First Light".into(),
                    store: "steam".into(),
                    state: "queued".into(),
                    can_pause: false,
                    external: true,
                    auto_update: true,
                    phase: None,
                    percent: 0.0,
                    bytes_downloaded: 0,
                    bytes_to_download: 0,
                    ..Default::default()
                },
                DownloadLine {
                    game_id: "steam:3770000".into(),
                    title: "A Paused Game".into(),
                    store: "steam".into(),
                    state: "paused".into(),
                    can_pause: false,
                    external: true,
                    auto_update: true,
                    phase: None,
                    percent: 0.0,
                    bytes_downloaded: 0,
                    bytes_to_download: 0,
                    ..Default::default()
                },
            ],
            paused_by_player: false,
            held: None,
        });
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        open_downloads_by_button(&mut rt);

        assert!(rt.presented("dl-row-steam:3768760").is_some());
        assert!(rt.presented("dl-row-steam:3770000").is_some());
        assert!(rt.presented("dl-store-steam:3768760").is_some());
        assert!(rt.presented("dl-store-steam:3770000").is_some());
        assert!(rt.presented("dl-rm-steam:3768760").is_none());
        assert!(rt.presented("dl-resume-steam:3770000").is_none());
        assert!(rt.presented("dl-prm-steam:3770000").is_none());
        let text = text_of(&rt);
        assert!(text.contains("Up next"), "{text}");
        assert!(text.contains("Paused"), "{text}");
    }

    #[test]
    fn stopped_steam_download_offers_steam_and_clears_when_it_resumes() {
        let mut s = AppState::default();
        let failed = |id: &str, status: &str| {
            HostEvent::InstallProgress(InstallProgress {
                game_id: Some(id.into()),
                phase: "failed".into(),
                status: Some(status.into()),
                ..Default::default()
            })
        };
        assert!(s.apply_host_event(failed("steam:730", "Steam stopped the download.")));
        assert_eq!(
            s.game_answer("steam:730").unwrap().reason(),
            Some("Steam stopped the download.")
        );
        assert!(s.feedback.download_failed);

        assert!(s.apply_host_event(failed("epic:abc", "The install didn’t finish.")));
        assert_eq!(
            s.game_answer("epic:abc").unwrap().reason(),
            Some("The install didn’t finish.")
        );

        s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
            game_id: Some("steam:730".into()),
            phase: "downloading".into(),
            is_active: true,
            ..Default::default()
        }));
        assert!(s.game_answer("steam:730").is_none());
        assert!(s.feedback.download_failed);
        s.open_downloads();
        assert!(!s.feedback.download_failed);
    }

    #[test]
    fn speed_bytes_and_eta_formatting() {
        assert_eq!(format_speed(None), None);
        assert_eq!(format_speed(Some(0.0)), None);
        assert_eq!(format_speed(Some(-5.0)), None);
        assert_eq!(format_speed(Some(757_760.0)).as_deref(), Some("740 KB/s"));
        assert_eq!(
            format_speed(Some(19_293_798.4)).as_deref(),
            Some("18.4 MB/s")
        );
        assert_eq!(format_bytes_progress(0, 0), None);
        assert_eq!(
            format_bytes_progress(33_500_744_909, 52_291_227_648).as_deref(),
            Some("31.2 of 48.7 GB")
        );
        assert_eq!(format_eta(100, 100, 1000), None);
        assert_eq!(format_eta(0, 100, 0), None);
        assert_eq!(
            format_eta(33_500_744_909, 52_291_227_648, 44_669_338).as_deref(),
            Some("8 min left")
        );
    }

    #[test]
    fn downloads_drawer_docks_right_renders_sections_and_closes_on_click_away_and_escape() {
        let mut s = AppState::with_demo_games();
        s.downloads.open = true;
        s.install_progress = Some(InstallProgress {
            game_id: Some("steam:10".into()),
            phase: "downloading".into(),
            percent: 64.0,
            bytes_downloaded: 33_500_744_909,
            bytes_to_download: 52_291_227_648,
            bytes_per_second: 44_669_338,
            is_active: true,
            ..Default::default()
        });
        s.downloads.list = Some(DownloadsList {
            lines: vec![
                DownloadLine {
                    game_id: "steam:10".into(),
                    title: "Half-Life".into(),
                    store: "steam".into(),
                    state: "running".into(),
                    can_pause: true,
                    auto_update: true,
                    ..Default::default()
                },
                DownloadLine {
                    game_id: "epic:abc".into(),
                    title: "Alan Wake 2".into(),
                    store: "epic".into(),
                    state: "queued".into(),
                    can_pause: false,
                    auto_update: false,
                    ..Default::default()
                },
                DownloadLine {
                    game_id: "gog:99".into(),
                    title: "Witcher 3".into(),
                    store: "gog".into(),
                    state: "paused".into(),
                    can_pause: false,
                    auto_update: true,
                    ..Default::default()
                },
            ],
            paused_by_player: false,
            held: None,
        });
        s.downloads.finished = vec![FinishedDownload {
            game_id: "demo:rl".into(),
            title: "Rocket League".into(),
            completed_at_secs: -720.0,
        }];

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (drawer, _) = rt.presented("downloads-sheet").expect("downloads drawer");
        let (view_w, view_h) = rt.viewport();
        assert!(
            (drawer[0] - (view_w - DRAWER_W)).abs() <= 1.0
                && (drawer[1] - TOP_BAR_H).abs() <= 1.0
                && (drawer[2] - DRAWER_W).abs() <= 1.0
                && (drawer[3] - (view_h - TOP_BAR_H)).abs() <= 1.0,
            "drawer must anchor right under top bar: {drawer:?}"
        );
        assert!(rt.presented("dl-headline").is_some());
        assert!(rt.presented("dl-pause-all").is_some());
        assert!(rt.presented("dl-row-steam:10").is_some());
        assert!(rt.presented("dl-row-epic:abc").is_some());
        assert!(rt.presented("dl-row-gog:99").is_some());
        assert!(rt.presented("dl-done-demo:rl").is_some());
        assert!(rt.presented("dl-play-demo:rl").is_some());

        rt.pointer_down(100.0, 300.0);
        rt.pointer_up(100.0, 300.0);
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.downloads.open, "click-away must close drawer");

        rt.update(|st, _| st.downloads.open = true);
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        rt.update(|st, tx| assert!(st.dismiss_top_layer_tx(tx)));
        assert!(!rt.state.downloads.open, "Esc must close drawer");
    }

    #[test]
    fn downloads_loading_empty_and_stale_error_states_are_reachable() {
        let mut s = AppState::default();
        s.downloads.open = true;
        s.downloads.loading = true;
        s.downloads.list = None;

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("dl-loading").is_some());
        assert!(rt.presented("downloads-sheet").is_some());

        rt.update(|st, _| {
            st.downloads.loading = false;
            st.downloads.list = Some(DownloadsList::default());
            st.downloads.error = Some("That download action failed. Try again.".into());
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(
            rt.presented("dl-retry").is_some(),
            "retry must show even when a list exists"
        );
        assert!(rt.presented("dl-empty").is_some());
        assert!(rt.presented("dl-open-library").is_none());
        let tree = rt.accessibility_tree();
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| matches!(n.label(), Some("Pause all" | "Resume all"))),
            "Pause all / Resume all must be hidden when empty"
        );
        assert!(rt.presented("dl-pause-all").is_none());
        assert!(rt.presented("dl-resume-all").is_none());

        rt.update(|st, _| {
            st.downloads.list = Some(DownloadsList {
                paused_by_player: false,
                held: None,
                lines: vec![DownloadLine {
                    game_id: "steam:10".into(),
                    title: "Half-Life 2".into(),
                    store: "steam".into(),
                    state: "downloading".into(),
                    ..Default::default()
                }],
            });
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(rt.presented("dl-pause-all").is_some());
        assert!(rt.presented("dl-row-steam:10").is_some());
    }

    #[test]
    fn completed_progress_records_finished_entry_for_done_section() {
        let mut s = AppState::with_demo_games();
        let gid = s.games[0].id.clone();
        let title = s.games[0].title.clone();
        s.apply_host_event(HostEvent::InstallProgress(InstallProgress {
            game_id: Some(gid.clone()),
            phase: "completed".into(),
            percent: 100.0,
            is_active: false,
            ..Default::default()
        }));
        assert_eq!(s.downloads.finished.len(), 1);
        assert_eq!(s.downloads.finished[0].game_id, gid);
        assert_eq!(s.downloads.finished[0].title, title);
    }

    #[test]
    fn downloads_drawer_scrim_starts_below_top_bar_and_keeps_window_buttons_lit_and_usable() {
        let mut s = AppState::with_demo_games();
        s.downloads.open = true;
        s.downloads.list = Some(DownloadsList::default());

        assert!(
            !crate::shell::modal_scrim_active(&s),
            "drawer scrim must not mark the top bar dimmed"
        );
        assert_eq!(
            crate::shell::window_caption_color(&s),
            FG,
            "window buttons caption color must stay fully lit while drawer is open"
        );

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (host, _) = rt
            .presented("downloads-sheet-host")
            .expect("downloads scrim host");
        let (win_cap, _) = rt
            .presented("titlebar-window")
            .expect("window buttons capsule");
        assert!(
            host[1] >= TOP_BAR_H - 0.5 && win_cap[1] + win_cap[3] <= host[1] + 0.5,
            "scrim must not overlap the top bar or window capsule: host={host:?} win_cap={win_cap:?}"
        );

        let (mx, my) = rt.find("win-max").expect("maximize button");
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(2.0 / 60.0);
        assert!(
            rt.state.chrome.window_maximized,
            "window buttons must remain usable while downloads drawer is open"
        );

        rt.update(|st, _| st.downloads.open = true);
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        rt.frame(4.0 / 60.0);
        let (dx, dy) = rt.find("top-downloads-btn").expect("downloads bar button");
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(5.0 / 60.0);
        assert!(
            !rt.state.downloads.open,
            "top-bar downloads button must toggle drawer closed"
        );
    }

    #[test]
    fn speed_sparkline_ring_buffer_is_bounded_and_renders_with_zero_idle_frames() {
        let mut s = AppState::with_demo_games();
        s.downloads.open = true;
        s.downloads.list = Some(DownloadsList {
            lines: vec![DownloadLine {
                game_id: "steam:10".into(),
                title: "Half-Life".into(),
                store: "steam".into(),
                state: "running".into(),
                can_pause: true,
                auto_update: true,
                ..Default::default()
            }],
            paused_by_player: false,
            held: None,
        });
        for i in 1..=120u64 {
            let p = InstallProgress {
                game_id: Some("steam:10".into()),
                phase: "downloading".into(),
                percent: (i % 100) as f64,
                bytes_downloaded: i * (10 << 20),
                bytes_to_download: 2 << 30,
                bytes_per_second: (20 + (i % 40)) << 20,
                is_active: true,
                ..Default::default()
            };
            s.install_progress = Some(p.clone());
            s.downloads.record_speed_sample(&p);
        }
        assert_eq!(s.downloads.speed_history.len(), MAX_SPEED_SAMPLES);

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (spark, _) = rt.presented("dl-sparkline").expect("throughput sparkline");
        assert!((spark[3] - SPARKLINE_H).abs() <= 0.5, "{spark:?}");
        assert!(
            !rt.frame(2.0 / 60.0),
            "sparkline must have zero idle frames at rest"
        );
    }

    #[test]
    fn downloads_queue_drag_reorder_moves_item_and_clears_state() {
        let mut s = AppState::with_demo_games();
        s.downloads.list = Some(DownloadsList {
            lines: vec![
                DownloadLine {
                    game_id: "steam:1".into(),
                    title: "Running".into(),
                    store: "steam".into(),
                    state: "running".into(),
                    ..Default::default()
                },
                DownloadLine {
                    game_id: "epic:a".into(),
                    title: "First".into(),
                    store: "epic".into(),
                    state: "queued".into(),
                    ..Default::default()
                },
                DownloadLine {
                    game_id: "gog:b".into(),
                    title: "Second".into(),
                    store: "gog".into(),
                    state: "queued".into(),
                    ..Default::default()
                },
                DownloadLine {
                    game_id: "xbox:c".into(),
                    title: "Third".into(),
                    store: "xbox".into(),
                    state: "queued".into(),
                    ..Default::default()
                },
            ],
            paused_by_player: false,
            held: None,
        });
        s.downloads.queue_reorder.start(0);
        s.downloads
            .queue_reorder
            .hover_item(2, ROW_H * 0.8, ROW_H, false);
        s.finish_downloads_queue_drag();
        let queued: Vec<&str> = s
            .downloads
            .list
            .as_ref()
            .unwrap()
            .lines
            .iter()
            .filter(|l| l.state == "queued")
            .map(|l| l.game_id.as_str())
            .collect();
        assert_eq!(queued, vec!["gog:b", "xbox:c", "epic:a"]);
        assert_eq!(s.downloads.queue_reorder.dragging(), None);
        assert_eq!(s.downloads.busy_key.as_deref(), Some("epic:a"));
    }

    #[test]
    fn v7_downloads_drawer_exposes_close_button_and_clear_finished() {
        let mut s = AppState::with_demo_games();
        s.downloads.open = true;
        s.downloads.list = Some(DownloadsList::default());
        s.downloads.finished = vec![FinishedDownload {
            game_id: "steam:1".into(),
            title: "Hades II".into(),
            completed_at_secs: 0.0,
        }];
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        let (clear_x, clear_y) = rt.find("dl-clear-done").expect("dl-clear-done button");
        rt.pointer_down(clear_x, clear_y);
        rt.pointer_up(clear_x, clear_y);
        rt.frame(0.05);
        assert!(rt.state.downloads.finished.is_empty());

        let (close_x, close_y) = rt.find("dl-close").expect("dl-close button");
        rt.pointer_down(close_x, close_y);
        rt.pointer_up(close_x, close_y);
        rt.frame(0.05);
        assert!(!rt.state.downloads.open);
    }

    #[cfg(windows)]
    mod downloads_host {
        use super::*;
        use crate::state::HostTestUpdates;
        use exo_rpc::{RpcClient, WirePreference};
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
            PeekNamedPipe,
        };

        pub struct DownloadsHost {
            pub client: Arc<RpcClient>,
            pub updates: HostTestUpdates,
            list: Arc<Mutex<Value>>,
        }

        impl DownloadsHost {
            pub fn start(list: Value, progress: Value) -> Self {
                static NEXT: AtomicUsize = AtomicUsize::new(0);
                let name = format!(
                    "exo-downloads-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                );
                let wide: Vec<u16> = OsStr::new(&format!(r"\\.\pipe\{name}"))
                    .encode_wide()
                    .chain(Some(0))
                    .collect();
                let handle = unsafe {
                    CreateNamedPipeW(
                        wide.as_ptr(),
                        PIPE_ACCESS_DUPLEX,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                        1,
                        64 * 1024,
                        64 * 1024,
                        0,
                        std::ptr::null(),
                    )
                };
                assert_ne!(handle, INVALID_HANDLE_VALUE);
                let address = handle as usize;
                let list = Arc::new(Mutex::new(list));
                let progress = Arc::new(Mutex::new(progress));
                let list_reply = Arc::clone(&list);
                let progress_reply = Arc::clone(&progress);
                let (tx, rx) = std::sync::mpsc::channel::<String>();
                std::thread::spawn(move || {
                    let pipe = address as HANDLE;
                    unsafe {
                        ConnectNamedPipe(pipe, std::ptr::null_mut());
                    }
                    let mut pending: Vec<u8> = Vec::new();
                    let mut chunk = [0u8; 8192];
                    loop {
                        while let Ok(body) = rx.try_recv() {
                            let mut written = 0u32;
                            let ok = unsafe {
                                WriteFile(
                                    pipe,
                                    body.as_ptr(),
                                    body.len() as u32,
                                    &mut written,
                                    std::ptr::null_mut(),
                                )
                            };
                            if ok == 0 {
                                unsafe {
                                    CloseHandle(pipe);
                                }
                                return;
                            }
                        }
                        let mut avail = 0u32;
                        let peek = unsafe {
                            PeekNamedPipe(
                                pipe,
                                std::ptr::null_mut(),
                                0,
                                std::ptr::null_mut(),
                                &mut avail,
                                std::ptr::null_mut(),
                            )
                        };
                        if peek == 0 {
                            break;
                        }
                        if avail == 0 {
                            std::thread::sleep(Duration::from_millis(2));
                            continue;
                        }
                        let to_read = (avail as usize).min(chunk.len()) as u32;
                        let mut read = 0u32;
                        let ok = unsafe {
                            ReadFile(
                                pipe,
                                chunk.as_mut_ptr(),
                                to_read,
                                &mut read,
                                std::ptr::null_mut(),
                            )
                        };
                        if ok == 0 || read == 0 {
                            break;
                        }
                        pending.extend_from_slice(&chunk[..read as usize]);
                        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
                            let line: Vec<u8> = pending.drain(..=end).collect();
                            let Ok(request) = serde_json::from_slice::<Value>(&line) else {
                                continue;
                            };
                            let id = request["id"].as_str().unwrap_or("0").to_string();
                            let method = request["method"].as_str().unwrap_or_default().to_string();
                            let result = match method.as_str() {
                                "downloads.list" => list_reply.lock().unwrap().clone(),
                                "game.progress" => progress_reply.lock().unwrap().clone(),
                                _ => Value::Null,
                            };
                            let body = format!(
                                "{}\n",
                                json!({"version": 1, "id": id, "ok": true, "result": result})
                            );
                            if tx.send(body).is_err() {
                                return;
                            }
                        }
                    }
                    unsafe {
                        CloseHandle(pipe);
                    }
                });
                let client = RpcClient::connect_with_preference(
                    &name,
                    Duration::from_secs(3),
                    WirePreference::Json,
                    |_| {},
                )
                .expect("connect to fake downloads host");
                Self {
                    client,
                    updates: Arc::new(Mutex::new(Vec::new())),
                    list,
                }
            }

            pub fn set_list(&self, value: Value) {
                *self.list.lock().unwrap() = value;
            }

            pub fn drain(&self, rt: &mut rune::Runtime<AppState>) {
                // Under a loaded parallel run the fake host can answer late: keep
                // waiting until the first reply lands, then stop once it goes quiet.
                let deadline = Instant::now() + Duration::from_secs(10);
                let mut idle = 0;
                let mut seen_any = false;
                while Instant::now() < deadline {
                    let applied = {
                        let mut queue = self.updates.lock().unwrap();
                        let pending: Vec<_> = queue.drain(..).collect();
                        let count = pending.len();
                        for update in pending {
                            update(&mut rt.state);
                        }
                        count
                    };
                    if applied == 0 {
                        idle += 1;
                        if idle > 80 && (seen_any || idle > 600) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    } else {
                        idle = 0;
                        seen_any = true;
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    fn epic_progress() -> Value {
        json!({
            "gameId": "epic:007-on-epic",
            "phase": "downloading",
            "percent": 42.0,
            "bytesDownloaded": 420_000_000u64,
            "bytesToDownload": 1_000_000_000u64,
            "bytesPerSecond": 10_000_000u64,
            "status": "Downloading.",
            "canCancel": true,
            "isActive": true,
        })
    }

    #[cfg(windows)]
    fn open_downloads_on_live_host(
        list: Value,
        progress: Value,
    ) -> (downloads_host::DownloadsHost, rune::Runtime<AppState>) {
        let host = downloads_host::DownloadsHost::start(list, progress);
        let mut s = AppState::with_demo_games();
        queued_transfer(&mut s, "epic:007-on-epic");
        s.status = HostStatus::Connected;
        s.rpc = Some(host.client.clone());
        s.test_host_updates = Some(host.updates.clone());
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        open_downloads_by_button(&mut rt);
        rt.frame(0.2);
        rt.settle_all();
        host.drain(&mut rt);
        rt.frame(0.4);
        rt.settle_all();
        (host, rt)
    }

    #[cfg(windows)]
    #[test]
    fn a_byte_only_steam_change_reaches_the_open_drawer_beside_an_exo_job() {
        let (host, mut rt) = open_downloads_on_live_host(
            serde_json::from_str(EXO_JOB_LIST).expect("host reply"),
            epic_progress(),
        );

        let steam_before = row_text(&rt, "dl-row-steam:3768760");
        assert!(
            steam_before.contains("9.9 of 53.7 GB"),
            "open={} lines={:?} text={}",
            rt.state.downloads.open,
            rt.state.downloads.list.as_ref().map(|l| l.lines.len()),
            text_of(&rt)
        );
        let epic_before = row_text(&rt, "dl-row-epic:007-on-epic");
        assert!(epic_before.contains("42%"), "{epic_before}");

        host.set_list(serde_json::from_str(EXO_JOB_STAGED_LIST).expect("staged host reply"));
        rt.update(|st, _| {
            st.apply_host_event(HostEvent::InstallQueue(InstallQueueEvent::default()));
        });
        rt.frame(0.6);
        rt.settle_all();
        host.drain(&mut rt);
        rt.frame(0.8);
        rt.settle_all();

        let steam_after = row_text(&rt, "dl-row-steam:3768760");
        assert!(steam_after.contains("27.9 of 53.7 GB"), "{steam_after}");
        assert!(steam_after.contains("Installing"), "{steam_after}");
        let epic_after = row_text(&rt, "dl-row-epic:007-on-epic");
        assert!(epic_after.contains("42%"), "{epic_after}");
        assert_eq!(epic_after, epic_before);
    }

    #[cfg(windows)]
    #[test]
    fn live_steam_progress_beats_the_stale_row_and_keeps_its_eta() {
        let (_host, mut rt) = open_downloads_on_live_host(
            serde_json::from_str(EXO_JOB_LIST).expect("host reply"),
            Value::Null,
        );
        let before = row_text(&rt, "dl-row-steam:3768760");
        assert!(before.contains("9.9 of 53.7 GB"), "{before}");

        rt.update(|st, _| {
            st.apply_host_event(HostEvent::InstallProgress(InstallProgress {
                game_id: Some("steam:3768760".into()),
                phase: "downloading".into(),
                percent: 52.04,
                bytes_downloaded: 30_000_000_000,
                bytes_to_download: 57_645_409_520,
                bytes_per_second: 44_669_338,
                is_active: true,
                can_cancel: false,
                status: Some("Downloading.".into()),
                ..Default::default()
            }));
        });
        rt.frame(0.6);
        rt.settle_all();

        let after = row_text(&rt, "dl-row-steam:3768760");
        assert!(after.contains("27.9 of 53.7 GB"), "{after}");
        assert!(after.contains("11 min left"), "speed and ETA kept: {after}");
    }
}
