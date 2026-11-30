use crate::devices_audio::{format_local_datetime, format_thousands, port_short, port_words};
use crate::devices_stage::{
    DetailPage, detail_page, detail_section, device_row, device_switch_press, footnote, note_row,
    port_advice, port_advice_row, product_bounds, product_element, row_below, segmented,
    slider_width, status_row, value_words, viewport,
};
use crate::shell::release_slider;
use crate::state::AppState;
use exo_kit::{
    BG, Btn, COLUMN_GAP, CONTROL_GAP, CONTROL_H, DETAIL_SECTIONS_TOP, DETAIL_TOP,
    DEVICE_ACTION_GAP, DEVICE_BASELINE_PAD, DEVICE_CAPTION_GAP, DEVICE_COLUMN_MIN_W,
    DEVICE_COLUMNS, DEVICE_FALLBACK_ICON, DEVICE_GRID_LIFT, DEVICE_HEADER_BOTTOM, DEVICE_LEADING,
    DEVICE_LINE_GAP, DEVICE_LINE_H, DEVICE_NAME_GAP, DEVICE_PRODUCT_MAX_W, DEVICE_ROW_GAP,
    DEVICE_SHARE_AUDIO, DEVICE_SHARE_KEYBOARD, DEVICE_SHARE_MIC, DEVICE_SHARE_MOUSE,
    DEVICE_SHARE_PAD, DEVICE_STAGE_MAX_H, DEVICE_STAGE_MIN_H, DEVICE_STAGE_ROWS_SHARE,
    DEVICE_STAGE_SHARE, EmptyTone, FG, KEY_LED_H, KEY_LED_W, KEY_NOTE_MIN_H, KEYCAP_GAP, KEYCAP_H,
    LABEL_VALUE_GAP, ListRow, MOTION_FLIGHT, MOTION_IN, MOTION_OUT, Metric, PAGE_BOTTOM, PAGE_TOP,
    PAGE_X, PRESS_SCALE, PRIMARY_FG, RADIUS_PILL, RADIUS_SMALL, SPINNER_PAGE, SPINNER_ROW,
    Segmented, Tone, back_pill, empty_state, fg_secondary, fg_tertiary, focus_rings, hover_fill,
    icon_external, icon_gamepad, icon_headphones, icon_heart, icon_keyboard, icon_mic, icon_mouse,
    icon_refresh, page_frame, placeholder_fill, pressed_fill, progress_bar_fill, scaled,
    segment_selected, slider_range, slider_with_value, spinner, track_fill, type_body,
    type_control, type_detail, type_label, type_title, value_button,
};
use exo_rpc::keyboard_layouts::{KeyCap, KeyKind, build_keyboard_layout, find_key};
use exo_rpc::{KeyboardReadReply, PeripheralCard};
use rune::{Cursor, El, TextStyle, col, el, row, text};

fn connection_label(conn: Option<&str>) -> &'static str {
    match conn.unwrap_or("") {
        "usb" => "Wired",
        "wireless" => "Wireless",
        "bluetooth" => "Bluetooth",
        "jack" => "3.5 mm jack",
        "hdmi" => "HDMI",
        other if !other.is_empty() => "Connected",
        _ => "Wired",
    }
}

pub(crate) fn connection_line(dev: &PeripheralCard) -> String {
    let label = match dev.connection.as_deref() {
        Some("jack") => "Wired · 3.5 mm jack",
        other => connection_label(other),
    };
    match dev.port.as_ref() {
        Some(port) if port.hubs > 0 => format!("{label} · through a USB hub"),
        _ => label.to_string(),
    }
}

fn device_fallback_icon_name(kind: &str, role: Option<&str>) -> &'static str {
    match (kind, role) {
        ("mouse", _) => "mouse",
        ("keyboard", _) => "keyboard",
        ("controller", _) => "gamepad",
        (_, Some("input")) => "mic",
        _ => "headphones",
    }
}

pub(crate) fn device_fallback_icon(kind: &str, role: Option<&str>) -> El {
    let size = DEVICE_FALLBACK_ICON;
    let ink = fg_tertiary();
    match device_fallback_icon_name(kind, role) {
        "mouse" => icon_mouse(size, ink),
        "keyboard" => icon_keyboard(size, ink),
        "gamepad" => icon_gamepad(size, ink),
        "mic" => icon_mic(size, ink),
        _ => icon_headphones(size, ink),
    }
}

fn clean_device_name(dev: &PeripheralCard, s: &AppState) -> String {
    if dev.kind == "audio" && dev.role.as_deref() != Some("input") {
        let speakers = matches!(dev.model.as_deref(), Some("speakers" | "monitor"));
        if !speakers
            && let Some(ref hp) = s.pc.eq_headphone
            && !hp.name.trim().is_empty()
        {
            return hp.name.clone();
        }
    }
    if dev.kind == "controller" {
        for suffix in [
            " Wireless Controller",
            " wireless controller",
            " Controller",
            " controller",
        ] {
            if let Some(stripped) = dev.name.strip_suffix(suffix)
                && !stripped.trim().is_empty()
            {
                return stripped.trim().to_string();
            }
        }
    }
    if dev.kind == "mouse"
        && let Some(mouse) = receiver_mouse_name(&dev.name)
    {
        return mouse;
    }
    dev.name.clone()
}

fn is_receiver_word(word: &str) -> bool {
    word.eq_ignore_ascii_case("dongle") || word.eq_ignore_ascii_case("receiver")
}

fn name_key(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn known_mice() -> &'static [(String, String)] {
    use exo_hid_devices::registry::{DeviceCategory, catalog};
    static MICE: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    MICE.get_or_init(|| {
        let mut mice: Vec<(String, String)> = Vec::new();
        for entry in catalog() {
            if entry.category != DeviceCategory::Mouse {
                continue;
            }
            let vendor = entry.vendor.display_name();
            let base = entry
                .model_name
                .split(" (")
                .next()
                .unwrap_or(&entry.model_name);
            let model = base.strip_prefix(vendor).unwrap_or(base).trim();
            if model.is_empty()
                || model.split_whitespace().any(is_receiver_word)
                || mice.iter().any(|(_, m)| m == model)
            {
                continue;
            }
            mice.push((name_key(vendor), model.to_string()));
        }
        mice
    })
}

fn receiver_mouse_name(name: &str) -> Option<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    if !words.iter().any(|w| is_receiver_word(w)) {
        return None;
    }
    let wanted = name_key(
        &words
            .iter()
            .filter(|w| !is_receiver_word(w))
            .copied()
            .collect::<Vec<_>>()
            .join(" "),
    );
    if wanted.is_empty() {
        return None;
    }
    known_mice()
        .iter()
        .find(|(vendor, model)| {
            let key = name_key(model);
            wanted == key || wanted == format!("{vendor}{key}")
        })
        .map(|(_, model)| model.clone())
}

fn format_battery_pct(b: f64) -> i32 {
    if (0.0..=1.0).contains(&b) {
        (b * 100.0).round() as i32
    } else {
        b.round() as i32
    }
}

fn kind_label(dev: &PeripheralCard, s: &AppState) -> &'static str {
    match (dev.kind.as_str(), dev.role.as_deref()) {
        ("mouse", _) => "Mouse",
        ("keyboard", _) => "Keyboard",
        ("controller", _) => "Controller",
        (_, Some("input")) => "Microphone",
        _ => match dev.model.as_deref() {
            Some("speakers" | "monitor") => "Speakers",
            _ => match s.pc.eq_headphone.as_ref().map(|h| h.form.as_str()) {
                Some("in-ear") => "In-ear monitors",
                Some("over-ear") => "Headphones",
                _ => "Audio",
            },
        },
    }
}

fn device_card_status_line(dev: &PeripheralCard, s: &AppState) -> String {
    if let Some((advice, _)) = dev.port.as_ref().and_then(port_advice) {
        return advice.into();
    }
    let battery = dev
        .battery
        .map(|b| format!("Battery {}%", format_battery_pct(b)));
    let with_battery = |parts: Vec<String>| {
        battery
            .clone()
            .into_iter()
            .chain(parts)
            .collect::<Vec<_>>()
            .join(" · ")
    };
    match dev.kind.as_str() {
        "audio" => {
            if let Some(ref eq) = s.pc.audio_ui.eq
                && (eq.apo.system_eq_enabled || (eq.apo.installed && eq.apo.on_output))
            {
                if eq.comparing {
                    return "System EQ bypassed".into();
                }
                if eq.headphone.is_some() {
                    return "System EQ on · Correction active".into();
                }
                return "System EQ on".into();
            }
            let out_ep = s.pc.audio.as_ref().and_then(|a| a.output.as_ref());
            if dev.role.as_deref() != Some("input")
                && let Some(ep) = out_ep
            {
                if ep.muted == Some(true) {
                    return "Output muted".into();
                }
                if let (Some(fmt), Some(vol)) = (ep.format.as_ref(), ep.volume) {
                    return with_battery(vec![format!("{} · {vol}% volume", fmt.rate_khz())]);
                }
                if let Some(vol) = ep.volume {
                    return with_battery(vec![format!("{vol}% volume")]);
                }
            }
            if dev.role.as_deref() == Some("input") {
                "Volume and noise suppression".into()
            } else {
                "Open for EQ and volume".into()
            }
        }
        "keyboard" => {
            if let Some(kb) = s.pc.keyboard.as_ref().filter(|k| k.ok) {
                let mut parts = Vec::new();
                if let Some(a) = kb.actuation_mm {
                    parts.push(format!("{a:.1} mm actuation"));
                }
                if kb.has_rapid_trigger && kb.rapid_trigger == Some(true) {
                    parts.push("Rapid Trigger on".into());
                }
                if !parts.is_empty() {
                    return parts.join(" · ");
                }
            }
            if let Some(hz) = dev.polling_hz
                && hz > 0
            {
                return format!(
                    "{} Hz · Actuation and Rapid Trigger",
                    format_thousands(hz as usize)
                );
            }
            if let Some(ref lay) = dev.layout
                && !lay.is_empty()
            {
                return format!("{lay} · Actuation and Rapid Trigger");
            }
            "Actuation, Rapid Trigger, and profiles".into()
        }
        "mouse" => {
            let mut parts = Vec::new();
            if let Some(hz) = dev.polling_hz
                && hz > 0
            {
                parts.push(format!("{} Hz polling", format_thousands(hz as usize)));
            }
            let line = with_battery(parts);
            if !line.is_empty() {
                return line;
            }
            if let Some(short) = dev.port.as_ref().and_then(port_short) {
                return format!("{short} · DPI and polling");
            }
            "DPI, polling, and profiles".into()
        }
        "controller" => {
            let profiles =
                s.pc.controller_ui
                    .game_profiles
                    .as_ref()
                    .map_or(0, Vec::len);
            let measured =
                s.pc.controller_ui
                    .polling
                    .as_ref()
                    .map(|p| p.rate.round() as usize);
            let reported = dev.polling_hz.filter(|hz| *hz > 0).map(|hz| hz as usize);
            let mut parts = Vec::new();
            if profiles > 0 {
                let word = if profiles == 1 { "profile" } else { "profiles" };
                parts.push(format!("{profiles} {word}"));
            } else if let Some(hz) = measured.or(reported) {
                parts.push(format!("{} Hz polling", format_thousands(hz)));
            }
            let line = with_battery(parts);
            if line.is_empty() {
                "Sticks, triggers, and game profiles".into()
            } else {
                line
            }
        }
        _ => connection_label(dev.connection.as_deref()).to_string(),
    }
}

fn device_action_label(dev: &PeripheralCard) -> &'static str {
    if dev.port.as_ref().and_then(port_advice).is_some() {
        return "Show me how";
    }
    if dev.kind == "audio" {
        "Edit sound"
    } else {
        "Customize"
    }
}

fn open_device(s: &mut AppState, id: String) {
    let Some((kind, lab)) =
        s.pc.devices
            .as_ref()
            .and_then(|list| list.devices.iter().find(|d| d.id == id))
            .map(|d| (d.kind.clone(), d.lab))
    else {
        return;
    };
    match kind.as_str() {
        "mouse" => s.open_mouse_page(id),
        "controller" => {
            s.pc.selected_device_id = Some(id.clone());
            s.open_controller_page(id);
        }
        "audio" => {
            s.pc.selected_device_id = Some(id);
            s.open_audio_device_page();
        }
        _ => {
            s.pc.selected_device_id = Some(id.clone());
            if kind == "keyboard" && lab {
                s.pc.keyboard_id = Some(id);
                if s.pc.keyboard.as_ref().is_none_or(|k| !k.ok) {
                    s.reload_keyboard();
                }
            }
        }
    }
}

pub(crate) fn product_picture_url<'a>(s: &'a AppState, dev: &PeripheralCard) -> Option<&'a String> {
    if dev.kind == "audio" && dev.role.as_deref() != Some("input") {
        s.pc.device_images
            .get("audio:worn")
            .or_else(|| s.pc.device_images.get(&dev.id))
    } else {
        s.pc.device_images.get(&dev.id)
    }
}

fn product_limits(dev: &PeripheralCard, column: f32, height: f32, crowded: bool) -> (f32, f32) {
    let (across, up) = match (dev.kind.as_str(), dev.role.as_deref()) {
        ("mouse", _) => DEVICE_SHARE_MOUSE,
        ("keyboard", _) if crowded => (1.0, DEVICE_SHARE_KEYBOARD.1),
        ("keyboard", _) => DEVICE_SHARE_KEYBOARD,
        (_, Some("input")) => DEVICE_SHARE_MIC,
        ("audio", _) => DEVICE_SHARE_AUDIO,
        _ => DEVICE_SHARE_PAD,
    };
    ((column * across).min(DEVICE_PRODUCT_MAX_W), height * up)
}

fn caption(style: TextStyle) -> TextStyle {
    style.lh(style.size * DEVICE_LEADING)
}

fn info_height() -> f32 {
    let line = |style: TextStyle| style.size * DEVICE_LEADING;
    DEVICE_CAPTION_GAP
        + line(type_label())
        + DEVICE_NAME_GAP
        + line(type_title())
        + LABEL_VALUE_GAP
        + line(type_control())
        + DEVICE_LINE_GAP
        + scaled(DEVICE_LINE_H)
        + DEVICE_ACTION_GAP
        + CONTROL_H
}

fn device_column(
    s: &AppState,
    dev: &PeripheralCard,
    scale: f32,
    (width, stage_h): (f32, f32),
    crowded: bool,
) -> El {
    let name = clean_device_name(dev, s);
    let id = dev.id.clone();
    let (max_w, max_h) = product_limits(dev, width, stage_h - DEVICE_BASELINE_PAD, crowded);
    let picture = product_picture_url(s, dev).and_then(|u| s.product_picture(u, scale));
    let media = product_element(
        format!("dev-product-{}", dev.id),
        picture,
        device_fallback_icon(&dev.kind, dev.role.as_deref()),
        max_w,
        max_h,
        &[],
    )
    .matched(format!("device-media-{}", dev.id))
    .motion(MOTION_FLIGHT);
    let warned = dev.port.as_ref().and_then(port_advice).is_some();
    let action = device_action_label(dev);
    let action_id = dev.id.clone();
    col()
        .key(format!("dev-card-{}", dev.id))
        .role("group")
        .label(format!("{}, {name}", kind_label(dev, s)))
        .w(width)
        .hit()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut AppState| open_device(s, id.clone()))
        .child(
            col()
                .key(format!("dev-stage-{}", dev.id))
                .w_full()
                .h(stage_h)
                .pb(DEVICE_BASELINE_PAD)
                .justify_end()
                .items_center()
                .child(media),
        )
        .child(
            text(kind_label(dev, s))
                .font(caption(type_label()))
                .color(fg_tertiary())
                .mt(DEVICE_CAPTION_GAP),
        )
        .child(
            text(name.clone())
                .key(format!("dev-name-{}", dev.id))
                .font(caption(type_title()))
                .color(FG)
                .w_full()
                .mt(DEVICE_NAME_GAP)
                .truncate(),
        )
        .child(
            el().w_full()
                .mt(LABEL_VALUE_GAP)
                .child(status_row(device_tone(dev), connection_line(dev))),
        )
        .child(
            el().key(format!("dev-line-{}", dev.id))
                .w_full()
                .h(scaled(DEVICE_LINE_H))
                .mt(DEVICE_LINE_GAP)
                .child(
                    text(device_card_status_line(dev, s))
                        .font(caption(type_detail()))
                        .color(if warned {
                            Tone::Warn.color()
                        } else {
                            fg_tertiary()
                        })
                        .w_full()
                        .truncate(),
                ),
        )
        .child(
            row().w_full().mt(DEVICE_ACTION_GAP).child(
                Btn::quiet(format!("dev-action-{}", dev.id), action)
                    .aria_label(format!("{action}, {name}"))
                    .on_press(move |s: &mut AppState| open_device(s, action_id.clone())),
            ),
        )
}

fn render_key_section(
    rows: &[Vec<KeyCap>],
    grow: f32,
    rt_on: bool,
    selected_key: Option<&str>,
) -> El {
    let key_h = scaled(KEYCAP_H);
    let lbl_font = type_label();
    let mut section = col().grow(grow).min_w(0.0).gap(KEYCAP_GAP);
    for r in rows {
        let mut krow = row().w_full().gap(KEYCAP_GAP);
        for cap in r {
            if cap.kind == KeyKind::Gap {
                krow = krow.child(el().grow(cap.u).min_w(0.0).h(key_h));
                continue;
            }
            let is_selected = selected_key == Some(cap.id.as_str());
            let key_id = cap.id.clone();
            let fill = if is_selected {
                FG
            } else if cap.kind == KeyKind::Wasd && rt_on {
                segment_selected()
            } else {
                placeholder_fill()
            };
            let mut cell = row()
                .key(format!("kb-key-{}", cap.id))
                .role("button")
                .label(cap.label.clone())
                .checked(is_selected)
                .focusable(true)
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .grow(cap.u)
                .min_w(0.0)
                .h(key_h)
                .radius(RADIUS_SMALL)
                .center_y()
                .fill(fill)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .on_press(move |s: &mut AppState| s.toggle_keyboard_key(key_id.clone()));
            if cap.kind == KeyKind::LedBar {
                cell = cell.px(CONTROL_GAP).justify_between();
                for idx in 0..10 {
                    let ink = match (is_selected, rt_on || idx < 6) {
                        (true, _) => PRIMARY_FG,
                        (false, true) => FG,
                        (false, false) => track_fill(),
                    };
                    cell = cell.child(
                        el().size(KEY_LED_W, KEY_LED_H)
                            .radius(RADIUS_PILL)
                            .fill(ink),
                    );
                }
            } else {
                let is_mod = matches!(cap.kind, KeyKind::Mod | KeyKind::Space);
                let ink = if is_selected {
                    PRIMARY_FG
                } else if is_mod {
                    fg_secondary()
                } else {
                    FG
                };
                cell = cell
                    .justify_center()
                    .child(text(cap.label.clone()).font(lbl_font).color(ink).truncate());
            }
            krow = krow.child(focus_rings(cell, RADIUS_SMALL));
        }
        section = section.child(krow);
    }
    section
}

fn format_backup_time(iso: &str) -> String {
    format_local_datetime(iso)
}

fn wooting_key_map(s: &AppState, dev: &PeripheralCard, kb: &KeyboardReadReply) -> El {
    let spec = build_keyboard_layout(
        kb.form_factor.as_deref(),
        kb.layout_code.as_deref(),
        kb.model.as_deref().or(dev.model.as_deref()),
        kb.layout.as_deref().or(dev.layout.as_deref()),
    );
    let rt_on = kb.has_rapid_trigger && kb.rapid_trigger.unwrap_or(false);
    let selected_id = s.pc.keyboard_selected_key.as_deref();

    let mut sections = row()
        .w_full()
        .gap(LABEL_VALUE_GAP)
        .items_end()
        .child(render_key_section(
            &spec.main_rows,
            15.0,
            rt_on,
            selected_id,
        ));
    if !spec.nav_rows.is_empty() {
        sections = sections.child(render_key_section(&spec.nav_rows, 3.0, rt_on, selected_id));
    }
    if !spec.num_rows.is_empty() {
        sections = sections.child(render_key_section(&spec.num_rows, 4.0, rt_on, selected_id));
    }

    let active_prof = kb
        .profiles
        .iter()
        .find(|p| p.index == kb.active_profile)
        .map(|p| p.name.clone());
    let min_act = kb.min_actuation_mm.unwrap_or(0.1);
    let max_act = kb.max_actuation_mm.unwrap_or(4.0);
    let mut facts = Vec::new();
    if let Some(ref name) = active_prof {
        facts.push(name.clone());
    }
    if let Some(a) = kb.actuation_mm {
        facts.push(format!("Actuation {a:.1} mm"));
    }
    if kb.has_rapid_trigger
        && let Some(rt) = kb.rapid_trigger
    {
        facts.push(if rt {
            match kb.rapid_trigger_mm {
                Some(mm) => format!("Rapid Trigger {mm:.2} mm"),
                None => "Rapid Trigger On".into(),
            }
        } else {
            "Rapid Trigger Off".into()
        });
    }
    if let Some(tach) = kb.tachyon {
        facts.push(if tach {
            format!(
                "Tachyon · {} Hz",
                format_thousands(kb.max_scan_hz.unwrap_or(1000).max(0) as usize)
            )
        } else {
            "Tachyon Off".into()
        });
    }
    if kb.has_rgb
        && let Some(rgb) = kb.rgb_brightness
    {
        facts.push(format!("Brightness {rgb}%"));
    }

    let travel_bar = kb.actuation_mm.map(|a| {
        let ratio = if max_act > min_act {
            ((a - min_act) / (max_act - min_act)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        row()
            .w_full()
            .gap(LABEL_VALUE_GAP)
            .center_y()
            .child(
                el().grow(1.0)
                    .min_w(0.0)
                    .child(progress_bar_fill(ratio).label("Actuation travel")),
            )
            .child(
                text(format!("{min_act:.1}–{max_act:.1} mm"))
                    .font(type_label())
                    .color(fg_tertiary()),
            )
    });

    let selected_cap = selected_id.and_then(|id| find_key(&spec, id));
    let note_copy = match selected_cap {
        None => "Click any key to inspect its settings. The actuation setting applies to every key; open Wootility for per-key rapid trigger, key mappings, and lighting.".to_string(),
        Some(cap) if cap.kind == KeyKind::LedBar => format!(
            "{}. Brightness follows the active profile lighting setting; configure reactive effects in Wootility.",
            cap.note.as_deref().unwrap_or(&cap.label)
        ),
        Some(cap) => {
            let mm_text = kb
                .actuation_mm
                .map(|a| format!("{a:.1} mm"))
                .unwrap_or_else(|| "default".into());
            let rt_text = if rt_on {
                match kb.rapid_trigger_mm {
                    Some(rtm) => format!(" · Rapid Trigger {rtm:.2} mm"),
                    None => " · Rapid Trigger On".into(),
                }
            } else {
                String::new()
            };
            let prefix = cap.note.as_deref().unwrap_or(&cap.label);
            let prof = active_prof.as_deref().unwrap_or("the active profile");
            format!(
                "{prefix} uses {prof} for every key ({mm_text}{rt_text}). Open Wootility for per-key rapid trigger and key mappings."
            )
        }
    };

    let mut note_el = col()
        .w_full()
        .min_w(0.0)
        .min_h(scaled(KEY_NOTE_MIN_H))
        .child(
            text(note_copy)
                .font(type_detail())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    if selected_cap.is_some() {
        note_el = note_el.key("kb-key-inspect");
    }

    detail_section(
        "Keyboard map",
        None,
        vec![row_below(
            col()
                .w_full()
                .gap(LABEL_VALUE_GAP)
                .child(sections)
                .children(travel_bar)
                .child(
                    text(facts.join(" · "))
                        .font(type_detail())
                        .color(fg_tertiary())
                        .w_full()
                        .wrap(),
                )
                .child(note_el),
        )],
    )
    .key("kb-matrix")
}

fn wooting_sections(s: &AppState, dev: &PeripheralCard, kb: &KeyboardReadReply) -> Vec<El> {
    let min_act = kb.min_actuation_mm.unwrap_or(0.1);
    let max_act = kb.max_actuation_mm.unwrap_or(4.0);
    let act = kb.actuation_mm.unwrap_or(min_act).clamp(min_act, max_act);
    let rt_on = kb.has_rapid_trigger && kb.rapid_trigger.unwrap_or(false);
    let rt_mm = kb.rapid_trigger_mm.unwrap_or(0.15).clamp(0.10, 2.35);
    let rgb = kb.rgb_brightness.unwrap_or(100).clamp(0, 100);
    let can_write = kb.can_write;
    let track_w = slider_width(s);
    let mut out = Vec::new();

    let mut alerts = Vec::new();
    if s.pc.keyboard_error.is_some() {
        alerts.push(
            ListRow::new("Keyboard change didn’t apply")
                .key("kb-write-error")
                .error(Some(
                    "Close Wootility if it’s open, then re-read the keyboard.",
                ))
                .control(
                    Btn::quiet("kb-reread", "Re-read")
                        .on_press(|s: &mut AppState| s.reload_keyboard()),
                )
                .build(),
        );
    }
    if !can_write {
        alerts.push(
            note_row(
                kb.message
                    .clone()
                    .unwrap_or_else(|| "Read-only mode — close Wootility to edit.".into()),
            )
            .key("kb-readonly-banner"),
        );
    }
    if !alerts.is_empty() {
        out.push(col().w_full().children(alerts));
    }

    if !kb.profiles.is_empty() {
        let active = kb.active_profile;
        let mut control = Segmented::new(
            "kb-prof",
            "Keyboard profile",
            active.to_string(),
            move |s: &mut AppState, value: &str, _| {
                if let Ok(idx) = value.parse()
                    && idx != active
                {
                    s.switch_keyboard_profile(idx);
                }
            },
        );
        for p in &kb.profiles {
            control = control.option_named(
                p.index.to_string(),
                p.name.clone(),
                format!("{}, profile {}", p.name, p.index + 1),
            );
        }
        let current = kb
            .profiles
            .iter()
            .find(|p| p.index == active)
            .map(|p| format!("{} is active", p.name));
        out.push(detail_section(
            "Profiles",
            current,
            vec![
                ListRow::new("Profiles saved on the keyboard")
                    .detail(Some("Switch the profile saved on the keyboard"))
                    .build_stacked(control.build()),
            ],
        ));
    }

    if kb.actuation_mm.is_some() {
        let act_ratio = if max_act > min_act {
            ((act - min_act) / (max_act - min_act)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let act_slider = release_slider(
            s,
            "kb-act-slider",
            "Actuation point",
            track_w,
            act_ratio,
            !can_write,
            move |s: &mut AppState, r| {
                let r = f64::from(r);
                let stepped = ((min_act + r * (max_act - min_act)) * 10.0).round() / 10.0;
                s.update_keyboard_settings(
                    Some(stepped.clamp(min_act, max_act)),
                    None,
                    None,
                    None,
                    None,
                );
            },
        );
        let act_slider = slider_range(
            act_slider,
            act,
            min_act,
            max_act,
            0.1,
            can_write,
            move |s: &mut AppState, v| {
                let stepped = ((v * 10.0).round() / 10.0).clamp(min_act, max_act);
                s.update_keyboard_settings(Some(stepped), None, None, None, None);
            },
        );
        let act_readout = value_button(
            "kb-act-up",
            format!("{act:.1} mm, increase actuation point"),
            format!("{act:.1}"),
            Some("mm"),
            !can_write,
            move |s: &mut AppState| {
                s.update_keyboard_settings(Some((act + 0.1).min(max_act)), None, None, None, None);
            },
        );

        let presets: &'static [(f64, &'static str)] = if min_act >= 1.0 {
            &[
                (1.5, "1.5 mm"),
                (2.0, "2.0 mm"),
                (2.8, "2.8 mm"),
                (3.6, "3.6 mm"),
            ]
        } else {
            &[
                (0.1, "0.1 mm"),
                (0.4, "0.4 mm"),
                (1.2, "1.2 mm"),
                (2.0, "2.0 mm"),
            ]
        };
        let selected = presets
            .iter()
            .find(|(v, _)| (act - v).abs() < 0.05)
            .map_or("", |(_, l)| *l);
        let preset_row = segmented(
            "kb-act-p",
            "Actuation presets",
            selected,
            presets
                .iter()
                .map(|(_, l)| ((*l).to_string(), (*l).to_string()))
                .collect(),
            !can_write,
            move |s, picked| {
                if let Some((v, _)) = presets.iter().find(|(_, l)| *l == picked) {
                    s.update_keyboard_settings(Some(*v), None, None, None, None);
                }
            },
        );

        out.push(detail_section(
            "Actuation",
            None,
            vec![
                device_row(
                    "Actuation point",
                    Some(format!("{min_act:.1} to {max_act:.1} mm, in steps of 0.1")),
                    None,
                    Some(slider_with_value(act_slider, act_readout)),
                ),
                device_row(
                    "Presets",
                    Some("Instant global travel presets".into()),
                    None,
                    Some(preset_row),
                ),
            ],
        ));
    }

    if kb.has_rapid_trigger && kb.rapid_trigger.is_some() {
        let mut rt_rows = vec![device_row(
            "Reset a key the instant it lifts",
            None,
            None,
            Some(device_switch_press(
                "kb-rt-toggle",
                "Rapid Trigger",
                rt_on,
                !can_write,
                move |s: &mut AppState| {
                    s.update_keyboard_settings(None, Some(!rt_on), None, None, None);
                },
            )),
        )];
        if rt_on && kb.rapid_trigger_mm.is_some() {
            let rt_ratio = ((rt_mm - 0.10) / (2.35 - 0.10)).clamp(0.0, 1.0) as f32;
            let rt_slider = release_slider(
                s,
                "kb-rt-slider",
                "Sensitivity",
                track_w,
                rt_ratio,
                !can_write,
                |s: &mut AppState, r| {
                    let r = f64::from(r);
                    let stepped = ((0.10 + r * (2.35 - 0.10)) * 20.0).round() / 20.0;
                    s.update_keyboard_settings(
                        None,
                        None,
                        Some(stepped.clamp(0.10, 2.35)),
                        None,
                        None,
                    );
                },
            );
            let rt_slider = slider_range(
                rt_slider,
                rt_mm,
                0.10,
                2.35,
                0.05,
                can_write,
                |s: &mut AppState, v| {
                    let stepped = ((v * 20.0).round() / 20.0).clamp(0.10, 2.35);
                    s.update_keyboard_settings(None, None, Some(stepped), None, None);
                },
            );
            let rt_readout = value_button(
                "kb-rt-up",
                format!("{rt_mm:.2} mm, increase Rapid Trigger sensitivity"),
                format!("{rt_mm:.2}"),
                Some("mm"),
                !can_write,
                move |s: &mut AppState| {
                    s.update_keyboard_settings(
                        None,
                        None,
                        Some((rt_mm + 0.05).min(2.35)),
                        None,
                        None,
                    );
                },
            );
            rt_rows.push(device_row(
                "Sensitivity",
                Some("How far a key moves before it resets".into()),
                None,
                Some(slider_with_value(rt_slider, rt_readout)),
            ));
        }
        out.push(detail_section("Rapid Trigger", None, rt_rows));
    }

    if kb.has_rgb && kb.rgb_brightness.is_some() {
        let rgb_slider = release_slider(
            s,
            "kb-rgb-slider",
            "RGB brightness",
            track_w,
            rgb as f32 / 100.0,
            !can_write,
            |s: &mut AppState, r| {
                let stepped = ((r * 20.0).round() as i32 * 5).clamp(0, 100);
                s.update_keyboard_settings(None, None, None, None, Some(stepped));
            },
        );
        let rgb_slider = slider_range(
            rgb_slider,
            f64::from(rgb),
            0.0,
            100.0,
            5.0,
            can_write,
            |s: &mut AppState, v| {
                let stepped = ((v / 5.0).round() as i32 * 5).clamp(0, 100);
                s.update_keyboard_settings(None, None, None, None, Some(stepped));
            },
        );
        let rgb_down = Btn::quiet("kb-rgb-down", "−5")
            .aria_label("−5, decrease RGB brightness")
            .disabled(!can_write)
            .on_press(move |s: &mut AppState| {
                s.update_keyboard_settings(None, None, None, None, Some((rgb - 5).max(0)));
            });
        let rgb_up = value_button(
            "kb-rgb-up",
            format!("{rgb}%, increase RGB brightness"),
            rgb.to_string(),
            Some("%"),
            !can_write,
            move |s: &mut AppState| {
                s.update_keyboard_settings(None, None, None, None, Some((rgb + 5).min(100)));
            },
        );
        out.push(detail_section(
            "Lighting",
            None,
            vec![device_row(
                "RGB brightness",
                None,
                None,
                Some(
                    row()
                        .gap(CONTROL_GAP)
                        .center_y()
                        .child(rgb_down)
                        .child(slider_with_value(rgb_slider, rgb_up)),
                ),
            )],
        ));
    }

    out.push(wooting_key_map(s, dev, kb));

    let mut perf_rows = Vec::new();
    if let Some(tach) = kb.tachyon {
        let tach_detail = if kb.max_scan_hz.unwrap_or(1000) >= 8000 {
            "Enables 8,000 Hz ultra-low latency scanning"
        } else {
            "Prioritizes minimum key scan latency over RGB animations"
        };
        perf_rows.push(device_row(
            "Tachyon mode",
            Some(tach_detail.into()),
            None,
            Some(device_switch_press(
                "kb-tach-toggle",
                "Tachyon mode",
                tach,
                !can_write,
                move |s: &mut AppState| {
                    s.update_keyboard_settings(None, None, None, Some(!tach), None);
                },
            )),
        ));
    }
    if let Some(ref port) = dev.port {
        let badge = port_short(port).unwrap_or_else(|| "USB".into());
        perf_rows.push(device_row(
            "USB port",
            Some(port_words(port)),
            None,
            Some(value_words(badge, Tone::Neutral)),
        ));
    }
    let woot_detail = if kb.background_service_running {
        "Wooting software is running · Open for per-key rapid trigger, key mapping, and lighting"
    } else {
        "Open for per-key rapid trigger, key mapping, and lighting"
    };
    perf_rows.push(device_row(
        "Wootility",
        Some(woot_detail.into()),
        None,
        Some(
            Btn::quiet(
                "kb-open-wootility",
                if kb.wootility_installed {
                    "Open Wootility"
                } else {
                    "Wootility Web"
                },
            )
            .icon(icon_external(16.0, FG))
            .on_press(|s: &mut AppState| s.open_keyboard_app()),
        ),
    ));
    out.push(detail_section("Performance", None, perf_rows));

    let mut backup_rows = vec![device_row(
        "Save snapshot",
        Some("Saves all keyboard profiles on this PC".into()),
        None,
        Some(
            Btn::primary("kb-backup", "Save backup")
                .disabled(!can_write)
                .on_press(|s: &mut AppState| s.backup_keyboard_profiles()),
        ),
    )];
    if s.pc.keyboard_backups.is_empty() {
        backup_rows.push(note_row(
            "No backups saved yet. A safety backup is created automatically before Exo writes settings.",
        ));
    } else {
        for (idx, bk) in s.pc.keyboard_backups.iter().take(6).enumerate() {
            let fname = bk.file_name.clone();
            let prof_word = if bk.profile_count == 1 {
                "profile"
            } else {
                "profiles"
            };
            let key = if idx == 0 {
                "kb-restore-latest".to_string()
            } else {
                format!("kb-restore-{idx}")
            };
            backup_rows.push(
                ListRow::new(format_backup_time(&bk.created_utc))
                    .key(format!("kb-bk-row-{idx}"))
                    .detail(Some(format!(
                        "{} · {} {prof_word}",
                        bk.model, bk.profile_count
                    )))
                    .control(Btn::quiet(key, "Restore").disabled(!can_write).on_press(
                        move |s: &mut AppState| {
                            s.restore_keyboard_backup(fname.clone());
                        },
                    ))
                    .build(),
            );
        }
    }
    out.push(detail_section("Backups", None, backup_rows));
    out
}

fn wooting_metrics(kb: &KeyboardReadReply) -> Vec<Metric> {
    let mut metrics = Vec::new();
    if let Some(a) = kb.actuation_mm {
        metrics.push(
            Metric::new("Actuation", format!("{a:.1}"))
                .unit("mm")
                .detail("Every key"),
        );
    }
    if kb.has_rapid_trigger
        && let Some(rt) = kb.rapid_trigger
    {
        let metric = match (rt, kb.rapid_trigger_mm) {
            (true, Some(mm)) => Metric::new("Rapid Trigger", format!("{mm:.2}"))
                .unit("mm")
                .detail("On"),
            (true, None) => Metric::new("Rapid Trigger", "On"),
            (false, _) => Metric::new("Rapid Trigger", "Off"),
        };
        metrics.push(metric);
    }
    if let Some(hz) = kb.max_scan_hz
        && hz > 0
    {
        let mut metric = Metric::new("Scan rate", format_thousands(hz as usize)).unit("Hz");
        if let Some(tach) = kb.tachyon {
            metric = metric.detail(if tach { "Tachyon on" } else { "Tachyon off" });
        }
        metrics.push(metric);
    }
    metrics
}

fn wooting_keyboard_page(
    s: &AppState,
    dev: &PeripheralCard,
    display_name: String,
    scale: f32,
) -> El {
    let kb_opt = s.pc.keyboard.as_ref().filter(|k| k.ok);
    let mut meta = vec![connection_line(dev)];
    if let Some(kb) = kb_opt {
        if let Some(fw) = kb.firmware.as_ref().filter(|f| !f.is_empty()) {
            meta.push(format!("Firmware {fw}"));
        }
        if let Some(layout) = kb.layout.as_ref().filter(|l| !l.is_empty()) {
            meta.push(layout.clone());
        }
    }

    let mut sections: Vec<El> = port_advice_row(dev.port.as_ref()).into_iter().collect();
    sections.extend(match kb_opt {
        Some(kb) => wooting_sections(s, dev, kb),
        None if s.pc.keyboard.is_some() || s.pc.keyboard_error.is_some() => vec![
            detail_section(
                "Keyboard",
                None,
                vec![device_row(
                    "Couldn’t read keyboard",
                    None,
                    Some("Check that your Wooting keyboard is connected, then try again.".into()),
                    Some(
                        Btn::quiet("kb-retry", "Try again")
                            .on_press(|s: &mut AppState| s.reload_keyboard()),
                    ),
                )],
            )
            .key("kb-error-card"),
        ],
        None => vec![detail_section(
            "Keyboard",
            None,
            vec![
                ListRow::new("Reading keyboard…")
                    .control(spinner("kb-reading", SPINNER_ROW, FG))
                    .build(),
            ],
        )],
    });

    let metrics = kb_opt.map(wooting_metrics).unwrap_or_default();
    let name = kb_opt.and_then(|k| k.model.clone()).unwrap_or(display_name);
    let product = hero_product(s, dev, &name, !metrics.is_empty(), scale);

    detail_page(
        s,
        DetailPage {
            key: "room-devices-detail",
            name,
            tone: device_tone(dev),
            meta: meta.join(" · "),
            metrics,
            product,
            sections,
            footnote: Some(footnote(
                "Connected directly to the Wooting keyboard",
                icon_heart(16.0, fg_tertiary()),
            )),
            pending: None,
            layers: Vec::new(),
        },
        |s| s.pc.selected_device_id = None,
    )
}

fn hero_product(
    s: &AppState,
    dev: &PeripheralCard,
    name: &str,
    has_metrics: bool,
    scale: f32,
) -> El {
    let (max_w, max_h) = product_bounds(s, name, has_metrics);
    product_element(
        "dev-hero".into(),
        product_picture_url(s, dev).and_then(|u| s.product_picture(u, scale)),
        device_fallback_icon(&dev.kind, dev.role.as_deref()),
        max_w,
        max_h,
        &[],
    )
    .matched(format!("device-media-{}", dev.id))
    .motion(MOTION_FLIGHT)
}

pub(crate) fn device_tone(dev: &PeripheralCard) -> Tone {
    if dev.port.as_ref().and_then(port_advice).is_some() {
        Tone::Warn
    } else {
        Tone::Good
    }
}

fn generic_device_page(s: &AppState, dev: &PeripheralCard, display_name: String, scale: f32) -> El {
    let mut metrics = Vec::new();
    if let Some(b) = dev.battery {
        metrics.push(Metric::new("Battery", format_battery_pct(b).to_string()).unit("%"));
    }
    if let Some(hz) = dev.polling_hz {
        metrics.push(Metric::new("Polling", format_thousands(hz.max(0) as usize)).unit("Hz"));
    }

    let mut detail_rows = vec![device_row(
        "Connection",
        None,
        None,
        Some(value_words(
            connection_label(dev.connection.as_deref()),
            Tone::Neutral,
        )),
    )];
    if let Some(b) = dev.battery {
        let pct = format_battery_pct(b);
        detail_rows.push(device_row(
            "Battery",
            None,
            None,
            Some(value_words(
                format!("{pct}%"),
                if pct <= 20 { Tone::Warn } else { Tone::Good },
            )),
        ));
    }
    if let Some(hz) = dev.polling_hz {
        detail_rows.push(device_row(
            "Polling rate",
            None,
            None,
            Some(value_words(format!("{hz} Hz"), Tone::Neutral)),
        ));
    }
    if let Some(ref port) = dev.port {
        let good_port = port.r#where.as_deref() == Some("cpu") && port.hubs == 0;
        detail_rows.push(device_row(
            "USB port",
            None,
            None,
            Some(value_words(
                port_words(port),
                if good_port { Tone::Good } else { Tone::Neutral },
            )),
        ));
    }

    let product = hero_product(s, dev, &display_name, !metrics.is_empty(), scale);
    let mut sections = Vec::new();
    sections.extend(port_advice_row(dev.port.as_ref()));
    sections.push(detail_section("Details", None, detail_rows));

    detail_page(
        s,
        DetailPage {
            key: "room-devices-detail",
            name: display_name,
            tone: device_tone(dev),
            meta: connection_line(dev),
            metrics,
            product,
            sections,
            footnote: None,
            pending: None,
            layers: Vec::new(),
        },
        |s: &mut AppState| s.pc.selected_device_id = None,
    )
}

fn mouse_panel_room(s: &AppState) -> El {
    let mut slot = el()
        .key("mouse-panel-slot")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(BG)
        .center()
        .on_layout(|s: &mut AppState, rect| s.update_mouse_panel_layout(rect));

    if s.pc.mouse_panel_error.is_some() {
        slot = slot.child(empty_state(
            "Couldn’t reach your mouse",
            Some("Check the connection and try again."),
            None,
            EmptyTone::Error,
            vec![
                Btn::quiet("mouse-panel-retry", "Try again")
                    .on_press(|s: &mut AppState| s.retry_mouse_panel()),
            ],
        ));
    } else if s.pc.mouse_panel_loading {
        slot = slot.child(
            row()
                .gap(CONTROL_GAP)
                .center_y()
                .child(spinner("mouse-panel-busy", SPINNER_ROW, FG))
                .child(
                    text("Looking for your mouse…")
                        .font(type_body())
                        .color(fg_secondary()),
                ),
        );
    }

    col()
        .key("room-devices-mouse")
        .label("Mouse")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(BG)
        .pt(DETAIL_TOP)
        .px(PAGE_X)
        .pb(PAGE_BOTTOM)
        .gap(DETAIL_SECTIONS_TOP)
        .child(back_pill("dev-back", "Devices", |s: &mut AppState| {
            s.close_mouse_panel()
        }))
        .child(slot)
}

fn listed_devices<'a>(s: &AppState, devices: &'a [PeripheralCard]) -> Vec<&'a PeripheralCard> {
    let mut visible: Vec<&PeripheralCard> = Vec::new();
    for kind in ["mouse", "keyboard", "audio", "controller"] {
        let mut added_audio = false;
        for dev in devices {
            if dev.kind != kind {
                continue;
            }
            if (kind == "keyboard" || kind == "controller") && !dev.lab {
                continue;
            }
            if kind == "audio" {
                if added_audio || dev.role.as_deref() == Some("input") {
                    continue;
                }
                added_audio = true;
            }
            visible.push(dev);
        }
        if kind == "audio"
            && !added_audio
            && let Some(mic) = devices
                .iter()
                .find(|d| d.kind == "audio" && d.role.as_deref() == Some("input"))
        {
            visible.push(mic);
        }
    }

    let mut ordered: Vec<&PeripheralCard> = Vec::with_capacity(visible.len());
    for id in &s.pc.device_card_order {
        if let Some(dev) = visible.iter().copied().find(|d| d.id == *id)
            && !ordered.iter().any(|d| d.id == dev.id)
        {
            ordered.push(dev);
        }
    }
    for dev in visible {
        if !ordered.iter().any(|d| d.id == dev.id) {
            ordered.push(dev);
        }
    }
    ordered
}

pub(crate) fn grid_columns(window_w: f32) -> (usize, f32) {
    let usable = (window_w - 2.0 * PAGE_X).max(DEVICE_COLUMN_MIN_W);
    let cols = (((usable + COLUMN_GAP) / (DEVICE_COLUMN_MIN_W + COLUMN_GAP)).floor() as usize)
        .clamp(1, DEVICE_COLUMNS);
    let width = (usable - (cols - 1) as f32 * COLUMN_GAP) / cols as f32;
    (cols, width.floor())
}

fn devices_home(s: &AppState, devices: &[PeripheralCard], scale: f32) -> El {
    let ordered = listed_devices(s, devices);
    let (window_w, window_h) = viewport(s);
    let (cols, width) = grid_columns(window_w);
    let one_row = ordered.len() <= cols;
    let share = if one_row {
        DEVICE_STAGE_SHARE
    } else {
        DEVICE_STAGE_ROWS_SHARE
    };
    let stage_h = (window_h * share)
        .clamp(DEVICE_STAGE_MIN_H, DEVICE_STAGE_MAX_H)
        .round();

    let mut body = Vec::new();
    if s.pc.devices_error.is_some() && !s.pc.devices_loading && !devices.is_empty() {
        body.push(
            ListRow::new("Couldn’t refresh devices")
                .key("devices-error-banner")
                .detail(Some("Showing the last devices Exo found."))
                .error(Some("Check your connections and try again."))
                .control(
                    Btn::quiet("devices-retry", "Try again")
                        .on_press(|s: &mut AppState| s.load_pc_devices()),
                )
                .build(),
        );
    }

    if ordered.is_empty() {
        let empty_body = if s.pc.devices_loading {
            empty_state(
                "Scanning connected devices…",
                Some("Looking for connected mice, keyboards, audio gear, and controllers."),
                None,
                EmptyTone::Neutral,
                vec![spinner("devices-scan-busy", SPINNER_PAGE, FG)],
            )
            .key("devices-scanning")
        } else if s.pc.devices_error.is_some() {
            empty_state(
                "Couldn’t load devices",
                Some("Exo couldn’t read your connected devices. Try again."),
                None,
                EmptyTone::Error,
                vec![
                    Btn::quiet("devices-retry", "Try again")
                        .on_press(|s: &mut AppState| s.load_pc_devices()),
                ],
            )
        } else {
            empty_state(
                "No devices found yet",
                Some("Connect a mouse, keyboard, headset, or controller and scan again."),
                None,
                EmptyTone::Neutral,
                vec![
                    Btn::quiet("devices-retry", "Scan again")
                        .on_press(|s: &mut AppState| s.load_pc_devices()),
                ],
            )
        };
        body.push(
            col()
                .key("devices-empty")
                .w_full()
                .h((window_h - DEVICE_HEADER_BOTTOM - PAGE_BOTTOM).max(DEVICE_STAGE_MIN_H))
                .center()
                .child(empty_body),
        );
    } else {
        let mut grid = col().key("dev-grid").w_full().gap(DEVICE_ROW_GAP);
        for (row_idx, chunk) in ordered.chunks(cols).enumerate() {
            let mut line = row()
                .key(format!("dev-grid-row-{row_idx}"))
                .w_full()
                .gap(COLUMN_GAP)
                .items_start();
            for (at, dev) in chunk.iter().enumerate() {
                let crowded = [at.checked_sub(1), Some(at + 1)]
                    .into_iter()
                    .flatten()
                    .filter_map(|n| chunk.get(n))
                    .any(|other| other.kind == "keyboard");
                line = line.child(device_column(s, dev, scale, (width, stage_h), crowded));
            }
            grid = grid.child(line);
        }
        let middle = (window_h - PAGE_BOTTOM - DEVICE_GRID_LIFT + PAGE_TOP + CONTROL_H) * 0.5;
        let lead = if one_row && body.is_empty() {
            (middle - (stage_h + info_height()) * 0.5 - DEVICE_HEADER_BOTTOM).max(0.0)
        } else {
            0.0
        };
        body.push(el().w_full().pt(lead.round()).child(grid));
    }

    let mut frame = page_frame("Devices").key("room-devices").gap(0.0);
    if !ordered.is_empty() {
        let count = ordered.len();
        frame = frame.action(
            text(format!("{count} connected"))
                .key("devices-count")
                .font(type_control())
                .color(fg_tertiary())
                .mr(CONTROL_GAP),
        );
    }
    frame
        .action(
            Btn::quiet("dev-rescan", "Rescan")
                .aria_label("Rescan devices")
                .icon(icon_refresh(16.0, FG))
                .busy(s.pc.devices_loading)
                .on_press(|s: &mut AppState| s.load_pc_devices()),
        )
        .children(body)
        .build()
}

pub(crate) fn devices_room(s: &AppState, scale: f32) -> El {
    if s.pc.mouse_panel_open {
        return mouse_panel_room(s);
    }

    let devices =
        s.pc.devices
            .as_ref()
            .map(|d| d.devices.as_slice())
            .unwrap_or(&[]);

    if let Some(sel_id) = s.pc.selected_device_id.as_deref()
        && let Some(dev) = devices.iter().find(|d| d.id == sel_id)
    {
        let display_name = clean_device_name(dev, s);

        if dev.kind == "mouse" {
            return crate::devices_mouse::mouse_page(s, dev, display_name, scale);
        }

        if dev.kind == "audio" {
            let output = devices
                .iter()
                .find(|d| d.kind == "audio" && d.role.as_deref() == Some("output"))
                .or_else(|| {
                    devices
                        .iter()
                        .find(|d| d.kind == "audio" && d.role.as_deref() != Some("input"))
                });
            let mic = devices
                .iter()
                .find(|d| d.kind == "audio" && d.role.as_deref() == Some("input"));
            return crate::devices_audio::audio_page(s, output, mic, display_name, scale);
        }

        if dev.kind == "controller" && dev.lab {
            return crate::devices_controller::controller_page(s, dev, display_name, scale);
        }

        if dev.kind == "keyboard" && dev.lab {
            return wooting_keyboard_page(s, dev, display_name, scale);
        }

        return generic_device_page(s, dev, display_name, scale);
    }

    devices_home(s, devices, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wireless_receiver_shows_the_mouse_it_belongs_to() {
        let s = AppState::default();
        let card = |name: &str| PeripheralCard {
            id: "hid:mouse".into(),
            kind: "mouse".into(),
            name: name.into(),
            maker: Some("Finalmouse".into()),
            connection: Some("wireless".into()),
            ..Default::default()
        };
        assert_eq!(
            clean_device_name(&card("StarlightX Dongle"), &s),
            "Starlight X"
        );
        assert_eq!(
            clean_device_name(&card("Finalmouse ULX Receiver"), &s),
            "ULX"
        );
        assert_eq!(
            clean_device_name(&card("Mystery Dongle"), &s),
            "Mystery Dongle"
        );
        assert_eq!(clean_device_name(&card("Starlight X"), &s), "Starlight X");
    }

    #[test]
    fn microphone_uses_mic_fallback_icon() {
        assert_eq!(device_fallback_icon_name("audio", Some("input")), "mic");
        assert_eq!(
            device_fallback_icon_name("audio", Some("output")),
            "headphones"
        );
        assert_eq!(device_fallback_icon_name("audio", None), "headphones");
        assert_eq!(device_fallback_icon_name("mouse", None), "mouse");
        assert_eq!(device_fallback_icon_name("keyboard", None), "keyboard");
        assert_eq!(device_fallback_icon_name("controller", None), "gamepad");
    }

    #[test]
    fn device_card_status_uses_real_data_not_filler() {
        let s = AppState::default();
        let mouse = PeripheralCard {
            id: "dev:mouse".into(),
            kind: "mouse".into(),
            name: "Viper V3 Pro".into(),
            connection: Some("wireless".into()),
            battery: Some(0.84),
            polling_hz: Some(4000),
            ..Default::default()
        };
        let line = device_card_status_line(&mouse, &s);
        assert!(!line.contains("Ready to configure"));
        assert!(!line.contains("Optimization available"));
        assert!(line.contains("4,000 Hz polling"));
    }

    #[test]
    fn keyboard_readout_buttons_drop_handlers_when_read_only() {
        use crate::shell;
        use crate::state::Room;
        use rune::{Env, Runtime};

        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:wooting".into());
        if let Some(ref mut kb) = s.pc.keyboard {
            kb.actuation_mm = Some(1.0);
            kb.rapid_trigger = Some(true);
            kb.rapid_trigger_mm = Some(0.15);
            kb.rgb_brightness = Some(70);
            kb.can_write = false;
        }
        let mut rt = Runtime::new(s, shell::view, (1280.0, 1400.0), Env::new(true, 1.0));
        rt.frame(0.0);

        for key in ["kb-act-up", "kb-rt-up", "kb-rgb-down", "kb-rgb-up"] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        let kb = rt.state.pc.keyboard.as_ref().unwrap();
        assert_eq!(kb.actuation_mm, Some(1.0));
        assert_eq!(kb.rapid_trigger_mm, Some(0.15));
        assert_eq!(kb.rgb_brightness, Some(70));
    }

    fn proof_pictures() -> Option<std::path::PathBuf> {
        let dir = std::env::var_os("EXO_DEVICE_IMAGES")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA").map(|root| {
                    std::path::PathBuf::from(root)
                        .join("ExoLauncher")
                        .join("device-images")
                })
            })?;
        dir.is_dir().then_some(dir)
    }

    const PROOF_MOUSE: &str = "v2-a197c78b74351e75110dd2d4.png";
    const PROOF_KEYBOARD: &str = "v2-984d33176a414e4719416225.png";
    const PROOF_IEM: &str = "v2-478983cdc71967415a6b34db.png";
    const PROOF_PAD_BLACK: &str = "v2-ca23f1c2669c3103708b4a91.png";
    const PROOF_PAD_WHITE: &str = "v2-cdfbb03ffaf204b54abfb45a.png";

    fn with_pictures(mut s: AppState, pad: &str) -> AppState {
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        if let Some(dir) = proof_pictures() {
            s.art_base.devices_dir = Some(dir.to_string_lossy().into_owned());
            for (id, file) in [
                ("dev:mouse", PROOF_MOUSE),
                ("dev:mouse2", PROOF_MOUSE),
                ("dev:wooting", PROOF_KEYBOARD),
                ("dev:wooting2", PROOF_KEYBOARD),
                ("dev:out", PROOF_IEM),
                ("audio:worn", PROOF_IEM),
                ("dev:pad", pad),
                ("dev:pad2", PROOF_PAD_BLACK),
                ("dev:pad3", PROOF_PAD_WHITE),
            ] {
                s.pc.device_images.insert(
                    id.into(),
                    format!("https://devices.exo-launcher.local/{file}"),
                );
            }
        }
        s
    }

    fn showcase_cards() -> Vec<PeripheralCard> {
        let card = |id: &str, kind: &str, name: &str, connection: &str| PeripheralCard {
            id: id.into(),
            kind: kind.into(),
            name: name.into(),
            connection: Some(connection.into()),
            lab: true,
            ..Default::default()
        };
        let mouse = PeripheralCard {
            battery: Some(0.76),
            polling_hz: Some(4000),
            ..card("dev:mouse", "mouse", "Starlight X", "wireless")
        };
        let keyboard = PeripheralCard {
            port: Some(exo_rpc::PeripheralPort {
                r#where: Some("chipset".into()),
                hubs: 1,
                better: Some("free".into()),
                ..Default::default()
            }),
            ..card("dev:wooting", "keyboard", "Wooting 60HE v2", "usb")
        };
        let audio = PeripheralCard {
            role: Some("output".into()),
            ..card("dev:out", "audio", "Headphones", "jack")
        };
        let pad = PeripheralCard {
            battery: Some(0.92),
            model: Some("dualsense-edge".into()),
            ..card("dev:pad", "controller", "DualSense Edge", "bluetooth")
        };
        vec![mouse, keyboard, audio, pad]
    }

    fn showcase(devices: Vec<PeripheralCard>) -> AppState {
        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Devices);
        s.pc.devices = Some(exo_rpc::DevicesListReply { ok: true, devices });
        s.pc.device_card_order.clear();
        s.pc.keyboard = None;
        let mut eq = crate::devices_audio::AudioEqUiState::demo();
        if let Some(ref mut state) = eq.eq {
            state.apo.system_eq_enabled = true;
        }
        s.pc.audio_ui = eq;
        s.pc.eq_headphone = Some(exo_rpc::EqHeadphone {
            id: "ziigaat-lush".into(),
            name: "Lush".into(),
            source: "crinacle".into(),
            form: "in-ear".into(),
        });
        s.pc.controller_ui.game_profiles = Some(vec![
            exo_rpc::ControllerGameProfile {
                id: "gp-1".into(),
                name: "Shooters".into(),
                games: Vec::new(),
                settings: Default::default(),
            },
            exo_rpc::ControllerGameProfile {
                id: "gp-2".into(),
                name: "Racing".into(),
                games: Vec::new(),
                settings: Default::default(),
            },
        ]);
        with_pictures(s, PROOF_PAD_WHITE)
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_devices_proof() {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(render_devices_proof_inner)
            .expect("proof thread")
            .join()
            .expect("proof render");
    }

    type Act = fn(&mut rune::Runtime<AppState>);

    fn render_devices_proof_inner() {
        use crate::devices_audio::AudioEqUiState;
        use crate::devices_controller::{CalibrationPhase, ControllerLabState};
        use crate::shell;
        use crate::state::{HostStatus, Room};
        use rune::Runtime;

        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let only = std::env::var("EXO_PROOF_ONLY").unwrap_or_default();
        let mut proof = exo_kit::proof::Proof::new();

        let mut capture =
            |name: String, (w, h): (u32, u32), dpi: f32, s: AppState, act: Option<Act>| {
                if !only.is_empty() && !only.split(',').any(|part| name.contains(part)) {
                    return;
                }
                let logical = (w as f32 / dpi, h as f32 / dpi);
                let mut rt = exo_kit::proof::Proof::runtime(s, shell::view, logical, dpi);
                let step = |rt: &mut Runtime<AppState>, from: f64| {
                    for tick in 1..=3 {
                        rt.frame(from + f64::from(tick) / 60.0);
                        rt.state.images.borrow().wait_pending();
                        rt.settle_all();
                    }
                };
                step(&mut rt, 0.0);
                if let Some(act) = act {
                    act(&mut rt);
                    step(&mut rt, 10.0);
                    step(&mut rt, 11.0);
                }
                let pixels = proof.render(&mut rt, (w, h));
                image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                    .expect("save proof png");
            };

        let selected = |id: &str| {
            let mut s = AppState::default();
            s.switch_room(Room::Devices);
            s.pc.selected_device_id = Some(id.to_string());
            with_pictures(s, PROOF_PAD_BLACK)
        };

        let audio = || {
            let mut s = selected("dev:out");
            s.pc.audio_ui = AudioEqUiState::demo();
            if let Some(ref mut eq) = s.pc.audio_ui.eq {
                eq.apo.system_eq_enabled = true;
            }
            s.pc.eq_headphone = Some(exo_rpc::EqHeadphone {
                id: "ziigaat-lush".into(),
                name: "Lush".into(),
                source: "crinacle".into(),
                form: "in-ear".into(),
            });
            if let Some(ref mut eq) = s.pc.audio_ui.eq {
                eq.headphone = s.pc.eq_headphone.clone();
            }
            s
        };
        let audio_disclosure = || {
            let mut s = selected("dev:out");
            s.pc.audio_ui = AudioEqUiState::demo();
            s.pc.audio_ui.system_eq_disclosure_open = true;
            s.pc.audio_ui.eq_row_error = Some((
                "headphone".into(),
                "This long description checks that wrapping rows on Devices > Audio never collide with right-hand controls at 1920x1080 or 1280x800."
                    .into(),
            ));
            s
        };
        let audio_picker = || {
            let mut s = audio();
            s.pc.audio_ui.headphone_picker_open = true;
            s.pc.audio_ui.headphones_list = Some(vec![
                exo_rpc::EqHeadphone {
                    id: "sennheiser-hd-600".into(),
                    name: "Sennheiser HD 600".into(),
                    source: "oratory1990".into(),
                    form: "over-ear".into(),
                },
                exo_rpc::EqHeadphone {
                    id: "sennheiser-hd-660s2".into(),
                    name: "Sennheiser HD 660S2 Reference Open-Back Monitoring Headphones".into(),
                    source: "oratory1990".into(),
                    form: "over-ear".into(),
                },
            ]);
            s.pc.audio_ui.headphone_query = rune::TextEdit::new("hd");
            s
        };
        let audio_format_menu = || {
            let mut s = audio();
            s.pc.audio_ui.open_picker = Some("audio-fmt-out".into());
            s
        };

        let controller = || {
            let mut s = selected("dev:pad");
            s.pc.controller_ui = ControllerLabState::demo();
            s
        };
        let controller_error = || {
            let mut s = controller();
            s.pc.controller_ui.pad_settings_error = Some(
                "Couldn’t update vibration on the controller. Check the cable and try again."
                    .into(),
            );
            s.pc.controller_ui.pad_settings_error_row = Some("vibration".into());
            if let Some(ref mut live) = s.pc.controller_ui.live {
                live.extras = 0x10;
                live.lx = 190;
                live.ly = 80;
                live.l2 = 180;
            }
            s
        };

        let calibrate = || {
            let mut s = controller();
            s.open_calibrate_dialog();
            s
        };
        let calibrate_range = || {
            let mut s = controller();
            s.open_calibrate_dialog();
            s.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Range;
            s.pc.controller_ui.calibrate_dialog.swept_left = (0..20).collect();
            s
        };
        let editor = || {
            let mut s = controller();
            s.open_profile_editor(None);
            s
        };
        let picker = || {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Devices);
            s.pc.selected_device_id = Some("dev:pad".into());
            s.pc.controller_ui = ControllerLabState::demo();
            s.open_profile_editor(None);
            if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                e.game_picker_open = true;
            }
            with_pictures(s, PROOF_PAD_BLACK)
        };

        let mouse = || selected("dev:mouse");
        let mouse_dirty = || {
            let mut s = selected("dev:mouse");
            s.pc.mouse_ui.apply_edit(
                std::time::Instant::now(),
                exo_hid_devices::drivers::WritePersistence::VolatileRam,
                |c| {
                    c.polling_hz = 8000;
                    c.click_mode_left = exo_hid_devices::drivers::ClickMode::UltraClick;
                    c.motion_sync = !c.motion_sync;
                },
            );
            s
        };
        let mouse_error = || {
            let mut s = mouse_dirty();
            s.pc.mouse_ui.write_error = Some(
                "Couldn’t save your mouse profiles because the wireless receiver was busy. Wait a moment and try saving again."
                    .into(),
            );
            s
        };
        let mouse_panel = || {
            let mut s = selected("dev:mouse");
            s.status = HostStatus::Connected;
            s.pc.mouse_panel_open = true;
            s.pc.mouse_panel_loading = true;
            s
        };
        let mouse_panel_error = || {
            let mut s = mouse_panel();
            s.pc.mouse_panel_loading = false;
            s.pc.mouse_panel_error = Some("pipe".into());
            s
        };

        let keyboard = || selected("dev:wooting");
        let keyboard_error = || {
            let mut s = selected("dev:wooting");
            s.pc.keyboard_error = Some("rejected".into());
            if let Some(ref mut kb) = s.pc.keyboard {
                kb.can_write = false;
                kb.message = Some("Close Wootility to edit.".into());
            }
            s.pc.keyboard_selected_key = Some("w".into());
            s
        };
        let keyboard_unread = || {
            let mut s = selected("dev:wooting");
            s.pc.keyboard = None;
            s.pc.keyboard_error = Some("gone".into());
            s
        };
        let generic = || {
            let mut cards = showcase_cards();
            cards[1].lab = false;
            let mut s = showcase(cards);
            s.pc.selected_device_id = Some("dev:wooting".into());
            s
        };

        let home = || showcase(showcase_cards());
        let home_demo = || {
            let mut s = AppState::default();
            s.switch_room(Room::Devices);
            with_pictures(s, PROOF_PAD_BLACK)
        };
        let home_count = |count: usize| {
            let base = showcase_cards();
            let mut cards = base.clone();
            for (from, id, name) in [
                (
                    0,
                    "dev:mouse2",
                    "Logitech G PRO X SUPERLIGHT 2 DEX Limited Edition",
                ),
                (1, "dev:wooting2", "Wooting 80HE"),
                (3, "dev:pad2", "DualSense"),
                (3, "dev:pad3", "DualSense Edge"),
            ] {
                let mut extra = base[from].clone();
                extra.id = id.into();
                extra.name = name.into();
                extra.port = None;
                cards.push(extra);
            }
            cards.truncate(count);
            showcase(cards)
        };
        let home_empty = || showcase(Vec::new());
        let home_scanning = || {
            let mut s = showcase(Vec::new());
            s.pc.devices_loading = true;
            s
        };
        let home_error = || {
            let mut s = showcase(Vec::new());
            s.pc.devices_error = Some("pipe".into());
            s
        };
        let home_stale = || {
            let mut s = showcase(showcase_cards());
            s.pc.devices_error = Some("pipe".into());
            s
        };
        let home_busy = || {
            let mut s = showcase(showcase_cards());
            s.pc.devices_loading = true;
            s
        };
        let home_no_pictures = || {
            let mut s = showcase(showcase_cards());
            s.pc.device_images.clear();
            s
        };

        let hover_action: Act = |rt| {
            let (x, y) = rt.find("dev-action-dev:mouse").expect("action");
            rt.pointer_move(x, y);
        };
        let press_action: Act = |rt| {
            let (x, y) = rt.find("dev-rescan").expect("rescan");
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
        };
        let focus_action: Act = |rt| {
            for _ in 0..40 {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Tab,
                    mods: rune::Mods::default(),
                });
                rt.frame(1.0);
                let tree = rt.accessibility_tree();
                if tree.nodes.iter().any(|(id, node)| {
                    *id == tree.focus && node.label() == Some("Customize, Starlight X")
                }) {
                    break;
                }
            }
        };
        let focus_key: Act = |rt| {
            for _ in 0..240 {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Tab,
                    mods: rune::Mods::default(),
                });
                rt.frame(1.0);
                if rt.elements().iter().any(|e| {
                    e.focused && e.key.as_deref().is_some_and(|k| k.starts_with("kb-key-"))
                }) {
                    break;
                }
            }
        };
        let scroll_down: Act = |rt| {
            let (w, h) = (rt.state.chrome.top_bar_width, rt.state.chrome.window_height);
            rt.pointer_move(w * 0.75, h * 0.5);
            rt.wheel(w * 0.75, h * 0.5, -620.0);
        };
        let scroll_far: Act = |rt| {
            let (w, h) = (rt.state.chrome.top_bar_width, rt.state.chrome.window_height);
            rt.pointer_move(w * 0.75, h * 0.5);
            rt.wheel(w * 0.75, h * 0.5, -1500.0);
        };
        let scroll_end: Act = |rt| {
            let (w, h) = (rt.state.chrome.top_bar_width, rt.state.chrome.window_height);
            rt.pointer_move(w * 0.75, h * 0.5);
            rt.wheel(w * 0.75, h * 0.5, -12000.0);
        };

        let open_light: Act = |rt| {
            let (w, h) = (rt.state.chrome.top_bar_width, rt.state.chrome.window_height);
            rt.pointer_move(w * 0.75, h * 0.5);
            rt.wheel(w * 0.75, h * 0.5, -1500.0);
            rt.frame(2.0);
            rt.settle_all();
            let (x, y) = rt.find("ctl-ch-light").expect("light bar select");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        };

        type Scene<'a> = (&'a str, &'a dyn Fn() -> AppState, Option<Act>);
        let home_six = || home_count(6);
        let home_eight = || home_count(8);
        let home_one = || home_count(1);
        let home_two = || home_count(2);
        let scenes: Vec<Scene> = vec![
            ("home", &home, None),
            ("home-demo", &home_demo, None),
            ("home-one", &home_one, None),
            ("home-two", &home_two, None),
            ("home-six", &home_six, None),
            ("home-eight", &home_eight, None),
            ("home-eight-scrolled", &home_eight, Some(scroll_down)),
            ("home-empty", &home_empty, None),
            ("home-scanning", &home_scanning, None),
            ("home-error", &home_error, None),
            ("home-stale", &home_stale, None),
            ("home-busy", &home_busy, None),
            ("home-no-pictures", &home_no_pictures, None),
            ("home-hover", &home, Some(hover_action)),
            ("home-pressed", &home, Some(press_action)),
            ("home-focus", &home, Some(focus_action)),
            ("mouse", &mouse, None),
            ("mouse-changed", &mouse_dirty, None),
            ("mouse-changed-scrolled", &mouse_dirty, Some(scroll_down)),
            ("mouse-changed-lower", &mouse_dirty, Some(scroll_far)),
            ("mouse-end", &mouse_dirty, Some(scroll_end)),
            ("mouse-error", &mouse_error, None),
            ("mouse-panel", &mouse_panel, None),
            ("mouse-panel-error", &mouse_panel_error, None),
            ("keyboard", &keyboard, None),
            ("keyboard-scrolled", &keyboard, Some(scroll_down)),
            ("keyboard-key-focus", &keyboard, Some(focus_key)),
            ("keyboard-end", &keyboard, Some(scroll_end)),
            ("keyboard-error", &keyboard_error, None),
            ("keyboard-error-map", &keyboard_error, Some(scroll_down)),
            ("keyboard-unread", &keyboard_unread, None),
            ("audio", &audio, None),
            ("audio-scrolled", &audio, Some(scroll_down)),
            ("audio-end", &audio, Some(scroll_end)),
            ("audio-disclosure", &audio_disclosure, None),
            ("audio-picker", &audio_picker, None),
            ("audio-format-menu", &audio_format_menu, Some(scroll_down)),
            ("controller", &controller, None),
            ("controller-live", &controller_error, None),
            ("controller-scrolled", &controller, Some(scroll_down)),
            ("controller-lower", &controller, Some(scroll_far)),
            ("controller-error-end", &controller_error, Some(scroll_end)),
            ("controller-menu", &controller, Some(open_light)),
            ("controller-calibrate", &calibrate, None),
            ("controller-calibrate-range", &calibrate_range, None),
            ("controller-editor", &editor, None),
            ("controller-picker", &picker, None),
            ("generic", &generic, None),
        ];

        for (tag, dims) in [("1920x1080", (1920, 1080)), ("1280x800", (1280, 800))] {
            for (name, state, act) in &scenes {
                capture(
                    format!("devices-{name}-{tag}.png"),
                    dims,
                    1.0,
                    state(),
                    *act,
                );
            }
        }
        for (name, state) in [
            ("home", &home as &dyn Fn() -> AppState),
            ("home-eight", &home_eight),
            ("mouse-changed", &mouse_dirty),
            ("keyboard", &keyboard),
            ("controller", &controller),
        ] {
            let mut large = state();
            large.settings.text_size = Some("large".into());
            capture(
                format!("devices-{name}-large-text-1280x800.png"),
                (1280, 800),
                1.0,
                large,
                None,
            );
            capture(
                format!("devices-{name}-dpi125-1600x1000.png"),
                (1600, 1000),
                1.25,
                state(),
                None,
            );
            let mut still = state();
            still.settings.reduce_motion = true;
            capture(
                format!("devices-{name}-reduced-motion-1280x800.png"),
                (1280, 800),
                1.0,
                still,
                None,
            );
        }
        capture(
            "devices-home-small-1040x660.png".into(),
            (1040, 660),
            1.0,
            home(),
            None,
        );
        capture(
            "devices-mouse-small-1040x660.png".into(),
            (1040, 660),
            1.0,
            mouse_dirty(),
            None,
        );
    }

    type Scene = (&'static str, fn() -> AppState);

    fn walked(id: &str, edit: impl FnOnce(&mut AppState)) -> AppState {
        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Devices);
        s.pc.selected_device_id = Some(id.to_string());
        s.pc.audio_ui = crate::devices_audio::AudioEqUiState::demo();
        s.pc.controller_ui = crate::devices_controller::ControllerLabState::demo();
        edit(&mut s);
        s
    }

    fn walked_home(edit: impl FnOnce(&mut AppState)) -> AppState {
        let mut s = showcase(showcase_cards());
        edit(&mut s);
        s
    }

    fn walk_scenes() -> Vec<Scene> {
        use crate::devices_controller::CalibrationPhase;

        vec![
            ("home", || walked_home(|_| {})),
            ("home-empty", || showcase(Vec::new())),
            ("home-error", || {
                let mut s = showcase(Vec::new());
                s.pc.devices_error = Some("pipe".into());
                s
            }),
            ("home-stale", || {
                walked_home(|s| s.pc.devices_error = Some("pipe".into()))
            }),
            ("mouse", || walked("dev:mouse", |_| {})),
            ("mouse-changed", || {
                walked("dev:mouse", |s| {
                    s.pc.mouse_ui.apply_edit(
                        std::time::Instant::now(),
                        exo_hid_devices::drivers::WritePersistence::VolatileRam,
                        |c| c.polling_hz = 8000,
                    );
                    s.pc.mouse_ui.write_error = Some("The receiver was busy.".into());
                })
            }),
            ("mouse-panel-error", || {
                walked("dev:mouse", |s| {
                    s.status = crate::state::HostStatus::Connected;
                    s.pc.mouse_panel_open = true;
                    s.pc.mouse_panel_error = Some("pipe".into());
                })
            }),
            ("keyboard", || walked("dev:wooting", |_| {})),
            ("keyboard-key", || {
                walked("dev:wooting", |s| {
                    s.pc.keyboard_selected_key = Some("w".into());
                    s.pc.keyboard_error = Some("rejected".into());
                })
            }),
            ("keyboard-unread", || {
                walked("dev:wooting", |s| {
                    s.pc.keyboard = None;
                    s.pc.keyboard_error = Some("gone".into());
                })
            }),
            ("audio", || walked("dev:out", |_| {})),
            ("audio-disclosure", || {
                walked("dev:out", |s| {
                    s.pc.audio_ui.system_eq_disclosure_open = true;
                })
            }),
            ("audio-picker", || {
                walked("dev:out", |s| {
                    s.pc.audio_ui.headphone_picker_open = true;
                    s.pc.audio_ui.headphones_list = Some(vec![exo_rpc::EqHeadphone {
                        id: "sennheiser-hd-600".into(),
                        name: "Sennheiser HD 600".into(),
                        source: "oratory1990".into(),
                        form: "over-ear".into(),
                    }]);
                    s.pc.audio_ui.headphone_query = rune::TextEdit::new("hd");
                })
            }),
            ("audio-format-menu", || {
                walked("dev:out", |s| {
                    s.pc.audio_ui.open_picker = Some("audio-fmt-out".into());
                })
            }),
            ("controller", || walked("dev:pad", |_| {})),
            ("controller-light-menu", || {
                walked("dev:pad", |s| {
                    s.pc.controller_ui.open_choice = Some("light".into());
                })
            }),
            ("controller-calibrate", || {
                walked("dev:pad", |s| s.open_calibrate_dialog())
            }),
            ("controller-calibrate-range", || {
                walked("dev:pad", |s| {
                    s.open_calibrate_dialog();
                    s.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Range;
                })
            }),
            ("controller-editor", || {
                walked("dev:pad", |s| s.open_profile_editor(None))
            }),
            ("controller-picker", || {
                walked("dev:pad", |s| {
                    s.games = AppState::with_demo_games().games;
                    s.open_profile_editor(None);
                    if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                        e.game_picker_open = true;
                    }
                })
            }),
        ]
    }

    #[test]
    fn detail_rows_leave_room_for_a_focus_ring_inside_the_scroll() {
        let reach = exo_kit::FOCUS_RING_OFFSET + exo_kit::FOCUS_RING_WIDTH;
        let mut checked = 0;
        for (scene, state) in walk_scenes() {
            let mut rt = rune::Runtime::new(
                state(),
                crate::shell::view,
                (1280.0, 3200.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let elements = rt.elements();
            let Some(scroll) = elements.iter().position(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("room-devices-") && k.ends_with("-scroll"))
            }) else {
                continue;
            };
            let view = elements[scroll].rect;
            let inside = |mut i: usize| {
                while let Some(up) = elements[i].parent {
                    if up == scroll {
                        return true;
                    }
                    i = up;
                }
                false
            };
            for (i, e) in elements.iter().enumerate() {
                if !e.focusable || e.inert || !inside(i) {
                    continue;
                }
                checked += 1;
                assert!(
                    e.rect[0] - reach >= view[0] - 0.5
                        && e.rect[0] + e.rect[2] + reach <= view[0] + view[2] + 0.5,
                    "{scene} {:?} {:?} in {view:?}",
                    e.key,
                    e.rect
                );
            }
        }
        assert!(checked > 100, "checked {checked} controls");
    }

    #[test]
    fn detail_metrics_stay_inside_the_aside() {
        let mut checked = 0;
        for (text_size, window) in [
            (None, (1280.0, 800.0)),
            (Some("large"), (1280.0, 800.0)),
            (None, (1920.0, 1080.0)),
            (Some("large"), (1920.0, 1080.0)),
            (None, (1040.0, 660.0)),
        ] {
            for id in ["dev:mouse", "dev:wooting", "dev:out", "dev:pad"] {
                let mut s = walked(id, |_| {});
                s.settings.text_size = text_size.map(str::to_string);
                let mut rt = rune::Runtime::with_text(
                    s,
                    crate::shell::view,
                    window,
                    rune::Env::new(true, 1.0),
                    rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES),
                );
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(1.0 / 60.0);
                let elements = rt.elements();
                let Some(strip) = elements.iter().position(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("room-devices-") && k.ends_with("-metrics"))
                }) else {
                    continue;
                };
                let edge = elements[strip].rect[0] + elements[strip].rect[2];
                for e in &elements {
                    let mut up = e.parent;
                    while up.is_some_and(|i| i != strip) {
                        up = up.and_then(|i| elements[i].parent);
                    }
                    if up.is_none() || e.text.is_none() {
                        continue;
                    }
                    checked += 1;
                    assert!(
                        e.rect[0] + e.rect[2] <= edge + 0.5,
                        "{id} {text_size:?} {window:?} {:?} ends at {} past {edge}",
                        e.text,
                        e.rect[0] + e.rect[2]
                    );
                }
            }
        }
        assert!(checked > 30, "checked {checked} metric words");
    }

    #[test]
    fn devices_names_start_with_their_visible_words() {
        let mut off = Vec::new();
        for (scene, state) in walk_scenes() {
            let mut rt = rune::Runtime::new(
                state(),
                crate::shell::view,
                (1280.0, 3200.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let elements = rt.elements();
            let control = |role: &str| {
                matches!(
                    role,
                    "button" | "radio" | "switch" | "link" | "tab" | "option" | "combobox"
                )
            };
            let owner = |mut i: usize| {
                while let Some(up) = elements[i].parent {
                    if control(elements[up].role) {
                        return Some(up);
                    }
                    i = up;
                }
                None
            };
            for (i, e) in elements.iter().enumerate() {
                let shell = matches!(e.key.as_deref(), Some("search-capsule" | "mini-open-music"));
                if !control(e.role) || e.role == "combobox" || e.inert || shell {
                    continue;
                }
                let Some(words) = elements.iter().enumerate().find_map(|(j, child)| {
                    let words = child.text.as_deref().filter(|t| !t.trim().is_empty())?;
                    (j == i || owner(j) == Some(i)).then_some(words)
                }) else {
                    continue;
                };
                let name = e.label.clone().unwrap_or_default();
                if !name.to_lowercase().starts_with(&words.to_lowercase()) {
                    off.push(format!(
                        "{scene} {:?} {}: shows {words:?}, named {name:?}",
                        e.key, e.role
                    ));
                }
            }
        }
        assert!(off.is_empty(), "{}", off.join("\n"));
    }

    fn fixture_pictures() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("exo-device-fixtures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("fixture dir");
        for (file, solid) in [
            ("tall.png", [90, 8, 150, 150]),
            ("wide.png", [12, 60, 228, 120]),
        ] {
            let [x0, y0, x1, y1] = solid;
            image::RgbaImage::from_fn(240, 160, |x, y| {
                if x >= x0 && x < x1 && y >= y0 && y < y1 {
                    image::Rgba([180, 180, 180, 255])
                } else {
                    image::Rgba([0, 0, 0, 0])
                }
            })
            .save(dir.join(file))
            .expect("fixture png");
        }
        dir
    }

    fn home_runtime(count: usize, size: (f32, f32)) -> rune::Runtime<AppState> {
        let mut cards = showcase_cards();
        for index in 4..count {
            let mut extra = cards[index % 2].clone();
            extra.id = format!("dev:extra{index}");
            extra.port = None;
            cards.push(extra);
        }
        cards.truncate(count);
        let mut s = showcase(cards.clone());
        s.art_base.devices_dir = Some(fixture_pictures().to_string_lossy().into_owned());
        s.pc.device_images = cards
            .iter()
            .map(|card| {
                let file = if card.kind == "mouse" {
                    "tall.png"
                } else {
                    "wide.png"
                };
                (
                    card.id.clone(),
                    format!("https://devices.exo-launcher.local/{file}"),
                )
            })
            .collect();
        let mut rt = rune::Runtime::new(s, crate::shell::view, size, rune::Env::new(true, 1.0));
        for frame in 0..3 {
            rt.frame(f64::from(frame) / 60.0);
            rt.state.images.borrow().wait_pending();
            rt.settle_all();
        }
        rt
    }

    fn rect_of(rt: &rune::Runtime<AppState>, key: &str) -> [f32; 4] {
        rt.presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0
    }

    #[test]
    fn products_stand_on_one_baseline_and_wrap_to_a_second_row() {
        for (count, size) in [
            (1, (1280.0, 800.0)),
            (4, (1920.0, 1080.0)),
            (7, (1280.0, 800.0)),
        ] {
            let rt = home_runtime(count, size);
            let ids: Vec<String> = rt
                .state
                .pc
                .devices
                .as_ref()
                .expect("devices")
                .devices
                .iter()
                .map(|d| d.id.clone())
                .collect();
            let mut rows: std::collections::BTreeMap<i32, Vec<f32>> = Default::default();
            for id in &ids {
                let product = rect_of(&rt, &format!("dev-product-{id}"));
                let stage = rect_of(&rt, &format!("dev-stage-{id}"));
                assert!(
                    product[3] > 40.0,
                    "{id} product stays readable: {product:?}"
                );
                rows.entry(stage[1].round() as i32)
                    .or_default()
                    .push(product[1] + product[3]);
                assert!(
                    (stage[1] + stage[3]
                        - exo_kit::DEVICE_BASELINE_PAD
                        - (product[1] + product[3]))
                        .abs()
                        < 0.6,
                    "{id} stands on the baseline: {product:?} in {stage:?}"
                );
            }
            assert_eq!(rows.len(), count.div_ceil(4), "{count} devices");
            for bottoms in rows.values() {
                assert!(bottoms.iter().all(|b| (b - bottoms[0]).abs() < 0.6));
            }
        }
    }

    #[test]
    fn columns_never_shrink_below_a_readable_width() {
        for width in [900.0, 1040.0, 1280.0, 1920.0, 3440.0] {
            let (cols, column) = grid_columns(width);
            assert!((1..=exo_kit::DEVICE_COLUMNS).contains(&cols));
            assert!(column >= exo_kit::DEVICE_COLUMN_MIN_W, "{width}: {column}");
        }
        assert_eq!(grid_columns(1280.0).0, 4);
        assert_eq!(grid_columns(1040.0).0, 3);
    }

    #[test]
    fn a_second_row_peeks_and_the_header_turns_to_glass_as_it_scrolls() {
        let mut rt = home_runtime(8, (1280.0, 800.0));
        let second = rect_of(&rt, "dev-grid-row-1");
        assert!(
            second[1] < 800.0 && second[1] + second[3] > 800.0,
            "{second:?}"
        );
        let before = rect_of(&rt, "dev-grid-row-0");
        rt.pointer_move(640.0, 400.0);
        rt.wheel(640.0, 400.0, -300.0);
        for frame in 3..6 {
            rt.frame(f64::from(frame));
            rt.settle_all();
        }
        assert!(rect_of(&rt, "dev-grid-row-0")[1] < before[1] - 100.0);
        let glass = rt.presented("room-devices-header-glass").expect("glass");
        assert!(glass.1 > 0.9, "scrolled header is glass: {glass:?}");
    }

    #[test]
    fn a_port_warning_offers_to_show_how() {
        let mut rt = home_runtime(4, (1280.0, 800.0));
        let (x, y) = rt.find("dev-action-dev:wooting").expect("show me how");
        assert!(rt.a11y_json().contains("Show me how, Wooting 60HE v2"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for frame in 3..6 {
            rt.frame(f64::from(frame));
            rt.settle_all();
        }
        assert_eq!(
            rt.state.pc.selected_device_id.as_deref(),
            Some("dev:wooting")
        );
        assert!(rt.find("dev-port-advice").is_some());
    }

    #[test]
    fn detail_pages_scroll_their_rows_beside_a_still_product() {
        for (id, page) in [
            ("dev:mouse", "room-devices-mouse"),
            ("dev:wooting", "room-devices-detail"),
            ("dev:out", "room-devices-audio"),
            ("dev:pad", "room-devices-controller"),
        ] {
            let mut s = AppState::default();
            s.switch_room(crate::state::Room::Devices);
            s.pc.selected_device_id = Some(id.into());
            s.pc.audio_ui = crate::devices_audio::AudioEqUiState::demo();
            s.pc.controller_ui = crate::devices_controller::ControllerLabState::demo();
            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1280.0, 800.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let title = rect_of(&rt, &format!("{page}-title"));
            let rows = rect_of(&rt, &format!("{page}-sections"));
            assert!(
                title[1] + title[3] <= 800.0,
                "{id}: title in view {title:?}"
            );
            assert!(
                rows[0] > title[0] + title[2],
                "{id}: rows beside the product"
            );
            assert!(rows[3] > 800.0, "{id}: more rows than fit");
            rt.pointer_move(960.0, 400.0);
            rt.wheel(960.0, 400.0, -400.0);
            rt.frame(1.0);
            rt.settle_all();
            rt.frame(2.0);
            assert!(rect_of(&rt, &format!("{page}-sections"))[1] < rows[1] - 100.0);
            assert_eq!(rect_of(&rt, &format!("{page}-title")), title);
            assert!(rt.find("dev-back").is_some());
        }
    }

    #[test]
    fn every_devices_control_has_a_name() {
        use rune::accesskit::Role;
        for id in [
            None,
            Some("dev:mouse"),
            Some("dev:wooting"),
            Some("dev:out"),
            Some("dev:pad"),
        ] {
            let mut s = AppState::default();
            s.switch_room(crate::state::Room::Devices);
            s.pc.selected_device_id = id.map(str::to_string);
            s.pc.audio_ui = crate::devices_audio::AudioEqUiState::demo();
            s.pc.controller_ui = crate::devices_controller::ControllerLabState::demo();
            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1280.0, 3200.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            let tree = rt.accessibility_tree();
            let nameless: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, node)| {
                    matches!(
                        node.role(),
                        Role::Button
                            | Role::Switch
                            | Role::Slider
                            | Role::RadioButton
                            | Role::ComboBox
                    ) && node.label().is_none_or(str::is_empty)
                })
                .map(|(id, node)| (*id, node.role()))
                .collect();
            assert!(nameless.is_empty(), "{id:?}: {nameless:?}");
        }
    }

    #[test]
    fn devices_pages_draw_no_outlined_shapes() {
        use crate::shell::tests::{outlined_shapes, settle_frames};
        let mut offenders = Vec::new();
        for (scene, state) in walk_scenes() {
            let mut rt = rune::Runtime::new(
                state(),
                crate::shell::view,
                (1440.0, 3200.0),
                rune::Env::new(true, 1.0),
            );
            let mut t = 0.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t);
            outlined_shapes(&rt, scene, &mut offenders);
            let open = if scene.ends_with("-menu") {
                Some("listbox")
            } else if scene.starts_with("controller-") {
                Some("dialog")
            } else {
                None
            };
            if let Some(role) = open {
                assert!(
                    rt.elements().iter().any(|e| e.role == role),
                    "{scene} shows its {role}"
                );
            }
            let targets: Vec<(String, [f32; 4])> = rt
                .elements()
                .into_iter()
                .filter(|e| e.focusable && !e.inert && !e.exiting && e.visible[2] > 4.0)
                .filter_map(|e| Some((e.key.clone()?, e.visible)))
                .collect();
            for (key, r) in &targets {
                rt.pointer_move(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
                settle_frames(&mut rt, &mut t);
                outlined_shapes(&rt, &format!("{scene} hovering {key}"), &mut offenders);
            }
            rt.pointer_move(-10.0, -10.0);
            for step in 0..targets.len() {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Tab,
                    mods: rune::Mods::default(),
                });
                settle_frames(&mut rt, &mut t);
                outlined_shapes(&rt, &format!("{scene} focus step {step}"), &mut offenders);
            }
        }
        offenders.sort();
        offenders.dedup();
        assert!(offenders.is_empty(), "{}", offenders.join("\n"));
    }

    #[test]
    fn late_device_card_appends_without_moving_existing_cards_or_losing_press() {
        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Devices);
        let initial_devs = vec![
            exo_rpc::PeripheralCard {
                id: "dev:mouse".into(),
                name: "Logitech G Pro X".into(),
                kind: "mouse".into(),
                connection: Some("wireless".into()),
                ..Default::default()
            },
            exo_rpc::PeripheralCard {
                id: "dev:wooting".into(),
                name: "Wooting 80HE".into(),
                kind: "keyboard".into(),
                connection: Some("wired".into()),
                lab: true,
                ..Default::default()
            },
            exo_rpc::PeripheralCard {
                id: "dev:audio".into(),
                name: "Headphones".into(),
                kind: "audio".into(),
                role: Some("output".into()),
                connection: Some("wired".into()),
                ..Default::default()
            },
        ];
        let late_dev = exo_rpc::PeripheralCard {
            id: "dev:pad".into(),
            name: "DualSense Wireless Controller".into(),
            kind: "controller".into(),
            connection: Some("wireless".into()),
            lab: true,
            ..Default::default()
        };
        let mut all_devs = vec![late_dev];
        all_devs.extend(initial_devs.clone());

        s.pc.record_device_order(&initial_devs);
        s.pc.devices = Some(exo_rpc::DevicesListReply {
            ok: true,
            devices: initial_devs.clone(),
        });

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let layout_rect = |rt: &rune::Runtime<AppState>, key: &str| -> [f32; 4] {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing layout rect for {key}"))
                .rect
        };

        let before: Vec<(String, [f32; 4])> = initial_devs
            .iter()
            .map(|d| {
                let key = format!("dev-card-{}", d.id);
                let rect = layout_rect(&rt, &key);
                (key, rect)
            })
            .collect();

        let target_id = initial_devs[2].id.clone();
        let target_key = format!("dev-card-{target_id}");
        let (tx, ty) = rt.find(&target_key).expect("card center");
        rt.pointer_move(tx, ty);
        rt.pointer_down(tx, ty);

        let all_clone = all_devs.clone();
        rt.update(move |st, _| {
            st.pc.record_device_order(&all_clone);
            if let Some(ref mut list) = st.pc.devices {
                list.devices = all_clone;
            }
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        for (key, old_rect) in &before {
            let new_rect = layout_rect(&rt, key);
            if *key == target_key {
                let old_cx = old_rect[0] + old_rect[2] * 0.5;
                let old_cy = old_rect[1] + old_rect[3] * 0.5;
                let new_cx = new_rect[0] + new_rect[2] * 0.5;
                let new_cy = new_rect[1] + new_rect[3] * 0.5;
                assert!(
                    (old_cx - new_cx).abs() <= 0.5 && (old_cy - new_cy).abs() <= 0.5,
                    "{key} center shifted under pointer on late device: {old_rect:?} -> {new_rect:?}"
                );
                let scale = new_rect[3] / old_rect[3];
                let unscaled_w = new_rect[2] / scale;
                assert!(
                    (unscaled_w - old_rect[2]).abs() <= 0.5,
                    "{key} width resized on late device: {old_rect:?} -> {new_rect:?} (unscaled_w={unscaled_w})"
                );
            } else {
                for i in 0..4 {
                    assert!(
                        (old_rect[i] - new_rect[i]).abs() <= 0.5,
                        "{key} moved/resized on late device: {old_rect:?} -> {new_rect:?}"
                    );
                }
            }
        }

        rt.pointer_up(tx, ty);
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert_eq!(
            rt.state.pc.selected_device_id.as_deref(),
            Some(target_id.as_str())
        );

        rt.update(|st, _| st.pc.selected_device_id = None);
        rt.frame(6.0 / 60.0);
        rt.settle_all();
        rt.frame(7.0 / 60.0);
        for (key, old_rect) in &before {
            let new_rect = layout_rect(&rt, key);
            for i in 0..4 {
                assert!(
                    (old_rect[i] - new_rect[i]).abs() <= 0.5,
                    "{key} moved/resized after late device settled: {old_rect:?} -> {new_rect:?}"
                );
            }
        }
        let late_rect = layout_rect(&rt, "dev-card-dev:pad");
        assert!(
            late_rect[0] > before[2].1[0] + before[2].1[2] * 0.5
                && (late_rect[1] - before[2].1[1]).abs() <= 0.5,
            "late device card must append into row 1 col 1: {late_rect:?} vs {:?}",
            before[2].1
        );
    }
}
