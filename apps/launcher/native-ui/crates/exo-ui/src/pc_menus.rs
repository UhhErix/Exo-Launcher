use crate::hw_sensors::{LIVE_HISTORY_CAP, LiveTileBindings, five_min_graph_view};
use crate::pc_state::{AutoTuneStageStatus, PcPartMenu, any_restart_required, trim_stop};
use crate::shell::release_slider;
use crate::state::{AppState, Room};
use exo_kit::{
    BG, BadgeTone, Btn, BtnKind, ExoGlass, ExoScrollBar, FG, GlassBackdrop, IconBtn, PAGE_GUTTER,
    PAGE_SCROLL_FADE_BOTTOM, RADIUS_PANEL, ROW_CONTROL_GAP, ROW_GAP, ROW_MIN_H, ROW_PAD_Y, Switch,
    TITLEBAR_HEIGHT, apply_glass_over, bad, card_border, divider, fg_muted, good, icon_check,
    icon_chevron_down, icon_close, icon_cpu, icon_hard_drive, icon_monitor, modal_card_transition,
    popover_transition_for, progress_bar, progress_bar_fill, scaled, scrim_fill, slider_range,
    status_badge, type_body, type_control, type_page, type_section, type_small, type_tabular,
    type_title, warn,
};
use exo_rpc::{AutopilotReport, DriverProgress, DriverState, OutputColor};
use rune::{Align, Cursor, El, Key, ScrollFade, ScrollSpec, Side, TextStyle, col, el, row, text};
use serde_json::json;

const NVIDIA_LICENSE: &str = "https://www.nvidia.com/en-us/drivers/nvidia-license/";
const AMD_LICENSE: &str = "https://www.amd.com/en/legal/eula.html";

pub(crate) fn menu_btn_builder(
    key: String,
    label: impl Into<String>,
    primary: bool,
    danger: bool,
    disabled: bool,
) -> Btn {
    let kind = if danger {
        BtnKind::Danger
    } else if primary {
        BtnKind::Primary
    } else {
        BtnKind::Secondary
    };
    Btn::new(kind, key, label).compact().disabled(disabled)
}

pub(crate) fn menu_btn(
    key: String,
    label: impl Into<String>,
    primary: bool,
    danger: bool,
    disabled: bool,
) -> El {
    menu_btn_builder(key, label, primary, danger, disabled).build()
}

fn menu_select_btn(
    key: impl Into<String>,
    label: impl Into<String>,
    disabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Btn::secondary(key, label)
        .compact()
        .disabled(disabled)
        .on_press(on_press)
        .child(icon_chevron_down(12.0, fg_muted()))
}

#[allow(dead_code)]
pub(crate) fn menu_switch(key: String, label: impl Into<String>, on: bool, disabled: bool) -> El {
    Switch::new(key, label, on)
        .compact()
        .disabled(disabled)
        .build()
}

pub(crate) fn menu_row(
    label: impl Into<String>,
    detail: Option<String>,
    error: Option<String>,
    right: El,
) -> El {
    col().w_full().child(divider()).child(
        row()
            .w_full()
            .min_h(ROW_MIN_H)
            .py(ROW_PAD_Y)
            .gap(ROW_GAP)
            .justify_between()
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(label.into())
                            .font(type_control())
                            .color(FG)
                            .w_full()
                            .wrap(),
                    )
                    .children(
                        detail
                            .map(|d| text(d).font(type_small()).color(fg_muted()).w_full().wrap()),
                    )
                    .children(
                        error.map(|e| text(e).font(type_small()).color(bad()).w_full().wrap()),
                    ),
            )
            .child(row().justify_end().center_y().child(right)),
    )
}

pub(crate) fn group_head(title: &'static str) -> El {
    el().w_full()
        .pt(14.0)
        .pb(6.0)
        .child(text(title).font(type_section()).color(fg_muted()))
}

fn format_driver_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{} MB", (bytes as f64 / 1e6).round() as u64)
    }
}

fn driver_vendor_name(vendor: &str) -> &'static str {
    match vendor {
        "nvidia" => "NVIDIA",
        "amd" => "AMD",
        "intel" => "Intel",
        _ => "GPU",
    }
}

fn is_driver_working(p: Option<&DriverProgress>) -> bool {
    p.is_some_and(|x| {
        matches!(
            x.stage.as_str(),
            "downloading" | "unpacking" | "waiting" | "installing"
        )
    })
}

fn driver_detail_text(
    state: &DriverState,
    vendor: &str,
    prog: Option<&DriverProgress>,
    starting: bool,
) -> String {
    if starting {
        return "Starting the update".into();
    }
    if let Some(p) = prog {
        if is_driver_working(Some(p)) {
            let stage_word = match p.stage.as_str() {
                "downloading" => "Downloading",
                "unpacking" => "Unpacking",
                "waiting" => "Waiting",
                "installing" => "Installing",
                _ => "",
            };
            let base = p.message.as_deref().unwrap_or(stage_word);
            if p.stage == "downloading"
                && let Some(ref latest) = state.latest
                && latest.size > 0
            {
                let got = (latest.size as f64 * p.percent / 100.0) as u64;
                return format!(
                    "{base} · {} of {} · {}%",
                    format_driver_size(got),
                    format_driver_size(latest.size),
                    p.percent.round() as i32
                );
            }
            return base.to_string();
        }
        if p.stage == "done" || p.stage == "failed" {
            let fallback = if p.stage == "done" {
                "Installed"
            } else {
                "Stopped"
            };
            let msg = p
                .message
                .as_deref()
                .map(trim_stop)
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| fallback.into());
            if let Some(ref inst) = state.installed
                && !msg.contains(inst.as_str())
            {
                return format!("{inst} · {msg}");
            }
            return msg;
        }
    }
    let inst = state.installed.as_deref();
    if let Some(ref adv) = state.advised
        && !adv.why.is_empty()
    {
        return match inst {
            Some(i) => format!("{i} · {}", adv.why),
            None => adv.why.clone(),
        };
    }
    let Some(installed) = inst else {
        return "No driver".into();
    };
    if let Some(ref back) = state.advised.as_ref().and_then(|a| a.back.as_ref()) {
        return format!("{installed} → {back}");
    }
    if state.latest.is_none() && state.skipped.is_none() {
        let who = if vendor == "nvidia" {
            "Couldn’t check for NVIDIA drivers. Check your connection and try again."
        } else {
            "No newer driver was found for this graphics card. Check again later."
        };
        return format!("{installed} · {who}");
    }
    if let Some(ref latest) = state.latest {
        let tag = match latest.kind.as_str() {
            "hotfix" => " (hotfix)",
            "optional" => " (optional)",
            _ => "",
        };
        return if state.update {
            format!("{installed} → {}{tag}", latest.version)
        } else {
            format!("{installed} · Up to date")
        };
    }
    installed.to_string()
}

pub(crate) fn driver_row_view(s: &AppState) -> Option<El> {
    let state = s.pc.gpu_driver.as_ref()?;
    let vendor = state.vendor.as_deref()?;
    let prog =
        s.pc.gpu_driver_progress
            .as_ref()
            .or(state.progress.as_ref());
    let working = s.pc.gpu_driver_starting || is_driver_working(prog);
    let detail = driver_detail_text(state, vendor, prog, s.pc.gpu_driver_starting);
    let err =
        s.pc.gpu_driver_error
            .clone()
            .or_else(|| (!working).then(|| state.blocked.clone()).flatten());

    let goal_word: Option<(String, bool)> =
        if let Some(ref back) = state.advised.as_ref().and_then(|a| a.back.as_ref()) {
            Some((format!("Go back to {back}"), true))
        } else if state.latest.is_some() {
            if state.update {
                Some(("Update".into(), true))
            } else {
                Some(("Reinstall".into(), false))
            }
        } else {
            None
        };

    let mut right = row().gap(ROW_CONTROL_GAP).center_y();
    if vendor == "nvidia" && !state.workstation {
        let is_studio = s.pc.gpu_driver_branch == "studio";
        let branch_lbl = if is_studio { "Studio" } else { "Game Ready" };
        right = right.child(menu_select_btn(
            "gpu-driver-branch",
            branch_lbl,
            working,
            move |s: &mut AppState| {
                s.set_gpu_driver_branch(if is_studio { "game" } else { "studio" });
            },
        ));
    }
    if working
        && let Some(p) = prog
        && p.stage == "downloading"
    {
        right = right.child(progress_bar(72.0, (p.percent / 100.0) as f32));
    }
    if let Some((word, primary)) = goal_word {
        let blocked = state.blocked.is_some();
        right = right.child(
            menu_btn_builder(
                "gpu-driver-action".into(),
                if working {
                    "Updating…"
                } else {
                    word.as_str()
                },
                primary,
                false,
                blocked,
            )
            .busy(working)
            .on_press(|s: &mut AppState| {
                s.pc.gpu_driver_consent_open = true;
            }),
        );
    }

    Some(menu_row(
        format!("{} driver", driver_vendor_name(vendor)),
        Some(detail),
        err,
        right,
    ))
}

fn graphics_menu_body(s: &AppState) -> El {
    let mut body = col().w_full();
    if let Some(drv) = driver_row_view(s) {
        body = body.child(drv);
    }

    if let Some(ref prof) = s.pc.gpu_profile
        && !(prof.status == "none" && prof.ok)
    {
        let vendor = prof.vendor.as_deref().unwrap_or("");
        if vendor == "amd"
            && let Some(ref afmf) = s.pc.afmf3
        {
            if !afmf.offer
                && let Some(ref note) = afmf.note
            {
                body = body.child(menu_row(note.clone(), None, None, row()));
            } else if afmf.offer {
                let next_on = !afmf.on;
                body = body.child(menu_row(
                    "Fluid Motion Frames 3 preview",
                    Some(
                        "AMD’s unreleased preview: nobody outside AMD knows all it changes".into(),
                    ),
                    s.pc.afmf3_error.clone().or_else(|| afmf.note.clone()),
                    Switch::new("gpu-afmf3-switch", "Fluid Motion Frames 3 preview", afmf.on)
                        .compact()
                        .disabled(s.pc.afmf3_busy)
                        .on_press(move |s: &mut AppState| s.toggle_gpu_afmf3(next_on)),
                ));
            }
        }

        if matches!(vendor, "amd" | "intel") {
            let panel_name = if vendor == "amd" {
                "AMD Software"
            } else {
                "Intel Graphics"
            };
            body = body.child(menu_row(
                panel_name,
                Some("Open your GPU maker’s own control panel".into()),
                None,
                Btn::secondary("gpu-open-panel", "Open")
                    .aria_label("Open GPU control panel")
                    .compact()
                    .on_press(|s: &mut AppState| s.open_gpu_control_panel()),
            ));
        }
    }

    body = body
        .child(group_head("Manual tuning"))
        .child(crate::gpu_tuning::view(s))
        .child(group_head("Power guard"))
        .child(crate::power_guard::view(s));

    if s.settings.frame_gen_everywhere_card {
        let on = s.settings.frame_gen_everywhere;
        body = body.child(menu_row(
            "Frame generation in games without anti-cheat",
            None,
            None,
            Switch::new(
                "set-frame-gen-everywhere",
                "Frame generation in games without anti-cheat",
                on,
            )
            .compact()
            .on_press(move |s: &mut AppState| {
                s.set_bool_setting("frameGenEverywhere", !on);
            }),
        ));
    }

    body
}

fn display_menu_body(s: &AppState) -> El {
    let mut body = col().w_full();
    let busy = s.pc.display_busy.is_some();
    let err_for = |k: &str| -> Option<String> {
        s.pc.display_error
            .as_ref()
            .filter(|(ek, _)| ek == k)
            .map(|(_, msg)| msg.clone())
    };

    if let Some(ref disp) = s.pc.display_state
        && !disp.displays.is_empty()
    {
        let several = disp.displays.len() > 1;
        let screen = disp
            .displays
            .iter()
            .find(|d| s.pc.selected_display_id.as_deref() == Some(d.id.as_str()))
            .or_else(|| disp.displays.iter().find(|d| d.main))
            .unwrap_or(&disp.displays[0]);

        if several {
            let cur_idx = disp
                .displays
                .iter()
                .position(|d| d.id == screen.id)
                .unwrap_or(0);
            let next_id = disp.displays[(cur_idx + 1) % disp.displays.len()]
                .id
                .clone();
            body = body.child(menu_row(
                "Screen",
                None,
                None,
                menu_select_btn(
                    format!("disp-pick-{}", screen.id),
                    screen.name.clone(),
                    false,
                    move |s: &mut AppState| {
                        s.pc.selected_display_id = Some(next_id.clone());
                        s.pc.display_error = None;
                    },
                ),
            ));
        }

        if screen.refreshes.len() > 1 {
            let idx = screen
                .refreshes
                .iter()
                .position(|&hz| hz == screen.refresh)
                .unwrap_or(0);
            let next_hz = screen.refreshes[(idx + 1) % screen.refreshes.len()];
            let cur_lbl = screen
                .refresh_label
                .clone()
                .unwrap_or_else(|| format!("{} Hz", screen.refresh));
            let sid = screen.id.clone();
            body = body.child(menu_row(
                "Refresh rate",
                None,
                err_for("refresh"),
                menu_select_btn("disp-refresh", cur_lbl, busy, move |s: &mut AppState| {
                    let mut m = serde_json::Map::new();
                    m.insert("display".into(), json!(sid));
                    m.insert("refresh".into(), json!(next_hz));
                    s.run_gpu_display_change("set", "refresh", m);
                }),
            ));
        }

        if screen.vendor.is_some()
            && let Some(ref color) = screen.color
        {
            let fmts: Vec<(&str, &str)> = [
                ("rgb", "RGB"),
                ("444", "4:4:4"),
                ("422", "4:2:2"),
                ("420", "4:2:0"),
            ]
            .into_iter()
            .filter(|(id, _)| screen.supported.iter().any(|c| c.format == *id))
            .collect();
            if fmts.len() > 1 {
                let cur_idx = fmts
                    .iter()
                    .position(|(id, _)| *id == color.format)
                    .unwrap_or(0);
                let (next_fmt, _) = fmts[(cur_idx + 1) % fmts.len()];
                let cur_label = fmts[cur_idx].1;
                let opts: Vec<&OutputColor> = screen
                    .supported
                    .iter()
                    .filter(|c| c.format == next_fmt)
                    .collect();
                let bpc = if opts.iter().any(|c| c.bpc == color.bpc) {
                    color.bpc
                } else {
                    opts.iter().map(|c| c.bpc).max().unwrap_or(color.bpc)
                };
                let full = next_fmt == "rgb"
                    && (if opts.iter().any(|c| c.bpc == bpc && c.full == color.full) {
                        color.full
                    } else {
                        opts.iter().any(|c| c.bpc == bpc && c.full)
                    });
                let sid = screen.id.clone();
                body = body.child(menu_row(
                    "Color format",
                    None,
                    err_for("format"),
                    menu_select_btn("disp-format", cur_label, busy, move |s: &mut AppState| {
                        let mut m = serde_json::Map::new();
                        m.insert("display".into(), json!(sid));
                        m.insert("format".into(), json!(next_fmt));
                        m.insert("bpc".into(), json!(bpc));
                        m.insert("full".into(), json!(full));
                        s.run_gpu_display_change("set", "format", m);
                    }),
                ));
            }

            let mut depths: Vec<i32> = screen
                .supported
                .iter()
                .filter(|c| c.format == color.format)
                .map(|c| c.bpc)
                .collect();
            depths.sort_unstable();
            depths.dedup();
            if depths.len() > 1 {
                let idx = depths.iter().position(|&d| d == color.bpc).unwrap_or(0);
                let next_bpc = depths[(idx + 1) % depths.len()];
                let fmt = color.format.clone();
                let full = fmt == "rgb"
                    && (if screen
                        .supported
                        .iter()
                        .any(|c| c.format == fmt && c.bpc == next_bpc && c.full == color.full)
                    {
                        color.full
                    } else {
                        !color.full
                    });
                let sid = screen.id.clone();
                body = body.child(menu_row(
                    "Color depth",
                    None,
                    err_for("bpc"),
                    menu_select_btn(
                        "disp-bpc",
                        format!("{}-bit", color.bpc),
                        busy,
                        move |s: &mut AppState| {
                            let mut m = serde_json::Map::new();
                            m.insert("display".into(), json!(sid));
                            m.insert("format".into(), json!(fmt));
                            m.insert("bpc".into(), json!(next_bpc));
                            m.insert("full".into(), json!(full));
                            s.run_gpu_display_change("set", "bpc", m);
                        },
                    ),
                ));
            }

            if color.format == "rgb" {
                let has_full = screen
                    .supported
                    .iter()
                    .any(|c| c.format == "rgb" && c.bpc == color.bpc && c.full);
                let has_lim = screen
                    .supported
                    .iter()
                    .any(|c| c.format == "rgb" && c.bpc == color.bpc && !c.full);
                if has_full && has_lim {
                    let next_full = !color.full;
                    let bpc = color.bpc;
                    let sid = screen.id.clone();
                    body = body.child(menu_row(
                        "Dynamic range",
                        None,
                        err_for("range"),
                        menu_select_btn(
                            "disp-range",
                            if color.full { "Full" } else { "Limited" },
                            busy,
                            move |s: &mut AppState| {
                                let mut m = serde_json::Map::new();
                                m.insert("display".into(), json!(sid));
                                m.insert("format".into(), json!("rgb"));
                                m.insert("bpc".into(), json!(bpc));
                                m.insert("full".into(), json!(next_full));
                                s.run_gpu_display_change("set", "range", m);
                            },
                        ),
                    ));
                }
            }
        }

        if screen.hdr_supported {
            let sid = screen.id.clone();
            let next_hdr = !screen.hdr;
            body = body.child(menu_row(
                "HDR",
                None,
                err_for("hdr"),
                Switch::new(format!("display-hdr-{}", screen.id), "HDR", screen.hdr)
                    .compact()
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| {
                        let mut m = serde_json::Map::new();
                        m.insert("display".into(), json!(sid));
                        m.insert("hdr".into(), json!(next_hdr));
                        s.run_gpu_display_change("set", "hdr", m);
                    }),
            ));
        }

        if let Some(ref ddc) = screen.ddc {
            if let Some(br) = ddc.brightness {
                let sid = screen.id.clone();
                let lo_b = ddc.brightness_min;
                let hi_b = ddc.brightness_max.max(lo_b + 1);
                let ratio = ((br - lo_b) as f32 / (hi_b - lo_b) as f32).clamp(0.0, 1.0);
                let sid_keys = sid.clone();
                body =
                    body.child(menu_row(
                        "Monitor brightness",
                        None,
                        err_for("ddcBrightness"),
                        row()
                            .gap(10.0)
                            .center_y()
                            .child(slider_range(
                                release_slider(
                                    s,
                                    "ddc-br-slider",
                                    "Monitor brightness",
                                    180.0,
                                    ratio,
                                    busy,
                                    move |s: &mut AppState, r| {
                                        let val = lo_b + ((hi_b - lo_b) as f32 * r).round() as i32;
                                        let mut m = serde_json::Map::new();
                                        m.insert("display".into(), json!(sid));
                                        m.insert("brightness".into(), json!(val));
                                        s.run_gpu_display_change("ddc", "ddcBrightness", m);
                                    },
                                ),
                                f64::from(br),
                                f64::from(lo_b),
                                f64::from(hi_b),
                                5.0,
                                !busy,
                                move |s: &mut AppState, v| {
                                    let mut m = serde_json::Map::new();
                                    m.insert("display".into(), json!(sid_keys));
                                    m.insert("brightness".into(), json!(v.round() as i32));
                                    s.run_gpu_display_change("ddc", "ddcBrightness", m);
                                },
                            ))
                            .child(el().w(40.0).justify_end().child(
                                text(format!("{br}%")).font(type_small()).color(fg_muted()),
                            )),
                    ));
            }
            if let Some(ct) = ddc.contrast {
                let sid = screen.id.clone();
                let lo_c = ddc.contrast_min;
                let hi_c = ddc.contrast_max.max(lo_c + 1);
                let ratio = ((ct - lo_c) as f32 / (hi_c - lo_c) as f32).clamp(0.0, 1.0);
                let sid_keys = sid.clone();
                body =
                    body.child(menu_row(
                        "Monitor contrast",
                        None,
                        err_for("ddcContrast"),
                        row()
                            .gap(10.0)
                            .center_y()
                            .child(slider_range(
                                release_slider(
                                    s,
                                    "ddc-ct-slider",
                                    "Monitor contrast",
                                    180.0,
                                    ratio,
                                    busy,
                                    move |s: &mut AppState, r| {
                                        let val = lo_c + ((hi_c - lo_c) as f32 * r).round() as i32;
                                        let mut m = serde_json::Map::new();
                                        m.insert("display".into(), json!(sid));
                                        m.insert("contrast".into(), json!(val));
                                        s.run_gpu_display_change("ddc", "ddcContrast", m);
                                    },
                                ),
                                f64::from(ct),
                                f64::from(lo_c),
                                f64::from(hi_c),
                                5.0,
                                !busy,
                                move |s: &mut AppState, v| {
                                    let mut m = serde_json::Map::new();
                                    m.insert("display".into(), json!(sid_keys));
                                    m.insert("contrast".into(), json!(v.round() as i32));
                                    s.run_gpu_display_change("ddc", "ddcContrast", m);
                                },
                            ))
                            .child(el().w(40.0).justify_end().child(
                                text(format!("{ct}%")).font(type_small()).color(fg_muted()),
                            )),
                    ));
            }
        }

        if let Some(ref adj) = screen.adjust {
            let changed = adj
                .controls
                .iter()
                .any(|c| (c.value - c.normal).abs() > f64::EPSILON);
            for ctrl in &adj.controls {
                let val_txt = if ctrl.key == "gamma" {
                    format!("{:.2}", ctrl.value / 100.0)
                } else {
                    format!("{}{}", ctrl.value.round() as i64, ctrl.unit)
                };
                let span = (ctrl.max - ctrl.min).max(1.0);
                let ratio = ((ctrl.value - ctrl.min) / span).clamp(0.0, 1.0) as f32;
                let step = ctrl.step.max(1.0);
                let cmin = ctrl.min;
                let cmax = ctrl.max;
                let sid = screen.id.clone();
                let key_s = ctrl.key.clone();
                let sid_keys = sid.clone();
                let key_keys = key_s.clone();
                body = body.child(menu_row(
                    ctrl.label.clone(),
                    None,
                    err_for(&ctrl.key),
                    row()
                        .gap(10.0)
                        .center_y()
                        .child(slider_range(
                            release_slider(
                                s,
                                format!("col-slider-{}", ctrl.key),
                                ctrl.label.clone(),
                                180.0,
                                ratio,
                                busy,
                                move |s: &mut AppState, r| {
                                    let raw = cmin + f64::from(r) * (cmax - cmin);
                                    let snapped = (raw / step).round() * step;
                                    let val = snapped.clamp(cmin, cmax);
                                    let mut m = serde_json::Map::new();
                                    m.insert("display".into(), json!(sid));
                                    m.insert("key".into(), json!(key_s));
                                    m.insert("value".into(), json!(val));
                                    s.run_gpu_display_change("adjust", &key_s, m);
                                },
                            ),
                            ctrl.value,
                            cmin,
                            cmax,
                            step,
                            !busy,
                            move |s: &mut AppState, v| {
                                let val = ((v / step).round() * step).clamp(cmin, cmax);
                                let mut m = serde_json::Map::new();
                                m.insert("display".into(), json!(sid_keys));
                                m.insert("key".into(), json!(key_keys));
                                m.insert("value".into(), json!(val));
                                s.run_gpu_display_change("adjust", &key_keys, m);
                            },
                        ))
                        .child(
                            el().w(40.0)
                                .justify_end()
                                .child(text(val_txt).font(type_small()).color(fg_muted())),
                        ),
                ));
            }
            if changed || adj.nvidia == Some(true) {
                let sid = screen.id.clone();
                let is_amd = adj.nvidia.is_none();
                body = body.child(menu_row(
                    "Default color",
                    None,
                    err_for("reset"),
                    Btn::secondary("disp-color-reset", "Restore")
                        .compact()
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| {
                            let mut m = serde_json::Map::new();
                            m.insert("display".into(), json!(sid));
                            if is_amd {
                                m.insert("reset".into(), json!(true));
                            } else {
                                m.insert("nvidia".into(), json!(false));
                            }
                            s.run_gpu_display_change("adjust", "reset", m);
                        }),
                ));
            }
        }
    }

    if let Some(hdr_el) = crate::pc_hdr::hdr_rows_view(s) {
        body = body.child(hdr_el);
    }

    body
}

fn session_report_row(item: &AutopilotReport) -> El {
    let stutters = if item.stutters == 0 {
        "no stutters".to_string()
    } else if item.stutters == 1 {
        "1 stutter".to_string()
    } else {
        format!("{} stutters", item.stutters)
    };
    let stats = format!(
        "{} fps · 1% low {} · 0.1% low {} · {stutters}",
        item.fps.round() as i64,
        item.low1.round() as i64,
        item.low01.round() as i64
    );
    menu_row(
        item.title.clone(),
        Some(stats),
        None,
        text(format!("{} min", item.minutes.round().max(1.0) as i64))
            .font(type_tabular(type_small()))
            .color(fg_muted()),
    )
}

fn sessions_menu_body(s: &AppState) -> El {
    let mut body = col().key("exo-ai-sessions-body").w_full();
    let ap_on = s.pc.autopilot.as_ref().is_none_or(|a| a.on);
    let live_title =
        s.pc.autopilot
            .as_ref()
            .and_then(|a| a.live.as_ref())
            .map(|l| {
                format!(
                    "{} · {} fps · 1% low {}",
                    l.title,
                    l.fps.round() as i64,
                    l.low1.round() as i64
                )
            });
    body = body.child(menu_row(
        "Autopilot",
        live_title,
        s.pc.autopilot_error.clone(),
        status_badge(
            if ap_on {
                "Active".into()
            } else {
                "Paused".into()
            },
            if ap_on {
                BadgeTone::Good
            } else {
                BadgeTone::Neutral
            },
        ),
    ));

    let reports =
        s.pc.autopilot
            .as_ref()
            .map(|a| a.reports.as_slice())
            .unwrap_or(&[]);
    if reports.is_empty() {
        body = body.child(menu_row(
            "No sessions yet",
            Some("Frame rate summaries appear here after you play a game.".into()),
            None,
            row(),
        ));
    } else {
        body = body.child(group_head("Recent sessions"));
        for rep in reports {
            body = body.child(session_report_row(rep));
        }
    }
    body
}

fn auto_tune_cinema_layer(s: &AppState) -> Option<El> {
    let running = s.pc.auto_tune_running;
    let finished = s.pc.auto_tune_finished;
    if !running && !finished {
        return None;
    }
    let stages = &s.pc.auto_tune_stages;
    let total = stages.len().max(1);
    let completed = stages
        .iter()
        .filter(|st| {
            matches!(
                st.status,
                AutoTuneStageStatus::Done | AutoTuneStageStatus::Warn
            )
        })
        .count();
    let has_warn = stages
        .iter()
        .any(|st| st.status == AutoTuneStageStatus::Warn);
    let active_idx = stages
        .iter()
        .position(|st| st.status == AutoTuneStageStatus::Active);
    let active_stage = active_idx.and_then(|i| stages.get(i));
    let needs_restart = any_restart_required(&s.pc);
    let percent = if finished {
        100
    } else {
        ((completed as f64 / total as f64) * 100.0).round() as i32
    };
    let stage_counter = if running && let Some(i) = active_idx {
        format!("Stage {} of {total} · {percent}%", i + 1)
    } else {
        format!("{completed} of {total} stages · {percent}%")
    };
    let headline = if running {
        active_stage
            .map(|st| st.label)
            .unwrap_or("Optimizing this PC")
    } else if has_warn {
        "Auto tune finished"
    } else {
        "This PC is tuned"
    };
    let detail = if running {
        active_stage
            .map(|st| st.detail.as_str())
            .unwrap_or("Applying performance settings…")
    } else if needs_restart {
        "Windows changes are ready. Restart to finish."
    } else {
        "All changes applied and checked."
    };

    let progress_val = if running {
        completed as f32 / total as f32
    } else {
        1.0
    };

    let mut milestones = row().gap(10.0).center_y().justify_center().flex_wrap();
    for st in stages {
        let dot_color = match st.status {
            AutoTuneStageStatus::Done => good(),
            AutoTuneStageStatus::Warn => warn(),
            AutoTuneStageStatus::Active => FG,
            AutoTuneStageStatus::Idle => fg_muted().alpha(0.4),
        };
        milestones = milestones.child(
            row()
                .gap(5.0)
                .center_y()
                .child(el().size(6.0, 6.0).radius(3.0).fill(dot_color))
                .child(text(st.id.short_label()).font(type_small()).color(
                    if st.status == AutoTuneStageStatus::Active {
                        FG
                    } else {
                        fg_muted()
                    },
                )),
        );
    }

    let hero_icon = if finished {
        el().size(64.0, 64.0)
            .radius(32.0)
            .center()
            .fill(if has_warn {
                warn().alpha(0.16)
            } else {
                good().alpha(0.16)
            })
            .border(1.5, if has_warn { warn() } else { good() })
            .child(icon_check(28.0, if has_warn { warn() } else { good() }))
    } else {
        let icon = match active_stage.map(|st| st.id.key()) {
            Some("graphics") => icon_monitor(28.0, FG),
            Some("cleanup") => icon_hard_drive(28.0, FG),
            _ => icon_cpu(28.0, FG),
        };
        el().size(64.0, 64.0)
            .radius(32.0)
            .center()
            .fill(FG.alpha(0.08))
            .border(1.5, card_border())
            .child(icon)
    };

    let mut card_body = col()
        .w_full()
        .px(28.0)
        .py(28.0)
        .gap(14.0)
        .center()
        .child(hero_icon)
        .child(text(stage_counter).font(type_small()).color(fg_muted()))
        .child(text(headline).font(type_page()).color(FG))
        .child(
            text(detail)
                .font(type_body())
                .color(fg_muted())
                .align(Align::Center)
                .w_full()
                .wrap(),
        )
        .child(progress_bar_fill(progress_val))
        .child(milestones);

    if finished {
        let mut summary = col()
            .w_full()
            .pt(8.0)
            .gap(6.0)
            .px(14.0)
            .py(14.0)
            .radius(exo_kit::nested_radius(RADIUS_PANEL, 1.0, 6.0))
            .fill(BG.alpha(0.5))
            .border(1.0, card_border());
        for st in stages {
            let is_warn = st.status == AutoTuneStageStatus::Warn;
            summary = summary.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(icon_check(14.0, if is_warn { warn() } else { good() }))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(
                                text(st.label)
                                    .font(type_control())
                                    .color(FG)
                                    .w_full()
                                    .wrap(),
                            )
                            .child(
                                text(st.detail.clone())
                                    .font(type_small())
                                    .color(if is_warn { warn() } else { fg_muted() })
                                    .w_full()
                                    .wrap(),
                            ),
                    ),
            );
        }
        card_body = card_body.child(summary);

        if let Some(ref err) = s.pc.auto_tune_cinema_error {
            card_body = card_body.child(
                text(err.clone())
                    .font(type_small())
                    .color(bad())
                    .w_full()
                    .wrap(),
            );
        }

        let foot = if needs_restart {
            let restarting = s.pc.auto_tune_restarting;
            row()
                .gap(10.0)
                .center_y()
                .child(
                    Btn::secondary("cine-not-now", "Not now")
                        .compact()
                        .disabled(restarting)
                        .on_press(|s: &mut AppState| {
                            s.pc.auto_tune_finished = false;
                            s.pc.auto_tune_cinema_error = None;
                        }),
                )
                .child(
                    Btn::primary(
                        "cine-restart-now",
                        if restarting {
                            "Restarting…"
                        } else {
                            "Restart now"
                        },
                    )
                    .compact()
                    .busy(restarting)
                    .on_press(|s: &mut AppState| s.run_bios_update("windows"))
                    .autofocus(),
                )
        } else {
            row()
                .gap(10.0)
                .center_y()
                .child(
                    Btn::secondary("cine-run-again", "Run again")
                        .compact()
                        .on_press(|s: &mut AppState| s.run_auto_tune_pipeline()),
                )
                .child(
                    Btn::primary("cine-done", "Finish")
                        .compact()
                        .on_press(|s: &mut AppState| {
                            s.pc.auto_tune_finished = false;
                            s.pc.auto_tune_cinema_error = None;
                        })
                        .autofocus(),
                )
        };
        card_body = card_body.child(foot);
    }

    let scroll_body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(
            ScrollFade::strength(0.0).with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM)),
        )
        .child(card_body)
        .amoled_scroll_bar();

    let mut card = apply_glass_over(
        col()
            .key("exo-at-cinema-card")
            .w_full()
            .max_w(620.0)
            .shrink()
            .min_h(0.0)
            .radius(RADIUS_PANEL)
            .continuous_corners()
            .clip_rounded(RADIUS_PANEL)
            .hit()
            .cursor(Cursor::Default)
            .role("alertdialog")
            .label(headline)
            .transition(modal_card_transition())
            .child(scroll_body),
        ExoGlass::Panel,
        GlassBackdrop::Black,
    );

    card = if running {
        card.focusable(true).autofocus().modal_trap()
    } else {
        card.modal(true, |s: &mut AppState| {
            s.pc.auto_tune_finished = false;
            s.pc.auto_tune_cinema_error = None;
        })
    }
    .modal_scrim(scrim_fill())
    .modal_live(["top-bar"]);

    Some(
        col()
            .key("exo-at-cinema-scrim")
            .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
            .padding(PAGE_GUTTER)
            .center()
            .child(card),
    )
}

fn driver_consent_layer(s: &AppState) -> Option<El> {
    if !s.pc.gpu_driver_consent_open {
        return None;
    }
    let state = s.pc.gpu_driver.as_ref()?;
    let vendor = state.vendor.as_deref()?;
    let name = driver_vendor_name(vendor);
    let go_back = state.advised.as_ref().and_then(|a| a.back.as_ref());
    let (version, size_bytes, kind, title) = if let Some(back) = go_back {
        (
            back.clone(),
            0u64,
            "game",
            format!("Go back to {name} {back}?"),
        )
    } else {
        let latest = state.latest.as_ref()?;
        let word = if state.update { "Update" } else { "Reinstall" };
        (
            latest.version.clone(),
            latest.size,
            latest.kind.as_str(),
            format!("{word} the {name} driver?"),
        )
    };

    let (installs, leaves_out, restores) = match vendor {
        "nvidia" => (
            "The driver alone, as a clean install, with HDMI/DisplayPort audio while a screen plays sound",
            "NVIDIA app, telemetry, ShadowPlay, FrameView, PhysX",
            true,
        ),
        "amd" if state.software => (
            "The driver and AMD Software’s minimal view, which Fluid Motion Frames needs",
            "AMD Software’s overlay, recording, streaming and tuning",
            true,
        ),
        "amd" => (
            "The driver alone",
            "AMD Software, its overlay, recording and tuning",
            true,
        ),
        _ => (
            "The driver alone",
            "Intel Graphics Software, Driver & Support Assistant, GameAssist, data collection",
            false,
        ),
    };
    let size_txt = if size_bytes > 0 {
        format_driver_size(size_bytes)
    } else {
        "About 1 GB".into()
    };
    let license_url = match vendor {
        "nvidia" => NVIDIA_LICENSE.to_string(),
        "amd" => AMD_LICENSE.to_string(),
        _ => state
            .latest
            .as_ref()
            .and_then(|l| l.page.clone())
            .unwrap_or_else(|| "https://www.intel.com".into()),
    };
    let is_go_back = go_back.is_some();

    let mut content = col()
        .w_full()
        .px(24.0)
        .py(24.0)
        .gap(12.0)
        .child(
            text(title.clone())
                .font(type_title())
                .color(FG)
                .w_full()
                .wrap(),
        )
        .child(
            text(format!("{name} {kind} {version}"))
                .font(type_body())
                .color(fg_muted())
                .w_full()
                .wrap(),
        )
        .child(menu_row(
            format!("Downloads from {name}"),
            None,
            None,
            text(size_txt).font(type_small()).color(fg_muted()),
        ))
        .child(menu_row("Installs", Some(installs.into()), None, row()))
        .child(menu_row("Leaves out", Some(leaves_out.into()), None, row()));

    if restores {
        content = content.child(menu_row(
            "Afterward",
            Some("Exo puts your GPU profile back".into()),
            None,
            row(),
        ));
    }

    content = content.child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .flex_wrap()
            .gap(ROW_CONTROL_GAP)
            .pt(6.0)
            .child(
                Btn::secondary("driver-consent-license", "View graphics maker’s license")
                    .compact()
                    .on_press(move |s: &mut AppState| s.open_external_url(&license_url)),
            )
            .child(
                row()
                    .gap(ROW_CONTROL_GAP)
                    .child(
                        Btn::secondary("driver-consent-cancel", "Cancel")
                            .compact()
                            .on_press(|s: &mut AppState| {
                                s.pc.gpu_driver_consent_open = false;
                            })
                            .autofocus(),
                    )
                    .child(
                        Btn::primary("driver-consent-install", "Install")
                            .compact()
                            .on_press(move |s: &mut AppState| {
                                s.start_gpu_driver_install(is_go_back);
                            }),
                    ),
            ),
    );

    let scroll_body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(
            ScrollFade::strength(0.0).with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM)),
        )
        .child(content)
        .amoled_scroll_bar();

    let card = apply_glass_over(
        col()
            .key("gpu-driver-consent-dialog")
            .w_full()
            .max_w(540.0)
            .shrink()
            .min_h(0.0)
            .radius(RADIUS_PANEL)
            .continuous_corners()
            .clip_rounded(RADIUS_PANEL)
            .hit()
            .cursor(Cursor::Default)
            .role("dialog")
            .label(title)
            .transition(modal_card_transition())
            .modal(true, |s: &mut AppState| {
                s.pc.gpu_driver_consent_open = false
            })
            .modal_scrim(scrim_fill())
            .modal_live(["top-bar"])
            .focus_return("gpu-driver-action")
            .child(scroll_body),
        ExoGlass::Panel,
        GlassBackdrop::Black,
    );

    Some(
        col()
            .key("gpu-driver-consent-scrim")
            .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
            .padding(PAGE_GUTTER)
            .center()
            .child(card),
    )
}

fn driver_install_overlay_layer(s: &AppState) -> Option<El> {
    let install = s.pc.driver_install_overlay.as_ref()?;
    let title = match (install.name.as_deref(), install.version.as_deref()) {
        (Some(n), Some(v)) => format!("{n} {v}"),
        (Some(n), None) => format!("{n} driver"),
        _ => "Graphics driver update".into(),
    };
    let done = install.phase == "done";
    let failed = install.phase == "failed";
    let status_text = match install.phase.as_str() {
        "starting" => "Starting the update".into(),
        "downloading" => {
            if let (Some(sh), Some(sz)) = (install.share, install.size)
                && sz > 0
            {
                let got = (sz as f64 * sh) as u64;
                format!(
                    "Downloading the driver · {} of {}",
                    format_driver_size(got),
                    format_driver_size(sz)
                )
            } else {
                "Downloading the driver".into()
            }
        }
        "unpacking" => "Preparing the driver".into(),
        "waiting" => "Waiting to install".into(),
        "installing" => "Installing the driver".into(),
        "reloading" => "Restarting the graphics driver".into(),
        "restoring" => "Putting your settings back".into(),
        "done" => "Driver updated".into(),
        "failed" => install.message.clone().unwrap_or_else(|| {
            "The driver update didn’t finish. Try again from Exo AI › Updates.".into()
        }),
        other => other.into(),
    };
    let mut panel = col()
        .key("driver-install-overlay")
        .w_full()
        .max_w(480.0)
        .shrink()
        .min_h(0.0)
        .radius(RADIUS_PANEL)
        .continuous_corners()
        .clip_rounded(RADIUS_PANEL)
        .hit()
        .cursor(Cursor::Default)
        .role("dialog")
        .label(title.clone())
        .px(24.0)
        .py(22.0)
        .gap(14.0)
        .transition(modal_card_transition())
        .child(text(title).font(type_title()).color(FG).w_full().wrap())
        .child(
            text(status_text)
                .font(type_body())
                .color(if failed { bad() } else { fg_muted() })
                .w_full()
                .wrap(),
        );
    if !done && !failed {
        let share = install.share.unwrap_or(0.5) as f32;
        panel = panel.child(progress_bar_fill(share));
    }
    if done && !install.restored.is_empty() {
        panel = panel.child(
            text(format!("Restored: {}", install.restored.join(", ")))
                .font(type_small())
                .color(good())
                .w_full()
                .wrap(),
        );
    }
    if done && !install.not_restored.is_empty() {
        panel = panel.child(
            text(format!(
                "These settings were not restored: {}. Restore them manually.",
                install.not_restored.join(", ")
            ))
            .font(type_small())
            .color(warn())
            .w_full()
            .wrap(),
        );
    }
    if done || failed {
        panel = panel.child(
            row().w_full().justify_end().child(
                Btn::primary("driver-install-dismiss", "Close installation")
                    .compact()
                    .on_press(|s: &mut AppState| s.dismiss_driver_install_overlay())
                    .autofocus(),
            ),
        );
        panel = panel.modal(true, |s: &mut AppState| s.dismiss_driver_install_overlay());
    } else {
        panel = panel.focusable(true).autofocus().modal_trap();
    }
    let panel = apply_glass_over(
        panel.modal_scrim(scrim_fill()).modal_live(["top-bar"]),
        ExoGlass::Panel,
        GlassBackdrop::Black,
    );
    Some(
        col()
            .key("driver-install-scrim")
            .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
            .padding(PAGE_GUTTER)
            .center()
            .child(panel),
    )
}

fn popover_series_and_bindings(
    s: &AppState,
    which: PcPartMenu,
) -> (
    &LiveTileBindings,
    Vec<Option<f64>>,
    (f64, f64),
    &'static str,
) {
    let live = &s.pc.hw_sensors_ui.live;
    let dynamic_range = |series: &[Option<f64>], min_span: f64| -> (f64, f64) {
        let hi = series.iter().flatten().copied().fold(0.0_f64, f64::max);
        (0.0, hi.max(min_span))
    };
    match which {
        PcPartMenu::Cpu => (
            &live.cpu,
            live.cpu_ring.recent(LIVE_HISTORY_CAP),
            (0.0, 100.0),
            "Processor load over the last 5 minutes",
        ),
        PcPartMenu::GpuLive => (
            &live.gpu,
            live.gpu_ring.recent(LIVE_HISTORY_CAP),
            (0.0, 100.0),
            "Graphics load over the last 5 minutes",
        ),
        PcPartMenu::Memory => (
            &live.memory,
            live.mem_ring.recent(LIVE_HISTORY_CAP),
            (0.0, 100.0),
            "Memory use over the last 5 minutes",
        ),
        PcPartMenu::Drives => {
            let series = live.drive_ring.recent(LIVE_HISTORY_CAP);
            let range = dynamic_range(&series, 25.0);
            (
                &live.drives,
                series,
                range,
                "Drive activity over the last 5 minutes",
            )
        }
        PcPartMenu::Network => {
            let series = live.net_ring.recent(LIVE_HISTORY_CAP);
            let range = dynamic_range(&series, 10.0);
            (
                &live.network,
                series,
                range,
                "Network speed over the last 5 minutes",
            )
        }
        PcPartMenu::DisplayLive => (
            &live.display,
            live.display_ring.recent(LIVE_HISTORY_CAP),
            (0.0, 360.0),
            "Refresh rate over the last 5 minutes",
        ),
        _ => {
            let series = live.fps_ring.recent(LIVE_HISTORY_CAP);
            let range = dynamic_range(&series, 60.0);
            (
                &live.fps,
                series,
                range,
                "Frame rate over the last 5 minutes",
            )
        }
    }
}

fn popover_single_action(s: &AppState, which: PcPartMenu) -> Option<El> {
    match which {
        PcPartMenu::Cpu => {
            let part =
                s.pc.auto_tune
                    .as_ref()
                    .and_then(|t| t.parts.iter().find(|p| p.id == "ryzen"))?;
            if !matches!(part.state.as_str(), "ready" | "crashed") || part.blocked.is_some() {
                return None;
            }
            let armed = s.is_confirm_armed("tune:ryzen");
            Some(
                Btn::secondary(
                    "pop-action-tune-cpu",
                    if armed { "Start CPU test?" } else { "Tune CPU" },
                )
                .compact()
                .on_press_tx(|s: &mut AppState, tx| {
                    if !s.is_confirm_armed("tune:ryzen") {
                        s.arm_confirm_key("tune:ryzen", tx);
                    } else {
                        s.disarm_confirm();
                        s.pc.part_menu = None;
                        s.run_system_tune_action("ryzen", "start");
                    }
                }),
            )
        }
        PcPartMenu::GpuLive => {
            let driver_update = s.pc.gpu_driver.as_ref().is_some_and(|d| d.update);
            if driver_update {
                Some(
                    Btn::primary("pop-action-gpu-driver", "Update driver")
                        .compact()
                        .on_press(|s: &mut AppState| {
                            s.pc.part_menu = None;
                            s.pc.gpu_driver_consent_open = true;
                        }),
                )
            } else {
                Some(
                    Btn::secondary("pop-action-gpu-tools", "GPU tuning")
                        .compact()
                        .on_press_tx(|s: &mut AppState, tx| {
                            s.pc.part_menu = Some(PcPartMenu::Graphics);
                            s.load_gpu_manual_tuning();
                            tx.focus("pc-part-menu-close", false);
                        }),
                )
            }
        }
        PcPartMenu::Drives => Some(
            Btn::secondary("pop-action-storage", "Open storage")
                .compact()
                .on_press(|s: &mut AppState| {
                    s.pc.part_menu = None;
                    s.pc.exo_ai_storage_open = true;
                    s.scan_storage_space();
                }),
        ),
        PcPartMenu::Network => {
            let busy = s.pc.network_busy.is_some();
            Some(
                Btn::secondary(
                    "pop-action-netcheck",
                    if busy {
                        "Checking…"
                    } else {
                        "Check connection"
                    },
                )
                .compact()
                .busy(busy)
                .disabled(busy)
                .on_press(|s: &mut AppState| s.run_health_action("netcheck")),
            )
        }
        PcPartMenu::DisplayLive => Some(
            Btn::secondary("pop-action-display-tools", "Display & HDR")
                .compact()
                .on_press_tx(|s: &mut AppState, tx| {
                    s.pc.part_menu = Some(PcPartMenu::Display);
                    s.refresh_hdr_state();
                    tx.focus("pc-part-menu-close", false);
                }),
        ),
        _ => None,
    }
}

fn live_part_popover(s: &AppState, which: PcPartMenu, anchor: &'static str) -> El {
    let facts = crate::pc_ai::part_facts(s, which);
    let (bindings, series, range, graph_label) = popover_series_and_bindings(s, which);
    let popover_max_w = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 48.0).max(0.0)
    } else {
        scaled(420.0)
    };
    let head = col()
        .w_full()
        .child(
            row()
                .w_full()
                .pt(12.0)
                .px(16.0)
                .pb(10.0)
                .justify_between()
                .center_y()
                .child(text(facts.title).font(type_section()).color(FG))
                .child(
                    IconBtn::quiet(
                        "pc-part-menu-close",
                        format!("Close {}", facts.title),
                        icon_close(14.0, FG),
                    )
                    .compact()
                    .on_press(|s: &mut AppState| {
                        s.pc.part_menu = None;
                        s.pc.armed_confirm = None;
                    })
                    .autofocus(),
                ),
        )
        .child(divider());

    let mut hero = col()
        .w_full()
        .pt(6.0)
        .pb(2.0)
        .gap(2.0)
        .child(
            text("")
                .live_text(&bindings.primary)
                .font(TextStyle::new(scaled(26.0), 650.0).features("'tnum' 1"))
                .color(bindings.tone.value_color())
                .min_h(32.0)
                .w_full()
                .truncate_fade(),
        )
        .child(
            text("")
                .live_text(&bindings.secondary_a)
                .font(type_tabular(type_small()))
                .color(fg_muted())
                .w_full()
                .truncate_fade(),
        );
    if matches!(
        which,
        PcPartMenu::GpuLive | PcPartMenu::Drives | PcPartMenu::Network | PcPartMenu::Fps
    ) {
        hero = hero.child(
            text("")
                .live_text(&bindings.secondary_b)
                .font(type_tabular(type_small()))
                .color(fg_muted())
                .w_full()
                .truncate_fade(),
        );
    }

    let mut list = col().w_full().gap(0.0);
    for (i, (label, value)) in facts.rows.into_iter().enumerate() {
        if i > 0 {
            list = list.child(divider());
        }
        list = list.child(
            row()
                .w_full()
                .py(6.0)
                .gap(16.0)
                .items_start()
                .justify_between()
                .child(text(label).font(type_small()).color(fg_muted()))
                .child(
                    text(value)
                        .font(type_tabular(type_small()))
                        .color(FG)
                        .align(Align::End)
                        .wrap()
                        .min_w(0.0)
                        .shrink(),
                ),
        );
    }

    let show_graph = match which {
        PcPartMenu::DisplayLive => false,
        PcPartMenu::Memory => {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for v in series.iter().flatten().copied().filter(|v| v.is_finite()) {
                lo = lo.min(v);
                hi = hi.max(v);
            }
            hi.is_finite() && lo.is_finite() && (hi - lo) >= 1.0
        }
        _ => true,
    };

    let mut body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .max_h(440.0)
        .px(16.0)
        .pb(10.0)
        .gap(8.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(
            ScrollFade::strength(0.0).with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM)),
        )
        .child(hero);
    if show_graph {
        let interval = s.pc.hw_sensors_ui.live.active_interval_secs.unwrap_or(1.0);
        body = body.child(five_min_graph_view(
            &series,
            graph_label,
            range,
            bindings.tone,
            interval,
        ));
    }

    if let Some(ref alert) = bindings.alert {
        body = body.child(
            text(alert.clone())
                .font(type_small())
                .color(bindings.tone.value_color())
                .w_full()
                .wrap(),
        );
    }
    if which == PcPartMenu::GpuLive
        && let Some(rem) = s.pc.power_guard_ui.live.shutdown_countdown_secs
    {
        body = body.child(
            menu_btn(
                "pop-pg-cancel-shutdown".into(),
                format!("Cancel shutdown ({rem} s)"),
                false,
                true,
                false,
            )
            .on_press(|s: &mut AppState| s.cancel_power_guard_shutdown()),
        );
    }

    if let Some(note) = facts.note {
        body = body.child(text(note).font(type_small()).color(warn()).w_full().wrap());
    }
    body = body.child(list);

    let footer = popover_single_action(s, which).map(|action| {
        col()
            .w_full()
            .child(divider())
            .child(row().w_full().px(16.0).py(8.0).justify_end().child(action))
    });

    let panel = apply_glass_over(
        col()
            .key("pc-facts-pop")
            .w(scaled(420.0))
            .max_w(popover_max_w)
            .radius(RADIUS_PANEL)
            .continuous_corners()
            .clip_rounded(RADIUS_PANEL)
            .hit()
            .cursor(Cursor::Default)
            .transition(popover_transition_for(Side::Bottom, Align::Start))
            .role("dialog")
            .label(facts.title)
            .focusable(true)
            .focus_return(anchor)
            .anchored_fit(anchor, Side::Bottom, Align::Start, 6.0)
            .on_key(|s: &mut AppState, ev, _| {
                if ev.key == Key::Escape {
                    s.pc.part_menu = None;
                    s.pc.armed_confirm = None;
                    true
                } else {
                    false
                }
            })
            .child(head)
            .child(body.amoled_scroll_bar())
            .children(footer),
        ExoGlass::Popover,
        GlassBackdrop::Black,
    )
    .raise();
    el().key("pc-facts-root")
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .modal_tx(true, |s: &mut AppState, _: &mut rune::Tx| {
            s.pc.part_menu = None;
            s.pc.armed_confirm = None;
        })
        .modal_live(["top-bar"])
        .child(panel)
}

fn board_menu_body(s: &AppState) -> El {
    let facts = crate::pc_ai::part_facts(s, PcPartMenu::Board);
    let armed = s.pc.armed_confirm.as_deref();
    let mut body = col().w_full().pt(6.0);

    for (i, (label, value)) in facts.rows.into_iter().enumerate() {
        if i > 0 {
            body = body.child(divider());
        }
        body = body.child(
            row()
                .w_full()
                .py(8.0)
                .gap(16.0)
                .items_start()
                .justify_between()
                .child(text(label).font(type_small()).color(fg_muted()))
                .child(
                    text(value)
                        .font(type_tabular(type_small()))
                        .color(FG)
                        .align(Align::End)
                        .wrap()
                        .min_w(0.0)
                        .shrink(),
                ),
        );
    }

    body = body.child(group_head("Restart options"));

    let bios_armed = armed == Some("board-bios");
    body = body.child(menu_row(
        "Restart to BIOS",
        Some("Restarts your PC directly into motherboard firmware settings.".into()),
        s.pc.board_restart_error
            .as_ref()
            .filter(|(k, _)| k == "bios")
            .map(|(_, e)| e.clone()),
        menu_btn_builder(
            "board-restart-bios".into(),
            if bios_armed {
                "Confirm restart to BIOS?"
            } else {
                "Restart to BIOS"
            },
            false,
            bios_armed,
            false,
        )
        .on_press(|s: &mut AppState| {
            if s.pc.armed_confirm.as_deref() == Some("board-bios") {
                s.pc.armed_confirm = None;
                s.run_bios_update("bios");
            } else {
                s.pc.armed_confirm = Some("board-bios".into());
            }
        }),
    ));

    let rec_armed = armed == Some("board-recovery");
    body = body.child(menu_row(
        "Restart to Windows Recovery",
        Some("Restarts your PC into Windows recovery tools.".into()),
        s.pc.board_restart_error
            .as_ref()
            .filter(|(k, _)| k == "recovery")
            .map(|(_, e)| e.clone()),
        menu_btn_builder(
            "board-restart-recovery".into(),
            if rec_armed {
                "Confirm restart to Recovery?"
            } else {
                "Restart to Recovery"
            },
            false,
            rec_armed,
            false,
        )
        .on_press(|s: &mut AppState| {
            if s.pc.armed_confirm.as_deref() == Some("board-recovery") {
                s.pc.armed_confirm = None;
                s.run_bios_update("recovery");
            } else {
                s.pc.armed_confirm = Some("board-recovery".into());
            }
        }),
    ));

    body
}

pub(crate) fn part_menu_layers(s: &AppState) -> Vec<El> {
    if s.room != Room::ExoAi {
        return Vec::new();
    }
    let mut layers = Vec::new();

    let sheet = match s.pc.part_menu {
        Some(PcPartMenu::Cpu) => {
            layers.push(live_part_popover(s, PcPartMenu::Cpu, "live-tile-cpu"));
            None
        }
        Some(PcPartMenu::GpuLive) => {
            layers.push(live_part_popover(s, PcPartMenu::GpuLive, "live-tile-gpu"));
            None
        }
        Some(PcPartMenu::Memory) => {
            layers.push(live_part_popover(s, PcPartMenu::Memory, "live-tile-memory"));
            None
        }
        Some(PcPartMenu::Drives) => {
            layers.push(live_part_popover(s, PcPartMenu::Drives, "live-tile-drives"));
            None
        }
        Some(PcPartMenu::Network) => {
            layers.push(live_part_popover(
                s,
                PcPartMenu::Network,
                "live-tile-network",
            ));
            None
        }
        Some(PcPartMenu::DisplayLive) => {
            layers.push(live_part_popover(
                s,
                PcPartMenu::DisplayLive,
                "live-tile-display",
            ));
            None
        }
        Some(PcPartMenu::Fps) => {
            layers.push(live_part_popover(s, PcPartMenu::Fps, "live-tile-fps"));
            None
        }
        Some(PcPartMenu::Windows) => None,
        other => other,
    };

    if let Some(which) = sheet {
        let (title, close_label, anchor, body_inner) = match which {
            PcPartMenu::Display => (
                "Display & HDR",
                "Close display details",
                "live-tile-display",
                display_menu_body(s),
            ),
            PcPartMenu::Board => (
                "Motherboard",
                "Close motherboard details",
                "live-tile-cpu",
                board_menu_body(s),
            ),
            PcPartMenu::Sessions => (
                "Past sessions",
                "Close sessions",
                "exo-ai-sessions-btn",
                sessions_menu_body(s),
            ),
            _ => (
                "GPU tuning",
                "Close GPU tuning details",
                "live-tile-gpu",
                graphics_menu_body(s),
            ),
        };
        let head = col()
            .w_full()
            .child(
                row()
                    .w_full()
                    .pt(14.0)
                    .px(20.0)
                    .pb(10.0)
                    .justify_between()
                    .center_y()
                    .child(text(title).font(type_section()).color(FG))
                    .child(
                        IconBtn::quiet("pc-part-menu-close", close_label, icon_close(15.0, FG))
                            .compact()
                            .on_press(|s: &mut AppState| {
                                s.pc.part_menu = None;
                                s.pc.armed_confirm = None;
                            })
                            .autofocus(),
                    ),
            )
            .child(divider());
        let body = col()
            .key("pc-part-menu-scroll")
            .w_full()
            .shrink()
            .min_h(0.0)
            .max_h(620.0)
            .px(20.0)
            .pb(20.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(
                ScrollFade::strength(0.0).with_end(ScrollFade::strength(PAGE_SCROLL_FADE_BOTTOM)),
            )
            .child(body_inner)
            .amoled_scroll_bar();
        let card = apply_glass_over(
            col()
                .key("pc-part-menu")
                .w_full()
                .max_w(580.0)
                .shrink()
                .min_h(0.0)
                .radius(RADIUS_PANEL)
                .continuous_corners()
                .clip_rounded(RADIUS_PANEL)
                .hit()
                .cursor(Cursor::Default)
                .role("dialog")
                .label(title)
                .transition(modal_card_transition())
                .modal(true, |s: &mut AppState| {
                    s.pc.part_menu = None;
                    s.pc.armed_confirm = None;
                })
                .modal_scrim(scrim_fill())
                .modal_live(["top-bar"])
                .focus_return(anchor)
                .on_key(|s: &mut AppState, ev, _| {
                    if ev.key == Key::Escape {
                        s.pc.part_menu = None;
                        s.pc.armed_confirm = None;
                        true
                    } else {
                        false
                    }
                })
                .child(head)
                .child(body),
            ExoGlass::Sheet,
            GlassBackdrop::Black,
        );
        layers.push(
            col()
                .key("pc-part-menu-host")
                .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
                .padding(PAGE_GUTTER)
                .center()
                .child(card),
        );
    }

    if let Some(cine) = auto_tune_cinema_layer(s) {
        layers.push(cine);
    }
    if let Some(consent) = driver_consent_layer(s) {
        layers.push(consent);
    }
    if let Some(overlay) = driver_install_overlay_layer(s) {
        layers.push(overlay);
    }

    layers
}

#[cfg(test)]
mod tests {
    use crate::pc_state::{DriverInstallOverlayState, PcPartMenu};
    use crate::shell;
    use crate::state::{AppState, Room};
    use exo_rpc::{Afmf3State, DriverLatest, DriverState};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    fn focused_key(rt: &Runtime<AppState>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|el| el.focused)
            .and_then(|el| el.key)
    }

    fn demo_driver_state() -> DriverState {
        DriverState {
            ok: true,
            vendor: Some("nvidia".into()),
            installed: Some("566.14".into()),
            update: true,
            latest: Some(DriverLatest {
                version: "566.36".into(),
                released: Some("2026-11-18".into()),
                size: 742_000_000,
                kind: "Game Ready".into(),
                page: None,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn overlays_take_focus_and_driver_install_modal_traps_until_terminal() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::ExoAi);
        s.pc.part_menu = Some(PcPartMenu::Graphics);
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert_eq!(focused_key(&rt).as_deref(), Some("pc-part-menu-close"));

        rt.state.pc.gpu_driver = Some(demo_driver_state());
        rt.state.pc.gpu_driver_consent_open = true;
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert_eq!(focused_key(&rt).as_deref(), Some("driver-consent-cancel"));
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(4.0 / 60.0);
        assert!(!rt.state.pc.gpu_driver_consent_open);

        rt.state.pc.part_menu = None;
        rt.frame(4.5 / 60.0);
        rt.settle_all();
        rt.frame(4.75 / 60.0);
        assert_eq!(focused_key(&rt).as_deref(), Some("live-tile-gpu"));

        let mut ov_s = AppState::with_demo_games();
        ov_s.switch_room(Room::ExoAi);
        ov_s.pc.auto_tune_running = true;
        let mut ov_rt = Runtime::new(
            ov_s,
            |st: &AppState, _| {
                rune::el()
                    .w_full()
                    .h_full()
                    .child(
                        exo_kit::Btn::secondary("bg-behind", "Behind")
                            .on_press(|s: &mut AppState| s.notice = Some("bg-clicked".into())),
                    )
                    .children(super::part_menu_layers(st))
            },
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        ov_rt.frame(0.0);
        ov_rt.settle_all();
        ov_rt.frame(1.0 / 60.0);
        assert_eq!(focused_key(&ov_rt).as_deref(), Some("exo-at-cinema-card"));
        ov_rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        ov_rt.frame(2.0 / 60.0);
        assert!(ov_rt.state.pc.auto_tune_running);

        ov_rt.update(|st, _| {
            st.pc.auto_tune_running = false;
            st.pc.driver_install_overlay = Some(DriverInstallOverlayState {
                kind: "gpu".into(),
                phase: "installing".into(),
                name: Some("NVIDIA".into()),
                version: Some("566.36".into()),
                share: Some(0.45),
                size: Some(742_000_000),
                ..Default::default()
            });
        });
        ov_rt.frame(3.0 / 60.0);
        ov_rt.settle_all();
        ov_rt.frame(4.0 / 60.0);
        assert_eq!(
            focused_key(&ov_rt).as_deref(),
            Some("driver-install-overlay")
        );
        if let Some((bg, _)) = ov_rt.presented("bg-behind") {
            let bx = bg[0] + bg[2] * 0.5;
            let by = bg[1] + bg[3] * 0.5;
            ov_rt.pointer_move(bx, by);
            ov_rt.pointer_down(bx, by);
            ov_rt.pointer_up(bx, by);
            ov_rt.frame(4.5 / 60.0);
        }
        assert!(
            ov_rt.state.notice.is_none(),
            "running driver install overlay must block background clicks"
        );
        ov_rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        ov_rt.frame(4.75 / 60.0);
        assert_eq!(
            focused_key(&ov_rt).as_deref(),
            Some("driver-install-overlay"),
            "running driver install overlay must trap Tab"
        );
        ov_rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        ov_rt.frame(5.0 / 60.0);
        assert!(
            ov_rt.state.pc.driver_install_overlay.is_some(),
            "running driver install overlay must trap Escape"
        );

        ov_rt.update(|st, _| {
            st.pc.driver_install_overlay.as_mut().unwrap().phase = "done".into();
        });
        ov_rt.frame(6.0 / 60.0);
        ov_rt.settle_all();
        ov_rt.frame(7.0 / 60.0);
        assert_eq!(
            focused_key(&ov_rt).as_deref(),
            Some("driver-install-dismiss")
        );
        ov_rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        ov_rt.frame(8.0 / 60.0);
        assert!(
            ov_rt.state.pc.driver_install_overlay.is_none(),
            "completed driver install overlay must dismiss on Escape"
        );
    }

    #[test]
    fn disabled_menu_controls_ignore_clicks() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::ExoAi);
        s.pc.part_menu = Some(PcPartMenu::Graphics);
        s.pc.gpu_driver = Some(demo_driver_state());
        s.pc.gpu_driver_starting = true;
        s.pc.afmf3 = Some(Afmf3State {
            ok: true,
            offer: true,
            on: false,
            ..Default::default()
        });
        s.pc.afmf3_busy = true;
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        for key in ["gpu-driver-action", "gpu-afmf3-switch"] {
            if let Some((rect, _)) = rt.presented(key) {
                let cx = rect[0] + rect[2] * 0.5;
                let cy = rect[1] + rect[3] * 0.5;
                rt.pointer_move(cx, cy);
                rt.pointer_down(cx, cy);
                rt.pointer_up(cx, cy);
                rt.frame(2.0 / 60.0);
            }
        }
        assert!(
            !rt.state.pc.gpu_driver_consent_open,
            "disabled gpu-driver-action must not open consent dialog"
        );
        assert!(
            !rt.state.pc.afmf3.as_ref().unwrap().on,
            "disabled gpu-afmf3-switch must not toggle"
        );
    }

    #[test]
    fn gpu_driver_branch_deserializes_and_toggles() {
        let parsed: exo_rpc::DriverState = serde_json::from_value(serde_json::json!({
            "ok": true,
            "vendor": "nvidia",
            "branch": "studio",
            "installed": "572.42"
        }))
        .expect("parse DriverState with branch");
        assert_eq!(parsed.branch.as_deref(), Some("studio"));

        let mut s = AppState::with_demo_games();
        s.switch_room(Room::ExoAi);
        s.pc.part_menu = Some(PcPartMenu::Graphics);
        s.pc.gpu_driver = Some(demo_driver_state());
        assert_eq!(s.pc.gpu_driver_branch, "game");

        let mut rt = Runtime::new(
            s,
            |st: &AppState, _| {
                rune::col()
                    .w_full()
                    .h_full()
                    .children(super::part_menu_layers(st))
            },
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (rect, _) = rt
            .presented("gpu-driver-branch")
            .expect("NVIDIA driver branch chooser");
        let bx = rect[0] + rect[2] * 0.5;
        let by = rect[1] + rect[3] * 0.5;
        rt.pointer_move(bx, by);
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.pc.gpu_driver_branch, "studio");
    }

    #[test]
    fn live_part_popover_light_dismisses_on_escape_and_outside_click() {
        let mut s = AppState::default();
        s.switch_room(Room::ExoAi);
        s.pc.part_menu = Some(PcPartMenu::Cpu);
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.on_key = Some(crate::on_key);
        let mut t = 0.0;
        for _ in 0..3 {
            rt.frame(t);
            rt.settle_all();
            t += 1.0 / 60.0;
        }
        rt.frame(t);
        assert!(rt.presented("pc-facts-pop").is_some());

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(t + 1.0 / 60.0);
        rt.settle_all();
        rt.frame(t + 2.0 / 60.0);
        assert_eq!(
            rt.state.pc.part_menu, None,
            "Escape must dismiss the live part popover"
        );
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("live-tile-cpu"),
            "Escape must return focus to the tile"
        );

        rt.update(|st, _| st.pc.part_menu = Some(PcPartMenu::Cpu));
        t += 4.0 / 60.0;
        rt.frame(t);
        rt.settle_all();
        rt.frame(t + 1.0 / 60.0);
        let (pop, _) = rt.presented("pc-facts-pop").expect("live part popover");
        let (ox, oy) = (pop[0] + pop[2] + 120.0, pop[1] + pop[3] + 120.0);
        assert!(
            ox < pop[0] || ox > pop[0] + pop[2] || oy < pop[1] || oy > pop[1] + pop[3],
            "outside point must be clear of the popover"
        );
        rt.pointer_move(ox, oy);
        rt.pointer_down(ox, oy);
        rt.pointer_up(ox, oy);
        rt.frame(t + 2.0 / 60.0);
        rt.settle_all();
        rt.frame(t + 3.0 / 60.0);
        assert_eq!(
            rt.state.pc.part_menu, None,
            "a click outside must dismiss the live part popover"
        );

        rt.update(|st, _| {
            st.pc.part_menu = Some(PcPartMenu::Cpu);
            st.switch_room(Room::ExoAi);
        });
        t += 6.0 / 60.0;
        rt.frame(t);
        rt.settle_all();
        rt.frame(t + 1.0 / 60.0);
        let (nx, ny) = rt.find("nav-devices").expect("Devices nav tab");
        rt.pointer_move(nx, ny);
        rt.pointer_down(nx, ny);
        rt.pointer_up(nx, ny);
        rt.frame(t + 2.0 / 60.0);
        rt.settle_all();
        rt.frame(t + 3.0 / 60.0);
        assert_eq!(
            rt.state.pc.part_menu, None,
            "clicking a live top-bar tab must dismiss the live part popover"
        );
        assert_eq!(
            rt.state.room,
            Room::Devices,
            "clicking a live top-bar tab must still navigate"
        );

        let mut s2 = AppState::with_demo_games();
        s2.switch_room(Room::ExoAi);
        let mut rt2 = Runtime::new(s2, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt2.on_key = Some(crate::on_key);
        let mut t2 = 0.0;
        for _ in 0..3 {
            rt2.frame(t2);
            rt2.settle_all();
            t2 += 1.0 / 60.0;
        }
        rt2.frame(t2);
        rune::motion_gate::Run::tap(&mut rt2, "live-tile-cpu");
        for _ in 0..3 {
            rt2.frame(t2);
            rt2.settle_all();
            t2 += 1.0 / 60.0;
        }
        assert_eq!(rt2.state.pc.part_menu, Some(PcPartMenu::Cpu));
        rune::motion_gate::Run::tap(&mut rt2, "live-tile-cpu");
        for _ in 0..3 {
            rt2.frame(t2);
            rt2.settle_all();
            t2 += 1.0 / 60.0;
        }
        assert_eq!(
            rt2.state.pc.part_menu, None,
            "clicking the same tile again must toggle its popover closed"
        );
    }
}
