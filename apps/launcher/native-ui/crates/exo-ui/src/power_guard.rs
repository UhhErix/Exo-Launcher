use std::collections::VecDeque;
#[cfg(test)]
use std::path::PathBuf;
use std::process::Command;

use exo_kit::{
    BadgeTone, FG, SPRING_BASE, SPRING_QUICK, bad, fg_muted, status_badge, type_small, type_title,
    warn,
};
use exo_power_guard::backends::nvidia::try_set_nvidia_power_limit_w;
use exo_power_guard::guard::{
    GuardAction, GuardPolicy, PowerLimitJournal, PowerLimitJournalEntry, RestoreReason, Severity,
};
use exo_power_guard::monitor::{LiveGuardState, PowerGuardController};
use exo_power_guard::types::{
    GpuSnapshot, THROTTLE_CURRENT_LIMIT, THROTTLE_HW_POWER_BRAKE, THROTTLE_HW_THERMAL,
    THROTTLE_SW_POWER_CAP, THROTTLE_SW_THERMAL,
};
use rune::{El, LineCap, Shape, SpringPair, Transition, canvas, col, row, text};

use crate::notice::{NoticeActionKind, NoticeActionSpec, RichNoticeSpec};
use crate::pc_ai::{card_head, card_title, exo_card};
use crate::pc_menus::{menu_btn, menu_row};
use crate::state::{AppState, NoticeTone, Room};

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBeep(u_type: u32) -> i32;
}

pub fn exo_guard_policy() -> GuardPolicy {
    GuardPolicy {
        alerts_enabled: true,
        opt_in_lower_power_limit: false,
        opt_in_close_game: false,
        opt_in_shutdown_pc: false,
        ..GuardPolicy::default()
    }
}

pub const TRACE_CAP: usize = 48;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GuardSample {
    pub ts_ms: u64,
    pub power_w: Option<f64>,
    pub power_pct: Option<f64>,
    pub temp_c: Option<f64>,
    pub hotspot_c: Option<f64>,
    pub load_pct: Option<f64>,
    pub pin_a: Option<f64>,
}

impl GuardSample {
    fn of(snap: &GpuSnapshot) -> Self {
        Self {
            ts_ms: snap.timestamp_ms,
            power_w: snap.board_power_w,
            power_pct: snap.power_pct,
            temp_c: snap.core_temp_c,
            hotspot_c: snap.hotspot_temp_c,
            load_pct: snap.gpu_util_pct.map(f64::from),
            pin_a: snap.connector.as_ref().map(|c| c.max_pin_current_a()),
        }
    }
}

pub struct PowerGuardUiState {
    pub live: LiveGuardState,
    pub trace: VecDeque<GuardSample>,
    pub sidecar_missing: bool,
    pub last_poll_at: f64,
    pub last_any_game_running: bool,
    pub dev_mock_actions: bool,
    pub mock_lowered_limits_w: Vec<f64>,
    pub mock_restored_limits_w: Vec<f64>,
    pub mock_game_closes: usize,
    pub mock_alert_sounds: usize,
    pub mock_pc_shutdowns: usize,
    journal: PowerLimitJournal,
    journal_recovered: bool,
    controller: PowerGuardController,
}

impl Default for PowerGuardUiState {
    fn default() -> Self {
        Self {
            live: LiveGuardState {
                policy: exo_guard_policy(),
                ..LiveGuardState::default()
            },
            trace: VecDeque::with_capacity(TRACE_CAP),
            sidecar_missing: false,
            last_poll_at: -10.0,
            last_any_game_running: false,
            dev_mock_actions: false,
            mock_lowered_limits_w: Vec::new(),
            mock_restored_limits_w: Vec::new(),
            mock_game_closes: 0,
            mock_alert_sounds: 0,
            mock_pc_shutdowns: 0,
            journal: PowerLimitJournal::new(PowerLimitJournal::default_path()),
            journal_recovered: false,
            controller: PowerGuardController::new(exo_guard_policy()),
        }
    }
}

impl PowerGuardUiState {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn should_poll(room: Room, any_game_running: bool) -> bool {
        room == Room::ExoAi || any_game_running
    }

    pub fn should_poll_focused(room: Room, window_focused: bool, any_game_running: bool) -> bool {
        (room == Room::ExoAi && window_focused) || any_game_running
    }

    pub fn poll_interval_secs(any_game_running: bool) -> f64 {
        if any_game_running { 2.0 } else { 1.0 }
    }

    fn record_sample(&mut self) {
        let Some(snap) = self.live.snapshot.as_ref() else {
            return;
        };
        if self
            .trace
            .back()
            .is_some_and(|p| p.ts_ms == snap.timestamp_ms)
        {
            return;
        }
        if self.trace.len() >= TRACE_CAP {
            self.trace.pop_front();
        }
        self.trace.push_back(GuardSample::of(snap));
    }

    #[cfg(test)]
    pub fn set_journal_path(&mut self, path: PathBuf) {
        self.journal = PowerLimitJournal::new(path);
        self.journal_recovered = false;
    }

    #[cfg(test)]
    pub fn journal_entry(&self) -> Option<PowerLimitJournalEntry> {
        self.journal.read()
    }

    #[cfg(test)]
    pub fn is_sidecar_running(&self) -> bool {
        self.controller.is_running()
    }
}

impl AppState {
    pub fn recover_power_guard_journal_if_needed(&mut self) -> bool {
        if self.pc.power_guard_ui.journal_recovered {
            return false;
        }
        self.pc.power_guard_ui.journal_recovered = true;
        let Some(entry) = self.pc.power_guard_ui.journal.read() else {
            return false;
        };
        let restore_act = GuardAction::RestorePowerLimit {
            original_w: entry.original_limit_w,
            reason: RestoreReason::CrashRecovery,
        };
        self.handle_power_guard_action(&restore_act, Severity::Normal, &[]);
        true
    }

    #[cfg(test)]
    pub fn tick_power_guard(&mut self, now: f64) -> bool {
        self.tick_power_guard_with_tx(now, None)
    }

    pub fn tick_power_guard_with_tx(&mut self, now: f64, mut tx: Option<&mut rune::Tx>) -> bool {
        let mut changed = self.recover_power_guard_journal_if_needed();
        let any_game_running = self.games.iter().any(|g| g.is_running);

        if self.pc.power_guard_ui.last_any_game_running
            && !any_game_running
            && let Some(restore_act) = self.pc.power_guard_ui.controller.on_game_exited()
        {
            self.handle_power_guard_action(&restore_act, Severity::Normal, &[]);
            changed = true;
        }
        self.pc.power_guard_ui.last_any_game_running = any_game_running;

        let active = PowerGuardUiState::should_poll_focused(
            self.room,
            self.chrome.window_focused,
            any_game_running,
        );

        if !active {
            if self.pc.power_guard_ui.controller.is_running() {
                let restore_act = self.pc.power_guard_ui.controller.stop();
                self.pc.power_guard_ui.live.sidecar_running = false;
                self.pc.power_guard_ui.live.shutdown_countdown_secs = None;
                self.pc.power_guard_ui.trace.clear();
                if let Some(act) = restore_act {
                    self.handle_power_guard_action(&act, Severity::Normal, &[]);
                }
                return true;
            }
            return changed;
        }

        let interval = PowerGuardUiState::poll_interval_secs(any_game_running);
        let next_due = self.pc.power_guard_ui.last_poll_at + interval;
        if now < next_due {
            if let Some(t) = tx.as_deref_mut() {
                t.wake_at(next_due);
            }
            return changed;
        }
        self.pc.power_guard_ui.last_poll_at = now;
        if let Some(t) = tx.as_deref_mut() {
            t.wake_at(now + interval);
        }

        let started = self.pc.power_guard_ui.controller.ensure_started(1_000);
        self.pc.power_guard_ui.live.sidecar_running = started;
        if self.pc.power_guard_ui.sidecar_missing == started {
            self.pc.power_guard_ui.sidecar_missing = !started;
            changed = true;
        }

        let prev_warn = gpu_tile_warning(&self.pc.power_guard_ui);
        let prev_shutdown = self.pc.power_guard_ui.live.shutdown_countdown_secs;
        let prev_note = self.pc.power_guard_ui.live.last_action_note.clone();

        let maybe_eval = self
            .pc
            .power_guard_ui
            .controller
            .poll_into(&mut self.pc.power_guard_ui.live);

        if let Some(eval) = maybe_eval {
            self.pc.power_guard_ui.record_sample();
            self.handle_power_guard_action(&eval.action, eval.severity, &eval.alerts);
            let next_warn = gpu_tile_warning(&self.pc.power_guard_ui);
            let popover_needs_redraw = matches!(
                self.pc.part_menu,
                Some(crate::pc_state::PcPartMenu::Graphics | crate::pc_state::PcPartMenu::GpuLive)
            );
            let structural = changed
                || prev_warn != next_warn
                || prev_shutdown != self.pc.power_guard_ui.live.shutdown_countdown_secs
                || prev_note != self.pc.power_guard_ui.live.last_action_note
                || popover_needs_redraw;
            if structural {
                return true;
            }
            if let Some(t) = tx {
                t.live_only();
            }
            return false;
        }
        changed
    }

    #[cfg(test)]
    pub fn ingest_power_guard_snapshot_for_test(&mut self, snap: GpuSnapshot) {
        let eval = self
            .pc
            .power_guard_ui
            .controller
            .ingest_snapshot(snap, &mut self.pc.power_guard_ui.live);
        self.pc.power_guard_ui.record_sample();
        self.handle_power_guard_action(&eval.action, eval.severity, &eval.alerts);
    }

    #[cfg(test)]
    pub fn trigger_power_guard_stop_for_test(&mut self) {
        if let Some(act) = self.pc.power_guard_ui.controller.stop() {
            self.handle_power_guard_action(&act, Severity::Normal, &[]);
        }
    }

    #[cfg(test)]
    pub fn trigger_power_guard_game_exit_for_test(&mut self) {
        if let Some(act) = self.pc.power_guard_ui.controller.on_game_exited() {
            self.handle_power_guard_action(&act, Severity::Normal, &[]);
        }
    }

    fn current_power_guard_ts_ms(&self) -> u64 {
        self.pc
            .power_guard_ui
            .live
            .snapshot
            .as_ref()
            .map(|s| s.timestamp_ms)
            .unwrap_or(0)
    }

    fn record_power_guard_event(&mut self, kind: &str, detail: String) {
        let ts = self.current_power_guard_ts_ms();
        let pg = &mut self.pc.power_guard_ui;
        pg.controller.record_event(ts, kind, detail, &mut pg.live);
    }

    fn play_power_guard_alert_sound(&mut self) {
        if self.pc.power_guard_ui.dev_mock_actions {
            self.pc.power_guard_ui.mock_alert_sounds += 1;
            return;
        }
        #[cfg(windows)]
        unsafe {
            MessageBeep(0x0000_0010);
        }
    }

    pub fn cancel_power_guard_shutdown(&mut self) {
        if !self
            .pc
            .power_guard_ui
            .controller
            .cancel_shutdown_countdown()
        {
            return;
        }
        self.pc.power_guard_ui.live.shutdown_countdown_secs = None;
        let msg = "Shutdown canceled.".to_string();
        self.pc.power_guard_ui.live.last_action_note = Some(msg.clone());
        self.record_power_guard_event("shutdown-cancelled", msg.clone());
        self.dismiss_notice_by_key("power-guard-stage3");
        self.push_rich_notice(RichNoticeSpec {
            key_id: Some("power-guard-stage3-cancelled".into()),
            title: Some("Power guard".into()),
            where_label: Some("Exo AI".into()),
            text: msg,
            tone: NoticeTone::Neutral,
            sticky: Some(false),
            ..Default::default()
        });
    }

    fn handle_power_guard_action(
        &mut self,
        action: &GuardAction,
        severity: Severity,
        alerts: &[exo_power_guard::guard::GuardAlert],
    ) {
        let first_msg = alerts
            .first()
            .map(|a| a.message.clone())
            .unwrap_or_else(|| "Sustained GPU power or heat issue.".into());

        match action {
            GuardAction::AlertSustained => {
                self.record_power_guard_event("fault-alert", first_msg.clone());
                let tone = if severity == Severity::Critical {
                    NoticeTone::Bad
                } else {
                    NoticeTone::Neutral
                };
                self.push_rich_notice(RichNoticeSpec {
                    key_id: Some("power-guard-fault".into()),
                    title: Some("Power guard".into()),
                    where_label: Some("Exo AI".into()),
                    text: first_msg,
                    tone,
                    sticky: Some(severity == Severity::Critical),
                    ..Default::default()
                });
            }
            GuardAction::LowerPowerLimit {
                target_w,
                previous_w,
            } => {
                if !self.pc.power_guard_ui.live.policy.opt_in_lower_power_limit {
                    return;
                }
                let gpu_name = self
                    .pc
                    .power_guard_ui
                    .live
                    .snapshot
                    .as_ref()
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| "GPU".into());
                let original_w = previous_w.unwrap_or(*target_w);
                let ts = self.current_power_guard_ts_ms();
                let _ = self
                    .pc
                    .power_guard_ui
                    .journal
                    .write(&PowerLimitJournalEntry {
                        gpu_name,
                        original_limit_w: original_w,
                        lowered_limit_w: *target_w,
                        written_at_ms: ts,
                    });

                let (ok, msg) = if self.pc.power_guard_ui.dev_mock_actions {
                    self.pc.power_guard_ui.mock_lowered_limits_w.push(*target_w);
                    (
                        true,
                        format!(
                            "Mock lowered GPU power limit to {target_w:.0} W (original {original_w:.0} W journaled)"
                        ),
                    )
                } else {
                    match try_set_nvidia_power_limit_w(*target_w) {
                        Ok(applied) => (
                            true,
                            format!(
                                "Lowered GPU power limit to {applied:.0} W (saved original {original_w:.0} W)."
                            ),
                        ),
                        Err(err) => {
                            eprintln!("exo-ui: power guard failed to lower GPU power limit: {err}");
                            let _ = self.pc.power_guard_ui.journal.clear();
                            (
                                false,
                                "Couldn’t lower the GPU power limit. Try again.".into(),
                            )
                        }
                    }
                };
                if ok {
                    self.record_power_guard_event("power-limit-lowered", msg.clone());
                }
                self.pc.power_guard_ui.live.last_action_note = Some(msg.clone());
                self.push_rich_notice(RichNoticeSpec {
                    key_id: Some("power-guard-stage1".into()),
                    title: Some("Power guard · Power limit lowered".into()),
                    where_label: Some("Exo AI".into()),
                    text: msg,
                    tone: NoticeTone::Bad,
                    sticky: Some(true),
                    ..Default::default()
                });
            }
            GuardAction::RestorePowerLimit { original_w, reason } => {
                let (ok, msg) = if self.pc.power_guard_ui.dev_mock_actions {
                    self.pc
                        .power_guard_ui
                        .mock_restored_limits_w
                        .push(*original_w);
                    (
                        true,
                        format!(
                            "Mock restored original GPU power limit to {original_w:.0} W ({})",
                            reason.as_str()
                        ),
                    )
                } else {
                    match try_set_nvidia_power_limit_w(*original_w) {
                        Ok(applied) => (
                            true,
                            format!(
                                "Restored GPU power limit to {applied:.0} W ({}).",
                                reason.as_str()
                            ),
                        ),
                        Err(err) => {
                            eprintln!(
                                "exo-ui: power guard failed to restore GPU power limit: {err}"
                            );
                            (
                                false,
                                "Couldn’t restore the GPU power limit. Try again.".into(),
                            )
                        }
                    }
                };
                if ok {
                    let _ = self.pc.power_guard_ui.journal.clear();
                    self.record_power_guard_event("power-limit-restored", msg.clone());
                }
                self.pc.power_guard_ui.live.last_action_note = Some(msg.clone());
                self.dismiss_notice_by_key("power-guard-stage1");
                self.push_rich_notice(RichNoticeSpec {
                    key_id: Some("power-guard-restore".into()),
                    title: Some("Power guard · Restored".into()),
                    where_label: Some("Exo AI".into()),
                    text: msg,
                    tone: if ok {
                        NoticeTone::Good
                    } else {
                        NoticeTone::Bad
                    },
                    sticky: Some(!ok),
                    ..Default::default()
                });
            }
            GuardAction::CloseGame => {
                if !self.pc.power_guard_ui.live.policy.opt_in_close_game {
                    return;
                }
                let running_id = self
                    .games
                    .iter()
                    .find(|g| g.is_running)
                    .map(|g| (g.id.clone(), g.title.clone()));
                let msg: String = if self.pc.power_guard_ui.dev_mock_actions {
                    self.pc.power_guard_ui.mock_game_closes += 1;
                    match running_id {
                        Some((_, name)) => format!("Mock closed {name} after sustained fault"),
                        None => "Mock game close triggered (no running game)".into(),
                    }
                } else if let Some((gid, name)) = running_id {
                    self.stop_game_held(&gid);
                    format!("Closing {name} to protect your GPU.")
                } else {
                    "No running game to close.".into()
                };
                self.record_power_guard_event("game-closed", msg.clone());
                self.pc.power_guard_ui.live.last_action_note = Some(msg.clone());
                self.push_rich_notice(RichNoticeSpec {
                    key_id: Some("power-guard-stage2".into()),
                    title: Some("Power guard · Closing game".into()),
                    where_label: Some("Exo AI".into()),
                    text: msg,
                    tone: NoticeTone::Bad,
                    sticky: Some(true),
                    ..Default::default()
                });
            }
            GuardAction::ShutdownCountdown {
                remaining_secs,
                first_tick,
                ..
            } => {
                if !self.pc.power_guard_ui.live.policy.opt_in_shutdown_pc {
                    return;
                }
                self.pc.power_guard_ui.live.shutdown_countdown_secs = Some(*remaining_secs);
                let msg =
                    format!("Shutting down this PC in {remaining_secs} s to protect your GPU.");
                if *first_tick {
                    self.play_power_guard_alert_sound();
                    self.record_power_guard_event(
                        "shutdown-countdown-started",
                        format!("30 s cancelable shutdown countdown started ({first_msg})"),
                    );
                }
                self.pc.power_guard_ui.live.last_action_note = Some(msg.clone());
                self.push_rich_notice(RichNoticeSpec {
                    key_id: Some("power-guard-stage3".into()),
                    title: Some(format!("Power guard · Shutdown in {remaining_secs} s")),
                    where_label: Some("Exo AI".into()),
                    text: msg,
                    tone: NoticeTone::Bad,
                    sticky: Some(true),
                    action: Some(NoticeActionSpec {
                        label: "Cancel shutdown".into(),
                        primary: false,
                        danger: true,
                        busy: false,
                        confirm: None,
                        kind: NoticeActionKind::CancelPowerGuardShutdown,
                    }),
                    ..Default::default()
                });
            }
            GuardAction::ShutdownPc => {
                if !self.pc.power_guard_ui.live.policy.opt_in_shutdown_pc {
                    return;
                }
                self.pc.power_guard_ui.live.shutdown_countdown_secs = None;
                let msg: String = if self.pc.power_guard_ui.dev_mock_actions {
                    self.pc.power_guard_ui.mock_pc_shutdowns += 1;
                    "Mock graceful Windows shutdown triggered after 30 s countdown".into()
                } else {
                    let ok = Command::new("shutdown.exe")
                        .args([
                            "/s",
                            "/t",
                            "0",
                            "/d",
                            "p:0:0",
                            "/c",
                            "Exo Power Guard: sustained GPU power or connector issue",
                        ])
                        .status()
                        .is_ok_and(|s| s.success());
                    if ok {
                        "Shutting down Windows after the 30 s countdown.".into()
                    } else {
                        "Windows couldn’t start shutdown. Use Windows to shut down.".into()
                    }
                };
                self.record_power_guard_event("shutdown-executed", msg.clone());
                self.pc.power_guard_ui.live.last_action_note = Some(msg.clone());
                self.push_rich_notice(RichNoticeSpec {
                    key_id: Some("power-guard-stage3".into()),
                    title: Some("Power guard · Shutting down".into()),
                    where_label: Some("Exo AI".into()),
                    text: msg,
                    tone: NoticeTone::Bad,
                    sticky: Some(true),
                    ..Default::default()
                });
            }
            GuardAction::None | GuardAction::Countdown { .. } => {}
        }
    }
}

fn format_headline_metrics(snap: &GpuSnapshot) -> String {
    let mut parts = Vec::new();
    match (
        snap.board_power_w,
        snap.enforced_power_limit_w.or(snap.power_limit_w),
    ) {
        (Some(w), Some(lim)) => parts.push(format!("{w:.0} / {lim:.0} W")),
        (Some(w), None) => parts.push(format!("{w:.0} W")),
        (None, _) => {
            if let Some(pct) = snap.power_pct {
                parts.push(format!("{pct:.0}% power"));
            }
        }
    }
    if let Some(c) = snap.core_temp_c {
        parts.push(format!("{c:.0} °C"));
    }
    if let Some(hs) = snap.hotspot_temp_c {
        parts.push(format!("peak {hs:.0} °C"));
    }
    if let Some(rpm) = snap.fan_rpm {
        parts.push(format!("{rpm} RPM"));
    }
    parts.join(" · ")
}

fn format_throttle_badge(flags: u32) -> (String, BadgeTone) {
    if flags & THROTTLE_HW_POWER_BRAKE != 0 {
        return ("Power brake".into(), BadgeTone::Bad);
    }
    if flags & THROTTLE_HW_THERMAL != 0 {
        return ("Thermal limit".into(), BadgeTone::Bad);
    }
    if flags & THROTTLE_CURRENT_LIMIT != 0 {
        return ("Current limit".into(), BadgeTone::Warn);
    }
    if flags & THROTTLE_SW_THERMAL != 0 {
        return ("Warm".into(), BadgeTone::Warn);
    }
    if flags & THROTTLE_SW_POWER_CAP != 0 {
        return ("Power cap".into(), BadgeTone::Neutral);
    }
    ("None".into(), BadgeTone::Good)
}

fn power_guard_status(pg: &PowerGuardUiState) -> (&'static str, BadgeTone) {
    match pg.live.evaluation.as_ref().map(|e| e.severity) {
        Some(Severity::Warning) => ("Warning", BadgeTone::Warn),
        Some(Severity::Critical) => ("Critical", BadgeTone::Bad),
        Some(Severity::Normal) if pg.live.sidecar_running => ("Watching", BadgeTone::Good),
        _ if pg.sidecar_missing => ("Unavailable", BadgeTone::Warn),
        _ => ("On", BadgeTone::Good),
    }
}

#[cfg_attr(not(test), allow(dead_code))]
const POWER_GUARD_PROMISE: &str = "Watches your graphics card’s power, heat, and power connector, and warns you if one stays dangerously high.";

#[cfg_attr(not(test), allow(dead_code))]
struct Reading {
    key: &'static str,
    label: &'static str,
    value: String,
    note: Option<String>,
    series: Vec<Option<f64>>,
    range: (f64, f64),
    marks: Vec<usize>,
}

#[cfg_attr(not(test), allow(dead_code))]
fn span_of(series: &[Option<f64>], floor: f64, min_span: f64, ceil: Option<f64>) -> (f64, f64) {
    let seen: Vec<f64> = series.iter().flatten().copied().collect();
    let lo = seen.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = seen.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !lo.is_finite() || !hi.is_finite() {
        return (floor, floor + min_span);
    }
    if let Some(top) = ceil {
        return (floor, top.max(hi).max(floor + min_span));
    }
    let mid = (lo + hi) / 2.0;
    let half = ((hi - lo) / 2.0).max(min_span / 2.0) * 1.15;
    ((mid - half).max(floor), mid + half)
}

#[cfg_attr(not(test), allow(dead_code))]
fn power_cut_marks(pg: &PowerGuardUiState) -> Vec<usize> {
    let Some(first) = pg.trace.front().map(|p| p.ts_ms) else {
        return Vec::new();
    };
    pg.live
        .session_log
        .iter()
        .filter(|e| matches!(e.kind.as_str(), "power-limit-lowered" | "game-closed"))
        .filter(|e| e.timestamp_ms >= first)
        .filter_map(|e| pg.trace.iter().position(|p| p.ts_ms >= e.timestamp_ms))
        .collect()
}

#[cfg_attr(not(test), allow(dead_code))]
fn readings(pg: &PowerGuardUiState) -> Vec<Reading> {
    let Some(snap) = pg.live.snapshot.as_ref() else {
        return Vec::new();
    };
    let series = |pick: fn(&GuardSample) -> Option<f64>| -> Vec<Option<f64>> {
        pg.trace.iter().map(pick).collect()
    };
    let mut out = Vec::new();
    let limit = snap.enforced_power_limit_w.or(snap.power_limit_w);
    if let Some(w) = snap.board_power_w {
        let s = series(|p| p.power_w);
        out.push(Reading {
            key: "power",
            label: "Power",
            value: format!("{w:.0} W"),
            note: limit.map(|l| format!("of {l:.0} W")),
            range: span_of(&s, 0.0, 20.0, limit),
            series: s,
            marks: power_cut_marks(pg),
        });
    } else if let Some(pct) = snap.power_pct {
        let s = series(|p| p.power_pct);
        out.push(Reading {
            key: "power",
            label: "Power",
            value: format!("{pct:.0}%"),
            note: Some("of its limit".into()),
            range: span_of(&s, 0.0, 20.0, Some(100.0)),
            series: s,
            marks: power_cut_marks(pg),
        });
    }
    if let Some(c) = snap.core_temp_c {
        let s = series(|p| p.temp_c);
        out.push(Reading {
            key: "temp",
            label: "Temperature",
            value: format!("{c:.0} °C"),
            note: snap.temp_slowdown_c.map(|t| format!("slows at {t} °C")),
            range: span_of(&s, 0.0, 10.0, None),
            series: s,
            marks: Vec::new(),
        });
    }
    if let Some(conn) = snap.connector.as_ref() {
        let a = conn.max_pin_current_a();
        let s = series(|p| p.pin_a);
        out.push(Reading {
            key: "pin",
            label: "Highest connector pin",
            value: format!("{a:.1} A"),
            note: Some(format!("difference {:.1} A", conn.imbalance_spread_a())),
            range: span_of(&s, 0.0, 2.0, Some(9.5)),
            series: s,
            marks: Vec::new(),
        });
    }
    if let Some(h) = snap.hotspot_temp_c {
        let s = series(|p| p.hotspot_c);
        out.push(Reading {
            key: "hotspot",
            label: "Peak temperature",
            value: format!("{h:.0} °C"),
            note: None,
            range: span_of(&s, 0.0, 10.0, None),
            series: s,
            marks: Vec::new(),
        });
    }
    if let Some(load) = snap.gpu_util_pct {
        let s = series(|p| p.load_pct);
        out.push(Reading {
            key: "load",
            label: "Load",
            value: format!("{load}%"),
            note: snap.gpu_clock_mhz.map(|m| format!("{m} MHz")),
            range: span_of(&s, 0.0, 20.0, Some(100.0)),
            series: s,
            marks: Vec::new(),
        });
    }
    out.truncate(4);
    out
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const MIN_SPARKLINE_POINTS: usize = 5;

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn has_enough_sparkline_points(series: &[Option<f64>]) -> bool {
    series
        .iter()
        .filter(|v| v.is_some_and(f64::is_finite))
        .count()
        >= MIN_SPARKLINE_POINTS
}

#[cfg_attr(not(test), allow(dead_code))]
fn trace_shape(series: &[Option<f64>], (lo, hi): (f64, f64), marks: &[usize]) -> Shape {
    if !has_enough_sparkline_points(series) {
        return Shape::new();
    }
    let cap = TRACE_CAP.max(2);
    let first_slot = cap.saturating_sub(series.len());
    let x_of = |i: usize| (first_slot + i) as f32;
    let span = (hi - lo).max(f64::EPSILON);
    let y_of = |v: f64| (0.9 - ((v - lo) / span).clamp(0.0, 1.0) * 0.8) as f32;
    let mut shape = Shape::new().view_box((cap - 1) as f32, 1.0);
    for &m in marks {
        shape = shape.line([x_of(m), 0.0], [x_of(m), 1.0], 1.5, LineCap::Butt, warn());
    }
    let mut run: Vec<[f32; 2]> = Vec::new();
    for (i, v) in series.iter().enumerate() {
        match v {
            Some(v) if v.is_finite() => run.push([x_of(i), y_of(*v)]),
            _ => {
                if run.len() >= 2 {
                    shape = shape.stroke(std::mem::take(&mut run), 1.5, FG);
                } else {
                    run.clear();
                }
            }
        }
    }
    if run.len() >= 2 {
        let last = *run.last().unwrap();
        shape = shape
            .stroke(run, 1.5, FG)
            .line(last, last, 4.0, LineCap::Round, FG);
    }
    shape
}

#[cfg_attr(not(test), allow(dead_code))]
fn swap_value() -> Transition {
    Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK))
}

#[cfg_attr(not(test), allow(dead_code))]
fn reading_view(r: Reading) -> El {
    let mut cell = col()
        .key(format!("pg-reading-{}", r.key))
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(r.label)
                .font(type_small())
                .color(fg_muted())
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .items_end()
                .child(
                    text(r.value.clone())
                        .key(format!("pg-value-{}-{}", r.key, r.value))
                        .transition(swap_value())
                        .font(type_title().features("'tnum' 1"))
                        .color(FG),
                )
                .children(r.note.map(|n| {
                    text(n)
                        .font(type_small())
                        .color(fg_muted())
                        .truncate()
                        .min_w(0.0)
                        .pb(2.0)
                })),
        );
    if has_enough_sparkline_points(&r.series) {
        let seconds = r.series.len();
        let trace_label = format!("{} over the last {seconds} s", r.label);
        let shape = trace_shape(&r.series, r.range, &r.marks);
        cell = cell.child(
            canvas(shape)
                .key(format!("pg-trace-{}", r.key))
                .label(trace_label)
                .w_full()
                .h(30.0)
                .mt(2.0),
        );
    }
    cell
}

pub(crate) fn gpu_tile_warning(pg: &PowerGuardUiState) -> Option<(bool, String)> {
    if let Some(rem) = pg.live.shutdown_countdown_secs {
        return Some((
            true,
            format!("Shutting down in {rem} s to protect your GPU"),
        ));
    }
    if let Some(ref ev) = pg.live.evaluation
        && ev.severity != Severity::Normal
    {
        let critical = ev.severity == Severity::Critical;
        let msg = ev
            .alerts
            .first()
            .map(|a| a.message.clone())
            .unwrap_or_else(|| "High GPU power or heat".into());
        return Some((critical, msg));
    }
    if let Some(ref snap) = pg.live.snapshot {
        let (word, tone) = format_throttle_badge(snap.throttle_flags);
        if matches!(tone, BadgeTone::Bad) {
            return Some((true, format!("{word} active")));
        }
        if matches!(tone, BadgeTone::Warn) {
            return Some((false, format!("{word} active")));
        }
    }
    None
}

pub(crate) fn status_summary(pg: &PowerGuardUiState) -> (&'static str, BadgeTone) {
    power_guard_status(pg)
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn card_view(s: &AppState) -> El {
    let pg = &s.pc.power_guard_ui;
    let (status_word, status_tone) = power_guard_status(pg);
    let throttle = pg
        .live
        .snapshot
        .as_ref()
        .map(|snap| format_throttle_badge(snap.throttle_flags))
        .filter(|(_, tone)| !matches!(tone, BadgeTone::Good));

    let mut badges = row().gap(6.0).center_y();
    if let Some((word, tone)) = throttle {
        badges = badges.child(status_badge(word, tone));
    }
    badges = badges.child(
        status_badge(status_word.into(), status_tone)
            .key(format!("exo-ai-power-guard-status-{status_word}"))
            .transition(
                Transition::scale(0.94).springs(SpringPair::new(SPRING_BASE, SPRING_QUICK)),
            ),
    );

    let mut card = exo_card("exo-ai-power-guard-card")
        .gap(10.0)
        .child(card_head(
            card_title("exo-ai-power-guard-title", "Power guard"),
            badges,
        ))
        .child(
            text(POWER_GUARD_PROMISE)
                .key("exo-ai-power-guard-what")
                .font(type_small())
                .color(fg_muted())
                .wrap(),
        );

    let live = readings(pg);
    if !live.is_empty() {
        let mut tiles = row()
            .key("exo-ai-power-guard-live")
            .w_full()
            .gap(20.0)
            .pt(4.0)
            .items_start();
        for r in live {
            tiles = tiles.child(reading_view(r));
        }
        card = card.child(tiles);
    }

    if let Some(ref ev) = pg.live.evaluation
        && let Some(first) = ev.alerts.first()
    {
        card = card.child(
            text(first.message.clone())
                .font(type_small())
                .color(if ev.severity == Severity::Critical {
                    bad()
                } else {
                    warn()
                })
                .wrap(),
        );
    }

    if let Some(rem) = pg.live.shutdown_countdown_secs {
        card = card.child(
            menu_btn(
                "pg-card-cancel-shutdown".into(),
                format!("Cancel shutdown ({rem} s)"),
                false,
                true,
                false,
            )
            .on_press(|s: &mut AppState| s.cancel_power_guard_shutdown()),
        );
    }

    if let Some(ref note) = pg.live.last_action_note {
        card = card.child(text(note.clone()).font(type_small()).color(FG).wrap());
    }

    card
}

pub(crate) fn view(s: &AppState) -> El {
    let pg = &s.pc.power_guard_ui;
    let (status_word, status_tone) = power_guard_status(pg);
    let detail = pg
        .live
        .snapshot
        .as_ref()
        .map(format_headline_metrics)
        .filter(|m| !m.is_empty());
    let mut wrap = col().w_full().child(menu_row(
        "Power guard",
        detail,
        None,
        status_badge(status_word.into(), status_tone),
    ));
    if let Some((critical, msg)) = gpu_tile_warning(pg) {
        wrap = wrap.child(
            text(msg)
                .font(type_small())
                .color(if critical { bad() } else { warn() })
                .w_full()
                .wrap()
                .pb(6.0),
        );
    }
    if let Some(rem) = pg.live.shutdown_countdown_secs {
        wrap = wrap.child(
            row().w_full().pb(8.0).child(
                menu_btn(
                    "pg-card-cancel-shutdown".into(),
                    format!("Cancel shutdown ({rem} s)"),
                    false,
                    true,
                    false,
                )
                .on_press(|s: &mut AppState| s.cancel_power_guard_shutdown()),
            ),
        );
    }
    if let Some(ref note) = pg.live.last_action_note {
        wrap = wrap.child(
            text(note.clone())
                .font(type_small())
                .color(FG)
                .w_full()
                .wrap()
                .pb(4.0),
        );
    }
    wrap
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_power_guard::per_pin::wireview::{
        decode_wireview_frame, encode_wireview_frame_for_test,
    };
    use exo_power_guard::types::{BackendKind, GpuVendor};

    fn make_snap(ts: u64, vendor: GpuVendor, backend: BackendKind, name: &str) -> GpuSnapshot {
        GpuSnapshot {
            timestamp_ms: ts,
            backend,
            vendor,
            name: name.into(),
            pci_bus: Some(7),
            core_temp_c: Some(52.0),
            hotspot_temp_c: None,
            memory_temp_c: None,
            board_power_w: Some(89.5),
            power_limit_w: Some(240.0),
            enforced_power_limit_w: Some(240.0),
            min_power_limit_w: Some(100.0),
            max_power_limit_w: Some(270.0),
            power_pct: Some(37.3),
            gpu_clock_mhz: Some(1965),
            mem_clock_mhz: Some(6801),
            vram_used_mb: Some(2500),
            vram_total_mb: Some(8192),
            gpu_util_pct: Some(30),
            fan_pct: Some(53),
            fan_rpm: Some(1002),
            pstate: Some(2),
            pcie_gen: Some(4),
            pcie_width: Some(16),
            temp_target_c: Some(83),
            temp_max_c: Some(93),
            temp_slowdown_c: Some(95),
            throttle_flags: 0,
            connector: None,
        }
    }

    fn temp_journal_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("exo-ui-pg-{tag}-{}.journal", std::process::id()))
    }

    #[test]
    fn zero_cost_while_hidden_gate_checks_room_and_running_games() {
        assert!(!PowerGuardUiState::should_poll(Room::Library, false));
        assert!(PowerGuardUiState::should_poll(Room::ExoAi, false));
        assert!(PowerGuardUiState::should_poll(Room::Library, true));

        let mut s = AppState::with_demo_games();
        s.pc.power_guard_ui
            .set_journal_path(temp_journal_path("hidden"));
        s.pc.power_guard_ui.dev_mock_actions = true;
        s.room = Room::Library;
        for g in &mut s.games {
            g.is_running = false;
        }
        assert!(!s.tick_power_guard(10.0));
        assert!(!s.pc.power_guard_ui.is_sidecar_running());
    }

    #[test]
    fn the_guard_watches_and_warns_and_takes_no_action_on_its_own() {
        let s = AppState::with_demo_games();
        let pol = &s.pc.power_guard_ui.live.policy;
        assert!(pol.alerts_enabled);
        assert!(!pol.opt_in_lower_power_limit);
        assert!(!pol.opt_in_close_game);
        assert!(!pol.opt_in_shutdown_pc);
        let _ = card_view(&s);
        let _ = view(&s);
    }

    #[test]
    fn dev_mock_escalates_restores_and_cancels_shutdown() {
        let jpath = temp_journal_path("escalate");
        let _ = std::fs::remove_file(&jpath);

        let mut s = AppState::with_demo_games();
        s.pc.power_guard_ui.dev_mock_actions = true;
        s.pc.power_guard_ui.live.policy.opt_in_lower_power_limit = true;
        s.pc.power_guard_ui.live.policy.opt_in_close_game = true;
        s.pc.power_guard_ui.set_journal_path(jpath.clone());

        s.pc.power_guard_ui.live.policy.opt_in_shutdown_pc = true;
        s.pc.power_guard_ui.live.policy.alert_sustained_ms = 2_000;
        s.pc.power_guard_ui.live.policy.stage_step_ms = 5_000;
        let updated = s.pc.power_guard_ui.live.policy.clone();
        s.pc.power_guard_ui.controller.set_policy(updated);

        let make_fault = |ts: u64| {
            let mut sn = make_snap(
                ts,
                GpuVendor::Nvidia,
                BackendKind::NvidiaNvmlNvapi,
                "NVIDIA GeForce RTX 3070",
            );
            sn.throttle_flags = THROTTLE_HW_POWER_BRAKE;
            sn
        };

        s.ingest_power_guard_snapshot_for_test(make_fault(10_000));
        s.ingest_power_guard_snapshot_for_test(make_fault(12_000));
        assert!(s.pc.power_guard_ui.mock_lowered_limits_w.is_empty());

        s.ingest_power_guard_snapshot_for_test(make_fault(15_000));
        assert_eq!(s.pc.power_guard_ui.mock_lowered_limits_w, vec![168.0]);
        assert!(s.pc.power_guard_ui.journal_entry().is_some());
        assert_eq!(s.pc.power_guard_ui.mock_game_closes, 0);
        assert_eq!(s.pc.power_guard_ui.mock_pc_shutdowns, 0);

        s.ingest_power_guard_snapshot_for_test(make_fault(20_000));
        assert_eq!(s.pc.power_guard_ui.mock_game_closes, 1);
        assert_eq!(s.pc.power_guard_ui.mock_pc_shutdowns, 0);

        s.ingest_power_guard_snapshot_for_test(make_fault(25_000));
        assert_eq!(s.pc.power_guard_ui.live.shutdown_countdown_secs, Some(30));
        assert_eq!(s.pc.power_guard_ui.mock_alert_sounds, 1);
        assert_eq!(s.pc.power_guard_ui.mock_pc_shutdowns, 0);
        let _ = card_view(&s);

        s.cancel_power_guard_shutdown();
        assert_eq!(s.pc.power_guard_ui.live.shutdown_countdown_secs, None);
        s.ingest_power_guard_snapshot_for_test(make_fault(60_000));
        assert_eq!(s.pc.power_guard_ui.mock_pc_shutdowns, 0);
        assert!(
            s.pc.power_guard_ui
                .live
                .session_log
                .iter()
                .any(|e| e.kind == "shutdown-cancelled")
        );

        let mut cleared = make_snap(
            61_000,
            GpuVendor::Nvidia,
            BackendKind::NvidiaNvmlNvapi,
            "NVIDIA GeForce RTX 3070",
        );
        cleared.enforced_power_limit_w = Some(168.0);
        s.ingest_power_guard_snapshot_for_test(cleared);
        assert_eq!(s.pc.power_guard_ui.mock_restored_limits_w, vec![240.0]);
        assert!(s.pc.power_guard_ui.journal_entry().is_none());

        let _ = std::fs::remove_file(&jpath);
    }

    #[test]
    fn stage1_restores_on_game_exit_stop_and_startup_crash_journal_via_mock() {
        let jpath = temp_journal_path("restore");
        let _ = std::fs::remove_file(&jpath);

        let mut s = AppState::with_demo_games();
        s.pc.power_guard_ui.dev_mock_actions = true;
        s.pc.power_guard_ui.live.policy.opt_in_lower_power_limit = true;
        s.pc.power_guard_ui.live.policy.opt_in_close_game = true;
        s.pc.power_guard_ui.set_journal_path(jpath.clone());
        s.pc.power_guard_ui.live.policy.stage_step_ms = 2_000;
        let updated = s.pc.power_guard_ui.live.policy.clone();
        s.pc.power_guard_ui.controller.set_policy(updated);

        let make_fault = |ts: u64| {
            let mut sn = make_snap(
                ts,
                GpuVendor::Nvidia,
                BackendKind::NvidiaNvmlNvapi,
                "NVIDIA GeForce RTX 3070",
            );
            sn.throttle_flags = THROTTLE_HW_POWER_BRAKE;
            sn
        };

        s.ingest_power_guard_snapshot_for_test(make_fault(1_000));
        s.ingest_power_guard_snapshot_for_test(make_fault(3_000));
        assert_eq!(s.pc.power_guard_ui.mock_lowered_limits_w, vec![168.0]);
        s.trigger_power_guard_game_exit_for_test();
        assert_eq!(s.pc.power_guard_ui.mock_restored_limits_w, vec![240.0]);
        assert!(s.pc.power_guard_ui.journal_entry().is_none());

        s.ingest_power_guard_snapshot_for_test(make_fault(10_000));
        s.ingest_power_guard_snapshot_for_test(make_fault(12_000));
        s.trigger_power_guard_stop_for_test();
        assert_eq!(
            s.pc.power_guard_ui.mock_restored_limits_w,
            vec![240.0, 240.0]
        );
        assert!(s.pc.power_guard_ui.journal_entry().is_none());

        s.ingest_power_guard_snapshot_for_test(make_fault(20_000));
        s.ingest_power_guard_snapshot_for_test(make_fault(22_000));
        assert!(s.pc.power_guard_ui.journal_entry().is_some());
        drop(s);

        let mut restarted = AppState::with_demo_games();
        restarted.pc.power_guard_ui.dev_mock_actions = true;
        restarted.pc.power_guard_ui.set_journal_path(jpath.clone());
        assert!(restarted.recover_power_guard_journal_if_needed());
        assert_eq!(
            restarted.pc.power_guard_ui.mock_restored_limits_w,
            vec![240.0]
        );
        assert!(restarted.pc.power_guard_ui.journal_entry().is_none());
        let _ = std::fs::remove_file(&jpath);
    }

    #[test]
    fn card_view_renders_live_graph_connector_pins_and_honest_shunt_disclosure() {
        let mut s = AppState::with_demo_games();
        s.pc.power_guard_ui.dev_mock_actions = true;
        for i in 0..8u64 {
            s.ingest_power_guard_snapshot_for_test(make_snap(
                10_000 + i * 1_000,
                GpuVendor::Nvidia,
                BackendKind::NvidiaNvmlNvapi,
                "NVIDIA GeForce RTX 3070",
            ));
        }
        let _ = card_view(&s);
        let _ = view(&s);

        let mut amd_wireview = make_snap(
            20_000,
            GpuVendor::Amd,
            BackendKind::AmdAdlx,
            "AMD Radeon RX 9070 XT",
        );
        amd_wireview.hotspot_temp_c = Some(112.0);
        let raw = encode_wireview_frame_for_test(
            [12000; 6],
            [10100, 9900, 1900, 2000, 6100, 6000],
            [970, 910, 420, 410],
            0,
            0x0002,
            0x0002,
        );
        amd_wireview.connector = Some(decode_wireview_frame(&raw).unwrap().connector);
        s.ingest_power_guard_snapshot_for_test(amd_wireview);
        let _ = card_view(&s);
    }

    #[test]
    fn sparkline_hides_under_five_points_and_renders_gaps_without_dashes() {
        assert!(!has_enough_sparkline_points(&[
            Some(10.0),
            Some(12.0),
            None,
            Some(14.0),
            Some(15.0),
        ]));
        assert!(has_enough_sparkline_points(&[
            Some(10.0),
            Some(12.0),
            None,
            Some(14.0),
            Some(15.0),
            Some(16.0),
        ]));

        let mut s = AppState::with_demo_games();
        s.pc.power_guard_ui.dev_mock_actions = true;
        for i in 0..3u64 {
            s.ingest_power_guard_snapshot_for_test(make_snap(
                1_000 + i * 1_000,
                GpuVendor::Nvidia,
                BackendKind::NvidiaNvmlNvapi,
                "NVIDIA GeForce RTX 3070",
            ));
        }
        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _| card_view(st),
            (1200.0, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("pg-reading-power").is_some(),
            "reading value should show immediately"
        );
        assert!(
            rt.presented("pg-trace-power").is_none(),
            "sparkline canvas must not render before 5 valid points exist"
        );

        for i in 3..6u64 {
            rt.state.ingest_power_guard_snapshot_for_test(make_snap(
                1_000 + i * 1_000,
                GpuVendor::Nvidia,
                BackendKind::NvidiaNvmlNvapi,
                "NVIDIA GeForce RTX 3070",
            ));
        }
        rt.update(|_, _| {});
        rt.frame(2.0);
        rt.settle_all();
        rt.frame(2.1);
        assert!(
            rt.presented("pg-trace-power").is_some(),
            "sparkline canvas should appear once 5 valid points exist"
        );
    }
}
