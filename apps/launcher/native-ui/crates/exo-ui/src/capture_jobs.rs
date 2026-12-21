use crate::captures_view::format_file_size;
use crate::state::{AppState, HostStatus};
use exo_kit::{
    Btn, ConfirmDialog, FG, Ground, MOTION_STANDARD, PENDING_BAR_H, SPACE_8, SPACE_16, SPACE_24,
    popover_transition_for, progress_bar, type_control,
};
use exo_rpc::{
    CaptureClipReply, METHOD_CAPTURE_CANCEL_CLIP, METHOD_CAPTURE_REEL, METHOD_CAPTURE_REEL_INFO,
    METHOD_CAPTURE_REPLACE_SHRINK, METHOD_CAPTURE_SHRINK, format_duration_ms,
};
use rune::{Align, Cursor, El, Side, Tx, row, text};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const INTERRUPTED: &str = "captureInterruptedOnQuit";

#[derive(Debug, Default)]
pub(crate) struct ClipTools {
    pub(crate) picked: Option<BTreeMap<String, bool>>,
    pub(crate) saving_trim: Option<u64>,
    request: u64,
    phase: Phase,
}

#[derive(Debug, Default)]
enum Phase {
    #[default]
    Idle,
    Checking,
    Confirm {
        token: String,
        duration_ms: u64,
        convert: bool,
    },
    Working {
        reel: bool,
        progress: Option<u64>,
        cancelling: bool,
    },
    Smaller {
        token: String,
        before: u64,
        after: u64,
        id: String,
    },
    Replacing {
        id: String,
    },
}

impl ClipTools {
    pub(crate) fn dialog_open(&self) -> bool {
        matches!(self.phase, Phase::Confirm { .. } | Phase::Smaller { .. })
    }

    pub(crate) fn jobs_active(&self) -> bool {
        self.saving_trim.is_some() || !matches!(self.phase, Phase::Idle) || self.picked.is_some()
    }

    pub(crate) fn reset_selection(&mut self) {
        self.picked = None;
        if matches!(self.phase, Phase::Checking | Phase::Confirm { .. }) {
            self.phase = Phase::Idle;
        }
    }

    fn next(&mut self, phase: Phase) -> u64 {
        self.request = self.request.wrapping_add(1).max(1);
        self.phase = phase;
        self.request
    }

    fn problem(&self) -> Option<&'static str> {
        let ids = self.picked.as_ref()?;
        if ids.values().any(|is_video| !is_video) {
            Some("Select videos only.")
        } else if ids.len() < 2 {
            Some("Select at least 2 clips.")
        } else if ids.len() > 50 {
            Some("Select up to 50 clips.")
        } else {
            None
        }
    }
}

impl AppState {
    #[cfg(windows)]
    pub(crate) fn note_clip_quit(&mut self) {
        if let Phase::Working { reel, .. } = self.media.captures_ui.clips.phase
            && let Some(rpc) = self.rpc.clone()
        {
            self.cancel_clip();
            let action = if reel { "Reel" } else { "Shrink" };
            rpc.call_raw(
                exo_rpc::METHOD_SETTINGS_SET,
                &json!({"uiPrefs": { INTERRUPTED: action }}),
                |_| {},
            );
        }
    }

    pub(crate) fn show_interrupted_clip(&mut self) {
        let Some(Value::String(action)) = self.settings.ui_prefs.remove(INTERRUPTED) else {
            return;
        };
        if matches!(action.as_str(), "Reel" | "Shrink") {
            self.clip_error(format!("{action} cancelled because Exo closed."));
        }
        #[cfg(windows)]
        if let Some(rpc) = &self.rpc {
            rpc.call_raw(
                exo_rpc::METHOD_SETTINGS_SET,
                &json!({"uiPrefs": { INTERRUPTED: null }}),
                |_| {},
            );
        }
    }

    pub(crate) fn clip_busy(&mut self, key: &str) -> bool {
        let tools = &self.media.captures_ui.clips;
        if tools.saving_trim.is_none() && matches!(tools.phase, Phase::Idle) {
            return false;
        }
        self.answers.stage(
            key,
            exo_kit::Answer::failed("Clip in progress", "Another clip is being prepared."),
        );
        true
    }

    pub(crate) fn choose_clips(&mut self) {
        if !self.clip_busy("cap-select") {
            self.disarm_confirm();
            self.media.captures_ui.clips.picked = Some(BTreeMap::new());
        }
    }

    pub(crate) fn press_capture(&mut self, id: &str) {
        let ui = &mut self.media.captures_ui;
        if let Some(ids) = &mut ui.clips.picked {
            if matches!(ui.clips.phase, Phase::Idle)
                && ids.remove(id).is_none()
                && let Some(item) = ui
                    .list
                    .as_ref()
                    .and_then(|list| list.items.iter().find(|it| it.id == id))
            {
                ids.insert(id.to_owned(), item.kind == "clip");
            }
        } else {
            self.capture_open(id);
        }
    }

    fn can_prepare_clip(&mut self, key: &str) -> bool {
        if self.clip_busy(key) {
            return false;
        }
        if self.status != HostStatus::Connected {
            self.capture_error(
                key,
                "Can't reach Capture",
                "Waiting for Exo to reconnect. Try again in a moment.",
            );
            return false;
        }
        true
    }

    fn inspect_reel(&mut self) {
        if !self.can_prepare_clip("cap-make-reel") {
            return;
        }
        let ui = &mut self.media.captures_ui;
        let Some(ids) = &ui.clips.picked else { return };
        if ui.clips.problem().is_some() {
            return;
        }
        let params = json!({"ids": ids.keys().collect::<Vec<_>>()});
        let request = ui.clips.next(Phase::Checking);
        self.send_clip(request, METHOD_CAPTURE_REEL_INFO, params);
    }

    fn make_reel(&mut self, tx: &mut Tx) {
        let tools = &mut self.media.captures_ui.clips;
        let Phase::Confirm { token, .. } = &tools.phase else {
            return;
        };
        let token = token.clone();
        self.feedback.clip_source = tools.picked.as_ref().and_then(|m| m.keys().next().cloned());
        if let Some(id) = &self.feedback.clip_source {
            self.feedback.failed_tiles.remove(id);
        }
        tools.picked = None;
        tx.scroll_to("captures-view", 0.0, 0.0);
        self.start_clip(true, json!({"token":token}));
    }

    pub(crate) fn shrink_clip(&mut self, id: &str, tx: &mut Tx) {
        let key = if self.capture_viewer_open() {
            "cap-viewer-shrink"
        } else {
            "top-capture-btn"
        };
        if id.is_empty() || !self.can_prepare_clip(key) {
            return;
        }
        self.feedback.clip_source = Some(id.to_owned());
        self.feedback.failed_tiles.remove(id);
        self.close_context_menu();
        if self.capture_viewer_open() && self.media.captures_ui.open {
            self.close_capture_overlay(Some(tx));
        }
        self.media.captures_ui.selected_id = Some(id.to_owned());
        self.start_clip(false, json!({"id":id}));
    }

    fn start_clip(&mut self, reel: bool, mut params: Value) {
        self.feedback.capture_saving = true;
        let request = self.media.captures_ui.clips.next(Phase::Working {
            reel,
            progress: None,
            cancelling: false,
        });
        params["job"] = json!(request.to_string());
        self.send_clip(
            request,
            if reel {
                METHOD_CAPTURE_REEL
            } else {
                METHOD_CAPTURE_SHRINK
            },
            params,
        );
    }

    fn replace_shrink(&mut self) {
        let tools = &mut self.media.captures_ui.clips;
        let Phase::Smaller { token, id, .. } = &tools.phase else {
            return;
        };
        let params = json!({"token":token});
        let request = tools.next(Phase::Replacing { id: id.clone() });
        self.send_clip(request, METHOD_CAPTURE_REPLACE_SHRINK, params);
    }

    fn send_clip(&mut self, request: u64, method: &str, params: Value) {
        let folder = self.media.captures_ui.capture_folder_gen;
        #[cfg(windows)]
        self.call_host_async(method, params, move |s, result| {
            s.clip_reply(request, folder, result);
        });
    }

    fn clip_reply(&mut self, request: u64, folder: u64, result: Result<CaptureClipReply, String>) {
        let ui = &mut self.media.captures_ui;
        if request != ui.clips.request || matches!(ui.clips.phase, Phase::Idle) {
            return;
        }
        let phase = std::mem::take(&mut ui.clips.phase);
        if folder != ui.capture_folder_gen {
            self.clip_error("The Captures folder changed. Check the previous folder.");
            return;
        }
        let mut reply = result.unwrap_or_default();
        if !reply.ok {
            if matches!(
                phase,
                Phase::Working {
                    cancelling: true,
                    ..
                }
            ) {
                self.feedback.capture_saving = false;
                self.feedback.clip_source = None;
            } else {
                let reason = reply
                    .message
                    .unwrap_or_else(|| "Couldn't finish. Check Captures before retrying.".into());
                if matches!(phase, Phase::Checking) {
                    self.capture_error("cap-make-reel", "Couldn't make reel", reason);
                } else {
                    self.clip_error(reason);
                }
            }
            return;
        }
        match phase {
            Phase::Checking => {
                if let Some(token) = reply.token.filter(|t| !t.is_empty())
                    && reply.duration_ms > 0
                {
                    ui.clips.phase = Phase::Confirm {
                        token,
                        duration_ms: reply.duration_ms,
                        convert: reply.convert,
                    };
                } else {
                    self.capture_error(
                        "cap-make-reel",
                        "Couldn't make reel",
                        "Couldn't read these clips.",
                    );
                }
            }
            Phase::Working { reel, .. } => {
                let Some(item) = reply
                    .item
                    .take()
                    .filter(|it| it.kind == "clip" && !it.id.is_empty())
                else {
                    self.clip_error("Couldn't verify the copy. Check Captures.");
                    return;
                };
                if reel {
                    ui.selected_id = Some(item.id.clone());
                    if ui.tab == "screenshots" {
                        ui.tab = "all".into();
                    }
                    if ui.game_filter.as_ref().is_some_and(|filter| {
                        !crate::captures_view::capture_matches_game(&item.game, filter)
                    }) {
                        ui.game_filter = None;
                    }
                } else if let Some(token) = reply.token
                    && item.size_bytes < reply.before_bytes
                {
                    ui.clips.phase = Phase::Smaller {
                        token,
                        before: reply.before_bytes,
                        after: item.size_bytes,
                        id: item.id.clone(),
                    };
                } else {
                    self.clip_error(
                        "Couldn't verify the smaller copy. Your original is unchanged.",
                    );
                    return;
                }
                self.clip_saved(if reel { "Reel saved" } else { "Clip saved" });
                self.restore_capture_locally(0, item);
                self.captures_load();
            }
            Phase::Replacing { id } => {
                self.remove_capture_locally(&id);
                if let Some(item) = reply.item {
                    let pos = self
                        .remove_capture_locally(&item.id)
                        .map_or(0, |(pos, _)| pos);
                    self.restore_capture_locally(pos, item);
                }
                self.captures_load();
                self.clip_saved("Replaced");
            }
            _ => {}
        }
    }

    pub(crate) fn clip_progress(&mut self, data: &Value) -> bool {
        let tools = &mut self.media.captures_ui.clips;
        let Phase::Working {
            progress,
            cancelling,
            ..
        } = &mut tools.phase
        else {
            return false;
        };
        let Some(percent) = data["percent"].as_u64() else {
            return false;
        };
        if data["job"].as_str().and_then(|s| s.parse().ok()) != Some(tools.request)
            || progress.is_some_and(|old| old >= percent)
        {
            return false;
        }
        let pending_cancel = *cancelling && progress.is_none();
        *progress = Some(percent.min(100));
        if pending_cancel {
            self.send_clip_cancel();
        }
        true
    }

    fn send_clip_cancel(&self) {
        let request = self.media.captures_ui.clips.request;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_CAPTURE_CANCEL_CLIP,
            json!({"job":request.to_string()}),
            move |s, result: Result<CaptureClipReply, String>| {
                let tools = &mut s.media.captures_ui.clips;
                if tools.request == request
                    && let Phase::Working { cancelling, .. } = &mut tools.phase
                    && !result.is_ok_and(|r| r.ok)
                {
                    *cancelling = false;
                    s.answers.stage(
                        "cap-clip-cancel",
                        exo_kit::Answer::failed("Couldn't cancel", "Try again."),
                    );
                }
            },
        );
    }

    fn cancel_clip(&mut self) {
        if let Phase::Working {
            cancelling,
            progress,
            ..
        } = &mut self.media.captures_ui.clips.phase
            && !*cancelling
        {
            *cancelling = true;
            if progress.is_some() {
                self.send_clip_cancel();
            }
        }
    }

    pub(crate) fn dismiss_clip_dialog(&mut self) -> bool {
        let tools = &mut self.media.captures_ui.clips;
        if tools.dialog_open() {
            tools.phase = Phase::Idle;
            return true;
        }
        false
    }
}

pub(crate) fn bar_bottom(s: &AppState) -> Option<f32> {
    let ui = &s.media.captures_ui;
    if !(ui.open || s.capture_viewer_open())
        || s.settings_open
        || s.palette_open
        || s.downloads.open
    {
        return None;
    }
    match ui.clips.phase {
        Phase::Idle | Phase::Checking if ui.clips.picked.is_some() && !s.capture_overlay_open() => {
            Some(SPACE_24)
        }
        Phase::Working { .. } | Phase::Replacing { .. } => Some(if s.capture_viewer_open() {
            crate::captures_viewer::VIDEO_BAR_H + SPACE_24
        } else {
            SPACE_24
        }),
        _ => None,
    }
}

fn toolbar(s: &AppState, bottom: f32, content: El) -> El {
    row()
        .key("cap-clip-bar")
        .pin(Some(0.0), None, Some(0.0), Some(bottom))
        .justify_center()
        .child(exo_kit::glass::page_toolbar(
            content
                .key("cap-clip-bar-row")
                .role("toolbar")
                .label("Clip actions")
                .hit()
                .cursor(Cursor::Default)
                .h(PENDING_BAR_H)
                .pl(SPACE_16)
                .pr(SPACE_8)
                .gap(SPACE_16)
                .center_y()
                .motion(MOTION_STANDARD)
                .transition(popover_transition_for(Side::Top, Align::Center)),
            crate::shell::top_bar_backdrop(s),
        ))
}

fn status(label: impl Into<String>) -> El {
    text(label.into())
        .role("status")
        .font(type_control())
        .color(FG)
}

fn dismiss(s: &mut AppState, _: &mut Tx) {
    s.dismiss_clip_dialog();
}

pub(crate) fn overlay(s: &AppState) -> Option<El> {
    let ui = &s.media.captures_ui;
    let tools = &ui.clips;
    let count = tools.picked.as_ref().map_or(0, BTreeMap::len);
    match &tools.phase {
        Phase::Idle | Phase::Checking => {
            let bottom = bar_bottom(s)?;
            let checking = matches!(tools.phase, Phase::Checking);
            let problem = tools.problem();
            let label = if checking {
                "Checking clips…".to_string()
            } else {
                problem.map_or_else(|| format!("{count} selected"), str::to_owned)
            };
            let cancel = Btn::quiet("cap-select-cancel", "Cancel")
                .ground(Ground::Glass)
                .on_press(|s: &mut AppState| s.media.captures_ui.clips.reset_selection());
            let join = Btn::primary("cap-make-reel", "Make reel")
                .answer(s.answers.get("cap-make-reel"))
                .disabled(problem.is_some() || checking)
                .on_press(AppState::inspect_reel);
            Some(toolbar(
                s,
                bottom,
                row().child(status(label)).child(cancel).child(join),
            ))
        }
        Phase::Confirm {
            duration_ms,
            convert,
            ..
        } => {
            let duration = format_duration_ms(*duration_ms as f64);
            let mode = if *convert {
                "Convert to one format"
            } else {
                "Fast join"
            };
            let details = format!(
                "{count} clips · {duration} · Oldest first\n{mode}. Originals stay in Captures."
            );
            Some(
                ConfirmDialog::new(
                    "cap-reel",
                    "Make reel?",
                    "Make reel",
                    dismiss,
                    AppState::make_reel,
                )
                .body(details)
                .build(),
            )
        }
        Phase::Working {
            reel,
            progress,
            cancelling,
        } => {
            let action = if *reel {
                "Making reel"
            } else if progress.is_some_and(|p| p >= 90) {
                "Checking quality"
            } else {
                "Shrinking clip"
            };
            let label = if *cancelling {
                "Cancelling…".into()
            } else {
                progress.map_or_else(|| format!("{action}…"), |p| format!("{action} · {p}%"))
            };
            let bar = row()
                .child(status(label))
                .children(progress.map(|p| progress_bar(120.0, p as f32 / 100.0)))
                .child(
                    Btn::quiet("cap-clip-cancel", "Cancel")
                        .answer(s.answers.get("cap-clip-cancel"))
                        .pad_x(SPACE_8)
                        .ground(Ground::Glass)
                        .disabled(*cancelling)
                        .on_press(AppState::cancel_clip),
                );
            Some(toolbar(s, bar_bottom(s)?, bar))
        }
        Phase::Smaller { before, after, .. } => {
            let original = format_file_size(*before);
            let smaller = format_file_size(*after);
            let sizes = if original == smaller {
                format!("{before} → {after} bytes")
            } else {
                format!("{original} → {smaller}")
            };
            let details = format!(
                "{sizes}. Both files are in Captures. Replacing moves the original to the Recycle Bin."
            );
            Some(
                ConfirmDialog::new(
                    "cap-smaller",
                    "Smaller copy saved",
                    "Replace original",
                    dismiss,
                    |s: &mut AppState, _| s.replace_shrink(),
                )
                .body(details)
                .cancel_label("Keep both")
                .destructive(true)
                .build(),
            )
        }
        Phase::Replacing { .. } => Some(toolbar(
            s,
            bar_bottom(s)?,
            row().child(status("Replacing original…")),
        )),
    }
}
