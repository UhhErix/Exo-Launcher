use crate::state::{AppState, HostStatus, InputMode};
use exo_kit::{
    Btn, Segmented, SelectMenuSpec, SelectOption, SelectTrigger, Switch, fg_secondary,
    select_menu_layers, select_trigger,
};
use exo_rpc::{
    ActionResult, CaptureStatusReply, METHOD_CAPTURE_ACT, METHOD_CAPTURE_SETTINGS,
    METHOD_SHELL_PICK_FOLDER, PickFolderReply, format_duration_ms,
};
use rune::{Align, El, Tx, el};
use serde_json::json;

#[derive(Debug, Clone, Default)]
pub struct CapturesUiState {
    pub settings_open_choice: Option<String>,
    pub settings_row_error: Option<(String, String)>,
    pub listening_hotkey: Option<String>,
    pub picking_folder: bool,
}

fn keys_label(raw: &str) -> String {
    raw.split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| match p {
            "PrintScreen" | "PrtSc" => "Print Screen",
            "PageUp" | "PgUp" => "Page Up",
            "PageDown" | "PgDn" => "Page Down",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

impl AppState {
    pub fn capture_save_settings_patch(&mut self, row_key: &'static str, patch: serde_json::Value) {
        self.media.captures_ui.settings_row_error = None;
        self.media.captures_ui.settings_open_choice = None;
        let undo = self.apply_capture_patch(&patch);
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, CaptureStatusReply>(METHOD_CAPTURE_SETTINGS, &patch, move |res| {
                handle.update(move |s, _| s.capture_settings_settled(row_key, &undo, res.ok()));
            });
        }
        #[cfg(not(windows))]
        let _ = (row_key, undo);
    }

    pub(crate) fn capture_settings_settled(
        &mut self,
        row_key: &str,
        undo: &serde_json::Value,
        reply: Option<CaptureStatusReply>,
    ) {
        let failed = match reply.as_ref() {
            Some(st) if st.ok => None,
            Some(st) => Some(st.message.clone()),
            None => Some(None),
        };
        if let Some(message) = failed {
            self.apply_capture_patch(undo);
            self.media.captures_ui.settings_row_error = Some((
                row_key.into(),
                message.unwrap_or_else(|| "Exo couldn’t save that. Try again.".into()),
            ));
        }
        let Some(st) = reply else {
            return;
        };
        if st.settings.is_some() || st.state.is_some() {
            self.media.capture_status = Some(st);
        }
    }

    pub(crate) fn apply_capture_patch(&mut self, patch: &serde_json::Value) -> serde_json::Value {
        let mut undo = serde_json::Map::new();
        let Some(cfg) = self
            .media
            .capture_status
            .as_mut()
            .and_then(|st| st.settings.as_mut())
        else {
            return undo.into();
        };
        let text = |key: &str| patch.get(key).and_then(|v| v.as_str());
        let flag = |key: &str| patch.get(key).and_then(|v| v.as_bool());
        let number = |key: &str| patch.get(key).and_then(|v| v.as_i64());
        for (key, slot) in [
            ("replayMode", &mut cfg.replay_mode),
            ("saveReplayKeys", &mut cfg.save_replay_keys),
            ("recordKeys", &mut cfg.record_keys),
            ("snipKeys", &mut cfg.snip_keys),
        ] {
            if let Some(v) = text(key) {
                undo.insert(key.into(), std::mem::replace(slot, v.to_string()).into());
            }
        }
        for (key, slot) in [
            ("callVoices", &mut cfg.call_voices),
            ("printScreen", &mut cfg.print_screen),
        ] {
            if let Some(v) = flag(key) {
                undo.insert(key.into(), std::mem::replace(slot, v).into());
            }
        }
        for (key, slot) in [
            ("replaySeconds", &mut cfg.replay_seconds),
            ("keepGb", &mut cfg.keep_gb),
            ("keepDays", &mut cfg.keep_days),
        ] {
            if let Some(v) = number(key) {
                undo.insert(key.into(), std::mem::replace(slot, v as i32).into());
            }
        }
        if let Some(v) = text("folder") {
            let old = std::mem::replace(&mut cfg.folder, v.to_string());
            undo.insert("folder".into(), old.into());
        }
        undo.into()
    }

    pub fn capture_pick_folder(&mut self) {
        if self.media.captures_ui.picking_folder || self.status == HostStatus::Standalone {
            return;
        }
        self.media.captures_ui.picking_folder = true;
        self.media.captures_ui.settings_row_error = None;
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, PickFolderReply>(
                METHOD_SHELL_PICK_FOLDER,
                &json!({ "title": "Choose where captures are saved" }),
                move |res| {
                    handle.update(move |s, _| {
                        s.media.captures_ui.picking_folder = false;
                        match res {
                            Ok(r) if r.ok => {
                                if let Some(path) = r.path {
                                    s.capture_save_settings_patch(
                                        "folder",
                                        json!({ "folder": path }),
                                    );
                                }
                            }
                            Ok(r) if r.cancelled => {}
                            Ok(r) => {
                                s.media.captures_ui.settings_row_error = Some((
                                    "folder".into(),
                                    r.message.unwrap_or_else(|| {
                                        "Exo couldn’t open the folder picker. Try again.".into()
                                    }),
                                ));
                            }
                            Err(_) => {
                                s.media.captures_ui.settings_row_error = Some((
                                    "folder".into(),
                                    "Exo couldn’t open the folder picker. Try again.".into(),
                                ));
                            }
                        }
                    });
                },
            );
        }
    }

    pub fn capture_open_folder(&mut self) {
        self.media.captures_ui.settings_row_error = None;
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ActionResult>(
                METHOD_CAPTURE_ACT,
                &json!({ "action": "openFolder" }),
                move |res| {
                    if let Ok(r) = res
                        && !r.ok
                    {
                        handle.update(move |s, _| {
                            s.media.captures_ui.settings_row_error = Some((
                                "folder".into(),
                                r.message.unwrap_or_else(|| {
                                    "Exo couldn’t open the captures folder.".into()
                                }),
                            ));
                        });
                    }
                },
            );
        }
    }
}
fn settings_err_for(s: &AppState, row_key: &str) -> Option<String> {
    s.media
        .captures_ui
        .settings_row_error
        .as_ref()
        .filter(|(k, _)| k == row_key)
        .map(|(_, m)| m.clone())
}

fn is_capture_setting_highlighted(s: &AppState, id: &str) -> bool {
    s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id)
}

const REPLAY_LENGTHS: [(&str, &str); 5] = [
    ("30", "30 s"),
    ("60", "1 min"),
    ("120", "2 min"),
    ("300", "5 min"),
    ("600", "10 min"),
];

const KEEP_SIZES: [(&str, &str); 4] = [
    ("0", "No limit"),
    ("25", "25 GB"),
    ("50", "50 GB"),
    ("100", "100 GB"),
];

const KEEP_DAYS: [(&str, &str); 4] = [
    ("0", "Never"),
    ("7", "7 days"),
    ("30", "30 days"),
    ("90", "90 days"),
];

struct CaptureSelect {
    row_key: &'static str,
    highlight_id: &'static str,
    label: &'static str,
    detail: Option<String>,
    current: String,
    choices: &'static [(&'static str, &'static str)],
}

fn capture_select_row(s: &AppState, spec: CaptureSelect, disabled: bool) -> El {
    let row_key = spec.row_key;
    let open = s.media.captures_ui.settings_open_choice.as_deref() == Some(row_key);
    let shown = spec
        .choices
        .iter()
        .find(|(v, _)| *v == spec.current)
        .map_or_else(|| spec.current.clone(), |(_, l)| (*l).to_string());
    let err = settings_err_for(s, row_key);
    crate::settings::set_row(
        spec.label,
        spec.detail.as_deref(),
        err.as_deref(),
        is_capture_setting_highlighted(s, spec.highlight_id),
        select_trigger(
            SelectTrigger::new(
                format!("cap-set-ch-{row_key}"),
                format!("{shown}, {}", spec.label),
                shown,
            )
            .open(open)
            .disabled(disabled)
            .gamepad_focus(s.input_mode == InputMode::Gamepad),
            move |s: &mut AppState, _| {
                s.media.captures_ui.settings_open_choice =
                    if open { None } else { Some(row_key.into()) };
            },
        ),
    )
}

pub(crate) fn settings_menu_layers(s: &AppState) -> Vec<El> {
    if s.pc.settings_section.tab() != crate::settings_state::SettingsSection::InGame {
        return Vec::new();
    }
    let Some(row_key) = s.media.captures_ui.settings_open_choice.clone() else {
        return Vec::new();
    };
    let cfg = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.settings.as_ref());
    let Some(cfg) = cfg else {
        return Vec::new();
    };
    let (key, field, current, choices): (&'static str, &'static str, i32, &[(&str, &str)]) =
        match row_key.as_str() {
            "length" => (
                "length",
                "replaySeconds",
                cfg.replay_seconds,
                &REPLAY_LENGTHS,
            ),
            "gb" => ("gb", "keepGb", cfg.keep_gb, &KEEP_SIZES),
            "days" => ("days", "keepDays", cfg.keep_days, &KEEP_DAYS),
            _ => return Vec::new(),
        };
    select_menu_layers(SelectMenuSpec {
        id: format!("cap-set-opt-{row_key}"),
        trigger_key: format!("cap-set-ch-{row_key}"),
        selected: current.to_string(),
        options: choices
            .iter()
            .map(|(v, l)| SelectOption::new(*v, *l))
            .collect(),
        width: 200.0,
        align: Align::End,
        gamepad_focus: s.input_mode == InputMode::Gamepad,
        on_select: std::rc::Rc::new(move |s: &mut AppState, value: &str, _: &mut Tx| {
            if let Ok(number) = value.parse::<i32>() {
                let mut patch = serde_json::Map::new();
                patch.insert(field.into(), json!(number));
                s.capture_save_settings_patch(key, serde_json::Value::Object(patch));
            }
        }),
        on_dismiss: std::rc::Rc::new(|s: &mut AppState, _: &mut Tx| {
            s.media.captures_ui.settings_open_choice = None;
        }),
    })
}

fn capture_switch_row(
    s: &AppState,
    spec: (&'static str, &'static str, &'static str, &'static str),
    on: bool,
    disabled: bool,
    detail: Option<String>,
    error: Option<String>,
) -> El {
    let (key, row_key, highlight_id, label) = spec;
    crate::settings::set_row(
        label,
        detail.as_deref(),
        error.as_deref(),
        is_capture_setting_highlighted(s, highlight_id),
        Switch::new(key, label, on)
            .disabled(disabled)
            .on_press(move |s: &mut AppState| {
                let mut patch = serde_json::Map::new();
                patch.insert(row_key.into(), json!(!on));
                s.capture_save_settings_patch(row_key, serde_json::Value::Object(patch));
            }),
    )
}

pub(crate) fn settings_body(s: &AppState) -> Vec<crate::settings_shell::Group> {
    let status = s.media.capture_status.as_ref();
    let live = status.and_then(|st| st.state.as_ref());
    let cfg = status.and_then(|st| st.settings.as_ref());
    if !capture_present(s) {
        return vec![crate::settings_shell::group(
            "Capture",
            vec![crate::settings::set_row(
                "Exo Capture",
                Some("Missing from this install. Reinstall Exo to repair it."),
                None,
                is_capture_setting_highlighted(s, "capture-missing"),
                el(),
            )],
        )];
    }

    let disabled = cfg.is_none();
    let mode = cfg.map(|c| c.replay_mode.as_str()).unwrap_or("games");
    let replay_secs = cfg.map(|c| c.replay_seconds).unwrap_or(60).to_string();

    let call_voices = cfg.is_some_and(|c| c.call_voices);
    let print_screen = cfg.is_some_and(|c| c.print_screen);
    let keep_gb = cfg.map(|c| c.keep_gb).unwrap_or(0).to_string();
    let keep_days = cfg.map(|c| c.keep_days).unwrap_or(0).to_string();

    let mode_error = settings_err_for(s, "mode");
    let mut rec_rows = Vec::new();
    if disabled {
        rec_rows.push(
            exo_kit::row_note("Reading capture settings…", fg_secondary()).key("cap-set-reading"),
        );
    }
    rec_rows.push(crate::settings::set_row(
        "Instant replay",
        Some("Keeps the last moments ready to save"),
        mode_error.as_deref(),
        is_capture_setting_highlighted(s, "capture-replay-mode"),
        Segmented::new(
            "cap-set-opt-mode",
            "Instant replay",
            mode,
            |s: &mut AppState, value: &str, _: &mut Tx| {
                s.capture_save_settings_patch("mode", json!({ "replayMode": value }));
            },
        )
        .option("games", "While playing")
        .option("always", "Always")
        .option("off", "Off")
        .disabled(disabled)
        .build(),
    ));

    if mode != "off" {
        let mut detail_parts = Vec::new();
        if let Some(l) = live
            && l.buffering
        {
            match l.replay_retained_ms {
                Some(ms) => detail_parts.push(format!("{} available", format_duration_ms(ms))),
                None => detail_parts.push("Available time is unknown".into()),
            }
        }
        if let (Some(c), Some(l)) = (cfg, live)
            && let Some(lim) = l.replay_limit_seconds
            && lim < c.replay_seconds as f64
        {
            detail_parts.push(format!(
                "Up to {} on this PC",
                format_duration_ms(lim * 1000.0)
            ));
        }
        let detail = (!detail_parts.is_empty()).then(|| detail_parts.join(" · "));
        rec_rows.push(capture_select_row(
            s,
            CaptureSelect {
                row_key: "length",
                highlight_id: "capture-replay-length",
                label: "Replay length",
                detail,
                current: replay_secs,
                choices: &REPLAY_LENGTHS,
            },
            disabled,
        ));
    }

    rec_rows.push(capture_switch_row(
        s,
        (
            "cap-set-call",
            "callVoices",
            "capture-voice-chat",
            "Record voice chat",
        ),
        call_voices,
        disabled,
        None,
        settings_err_for(s, "callVoices"),
    ));

    let mut hotkey_rows = Vec::new();
    for (highlight_id, label, field, keys, ok) in [
        (
            "capture-hk-save-replay",
            "Save replay",
            "saveReplayKeys",
            cfg.map(|c| c.save_replay_keys.as_str()).unwrap_or(""),
            live.is_none_or(|l| l.hotkeys.save_replay),
        ),
        (
            "capture-hk-record",
            "Record",
            "recordKeys",
            cfg.map(|c| c.record_keys.as_str()).unwrap_or(""),
            live.is_none_or(|l| l.hotkeys.record),
        ),
        (
            "capture-hk-snip",
            "Snip",
            "snipKeys",
            cfg.map(|c| c.snip_keys.as_str()).unwrap_or(""),
            live.is_none_or(|l| l.hotkeys.snip),
        ),
    ] {
        let listening = s.media.captures_ui.listening_hotkey.as_deref() == Some(field);
        let btn_lbl = if listening {
            "Press keys".to_string()
        } else {
            let k = keys_label(keys);
            if k.is_empty() { "Set keys".into() } else { k }
        };
        let err: Option<String> = settings_err_for(s, field)
            .or_else(|| (!ok).then(|| "Another app already uses these keys. Pick others.".into()));
        let detail = listening.then_some("Press the new keys, or Esc to keep these");
        hotkey_rows.push(crate::settings::set_row(
            label,
            detail,
            err.as_deref(),
            is_capture_setting_highlighted(s, highlight_id),
            Btn::quiet(format!("cap-hk-{field}"), btn_lbl.clone())
                .aria_label(format!("{btn_lbl}, {label} keys"))
                .checked(listening)
                .disabled(disabled)
                .on_press(move |s: &mut AppState| {
                    s.media.captures_ui.listening_hotkey =
                        if listening { None } else { Some(field.into()) };
                }),
        ));
    }

    let print_blocked = live.is_some_and(|l| !l.hotkeys.print_screen) && print_screen;
    let prt_err = settings_err_for(s, "printScreen").or_else(|| {
        print_blocked.then(|| {
            "Windows keeps Print Screen for Snipping Tool. Turn that off in Windows Settings > Accessibility > Keyboard."
                .into()
        })
    });
    hotkey_rows.push(capture_switch_row(
        s,
        (
            "cap-set-prtsc",
            "printScreen",
            "capture-print-screen",
            "Print Screen snips",
        ),
        print_screen,
        disabled,
        None,
        prt_err,
    ));

    let folder_detail = cfg
        .map(|c| c.folder.clone())
        .filter(|f| !f.is_empty())
        .or_else(|| status.and_then(|st| st.folder.clone()));
    let folder_err = settings_err_for(s, "folder");
    let picking = s.media.captures_ui.picking_folder;
    let mut storage_rows = vec![crate::settings::set_row(
        "Save to",
        folder_detail.as_deref(),
        folder_err.as_deref(),
        is_capture_setting_highlighted(s, "capture-folder"),
        crate::settings_shell::controls(vec![
            Btn::quiet("cap-set-folder-open", "Open")
                .aria_label("Open capture folder")
                .disabled(disabled)
                .on_press(|s: &mut AppState| s.capture_open_folder()),
            Btn::quiet("cap-set-folder-change", "Change")
                .aria_label("Change capture folder")
                .disabled(disabled)
                .busy(picking)
                .on_press(|s: &mut AppState| s.capture_pick_folder()),
        ]),
    )];

    storage_rows.push(capture_select_row(
        s,
        CaptureSelect {
            row_key: "gb",
            highlight_id: "capture-max-storage",
            label: "Max storage",
            detail: None,
            current: keep_gb,
            choices: &KEEP_SIZES,
        },
        disabled,
    ));

    storage_rows.push(capture_select_row(
        s,
        CaptureSelect {
            row_key: "days",
            highlight_id: "capture-auto-delete",
            label: "Auto-delete after",
            detail: None,
            current: keep_days,
            choices: &KEEP_DAYS,
        },
        disabled,
    ));

    vec![
        crate::settings_shell::group("Recording", rec_rows),
        crate::settings_shell::group("Hotkeys", hotkey_rows),
        crate::settings_shell::group("Storage", storage_rows),
    ]
}

pub(crate) fn replay_unavailable_reason(s: &AppState) -> &'static str {
    if !capture_present(s) {
        return "Exo Capture is missing";
    }
    let mode = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.settings.as_ref())
        .map(|c| c.replay_mode.as_str());
    match mode {
        Some("off") => "Replay is off",
        Some("always") => "Not running",
        _ => "Needs a game open",
    }
}

pub(crate) fn capture_present(s: &AppState) -> bool {
    let status = s.media.capture_status.as_ref();
    status
        .and_then(|st| st.state.as_ref())
        .map_or_else(|| status.is_none_or(|st| st.present), |l| l.present)
}

pub(crate) fn replay_length_shown(s: &AppState) -> bool {
    s.media
        .capture_status
        .as_ref()
        .and_then(|st| st.settings.as_ref())
        .is_none_or(|c| c.replay_mode != "off")
}
