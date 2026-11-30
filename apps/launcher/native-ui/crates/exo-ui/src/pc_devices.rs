use crate::devices_audio::{
    DevicePageHeader, device_hero_media, device_page_shell, device_page_shell_columns_no_rescan,
    device_panel, device_row, device_switch_press, format_local_datetime, format_thousands,
    port_short, port_words,
};
use crate::shell::release_slider;
use crate::state::AppState;
use exo_kit::{
    BG, BadgeTone, Btn, CARD_GAP, CARD_PAD_X, CARD_PAD_Y, Chip, EmptyTone, FG, FOCUS_RING_OFFSET,
    FOCUS_RING_WIDTH, ListRow, PRESS_SCALE, RADIUS_CARD, RADIUS_PANEL, RADIUS_PILL, RADIUS_SHEET,
    RADIUS_SMALL, ROW_CONTROL_GAP, ROW_PAD_X, ROW_PAD_Y, ROW_PRESS_SCALE, SPRING_BASE,
    SPRING_FLIGHT, SPRING_MOVE, SPRING_QUICK, amoled_card, card_border, chip_row, empty_state,
    fg_faint, fg_muted, focus_ring_color, good, hover_fill, icon_chevron_left, icon_external,
    icon_gamepad, icon_headphones, icon_keyboard, icon_mic, icon_mouse, icon_refresh, list_card,
    page_card, page_frame, pressed_fill, scaled, selected_fill, status_badge, subtle_fill,
    surface_card, track_fill, type_body, type_label, type_small, type_title,
};
use exo_rpc::keyboard_layouts::{KeyCap, KeyKind, build_keyboard_layout, find_key};
use exo_rpc::{KeyboardReadReply, PeripheralCard};
use rune::{Cursor, El, SurfaceFit, col, el, row, text};

const DEVICE_CARD_H: f32 = 360.0;
const DEVICE_CARD_CHROME_H: f32 = 132.0;
const DEVICE_MEDIA_MAX_W: f32 = 480.0;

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

fn device_fallback_icon_name(kind: &str, role: Option<&str>) -> &'static str {
    match (kind, role) {
        ("mouse", _) => "mouse",
        ("keyboard", _) => "keyboard",
        ("controller", _) => "gamepad",
        (_, Some("input")) => "mic",
        _ => "headphones",
    }
}

fn device_fallback_icon(kind: &str, role: Option<&str>) -> El {
    let icon_el = match device_fallback_icon_name(kind, role) {
        "mouse" => icon_mouse(44.0, FG),
        "keyboard" => icon_keyboard(44.0, FG),
        "gamepad" => icon_gamepad(44.0, FG),
        "mic" => icon_mic(44.0, FG),
        _ => icon_headphones(44.0, FG),
    };
    el().size(104.0, 104.0)
        .radius(RADIUS_SHEET)
        .continuous_corners()
        .fill(BG)
        .border(1.0, card_border())
        .center()
        .child(icon_el)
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

fn device_card_status_line(dev: &PeripheralCard, s: &AppState) -> String {
    if let Some(ref port) = dev.port {
        match port.better.as_deref() {
            Some("free") => return "Move to a processor USB port for full speed".into(),
            Some("hub") => return "Plug straight into the PC instead of a hub".into(),
            _ => {}
        }
    }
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
                    return format!("{} · {vol}% volume", fmt.rate_khz());
                }
                if let Some(vol) = ep.volume {
                    return format!("{vol}% volume");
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
            if let Some(hz) = dev.polling_hz
                && hz > 0
            {
                return format!(
                    "{} Hz polling · DPI and profiles",
                    format_thousands(hz as usize)
                );
            }
            if let Some(short) = dev.port.as_ref().and_then(port_short) {
                return format!("{short} · DPI and polling");
            }
            "DPI, polling, and profiles".into()
        }
        "controller" => {
            if let Some(ref p) = s.pc.controller_ui.polling {
                return format!(
                    "{} Hz polling · Sticks and triggers",
                    format_thousands(p.rate.round() as usize)
                );
            }
            if let Some(hz) = dev.polling_hz
                && hz > 0
            {
                return format!("{} Hz · Sticks and triggers", format_thousands(hz as usize));
            }
            "Sticks, triggers, and game profiles".into()
        }
        _ => connection_label(dev.connection.as_deref()).to_string(),
    }
}

fn device_showcase_card_sized(
    dev: &PeripheralCard,
    s: &AppState,
    scale: f32,
    max_w: f32,
    max_h: f32,
) -> El {
    let img_url = if dev.kind == "audio" && dev.role.as_deref() != Some("input") {
        s.pc.device_images
            .get("audio:worn")
            .or_else(|| s.pc.device_images.get(&dev.id))
    } else {
        s.pc.device_images.get(&dev.id)
    };
    let img = img_url.and_then(|u| s.device_image(u, scale));
    let flight_id = format!("device-media-{}", dev.id);

    let media = if let Some(photo) = img {
        col().w_full().grow(1.0).min_h(0.0).center().child(
            el().w_full()
                .max_w(max_w)
                .h_full()
                .max_h(max_h)
                .matched(flight_id)
                .motion(SPRING_FLIGHT)
                .radius(exo_kit::nested_radius(RADIUS_PANEL, 1.0, 0.0))
                .pixels_fit(photo.pixels(), SurfaceFit::Fit),
        )
    } else {
        col().w_full().grow(1.0).min_h(0.0).center().child(
            el().matched(flight_id)
                .motion(SPRING_FLIGHT)
                .child(device_fallback_icon(&dev.kind, dev.role.as_deref())),
        )
    };

    let display_name = clean_device_name(dev, s);
    let sub = match dev.battery {
        Some(b) => format!(
            "{}% · {}",
            format_battery_pct(b),
            connection_label(dev.connection.as_deref())
        ),
        None => connection_label(dev.connection.as_deref()).to_string(),
    };

    let port_warn = dev.port.as_ref().and_then(|p| match p.better.as_deref() {
        Some("free") => Some("Plug into a motherboard USB port"),
        Some("hub") => Some("Plug in without the hub"),
        _ => None,
    });
    let status_line = device_card_status_line(dev, s);

    let kind_label = match (dev.kind.as_str(), dev.role.as_deref()) {
        ("mouse", _) => "Mouse",
        ("keyboard", _) => "Keyboard",
        ("controller", _) => "Controller",
        (_, Some("input")) => "Microphone",
        _ => "Audio",
    };

    let status_pill = row()
        .h(26.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(BG)
        .border(1.0, card_border())
        .child(el().size(6.0, 6.0).radius(RADIUS_PILL).fill(good()))
        .child(text(sub).font(type_small().features("'tnum' 1")).color(FG));

    let top_bar = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(text(kind_label).font(type_label()).color(fg_muted()))
        .child(status_pill);

    let dev_id = dev.id.clone();
    let is_mouse = dev.kind == "mouse";
    let is_kb = dev.kind == "keyboard" && dev.lab;
    let is_audio = dev.kind == "audio";
    let is_controller = dev.kind == "controller";
    amoled_card(RADIUS_PANEL)
        .key(format!("dev-card-{}", dev.id))
        .role("button")
        .label(display_name.clone())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .press_scale(ROW_PRESS_SCALE)
        .w_full()
        .h_full()
        .px(CARD_PAD_X)
        .py(CARD_PAD_Y)
        .gap(14.0)
        .clip_rounded(RADIUS_PANEL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_MOVE)
        .on_press(move |s: &mut AppState| {
            if is_mouse {
                s.open_mouse_page(dev_id.clone());
            } else if is_controller {
                s.pc.selected_device_id = Some(dev_id.clone());
                s.open_controller_page(dev_id.clone());
            } else if is_audio {
                s.pc.selected_device_id = Some(dev_id.clone());
                s.open_audio_device_page();
            } else {
                s.pc.selected_device_id = Some(dev_id.clone());
                if is_kb {
                    s.pc.keyboard_id = Some(dev_id.clone());
                    let needs_reload = s.pc.keyboard.as_ref().is_none_or(|k| !k.ok);
                    if needs_reload {
                        s.reload_keyboard();
                    }
                }
            }
        })
        .child(top_bar)
        .child(media)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(text(display_name).font(type_title()).color(FG).truncate())
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .gap(12.0)
                        .child(
                            col().grow(1.0).min_w(0.0).child(
                                text(status_line)
                                    .font(type_small())
                                    .color(fg_muted())
                                    .truncate(),
                            ),
                        )
                        .children(port_warn.map(|w| status_badge(w.into(), BadgeTone::Warn))),
                ),
        )
}

fn render_key_section(
    rows: &[Vec<KeyCap>],
    grow: f32,
    rt_on: bool,
    selected_key: Option<&str>,
) -> El {
    let key_h = 26.0_f32;
    let gap = 4.0_f32;
    let lbl_font = type_label();
    let mut section = col().grow(grow).min_w(0.0).gap(gap);
    for r in rows {
        let mut krow = row().w_full().gap(gap);
        for cap in r {
            if cap.kind == KeyKind::Gap {
                krow = krow.child(el().grow(cap.u).min_w(0.0).h(key_h));
                continue;
            }
            let is_selected = selected_key == Some(cap.id.as_str());
            let key_id = cap.id.clone();
            if cap.kind == KeyKind::LedBar {
                let mut bar = row()
                    .key(format!("kb-key-{}", cap.id))
                    .role("button")
                    .label(cap.label.clone())
                    .checked(is_selected)
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .grow(cap.u)
                    .min_w(0.0)
                    .h(key_h)
                    .px(6.0)
                    .radius(RADIUS_SMALL)
                    .center_y()
                    .justify_between()
                    .fill(if is_selected {
                        selected_fill()
                    } else {
                        subtle_fill()
                    })
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .border(1.0, if is_selected { FG } else { card_border() })
                    .motion(SPRING_QUICK)
                    .on_press(move |s: &mut AppState| s.toggle_keyboard_key(key_id.clone()));
                for idx in 0..10 {
                    let seg_c = if rt_on || idx < 6 {
                        good()
                    } else {
                        track_fill()
                    };
                    bar = bar.child(el().w(5.0).h(4.0).radius(RADIUS_PILL).fill(seg_c));
                }
                krow = krow.child(bar);
                continue;
            }

            let is_wasd = cap.kind == KeyKind::Wasd;
            let is_mod = matches!(cap.kind, KeyKind::Mod | KeyKind::Space);
            let fill = if is_selected {
                selected_fill()
            } else if is_wasd && rt_on {
                good().alpha(0.18)
            } else if is_mod {
                surface_card()
            } else {
                subtle_fill()
            };
            let border_c = if is_selected {
                FG
            } else if is_wasd && rt_on {
                good()
            } else {
                card_border()
            };
            let txt_c = if is_selected || !is_mod {
                FG
            } else {
                fg_muted()
            };
            krow = krow.child(
                col()
                    .key(format!("kb-key-{}", cap.id))
                    .role("button")
                    .label(cap.label.clone())
                    .checked(is_selected)
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .grow(cap.u)
                    .min_w(0.0)
                    .h(key_h)
                    .px(2.0)
                    .radius(RADIUS_SMALL)
                    .center()
                    .fill(fill)
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .border(1.0, border_c)
                    .motion(SPRING_QUICK)
                    .on_press(move |s: &mut AppState| s.toggle_keyboard_key(key_id.clone()))
                    .child(
                        text(cap.label.clone())
                            .font(lbl_font)
                            .color(txt_c)
                            .truncate(),
                    ),
            );
        }
        section = section.child(krow);
    }
    section
}

fn format_backup_time(iso: &str) -> String {
    format_local_datetime(iso)
}

fn kb_tag(label: String, tone: BadgeTone) -> El {
    status_badge(label, tone)
}

fn wooting_key_map_panel(s: &AppState, dev: &PeripheralCard, kb: &KeyboardReadReply) -> El {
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
        .gap(10.0)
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
    let mut tags = row().w_full().flex_wrap().gap(6.0);
    if let Some(ref pname) = active_prof {
        tags = tags.child(kb_tag(pname.clone(), BadgeTone::Neutral));
    }
    if let Some(a) = kb.actuation_mm {
        tags = tags.child(kb_tag(format!("Actuation {a:.1} mm"), BadgeTone::Neutral));
    }
    if kb.has_rapid_trigger
        && let Some(rt) = kb.rapid_trigger
    {
        let lbl = if rt {
            match kb.rapid_trigger_mm {
                Some(mm) => format!("Rapid Trigger {mm:.2} mm"),
                None => "Rapid Trigger On".into(),
            }
        } else {
            "Rapid Trigger Off".into()
        };
        tags = tags.child(kb_tag(
            lbl,
            if rt {
                BadgeTone::Good
            } else {
                BadgeTone::Neutral
            },
        ));
    }
    if let Some(tach) = kb.tachyon {
        let lbl = if tach {
            format!(
                "Tachyon · {} Hz",
                format_thousands(kb.max_scan_hz.unwrap_or(1000).max(0) as usize)
            )
        } else {
            "Tachyon Off".into()
        };
        tags = tags.child(kb_tag(lbl, BadgeTone::Neutral));
    }
    if kb.has_rgb
        && let Some(rgb) = kb.rgb_brightness
    {
        tags = tags.child(kb_tag(format!("Brightness {rgb}%"), BadgeTone::Neutral));
    }

    let travel_bar = kb.actuation_mm.map(|a| {
        let ratio = if max_act > min_act {
            ((a - min_act) / (max_act - min_act)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        row()
            .w_full()
            .gap(10.0)
            .center_y()
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .h(6.0)
                    .radius(RADIUS_PILL)
                    .clip_rounded(RADIUS_PILL)
                    .fill(track_fill())
                    .child(
                        el().grow(ratio.max(0.005))
                            .h(6.0)
                            .fill(FG)
                            .motion(SPRING_MOVE),
                    )
                    .child(
                        el().grow((1.0 - ratio).max(0.005))
                            .h(6.0)
                            .motion(SPRING_MOVE),
                    ),
            )
            .child(
                text(format!("{min_act:.1}–{max_act:.1} mm"))
                    .font(type_label())
                    .color(fg_faint()),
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

    let mut note_el = col().w_full().min_w(0.0).min_h(scaled(34.0)).child(
        text(note_copy)
            .font(type_small())
            .color(fg_muted())
            .w_full()
            .wrap(),
    );
    if selected_cap.is_some() {
        note_el = note_el.key("kb-key-inspect");
    }

    page_card(Some("Keyboard map"), None)
        .key("kb-matrix")
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(
                    col()
                        .w_full()
                        .padding(12.0)
                        .radius(RADIUS_CARD)
                        .fill(surface_card())
                        .border(1.0, card_border())
                        .child(sections),
                )
                .child(tags)
                .children(travel_bar)
                .child(note_el),
        )
}

fn wooting_keyboard_page(
    s: &AppState,
    dev: &PeripheralCard,
    display_name: String,
    status_line: String,
    scale: f32,
) -> El {
    let kb_opt = s.pc.keyboard.as_ref().filter(|k| k.ok);
    let hero_img =
        s.pc.device_images
            .get(&dev.id)
            .and_then(|u| s.device_image(u, scale));
    let media = device_hero_media(
        hero_img,
        icon_keyboard(56.0, fg_faint()),
        Some(format!("device-media-{}", dev.id)),
    );

    let mut stats = Vec::new();
    if let Some(kb) = kb_opt {
        if let Some(p) = kb.profiles.iter().find(|p| p.index == kb.active_profile) {
            stats.push(("Profile", p.name.clone()));
        }
        if let Some(a) = kb.actuation_mm {
            stats.push(("Actuation", format!("{a:.1} mm")));
        }
        if kb.has_rapid_trigger
            && let Some(rt) = kb.rapid_trigger
        {
            let v = if !rt {
                "Off".into()
            } else if let Some(mm) = kb.rapid_trigger_mm {
                format!("{mm:.2} mm")
            } else {
                "On".into()
            };
            stats.push(("Rapid Trigger", v));
        }
        if let Some(hz) = kb.max_scan_hz
            && hz > 0
        {
            stats.push(("Scan rate", format!("{} Hz", format_thousands(hz as usize))));
        }
        if let Some(ref fw) = kb.firmware
            && !fw.is_empty()
        {
            stats.push(("Firmware", fw.clone()));
        }
        if let Some(ref lay) = kb.layout
            && !lay.is_empty()
        {
            stats.push(("Layout", lay.clone()));
        }
    }

    let mut col_a = Vec::new();
    let mut col_b = Vec::new();

    if let Some(kb) = kb_opt {
        let min_act = kb.min_actuation_mm.unwrap_or(0.1);
        let max_act = kb.max_actuation_mm.unwrap_or(4.0);
        let act = kb.actuation_mm.unwrap_or(min_act).clamp(min_act, max_act);
        let rt_on = kb.has_rapid_trigger && kb.rapid_trigger.unwrap_or(false);
        let rt_mm = kb.rapid_trigger_mm.unwrap_or(0.15).clamp(0.10, 2.35);
        let rgb = kb.rgb_brightness.unwrap_or(100).clamp(0, 100);
        let can_write = kb.can_write;

        if s.pc.keyboard_error.is_some() {
            col_a.push(
                list_card(
                    None,
                    None,
                    vec![device_row(
                        "Keyboard change didn’t apply",
                        None,
                        Some("Close Wootility if it’s open, then re-read the keyboard.".into()),
                        Some(
                            Btn::secondary("kb-reread", "Re-read")
                                .on_press(|s: &mut AppState| s.reload_keyboard()),
                        ),
                    )],
                )
                .key("kb-write-error"),
            );
        }

        if !can_write {
            col_a.push(
                page_card(None, None).key("kb-readonly-banner").child(
                    text(
                        kb.message
                            .clone()
                            .unwrap_or_else(|| "Read-only mode — close Wootility to edit.".into()),
                    )
                    .font(type_small())
                    .color(fg_muted())
                    .w_full()
                    .wrap(),
                ),
            );
        }

        if !kb.profiles.is_empty() {
            let tabs = chip_row(kb.profiles.iter().map(|p| {
                let idx = p.index;
                let active = kb.active_profile == idx;
                let key = match idx {
                    0 => "kb-prof-0",
                    1 => "kb-prof-1",
                    2 => "kb-prof-2",
                    _ => "kb-prof-3",
                };
                let chip = Chip::new(key, format!("P{} · {}", idx + 1, p.name), active)
                    .aria_label(format!("Profile {}: {}", idx + 1, p.name));
                if active {
                    chip.build()
                } else {
                    chip.on_press(move |s: &mut AppState| s.switch_keyboard_profile(idx))
                }
            }));
            col_a.push(device_panel(
                "Profiles",
                vec![
                    ListRow::new("Profiles saved on the keyboard")
                        .detail(Some("Switch the profile saved on the keyboard"))
                        .build_stacked(tabs),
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
                180.0,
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
            let act_slider = exo_kit::slider_range(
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
            let act_readout = Btn::quiet("kb-act-up", format!("{act:.1} mm"))
                .compact()
                .aria_label(format!("Increase actuation point, currently {act:.1} mm"))
                .disabled(!can_write)
                .on_press(move |s: &mut AppState| {
                    s.update_keyboard_settings(
                        Some((act + 0.1).min(max_act)),
                        None,
                        None,
                        None,
                        None,
                    );
                });

            let presets: &[(f64, &str)] = if min_act >= 1.0 {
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
            let preset_row = chip_row(presets.iter().map(|&(val, lbl)| {
                let on = (act - val).abs() < 0.05;
                Chip::new(format!("kb-act-p-{lbl}"), lbl, on)
                    .disabled(!can_write)
                    .on_press(move |s: &mut AppState| {
                        s.update_keyboard_settings(Some(val), None, None, None, None);
                    })
            }));

            col_a.push(device_panel(
                "Actuation",
                vec![
                    device_row(
                        "Actuation point",
                        None,
                        None,
                        Some(
                            row()
                                .gap(ROW_CONTROL_GAP)
                                .center_y()
                                .child(act_slider)
                                .child(act_readout),
                        ),
                    ),
                    ListRow::new("Presets")
                        .detail(Some("Instant global travel presets"))
                        .build_stacked(preset_row),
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
                    180.0,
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
                let rt_slider = exo_kit::slider_range(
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
                let rt_readout = Btn::quiet("kb-rt-up", format!("{rt_mm:.2} mm"))
                    .compact()
                    .aria_label(format!(
                        "Increase Rapid Trigger sensitivity, currently {rt_mm:.2} mm"
                    ))
                    .disabled(!can_write)
                    .on_press(move |s: &mut AppState| {
                        s.update_keyboard_settings(
                            None,
                            None,
                            Some((rt_mm + 0.05).min(2.35)),
                            None,
                            None,
                        );
                    });
                rt_rows.push(device_row(
                    "Sensitivity",
                    None,
                    None,
                    Some(
                        row()
                            .gap(ROW_CONTROL_GAP)
                            .center_y()
                            .child(rt_slider)
                            .child(rt_readout),
                    ),
                ));
            }
            col_a.push(device_panel("Rapid Trigger", rt_rows));
        }

        if kb.has_rgb && kb.rgb_brightness.is_some() {
            let rgb_slider = release_slider(
                s,
                "kb-rgb-slider",
                "RGB brightness",
                160.0,
                rgb as f32 / 100.0,
                !can_write,
                |s: &mut AppState, r| {
                    let stepped = ((r * 20.0).round() as i32 * 5).clamp(0, 100);
                    s.update_keyboard_settings(None, None, None, None, Some(stepped));
                },
            );
            let rgb_slider = exo_kit::slider_range(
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
            let rgb_down = Btn::quiet("kb-rgb-down", "−")
                .compact()
                .aria_label("Decrease RGB brightness")
                .disabled(!can_write)
                .on_press(move |s: &mut AppState| {
                    s.update_keyboard_settings(None, None, None, None, Some((rgb - 5).max(0)));
                });
            let rgb_up = Btn::quiet("kb-rgb-up", format!("{rgb}%"))
                .compact()
                .aria_label(format!("Increase RGB brightness, currently {rgb}%"))
                .disabled(!can_write)
                .on_press(move |s: &mut AppState| {
                    s.update_keyboard_settings(None, None, None, None, Some((rgb + 5).min(100)));
                });
            col_a.push(device_panel(
                "Lighting",
                vec![device_row(
                    "RGB brightness",
                    None,
                    None,
                    Some(
                        row()
                            .gap(ROW_CONTROL_GAP)
                            .center_y()
                            .child(rgb_down)
                            .child(rgb_slider)
                            .child(rgb_up),
                    ),
                )],
            ));
        }

        col_b.push(wooting_key_map_panel(s, dev, kb));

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
                Some(status_badge(badge, BadgeTone::Neutral)),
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
                Btn::secondary(
                    "kb-open-wootility",
                    if kb.wootility_installed {
                        "Open Wootility"
                    } else {
                        "Wootility Web"
                    },
                )
                .icon(icon_external(14.0, FG))
                .on_press(|s: &mut AppState| s.open_keyboard_app()),
            ),
        ));
        col_b.push(device_panel("Performance", perf_rows));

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
            backup_rows.push(
                col().w_full().px(ROW_PAD_X).py(ROW_PAD_Y).child(
                    text("No backups saved yet. A safety backup is created automatically before Exo writes settings.")
                        .font(type_small())
                        .color(fg_muted())
                        .w_full()
                        .wrap(),
                ),
            );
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
                        .control(
                            Btn::secondary(key, "Restore")
                                .disabled(!can_write)
                                .on_press(move |s: &mut AppState| {
                                    s.restore_keyboard_backup(fname.clone());
                                }),
                        )
                        .build(),
                );
            }
        }
        col_b.push(device_panel("Backups", backup_rows));
    } else if s.pc.keyboard.is_some() || s.pc.keyboard_error.is_some() {
        col_a.push(
            device_panel(
                "Keyboard",
                vec![device_row(
                    "Couldn’t read keyboard",
                    None,
                    Some("Check that your Wooting keyboard is connected, then try again.".into()),
                    Some(
                        Btn::secondary("kb-retry", "Try again")
                            .on_press(|s: &mut AppState| s.reload_keyboard()),
                    ),
                )],
            )
            .key("kb-error-card"),
        );
    } else {
        col_a.push(
            page_card(None, None).child(
                text("Reading keyboard…")
                    .font(type_body())
                    .color(fg_muted()),
            ),
        );
    }

    device_page_shell_columns_no_rescan(
        DevicePageHeader {
            key: "room-devices-detail",
            name: kb_opt.and_then(|k| k.model.clone()).unwrap_or(display_name),
            status: status_line,
            media,
            stats,
            credit: Some("Connected directly to the Wooting keyboard"),
        },
        col_a,
        col_b,
        |s| s.pc.selected_device_id = None,
    )
}

pub(crate) fn devices_room(s: &AppState, scale: f32) -> El {
    if s.pc.mouse_panel_open {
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
                    Btn::secondary("mouse-panel-retry", "Try again")
                        .on_press(|s: &mut AppState| s.retry_mouse_panel()),
                ],
            ));
        } else if s.pc.mouse_panel_loading {
            slot = slot.child(
                text("Looking for your mouse…")
                    .font(type_body())
                    .color(fg_muted()),
            );
        }

        return page_frame("Mouse")
            .key("room-devices-mouse")
            .scrollable(false)
            .leading(
                Btn::quiet("dev-back", "Devices")
                    .icon(icon_chevron_left(14.0, FG))
                    .on_press(|s: &mut AppState| s.close_mouse_panel()),
            )
            .child(slot)
            .build();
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
        let status_line = match dev.battery {
            Some(b) => format!(
                "{} · {}%",
                connection_label(dev.connection.as_deref()),
                format_battery_pct(b)
            ),
            None => connection_label(dev.connection.as_deref()).to_string(),
        };

        if dev.kind == "mouse" {
            return crate::devices_mouse::mouse_page(s, dev, display_name, status_line, scale);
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
            return crate::devices_audio::audio_page(
                s,
                output,
                mic,
                display_name,
                status_line,
                scale,
            );
        }

        if dev.kind == "controller" && dev.lab {
            return crate::devices_controller::controller_page(
                s,
                dev,
                display_name,
                status_line,
                scale,
            );
        }

        if dev.kind == "keyboard" && dev.lab {
            return wooting_keyboard_page(s, dev, display_name, status_line, scale);
        }

        let media = device_hero_media(
            s.pc.device_images
                .get(&dev.id)
                .and_then(|u| s.device_image(u, scale)),
            device_fallback_icon(&dev.kind, dev.role.as_deref()),
            Some(format!("device-media-{}", dev.id)),
        );
        let mut stats = Vec::new();
        if let Some(b) = dev.battery {
            stats.push(("Battery", format!("{}%", format_battery_pct(b))));
        }
        if let Some(hz) = dev.polling_hz {
            stats.push(("Polling", format!("{hz} Hz")));
        }
        if let Some(ref port) = dev.port
            && let Some(short) = port_short(port)
        {
            stats.push(("Port", short));
        }

        let mut detail_rows = vec![device_row(
            "Connection",
            None,
            None,
            Some(status_badge(
                connection_label(dev.connection.as_deref()).into(),
                BadgeTone::Neutral,
            )),
        )];
        if let Some(b) = dev.battery {
            let pct = format_battery_pct(b);
            detail_rows.push(device_row(
                "Battery",
                None,
                None,
                Some(status_badge(
                    format!("{pct}%"),
                    if pct <= 20 {
                        BadgeTone::Warn
                    } else {
                        BadgeTone::Good
                    },
                )),
            ));
        }
        if let Some(hz) = dev.polling_hz {
            detail_rows.push(device_row(
                "Polling rate",
                None,
                None,
                Some(status_badge(format!("{hz} Hz"), BadgeTone::Neutral)),
            ));
        }
        if let Some(ref port) = dev.port {
            let good_port = port.r#where.as_deref() == Some("cpu") && port.hubs == 0;
            detail_rows.push(device_row(
                "USB port",
                None,
                None,
                Some(status_badge(
                    port_words(port),
                    if good_port {
                        BadgeTone::Good
                    } else {
                        BadgeTone::Neutral
                    },
                )),
            ));
        }

        return device_page_shell(
            DevicePageHeader {
                key: "room-devices-detail",
                name: display_name,
                status: status_line,
                media,
                stats,
                credit: None,
            },
            vec![device_panel("Details", detail_rows)],
            |s: &mut AppState| s.pc.selected_device_id = None,
        );
    }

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

    let cols = 2;
    let row_h = scaled(DEVICE_CARD_H);
    let mut grid = col().key("dev-grid").w_full().gap(CARD_GAP);
    for (row_idx, chunk) in ordered.chunks(cols).enumerate() {
        let mut r = row()
            .key(format!("dev-grid-row-{row_idx}"))
            .w_full()
            .h(row_h)
            .gap(CARD_GAP);
        for dev in chunk {
            r = r.child(
                el().key(format!("dev-grid-slot-{}", dev.id))
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .child(device_showcase_card_sized(
                        dev,
                        s,
                        scale,
                        DEVICE_MEDIA_MAX_W,
                        row_h - scaled(DEVICE_CARD_CHROME_H),
                    )),
            );
        }
        for empty_idx in chunk.len()..cols {
            r = r.child(
                el().key(format!("dev-grid-spacer-{row_idx}-{empty_idx}"))
                    .w(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full(),
            );
        }
        grid = grid.child(r);
    }

    let mut body = Vec::new();
    if s.pc.devices_error.is_some() && !s.pc.devices_loading && !devices.is_empty() {
        body.push(
            list_card(
                None,
                None,
                vec![
                    ListRow::new("Couldn’t refresh devices")
                        .detail(Some("Showing the last devices Exo found."))
                        .error(Some("Check your connections and try again."))
                        .control(
                            Btn::secondary("devices-retry", "Try again")
                                .on_press(|s: &mut AppState| s.load_pc_devices()),
                        )
                        .build(),
                ],
            )
            .key("devices-error-banner"),
        );
    }

    if devices.is_empty() {
        let empty_body = if s.pc.devices_loading {
            empty_state(
                "Scanning connected devices…",
                Some("Looking for connected mice, keyboards, audio gear, and controllers."),
                None,
                EmptyTone::Neutral,
                Vec::new(),
            )
        } else if s.pc.devices_error.is_some() {
            empty_state(
                "Couldn’t load devices",
                Some("Exo couldn’t read your connected devices. Try again."),
                None,
                EmptyTone::Error,
                vec![
                    Btn::secondary("devices-retry", "Try again")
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
                    Btn::secondary("devices-retry", "Scan again")
                        .on_press(|s: &mut AppState| s.load_pc_devices()),
                ],
            )
        };
        body.push(
            amoled_card(RADIUS_PANEL)
                .w_full()
                .grow(1.0)
                .center()
                .child(empty_body),
        );
    } else {
        body.push(grid);
    }

    page_frame("Devices")
        .key("room-devices")
        .action(
            Btn::secondary("dev-rescan", "Rescan")
                .aria_label("Rescan devices")
                .icon(icon_refresh(14.0, FG))
                .busy(s.pc.devices_loading)
                .on_press(|s: &mut AppState| s.load_pc_devices()),
        )
        .children(body)
        .build()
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

    fn render_devices_proof_inner() {
        use crate::devices_audio::AudioEqUiState;
        use crate::devices_controller::ControllerLabState;
        use crate::shell;
        use crate::state::Room;
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        use rune::{Env, Runtime};

        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

        let mut capture = |name: &str, (w, h): (u32, u32), s: AppState| {
            let mut rt = Runtime::new(s, shell::view, (w as f32, h as f32), Env::new(true, 1.0));
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(rune::GlassPolicy::Glass);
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
                .expect("save proof png");
        };

        let base_state = |selected: Option<&str>| {
            let mut s = AppState::default();
            s.switch_room(Room::Devices);
            s.pc.selected_device_id = selected.map(str::to_string);
            s
        };

        let audio_state = || {
            let mut s = base_state(Some("dev:out"));
            s.pc.audio_ui = AudioEqUiState::demo();
            s.pc.audio_ui.system_eq_disclosure_open = true;
            s.pc.audio_ui.eq_row_error = Some((
                "headphone".into(),
                "This long description checks that wrapping rows on Devices > Audio never collide with right-hand controls at 1920x1080 or 1280x800."
                    .into(),
            ));
            s
        };

        let controller_state = || {
            let mut s = base_state(Some("dev:pad"));
            s.pc.controller_ui = ControllerLabState::demo();
            s.pc.controller_ui.pad_settings_error = Some(
                "Couldn’t update vibration on the controller. Check the cable and try again."
                    .into(),
            );
            s.pc.controller_ui.pad_settings_error_row = Some("vibration".into());
            s
        };

        let mouse_state = || {
            let mut s = base_state(Some("dev:mouse"));
            s.pc.mouse_ui.dirty_flash = true;
            s.pc.mouse_ui.write_error = Some(
                "Couldn’t save your mouse profiles because the wireless receiver was busy. Wait a moment and try saving again."
                    .into(),
            );
            s
        };

        let keyboard_state = || base_state(Some("dev:wooting"));

        for (tag, dims) in [("1920x1080", (1920, 1080)), ("1280x800", (1280, 800))] {
            capture(&format!("devices-grid-{tag}.png"), dims, base_state(None));
            capture(&format!("devices-audio-{tag}.png"), dims, audio_state());
            capture(
                &format!("devices-controller-{tag}.png"),
                dims,
                controller_state(),
            );
            capture(&format!("devices-mouse-{tag}.png"), dims, mouse_state());
            capture(
                &format!("devices-keyboard-{tag}.png"),
                dims,
                keyboard_state(),
            );
        }

        let mut modal_state = controller_state();
        modal_state.open_profile_editor(None);
        capture(
            "devices-controller-modal-1280x800.png",
            (1280, 800),
            modal_state,
        );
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
