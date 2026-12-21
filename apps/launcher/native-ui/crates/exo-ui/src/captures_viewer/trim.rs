use super::*;
use exo_kit::{SelectMenuSpec, SelectOption, SelectTrigger, select_menu_layers, select_trigger};
use exo_rpc::{CaptureTrimInfoReply, METHOD_CAPTURE_TRIM, METHOD_CAPTURE_TRIM_INFO};

const MIN_MS: u64 = 100;
const GRIP: f32 = 24.0;

const PRESET_KEY: &str = "cap-trim-preset";

#[derive(Clone, Copy)]
struct Preset {
    key: &'static str,
    label: &'static str,
    detail: &'static str,
}

const LOSSLESS: Preset = Preset {
    key: "lossless",
    label: "Lossless",
    detail: "All audio tracks",
};
const PRESETS: [Preset; 4] = [
    LOSSLESS,
    Preset {
        key: "discord",
        label: "Discord",
        detail: "Up to 10 MB",
    },
    Preset {
        key: "youtube",
        label: "Full quality",
        detail: "Original size",
    },
    Preset {
        key: "vertical",
        label: "Vertical",
        detail: "9:16 center crop",
    },
];

pub(super) struct Trim {
    request: u64,
    range: Option<Selection>,
    saving: bool,
    preset: Preset,
    menu_open: bool,
}

struct Selection {
    source: String,
    can_export: bool,
    keys: Vec<u64>,
    duration: u64,
    start: u64,
    end: u64,
}

impl Selection {
    fn from_info(info: CaptureTrimInfoReply) -> Option<Self> {
        let source = info.source?;
        let keys = info.keyframes_ms?;
        let duration = info.duration_ms;
        if !info.ok
            || source.is_empty()
            || duration <= MIN_MS
            || keys.first() != Some(&0)
            || keys.last()? >= &duration
            || !keys.windows(2).all(|pair| pair[0] < pair[1])
        {
            return None;
        }
        Some(Self {
            source,
            can_export: info.can_export,
            keys,
            duration,
            start: 0,
            end: duration,
        })
    }

    fn changed(&self) -> bool {
        self.start > 0 || self.end < self.duration
    }

    fn set(&mut self, start: bool, ms: u64) -> u64 {
        if start {
            let valid = self.keys.partition_point(|&t| t <= self.end - MIN_MS);
            let next = self.keys[..valid].partition_point(|&t| t < ms);
            let before = self.keys[next.saturating_sub(1)];
            self.start = if next < valid && self.keys[next].abs_diff(ms) < before.abs_diff(ms) {
                self.keys[next]
            } else {
                before
            };
            self.start
        } else {
            self.end = ms.clamp(self.start + MIN_MS, self.duration);
            self.end
        }
    }

    fn step(&self, start: bool, delta: i32) -> u64 {
        if start {
            let current = self.keys.partition_point(|&t| t < self.start);
            self.keys[current
                .saturating_add_signed(delta as isize)
                .min(self.keys.len() - 1)]
        } else {
            self.end.saturating_add_signed(i64::from(delta) * 100)
        }
    }
}

impl CaptureViewerState {
    pub(super) fn trim_bounds(&self) -> Option<(f64, f64)> {
        let cut = self.trim.as_ref()?.range.as_ref()?;
        Some((cut.start as f64 / 1000.0, cut.end as f64 / 1000.0))
    }

    pub(super) fn trim_preview_time(&self, seconds: f64, frame: Option<f64>) -> f64 {
        let Some((start, end)) = self.trim_bounds() else {
            return seconds;
        };
        // Rune seeks to the nearest picture. The picture at the out point is excluded from the copy.
        let last = end - frame.unwrap_or(0.0) * 0.5 - 0.000_001;
        seconds.clamp(start, last.max(start))
    }

    pub(super) fn cancel_trim(&mut self) -> bool {
        if self.trim.as_ref().is_some_and(|t| !t.saving) {
            self.trim = None;
            self.video_scrubbing = false;
            return true;
        }
        false
    }
}

impl AppState {
    fn trim_viewer(&mut self) -> Option<&mut CaptureViewerState> {
        match self.media.captures_ui.overlay.as_mut()? {
            CaptureOverlay::Viewer(v) if v.item.kind == "clip" => Some(v),
            _ => None,
        }
    }

    fn trim_connected(&mut self, key: &str) -> bool {
        if self.status == HostStatus::Connected {
            return true;
        }
        self.capture_error(
            key,
            "Can't reach Capture",
            "Waiting for Exo to reconnect. Try again in a moment.",
        );
        false
    }

    fn start_trim(&mut self) {
        if self.clip_busy("cap-viewer-trim") || !self.trim_connected("cap-viewer-trim") {
            return;
        }
        self.disarm_confirm();
        let ui = &mut self.media.captures_ui;
        let Some(CaptureOverlay::Viewer(v)) = ui.overlay.as_mut() else {
            return;
        };
        if v.item.kind != "clip" || v.item.id.is_empty() || v.trim.is_some() {
            return;
        }
        if let Some(player) = &v.player {
            player.pause();
        }
        v.video_playing = false;
        ui.next_editor_id = ui.next_editor_id.wrapping_add(1).max(1);
        let request = ui.next_editor_id;
        v.trim = Some(Trim {
            request,
            range: None,
            saving: false,
            preset: LOSSLESS,
            menu_open: false,
        });
        let id = v.item.id.clone();
        #[cfg(windows)]
        self.call_host_async(
            METHOD_CAPTURE_TRIM_INFO,
            json!({ "id": id }),
            move |s, result| {
                s.trim_info_ready(request, result);
            },
        );
    }

    fn trim_info_ready(&mut self, request: u64, result: Result<CaptureTrimInfoReply, String>) {
        let Some(v) = self.trim_viewer() else { return };
        let Some(edit) = v
            .trim
            .as_mut()
            .filter(|t| t.request == request && t.range.is_none())
        else {
            return;
        };
        let mut info = result.unwrap_or_default();
        let message = info.message.take();
        edit.range = Selection::from_info(info);
        if edit.range.is_none() {
            v.trim = None;
            self.capture_error(
                "cap-viewer-trim",
                "Couldn't trim",
                message
                    .as_deref()
                    .unwrap_or("Couldn't read cut points for this clip."),
            );
        }
    }

    fn move_cut(&mut self, start: bool, ms: u64, dragging: bool) {
        let Some(v) = self.trim_viewer() else { return };
        let Some(range) = v
            .trim
            .as_mut()
            .filter(|t| !t.saving)
            .and_then(|t| t.range.as_mut())
        else {
            return;
        };
        let target = range.set(start, ms);
        if let Some(player) = &v.player {
            player.pause();
        }
        v.video_playing = false;
        v.video_scrubbing = dragging;
        self.capture_viewer_seek(target as f64 / 1000.0, dragging);
    }

    fn step_cut(&mut self, start: bool, delta: i32) {
        if let Some(range) = self
            .trim_viewer()
            .and_then(|v| v.trim.as_ref())
            .and_then(|t| t.range.as_ref())
        {
            let target = range.step(start, delta);
            self.move_cut(start, target, false);
        }
    }

    fn save_trim(&mut self) {
        if self.clip_busy("cap-trim-save") || !self.trim_connected("cap-trim-save") {
            return;
        }
        let Some(v) = self.trim_viewer() else { return };
        let Some(edit) = v.trim.as_mut().filter(|t| t.can_save() && !t.menu_open) else {
            return;
        };
        let Some(range) = edit.range.as_ref() else {
            return;
        };
        edit.saving = true;
        let request = edit.request;
        let mut params = json!({
            "id": v.item.id, "source": range.source,
            "startMs": range.start, "endMs": range.end,
        });
        if edit.preset.key != LOSSLESS.key {
            params["preset"] = json!(edit.preset.key);
        }
        self.feedback.capture_saving = true;
        self.media.captures_ui.clips.saving_trim = Some(request);
        #[cfg(windows)]
        self.call_host_async(METHOD_CAPTURE_TRIM, params, move |s, result| {
            s.trim_saved(request, result);
        });
    }

    fn trim_saved(&mut self, request: u64, result: Result<CaptureSaveEditReply, String>) {
        if self.media.captures_ui.clips.saving_trim == Some(request) {
            self.feedback.capture_saving = false;
            self.media.captures_ui.clips.saving_trim = None;
        }
        let Some(v) = self.trim_viewer() else { return };
        let Some(edit) = v.trim.as_mut().filter(|t| t.request == request && t.saving) else {
            return;
        };
        let reply = result.unwrap_or_default();
        if reply.ok
            && reply.item.is_some_and(|item| {
                item.kind == "clip" && !item.id.is_empty() && item.id != v.item.id
            })
        {
            edit.saving = false;
            self.answers
                .stage("cap-trim-save", exo_kit::Answer::done("Saved"));
        } else {
            edit.saving = false;
            self.capture_error(
                "cap-trim-save",
                "Couldn't save",
                reply
                    .message
                    .as_deref()
                    .unwrap_or("Couldn't confirm the copy. Check Captures before retrying."),
            );
        }
    }
}

fn stamp(ms: u64) -> String {
    format!("{}.{:02}", format_duration_ms(ms as f64), ms % 1000 / 10)
}

impl Trim {
    pub(super) fn subtitle(&self) -> String {
        self.range.as_ref().map_or_else(
            || "Reading cut points…".into(),
            |range| {
                let selected = stamp(range.end - range.start);
                if self.preset.key == LOSSLESS.key {
                    format!("{selected} selected  ·  Start snaps to keyframes")
                } else {
                    format!(
                        "{selected} selected  ·  {}  ·  Mixed audio",
                        self.preset.detail
                    )
                }
            },
        )
    }

    fn can_save(&self) -> bool {
        !self.saving
            && self.range.as_ref().is_some_and(|r| {
                if self.preset.key == LOSSLESS.key {
                    r.changed()
                } else {
                    r.can_export
                }
            })
    }

    fn picker(&self) -> Option<El> {
        if !self.range.as_ref()?.can_export {
            return None;
        }
        let label = self.preset.label;
        Some(select_trigger(
            SelectTrigger::new(PRESET_KEY, format!("MP4 preset, {label}"), label)
                .open(self.menu_open)
                .disabled(self.saving),
            |s: &mut AppState, tx| {
                if !tx.key_repeat()
                    && let Some(edit) = s.trim_viewer().and_then(|v| v.trim.as_mut())
                    && !edit.saving
                {
                    edit.menu_open = !edit.menu_open;
                }
            },
        ))
    }

    pub(super) fn menu(&self) -> Vec<El> {
        if !self.menu_open {
            return Vec::new();
        }
        select_menu_layers(SelectMenuSpec {
            id: PRESET_KEY.into(),
            trigger_key: PRESET_KEY.into(),
            selected: self.preset.key.into(),
            options: PRESETS
                .iter()
                .map(|p| SelectOption::new(p.key, format!("{}  ·  {}", p.label, p.detail)))
                .collect(),
            width: 272.0,
            align: rune::Align::End,
            gamepad_focus: false,
            on_select: std::rc::Rc::new(|s: &mut AppState, value, _| {
                if let Some(edit) = s.trim_viewer().and_then(|v| v.trim.as_mut())
                    && edit.menu_open
                    && let Some(preset) = PRESETS.iter().find(|p| p.key == value)
                {
                    edit.preset = *preset;
                }
            }),
            on_dismiss: std::rc::Rc::new(|s: &mut AppState, _| {
                if let Some(edit) = s.trim_viewer().and_then(|v| v.trim.as_mut()) {
                    edit.menu_open = false;
                }
            }),
        })
    }

    pub(super) fn actions(&self, s: &AppState) -> El {
        row()
            .gap(SPACE_16)
            .center_y()
            .child(
                Btn::quiet("cap-trim-cancel", "Cancel")
                    .compact()
                    .keys("Esc")
                    .disabled(self.saving)
                    .on_press(|s: &mut AppState| {
                        if let Some(v) = s.trim_viewer() {
                            v.cancel_trim();
                        }
                    })
                    .press_on_return(),
            )
            .children(self.picker())
            .child(
                Btn::primary(
                    "cap-trim-save",
                    if self.saving {
                        "Saving…"
                    } else if self.preset.key != LOSSLESS.key {
                        "Export"
                    } else {
                        "Save copy"
                    },
                )
                .answer(s.answers.get("cap-trim-save"))
                .compact()
                .disabled(!self.can_save())
                .tip("Save the selected range as a new MP4")
                .on_press(AppState::save_trim)
                .press_on_return(),
            )
    }

    pub(super) fn timeline(&self, width: f32, time: f64, scale: f32) -> Option<El> {
        let range = self.range.as_ref()?;
        let span = (width - 176.0 * scale.max(1.0) - 2.0 * GRIP).clamp(60.0, 900.0);
        let duration = range.duration as f64 / 1000.0;
        let at = |ms: u64| GRIP + span * (ms as f64 / range.duration as f64) as f32;
        let left = at(range.start);
        let right = at(range.end);
        let label = |ms| text(stamp(ms)).font(type_tabular(type_detail())).color(FG);
        let track = el()
            .key("cap-trim-rail")
            .w(span + 2.0 * GRIP)
            .h(40.0)
            .child(
                el().absolute(GRIP, 10.0)
                    .w(span)
                    .h(20.0)
                    .radius(4.0)
                    .fill(exo_kit::track_fill()),
            )
            .child(
                el().absolute(left, 10.0)
                    .w(right - left)
                    .h(20.0)
                    .fill(exo_kit::selected_fill_raised())
                    .child(el().absolute(0.0, 0.0).w(right - left).h(1.5).fill(FG))
                    .child(el().absolute(0.0, 18.5).w(right - left).h(1.5).fill(FG)),
            )
            .child(
                el().absolute(at((time * 1000.0) as u64).clamp(left, right) - 1.0, 7.0)
                    .w(2.0)
                    .h(26.0)
                    .fill(FG),
            )
            .child(
                el().key("cap-trim-seek")
                    .absolute(GRIP, 0.0)
                    .w(span)
                    .h(40.0)
                    .hit()
                    .cursor(rune::Cursor::Pointer)
                    .on_drag(move |s: &mut AppState, d, _| {
                        let Some(v) = s.trim_viewer() else { return };
                        let Some((start, end)) = v.trim_bounds() else {
                            return;
                        };
                        let dragging = d.phase != Phase::Up;
                        v.video_scrubbing = dragging;
                        let time = f64::from((d.x / d.w.max(1.0)).clamp(0.0, 1.0)) * duration;
                        s.capture_viewer_seek(time.clamp(start, end), dragging);
                    }),
            )
            .child(self.grip(true, range.start, range, left - GRIP, span))
            .child(self.grip(false, range.end, range, right, span));
        Some(
            row()
                .key("cap-trim-timeline")
                .h(48.0)
                .gap(SPACE_12)
                .center_y()
                .justify_center()
                .child(label(range.start))
                .child(track)
                .child(label(range.end)),
        )
    }

    fn grip(&self, start: bool, value: u64, range: &Selection, x: f32, span: f32) -> El {
        let (key, name, min, max) = if start {
            ("cap-trim-start", "Trim start", 0, range.end - MIN_MS)
        } else {
            (
                "cap-trim-end",
                "Trim end",
                range.start + MIN_MS,
                range.duration,
            )
        };
        let duration = range.duration;
        let node = el()
            .key(key)
            .role("slider")
            .label(name)
            .absolute(x, 0.0)
            .w(GRIP)
            .h(40.0)
            .hit()
            .cursor(rune::Cursor::Pointer)
            .focusable(!self.saving)
            .disabled(self.saving)
            .range_value(value as f64, min as f64, max as f64)
            .on_step(move |s: &mut AppState, step, _| s.step_cut(start, step))
            .on_set_value(move |s: &mut AppState, target, _| {
                s.move_cut(start, target as u64, false)
            })
            .on_key(move |s: &mut AppState, ev: &KeyEvent, _| {
                let delta = match ev.key {
                    Key::Left => -1,
                    Key::Right => 1,
                    _ => return false,
                };
                s.step_cut(start, delta);
                true
            })
            .on_drag(move |s: &mut AppState, d, _| {
                if d.phase == Phase::Down {
                    d.data = value as f32;
                }
                let target = d.data + d.dx / span * duration as f32;
                s.move_cut(start, target.round() as u64, d.phase != Phase::Up);
            })
            .child(
                el().absolute(if start { 6.0 } else { 0.0 }, 4.0)
                    .w(18.0)
                    .h(32.0)
                    .radius(6.0)
                    .fill(FG)
                    .child(el().absolute(8.0, 10.0).w(2.0).h(12.0).radius(1.0).fill(BG)),
            );
        exo_kit::focus::focus_rings(node, 6.0)
    }
}

pub(super) fn button(s: &AppState, v: &CaptureViewerState, compact: bool) -> El {
    if compact {
        IconBtn::quiet(
            "cap-viewer-trim",
            "Trim or export clip",
            icon_snip(16.0, FG),
        )
        .answer(s.answers.get("cap-viewer-trim"))
        .compact()
        .disabled(v.item.id.is_empty())
        .on_press(AppState::start_trim)
        .press_on_return()
    } else {
        Btn::quiet("cap-viewer-trim", "Trim & export")
            .answer(s.answers.get("cap-viewer-trim"))
            .compact()
            .icon(icon_snip(16.0, FG))
            .aria_label("Trim or export clip")
            .tip("Trim or export a new MP4")
            .disabled(v.item.id.is_empty())
            .on_press(AppState::start_trim)
            .press_on_return()
    }
}

#[cfg(test)]
mod tests;
