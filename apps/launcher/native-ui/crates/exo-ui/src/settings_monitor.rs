use crate::settings_shell::{Group, SetRow, controls, group, set_row, toggle_row};
use crate::settings_state::SettingsSection;
use crate::state::{AppState, InputMode};
use exo_kit::{
    Btn, CONTROL_GAP, Chip, SelectMenuSpec, SelectOption, SelectTrigger, select_menu_layers,
    select_trigger,
};
use rune::{Align, El, Tx, row};
use serde::Deserialize;
use serde_json::{Value, json};
use std::rc::Rc;

const POSITIONS: [(&str, &str); 3] = [
    ("right", "Top right"),
    ("middle", "Top middle"),
    ("left", "Top left"),
];

const SIZES: [(&str, &str); 3] = [
    ("small", "Small"),
    ("regular", "Regular"),
    ("large", "Large"),
];

const SIGN_OUT_SENTENCE: &str = "Sign out of Windows and back in to turn this on.";
const PERMISSION_SENTENCE: &str = "Windows may ask you to approve this. This account then keeps permission to count frames on this PC. Nothing is recorded.";
const FULL_SCREEN_SENTENCE: &str = "Shown over your game. A game in exclusive full screen hides it; it comes back when you leave it.";

const PACE_SENTENCE: &str = "Frame pacing draws one mark for each half second. A taller mark is a frame that took longer than the rest.";

const ITEMS: [(&str, &str); 12] = [
    ("low", "1% low"),
    ("frametime", "Frame time"),
    ("pace", "Frame pacing"),
    ("upscaler", "Upscaler"),
    ("framegen", "Frame generation"),
    ("gpu", "GPU use"),
    ("gputemp", "GPU temperature"),
    ("cpu", "CPU use"),
    ("vram", "VRAM"),
    ("ram", "RAM"),
    ("battery", "Lowest battery"),
    ("clock", "Clock"),
];

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    pub on: bool,
    pub state: String,
    #[serde(default)]
    pub message: Option<String>,
    pub position: String,
    pub items: Vec<String>,
    pub hide_over_built_in: bool,
    #[serde(default)]
    pub needs_permission: bool,
    #[serde(default = "regular")]
    pub size: String,
}

fn regular() -> String {
    "regular".into()
}

impl Default for Status {
    fn default() -> Self {
        Self {
            on: false,
            state: "off".into(),
            message: None,
            position: "right".into(),
            items: Vec::new(),
            hide_over_built_in: false,
            needs_permission: false,
            size: regular(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Monitor {
    pub status: Status,
    pub menu: bool,
    pub size_menu: bool,
    revision: u64,
    error: Option<String>,
}

impl AppState {
    pub(crate) fn fps_state(&mut self, data: &Value) -> bool {
        let Ok(status) = serde_json::from_value::<Status>(data.clone()) else {
            return false;
        };
        let monitor = &mut self.wp4.monitor;
        monitor.status = status;
        monitor.error = None;
        self.settings_open
    }

    pub(crate) fn load_monitor(&mut self) {
        #[cfg(windows)]
        if self.rpc.is_some() {
            self.monitor_request(json!({}), self.wp4.monitor.status.clone());
        }
    }

    fn monitor_request(&mut self, change: Value, before: Status) {
        self.wp4.monitor.error = None;
        self.wp4.monitor.revision = self.wp4.monitor.revision.wrapping_add(1);
        #[cfg(windows)]
        if self.rpc.is_some() {
            let revision = self.wp4.monitor.revision;
            self.call_current_host(
                exo_rpc::METHOD_FPS_COUNTER,
                change,
                move |s, response: Result<Status, String>| {
                    let monitor = &mut s.wp4.monitor;
                    if revision != monitor.revision {
                        return;
                    }
                    match response {
                        Ok(status) => monitor.status = status,
                        Err(_) => {
                            monitor.status = before;
                            monitor.error =
                                Some("Couldn’t reach the overlay monitor. Try again.".into());
                        }
                    }
                },
            );
            return;
        }
        if self.reconnecting || matches!(self.status, crate::state::HostStatus::Error(_)) {
            self.wp4.monitor.status = before;
            self.wp4.monitor.error = Some("Reconnect to Exo to change the overlay monitor.".into());
        }
        let _ = change;
    }

    fn switch_monitor(&mut self) {
        let status = &mut self.wp4.monitor.status;
        let before = status.clone();
        let on = status.state != "refused" && !status.on;
        status.on = on;
        status.state = if on { "waiting" } else { "off" }.into();
        status.message = on.then(|| "Waiting for Windows’ permission…".into());
        self.monitor_request(json!({"on": on}), before);
    }

    fn retry_monitor(&mut self) {
        let status = &mut self.wp4.monitor.status;
        let before = status.clone();
        status.on = true;
        status.state = "waiting".into();
        status.message = Some("Waiting for Windows’ permission…".into());
        self.monitor_request(json!({"on": true}), before);
    }

    fn change_monitor(&mut self, edit: impl FnOnce(&mut Status)) {
        let status = &mut self.wp4.monitor.status;
        let before = status.clone();
        edit(status);
        let change = json!({
            "items": status.items.clone(),
            "position": status.position.clone(),
            "hideOverBuiltIn": status.hide_over_built_in,
            "size": status.size.clone(),
        });
        self.monitor_request(change, before);
    }
}

pub(crate) fn settings(s: &AppState) -> Group {
    let monitor = &s.wp4.monitor;
    let status = &monitor.status;
    let highlight = s
        .wp4
        .highlight_row
        .is_some_and(|(id, _)| id == "ingame-monitor");
    let detail = if let Some(error) = monitor.error.as_deref() {
        error.to_string()
    } else if status.state == "refused" {
        status
            .message
            .clone()
            .unwrap_or_else(|| FULL_SCREEN_SENTENCE.into())
    } else if status.state == "waiting" {
        let waiting = status
            .message
            .as_deref()
            .unwrap_or("Waiting for Windows’ permission…");
        if status.needs_permission {
            format!("{waiting} {PERMISSION_SENTENCE}")
        } else {
            waiting.to_string()
        }
    } else if status.needs_permission && status.state == "off" {
        PERMISSION_SENTENCE.to_string()
    } else {
        status
            .message
            .clone()
            .unwrap_or_else(|| FULL_SCREEN_SENTENCE.into())
    };
    let switch = if status.state == "refused" {
        let toggle = exo_kit::switch_pill_keyed(
            "set-fps",
            "Show FPS",
            status.on || status.state == "waiting" || status.state == "refused",
        )
        .on_press(AppState::switch_monitor);
        let control = if status.message.as_deref() == Some(SIGN_OUT_SENTENCE) {
            toggle
        } else {
            controls(vec![
                toggle,
                Btn::quiet("set-fps-retry", "Try again").on_press(AppState::retry_monitor),
            ])
        };
        set_row("Show FPS", None, Some(detail.as_str()), highlight, control)
    } else {
        toggle_row(
            "set-fps",
            "Show FPS",
            Some(detail.as_str()),
            status.on || status.state == "waiting",
            highlight,
            AppState::switch_monitor,
        )
    };
    let label = POSITIONS
        .iter()
        .find(|(id, _)| *id == status.position)
        .unwrap_or(&POSITIONS[0])
        .1;
    let size = SIZES
        .iter()
        .find(|(id, _)| *id == status.size)
        .unwrap_or(&SIZES[1])
        .1;
    let mut rows = vec![switch];
    // Where, how big and what else only matter once the monitor is on.
    if status.on || status.state == "waiting" {
        rows.extend([
            set_row(
                "Position",
                None,
                None,
                false,
                select_trigger(
                    SelectTrigger::new(
                        "set-fps-position",
                        format!("{label}, overlay position"),
                        label,
                    )
                    .open(monitor.menu)
                    .gamepad_focus(s.input_mode == InputMode::Gamepad),
                    |s: &mut AppState, _| {
                        s.wp4.monitor.size_menu = false;
                        s.wp4.monitor.menu = !s.wp4.monitor.menu;
                    },
                ),
            ),
            set_row(
                "Size",
                None,
                None,
                false,
                select_trigger(
                    SelectTrigger::new("set-fps-size", format!("{size}, overlay size"), size)
                        .open(monitor.size_menu)
                        .gamepad_focus(s.input_mode == InputMode::Gamepad),
                    |s: &mut AppState, _| {
                        s.wp4.monitor.menu = false;
                        s.wp4.monitor.size_menu = !s.wp4.monitor.size_menu;
                    },
                ),
            ),
            items_row(status),
        ]);
        rows.push(toggle_row(
            "set-fps-hide",
            "Hide over games that show their own",
            Some("Only when the monitor shows FPS alone."),
            status.hide_over_built_in,
            false,
            |s| s.change_monitor(|status| status.hide_over_built_in = !status.hide_over_built_in),
        ));
    }
    group("Overlay monitor", rows)
}

/// Everything the monitor can show beside FPS, as one row of on/off chips.
fn items_row(status: &Status) -> El {
    let pace = status.items.iter().any(|item| item == "pace");
    let chips = ITEMS.into_iter().map(|(key, title)| {
        let on = status.items.iter().any(|item| item == key);
        Chip::new(format!("set-fps-{key}"), title, on)
            .role("checkbox")
            .on_press(move |s: &mut AppState| {
                s.change_monitor(|status| {
                    if on {
                        status.items.retain(|item| item != key);
                    } else {
                        status.items.push(key.into());
                    }
                });
            })
    });
    SetRow::new("Also show")
        .detail(pace.then_some(PACE_SENTENCE))
        .build_stacked(
            row()
                .role("group")
                .label("Also show")
                .focus_group()
                .gap(CONTROL_GAP)
                .flex_wrap()
                .children(chips),
        )
}

pub(crate) fn position_menu(s: &AppState) -> Vec<El> {
    if !s.wp4.monitor.menu || s.pc.settings_section.tab() != SettingsSection::InGame {
        return Vec::new();
    }
    select_menu_layers(SelectMenuSpec {
        id: "fps-position".into(),
        trigger_key: "set-fps-position".into(),
        selected: s.wp4.monitor.status.position.clone(),
        options: POSITIONS
            .into_iter()
            .map(|(value, label)| SelectOption::new(value, label))
            .collect(),
        width: 180.0,
        align: Align::End,
        gamepad_focus: s.input_mode == InputMode::Gamepad,
        on_select: Rc::new(|s: &mut AppState, value: &str, _: &mut Tx| {
            s.wp4.monitor.menu = false;
            s.change_monitor(|status| status.position = value.into());
        }),
        on_dismiss: Rc::new(|s: &mut AppState, _: &mut Tx| s.wp4.monitor.menu = false),
    })
}

pub(crate) fn size_menu(s: &AppState) -> Vec<El> {
    if !s.wp4.monitor.size_menu || s.pc.settings_section.tab() != SettingsSection::InGame {
        return Vec::new();
    }
    select_menu_layers(SelectMenuSpec {
        id: "fps-size".into(),
        trigger_key: "set-fps-size".into(),
        selected: s.wp4.monitor.status.size.clone(),
        options: SIZES
            .into_iter()
            .map(|(value, label)| SelectOption::new(value, label))
            .collect(),
        width: 180.0,
        align: Align::End,
        gamepad_focus: s.input_mode == InputMode::Gamepad,
        on_select: Rc::new(|s: &mut AppState, value: &str, _: &mut Tx| {
            s.wp4.monitor.size_menu = false;
            s.change_monitor(|status| status.size = value.into());
        }),
        on_dismiss: Rc::new(|s: &mut AppState, _: &mut Tx| s.wp4.monitor.size_menu = false),
    })
}
