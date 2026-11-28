use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use exo_gpu::{GpuControlReadonlyOverview, read_gpu_control_overview};
use exo_kit::{
    BadgeTone, FG, SPRING_QUICK, bad, card_border, fg_muted, float_line, good as good_color,
    icon_check, status_badge, type_control, type_small, warn,
};
use exo_sensors::adaptive::{HardwareAudit, PollMode, run_full_hardware_audit};
use exo_sensors::sentinel::{SentinelFinding, SentinelKind, SentinelSeverity};
use rune::{
    Color, El, LineCap, Live, LiveText, Shape, SpringPair, Transition, canvas, col, el, row, text,
};

use crate::pc_ai::{card_head, card_title, exo_card, spinner};
use crate::pc_menus::{menu_btn, menu_row};
use crate::pc_storage::format_gb_short;
use crate::state::{AppState, Room};

pub const LIVE_SPARK_LEN: usize = 60;
pub const LIVE_HISTORY_CAP: usize = 300;
pub const LIVE_SPARK_H: f32 = 28.0;

#[derive(Debug, Clone)]
pub struct LiveRing<const N: usize> {
    buf: [Option<f64>; N],
    head: usize,
    len: usize,
}

impl<const N: usize> Default for LiveRing<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> LiveRing<N> {
    pub const fn new() -> Self {
        Self {
            buf: [None; N],
            head: 0,
            len: 0,
        }
    }

    pub fn push(&mut self, value: Option<f64>) {
        if N == 0 {
            return;
        }
        self.buf[self.head] = value;
        self.head = (self.head + 1) % N;
        if self.len < N {
            self.len += 1;
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn len(&self) -> usize {
        self.len
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.buf = [None; N];
        self.head = 0;
        self.len = 0;
    }

    pub fn recent(&self, max_count: usize) -> Vec<Option<f64>> {
        let count = self.len.min(max_count);
        let mut out = Vec::with_capacity(count);
        if count == 0 || N == 0 {
            return out;
        }
        let start = (self.head + N - count) % N;
        for i in 0..count {
            out.push(self.buf[(start + i) % N]);
        }
        out
    }

    pub fn recent_into(&self, out: &mut [Option<f64>]) {
        for slot in out.iter_mut() {
            *slot = None;
        }
        let count = self.len.min(out.len());
        if count == 0 || N == 0 {
            return;
        }
        let dst_start = out.len() - count;
        let src_start = (self.head + N - count) % N;
        for i in 0..count {
            out[dst_start + i] = self.buf[(src_start + i) % N];
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LiveTone {
    #[default]
    Normal,
    Warn,
    Bad,
}

impl LiveTone {
    pub fn spark_color(self) -> Color {
        match self {
            Self::Normal => FG.alpha(0.5),
            Self::Warn => warn(),
            Self::Bad => bad(),
        }
    }

    pub fn border_color(self) -> Color {
        match self {
            Self::Normal => card_border(),
            Self::Warn => warn().alpha(0.75),
            Self::Bad => bad().alpha(0.85),
        }
    }

    pub fn value_color(self) -> Color {
        match self {
            Self::Normal => FG,
            Self::Warn => warn(),
            Self::Bad => bad(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LiveTelemetrySample {
    pub cpu_load_pct: Option<f64>,
    pub cpu_temp_c: Option<f64>,
    pub cpu_clock_ghz: Option<f64>,
    pub gpu_load_pct: Option<f64>,
    pub gpu_temp_c: Option<f64>,
    pub gpu_vram_used_gb: Option<f64>,
    pub gpu_vram_total_gb: Option<f64>,
    pub gpu_power_w: Option<f64>,
    pub gpu_power_limit_w: Option<f64>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_fan_rpm: Option<u32>,
    pub mem_used_gb: Option<f64>,
    pub mem_total_gb: Option<f64>,
    pub mem_top_app: Option<(String, f64)>,
    pub drive_free_gb: Option<f64>,
    pub drive_total_gb: Option<f64>,
    pub drive_temp_c: Option<f64>,
    pub drive_read_mbs: Option<f64>,
    pub drive_write_mbs: Option<f64>,
    pub net_down_mbps: Option<f64>,
    pub net_up_mbps: Option<f64>,
    pub net_link_mbps: Option<f64>,
    pub net_gateway_ms: Option<f64>,
    pub display_width: Option<u32>,
    pub display_height: Option<u32>,
    pub display_hz: Option<u32>,
    pub display_hdr: Option<bool>,
    pub fps: Option<f64>,
    pub fps_low1: Option<f64>,
}

pub struct LiveTileBindings {
    pub primary: LiveText,
    pub secondary_a: LiveText,
    pub secondary_b: LiveText,
    pub spark_color: Live<Color>,
    pub spark_offsets: Vec<Live<[f32; 2]>>,
    pub tone: LiveTone,
    pub alert: Option<String>,
}

pub(crate) const MIN_LIVE_SPARK_POINTS: usize = 5;

pub(crate) fn format_pcie_link_label(
    gen_current: Option<u32>,
    gen_max: Option<u32>,
    width_current: Option<u32>,
    width_max: Option<u32>,
) -> Option<String> {
    let gen_cap = gen_max
        .filter(|&g| g > 0)
        .or_else(|| gen_current.filter(|&g| g >= 2));
    let cur_w = width_current.filter(|&w| w > 0);
    let max_w = width_max.filter(|&w| w > 0);
    if let (Some(cw), Some(mw)) = (cur_w, max_w)
        && mw >= 8
        && cw < mw
    {
        return Some(match gen_cap {
            Some(g) => format!("Reduced · PCIe {g}.0 x{cw} (supports x{mw})"),
            None => format!("Reduced · PCIe x{cw} (supports x{mw})"),
        });
    }
    let width = cur_w.or(max_w);
    match (gen_cap, width) {
        (Some(g), Some(w)) => Some(format!("PCIe {g}.0 x{w}")),
        (Some(g), None) => Some(format!("PCIe {g}.0")),
        (None, Some(w)) => Some(format!("PCIe x{w}")),
        (None, None) => None,
    }
}

impl LiveTileBindings {
    fn new(placeholder: &str) -> Self {
        let mut spark_offsets = Vec::with_capacity(LIVE_SPARK_LEN);
        for _ in 0..LIVE_SPARK_LEN {
            spark_offsets.push(Live::new([0.0, LIVE_SPARK_H]));
        }
        Self {
            primary: LiveText::new(placeholder),
            secondary_a: LiveText::new(""),
            secondary_b: LiveText::new(""),
            spark_color: Live::new(LiveTone::Normal.spark_color()),
            spark_offsets,
            tone: LiveTone::Normal,
            alert: None,
        }
    }

    fn apply_spark(
        &self,
        ring: &LiveRing<LIVE_HISTORY_CAP>,
        fixed_max: Option<f64>,
        min_span: f64,
    ) {
        let mut slice = [None; LIVE_SPARK_LEN];
        ring.recent_into(&mut slice);
        let valid_count = slice
            .iter()
            .filter(|v| v.is_some_and(f64::is_finite))
            .count();
        if valid_count < MIN_LIVE_SPARK_POINTS {
            for slot in &self.spark_offsets {
                slot.set([0.0, LIVE_SPARK_H]);
            }
            return;
        }
        let peak = fixed_max.unwrap_or_else(|| {
            let max_v = slice.iter().flatten().copied().fold(0.0_f64, f64::max);
            max_v.max(min_span)
        });
        let denom = peak.max(f64::EPSILON);
        for (slot, val) in self.spark_offsets.iter().zip(slice.iter()) {
            let y = match val {
                Some(v) if v.is_finite() && *v > 0.0 => {
                    let norm = (*v / denom).clamp(0.0, 1.0) as f32;
                    if norm <= 0.0001 {
                        LIVE_SPARK_H
                    } else {
                        let bar_h = (norm * (LIVE_SPARK_H - 3.0)).max(2.0);
                        (LIVE_SPARK_H - bar_h).clamp(1.0, LIVE_SPARK_H - 2.0)
                    }
                }
                _ => LIVE_SPARK_H,
            };
            slot.set([0.0, y]);
        }
    }
}

pub fn live_sample_interval(
    room: Room,
    window_focused: bool,
    any_game_running: bool,
) -> Option<f64> {
    if room != Room::ExoAi || !window_focused {
        return None;
    }
    Some(if any_game_running { 2.0 } else { 1.0 })
}

pub struct LiveHubState {
    pub cpu_ring: LiveRing<LIVE_HISTORY_CAP>,
    pub gpu_ring: LiveRing<LIVE_HISTORY_CAP>,
    pub mem_ring: LiveRing<LIVE_HISTORY_CAP>,
    pub drive_ring: LiveRing<LIVE_HISTORY_CAP>,
    pub net_ring: LiveRing<LIVE_HISTORY_CAP>,
    pub display_ring: LiveRing<LIVE_HISTORY_CAP>,
    pub fps_ring: LiveRing<LIVE_HISTORY_CAP>,
    pub last: LiveTelemetrySample,
    pub cpu: LiveTileBindings,
    pub gpu: LiveTileBindings,
    pub memory: LiveTileBindings,
    pub drives: LiveTileBindings,
    pub network: LiveTileBindings,
    pub display: LiveTileBindings,
    pub fps: LiveTileBindings,
    pub sampling_active: bool,
    pub active_interval_secs: Option<f64>,
    pub sample_count: u64,
    pub last_sample_at: f64,
    pub last_gpu_snap_ts: u64,
    pub last_fps_shown: bool,
    pub disable_os_sampler: bool,
    stop_flag: Option<Arc<AtomicBool>>,
    interval_ms: Arc<AtomicU64>,
    pending: Arc<Mutex<Option<LiveTelemetrySample>>>,
}

impl Default for LiveHubState {
    fn default() -> Self {
        Self {
            cpu_ring: LiveRing::new(),
            gpu_ring: LiveRing::new(),
            mem_ring: LiveRing::new(),
            drive_ring: LiveRing::new(),
            net_ring: LiveRing::new(),
            display_ring: LiveRing::new(),
            fps_ring: LiveRing::new(),
            last: LiveTelemetrySample::default(),
            cpu: LiveTileBindings::new("—"),
            gpu: LiveTileBindings::new("—"),
            memory: LiveTileBindings::new("—"),
            drives: LiveTileBindings::new("—"),
            network: LiveTileBindings::new("—"),
            display: LiveTileBindings::new("—"),
            fps: LiveTileBindings::new("—"),
            sampling_active: false,
            active_interval_secs: None,
            sample_count: 0,
            last_sample_at: -10.0,
            last_gpu_snap_ts: 0,
            last_fps_shown: false,
            disable_os_sampler: cfg!(test),
            stop_flag: None,
            interval_ms: Arc::new(AtomicU64::new(1000)),
            pending: Arc::new(Mutex::new(None)),
        }
    }
}

impl Drop for LiveHubState {
    fn drop(&mut self) {
        self.stop_sampler();
    }
}

impl LiveHubState {
    pub fn stop_sampler(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::Release);
        }
        self.sampling_active = false;
        self.active_interval_secs = None;
    }

    fn ensure_sampler(&mut self, interval_secs: f64, waker: Option<Arc<dyn Fn() + Send + Sync>>) {
        let ms = ((interval_secs * 1000.0).round() as u64).clamp(1000, 5000);
        self.interval_ms.store(ms, Ordering::Release);
        self.sampling_active = true;
        self.active_interval_secs = Some(interval_secs);
        if self.disable_os_sampler || self.stop_flag.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.stop_flag = Some(Arc::clone(&stop));
        let interval_ms = Arc::clone(&self.interval_ms);
        let pending = Arc::clone(&self.pending);
        let _ = thread::Builder::new()
            .name("exo-live-hub".into())
            .spawn(move || {
                #[cfg(windows)]
                win_live_sampler::run_loop(stop, interval_ms, pending, waker);
                #[cfg(not(windows))]
                let _ = (stop, interval_ms, pending, waker);
            });
    }

    #[cfg(test)]
    pub fn push_pending_sample_for_test(&self, sample: LiveTelemetrySample) {
        if let Ok(mut g) = self.pending.lock() {
            *g = Some(sample);
        }
    }

    pub fn format_rate_mbps(mbps: f64) -> String {
        if mbps >= 100.0 {
            format!("{mbps:.0} Mbps")
        } else if mbps >= 1.0 {
            format!("{mbps:.1} Mbps")
        } else if mbps >= 0.01 {
            format!("{:.0} Kbps", mbps * 1000.0)
        } else {
            "0 Mbps".into()
        }
    }

    pub fn format_link_speed(mbps: f64) -> String {
        if mbps >= 1000.0 {
            let gbps = (mbps / 100.0).round() / 10.0;
            if (gbps - gbps.round()).abs() < 0.01 {
                format!("{gbps:.0} Gbps")
            } else {
                format!("{gbps:.1} Gbps")
            }
        } else {
            format!("{:.0} Mbps", mbps.round())
        }
    }
}

#[derive(Default)]
struct AuditSlot {
    audit: Option<HardwareAudit>,
    gpu_overview: Option<GpuControlReadonlyOverview>,
    busy: bool,
}

pub struct HwSensorsUiState {
    pub audit: Option<HardwareAudit>,
    pub gpu_overview: Option<GpuControlReadonlyOverview>,
    pub busy: bool,
    pub last_poll_at: f64,
    pub live: LiveHubState,
    slot: Arc<Mutex<AuditSlot>>,
}

impl Default for HwSensorsUiState {
    fn default() -> Self {
        Self {
            audit: None,
            gpu_overview: None,
            busy: false,
            last_poll_at: -60.0,
            live: LiveHubState::default(),
            slot: Arc::new(Mutex::new(AuditSlot::default())),
        }
    }
}

fn any_game_running(s: &AppState) -> bool {
    s.games.iter().any(|g| g.is_running)
        || s.pc.exo_ai.as_ref().is_some_and(|a| a.gaming.active)
        || s.pc
            .autopilot
            .as_ref()
            .and_then(|a| a.now.as_ref())
            .is_some()
}

fn format_gb_one_dec(gb: f64) -> String {
    if gb >= 100.0 {
        format!("{gb:.0}")
    } else {
        format!("{gb:.1}")
    }
}

fn apply_live_sample_to_state(s: &mut AppState, mut sample: LiveTelemetrySample) -> bool {
    let gaming = any_game_running(s);

    if let Some(ref snap) = s.pc.power_guard_ui.live.snapshot {
        if sample.gpu_load_pct.is_none() {
            sample.gpu_load_pct = snap.gpu_util_pct.map(f64::from);
        }
        if sample.gpu_temp_c.is_none() {
            sample.gpu_temp_c = snap.core_temp_c;
        }
        if sample.gpu_vram_used_gb.is_none() {
            sample.gpu_vram_used_gb = snap.vram_used_mb.map(|mb| mb as f64 / 1024.0);
        }
        if sample.gpu_vram_total_gb.is_none() {
            sample.gpu_vram_total_gb = snap.vram_total_mb.map(|mb| mb as f64 / 1024.0);
        }
        if sample.gpu_power_w.is_none() {
            sample.gpu_power_w = snap.board_power_w;
        }
        if sample.gpu_power_limit_w.is_none() {
            sample.gpu_power_limit_w = snap.enforced_power_limit_w.or(snap.power_limit_w);
        }
        if sample.gpu_clock_mhz.is_none() {
            sample.gpu_clock_mhz = snap.gpu_clock_mhz;
        }
        if sample.gpu_fan_rpm.is_none() {
            sample.gpu_fan_rpm = snap.fan_rpm;
        }
    }

    if let Some(ap_live) = s.pc.autopilot.as_ref().and_then(|a| a.live.as_ref()) {
        if sample.cpu_load_pct.is_none() {
            sample.cpu_load_pct = ap_live.cpu;
        }
        if sample.gpu_load_pct.is_none() {
            sample.gpu_load_pct = ap_live.gpu;
        }
        if sample.gpu_temp_c.is_none() {
            sample.gpu_temp_c = ap_live.gpu_temp;
        }
        if sample.gpu_vram_used_gb.is_none() {
            sample.gpu_vram_used_gb = ap_live.vram_gb;
        }
        if sample.gpu_vram_total_gb.is_none() {
            sample.gpu_vram_total_gb = ap_live.vram_total_gb;
        }
        if sample.mem_used_gb.is_none() {
            sample.mem_used_gb = ap_live.ram_gb;
        }
        if sample.mem_total_gb.is_none() {
            sample.mem_total_gb = ap_live.ram_total_gb;
        }
        if gaming && sample.fps.is_none() && ap_live.fps > 0.0 {
            sample.fps = Some(ap_live.fps);
        }
        if gaming && sample.fps_low1.is_none() && ap_live.low1 > 0.0 {
            sample.fps_low1 = Some(ap_live.low1);
        }
    }

    if let Some(ref drives) = s.pc.drives
        && !drives.drives.is_empty()
    {
        if sample.drive_total_gb.is_none() || sample.drive_free_gb.is_none() {
            let mut total = 0.0;
            let mut free = 0.0;
            for d in &drives.drives {
                for v in &d.volumes {
                    total += v.total_gb;
                    free += v.free_gb;
                }
            }
            if total > 0.0 {
                sample.drive_total_gb = Some(total);
                sample.drive_free_gb = Some(free);
            }
        }
        if sample.drive_temp_c.is_none() {
            sample.drive_temp_c = drives
                .drives
                .iter()
                .filter_map(|d| d.temperature.as_ref().map(|t| f64::from(t.now)))
                .reduce(f64::max);
        }
    }
    if sample.drive_temp_c.is_none()
        && let Some(ref audit) = s.pc.hw_sensors_ui.audit
    {
        sample.drive_temp_c = audit
            .drives
            .iter()
            .filter_map(|d| d.temp_c.map(f64::from))
            .reduce(f64::max);
    }

    if sample.net_link_mbps.is_none() {
        sample.net_link_mbps =
            s.pc.system_about
                .as_ref()
                .and_then(|a| a.network_mbps)
                .filter(|&m| m > 0.0);
    }
    if sample.net_gateway_ms.is_none() {
        sample.net_gateway_ms =
            s.pc.health
                .as_ref()
                .and_then(|h| h.check.as_ref())
                .and_then(|c| c.after.router)
                .filter(|&ms| ms > 0.0);
    }

    if let Some(ref disp) = s.pc.display_state
        && let Some(main) = disp
            .displays
            .iter()
            .find(|d| d.main)
            .or_else(|| disp.displays.first())
    {
        if sample.display_hz.is_none() && main.refresh > 0 {
            sample.display_hz = Some(main.refresh as u32);
        }
        if sample.display_hdr.is_none() {
            sample.display_hdr = Some(main.hdr);
        }
    }
    if sample.display_hdr.is_none()
        && let Some(ref hdr) = s.pc.hdr
    {
        sample.display_hdr = Some(hdr.on);
    }

    let pg_warn = crate::power_guard::gpu_tile_warning(&s.pc.power_guard_ui);
    let drive_hot_warn = s.pc.drives.as_ref().and_then(|d| {
        d.drives.iter().find_map(|dr| {
            let t = dr.temperature.as_ref()?;
            let w = t.warn?;
            if t.now >= w {
                Some((LiveTone::Bad, format!("Drive running hot ({} °C)", t.now)))
            } else if t.now >= w - 5 {
                Some((LiveTone::Warn, format!("Drive warm ({} °C)", t.now)))
            } else {
                None
            }
        })
    });
    let drive_bad_verdict = s.pc.drives.as_ref().and_then(|d| {
        d.drives.iter().find_map(|dr| {
            dr.verdicts
                .iter()
                .find(|v| v.bad && !v.key.starts_with("bypass:") && v.key != "ok")
                .map(|v| (LiveTone::Bad, v.text.clone()))
        })
    });
    let game_title =
        s.pc.exo_ai
            .as_ref()
            .and_then(|a| a.gaming.game_title.clone())
            .or_else(|| {
                s.pc.autopilot
                    .as_ref()
                    .and_then(|a| a.now.as_ref())
                    .map(|n| n.game.clone())
            })
            .or_else(|| {
                s.games
                    .iter()
                    .find(|g| g.is_running)
                    .map(|g| g.title.clone())
            });

    let live = &mut s.pc.hw_sensors_ui.live;
    live.sample_count += 1;

    live.cpu_ring.push(sample.cpu_load_pct);
    live.gpu_ring.push(sample.gpu_load_pct);
    let mem_pct = match (sample.mem_used_gb, sample.mem_total_gb) {
        (Some(u), Some(t)) if t > 0.0 => Some((u / t * 100.0).clamp(0.0, 100.0)),
        _ => None,
    };
    live.mem_ring.push(mem_pct);
    let drive_total_mbs = match (sample.drive_read_mbs, sample.drive_write_mbs) {
        (Some(r), Some(w)) => Some((r + w).max(0.0)),
        (Some(r), None) => Some(r.max(0.0)),
        (None, Some(w)) => Some(w.max(0.0)),
        (None, None) => None,
    };
    live.drive_ring.push(drive_total_mbs);
    let net_total_mbps = match (sample.net_down_mbps, sample.net_up_mbps) {
        (Some(d), Some(u)) => Some((d + u).max(0.0)),
        (Some(d), None) => Some(d.max(0.0)),
        (None, Some(u)) => Some(u.max(0.0)),
        (None, None) => None,
    };
    live.net_ring.push(net_total_mbps);
    live.display_ring.push(sample.display_hz.map(f64::from));
    if gaming {
        live.fps_ring.push(sample.fps);
    }

    let mut structural = false;

    let cpu_tone = match (sample.cpu_temp_c, sample.cpu_load_pct) {
        (Some(t), _) if t >= 95.0 => LiveTone::Bad,
        (Some(t), _) if t >= 85.0 => LiveTone::Warn,
        (_, Some(l)) if l >= 95.0 => LiveTone::Warn,
        _ => LiveTone::Normal,
    };
    let cpu_primary = sample
        .cpu_load_pct
        .map(|v| format!("{:.0}%", v.clamp(0.0, 100.0)))
        .unwrap_or_else(|| "—".into());
    let mut cpu_sec_a = Vec::new();
    if let Some(ghz) = sample.cpu_clock_ghz {
        cpu_sec_a.push(format!("{ghz:.2} GHz"));
    }
    if let Some(t) = sample.cpu_temp_c {
        cpu_sec_a.push(format!("{t:.0} °C"));
    }
    live.cpu.primary.set(cpu_primary);
    live.cpu.secondary_a.set(cpu_sec_a.join(" · "));
    live.cpu.secondary_b.set("");
    live.cpu.spark_color.set(cpu_tone.spark_color());
    live.cpu.apply_spark(&live.cpu_ring, Some(100.0), 100.0);
    if live.cpu.tone != cpu_tone {
        live.cpu.tone = cpu_tone;
        structural = true;
    }

    let (gpu_tone, gpu_alert) = if let Some((critical, msg)) = pg_warn {
        (
            if critical {
                LiveTone::Bad
            } else {
                LiveTone::Warn
            },
            Some(msg),
        )
    } else if sample.gpu_temp_c.is_some_and(|t| t >= 90.0) {
        (LiveTone::Bad, Some("GPU temperature is high".into()))
    } else if sample.gpu_temp_c.is_some_and(|t| t >= 83.0) {
        (LiveTone::Warn, None)
    } else {
        (LiveTone::Normal, None)
    };
    let gpu_primary = sample
        .gpu_load_pct
        .map(|v| format!("{:.0}%", v.clamp(0.0, 100.0)))
        .or_else(|| sample.gpu_temp_c.map(|t| format!("{t:.0} °C")))
        .unwrap_or_else(|| "—".into());
    let mut gpu_sec_a = Vec::new();
    if let Some(t) = sample.gpu_temp_c {
        gpu_sec_a.push(format!("{t:.0} °C"));
    }
    if let Some(w) = sample.gpu_power_w {
        gpu_sec_a.push(format!("{w:.0} W"));
    }
    let gpu_sec_b = match (sample.gpu_vram_used_gb, sample.gpu_vram_total_gb) {
        (Some(u), Some(t)) if t > 0.0 => {
            format!("{} / {:.0} GB VRAM", format_gb_one_dec(u), t)
        }
        (Some(u), None) => format!("{} GB VRAM", format_gb_one_dec(u)),
        _ => String::new(),
    };
    live.gpu.primary.set(gpu_primary);
    live.gpu.secondary_a.set(gpu_sec_a.join(" · "));
    live.gpu.secondary_b.set(gpu_sec_b);
    live.gpu.spark_color.set(gpu_tone.spark_color());
    live.gpu.apply_spark(&live.gpu_ring, Some(100.0), 100.0);
    if live.gpu.tone != gpu_tone || live.gpu.alert != gpu_alert {
        live.gpu.tone = gpu_tone;
        live.gpu.alert = gpu_alert;
        structural = true;
    }

    let mem_tone = match mem_pct {
        Some(p) if p >= 94.0 => LiveTone::Bad,
        Some(p) if p >= 85.0 => LiveTone::Warn,
        _ => LiveTone::Normal,
    };
    let mem_primary = match (sample.mem_used_gb, sample.mem_total_gb) {
        (Some(u), Some(t)) if t > 0.0 => format!("{} / {:.0} GB", format_gb_one_dec(u), t),
        (Some(u), None) => format!("{} GB", format_gb_one_dec(u)),
        _ => "—".into(),
    };
    let mem_sec_a = match sample.mem_top_app.as_ref() {
        Some((name, gb)) if *gb >= 1.0 => format!("{name} · {gb:.1} GB"),
        Some((name, gb)) => format!("{name} · {:.0} MB", gb * 1024.0),
        None => mem_pct.map(|p| format!("{p:.0}% used")).unwrap_or_default(),
    };
    live.memory.primary.set(mem_primary);
    live.memory.secondary_a.set(mem_sec_a);
    live.memory.secondary_b.set("");
    live.memory.spark_color.set(mem_tone.spark_color());
    if live.memory.tone != mem_tone {
        live.memory.tone = mem_tone;
        structural = true;
    }

    let drive_low_space = match (sample.drive_free_gb, sample.drive_total_gb) {
        (Some(f), Some(t)) if t > 0.0 && f / t < 0.06 => {
            Some((LiveTone::Bad, "Running out of free space".into()))
        }
        (Some(f), Some(t)) if t > 0.0 && f / t < 0.12 => {
            Some((LiveTone::Warn, "Low free space".into()))
        }
        _ => None,
    };
    let (drive_tone, drive_alert) = if let Some((t, msg)) = drive_bad_verdict {
        (t, Some(msg))
    } else if let Some((t, msg)) = drive_hot_warn {
        (t, Some(msg))
    } else if sample.drive_temp_c.is_some_and(|c| c >= 75.0) {
        (LiveTone::Bad, Some("Drive temperature is high".into()))
    } else if sample.drive_temp_c.is_some_and(|c| c >= 68.0) {
        (LiveTone::Warn, None)
    } else if let Some((t, msg)) = drive_low_space {
        (t, Some(msg))
    } else {
        (LiveTone::Normal, None)
    };
    let drive_primary = match sample.drive_free_gb {
        Some(f) => format!("{} free", format_gb_short(f)),
        None => "—".into(),
    };
    let mut drive_sec_a = Vec::new();
    if let Some(t) = sample.drive_total_gb {
        drive_sec_a.push(format!("of {}", format_gb_short(t)));
    }
    if let Some(c) = sample.drive_temp_c {
        drive_sec_a.push(format!("{c:.0} °C"));
    }
    let drive_sec_b = match (sample.drive_read_mbs, sample.drive_write_mbs) {
        (Some(r), Some(w)) if r + w >= 0.5 => format!("R {r:.0} · W {w:.0} MB/s"),
        (Some(_), Some(_)) => "Idle".into(),
        _ => String::new(),
    };
    live.drives.primary.set(drive_primary);
    live.drives.secondary_a.set(drive_sec_a.join(" · "));
    live.drives.secondary_b.set(drive_sec_b);
    live.drives.spark_color.set(drive_tone.spark_color());
    live.drives.apply_spark(&live.drive_ring, None, 25.0);
    if live.drives.tone != drive_tone || live.drives.alert != drive_alert {
        live.drives.tone = drive_tone;
        live.drives.alert = drive_alert;
        structural = true;
    }

    let net_tone = match sample.net_gateway_ms {
        Some(ms) if ms >= 80.0 => LiveTone::Bad,
        Some(ms) if ms >= 25.0 => LiveTone::Warn,
        _ => LiveTone::Normal,
    };
    let net_primary = match sample.net_down_mbps {
        Some(d) => format!("↓ {}", LiveHubState::format_rate_mbps(d)),
        None => "—".into(),
    };
    let mut net_sec_a = Vec::new();
    if let Some(u) = sample.net_up_mbps {
        net_sec_a.push(format!("↑ {}", LiveHubState::format_rate_mbps(u)));
    }
    if let Some(link) = sample.net_link_mbps
        && link > 0.0
    {
        net_sec_a.push(LiveHubState::format_link_speed(link));
    }
    let net_sec_b = sample
        .net_gateway_ms
        .map(|ms| {
            if ms < 1.0 {
                "< 1 ms to router".into()
            } else {
                format!("{ms:.0} ms to router")
            }
        })
        .unwrap_or_default();
    live.network.primary.set(net_primary);
    live.network.secondary_a.set(net_sec_a.join(" · "));
    live.network.secondary_b.set(net_sec_b);
    live.network.spark_color.set(net_tone.spark_color());
    live.network.apply_spark(&live.net_ring, None, 10.0);
    if live.network.tone != net_tone {
        live.network.tone = net_tone;
        structural = true;
    }

    let disp_primary = match (sample.display_width, sample.display_height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => format!("{w} × {h}"),
        _ => "—".into(),
    };
    let mut disp_sec_a = Vec::new();
    if let Some(hz) = sample.display_hz
        && hz > 0
    {
        disp_sec_a.push(format!("{hz} Hz"));
    }
    if let Some(hdr) = sample.display_hdr {
        disp_sec_a.push(if hdr { "HDR on" } else { "HDR off" }.into());
    }
    live.display.primary.set(disp_primary);
    live.display.secondary_a.set(disp_sec_a.join(" · "));
    live.display.secondary_b.set("");
    live.display.spark_color.set(LiveTone::Normal.spark_color());

    let fps_shown = gaming && sample.fps.is_some();
    if fps_shown {
        let fps_val = sample.fps.unwrap_or(0.0);
        let fps_tone = if fps_val < 30.0 {
            LiveTone::Bad
        } else if fps_val < 55.0 {
            LiveTone::Warn
        } else {
            LiveTone::Normal
        };
        live.fps.primary.set(format!("{:.0} fps", fps_val.round()));
        live.fps.secondary_a.set(match sample.fps_low1 {
            Some(low) => format!("1% low {:.0}", low.round()),
            None => String::new(),
        });
        live.fps.secondary_b.set(game_title.unwrap_or_default());
        live.fps.spark_color.set(fps_tone.spark_color());
        live.fps.apply_spark(&live.fps_ring, None, 60.0);
        if live.fps.tone != fps_tone {
            live.fps.tone = fps_tone;
            structural = true;
        }
    }
    if live.last_fps_shown != fps_shown {
        live.last_fps_shown = fps_shown;
        structural = true;
    }

    live.last = sample;
    structural || s.pc.part_menu.is_some()
}

impl AppState {
    pub fn tick_hw_sensors_with_tx(&mut self, now: f64, mut tx: Option<&mut rune::Tx>) -> bool {
        let mut changed = false;
        if let Ok(mut g) = self.pc.hw_sensors_ui.slot.lock() {
            if let Some(a) = g.audit.take() {
                self.pc.hw_sensors_ui.audit = Some(a);
                changed = true;
            }
            if let Some(ov) = g.gpu_overview.take() {
                self.pc.hw_sensors_ui.gpu_overview = Some(ov);
                changed = true;
            }
            if self.pc.hw_sensors_ui.busy != g.busy {
                self.pc.hw_sensors_ui.busy = g.busy;
                changed = true;
            }
        }

        let gaming = any_game_running(self);
        let live_interval = live_sample_interval(self.room, self.chrome.window_focused, gaming);

        if let Some(interval) = live_interval {
            let waker = self.store_ext.waker.clone();
            self.pc.hw_sensors_ui.live.ensure_sampler(interval, waker);
            let pending_sample = self
                .pc
                .hw_sensors_ui
                .live
                .pending
                .lock()
                .ok()
                .and_then(|mut g| g.take());
            let gpu_ts = self
                .pc
                .power_guard_ui
                .live
                .snapshot
                .as_ref()
                .map(|sn| sn.timestamp_ms)
                .unwrap_or(0);
            let gpu_advanced = gpu_ts != 0 && gpu_ts != self.pc.hw_sensors_ui.live.last_gpu_snap_ts;
            let due = self.pc.hw_sensors_ui.live.last_sample_at + interval;

            if let Some(sample) = pending_sample {
                self.pc.hw_sensors_ui.live.last_sample_at = now;
                self.pc.hw_sensors_ui.live.last_gpu_snap_ts = gpu_ts;
                let structural = apply_live_sample_to_state(self, sample);
                if structural {
                    changed = true;
                } else if let Some(t) = tx.as_deref_mut() {
                    t.live_only();
                }
            } else if gpu_advanced
                || (self.pc.hw_sensors_ui.live.sample_count == 0
                    && now >= due
                    && !self.pc.hw_sensors_ui.live.disable_os_sampler)
            {
                self.pc.hw_sensors_ui.live.last_sample_at = now;
                self.pc.hw_sensors_ui.live.last_gpu_snap_ts = gpu_ts;
                let base = self.pc.hw_sensors_ui.live.last.clone();
                let structural = apply_live_sample_to_state(self, base);
                if structural {
                    changed = true;
                } else if let Some(t) = tx.as_deref_mut() {
                    t.live_only();
                }
            }
            if let Some(t) = tx.as_deref_mut() {
                t.wake_at(now + interval);
            }
        } else {
            self.pc.hw_sensors_ui.live.stop_sampler();
        }

        let mode = PollMode::resolve(
            self.room == Room::ExoAi && self.chrome.window_focused,
            gaming,
        );
        if mode == PollMode::Hidden {
            return changed;
        }
        if self.pc.hw_sensors_ui.busy {
            if let Some(t) = tx {
                t.wake_at(now + 0.25);
            }
            return changed;
        }
        if self.pc.hw_sensors_ui.audit.is_none() {
            let due = self.pc.hw_sensors_ui.last_poll_at + 2.0;
            if now >= due {
                self.pc.hw_sensors_ui.last_poll_at = now;
                self.refresh_hw_sensors_async();
                if let Some(t) = tx {
                    t.wake_at(now + 0.25);
                }
                return true;
            }
            if let Some(t) = tx {
                t.wake_at(due);
            }
        }
        changed
    }

    #[cfg(test)]
    pub fn ingest_live_sample_for_test(
        &mut self,
        sample: LiveTelemetrySample,
        tx: Option<&mut rune::Tx>,
    ) -> bool {
        let structural = apply_live_sample_to_state(self, sample);
        if !structural && let Some(t) = tx {
            t.live_only();
        }
        structural
    }

    pub fn refresh_hw_sensors_async(&mut self) {
        let slot = Arc::clone(&self.pc.hw_sensors_ui.slot);
        let waker = self.store_ext.waker.clone();
        if let Ok(mut g) = slot.lock() {
            if g.busy {
                return;
            }
            g.busy = true;
        }
        self.pc.hw_sensors_ui.busy = true;
        let _ = thread::Builder::new()
            .name("exo-hw-audit".into())
            .spawn(move || {
                let audit = run_full_hardware_audit();
                let gpu_overview = read_gpu_control_overview();
                if let Ok(mut g) = slot.lock() {
                    g.audit = Some(audit);
                    g.gpu_overview = Some(gpu_overview);
                    g.busy = false;
                }
                if let Some(w) = waker {
                    w();
                }
            });
    }
}

pub(crate) fn format_chart_age(secs: u64) -> String {
    let secs = secs.max(1);
    if secs < 60 {
        format!("{secs} s ago")
    } else if secs.is_multiple_of(60) {
        format!("{} min ago", secs / 60)
    } else {
        format!("{} min {} s ago", secs / 60, secs % 60)
    }
}

pub(crate) fn five_min_graph_view(
    series: &[Option<f64>],
    label: &str,
    range: (f64, f64),
    tone: LiveTone,
    interval_secs: f64,
) -> El {
    let valid_count = series
        .iter()
        .filter(|v| v.is_some_and(f64::is_finite))
        .count();
    if valid_count < MIN_LIVE_SPARK_POINTS {
        return el().key("five-min-graph-waiting").h(0.0);
    }
    let n = series.len().max(2);
    let x_of = |i: usize| i as f32;
    let span = (range.1 - range.0).max(f64::EPSILON);
    let y_of = |v: f64| (0.9 - ((v - range.0) / span).clamp(0.0, 1.0) * 0.8) as f32;
    let stroke_color = match tone {
        LiveTone::Normal => FG,
        LiveTone::Warn => warn(),
        LiveTone::Bad => bad(),
    };
    let mut shape = Shape::new().view_box((n - 1) as f32, 1.0);
    shape = shape.line(
        [0.0, 0.92],
        [(n - 1) as f32, 0.92],
        1.0,
        LineCap::Butt,
        float_line(),
    );
    let mut run: Vec<[f32; 2]> = Vec::new();
    for (i, v) in series.iter().enumerate() {
        match v {
            Some(v) if v.is_finite() => run.push([x_of(i), y_of(*v)]),
            _ => {
                if run.len() >= 2 {
                    shape = shape.stroke(std::mem::take(&mut run), 1.75, stroke_color);
                } else {
                    run.clear();
                }
            }
        }
    }
    if run.len() >= 2 {
        let last = *run.last().unwrap();
        shape = shape.stroke(run, 1.75, stroke_color).line(
            last,
            last,
            4.5,
            LineCap::Round,
            stroke_color,
        );
    }
    let step = if interval_secs.is_finite() && interval_secs > 0.0 {
        interval_secs
    } else {
        1.0
    };
    let oldest_secs = ((series.len().saturating_sub(1)) as f64 * step)
        .round()
        .max(1.0) as u64;
    let oldest_label = format_chart_age(oldest_secs);
    col()
        .w_full()
        .gap(4.0)
        .child(
            canvas(shape)
                .key("five-min-graph-canvas")
                .label(label.to_string())
                .w_full()
                .h(62.0),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .child(
                    text(oldest_label)
                        .key("five-min-graph-age")
                        .font(type_small())
                        .color(fg_muted()),
                )
                .child(text("Now").font(type_small()).color(fg_muted())),
        )
}

fn sanitize_plain_hint(raw: &str) -> String {
    let mut s = raw.to_string();
    for term in ["NVAPI", "NVML", "SMBIOS", "WHEA", "PDH", "DXGI", "PawnIO"] {
        s = s.replace(term, "system");
    }
    s
}

fn health_check_cell(
    key: &'static str,
    label: &'static str,
    finding: Option<&SentinelFinding>,
    extra_issue: Option<(bool, String)>,
) -> El {
    let issue = finding
        .map(|f| {
            let critical = f.severity == SentinelSeverity::Critical;
            let raw = if f.fix_hint.is_empty() {
                f.title.clone()
            } else {
                format!("{} · {}", f.title, f.fix_hint)
            };
            (critical, sanitize_plain_hint(&raw))
        })
        .or(extra_issue);

    let (mark, line, tone) = match issue {
        Some((critical, msg)) => {
            let tone = if critical { bad() } else { warn() };
            (el().size(7.0, 7.0).radius(3.5).fill(tone), msg, tone)
        }
        None => (
            icon_check(13.0, good_color()),
            "Fine".to_string(),
            fg_muted(),
        ),
    };
    row()
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .py(6.0)
        .gap(9.0)
        .items_start()
        .child(el().size(14.0, 16.0).center().child(mark))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(label).font(type_control()).color(FG))
                .child(
                    text(line.clone())
                        .key(format!("{key}-line-{line}"))
                        .transition(swap())
                        .font(type_small())
                        .color(tone)
                        .w_full()
                        .wrap(),
                ),
        )
}

fn swap() -> Transition {
    Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK))
}

fn recheck_control(busy: bool) -> El {
    if busy {
        return row()
            .key("exo-ai-health-running")
            .transition(swap())
            .h(28.0)
            .gap(8.0)
            .center_y()
            .busy(true)
            .child(spinner("exo-ai-health-spin".into(), 12.0))
            .child(text("Checking").font(type_small()).color(fg_muted()));
    }
    menu_btn(
        "exo-ai-health-recheck".into(),
        "Check again",
        false,
        false,
        false,
    )
    .transition(swap())
    .on_press(|s: &mut AppState| s.refresh_hw_sensors_async())
}

fn health_extra_rows_view(s: &AppState) -> Option<El> {
    let ov_health = crate::pc_state::overview_health_items(s.pc.health.as_ref());
    if ov_health.is_empty() {
        return None;
    }
    let mut h_col = col()
        .key("exo-ai-health-rows")
        .w_full()
        .pt(4.0)
        .child(el().w_full().h(1.0).fill(float_line()));
    for item in ov_health {
        let ctrl = match item.key.as_str() {
            "gpupref" => {
                if item.applied && item.can_undo {
                    menu_btn("ov-hp-gpupref-undo".into(), "Undo", false, false, false)
                        .on_press(|s: &mut AppState| s.run_health_action("gpupref-undo"))
                } else if !item.applied {
                    menu_btn(
                        "ov-hp-gpupref".into(),
                        "Use the fast card",
                        true,
                        false,
                        false,
                    )
                    .on_press(|s: &mut AppState| s.run_health_action("gpupref"))
                } else {
                    row()
                }
            }
            "cpumicrocode" => {
                if let Some(url) = item.url.clone() {
                    menu_btn(
                        "ov-hp-cpumicrocode".into(),
                        "BIOS page",
                        false,
                        false,
                        false,
                    )
                    .on_press(move |s: &mut AppState| s.open_external_url(&url))
                } else {
                    row()
                }
            }
            "ryzenbranch" => menu_btn(
                "ov-hp-winupdate".into(),
                "Windows Update",
                false,
                false,
                false,
            )
            .on_press(|s: &mut AppState| s.run_health_action("winupdate")),
            "gpusched" => menu_btn(
                "ov-hp-gpusched".into(),
                "Open Settings",
                false,
                false,
                false,
            )
            .on_press(|s: &mut AppState| s.run_health_action("gpusched")),
            _ => row(),
        };
        h_col = h_col.child(
            row()
                .w_full()
                .py(8.0)
                .gap(12.0)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(item.label.clone()).font(type_control()).color(FG))
                        .children((!item.detail.is_empty()).then(|| {
                            text(item.detail.clone())
                                .font(type_small())
                                .color(warn())
                                .w_full()
                                .wrap()
                        })),
                )
                .child(ctrl),
        );
    }
    Some(h_col)
}

pub(crate) fn health_card_view(s: &AppState) -> El {
    let hw = &s.pc.hw_sensors_ui;
    let extra_rows = health_extra_rows_view(s);
    let health_detail = |key: &str| -> Option<String> {
        s.pc.health
            .as_ref()
            .and_then(|h| {
                h.items
                    .iter()
                    .find(|i| i.key == key && !i.applied && !i.current)
            })
            .map(|i| i.detail.clone())
            .filter(|d| !d.is_empty())
    };
    let mem_extra = health_detail("ramchannel")
        .or_else(|| health_detail("ram"))
        .map(|d| (false, d));
    let link_extra = health_detail("pcie").map(|d| (false, d));
    let drive_extra = s.pc.drives.as_ref().and_then(|dr| {
        dr.drives.iter().find_map(|d| {
            d.verdicts
                .iter()
                .find(|v| !v.key.starts_with("bypass:") && v.key != "ok")
                .map(|v| (v.bad, v.text.clone()))
        })
    });

    let Some(ref a) = hw.audit else {
        return exo_card("exo-ai-health-card")
            .gap(8.0)
            .child(card_head(
                card_title("exo-ai-health-title", "Health"),
                recheck_control(true),
            ))
            .child(
                row()
                    .key("exo-ai-health-checking")
                    .w_full()
                    .py(4.0)
                    .gap(8.0)
                    .center_y()
                    .busy(true)
                    .child(
                        text("Checking memory, drives, graphics link and stability")
                            .font(type_small())
                            .color(fg_muted())
                            .w_full()
                            .wrap(),
                    ),
            )
            .children(extra_rows);
    };

    let find = |kinds: &[SentinelKind]| {
        a.findings
            .iter()
            .filter(|f| kinds.contains(&f.kind))
            .max_by_key(|f| f.severity)
    };
    let mem_f = find(&[SentinelKind::XmpExpoOff, SentinelKind::SingleChannelRam]);
    let drv_f = find(&[
        SentinelKind::NvmeThrottling,
        SentinelKind::NvmeCriticalHealth,
    ]);
    let lnk_f = find(&[SentinelKind::PcieLinkDrop]);
    let stb_f = find(&[SentinelKind::WheaErrors, SentinelKind::GpuTdrBurst]);

    let issue_count = usize::from(mem_f.is_some() || mem_extra.is_some())
        + usize::from(drv_f.is_some() || drive_extra.is_some())
        + usize::from(lnk_f.is_some() || link_extra.is_some())
        + usize::from(stb_f.is_some());
    let any_critical = [mem_f, drv_f, lnk_f, stb_f]
        .into_iter()
        .flatten()
        .any(|f| f.severity == SentinelSeverity::Critical)
        || drive_extra.as_ref().is_some_and(|(bad, _)| *bad);

    let summary_word = match issue_count {
        0 => "All good".to_string(),
        1 => "1 issue".to_string(),
        n => format!("{n} issues"),
    };
    let summary_color = if issue_count == 0 {
        good_color()
    } else if any_critical {
        bad()
    } else {
        warn()
    };

    exo_card("exo-ai-health-card")
        .gap(6.0)
        .child(card_head(
            card_title("exo-ai-health-title", "Health"),
            row()
                .gap(10.0)
                .center_y()
                .child(
                    text(summary_word.clone())
                        .key(format!("exo-ai-health-summary-{summary_word}"))
                        .transition(swap())
                        .font(type_small())
                        .color(summary_color),
                )
                .child(recheck_control(hw.busy)),
        ))
        .child(el().w_full().h(1.0).fill(float_line()))
        .child(
            col()
                .key("exo-ai-health")
                .w_full()
                .pt(2.0)
                .child(
                    row()
                        .w_full()
                        .gap(16.0)
                        .items_start()
                        .child(health_check_cell(
                            "exo-ai-health-memory",
                            "Memory",
                            mem_f,
                            mem_extra,
                        ))
                        .child(health_check_cell(
                            "exo-ai-health-drives",
                            "Drives",
                            drv_f,
                            drive_extra,
                        )),
                )
                .child(
                    row()
                        .w_full()
                        .gap(16.0)
                        .items_start()
                        .child(health_check_cell(
                            "exo-ai-health-link",
                            "Graphics link",
                            lnk_f,
                            link_extra,
                        ))
                        .child(health_check_cell(
                            "exo-ai-health-stability",
                            "Stability",
                            stb_f,
                            None,
                        )),
                ),
        )
        .children(extra_rows)
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn health_view(s: &AppState) -> El {
    health_card_view(s)
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn graphics_drs_view(s: &AppState) -> El {
    let mut body = col().w_full();
    let Some(ref ov) = s.pc.hw_sensors_ui.gpu_overview else {
        return body.child(menu_row(
            "Graphics driver settings",
            Some("Current settings reported by your graphics driver".into()),
            None,
            status_badge("Idle".into(), BadgeTone::Neutral),
        ));
    };

    if let Some(ref drs) = ov.nvidia_drs {
        for item in drs.settings.iter().take(5) {
            body = body.child(menu_row(
                item.label,
                None,
                None,
                status_badge(
                    item.display_value.clone(),
                    if item.is_user_override {
                        BadgeTone::Good
                    } else {
                        BadgeTone::Neutral
                    },
                ),
            ));
        }
    }
    body
}

pub(crate) fn parse_process_table_top_app(buf: &[u8], base_addr: usize) -> Option<(String, f64)> {
    const NEXT_AT: usize = 0x00;
    const PRIVATE_WS_AT: usize = 0x08;
    const NAME_LEN_AT: usize = 0x38;
    const NAME_PTR_AT: usize = 0x40;
    const PID_AT: usize = 0x50;
    const ENTRY_SIZE: usize = 0x100;

    let mut totals: HashMap<String, u64> = HashMap::new();
    let mut offset = 0usize;
    for _ in 0..4096 {
        if offset + ENTRY_SIZE > buf.len() {
            break;
        }
        let next = u32::from_le_bytes(
            buf[offset + NEXT_AT..offset + NEXT_AT + 4]
                .try_into()
                .ok()?,
        ) as usize;
        let pid = usize::from_le_bytes(buf[offset + PID_AT..offset + PID_AT + 8].try_into().ok()?);
        let ws = u64::from_le_bytes(
            buf[offset + PRIVATE_WS_AT..offset + PRIVATE_WS_AT + 8]
                .try_into()
                .ok()?,
        );
        let name_bytes = u16::from_le_bytes(
            buf[offset + NAME_LEN_AT..offset + NAME_LEN_AT + 2]
                .try_into()
                .ok()?,
        ) as usize;
        let name_ptr = usize::from_le_bytes(
            buf[offset + NAME_PTR_AT..offset + NAME_PTR_AT + 8]
                .try_into()
                .ok()?,
        );

        if pid > 4
            && ws > 0
            && (2..=512).contains(&name_bytes)
            && name_ptr >= base_addr
            && let Some(rel) = name_ptr.checked_sub(base_addr)
            && rel + name_bytes <= buf.len()
        {
            let slice = &buf[rel..rel + name_bytes];
            let units: Vec<u16> = slice
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            let raw = String::from_utf16_lossy(&units);
            let friendly = friendly_app_name(&raw);
            if !friendly.is_empty() {
                *totals.entry(friendly).or_insert(0) += ws;
            }
        }

        if next == 0 || offset.checked_add(next).is_none_or(|n| n >= buf.len()) {
            break;
        }
        offset += next;
    }

    totals
        .into_iter()
        .max_by_key(|(_, bytes)| *bytes)
        .map(|(name, bytes)| (name, bytes as f64 / (1024.0 * 1024.0 * 1024.0)))
}

fn friendly_app_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let base = trimmed
        .strip_suffix(".exe")
        .or_else(|| trimmed.strip_suffix(".EXE"))
        .unwrap_or(trimmed);
    let lower = base.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "" | "system" | "idle" | "memory compression" | "registry" | "svchost" | "dwm"
    ) {
        return String::new();
    }
    match lower.as_str() {
        "chrome" => "Chrome".into(),
        "msedge" | "msedgewebview2" => "Edge".into(),
        "firefox" => "Firefox".into(),
        "brave" => "Brave".into(),
        "opera" => "Opera".into(),
        "discord" | "discordptb" | "discordcanary" => "Discord".into(),
        "steam" | "steamwebhelper" => "Steam".into(),
        "obs64" | "obs32" => "OBS".into(),
        "spotify" => "Spotify".into(),
        "code" => "VS Code".into(),
        "exolauncher" | "exo-ui" => "Exo".into(),
        _ => {
            let mut chars = base.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

#[cfg(windows)]
mod win_live_sampler {
    use super::{LiveTelemetrySample, parse_process_table_top_app};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    type PdhHQuery = *mut c_void;
    type PdhHCounter = *mut c_void;

    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
    const PDH_MORE_DATA: i32 = 0x8000_07D2_u32 as i32;
    const ENUM_CURRENT_SETTINGS: u32 = 0xFFFF_FFFF;
    const SYSTEM_PROCESS_INFORMATION: u32 = 5;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
    const PROCESSOR_INFORMATION: u32 = 11;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        fn as_u64(self) -> u64 {
            (u64::from(self.high) << 32) | u64::from(self.low)
        }
    }

    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct SystemInfo {
        oem_id: u32,
        page_size: u32,
        min_addr: usize,
        max_addr: usize,
        active_mask: usize,
        number_of_processors: u32,
        processor_type: u32,
        allocation_granularity: u32,
        processor_level: u16,
        processor_revision: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct ProcessorPowerInformation {
        number: u32,
        max_mhz: u32,
        current_mhz: u32,
        mhz_limit: u32,
        max_idle_state: u32,
        current_idle_state: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct PdhFmtCounterValue {
        c_status: u32,
        _pad: u32,
        double_value: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PdhFmtCounterValueItemW {
        sz_name: *const u16,
        fmt_value: PdhFmtCounterValue,
    }

    #[repr(C)]
    pub(super) struct DevModeW {
        dm_device_name: [u16; 32],
        dm_spec_version: u16,
        dm_driver_version: u16,
        dm_size: u16,
        dm_driver_extra: u16,
        dm_fields: u32,
        dm_position_x: i32,
        dm_position_y: i32,
        dm_display_orientation: u32,
        dm_display_fixed_output: u32,
        dm_color: i16,
        dm_duplex: i16,
        dm_y_resolution: i16,
        dm_tt_option: i16,
        dm_collate: i16,
        dm_form_name: [u16; 32],
        dm_log_pixels: u16,
        dm_bits_per_pel: u32,
        dm_pels_width: u32,
        dm_pels_height: u32,
        dm_display_flags: u32,
        dm_display_frequency: u32,
        dm_icm_method: u32,
        dm_icm_intent: u32,
        dm_media_type: u32,
        dm_dither_type: u32,
        dm_reserved1: u32,
        dm_reserved2: u32,
        dm_panning_width: u32,
        dm_panning_height: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct MibIpForwardRow {
        dest: u32,
        mask: u32,
        policy: u32,
        next_hop: u32,
        if_index: u32,
        route_type: u32,
        proto: u32,
        age: u32,
        next_hop_as: u32,
        metric1: u32,
        metric2: u32,
        metric3: u32,
        metric4: u32,
        metric5: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct IpOptionInformation {
        ttl: u8,
        tos: u8,
        flags: u8,
        options_size: u8,
        options_data: *mut u8,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct IcmpEchoReply {
        address: u32,
        status: u32,
        round_trip_time: u32,
        data_size: u16,
        reserved: u16,
        data: *mut c_void,
        options: IpOptionInformation,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
        fn GetSystemInfo(info: *mut SystemInfo);
        fn GetDiskFreeSpaceExW(
            dir: *const u16,
            free_avail: *mut u64,
            total_bytes: *mut u64,
            total_free: *mut u64,
        ) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(
            class: u32,
            info: *mut c_void,
            len: u32,
            ret_len: *mut u32,
        ) -> i32;
    }

    #[link(name = "powrprof")]
    unsafe extern "system" {
        fn CallNtPowerInformation(
            info_level: u32,
            in_buf: *const c_void,
            in_len: u32,
            out_buf: *mut c_void,
            out_len: u32,
        ) -> i32;
    }

    #[link(name = "pdh")]
    unsafe extern "system" {
        fn PdhOpenQueryW(data_source: *const u16, user_data: usize, query: *mut PdhHQuery) -> i32;
        fn PdhAddEnglishCounterW(
            query: PdhHQuery,
            full_path: *const u16,
            user_data: usize,
            counter: *mut PdhHCounter,
        ) -> i32;
        fn PdhCollectQueryData(query: PdhHQuery) -> i32;
        fn PdhGetFormattedCounterValue(
            counter: PdhHCounter,
            format: u32,
            counter_type: *mut u32,
            value: *mut PdhFmtCounterValue,
        ) -> i32;
        fn PdhGetFormattedCounterArrayW(
            counter: PdhHCounter,
            format: u32,
            buf_size: *mut u32,
            item_count: *mut u32,
            item_buf: *mut PdhFmtCounterValueItemW,
        ) -> i32;
        fn PdhCloseQuery(query: PdhHQuery) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplaySettingsW(
            device_name: *const u16,
            mode_num: u32,
            dev_mode: *mut DevModeW,
        ) -> i32;
    }

    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetIpForwardTable(table: *mut u8, size: *mut u32, order: i32) -> u32;
        fn IcmpCreateFile() -> *mut c_void;
        fn IcmpCloseHandle(handle: *mut c_void) -> i32;
        fn IcmpSendEcho(
            icmp_handle: *mut c_void,
            dest_addr: u32,
            req_data: *const c_void,
            req_size: u16,
            req_opts: *const c_void,
            reply_buf: *mut c_void,
            reply_size: u32,
            timeout: u32,
        ) -> u32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn pdh_add(query: PdhHQuery, path: &str) -> Option<PdhHCounter> {
        let mut h: PdhHCounter = std::ptr::null_mut();
        let w = wide(path);
        let st = unsafe { PdhAddEnglishCounterW(query, w.as_ptr(), 0, &mut h) };
        if st == 0 && !h.is_null() {
            Some(h)
        } else {
            None
        }
    }

    unsafe fn pdh_read_scalar(counter: Option<PdhHCounter>) -> Option<f64> {
        let c = counter?;
        let mut val = PdhFmtCounterValue::default();
        let st = unsafe {
            PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut val)
        };
        if st == 0 && val.c_status == 0 && val.double_value.is_finite() {
            Some(val.double_value)
        } else {
            None
        }
    }

    unsafe fn pdh_read_array(counter: Option<PdhHCounter>) -> Vec<(String, f64)> {
        let Some(c) = counter else {
            return Vec::new();
        };
        let mut bytes: u32 = 0;
        let mut count: u32 = 0;
        let st = unsafe {
            PdhGetFormattedCounterArrayW(
                c,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if st != PDH_MORE_DATA || bytes == 0 || bytes > 2 * 1024 * 1024 {
            return Vec::new();
        }
        let mut raw = vec![0u8; bytes as usize];
        let st2 = unsafe {
            PdhGetFormattedCounterArrayW(
                c,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                raw.as_mut_ptr().cast::<PdhFmtCounterValueItemW>(),
            )
        };
        if st2 != 0 || count == 0 {
            return Vec::new();
        }
        let items = unsafe {
            std::slice::from_raw_parts(
                raw.as_ptr().cast::<PdhFmtCounterValueItemW>(),
                count as usize,
            )
        };
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            if item.fmt_value.c_status != 0 || !item.fmt_value.double_value.is_finite() {
                continue;
            }
            let name = if item.sz_name.is_null() {
                String::new()
            } else {
                let mut len = 0usize;
                while len < 260 && unsafe { *item.sz_name.add(len) } != 0 {
                    len += 1;
                }
                let slice = unsafe { std::slice::from_raw_parts(item.sz_name, len) };
                String::from_utf16_lossy(slice)
            };
            out.push((name, item.fmt_value.double_value));
        }
        out
    }

    fn read_cpu_base_and_current_mhz(logical_cpus: usize) -> (Option<f64>, Option<f64>) {
        if logical_cpus == 0 {
            return (None, None);
        }
        let mut buf = vec![ProcessorPowerInformation::default(); logical_cpus];
        let bytes = (buf.len() * std::mem::size_of::<ProcessorPowerInformation>()) as u32;
        let st = unsafe {
            CallNtPowerInformation(
                PROCESSOR_INFORMATION,
                std::ptr::null(),
                0,
                buf.as_mut_ptr().cast::<c_void>(),
                bytes,
            )
        };
        if st != 0 {
            return (None, None);
        }
        let max_mhz = buf.iter().map(|p| p.max_mhz).max().filter(|&m| m > 0);
        let cur_mhz = buf.iter().map(|p| p.current_mhz).max().filter(|&m| m > 0);
        (max_mhz.map(f64::from), cur_mhz.map(f64::from))
    }

    fn read_memory_gb() -> (Option<f64>, Option<f64>) {
        let mut ms = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if unsafe { GlobalMemoryStatusEx(&mut ms) } != 0 && ms.ull_total_phys > 0 {
            let total = ms.ull_total_phys as f64 / (1024.0 * 1024.0 * 1024.0);
            let used = ms.ull_total_phys.saturating_sub(ms.ull_avail_phys) as f64
                / (1024.0 * 1024.0 * 1024.0);
            (Some(used), Some(total))
        } else {
            (None, None)
        }
    }

    fn read_top_mem_app(scratch: &mut Vec<u8>) -> Option<(String, f64)> {
        if scratch.len() < 512 * 1024 {
            scratch.resize(512 * 1024, 0);
        }
        for _ in 0..4 {
            let mut needed: u32 = 0;
            let st = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_PROCESS_INFORMATION,
                    scratch.as_mut_ptr().cast::<c_void>(),
                    scratch.len() as u32,
                    &mut needed,
                )
            };
            if st == STATUS_INFO_LENGTH_MISMATCH {
                let next = (needed as usize)
                    .max(scratch.len())
                    .saturating_add(64 * 1024);
                if next > 16 * 1024 * 1024 {
                    return None;
                }
                scratch.resize(next, 0);
                continue;
            }
            if st < 0 || needed == 0 {
                return None;
            }
            let valid = (needed as usize).min(scratch.len());
            let base = scratch.as_ptr() as usize;
            return parse_process_table_top_app(&scratch[..valid], base);
        }
        None
    }

    fn read_c_drive_gb() -> (Option<f64>, Option<f64>) {
        let root = wide("C:\\");
        let mut avail: u64 = 0;
        let mut total: u64 = 0;
        let mut free: u64 = 0;
        if unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut avail, &mut total, &mut free) } != 0
            && total > 0
        {
            const GB: f64 = 1024.0 * 1024.0 * 1024.0;
            (Some(avail as f64 / GB), Some(total as f64 / GB))
        } else {
            (None, None)
        }
    }

    fn read_display_mode() -> (Option<u32>, Option<u32>, Option<u32>) {
        let mut dm: DevModeW = unsafe { std::mem::zeroed() };
        dm.dm_size = std::mem::size_of::<DevModeW>() as u16;
        if unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) } != 0
            && dm.dm_pels_width > 0
            && dm.dm_pels_height > 0
        {
            let hz = (dm.dm_display_frequency > 1).then_some(dm.dm_display_frequency);
            (Some(dm.dm_pels_width), Some(dm.dm_pels_height), hz)
        } else {
            (None, None, None)
        }
    }

    fn is_local_gateway_ipv4(ip_le: u32) -> bool {
        let b = ip_le.to_le_bytes();
        b[0] == 10
            || (b[0] == 172 && (16..=31).contains(&b[1]))
            || (b[0] == 192 && b[1] == 168)
            || (b[0] == 169 && b[1] == 254)
    }

    fn read_gateway_latency_ms() -> Option<f64> {
        let mut size: u32 = 0;
        let _ = unsafe { GetIpForwardTable(std::ptr::null_mut(), &mut size, 0) };
        if !(4..=1024 * 1024).contains(&size) {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if unsafe { GetIpForwardTable(buf.as_mut_ptr(), &mut size, 0) } != 0 {
            return None;
        }
        let count = u32::from_le_bytes(buf[0..4].try_into().ok()?) as usize;
        let row_sz = std::mem::size_of::<MibIpForwardRow>();
        let mut best: Option<(u32, u32)> = None;
        for i in 0..count {
            let off = 4 + i * row_sz;
            if off + row_sz > buf.len() {
                break;
            }
            let r = unsafe {
                std::ptr::read_unaligned(buf.as_ptr().add(off).cast::<MibIpForwardRow>())
            };
            if r.dest == 0 && r.mask == 0 && r.next_hop != 0 && is_local_gateway_ipv4(r.next_hop) {
                match best {
                    None => best = Some((r.metric1, r.next_hop)),
                    Some((m, _)) if r.metric1 < m => best = Some((r.metric1, r.next_hop)),
                    _ => {}
                }
            }
        }
        let (_, gw) = best?;
        let handle = unsafe { IcmpCreateFile() };
        if handle.is_null() || handle as isize == -1 {
            return None;
        }
        let payload = [0u8; 8];
        let mut reply_buf = vec![0u8; std::mem::size_of::<IcmpEchoReply>() + payload.len() + 32];
        let replies = unsafe {
            IcmpSendEcho(
                handle,
                gw,
                payload.as_ptr().cast::<c_void>(),
                payload.len() as u16,
                std::ptr::null(),
                reply_buf.as_mut_ptr().cast::<c_void>(),
                reply_buf.len() as u32,
                80,
            )
        };
        unsafe { IcmpCloseHandle(handle) };
        if replies == 0 {
            return None;
        }
        let rep = unsafe { std::ptr::read_unaligned(reply_buf.as_ptr().cast::<IcmpEchoReply>()) };
        if rep.status == 0 {
            Some(f64::from(rep.round_trip_time))
        } else {
            None
        }
    }

    #[cfg(test)]
    pub(super) fn devmode_size_for_test() -> usize {
        std::mem::size_of::<DevModeW>()
    }

    pub(super) fn run_loop(
        stop: Arc<AtomicBool>,
        interval_ms: Arc<AtomicU64>,
        pending: Arc<Mutex<Option<LiveTelemetrySample>>>,
        waker: Option<Arc<dyn Fn() + Send + Sync>>,
    ) {
        let mut sys_info = SystemInfo::default();
        unsafe { GetSystemInfo(&mut sys_info) };
        let logical_cpus = (sys_info.number_of_processors as usize).clamp(1, 256);

        let mut query: PdhHQuery = std::ptr::null_mut();
        let query_ok = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) == 0 };
        let (c_cpu_perf, c_cpu_temp, c_disk_r, c_disk_w, c_net_rx, c_net_tx, c_net_bw) = if query_ok
        {
            unsafe {
                (
                    pdh_add(
                        query,
                        "\\Processor Information(_Total)\\% Processor Performance",
                    ),
                    pdh_add(query, "\\Thermal Zone Information(*)\\Temperature"),
                    pdh_add(query, "\\PhysicalDisk(_Total)\\Disk Read Bytes/sec"),
                    pdh_add(query, "\\PhysicalDisk(_Total)\\Disk Write Bytes/sec"),
                    pdh_add(query, "\\Network Interface(*)\\Bytes Received/sec"),
                    pdh_add(query, "\\Network Interface(*)\\Bytes Sent/sec"),
                    pdh_add(query, "\\Network Interface(*)\\Current Bandwidth"),
                )
            }
        } else {
            (None, None, None, None, None, None, None)
        };
        if query_ok {
            unsafe {
                let _ = PdhCollectQueryData(query);
            }
        }

        let mut prev_idle = FileTime::default();
        let mut prev_kernel = FileTime::default();
        let mut prev_user = FileTime::default();
        let mut has_prev_times =
            unsafe { GetSystemTimes(&mut prev_idle, &mut prev_kernel, &mut prev_user) != 0 };
        let mut proc_scratch: Vec<u8> = Vec::new();
        let mut cached_gw_ms: Option<f64> = None;
        let mut cached_top_mem: Option<(String, f64)> = None;
        let mut cached_drive_space: (Option<f64>, Option<f64>) = (None, None);
        let mut cached_display: (Option<u32>, Option<u32>, Option<u32>) = (None, None, None);
        let mut cached_net_link_mbps: Option<f64> = None;
        let mut tick_idx: u64 = 0;

        while !stop.load(Ordering::Acquire) {
            let sleep_ms = interval_ms.load(Ordering::Acquire).clamp(500, 5000);
            let mut waited = 0u64;
            while waited < sleep_ms && !stop.load(Ordering::Acquire) {
                let step = (sleep_ms - waited).min(150);
                std::thread::sleep(Duration::from_millis(step));
                waited += step;
            }
            if stop.load(Ordering::Acquire) {
                break;
            }

            let mut sample = LiveTelemetrySample::default();

            let mut idle = FileTime::default();
            let mut kernel = FileTime::default();
            let mut user = FileTime::default();
            if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 } {
                if has_prev_times {
                    let di = idle.as_u64().saturating_sub(prev_idle.as_u64());
                    let dk = kernel.as_u64().saturating_sub(prev_kernel.as_u64());
                    let du = user.as_u64().saturating_sub(prev_user.as_u64());
                    let total = dk.saturating_add(du);
                    if total > 0 {
                        let busy = total.saturating_sub(di);
                        sample.cpu_load_pct =
                            Some((busy as f64 / total as f64 * 100.0).clamp(0.0, 100.0));
                    }
                }
                prev_idle = idle;
                prev_kernel = kernel;
                prev_user = user;
                has_prev_times = true;
            }

            let (max_mhz, cur_mhz) = read_cpu_base_and_current_mhz(logical_cpus);
            if query_ok && unsafe { PdhCollectQueryData(query) == 0 } {
                let perf_pct = unsafe { pdh_read_scalar(c_cpu_perf) };
                sample.cpu_clock_ghz = match (max_mhz, perf_pct, cur_mhz) {
                    (Some(base), Some(pct), _) if pct > 5.0 => {
                        Some((base * (pct / 100.0)) / 1000.0)
                    }
                    (_, _, Some(cur)) => Some(cur / 1000.0),
                    (Some(base), _, _) => Some(base / 1000.0),
                    _ => None,
                };

                let temps = unsafe { pdh_read_array(c_cpu_temp) };
                sample.cpu_temp_c = temps
                    .into_iter()
                    .map(|(_, k)| k - 273.15)
                    .filter(|&c| (18.0..=115.0).contains(&c) && (c - 27.85).abs() > 0.15)
                    .reduce(f64::max);

                sample.drive_read_mbs =
                    unsafe { pdh_read_scalar(c_disk_r) }.map(|b| (b / 1_048_576.0).max(0.0));
                sample.drive_write_mbs =
                    unsafe { pdh_read_scalar(c_disk_w) }.map(|b| (b / 1_048_576.0).max(0.0));

                let is_real_nic = |name: &str| {
                    let l = name.to_ascii_lowercase();
                    !l.contains("loopback") && !l.contains("isatap") && !l.contains("teredo")
                };
                let rx_sum: f64 = unsafe { pdh_read_array(c_net_rx) }
                    .into_iter()
                    .filter(|(n, _)| is_real_nic(n))
                    .map(|(_, v)| v.max(0.0))
                    .sum();
                let tx_sum: f64 = unsafe { pdh_read_array(c_net_tx) }
                    .into_iter()
                    .filter(|(n, _)| is_real_nic(n))
                    .map(|(_, v)| v.max(0.0))
                    .sum();
                sample.net_down_mbps = Some(rx_sum * 8.0 / 1_000_000.0);
                sample.net_up_mbps = Some(tx_sum * 8.0 / 1_000_000.0);
                if tick_idx.is_multiple_of(5) || cached_net_link_mbps.is_none() {
                    cached_net_link_mbps = unsafe { pdh_read_array(c_net_bw) }
                        .into_iter()
                        .filter(|(n, _)| is_real_nic(n))
                        .map(|(_, bps)| bps / 1_000_000.0)
                        .filter(|&m| m > 0.0)
                        .reduce(f64::max);
                }
                sample.net_link_mbps = cached_net_link_mbps;
            } else if let Some(cur) = cur_mhz.or(max_mhz) {
                sample.cpu_clock_ghz = Some(cur / 1000.0);
            }

            let (mem_used, mem_total) = read_memory_gb();
            sample.mem_used_gb = mem_used;
            sample.mem_total_gb = mem_total;

            if tick_idx.is_multiple_of(5) {
                cached_top_mem = read_top_mem_app(&mut proc_scratch);
                cached_drive_space = read_c_drive_gb();
                cached_display = read_display_mode();
                cached_gw_ms = read_gateway_latency_ms();
            }
            sample.mem_top_app = cached_top_mem.clone();
            sample.drive_free_gb = cached_drive_space.0;
            sample.drive_total_gb = cached_drive_space.1;
            sample.display_width = cached_display.0;
            sample.display_height = cached_display.1;
            sample.display_hz = cached_display.2;
            sample.net_gateway_ms = cached_gw_ms;
            tick_idx = tick_idx.wrapping_add(1);

            if let Ok(mut g) = pending.lock() {
                *g = Some(sample);
            }
            if let Some(ref w) = waker {
                w();
            }
        }

        if query_ok {
            unsafe {
                let _ = PdhCloseQuery(query);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_sensors::nvme_smart::NvmeDriveHealth;
    use exo_sensors::pawnio_imc::PawnIoStatus;
    use exo_sensors::sentinel::evaluate_sentinel;
    use exo_sensors::smbios::{DimmInfo, SmbiosReport};
    use exo_sensors::whea::StabilityEventSummary;

    #[test]
    fn hw_sensors_adaptive_poll_mode_is_zero_when_hidden() {
        assert_eq!(PollMode::resolve(false, false), PollMode::Hidden);
        assert_eq!(PollMode::resolve(true, false), PollMode::RoomActive);
        assert_eq!(PollMode::resolve(false, true), PollMode::GamingBackground);
    }

    #[test]
    fn live_sampling_gates_on_room_focus_and_gaming_rate() {
        assert_eq!(live_sample_interval(Room::ExoAi, true, false), Some(1.0));
        assert_eq!(live_sample_interval(Room::ExoAi, true, true), Some(2.0));
        assert_eq!(live_sample_interval(Room::ExoAi, false, false), None);
        assert_eq!(live_sample_interval(Room::ExoAi, false, true), None);
        assert_eq!(live_sample_interval(Room::Library, true, false), None);
        assert_eq!(live_sample_interval(Room::Library, true, true), None);

        let mut s = AppState::with_demo_games();
        s.pc.hw_sensors_ui.live.disable_os_sampler = true;
        s.room = Room::ExoAi;
        s.chrome.window_focused = true;
        for g in &mut s.games {
            g.is_running = false;
        }
        s.tick_hw_sensors_with_tx(1.0, None);
        assert!(s.pc.hw_sensors_ui.live.sampling_active);
        assert_eq!(s.pc.hw_sensors_ui.live.active_interval_secs, Some(1.0));

        s.games[0].is_running = true;
        s.tick_hw_sensors_with_tx(2.0, None);
        assert!(s.pc.hw_sensors_ui.live.sampling_active);
        assert_eq!(s.pc.hw_sensors_ui.live.active_interval_secs, Some(2.0));

        s.chrome.window_focused = false;
        s.tick_hw_sensors_with_tx(3.0, None);
        assert!(!s.pc.hw_sensors_ui.live.sampling_active);
        assert_eq!(s.pc.hw_sensors_ui.live.active_interval_secs, None);

        s.chrome.window_focused = true;
        s.room = Room::Library;
        s.tick_hw_sensors_with_tx(4.0, None);
        assert!(!s.pc.hw_sensors_ui.live.sampling_active);
        assert_eq!(s.pc.hw_sensors_ui.live.active_interval_secs, None);
    }

    #[test]
    fn live_ring_buffer_is_fixed_capacity_and_preserves_order() {
        let mut ring: LiveRing<4> = LiveRing::new();
        assert!(ring.is_empty());
        for i in 1..=6 {
            ring.push(Some(i as f64));
        }
        assert_eq!(ring.len(), 4);
        assert_eq!(
            ring.recent(4),
            vec![Some(3.0), Some(4.0), Some(5.0), Some(6.0)]
        );
        assert_eq!(ring.recent(2), vec![Some(5.0), Some(6.0)]);
        let mut out = [None; 6];
        ring.recent_into(&mut out);
        assert_eq!(
            out,
            [None, None, Some(3.0), Some(4.0), Some(5.0), Some(6.0)]
        );
    }

    #[test]
    fn process_table_parser_aggregates_top_memory_app_safely() {
        let mut buf = vec![0u8; 0x300];
        let base = buf.as_ptr() as usize;
        let chrome_utf16: Vec<u16> = "chrome.exe".encode_utf16().collect();
        let name_off = 0x240usize;
        for (i, u) in chrome_utf16.iter().enumerate() {
            buf[name_off + i * 2..name_off + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }
        let name_ptr = base + name_off;
        let name_len = (chrome_utf16.len() * 2) as u16;
        let ws1 = 2u64 * 1024 * 1024 * 1024;
        let ws2 = 1u64 * 1024 * 1024 * 1024;

        buf[0x00..0x04].copy_from_slice(&0x100u32.to_le_bytes());
        buf[0x08..0x10].copy_from_slice(&ws1.to_le_bytes());
        buf[0x38..0x3A].copy_from_slice(&name_len.to_le_bytes());
        buf[0x40..0x48].copy_from_slice(&name_ptr.to_le_bytes());
        buf[0x50..0x58].copy_from_slice(&1234usize.to_le_bytes());

        buf[0x100..0x104].copy_from_slice(&0u32.to_le_bytes());
        buf[0x108..0x110].copy_from_slice(&ws2.to_le_bytes());
        buf[0x138..0x13A].copy_from_slice(&name_len.to_le_bytes());
        buf[0x140..0x148].copy_from_slice(&name_ptr.to_le_bytes());
        buf[0x150..0x158].copy_from_slice(&5678usize.to_le_bytes());

        let top = parse_process_table_top_app(&buf, base).expect("top app");
        assert_eq!(top.0, "Chrome");
        assert!((top.1 - 3.0).abs() < 0.01);
    }

    #[cfg(windows)]
    #[test]
    fn windows_devmode_size_matches_win32_sdk() {
        assert_eq!(win_live_sampler::devmode_size_for_test(), 220);
    }

    #[test]
    fn hw_sensors_card_renders_sentinel_findings_and_drs_readout() {
        let mut s = AppState::with_demo_games();
        let smbios = SmbiosReport {
            dimms: vec![DimmInfo {
                size_mb: 16384,
                speed_mts: 6000,
                configured_mts: 4800,
                form_factor: 0x09,
                memory_type: "DDR5".into(),
                device_locator: "DIMM_A2".into(),
                bank_locator: "Channel A".into(),
            }],
            ..Default::default()
        };
        let drives = vec![NvmeDriveHealth {
            disk_number: 0,
            model: "Samsung 990 PRO".into(),
            is_nvme: true,
            temp_c: Some(44),
            warn_temp_c: Some(75),
            critical_temp_c: Some(85),
            life_used_pct: Some(2),
            spare_pct: Some(100),
            spare_threshold_pct: Some(10),
            critical_warning: 0,
            media_errors: 0,
            unsafe_shutdowns: 0,
            throttle_events: 0,
            throttle_seconds: 0,
        }];
        let stab = StabilityEventSummary::default();
        let findings = evaluate_sentinel(Some(&smbios), None, &drives, &stab);
        s.pc.hw_sensors_ui.audit = Some(HardwareAudit {
            audit_duration_ms: 14.2,
            smbios: Some(smbios),
            gpu: None,
            drives,
            stability_24h: stab,
            pawnio: PawnIoStatus {
                installed: false,
                dll_loadable: false,
                note: "Optional sensor support isn’t installed".into(),
                timings: None,
            },
            findings,
        });
        let _ = health_view(&s);
        let _ = graphics_drs_view(&s);
    }

    #[test]
    fn pcie_link_label_uses_max_capability_and_never_reports_idle_gen1() {
        assert_eq!(
            format_pcie_link_label(Some(1), Some(4), Some(16), Some(16)).as_deref(),
            Some("PCIe 4.0 x16")
        );
        assert_eq!(
            format_pcie_link_label(Some(1), None, Some(16), None).as_deref(),
            Some("PCIe x16")
        );
        assert_eq!(
            format_pcie_link_label(Some(1), Some(4), Some(8), Some(16)).as_deref(),
            Some("Reduced · PCIe 4.0 x8 (supports x16)")
        );
    }

    #[test]
    fn live_sparkline_waits_for_five_points_and_leaves_gaps_blank() {
        let bindings = LiveTileBindings::new("—");
        let mut ring = LiveRing::<LIVE_HISTORY_CAP>::new();
        for i in 0..4 {
            ring.push(Some(20.0 + i as f64 * 10.0));
        }
        bindings.apply_spark(&ring, Some(100.0), 10.0);
        assert!(
            bindings
                .spark_offsets
                .iter()
                .all(|slot| (slot.get()[1] - LIVE_SPARK_H).abs() < 0.01),
            "sparkline must stay hidden until at least {MIN_LIVE_SPARK_POINTS} valid points exist"
        );

        ring.push(None);
        ring.push(Some(70.0));
        bindings.apply_spark(&ring, Some(100.0), 10.0);
        let len = bindings.spark_offsets.len();
        assert!(
            bindings.spark_offsets[len - 1].get()[1] < LIVE_SPARK_H - 1.0,
            "newest valid point should draw once 5 points exist"
        );
        assert!(
            (bindings.spark_offsets[len - 2].get()[1] - LIVE_SPARK_H).abs() < 0.01,
            "None gap must stay completely blank rather than drawing a stub"
        );
    }

    #[test]
    fn exo_ai_chart_labels_real_oldest_sample_age_and_spans_available_samples() {
        assert_eq!(format_chart_age(1), "1 s ago");
        assert_eq!(format_chart_age(44), "44 s ago");
        assert_eq!(format_chart_age(70), "1 min 10 s ago");
        assert_eq!(format_chart_age(300), "5 min ago");

        let partial: Vec<Option<f64>> = (0..45).map(|i| Some(20.0 + (i as f64) * 0.5)).collect();
        let mut rt = rune::Runtime::new(
            partial,
            |series, _| {
                five_min_graph_view(
                    series,
                    "Processor load",
                    (0.0, 100.0),
                    LiveTone::Normal,
                    1.0,
                )
            },
            (400.0, 160.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("44 s ago"),
            "partial chart must label the real age of the oldest sample: {a11y}"
        );
        assert!(
            !a11y.contains("5 min ago"),
            "partial chart must not claim 5 min ago when only 45s of samples exist: {a11y}"
        );

        let full: Vec<Option<f64>> = (0..301).map(|i| Some(30.0 + (i % 20) as f64)).collect();
        let mut rt_full = rune::Runtime::new(
            full,
            |series, _| {
                five_min_graph_view(
                    series,
                    "Processor load",
                    (0.0, 100.0),
                    LiveTone::Normal,
                    1.0,
                )
            },
            (400.0, 160.0),
            rune::Env::new(true, 1.0),
        );
        rt_full.frame(0.0);
        assert!(rt_full.a11y_json().contains("5 min ago"));
    }
}
