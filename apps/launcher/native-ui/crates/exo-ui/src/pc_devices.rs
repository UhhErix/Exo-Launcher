use crate::devices_audio::{format_local_datetime, format_thousands, port_term, port_words};
use crate::devices_stage::{
    DetailPage, Section, detail_page, detail_section, device_row, device_switch_press, footnote,
    note_row, port_advice, port_advice_row, row_below, segmented, slider_width, status_line,
    value_words, viewport,
};
use crate::shell::release_slider;
use crate::state::{AppState, HostStatus};
use exo_kit::{
    BG, Btn, CONTROL_GAP, DETAIL_KEYMAP_WEIGHT, DETAIL_SECTIONS_TOP, DETAIL_TITLE_LINES,
    DETAIL_TOP, DEVICE_ADVICE_GAP, DEVICE_ADVICE_W, DEVICE_CATEGORY_LH, DEVICE_CHEVRON,
    DEVICE_EMPTY_MIN_H, DEVICE_FIGURE_DROP, DEVICE_FIGURE_LH, DEVICE_HEADER_BOTTOM,
    DEVICE_IDENTITY_MIN_W, DEVICE_IDENTITY_SHARE, DEVICE_LIST_TOP, DEVICE_MEDIUM_W,
    DEVICE_NAME_GAP, DEVICE_NAME_LH, DEVICE_ROW_PAD_Y, DEVICE_SKELETON_ROWS, DEVICE_STATUS_GAP,
    DEVICE_TRAILING_GAP, DEVICE_TRAILING_W, DEVICE_WIDE_W, EmptyTone, FG, IconBtn, KEY_LED_H,
    KEY_LED_W, KEY_NOTE_MIN_H, KEYCAP_GAP, KEYCAP_H, LABEL_VALUE_GAP, ListRow, LiveMetric,
    METRIC_LIST_DETAIL_GAP, MOTION_IN, MOTION_OUT, Metric, PAGE_BOTTOM, PAGE_X, PRESS_SCALE,
    PRIMARY_FG, RADIUS_PILL, RADIUS_SMALL, RADIUS_TAG, SKELETON_CATEGORY, SKELETON_FIGURE,
    SKELETON_LABEL, SKELETON_NAME, SKELETON_STATUS, SPINNER_ROW, STATUS_ROW_H, Segmented, Tone,
    back_pill, empty_state, fg_secondary, fg_tertiary, focus_rings, hover_fill, icon_chevron_right,
    icon_external, icon_heart, icon_refresh, open_list, open_row, page_frame, placeholder_fill,
    popover_surface, popover_transition_for, pressed_fill, progress_bar_fill, scaled,
    segment_selected, slider_range, slider_with_value, spinner, track_fill, type_body,
    type_control, type_detail, type_label, type_section, type_title, value_field,
};
use exo_rpc::keyboard_layouts::{KeyCap, KeyKind, build_keyboard_layout, find_key};
use exo_rpc::{KeyboardReadReply, PeripheralCard};
use rune::{Align, Cursor, El, Side, TextStyle, col, el, row, text};

fn connection_parts(conn: Option<&str>) -> (&'static str, Option<&'static str>) {
    match conn.unwrap_or("") {
        "usb" => ("Wired", Some("USB")),
        "wireless" => ("Wireless", None),
        "bluetooth" => ("Wireless", Some("Bluetooth")),
        "jack" => ("Wired", Some("3.5 mm")),
        "hdmi" => ("Wired", Some("HDMI")),
        "" => ("Wired", None),
        _ => ("Connected", None),
    }
}

fn joined(how: &str, detail: Option<&str>) -> String {
    detail.map_or_else(|| how.to_string(), |detail| format!("{how} · {detail}"))
}

fn port_state(port: &exo_rpc::PeripheralPort) -> Option<&'static str> {
    let term = port_term(port)?;
    let notable = port.hubs > 0
        || matches!(port.r#where.as_deref(), Some("dock" | "bluetooth"))
        || port_advice(port).is_some();
    notable.then_some(match term {
        "Processor USB" => "processor USB",
        "Chipset USB" => "chipset USB",
        "Add-in card USB" => "add-in card USB",
        "Through a hub" => "through a hub",
        "Through a dock" => "through a dock",
        other => other,
    })
}

pub(crate) fn connection_line(dev: &PeripheralCard) -> String {
    let (how, detail) = connection_parts(dev.connection.as_deref());
    joined(how, dev.port.as_ref().and_then(port_state).or(detail))
}

fn is_input(dev: &PeripheralCard) -> bool {
    dev.role.as_deref() == Some("input")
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

pub(crate) fn kind_label(dev: &PeripheralCard) -> &'static str {
    match dev.kind.as_str() {
        "mouse" => "Mouse",
        "keyboard" => "Keyboard",
        "controller" => "Controller",
        _ if is_input(dev) => "Microphone",
        _ if matches!(dev.model.as_deref(), Some("speakers" | "monitor")) => "Speakers",
        _ => "Headphones",
    }
}

const FIGURES: usize = 3;

struct Figure {
    label: &'static str,
    value: String,
    unit: String,
}

impl Figure {
    fn new(label: &'static str, value: impl Into<String>, unit: impl Into<String>) -> Self {
        Self {
            label,
            value: value.into(),
            unit: unit.into(),
        }
    }
}

fn mouse_figures(s: &AppState, dev: &PeripheralCard) -> [Option<Figure>; FIGURES] {
    let sample = (s.status == HostStatus::Standalone)
        .then(|| s.pc.mouse_ui.sample_for(&dev.name))
        .flatten();
    let battery = sample
        .and_then(|m| m.battery_pct.map(i32::from))
        .or_else(|| dev.battery.map(format_battery_pct));
    let polling = sample
        .map(|m| usize::from(m.config.polling_hz))
        .or_else(|| dev.polling_hz.filter(|hz| *hz > 0).map(|hz| hz as usize));
    [
        battery.map(|pct| Figure::new("Battery", pct.to_string(), "%")),
        sample.map(|m| {
            Figure::new(
                "Sensitivity",
                format_thousands(m.config.active_dpi() as usize),
                "DPI",
            )
        }),
        polling.map(|hz| Figure::new("Polling", format_thousands(hz), "Hz")),
    ]
}

fn keyboard_figures(s: &AppState, dev: &PeripheralCard) -> [Option<Figure>; FIGURES] {
    let read = s.pc.keyboard.as_ref().filter(|k| {
        k.ok && dev.lab
            && s.pc
                .keyboard_id
                .as_deref()
                .is_none_or(|id| id == dev.id.as_str())
    });
    let Some(kb) = read else {
        return [None, None, None];
    };
    let rapid = kb
        .has_rapid_trigger
        .then_some(kb.rapid_trigger)
        .flatten()
        .map(|on| match (on, kb.rapid_trigger_mm) {
            (true, Some(mm)) => Figure::new("Rapid Trigger", format!("{mm:.2}"), "mm"),
            (true, None) => Figure::new("Rapid Trigger", "On", ""),
            (false, _) => Figure::new("Rapid Trigger", "Off", ""),
        });
    [
        kb.actuation_mm
            .map(|mm| Figure::new("Actuation", format!("{mm:.1}"), "mm")),
        rapid,
        kb.max_scan_hz
            .filter(|hz| *hz > 0)
            .map(|hz| Figure::new("Polling", format_thousands(hz as usize), "Hz")),
    ]
}

fn audio_figures(s: &AppState, dev: &PeripheralCard) -> [Option<Figure>; FIGURES] {
    let input = is_input(dev);
    let read = if input {
        s.pc.audio_mic_id.as_deref()
    } else {
        s.pc.audio_output_id.as_deref()
    };
    if read.is_some_and(|id| id != dev.id) {
        return [None, None, None];
    }
    let audio = s.pc.audio.as_ref();
    let shown = audio.and_then(|a| {
        if input {
            a.mic.as_ref()
        } else {
            a.output.as_ref()
        }
    });
    let level = shown.and_then(|ep| ep.volume).map(|v| {
        let label = if input { "Level" } else { "Volume" };
        Figure::new(label, v.to_string(), "%")
    });
    let rate = shown.and_then(|ep| ep.format.as_ref()).map(|fmt| {
        let words = fmt.rate_khz();
        let (value, unit) = words.split_once(' ').unwrap_or((words.as_str(), ""));
        Figure::new("Sample rate", value, unit)
    });
    let equalizer = (!input)
        .then(|| s.pc.audio_ui.eq.as_ref().and_then(equalizer_state))
        .flatten()
        .map(|state| Figure::new("Equalizer", state, ""));
    [level, rate, equalizer]
}

pub(crate) fn exo_voice_mode(voice: &exo_rpc::AudioVoiceInfo) -> Option<&'static str> {
    match voice.noise.as_str() {
        "exo" | "ai" => Some("Exo Voice"),
        "standard" => Some("Discord standard"),
        "off" => Some("Off"),
        _ => None,
    }
}

pub(crate) fn equalizer_state(eq: &exo_rpc::EqStateReply) -> Option<&'static str> {
    let apo = &eq.apo;
    if !apo.system_eq_enabled && !(apo.installed && apo.native_available) {
        return None;
    }
    let playing = apo.system_eq_enabled
        && apo.on_output
        && !apo.restart
        && !apo.effects_off
        && !apo.needs_reenable
        && !eq.comparing;
    if !playing {
        return Some("Off");
    }
    let sound = eq
        .playing
        .as_ref()
        .and_then(|p| p.sound.as_deref())
        .unwrap_or(eq.sound.as_str());
    let shapes = eq.headphone.is_some() || !matches!(sound, "" | "flat");
    Some(if shapes { "On" } else { "Flat" })
}

pub(crate) struct ControllerReading {
    pub battery: Option<i32>,
    pub charging: Option<bool>,
    pub polling: Option<usize>,
    pub measured: Option<bool>,
}

pub(crate) fn controller_reading(s: &AppState, dev: &PeripheralCard) -> ControllerReading {
    let ui = &s.pc.controller_ui;
    let live = ui.live.as_ref().filter(|live| live.id == dev.id);
    let measure = ui
        .polling
        .as_ref()
        .filter(|_| ui.polling_id.as_deref() == Some(dev.id.as_str()));
    ControllerReading {
        battery: dev
            .battery
            .map(format_battery_pct)
            .or_else(|| live.and_then(|live| live.battery)),
        charging: live.map(|live| live.charging),
        polling: measure
            .map(|p| p.rate.round() as usize)
            .or_else(|| dev.polling_hz.filter(|hz| *hz > 0).map(|hz| hz as usize)),
        measured: measure.map(|p| !p.changes),
    }
}

fn controller_figures(s: &AppState, dev: &PeripheralCard) -> [Option<Figure>; FIGURES] {
    let reading = controller_reading(s, dev);
    [
        reading
            .battery
            .map(|pct| Figure::new("Battery", pct.to_string(), "%")),
        reading
            .polling
            .map(|hz| Figure::new("Polling", format_thousands(hz), "Hz")),
        None,
    ]
}

fn device_figures(s: &AppState, dev: &PeripheralCard) -> Option<[Option<Figure>; FIGURES]> {
    let figures = match dev.kind.as_str() {
        "mouse" => mouse_figures(s, dev),
        "keyboard" => keyboard_figures(s, dev),
        "audio" => audio_figures(s, dev),
        "controller" => controller_figures(s, dev),
        _ => return None,
    };
    figures.iter().any(Option::is_some).then_some(figures)
}

impl AppState {
    pub(crate) fn device_figure(&self, id: &str, slot: usize) -> LiveMetric {
        self.pc
            .device_figures
            .borrow_mut()
            .entry((id.to_owned(), slot))
            .or_insert_with(|| LiveMetric::compact(""))
            .clone()
    }
}

fn open_device(s: &mut AppState, id: String) {
    let Some((kind, lab, input)) =
        s.pc.devices
            .as_ref()
            .and_then(|list| list.devices.iter().find(|d| d.id == id))
            .map(|d| (d.kind.clone(), d.lab, is_input(d)))
    else {
        return;
    };
    s.pc.advice_for = None;
    match kind.as_str() {
        "mouse" => s.open_mouse_page(id),
        "controller" => {
            s.pc.selected_device_id = Some(id.clone());
            s.open_controller_page(id);
        }
        "audio" => {
            s.use_audio_endpoint(&id, input);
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

fn wooting_key_map(s: &AppState, dev: &PeripheralCard, kb: &KeyboardReadReply) -> Section {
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
            "Tachyon off".into()
        });
    }
    if kb.has_rgb
        && let Some(rgb) = kb.rgb_brightness
    {
        facts.push(format!("RGB brightness {rgb}%"));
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
        None => "Click any key to inspect its settings. The actuation setting applies to every key; open Wootility for per-key Rapid Trigger, key mapping, and lighting.".to_string(),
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
                "{prefix} uses {prof} for every key ({mm_text}{rt_text}). Open Wootility for per-key Rapid Trigger and key mapping."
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

fn keyboard_alerts(s: &AppState, kb: &KeyboardReadReply) -> Vec<El> {
    let mut alerts = Vec::new();
    if s.pc.keyboard_error.is_some() {
        alerts.push(
            ListRow::new("Keyboard change didn’t apply")
                .key("kb-write-error")
                .error(Some(
                    "Close Wootility if it’s open, then read the keyboard again.",
                ))
                .control(
                    Btn::quiet("kb-reread", "Read again")
                        .on_press(|s: &mut AppState| s.reload_keyboard()),
                )
                .build(),
        );
    }
    if !kb.can_write {
        alerts.push(
            note_row(
                kb.message
                    .clone()
                    .unwrap_or_else(|| "Read-only mode — close Wootility to edit.".into()),
            )
            .key("kb-readonly-banner"),
        );
    }
    alerts
}

fn wooting_sections(s: &AppState, dev: &PeripheralCard, kb: &KeyboardReadReply) -> Vec<Section> {
    let min_act = kb.min_actuation_mm.unwrap_or(0.1);
    let max_act = kb.max_actuation_mm.unwrap_or(4.0);
    let act = kb.actuation_mm.unwrap_or(min_act).clamp(min_act, max_act);
    let rt_on = kb.has_rapid_trigger && kb.rapid_trigger.unwrap_or(false);
    let rt_mm = kb.rapid_trigger_mm.unwrap_or(0.15).clamp(0.10, 2.35);
    let rgb = kb.rgb_brightness.unwrap_or(100).clamp(0, 100);
    let can_write = kb.can_write;
    let track_w = slider_width(s);
    let mut out = Vec::new();

    if !kb.profiles.is_empty() {
        let active = kb.active_profile;
        let mut control = Segmented::new(
            "kb-prof",
            "Profiles saved on the keyboard",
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
            "Actuation",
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
        let act_readout = value_field(format!("{act:.1}"), Some("mm"));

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
            "Presets, actuation",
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
                    "Actuation",
                    Some(format!("{min_act:.1} to {max_act:.1} mm, in steps of 0.1")),
                    None,
                    Some(slider_with_value(act_slider, act_readout)),
                ),
                device_row(
                    "Presets",
                    Some("One distance for every key".into()),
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
                "Reset a key the instant it lifts",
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
                "Reset distance",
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
            let rt_readout = value_field(format!("{rt_mm:.2}"), Some("mm"));
            rt_rows.push(device_row(
                "Reset distance",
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
        out.push(detail_section(
            "Lighting",
            None,
            vec![device_row(
                "RGB brightness",
                None,
                None,
                Some(slider_with_value(
                    rgb_slider,
                    value_field(rgb.to_string(), Some("%")),
                )),
            )],
        ));
    }

    out.push(wooting_key_map(s, dev, kb).weigh(DETAIL_KEYMAP_WEIGHT));

    let mut perf_rows = Vec::new();
    if let Some(tach) = kb.tachyon {
        let tach_detail = if kb.max_scan_hz.unwrap_or(1000) >= 8000 {
            "Reads the keys 8,000 times a second"
        } else {
            "Puts key speed ahead of RGB animations"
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
        perf_rows.push(device_row(
            "USB port",
            None,
            None,
            Some(value_words(port_words(port), Tone::Neutral)),
        ));
    }
    let woot_detail = if kb.background_service_running {
        "Wooting software is running · Open for per-key Rapid Trigger, key mapping, and lighting"
    } else {
        "Open for per-key Rapid Trigger, key mapping, and lighting"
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
        "Save a backup",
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
            "No backups yet. Exo saves one before it writes settings.",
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
        let mut metric = Metric::new("Polling", format_thousands(hz as usize)).unit("Hz");
        if let Some(tach) = kb.tachyon {
            metric = metric.detail(if tach { "Tachyon on" } else { "Tachyon off" });
        }
        metrics.push(metric);
    }
    metrics
}

fn wooting_keyboard_page(s: &AppState, dev: &PeripheralCard, display_name: String) -> El {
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

    let sections = match kb_opt {
        Some(kb) => wooting_sections(s, dev, kb),
        None if s.pc.keyboard.is_some() || s.pc.keyboard_error.is_some() => vec![
            detail_section(
                "Keyboard",
                None,
                vec![device_row(
                    "Couldn’t read the keyboard",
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
                ListRow::new("Reading the keyboard…")
                    .control(spinner("kb-reading", SPINNER_ROW, FG))
                    .build(),
            ],
        )],
    };

    detail_page(
        s,
        DetailPage {
            key: "room-devices-detail",
            category: kind_label(dev),
            name: kb_opt.and_then(|k| k.model.clone()).unwrap_or(display_name),
            tone: device_tone(dev),
            meta: meta.join(" · "),
            metrics: kb_opt.map(wooting_metrics).unwrap_or_default(),
            advice: port_advice_row("dev-port-advice", dev.port.as_ref())
                .into_iter()
                .chain(kb_opt.map(|kb| keyboard_alerts(s, kb)).unwrap_or_default())
                .collect(),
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

pub(crate) fn device_tone(dev: &PeripheralCard) -> Tone {
    if dev.port.as_ref().and_then(port_advice).is_some() {
        Tone::Warn
    } else {
        Tone::Good
    }
}

fn generic_device_page(s: &AppState, dev: &PeripheralCard, display_name: String) -> El {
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
            {
                let (how, detail) = connection_parts(dev.connection.as_deref());
                joined(how, detail)
            },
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
            "Polling",
            None,
            None,
            Some(value_words(
                format!("{} Hz", format_thousands(hz.max(0) as usize)),
                Tone::Neutral,
            )),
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

    detail_page(
        s,
        DetailPage {
            key: "room-devices-detail",
            category: kind_label(dev),
            name: display_name,
            tone: device_tone(dev),
            meta: connection_line(dev),
            metrics,
            advice: port_advice_row("dev-port-advice", dev.port.as_ref())
                .into_iter()
                .collect(),
            sections: vec![detail_section("Details", None, detail_rows)],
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
        let found = devices.iter().filter(|d| d.kind == kind);
        if kind == "audio" {
            visible.extend(found.clone().find(|d| !is_input(d)));
            visible.extend(found.filter(|d| is_input(d)));
        } else {
            visible.extend(found.filter(|d| d.lab || !matches!(kind, "keyboard" | "controller")));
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListTier {
    Wide,
    Medium,
    Narrow,
}

#[derive(Clone, Copy)]
struct ListGrid {
    tier: ListTier,
    identity: f32,
    metric: f32,
}

impl ListGrid {
    fn of(window_w: f32) -> Self {
        let content = window_w - 2.0 * PAGE_X;
        if window_w >= DEVICE_WIDE_W {
            let rest = content - scaled(DEVICE_TRAILING_W);
            let share = rest / (DEVICE_IDENTITY_SHARE + FIGURES as f32);
            let identity = (share * DEVICE_IDENTITY_SHARE).max(scaled(DEVICE_IDENTITY_MIN_W));
            Self {
                tier: ListTier::Wide,
                identity,
                metric: (rest - identity) / FIGURES as f32,
            }
        } else {
            Self {
                tier: if window_w >= DEVICE_MEDIUM_W {
                    ListTier::Medium
                } else {
                    ListTier::Narrow
                },
                identity: content,
                metric: content / FIGURES as f32,
            }
        }
    }

    fn cell(self, key: String) -> El {
        col().key(key).w(self.metric).min_w(0.0)
    }
}

struct ListParts {
    identity: El,
    figures: Option<Vec<El>>,
    pill: Option<El>,
    chevron: El,
}

fn list_layout(grid: ListGrid, parts: ListParts) -> El {
    let ListParts {
        identity,
        figures,
        pill,
        chevron,
    } = parts;
    let trailing = |pill: Option<El>, chevron: El| {
        row()
            .w(scaled(DEVICE_TRAILING_W))
            .justify_end()
            .center_y()
            .gap(DEVICE_TRAILING_GAP)
            .children(pill)
            .child(chevron)
    };
    let second_line = |cells: Vec<El>| row().mt(DEVICE_FIGURE_DROP).items_start().children(cells);
    let frame = col().w_full().py(DEVICE_ROW_PAD_Y);
    match grid.tier {
        ListTier::Wide => {
            let cells =
                figures.unwrap_or_else(|| (0..FIGURES).map(|_| el().w(grid.metric)).collect());
            frame.child(
                row()
                    .w_full()
                    .items_center()
                    .child(identity.w(grid.identity))
                    .children(cells)
                    .child(trailing(pill, chevron)),
            )
        }
        ListTier::Medium => frame
            .child(
                row()
                    .w_full()
                    .items_center()
                    .child(identity.grow(1.0))
                    .child(trailing(pill, chevron)),
            )
            .children(figures.map(second_line)),
        ListTier::Narrow => frame
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(DEVICE_TRAILING_GAP)
                    .child(identity.grow(1.0))
                    .child(chevron),
            )
            .children(figures.map(second_line))
            .children(pill.map(|pill| row().mt(DEVICE_FIGURE_DROP).child(pill))),
    }
}

const DEVICE_ADVICE_KEY: &str = "devices-advice";

fn advice_anchor(id: &str) -> String {
    format!("dev-advice-{id}")
}

fn device_list_row(s: &AppState, dev: &PeripheralCard, grid: ListGrid) -> (String, El) {
    let name = clean_device_name(dev, s);
    let category = kind_label(dev);
    let advised = dev.port.as_ref().and_then(port_advice).is_some();
    let words = connection_line(dev);
    let ink = if advised {
        Tone::Warn.color()
    } else {
        fg_secondary()
    };
    let line = |style: TextStyle, height: f32| style.lh(scaled(height));
    let identity = col()
        .key(format!("dev-identity-{}", dev.id))
        .min_w(0.0)
        .child(
            text(category)
                .font(line(type_section(), DEVICE_CATEGORY_LH))
                .color(fg_secondary()),
        )
        .child(
            text(name.clone())
                .key(format!("dev-name-{}", dev.id))
                .font(line(type_title(), DEVICE_NAME_LH))
                .color(FG)
                .w_full()
                .mt(DEVICE_NAME_GAP)
                .wrap()
                .max_lines(DETAIL_TITLE_LINES),
        )
        .child(el().w_full().mt(DEVICE_STATUS_GAP).child(status_line(
            device_tone(dev),
            words.clone(),
            ink,
        )));
    let figures = device_figures(s, dev).map(|figures| {
        figures
            .into_iter()
            .enumerate()
            .map(|(slot, figure)| {
                grid.cell(format!("dev-cell-{}-{slot}", dev.id))
                    .children(figure.map(|f| {
                        let live = s.device_figure(&dev.id, slot);
                        live.set(&f.value, &f.unit, f.label);
                        Metric::live("", &live)
                            .key(format!("dev-figure-{}-{slot}", dev.id))
                            .build()
                    }))
            })
            .collect()
    });
    let pill = advised.then(|| {
        let id = dev.id.clone();
        Btn::quiet(advice_anchor(&dev.id), "Show me how")
            .compact()
            .ground(exo_kit::Ground::Glass)
            .aria_label(format!("Show me how, {name}"))
            .expanded(s.pc.advice_for.as_deref() == Some(dev.id.as_str()))
            .on_press_tx(move |s: &mut AppState, tx| {
                s.pc.advice_for = Some(id.clone());
                tx.focus(DEVICE_ADVICE_KEY, true);
            })
    });
    let key = format!("dev-card-{}", dev.id);
    let id = dev.id.clone();
    let parts = ListParts {
        identity,
        figures,
        pill,
        chevron: icon_chevron_right(DEVICE_CHEVRON, fg_tertiary())
            .key(format!("dev-chevron-{}", dev.id))
            .group_color(FG)
            .a11y_hidden(),
    };
    let row = open_row(
        key.clone(),
        format!("{name}, {category}, {words}"),
        list_layout(grid, parts),
        move |s: &mut AppState| open_device(s, id.clone()),
    );
    (key, row)
}

fn advice_popover(s: &AppState, listed: &[&PeripheralCard]) -> Option<El> {
    let id = s.pc.advice_for.as_deref()?;
    let dev = listed.iter().find(|d| d.id == id)?;
    let (title, detail) = crate::devices_stage::port_advice_words(dev.port.as_ref()?)?;
    let anchor = advice_anchor(&dev.id);
    let body = col()
        .w(scaled(DEVICE_ADVICE_W))
        .py(DEVICE_NAME_GAP)
        .gap(DEVICE_NAME_GAP)
        .child(text(title).font(type_control()).color(FG).w_full().wrap())
        .child(
            text(detail)
                .font(type_detail())
                .color(fg_secondary())
                .w_full()
                .wrap(),
        );
    Some(
        popover_surface(DEVICE_ADVICE_KEY, None, vec![body])
            .label(title)
            .raise()
            .transition(popover_transition_for(Side::Bottom, Align::End))
            .focusable(true)
            .no_focus_ring()
            .modal(true, |s: &mut AppState| s.pc.advice_for = None)
            .focus_return(anchor.clone())
            .anchored_fit(anchor, Side::Bottom, Align::End, DEVICE_ADVICE_GAP),
    )
}

fn skeleton_rows(grid: ListGrid) -> El {
    let block = |(w, h): (f32, f32)| el().size(w, h).radius(RADIUS_TAG).fill(placeholder_fill());
    let line =
        |height: f32, size: (f32, f32)| row().h(scaled(height)).center_y().child(block(size));
    let rows = (0..DEVICE_SKELETON_ROWS).map(|at| {
        let identity = col()
            .child(line(DEVICE_CATEGORY_LH, SKELETON_CATEGORY))
            .child(line(DEVICE_NAME_LH, SKELETON_NAME).mt(DEVICE_NAME_GAP))
            .child(line(STATUS_ROW_H, SKELETON_STATUS).mt(DEVICE_STATUS_GAP));
        let cells = (0..FIGURES)
            .map(|slot| {
                grid.cell(format!("dev-skeleton-{at}-{slot}")).child(
                    col()
                        .child(line(DEVICE_FIGURE_LH, SKELETON_FIGURE))
                        .child(line(DEVICE_CATEGORY_LH, SKELETON_LABEL).mt(METRIC_LIST_DETAIL_GAP)),
                )
            })
            .collect();
        let parts = ListParts {
            identity,
            figures: Some(cells),
            pill: None,
            chevron: block((DEVICE_CHEVRON, DEVICE_CHEVRON)),
        };
        let key = format!("dev-skeleton-{at}");
        let row = col()
            .key(key.clone())
            .w_full()
            .child(list_layout(grid, parts));
        (key, row)
    });
    open_list(rows.collect())
        .key("devices-scanning")
        .role("group")
        .label("Scanning connected devices")
}

fn devices_home(s: &AppState, devices: &[PeripheralCard]) -> El {
    let ordered = listed_devices(s, devices);
    let (window_w, window_h) = viewport(s);
    let grid = ListGrid::of(window_w);
    let scanning = ordered.is_empty() && s.pc.devices_loading;

    let mut body = Vec::new();
    if s.pc.devices_error.is_some() && !s.pc.devices_loading && !ordered.is_empty() {
        body.push(
            ListRow::new("Couldn’t refresh devices")
                .key("devices-error-banner")
                .detail(Some("Showing the last devices Exo found."))
                .error(Some("Check your connections and try again."))
                .divider(false)
                .control(
                    Btn::quiet("devices-banner-retry", "Try again")
                        .on_press(|s: &mut AppState| s.load_pc_devices()),
                )
                .build(),
        );
    }

    if scanning {
        body.push(skeleton_rows(grid));
    } else if ordered.is_empty() {
        let empty_body = if s.pc.devices_error.is_some() {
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
                Some(
                    "Connect a mouse, keyboard, headphones, microphone, or controller, then rescan.",
                ),
                None,
                EmptyTone::Neutral,
                vec![
                    Btn::quiet("devices-retry", "Rescan")
                        .on_press(|s: &mut AppState| s.load_pc_devices()),
                ],
            )
        };
        body.push(
            col()
                .key("devices-empty")
                .w_full()
                .h((window_h - DEVICE_HEADER_BOTTOM - PAGE_BOTTOM).max(DEVICE_EMPTY_MIN_H))
                .center()
                .child(empty_body),
        );
    } else {
        let rows = ordered
            .iter()
            .map(|dev| device_list_row(s, dev, grid))
            .collect();
        body.push(open_list(rows).key("dev-list"));
    }

    let mut frame = page_frame("Devices").key("room-devices").gap(0.0);
    let count = match ordered.len() {
        0 if scanning => Some("Scanning…".to_string()),
        0 => None,
        n => Some(format!("{n} connected")),
    };
    if let Some(count) = count {
        frame = frame.action(
            text(count)
                .key("devices-count")
                .font(type_control())
                .color(fg_secondary())
                .mr(CONTROL_GAP),
        );
    }
    let page = frame
        .action(
            IconBtn::quiet("dev-rescan", "Rescan devices", icon_refresh(16.0, FG))
                .busy(s.pc.devices_loading)
                .on_press(|s: &mut AppState| s.load_pc_devices()),
        )
        .child(col().w_full().mt(DEVICE_LIST_TOP).children(body))
        .build();
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(page)
        .children(advice_popover(s, &ordered))
}

pub(crate) fn devices_room(s: &AppState) -> El {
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
            return crate::devices_mouse::mouse_page(s, dev, display_name);
        }

        if dev.kind == "audio" {
            return if is_input(dev) {
                crate::devices_audio::microphone_page(s, dev, display_name)
            } else {
                crate::devices_audio::audio_page(s, dev, display_name)
            };
        }

        if dev.kind == "controller" && dev.lab {
            return crate::devices_controller::controller_page(s, dev, display_name);
        }

        if dev.kind == "keyboard" && dev.lab {
            return wooting_keyboard_page(s, dev, display_name);
        }

        return generic_device_page(s, dev, display_name);
    }

    devices_home(s, devices)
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

    fn shown_figures(s: &AppState, id: &str) -> Option<Vec<String>> {
        let card = demo_card(s, id);
        device_figures(s, &card).map(|figures| {
            figures
                .iter()
                .map(|f| {
                    f.as_ref().map_or_else(String::new, |f| {
                        format!("{} {} {}", f.label, f.value, f.unit)
                            .trim_end()
                            .to_string()
                    })
                })
                .collect()
        })
    }

    fn demo_card(s: &AppState, id: &str) -> PeripheralCard {
        s.pc.devices
            .as_ref()
            .and_then(|l| l.devices.iter().find(|d| d.id == id))
            .cloned()
            .expect("card")
    }

    fn words(list: &[&str]) -> Option<Vec<String>> {
        Some(list.iter().map(|w| w.to_string()).collect())
    }

    #[test]
    fn home_figures_come_from_what_exo_has_read() {
        let mut s = showcase(showcase_cards());
        assert_eq!(
            shown_figures(&s, "dev:mouse"),
            words(&["Battery 91 %", "Sensitivity 800 DPI", "Polling 2,000 Hz"])
        );
        s.status = HostStatus::Connected;
        assert_eq!(
            shown_figures(&s, "dev:mouse"),
            words(&["Battery 91 %", "", "Polling 2,000 Hz"]),
            "no sample reading stands in for a real mouse"
        );
        assert_eq!(
            shown_figures(&s, "dev:wooting"),
            words(&[
                "Actuation 0.4 mm",
                "Rapid Trigger 0.15 mm",
                "Polling 8,000 Hz"
            ])
        );
        assert_eq!(
            shown_figures(&s, "dev:out"),
            words(&["Volume 74 %", "Sample rate 48 kHz", "Equalizer Off"])
        );
        assert_eq!(
            shown_figures(&s, "dev:pad"),
            words(&["Battery 90 %", "Polling 1,000 Hz", ""])
        );
        for noise in ["exo", "standard", "off", ""] {
            if let Some(ref mut audio) = s.pc.audio {
                audio.voice.noise = noise.into();
            }
            assert_eq!(
                shown_figures(&s, "dev:mic"),
                words(&["Level 88 %", "Sample rate 48 kHz", ""]),
                "{noise}: a Discord setting is not a microphone reading"
            );
        }
        let voice = |noise: &str| {
            exo_voice_mode(&exo_rpc::AudioVoiceInfo {
                noise: noise.into(),
                ..Default::default()
            })
        };
        assert_eq!(voice("exo"), Some("Exo Voice"));
        assert_eq!(voice("standard"), Some("Discord standard"));
        assert_eq!(voice("off"), Some("Off"));
        assert_eq!(voice(""), None);
        assert_eq!(voice("krisp"), None);

        s.pc.audio_mic_id = Some("dev:other".into());
        assert_eq!(
            shown_figures(&s, "dev:mic"),
            None,
            "another mic's reading is not shown"
        );
        s.pc.audio = None;
        s.pc.audio_ui.eq = None;
        s.pc.keyboard = None;
        assert_eq!(shown_figures(&s, "dev:out"), None);
        assert_eq!(
            shown_figures(&s, "dev:wooting"),
            None,
            "an unread keyboard has no cells"
        );
    }

    #[test]
    fn connection_lines_use_one_name_for_each_port() {
        let connected: Vec<(&str, String)> = showcase_cards()
            .iter()
            .map(|d| (kind_label(d), connection_line(d)))
            .collect();
        assert_eq!(
            connected,
            [
                ("Mouse", "Wireless".to_string()),
                ("Keyboard", "Wired · through a hub".into()),
                ("Headphones", "Wired · 3.5 mm".into()),
                ("Microphone", "Wired · USB".into()),
                ("Controller", "Wired · USB".into()),
            ]
        );
        let line = |place: &str, hubs: i32, better: Option<&str>| {
            let mut card = showcase_cards()[3].clone();
            card.port = Some(exo_rpc::PeripheralPort {
                r#where: Some(place.into()),
                hubs,
                better: better.map(str::to_string),
                ..Default::default()
            });
            connection_line(&card)
        };
        assert_eq!(line("dock", 1, None), "Wired · through a dock");
        assert_eq!(line("dock", 0, None), "Wired · through a dock");
        assert_eq!(line("bluetooth", 1, None), "Wired · Bluetooth");
        assert_eq!(line("chipset", 2, None), "Wired · through a hub");
        assert_eq!(line("chipset", 0, Some("free")), "Wired · chipset USB");
        assert_eq!(line("addin", 0, Some("free")), "Wired · add-in card USB");
        assert_eq!(line("chipset", 0, None), "Wired · USB");
        assert_eq!(line("cpu", 0, None), "Wired · USB");

        let advice = |place: &str, hubs: i32, better: &str| {
            crate::devices_stage::port_advice_words(&exo_rpc::PeripheralPort {
                r#where: Some(place.into()),
                hubs,
                better: Some(better.into()),
                ..Default::default()
            })
            .expect("advice")
        };
        let (title, body) = advice("chipset", 0, "free");
        assert_eq!(title, "Move it to a processor USB port");
        assert!(body.ends_with("Now: Chipset USB."), "{body}");
        let (title, body) = advice("cpu", 1, "hub");
        assert_eq!(title, "Plug it straight into the PC");
        assert!(body.ends_with("Now: through a hub."), "{body}");
        assert!(!body.contains("full speed"));

        let mut speakers = showcase_cards()[2].clone();
        speakers.model = Some("speakers".into());
        speakers.connection = Some("bluetooth".into());
        assert_eq!(kind_label(&speakers), "Speakers");
        assert_eq!(connection_line(&speakers), "Wireless · Bluetooth");
    }

    #[test]
    fn the_equalizer_figure_follows_the_switch_the_page_shows() {
        let state = |edit: &dyn Fn(&mut exo_rpc::EqStateReply)| {
            let mut eq = crate::devices_audio::AudioEqUiState::demo()
                .eq
                .expect("demo equalizer");
            eq.apo.system_eq_enabled = true;
            edit(&mut eq);
            equalizer_state(&eq)
        };
        assert_eq!(
            state(&|eq| eq.apo.system_eq_enabled = false),
            Some("Off"),
            "installed and attached to the output, but switched off"
        );
        assert!(
            crate::devices_audio::AudioEqUiState::demo()
                .eq
                .is_some_and(|eq| eq.apo.installed && eq.apo.on_output)
        );
        assert_eq!(state(&|_| {}), Some("On"));
        let flat = |eq: &mut exo_rpc::EqStateReply| {
            eq.headphone = None;
            eq.playing = None;
            eq.sound = "flat".into();
        };
        assert_eq!(state(&flat), Some("Flat"));
        assert_eq!(
            state(&|eq| {
                flat(eq);
                eq.sound = "bass".into();
            }),
            Some("On")
        );
        assert_eq!(
            state(&|eq| {
                flat(eq);
                eq.playing = Some(exo_rpc::EqPlayingInfo {
                    sound: Some("footsteps".into()),
                    ..Default::default()
                });
            }),
            Some("On")
        );
        let exclusions: [fn(&mut exo_rpc::EqStateReply); 5] = [
            |eq| eq.apo.on_output = false,
            |eq| eq.apo.restart = true,
            |eq| eq.apo.effects_off = true,
            |eq| eq.apo.needs_reenable = true,
            |eq| eq.comparing = true,
        ];
        for exclude in exclusions {
            assert_eq!(state(&exclude), Some("Off"));
        }
        assert_eq!(
            state(&|eq| {
                eq.apo.system_eq_enabled = false;
                eq.apo.installed = false;
            }),
            None,
            "not installed"
        );
        assert_eq!(
            state(&|eq| {
                eq.apo.system_eq_enabled = false;
                eq.apo.native_available = false;
            }),
            None,
            "without the system switch Exo cannot say"
        );
        let mut unread = showcase(showcase_cards());
        unread.pc.audio_ui.eq = None;
        assert_eq!(
            shown_figures(&unread, "dev:out"),
            words(&["Volume 74 %", "Sample rate 48 kHz", ""])
        );
    }

    #[test]
    fn every_demo_home_figure_matches_its_page() {
        let devices = AppState::default()
            .pc
            .devices
            .expect("demo devices")
            .devices;
        assert_eq!(devices.len(), 5);
        let mut compared = 0;
        for dev in &devices {
            let mut home = AppState::default();
            home.switch_room(crate::state::Room::Devices);
            let figures: Vec<Figure> = device_figures(&home, dev)
                .map(|f| f.into_iter().flatten().collect())
                .unwrap_or_default();
            let name = clean_device_name(dev, &home);
            open_device(&mut home, dev.id.clone());
            let rt = real_runtime(home, (1920.0, 1080.0), false);
            let elements = rt.elements();
            let page = elements
                .iter()
                .filter_map(|e| e.key.as_deref())
                .find_map(|key| key.strip_suffix("-band"))
                .expect("band")
                .to_string();
            let title = keyed(&elements, &format!("{page}-title")).expect("title");
            assert_eq!(elements[title].text.as_deref(), Some(name.as_str()));
            let mut header = std::collections::HashMap::new();
            for i in 0..3 {
                let Some(cell) = keyed(&elements, &format!("{page}-metric-{i}")) else {
                    continue;
                };
                let label = elements
                    .iter()
                    .enumerate()
                    .find(|(j, e)| e.text.is_some() && within(&elements, *j, cell))
                    .and_then(|(_, e)| e.text.clone())
                    .expect("label");
                let part = |part: &str| {
                    keyed(&elements, &format!("{page}-metric-{i}-{part}"))
                        .and_then(|j| elements[j].text.clone())
                        .unwrap_or_default()
                };
                header.insert(
                    label,
                    format!("{} {}", part("value"), part("unit"))
                        .trim_end()
                        .to_string(),
                );
            }
            for figure in figures {
                let shown = format!("{} {}", figure.value, figure.unit);
                assert_eq!(
                    header.get(figure.label).map(String::as_str),
                    Some(shown.trim_end()),
                    "{} {}: {header:?}",
                    dev.id,
                    figure.label
                );
                compared += 1;
            }
            let said: Vec<&str> = elements.iter().filter_map(|e| e.text.as_deref()).collect();
            assert!(
                said.iter().any(|w| w.starts_with(&connection_line(dev))),
                "{}: {said:?}",
                dev.id
            );
            if dev.kind == "controller" {
                assert!(said.contains(&"Charging") && !said.contains(&"On battery"));
            }
            if dev.id == "dev:out" {
                assert!(rt.find("eq-enable-native").is_some());
                assert_eq!(header.get("Equalizer").map(String::as_str), Some("Off"));
            }
        }
        assert_eq!(compared, 13);
    }

    #[test]
    fn headphones_are_named_for_their_correction_and_still_say_which_device() {
        let device = "Headphones (High Definition Audio Device)";
        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Devices);
        let card = demo_card(&s, "dev:out");
        assert_eq!(card.name, device);
        assert_eq!(clean_device_name(&card, &s), "Sennheiser HD 600");
        open_device(&mut s, card.id.clone());
        let rt = real_runtime(s, (1280.0, 800.0), false);
        let meta = format!("Wired · 3.5 mm · {device}");
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(meta.as_str())),
            "{meta}"
        );

        let mut none = AppState::default();
        none.pc.eq_headphone = None;
        assert_eq!(clean_device_name(&card, &none), device);
    }

    #[test]
    fn read_only_keyboard_sliders_write_nothing_and_writable_ones_step_both_ways() {
        let keyboard = |can_write: bool| {
            walked("dev:wooting", |s| {
                let kb = s.pc.keyboard.as_mut().expect("demo keyboard");
                kb.actuation_mm = Some(1.0);
                kb.rapid_trigger = Some(true);
                kb.rapid_trigger_mm = Some(0.5);
                kb.rgb_brightness = Some(70);
                kb.can_write = can_write;
            })
        };
        let read = |rt: &rune::Runtime<AppState>| {
            let kb = rt.state.pc.keyboard.as_ref().expect("keyboard");
            (
                kb.actuation_mm.expect("act"),
                kb.rapid_trigger_mm.expect("rt"),
                kb.rgb_brightness.expect("rgb"),
            )
        };
        let press = |rt: &mut rune::Runtime<AppState>, slider: &str, key: rune::Key| {
            let id = slider.to_string();
            rt.update(move |_, tx| tx.focus(id, true));
            rt.frame(1.0);
            rt.key(rune::KeyEvent {
                key,
                mods: rune::Mods::default(),
            });
            rt.frame(2.0);
        };
        for can_write in [false, true] {
            let mut rt = rune::Runtime::new(
                keyboard(can_write),
                crate::shell::view,
                (1280.0, 2200.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            for gone in ["kb-act-up", "kb-rt-up", "kb-rgb-up", "kb-rgb-down"] {
                assert!(rt.find(gone).is_none(), "{gone}");
            }
            for slider in ["kb-act-slider", "kb-rt-slider", "kb-rgb-slider"] {
                let start = read(&rt);
                press(&mut rt, slider, rune::Key::Right);
                let up = read(&rt);
                press(&mut rt, slider, rune::Key::Left);
                if can_write {
                    assert_ne!(up, start, "{slider} steps up");
                    assert_ne!(read(&rt), up, "{slider} steps down");
                } else {
                    assert_eq!(up, start, "{slider}");
                    assert_eq!(read(&rt), start, "{slider}");
                }
            }
        }
    }

    fn showcase_cards() -> Vec<PeripheralCard> {
        let demo = AppState::default()
            .pc
            .devices
            .expect("demo devices")
            .devices;
        ["dev:mouse", "dev:wooting", "dev:out", "dev:mic", "dev:pad"]
            .iter()
            .map(|id| {
                let mut card = demo.iter().find(|d| d.id == *id).expect("demo").clone();
                if card.kind == "keyboard" {
                    card.port = Some(advised_port("free"));
                }
                card
            })
            .collect()
    }

    fn advised_port(better: &str) -> exo_rpc::PeripheralPort {
        exo_rpc::PeripheralPort {
            r#where: Some("chipset".into()),
            hubs: 1,
            better: Some(better.into()),
            ..Default::default()
        }
    }

    fn showcase(devices: Vec<PeripheralCard>) -> AppState {
        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Devices);
        s.pc.devices = Some(exo_rpc::DevicesListReply { ok: true, devices });
        s.pc.device_card_order.clear();
        s
    }

    fn home_of(count: usize) -> AppState {
        let base = showcase_cards();
        let mut cards = base.clone();
        for (from, id, name) in [
            (
                0,
                "dev:mouse2",
                "Logitech G PRO X SUPERLIGHT 2 DEX Limited Edition",
            ),
            (1, "dev:wooting2", "Wooting 80HE"),
            (4, "dev:pad2", "DualSense"),
            (0, "dev:mouse3", "Razer Viper V3 Pro"),
        ] {
            let mut extra = base[from].clone();
            extra.id = id.into();
            extra.name = name.into();
            extra.port = None;
            cards.push(extra);
        }
        cards.truncate(count);
        showcase(cards)
    }

    fn warned(id: &str) -> AppState {
        walked(id, |s| {
            let mut cards = showcase_cards();
            cards[2].connection = Some("usb".into());
            cards[2].port = Some(advised_port("free"));
            cards[3].port = Some(advised_port("hub"));
            s.pc.devices = Some(exo_rpc::DevicesListReply {
                ok: true,
                devices: cards,
            });
        })
    }

    fn advice_open() -> AppState {
        let mut s = showcase(showcase_cards());
        s.pc.advice_for = Some("dev:wooting".into());
        s
    }

    fn generic() -> AppState {
        let mut cards = showcase_cards();
        cards[1].lab = false;
        let mut s = showcase(cards);
        s.pc.selected_device_id = Some("dev:wooting".into());
        s
    }

    fn real_runtime(mut s: AppState, size: (f32, f32), large: bool) -> rune::Runtime<AppState> {
        if large {
            s.settings.text_size = Some("large".into());
        }
        let mut rt = rune::Runtime::with_text(
            s,
            crate::shell::view,
            size,
            rune::Env::new(true, 1.0),
            rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES),
        );
        for frame in 0..3 {
            rt.frame(f64::from(frame) / 60.0);
            rt.settle_all();
        }
        rt
    }

    fn rect_of(rt: &rune::Runtime<AppState>, key: &str) -> [f32; 4] {
        rt.presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0
    }

    fn within(elements: &[rune::ElementInfo], mut i: usize, root: usize) -> bool {
        while let Some(up) = elements[i].parent {
            if up == root {
                return true;
            }
            i = up;
        }
        false
    }

    fn keyed(elements: &[rune::ElementInfo], key: &str) -> Option<usize> {
        elements.iter().position(|e| e.key.as_deref() == Some(key))
    }

    fn extent(elements: &[rune::ElementInfo], root: usize) -> [f32; 4] {
        let mut out = elements[root].rect;
        let (mut right, mut bottom) = (out[0] + out[2], out[1] + out[3]);
        for (i, e) in elements.iter().enumerate() {
            if e.text.is_some() && within(elements, i, root) {
                out[0] = out[0].min(e.rect[0]);
                out[1] = out[1].min(e.rect[1]);
                right = right.max(e.rect[0] + e.rect[2]);
                bottom = bottom.max(e.rect[1] + e.rect[3]);
            }
        }
        [out[0], out[1], right - out[0], bottom - out[1]]
    }

    fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] + a[2] > b[0] + 0.5
            && b[0] + b[2] > a[0] + 0.5
            && a[1] + a[3] > b[1] + 0.5
            && b[1] + b[3] > a[1] + 0.5
    }

    const SIZES: [(f32, f32); 3] = [(1280.0, 800.0), (1920.0, 1080.0), (1040.0, 660.0)];

    #[test]
    fn header_band_metrics_and_dividers_never_overlap() {
        let pages: [Page; 6] = [
            (|| walked("dev:mouse", |_| {}), "room-devices-mouse"),
            (|| walked("dev:wooting", |_| {}), "room-devices-detail"),
            (|| walked("dev:out", |_| {}), "room-devices-audio"),
            (|| walked("dev:pad", |_| {}), "room-devices-controller"),
            (|| walked("dev:mic", |_| {}), "room-devices-microphone"),
            (generic, "room-devices-detail"),
        ];
        let mut cells = 0;
        let mut strips = 0;
        for size in SIZES {
            for large in [false, true] {
                for (state, page) in pages {
                    let rt = real_runtime(state(), size, large);
                    let at = format!("{page} {size:?} large {large}");
                    let elements = rt.elements();
                    let Some(strip) = keyed(&elements, &format!("{page}-metrics")) else {
                        continue;
                    };
                    strips += 1;
                    let metrics: Vec<[f32; 4]> = (0..3)
                        .filter_map(|i| keyed(&elements, &format!("{page}-metric-{i}")))
                        .map(|i| extent(&elements, i))
                        .collect();
                    let rules: Vec<[f32; 4]> = elements
                        .iter()
                        .enumerate()
                        .filter(|(i, e)| {
                            e.rect[2] <= 1.5 && e.rect[3] > 10.0 && within(&elements, *i, strip)
                        })
                        .map(|(_, e)| e.rect)
                        .collect();
                    assert_eq!(rules.len() + 1, metrics.len(), "{at}");
                    let identity = keyed(&elements, &format!("{page}-identity")).expect("name");
                    let identity = extent(&elements, identity);
                    let rule = rect_of(&rt, &format!("{page}-rule"));
                    for (i, a) in metrics.iter().enumerate() {
                        cells += 1;
                        assert!(
                            a[0] >= exo_kit::PAGE_X - 0.5
                                && a[0] + a[2] <= size.0 - exo_kit::PAGE_X + 0.5,
                            "{at}: {a:?}"
                        );
                        assert!(
                            !overlap(*a, identity),
                            "{at}: {a:?} on the name {identity:?}"
                        );
                        assert!(a[1] + a[3] <= rule[1] + 0.5, "{at}: {a:?} past {rule:?}");
                        for b in &metrics[i + 1..] {
                            assert!(!overlap(*a, *b), "{at}: {a:?} {b:?}");
                        }
                        for line in &rules {
                            assert!(!overlap(*a, *line), "{at}: {a:?} crosses {line:?}");
                        }
                    }
                }
            }
        }
        assert_eq!(strips, SIZES.len() * 2 * 6, "{cells}");
        assert!(cells >= strips * 2, "{cells}");
    }

    #[test]
    fn home_rows_spread_their_figures_into_columns_and_keep_names_whole() {
        for size in [
            (1280.0, 800.0),
            (1920.0, 1080.0),
            (1120.0, 700.0),
            (1040.0, 660.0),
            (900.0, 700.0),
        ] {
            for large in [false, true] {
                let rt = real_runtime(home_of(9), size, large);
                let at = format!("{size:?} large {large}");
                let elements = rt.elements();
                let mut columns: [Option<[f32; 2]>; 3] = [None; 3];
                let mut figures = 0;
                let mut pills = 0;
                let right = size.0 - exo_kit::PAGE_X;
                for dev in &rt.state.pc.devices.as_ref().expect("devices").devices {
                    let name = keyed(&elements, &format!("dev-name-{}", dev.id)).expect("name");
                    let name = elements[name].rect;
                    let (twenty, _) = rune::text::measure(
                        "Razer Viper V3 Pro X",
                        &[],
                        exo_kit::type_title(),
                        None,
                    );
                    assert!(name[2] >= twenty - 0.5, "{at}: name room {name:?}");
                    let chevron = rect_of(&rt, &format!("dev-chevron-{}", dev.id));
                    assert!(
                        (chevron[0] + chevron[2] - right).abs() < 0.5,
                        "{at}: {chevron:?}"
                    );
                    assert!(!overlap(name, chevron), "{at}: {name:?} {chevron:?}");
                    let pill = keyed(&elements, &format!("dev-advice-{}", dev.id))
                        .map(|i| elements[i].rect);
                    assert_eq!(pill.is_some(), dev.port.is_some(), "{at}: {}", dev.id);
                    let mut cells = Vec::new();
                    for (slot, column) in columns.iter_mut().enumerate() {
                        let Some(cell) = keyed(&elements, &format!("dev-cell-{}-{slot}", dev.id))
                        else {
                            continue;
                        };
                        let rect = elements[cell].rect;
                        let [x, w] = *column.get_or_insert([rect[0], rect[2]]);
                        assert!(
                            (x - rect[0]).abs() < 0.5 && (w - rect[2]).abs() < 0.5,
                            "{at}: column {slot} {rect:?}"
                        );
                        let words = |part: &str| {
                            let key = format!("dev-figure-{}-{slot}-{part}", dev.id);
                            keyed(&elements, &key).map(|i| &elements[i])
                        };
                        if let (Some(value), Some(unit)) = (words("value"), words("unit")) {
                            let figure = rune::text::advance(
                                value.text.as_deref().unwrap_or_default(),
                                exo_kit::type_metric_list(),
                            );
                            let (unit_w, _) = rune::text::measure(
                                unit.text.as_deref().unwrap_or_default(),
                                &[],
                                exo_kit::type_metric_list_unit(),
                                None,
                            );
                            let ends = if unit.text.as_deref().is_some_and(|u| !u.is_empty()) {
                                unit.rect[0] + unit_w
                            } else {
                                value.rect[0] + figure
                            };
                            assert!(
                                figure <= value.rect[2] + 0.5 && ends <= rect[0] + rect[2] + 0.5,
                                "{at}: {} figure {figure} in {:?}, ends {ends} in {rect:?}",
                                dev.id,
                                value.rect
                            );
                            figures += 1;
                        }
                        let mut drawn = extent(&elements, cell);
                        drawn[2] = drawn[2].min(rect[2]);
                        assert!(!overlap(drawn, chevron) && !overlap(drawn, name), "{at}");
                        cells.push(drawn);
                    }
                    for (i, a) in cells.iter().enumerate() {
                        assert!(cells[i + 1..].iter().all(|b| !overlap(*a, *b)), "{at}");
                        if let Some(pill) = pill {
                            assert!(!overlap(*a, pill), "{at}: {a:?} under {pill:?}");
                        }
                    }
                    if let Some(pill) = pill {
                        pills += 1;
                        assert!(
                            !overlap(name, pill) && !overlap(pill, chevron),
                            "{at}: {pill:?}"
                        );
                        if size.0 >= exo_kit::DEVICE_MEDIUM_W {
                            let gap = chevron[0] - pill[0] - pill[2];
                            assert!(
                                (gap - exo_kit::DEVICE_TRAILING_GAP).abs() < 0.5,
                                "{at}: {pill:?} {chevron:?}"
                            );
                        } else {
                            assert!(pill[1] > name[1] + name[3], "{at}: pill goes below");
                        }
                    }
                }
                assert!(figures >= 20 && pills == 1, "{at}: {figures} {pills}");
                let [first, second, third] = columns.map(|c| c.expect("column"));
                assert!(
                    (second[0] - first[0] - first[1]).abs() < 0.5
                        && (third[0] - second[0] - second[1]).abs() < 0.5,
                    "{at}: {columns:?}"
                );
                if size == (1280.0, 800.0) && !large {
                    for (got, want) in [first[0], second[0], third[0]]
                        .iter()
                        .zip([383.3, 612.2, 841.1])
                    {
                        assert!((got - want).abs() < 1.0, "{at}: {got} {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn skeleton_rows_have_the_shape_of_the_rows_that_replace_them() {
        for size in [(1280.0, 800.0), (1040.0, 660.0), (900.0, 700.0)] {
            let mut scanning = showcase(Vec::new());
            scanning.pc.devices_loading = true;
            let skeleton = real_runtime(scanning, size, false);
            let mut loaded = showcase(showcase_cards());
            loaded.pc.devices.as_mut().expect("devices").devices[1].port = None;
            let rows = real_runtime(loaded, size, false);
            let first = rect_of(&skeleton, "dev-skeleton-0");
            let second = rect_of(&skeleton, "dev-skeleton-1");
            let real = rect_of(&rows, "dev-card-dev:mouse-row");
            let next = rect_of(&rows, "dev-card-dev:wooting-row");
            assert!(
                (first[1] - real[1]).abs() < 1.0,
                "{size:?} {first:?} {real:?}"
            );
            assert!(
                ((second[1] - first[1]) - (next[1] - real[1])).abs() <= 3.0,
                "{size:?} {first:?} {second:?} vs {real:?} {next:?}"
            );
            for slot in 0..3 {
                let a = rect_of(&skeleton, &format!("dev-skeleton-0-{slot}"));
                let b = rect_of(&rows, &format!("dev-cell-dev:mouse-{slot}"));
                assert!(
                    (a[0] - b[0]).abs() < 1.0 && (a[2] - b[2]).abs() < 0.5,
                    "{size:?} {a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn nine_devices_scroll_under_a_glass_header() {
        let mut rt = real_runtime(home_of(9), (1280.0, 800.0), false);
        let before = rect_of(&rt, "dev-card-dev:mouse-row");
        rt.pointer_move(640.0, 400.0);
        rt.wheel(640.0, 400.0, -300.0);
        for frame in 3..6 {
            rt.frame(f64::from(frame));
            rt.settle_all();
        }
        assert!(rect_of(&rt, "dev-card-dev:mouse-row")[1] < before[1] - 100.0);
        let glass = rt.presented("room-devices-header-glass").expect("glass");
        assert!(glass.1 > 0.9, "scrolled header is glass: {glass:?}");
    }

    fn settle(rt: &mut rune::Runtime<AppState>, from: f64) {
        for frame in 0..4 {
            rt.frame(from + f64::from(frame));
            rt.settle_all();
        }
    }

    fn focused_key(rt: &rune::Runtime<AppState>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    fn tap(rt: &mut rune::Runtime<AppState>, key: rune::Key, at: f64) {
        rt.key(rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        });
        settle(rt, at);
    }

    #[test]
    fn the_whole_row_opens_its_device_by_pointer_and_keyboard() {
        let home = || real_runtime(showcase(showcase_cards()), (1280.0, 800.0), false);
        let opened = |rt: &rune::Runtime<AppState>| rt.state.pc.selected_device_id.clone();
        let rt = home();
        let names = rt.a11y_json();
        assert!(names.contains("Wooting 60HE+, Keyboard, Wired · through a hub"));
        assert!(names.contains("Logitech G Pro X Superlight 2, Mouse, Wireless"));
        assert!(!names.contains("Customize"));
        for key in [
            "dev-name-dev:mic",
            "dev-chevron-dev:mic",
            "dev-figure-dev:mic-0-value",
        ] {
            let mut rt = home();
            let (x, y) = rt.find(key).expect(key);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            settle(&mut rt, 3.0);
            assert_eq!(opened(&rt).as_deref(), Some("dev:mic"), "{key}");
            assert!(rt.find("room-devices-microphone-band").is_some(), "{key}");
        }
        for press in [rune::Key::Enter, rune::Key::Text(" ".into())] {
            let mut rt = home();
            rt.update(|_, tx| tx.focus("dev-card-dev:wooting", true));
            settle(&mut rt, 3.0);
            tap(&mut rt, press.clone(), 8.0);
            assert_eq!(opened(&rt).as_deref(), Some("dev:wooting"));
            let advice = rect_of(&rt, "dev-port-advice");
            let rule = rect_of(&rt, "room-devices-detail-rule");
            assert!(
                advice[1] >= rule[1] && advice[1] - rule[1] < 4.0,
                "{advice:?} {rule:?}"
            );
        }
    }

    #[test]
    fn show_me_how_is_its_own_tab_stop_and_opens_the_advice_not_the_page() {
        let mut rt = real_runtime(showcase(showcase_cards()), (1280.0, 800.0), false);
        assert!(rt.a11y_json().contains("Show me how, Wooting 60HE+"));
        assert!(rt.find("devices-advice").is_none());
        rt.update(|_, tx| tx.focus("dev-card-dev:wooting", true));
        settle(&mut rt, 3.0);
        tap(&mut rt, rune::Key::Tab, 8.0);
        assert_eq!(focused_key(&rt).as_deref(), Some("dev-advice-dev:wooting"));
        tap(&mut rt, rune::Key::Tab, 13.0);
        assert_eq!(focused_key(&rt).as_deref(), Some("dev-card-dev:out"));

        let (x, y) = rt.find("dev-advice-dev:wooting").expect("pill");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt, 20.0);
        assert_eq!(rt.state.pc.selected_device_id, None);
        assert_eq!(rt.state.pc.advice_for.as_deref(), Some("dev:wooting"));
        assert!(rt.find("devices-advice").is_some());
        let shown: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(
            shown.iter().any(|w| w == "Move it to a processor USB port"),
            "{shown:?}"
        );
        assert!(
            shown.iter().any(|w| w.ends_with("Now: through a hub.")),
            "{shown:?}"
        );
        tap(&mut rt, rune::Key::Escape, 30.0);
        assert_eq!(rt.state.pc.advice_for, None);
        assert!(rt.find("devices-advice").is_none());
        assert_eq!(rt.state.pc.selected_device_id, None);
        assert_eq!(focused_key(&rt).as_deref(), Some("dev-advice-dev:wooting"));
    }

    #[test]
    fn a_hovered_or_focused_row_fills_and_hides_only_its_own_hairlines() {
        let ink = |rt: &rune::Runtime<AppState>, y: f32| -> usize {
            rt.instances
                .iter()
                .filter(|i| {
                    (i.rect[3] - 1.0).abs() < 0.1
                        && (i.rect[1] - y).abs() < 0.6
                        && i.rect[2] > 1000.0
                        && i.fill[3] > 0.01
                })
                .count()
        };
        let run = |act: fn(&mut rune::Runtime<AppState>)| {
            let mut rt = real_runtime(showcase(showcase_cards()), (1280.0, 800.0), false);
            act(&mut rt);
            settle(&mut rt, 3.0);
            rt
        };
        let rest = run(|_| {});
        let row = rect_of(&rest, "dev-card-dev:out-row");
        assert!(
            (row[0] - (exo_kit::PAGE_X - exo_kit::OPEN_ROW_BLEED)).abs() < 0.5
                && (row[2] - (1280.0 - 2.0 * exo_kit::PAGE_X + 2.0 * exo_kit::OPEN_ROW_BLEED))
                    .abs()
                    < 0.5,
            "{row:?}"
        );
        let lines = [row[1] - 1.0, row[1] + row[3]];
        let far = rect_of(&rest, "dev-card-dev:pad-row");
        let other = far[1] + far[3];
        for y in lines.into_iter().chain([other]) {
            assert!(ink(&rest, y) > 0, "a hairline at {y}");
        }
        let hover: fn(&mut rune::Runtime<AppState>) = |rt| {
            let (x, y) = rt.find("dev-name-dev:out").expect("row");
            rt.pointer_move(x, y);
        };
        let focus: fn(&mut rune::Runtime<AppState>) =
            |rt| rt.update(|_, tx| tx.focus("dev-card-dev:out", true));
        for act in [hover, focus] {
            let lit = run(act);
            for y in lines {
                assert_eq!(ink(&lit, y), 0, "the neighbour hairline at {y} hides");
            }
            assert!(ink(&lit, other) > 0);
        }
    }

    #[test]
    fn only_filtered_devices_show_one_state_and_one_retry() {
        let hidden = |error: bool| {
            let mut cards = showcase_cards();
            cards.retain(|d| d.kind == "keyboard" || d.kind == "controller");
            for card in &mut cards {
                card.lab = false;
            }
            let mut s = showcase(cards);
            s.pc.devices_error = error.then(|| "pipe".into());
            real_runtime(s, (1280.0, 800.0), false)
        };
        for error in [true, false] {
            let rt = hidden(error);
            let keys: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).collect();
            let count = |key: &str| keys.iter().filter(|k| *k == key).count();
            assert_eq!(count("devices-error-banner"), 0);
            assert_eq!(count("devices-banner-retry"), 0);
            assert_eq!(count("devices-retry"), 1);
            assert_eq!(count("devices-empty"), 1);
            assert_eq!(rt.a11y_json().contains("Couldn’t load devices"), error);
        }
        let mut stale = showcase(showcase_cards());
        stale.pc.devices_error = Some("pipe".into());
        let rt = real_runtime(stale, (1280.0, 800.0), false);
        assert!(rt.find("devices-banner-retry").is_some());
        assert!(rt.find("devices-retry").is_none() && rt.find("devices-empty").is_none());
    }

    #[test]
    fn each_audio_page_shows_the_port_advice_of_its_own_device() {
        for (id, title, other) in [
            (
                "dev:out",
                "Move it to a processor USB port",
                "Plug it straight into the PC",
            ),
            (
                "dev:mic",
                "Plug it straight into the PC",
                "Move it to a processor USB port",
            ),
        ] {
            let rt = real_runtime(warned(id), (1280.0, 2000.0), false);
            let words = rt.a11y_json();
            assert!(rt.find("dev-port-advice").is_some(), "{id}");
            assert!(words.contains(title) && !words.contains(other), "{id}");
        }
    }

    #[test]
    fn device_select_menus_use_the_pad_focus_ring() {
        use rune::render::KIND_RECT;
        let reach = |state: AppState, focus: &'static str, pad: bool| -> f32 {
            let mut s = state;
            if pad {
                s.input_mode = crate::state::InputMode::Gamepad;
            }
            let mut rt = real_runtime(s, (1280.0, 3200.0), false);
            rt.update(move |_, tx| tx.focus(focus, true));
            for frame in 3..6 {
                rt.frame(f64::from(frame));
                rt.settle_all();
            }
            let rect = rect_of(&rt, focus);
            let ink = exo_kit::focus_ring_color();
            rt.instances
                .iter()
                .filter(|i| {
                    i.params[1] == KIND_RECT
                        && i.params[0] > 0.0
                        && i.border[3] > 0.5
                        && (i.border[0] / i.border[3] - ink.r).abs() < 0.02
                        && (i.rect[1] - rect[1]).abs() < 12.0
                        && (i.rect[0] - rect[0]).abs() < 12.0
                })
                .map(|i| rect[0] - i.rect[0])
                .fold(0.0, f32::max)
        };
        let audio = || walked("dev:out", |_| {});
        let menu = || {
            walked("dev:out", |s| {
                s.pc.audio_ui.open_picker = Some("audio-fmt-out".into());
            })
        };
        let pad = || walked("dev:pad", |_| {});
        for (state, focus) in [
            (&audio as &dyn Fn() -> AppState, "aud-fmt-btn-out"),
            (&menu, "aud-fmt-out-opt-2-96000-24"),
            (&pad, "ctl-ch-light"),
        ] {
            let (pointer, gamepad) = (reach(state(), focus, false), reach(state(), focus, true));
            assert!(pointer > 0.0, "{focus} shows a ring");
            assert!(
                (gamepad - pointer - (3.0 - exo_kit::FOCUS_RING_OFFSET)).abs() < 0.25,
                "{focus}: {pointer} then {gamepad}"
            );
        }
    }

    #[test]
    fn controls_stay_inside_their_column_and_clear_of_words() {
        let mut checked = 0;
        for size in [
            (1120.0, 800.0),
            (1280.0, 800.0),
            (1920.0, 1080.0),
            (1040.0, 660.0),
        ] {
            for large in [false, true] {
                for (scene, state) in walk_scenes() {
                    if scene.starts_with("home")
                        || scene.ends_with("-menu")
                        || scene.contains("calibrate")
                        || scene.ends_with("-editor")
                        || scene.ends_with("controller-picker")
                    {
                        continue;
                    }
                    let rt = real_runtime(state(), (size.0, 4200.0), large);
                    let elements = rt.elements();
                    for column in ["detail-col-0", "detail-col-1"] {
                        let Some(root) = keyed(&elements, column) else {
                            continue;
                        };
                        let bounds = elements[root].rect;
                        let controls: Vec<(usize, [f32; 4])> = elements
                            .iter()
                            .enumerate()
                            .filter(|(i, e)| e.focusable && !e.inert && within(&elements, *i, root))
                            .map(|(i, e)| (i, e.rect))
                            .collect();
                        for (i, rect) in &controls {
                            checked += 1;
                            let key = &elements[*i].key;
                            assert!(
                                rect[0] >= bounds[0] - 12.5
                                    && rect[0] + rect[2] <= bounds[0] + bounds[2] + 12.5,
                                "{scene} {size:?} {large}: {key:?} {rect:?} in {bounds:?}"
                            );
                            for (j, words) in elements.iter().enumerate() {
                                let free = words.text.is_some()
                                    && within(&elements, j, root)
                                    && j != *i
                                    && !within(&elements, j, *i)
                                    && !within(&elements, *i, j)
                                    && !controls
                                        .iter()
                                        .any(|(c, _)| *c == j || within(&elements, j, *c));
                                assert!(
                                    !(free && overlap(words.rect, *rect)),
                                    "{scene} {size:?} {large}: {key:?} {rect:?} covers {:?} {:?}",
                                    words.text,
                                    words.rect
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(checked > 500, "{checked}");
    }

    #[test]
    fn wide_pages_use_two_columns_and_narrow_ones_one() {
        for (id, page) in [
            ("dev:mouse", "room-devices-mouse"),
            ("dev:wooting", "room-devices-detail"),
            ("dev:out", "room-devices-audio"),
            ("dev:pad", "room-devices-controller"),
            ("dev:mic", "room-devices-microphone"),
        ] {
            for (width, two) in [(1920.0, true), (1120.0, true), (1100.0, false)] {
                let mut rt = real_runtime(walked(id, |_| {}), (width, 480.0), false);
                let first = rect_of(&rt, "detail-col-0");
                assert!((first[0] - exo_kit::PAGE_X).abs() < 0.5, "{id} {first:?}");
                match rt.presented("detail-col-1") {
                    Some((second, _)) => {
                        assert!(two, "{id} {width}");
                        let gap = second[0] - first[0] - first[2];
                        assert!((gap - exo_kit::DETAIL_COLUMN_GAP).abs() < 0.5, "{id} {gap}");
                        assert!((second[2] - first[2]).abs() < 1.0);
                    }
                    None => {
                        assert!(!two, "{id} {width}");
                        assert!((first[2] - (width - 2.0 * exo_kit::PAGE_X)).abs() < 1.0);
                    }
                }
                if page == "room-devices-microphone" {
                    continue;
                }
                let band = rect_of(&rt, &format!("{page}-band"));
                rt.pointer_move(width * 0.5, 300.0);
                rt.wheel(width * 0.5, 300.0, -200.0);
                rt.frame(4.0);
                rt.settle_all();
                rt.frame(5.0);
                assert!(rect_of(&rt, &format!("{page}-band"))[1] < band[1] - 50.0);
            }
        }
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
    type Shot = (&'static str, fn() -> AppState, Option<Act>);
    type Page = (fn() -> AppState, &'static str);

    fn render_devices_proof_inner() {
        use crate::devices_controller::CalibrationPhase;
        use rune::Runtime;

        let out_dir = exo_kit::proof::out_dir("exo-devices-proof");
        let only = std::env::var("EXO_PROOF_ONLY").unwrap_or_default();
        let mut proof = exo_kit::proof::Proof::new();
        let mut capture =
            |name: String, (w, h): (u32, u32), dpi: f32, s: AppState, act: Option<Act>| {
                if !only.is_empty() && !only.split(',').any(|part| name.contains(part)) {
                    return;
                }
                let logical = (w as f32 / dpi, h as f32 / dpi);
                let mut rt = exo_kit::proof::Proof::runtime(s, crate::shell::view, logical, dpi);
                let step = |rt: &mut Runtime<AppState>, from: f64| {
                    for tick in 1..=3 {
                        rt.frame(from + f64::from(tick) / 60.0);
                        rt.settle_all();
                    }
                };
                step(&mut rt, 0.0);
                if let Some(act) = act {
                    act(&mut rt);
                    step(&mut rt, 10.0);
                    step(&mut rt, 11.0);
                }
                proof.save(&mut rt, (w, h), &out_dir.join(name));
            };

        let hover_row: Act = |rt| {
            let (x, y) = rt.find("dev-name-dev:out").expect("row");
            rt.pointer_move(x, y);
        };
        let focus_row: Act = |rt| {
            rt.update(|_, tx| tx.focus("dev-card-dev:out", true));
        };
        let focus_pill: Act = |rt| {
            rt.update(|_, tx| tx.focus("dev-advice-dev:wooting", true));
        };
        let open_advice: Act = |rt| {
            let (x, y) = rt.find("dev-advice-dev:wooting").expect("pill");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        };
        let scroll: Act = |rt| {
            let (w, h) = (rt.state.chrome.top_bar_width, rt.state.chrome.window_height);
            rt.pointer_move(w * 0.5, h * 0.5);
            rt.wheel(w * 0.5, h * 0.5, -420.0);
        };
        let scroll_end: Act = |rt| {
            let (w, h) = (rt.state.chrome.top_bar_width, rt.state.chrome.window_height);
            rt.pointer_move(w * 0.5, h * 0.5);
            rt.wheel(w * 0.5, h * 0.5, -12000.0);
        };

        let home: fn() -> AppState = || showcase(showcase_cards());
        let scenes: Vec<Shot> = vec![
            ("home-5", walked_home_demo, None),
            ("home-warning", home, None),
            (
                "home-equalizer-on",
                || {
                    let mut s = showcase(showcase_cards());
                    if let Some(ref mut eq) = s.pc.audio_ui.eq {
                        eq.apo.system_eq_enabled = true;
                    }
                    s
                },
                None,
            ),
            ("home-1", || home_of(1), None),
            ("home-9", || home_of(9), None),
            ("home-9-scrolled", || home_of(9), Some(scroll)),
            ("home-hover", home, Some(hover_row)),
            ("home-focus-row", home, Some(focus_row)),
            ("home-focus-pill", home, Some(focus_pill)),
            ("home-advice", home, Some(open_advice)),
            ("home-empty", || showcase(Vec::new()), None),
            (
                "home-scanning",
                || {
                    let mut s = showcase(Vec::new());
                    s.pc.devices_loading = true;
                    s
                },
                None,
            ),
            (
                "home-error",
                || {
                    let mut s = showcase(Vec::new());
                    s.pc.devices_error = Some("pipe".into());
                    s
                },
                None,
            ),
            (
                "home-stale",
                || walked_home(|s| s.pc.devices_error = Some("pipe".into())),
                None,
            ),
            (
                "home-rescanning",
                || walked_home(|s| s.pc.devices_loading = true),
                None,
            ),
            ("microphone", || walked("dev:mic", |_| {}), None),
            ("microphone-warning", || warned("dev:mic"), None),
            ("mouse", || walked("dev:mouse", |_| {}), None),
            ("mouse-changed", mouse_changed, None),
            ("mouse-changed-end", mouse_changed, Some(scroll_end)),
            ("keyboard", || walked("dev:wooting", |_| {}), None),
            (
                "keyboard-scrolled",
                || walked("dev:wooting", |_| {}),
                Some(scroll),
            ),
            (
                "keyboard-end",
                || walked("dev:wooting", |_| {}),
                Some(scroll_end),
            ),
            (
                "keyboard-warning",
                || {
                    let mut s = showcase(showcase_cards());
                    s.pc.selected_device_id = Some("dev:wooting".into());
                    s
                },
                None,
            ),
            (
                "keyboard-readonly",
                || {
                    walked("dev:wooting", |s| {
                        s.pc.keyboard_error = Some("rejected".into());
                        if let Some(ref mut kb) = s.pc.keyboard {
                            kb.can_write = false;
                            kb.message = Some("Close Wootility to edit.".into());
                        }
                    })
                },
                None,
            ),
            (
                "keyboard-unread",
                || {
                    walked("dev:wooting", |s| {
                        s.pc.keyboard = None;
                        s.pc.keyboard_error = Some("gone".into());
                    })
                },
                None,
            ),
            ("headphones", || walked("dev:out", |_| {}), None),
            (
                "headphones-end",
                || walked("dev:out", |_| {}),
                Some(scroll_end),
            ),
            ("headphones-warning", || warned("dev:out"), None),
            (
                "headphones-format-menu",
                || {
                    walked("dev:out", |s| {
                        s.pc.audio_ui.open_picker = Some("audio-fmt-out".into());
                    })
                },
                Some(scroll),
            ),
            ("controller", || walked("dev:pad", |_| {}), None),
            (
                "controller-live",
                || {
                    walked("dev:pad", |s| {
                        if let Some(ref mut live) = s.pc.controller_ui.live {
                            live.extras = 0x10;
                            live.lx = 190;
                            live.ly = 80;
                            live.l2 = 180;
                        }
                    })
                },
                None,
            ),
            (
                "controller-end",
                || walked("dev:pad", |_| {}),
                Some(scroll_end),
            ),
            (
                "controller-calibrate",
                || {
                    walked("dev:pad", |s| {
                        s.open_calibrate_dialog();
                        s.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Range;
                        s.pc.controller_ui.calibrate_dialog.swept_left = (0..20).collect();
                    })
                },
                None,
            ),
            (
                "controller-editor",
                || walked("dev:pad", |s| s.open_profile_editor(None)),
                None,
            ),
            ("generic", generic, None),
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
            for (name, state) in [
                ("home-5", walked_home_demo as fn() -> AppState),
                ("microphone", || walked("dev:mic", |_| {})),
            ] {
                let mut large = state();
                large.settings.text_size = Some("large".into());
                capture(
                    format!("devices-{name}-large-text-{tag}.png"),
                    dims,
                    1.0,
                    large,
                    None,
                );
                capture(
                    format!("devices-{name}-scale125-{tag}.png"),
                    dims,
                    1.25,
                    state(),
                    None,
                );
            }
        }
        for (name, state) in [
            ("home-5", walked_home_demo as fn() -> AppState),
            ("home-9", || home_of(9)),
            ("microphone", || walked("dev:mic", |_| {})),
            ("headphones", || walked("dev:out", |_| {})),
            ("mouse-changed", mouse_changed),
            ("keyboard", || walked("dev:wooting", |_| {})),
            ("controller", || walked("dev:pad", |_| {})),
        ] {
            capture(
                format!("devices-{name}-small-1040x660.png"),
                (1040, 660),
                1.0,
                state(),
                None,
            );
            let mut large = state();
            large.settings.text_size = Some("large".into());
            capture(
                format!("devices-{name}-small-large-text-1040x660.png"),
                (1040, 660),
                1.0,
                large,
                None,
            );
        }
        capture(
            "devices-home-5-narrow-900x700.png".into(),
            (900, 700),
            1.0,
            walked_home_demo(),
            None,
        );
    }

    fn walked_home_demo() -> AppState {
        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Devices);
        s
    }

    fn mouse_changed() -> AppState {
        walked("dev:mouse", |s| {
            s.pc.mouse_ui.apply_edit(
                std::time::Instant::now(),
                exo_hid_devices::drivers::WritePersistence::VolatileRam,
                |c| {
                    c.polling_hz = 8000;
                    c.lod = exo_hid_devices::drivers::LodLevel::High2Mm;
                },
            );
        })
    }

    type Scene = (&'static str, fn() -> AppState);

    fn walked(id: &str, edit: impl FnOnce(&mut AppState)) -> AppState {
        let mut s = AppState::default();
        s.switch_room(crate::state::Room::Devices);
        open_device(&mut s, id.to_string());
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
            ("mouse-everything", || {
                walked("dev:mouse", |s| {
                    for mouse in &mut s.pc.mouse_ui.devices {
                        mouse.capabilities.has_sensor_rotation = true;
                        mouse.capabilities.has_debounce_ms = true;
                        mouse.capabilities.has_receiver_led = true;
                        mouse.capabilities.has_tmr_ds_click_modes = true;
                    }
                })
            }),
            ("audio-warning", || warned("dev:out")),
            ("microphone", || walked("dev:mic", |_| {})),
            ("microphone-warning", || warned("dev:mic")),
            ("home-advice", advice_open),
            ("generic", generic),
            ("home-nine", || home_of(9)),
            ("home-scanning", || {
                let mut s = showcase(Vec::new());
                s.pc.devices_loading = true;
                s
            }),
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
    fn devices_names_start_with_their_visible_words() {
        let mut off = Vec::new();
        let mut icons = std::collections::HashSet::new();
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
                    let chrome = e.key.as_deref().is_none_or(|key| {
                        ["mini-", "nav-", "top-", "win-", "search-"]
                            .iter()
                            .any(|prefix| key.starts_with(prefix))
                    });
                    let row = e
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("dev-card-"));
                    if e.role == "button" && !chrome && !row {
                        icons.insert(e.key.clone());
                        let name = e.label.as_deref().unwrap_or_default();
                        if name.is_empty() || e.help.as_deref() != Some(name) {
                            off.push(format!(
                                "{scene} {:?}: icon button named {name:?}, tooltip {:?}",
                                e.key, e.help
                            ));
                        }
                    }
                    continue;
                };
                let name = e.label.clone().unwrap_or_default();
                let words = e
                    .key
                    .as_deref()
                    .and_then(|key| key.strip_prefix("dev-card-"))
                    .and_then(|id| {
                        let key = format!("dev-name-{id}");
                        elements
                            .iter()
                            .find(|n| n.key.as_deref() == Some(key.as_str()))
                            .and_then(|n| n.text.as_deref())
                    })
                    .unwrap_or(words);
                if !name.to_lowercase().starts_with(&words.to_lowercase()) {
                    off.push(format!(
                        "{scene} {:?} {}: shows {words:?}, named {name:?}",
                        e.key, e.role
                    ));
                }
            }
        }
        assert!(off.is_empty(), "{}", off.join("\n"));
        assert!(
            icons.contains(&Some("dev-rescan".to_string())) && icons.len() >= 5,
            "{icons:?}"
        );
    }

    #[test]
    fn switches_sliders_and_selects_are_named_for_their_row() {
        let mut off = Vec::new();
        let mut checked = std::collections::HashSet::new();
        for (scene, state) in walk_scenes() {
            if scene.starts_with("home") {
                continue;
            }
            let rt = real_runtime(state(), (1280.0, 4200.0), false);
            let elements = rt.elements();
            let titles: Vec<(usize, &str)> = elements
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("set-label-") || key.ends_with("-label"))
                })
                .filter_map(|(i, e)| Some((i, e.text.as_deref()?)))
                .collect();
            for (i, e) in elements.iter().enumerate() {
                let control = matches!(
                    e.role,
                    "switch" | "slider" | "combobox" | "radiogroup" | "spinbutton"
                );
                let shell = e
                    .key
                    .as_deref()
                    .is_none_or(|key| key.starts_with("mini-") || key.starts_with("top-"));
                if !control || e.inert || shell {
                    continue;
                }
                let mut at = i;
                let mut row: Vec<&str> = Vec::new();
                if e.key.as_deref() == Some("mouse-prof") {
                    let heading = "Profiles";
                    assert!(elements.iter().any(|n| n.text.as_deref() == Some(heading)));
                    assert_eq!(e.label.as_deref(), Some(heading));
                    continue;
                }
                while let Some(up) = elements[at].parent {
                    row = titles
                        .iter()
                        .filter(|(t, _)| within(&elements, *t, up))
                        .map(|(_, words)| *words)
                        .collect();
                    if !row.is_empty() {
                        break;
                    }
                    at = up;
                }
                let name = e.label.clone().unwrap_or_default();
                checked.insert(e.key.clone());
                let named =
                    row.len() == 1 && name.to_lowercase().starts_with(&row[0].to_lowercase());
                if !named {
                    off.push(format!(
                        "{scene} {:?} {}: row {row:?}, named {name:?}",
                        e.key, e.role
                    ));
                }
            }
        }
        off.sort();
        off.dedup();
        assert!(off.is_empty(), "{}", off.join("\n"));
        assert!(checked.len() > 25, "{}", checked.len());
    }

    #[test]
    fn rescan_is_an_icon_that_names_itself_and_shows_when_it_is_busy() {
        let mut rt = real_runtime(showcase(showcase_cards()), (1280.0, 800.0), false);
        let button = rect_of(&rt, "dev-rescan");
        assert!(
            (button[2] - exo_kit::CONTROL_H).abs() < 0.5 && button[2] == button[3],
            "{button:?}"
        );
        assert!(rt.find("dev-rescan-spinner").is_none());
        let words = |rt: &rune::Runtime<AppState>| {
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Rescan"))
        };
        assert!(!words(&rt));
        let named = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dev-rescan"))
            .expect("rescan");
        assert_eq!(named.label.as_deref(), Some("Rescan devices"));
        assert_eq!(named.help.as_deref(), Some("Rescan devices"));
        let (x, y) = (button[0] + button[2] * 0.5, button[1] + button[3] * 0.5);
        rt.pointer_move(x, y);
        let delay = rt.help_delay;
        rt.frame(10.0);
        rt.frame(10.0 + delay + 0.1);
        rt.settle_all();
        rt.frame(11.0 + delay);
        assert!(
            rt.a11y_json().contains("Rescan devices"),
            "the tooltip and the name read the same"
        );

        for reduced in [false, true] {
            let mut busy = showcase(showcase_cards());
            busy.pc.devices_loading = true;
            busy.settings.reduce_motion = reduced;
            let mut rt = real_runtime(busy, (1280.0, 800.0), false);
            rt.set_system_reduced_motion(reduced);
            rt.frame(4.0);
            let spinner = rect_of(&rt, "dev-rescan-spinner");
            assert!(spinner[2] > 8.0, "{reduced}: {spinner:?}");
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
            Some("dev:mic"),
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
            late_rect[1] >= before[2].1[1] + before[2].1[3]
                && (late_rect[0] - before[2].1[0]).abs() <= 0.5,
            "a late device is the next row down: {late_rect:?} vs {:?}",
            before[2].1
        );
    }
}
