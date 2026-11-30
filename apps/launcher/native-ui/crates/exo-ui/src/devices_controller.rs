use crate::devices_audio::{
    format_local_date, format_local_datetime, format_thousands, port_words,
};
use crate::devices_stage::{
    DetailPage, Marker, detail_page, detail_section, device_row, device_switch_press,
    port_advice_row, product_bounds, product_element, row_below, segmented, slider_width,
    value_words,
};
use crate::state::{AppState, HostStatus, Room};
use exo_kit::{
    Btn, COLUMN_GAP, CONTROL_GAP, DIALOG_CALIBRATE_W, DIALOG_EDITOR_W, FG, FIELD_MIN_W, Ground,
    INSET_GAP, INSET_X, INSET_Y, IconBtn, ListRow, MOTION_FLIGHT, Material, Metric, NUMBER_BADGE,
    RADIUS_PILL, ROW_GAP, SCOPE_SIZE, SELECT_MENU_W, SPINNER_ROW, SelectMenuSpec, SelectOption,
    SelectTrigger, Tone, bad, controls, dialog_footer, divider, fg_secondary, hairline_strong,
    icon_close, modal_host, modal_host_tx, number_badge, progress_bar, progress_bar_fill, raised,
    scaled, search_field, select_menu_layers, select_trigger, slider_with_value, spinner,
    text_field_on, type_body, type_detail, type_dialog_title, type_row_title,
};
use exo_rpc::{
    ButtonCheck, ControllerCalibrateReply, ControllerGameProfile, ControllerGameProfilesReply,
    ControllerMeasureReply, ControllerPolling, ControllerQualityReply, ControllerReadReply,
    ControllerSettingsReply, ControllerSoundReply, ControllerStateEvent, ControllerTestEdgeReply,
    ControllerTestRestReply, HidInputEvent, METHOD_CONTROLLER_CALIBRATE,
    METHOD_CONTROLLER_GAME_PROFILES, METHOD_CONTROLLER_GAME_PROFILES_SAVE,
    METHOD_CONTROLLER_MEASURE, METHOD_CONTROLLER_QUALITY, METHOD_CONTROLLER_READ,
    METHOD_CONTROLLER_SETTINGS, METHOD_CONTROLLER_SOUND, METHOD_CONTROLLER_TEST,
    METHOD_CONTROLLER_WATCH, METHOD_STEAM_INPUT_STATE, PadOverrides, PadSettings, PeripheralCard,
    SteamInputStateReply, StickEdge, StickRest, TriggerSweep,
};
use rune::{Align, El, Shape, TextEdit, canvas, col, edit_access, el, row, text, text_input};
use serde_json::json;
use std::collections::HashSet;
use std::rc::Rc;
const CALIBRATE_BINS: usize = 36;
const SONY_UPDATE_URL: &str = "https://www.playstation.com/support/hardware/ps5-controller-update/";

const LIGHT_COLOR_CHOICES: &[(&str, &str)] = &[
    ("#FFFFFF", "White"),
    ("#1E64FF", "Blue"),
    ("#00C8FF", "Cyan"),
    ("#8A2BE2", "Purple"),
    ("#FF4FA0", "Pink"),
    ("#FF2020", "Red"),
    ("#FF8C00", "Orange"),
    ("#20D060", "Green"),
];

fn pad_light_choices() -> Vec<(&'static str, &'static str)> {
    let mut out = vec![("games", "Games set it"), ("off", "Off")];
    out.extend_from_slice(LIGHT_COLOR_CHOICES);
    out
}

fn profile_light_choices() -> Vec<(&'static str, &'static str)> {
    let mut out = vec![
        ("same", "As usual"),
        ("games", "Games set it"),
        ("off", "Off"),
    ];
    out.extend_from_slice(LIGHT_COLOR_CHOICES);
    out
}

const STRENGTH_CHOICES: &[(&str, &str)] = &[
    ("full", "Full"),
    ("medium", "Medium"),
    ("low", "Low"),
    ("off", "Off"),
];

const TRIGGER_STRENGTH_CHOICES: &[(&str, &str)] = &[
    ("full", "Full"),
    ("medium", "Medium"),
    ("low", "Low"),
    ("off", "Lightest"),
];

const PROFILE_ONOFF_CHOICES: &[(&str, &str)] =
    &[("same", "As usual"), ("on", "On"), ("off", "Off")];

const PROFILE_STRENGTH_CHOICES: &[(&str, &str)] = &[
    ("same", "As usual"),
    ("full", "Full"),
    ("medium", "Medium"),
    ("low", "Low"),
    ("off", "Off"),
];

const PROFILE_TRIGGER_CHOICES: &[(&str, &str)] = &[
    ("same", "As usual"),
    ("full", "Full"),
    ("medium", "Medium"),
    ("low", "Low"),
    ("off", "Lightest"),
];

const PAD_KEYS: &[(u32, &str)] = &[
    (0x40, "Left back"),
    (0x80, "Right back"),
    (0x10, "Left Fn"),
    (0x20, "Right Fn"),
];

const EDGE_MARKERS: &[(usize, u32, f32, f32)] = &[(1, 0x10, 0.341, 0.668), (2, 0x20, 0.657, 0.668)];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StickTestStep {
    #[default]
    Idle,
    Rest,
    Edge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalibrationPhase {
    #[default]
    Intro,
    Before,
    Center,
    Range,
    Ending,
    After,
    Done,
}

#[derive(Debug, Clone, Default)]
pub struct CalibrationDialogState {
    pub open: bool,
    pub phase: CalibrationPhase,
    pub in_range: bool,
    pub error: Option<String>,
    pub before: Vec<StickRest>,
    pub after: Vec<StickRest>,
    pub swept_left: HashSet<usize>,
    pub swept_right: HashSet<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct ProfileEditorState {
    pub draft: ControllerGameProfile,
    pub is_new: bool,
    pub name_edit: TextEdit,
    pub game_picker_open: bool,
    pub game_query: TextEdit,
    pub busy: bool,
    pub error: Option<String>,
    pub open_choice: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ControllerLabState {
    pub watching_id: Option<String>,
    pub last_watch_renew: f64,
    pub read_id: Option<String>,
    pub read: Option<ControllerReadReply>,
    pub live: Option<ControllerStateEvent>,
    pub polling_id: Option<String>,
    pub polling: Option<ControllerPolling>,
    pub polling_busy: bool,
    pub polling_error: Option<String>,
    pub stick_step: StickTestStep,
    pub stick_ran_rest: Option<(Option<StickRest>, Option<StickRest>)>,
    pub stick_ran_edge: Option<(Option<StickEdge>, Option<StickEdge>)>,
    pub stick_error: Option<String>,
    pub trigger_most_l2: u8,
    pub trigger_most_r2: u8,
    pub trigger_swept: Option<(Option<TriggerSweep>, Option<TriggerSweep>)>,
    pub trigger_testing: bool,
    pub trigger_error: Option<String>,
    pub button_check: Option<ButtonCheck>,
    pub button_testing: bool,
    pub button_error: Option<String>,
    pub pad_settings: PadSettings,
    pub pad_settings_busy: bool,
    pub pad_settings_error: Option<String>,
    pub pad_settings_error_row: Option<String>,
    pub sound_on: bool,
    pub sound_busy: bool,
    pub sound_error: Option<String>,
    pub open_choice: Option<String>,
    pub calibration_error: Option<String>,
    pub calibration_busy: bool,
    pub keep_armed: bool,
    pub calibrate_dialog: CalibrationDialogState,
    pub steam_input: Option<SteamInputStateReply>,
    pub game_profiles: Option<Vec<ControllerGameProfile>>,
    pub game_profiles_error: Option<String>,
    pub profile_editor: Option<ProfileEditorState>,
}

impl ControllerLabState {
    pub fn demo() -> Self {
        Self {
            read_id: Some("dev:pad".into()),
            read: Some(ControllerReadReply {
                ok: true,
                link: Some("usb".into()),
                edge: Some(true),
                firmware: Some(exo_rpc::ControllerFirmware {
                    version: "0520".into(),
                    built: "2026-06-10".into(),
                    latest: Some("0520".into()),
                    current: Some(true),
                }),
                layers: Some(exo_rpc::ControllerLayers {
                    steam_play_station: Some("off".into()),
                    tools: Vec::new(),
                    polling_driver: false,
                    memory_integrity: Some(true),
                }),
                calibration: Some(exo_rpc::ControllerCalibration {
                    calibrated: false,
                    kept: false,
                    can_undo: false,
                    holds: None,
                    put_back: None,
                }),
                settings: Some(PadSettings::default()),
                sound: Some(false),
                remembered: Some(true),
                slots: Some(vec![
                    exo_rpc::ControllerSlot {
                        number: 1,
                        empty: false,
                        name: Some("Default".into()),
                    },
                    exo_rpc::ControllerSlot {
                        number: 2,
                        empty: false,
                        name: Some("FPS".into()),
                    },
                    exo_rpc::ControllerSlot {
                        number: 3,
                        empty: true,
                        name: None,
                    },
                    exo_rpc::ControllerSlot {
                        number: 4,
                        empty: true,
                        name: None,
                    },
                ]),
                tested: None,
                message: None,
            }),
            live: Some(ControllerStateEvent {
                id: "dev:pad".into(),
                lx: 128,
                ly: 128,
                rx: 128,
                ry: 128,
                l2: 0,
                r2: 0,
                profile: Some(1),
                stop_l: Some(0),
                stop_r: Some(0),
                battery: Some(90),
                charging: true,
                extras: 0,
            }),
            polling_id: Some("dev:pad".into()),
            polling: Some(ControllerPolling {
                rate: 1000.0,
                fresh: Some(1000.0),
                p99: 1.1,
                jitter: 0.1,
                repeats: Some(0.0),
                reports: 3000,
                batched: 0.0,
                changes: false,
            }),
            steam_input: Some(SteamInputStateReply {
                ok: true,
                steam: true,
                native: 12,
                translated: 2,
            }),
            game_profiles: Some(Vec::new()),
            ..Self::default()
        }
    }
}

pub fn pad_settable(connection: Option<&str>) -> bool {
    connection == Some("usb")
}

pub fn axis_percent(val: Option<u8>) -> String {
    match val {
        None => "–".into(),
        Some(v) => {
            let pct = ((v as f64 - 127.5) / 127.5) * 100.0;
            let sign = if pct >= 0.0 { "+" } else { "−" };
            format!("{sign}{:.1}", pct.abs())
        }
    }
}

pub fn deadzone_for(rest: &StickRest) -> i32 {
    let off = rest.offset_x.abs().max(rest.offset_y.abs());
    (off + (rest.noise as f64 / 127.5) * 100.0).ceil() as i32
}

pub fn trigger_share(val: u8) -> i32 {
    ((val as f64 / 255.0) * 100.0).round() as i32
}

pub fn sweep_bin(x: u8, y: u8) -> Option<usize> {
    let dx = (x as f64 - 127.5) / 127.5;
    let dy = (y as f64 - 127.5) / 127.5;
    if dx.hypot(dy) < 0.5 {
        return None;
    }
    let frac = (dy.atan2(dx) + std::f64::consts::PI) / std::f64::consts::TAU;
    Some(((frac * CALIBRATE_BINS as f64).floor() as usize) % CALIBRATE_BINS)
}

pub fn sweep_percent(bins: &HashSet<usize>) -> i32 {
    ((bins.len() as f64 / CALIBRATE_BINS as f64) * 100.0).round() as i32
}

pub fn stick_verdict(
    rest: Option<&StickRest>,
    edge: Option<&StickEdge>,
    edge_attempted: bool,
) -> (String, Option<bool>) {
    let mut parts = Vec::new();
    let mut good_stick = true;
    if let Some(r) = rest {
        let off = r.offset_x.abs().max(r.offset_y.abs());
        let step_w = if r.noise == 1 { "step" } else { "steps" };
        parts.push(format!("center {off:.1}% off"));
        parts.push(format!("wanders {} {step_w}", r.noise));
        parts.push(format!("a {}% deadzone hides it", deadzone_for(r)));
        if let Some(creep) = r.creep
            && creep >= 1.0
        {
            parts.push(format!("crept {creep:.0}% while left alone"));
        }
        good_stick &= off <= 2.0 && r.noise <= 2 && r.creep.unwrap_or(0.0) < 1.0;
    }
    let mut has_full_edge = false;
    if let Some(e) = edge {
        if e.covered < 0.75 {
            parts.push("roll it all the way around to measure its edge".into());
        } else {
            has_full_edge = true;
            parts.push(format!("reaches {:.0}%", e.reach));
            parts.push(format!("{:.0}% out of round", e.circularity));
            good_stick &= e.reach >= 97.0 && e.circularity <= 6.0;
        }
    } else if edge_attempted {
        parts.push("roll it all the way around to measure its edge".into());
    }
    let joined = parts.join(" · ");
    let mut chars = joined.chars();
    let sentence = match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    };
    (sentence, has_full_edge.then_some(good_stick))
}

pub fn pad_settings_changed(s: &PadSettings) -> bool {
    s.light.is_some()
        || s.player_light
        || s.mic_off
        || s.speaker_off
        || s.vibration != "full"
        || s.trigger_effects != "full"
}

pub fn save_profile_list(
    existing: &[ControllerGameProfile],
    draft: ControllerGameProfile,
) -> Vec<ControllerGameProfile> {
    let stripped: Vec<ControllerGameProfile> = existing
        .iter()
        .map(|p| {
            if p.id == draft.id {
                draft.clone()
            } else {
                let mut copy = p.clone();
                copy.games.retain(|g| !draft.games.contains(g));
                copy
            }
        })
        .collect();
    if existing.iter().any(|p| p.id == draft.id) {
        stripped
    } else {
        let mut out = stripped;
        out.push(draft);
        out
    }
}

fn choice_label(choices: &[(&str, &str)], value: &str) -> String {
    choices
        .iter()
        .find(|(v, _)| *v == value)
        .map(|(_, l)| (*l).to_string())
        .unwrap_or_else(|| value.to_string())
}

fn stick_offset_summary(rest: Option<&StickRest>) -> String {
    match rest {
        Some(r) => format!("{:.1}%", r.offset_x.abs().max(r.offset_y.abs())),
        None => "–".into(),
    }
}

impl AppState {
    pub fn open_controller_page(&mut self, id: String) {
        let prev = self.pc.controller_ui.watching_id.clone();
        if prev.as_deref() != Some(id.as_str()) {
            self.stop_controller_watch();
            self.pc.controller_ui.live = None;
            self.pc.controller_ui.trigger_most_l2 = 0;
            self.pc.controller_ui.trigger_most_r2 = 0;
            self.pc.controller_ui.trigger_swept = None;
            self.pc.controller_ui.button_check = None;
            self.pc.controller_ui.stick_ran_rest = None;
            self.pc.controller_ui.stick_ran_edge = None;
            self.pc.controller_ui.stick_error = None;
            self.pc.controller_ui.open_choice = None;
            self.pc.controller_ui.keep_armed = false;
            self.pc.controller_ui.calibrate_dialog = CalibrationDialogState::default();
        }
        self.pc.controller_ui.watching_id = Some(id.clone());
        self.controller_read(&id);
        self.controller_watch(&id, true);
        if self.pc.controller_ui.polling_id.as_deref() != Some(id.as_str()) {
            self.pc.controller_ui.polling_id = Some(id.clone());
            self.controller_measure(&id);
        }
        self.load_steam_input_state();
        self.load_controller_game_profiles();
    }

    pub fn close_controller_page(&mut self) {
        if self.pc.controller_ui.calibrate_dialog.in_range
            && let Some(id) = self.pc.controller_ui.watching_id.clone()
        {
            self.controller_calibrate_cancel(&id);
        }
        self.pc.controller_ui.calibrate_dialog = CalibrationDialogState::default();
        self.pc.controller_ui.profile_editor = None;
        self.pc.controller_ui.open_choice = None;
        self.stop_controller_watch();
        self.pc.selected_device_id = None;
    }

    pub fn stop_controller_watch(&mut self) {
        if let Some(id) = self.pc.controller_ui.watching_id.take() {
            self.controller_watch(&id, false);
        }
    }

    pub fn controller_read(&mut self, id: &str) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let target_id = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let id_copy = target_id.clone();
            rpc.call::<_, ControllerReadReply>(
                METHOD_CONTROLLER_READ,
                &json!({ "id": target_id }),
                move |res| {
                    if let Ok(reply) = res {
                        handle.update(move |s, _| {
                            s.pc.controller_ui.read_id = Some(id_copy);
                            if let Some(ref settings) = reply.settings {
                                s.pc.controller_ui.pad_settings = settings.clone();
                            } else {
                                s.pc.controller_ui.pad_settings = PadSettings::default();
                            }
                            s.pc.controller_ui.sound_on = reply.sound.unwrap_or(false);
                            s.pc.controller_ui.read = Some(reply);
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = target_id;
    }

    pub fn controller_watch(&mut self, id: &str, on: bool) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(
                METHOD_CONTROLLER_WATCH,
                &json!({ "id": id, "on": on }),
                |_| {},
            );
        }
        #[cfg(not(windows))]
        let _ = (id, on);
    }

    pub fn controller_measure(&mut self, id: &str) {
        if self.pc.controller_ui.polling_busy {
            return;
        }
        self.pc.controller_ui.polling_busy = true;
        self.pc.controller_ui.polling_error = None;
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.polling_busy = false;
            return;
        }
        let target_id = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ControllerMeasureReply>(
                METHOD_CONTROLLER_MEASURE,
                &json!({ "id": target_id, "seconds": 3 }),
                move |res| {
                    handle.update(move |s, _| {
                        s.pc.controller_ui.polling_busy = false;
                        match res {
                            Ok(reply) if reply.ok && reply.polling.is_some() => {
                                s.pc.controller_ui.polling = reply.polling;
                            }
                            Ok(reply) => {
                                s.pc.controller_ui.polling_error =
                                    Some(reply.message.unwrap_or_else(|| {
                                        "Exo couldn’t measure it. Try again.".into()
                                    }));
                            }
                            Err(_) => {
                                s.pc.controller_ui.polling_error =
                                    Some("Exo couldn’t measure it. Try again.".into());
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = target_id;
    }

    pub fn controller_run_stick_test(&mut self, id: &str) {
        if self.pc.controller_ui.stick_step != StickTestStep::Idle {
            return;
        }
        self.pc.controller_ui.stick_step = StickTestStep::Rest;
        self.pc.controller_ui.stick_error = None;
        self.pc.controller_ui.stick_ran_rest = None;
        self.pc.controller_ui.stick_ran_edge = None;
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.stick_step = StickTestStep::Idle;
            return;
        }
        let target_id = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let rpc_edge = rpc.clone();
            let id_edge = target_id.clone();
            rpc.call::<_, ControllerTestRestReply>(
                METHOD_CONTROLLER_TEST,
                &json!({ "id": target_id, "kind": "rest", "seconds": 5 }),
                move |res| match res {
                    Ok(rest) if rest.ok => {
                        let h2 = handle.clone();
                        handle.update(move |s, _| {
                            s.pc.controller_ui.stick_ran_rest = Some((rest.left, rest.right));
                            s.pc.controller_ui.stick_step = StickTestStep::Edge;
                        });
                        rpc_edge.call::<_, ControllerTestEdgeReply>(
                            METHOD_CONTROLLER_TEST,
                            &json!({ "id": id_edge, "kind": "edge", "seconds": 6 }),
                            move |edge_res| {
                                h2.update(move |s, _| {
                                    s.pc.controller_ui.stick_step = StickTestStep::Idle;
                                    match edge_res {
                                        Ok(edge) if edge.ok => {
                                            s.pc.controller_ui.stick_ran_edge =
                                                Some((edge.left, edge.right));
                                        }
                                        Ok(edge) => {
                                            s.pc.controller_ui.stick_error =
                                                Some(edge.message.unwrap_or_else(|| {
                                                    "The test stopped. Try again.".into()
                                                }));
                                        }
                                        Err(_) => {
                                            s.pc.controller_ui.stick_error =
                                                Some("The test stopped. Try again.".into());
                                        }
                                    }
                                });
                            },
                        );
                    }
                    Ok(rest) => {
                        handle.update(move |s, _| {
                            s.pc.controller_ui.stick_step = StickTestStep::Idle;
                            s.pc.controller_ui.stick_error = Some(
                                rest.message
                                    .unwrap_or_else(|| "The test stopped. Try again.".into()),
                            );
                        });
                    }
                    Err(_) => {
                        handle.update(|s, _| {
                            s.pc.controller_ui.stick_step = StickTestStep::Idle;
                            s.pc.controller_ui.stick_error =
                                Some("The test stopped. Try again.".into());
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = target_id;
    }

    pub fn controller_test_triggers(&mut self, id: &str) {
        if self.pc.controller_ui.trigger_testing {
            return;
        }
        self.pc.controller_ui.trigger_testing = true;
        self.pc.controller_ui.trigger_error = None;
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.trigger_testing = false;
            return;
        }
        let target_id = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ControllerQualityReply>(
                METHOD_CONTROLLER_QUALITY,
                &json!({ "id": target_id, "kind": "triggers", "seconds": 6 }),
                move |res| {
                    handle.update(move |s, _| {
                        s.pc.controller_ui.trigger_testing = false;
                        match res {
                            Ok(ans) if ans.ok => {
                                s.pc.controller_ui.trigger_swept = Some((ans.left, ans.right));
                            }
                            Ok(ans) => {
                                s.pc.controller_ui.trigger_error = Some(
                                    ans.message
                                        .unwrap_or_else(|| "The test stopped. Try again.".into()),
                                );
                            }
                            Err(_) => {
                                s.pc.controller_ui.trigger_error =
                                    Some("The test stopped. Try again.".into());
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = target_id;
    }

    pub fn controller_test_buttons(&mut self, id: &str) {
        if self.pc.controller_ui.button_testing {
            return;
        }
        self.pc.controller_ui.button_testing = true;
        self.pc.controller_ui.button_error = None;
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.button_testing = false;
            return;
        }
        let target_id = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ControllerQualityReply>(
                METHOD_CONTROLLER_QUALITY,
                &json!({ "id": target_id, "kind": "buttons", "seconds": 8 }),
                move |res| {
                    handle.update(move |s, _| {
                        s.pc.controller_ui.button_testing = false;
                        match res {
                            Ok(ans) if ans.ok && ans.buttons.is_some() => {
                                s.pc.controller_ui.button_check = ans.buttons;
                            }
                            Ok(ans) => {
                                s.pc.controller_ui.button_error = Some(
                                    ans.message
                                        .unwrap_or_else(|| "The test stopped. Try again.".into()),
                                );
                            }
                            Err(_) => {
                                s.pc.controller_ui.button_error =
                                    Some("The test stopped. Try again.".into());
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = target_id;
    }

    #[allow(dead_code)]
    pub fn controller_set_pad_settings(&mut self, id: &str, next: PadSettings) {
        self.controller_set_pad_settings_for_row(id, "light", next);
    }

    pub fn controller_set_pad_settings_for_row(
        &mut self,
        id: &str,
        row_key: &'static str,
        next: PadSettings,
    ) {
        let before = self.pc.controller_ui.pad_settings.clone();
        self.pc.controller_ui.pad_settings = next.clone();
        self.pc.controller_ui.pad_settings_busy = true;
        self.pc.controller_ui.pad_settings_error = None;
        self.pc.controller_ui.pad_settings_error_row = None;
        self.pc.controller_ui.open_choice = None;
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.pad_settings_busy = false;
            if let Some(ref mut r) = self.pc.controller_ui.read {
                r.settings = Some(next);
            }
            return;
        }
        let target_id = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ControllerSettingsReply>(
                METHOD_CONTROLLER_SETTINGS,
                &json!({ "id": target_id, "settings": next }),
                move |res| {
                    handle.update(move |s, _| {
                        s.pc.controller_ui.pad_settings_busy = false;
                        match res {
                            Ok(r) if r.ok => {
                                if let Some(saved) = r.settings {
                                    s.pc.controller_ui.pad_settings = saved.clone();
                                    if let Some(ref mut read) = s.pc.controller_ui.read {
                                        read.settings = Some(saved);
                                    }
                                }
                            }
                            Ok(r) => {
                                s.pc.controller_ui.pad_settings = before;
                                s.pc.controller_ui.pad_settings_error =
                                    Some(r.message.unwrap_or_else(|| {
                                        "The controller didn’t take it. Try again.".into()
                                    }));
                                s.pc.controller_ui.pad_settings_error_row = Some(row_key.into());
                            }
                            Err(_) => {
                                s.pc.controller_ui.pad_settings = before;
                                s.pc.controller_ui.pad_settings_error =
                                    Some("The controller didn’t take it. Try again.".into());
                                s.pc.controller_ui.pad_settings_error_row = Some(row_key.into());
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (target_id, row_key, before);
    }

    pub fn controller_set_sound(&mut self, on: bool) {
        self.pc.controller_ui.sound_busy = true;
        self.pc.controller_ui.sound_error = None;
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.sound_on = on;
            self.pc.controller_ui.sound_busy = false;
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ControllerSoundReply>(
                METHOD_CONTROLLER_SOUND,
                &json!({ "on": on }),
                move |res| {
                    handle.update(move |s, _| {
                        s.pc.controller_ui.sound_busy = false;
                        match res {
                            Ok(r) if r.ok => s.pc.controller_ui.sound_on = r.on,
                            _ => {
                                s.pc.controller_ui.sound_error =
                                    Some("Windows didn’t take it. Try again.".into());
                            }
                        }
                    });
                },
            );
        }
    }

    pub fn controller_calibrate_step_inline(&mut self, id: &str, step: &'static str) {
        self.pc.controller_ui.calibration_error = None;
        self.pc.controller_ui.calibration_busy = true;
        self.pc.controller_ui.keep_armed = false;
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.calibration_busy = false;
            return;
        }
        let target_id = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let id_after = target_id.clone();
            rpc.call::<_, ControllerCalibrateReply>(
                METHOD_CONTROLLER_CALIBRATE,
                &json!({ "id": target_id, "step": step }),
                move |res| {
                    handle.update(move |s, _| {
                        s.pc.controller_ui.calibration_busy = false;
                        match res {
                            Ok(r) if r.ok => {}
                            Ok(r) => {
                                s.pc.controller_ui.calibration_error =
                                    Some(r.message.unwrap_or_else(|| {
                                        "The controller didn’t take it. Try again.".into()
                                    }));
                            }
                            Err(_) => {
                                s.pc.controller_ui.calibration_error =
                                    Some("The controller didn’t take it. Try again.".into());
                            }
                        }
                        s.controller_read(&id_after);
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (target_id, step);
    }

    pub fn open_calibrate_dialog(&mut self) {
        self.pc.controller_ui.calibrate_dialog = CalibrationDialogState {
            open: true,
            phase: CalibrationPhase::Intro,
            ..Default::default()
        };
    }

    pub fn close_calibrate_dialog(&mut self) {
        if self.pc.controller_ui.calibrate_dialog.in_range
            && let Some(id) = self.pc.controller_ui.watching_id.clone()
        {
            self.controller_calibrate_cancel(&id);
        }
        self.pc.controller_ui.calibrate_dialog = CalibrationDialogState::default();
        if let Some(id) = self.pc.controller_ui.watching_id.clone() {
            self.controller_read(&id);
        }
    }

    fn controller_calibrate_cancel(&mut self, id: &str) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(
                METHOD_CONTROLLER_CALIBRATE,
                &json!({ "id": id, "step": "range-cancel" }),
                |_| {},
            );
        }
        #[cfg(not(windows))]
        let _ = id;
    }

    pub fn start_calibration_flow(&mut self, id: &str) {
        self.pc.controller_ui.calibrate_dialog.error = None;
        self.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Before;
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Range;
            self.pc.controller_ui.calibrate_dialog.in_range = true;
            return;
        }
        let target_id = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let rpc2 = rpc.clone();
            let rpc3 = rpc.clone();
            let id2 = target_id.clone();
            let id3 = target_id.clone();
            rpc.call::<_, ControllerTestRestReply>(
                METHOD_CONTROLLER_TEST,
                &json!({ "id": target_id, "kind": "rest", "seconds": 3 }),
                move |res| match res {
                    Ok(rest) if rest.ok => {
                        let before: Vec<StickRest> = [rest.left, rest.right]
                            .into_iter()
                            .flatten()
                            .collect();
                        let h2 = handle.clone();
                        handle.update(move |s, _| {
                            s.pc.controller_ui.calibrate_dialog.before = before;
                            s.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Center;
                        });
                        rpc2.call::<_, ControllerCalibrateReply>(
                            METHOD_CONTROLLER_CALIBRATE,
                            &json!({ "id": id2, "step": "center" }),
                            move |c_res| match c_res {
                                Ok(c) if c.ok => {
                                    let h3 = h2.clone();
                                    rpc3.call::<_, ControllerCalibrateReply>(
                                        METHOD_CONTROLLER_CALIBRATE,
                                        &json!({ "id": id3, "step": "range-begin" }),
                                        move |b_res| {
                                            h3.update(move |s, _| match b_res {
                                                Ok(b) if b.ok => {
                                                    s.pc.controller_ui.calibrate_dialog.in_range =
                                                        true;
                                                    s.pc.controller_ui
                                                        .calibrate_dialog
                                                        .swept_left
                                                        .clear();
                                                    s.pc.controller_ui
                                                        .calibrate_dialog
                                                        .swept_right
                                                        .clear();
                                                    s.pc.controller_ui.calibrate_dialog.phase =
                                                        CalibrationPhase::Range;
                                                }
                                                Ok(b) => {
                                                    s.pc.controller_ui.calibrate_dialog.error =
                                                        Some(b.message.unwrap_or_else(|| {
                                                            "The controller didn’t start. Try again.".into()
                                                        }));
                                                    s.pc.controller_ui.calibrate_dialog.phase =
                                                        CalibrationPhase::Intro;
                                                }
                                                Err(_) => {
                                                    s.pc.controller_ui.calibrate_dialog.error =
                                                        Some("The calibration stopped. Try again.".into());
                                                    s.pc.controller_ui.calibrate_dialog.phase =
                                                        CalibrationPhase::Intro;
                                                }
                                            });
                                        },
                                    );
                                }
                                Ok(c) => {
                                    h2.update(move |s, _| {
                                        s.pc.controller_ui.calibrate_dialog.error = Some(
                                            c.message.unwrap_or_else(|| {
                                                "The controller didn’t take it. Try again.".into()
                                            }),
                                        );
                                        s.pc.controller_ui.calibrate_dialog.phase =
                                            CalibrationPhase::Intro;
                                    });
                                }
                                Err(_) => {
                                    h2.update(|s, _| {
                                        s.pc.controller_ui.calibrate_dialog.error =
                                            Some("The calibration stopped. Try again.".into());
                                        s.pc.controller_ui.calibrate_dialog.phase =
                                            CalibrationPhase::Intro;
                                    });
                                }
                            },
                        );
                    }
                    Ok(rest) => {
                        handle.update(move |s, _| {
                            s.pc.controller_ui.calibrate_dialog.error = Some(
                                rest.message.unwrap_or_else(|| {
                                    "The controller stopped answering. Try again.".into()
                                }),
                            );
                            s.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Intro;
                        });
                    }
                    Err(_) => {
                        handle.update(|s, _| {
                            s.pc.controller_ui.calibrate_dialog.error =
                                Some("The calibration stopped. Try again.".into());
                            s.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Intro;
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = target_id;
    }

    pub fn finish_calibration_flow(&mut self, id: &str) {
        self.pc.controller_ui.calibrate_dialog.error = None;
        self.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Ending;
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.calibrate_dialog.in_range = false;
            self.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Done;
            return;
        }
        let target_id = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let rpc_after = rpc.clone();
            let id_after = target_id.clone();
            rpc.call::<_, ControllerCalibrateReply>(
                METHOD_CONTROLLER_CALIBRATE,
                &json!({ "id": target_id, "step": "range-end" }),
                move |res| match res {
                    Ok(end) if !end.ok => {
                        let more = end.more.unwrap_or(false);
                        let msg = end
                            .message
                            .unwrap_or_else(|| "The controller didn’t take it. Try again.".into());
                        handle.update(move |s, _| {
                            s.pc.controller_ui.calibrate_dialog.error = Some(msg);
                            s.pc.controller_ui.calibrate_dialog.phase = if more {
                                CalibrationPhase::Range
                            } else {
                                CalibrationPhase::Intro
                            };
                            if !more {
                                s.pc.controller_ui.calibrate_dialog.in_range = false;
                            }
                        });
                    }
                    Ok(_) => {
                        let h2 = handle.clone();
                        handle.update(|s, _| {
                            s.pc.controller_ui.calibrate_dialog.in_range = false;
                            s.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::After;
                        });
                        rpc_after.call::<_, ControllerTestRestReply>(
                            METHOD_CONTROLLER_TEST,
                            &json!({ "id": id_after, "kind": "rest", "seconds": 3 }),
                            move |after_res| {
                                h2.update(move |s, _| {
                                    if let Ok(rest) = after_res
                                        && rest.ok
                                    {
                                        s.pc.controller_ui.calibrate_dialog.after =
                                            [rest.left, rest.right].into_iter().flatten().collect();
                                    } else {
                                        s.pc.controller_ui.calibrate_dialog.error =
                                            Some("The calibration stopped. Try again.".into());
                                    }
                                    s.pc.controller_ui.calibrate_dialog.phase =
                                        CalibrationPhase::Done;
                                });
                            },
                        );
                    }
                    Err(_) => {
                        handle.update(|s, _| {
                            s.pc.controller_ui.calibrate_dialog.in_range = false;
                            s.pc.controller_ui.calibrate_dialog.error =
                                Some("The calibration stopped. Try again.".into());
                            s.pc.controller_ui.calibrate_dialog.phase = CalibrationPhase::Done;
                        });
                    }
                },
            );
        }
        #[cfg(not(windows))]
        let _ = target_id;
    }

    pub fn load_steam_input_state(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, SteamInputStateReply>(METHOD_STEAM_INPUT_STATE, &json!({}), move |res| {
                if let Ok(st) = res {
                    handle.update(move |s, _| s.pc.controller_ui.steam_input = Some(st));
                }
            });
        }
    }

    pub fn load_controller_game_profiles(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ControllerGameProfilesReply>(
                METHOD_CONTROLLER_GAME_PROFILES,
                &json!({}),
                move |res| {
                    if let Ok(reply) = res {
                        handle.update(move |s, _| {
                            s.pc.controller_ui.game_profiles =
                                Some(reply.profiles.unwrap_or_default());
                        });
                    }
                },
            );
        }
    }

    pub fn open_profile_editor(&mut self, existing: Option<ControllerGameProfile>) {
        let count = self
            .pc
            .controller_ui
            .game_profiles
            .as_ref()
            .map(|p| p.len())
            .unwrap_or(0);
        let (draft, is_new) = match existing {
            Some(p) => (p, false),
            None => {
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                (
                    ControllerGameProfile {
                        id: format!("gp-{ts}"),
                        name: format!("Profile {}", count + 1),
                        settings: PadOverrides::default(),
                        games: Vec::new(),
                    },
                    true,
                )
            }
        };
        let mut name_edit = TextEdit::default();
        name_edit.text = draft.name.clone();
        name_edit.sync_invariants();
        self.pc.controller_ui.profile_editor = Some(ProfileEditorState {
            draft,
            is_new,
            name_edit,
            ..Default::default()
        });
    }

    pub fn save_controller_game_profiles(&mut self, next: Vec<ControllerGameProfile>) {
        if let Some(ref mut ed) = self.pc.controller_ui.profile_editor {
            ed.busy = true;
            ed.error = None;
        }
        if self.status == HostStatus::Standalone {
            self.pc.controller_ui.game_profiles = Some(next);
            self.pc.controller_ui.profile_editor = None;
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, ControllerGameProfilesReply>(
                METHOD_CONTROLLER_GAME_PROFILES_SAVE,
                &json!({ "profiles": next }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(reply) if reply.ok && reply.profiles.is_some() => {
                            s.pc.controller_ui.game_profiles = reply.profiles;
                            s.pc.controller_ui.profile_editor = None;
                        }
                        Ok(reply) => {
                            let msg = reply
                                .message
                                .unwrap_or_else(|| "Exo couldn’t save them. Try again.".into());
                            if let Some(ref mut ed) = s.pc.controller_ui.profile_editor {
                                ed.busy = false;
                                ed.error = Some(msg);
                            } else {
                                s.pc.controller_ui.game_profiles_error = Some(msg);
                            }
                        }
                        Err(_) => {
                            let msg = "Exo couldn’t save them. Try again.".to_string();
                            if let Some(ref mut ed) = s.pc.controller_ui.profile_editor {
                                ed.busy = false;
                                ed.error = Some(msg);
                            } else {
                                s.pc.controller_ui.game_profiles_error = Some(msg);
                            }
                        }
                    });
                },
            );
        }
    }

    pub fn apply_controller_state(&mut self, ev: ControllerStateEvent) -> bool {
        if self.pc.controller_ui.watching_id.as_deref() != Some(ev.id.as_str()) {
            return false;
        }
        if self.pc.controller_ui.live.as_ref() == Some(&ev) {
            return false;
        }
        if ev.l2 > self.pc.controller_ui.trigger_most_l2 {
            self.pc.controller_ui.trigger_most_l2 = ev.l2;
        }
        if ev.r2 > self.pc.controller_ui.trigger_most_r2 {
            self.pc.controller_ui.trigger_most_r2 = ev.r2;
        }
        if self.pc.controller_ui.calibrate_dialog.open
            && self.pc.controller_ui.calibrate_dialog.phase == CalibrationPhase::Range
        {
            if let Some(bin) = sweep_bin(ev.lx, ev.ly) {
                self.pc
                    .controller_ui
                    .calibrate_dialog
                    .swept_left
                    .insert(bin);
            }
            if let Some(bin) = sweep_bin(ev.rx, ev.ry) {
                self.pc
                    .controller_ui
                    .calibrate_dialog
                    .swept_right
                    .insert(bin);
            }
        }
        self.pc.controller_ui.live = Some(ev);
        self.room == Room::Devices
    }

    pub fn apply_hid_changed(&mut self) -> bool {
        if self.room == Room::Devices {
            self.load_pc_devices();
            true
        } else {
            false
        }
    }

    pub fn apply_hid_input(&mut self, _ev: HidInputEvent) -> bool {
        false
    }

    pub fn tick_controller_watch_with_tx(&mut self, now: f64, tx: Option<&mut rune::Tx>) {
        if self.room != Room::Devices {
            if self.pc.controller_ui.watching_id.is_some() {
                self.stop_controller_watch();
            }
            return;
        }
        if let Some(id) = self.pc.controller_ui.watching_id.clone() {
            if now - self.pc.controller_ui.last_watch_renew >= 540.0 {
                self.pc.controller_ui.last_watch_renew = now;
                self.controller_watch(&id, true);
            }
            if let Some(t) = tx {
                let due = self.pc.controller_ui.last_watch_renew + 540.0;
                if due > now {
                    t.wake_at(due);
                }
            }
        }
    }
}

fn named_after(key: &'static str, words: &'static str, context: &str) -> Btn {
    Btn::quiet(key, words).aria_label(format!("{words}, {context}"))
}

fn circle_pts(cx: f32, cy: f32, r: f32, steps: usize) -> Vec<[f32; 2]> {
    (0..=steps)
        .map(|i| {
            let a = (i as f32 / steps as f32) * std::f32::consts::TAU;
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

fn stick_visualizer(x: Option<u8>, y: Option<u8>, label: &'static str) -> El {
    let cx = match x {
        Some(v) => 8.0 + (v as f32 / 255.0) * 84.0,
        None => 50.0,
    };
    let cy = match y {
        Some(v) => 8.0 + (v as f32 / 255.0) * 84.0,
        None => 50.0,
    };
    let shape = Shape::new()
        .view_box(100.0, 100.0)
        .stroke(vec![[8.0, 50.0], [92.0, 50.0]], 0.9, hairline_strong())
        .stroke(vec![[50.0, 8.0], [50.0, 92.0]], 0.9, hairline_strong())
        .fill(circle_pts(cx, cy, 5.5, 24), FG);
    let scope = el()
        .key(format!("ctl-scope-{label}"))
        .size(SCOPE_SIZE, SCOPE_SIZE)
        .radius(RADIUS_PILL)
        .fill(raised())
        .child(canvas(shape).label(label).size(SCOPE_SIZE, SCOPE_SIZE));

    row().gap(ROW_GAP).center_y().child(scope).child(
        col()
            .gap(CONTROL_GAP)
            .child(text(label).font(type_row_title()).color(FG))
            .child(
                text(format!("X {}% · Y {}%", axis_percent(x), axis_percent(y)))
                    .font(type_detail())
                    .color(fg_secondary()),
            ),
    )
}

fn sticks_panel(
    s: &AppState,
    card: &PeripheralCard,
    read: Option<&ControllerReadReply>,
    sony: bool,
    usb: bool,
    edge: bool,
) -> El {
    let ui = &s.pc.controller_ui;
    let live = ui.live.as_ref();
    let tested = read.and_then(|r| r.tested.as_ref());
    let rest_left = ui
        .stick_ran_rest
        .as_ref()
        .and_then(|(l, _)| l.as_ref())
        .or_else(|| tested.and_then(|t| t.rest_left.as_ref()));
    let rest_right = ui
        .stick_ran_rest
        .as_ref()
        .and_then(|(_, r)| r.as_ref())
        .or_else(|| tested.and_then(|t| t.rest_right.as_ref()));
    let edge_left = ui
        .stick_ran_edge
        .as_ref()
        .and_then(|(l, _)| l.as_ref())
        .or_else(|| tested.and_then(|t| t.edge_left.as_ref()));
    let edge_right = ui
        .stick_ran_edge
        .as_ref()
        .and_then(|(_, r)| r.as_ref())
        .or_else(|| tested.and_then(|t| t.edge_right.as_ref()));
    let edge_attempted = ui.stick_ran_edge.is_some()
        || tested.is_some_and(|t| t.edge_left.is_some() || t.edge_right.is_some());

    let asked = match ui.stick_step {
        StickTestStep::Rest => Some("Leave both sticks alone"),
        StickTestStep::Edge => Some("Roll both sticks slowly around their edge, a few times"),
        StickTestStep::Idle => None,
    };
    let test_detail = asked.map(str::to_string).or_else(|| {
        if ui.stick_ran_rest.is_none() {
            tested.map(|t| format!("Last run {}", format_local_date(&t.at)))
        } else {
            None
        }
    });

    let id_test = card.id.clone();
    let stick_busy = ui.stick_step != StickTestStep::Idle;
    let mut rows = vec![
        row_below(
            row()
                .w_full()
                .gap(COLUMN_GAP)
                .center_y()
                .flex_wrap()
                .child(stick_visualizer(
                    live.map(|l| l.lx),
                    live.map(|l| l.ly),
                    "Left stick",
                ))
                .child(stick_visualizer(
                    live.map(|l| l.rx),
                    live.map(|l| l.ry),
                    "Right stick",
                )),
        )
        .key("ctl-scopes"),
        divider(),
        device_row(
            "Stick test",
            test_detail,
            ui.stick_error.clone(),
            Some(
                named_after(
                    "ctl-stick-test",
                    if stick_busy {
                        "Testing…"
                    } else if edge_attempted {
                        "Test again"
                    } else {
                        "Test"
                    },
                    "sticks",
                )
                .busy(stick_busy)
                .on_press(move |s: &mut AppState| s.controller_run_stick_test(&id_test)),
            ),
        ),
    ];

    if rest_left.is_some() || rest_right.is_some() || edge_attempted {
        for (lbl, r, e) in [
            ("Left stick result", rest_left, edge_left),
            ("Right stick result", rest_right, edge_right),
        ] {
            let (desc, verdict) = stick_verdict(r, e, edge_attempted);
            let badge = verdict.map(|ok| {
                value_words(
                    if ok { "Good" } else { "Needs calibration" },
                    if ok { Tone::Good } else { Tone::Warn },
                )
            });
            rows.push(device_row(lbl, Some(desc), None, badge));
        }
    }

    if sony {
        let cal = read.and_then(|r| r.calibration.as_ref());
        let calibrated = cal.is_some_and(|c| c.calibrated);
        let detail = if !usb {
            Some("Connect with a cable to calibrate".to_string())
        } else if !calibrated {
            None
        } else if edge {
            Some(if cal.and_then(|c| c.holds) == Some(false) {
                "Not on the controller now: it goes back when it reconnects".into()
            } else {
                "Calibrated by Exo, sent back each time it connects".into()
            })
        } else if cal.is_some_and(|c| c.kept) {
            Some("Calibrated by Exo and kept by the controller".into())
        } else {
            Some("Calibrated by Exo until it’s unplugged".into())
        };

        let mut action_btns = Vec::new();
        if calibrated && cal.is_some_and(|c| c.can_undo) {
            let id_undo = card.id.clone();
            action_btns.push(
                Btn::quiet("ctl-cal-undo", "Undo")
                    .aria_label("Undo calibration")
                    .disabled(ui.calibration_busy)
                    .on_press(move |s: &mut AppState| {
                        s.controller_calibrate_step_inline(&id_undo, "undo");
                    }),
            );
        }
        if usb {
            action_btns.push(
                Btn::quiet(
                    "ctl-cal-open",
                    if calibrated {
                        "Calibrate again"
                    } else {
                        "Calibrate"
                    },
                )
                .disabled(ui.calibration_busy)
                .on_press(|s: &mut AppState| s.open_calibrate_dialog()),
            );
        }

        rows.push(device_row(
            "Calibration",
            detail,
            ui.calibration_error.clone(),
            (!action_btns.is_empty()).then(|| controls(action_btns)),
        ));

        if calibrated && !edge && cal.is_some_and(|c| !c.kept) {
            let armed = ui.keep_armed;
            let id_keep = card.id.clone();
            rows.push(device_row(
                "Keep it after unplugging",
                None,
                None,
                Some(
                    Btn::destructive(
                        "ctl-cal-keep",
                        if armed {
                            "Keep? Leave the cable in"
                        } else {
                            "Keep"
                        },
                    )
                    .disabled(ui.calibration_busy)
                    .on_press(move |s: &mut AppState| {
                        if s.pc.controller_ui.keep_armed {
                            s.controller_calibrate_step_inline(&id_keep, "keep");
                        } else {
                            s.pc.controller_ui.keep_armed = true;
                        }
                    }),
                ),
            ));
        }
    }

    detail_section("Sticks", None, rows)
}

fn triggers_panel(s: &AppState, card: &PeripheralCard, edge: bool) -> El {
    let ui = &s.pc.controller_ui;
    let l2 = ui.live.as_ref().map(|l| l.l2).unwrap_or(0);
    let r2 = ui.live.as_ref().map(|l| l.r2).unwrap_or(0);
    let swept = ui.trigger_swept.as_ref();
    let bar_w = slider_width(s);

    let make_row = |label: &'static str, val: u8, most: u8, sw: Option<&TriggerSweep>| {
        let detail = if swept.is_some() {
            match sw {
                Some(sw) => {
                    let reach = if sw.full {
                        "full travel".to_string()
                    } else {
                        format!("{:.0}% to {:.0}%, short of full travel", sw.low, sw.high)
                    };
                    format!("At least {} of 256 steps · {reach}", sw.steps)
                }
                None => "Pull it all the way to measure it".into(),
            }
        } else if most > 0 {
            format!("Pulled to {}%", trigger_share(most))
        } else {
            "Pull it to see its range".into()
        };
        device_row(
            label,
            Some(detail),
            None,
            Some(slider_with_value(
                progress_bar(bar_w, val as f32 / 255.0).label(format!("{label} travel")),
                el().w(FIELD_MIN_W).child(value_words(
                    format!("{}%", trigger_share(val)),
                    Tone::Neutral,
                )),
            )),
        )
    };

    let id_trig = card.id.clone();
    let mut rows = vec![
        make_row(
            "L2",
            l2,
            ui.trigger_most_l2,
            swept.and_then(|(l, _)| l.as_ref()),
        ),
        make_row(
            "R2",
            r2,
            ui.trigger_most_r2,
            swept.and_then(|(_, r)| r.as_ref()),
        ),
        device_row(
            "Trigger test",
            ui.trigger_testing
                .then(|| "Pull both triggers slowly all the way, a few times".to_string()),
            ui.trigger_error.clone(),
            Some(
                named_after(
                    "ctl-trigger-test",
                    if ui.trigger_testing {
                        "Testing…"
                    } else if swept.is_some() {
                        "Test again"
                    } else {
                        "Test"
                    },
                    "triggers",
                )
                .busy(ui.trigger_testing)
                .on_press(move |s: &mut AppState| s.controller_test_triggers(&id_trig)),
            ),
        ),
    ];

    if edge
        && let Some(live) = ui.live.as_ref()
        && let (Some(sl), Some(sr)) = (live.stop_l, live.stop_r)
    {
        rows.push(device_row(
            "Stop sliders",
            None,
            None,
            Some(value_words(
                format!("L2 {} · R2 {} of 3", sl + 1, sr + 1),
                Tone::Neutral,
            )),
        ));
    }

    detail_section("Triggers", None, rows)
}

fn buttons_panel(s: &AppState, card: &PeripheralCard) -> El {
    let ui = &s.pc.controller_ui;
    let id_btn = card.id.clone();
    let mut rows = vec![device_row(
        "Button test",
        ui.button_testing
            .then(|| "Press every button a few times, firmly".to_string()),
        ui.button_error.clone(),
        Some(
            named_after(
                "ctl-btn-test",
                if ui.button_testing {
                    "Testing…"
                } else if ui.button_check.is_some() {
                    "Test again"
                } else {
                    "Test"
                },
                "buttons",
            )
            .busy(ui.button_testing)
            .on_press(move |s: &mut AppState| s.controller_test_buttons(&id_btn)),
        ),
    )];

    if let Some(ref check) = ui.button_check {
        let presses: i32 = check.buttons.iter().map(|b| b.presses).sum();
        if presses == 0 {
            rows.push(device_row(
                "No presses read",
                Some("Press its buttons during the test".into()),
                None,
                None,
            ));
        } else {
            let bouncing: Vec<_> = check.buttons.iter().filter(|b| b.bounces > 0).collect();
            let press_word = if presses == 1 { "press" } else { "presses" };
            let btn_word = if check.buttons.len() == 1 {
                "button"
            } else {
                "buttons"
            };
            let b_word = if bouncing.len() == 1 {
                "button"
            } else {
                "buttons"
            };
            rows.push(device_row(
                if bouncing.is_empty() {
                    "No chatter seen"
                } else {
                    "Chatter"
                },
                Some(format!(
                    "{presses} {press_word} on {} {btn_word} · Faster than {:.1} ms can’t be seen",
                    check.buttons.len(),
                    check.report_ms
                )),
                None,
                Some(value_words(
                    if bouncing.is_empty() {
                        "Clean".to_string()
                    } else {
                        format!("{} {b_word}", bouncing.len())
                    },
                    if bouncing.is_empty() {
                        Tone::Good
                    } else {
                        Tone::Bad
                    },
                )),
            ));
            for b in bouncing {
                let t_word = if b.bounces == 1 { "time" } else { "times" };
                let bp_word = if b.presses == 1 { "press" } else { "presses" };
                let shortest = b
                    .shortest
                    .map(|ms| format!("{ms:.1} ms"))
                    .unwrap_or_else(|| "–".into());
                rows.push(device_row(
                    b.name.clone(),
                    Some(format!(
                        "Bounced {} {t_word} in {} {bp_word}, as quick as {shortest}",
                        b.bounces, b.presses
                    )),
                    None,
                    None,
                ));
            }
        }
    }

    detail_section("Buttons", None, rows)
}

fn held_state(held: bool) -> El {
    if held {
        value_words("Pressed", Tone::Good)
    } else {
        value_words("Not pressed", Tone::Neutral)
    }
}

fn edge_markers(extras: u32) -> Vec<Marker> {
    EDGE_MARKERS
        .iter()
        .map(|&(number, bit, x, y)| Marker {
            number,
            x,
            y,
            held: extras & bit != 0,
        })
        .collect()
}

fn edge_panels(s: &AppState, read: Option<&ControllerReadReply>, marked: bool) -> Vec<El> {
    let extras =
        s.pc.controller_ui
            .live
            .as_ref()
            .map(|l| l.extras)
            .unwrap_or(0);
    let active_profile = s.pc.controller_ui.live.as_ref().and_then(|l| l.profile);
    let mut keys: Vec<(Option<usize>, u32, &str)> = PAD_KEYS
        .iter()
        .map(|&(bit, label)| {
            let number = EDGE_MARKERS
                .iter()
                .find(|m| m.1 == bit)
                .map(|m| m.0)
                .filter(|_| marked);
            (number, bit, label)
        })
        .collect();
    keys.sort_by_key(|(number, ..)| number.unwrap_or(usize::MAX));
    let key_rows = keys
        .into_iter()
        .map(|(number, bit, label)| {
            let mut item = ListRow::new(label)
                .key(format!("ctl-key-{bit}"))
                .compact()
                .control(held_state(extras & bit != 0));
            if marked {
                item = item.icon(match number {
                    Some(n) => number_badge(n),
                    None => el().size(NUMBER_BADGE, NUMBER_BADGE),
                });
            }
            item.build()
        })
        .collect();

    let mut out = vec![detail_section(
        "Back and Fn buttons",
        marked.then(|| "Numbers match the picture".to_string()),
        key_rows,
    )];
    if let Some(slots) = read.and_then(|r| r.slots.as_ref()) {
        let slot_rows = slots
            .iter()
            .map(|slot| {
                let label = if slot.empty {
                    format!("Slot {} empty", slot.number)
                } else {
                    slot.name
                        .clone()
                        .unwrap_or_else(|| format!("Slot {}", slot.number))
                };
                let on = active_profile == Some(slot.number);
                ListRow::new(label)
                    .key(format!("ctl-slot-{}", slot.number))
                    .compact()
                    .highlight(on)
                    .control(value_words(
                        if on {
                            "Active".to_string()
                        } else {
                            format!("Slot {}", slot.number)
                        },
                        if on { Tone::Good } else { Tone::Neutral },
                    ))
                    .build()
            })
            .collect();
        out.push(detail_section(
            "Profiles on the controller",
            None,
            slot_rows,
        ));
    }
    out
}

fn polling_panel(s: &AppState, card: &PeripheralCard) -> El {
    let ui = &s.pc.controller_ui;
    let id_m = card.id.clone();
    let mut ctl_items = Vec::new();
    if let Some(ref p) = ui.polling {
        let prefix = if p.changes { "At least " } else { "" };
        ctl_items.push(value_words(format!("{prefix}{:.0} Hz", p.rate), Tone::Good));
    }
    ctl_items.push(
        named_after(
            "ctl-measure",
            if ui.polling_busy {
                "Measuring…"
            } else if ui.polling.is_some() {
                "Measure again"
            } else {
                "Measure"
            },
            "controller polling",
        )
        .busy(ui.polling_busy)
        .on_press(move |s: &mut AppState| s.controller_measure(&id_m)),
    );

    let mut rows = vec![device_row(
        "Polling rate",
        ui.polling
            .as_ref()
            .filter(|p| p.changes)
            .map(|_| "Keep a stick moving while it measures".into()),
        ui.polling_error.clone(),
        Some(controls(ctl_items)),
    )];

    if let Some(ref p) = ui.polling {
        if !p.changes {
            rows.push(device_row(
                "Slowest 1%",
                None,
                None,
                Some(value_words(format!("{:.1} ms", p.p99), Tone::Neutral)),
            ));
        }
        if let Some(rep) = p.repeats {
            rows.push(device_row(
                "Repeats",
                None,
                None,
                Some(value_words(
                    format!("{rep:.0}%"),
                    if rep < 5.0 { Tone::Good } else { Tone::Warn },
                )),
            ));
        }
    }

    detail_section("Polling", None, rows)
}

struct PadChoiceSpec<'a> {
    card_id: &'a str,
    row_key: &'static str,
    label: &'static str,
    current_val: &'a str,
    choices: &'a [(&'static str, &'static str)],
}

fn pad_settings_error_for(ui: &ControllerLabState, row_key: &str) -> Option<String> {
    let err = ui.pad_settings_error.as_ref()?;
    match ui.pad_settings_error_row.as_deref() {
        Some(target) if target == row_key => Some(err.clone()),
        None if row_key == "light" => Some(err.clone()),
        _ => None,
    }
}

fn owned_choices(choices: &[(&str, &str)]) -> Vec<(String, String)> {
    choices
        .iter()
        .map(|(value, label)| ((*value).to_string(), (*label).to_string()))
        .collect()
}

fn pad_strength_row(
    s: &AppState,
    spec: PadChoiceSpec<'_>,
    on_pick: impl Fn(&mut PadSettings, &str) + 'static,
) -> El {
    let row_key = spec.row_key;
    let card_id = spec.card_id.to_string();
    device_row(
        spec.label,
        None,
        pad_settings_error_for(&s.pc.controller_ui, row_key),
        Some(segmented(
            &format!("ctl-ch-{row_key}"),
            spec.label,
            spec.current_val,
            owned_choices(spec.choices),
            s.pc.controller_ui.pad_settings_busy,
            move |s, value| {
                let mut next = s.pc.controller_ui.pad_settings.clone();
                on_pick(&mut next, value);
                s.controller_set_pad_settings_for_row(&card_id, row_key, next);
            },
        )),
    )
}

struct ChoiceMenu {
    trigger_key: String,
    id: String,
    selected: String,
    choices: Vec<(String, String)>,
}

fn choice_menu(
    menu: ChoiceMenu,
    on_select: impl Fn(&mut AppState, &str) + 'static,
    on_dismiss: impl Fn(&mut AppState) + 'static,
) -> Vec<El> {
    select_menu_layers(SelectMenuSpec {
        id: menu.id,
        trigger_key: menu.trigger_key,
        selected: menu.selected,
        options: menu
            .choices
            .into_iter()
            .map(|(value, label)| SelectOption::new(value, label))
            .collect(),
        width: SELECT_MENU_W,
        align: Align::End,
        gamepad_focus: false,
        on_select: Rc::new(move |s: &mut AppState, value: &str, _| on_select(s, value)),
        on_dismiss: Rc::new(move |s: &mut AppState, _| on_dismiss(s)),
    })
}

fn pad_select_row(
    s: &AppState,
    spec: PadChoiceSpec<'_>,
    on_pick: impl Fn(&mut PadSettings, &str) + 'static,
    layers: &mut Vec<El>,
) -> El {
    let row_key = spec.row_key;
    let busy = s.pc.controller_ui.pad_settings_busy;
    let open = s.pc.controller_ui.open_choice.as_deref() == Some(row_key);
    let trigger_key = format!("ctl-ch-{row_key}");
    let trigger = select_trigger(
        SelectTrigger::new(
            trigger_key.clone(),
            spec.label,
            choice_label(spec.choices, spec.current_val),
        )
        .open(open)
        .disabled(busy),
        move |s: &mut AppState, _| {
            s.pc.controller_ui.open_choice = (!open).then(|| row_key.to_string());
        },
    );
    if open && !busy {
        let card_id = spec.card_id.to_string();
        layers.extend(choice_menu(
            ChoiceMenu {
                trigger_key,
                id: format!("ctl-opt-{row_key}"),
                selected: spec.current_val.to_string(),
                choices: owned_choices(spec.choices),
            },
            move |s, value| {
                let mut next = s.pc.controller_ui.pad_settings.clone();
                on_pick(&mut next, value);
                s.controller_set_pad_settings_for_row(&card_id, row_key, next);
            },
            |s| s.pc.controller_ui.open_choice = None,
        ));
    }
    device_row(
        spec.label,
        None,
        pad_settings_error_for(&s.pc.controller_ui, row_key),
        Some(trigger),
    )
}

fn lights_and_sound_panel(
    s: &AppState,
    card: &PeripheralCard,
    sony: bool,
    usb: bool,
    layers: &mut Vec<El>,
) -> El {
    let ui = &s.pc.controller_ui;
    let cur = &ui.pad_settings;
    let busy = ui.pad_settings_busy;
    let mut rows = Vec::new();

    if sony {
        if !usb {
            rows.push(device_row(
                "Connect with a cable to change these",
                None,
                None,
                None,
            ));
        } else {
            let light_val = cur.light.as_deref().unwrap_or("games");
            let light_choices = pad_light_choices();
            rows.push(pad_select_row(
                s,
                PadChoiceSpec {
                    card_id: &card.id,
                    row_key: "light",
                    label: "Light bar",
                    current_val: light_val,
                    choices: &light_choices,
                },
                |st, v| st.light = if v == "games" { None } else { Some(v.into()) },
                layers,
            ));

            let id_pl = card.id.clone();
            let pl = cur.player_light;
            rows.push(device_row(
                "Player light",
                None,
                pad_settings_error_for(ui, "player-light"),
                Some(device_switch_press(
                    "ctl-player-light",
                    "Player light",
                    pl,
                    busy,
                    move |s: &mut AppState| {
                        let mut next = s.pc.controller_ui.pad_settings.clone();
                        next.player_light = !pl;
                        s.controller_set_pad_settings_for_row(&id_pl, "player-light", next);
                    },
                )),
            ));

            let id_mic = card.id.clone();
            let mic_on = !cur.mic_off;
            rows.push(device_row(
                "Microphone",
                None,
                pad_settings_error_for(ui, "mic"),
                Some(device_switch_press(
                    "ctl-mic",
                    "Microphone",
                    mic_on,
                    busy,
                    move |s: &mut AppState| {
                        let mut next = s.pc.controller_ui.pad_settings.clone();
                        next.mic_off = mic_on;
                        s.controller_set_pad_settings_for_row(&id_mic, "mic", next);
                    },
                )),
            ));

            let id_spk = card.id.clone();
            let spk_on = !cur.speaker_off;
            rows.push(device_row(
                "Speaker",
                None,
                pad_settings_error_for(ui, "speaker"),
                Some(device_switch_press(
                    "ctl-speaker",
                    "Speaker",
                    spk_on,
                    busy,
                    move |s: &mut AppState| {
                        let mut next = s.pc.controller_ui.pad_settings.clone();
                        next.speaker_off = spk_on;
                        s.controller_set_pad_settings_for_row(&id_spk, "speaker", next);
                    },
                )),
            ));

            rows.push(pad_strength_row(
                s,
                PadChoiceSpec {
                    card_id: &card.id,
                    row_key: "vibration",
                    label: "Vibration",
                    current_val: &cur.vibration,
                    choices: STRENGTH_CHOICES,
                },
                |st, v| st.vibration = v.into(),
            ));

            rows.push(pad_strength_row(
                s,
                PadChoiceSpec {
                    card_id: &card.id,
                    row_key: "trigger-effects",
                    label: "Trigger effects",
                    current_val: &cur.trigger_effects,
                    choices: TRIGGER_STRENGTH_CHOICES,
                },
                |st, v| st.trigger_effects = v.into(),
            ));
        }
    }

    let sound_on = ui.sound_on;
    rows.push(device_row(
        "Sound in Windows",
        None,
        ui.sound_error.clone(),
        Some(device_switch_press(
            "ctl-sound",
            "Sound in Windows",
            sound_on,
            ui.sound_busy,
            move |s: &mut AppState| s.controller_set_sound(!sound_on),
        )),
    ));

    detail_section("Lights and sound", None, rows)
}

fn game_profiles_panel(s: &AppState) -> El {
    let ui = &s.pc.controller_ui;
    let Some(profiles) = ui.game_profiles.as_ref() else {
        return detail_section(
            "Game profiles",
            None,
            vec![
                ListRow::new("Reading game profiles…")
                    .control(spinner("ctl-gp-reading", SPINNER_ROW, FG))
                    .build(),
            ],
        );
    };

    let mut rows = Vec::new();
    for profile in profiles {
        let linked = if profile.games.is_empty() {
            "No games linked".to_string()
        } else {
            let names: Vec<String> = profile
                .games
                .iter()
                .map(|gid| {
                    s.games
                        .iter()
                        .find(|g| g.id == *gid)
                        .map(|g| g.title.clone())
                        .unwrap_or_else(|| "A removed game".into())
                })
                .collect();
            if names.len() <= 2 {
                names.join(" and ")
            } else {
                format!("{}, {} and {} more", names[0], names[1], names.len() - 2)
            }
        };
        let p_clone = profile.clone();
        rows.push(device_row(
            profile.name.clone(),
            Some(linked),
            None,
            Some(
                Btn::quiet(format!("ctl-gp-edit-{}", profile.id), "Edit")
                    .aria_label(format!("Edit {}", profile.name))
                    .on_press(move |s: &mut AppState| s.open_profile_editor(Some(p_clone.clone()))),
            ),
        ));
    }

    rows.push(device_row(
        if profiles.is_empty() {
            "A game’s own light, sound and vibration"
        } else {
            "Another game profile"
        },
        None,
        ui.game_profiles_error.clone(),
        Some(
            Btn::quiet("ctl-gp-new", "New")
                .aria_label("New game profile")
                .on_press(|s: &mut AppState| s.open_profile_editor(None)),
        ),
    ));

    detail_section("Game profiles", None, rows)
}

fn memory_panel(read: &ControllerReadReply, usb: bool) -> El {
    if !read.remembered.unwrap_or(false) {
        return detail_section(
            "What Exo remembers",
            None,
            vec![device_row(
                if usb {
                    "Reading which controller this is…"
                } else {
                    "Connect with a cable"
                },
                None,
                None,
                None,
            )],
        );
    }
    let has_saved = read.settings.as_ref().is_some_and(pad_settings_changed);
    let cal = read.calibration.as_ref();
    let (cal_text, cal_tone) = if !cal.is_some_and(|c| c.calibrated) {
        ("Not calibrated", Tone::Neutral)
    } else if cal.and_then(|c| c.holds) == Some(true) {
        ("On the controller", Tone::Good)
    } else if cal.and_then(|c| c.holds) == Some(false) {
        ("Goes back when it reconnects", Tone::Neutral)
    } else {
        ("Saved", Tone::Good)
    };
    let mut rows = vec![
        device_row(
            "Light, sound and vibration",
            None,
            None,
            Some(value_words(
                if has_saved {
                    "Saved"
                } else {
                    "The controller’s own"
                },
                if has_saved { Tone::Good } else { Tone::Neutral },
            )),
        ),
        device_row(
            "Calibration saved",
            None,
            None,
            Some(value_words(cal_text, cal_tone)),
        ),
    ];
    if let Some(put_back) = cal.and_then(|c| c.put_back.as_ref()) {
        rows.push(device_row(
            "Last put back",
            None,
            None,
            Some(value_words(format_local_datetime(put_back), Tone::Neutral)),
        ));
    }
    detail_section("What Exo remembers", None, rows)
}

fn port_panel(port: &exo_rpc::PeripheralPort) -> El {
    let good_port = port.r#where.as_deref() == Some("cpu") && port.hubs == 0;
    let mut rows = vec![device_row(
        "Port",
        None,
        None,
        Some(value_words(
            port_words(port),
            if good_port { Tone::Good } else { Tone::Neutral },
        )),
    )];
    if let Some(ref intr) = port.interrupts {
        rows.push(device_row(
            "Interrupts",
            None,
            None,
            Some(value_words(
                if intr == "msi" { "MSI" } else { "Shared line" },
                if intr == "msi" {
                    Tone::Good
                } else {
                    Tone::Neutral
                },
            )),
        ));
    }
    if port.better.as_deref() == Some("free") {
        rows.push(device_row(
            "Use a free port on the processor’s own USB",
            None,
            None,
            None,
        ));
    } else if port.better.as_deref() == Some("hub") {
        rows.push(device_row(
            "Plug it straight into the PC, not into a hub",
            None,
            None,
            None,
        ));
    }
    detail_section("USB port", None, rows)
}

fn steam_input_translated_detail(translated: i32) -> Option<String> {
    if translated <= 0 {
        None
    } else if translated == 1 {
        Some("1 keeps Steam Input".to_string())
    } else {
        Some(format!("{translated} keep Steam Input"))
    }
}

fn layers_panel(s: &AppState, layers: &exo_rpc::ControllerLayers) -> El {
    let mut rows = Vec::new();
    if let Some(ref si) = s.pc.controller_ui.steam_input
        && si.steam
    {
        let g_word = if si.native == 1 { "game" } else { "games" };
        rows.push(device_row(
            "Games read it themselves",
            steam_input_translated_detail(si.translated),
            None,
            Some(value_words(format!("{} {g_word}", si.native), Tone::Good)),
        ));
    }
    for tool in &layers.tools {
        rows.push(device_row(
            tool.name.clone(),
            None,
            None,
            Some(value_words(
                if tool.running {
                    "Running"
                } else {
                    "Not running"
                },
                if tool.running { Tone::Warn } else { Tone::Good },
            )),
        ));
    }
    if layers.polling_driver {
        rows.push(device_row(
            "Polling driver",
            None,
            None,
            Some(value_words(
                if layers.memory_integrity == Some(true) {
                    "Blocked by Memory Integrity"
                } else {
                    "Installed"
                },
                Tone::Neutral,
            )),
        ));
    }
    if rows.is_empty() && layers.steam_play_station.is_none() {
        rows.push(device_row("Nothing in the way", None, None, None));
    }
    detail_section("Between it and your games", None, rows)
}

fn calibrate_dialog_overlay(s: &AppState, card: &PeripheralCard, edge: bool) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let dlg = &s.pc.controller_ui.calibrate_dialog;
    if !dlg.open {
        return None;
    }
    let title = match dlg.phase {
        CalibrationPhase::Intro => "Calibrate the sticks",
        CalibrationPhase::Before | CalibrationPhase::Center | CalibrationPhase::After => {
            "Leave both sticks alone"
        }
        CalibrationPhase::Range | CalibrationPhase::Ending => "Roll both sticks",
        CalibrationPhase::Done => "Calibrated",
    };

    let words = |copy: &'static str| {
        text(copy)
            .font(type_body())
            .color(fg_secondary())
            .w_full()
            .wrap()
    };
    let mut content = col().w_full().gap(INSET_GAP);
    match dlg.phase {
        CalibrationPhase::Intro => {
            let copy = if edge {
                "First the centers, with the sticks left alone: your Edge takes its own, then Exo measures them and corrects what’s left. Then roll both sticks firmly around their edge: Exo measures how far each one goes in every direction and sets each so a normal push gives full output, the same all the way around. An Edge’s sticks lock their own memory, so it lasts until you unplug it; Exo keeps it and gives it back each time it connects."
            } else {
                "First the centers, with the sticks left alone: your DualSense takes its own, then Exo measures them and corrects what’s left. Then its range, while you roll both sticks around their edge. It lasts until you unplug it, unless you keep it."
            };
            content = content.child(words(copy));
        }
        CalibrationPhase::Before | CalibrationPhase::Center | CalibrationPhase::After => {
            content = content.child(words("Put the controller down and don’t touch the sticks."));
        }
        CalibrationPhase::Range | CalibrationPhase::Ending => {
            let lp = sweep_percent(&dlg.swept_left);
            let rp = sweep_percent(&dlg.swept_right);
            let side = |label: &str, pct: i32| {
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(CONTROL_GAP)
                    .child(
                        text(format!("{label} · {pct}%"))
                            .font(type_detail())
                            .color(FG),
                    )
                    .child(progress_bar_fill(pct as f32 / 100.0))
            };
            content = content
                .child(words(
                    "Slowly, all the way around, both directions, a few times. Then press Done.",
                ))
                .child(
                    row()
                        .w_full()
                        .gap(INSET_X)
                        .child(side("Left stick", lp))
                        .child(side("Right stick", rp)),
                );
        }
        CalibrationPhase::Done => {
            let done_rows: Vec<El> = dlg
                .after
                .iter()
                .enumerate()
                .map(|(idx, stick)| {
                    let lbl = if idx == 0 {
                        "Left stick center"
                    } else {
                        "Right stick center"
                    };
                    device_row(
                        lbl,
                        None,
                        None,
                        Some(value_words(
                            format!(
                                "{} → {}",
                                stick_offset_summary(dlg.before.get(idx)),
                                stick_offset_summary(Some(stick))
                            ),
                            Tone::Good,
                        )),
                    )
                })
                .collect();
            if !done_rows.is_empty() {
                content = content.child(col().w_full().children(done_rows));
            }
        }
    }

    if let Some(ref err) = dlg.error {
        content = content.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let id_act = card.id.clone();
    let actions = match dlg.phase {
        CalibrationPhase::Intro => vec![
            Btn::quiet("cal-cancel", "Cancel")
                .ground(Ground::Raised)
                .on_press(|s: &mut AppState| s.close_calibrate_dialog()),
            Btn::primary("cal-start", "Start calibration")
                .on_press(move |s: &mut AppState| s.start_calibration_flow(&id_act)),
        ],
        CalibrationPhase::Range => vec![
            Btn::quiet("cal-cancel", "Cancel")
                .ground(Ground::Raised)
                .on_press(|s: &mut AppState| s.close_calibrate_dialog()),
            Btn::primary("cal-finish", "Finish")
                .on_press(move |s: &mut AppState| s.finish_calibration_flow(&id_act)),
        ],
        CalibrationPhase::Done => vec![
            Btn::primary("cal-close", "Close calibration")
                .on_press(|s: &mut AppState| s.close_calibrate_dialog()),
        ],
        _ => vec![
            Btn::quiet("cal-working", "Calibrating…")
                .ground(Ground::Raised)
                .busy(true)
                .build(),
        ],
    };

    let can_dismiss = matches!(
        dlg.phase,
        CalibrationPhase::Intro | CalibrationPhase::Range | CalibrationPhase::Done
    );

    let mut host = modal_host("ctl-calibrate-modal", move |s: &mut AppState| {
        if can_dismiss {
            s.close_calibrate_dialog();
        }
    })
    .material(Material::Raised)
    .width(scaled(DIALOG_CALIBRATE_W))
    .click_outside(can_dismiss)
    .return_focus("ctl-cal-open")
    .child(content)
    .footer(dialog_footer(actions));

    host = if can_dismiss {
        host.title(title)
    } else {
        host.label(title).header(
            row()
                .w_full()
                .px(INSET_X)
                .pt(INSET_Y)
                .center_y()
                .child(text(title).font(type_dialog_title()).color(FG)),
        )
    };

    Some(host.build())
}

struct ProfileChoice {
    row_key: &'static str,
    label: &'static str,
    current: String,
    choices: Vec<(String, String)>,
}

fn profile_choice_row(
    ed: &ProfileEditorState,
    choice: ProfileChoice,
    on_pick: impl Fn(&mut PadOverrides, &str) + 'static,
    layers: &mut Vec<El>,
) -> El {
    let ProfileChoice {
        row_key,
        label,
        current,
        choices,
    } = choice;
    let open = ed.open_choice.as_deref() == Some(row_key);
    let trigger_key = format!("gp-ch-{row_key}");
    let shown = choices
        .iter()
        .find(|(v, _)| *v == current)
        .map_or_else(|| current.clone(), |(_, l)| l.clone());
    let trigger = select_trigger(
        SelectTrigger::new(trigger_key.clone(), label, shown)
            .open(open)
            .disabled(ed.busy)
            .ground(Ground::Raised),
        move |s: &mut AppState, _| {
            if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                e.open_choice = (!open).then(|| row_key.to_string());
            }
        },
    );
    if open && !ed.busy {
        layers.extend(choice_menu(
            ChoiceMenu {
                trigger_key,
                id: format!("gp-opt-{row_key}"),
                selected: current,
                choices,
            },
            move |s, value| {
                if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                    on_pick(&mut e.draft.settings, value);
                }
            },
            |s| {
                if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                    e.open_choice = None;
                }
            },
        ));
    }
    device_row(label, None, None, Some(trigger))
}

fn profile_editor_overlay(s: &AppState) -> Vec<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let Some(ed) = s.pc.controller_ui.profile_editor.as_ref() else {
        return Vec::new();
    };
    let profiles = s.pc.controller_ui.game_profiles.as_deref().unwrap_or(&[]);

    if ed.game_picker_open {
        let q = ed.game_query.text.trim().to_lowercase();
        let mut installed: Vec<_> = s
            .games
            .iter()
            .filter(|g| g.installed && (q.is_empty() || g.title.to_lowercase().contains(&q)))
            .collect();
        installed.sort_by_key(|a| a.title.to_lowercase());

        let mut game_rows = Vec::new();
        for game in installed {
            let on = ed.draft.games.contains(&game.id);
            let elsewhere = if on {
                None
            } else {
                profiles
                    .iter()
                    .find(|p| p.id != ed.draft.id && p.games.contains(&game.id))
                    .map(|p| format!("On {}", p.name))
            };
            let gid = game.id.clone();
            game_rows.push(device_row(
                game.title.clone(),
                elsewhere,
                None,
                Some(device_switch_press(
                    format!("gp-game-{}", game.id),
                    game.title.clone(),
                    on,
                    false,
                    move |s: &mut AppState| {
                        if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                            if let Some(pos) = e.draft.games.iter().position(|x| x == &gid) {
                                e.draft.games.remove(pos);
                            } else {
                                e.draft.games.push(gid.clone());
                            }
                        }
                    },
                )),
            ));
        }

        let picker_title = format!(
            "Games for {}",
            if ed.draft.name.trim().is_empty() {
                "this profile"
            } else {
                &ed.draft.name
            }
        );
        let search = search_field("gp-game-search", &ed.game_query, "Find a game")
            .placeholder("Find a game")
            .ground(Ground::Raised)
            .on_edit(
                |s: &mut AppState| match s.pc.controller_ui.profile_editor.as_mut() {
                    Some(ed) => &mut ed.game_query,
                    None => &mut s.ui_discard_edit,
                },
            );
        let header = col()
            .w_full()
            .child(
                row()
                    .w_full()
                    .px(INSET_X)
                    .pt(INSET_Y)
                    .pb(INSET_GAP)
                    .gap(INSET_GAP)
                    .center_y()
                    .justify_between()
                    .child(
                        text(picker_title.clone())
                            .font(type_dialog_title())
                            .color(FG)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(
                        IconBtn::plain(
                            "gp-game-picker-modal-close",
                            "Close game picker",
                            icon_close(16.0, fg_secondary()),
                        )
                        .ground(Ground::Raised)
                        .compact()
                        .on_press(|s: &mut AppState| {
                            if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                                e.game_picker_open = false;
                            }
                        }),
                    ),
            )
            .child(col().w_full().px(INSET_X).pb(INSET_Y).child(search))
            .child(divider());

        let body_el = if game_rows.is_empty() {
            col().w_full().child(device_row(
                "No matching games",
                Some("Try a different search or install a game first.".into()),
                None,
                None,
            ))
        } else {
            col()
                .key("gp-game-pick-scroll")
                .w_full()
                .children(game_rows)
        };

        let footer = dialog_footer(vec![Btn::primary("gp-picker-done", "Done").on_press(
            |s: &mut AppState| {
                if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                    e.game_picker_open = false;
                }
            },
        )]);

        return vec![
            modal_host("gp-game-picker-modal", |s: &mut AppState| {
                if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                    e.game_picker_open = false;
                }
            })
            .label(picker_title)
            .material(Material::Raised)
            .width(scaled(DIALOG_EDITOR_W))
            .return_focus("gp-choose-games")
            .header(header)
            .child(body_el)
            .footer(footer)
            .build(),
        ];
    }

    let ov = &ed.draft.settings;
    let onoff_str = |v: Option<bool>, inv: bool| match v {
        None => "same",
        Some(b) => {
            if b != inv {
                "on"
            } else {
                "off"
            }
        }
    };
    let profile_lights = profile_light_choices();
    let mut menus = Vec::new();
    let mut rows = vec![device_row(
        "Games",
        Some(format!("{} linked", ed.draft.games.len())),
        None,
        Some(
            Btn::quiet("gp-choose-games", "Choose")
                .ground(Ground::Raised)
                .aria_label("Choose games for profile")
                .disabled(ed.busy)
                .on_press(|s: &mut AppState| {
                    if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                        e.game_picker_open = true;
                    }
                }),
        ),
    )];
    rows.push(profile_choice_row(
        ed,
        ProfileChoice {
            row_key: "light",
            label: "Light bar",
            current: ov.light.clone().unwrap_or_else(|| "same".into()),
            choices: owned_choices(&profile_lights),
        },
        |o, v| o.light = (v != "same").then(|| v.into()),
        &mut menus,
    ));
    rows.push(profile_choice_row(
        ed,
        ProfileChoice {
            row_key: "playerLight",
            label: "Player light",
            current: onoff_str(ov.player_light, false).into(),
            choices: owned_choices(PROFILE_ONOFF_CHOICES),
        },
        |o, v| o.player_light = (v != "same").then(|| v == "on"),
        &mut menus,
    ));
    rows.push(profile_choice_row(
        ed,
        ProfileChoice {
            row_key: "micOff",
            label: "Microphone",
            current: onoff_str(ov.mic_off, true).into(),
            choices: owned_choices(PROFILE_ONOFF_CHOICES),
        },
        |o, v| o.mic_off = (v != "same").then(|| v != "on"),
        &mut menus,
    ));
    rows.push(profile_choice_row(
        ed,
        ProfileChoice {
            row_key: "speakerOff",
            label: "Speaker",
            current: onoff_str(ov.speaker_off, true).into(),
            choices: owned_choices(PROFILE_ONOFF_CHOICES),
        },
        |o, v| o.speaker_off = (v != "same").then(|| v != "on"),
        &mut menus,
    ));
    rows.push(profile_choice_row(
        ed,
        ProfileChoice {
            row_key: "vibration",
            label: "Vibration",
            current: ov.vibration.clone().unwrap_or_else(|| "same".into()),
            choices: owned_choices(PROFILE_STRENGTH_CHOICES),
        },
        |o, v| o.vibration = (v != "same").then(|| v.into()),
        &mut menus,
    ));
    rows.push(profile_choice_row(
        ed,
        ProfileChoice {
            row_key: "triggerEffects",
            label: "Trigger effects",
            current: ov.trigger_effects.clone().unwrap_or_else(|| "same".into()),
            choices: owned_choices(PROFILE_TRIGGER_CHOICES),
        },
        |o, v| o.trigger_effects = (v != "same").then(|| v.into()),
        &mut menus,
    ));

    let name_empty = ed.name_edit.text.trim().is_empty();
    let mut foot_btns = Vec::new();
    if !ed.is_new {
        let del_id = ed.draft.id.clone();
        foot_btns.push(
            Btn::destructive("gp-delete", "Delete")
                .ground(Ground::Raised)
                .disabled(ed.busy)
                .on_press(move |s: &mut AppState| {
                    let next: Vec<_> =
                        s.pc.controller_ui
                            .game_profiles
                            .clone()
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|p| p.id != del_id)
                            .collect();
                    s.save_controller_game_profiles(next);
                }),
        );
    }
    foot_btns.push(
        Btn::quiet("gp-cancel", "Cancel")
            .ground(Ground::Raised)
            .disabled(ed.busy)
            .on_press(|s: &mut AppState| {
                s.pc.controller_ui.profile_editor = None;
            }),
    );
    foot_btns.push(
        Btn::primary("gp-save", "Save")
            .disabled(name_empty)
            .busy(ed.busy)
            .on_press(|s: &mut AppState| {
                if let Some(ref ed) = s.pc.controller_ui.profile_editor {
                    let mut draft = ed.draft.clone();
                    draft.name = ed.name_edit.text.trim().chars().take(40).collect();
                    let current = s.pc.controller_ui.game_profiles.clone().unwrap_or_default();
                    let next = save_profile_list(&current, draft);
                    s.save_controller_game_profiles(next);
                }
            }),
    );

    let editor_title = if ed.is_new {
        "New game profile".to_string()
    } else {
        ed.draft.name.clone()
    };
    let name_input = text_field_on(
        text_input(&ed.name_edit, type_body())
            .key("gp-name-input")
            .label("Profile name")
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .color(FG)
            .placeholder("Profile name", fg_secondary())
            .on_edit(edit_access(|s: &mut AppState| {
                match s.pc.controller_ui.profile_editor.as_mut() {
                    Some(ed) => &mut ed.name_edit,
                    None => &mut s.ui_discard_edit,
                }
            }))
            .on_input_change(|s: &mut AppState, _| {
                if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                    e.draft.name = e.name_edit.text.chars().take(40).collect();
                }
            }),
        Ground::Raised,
    );
    let header = col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(INSET_X)
                .pt(INSET_Y)
                .pb(INSET_GAP)
                .gap(INSET_GAP)
                .center_y()
                .justify_between()
                .child(
                    text(editor_title.clone())
                        .font(type_dialog_title())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    IconBtn::plain(
                        "gp-editor-modal-close",
                        "Close profile editor",
                        icon_close(16.0, fg_secondary()),
                    )
                    .ground(Ground::Raised)
                    .compact()
                    .disabled(ed.busy)
                    .on_press(|s: &mut AppState| {
                        s.pc.controller_ui.profile_editor = None;
                    }),
                ),
        )
        .child(col().w_full().px(INSET_X).pb(INSET_Y).child(name_input))
        .child(divider());

    let return_key = if ed.is_new {
        "ctl-gp-new".to_string()
    } else {
        format!("ctl-gp-edit-{}", ed.draft.id)
    };
    let busy = ed.busy;

    let mut body = col()
        .w_full()
        .gap(INSET_GAP)
        .child(col().w_full().children(rows));
    if let Some(ref err) = ed.error {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let mut out = vec![
        modal_host_tx("gp-editor-modal", move |s: &mut AppState, tx| {
            if let Some(ref mut e) = s.pc.controller_ui.profile_editor {
                if e.busy {
                    return;
                }
                if let Some(choice_key) = e.open_choice.take() {
                    tx.focus(format!("gp-ch-{choice_key}"), true);
                    return;
                }
                if e.game_picker_open {
                    e.game_picker_open = false;
                    return;
                }
            }
            s.pc.controller_ui.profile_editor = None;
        })
        .label(editor_title)
        .material(Material::Raised)
        .width(scaled(DIALOG_EDITOR_W))
        .click_outside(!busy)
        .return_focus(return_key)
        .header(header)
        .child(body)
        .footer(dialog_footer(foot_btns))
        .build(),
    ];
    out.extend(menus);
    out
}

pub fn controller_page(
    s: &AppState,
    card: &PeripheralCard,
    display_name: String,
    scale: f32,
) -> El {
    let ui = &s.pc.controller_ui;
    let read = ui
        .read
        .as_ref()
        .filter(|_| ui.read_id.as_deref() == Some(card.id.as_str()));
    let edge = card.model.as_deref() == Some("dualsense-edge")
        || read.and_then(|r| r.edge).unwrap_or(false);
    let sony = edge || card.model.as_deref() == Some("dualsense");
    let usb = pad_settable(card.connection.as_deref());
    let firmware = read.and_then(|r| r.firmware.as_ref());

    let charge = card
        .battery
        .map(|b| (b * 100.0).round() as i32)
        .or_else(|| ui.live.as_ref().and_then(|l| l.battery));
    let charging = ui.live.as_ref().is_some_and(|l| l.charging);

    let mut metrics = Vec::new();
    if let Some(pct) = charge {
        metrics.push(
            Metric::new("Battery", pct.to_string())
                .unit("%")
                .detail(if charging && pct < 100 {
                    "Charging"
                } else if charging {
                    "Charged"
                } else {
                    "On battery"
                })
                .build(),
        );
    }
    if let Some(ref p) = ui.polling {
        metrics.push(
            Metric::new("Polling", format_thousands(p.rate.round() as usize))
                .unit("Hz")
                .detail(if p.changes { "At least" } else { "Measured" })
                .build(),
        );
    }
    let mut meta = vec![crate::pc_devices::connection_line(card)];
    meta.extend(card.color.clone());
    if let Some(fw) = firmware {
        meta.push(format!("Firmware {}", fw.version));
    }

    let (max_w, max_h) = product_bounds(s, &display_name, !metrics.is_empty());
    let picture =
        crate::pc_devices::product_picture_url(s, card).and_then(|u| s.product_picture(u, scale));
    let marked = edge && picture.is_some();
    let extras = ui.live.as_ref().map(|l| l.extras).unwrap_or(0);
    let markers = if marked {
        edge_markers(extras)
    } else {
        Vec::new()
    };
    let product = product_element(
        "dev-hero".into(),
        picture,
        crate::pc_devices::device_fallback_icon("controller", None),
        max_w,
        max_h,
        &markers,
    )
    .matched(format!("device-media-{}", card.id))
    .motion(MOTION_FLIGHT);

    let mut menus = Vec::new();
    let mut sections = Vec::new();
    sections.extend(port_advice_row(card.port.as_ref()));
    sections.push(sticks_panel(s, card, read, sony, usb, edge));
    sections.push(triggers_panel(s, card, edge));
    sections.push(buttons_panel(s, card));
    if edge {
        sections.extend(edge_panels(s, read, marked));
    }
    sections.push(polling_panel(s, card));
    if sony {
        sections.push(game_profiles_panel(s));
    }
    if let Some(r) = read {
        sections.push(lights_and_sound_panel(s, card, sony, usb, &mut menus));
        if sony {
            sections.push(memory_panel(r, usb));
        }
    }
    if let Some(ref port) = card.port {
        sections.push(port_panel(port));
    }
    if let Some(fw) = firmware
        && fw.current == Some(false)
    {
        let latest = fw.latest.as_deref().unwrap_or("");
        sections.push(detail_section(
            "Firmware",
            None,
            vec![device_row(
                format!("Firmware {latest} is out"),
                None,
                None,
                Some(
                    Btn::quiet("ctl-fw-update", "How to update")
                        .on_press(|s: &mut AppState| s.open_external_url(SONY_UPDATE_URL)),
                ),
            )],
        ));
    }
    if let Some(layers) = read.and_then(|r| r.layers.as_ref()) {
        sections.push(layers_panel(s, layers));
    }

    let mut layers = Vec::new();
    layers.extend(calibrate_dialog_overlay(s, card, edge));
    layers.extend(profile_editor_overlay(s));
    layers.extend(menus);

    detail_page(
        s,
        DetailPage {
            key: "room-devices-controller",
            name: display_name,
            tone: crate::pc_devices::device_tone(card),
            meta: meta.join(" · "),
            metrics,
            product,
            sections,
            footnote: None,
            pending: None,
            layers,
        },
        |s| s.close_controller_page(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_percent_and_deadzone_match_react_formulas() {
        assert_eq!(axis_percent(None), "–");
        assert_eq!(axis_percent(Some(255)), "+100.0");
        assert_eq!(axis_percent(Some(0)), "−100.0");
        let rest = StickRest {
            offset_x: 1.5,
            offset_y: -0.4,
            noise: 2,
            creep: None,
        };
        assert_eq!(deadzone_for(&rest), 4);
    }

    #[test]
    fn sweep_bin_ignores_center_and_tracks_perimeter() {
        assert_eq!(sweep_bin(128, 128), None);
        assert!(sweep_bin(255, 128).is_some());
        assert!(sweep_bin(0, 128).is_some());
        let mut set = HashSet::new();
        for b in 0..18 {
            set.insert(b);
        }
        assert_eq!(sweep_percent(&set), 50);
    }

    #[test]
    fn stick_verdict_distinguishes_good_and_needs_calibration() {
        let good_rest = StickRest {
            offset_x: 0.8,
            offset_y: -0.5,
            noise: 1,
            creep: Some(0.0),
        };
        let good_edge = StickEdge {
            reach: 99.0,
            circularity: 3.5,
            covered: 0.95,
        };
        let (msg, verdict) = stick_verdict(Some(&good_rest), Some(&good_edge), true);
        assert_eq!(verdict, Some(true));
        assert!(msg.contains("reaches 99%"));

        let bad_rest = StickRest {
            offset_x: 4.2,
            offset_y: 0.0,
            noise: 3,
            creep: Some(1.5),
        };
        let (_, bad_v) = stick_verdict(Some(&bad_rest), Some(&good_edge), true);
        assert_eq!(bad_v, Some(false));
    }

    #[test]
    fn save_profile_list_moves_games_from_other_profiles() {
        let p1 = ControllerGameProfile {
            id: "p1".into(),
            name: "FPS".into(),
            settings: PadOverrides::default(),
            games: vec!["g1".into(), "g2".into()],
        };
        let p2 = ControllerGameProfile {
            id: "p2".into(),
            name: "Story".into(),
            settings: PadOverrides::default(),
            games: vec!["g2".into()],
        };
        let out = save_profile_list(&[p1], p2);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].games, vec!["g1".to_string()]);
        assert_eq!(out[1].games, vec!["g2".to_string()]);
    }

    #[test]
    fn pad_settings_error_targets_failed_row_and_steam_input_pluralizes() {
        let mut ui = ControllerLabState::demo();
        ui.pad_settings_error = Some("Controller rejected setting".into());
        ui.pad_settings_error_row = Some("vibration".into());

        assert_eq!(
            pad_settings_error_for(&ui, "vibration").as_deref(),
            Some("Controller rejected setting")
        );
        assert!(pad_settings_error_for(&ui, "light").is_none());
        assert!(pad_settings_error_for(&ui, "mic").is_none());

        assert_eq!(steam_input_translated_detail(0), None);
        assert_eq!(
            steam_input_translated_detail(1).as_deref(),
            Some("1 keeps Steam Input")
        );
        assert_eq!(
            steam_input_translated_detail(4).as_deref(),
            Some("4 keep Steam Input")
        );
    }

    #[test]
    fn controller_modals_clamp_and_escape_closes_choice_before_modal() {
        use crate::shell;
        use exo_kit::TOP_BAR_H;
        use rune::{Env, Key, KeyEvent, Mods, Runtime};

        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:pad".into());
        s.pc.controller_ui = ControllerLabState::demo();
        s.open_calibrate_dialog();

        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (cal_rect, _) = rt
            .presented("ctl-calibrate-modal")
            .expect("calibration modal presented");
        assert!(cal_rect[1] >= TOP_BAR_H - 0.5);
        assert!(cal_rect[1] + cal_rect[3] <= 800.0 + 0.5);
        assert!(cal_rect[2] <= 1280.0);

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.pc.controller_ui.calibrate_dialog.open);

        rt.update(|s, _| s.open_profile_editor(None));
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        rt.frame(4.0 / 60.0);
        let (ed_rect, _) = rt
            .presented("gp-editor-modal")
            .expect("profile editor modal presented");
        assert!(ed_rect[1] >= TOP_BAR_H - 0.5);
        assert!(ed_rect[1] + ed_rect[3] <= 800.0 + 0.5);

        let (vx, vy) = rt.find("gp-ch-vibration").expect("vibration choice button");
        rt.pointer_down(vx, vy);
        rt.pointer_up(vx, vy);
        rt.frame(5.0 / 60.0);
        assert_eq!(
            rt.state
                .pc
                .controller_ui
                .profile_editor
                .as_ref()
                .and_then(|e| e.open_choice.as_deref()),
            Some("vibration")
        );

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(6.0 / 60.0);
        assert!(
            rt.state.pc.controller_ui.profile_editor.is_some(),
            "first Escape closes open choice, not modal"
        );
        assert_eq!(
            rt.state
                .pc
                .controller_ui
                .profile_editor
                .as_ref()
                .and_then(|e| e.open_choice.as_deref()),
            None
        );

        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(7.0 / 60.0);
        assert!(
            rt.state.pc.controller_ui.profile_editor.is_none(),
            "second Escape closes profile editor modal"
        );
    }

    #[test]
    fn controller_busy_controls_drop_handlers() {
        use crate::shell;
        use rune::{Env, Runtime};

        let mut s = AppState::default();
        s.switch_room(Room::Devices);
        s.pc.selected_device_id = Some("dev:pad".into());
        s.pc.controller_ui = ControllerLabState::demo();
        s.pc.controller_ui.pad_settings_busy = true;
        s.pc.controller_ui.sound_busy = true;

        let mut rt = Runtime::new(s, shell::view, (1280.0, 2200.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let before_pl = rt.state.pc.controller_ui.pad_settings.player_light;
        let (px, py) = rt.find("ctl-player-light").expect("player light switch");
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.pc.controller_ui.pad_settings.player_light,
            before_pl
        );

        let before_sound = rt.state.pc.controller_ui.sound_on;
        let (sx, sy) = rt.find("ctl-sound").expect("sound switch");
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.pc.controller_ui.sound_on, before_sound);

        let before_vibration = rt.state.pc.controller_ui.pad_settings.vibration.clone();
        let (vx, vy) = rt.find("ctl-ch-vibration-off").expect("vibration choice");
        rt.pointer_down(vx, vy);
        rt.pointer_up(vx, vy);
        rt.frame(3.0 / 60.0);
        assert_eq!(
            rt.state.pc.controller_ui.pad_settings.vibration,
            before_vibration
        );
        let (lx, ly) = rt.find("ctl-ch-light").expect("light bar choice");
        rt.pointer_down(lx, ly);
        rt.pointer_up(lx, ly);
        rt.frame(4.0 / 60.0);
        assert!(rt.state.pc.controller_ui.open_choice.is_none());
    }

    #[test]
    fn edge_markers_number_only_the_buttons_the_front_picture_shows() {
        let marks = edge_markers(0x10);
        assert_eq!(marks.len(), 2);
        assert!(marks[0].held && !marks[1].held);
        assert!(marks.iter().all(|m| m.x > 0.0 && m.x < 1.0 && m.y > 0.5));
    }
}
