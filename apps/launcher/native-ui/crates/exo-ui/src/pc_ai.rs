use crate::hw_sensors::{LIVE_SPARK_H, LIVE_SPARK_LEN, LiveTileBindings};
use crate::pc_menus::{driver_row_view, menu_btn, menu_btn_builder};
use crate::pc_state::{
    AutoTuneStageStatus, PcPartMenu, PcTab, compute_initial_auto_tune_stages,
    count_pending_auto_tune, trim_stop,
};
use crate::pc_storage::{exo_ai_storage_view, format_gb_short};
use crate::shaders_board::{
    SHADER_COMPILE_UNAVAILABLE, SHADER_NOTHING_TO_COMPILE, SHADER_PROGRESS_BAR_H,
    SHADER_STALLED_LINE, SHADER_WAITING_LINE, ShaderGameOutcome, plain_shader_words,
    shader_count_label,
};
use crate::state::{AppState, HostStatus, title_hue};
use exo_kit::{
    ACTIVITY_PERIOD, BG, BadgeTone, Btn, FG, GAP, PAGE_GUTTER, PRESS_SCALE, PRIMARY_FG,
    RADIUS_CARD, RADIUS_PANEL, RADIUS_PILL, SPRING_BASE, SPRING_MOVE, SPRING_PRESS, SPRING_QUICK,
    SPRING_SMOOTH, STAGGER_STEP, TITLEBAR_HEIGHT, art_ring, bad, card_border, fg_faint, fg_muted,
    float_line, glass_rim, glass_still_control_fill, good, hover_fill, icon_check,
    icon_chevron_right, icon_cpu, icon_gamepad, icon_hard_drive, icon_link, icon_monitor,
    icon_server, icon_zap, pressed_fill, primary_button, progress_bar, scaled, scrim_fill,
    selected_fill, status_badge, subtle_fill, surface_card, track_fill, type_body, type_control,
    type_page, type_section, type_small, type_title, warn,
};
use exo_rpc::{DriverEntry, RuntimeItem, RuntimesProgress, TunePart};
use rune::{
    Cursor, El, LoopSpec, MotionIntent, ScrollSpec, SpringPair, SurfaceFit, TextStyle, Transition,
    col, el, oklch, row, text,
};
use serde_json::json;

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

fn is_numeric_token(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| c.is_ascii_digit() || c == '.')
        && s.chars().any(|c| c.is_ascii_digit())
}

pub(crate) fn short_drive_model(raw: &str) -> String {
    let cleaned = strip_trademarks(raw);
    let mut parts = Vec::new();
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        let lower = t.to_ascii_lowercase();
        if lower == "with" && i + 1 < tokens.len() && tokens[i + 1].eq_ignore_ascii_case("heatsink")
        {
            i += 2;
            continue;
        }
        if lower == "solid"
            && i + 2 < tokens.len()
            && tokens[i + 1].eq_ignore_ascii_case("state")
            && tokens[i + 2].eq_ignore_ascii_case("drive")
        {
            i += 3;
            continue;
        }
        if matches!(lower.as_str(), "ssd" | "nvme" | "m.2" | "series") {
            i += 1;
            continue;
        }
        if (lower.ends_with("tb") || lower.ends_with("gb"))
            && lower.len() > 2
            && is_numeric_token(&lower[..lower.len() - 2])
        {
            i += 1;
            continue;
        }
        if is_numeric_token(&lower)
            && i + 1 < tokens.len()
            && matches!(tokens[i + 1].to_ascii_lowercase().as_str(), "tb" | "gb")
        {
            i += 2;
            continue;
        }
        parts.push(t);
        i += 1;
    }
    if parts.is_empty() {
        cleaned.trim().to_string()
    } else {
        parts.join(" ")
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn short_windows_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let base = if lower.starts_with("windows 11") {
        Some("Windows 11")
    } else if lower.starts_with("windows 10") {
        Some("Windows 10")
    } else {
        None
    };
    match base {
        Some(name) if lower.contains("insider") => format!("{name} Insider"),
        Some(name) => name.to_string(),
        None => trimmed.to_string(),
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn format_windows_label(about: Option<&exo_rpc::SystemAbout>) -> String {
    let name = about
        .and_then(|a| a.windows.as_deref())
        .map(short_windows_name)
        .filter(|s| !s.is_empty());
    let version = about
        .and_then(|a| a.windows_version.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match (name, version) {
        (Some(w), Some(v)) => format!("{w} {v}"),
        (Some(w), None) => w,
        _ => about
            .and_then(|a| a.os.as_deref())
            .map(short_windows_name)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Windows 11".into()),
    }
}

const SHADER_ROUGH: f64 = 1.5;
const EXO_AI_STACK_BELOW_W: f32 = 1440.0;

fn exo_ai_stacks(window_w: f32) -> bool {
    window_w > 0.0 && window_w < EXO_AI_STACK_BELOW_W
}

const LEFT_COL_GROW: f32 = 1.12;
pub(crate) const CARD_PAD_X: f32 = 20.0;
const SHADER_TILE_MIN_W: f32 = 150.0;
const SHADER_TILE_GAP: f32 = 14.0;
const SHADER_ROWS: usize = 2;

fn shader_columns(window_w: f32) -> usize {
    if window_w <= 0.0 {
        return 5;
    }
    let page = (window_w - 2.0 * PAGE_GUTTER).max(0.0);
    let card = if exo_ai_stacks(window_w) {
        page
    } else {
        (page - GAP) / (LEFT_COL_GROW + 1.0)
    };
    let inner = card - 2.0 * CARD_PAD_X;
    let fit = ((inner + SHADER_TILE_GAP) / (SHADER_TILE_MIN_W + SHADER_TILE_GAP)).floor();
    (fit.max(0.0) as usize).clamp(3, 8)
}

fn rise() -> Transition {
    Transition::asymmetric(
        Transition::offset(0.0, 10.0).combined(Transition::opacity()),
        Transition::opacity(),
    )
    .springs(SpringPair::new(SPRING_SMOOTH, SPRING_QUICK))
}

fn enters(node: El, step: f32) -> El {
    node.transition(rise()).enter_delay(STAGGER_STEP * step)
}

fn swap() -> Transition {
    Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK))
}

fn pop() -> Transition {
    Transition::scale(0.6)
        .allow_small_scale()
        .springs(SpringPair::new(SPRING_BASE, SPRING_PRESS))
}

pub(crate) fn spinner(key: String, size: f32) -> El {
    let dot = 3.0;
    el().key(key)
        .size(size, size)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(size / 2.0)
                .border(1.5, track_fill()),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .looping(LoopSpec::rotation(f64::from(ACTIVITY_PERIOD)))
                .child(
                    el().pin(Some((size - dot) / 2.0), Some(0.0), None, None)
                        .size(dot, dot)
                        .radius(dot / 2.0)
                        .fill(FG),
                ),
        )
}

fn activity_bar(key: String, fraction: Option<f32>) -> El {
    let track = row()
        .key(key)
        .w_full()
        .h(3.0)
        .radius(1.5)
        .fill(track_fill())
        .clip_rounded(1.5);
    match fraction {
        Some(f) => {
            let f = f.clamp(0.0, 1.0);
            track
                .child(
                    el().grow(f)
                        .h_full()
                        .radius(1.5)
                        .fill(FG)
                        .motion(SPRING_MOVE),
                )
                .child(el().grow(1.0 - f).h_full().motion(SPRING_MOVE))
        }
        None => track.child(el().w_frac(0.3).h_full().radius(1.5).fill(FG).looping(
            LoopSpec::slide(f64::from(ACTIVITY_PERIOD), [-1.0, 0.0], [3.4, 0.0]),
        )),
    }
}

pub(crate) fn exo_card(key: &'static str) -> El {
    col()
        .key(key)
        .w_full()
        .pt(16.0)
        .px(CARD_PAD_X)
        .pb(16.0)
        .radius(RADIUS_PANEL)
        .continuous_corners()
        .fill(surface_card())
        .border(1.0, card_border())
}

pub(crate) fn card_title(key: &'static str, title: impl Into<String>) -> El {
    text(title.into())
        .key(key)
        .font(type_title())
        .color(FG)
        .truncate()
}

pub(crate) fn card_head(title: El, right: El) -> El {
    row()
        .w_full()
        .min_h(32.0)
        .gap(12.0)
        .justify_between()
        .center_y()
        .child(title.min_w(0.0).shrink())
        .child(right)
}

fn format_link_speed(mbps: f64) -> String {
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

pub(crate) struct PartFacts {
    pub title: &'static str,
    pub rows: Vec<(&'static str, String)>,
    pub note: Option<String>,
}

pub(crate) fn tune_part_state_info(
    part: &TunePart,
) -> Option<(&'static str, &'static str, BadgeTone)> {
    match part.state.as_str() {
        "tuned" => Some((
            "Tuned",
            if part.id == "ryzen" {
                "Tuned with Curve Optimizer"
            } else {
                "Tuned"
            },
            BadgeTone::Good,
        )),
        "testing" => Some(("Testing", "Testing now", BadgeTone::Warn)),
        "ready" => Some(("Not tuned yet", "Not tuned yet", BadgeTone::Neutral)),
        "crashed" => Some((
            "Back to stock",
            "Back to stock after instability",
            BadgeTone::Warn,
        )),
        "needs-driver" => Some((
            "Needs support",
            "Needs signed sensor support",
            BadgeTone::Neutral,
        )),
        _ => None,
    }
}

pub(crate) fn part_facts(s: &AppState, menu: PcPartMenu) -> PartFacts {
    let about = s.pc.system_about.as_ref();
    let smbios =
        s.pc.hw_sensors_ui
            .audit
            .as_ref()
            .and_then(|a| a.smbios.as_ref());
    let health_detail = |key: &str| -> Option<String> {
        s.pc.health
            .as_ref()
            .and_then(|h| h.items.iter().find(|i| i.key == key))
            .map(|i| i.detail.clone())
            .filter(|d| !d.is_empty())
    };
    let some = |v: Option<&str>| {
        v.map(str::trim)
            .filter(|t| !t.is_empty())
            .map(strip_trademarks)
    };
    let mut rows: Vec<(&'static str, String)> = Vec::new();
    match menu {
        PcPartMenu::Cpu => {
            if let Some(m) = some(about.and_then(|a| a.processor.as_deref().or(a.cpu.as_deref()))) {
                rows.push(("Model", m));
            }
            match (
                smbios.and_then(|b| b.cpu_cores),
                smbios.and_then(|b| b.cpu_threads),
            ) {
                (Some(c), Some(t)) if c > 0 && t > 0 => {
                    rows.push(("Cores", format!("{c} cores, {t} threads")))
                }
                (Some(c), _) if c > 0 => rows.push(("Cores", format!("{c} cores"))),
                _ => {}
            }
            if let Some(mhz) = smbios.and_then(|b| b.cpu_max_mhz).filter(|&m| m > 0) {
                rows.push(("Top clock", format!("{:.1} GHz", f64::from(mhz) / 1000.0)));
            }
            if let Some(part) =
                s.pc.auto_tune
                    .as_ref()
                    .and_then(|t| t.parts.iter().find(|p| p.id == "ryzen"))
                && let Some((_, fact_word, _)) = tune_part_state_info(part)
            {
                rows.push(("Undervolt", fact_word.to_string()));
            }
            PartFacts {
                title: "Processor",
                rows,
                note: health_detail("cpumicrocode").or_else(|| health_detail("ryzenbranch")),
            }
        }
        PcPartMenu::Memory => {
            if let Some(gb) = about.and_then(|a| a.memory_gb.or(a.ram_gb)) {
                let kind = some(about.and_then(|a| a.memory_type.as_deref()));
                rows.push((
                    "Installed",
                    match kind {
                        Some(k) => format!("{} GB {k}", gb.round() as u32),
                        None => format!("{} GB", gb.round() as u32),
                    },
                ));
            }
            if let Some(b) = smbios {
                let sticks: Vec<_> = b.dimms.iter().filter(|d| d.size_mb > 0).collect();
                if let Some(first) = sticks.first() {
                    let same = sticks.iter().all(|d| d.size_mb == first.size_mb);
                    let modules = if same {
                        format!("{} × {} GB", sticks.len(), first.size_mb / 1024)
                    } else {
                        format!("{} modules", sticks.len())
                    };
                    rows.push(("Modules", modules));
                    if first.configured_mts > 0 {
                        let speed = if first.speed_mts > first.configured_mts {
                            format!(
                                "{} MT/s, rated {} MT/s",
                                first.configured_mts, first.speed_mts
                            )
                        } else {
                            format!("{} MT/s", first.configured_mts)
                        };
                        rows.push(("Speed", speed));
                    }
                    rows.push((
                        "Channels",
                        if b.is_single_channel_desktop() {
                            "Single channel".into()
                        } else {
                            "Dual channel".into()
                        },
                    ));
                }
            }
            PartFacts {
                title: "Memory",
                rows,
                note: health_detail("ramchannel").or_else(|| health_detail("ram")),
            }
        }
        PcPartMenu::Network => {
            if let Some(n) = some(about.and_then(|a| a.network.as_deref())) {
                rows.push(("Connection", n));
            }
            if let Some(n) = some(about.and_then(|a| a.network_adapter.as_deref())) {
                rows.push(("Adapter", n));
            }
            if let Some(mbps) = about.and_then(|a| a.network_mbps).filter(|&m| m > 0.0) {
                rows.push(("Link speed", format_link_speed(mbps)));
            }
            PartFacts {
                title: "Network",
                rows,
                note: health_detail("netlink"),
            }
        }
        PcPartMenu::Windows => {
            if let Some(w) = some(about.and_then(|a| a.windows.as_deref().or(a.os.as_deref()))) {
                rows.push(("Edition", w));
            }
            if let Some(v) = some(about.and_then(|a| a.windows_version.as_deref())) {
                rows.push(("Version", v));
            }
            let release = about.and_then(|a| a.windows_release.as_ref());
            if let Some(b) = some(about.and_then(|a| a.build.as_deref()))
                .or_else(|| release.and_then(|r| some(Some(r.build.as_str()))))
            {
                rows.push(("Build", b));
            }
            if let Some(r) = release {
                let word = if r.insider {
                    Some("Insider build".to_string())
                } else {
                    match (r.up_to_date, r.newest.as_deref()) {
                        (Some(true), _) => Some("Up to date".to_string()),
                        (Some(false), Some(n)) => Some(format!("{n} available")),
                        (Some(false), None) => Some("Update available".to_string()),
                        _ => None,
                    }
                };
                if let Some(w) = word {
                    rows.push(("Updates", w));
                }
            }
            let on_off = |v: bool| if v { "On" } else { "Off" }.to_string();
            if let Some(sb) = about.and_then(|a| a.secure_boot) {
                rows.push(("Secure Boot", on_off(sb)));
            }
            if let Some(t) = some(about.and_then(|a| a.tpm.as_deref())) {
                rows.push(("TPM", t));
            }
            if let Some(mi) = about.and_then(|a| a.memory_integrity) {
                rows.push(("Memory integrity", on_off(mi)));
            }
            PartFacts {
                title: "Windows",
                rows,
                note: None,
            }
        }
        PcPartMenu::GpuLive | PcPartMenu::Graphics => {
            let gpu_name = s
                .pc
                .power_guard_ui
                .live
                .snapshot
                .as_ref()
                .map(|sn| strip_trademarks(&sn.name))
                .filter(|n| !n.is_empty())
                .or_else(|| {
                    s.pc.gpu_profile
                        .as_ref()
                        .and_then(|p| p.gpu.as_deref())
                        .map(strip_trademarks)
                })
                .or_else(|| some(about.and_then(|a| a.graphics.as_deref().or(a.gpu.as_deref()))));
            if let Some(m) = gpu_name {
                rows.push(("Model", m));
            }
            if let Some(vram) =
                s.pc.hw_sensors_ui
                    .live
                    .last
                    .gpu_vram_total_gb
                    .filter(|&v| v > 0.0)
            {
                rows.push(("Video memory", format!("{:.0} GB", vram)));
            }
            let driver =
                s.pc.gpu_driver
                    .as_ref()
                    .and_then(|d| d.installed.as_deref())
                    .or_else(|| {
                        s.pc.hw_sensors_ui
                            .audit
                            .as_ref()
                            .and_then(|a| a.gpu.as_ref())
                            .and_then(|g| g.driver_version.as_deref())
                    });
            if let Some(drv) = driver.filter(|d| !d.is_empty()) {
                rows.push(("Driver", drv.to_string()));
            }
            if let Some(g) =
                s.pc.hw_sensors_ui
                    .audit
                    .as_ref()
                    .and_then(|a| a.gpu.as_ref())
                && let Some(link) = crate::hw_sensors::format_pcie_link_label(
                    g.pcie_gen_current,
                    g.pcie_gen_max,
                    g.pcie_width_current,
                    g.pcie_width_max,
                )
            {
                rows.push(("Link", link));
            } else if let Some(sn) = s.pc.power_guard_ui.live.snapshot.as_ref()
                && let Some(link) = crate::hw_sensors::format_pcie_link_label(
                    sn.pcie_gen,
                    None,
                    sn.pcie_width,
                    None,
                )
            {
                rows.push(("Link", link));
            }
            let (pg_word, _) = crate::power_guard::status_summary(&s.pc.power_guard_ui);
            rows.push(("Power guard", pg_word.to_string()));
            PartFacts {
                title: "Graphics",
                rows,
                note: health_detail("pcie"),
            }
        }
        PcPartMenu::Drives => {
            if let Some(ref drives) = s.pc.drives {
                for (i, d) in drives.drives.iter().take(4).enumerate() {
                    let model = short_drive_model(&d.model);
                    let total: f64 = d.volumes.iter().map(|v| v.total_gb).sum();
                    let free: f64 = d.volumes.iter().map(|v| v.free_gb).sum();
                    let mut parts = Vec::new();
                    if !model.is_empty() {
                        parts.push(model);
                    }
                    if total > 0.0 {
                        parts.push(format!(
                            "{} free of {}",
                            format_gb_short(free),
                            format_gb_short(total)
                        ));
                    }
                    if let Some(ref t) = d.temperature {
                        parts.push(format!("{} °C", t.now));
                    }
                    let lbl = match i {
                        0 => "Primary",
                        1 => "Drive 2",
                        2 => "Drive 3",
                        _ => "Drive 4",
                    };
                    rows.push((lbl, parts.join(" · ")));
                }
            } else if let Some(ref a) = s.pc.hw_sensors_ui.audit {
                for (i, d) in a.drives.iter().take(4).enumerate() {
                    let mut parts = vec![short_drive_model(&d.model)];
                    if let Some(t) = d.temp_c {
                        parts.push(format!("{t} °C"));
                    }
                    if let Some(w) = d.life_used_pct {
                        parts.push(format!("{w}% worn"));
                    }
                    let lbl = match i {
                        0 => "Primary",
                        1 => "Drive 2",
                        2 => "Drive 3",
                        _ => "Drive 4",
                    };
                    rows.push((lbl, parts.join(" · ")));
                }
            }
            let drive_health = s.pc.drives.as_ref().and_then(|dr| {
                dr.drives.iter().find_map(|d| {
                    d.verdicts
                        .iter()
                        .find(|v| !v.key.starts_with("bypass:") && v.key != "ok")
                        .map(|v| v.text.clone())
                })
            });
            rows.push((
                "Health",
                drive_health
                    .clone()
                    .unwrap_or_else(|| "Healthy".to_string()),
            ));
            PartFacts {
                title: "Drives",
                rows,
                note: drive_health,
            }
        }
        PcPartMenu::DisplayLive | PcPartMenu::Display => {
            let last = &s.pc.hw_sensors_ui.live.last;
            if let Some(ref disp) = s.pc.display_state
                && let Some(main) = disp
                    .displays
                    .iter()
                    .find(|d| d.main)
                    .or_else(|| disp.displays.first())
            {
                rows.push((
                    "Display",
                    friendly_display_name(&main.name, 0, disp.displays.len()),
                ));
                if let (Some(w), Some(h)) = (last.display_width, last.display_height) {
                    rows.push(("Resolution", format!("{w} × {h}")));
                }
                if main.refresh > 0 {
                    rows.push(("Refresh rate", format!("{} Hz", main.refresh)));
                } else if let Some(hz) = last.display_hz {
                    rows.push(("Refresh rate", format!("{hz} Hz")));
                }
                rows.push(("HDR", if main.hdr { "On" } else { "Off" }.into()));
            } else {
                if let (Some(w), Some(h)) = (last.display_width, last.display_height) {
                    rows.push(("Resolution", format!("{w} × {h}")));
                }
                if let Some(hz) = last.display_hz {
                    rows.push(("Refresh rate", format!("{hz} Hz")));
                }
                if let Some(hdr) = last.display_hdr {
                    rows.push(("HDR", if hdr { "On" } else { "Off" }.into()));
                }
            }
            if let Some(ref hdr) = s.pc.hdr
                && let Some(nits) = hdr
                    .peak_nits
                    .or(hdr.edid_peak_nits)
                    .or(hdr.dxgi_peak_nits)
                    .filter(|&n| n > 0)
            {
                rows.push(("Peak brightness", format!("{nits} nits")));
            }
            PartFacts {
                title: "Display",
                rows,
                note: health_detail("gpucable"),
            }
        }
        PcPartMenu::Fps => {
            if let Some(title) =
                s.pc.exo_ai
                    .as_ref()
                    .and_then(|a| a.gaming.game_title.as_deref())
                    .or_else(|| {
                        s.pc.autopilot
                            .as_ref()
                            .and_then(|a| a.now.as_ref())
                            .map(|n| n.game.as_str())
                    })
                    .or_else(|| {
                        s.games
                            .iter()
                            .find(|g| g.is_running)
                            .map(|g| g.title.as_str())
                    })
                    .filter(|t| !t.is_empty())
            {
                rows.push(("Game", title.to_string()));
            }
            if let Some(fps) = s.pc.hw_sensors_ui.live.last.fps {
                rows.push(("Frame rate", format!("{:.0} fps", fps.round())));
            }
            if let Some(low) = s.pc.hw_sensors_ui.live.last.fps_low1 {
                rows.push(("1% low", format!("{:.0} fps", low.round())));
            }
            PartFacts {
                title: "Game",
                rows,
                note: None,
            }
        }
        PcPartMenu::Board => {
            if let Some(board) = some(about.and_then(|a| a.motherboard.as_deref())) {
                rows.push(("Model", board));
            }
            let bios_parts: Vec<String> = [
                some(about.and_then(|a| a.bios.as_deref())),
                some(about.and_then(|a| a.bios_date.as_deref())),
            ]
            .into_iter()
            .flatten()
            .collect();
            if !bios_parts.is_empty() {
                rows.push(("BIOS", bios_parts.join(" · ")));
            }
            let on_off = |v: bool| if v { "On" } else { "Off" }.to_string();
            if let Some(sb) = about.and_then(|a| a.secure_boot) {
                rows.push(("Secure Boot", on_off(sb)));
            }
            if let Some(t) = some(about.and_then(|a| a.tpm.as_deref())) {
                rows.push(("TPM", t));
            }
            if let Some(mi) = about.and_then(|a| a.memory_integrity) {
                rows.push(("Memory integrity", on_off(mi)));
            }
            PartFacts {
                title: "Motherboard",
                rows,
                note: None,
            }
        }
        PcPartMenu::Sessions => PartFacts {
            title: "Sessions",
            rows,
            note: None,
        },
    }
}

pub(crate) fn toggle_part_menu(s: &mut AppState, menu: PcPartMenu, tx: &mut rune::Tx) {
    let opening = s.pc.part_menu != Some(menu);
    s.pc.part_menu = if opening { Some(menu) } else { None };
    s.pc.armed_confirm = None;
    if opening {
        tx.focus("pc-part-menu-close", false);
        if matches!(menu, PcPartMenu::Graphics | PcPartMenu::GpuLive) {
            s.load_gpu_manual_tuning();
        } else if matches!(menu, PcPartMenu::Display | PcPartMenu::DisplayLive) {
            s.refresh_hdr_state();
        }
    }
}

pub(crate) fn friendly_display_name(raw: &str, index: usize, total: usize) -> String {
    let trimmed = raw.trim();
    let fallback = || {
        if total <= 1 {
            "Main display".to_string()
        } else {
            format!("Display {}", index + 1)
        }
    };
    if trimmed.is_empty() {
        return fallback();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("generic pnp")
        || lower.contains("non-pnp")
        || lower == "generic monitor"
        || lower == "default monitor"
    {
        return fallback();
    }
    let is_pnp_code = trimmed.len() == 7
        && trimmed.as_bytes()[..3]
            .iter()
            .all(|b| b.is_ascii_alphabetic())
        && trimmed.as_bytes()[3..]
            .iter()
            .all(|b| b.is_ascii_hexdigit());
    let has_raw_sku = trimmed.split_whitespace().any(|tok| {
        let digits = tok.bytes().filter(|b| b.is_ascii_digit()).count();
        digits >= 6
            || (digits >= 5 && tok.len() >= 6 && tok.bytes().all(|b| b.is_ascii_alphanumeric()))
    });
    if is_pnp_code || has_raw_sku {
        return fallback();
    }
    trimmed.to_string()
}

fn live_sparkline_view(key: &'static str, bindings: &LiveTileBindings) -> El {
    let mut bars = row()
        .key(format!("{key}-spark"))
        .w_full()
        .h(LIVE_SPARK_H)
        .gap(1.0)
        .items_end()
        .inert();
    for slot in bindings.spark_offsets.iter().take(LIVE_SPARK_LEN) {
        let bar = el()
            .w_full()
            .h(LIVE_SPARK_H)
            .radius(1.0)
            .live_fill(&bindings.spark_color)
            .live_offset(slot);
        bars = bars.child(el().grow(1.0).h(LIVE_SPARK_H).clip_rounded(0.0).child(bar));
    }
    bars
}

struct LiveTileSpec<'a> {
    key: &'static str,
    title: &'static str,
    icon: El,
    bindings: &'a LiveTileBindings,
    menu: PcPartMenu,
    open: bool,
    show_graph: bool,
    extra_footer: Option<El>,
}

fn live_tile_view(spec: LiveTileSpec<'_>) -> El {
    let LiveTileSpec {
        key,
        title,
        icon,
        bindings,
        menu,
        open,
        show_graph,
        extra_footer,
    } = spec;
    let mut card = col()
        .key(key)
        .role("button")
        .label(title)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, FG)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .grow(1.0)
        .min_w(0.0)
        .px(16.0)
        .py(14.0)
        .gap(6.0)
        .radius(RADIUS_PANEL)
        .continuous_corners()
        .fill(if open {
            selected_fill()
        } else {
            surface_card()
        })
        .border(1.0, bindings.tone.border_color())
        .on_press_tx(move |s: &mut AppState, tx| toggle_part_menu(s, menu, tx))
        .on_key(move |s: &mut AppState, ev, tx| {
            let activate = ev.mods == rune::Mods::default()
                && (ev.key == rune::Key::Enter
                    || matches!(ev.key, rune::Key::Text(ref t) if t == " "));
            if activate {
                toggle_part_menu(s, menu, tx);
                true
            } else {
                false
            }
        })
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .gap(8.0)
                .child(
                    row()
                        .gap(7.0)
                        .center_y()
                        .min_w(0.0)
                        .child(el().size(15.0, 15.0).center().child(icon))
                        .child(text(title).font(type_control()).color(FG).truncate()),
                )
                .child(icon_chevron_right(13.0, if open { FG } else { fg_faint() })),
        )
        .child(
            text("")
                .key(format!("{key}-val"))
                .live_text(&bindings.primary)
                .font(TextStyle::new(scaled(24.0), 650.0).features("'tnum' 1"))
                .color(bindings.tone.value_color())
                .min_h(30.0)
                .w_full()
                .truncate_fade(),
        )
        .child(
            col()
                .w_full()
                .gap(1.0)
                .min_h(34.0)
                .child(
                    text("")
                        .key(format!("{key}-sub-a"))
                        .live_text(&bindings.secondary_a)
                        .font(type_small().features("'tnum' 1"))
                        .color(fg_muted())
                        .min_h(16.0)
                        .w_full()
                        .truncate_fade(),
                )
                .child(
                    text("")
                        .key(format!("{key}-sub-b"))
                        .live_text(&bindings.secondary_b)
                        .font(type_small().features("'tnum' 1"))
                        .color(fg_muted())
                        .min_h(16.0)
                        .w_full()
                        .truncate_fade(),
                ),
        );

    if show_graph {
        card = card.child(live_sparkline_view(key, bindings));
    }

    if let Some(ref alert) = bindings.alert {
        card = card.child(
            text(alert.clone())
                .key(format!("{key}-alert"))
                .font(type_small())
                .color(bindings.tone.value_color())
                .w_full()
                .truncate(),
        );
    }
    if let Some(foot) = extra_footer {
        card = card.child(foot);
    }
    card
}

fn live_strip_columns(window_w: f32) -> usize {
    if window_w > 0.0 && window_w < 960.0 {
        2
    } else {
        3
    }
}

fn live_strip_view(s: &AppState) -> El {
    let live = &s.pc.hw_sensors_ui.live;
    let open = |m: PcPartMenu| s.pc.part_menu == Some(m);
    let gpu_shutdown_btn = s.pc.power_guard_ui.live.shutdown_countdown_secs.map(|rem| {
        menu_btn(
            "pg-card-cancel-shutdown".into(),
            format!("Cancel shutdown ({rem} s)"),
            false,
            true,
            false,
        )
        .on_press(|s: &mut AppState| s.cancel_power_guard_shutdown())
    });

    let tiles: Vec<El> = vec![
        live_tile_view(LiveTileSpec {
            key: "live-tile-cpu",
            title: "Processor",
            icon: icon_cpu(15.0, fg_muted()),
            bindings: &live.cpu,
            menu: PcPartMenu::Cpu,
            open: open(PcPartMenu::Cpu),
            show_graph: true,
            extra_footer: None,
        }),
        live_tile_view(LiveTileSpec {
            key: "live-tile-gpu",
            title: "Graphics",
            icon: icon_gamepad(15.0, fg_muted()),
            bindings: &live.gpu,
            menu: PcPartMenu::GpuLive,
            open: open(PcPartMenu::GpuLive) || open(PcPartMenu::Graphics),
            show_graph: true,
            extra_footer: gpu_shutdown_btn,
        }),
        live_tile_view(LiveTileSpec {
            key: "live-tile-memory",
            title: "Memory",
            icon: icon_server(15.0, fg_muted()),
            bindings: &live.memory,
            menu: PcPartMenu::Memory,
            open: open(PcPartMenu::Memory),
            show_graph: false,
            extra_footer: None,
        }),
        live_tile_view(LiveTileSpec {
            key: "live-tile-drives",
            title: "Drives",
            icon: icon_hard_drive(15.0, fg_muted()),
            bindings: &live.drives,
            menu: PcPartMenu::Drives,
            open: open(PcPartMenu::Drives),
            show_graph: true,
            extra_footer: None,
        }),
        live_tile_view(LiveTileSpec {
            key: "live-tile-network",
            title: "Network",
            icon: icon_link(15.0, fg_muted()),
            bindings: &live.network,
            menu: PcPartMenu::Network,
            open: open(PcPartMenu::Network),
            show_graph: true,
            extra_footer: None,
        }),
        live_tile_view(LiveTileSpec {
            key: "live-tile-display",
            title: "Display",
            icon: icon_monitor(15.0, fg_muted()),
            bindings: &live.display,
            menu: PcPartMenu::DisplayLive,
            open: open(PcPartMenu::DisplayLive) || open(PcPartMenu::Display),
            show_graph: false,
            extra_footer: None,
        }),
    ];

    let fps_tile = if live.last_fps_shown {
        Some(live_tile_view(LiveTileSpec {
            key: "live-tile-fps",
            title: "Game",
            icon: icon_zap(15.0, fg_muted()),
            bindings: &live.fps,
            menu: PcPartMenu::Fps,
            open: open(PcPartMenu::Fps),
            show_graph: true,
            extra_footer: None,
        }))
    } else {
        None
    };

    let window_w = s.chrome.top_bar_width;
    let cols = live_strip_columns(window_w);
    let mut strip = col()
        .key("exo-ai-live-strip")
        .w_full()
        .gap(10.0)
        .child(text("Live").font(type_section()).color(fg_muted()));

    let mut row_idx = 0usize;
    if let Some(game_tile) = fps_tile {
        if window_w == 0.0 || window_w >= EXO_AI_STACK_BELOW_W {
            let mut hw = tiles.into_iter();
            let mut top = row()
                .key(format!("exo-ai-live-row-{row_idx}"))
                .w_full()
                .gap(10.0)
                .items_stretch()
                .child(game_tile);
            for _ in 0..3 {
                if let Some(tile) = hw.next() {
                    top = top.child(tile);
                }
            }
            strip = strip.child(top);
            row_idx += 1;

            let mut bottom = row()
                .key(format!("exo-ai-live-row-{row_idx}"))
                .w_full()
                .gap(10.0)
                .items_stretch();
            for tile in hw {
                bottom = bottom.child(tile);
            }
            return strip.child(bottom);
        }
        strip = strip.child(
            row()
                .key(format!("exo-ai-live-row-{row_idx}"))
                .w_full()
                .gap(10.0)
                .items_stretch()
                .child(game_tile),
        );
        row_idx += 1;
    }

    let mut it = tiles.into_iter();
    loop {
        let mut r = row()
            .key(format!("exo-ai-live-row-{row_idx}"))
            .w_full()
            .gap(10.0)
            .items_stretch();
        let mut count = 0usize;
        for _ in 0..cols {
            if let Some(tile) = it.next() {
                r = r.child(tile);
                count += 1;
            }
        }
        if count == 0 {
            break;
        }
        for _ in count..cols {
            r = r.child(el().grow(1.0).min_w(0.0));
        }
        strip = strip.child(r);
        row_idx += 1;
    }
    strip
}

fn format_last_run_at(raw_ts: u64) -> String {
    let ts_secs = if raw_ts > 10_000_000_000 {
        raw_ts / 1000
    } else {
        raw_ts
    };
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if now_secs < ts_secs || ts_secs == 0 {
        return "Last run completed".into();
    }
    let diff = now_secs - ts_secs;
    if diff < 60 {
        "Last run just now".into()
    } else if diff < 3600 {
        format!("Last run {} min ago", diff / 60)
    } else if diff < 86_400 {
        format!("Last run {} h ago", diff / 3600)
    } else if diff < 172_800 {
        "Last run yesterday".into()
    } else if diff < 86_400 * 30 {
        format!("Last run {} days ago", diff / 86_400)
    } else {
        "Last run earlier".into()
    }
}

fn has_auto_tune_undo(s: &AppState) -> bool {
    let pc = &s.pc;
    pc.auto_tune_completed_at.is_some()
        || pc.gpu_profile.as_ref().is_some_and(|p| p.can_undo)
        || pc.interrupts.as_ref().is_some_and(|i| i.can_undo)
        || pc
            .tuning
            .as_ref()
            .is_some_and(|t| t.items.iter().any(|i| i.on && i.can_undo && !i.opt_in))
        || pc
            .overlays_state
            .as_ref()
            .is_some_and(|o| o.items.iter().any(|i| i.can_undo))
        || pc.health.as_ref().is_some_and(|h| {
            h.items.iter().any(|i| {
                matches!(
                    i.key.as_str(),
                    "net-adapter" | "net-dns" | "net-tcp" | "gpupref"
                ) && i.applied
                    && i.can_undo
            })
        })
        || pc
            .qos_state
            .as_ref()
            .is_some_and(|q| q.games.iter().any(|g| g.enabled))
}

impl AppState {
    pub(crate) fn undo_auto_tune_pipeline(&mut self) {
        if self.pc.auto_tune_running {
            return;
        }
        let undo_gpu_profile = self.pc.gpu_profile.as_ref().is_some_and(|p| p.can_undo);
        let undo_interrupts = self.pc.interrupts.as_ref().is_some_and(|i| i.can_undo);
        let tuning_keys: Vec<String> = self
            .pc
            .tuning
            .as_ref()
            .map(|t| {
                t.items
                    .iter()
                    .filter(|i| i.on && i.can_undo && !i.opt_in)
                    .map(|i| i.key.clone())
                    .collect()
            })
            .unwrap_or_default();
        let overlay_ids: Vec<String> = self
            .pc
            .overlays_state
            .as_ref()
            .map(|o| {
                o.items
                    .iter()
                    .filter(|i| i.can_undo)
                    .map(|i| i.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        let net_keys: Vec<String> = self
            .pc
            .health
            .as_ref()
            .map(|h| {
                h.items
                    .iter()
                    .filter(|i| {
                        matches!(i.key.as_str(), "net-adapter" | "net-dns" | "net-tcp")
                            && i.applied
                            && i.can_undo
                    })
                    .map(|i| i.key.clone())
                    .collect()
            })
            .unwrap_or_default();
        let undo_gpupref = self.pc.health.as_ref().is_some_and(|h| {
            h.items
                .iter()
                .any(|i| i.key == "gpupref" && i.applied && i.can_undo)
        });
        let qos_ids: Vec<String> = self
            .pc
            .qos_state
            .as_ref()
            .map(|q| {
                q.games
                    .iter()
                    .filter(|g| g.enabled)
                    .map(|g| g.game_id.clone())
                    .collect()
            })
            .unwrap_or_default();

        if self.status != HostStatus::Connected {
            if let Some(ref mut gp) = self.pc.gpu_profile {
                gp.can_undo = false;
                gp.status = "ready".into();
            }
            if let Some(ref mut ir) = self.pc.interrupts {
                ir.can_undo = false;
                for d in &mut ir.devices {
                    d.changed = false;
                }
            }
            if let Some(ref mut t) = self.pc.tuning {
                for item in &mut t.items {
                    if !item.opt_in && item.can_undo {
                        item.on = false;
                        item.can_undo = false;
                    }
                }
            }
            if let Some(ref mut ov) = self.pc.overlays_state {
                for item in &mut ov.items {
                    item.can_undo = false;
                }
            }
            if let Some(ref mut hp) = self.pc.health {
                for item in &mut hp.items {
                    if matches!(
                        item.key.as_str(),
                        "net-adapter" | "net-dns" | "net-tcp" | "gpupref"
                    ) && item.can_undo
                    {
                        item.applied = false;
                        item.can_undo = false;
                    }
                }
            }
            if let Some(ref mut qos) = self.pc.qos_state {
                for g in &mut qos.games {
                    g.enabled = false;
                }
            }
            self.pc.auto_tune_completed_at = None;
            self.pc.auto_tune_stages = compute_initial_auto_tune_stages(&self.pc, &self.settings);
            self.notice = Some("Auto Tune changes put back.".into());
            return;
        }

        #[cfg(windows)]
        {
            if undo_gpu_profile {
                self.call_host_async(
                    exo_rpc::METHOD_GPU_PROFILE,
                    json!({ "action": "undo" }),
                    |s, res: Result<exo_rpc::GpuProfile, String>| {
                        if let Ok(gp) = res {
                            s.pc.gpu_profile = Some(gp);
                        }
                    },
                );
            }
            if undo_interrupts {
                self.call_host_async(
                    exo_rpc::METHOD_SYSTEM_INTERRUPTS,
                    json!({ "action": "undo" }),
                    |s, res: Result<exo_rpc::InterruptsState, String>| {
                        if let Ok(ir) = res {
                            s.pc.interrupts = Some(ir);
                        }
                    },
                );
            }
            for key in tuning_keys {
                self.call_host_async(
                    exo_rpc::METHOD_SYSTEM_TUNING,
                    json!({ "action": "off", "item": key }),
                    |s, res: Result<exo_rpc::SystemTuningState, String>| {
                        if let Ok(t) = res {
                            s.pc.tuning = Some(t);
                        }
                    },
                );
            }
            for id in overlay_ids {
                self.call_host_async(
                    exo_rpc::METHOD_SYSTEM_OVERLAYS,
                    json!({ "action": "restore", "id": id }),
                    |s, res: Result<exo_rpc::OverlayAdvisorState, String>| {
                        if let Ok(ov) = res {
                            s.pc.overlays_state = Some(ov);
                        }
                    },
                );
            }
            for key in net_keys {
                self.call_host_async(
                    exo_rpc::METHOD_SYSTEM_HEALTH,
                    json!({ "action": "network-off", "item": key }),
                    |s, res: Result<exo_rpc::PcHealth, String>| {
                        if let Ok(hp) = res {
                            s.pc.health = Some(hp);
                        }
                    },
                );
            }
            if undo_gpupref {
                self.call_host_async(
                    exo_rpc::METHOD_SYSTEM_HEALTH,
                    json!({ "action": "gpupref-undo" }),
                    |s, res: Result<exo_rpc::PcHealth, String>| {
                        if let Ok(hp) = res {
                            s.pc.health = Some(hp);
                        }
                    },
                );
            }
            for gid in qos_ids {
                self.call_host_async(
                    exo_rpc::METHOD_SYSTEM_QOS,
                    json!({ "action": "off", "gameId": gid }),
                    |s, res: Result<exo_rpc::QosState, String>| {
                        if let Ok(qos) = res {
                            s.pc.qos_state = Some(qos);
                        }
                    },
                );
            }
        }
        #[cfg(not(windows))]
        let _ = (
            undo_gpu_profile,
            undo_interrupts,
            tuning_keys,
            overlay_ids,
            net_keys,
            undo_gpupref,
            qos_ids,
        );

        self.pc.auto_tune_completed_at = None;
        self.pc.auto_tune_stages = compute_initial_auto_tune_stages(&self.pc, &self.settings);
        self.notice = Some("Putting Auto Tune changes back…".into());
    }
}

#[derive(Debug, Clone, Copy)]
struct ShaderSpan {
    low: f64,
    high: f64,
    learned: bool,
}

fn shader_js_round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

fn shader_span(est: &exo_rpc::ShaderEstimate, share: f64) -> ShaderSpan {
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

fn shader_range_text(low: f64, high: f64) -> String {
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

fn format_shader_estimate(est: &exo_rpc::ShaderEstimate) -> String {
    let span = shader_span(est, 1.0);
    if !span.learned {
        shader_range_text(span.low, span.high)
    } else if span.high < 60.0 {
        "under a minute".into()
    } else {
        format!("about {}", shader_round_span(span.high))
    }
}

fn resolve_shader_estimate(
    sg: &exo_rpc::ShaderSnapGame,
    shader_estimates: &std::collections::HashMap<String, f64>,
) -> Option<exo_rpc::ShaderEstimate> {
    sg.estimate.clone().or_else(|| {
        shader_estimates
            .get(&sg.id)
            .copied()
            .map(|seconds| exo_rpc::ShaderEstimate {
                seconds,
                low_seconds: None,
                learned: false,
            })
    })
}

fn shader_whole_percent(percent: f64) -> Option<u32> {
    if !percent.is_finite() {
        return None;
    }
    let share = (percent / 100.0).clamp(0.0, 1.0);
    let cap = if share < 1.0 { 99 } else { 100 };
    Some(((share * 100.0 + 1e-9).floor() as u32).min(cap))
}

fn friendly_shader_status(raw: &str) -> String {
    match raw.trim() {
        "Ready to compile" => "Ready to prepare".into(),
        "Linking pipelines" => "Preparing shaders".into(),
        "Compiling its first launch" => "Preparing shaders for its first launch".into(),
        "Every game is compiled" => "All games are ready".into(),
        other => plain_shader_words(other),
    }
}

fn shader_poster_subtitle(
    sg: &exo_rpc::ShaderSnapGame,
    place: Option<usize>,
    estimate: Option<&exo_rpc::ShaderEstimate>,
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

fn shader_prepare_subtitle(sg: &exo_rpc::ShaderPrepareGame) -> String {
    match sg.state.as_str() {
        "running" => "Preparing shaders for its first launch".into(),
        "stale" => "Driver changed".into(),
        _ => sg
            .message
            .as_deref()
            .filter(|m| !m.is_empty())
            .map(friendly_shader_status)
            .unwrap_or_else(|| "First launch".into()),
    }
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

struct ShaderTile<'a> {
    id: String,
    title: String,
    sub: String,
    game: Option<&'a exo_rpc::Game>,
    queued: bool,
    prepare: bool,
    live_active: bool,
    stalled: bool,
    interactive: bool,
    progress: Option<Option<f32>>,
    pill: String,
}

fn shader_title(raw: &str) -> String {
    strip_trademarks(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn shader_pill(compiling: bool, percent: Option<f64>, queued: bool, good: bool) -> String {
    if compiling {
        return match percent.and_then(shader_whole_percent) {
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

fn shader_tile_view(s: &AppState, tile: &ShaderTile, scale: f32, step: f32) -> El {
    let art = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(RADIUS_CARD)
        .continuous_corners()
        .clip_rounded(RADIUS_CARD);
    let art = match tile.game.and_then(|g| s.cover_image(g, scale)) {
        Some(img) => art.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => {
            let hue = title_hue(&tile.title);
            art.linear_gradient(
                0.35,
                [(0.0, oklch(0.38, 0.14, hue)), (1.0, oklch(0.10, 0.03, hue))],
            )
        }
    };
    let busy = tile.live_active || tile.progress.is_some();
    let mut poster = el().w_full().aspect_ratio(2.0 / 3.0).child(art);
    if tile.live_active {
        poster = poster.child(
            el().key(format!("shader-fill-{}", tile.id))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RADIUS_CARD)
                .continuous_corners()
                .clip_rounded(RADIUS_CARD)
                .inert()
                .on_layout_tx(|s: &mut AppState, rect, tx| {
                    s.pc.shaders_board.set_poster_size(rect[2], rect[3]);
                    tx.live_only();
                })
                .child(
                    el().size(0.0, 0.0)
                        .fill(scrim_fill())
                        .live_rect(&s.pc.shaders_board.live.poster_scrim_rect),
                ),
        );
    } else if let Some(Some(done)) = tile.progress {
        let done = done.clamp(0.0, 1.0);
        poster = poster.child(
            col()
                .key(format!("shader-fill-{}", tile.id))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RADIUS_CARD)
                .continuous_corners()
                .clip_rounded(RADIUS_CARD)
                .inert()
                .child(
                    el().w_full()
                        .grow(1.0 - done)
                        .fill(scrim_fill())
                        .motion(SPRING_MOVE),
                )
                .child(el().w_full().grow(done).motion(SPRING_MOVE)),
        );
    }
    if tile.live_active || !tile.pill.is_empty() {
        let pill_text = if tile.live_active {
            text("")
                .key(format!("shader-pill-text-{}", tile.id))
                .live_text(&s.pc.shaders_board.live.active_pill)
                .font(type_small())
                .color(FG)
        } else {
            text(tile.pill.clone())
                .key(format!("shader-pill-text-{}-{}", tile.id, tile.pill))
                .transition(swap())
                .font(type_small())
                .color(FG)
        };
        let mut pill = row()
            .key(format!("shader-pill-{}", tile.id))
            .pin(Some(8.0), None, None, Some(8.0))
            .h(24.0)
            .px(10.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(glass_still_control_fill())
            .border(1.0, glass_rim())
            .inert()
            .child(pill_text);
        if !busy && !tile.queued && !tile.stalled && tile.interactive {
            pill = pill
                .group_opacity(0.0, 1.0)
                .motion_intent(MotionIntent::CUT);
        }
        poster = poster.child(pill);
    }
    if tile.interactive {
        let ring = el()
            .pin(Some(-4.0), Some(-4.0), Some(-4.0), Some(-4.0))
            .radius(RADIUS_CARD + 4.0)
            .continuous_corners()
            .border(2.0, art_ring())
            .group_opacity(0.0, 1.0)
            .motion_intent(MotionIntent::CUT)
            .inert();
        poster = poster.child(ring);
    }
    let sub_node = if tile.live_active {
        text("")
            .key(format!("shader-sub-{}", tile.id))
            .live_text(&s.pc.shaders_board.live.active_sub)
            .font(type_small())
            .color(fg_muted())
            .w_full()
            .truncate_fade()
    } else {
        text(tile.sub.clone())
            .key(format!("shader-sub-{}-{}", tile.id, tile.sub))
            .transition(swap())
            .font(type_small())
            .color(if tile.stalled { warn() } else { fg_muted() })
            .truncate()
    };
    let info = col()
        .w_full()
        .gap(1.0)
        .child(
            text(tile.title.clone())
                .font(type_control())
                .color(FG)
                .truncate(),
        )
        .child(sub_node);
    let mut node = col()
        .key(format!("shader-game-{}", tile.id))
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0);
    if tile.interactive {
        let gid = tile.id.clone();
        let queued = tile.queued;
        let prep = tile.prepare;
        let stalled = tile.stalled;
        let a11y_label = if tile.live_active {
            format!("{}, Compiling", tile.title)
        } else {
            format!("{}, {}", tile.title, tile.pill)
        };
        let a11y_desc = if tile.live_active {
            "Compiling shaders".to_string()
        } else {
            tile.sub.clone()
        };
        node = node
            .role("button")
            .label(a11y_label)
            .description(a11y_desc)
            .busy(busy)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 2.0, FG)
            .hit()
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .hover_group()
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press(move |s: &mut AppState| {
                if stalled {
                    s.retry_stalled_shaders();
                } else if prep {
                    if queued {
                        s.cancel_shader_prepare(&gid);
                    } else {
                        s.compile_shaders_all();
                    }
                } else if queued {
                    s.run_shaders_steps(
                        &format!("game:{gid}"),
                        vec![("queue.remove", json!({ "id": gid }))],
                    );
                } else {
                    s.run_shaders_steps(
                        &format!("game:{gid}"),
                        vec![("game.compile", json!({ "id": gid }))],
                    );
                }
            });
    }
    node = node.child(poster).child(info);
    if tile.live_active {
        node = node.child(
            el().key(format!("shader-progress-{}", tile.id))
                .w_full()
                .h(SHADER_PROGRESS_BAR_H)
                .radius(1.5)
                .fill(track_fill())
                .clip_rounded(1.5)
                .on_layout_tx(|s: &mut AppState, rect, tx| {
                    s.pc.shaders_board.set_bar_width(rect[2]);
                    tx.live_only();
                })
                .child(
                    el().size(0.0, SHADER_PROGRESS_BAR_H)
                        .radius(1.5)
                        .fill(FG)
                        .live_rect(&s.pc.shaders_board.live.bar_rect),
                ),
        );
    } else if let Some(progress) = tile.progress {
        node = node.child(activity_bar(
            format!("shader-progress-{}", tile.id),
            progress,
        ));
    }
    enters(node, step)
}

const SONY_CTRL_URL: &str = "https://www.playstation.com/support/hardware/ps5-controller-update/";

fn tune_metrics(part: &TunePart) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Some(ref applied) = part.applied
        && !applied.is_empty()
    {
        out.push(("Applied", applied.clone()));
    }
    if let (Some(before), Some(after)) = (part.before.as_ref(), part.after.as_ref()) {
        if before.score > 0.0 {
            let delta = ((after.score / before.score - 1.0) * 100.0).round() as i64;
            let val = if delta > 0 {
                format!("+{delta}%")
            } else if delta < 0 {
                format!("{delta}%")
            } else {
                "Same".into()
            };
            out.push(("Score", val));
        }
        if let (Some(bp), Some(ap)) = (before.peak_c, after.peak_c) {
            out.push((
                "Peak temp",
                format!("{} to {} °C", bp.round() as i64, ap.round() as i64),
            ));
        }
    }
    out
}

fn auto_tune_hardware_row(
    part: &TunePart,
    name: String,
    error: Option<&String>,
    armed: Option<&str>,
) -> El {
    let is_cpu = part.id == "ryzen";
    let role_label = if is_cpu {
        "CPU undervolt (Curve Optimizer)"
    } else {
        "GPU overclock & undervolt"
    };
    let tune_label = if is_cpu { "Tune CPU" } else { "Tune GPU" };
    let ready = matches!(part.state.as_str(), "ready" | "crashed");
    let part_id = part.id.clone();

    let mut actions = row().gap(6.0).center_y();
    if let Some((badge_word, _, badge_tone)) = tune_part_state_info(part) {
        actions = actions.child(status_badge(badge_word.into(), badge_tone));
    }
    if ready {
        let blocked = part.blocked.is_some();
        let confirm_key = format!("tune:{}", part.id);
        let is_armed = armed == Some(confirm_key.as_str());
        let armed_lbl = if part.minutes > 0.0 {
            format!(
                "Start the test? It takes about {} min",
                part.minutes.round().max(1.0) as i64
            )
        } else {
            "Start the test?".to_string()
        };
        let lbl = if is_armed {
            armed_lbl
        } else {
            tune_label.to_string()
        };
        let pid = part_id.clone();
        let ck = confirm_key.clone();
        let pid_key = part_id.clone();
        let ck_key = confirm_key;
        let mut btn = menu_btn_builder(
            format!("ai-tune-{}", if is_cpu { "cpu" } else { "gpu" }),
            lbl,
            is_armed,
            false,
            blocked,
        )
        .on_press_tx(move |s: &mut AppState, tx| {
            if !s.is_confirm_armed(&ck) {
                s.arm_confirm_key(&ck, tx);
            } else {
                s.disarm_confirm();
                s.run_system_tune_action(&pid, "start");
            }
        })
        .w(scaled(264.0));
        if !blocked {
            btn = btn.on_key(move |s: &mut AppState, ev, tx| {
                if ev.key == rune::Key::Enter && ev.mods == rune::Mods::default() {
                    if !s.is_confirm_armed(&ck_key) {
                        s.arm_confirm_key(&ck_key, tx);
                    } else {
                        s.disarm_confirm();
                        s.run_system_tune_action(&pid_key, "start");
                    }
                    true
                } else {
                    false
                }
            });
        }
        actions = actions.child(btn);
    }
    if part.state == "testing" {
        let pid = part_id.clone();
        let pid_key = part_id.clone();
        actions = actions.child(
            menu_btn(
                format!("tune-stop-{}", part.id),
                "Stop",
                false,
                false,
                false,
            )
            .on_press(move |s: &mut AppState| s.run_system_tune_action(&pid, "stop"))
            .on_key(move |s: &mut AppState, ev, _| {
                if ev.key == rune::Key::Enter && ev.mods == rune::Mods::default() {
                    s.run_system_tune_action(&pid_key, "stop");
                    true
                } else {
                    false
                }
            }),
        );
    } else if part.can_undo {
        let pid = part_id.clone();
        actions = actions.child(
            menu_btn(
                format!("tune-undo-{}", part.id),
                "Undo",
                false,
                false,
                false,
            )
            .on_press(move |s: &mut AppState| s.run_system_tune_action(&pid, "undo")),
        );
    }

    let mut row_wrap = col().w_full().py(10.0).gap(6.0).child(
        row()
            .w_full()
            .min_h(36.0)
            .justify_between()
            .center_y()
            .gap(10.0)
            .child(
                row()
                    .gap(10.0)
                    .center_y()
                    .min_w(0.0)
                    .grow(1.0)
                    .child(el().size(16.0, 16.0).center().child(if is_cpu {
                        icon_cpu(15.0, fg_muted())
                    } else {
                        icon_gamepad(15.0, fg_muted())
                    }))
                    .child(
                        col()
                            .gap(2.0)
                            .min_w(0.0)
                            .grow(1.0)
                            .child(text(role_label).font(type_section()).color(FG))
                            .child(text(name).font(type_small()).color(fg_muted()).truncate()),
                    ),
            )
            .child(actions),
    );

    if part.state == "testing" {
        let mins = part
            .minutes_left
            .filter(|&m| m > 0.0)
            .map(|m| format!(" · about {} min left", m.round() as i64))
            .unwrap_or_default();
        let lbl = format!("{}{mins}", part.testing.as_deref().unwrap_or("Testing"));
        let done_share = match part.minutes_left {
            Some(left) if part.minutes > 0.0 && left >= 0.0 => {
                Some((1.0 - left / part.minutes).clamp(0.0, 1.0) as f32)
            }
            _ => None,
        };
        row_wrap = row_wrap.child(
            col()
                .w_full()
                .gap(4.0)
                .child(activity_bar(
                    format!("tune-progress-{}", part.id),
                    done_share,
                ))
                .child(
                    text(lbl.clone())
                        .key(format!("tune-progress-text-{}-{lbl}", part.id))
                        .transition(swap())
                        .font(type_small())
                        .color(fg_muted()),
                ),
        );
    } else if part.state == "tuned" {
        let metrics = tune_metrics(part);
        if !metrics.is_empty() {
            let mut mrow = row().gap(16.0).center_y();
            for (k, v) in metrics {
                mrow = mrow.child(
                    row()
                        .gap(5.0)
                        .center_y()
                        .child(text(k).font(type_small()).color(fg_muted()))
                        .child(text(v).font(type_small()).color(FG)),
                );
            }
            row_wrap = row_wrap.child(mrow);
        }
    } else if part.state == "needs-driver" {
        row_wrap = row_wrap.child(
            text("CPU undervolting isn’t available on this PC without a signed sensor driver. Graphics tuning and Windows optimizations still work.")
                .key(format!("tune-needs-driver-{}", part.id))
                .font(type_small())
                .color(fg_muted())
                .wrap(),
        );
    } else {
        let detail = part
            .blocked
            .as_deref()
            .or_else(|| (part.state == "crashed").then_some("Returned to stock after instability"));
        if let Some(d) = detail {
            row_wrap = row_wrap.child(text(d.to_string()).font(type_small()).color(warn()).wrap());
        }
    }

    if let Some(err) = error {
        row_wrap = row_wrap.child(text(err.clone()).font(type_small()).color(bad()).wrap());
    }

    row_wrap
}

fn runtime_mb(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{} MB", (bytes as f64 / 1e6).round().max(1.0) as u64)
    }
}

fn runtime_progress_text(prog: Option<&RuntimesProgress>, mode: &str) -> String {
    let Some(p) = prog else {
        return if mode == "repair" {
            "Getting Visual C++ ready".into()
        } else {
            "Getting ready".into()
        };
    };
    let name = p.name.as_deref().unwrap_or("runtime");
    let of = format!("{} of {}", p.index, p.count);
    match p.phase.as_str() {
        "download" => format!(
            "Downloading {name} · {of} · {} of {}",
            runtime_mb(p.done_bytes),
            runtime_mb(p.all_bytes)
        ),
        "verify" => format!("Checking {name}"),
        "install" => format!("Installing {name} · {of}"),
        _ => "Checking what’s installed".into(),
    }
}

fn runtimes_section_view(s: &AppState) -> Option<El> {
    let items = s.pc.runtimes.as_ref()?;
    let missing: Vec<&RuntimeItem> = items
        .iter()
        .filter(|i| i.state == "missing" && i.bulk)
        .collect();
    let outdated: Vec<&RuntimeItem> = items.iter().filter(|i| i.state == "outdated").collect();
    let any_work = !missing.is_empty() || !outdated.is_empty();
    if !any_work && s.pc.runtimes_running.is_none() && s.pc.runtimes_note.is_none() {
        return None;
    }

    let mut sec = col()
        .key("pc-runtimes-section")
        .w_full()
        .pt(14.0)
        .gap(6.0)
        .child(el().w_full().h(1.0).fill(float_line()))
        .child(
            el().w_full()
                .pt(8.0)
                .child(text("Game runtimes").font(type_section()).color(FG)),
        );

    if let Some(ref mode) = s.pc.runtimes_running {
        let prog = s.pc.runtimes_progress.as_ref();
        let words = runtime_progress_text(prog, mode);
        let share = prog.and_then(|p| match p.phase.as_str() {
            "install" if p.count > 0 => Some((p.index.saturating_sub(1)) as f32 / p.count as f32),
            "check" => None,
            _ if p.all_bytes > 0 => Some((p.done_bytes as f64 / p.all_bytes as f64) as f32),
            _ => None,
        });
        let downloading = prog.is_none_or(|p| matches!(p.phase.as_str(), "download" | "verify"));
        let mut r = row().w_full().justify_between().center_y().gap(10.0).child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(words).font(type_small()).color(fg_muted()).wrap())
                .child(progress_bar(360.0, share.unwrap_or(0.35))),
        );
        if downloading {
            r = r.child(
                menu_btn_builder(
                    "runtimes-cancel".into(),
                    "Cancel",
                    false,
                    false,
                    s.pc.runtimes_canceling,
                )
                .on_press(|s: &mut AppState| s.run_runtimes_cancel()),
            );
        }
        sec = sec.child(r);
    } else if any_work {
        let mut parts = Vec::new();
        if !missing.is_empty() {
            parts.push(format!("{} to install", missing.len()));
        }
        if !outdated.is_empty() {
            parts.push(format!("{} to update", outdated.len()));
        }
        let dl_bytes: u64 = missing
            .iter()
            .chain(outdated.iter())
            .map(|i| if i.size > 0 { i.size } else { 60_000_000 })
            .sum();
        let status_txt = format!("{} · about {}", parts.join(", "), runtime_mb(dl_bytes));
        let action_word = if !missing.is_empty() && !outdated.is_empty() {
            "Install and update"
        } else if !missing.is_empty() {
            "Install"
        } else {
            "Update"
        };
        sec = sec.child(
            row()
                .w_full()
                .min_h(54.0)
                .py(10.0)
                .justify_between()
                .center_y()
                .gap(8.0)
                .child(text(status_txt).font(type_small()).color(fg_muted()))
                .child(
                    row()
                        .gap(6.0)
                        .child(
                            menu_btn("runtimes-install".into(), action_word, true, false, false)
                                .on_press(|s: &mut AppState| s.run_runtimes_install("update")),
                        )
                        .child(
                            menu_btn("runtimes-repair".into(), "Repair all", false, false, false)
                                .on_press(|s: &mut AppState| s.run_runtimes_install("repair")),
                        ),
                ),
        );
    }

    if let Some((ref note, is_err)) = s.pc.runtimes_note {
        sec = sec.child(
            text(note.clone())
                .font(type_small())
                .color(if is_err { bad() } else { fg_muted() })
                .wrap(),
        );
    }

    for item in items.iter().filter(|i| {
        (i.state == "missing" && i.bulk)
            || i.state == "outdated"
            || s.pc
                .runtimes_results
                .get(&i.id)
                .is_some_and(|r| r.outcome == "failed")
            || s.pc
                .runtimes_progress
                .as_ref()
                .and_then(|p| p.id.as_deref())
                == Some(i.id.as_str())
    }) {
        let right = s.pc.runtimes_results.get(&item.id).map(|res| {
            let word = match res.outcome.as_str() {
                "installed" => "Installed",
                "newer" => "Already newer",
                "restart" => "Restart to finish",
                _ => "Failed",
            };
            status_badge(
                word.into(),
                if res.outcome == "failed" {
                    BadgeTone::Bad
                } else {
                    BadgeTone::Good
                },
            )
        });
        let detail = if item.state == "missing" {
            "Missing".into()
        } else {
            format!(
                "{} → {}",
                item.installed.as_deref().unwrap_or(""),
                item.latest
            )
        };
        sec = sec.child(el().w_full().h(1.0).fill(float_line())).child(
            row()
                .w_full()
                .min_h(58.0)
                .py(10.0)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(item.name.clone()).font(type_control()).color(FG))
                        .child(text(detail).font(type_small()).color(fg_muted())),
                )
                .children(right),
        );
    }

    Some(sec)
}

fn driver_row_name(item: &DriverEntry) -> String {
    if item.kind == "ssd" {
        format!("{} firmware", short_drive_model(&item.name))
    } else {
        strip_trademarks(&item.name)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn updates_card_view(s: &AppState) -> El {
    let drivers_state = s.pc.drivers_state.as_ref();
    let health = s.pc.health.as_ref();
    let gpu_drv = s.pc.gpu_driver.as_ref();
    let armed = s.pc.armed_confirm.as_deref();

    let rows: Vec<&DriverEntry> = drivers_state
        .map(|ds| {
            ds.items
                .iter()
                .filter(|i| i.how != "none" || s.pc.driver_steps.contains_key(&i.id))
                .collect()
        })
        .unwrap_or_default();
    let chipset_item = health.and_then(|h| {
        h.items
            .iter()
            .find(|i| i.key == "chipset" && !i.current && !i.held)
    });
    let chipset_needs = chipset_item.is_some_and(|i| !i.applied && !i.busy);
    let gpu_needs =
        gpu_drv.is_some_and(|d| d.update || d.advised.as_ref().is_some_and(|a| a.back.is_some()));
    let gpu_shown = gpu_needs
        || gpu_drv
            .and_then(|d| s.pc.gpu_driver_progress.as_ref().or(d.progress.as_ref()))
            .is_some_and(|p| !matches!(p.stage.as_str(), "idle" | "done"));
    let runtime_waiting =
        s.pc.runtimes
            .as_ref()
            .map(|items| {
                items
                    .iter()
                    .filter(|i| (i.state == "missing" && i.bulk) || i.state == "outdated")
                    .count()
            })
            .unwrap_or(0);
    let installable =
        rows.iter().any(|i| i.how == "install" && !i.app) || chipset_needs || gpu_needs;
    let waiting = rows.iter().filter(|i| !i.app && i.how != "none").count()
        + usize::from(chipset_needs)
        + usize::from(gpu_needs)
        + runtime_waiting;
    let working = s.pc.drivers_updating_all || drivers_state.is_some_and(|d| d.running);
    let busy_reason = drivers_state.and_then(|d| d.busy.as_deref());

    let checking = s.pc.updates_checking > 0;
    let status_word = if checking {
        "Checking".to_string()
    } else if working {
        String::new()
    } else if waiting == 0 {
        "Up to date".to_string()
    } else {
        format!("{waiting} available")
    };
    let mut head_right = row().gap(10.0).center_y();
    if checking {
        head_right = head_right.child(spinner("updates-check-spin".into(), 12.0));
    }
    if !status_word.is_empty() {
        head_right = head_right.child(
            text(status_word.clone())
                .key(format!("exo-ai-updates-status-{status_word}"))
                .transition(swap())
                .font(type_body())
                .color(if waiting > 0 && !checking {
                    warn()
                } else {
                    fg_muted()
                }),
        );
    }
    if !checking && !working {
        head_right = head_right.child(
            menu_btn("updates-check".into(), "Check", false, false, false)
                .on_press(|s: &mut AppState| s.check_updates_now()),
        );
    }
    if installable {
        head_right = head_right.child(
            menu_btn_builder(
                "drivers-update-all".into(),
                if working { "Updating…" } else { "Update all" },
                true,
                false,
                working || busy_reason.is_some(),
            )
            .on_press(|s: &mut AppState| s.run_drivers_update_all()),
        );
    }

    let mut card = exo_card("exo-ai-updates-card").gap(4.0).child(card_head(
        card_title("exo-ai-updates-title", "Updates"),
        head_right.busy(checking),
    ));

    let restart = drivers_state.is_some_and(|d| d.restart);
    let blocked_err = s.pc.drivers_error.clone().or_else(|| {
        (installable && !working)
            .then(|| busy_reason.map(str::to_string))
            .flatten()
    });
    if working || restart || blocked_err.is_some() {
        let lbl = if working {
            "Updating"
        } else if restart {
            "Restart to finish"
        } else {
            "Updates"
        };
        card = card.child(
            col()
                .w_full()
                .pt(6.0)
                .gap(2.0)
                .child(
                    text(lbl)
                        .font(type_control())
                        .color(if restart { warn() } else { FG }),
                )
                .children(blocked_err.map(|e| text(e).font(type_small()).color(bad()).wrap())),
        );
    }

    if gpu_shown && let Some(drv_row) = driver_row_view(s) {
        card = card.child(drv_row);
    }

    if let Some(chip) = chipset_item {
        let ctrl = if chip.busy {
            menu_btn("chipset-busy".into(), "Updating…", false, false, true)
        } else if let Some(ref url) = chip.url {
            let u = url.clone();
            menu_btn("chipset-url".into(), "Update", false, false, false)
                .on_press(move |s: &mut AppState| s.open_external_url(&u))
        } else if chip.applied {
            status_badge("Restart to finish".into(), BadgeTone::Warn)
        } else {
            menu_btn("chipset-upd".into(), "Update", false, false, false)
                .on_press(|s: &mut AppState| s.run_health_action("chipset"))
        };
        card = card.child(
            col()
                .w_full()
                .child(el().w_full().h(1.0).fill(float_line()))
                .child(
                    row()
                        .w_full()
                        .py(8.0)
                        .justify_between()
                        .center_y()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(chip.label.clone()).font(type_control()).color(FG))
                                .children(
                                    ((chip.busy || chip.applied) && !chip.detail.is_empty()).then(
                                        || {
                                            text(chip.detail.clone())
                                                .font(type_small())
                                                .color(fg_muted())
                                                .wrap()
                                        },
                                    ),
                                ),
                        )
                        .child(ctrl),
                ),
        );
    }

    for item in rows {
        if item.kind == "bios"
            && item.source.as_deref() == Some("ASUS")
            && (item.how != "none" || item.advised.is_some())
        {
            let ready =
                s.pc.bios_staged
                    .as_ref()
                    .is_some_and(|st| st.version == item.latest.as_deref().unwrap_or(&st.version));
            let busy = s.pc.bios_busy.as_deref();
            let det = if busy == Some("prepare") {
                match s.pc.bios_progress {
                    Some(sh) => {
                        format!("Getting the BIOS ready · {}%", (sh * 100.0).round() as i32)
                    }
                    None => "Getting the BIOS ready".into(),
                }
            } else if ready && let Some(ref st) = s.pc.bios_staged {
                format!(
                    "{} is ready. In the BIOS: Tool › ASUS EZ Flash 3, pick {} and keep the power on; if it asks to reset fTPM, choose No.",
                    st.version, st.file
                )
            } else {
                item.advised
                    .as_ref()
                    .map(|a| a.why.clone())
                    .unwrap_or_default()
            };
            let ctrl = if ready {
                let is_armed = armed == Some("bios-update");
                menu_btn_builder(
                    "bios-restart-upd".into(),
                    if is_armed {
                        "Restart now?"
                    } else {
                        "Restart to update"
                    },
                    false,
                    true,
                    busy.is_some(),
                )
                .on_press(|s: &mut AppState| {
                    if s.pc.armed_confirm.as_deref() == Some("bios-update") {
                        s.run_bios_update("restart");
                    } else {
                        s.pc.armed_confirm = Some("bios-update".into());
                    }
                })
            } else {
                let ver = item.latest.as_deref().unwrap_or("it");
                menu_btn_builder(
                    "bios-prepare".into(),
                    format!("Get {ver} ready"),
                    false,
                    false,
                    busy.is_some(),
                )
                .on_press(|s: &mut AppState| s.run_bios_update("prepare"))
            };
            card = card.child(
                col()
                    .w_full()
                    .child(el().w_full().h(1.0).fill(float_line()))
                    .child(
                        row()
                            .w_full()
                            .py(8.0)
                            .gap(10.0)
                            .justify_between()
                            .center_y()
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(2.0)
                                    .child(text("BIOS").font(type_control()).color(FG))
                                    .children((!det.is_empty()).then(|| {
                                        text(det).font(type_small()).color(fg_muted()).wrap()
                                    }))
                                    .children(s.pc.bios_error.as_ref().map(|e| {
                                        text(e.clone()).font(type_small()).color(bad()).wrap()
                                    })),
                            )
                            .child(ctrl),
                    ),
            );
            continue;
        }

        let step = s.pc.driver_steps.get(&item.id);
        let detail = step
            .and_then(|st| st.working.clone())
            .or_else(|| {
                step.filter(|st| st.ok == Some(true)).map(|st| {
                    st.message
                        .as_deref()
                        .map(trim_stop)
                        .filter(|m| !m.is_empty())
                        .unwrap_or_else(|| "Updated".into())
                })
            })
            .or_else(|| item.advised.as_ref().map(|a| a.why.clone()));
        let err = step.filter(|st| st.ok == Some(false)).map(|st| {
            st.message
                .as_deref()
                .map(trim_stop)
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "Didn’t update".into())
        });
        let ctrl = if item.how == "page"
            && let Some(ref page) = item.page
        {
            let url = page.clone();
            let word = item
                .advised
                .as_ref()
                .filter(|a| a.to.is_some() && a.action != "skip")
                .map(|a| {
                    if a.action == "back" {
                        format!("Go back to {}", a.to.as_deref().unwrap_or(""))
                    } else {
                        let target = if item.skipped.is_some() {
                            a.to.as_deref().unwrap_or("")
                        } else {
                            item.latest.as_deref().or(a.to.as_deref()).unwrap_or("")
                        };
                        format!("Update to {target}")
                    }
                })
                .unwrap_or_else(|| {
                    item.source
                        .as_deref()
                        .map(|src| format!("Open {src}"))
                        .unwrap_or_else(|| "Open".into())
                });
            menu_btn(format!("drv-page-{}", item.id), word, false, false, false)
                .on_press(move |s: &mut AppState| s.open_external_url(&url))
        } else if item.how == "install" && item.app {
            let ck = format!("driver-app:{}", item.id);
            let is_armed = armed == Some(ck.as_str());
            let did = item.id.clone();
            menu_btn_builder(
                format!("drv-inst-{}", item.id),
                if is_armed {
                    format!("Install {}?", item.name)
                } else {
                    "Install".into()
                },
                is_armed,
                false,
                working
                    || busy_reason.is_some()
                    || step.and_then(|st| st.working.as_ref()).is_some(),
            )
            .on_press(move |s: &mut AppState| {
                if s.pc.armed_confirm.as_deref() == Some(ck.as_str()) {
                    s.run_driver_install(&did);
                } else {
                    s.pc.armed_confirm = Some(ck.clone());
                }
            })
        } else if item.how == "install" {
            let did = item.id.clone();
            menu_btn_builder(
                format!("drv-upd-{}", item.id),
                if step.and_then(|st| st.working.as_ref()).is_some() {
                    "Updating…"
                } else {
                    "Install"
                },
                false,
                false,
                working || busy_reason.is_some(),
            )
            .on_press(move |s: &mut AppState| s.run_driver_install(&did))
        } else {
            row()
        };

        card = card.child(
            col()
                .w_full()
                .child(el().w_full().h(1.0).fill(float_line()))
                .child(
                    row()
                        .w_full()
                        .py(8.0)
                        .gap(10.0)
                        .justify_between()
                        .center_y()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(driver_row_name(item)).font(type_control()).color(FG))
                                .children(
                                    detail.map(|d| {
                                        text(d).font(type_small()).color(fg_muted()).wrap()
                                    }),
                                )
                                .children(
                                    err.map(|e| text(e).font(type_small()).color(bad()).wrap()),
                                ),
                        )
                        .child(ctrl),
                ),
        );
    }

    for (id, name, current) in &s.pc.controller_firmwares {
        if !current {
            let clean = name.trim_end_matches(" Wireless Controller");
            card = card.child(
                col()
                    .w_full()
                    .child(el().w_full().h(1.0).fill(float_line()))
                    .child(
                        row()
                            .w_full()
                            .py(8.0)
                            .justify_between()
                            .center_y()
                            .child(
                                text(format!("{clean} firmware"))
                                    .font(type_control())
                                    .color(FG),
                            )
                            .child(
                                menu_btn(format!("ctrl-fw-{id}"), "Open Sony", false, false, false)
                                    .on_press(|s: &mut AppState| {
                                        s.open_external_url(SONY_CTRL_URL)
                                    }),
                            ),
                    ),
            );
        }
    }

    if let Some(rel) =
        s.pc.system_about
            .as_ref()
            .and_then(|a| a.windows_release.as_ref())
        && !rel.insider
        && rel.up_to_date == Some(false)
    {
        let lbl = match rel.newest.as_deref() {
            Some(n) => format!("{} {n}", rel.name),
            None => rel.name.clone(),
        };
        card = card.child(
            col()
                .w_full()
                .child(el().w_full().h(1.0).fill(float_line()))
                .child(
                    row()
                        .w_full()
                        .py(8.0)
                        .justify_between()
                        .center_y()
                        .child(text(lbl).font(type_control()).color(FG))
                        .child(
                            menu_btn(
                                "win-update-open".into(),
                                "Open Windows Update",
                                false,
                                false,
                                false,
                            )
                            .on_press(|s: &mut AppState| {
                                s.open_external_url("ms-settings:windowsupdate");
                            }),
                        ),
                ),
        );
    }

    if let Some(rt_sec) = runtimes_section_view(s) {
        card = card.child(rt_sec);
    }

    card
}

pub(crate) fn exo_ai_room(s: &AppState, scale: f32) -> El {
    if s.pc.exo_ai_storage_open || s.pc.pc_tab == PcTab::Storage {
        return exo_ai_storage_view(s);
    }

    let about = s.pc.system_about.as_ref();
    let cpu_name = about
        .and_then(|a| a.processor.as_deref().or(a.cpu.as_deref()))
        .unwrap_or("Processor");
    let gpu_name =
        s.pc.gpu_profile
            .as_ref()
            .and_then(|p| p.gpu.as_deref())
            .or(s.pc.gpu_short_name.as_deref())
            .or_else(|| about.and_then(|a| a.graphics.as_deref().or(a.gpu.as_deref())))
            .unwrap_or("Graphics");

    let gaming = s.pc.exo_ai.as_ref().is_some_and(|a| a.gaming.active)
        || s.games.iter().any(|g| g.is_running);
    let testing =
        s.pc.auto_tune
            .as_ref()
            .is_some_and(|t| t.parts.iter().any(|p| p.state == "testing"));
    let autopilot_on = s.pc.autopilot.as_ref().is_none_or(|a| a.on);
    let autopilot_line = if gaming {
        match s
            .pc
            .exo_ai
            .as_ref()
            .and_then(|a| a.gaming.game_title.as_deref())
            .or_else(|| {
                s.pc.autopilot
                    .as_ref()
                    .and_then(|a| a.now.as_ref())
                    .map(|n| n.game.as_str())
            })
            .or_else(|| {
                s.games
                    .iter()
                    .find(|g| g.is_running)
                    .map(|g| g.title.as_str())
            }) {
            Some(title) if !title.is_empty() => format!("Autopilot boosting {title}"),
            _ => "Autopilot boosting game".into(),
        }
    } else if testing {
        "Calibrating hardware".into()
    } else if autopilot_on {
        "Autopilot active".into()
    } else {
        "Autopilot paused".into()
    };

    let busy_now = gaming || testing || s.pc.auto_tune_running;
    let header = row()
        .key("exo-ai-head")
        .w_full()
        .min_h(36.0)
        .gap(12.0)
        .justify_between()
        .center_y()
        .child(text("Exo AI").font(type_page()).color(FG))
        .child(
            row()
                .gap(12.0)
                .center_y()
                .child(
                    row()
                        .key("exo-ai-autopilot-status")
                        .gap(7.0)
                        .center_y()
                        .child(el().key("exo-ai-live-dot").size(6.0, 6.0).radius(3.0).fill(
                            if busy_now {
                                warn()
                            } else if autopilot_on {
                                good()
                            } else {
                                fg_faint()
                            },
                        ))
                        .child(
                            text(autopilot_line.clone())
                                .key(format!("exo-ai-live-text-{autopilot_line}"))
                                .transition(swap())
                                .font(type_small())
                                .color(fg_muted()),
                        ),
                )
                .child(
                    Btn::secondary("exo-ai-sessions-btn", "Sessions")
                        .compact()
                        .on_press_tx(|s: &mut AppState, tx| {
                            toggle_part_menu(s, PcPartMenu::Sessions, tx);
                        }),
                )
                .child(
                    Btn::secondary("pc-tab-storage", "Storage")
                        .compact()
                        .on_press(|s: &mut AppState| {
                            s.pc.part_menu = None;
                            s.pc.exo_ai_storage_open = true;
                            s.scan_storage_space();
                        }),
                ),
        );

    let live_strip = live_strip_view(s);

    let pending = count_pending_auto_tune(&s.pc, &s.settings);
    let is_complete = !s.pc.auto_tune_running
        && (s.pc.auto_tune_completed_at.is_some()
            || (pending == Some(0) && s.pc.gpu_profile.is_some() && s.pc.health.is_some()));
    let has_untuned_hw = s.pc.auto_tune.as_ref().is_some_and(|t| {
        t.parts
            .iter()
            .any(|p| p.state != "tuned" && p.state != "unsupported")
    });

    let stages = if s.pc.auto_tune_stages.is_empty() {
        compute_initial_auto_tune_stages(&s.pc, &s.settings)
    } else {
        s.pc.auto_tune_stages.clone()
    };
    let stage_total = stages.len().max(1);
    let stages_finished = stages
        .iter()
        .filter(|st| {
            matches!(
                st.status,
                AutoTuneStageStatus::Done | AutoTuneStageStatus::Warn
            )
        })
        .count();

    let tune_action: El = if s.pc.auto_tune_running {
        let progress = format!("Optimizing · {stages_finished} of {stage_total}");
        row()
            .key("ai-run-auto-tune")
            .h(32.0)
            .px(14.0)
            .gap(8.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(subtle_fill())
            .border(1.0, float_line())
            .busy(true)
            .child(spinner("ai-run-auto-tune-spin".into(), 13.0))
            .child(
                text(progress.clone())
                    .key(format!("ai-run-auto-tune-{progress}"))
                    .transition(swap())
                    .font(type_control())
                    .color(FG),
            )
    } else if is_complete {
        Btn::secondary("ai-run-again", "Run again")
            .aria_label("Run Auto Tune again")
            .on_press(|s: &mut AppState| s.run_auto_tune_pipeline())
    } else {
        primary_button(
            "ai-run-auto-tune",
            "Run Auto Tune",
            Some(icon_zap(14.0, PRIMARY_FG)),
        )
        .h(32.0)
        .px(16.0)
        .on_press(|s: &mut AppState| s.run_auto_tune_pipeline())
    };

    let playbook_badge: Option<El> = if s.pc.auto_tune_running {
        None
    } else if is_complete {
        let badge_text = if has_untuned_hw {
            "Settings tuned"
        } else {
            "Tuned"
        };
        Some(
            row()
                .key("exo-ai-auto-tune-badge-complete")
                .transition(pop())
                .gap(6.0)
                .center_y()
                .child(icon_check(13.0, good()))
                .child(
                    text(badge_text)
                        .key("exo-ai-auto-tune-status")
                        .font(TextStyle::new(scaled(12.0), 500.0))
                        .color(good()),
                ),
        )
    } else if let Some(n) = pending
        && n > 0
    {
        Some(
            text(format!("{n} ready"))
                .key("exo-ai-auto-tune-status")
                .transition(swap())
                .font(TextStyle::new(scaled(12.0), 500.0))
                .color(warn()),
        )
    } else {
        None
    };

    let mut tune_actions = row().gap(8.0).center_y();
    if !s.pc.auto_tune_running && has_auto_tune_undo(s) {
        let undo_armed = s.is_confirm_armed("auto-tune:undo");
        tune_actions = tune_actions.child(
            Btn::secondary(
                "ai-undo-auto-tune",
                if undo_armed {
                    "Put everything back?"
                } else {
                    "Put everything back"
                },
            )
            .aria_label("Put everything back")
            .on_press_tx(|s: &mut AppState, tx| {
                if !s.is_confirm_armed("auto-tune:undo") {
                    s.arm_confirm_key("auto-tune:undo", tx);
                } else {
                    s.disarm_confirm();
                    s.undo_auto_tune_pipeline();
                }
            }),
        );
    }
    tune_actions = tune_actions.child(tune_action);

    let last_run_line = if s.pc.auto_tune_running {
        stages
            .iter()
            .find(|st| st.status == AutoTuneStageStatus::Active)
            .map(|st| format!("Running: {}", st.label))
            .unwrap_or_else(|| "Applying optimizations…".into())
    } else if let Some(at) = s.pc.auto_tune_completed_at {
        format_last_run_at(at)
    } else if is_complete {
        if has_untuned_hw {
            "System settings are tuned. CPU and GPU tuning below are separate.".into()
        } else {
            "All gaming optimizations are applied.".into()
        }
    } else if let Some(n) = pending
        && n > 0
    {
        format!(
            "{n} gaming {} ready to apply.",
            if n == 1 { "setting" } else { "settings" }
        )
    } else {
        "Ready to tune power, display, network and Windows settings.".into()
    };

    let mut auto_tune_card = exo_card("exo-ai-auto-tune-card")
        .gap(8.0)
        .child(card_head(
            row()
                .gap(12.0)
                .center_y()
                .child(card_title("exo-ai-auto-tune-title", "Auto Tune"))
                .children(playbook_badge),
            tune_actions,
        ))
        .child(
            text(last_run_line)
                .key("exo-ai-auto-tune-summary")
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .wrap(),
        );

    if s.pc.auto_tune_running {
        auto_tune_card = auto_tune_card.child(activity_bar(
            "exo-ai-auto-tune-progress".into(),
            Some(stages_finished as f32 / stage_total as f32),
        ));
    }

    if let Some(ref tune) = s.pc.auto_tune
        && !tune.parts.is_empty()
    {
        let mut hw_wrap = col()
            .key("exo-ai-tune-hw-wrap")
            .w_full()
            .pt(2.0)
            .child(el().w_full().h(1.0).fill(float_line()));
        for (idx, part) in tune.parts.iter().enumerate() {
            if idx > 0 {
                hw_wrap = hw_wrap.child(el().w_full().h(1.0).fill(float_line()));
            }
            let name = if part.id == "ryzen" {
                cpu_name.to_string()
            } else {
                gpu_name.to_string()
            };
            hw_wrap = hw_wrap.child(auto_tune_hardware_row(
                part,
                name,
                s.pc.tune_errors.get(&part.id),
                s.armed_confirm.as_ref().map(|(k, _)| k.as_str()),
            ));
        }
        auto_tune_card = auto_tune_card.child(hw_wrap);
    }

    let health_card = crate::hw_sensors::health_card_view(s);
    let updates_card = updates_card_view(s);

    let left_col = col()
        .key("exo-ai-left-col")
        .grow(LEFT_COL_GROW)
        .min_w(0.0)
        .gap(10.0)
        .child(enters(auto_tune_card, 0.0))
        .child(enters(health_card, 1.5));

    let shaders_absent = s.pc.shaders.as_ref().is_some_and(|sh| !sh.present);
    let can_compile = s.pc.shaders_board.can_compile
        && s.pc.shaders.as_ref().and_then(|sh| sh.can_compile) != Some(false);
    let board_working = can_compile && s.pc.shaders_board.is_working();
    let board_paused = can_compile && s.pc.shaders_board.is_paused();
    let board_waiting = can_compile && s.pc.shaders_board.is_waiting();
    let board_stalled = s.pc.shaders_board.is_stalled();
    let board_scanning = s.pc.shaders_board.is_scanning();
    let active_shader_id = (board_working || board_paused || board_waiting || board_stalled)
        .then_some(s.pc.shaders_board.active_game_id.as_deref())
        .flatten();
    let ready_ids: Vec<String> = if can_compile {
        s.pc.shader_snap_games
            .iter()
            .filter(|g| g.in_add_all_ready && !g.queued && Some(g.id.as_str()) != active_shader_id)
            .map(|g| g.id.clone())
            .collect()
    } else {
        Vec::new()
    };

    let cols = shader_columns(s.chrome.top_bar_width);
    let cap = cols * SHADER_ROWS;
    let show_all = s.pc.shaders_show_all;
    let visible_limit = if show_all { usize::MAX } else { cap };

    let (shader_list, total_shader_count, base_shader_summary) = if shaders_absent {
        (Vec::new(), 0usize, String::new())
    } else if !can_compile {
        let total_count = s.pc.shader_snap_games.len();
        let list =
            s.pc.shader_snap_games
                .iter()
                .take(visible_limit)
                .map(|sg| {
                    let g = s
                        .games
                        .iter()
                        .find(|g| g.id == sg.id || g.title.eq_ignore_ascii_case(&sg.name));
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
                    ShaderTile {
                        id: sg.id.clone(),
                        title: shader_title(&sg.name),
                        sub,
                        game: g,
                        queued: false,
                        prepare: false,
                        live_active: false,
                        stalled: false,
                        interactive: false,
                        progress: None,
                        pill: String::new(),
                    }
                })
                .collect();
        let summary =
            s.pc.shaders_board
                .driver_cache_line
                .clone()
                .unwrap_or_default();
        (list, total_count, summary)
    } else if !s.pc.shader_snap_games.is_empty() {
        let current =
            active_shader_id.and_then(|aid| s.pc.shader_snap_games.iter().find(|g| g.id == aid));
        let current_id = current.map(|g| g.id.as_str());
        let waiting: Vec<&exo_rpc::ShaderSnapGame> =
            s.pc.shader_snap_games
                .iter()
                .filter(|g| g.queued && Some(g.id.as_str()) != current_id)
                .collect();
        let mut ready: Vec<&exo_rpc::ShaderSnapGame> =
            s.pc.shader_snap_games
                .iter()
                .filter(|g| g.in_add_all_ready && !g.queued && Some(g.id.as_str()) != current_id)
                .collect();
        ready.sort_by(|a, b| {
            let ta = resolve_shader_estimate(a, &s.pc.shader_estimates)
                .map(|e| e.seconds)
                .unwrap_or(f64::INFINITY);
            let tb = resolve_shader_estimate(b, &s.pc.shader_estimates)
                .map(|e| e.seconds)
                .unwrap_or(f64::INFINITY);
            ta.partial_cmp(&tb).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut rest: Vec<&exo_rpc::ShaderSnapGame> =
            s.pc.shader_snap_games
                .iter()
                .filter(|g| {
                    Some(g.id.as_str()) != current_id
                        && !g.queued
                        && !g.in_add_all_ready
                        && (s.pc.shaders_board.game_outcomes.contains_key(&g.id)
                            || g.error.is_some()
                            || matches!(g.tone.as_deref(), Some("warn" | "primary")))
                })
                .collect();
        rest.sort_by_key(|g| {
            if s.pc.shaders_board.game_outcomes.contains_key(&g.id) {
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
        let counted: Vec<&exo_rpc::ShaderSnapGame> =
            waiting.iter().chain(ready.iter()).copied().collect();
        for sg in &counted {
            if let Some(est) = resolve_shader_estimate(sg, &s.pc.shader_estimates) {
                let span = shader_span(&est, 1.0);
                total.low += span.low;
                total.high += span.high;
                total.learned &= span.learned;
            } else {
                unknown += 1;
            }
        }
        let left_count = waiting.len() + ready.len();
        let eta = if left_count > 0 {
            shader_eta_text(total, unknown > 0, false)
        } else {
            None
        };
        let summary = if board_working || board_stalled {
            String::new()
        } else if board_paused {
            "Paused".into()
        } else if board_waiting {
            SHADER_WAITING_LINE.into()
        } else if left_count > 0 {
            shader_summary_line(left_count, false, eta)
        } else {
            s.pc.shaders_board
                .completion_summary_text()
                .unwrap_or_default()
        };

        let mut ordered: Vec<(&exo_rpc::ShaderSnapGame, Option<usize>)> = Vec::new();
        if let Some(cur) = current {
            ordered.push((cur, None));
        }
        for (i, sg) in waiting.iter().enumerate() {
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
                let est = resolve_shader_estimate(sg, &s.pc.shader_estimates);
                let g = s
                    .games
                    .iter()
                    .find(|g| g.id == sg.id || g.title.eq_ignore_ascii_case(&sg.name));
                let is_active = Some(sg.id.as_str()) == current_id;
                if is_active && board_working {
                    return ShaderTile {
                        id: sg.id.clone(),
                        title: shader_title(&sg.name),
                        sub: String::new(),
                        game: g,
                        queued: true,
                        prepare: false,
                        live_active: true,
                        stalled: false,
                        interactive: true,
                        progress: None,
                        pill: String::new(),
                    };
                }
                if is_active && board_stalled {
                    return ShaderTile {
                        id: sg.id.clone(),
                        title: shader_title(&sg.name),
                        sub: "Not progressing".into(),
                        game: g,
                        queued: false,
                        prepare: false,
                        live_active: false,
                        stalled: true,
                        interactive: true,
                        progress: None,
                        pill: "Try again".into(),
                    };
                }
                if is_active && board_paused {
                    return ShaderTile {
                        id: sg.id.clone(),
                        title: shader_title(&sg.name),
                        sub: "Paused".into(),
                        game: g,
                        queued: true,
                        prepare: false,
                        live_active: false,
                        stalled: false,
                        interactive: true,
                        progress: None,
                        pill: "Paused".into(),
                    };
                }
                if is_active && board_waiting {
                    return ShaderTile {
                        id: sg.id.clone(),
                        title: shader_title(&sg.name),
                        sub: "Waiting to start".into(),
                        game: g,
                        queued: true,
                        prepare: false,
                        live_active: false,
                        stalled: false,
                        interactive: true,
                        progress: None,
                        pill: "Waiting".into(),
                    };
                }
                if let Some(outcome) = s.pc.shaders_board.game_outcomes.get(&sg.id) {
                    let (sub, pill) = match outcome {
                        ShaderGameOutcome::NothingFound => (
                            SHADER_NOTHING_TO_COMPILE.to_string(),
                            "Nothing to compile".to_string(),
                        ),
                        ShaderGameOutcome::Compiled { done, .. } => (
                            format!("Compiled · {}", shader_count_label(*done)),
                            "Compiled".to_string(),
                        ),
                        ShaderGameOutcome::Failed(msg) => (msg.clone(), "Try again".to_string()),
                    };
                    return ShaderTile {
                        id: sg.id.clone(),
                        title: shader_title(&sg.name),
                        sub,
                        game: g,
                        queued: false,
                        prepare: false,
                        live_active: false,
                        stalled: false,
                        interactive: true,
                        progress: None,
                        pill,
                    };
                }
                let sub = shader_poster_subtitle(sg, place, est.as_ref());
                let up_to_date =
                    !sg.in_add_all_ready && matches!(sg.tone.as_deref(), Some("good" | "accent"));
                ShaderTile {
                    id: sg.id.clone(),
                    title: shader_title(&sg.name),
                    sub,
                    game: g,
                    queued: sg.queued,
                    prepare: false,
                    live_active: false,
                    stalled: false,
                    interactive: true,
                    progress: None,
                    pill: shader_pill(false, None, sg.queued, up_to_date),
                }
            })
            .collect();
        (list, total_count, summary)
    } else if !s.pc.shader_games.is_empty() {
        let total_count = s.pc.shader_games.len();
        let list: Vec<_> =
            s.pc.shader_games
                .iter()
                .take(visible_limit)
                .map(|sg| {
                    let g = s
                        .games
                        .iter()
                        .find(|g| g.id == sg.id || g.title.eq_ignore_ascii_case(&sg.title));
                    let running = sg.state == "running";
                    ShaderTile {
                        id: sg.id.clone(),
                        title: shader_title(&sg.title),
                        sub: shader_prepare_subtitle(sg),
                        game: g,
                        queued: running,
                        prepare: true,
                        live_active: false,
                        stalled: false,
                        interactive: true,
                        progress: running.then_some(None),
                        pill: shader_pill(running, None, false, false),
                    }
                })
                .collect();
        let summary = format!(
            "{total_count} {}",
            if total_count == 1 { "game" } else { "games" }
        );
        (list, total_count, summary)
    } else if s.status == HostStatus::Standalone {
        let total_count = s.games.iter().filter(|g| g.installed).count();
        let list: Vec<_> = s
            .games
            .iter()
            .filter(|g| g.installed)
            .take(visible_limit)
            .map(|g| ShaderTile {
                id: g.id.clone(),
                title: shader_title(&g.title),
                sub: "Ready".into(),
                game: Some(g),
                queued: false,
                prepare: true,
                live_active: false,
                stalled: false,
                interactive: true,
                progress: None,
                pill: shader_pill(false, None, false, false),
            })
            .collect();
        let summary = format!(
            "{total_count} {}",
            if total_count == 1 { "game" } else { "games" }
        );
        (list, total_count, summary)
    } else {
        (Vec::new(), 0usize, String::new())
    };

    let rebuild_summary = s.pc.shaders_rebuild.as_ref().and_then(|rb| {
        (can_compile
            && !board_working
            && !board_stalled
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
    let shader_summary = rebuild_summary.unwrap_or(base_shader_summary);

    let mut shader_rows = col().w_full().gap(18.0);
    for (row_idx, chunk) in shader_list.chunks(cols).enumerate() {
        let mut r = row().w_full().gap(SHADER_TILE_GAP).items_start();
        for (col_idx, tile) in chunk.iter().enumerate() {
            let order = row_idx * cols + col_idx;
            let step = if order < cap {
                3.5 + order as f32 * 0.2
            } else {
                (order - cap) as f32 * 0.2
            };
            r = r.child(shader_tile_view(s, tile, scale, step));
        }
        for _ in chunk.len()..cols {
            r = r.child(el().grow(1.0).min_w(0.0));
        }
        shader_rows = shader_rows.child(r);
    }
    if total_shader_count > cap {
        let total = total_shader_count;
        shader_rows = shader_rows.child(
            row().w_full().justify_center().child(
                menu_btn(
                    "shaders-show-all".into(),
                    if show_all {
                        "Show fewer".to_string()
                    } else {
                        format!("Show all {total}")
                    },
                    false,
                    false,
                    false,
                )
                .expanded(show_all)
                .on_press(|s: &mut AppState| s.pc.shaders_show_all = !s.pc.shaders_show_all),
            ),
        );
    }

    let mut shader_actions = row().gap(8.0).center_y();
    if !shaders_absent {
        let scan_disabled = s.pc.shaders_board.disabled_actions.contains("scan");
        shader_actions = shader_actions.child(
            menu_btn_builder(
                "shaders-refresh".into(),
                if board_scanning {
                    "Scanning…"
                } else {
                    "Refresh"
                },
                false,
                false,
                scan_disabled,
            )
            .on_press(|s: &mut AppState| {
                if s.pc.shaders.as_ref().is_some_and(|sh| sh.present) {
                    s.run_shaders_steps("scan", vec![("scan", json!({}))]);
                } else {
                    s.load_pc_exo_ai();
                }
            }),
        );

        if can_compile {
            if board_stalled {
                shader_actions = shader_actions.child(
                    menu_btn_builder("shaders-retry".into(), "Try again", true, false, false)
                        .on_press(|s: &mut AppState| s.retry_stalled_shaders()),
                );
                if !s.pc.shaders_board.last_stalled_was_scan {
                    shader_actions = shader_actions.child(
                        menu_btn_builder("shaders-stop".into(), "Stop", false, false, false)
                            .on_press(|s: &mut AppState| {
                                s.run_shaders_steps("stop", vec![("queue.stop", json!({}))]);
                            }),
                    );
                }
            } else if board_working || board_paused {
                let paused = board_paused;
                shader_actions = shader_actions
                    .child(
                        menu_btn_builder(
                            "shaders-pause".into(),
                            if paused { "Resume" } else { "Pause" },
                            false,
                            false,
                            false,
                        )
                        .on_press(move |s: &mut AppState| {
                            let m = if paused {
                                "queue.resume"
                            } else {
                                "queue.pause"
                            };
                            s.run_shaders_steps("pause", vec![(m, json!({}))]);
                        }),
                    )
                    .child(
                        menu_btn_builder("shaders-stop".into(), "Stop", false, false, false)
                            .on_press(|s: &mut AppState| {
                                s.run_shaders_steps("stop", vec![("queue.stop", json!({}))]);
                            }),
                    );
            } else if board_waiting {
                shader_actions = shader_actions.child(
                    menu_btn_builder("shaders-stop".into(), "Stop", false, false, false).on_press(
                        |s: &mut AppState| {
                            s.run_shaders_steps("stop", vec![("queue.stop", json!({}))]);
                        },
                    ),
                );
            } else {
                let compile_disabled = s.pc.shaders_board.disabled_actions.contains("compile");
                let ids_c = ready_ids.clone();
                shader_actions = shader_actions.child(
                    menu_btn_builder(
                        "shaders-compile".into(),
                        "Compile",
                        false,
                        false,
                        compile_disabled,
                    )
                    .on_press(move |s: &mut AppState| {
                        if !ids_c.is_empty() || s.pc.shaders_queue_can_start {
                            let mut steps = Vec::new();
                            if !ids_c.is_empty() {
                                steps.push(("queue.add", json!({ "ids": ids_c })));
                            }
                            steps.push(("queue.start", json!({})));
                            s.run_shaders_steps("compile", steps);
                        } else {
                            s.compile_shaders_all();
                        }
                    }),
                );
            }
        }
    }

    let summary_node = if board_working {
        Some(
            text("")
                .key("exo-ai-shaders-summary")
                .live_text(&s.pc.shaders_board.live.summary)
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .truncate_fade(),
        )
    } else if !shader_summary.is_empty() {
        Some(
            text(shader_summary.clone())
                .key(format!("exo-ai-shaders-summary-{shader_summary}"))
                .transition(swap())
                .font(type_small())
                .color(fg_muted())
                .truncate(),
        )
    } else {
        None
    };

    let mut shaders_card = exo_card("exo-ai-shaders-card")
        .child(card_head(
            col()
                .gap(2.0)
                .min_w(0.0)
                .child(card_title("exo-ai-shaders-title", "Shaders"))
                .children(summary_node),
            shader_actions,
        ))
        .child(el().w_full().mt(10.0).h(1.0).fill(float_line()));

    if !shaders_absent && !can_compile {
        let reduced_line =
            s.pc.shaders_board
                .unavailable_reason
                .as_deref()
                .unwrap_or(SHADER_COMPILE_UNAVAILABLE);
        shaders_card = shaders_card.child(
            el().w_full().py(8.0).child(
                text(reduced_line.to_string())
                    .key("exo-ai-shaders-reduced")
                    .font(type_small())
                    .color(fg_muted())
                    .wrap(),
            ),
        );
    }
    if !shaders_absent && board_stalled {
        shaders_card = shaders_card.child(
            el().w_full().py(8.0).child(
                text(SHADER_STALLED_LINE)
                    .key("exo-ai-shaders-stalled")
                    .font(type_small())
                    .color(warn())
                    .wrap(),
            ),
        );
    }
    if let Some(ref off_msg) = s.pc.shaders_cache_off {
        let cache_disabled = s.pc.shaders_board.disabled_actions.contains("cache-limit");
        shaders_card = shaders_card.child(
            row()
                .w_full()
                .py(8.0)
                .justify_between()
                .center_y()
                .child(
                    text(plain_shader_words(off_msg))
                        .font(type_small())
                        .color(warn())
                        .wrap(),
                )
                .child(
                    menu_btn_builder(
                        "shaders-cache-unlimited".into(),
                        "Set unlimited",
                        true,
                        false,
                        cache_disabled,
                    )
                    .on_press(|s: &mut AppState| {
                        s.run_shaders_steps(
                            "cache-limit",
                            vec![("driver.setCacheLimit", json!({ "index": 12 }))],
                        );
                    }),
                ),
        );
    }
    if let Some(ref old_note) = s.pc.shaders_old_driver_note {
        let free_disabled = s.pc.shaders_board.disabled_actions.contains("free-old");
        shaders_card = shaders_card.child(
            row().w_full().py(6.0).justify_end().child(
                menu_btn_builder(
                    "shaders-free-old".into(),
                    format!("Free old cache ({old_note})"),
                    false,
                    false,
                    free_disabled,
                )
                .on_press(|s: &mut AppState| {
                    s.run_shaders_steps("free-old", vec![("cache.freeOldDriver", json!({}))]);
                }),
            ),
        );
    }
    if let Some(ref err) = s.pc.shaders_error
        && (can_compile || s.pc.shaders_board.unavailable_reason.as_deref() != Some(err.as_str()))
    {
        shaders_card = shaders_card.child(
            el().w_full().py(4.0).child(
                text(plain_shader_words(err))
                    .key("exo-ai-shaders-error")
                    .font(type_small())
                    .color(bad())
                    .wrap(),
            ),
        );
    }
    if s.pc.shaders.as_ref().is_some_and(|sh| !sh.present) && shader_list.is_empty() {
        shaders_card = shaders_card.child(
            el().w_full().py(16.0).child(
                text("Exo Shaders is missing from this install. Reinstall Exo to repair it.")
                    .key("exo-ai-shaders-missing")
                    .font(type_body())
                    .color(fg_muted())
                    .wrap(),
            ),
        );
    } else if shader_list.is_empty() && !board_scanning {
        if can_compile {
            shaders_card = shaders_card.child(
                el().w_full().py(16.0).child(
                    text(if !s.pc.shader_snap_games.is_empty() {
                        "All games are ready"
                    } else {
                        "No games found"
                    })
                    .font(type_body())
                    .color(fg_muted()),
                ),
            );
        }
    } else {
        shaders_card = shaders_card.child(el().w_full().pt(12.0).child(shader_rows));
    }

    let right_col = col()
        .key("exo-ai-right-col")
        .grow(1.0)
        .min_w(0.0)
        .gap(10.0)
        .child(enters(updates_card, 1.0))
        .child(enters(shaders_card, 3.0));

    col().key("room-exo-ai").w_full().h_full().fill(BG).child(
        col()
            .key("exo-ai-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pt(TITLEBAR_HEIGHT + 12.0)
            .px(PAGE_GUTTER)
            .pb(20.0)
            .gap(12.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(header)
            .child(live_strip)
            .child(if exo_ai_stacks(s.chrome.top_bar_width) {
                col()
                    .key("exo-ai-grid")
                    .w_full()
                    .gap(GAP)
                    .child(left_col.w_full())
                    .child(right_col.w_full())
            } else {
                row()
                    .key("exo-ai-grid")
                    .w_full()
                    .items_start()
                    .gap(GAP)
                    .child(left_col)
                    .child(right_col)
            }),
    )
}

pub(crate) fn part_menu_layers(s: &AppState) -> Vec<El> {
    crate::pc_menus::part_menu_layers(s)
}

#[cfg(test)]
mod tests {
    use crate::shell;
    use crate::state::{AppState, Room};
    use rune::render::KIND_BACKDROP_BLUR;
    use rune::{Env, Runtime};

    #[test]
    fn exo_ai_stacks_columns_in_a_narrow_window_and_offers_shaders() {
        assert!(!super::exo_ai_stacks(0.0));
        assert!(!super::exo_ai_stacks(1920.0));
        let mut state = AppState::default();
        state.pc.shaders = Some(exo_rpc::ShadersAddonStatus {
            present: false,
            ..Default::default()
        });
        state.switch_room(Room::ExoAi);
        let mut rt = Runtime::new(state, shell::view, (1100.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);

        assert!(super::exo_ai_stacks(rt.state.chrome.top_bar_width));
        let (health_rect, _) = rt
            .presented("exo-ai-health-card")
            .expect("exo-ai-health-card");
        let (upd_rect, _) = rt
            .presented("exo-ai-updates-card")
            .expect("exo-ai-updates-card");
        assert!((upd_rect[0] - health_rect[0]).abs() < 1.0);
        assert!(upd_rect[1] > health_rect[1] + health_rect[3] - 1.0);
        assert!((health_rect[0] - exo_kit::PAGE_GUTTER).abs() < 1.0);
        assert!(rt.presented("exo-ai-live-strip").is_some());
        assert!(rt.find("shaders-get").is_none());
        assert!(rt.presented("exo-ai-shaders-missing").is_some());
    }

    #[test]
    fn exo_ai_bento_balance_header_alignment_and_blur_cap() {
        let mut state = AppState::default();
        let extra: Vec<_> = state
            .pc
            .shader_games
            .iter()
            .enumerate()
            .map(|(i, g)| exo_rpc::ShaderPrepareGame {
                id: format!("{}-row2-{i}", g.id),
                title: g.title.clone(),
                state: g.state.clone(),
                message: g.message.clone(),
            })
            .collect();
        state.pc.shader_games.extend(extra);
        state.switch_room(Room::ExoAi);
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let blurs = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
            .count();
        assert_eq!(blurs, 0);
        let glass_shapes = rt.liquid_glass_frame().shapes.len();
        assert!(
            glass_shapes <= exo_kit::EXO_MAX_BACKDROP_BLURS,
            "Exo AI exceeded EXO_MAX_BACKDROP_BLURS: {glass_shapes}"
        );
        assert!(
            glass_shapes >= 3,
            "Exo AI should render Liquid Glass, got {glass_shapes}"
        );

        let (live_rect, _) = rt
            .presented("exo-ai-live-strip")
            .expect("exo-ai-live-strip");
        let (health_rect, _) = rt
            .presented("exo-ai-health-card")
            .expect("exo-ai-health-card");
        let (upd_rect, _) = rt
            .presented("exo-ai-updates-card")
            .expect("exo-ai-updates-card");
        let (auto_card, _) = rt
            .presented("exo-ai-auto-tune-title")
            .expect("exo-ai-auto-tune-title");
        assert!(
            auto_card[1] > live_rect[1] + live_rect[3] - 1.0,
            "Auto Tune should sit below the Live strip"
        );
        assert!(
            upd_rect[0] > health_rect[0],
            "Updates card should sit in the right column beside Auto Tune and Health"
        );
        assert!(
            health_rect[1] > auto_card[1],
            "Health card should sit below Auto Tune in the left column"
        );
        assert!(rt.presented("exo-ai-hw-card").is_none());
        assert!(rt.presented("exo-ai-power-guard-card").is_none());
        assert!(
            rt.presented("exo-ai-health").is_some()
                || rt.presented("exo-ai-health-checking").is_some()
        );
        let (shaders_rect, _) = rt
            .presented("exo-ai-shaders-card")
            .expect("exo-ai-shaders-card");
        assert!(
            (shaders_rect[0] - upd_rect[0]).abs() < 1.0 && shaders_rect[1] > upd_rect[1],
            "Shaders should sit under Updates in the right column"
        );
    }

    #[test]
    fn exo_ai_shader_tiles_show_whole_portrait_covers_across_the_card() {
        for (size, across) in [((1920.0, 1080.0), 5usize), ((1280.0, 720.0), 7)] {
            let mut rt = Runtime::new(proof_state(), shell::view, size, Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            assert_eq!(super::shader_columns(rt.state.chrome.top_bar_width), across);
            let (card, _) = rt
                .presented("exo-ai-shaders-card")
                .expect("exo-ai-shaders-card");
            let (first, _) = rt
                .presented("shader-game-demo:hades2")
                .expect("first shader tile");
            assert!(first[2] >= super::SHADER_TILE_MIN_W - 1.0);
            let tops: Vec<f32> = rt
                .state
                .pc
                .shader_snap_games
                .iter()
                .filter_map(|g| rt.presented(&format!("shader-game-{}", g.id)))
                .map(|(r, _)| r[1])
                .collect();
            let first_row = tops.iter().filter(|t| (*t - first[1]).abs() < 1.0).count();
            assert_eq!(first_row, across.min(tops.len()));
            assert!(first[0] + first[2] < card[0] + card[2]);
            assert!(
                first[3] > first[2] * 1.5 + 30.0,
                "tile should hold a 2:3 cover plus its name, got {first:?}"
            );
        }
        let mut rt = Runtime::new(
            proof_state(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.find("shaders-refresh").is_some());
        assert!(rt.find("shaders-compile").is_some());
    }

    #[test]
    fn exo_ai_sessions_button_opens_past_sessions_sheet() {
        let mut rt = Runtime::new(
            proof_state(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rune::motion_gate::Run::tap(&mut rt, "exo-ai-sessions-btn");
        rt.frame(2.0 / 60.0);
        assert_eq!(
            rt.state.pc.part_menu,
            Some(crate::pc_state::PcPartMenu::Sessions)
        );
    }

    #[test]
    fn exo_ai_open_expand_and_shader_press_motion_gate() {
        use rune::motion_gate::Run;
        for reduce_motion in [false, true] {
            let mut state = proof_state();
            state.settings.reduce_motion = reduce_motion;
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            let mut run = Run::new(rt, 120.0);
            run.idle(0.5);
            run.step();
            run.act("open drives popover", |rt| Run::tap(rt, "live-tile-drives"));
            run.play(0.4);
            run.act("open storage", |rt| Run::tap(rt, "pop-action-storage"));
            run.play(0.6);
            run.act("back to Exo AI", |rt| Run::tap(rt, "storage-back"));
            run.play(0.8);
            assert!(run.rt.presented("exo-ai-live-strip").is_some());
            run.act("press a shader tile", |rt| {
                Run::tap(rt, "shader-game-demo:cyberpunk")
            });
            run.play(0.5);
            let findings = run.finish();
            assert!(
                findings.is_empty(),
                "Exo AI motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
            );
        }
    }

    fn proof_state() -> AppState {
        let mut s = AppState::default();
        let est = |seconds: f64| exo_rpc::ShaderEstimate {
            seconds,
            low_seconds: None,
            learned: false,
        };
        let snap = |id: &str, name: &str, seconds: f64| exo_rpc::ShaderSnapGame {
            id: id.into(),
            name: name.into(),
            status_text: Some("Ready to compile".into()),
            in_add_all_ready: true,
            estimate: Some(est(seconds)),
            ..Default::default()
        };
        s.pc.shader_snap_games = vec![
            snap("demo:cyberpunk", "Cyberpunk 2077", 140.0),
            snap("demo:elden", "Elden Ring", 260.0),
            snap("demo:bg3", "Baldur's Gate 3", 610.0),
            snap("demo:hd2", "Helldivers 2", 900.0),
            snap("demo:cs2", "Counter-Strike 2", 70.0),
            snap("demo:hades2", "Hades II", 45.0),
            snap("demo:apex", "Apex Legends", 420.0),
            snap("demo:aw2", "Alan Wake 2", 1500.0),
        ];
        s.switch_room(Room::ExoAi);
        s
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_exo_ai_proof() {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(render_exo_ai_proof_inner)
            .expect("proof thread")
            .join()
            .expect("proof render");
    }

    fn render_exo_ai_proof_inner() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let mut capture_with =
            |name: &str, (w, h): (u32, u32), s: AppState, prep: &dyn Fn(&mut Runtime<AppState>)| {
                let mut rt =
                    Runtime::new(s, shell::view, (w as f32, h as f32), Env::new(true, 1.0));
                rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
                rt.set_glass_policy(rune::GlassPolicy::Glass);
                rt.frame(0.0);
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                prep(&mut rt);
                rt.frame(2.0 / 60.0);
                rt.settle_all();
                rt.frame(3.0 / 60.0);
                rt.settle_all();
                rt.frame(4.0 / 60.0);
                renderer.set_srgb_blend(rt.srgb_blend());
                renderer.set_fade_stops(rt.fade_stops());
                renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
                renderer.set_liquid_glass(rt.liquid_glass_frame());
                renderer.prepare(
                    &gpu.device,
                    &gpu.queue,
                    &mut rt.text.atlas,
                    &rt.instances,
                    (w, h),
                );
                let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
                let mut enc = gpu.device.create_command_encoder(&Default::default());
                renderer.draw(&mut enc, &target.view, rt.clear_color());
                target.copy(&mut enc);
                gpu.queue.submit([enc.finish()]);
                let pixels = target.read(&gpu.device);
                image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                    .expect("save proof png");
            };
        let none = |_: &mut Runtime<AppState>| {};
        let watched = || {
            let mut s = proof_state();
            feed_power_guard(&mut s, 40, true);
            s
        };
        capture_with("exo-ai-1920x1080.png", (1920, 1080), watched(), &none);
        capture_with("exo-ai-1280x720.png", (1280, 720), watched(), &none);
        capture_with("exo-ai-1920-full.png", (1920, 1500), watched(), &none);
        capture_with("exo-ai-1280-full.png", (1280, 2800), watched(), &none);
        capture_with(
            "exo-ai-1920-guard-unavailable.png",
            (1920, 1300),
            {
                let mut s = proof_state();
                s.pc.power_guard_ui.sidecar_missing = true;
                s
            },
            &none,
        );

        let live = |running: bool| {
            let mut live = watched();
            if running {
                live.pc.auto_tune_running = true;
                live.pc.auto_tune_completed_at = None;
                live.pc.auto_tune_stages =
                    crate::pc_state::compute_initial_auto_tune_stages(&live.pc, &live.settings);
                for (i, st) in live.pc.auto_tune_stages.iter_mut().enumerate() {
                    st.status = match i {
                        0 | 1 => crate::pc_state::AutoTuneStageStatus::Done,
                        2 => crate::pc_state::AutoTuneStageStatus::Active,
                        _ => crate::pc_state::AutoTuneStageStatus::Idle,
                    };
                }
            }
            live.pc.auto_tune_open = Some(crate::pc_state::AutoTuneStageId::System);
            live.pc.shaders_queue_running = true;
            if let Some(g) = live.pc.shader_snap_games.get_mut(2) {
                g.compiling = true;
                g.percent = Some(42.0);
            }
            if let Some(g) = live.pc.shader_snap_games.get_mut(4) {
                g.queued = true;
            }
            if let Some(part) = live.pc.auto_tune.as_mut().and_then(|t| t.parts.first_mut()) {
                part.state = "testing".into();
                part.minutes_left = Some(4.0);
            }
            live
        };
        capture_with("exo-ai-1920-live.png", (1920, 1300), live(true), &none);
        capture_with("exo-ai-1920-compile.png", (1920, 1300), live(false), &none);
        let mut menu = live(false);
        menu.pc.part_menu = Some(crate::pc_state::PcPartMenu::Display);
        capture_with("exo-ai-1920-menu.png", (1920, 1080), menu, &none);

        let facts = |menu: crate::pc_state::PcPartMenu| {
            let mut facts = watched();
            facts.pc.part_menu = Some(menu);
            facts.pc.hw_sensors_ui.audit = Some(exo_sensors::adaptive::HardwareAudit {
                audit_duration_ms: 1.0,
                smbios: Some(exo_sensors::smbios::SmbiosReport {
                    cpu_cores: Some(8),
                    cpu_threads: Some(16),
                    cpu_max_mhz: Some(5050),
                    dimms: (0..2)
                        .map(|i| exo_sensors::smbios::DimmInfo {
                            size_mb: 16384,
                            speed_mts: 6000,
                            configured_mts: 6000,
                            form_factor: 0x09,
                            memory_type: "DDR5".into(),
                            device_locator: format!("DIMM_{}2", if i == 0 { "A" } else { "B" }),
                            bank_locator: format!("Channel {}", if i == 0 { "A" } else { "B" }),
                        })
                        .collect(),
                    ..Default::default()
                }),
                gpu: None,
                drives: Vec::new(),
                stability_24h: Default::default(),
                pawnio: exo_sensors::pawnio_imc::PawnIoStatus {
                    installed: false,
                    dll_loadable: false,
                    note: String::new(),
                    timings: None,
                },
                findings: Vec::new(),
            });
            facts
        };
        let mut cpu = facts(crate::pc_state::PcPartMenu::Cpu);
        cpu.pc.hw_sensors_ui.busy = true;
        capture_with("exo-ai-1920-popover-cpu.png", (1920, 1080), cpu, &none);
        capture_with(
            "exo-ai-1920-popover-windows.png",
            (1920, 1080),
            facts(crate::pc_state::PcPartMenu::Windows),
            &none,
        );
        capture_with(
            "exo-ai-1920-popover-memory.png",
            (1920, 1080),
            facts(crate::pc_state::PcPartMenu::Memory),
            &none,
        );

        let mut checking = watched();
        checking.pc.updates_checking = 3;
        capture_with(
            "exo-ai-1920-updates-checking.png",
            (1920, 1080),
            checking,
            &none,
        );

        let mut many = watched();
        add_shader_games(&mut many, 14);
        let hover_tile = |rt: &mut Runtime<AppState>| {
            if let Some((r, _)) = rt.presented("shader-game-demo:elden") {
                rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[2] * 0.6);
            }
        };
        capture_with(
            "exo-ai-1920-shader-hover.png",
            (1920, 1080),
            many,
            &hover_tile,
        );
        let mut all = watched();
        add_shader_games(&mut all, 14);
        all.pc.shaders_show_all = true;
        capture_with("exo-ai-1920-shaders-all.png", (1920, 1800), all, &none);
    }

    fn settle(rt: &mut Runtime<AppState>, t: &mut f64) {
        for _ in 0..3 {
            rt.frame(*t);
            rt.settle_all();
            *t += 1.0 / 60.0;
        }
        rt.frame(*t);
    }

    #[test]
    fn exo_ai_every_live_tile_opens_its_anchored_popover() {
        use crate::pc_state::PcPartMenu;
        let tiles = [
            ("live-tile-cpu", PcPartMenu::Cpu),
            ("live-tile-gpu", PcPartMenu::GpuLive),
            ("live-tile-memory", PcPartMenu::Memory),
            ("live-tile-drives", PcPartMenu::Drives),
            ("live-tile-network", PcPartMenu::Network),
            ("live-tile-display", PcPartMenu::DisplayLive),
        ];
        for (key, menu) in tiles {
            let mut rt = Runtime::new(
                proof_state(),
                shell::view,
                (1920.0, 1080.0),
                Env::new(true, 1.0),
            );
            let mut t = 0.0;
            settle(&mut rt, &mut t);
            assert!(rt.presented(key).is_some(), "{key} should be on screen");
            rune::motion_gate::Run::tap(&mut rt, key);
            settle(&mut rt, &mut t);
            assert_eq!(
                rt.state.pc.part_menu,
                Some(menu),
                "{key} should open its popover"
            );
            let (pop, _) = rt.presented("pc-facts-pop").expect("live detail popover");
            let (cell, _) = rt.presented(key).expect("live tile");
            assert!(
                pop[1] >= cell[1] + cell[3] - 1.0 || pop[1] + pop[3] <= cell[1] + 1.0,
                "{key} popover should sit beside its tile"
            );
        }
    }

    #[test]
    fn exo_ai_part_facts_show_only_what_the_pc_reported() {
        let mut s = AppState::default();
        s.pc.system_about = Some(exo_rpc::SystemAbout {
            windows: Some("Windows 11 Pro".into()),
            windows_version: Some("25H2".into()),
            secure_boot: Some(true),
            network_adapter: Some("Intel(R) Ethernet Controller I226-V".into()),
            network_mbps: Some(2500.0),
            ..Default::default()
        });
        let win = super::part_facts(&s, crate::pc_state::PcPartMenu::Windows);
        assert!(win.rows.contains(&("Edition", "Windows 11 Pro".into())));
        assert!(win.rows.contains(&("Secure Boot", "On".into())));
        assert!(!win.rows.iter().any(|(k, _)| *k == "TPM"));
        let net = super::part_facts(&s, crate::pc_state::PcPartMenu::Network);
        assert!(
            net.rows
                .contains(&("Adapter", "Intel Ethernet Controller I226-V".into()))
        );
        assert!(net.rows.contains(&("Link speed", "2.5 Gbps".into())));
        let cpu = super::part_facts(&s, crate::pc_state::PcPartMenu::Cpu);
        assert!(cpu.rows.iter().all(|(_, v)| !v.is_empty()));
    }

    #[test]
    fn exo_ai_compact_auto_tune_card_shows_state_and_last_run() {
        let mut s = proof_state();
        s.pc.auto_tune_completed_at = Some(1_732_000_000);
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);
        let (card, _) = rt
            .presented("exo-ai-auto-tune-card")
            .expect("exo-ai-auto-tune-card");
        assert!(
            card[3] < 220.0,
            "Auto Tune card should stay compact without a 6-stage wall, got h={}",
            card[3]
        );
        assert!(rt.presented("exo-ai-auto-tune-summary").is_some());
        let a11y = rt.a11y_json();
        assert!(a11y.contains("Last run"));
        assert!(
            !a11y.contains("1732000000"),
            "Auto Tune summary must not render raw Unix epoch timestamps"
        );
        assert!(rt.find("ai-run-again").is_some());
        assert!(rt.find("ai-undo-auto-tune").is_some());
    }

    #[test]
    fn exo_ai_updates_check_shows_its_running_state() {
        let mut s = proof_state();
        s.pc.updates_checking = 2;
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);
        assert!(rt.presented("updates-check-spin").is_some());
        assert!(rt.presented("exo-ai-updates-status-Checking").is_some());
        assert!(rt.find("updates-check").is_none());

        let mut rt = Runtime::new(
            proof_state(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        let mut t = 0.0;
        settle(&mut rt, &mut t);
        rune::motion_gate::Run::tap(&mut rt, "updates-check");
        settle(&mut rt, &mut t);
        assert!(rt.state.pc.updates_checked);
        assert_eq!(rt.state.pc.updates_checking, 0);
    }

    #[test]
    fn exo_ai_hardware_check_runs_again() {
        let mut s = proof_state();
        s.pc.hw_sensors_ui.audit = Some(exo_sensors::adaptive::HardwareAudit {
            audit_duration_ms: 1.0,
            smbios: None,
            gpu: None,
            drives: Vec::new(),
            stability_24h: Default::default(),
            pawnio: exo_sensors::pawnio_imc::PawnIoStatus {
                installed: false,
                dll_loadable: false,
                note: String::new(),
                timings: None,
            },
            findings: Vec::new(),
        });
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);
        assert!(rt.presented("exo-ai-health-recheck").is_some());
        rt.state.pc.hw_sensors_ui.busy = true;
        settle(&mut rt, &mut t);
        assert!(rt.presented("exo-ai-health-running").is_some());
        assert!(rt.find("exo-ai-health-recheck").is_none());
        assert!(rt.presented("exo-ai-health-memory").is_some());
    }

    #[test]
    fn exo_ai_shaders_show_every_game_on_request_and_strip_marks() {
        assert_eq!(
            super::shader_title("Sekiro™: Shadows Die Twice®"),
            "Sekiro: Shadows Die Twice"
        );
        let mut s = proof_state();
        add_shader_games(&mut s, 14);
        let total = s.pc.shader_snap_games.len();
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);
        let cap = super::shader_columns(rt.state.chrome.top_bar_width) * super::SHADER_ROWS;
        let count = |rt: &Runtime<AppState>| {
            rt.state
                .pc
                .shader_snap_games
                .iter()
                .filter(|g| rt.find(&format!("shader-game-{}", g.id)).is_some())
                .count()
        };
        assert_eq!(count(&rt), cap);
        assert!(rt.find("shaders-show-all").is_some());
        rune::motion_gate::Run::tap(&mut rt, "shaders-show-all");
        settle(&mut rt, &mut t);
        assert!(rt.state.pc.shaders_show_all);
        assert_eq!(count(&rt), total);
    }

    #[test]
    fn exo_ai_shader_pill_says_what_the_tile_will_do() {
        assert_eq!(
            super::shader_pill(true, Some(42.6), false, false),
            "Compiling 42%"
        );
        assert_eq!(super::shader_pill(true, None, false, false), "Compiling");
        assert_eq!(super::shader_pill(false, None, true, false), "Queued");
        assert_eq!(super::shader_pill(false, None, false, true), "Up to date");
        assert_eq!(super::shader_pill(false, None, false, false), "Compile");

        let s = proof_state();
        let id = s.pc.shader_snap_games[2].id.clone();
        let name = s.pc.shader_snap_games[2].name.clone();
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        rt.poll = Some(|st, now, tx| st.tick_shaders(now, tx));
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        rt.update_if(|st, tx| {
            st.apply_host_event_with_tx(
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "state".into(),
                    data: serde_json::json!({
                        "rev": 1,
                        "app": { "status": "compiling", "scanning": false },
                        "queue": {
                            "running": true,
                            "compiling": true,
                            "paused": false,
                            "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 0, "total": 1000, "percent": 0.0 },
                            "waiting": [],
                            "finished": []
                        }
                    }),
                }),
                Some(tx),
            )
        });
        settle(&mut rt, &mut t);
        assert!(rt.presented(&format!("shader-fill-{id}")).is_none());

        rt.update_if(|st, tx| {
            st.apply_host_event_with_tx(
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "progress".into(),
                    data: serde_json::json!({
                        "rev": 2,
                        "queue": {
                            "running": true,
                            "compiling": true,
                            "paused": false,
                            "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 420, "total": 1000, "percent": 42.0 },
                            "waiting": [],
                            "finished": []
                        }
                    }),
                }),
                Some(tx),
            )
        });
        settle(&mut rt, &mut t);
        assert!(rt.presented(&format!("shader-fill-{id}")).is_some());
        assert!(rt.presented(&format!("shader-pill-text-{id}")).is_some());
        assert_eq!(
            rt.state.pc.shaders_board.live.active_pill.get().as_ref(),
            "Compiling 42%"
        );
    }

    #[test]
    fn exo_ai_shaders_advancing_progress_shows_compiling_and_zero_commits_per_tick() {
        let s = proof_state();
        let id = s.pc.shader_snap_games[0].id.clone();
        let name = s.pc.shader_snap_games[0].name.clone();
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        rt.poll = Some(|st, now, tx| st.tick_shaders(now, tx));
        rt.check_live_only(false);
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        let send_ev = |rt: &mut Runtime<AppState>, ev_name: &str, data: serde_json::Value| {
            rt.update_if(|st, tx| {
                st.apply_host_event_with_tx(
                    exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                        name: ev_name.into(),
                        data,
                    }),
                    Some(tx),
                )
            });
        };

        send_ev(
            &mut rt,
            "state",
            serde_json::json!({
                "rev": 1,
                "app": { "status": "compiling", "scanning": false },
                "queue": {
                    "running": true,
                    "compiling": true,
                    "paused": false,
                    "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 0, "total": 1000, "percent": 0.0 },
                    "waiting": [],
                    "finished": []
                }
            }),
        );
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.shaders_board.work_phase,
            crate::shaders_board::ShaderWorkPhase::WaitingForProgress
        );
        assert!(rt.presented(&format!("shader-progress-{id}")).is_none());
        assert!(rt.find("shaders-pause").is_none());

        send_ev(
            &mut rt,
            "progress",
            serde_json::json!({
                "rev": 2,
                "queue": {
                    "running": true,
                    "compiling": true,
                    "paused": false,
                    "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 100, "total": 1000, "percent": 10.0 },
                    "waiting": [],
                    "finished": []
                }
            }),
        );
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.shaders_board.work_phase,
            crate::shaders_board::ShaderWorkPhase::Working
        );
        assert!(rt.presented(&format!("shader-progress-{id}")).is_some());
        assert!(rt.presented(&format!("shader-fill-{id}")).is_some());
        assert!(rt.presented("shaders-pause").is_some());
        assert!(rt.presented("shaders-stop").is_some());
        assert_eq!(
            rt.state.pc.shaders_board.live.active_pill.get().as_ref(),
            "Compiling 10%"
        );
        assert_eq!(
            rt.state.pc.shaders_board.live.active_sub.get().as_ref(),
            "10% · 100 of 1,000 shaders"
        );
        assert!(
            rt.state
                .pc
                .shaders_board
                .live
                .summary
                .get()
                .contains("100 of 1,000 shaders")
        );
        assert!(
            !rt.state
                .pc
                .shaders_board
                .live
                .summary
                .get()
                .to_ascii_lowercase()
                .contains("pipeline")
        );

        let commits_before = rune::commit_generation();
        let rt_commits_before = rt.stats.commits;
        let bar_before = rt.state.pc.shaders_board.live.bar_rect.get()[2];
        for step in 1..=10_u64 {
            let done = 100 + step * 80;
            let pct = done as f64 / 10.0;
            send_ev(
                &mut rt,
                "progress",
                serde_json::json!({
                    "rev": 2 + step,
                    "queue": {
                        "running": true,
                        "compiling": true,
                        "paused": false,
                        "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": done, "total": 1000, "percent": pct },
                        "waiting": [],
                        "finished": []
                    }
                }),
            );
            rt.frame(0.25);
        }
        assert_eq!(rune::commit_generation() - commits_before, 0);
        assert_eq!(rt.stats.commits - rt_commits_before, 0);
        assert!(rt.live_only_warnings().is_empty());
        assert_eq!(
            rt.state.pc.shaders_board.live.active_pill.get().as_ref(),
            "Compiling 90%"
        );
        assert_eq!(
            rt.state.pc.shaders_board.live.active_sub.get().as_ref(),
            "90% · 900 of 1,000 shaders"
        );
        assert!(rt.state.pc.shaders_board.live.bar_rect.get()[2] > bar_before);
    }

    #[test]
    fn exo_ai_shaders_frozen_counters_stall_after_bound_and_heartbeat_prevents_false_stall() {
        let s = proof_state();
        let id = s.pc.shader_snap_games[0].id.clone();
        let name = s.pc.shader_snap_games[0].name.clone();
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        rt.poll = Some(|st, now, tx| st.tick_shaders(now, tx));
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        let send_ev = |rt: &mut Runtime<AppState>, ev_name: &str, data: serde_json::Value| {
            rt.update_if(|st, tx| {
                st.apply_host_event_with_tx(
                    exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                        name: ev_name.into(),
                        data,
                    }),
                    Some(tx),
                )
            });
        };

        send_ev(
            &mut rt,
            "state",
            serde_json::json!({
                "rev": 1,
                "app": { "status": "compiling", "scanning": false },
                "queue": {
                    "running": true,
                    "compiling": true,
                    "paused": false,
                    "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 10, "total": 500, "percent": 2.0 },
                    "waiting": [],
                    "finished": []
                }
            }),
        );
        send_ev(
            &mut rt,
            "progress",
            serde_json::json!({
                "rev": 2,
                "queue": {
                    "running": true,
                    "compiling": true,
                    "paused": false,
                    "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 20, "total": 500, "percent": 4.0, "currentItem": "ShaderA", "heartbeat": 1 },
                    "waiting": [],
                    "finished": []
                }
            }),
        );
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.shaders_board.work_phase,
            crate::shaders_board::ShaderWorkPhase::Working
        );

        rt.frame(15.0);
        send_ev(
            &mut rt,
            "progress",
            serde_json::json!({
                "rev": 3,
                "queue": {
                    "running": true,
                    "compiling": true,
                    "paused": false,
                    "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 20, "total": 500, "percent": 4.0, "currentItem": "ShaderA", "heartbeat": 2 },
                    "waiting": [],
                    "finished": []
                }
            }),
        );
        rt.frame(15.0);
        assert_eq!(
            rt.state.pc.shaders_board.work_phase,
            crate::shaders_board::ShaderWorkPhase::Working
        );
        assert!(rt.presented("exo-ai-shaders-stalled").is_none());

        send_ev(
            &mut rt,
            "progress",
            serde_json::json!({
                "rev": 4,
                "queue": {
                    "running": true,
                    "compiling": true,
                    "paused": false,
                    "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 20, "total": 500, "percent": 4.0, "currentItem": "ShaderA", "heartbeat": 2 },
                    "waiting": [],
                    "finished": []
                }
            }),
        );
        rt.frame(6.0);
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.shaders_board.work_phase,
            crate::shaders_board::ShaderWorkPhase::Stalled
        );
        assert!(rt.presented("exo-ai-shaders-stalled").is_some());
        assert!(rt.presented("shaders-retry").is_some());
        assert!(rt.presented(&format!("shader-progress-{id}")).is_none());

        let stub_state = proof_state();
        let stub_id = stub_state.pc.shader_snap_games[0].id.clone();
        let mut stub_rt = Runtime::new(
            stub_state,
            shell::view,
            (1920.0, 1500.0),
            Env::new(true, 1.0),
        );
        stub_rt.poll = Some(|st, now, tx| st.tick_shaders(now, tx));
        let mut st_t = 0.0;
        settle(&mut stub_rt, &mut st_t);
        stub_rt.update_if(|st, tx| {
            st.apply_host_event_with_tx(
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "state".into(),
                    data: serde_json::json!({
                        "rev": 2,
                        "app": { "status": "compiling", "scanning": false },
                        "queue": { "running": true, "paused": false, "items": [{ "id": stub_id }] }
                    }),
                }),
                Some(tx),
            )
        });
        settle(&mut stub_rt, &mut st_t);
        assert_eq!(
            stub_rt.state.pc.shaders_board.work_phase,
            crate::shaders_board::ShaderWorkPhase::WaitingForProgress
        );
        assert!(
            stub_rt
                .presented(&format!("shader-progress-{stub_id}"))
                .is_none()
        );
        stub_rt.frame(crate::shaders_board::SHADER_STALL_TIMEOUT_SECS + 1.0);
        settle(&mut stub_rt, &mut st_t);
        assert_eq!(
            stub_rt.state.pc.shaders_board.work_phase,
            crate::shaders_board::ShaderWorkPhase::Stalled
        );
        assert!(stub_rt.presented("exo-ai-shaders-stalled").is_some());
        assert!(stub_rt.presented("shaders-retry").is_some());
    }

    #[test]
    fn exo_ai_shaders_not_supported_and_incapable_engine_show_reduced_state() {
        let s = proof_state();
        let first_id = s.pc.shader_snap_games[0].id.clone();
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);
        assert!(rt.find("shaders-compile").is_some());

        rt.update_if(|st, tx| {
            st.apply_host_event_with_tx(
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "addon".into(),
                    data: serde_json::json!({
                        "state": "running",
                        "canCompile": false,
                        "capabilityReason": "Precompiling is unavailable in this build."
                    }),
                }),
                Some(tx),
            )
        });
        rt.update_if(|st, tx| {
            st.apply_host_event_with_tx(
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "state".into(),
                    data: serde_json::json!({
                        "rev": 1,
                        "app": {
                            "status": "idle",
                            "gpu": { "driverLine": "Driver 576.28" },
                            "cache": { "usedText": "2.4 GB", "limitText": "managed by driver" }
                        },
                        "games": [
                            { "id": first_id, "name": "Cyberpunk 2077", "cacheText": "1.2 GB", "statusText": "Ready to compile" }
                        ],
                        "queue": { "running": false, "paused": false }
                    }),
                }),
                Some(tx),
            )
        });
        settle(&mut rt, &mut t);
        assert!(rt.presented("exo-ai-shaders-reduced").is_some());
        assert!(rt.find("shaders-compile").is_none());
        assert!(rt.find("shaders-pause").is_none());
        assert!(rt.find("shaders-stop").is_none());
        assert!(rt.presented("shaders-refresh").is_some());
        assert!(rt.presented(&format!("shader-game-{first_id}")).is_some());
        assert!(rt.presented(&format!("shader-pill-{first_id}")).is_none());

        let mut s2 = proof_state();
        s2.pc.shaders_old_driver_note = Some("2.1 GB old driver cache".into());
        let mut rt2 = Runtime::new(s2, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t2 = 0.0;
        settle(&mut rt2, &mut t2);
        rt2.update(|st, _| {
            st.apply_shaders_step_reply(
                "free-old",
                "cache.freeOldDriver",
                &serde_json::json!({}),
                &serde_json::json!({ "ok": false, "notSupported": true, "message": "Not supported on this driver." }),
            );
        });
        settle(&mut rt2, &mut t2);
        assert!(rt2.presented("exo-ai-shaders-error").is_some());
        assert!(
            rt2.state
                .pc
                .shaders_board
                .disabled_actions
                .contains("free-old")
        );

        rt2.update(|st, _| {
            st.apply_shaders_step_reply(
                "compile",
                "queue.start",
                &serde_json::json!({}),
                &serde_json::json!({ "ok": false, "notSupported": true, "message": "Not supported" }),
            );
        });
        settle(&mut rt2, &mut t2);
        assert!(!rt2.state.pc.shaders_board.can_compile);
        assert!(rt2.presented("exo-ai-shaders-reduced").is_some());
        assert!(rt2.find("shaders-compile").is_none());
    }

    #[test]
    fn exo_ai_shaders_zero_pipelines_shows_nothing_to_compile() {
        let s = proof_state();
        let id = s.pc.shader_snap_games[0].id.clone();
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        rt.update_if(|st, tx| {
            st.pc
                .shaders_board
                .note_compile_requested(&[id.clone()]);
            st.apply_host_event_with_tx(
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "state".into(),
                    data: serde_json::json!({
                        "rev": 5,
                        "app": { "status": "idle", "scanning": false },
                        "games": [
                            { "id": id, "name": "Cyberpunk 2077", "status": "warmed", "statusText": "Warmed", "pipelines": 0, "inAddAllReady": false, "tone": "accent" }
                        ],
                        "queue": {
                            "running": false,
                            "compiling": false,
                            "paused": false,
                            "waiting": [],
                            "finished": [
                                { "id": id, "name": "Cyberpunk 2077", "stage": "done", "done": 0, "total": 0 }
                            ]
                        }
                    }),
                }),
                Some(tx),
            )
        });
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.shaders_board.game_outcomes.get(&id),
            Some(&crate::shaders_board::ShaderGameOutcome::NothingFound)
        );
        assert!(
            rt.presented(&format!(
                "shader-sub-{id}-{}",
                crate::shaders_board::SHADER_NOTHING_TO_COMPILE
            ))
            .is_some()
        );
        assert!(
            rt.presented(&format!("shader-pill-text-{id}-Compiled"))
                .is_none()
        );
    }

    #[test]
    fn exo_ai_shaders_real_completion_shows_done_with_counts() {
        let s = proof_state();
        let id = s.pc.shader_snap_games[0].id.clone();
        let name = s.pc.shader_snap_games[0].name.clone();
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        rt.poll = Some(|st, now, tx| st.tick_shaders(now, tx));
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        rt.update_if(|st, tx| {
            st.pc
                .shaders_board
                .note_compile_requested(&[id.clone()]);
            st.apply_host_event_with_tx(
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "state".into(),
                    data: serde_json::json!({
                        "rev": 1,
                        "app": { "status": "compiling", "scanning": false },
                        "games": [
                            { "id": id, "name": name, "compiling": true, "queued": true, "inAddAllReady": false }
                        ],
                        "queue": {
                            "running": true,
                            "compiling": true,
                            "paused": false,
                            "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 0, "total": 1200, "percent": 0.0 },
                            "waiting": [],
                            "finished": []
                        }
                    }),
                }),
                Some(tx),
            )
        });
        rt.update_if(|st, tx| {
            st.apply_host_event_with_tx(
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "progress".into(),
                    data: serde_json::json!({
                        "rev": 2,
                        "queue": {
                            "running": true,
                            "compiling": true,
                            "paused": false,
                            "current": { "id": id, "name": name, "stage": "warming", "stageText": "Compiling", "done": 600, "total": 1200, "percent": 50.0 },
                            "waiting": [],
                            "finished": []
                        }
                    }),
                }),
                Some(tx),
            )
        });
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.shaders_board.work_phase,
            crate::shaders_board::ShaderWorkPhase::Working
        );

        rt.update_if(|st, tx| {
            st.apply_host_event_with_tx(
                exo_rpc::HostEvent::ShadersEvent(exo_rpc::ShadersEventPayload {
                    name: "state".into(),
                    data: serde_json::json!({
                        "rev": 3,
                        "app": { "status": "idle", "scanning": false },
                        "games": [
                            { "id": id, "name": name, "status": "warmed", "statusText": "Warmed", "pipelines": 1200, "inAddAllReady": false, "tone": "accent" }
                        ],
                        "queue": {
                            "running": false,
                            "compiling": false,
                            "paused": false,
                            "waiting": [],
                            "finished": [
                                { "id": id, "name": name, "stage": "done", "done": 1200, "total": 1200 }
                            ]
                        }
                    }),
                }),
                Some(tx),
            )
        });
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.shaders_board.work_phase,
            crate::shaders_board::ShaderWorkPhase::Idle
        );
        assert!(rt.presented(&format!("shader-progress-{id}")).is_none());
        assert!(
            rt.presented(&format!("shader-sub-{id}-Compiled · 1,200 shaders"))
                .is_some()
        );
        assert!(
            rt.presented("exo-ai-shaders-summary-Done · 1,200 shaders compiled")
                .is_some()
        );
    }

    #[test]
    fn exo_ai_power_guard_folds_into_graphics_live_tile_and_warns_on_fault() {
        let mut s = proof_state();
        feed_power_guard(&mut s, 30, true);
        let marks = s.pc.power_guard_ui.trace.len();
        assert_eq!(marks, 30);
        s.ingest_live_sample_for_test(crate::hw_sensors::LiveTelemetrySample::default(), None);
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1300.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);
        assert!(rt.presented("live-tile-gpu").is_some());
        assert!(rt.presented("exo-ai-power-guard-card").is_none());
        assert!(
            rt.state
                .pc
                .hw_sensors_ui
                .live
                .gpu
                .secondary_a
                .get()
                .contains("W")
        );

        let warn_state = hub_demo_state(false, true);
        let mut rt = Runtime::new(
            warn_state,
            shell::view,
            (1920.0, 1300.0),
            Env::new(true, 1.0),
        );
        let mut t = 0.0;
        settle(&mut rt, &mut t);
        assert!(rt.presented("live-tile-gpu-alert").is_some());
        assert_eq!(
            rt.state.pc.hw_sensors_ui.live.gpu.tone,
            crate::hw_sensors::LiveTone::Bad
        );
    }

    fn add_shader_games(s: &mut AppState, n: usize) {
        let names = [
            "Sekiro™: Shadows Die Twice",
            "CONTROL Resonant",
            "Thymesia",
            "007 First Light",
            "Mortal Shell II",
            "Roblox",
            "Hell is Us",
            "Beast of Reincarnation",
            "Phantom Blade Zero",
            "DOOM: The Dark Ages®",
        ];
        for i in 0..n {
            s.pc.shader_snap_games.push(exo_rpc::ShaderSnapGame {
                id: format!("demo:extra-{i}"),
                name: names[i % names.len()].into(),
                status_text: Some("Ready to compile".into()),
                in_add_all_ready: true,
                estimate: Some(exo_rpc::ShaderEstimate {
                    seconds: 300.0 + 60.0 * i as f64,
                    low_seconds: None,
                    learned: false,
                }),
                ..Default::default()
            });
        }
    }

    fn feed_power_guard(s: &mut AppState, n: u64, with_cut: bool) {
        use exo_power_guard::types::{BackendKind, GpuSnapshot, GpuVendor};
        s.pc.power_guard_ui.dev_mock_actions = true;
        s.pc.power_guard_ui.set_journal_path(
            std::env::temp_dir().join(format!("exo-ui-pg-proof-{}.journal", std::process::id())),
        );
        for i in 0..n {
            let wave = ((i as f64) * 0.45).sin();
            let ramp = (i as f64 / n as f64) * 60.0;
            s.ingest_power_guard_snapshot_for_test(GpuSnapshot {
                timestamp_ms: 10_000 + i * 1_000,
                backend: BackendKind::NvidiaNvmlNvapi,
                vendor: GpuVendor::Nvidia,
                name: "NVIDIA GeForce RTX 3070".into(),
                pci_bus: Some(7),
                core_temp_c: Some(58.0 + ramp * 0.25 + wave * 2.0),
                hotspot_temp_c: None,
                memory_temp_c: None,
                board_power_w: Some(120.0 + ramp + wave * 18.0),
                power_limit_w: Some(240.0),
                enforced_power_limit_w: Some(240.0),
                min_power_limit_w: Some(100.0),
                max_power_limit_w: Some(270.0),
                power_pct: Some(50.0),
                gpu_clock_mhz: Some(1905),
                mem_clock_mhz: Some(7001),
                vram_used_mb: Some(5200),
                vram_total_mb: Some(8192),
                gpu_util_pct: Some((72.0 + wave * 20.0) as u32),
                fan_pct: Some(55),
                fan_rpm: Some(1650),
                pstate: Some(0),
                pcie_gen: Some(4),
                pcie_width: Some(16),
                temp_target_c: Some(83),
                temp_max_c: Some(93),
                temp_slowdown_c: Some(95),
                throttle_flags: 0,
                connector: None,
            });
        }
        if with_cut {
            let at = 10_000 + (n * 2 / 3) * 1_000;
            s.pc.power_guard_ui
                .live
                .session_log
                .push(exo_power_guard::recorder::SessionEvent {
                    timestamp_ms: at,
                    kind: "power-limit-lowered".into(),
                    detail: "Lowered GPU power limit to 168 W".into(),
                });
        }
    }

    #[test]
    fn exo_ai_spec_formatting_matches_react() {
        let about = exo_rpc::SystemAbout {
            windows: Some("Windows 11 Pro".into()),
            windows_version: Some("26H2".into()),
            ..Default::default()
        };
        assert_eq!(super::format_windows_label(Some(&about)), "Windows 11 26H2");

        let insider = exo_rpc::SystemAbout {
            windows: Some("Windows 11 Pro Insider Preview".into()),
            windows_version: Some("26300".into()),
            ..Default::default()
        };
        assert_eq!(
            super::format_windows_label(Some(&insider)),
            "Windows 11 Insider 26300"
        );

        assert_eq!(
            super::short_drive_model("Samsung SSD 990 PRO with Heatsink 2TB"),
            "Samsung 990 PRO"
        );
        assert_eq!(
            super::short_drive_model("WD_BLACK SN850X 2000GB"),
            "WD_BLACK SN850X"
        );
        assert_eq!(
            super::short_drive_model("Crucial® P5 Plus (TM) Solid State Drive 2 TB"),
            "Crucial P5 Plus"
        );
    }

    #[test]
    fn exo_ai_shader_subtitle_and_estimate_parity() {
        let est = |seconds: f64, low_seconds: Option<f64>, learned: bool| exo_rpc::ShaderEstimate {
            seconds,
            low_seconds,
            learned,
        };

        assert_eq!(
            super::format_shader_estimate(&est(30.0, None, false)),
            "under a minute"
        );
        assert_eq!(
            super::format_shader_estimate(&est(120.0, None, false)),
            "1–3 min"
        );
        assert_eq!(
            super::format_shader_estimate(&est(200.0, None, false)),
            "2–5 min"
        );
        assert_eq!(
            super::format_shader_estimate(&est(600.0, None, false)),
            "5–15 min"
        );
        assert_eq!(
            super::format_shader_estimate(&est(900.0, Some(10.0), true)),
            "up to 15 min"
        );
        assert_eq!(
            super::format_shader_estimate(&est(3600.0, Some(10.0), false)),
            "up to 1 h"
        );
        assert_eq!(
            super::format_shader_estimate(&est(12600.0, Some(10.0), false)),
            "up to 3 h 30 min"
        );
        assert_eq!(
            super::format_shader_estimate(&est(6000.0, None, true)),
            "about 1 h 40 min"
        );
        assert_eq!(
            super::format_shader_estimate(&est(45.0, None, true)),
            "under a minute"
        );
        assert_eq!(super::shader_range_text(7200.0, 25200.0), "2–7 h");
        assert_eq!(super::shader_range_text(5400.0, 10800.0), "1 h 30 min–3 h");
        assert_eq!(super::shader_range_text(850.0, 900.0), "about 15 min");

        let needs_rebuild = exo_rpc::ShaderSnapGame {
            id: "g1".into(),
            name: "CONTROL Resonant".into(),
            status_text: Some("Needs rebuilding".into()),
            tone: Some("warn".into()),
            in_add_all_ready: true,
            estimate: Some(est(120.0, None, false)),
            ..Default::default()
        };
        assert_eq!(
            super::shader_poster_subtitle(&needs_rebuild, None, needs_rebuild.estimate.as_ref()),
            "1–3 min"
        );

        let needs_rebuild_no_est = exo_rpc::ShaderSnapGame {
            estimate: None,
            ..needs_rebuild.clone()
        };
        assert_eq!(
            super::shader_poster_subtitle(&needs_rebuild_no_est, None, None),
            "Needs rebuilding"
        );

        let mut est_map = std::collections::HashMap::new();
        est_map.insert("roblox".to_string(), 600.0);
        let ready_from_map = exo_rpc::ShaderSnapGame {
            id: "roblox".into(),
            name: "Roblox".into(),
            status_text: Some("Ready to compile".into()),
            in_add_all_ready: true,
            ..Default::default()
        };
        let resolved = super::resolve_shader_estimate(&ready_from_map, &est_map);
        assert_eq!(
            super::shader_poster_subtitle(&ready_from_map, None, resolved.as_ref()),
            "5–15 min"
        );

        let warmed = exo_rpc::ShaderSnapGame {
            id: "warmed".into(),
            name: "Hades".into(),
            status_text: Some("Warmed".into()),
            tone: Some("good".into()),
            in_add_all_ready: false,
            estimate: Some(est(600.0, None, false)),
            ..Default::default()
        };
        assert_eq!(
            super::shader_poster_subtitle(&warmed, None, warmed.estimate.as_ref()),
            "Warmed"
        );

        let needs_recording = exo_rpc::ShaderSnapGame {
            id: "rec".into(),
            name: "New Game".into(),
            status_text: Some("Needs a 5-min recording".into()),
            tone: Some("warn".into()),
            in_add_all_ready: false,
            estimate: Some(est(600.0, None, false)),
            ..Default::default()
        };
        assert_eq!(
            super::shader_poster_subtitle(
                &needs_recording,
                None,
                needs_recording.estimate.as_ref()
            ),
            "Needs a 5-min recording"
        );

        let queued = exo_rpc::ShaderSnapGame {
            id: "q1".into(),
            name: "Thymesia".into(),
            status_text: Some("Needs rebuilding".into()),
            queued: true,
            in_add_all_ready: true,
            estimate: Some(est(200.0, None, false)),
            ..Default::default()
        };
        assert_eq!(
            super::shader_poster_subtitle(&queued, Some(1), queued.estimate.as_ref()),
            "Next · 2–5 min"
        );
        assert_eq!(
            super::shader_poster_subtitle(&queued, Some(2), queued.estimate.as_ref()),
            "#2 · 2–5 min"
        );
        assert_eq!(
            super::shader_poster_subtitle(&queued, Some(1), None),
            "Next"
        );

        let compiling_pct = exo_rpc::ShaderSnapGame {
            id: "c1".into(),
            name: "Wuthering Waves".into(),
            compiling: true,
            percent: Some(42.9),
            ..Default::default()
        };
        assert_eq!(
            super::shader_poster_subtitle(&compiling_pct, None, None),
            ""
        );

        let compiling_stage = exo_rpc::ShaderSnapGame {
            id: "c2".into(),
            name: "Wuthering Waves".into(),
            compiling: true,
            status_text: Some("Linking pipelines".into()),
            ..Default::default()
        };
        assert_eq!(
            super::shader_poster_subtitle(&compiling_stage, None, None),
            "Preparing shaders"
        );
        assert_eq!(
            crate::shaders_board::plain_shader_words("1,200 pipelines (PSO)"),
            "1,200 shaders (shader)"
        );

        let prep = |state: &str, message: Option<&str>| exo_rpc::ShaderPrepareGame {
            id: "p".into(),
            title: "Game".into(),
            state: state.into(),
            message: message.map(str::to_string),
        };
        assert_eq!(
            super::shader_prepare_subtitle(&prep("running", None)),
            "Preparing shaders for its first launch"
        );
        assert_eq!(
            super::shader_prepare_subtitle(&prep("stale", None)),
            "Driver changed"
        );
        assert_eq!(
            super::shader_prepare_subtitle(&prep("ready", Some("1–3 min"))),
            "1–3 min"
        );
        assert_eq!(
            super::shader_prepare_subtitle(&prep("ready", None)),
            "First launch"
        );
    }

    #[test]
    fn tune_cpu_and_gpu_always_arm_without_changing_width_and_stop_works_via_keyboard_and_a11y() {
        let mut s = AppState::default();
        s.pc.auto_tune = Some(exo_rpc::AutoTuneState {
            ok: true,
            parts: vec![
                exo_rpc::TunePart {
                    id: "ryzen".into(),
                    state: "ready".into(),
                    minutes: 78.0,
                    warning: None,
                    ..Default::default()
                },
                exo_rpc::TunePart {
                    id: "gpu".into(),
                    state: "ready".into(),
                    minutes: 15.0,
                    warning: Some("Runs stress tests".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        s.switch_room(Room::ExoAi);
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1440.0, 960.0),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(|st, now, tx| st.sync_and_tick_notices(now, tx));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (cpu_before, _) = rt.presented("ai-tune-cpu").expect("ai-tune-cpu");
        let (cx, cy) = rt.find("ai-tune-cpu").expect("find ai-tune-cpu");
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        assert_eq!(
            rt.state.pc.auto_tune.as_ref().unwrap().parts[0].state,
            "ready"
        );
        assert!(rt.state.is_confirm_armed("tune:ryzen"));
        let (cpu_armed, _) = rt.presented("ai-tune-cpu").expect("ai-tune-cpu armed");
        assert!((cpu_armed[2] - cpu_before[2]).abs() < 0.5);
        let a11y_armed = rt.a11y_json();
        assert!(a11y_armed.contains("Start the test? It takes about 78 min"));

        rt.frame(5.0);
        assert!(!rt.state.is_confirm_armed("tune:ryzen"));

        let (gx, gy) = rt.find("ai-tune-gpu").expect("find ai-tune-gpu");
        let (gpu_before, _) = rt.presented("ai-tune-gpu").expect("ai-tune-gpu");
        rt.pointer_down(gx, gy);
        rt.pointer_up(gx, gy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.is_confirm_armed("tune:gpu"));
        let (gpu_armed, _) = rt.presented("ai-tune-gpu").expect("ai-tune-gpu armed");
        assert!((gpu_armed[2] - gpu_before[2]).abs() < 0.5);
        let a11y_gpu = rt.a11y_json();
        assert!(a11y_gpu.contains("Start the test? It takes about 15 min"));

        rt.update(|st, _| st.switch_room(Room::Library));
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.is_confirm_armed("tune:gpu"));

        rt.update(|st, _| st.switch_room(Room::ExoAi));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (cx, cy) = rt.find("ai-tune-cpu").expect("find ai-tune-cpu again");
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.is_confirm_armed("tune:ryzen"));
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.pc.auto_tune.as_ref().unwrap().parts[0].state,
            "testing"
        );

        assert!(rt.accessibility_action("tune-stop-ryzen", rune::accesskit::Action::Click, None));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.pc.auto_tune.as_ref().unwrap().parts[0].state,
            "ready"
        );

        rt.update(|st, _| {
            st.pc.auto_tune.as_mut().unwrap().parts[0].state = "testing".into();
        });
        rt.frame(1.0 / 60.0);
        rt.update(|_, tx| tx.focus("tune-stop-ryzen", true));
        rt.frame(1.0 / 60.0);
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.pc.auto_tune.as_ref().unwrap().parts[0].state,
            "ready"
        );

        rt.update(|st, _| {
            st.pc.auto_tune.as_mut().unwrap().parts[0].state = "testing".into();
        });
        rt.frame(1.0 / 60.0);
        rt.update(|_, tx| tx.focus("tune-stop-ryzen", true));
        rt.frame(1.0 / 60.0);
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(" ".into()),
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.pc.auto_tune.as_ref().unwrap().parts[0].state,
            "ready"
        );
    }

    #[test]
    fn exo_ai_views_hide_developer_strings_and_raw_monitor_ids() {
        assert_eq!(
            super::friendly_display_name("onn 100002487", 0, 1),
            "Main display"
        );
        assert_eq!(
            super::friendly_display_name("GSM5B09", 0, 1),
            "Main display"
        );
        assert_eq!(
            super::friendly_display_name("Generic PnP Monitor", 1, 2),
            "Display 2"
        );
        assert_eq!(
            super::friendly_display_name("ASUS ROG Swift OLED", 0, 1),
            "ASUS ROG Swift OLED"
        );

        let mut s = AppState::default();
        s.room = Room::ExoAi;
        s.pc.display_state = Some(exo_rpc::DisplayState {
            displays: vec![exo_rpc::DisplayScreen {
                name: "onn 100002487".into(),
                is_best: true,
                ..Default::default()
            }],
            ..Default::default()
        });
        s.pc.auto_tune_open = Some(crate::pc_state::AutoTuneStageId::Graphics);
        s.pc.part_menu = Some(crate::pc_state::PcPartMenu::Graphics);
        s.pc.gpu_tuning_ui.state = Some(Box::new(exo_rpc::GpuManualTuningState {
            mode: "auto".into(),
            status_line: "Auto (stock) · NVML fallback".into(),
            capabilities: exo_rpc::GpuTuningCapabilities {
                fallback_reason: Some(
                    "Private NVAPI struct version did not answer on this driver; switched to NVML."
                        .into(),
                ),
                ..Default::default()
            },
            ..Default::default()
        }));
        s.pc.autopilot = Some(exo_rpc::AutopilotState {
            timer_global: Some(exo_rpc::AutopilotTimerGlobal {
                needed_for_win11: true,
                enabled: true,
                ..Default::default()
            }),
            ..Default::default()
        });

        let summary = crate::pc_state::autopilot_active_summary(s.pc.autopilot.as_ref().unwrap());
        assert!(
            !summary.contains("GlobalTimerResolutionRequests"),
            "{summary}"
        );

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1440.0, 960.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let a11y = rt.a11y_json();
        for forbidden in [
            "onn 100002487",
            "NVAPI",
            "NVML",
            "Direct Rust FFI",
            "GlobalTimerResolutionRequests",
            "Hardware telemetry & DRS",
        ] {
            assert!(
                !a11y.contains(forbidden),
                "developer text {forbidden:?} leaked into Exo AI UI"
            );
        }
    }

    #[test]
    fn live_tile_popover_focuses_close_and_dismisses_on_escape() {
        let mut rt = Runtime::new(
            proof_state(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        rune::motion_gate::Run::tap(&mut rt, "live-tile-gpu");
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.part_menu,
            Some(crate::pc_state::PcPartMenu::GpuLive)
        );
        assert!(rt.presented("pc-part-menu-close").is_some());
        let focused = rt
            .elements()
            .into_iter()
            .find(|el| el.focused)
            .and_then(|el| el.key);
        assert_eq!(
            focused.as_deref(),
            Some("pc-part-menu-close"),
            "opening Graphics popover must move focus to pc-part-menu-close"
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.part_menu, None,
            "Escape must dismiss the Graphics popover"
        );
    }

    #[test]
    fn exo_ai_live_dot_does_not_loop_and_disabled_tune_and_pawnio_are_clean() {
        use rune::motion_gate::Run;

        let mut s = proof_state();
        s.pc.autopilot = Some(exo_rpc::AutopilotState {
            on: true,
            now: Some(exo_rpc::AutopilotNow {
                game: "Elden Ring".into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        s.pc.auto_tune = Some(exo_rpc::AutoTuneState {
            ok: true,
            parts: vec![
                exo_rpc::TunePart {
                    id: "ryzen".into(),
                    state: "needs-driver".into(),
                    ..Default::default()
                },
                exo_rpc::TunePart {
                    id: "gpu".into(),
                    state: "ready".into(),
                    blocked: Some("Close running games first.".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(false);
        let mut run = Run::new(rt, 120.0);
        run.idle(1.0);
        let a11y = run.rt.a11y_json();
        assert!(!a11y.contains("Get PawnIO"), "Get PawnIO must not appear");
        assert!(run.rt.presented("tune-pawnio-ryzen").is_none());
        assert!(run.rt.presented("tune-needs-driver-ryzen").is_some());

        Run::tap(&mut run.rt, "ai-tune-gpu");
        run.step();
        assert!(
            !run.rt.state.is_confirm_armed("tune:gpu"),
            "blocked Tune GPU button must not fire"
        );

        let findings = run.finish();
        assert!(
            findings.is_empty(),
            "Exo AI live dot must not loop while gaming: {findings:?}"
        );
    }

    #[test]
    fn auto_tune_put_everything_back_and_menus_have_no_per_step_switches() {
        let mut s = proof_state();
        s.pc.auto_tune_open = Some(crate::pc_state::AutoTuneStageId::System);
        if let Some(ref mut gp) = s.pc.gpu_profile {
            gp.can_undo = true;
            gp.status = "applied".into();
        }
        s.pc.interrupts = Some(exo_rpc::InterruptsState {
            ok: true,
            can_undo: true,
            devices: vec![exo_rpc::InterruptDevice {
                id: "dev1".into(),
                name: "RTX 4080".into(),
                kind: "GPU".into(),
                mode: "msi".into(),
                plan: "change".into(),
                changed: true,
                ..Default::default()
            }],
            ..Default::default()
        });
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        assert!(rt.find("ai-undo-auto-tune").is_some());

        let (ux, uy) = rt.find("ai-undo-auto-tune").expect("put everything back");
        rt.pointer_down(ux, uy);
        rt.pointer_up(ux, uy);
        settle(&mut rt, &mut t);
        assert!(rt.state.is_confirm_armed("auto-tune:undo"));

        rt.pointer_down(ux, uy);
        rt.pointer_up(ux, uy);
        settle(&mut rt, &mut t);
        assert!(!rt.state.is_confirm_armed("auto-tune:undo"));
        assert!(!rt.state.pc.gpu_profile.as_ref().unwrap().can_undo);
        assert!(!rt.state.pc.interrupts.as_ref().unwrap().can_undo);

        rt.update(|st, _| st.pc.part_menu = Some(crate::pc_state::PcPartMenu::Graphics));
        settle(&mut rt, &mut t);
        for removed in ["gpu-profile-ll", "gpu-profile-apply", "gpu-profile-undo"] {
            assert!(rt.find(removed).is_none(), "{removed} must not render");
        }

        rt.update(|st, _| st.pc.part_menu = Some(crate::pc_state::PcPartMenu::Board));
        settle(&mut rt, &mut t);
        for removed in [
            "board-best-setup",
            "ir-apply",
            "ir-undo",
            "ir-rev-dev1",
            "hp-gpupref",
            "hp-gpupref-undo",
        ] {
            assert!(rt.find(removed).is_none(), "{removed} must not render");
        }
    }

    #[test]
    #[ignore]
    fn render_toggles_d_proof() {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(render_toggles_d_proof_inner)
            .expect("toggles-d proof thread")
            .join()
            .expect("toggles-d proof render");
    }

    fn render_toggles_d_proof_inner() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let out_dir =
            std::path::PathBuf::from(std::env::var("EXO_PROOF_DIR").unwrap_or_else(|_| {
                std::env::temp_dir()
                    .join("exo-ui-review")
                    .join("proof-toggles-d")
                    .to_string_lossy()
                    .into_owned()
            }));
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

        let mut capture = |name: &str, (w, h): (u32, u32), s: AppState| {
            let mut rt = Runtime::new(s, shell::view, (w as f32, h as f32), Env::new(true, 1.0));
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                .expect("save toggles-d proof png");
        };

        let audio_state = || {
            let mut s = AppState::default();
            s.switch_room(Room::Devices);
            s.pc.selected_device_id = Some("dev:out".into());
            s.pc.audio_ui = crate::devices_audio::AudioEqUiState::demo();
            s.pc.audio = Some(exo_rpc::AudioReadReply {
                ok: true,
                output: Some(exo_rpc::AudioEndpoint {
                    volume: Some(78),
                    muted: Some(false),
                    format: Some(exo_rpc::AudioFormatInfo {
                        rate: 48000,
                        bits: 24,
                        channels: 2,
                    }),
                }),
                mic: Some(exo_rpc::AudioEndpoint {
                    volume: Some(85),
                    muted: Some(false),
                    format: Some(exo_rpc::AudioFormatInfo {
                        rate: 48000,
                        bits: 24,
                        channels: 1,
                    }),
                }),
                voice: exo_rpc::AudioVoiceInfo {
                    custom: false,
                    noise: "exo".into(),
                    push_to_talk: false,
                    sensitivity: None,
                    focus: false,
                },
            });
            s
        };

        let discord_voice_state = || {
            let mut s = AppState::default();
            s.room = Room::Discord;
            s.discord.status.signed_in = true;
            s.discord.loaded = true;
            s.discord.settings_open = true;
            s.discord.settings_page = crate::discord_state::DiscordSettingsPage::Voice;
            s.discord.voice_ui.audio = Some(exo_rpc::DiscordAudioReply {
                input: Some("mic-1".into()),
                output: Some("spk-1".into()),
                inputs: vec![exo_rpc::DiscordAudioDevice {
                    id: "mic-1".into(),
                    name: "Shure MV7 USB Microphone".into(),
                }],
                outputs: vec![exo_rpc::DiscordAudioDevice {
                    id: "spk-1".into(),
                    name: "Sennheiser HD 600".into(),
                }],
                input_volume: 100.0,
                output_volume: 88.0,
                soundboard_volume: 70.0,
                ..Default::default()
            });
            s.discord.settings_ext.client.push_to_talk = false;
            s
        };

        let exo_ai_stage_state = || {
            let mut s = proof_state();
            feed_power_guard(&mut s, 40, true);
            s.pc.auto_tune_open = Some(crate::pc_state::AutoTuneStageId::System);
            if let Some(ref mut gp) = s.pc.gpu_profile {
                gp.can_undo = true;
                gp.status = "applied".into();
            }
            s
        };

        for (w, h) in [(1920, 1080), (1280, 800)] {
            capture(&format!("audio-device-{w}x{h}.png"), (w, h), audio_state());
            capture(
                &format!("discord-voice-{w}x{h}.png"),
                (w, h),
                discord_voice_state(),
            );
            capture(
                &format!("exo-ai-stage-{w}x{h}.png"),
                (w, h),
                exo_ai_stage_state(),
            );
        }
    }

    fn demo_live_sample(i: u32, gaming: bool) -> crate::hw_sensors::LiveTelemetrySample {
        let wave = ((i as f64) * 0.35).sin();
        crate::hw_sensors::LiveTelemetrySample {
            cpu_load_pct: Some((26.0 + wave * 9.0 + (i % 5) as f64).clamp(4.0, 92.0)),
            cpu_temp_c: Some(54.0 + wave * 3.0),
            cpu_clock_ghz: Some(4.82 + wave * 0.14),
            gpu_load_pct: Some(if gaming {
                (82.0 + wave * 7.0).clamp(60.0, 99.0)
            } else {
                (18.0 + wave * 6.0).clamp(5.0, 45.0)
            }),
            gpu_temp_c: Some(if gaming {
                67.0 + wave * 2.5
            } else {
                46.0 + wave * 2.0
            }),
            gpu_vram_used_gb: Some(if gaming { 10.6 } else { 3.4 }),
            gpu_vram_total_gb: Some(16.0),
            gpu_power_w: Some(if gaming {
                268.0 + wave * 14.0
            } else {
                48.0 + wave * 6.0
            }),
            gpu_power_limit_w: Some(320.0),
            gpu_clock_mhz: Some(if gaming { 2745 } else { 1420 }),
            gpu_fan_rpm: Some(if gaming { 1640 } else { 900 }),
            mem_used_gb: Some(16.8 + wave * 0.6),
            mem_total_gb: Some(32.0),
            mem_top_app: Some((
                if gaming {
                    "Cyberpunk 2077".into()
                } else {
                    "Chrome".into()
                },
                if gaming { 6.4 } else { 3.8 },
            )),
            drive_free_gb: Some(612.0),
            drive_total_gb: Some(1907.0),
            drive_temp_c: Some(43.0 + wave.abs()),
            drive_read_mbs: Some(if i % 4 == 0 {
                84.0
            } else {
                12.0 + wave.abs() * 18.0
            }),
            drive_write_mbs: Some(6.0 + (i % 3) as f64 * 4.0),
            net_down_mbps: Some(24.5 + wave * 8.0),
            net_up_mbps: Some(3.4 + wave.abs() * 1.2),
            net_link_mbps: Some(2500.0),
            net_gateway_ms: Some(1.0),
            display_width: Some(2560),
            display_height: Some(1440),
            display_hz: Some(240),
            display_hdr: Some(true),
            fps: gaming.then(|| 142.0 + wave * 11.0),
            fps_low1: gaming.then(|| 116.0 + wave * 6.0),
        }
    }

    fn hub_demo_state(gaming: bool, warn_mode: bool) -> AppState {
        let mut s = proof_state();
        s.pc.hw_sensors_ui.live.disable_os_sampler = true;
        s.pc.auto_tune_completed_at = Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs().saturating_sub(720))
                .unwrap_or(1),
        );
        if let Some(ref mut prof) = s.pc.gpu_profile {
            prof.gpu = Some("NVIDIA GeForce RTX 4080 SUPER".into());
        }
        s.pc.system_about = Some(exo_rpc::SystemAbout {
            name: Some("Gaming PC".into()),
            processor: Some("AMD Ryzen 7 9800X3D".into()),
            graphics: Some("NVIDIA GeForce RTX 4080 SUPER".into()),
            memory_gb: Some(32.0),
            memory_type: Some("DDR5".into()),
            motherboard: Some("ASUS ROG STRIX B650E-F GAMING".into()),
            bios: Some("3042".into()),
            bios_date: Some("2025-02-14".into()),
            secure_boot: Some(true),
            tpm: Some("2.0".into()),
            memory_integrity: Some(false),
            network: Some("Ethernet".into()),
            network_adapter: Some("Realtek Gaming 2.5GbE".into()),
            network_mbps: Some(2500.0),
            ..Default::default()
        });
        s.pc.gpu_driver = Some(exo_rpc::DriverState {
            ok: true,
            vendor: Some("nvidia".into()),
            card: Some("NVIDIA GeForce RTX 4080 SUPER".into()),
            installed: Some("572.42".into()),
            ..Default::default()
        });
        s.pc.display_state = Some(exo_rpc::DisplayState {
            displays: vec![exo_rpc::DisplayScreen {
                id: "disp1".into(),
                name: "ASUS ROG Swift OLED".into(),
                main: true,
                refresh: 240,
                hdr: true,
                hdr_supported: true,
                is_best: true,
                ..Default::default()
            }],
            ..Default::default()
        });
        s.pc.drives = Some(exo_rpc::DrivesReply {
            ok: true,
            drives: vec![exo_rpc::DriveInfo {
                id: "disk0".into(),
                model: "Samsung 990 PRO 2TB".into(),
                volumes: vec![exo_rpc::DriveVolume {
                    letter: "C:".into(),
                    free_gb: 612.0,
                    total_gb: 1907.0,
                    ..Default::default()
                }],
                temperature: Some(exo_rpc::DriveTemp {
                    now: if warn_mode { 76 } else { 43 },
                    warn: Some(75),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        });
        s.pc.autopilot = Some(exo_rpc::AutopilotState {
            on: true,
            reports: vec![
                exo_rpc::AutopilotReport {
                    id: "rep-1".into(),
                    title: "Cyberpunk 2077".into(),
                    minutes: 52.0,
                    fps: 138.0,
                    low1: 112.0,
                    low01: 94.0,
                    stutters: 1,
                    did: vec!["Held back Chrome".into()],
                    learned: vec!["Should never show".into()],
                    ..Default::default()
                },
                exo_rpc::AutopilotReport {
                    id: "rep-2".into(),
                    title: "Elden Ring".into(),
                    minutes: 34.0,
                    fps: 60.0,
                    low1: 58.0,
                    low01: 55.0,
                    stutters: 0,
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        if gaming {
            if let Some(g) = s.games.first_mut() {
                g.is_running = true;
            }
            s.pc.exo_ai = Some(exo_rpc::ExoAiState {
                gaming: exo_rpc::ExoAiGaming {
                    active: true,
                    game_title: Some("Cyberpunk 2077".into()),
                    ..Default::default()
                },
                ..Default::default()
            });
        }
        let smbios = exo_sensors::smbios::SmbiosReport {
            cpu_cores: Some(8),
            cpu_threads: Some(16),
            cpu_max_mhz: Some(5200),
            dimms: vec![
                exo_sensors::smbios::DimmInfo {
                    size_mb: 16384,
                    speed_mts: 6000,
                    configured_mts: if warn_mode { 4800 } else { 6000 },
                    form_factor: 0x09,
                    memory_type: "DDR5".into(),
                    device_locator: "DIMM_A2".into(),
                    bank_locator: "Channel A".into(),
                },
                exo_sensors::smbios::DimmInfo {
                    size_mb: 16384,
                    speed_mts: 6000,
                    configured_mts: if warn_mode { 4800 } else { 6000 },
                    form_factor: 0x09,
                    memory_type: "DDR5".into(),
                    device_locator: "DIMM_B2".into(),
                    bank_locator: "Channel B".into(),
                },
            ],
            ..Default::default()
        };
        let findings = exo_sensors::sentinel::evaluate_sentinel(
            Some(&smbios),
            None,
            &[],
            &exo_sensors::whea::StabilityEventSummary::default(),
        );
        s.pc.hw_sensors_ui.audit = Some(exo_sensors::adaptive::HardwareAudit {
            audit_duration_ms: 8.0,
            smbios: Some(smbios),
            gpu: Some(exo_sensors::gpu::GpuSnapshot {
                timestamp_ms: 50_000,
                backend: exo_sensors::gpu::GpuBackendKind::NvidiaNvmlNvapi,
                vendor: exo_sensors::gpu::GpuVendor::Nvidia,
                name: "NVIDIA GeForce RTX 4080 SUPER".into(),
                driver_version: Some("572.42".into()),
                core_temp_c: Some(48.0),
                hotspot_temp_c: None,
                memory_temp_c: None,
                board_power_w: Some(52.0),
                power_limit_w: Some(320.0),
                enforced_power_limit_w: Some(320.0),
                min_power_limit_w: Some(150.0),
                max_power_limit_w: Some(355.0),
                power_pct: Some(16.0),
                gpu_clock_mhz: Some(1420),
                mem_clock_mhz: Some(11501),
                vram_used_mb: Some(3480),
                vram_total_mb: Some(16_384),
                gpu_util_pct: Some(18),
                fan_pct: Some(30),
                fan_rpm: Some(900),
                pstate: Some(8),
                pcie_gen_current: Some(4),
                pcie_gen_max: Some(4),
                pcie_width_current: Some(16),
                pcie_width_max: Some(16),
                temp_target_c: Some(84),
                temp_max_c: Some(88),
                temp_slowdown_c: Some(93),
                throttle_flags: 0,
                connector: None,
            }),
            drives: Vec::new(),
            stability_24h: Default::default(),
            pawnio: exo_sensors::pawnio_imc::PawnIoStatus {
                installed: false,
                dll_loadable: false,
                note: String::new(),
                timings: None,
            },
            findings,
        });
        if warn_mode {
            let mut fault = exo_power_guard::types::GpuSnapshot {
                timestamp_ms: 50_000,
                backend: exo_power_guard::types::BackendKind::NvidiaNvmlNvapi,
                vendor: exo_power_guard::types::GpuVendor::Nvidia,
                name: "NVIDIA GeForce RTX 4080 SUPER".into(),
                pci_bus: Some(1),
                core_temp_c: Some(92.0),
                hotspot_temp_c: Some(104.0),
                memory_temp_c: None,
                board_power_w: Some(338.0),
                power_limit_w: Some(320.0),
                enforced_power_limit_w: Some(320.0),
                min_power_limit_w: Some(150.0),
                max_power_limit_w: Some(355.0),
                power_pct: Some(105.6),
                gpu_clock_mhz: Some(2520),
                mem_clock_mhz: Some(11501),
                vram_used_mb: Some(14_200),
                vram_total_mb: Some(16_384),
                gpu_util_pct: Some(99),
                fan_pct: Some(95),
                fan_rpm: Some(2850),
                pstate: Some(0),
                pcie_gen: Some(4),
                pcie_width: Some(16),
                temp_target_c: Some(84),
                temp_max_c: Some(88),
                temp_slowdown_c: Some(93),
                throttle_flags: exo_power_guard::types::THROTTLE_HW_POWER_BRAKE,
                connector: None,
            };
            s.pc.power_guard_ui.dev_mock_actions = true;
            s.ingest_power_guard_snapshot_for_test(fault.clone());
            fault.timestamp_ms = 55_000;
            s.ingest_power_guard_snapshot_for_test(fault);
        }
        for i in 0..300u32 {
            let mut sample = demo_live_sample(i, gaming);
            if warn_mode {
                sample.gpu_load_pct = Some(98.0);
                sample.gpu_temp_c = Some(92.0);
                sample.gpu_vram_used_gb = Some(13.9);
                sample.gpu_power_w = Some(338.0);
                sample.drive_temp_c = Some(76.0);
            }
            s.ingest_live_sample_for_test(sample, None);
        }
        s
    }

    #[test]
    fn live_sample_updates_tiles_without_rebuilding_unrelated_cards_and_honors_reduce_motion() {
        use std::cell::Cell;

        thread_local! {
            static HUB_REBUILDS: Cell<usize> = const { Cell::new(0) };
        }
        fn counting_view(st: &AppState, cx: &mut rune::Cx<AppState>) -> rune::El {
            HUB_REBUILDS.with(|c| c.set(c.get() + 1));
            shell::view(st, cx)
        }

        for reduce_motion in [false, true] {
            HUB_REBUILDS.with(|c| c.set(0));
            let mut s = hub_demo_state(false, false);
            s.settings.reduce_motion = reduce_motion;
            let mut rt = Runtime::new(s, counting_view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.poll = Some(|st, now, tx| st.tick_hw_sensors_with_tx(now, Some(tx)));
            rt.set_system_reduced_motion(reduce_motion);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let builds_before = HUB_REBUILDS.with(Cell::get);
            let samples_before = rt.state.pc.hw_sensors_ui.live.sample_count;
            let mut next = demo_live_sample(95, false);
            next.cpu_load_pct = Some(47.0);
            next.gpu_load_pct = Some(33.0);
            rt.state
                .pc
                .hw_sensors_ui
                .live
                .push_pending_sample_for_test(next);
            rt.frame(2.0);
            assert_eq!(
                HUB_REBUILDS.with(Cell::get),
                builds_before,
                "live sample must not rebuild unrelated Exo AI cards (reduce_motion={reduce_motion})"
            );
            assert_eq!(
                rt.state.pc.hw_sensors_ui.live.sample_count,
                samples_before + 1,
                "live sample must be consumed on the live path"
            );
            assert_eq!(
                rt.state.pc.hw_sensors_ui.live.cpu.primary.get().as_ref(),
                "47%"
            );
            assert_eq!(
                rt.state.pc.hw_sensors_ui.live.gpu.primary.get().as_ref(),
                "33%"
            );

            rt.update(|st, _| st.switch_room(Room::Library));
            rt.frame(3.0);
            assert!(!rt.state.pc.hw_sensors_ui.live.sampling_active);
            let count_after_leave = rt.state.pc.hw_sensors_ui.live.sample_count;
            rt.state
                .pc
                .hw_sensors_ui
                .live
                .push_pending_sample_for_test(demo_live_sample(96, false));
            rt.frame(4.0);
            assert_eq!(
                rt.state.pc.hw_sensors_ui.live.sample_count, count_after_leave,
                "leaving Exo AI must stop live sampling completely"
            );
        }
    }

    #[test]
    fn live_popovers_and_sessions_show_facts_five_min_graph_and_zero_forbidden_prose() {
        let s = hub_demo_state(true, false);
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        for (menu, expected_action) in [
            (crate::pc_state::PcPartMenu::Cpu, None),
            (
                crate::pc_state::PcPartMenu::GpuLive,
                Some("pop-action-gpu-tools"),
            ),
            (crate::pc_state::PcPartMenu::Memory, None),
            (
                crate::pc_state::PcPartMenu::Drives,
                Some("pop-action-storage"),
            ),
            (
                crate::pc_state::PcPartMenu::Network,
                Some("pop-action-netcheck"),
            ),
            (
                crate::pc_state::PcPartMenu::DisplayLive,
                Some("pop-action-display-tools"),
            ),
            (crate::pc_state::PcPartMenu::Fps, None),
            (crate::pc_state::PcPartMenu::Sessions, None),
        ] {
            rt.update(move |st, _| st.pc.part_menu = Some(menu));
            settle(&mut rt, &mut t);
            let a11y = rt.a11y_json();
            for forbidden in [
                "Learned for next time",
                "What Autopilot did",
                "What Autopilot found",
                "NVAPI",
                "NVML",
                "SMBIOS",
                "PDH",
            ] {
                assert!(
                    !a11y.contains(forbidden),
                    "popover {menu:?} leaked forbidden text {forbidden:?}"
                );
            }
            if let Some(act_key) = expected_action {
                assert!(
                    rt.presented(act_key).is_some(),
                    "popover {menu:?} should offer its single action {act_key}"
                );
            }
        }
    }

    #[test]
    fn qa_bug7_live_tiles_invoke_on_keyboard_enter_and_space_and_no_broken_stage_rows() {
        let s = hub_demo_state(false, false);
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        for stage in [
            "auto-tune-stage-cooling",
            "auto-tune-stage-power",
            "auto-tune-stage-windows",
            "auto-tune-stage-network",
            "auto-tune-stage-display",
            "auto-tune-stage-drivers",
        ] {
            assert!(
                rt.find(stage).is_none(),
                "legacy chevron-only stage row {stage} should not exist on compact Auto Tune card"
            );
        }

        assert!(
            rt.accessibility_action("live-tile-memory", rune::accesskit::Action::Click, None),
            "UI Automation Click on live tile must succeed"
        );
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.part_menu,
            Some(crate::pc_state::PcPartMenu::Memory),
            "UI Automation Invoke on live tile button must open its popover"
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        settle(&mut rt, &mut t);
        assert!(rt.state.pc.part_menu.is_none());

        rt.update(|_, tx| tx.focus("live-tile-cpu", true));
        settle(&mut rt, &mut t);
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        });
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.part_menu,
            Some(crate::pc_state::PcPartMenu::Cpu),
            "Enter on focused live tile button must open its popover"
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        settle(&mut rt, &mut t);
        assert!(rt.state.pc.part_menu.is_none());

        rt.update(|_, tx| tx.focus("live-tile-gpu", true));
        settle(&mut rt, &mut t);
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(" ".into()),
            mods: rune::Mods::default(),
        });
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.part_menu,
            Some(crate::pc_state::PcPartMenu::GpuLive),
            "Space on focused live tile button must open its popover"
        );
    }

    #[test]
    fn qa_bug9_motherboard_popover_shows_facts_only_guarded_restarts_and_closes_on_escape() {
        let make_board_state = || {
            let mut s = hub_demo_state(false, false);
            if let Some(ref mut about) = s.pc.system_about {
                about.motherboard = Some("ASUS ROG STRIX B550-F GAMING".into());
                about.bios = Some("3607".into());
                about.bios_date = Some("2024-03-22".into());
                about.secure_boot = Some(true);
                about.tpm = Some("2.0".into());
                about.memory_integrity = Some(false);
            }
            s.pc.part_menu = Some(crate::pc_state::PcPartMenu::Board);
            s
        };

        let mut sheet_rt = Runtime::new(
            make_board_state(),
            |st: &AppState, _| {
                rune::col()
                    .w_full()
                    .h_full()
                    .children(crate::pc_menus::part_menu_layers(st))
            },
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        sheet_rt.frame(0.0);
        sheet_rt.settle_all();
        sheet_rt.frame(1.0 / 60.0);
        let sheet_a11y = sheet_rt.a11y_json();
        assert!(sheet_a11y.contains("Motherboard"));
        assert!(sheet_a11y.contains("ASUS ROG STRIX B550-F GAMING"));
        assert!(sheet_a11y.contains("3607"));
        assert!(sheet_a11y.contains("Restart to BIOS"));
        assert!(sheet_a11y.contains("Restart to Windows Recovery"));
        for forbidden in [
            "Cyberpunk 2077",
            "Elden Ring",
            "stutter",
            "1% low",
            "Autopilot",
        ] {
            assert!(
                !sheet_a11y.contains(forbidden),
                "Motherboard popover must not contain unrelated text {forbidden:?}"
            );
        }

        let mut rt = Runtime::new(
            make_board_state(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        let (bx, by) = rt
            .find("board-restart-bios")
            .expect("Restart to BIOS button");
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.armed_confirm.as_deref(),
            Some("board-bios"),
            "first press on Restart to BIOS must arm confirmation instead of rebooting"
        );
        assert!(rt.a11y_json().contains("Confirm restart to BIOS?"));

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        settle(&mut rt, &mut t);
        assert!(
            rt.state.pc.part_menu.is_none(),
            "Escape must close the Motherboard popover like every other popover"
        );
        assert!(rt.state.pc.armed_confirm.is_none());
    }

    #[test]
    fn qa_bug10_graphics_popover_shows_max_pcie_capability_not_idle_gen1() {
        let mut s = hub_demo_state(false, false);
        if let Some(ref mut audit) = s.pc.hw_sensors_ui.audit
            && let Some(ref mut gpu) = audit.gpu
        {
            gpu.pcie_gen_current = Some(1);
            gpu.pcie_gen_max = Some(4);
            gpu.pcie_width_current = Some(16);
            gpu.pcie_width_max = Some(16);
        }
        let facts = super::part_facts(&s, crate::pc_state::PcPartMenu::GpuLive);
        assert!(
            facts.rows.contains(&("Link", "PCIe 4.0 x16".into())),
            "idle PCIe 1.0 current speed must report card+slot capability PCIe 4.0 x16, got {:?}",
            facts.rows
        );
        assert!(
            !facts.rows.iter().any(|(_, v)| v.contains("PCIe 1.0")),
            "must never display idle PCIe 1.0 as link speed"
        );
    }

    #[test]
    #[ignore]
    fn render_exo_ai_hub_proof() {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(render_exo_ai_hub_proof_inner)
            .expect("hub proof thread")
            .join()
            .expect("hub proof render");
    }

    fn render_exo_ai_hub_proof_inner() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let out_dir =
            std::path::PathBuf::from(std::env::var("EXO_PROOF_DIR").unwrap_or_else(|_| {
                std::env::temp_dir()
                    .join("exo-ui-review")
                    .join("proof-exo-ai-hub")
                    .to_string_lossy()
                    .into_owned()
            }));
        std::fs::create_dir_all(&out_dir).expect("create proof-exo-ai-hub dir");
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

        let mut capture = |name: &str, (w, h): (u32, u32), s: AppState| {
            let mut rt = Runtime::new(s, shell::view, (w as f32, h as f32), Env::new(true, 1.0));
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                .expect("save exo-ai-hub proof png");
        };

        for (w, h) in [(1920, 1080), (1280, 800)] {
            capture(
                &format!("hub-idle-{w}x{h}.png"),
                (w, h),
                hub_demo_state(false, false),
            );
            capture(
                &format!("hub-live-{w}x{h}.png"),
                (w, h),
                hub_demo_state(true, false),
            );
            capture(
                &format!("hub-warn-{w}x{h}.png"),
                (w, h),
                hub_demo_state(false, true),
            );
            for (tag, menu, gaming) in [
                ("pop-cpu", crate::pc_state::PcPartMenu::Cpu, false),
                ("pop-gpu", crate::pc_state::PcPartMenu::GpuLive, false),
                ("pop-memory", crate::pc_state::PcPartMenu::Memory, false),
                ("pop-drives", crate::pc_state::PcPartMenu::Drives, false),
                ("pop-network", crate::pc_state::PcPartMenu::Network, false),
                (
                    "pop-display",
                    crate::pc_state::PcPartMenu::DisplayLive,
                    false,
                ),
                ("pop-fps", crate::pc_state::PcPartMenu::Fps, true),
                ("pop-board", crate::pc_state::PcPartMenu::Board, false),
                ("pop-sessions", crate::pc_state::PcPartMenu::Sessions, false),
            ] {
                let mut st = hub_demo_state(gaming, false);
                st.pc.part_menu = Some(menu);
                capture(&format!("{tag}-{w}x{h}.png"), (w, h), st);
            }
        }
    }

    #[test]
    fn exo_ai_live_tiles_zero_commits_per_sample_no_zero_dashes_and_no_flat_graphs() {
        let mut s = hub_demo_state(false, false);
        s.pc.hw_sensors_ui.live.disable_os_sampler = true;
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.poll = Some(|st, now, tx| st.tick_hw_sensors_with_tx(now, Some(tx)));
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        assert!(rt.presented("live-tile-cpu-spark").is_some());
        assert!(rt.presented("live-tile-gpu-spark").is_some());
        assert!(rt.presented("live-tile-drives-spark").is_some());
        assert!(rt.presented("live-tile-network-spark").is_some());
        assert!(
            rt.presented("live-tile-memory-spark").is_none(),
            "Memory tile must not draw a flat sparkline graph"
        );
        assert!(
            rt.presented("live-tile-display-spark").is_none(),
            "Display tile must show facts only with no sparkline graph"
        );

        let commits_before = rt.stats.commits;
        let started = std::time::Instant::now();
        for step in 1..=5 {
            let mut sample = demo_live_sample(100 + step, false);
            sample.cpu_load_pct = Some(10.0 + f64::from(step) * 3.0);
            sample.net_down_mbps = Some(0.0);
            sample.net_up_mbps = Some(0.0);
            rt.state
                .pc
                .hw_sensors_ui
                .live
                .push_pending_sample_for_test(sample);
            t += 1.0;
            rt.frame(t);
        }
        let elapsed = started.elapsed();
        let commits_delta = rt.stats.commits.saturating_sub(commits_before);
        eprintln!(
            "EXO_AI_BENCH commits_delta={commits_delta} samples=5 elapsed_ms={:.3}",
            elapsed.as_secs_f64() * 1000.0
        );
        assert_eq!(
            commits_delta, 0,
            "live tile sample updates must not trigger full view commits (got {commits_delta})"
        );

        let last_net_bar = rt
            .state
            .pc
            .hw_sensors_ui
            .live
            .network
            .spark_offsets
            .last()
            .expect("spark slot")
            .get()[1];
        assert!(
            (last_net_bar - crate::hw_sensors::LIVE_SPARK_H).abs() < 0.01,
            "zero sparkline values must draw nothing (y == LIVE_SPARK_H), got y={last_net_bar}"
        );

        rt.update(|st, _| st.pc.part_menu = Some(crate::pc_state::PcPartMenu::DisplayLive));
        settle(&mut rt, &mut t);
        assert!(
            rt.presented("five-min-graph-canvas").is_none(),
            "Display popover must show facts only without a graph"
        );
    }

    #[test]
    fn exo_ai_auto_tune_and_processor_card_share_cpu_undervolt_state() {
        let mut s = proof_state();
        s.pc.auto_tune_completed_at = None;
        s.pc.auto_tune = Some(exo_rpc::AutoTuneState {
            ok: true,
            parts: vec![exo_rpc::TunePart {
                id: "ryzen".into(),
                state: "ready".into(),
                minutes: 25.0,
                ..Default::default()
            }],
            ..Default::default()
        });
        let cpu_facts = super::part_facts(&s, crate::pc_state::PcPartMenu::Cpu);
        assert!(
            cpu_facts
                .rows
                .contains(&("Undervolt", "Not tuned yet".into()))
        );

        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);
        let a11y = rt.a11y_json();
        assert!(
            a11y.contains("Settings tuned"),
            "Auto Tune badge must scope to Settings tuned when CPU undervolt is not tuned"
        );
        assert!(
            !a11y.contains("All gaming optimizations are applied."),
            "Auto Tune must not claim all optimizations are applied while CPU undervolt is untuned"
        );
        assert!(
            a11y.contains("Not tuned yet"),
            "CPU undervolt row inside Auto Tune must show Not tuned yet"
        );

        rt.update(|st, _| {
            if let Some(ref mut tune) = st.pc.auto_tune {
                tune.parts[0].state = "tuned".into();
            }
        });
        settle(&mut rt, &mut t);
        let cpu_facts_after = super::part_facts(&rt.state, crate::pc_state::PcPartMenu::Cpu);
        assert!(
            cpu_facts_after
                .rows
                .contains(&("Undervolt", "Tuned with Curve Optimizer".into()))
        );
        let a11y_after = rt.a11y_json();
        assert!(a11y_after.contains("All gaming optimizations are applied."));
        assert!(!a11y_after.contains("Not tuned yet"));
    }

    #[test]
    fn exo_ai_live_tiles_and_sessions_button_expose_invoke_pattern() {
        let s = proof_state();
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1500.0), Env::new(true, 1.0));
        let mut t = 0.0;
        settle(&mut rt, &mut t);

        let tree = rt.accessibility_tree();
        for label in [
            "Processor",
            "Graphics",
            "Memory",
            "Drives",
            "Network",
            "Display",
            "Sessions",
        ] {
            let (_, node) = tree
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == rune::accesskit::Role::Button && n.label() == Some(label)
                })
                .unwrap_or_else(|| panic!("missing Exo AI button {label}"));
            assert!(
                node.supports_action(rune::accesskit::Action::Click),
                "{label} must support Click/Invoke"
            );
            assert!(
                node.is_expanded().is_none(),
                "{label} must not set expanded state that suppresses UIA InvokePattern"
            );
            assert!(
                node.toggled().is_none(),
                "{label} must not set toggled state that replaces UIA InvokePattern"
            );
        }

        assert!(
            rt.accessibility_action("live-tile-cpu", rune::accesskit::Action::Click, None),
            "invoking live-tile-cpu must succeed"
        );
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.part_menu,
            Some(crate::pc_state::PcPartMenu::Cpu)
        );

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        settle(&mut rt, &mut t);
        assert!(rt.state.pc.part_menu.is_none());

        assert!(
            rt.accessibility_action("exo-ai-sessions-btn", rune::accesskit::Action::Click, None),
            "invoking exo-ai-sessions-btn must succeed"
        );
        settle(&mut rt, &mut t);
        assert_eq!(
            rt.state.pc.part_menu,
            Some(crate::pc_state::PcPartMenu::Sessions)
        );
    }
}
