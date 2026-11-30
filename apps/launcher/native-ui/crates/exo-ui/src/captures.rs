use crate::media_state::CaptureFilter;
use crate::snip_editor;
use crate::state::{AppState, HostStatus, InputMode};
use exo_kit::{
    BG, BadgeTone, Btn, Chip, DISABLED_ALPHA, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH,
    GlassBackdrop, IconBtn, ListRow, PAGE_GUTTER, PRESS_SCALE, PRIMARY_FG, RADIUS_CARD,
    RADIUS_PANEL, RADIUS_PILL, RADIUS_SHEET, RADIUS_SMALL, ROW_PRESS_SCALE, SPRING_BASE,
    SPRING_MOVE, SPRING_QUICK, TITLEBAR_HEIGHT, TRANSPARENT, apply_glass_over, art_surface_fill,
    bad, card_border, chip_row, fg_muted, focus_ring_color, glass_panel_fill, glass_plate_fill,
    glass_rim, glass_still_control_fill, good, hairline, hover_fill, icon_back, icon_camera,
    icon_check, icon_chevron_down, icon_chevron_up, icon_close, icon_external, icon_film,
    icon_gallery, icon_info, icon_more_horiz, icon_pause, icon_play, icon_record_dot, icon_replay,
    icon_scissors, icon_settings, icon_star, icon_star_filled, icon_trash, icon_volume,
    icon_volume_off, list_card, modal_card_transition, popover_transition_for, pressed_fill,
    progress_bar_fill, scaled, scrim_fill, selected_fill, slider_range, spinner, status_badge,
    subtle_fill, switch_pill, type_body, type_control, type_label, type_page, type_section,
    type_small, type_title, warn,
};
use exo_rpc::local_time::{LocalDate, iso_to_epoch_secs, to_local_date};
use exo_rpc::{
    ActionResult, CaptureEditReply, CaptureItem, CaptureItemReply, CaptureReelEvent,
    CaptureReelReply, CaptureSendReply, CaptureShrunkEvent, CaptureStatusReply, DiscordChannels,
    DiscordHome, METHOD_CAPTURE_ACT, METHOD_CAPTURE_EDIT, METHOD_CAPTURE_ITEM, METHOD_CAPTURE_REEL,
    METHOD_CAPTURE_REEL_CANCEL, METHOD_CAPTURE_SEND, METHOD_CAPTURE_SETTINGS,
    METHOD_DISCORD_CHANNELS, METHOD_DISCORD_HOME, METHOD_SHELL_PICK_FOLDER, PickFolderReply,
    format_duration_ms,
};
use rune::{
    Align, Cursor, El, Key, KeyEvent, LightboxItem, Phase, ScrollFade, ScrollSpec, Side,
    SpringPair, SurfaceFit, TextEdit, Transition, Tx, col, edit_access, el, lightbox, row, text,
    text_input,
};
use serde_json::json;
use std::collections::HashSet;

const SESSION_GAP_SECS: i64 = 3 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReelPhase {
    #[default]
    Idle,
    Waiting,
    Working,
}

#[derive(Debug, Clone, Default)]
pub struct ReelUiState {
    pub phase: ReelPhase,
    pub percent: f64,
    pub ids: Vec<String>,
    pub message: Option<String>,
    pub can_wait: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SendTarget {
    pub id: String,
    pub name: String,
    pub place: Option<String>,
    pub dm: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SendToDialogState {
    pub open: bool,
    pub item_id: String,
    pub loading: bool,
    pub targets: Option<Vec<SendTarget>>,
    pub query: TextEdit,
    pub picked: Vec<String>,
    pub note: TextEdit,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipEditorTab {
    #[default]
    Trim,
    Export,
}

#[derive(Debug, Clone, Default)]
pub struct CapturesUiState {
    pub list_failed: bool,
    pub filter_favorites: bool,
    pub selection: Option<HashSet<String>>,
    pub bulk_deleting: bool,
    pub sheet_note: Option<String>,
    pub empty_note: Option<String>,
    pub reel: ReelUiState,
    pub viewer_info_open: bool,
    pub viewer_share_open: bool,
    pub viewer_more_open: bool,
    pub viewer_shrinking: bool,
    pub send_dialog: SendToDialogState,
    pub clip_tab: ClipEditorTab,
    pub clip_speed: f32,
    pub clip_loop: bool,
    pub clip_export_busy: Option<String>,
    pub clip_note: Option<(String, bool)>,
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

pub fn format_size_mb_gb(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else {
        format!("{:.1} MB", (bytes as f64 / (1024.0 * 1024.0)).max(0.1))
    }
}

pub fn parse_iso_ymd(iso: &str) -> Option<(i32, u32, u32)> {
    let date = iso.get(..10)?;
    let mut parts = date.split('-');
    let y = parts.next()?.parse::<i32>().ok()?;
    let m = parts.next()?.parse::<u32>().ok()?;
    let d = parts.next()?.parse::<u32>().ok()?;
    Some((y, m, d))
}

pub fn parse_iso_epoch_secs(iso: &str) -> Option<i64> {
    iso_to_epoch_secs(iso)
}

fn month_name(m: u32) -> Option<&'static str> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    MONTHS.get(m.saturating_sub(1) as usize).copied()
}

fn capture_local_date(iso: &str) -> Option<LocalDate> {
    iso_to_epoch_secs(iso).map(to_local_date)
}

fn capture_local_ymd(iso: &str) -> Option<(i32, u32, u32)> {
    capture_local_date(iso)
        .map(|d| (d.year, d.month, d.day))
        .or_else(|| parse_iso_ymd(iso))
}

fn capture_local_day_key(iso: &str) -> String {
    capture_local_ymd(iso)
        .map(|(y, m, d)| format!("{y:04}-{m:02}-{d:02}"))
        .unwrap_or_else(|| "Recent".into())
}

fn capture_local_month_title(iso: &str) -> Option<String> {
    capture_local_ymd(iso).map(|(y, m, _)| month_title(&format!("{y:04}-{m:02}")))
}

fn format_capture_taken(iso: &str) -> String {
    if let Some(ld) = capture_local_date(iso)
        && let Some(month) = month_name(ld.month)
    {
        return format!("{month} {}, {} · {}", ld.day, ld.year, ld.clock_24h());
    }
    iso.get(..16).unwrap_or(iso).replace('T', " ")
}

fn format_capture_day(raw: &str) -> String {
    let Some((y, m, d)) = parse_iso_ymd(raw) else {
        return raw.to_string();
    };
    match month_name(m) {
        Some(month) => format!("{month} {d}, {y}"),
        None => raw.to_string(),
    }
}

pub fn on_this_day_items(
    items: &[CaptureItem],
    now_ymd: (i32, u32, u32),
) -> Vec<(&CaptureItem, i32)> {
    let mut matched: Vec<(&CaptureItem, i32)> = items
        .iter()
        .filter_map(|item| {
            let (y, m, d) = capture_local_ymd(&item.created)?;
            if y < now_ymd.0 && m == now_ymd.1 && d == now_ymd.2 {
                Some((item, now_ymd.0 - y))
            } else {
                None
            }
        })
        .collect();
    matched.sort_by(|a, b| b.0.created.cmp(&a.0.created));
    matched.truncate(6);
    matched
}

pub fn reel_of_game(items: &[&CaptureItem]) -> Vec<String> {
    let mut videos: Vec<&CaptureItem> = items
        .iter()
        .copied()
        .filter(|it| it.kind == "video" && !it.derived)
        .collect();
    videos.sort_by(|a, b| b.created.cmp(&a.created));
    let mut session: Vec<&CaptureItem> = Vec::new();
    for item in videos {
        if let Some(prev) = session.last()
            && let (Some(t_prev), Some(t_cur)) = (
                parse_iso_epoch_secs(&prev.created),
                parse_iso_epoch_secs(&item.created),
            )
            && t_prev - t_cur > SESSION_GAP_SECS
        {
            break;
        }
        session.push(item);
    }
    let starred: Vec<&CaptureItem> = session.iter().copied().filter(|it| it.favourite).collect();
    let picked = if starred.len() >= 2 { starred } else { session };
    if picked.len() >= 2 {
        picked.into_iter().map(|it| it.id.clone()).collect()
    } else {
        Vec::new()
    }
}

pub fn reel_of_picked(items: &[CaptureItem], selected: &HashSet<String>) -> Vec<String> {
    items
        .iter()
        .filter(|it| it.kind == "video" && selected.contains(&it.id))
        .map(|it| it.id.clone())
        .collect()
}

pub fn month_title(ym: &str) -> String {
    let mut parts = ym.split('-');
    let Some(y) = parts.next() else {
        return ym.to_string();
    };
    let month = match parts.next().and_then(|m| m.parse::<u32>().ok()) {
        Some(1) => "January",
        Some(2) => "February",
        Some(3) => "March",
        Some(4) => "April",
        Some(5) => "May",
        Some(6) => "June",
        Some(7) => "July",
        Some(8) => "August",
        Some(9) => "September",
        Some(10) => "October",
        Some(11) => "November",
        Some(12) => "December",
        _ => return ym.to_string(),
    };
    format!("{month} {y}")
}

fn current_ymd() -> (i32, u32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let ld = to_local_date(secs);
    (ld.year, ld.month, ld.day)
}

fn combo_from_key_event(ev: &KeyEvent) -> Option<String> {
    let name = match &ev.key {
        Key::Text(t) if t == " " => "Space".to_string(),
        Key::Text(t) if t.len() == 1 && t.chars().all(|c| c.is_ascii_alphanumeric()) => {
            t.to_ascii_uppercase()
        }
        Key::Command(c) if c.is_ascii_alphanumeric() => c.to_ascii_uppercase().to_string(),
        Key::Function(n) => format!("F{n}"),
        Key::PrintScreen => "PrintScreen".to_string(),
        Key::Insert => "Insert".to_string(),
        Key::Delete => "Delete".to_string(),
        Key::Home => "Home".to_string(),
        Key::End => "End".to_string(),
        Key::PageUp => "PageUp".to_string(),
        Key::PageDown => "PageDown".to_string(),
        Key::Pause => "Pause".to_string(),
        _ => return None,
    };
    let mut parts = Vec::new();
    if ev.mods.ctrl {
        parts.push("Ctrl");
    }
    if ev.mods.alt {
        parts.push("Alt");
    }
    if ev.mods.shift {
        parts.push("Shift");
    }
    parts.push(&name);
    Some(parts.join("+"))
}

impl AppState {
    pub fn apply_capture_shrunk(&mut self, ev: CaptureShrunkEvent) {
        self.media.captures_ui.viewer_shrinking = false;
        if let Some(next_item) = ev.item {
            if let Some(slot) = self
                .media
                .capture_items
                .iter_mut()
                .find(|c| c.id == next_item.id)
            {
                *slot = next_item;
            }
            let msg = format!(
                "Smaller now: {} to {}.",
                format_size_mb_gb(ev.before),
                format_size_mb_gb(ev.after)
            );
            if self.media.open_capture_id.as_deref() == Some(ev.id.as_str()) {
                self.media.viewer_note = Some((msg.clone(), false));
            }
            self.notice = Some(msg);
        } else {
            let msg = ev.message.unwrap_or_else(|| "Left as it was.".into());
            if self.media.open_capture_id.as_deref() == Some(ev.id.as_str()) {
                self.media.viewer_note = Some((msg.clone(), false));
            }
            self.notice = Some(msg);
        }
    }

    pub fn apply_capture_reel_update(&mut self, ev: CaptureReelEvent) {
        match ev.state.as_str() {
            "waiting" => {
                self.media.captures_ui.reel.phase = ReelPhase::Waiting;
                self.media.captures_ui.reel.message = None;
                self.media.captures_ui.reel.can_wait = false;
            }
            "working" => {
                self.media.captures_ui.reel.phase = ReelPhase::Working;
                self.media.captures_ui.reel.percent = ev.percent.clamp(0.0, 100.0);
                self.media.captures_ui.reel.message = None;
                self.media.captures_ui.reel.can_wait = false;
            }
            "done" => {
                self.media.captures_ui.reel.phase = ReelPhase::Idle;
                self.media.captures_ui.reel.percent = 0.0;
                self.media.captures_ui.reel.message = None;
                self.media.captures_ui.reel.can_wait = false;
                if let Some(item) = ev.item {
                    let id = item.id.clone();
                    let name = item.name.clone();
                    self.media.capture_items.retain(|it| it.id != id);
                    self.media.capture_items.insert(0, item);
                    if self.media.captures_open {
                        self.open_capture_item(&id);
                    } else if !name.is_empty() {
                        self.notice = Some(format!("{name} is ready."));
                    }
                }
            }
            "stopped" => {
                self.media.captures_ui.reel.phase = ReelPhase::Idle;
                self.media.captures_ui.reel.percent = 0.0;
                self.media.captures_ui.reel.message = None;
                self.media.captures_ui.reel.can_wait = false;
            }
            "failed" => {
                self.media.captures_ui.reel.phase = ReelPhase::Idle;
                self.media.captures_ui.reel.percent = 0.0;
                self.media.captures_ui.reel.can_wait = ev.wait;
                let msg = ev
                    .message
                    .filter(|m| !m.trim().is_empty())
                    .unwrap_or_else(|| "Exo couldn’t make the reel. Try again.".into());
                self.media.captures_ui.reel.message = Some(msg.clone());
                self.notice = Some(msg);
            }
            _ => {}
        }
    }

    pub fn capture_make_reel(&mut self, ids: Vec<String>, wait: bool) {
        if ids.len() < 2 {
            return;
        }
        self.media.captures_ui.reel.ids = ids.clone();
        self.media.captures_ui.reel.message = None;
        self.media.captures_ui.reel.can_wait = false;
        self.media.captures_ui.selection = None;
        if self.status == HostStatus::Standalone {
            self.media.captures_ui.reel.phase = ReelPhase::Working;
            self.media.captures_ui.reel.percent = 45.0;
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, CaptureReelReply>(
                METHOD_CAPTURE_REEL,
                &json!({ "ids": ids, "wait": wait }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(r) if r.ok => {}
                        Ok(r) => {
                            s.media.captures_ui.reel.can_wait = r.wait;
                            s.media.captures_ui.reel.message =
                                Some(r.message.unwrap_or_else(|| {
                                    "Exo couldn’t make the reel. Try again.".into()
                                }));
                        }
                        Err(_) => {
                            s.media.captures_ui.reel.message =
                                Some("Exo couldn’t make the reel. Try again.".into());
                        }
                    });
                },
            );
        }
    }

    pub fn capture_cancel_reel(&mut self) {
        self.media.captures_ui.reel.phase = ReelPhase::Idle;
        self.media.captures_ui.reel.percent = 0.0;
        self.media.captures_ui.reel.message = None;
        self.media.captures_ui.reel.can_wait = false;
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let Some(rpc) = self.rpc.clone() {
            rpc.call_raw(METHOD_CAPTURE_REEL_CANCEL, &json!({}), |_| {});
        }
    }

    pub fn capture_bulk_delete(&mut self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        self.media.captures_ui.sheet_note = None;
        self.media.captures_ui.bulk_deleting = true;
        if self.status == HostStatus::Standalone {
            self.media.capture_items.retain(|it| !ids.contains(&it.id));
            self.media.captures_ui.selection = None;
            self.media.captures_ui.bulk_deleting = false;
            return;
        }
        let total = ids.len();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let remaining = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(total));
            for id in ids {
                let rem = remaining.clone();
                let h = handle.clone();
                let id_c = id.clone();
                rpc.call::<_, CaptureItemReply>(
                    METHOD_CAPTURE_ITEM,
                    &json!({ "id": id, "action": "delete" }),
                    move |res| {
                        let left = rem.fetch_sub(1, std::sync::atomic::Ordering::SeqCst) - 1;
                        h.update(move |s, _| {
                            match res {
                                Ok(r) if r.ok => {
                                    s.media.capture_items.retain(|it| it.id != id_c);
                                    if let Some(ref mut sel) = s.media.captures_ui.selection {
                                        sel.remove(&id_c);
                                    }
                                }
                                Ok(r) => {
                                    s.media.captures_ui.sheet_note = Some(r.message.unwrap_or_else(
                                        || {
                                            "Windows couldn’t move it to the Recycle Bin. Try again."
                                                .into()
                                        },
                                    ));
                                }
                                Err(_) => {
                                    s.media.captures_ui.sheet_note = Some(
                                        "Windows couldn’t move it to the Recycle Bin. Try again."
                                            .into(),
                                    );
                                }
                            }
                            if left == 0 {
                                s.media.captures_ui.bulk_deleting = false;
                                if s.media.captures_ui.sheet_note.is_none() {
                                    s.media.captures_ui.selection = None;
                                }
                            }
                        });
                    },
                );
            }
        }
        #[cfg(not(windows))]
        let _ = total;
    }

    pub fn capture_viewer_action(&mut self, id: &str, action: &'static str) {
        self.media.captures_ui.viewer_share_open = false;
        self.media.captures_ui.viewer_more_open = false;
        self.media.viewer_note = None;
        if action == "shrink" {
            self.media.captures_ui.viewer_shrinking = true;
            self.media.viewer_note = Some(("Making it smaller…".into(), false));
        }
        if action == "favourite" || action == "unfavourite" {
            let fav = action == "favourite";
            if let Some(item) = self.media.capture_items.iter_mut().find(|c| c.id == id) {
                item.favourite = fav;
            }
        } else if action == "delete" {
            self.media.capture_items.retain(|c| c.id != id);
            if self.media.open_capture_id.as_deref() == Some(id) {
                self.close_capture_item();
            }
        }
        if self.status == HostStatus::Standalone {
            if action == "copy" {
                self.media.viewer_note = Some(("Copied".into(), false));
            }
            return;
        }
        let id_owned = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, CaptureItemReply>(
                METHOD_CAPTURE_ITEM,
                &json!({ "id": id_owned, "action": action }),
                move |res| {
                    handle.update(move |s, _| match res {
                        Ok(r) if r.ok => {
                            if let Some(updated) = r.item
                                && let Some(slot) = s
                                    .media
                                    .capture_items
                                    .iter_mut()
                                    .find(|c| c.id == updated.id)
                            {
                                *slot = updated;
                            }
                            if action == "copy" {
                                s.media.viewer_note = Some(("Copied".into(), false));
                            } else if action == "shrink" {
                                s.media.viewer_note = Some((
                                    r.message.unwrap_or_else(|| "Making it smaller…".into()),
                                    false,
                                ));
                            }
                        }
                        Ok(r) => {
                            if action == "shrink" {
                                s.media.captures_ui.viewer_shrinking = false;
                            }
                            let fallback = match action {
                                "delete" => {
                                    "Windows couldn’t move it to the Recycle Bin. Try again."
                                }
                                "reveal" => "Exo couldn’t open its folder. Try again.",
                                "copy" => "Exo couldn’t copy it. Try again.",
                                "shrink" => "Exo Capture couldn’t make it smaller. Try again.",
                                _ => "Exo Capture didn’t answer. Try again.",
                            };
                            s.media.viewer_note =
                                Some((r.message.unwrap_or_else(|| fallback.into()), true));
                        }
                        Err(_) => {
                            if action == "shrink" {
                                s.media.captures_ui.viewer_shrinking = false;
                            }
                            s.media.viewer_note =
                                Some(("Exo Capture didn’t answer. Try again.".into(), true));
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = id_owned;
    }

    pub fn capture_open_send_dialog(&mut self, item_id: &str) {
        self.media.captures_ui.viewer_share_open = false;
        self.media.captures_ui.send_dialog = SendToDialogState {
            open: true,
            item_id: item_id.to_string(),
            loading: self.status != HostStatus::Standalone,
            targets: if self.status == HostStatus::Standalone {
                Some(vec![
                    SendTarget {
                        id: "dm-1".into(),
                        name: "Alex".into(),
                        place: None,
                        dm: true,
                    },
                    SendTarget {
                        id: "ch-1".into(),
                        name: "clips".into(),
                        place: Some("Squad".into()),
                        dm: false,
                    },
                ])
            } else {
                None
            },
            ..Default::default()
        };
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let rpc_ch = rpc.clone();
            rpc.call::<_, DiscordHome>(METHOD_DISCORD_HOME, &json!({}), move |res| {
                let Ok(home) = res else {
                    handle.update(|s, _| {
                        s.media.captures_ui.send_dialog.loading = false;
                        s.media.captures_ui.send_dialog.targets = Some(Vec::new());
                    });
                    return;
                };
                let dms: Vec<SendTarget> = home
                    .dms
                    .iter()
                    .map(|d| SendTarget {
                        id: d.id.clone(),
                        name: d.name.clone(),
                        place: None,
                        dm: true,
                    })
                    .collect();
                let guilds = home.guilds.clone();
                let h_dms = handle.clone();
                h_dms.update(move |s, _| {
                    s.media.captures_ui.send_dialog.loading = false;
                    s.media.captures_ui.send_dialog.targets = Some(dms);
                });
                for g in guilds {
                    let g_name = g.name.clone();
                    let h_g = handle.clone();
                    rpc_ch.call::<_, DiscordChannels>(
                        METHOD_DISCORD_CHANNELS,
                        &json!({ "guildId": g.id }),
                        move |ch_res| {
                            if let Ok(list) = ch_res {
                                let chs: Vec<SendTarget> = list
                                    .channels
                                    .into_iter()
                                    .filter(|c| c.kind == "text")
                                    .map(|c| SendTarget {
                                        id: c.id,
                                        name: c.name,
                                        place: Some(g_name.clone()),
                                        dm: false,
                                    })
                                    .collect();
                                h_g.update(move |s, _| {
                                    let vec = s
                                        .media
                                        .captures_ui
                                        .send_dialog
                                        .targets
                                        .get_or_insert_with(Vec::new);
                                    vec.extend(chs);
                                });
                            }
                        },
                    );
                }
            });
        }
    }

    pub fn capture_send_to_discord(&mut self) {
        let dlg = &mut self.media.captures_ui.send_dialog;
        if dlg.busy || dlg.picked.is_empty() {
            return;
        }
        let item_id = dlg.item_id.clone();
        let ids = dlg.picked.clone();
        let content = dlg.note.text.trim().to_string();
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| {
                dlg.targets
                    .as_ref()
                    .and_then(|t| t.iter().find(|x| x.id == *id))
                    .map(|t| t.name.clone())
            })
            .collect();
        dlg.busy = true;
        dlg.error = None;

        if self.status == HostStatus::Standalone {
            dlg.busy = false;
            dlg.open = false;
            let msg = if names.is_empty() {
                "Sent.".into()
            } else {
                format!("Sent to {}.", names.join(", "))
            };
            self.media.viewer_note = Some((msg, false));
            return;
        }

        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, CaptureSendReply>(
                METHOD_CAPTURE_SEND,
                &json!({
                    "id": item_id,
                    "channelIds": ids,
                    "content": content,
                    "startMs": 0,
                    "endMs": 0
                }),
                move |res| {
                    handle.update(move |s, _| {
                        s.media.captures_ui.send_dialog.busy = false;
                        match res {
                            Ok(reply) if reply.ok => {
                                if let Some(new_item) = reply.item {
                                    s.media.capture_items.retain(|it| it.id != new_item.id);
                                    s.media.capture_items.insert(0, new_item);
                                }
                                s.media.captures_ui.send_dialog.open = false;
                                let msg = if names.is_empty() {
                                    "Sent.".into()
                                } else {
                                    format!("Sent to {}.", names.join(", "))
                                };
                                s.media.viewer_note = Some((msg, false));
                            }
                            Ok(reply) => {
                                if !reply.sent.is_empty() {
                                    s.media
                                        .captures_ui
                                        .send_dialog
                                        .picked
                                        .retain(|id| !reply.sent.contains(id));
                                }
                                s.media.captures_ui.send_dialog.error =
                                    Some(reply.message.unwrap_or_else(|| {
                                        "Discord didn’t take it. Try again.".into()
                                    }));
                            }
                            Err(_) => {
                                s.media.captures_ui.send_dialog.error =
                                    Some("Discord didn’t take it. Try again.".into());
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (item_id, ids, content, names);
    }

    pub fn capture_step_viewer(&mut self, by: isize) {
        let Some(cur_id) = self.media.open_capture_id.clone() else {
            return;
        };
        let list: Vec<String> = self
            .media
            .capture_items
            .iter()
            .map(|c| c.id.clone())
            .collect();
        let Some(idx) = list.iter().position(|id| id == &cur_id) else {
            return;
        };
        let next = idx as isize + by;
        if next >= 0 && (next as usize) < list.len() {
            let next_id = list[next as usize].clone();
            self.media.snip_editor = None;
            self.media.clip_editor_open = false;
            self.media.viewer_note = None;
            self.open_capture_item(&next_id);
        }
    }

    pub fn capture_save_settings_patch(&mut self, row_key: &'static str, patch: serde_json::Value) {
        self.media.captures_ui.settings_row_error = None;
        self.media.captures_ui.settings_open_choice = None;
        if let Some(ref mut st) = self.media.capture_status
            && let Some(ref mut cfg) = st.settings
        {
            if let Some(v) = patch.get("replayMode").and_then(|v| v.as_str()) {
                cfg.replay_mode = v.to_string();
            }
            if let Some(v) = patch.get("replaySeconds").and_then(|v| v.as_i64()) {
                cfg.replay_seconds = v as i32;
            }

            if let Some(v) = patch.get("callVoices").and_then(|v| v.as_bool()) {
                cfg.call_voices = v;
            }
            if let Some(v) = patch.get("printScreen").and_then(|v| v.as_bool()) {
                cfg.print_screen = v;
            }
            if let Some(v) = patch.get("keepGb").and_then(|v| v.as_i64()) {
                cfg.keep_gb = v as i32;
            }
            if let Some(v) = patch.get("keepDays").and_then(|v| v.as_i64()) {
                cfg.keep_days = v as i32;
            }
            if let Some(v) = patch.get("saveReplayKeys").and_then(|v| v.as_str()) {
                cfg.save_replay_keys = v.to_string();
            }
            if let Some(v) = patch.get("recordKeys").and_then(|v| v.as_str()) {
                cfg.record_keys = v.to_string();
            }
            if let Some(v) = patch.get("snipKeys").and_then(|v| v.as_str()) {
                cfg.snip_keys = v.to_string();
            }
            if let Some(v) = patch.get("folder").and_then(|v| v.as_str()) {
                cfg.folder = v.to_string();
                self.art_base.captures_dir = Some(v.to_string());
            }
        }
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, CaptureStatusReply>(METHOD_CAPTURE_SETTINGS, &patch, move |res| {
                handle.update(move |s, _| match res {
                    Ok(st) => {
                        if !st.ok {
                            s.media.captures_ui.settings_row_error = Some((
                                row_key.into(),
                                st.message
                                    .clone()
                                    .unwrap_or_else(|| "Exo couldn’t save that. Try again.".into()),
                            ));
                        }
                        if let Some(folder) =
                            st.folder.as_deref().filter(|f| !f.is_empty()).or_else(|| {
                                st.settings
                                    .as_ref()
                                    .map(|c| c.folder.as_str())
                                    .filter(|f| !f.is_empty())
                            })
                        {
                            s.art_base.captures_dir = Some(folder.to_string());
                        }
                        if st.settings.is_some() || st.state.is_some() {
                            s.media.capture_status = Some(st);
                        }
                    }
                    Err(_) => {
                        s.media.captures_ui.settings_row_error =
                            Some((row_key.into(), "Exo couldn’t save that. Try again.".into()));
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = row_key;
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

    pub fn capture_clip_export(&mut self, id: &str, preset: &'static str) {
        if self.media.captures_ui.clip_export_busy.is_some() {
            return;
        }
        let dur_ms = self
            .media
            .capture_items
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.duration_ms)
            .unwrap_or(30_000.0);
        let start_ms = (dur_ms * self.media.trim_start_pct as f64).round();
        let end_ms = (dur_ms * self.media.trim_end_pct as f64).round();
        let trimmed = dur_ms > 0.0 && (start_ms > 250.0 || end_ms < dur_ms - 250.0);
        let send_end = if trimmed { end_ms } else { 0.0 };

        self.media.captures_ui.clip_export_busy = Some(preset.into());
        self.media.captures_ui.clip_note = None;

        let saved_msg = match preset {
            "trim" => "Saved the trim as a new clip.",
            "discord" => "Saved a copy for Discord, under 10 MB.",
            "youtube" => "Saved a full-quality copy.",
            "vertical" => "Saved a vertical copy.",
            _ => "Saved copy.",
        };

        if self.status == HostStatus::Standalone {
            self.media.captures_ui.clip_export_busy = None;
            self.media.captures_ui.clip_note = Some((saved_msg.into(), false));
            return;
        }

        let id_owned = id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, CaptureEditReply>(
                METHOD_CAPTURE_EDIT,
                &json!({ "id": id_owned, "preset": preset, "startMs": start_ms, "endMs": send_end }),
                move |res| {
                    handle.update(move |s, _| {
                        s.media.captures_ui.clip_export_busy = None;
                        match res {
                            Ok(r) if r.ok => {
                                s.media.captures_ui.clip_note = Some((saved_msg.into(), false));
                                if let Some(item) = r.item {
                                    s.media.capture_items.retain(|it| it.id != item.id);
                                    s.media.capture_items.insert(0, item);
                                }
                            }
                            Ok(r) => {
                                s.media.captures_ui.clip_note = Some((
                                    r.message.unwrap_or_else(|| {
                                        "Exo Capture couldn’t save the copy. Try again.".into()
                                    }),
                                    true,
                                ));
                            }
                            Err(_) => {
                                s.media.captures_ui.clip_note = Some((
                                    "Exo Capture couldn’t save the copy. Try again.".into(),
                                    true,
                                ));
                            }
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = (id_owned, send_end);
    }

    pub fn set_clip_speed(&mut self, rate: f32) {
        let clamped = if rate.is_finite() && rate > 0.1 {
            rate
        } else {
            1.0
        };
        self.media.captures_ui.clip_speed = clamped;
        if let Some(ref p) = self.media.clip_player {
            p.set_rate(clamped);
        }
    }

    pub fn set_clip_loop(&mut self, looping: bool) {
        self.media.captures_ui.clip_loop = looping;
        if let Some(ref p) = self.media.clip_player {
            p.set_looping(looping);
        }
    }

    pub fn dismiss_captures_layer(&mut self) -> bool {
        if self.media.captures_ui.listening_hotkey.is_some() {
            self.media.captures_ui.listening_hotkey = None;
            return true;
        }
        if !self.media.captures_open {
            return false;
        }
        self.wake_top_bar_from_input();
        if self.media.lightbox.is_open() {
            self.media.lightbox.close();
            return true;
        }
        if let Some(ref mut ed) = self.media.snip_editor {
            if ed.busy {
                return true;
            }
            if ed.confirm_delete {
                ed.confirm_delete = false;
                return true;
            }
            self.close_snip_editor();
            return true;
        }
        if self.media.captures_ui.send_dialog.open {
            if !self.media.captures_ui.send_dialog.busy {
                self.media.captures_ui.send_dialog.open = false;
            }
            return true;
        }
        if self.media.clip_editor_open {
            if self.media.captures_ui.clip_export_busy.is_none() {
                self.media.clip_editor_open = false;
                self.set_clip_speed(1.0);
            }
            return true;
        }
        if self.media.captures_ui.viewer_share_open || self.media.captures_ui.viewer_more_open {
            self.media.captures_ui.viewer_share_open = false;
            self.media.captures_ui.viewer_more_open = false;
            return true;
        }
        if self.media.captures_ui.viewer_info_open {
            self.media.captures_ui.viewer_info_open = false;
            return true;
        }
        if self.media.open_capture_id.is_some() {
            self.close_capture_item();
            return true;
        }
        if self.media.captures_ui.selection.is_some() {
            if !self.media.captures_ui.bulk_deleting {
                self.media.captures_ui.selection = None;
            }
            return true;
        }
        self.close_captures();
        true
    }

    pub fn handle_captures_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if let Some(field) = self.media.captures_ui.listening_hotkey.clone() {
            if ev.key == Key::Escape {
                self.media.captures_ui.listening_hotkey = None;
                return true;
            }
            if let Some(combo) = combo_from_key_event(ev) {
                self.media.captures_ui.listening_hotkey = None;
                let (row_key, patch) = match field.as_str() {
                    "saveReplayKeys" => ("saveReplayKeys", json!({ "saveReplayKeys": combo })),
                    "recordKeys" => ("recordKeys", json!({ "recordKeys": combo })),
                    "snipKeys" => ("snipKeys", json!({ "snipKeys": combo })),
                    _ => return true,
                };
                self.capture_save_settings_patch(row_key, patch);
                return true;
            }
            return true;
        }
        if !self.media.captures_open {
            return false;
        }
        self.wake_top_bar_from_input();
        if self.media.lightbox.is_open() {
            return false;
        }
        if self.media.snip_editor.is_some() {
            return self.handle_snip_editor_key(ev, tx);
        }
        if self.media.captures_ui.send_dialog.open {
            if ev.key == Key::Escape {
                if !self.media.captures_ui.send_dialog.busy {
                    self.media.captures_ui.send_dialog.open = false;
                }
                return true;
            }
            return false;
        }
        if self.media.clip_editor_open {
            if ev.key == Key::Escape {
                if self.media.captures_ui.clip_export_busy.is_none() {
                    self.media.clip_editor_open = false;
                    self.set_clip_speed(1.0);
                }
                return true;
            }
            if matches!(&ev.key, Key::Text(t) if t == " ") {
                self.toggle_clip_play();
                return true;
            }
            if matches!(&ev.key, Key::Text(t) if t == "l" || t == "L") {
                self.set_clip_loop(!self.media.captures_ui.clip_loop);
                return true;
            }
            if matches!(&ev.key, Key::Text(t) if t == "[" || t == "]") {
                let speeds = [0.5_f32, 1.0, 2.0];
                let cur = speeds
                    .iter()
                    .position(|&v| (v - self.media.captures_ui.clip_speed).abs() < 0.05)
                    .unwrap_or(1);
                let next = if matches!(&ev.key, Key::Text(t) if t == "[") {
                    cur.saturating_sub(1)
                } else {
                    (cur + 1).min(speeds.len() - 1)
                };
                self.set_clip_speed(speeds[next]);
                return true;
            }
            return false;
        }
        if self.media.captures_ui.viewer_share_open || self.media.captures_ui.viewer_more_open {
            match ev.key {
                Key::Escape => {
                    self.media.captures_ui.viewer_share_open = false;
                    self.media.captures_ui.viewer_more_open = false;
                    return true;
                }
                Key::Left | Key::Right => return true,
                _ => return false,
            }
        }
        if self.media.open_capture_id.is_some() {
            match ev.key {
                Key::Escape => {
                    if self.media.captures_ui.viewer_info_open {
                        self.media.captures_ui.viewer_info_open = false;
                    } else {
                        self.close_capture_item();
                    }
                    return true;
                }
                Key::Left => {
                    self.capture_step_viewer(-1);
                    return true;
                }
                Key::Right => {
                    self.capture_step_viewer(1);
                    return true;
                }
                Key::Text(ref t) if t == " " => {
                    self.toggle_clip_play();
                    return true;
                }
                _ => {}
            }
        }
        if ev.key == Key::Escape {
            if self.media.captures_ui.selection.is_some() {
                if !self.media.captures_ui.bulk_deleting {
                    self.media.captures_ui.selection = None;
                }
                return true;
            }
            self.close_captures();
            return true;
        }
        false
    }
}

fn popover_row(
    key: &str,
    label: &str,
    icon: El,
    hint: Option<String>,
    disabled: bool,
    gamepad_focus: bool,
) -> El {
    let mut r = row()
        .key(key)
        .role("menuitem")
        .label(label)
        .disabled(disabled)
        .focusable(!disabled)
        .hit()
        .cursor(if disabled {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .w_full()
        .min_h(38.0)
        .px(12.0)
        .gap(10.0)
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .center_y()
        .fill(TRANSPARENT)
        .motion(SPRING_QUICK);
    if !disabled {
        r = r
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .hover(hover_fill())
            .focus_fill(selected_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .focus_ring(
                if gamepad_focus { 2.0 } else { FOCUS_RING_WIDTH },
                if gamepad_focus {
                    3.0
                } else {
                    FOCUS_RING_OFFSET
                },
                if gamepad_focus {
                    FG
                } else {
                    focus_ring_color()
                },
            );
    } else {
        r = r.opacity(DISABLED_ALPHA);
    }
    r = r.child(icon).child(
        text(label)
            .font(type_control())
            .color(FG)
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
    );
    if let Some(h) = hint
        && !h.is_empty()
    {
        r = r.child(
            text(h)
                .font(type_small().features("'tnum' 1"))
                .color(fg_muted()),
        );
    }
    r
}

pub fn popover_layers(s: &AppState) -> Vec<El> {
    let status = s.media.capture_status.as_ref();
    let live = status.and_then(|st| st.state.as_ref());
    let cfg = status.and_then(|st| st.settings.as_ref());
    let present = live.map_or(status.is_none_or(|st| st.present), |l| l.present);
    let buffering = live.is_some_and(|l| l.buffering || l.replay);
    let recording = live.is_some_and(|l| l.recording);
    let gamepad_focus = s.input_mode == InputMode::Gamepad;

    let replay_hint = cfg
        .map(|c| keys_label(&c.save_replay_keys))
        .filter(|k| !k.is_empty())
        .or_else(|| Some("Ctrl + Alt + F10".into()));
    let record_hint = cfg
        .map(|c| keys_label(&c.record_keys))
        .filter(|k| !k.is_empty())
        .or_else(|| Some("Ctrl + Alt + F9".into()));
    let snip_hint = cfg
        .map(|c| keys_label(&c.snip_keys))
        .filter(|k| !k.is_empty())
        .or_else(|| Some("Ctrl + Alt + F8".into()));

    let anchor_key = if recording {
        "top-capture-rec"
    } else {
        "top-capture-btn"
    };

    let mut menu = apply_glass_over(
        col()
            .key("capture-popover-menu")
            .min_w(scaled(264.0))
            .radius(RADIUS_CARD)
            .continuous_corners()
            .clip_rounded(RADIUS_CARD)
            .hit()
            .cursor(Cursor::Default),
        ExoGlass::Menu,
        crate::shell::top_bar_backdrop(s),
    )
    .raise()
    .transition(popover_transition_for(Side::Bottom, Align::End))
    .role("menu")
    .label("Capture")
    .focus_group()
    .modal(true, |s: &mut AppState| s.capture_menu_open = false)
    .modal_live(["top-bar"])
    .focus_return(anchor_key)
    .anchored_fit(anchor_key, Side::Bottom, Align::End, 7.0)
    .padding(8.0)
    .gap(2.0);

    if present {
        let replay_row = popover_row(
            "cap-menu-replay",
            "Save replay",
            icon_replay(16.0, FG),
            replay_hint,
            !buffering,
            gamepad_focus,
        );
        let replay_row = if buffering {
            replay_row.on_press(|s: &mut AppState| {
                s.capture_menu_open = false;
                s.capture_act("saveReplay");
            })
        } else {
            replay_row
        };
        let divider = el().w_full().h(1.0).my(4.0).fill(hairline());
        menu = menu
            .child(replay_row)
            .child(
                popover_row(
                    "cap-menu-record",
                    if recording {
                        "Stop recording"
                    } else {
                        "Record"
                    },
                    icon_record_dot(16.0, if recording { bad() } else { FG }),
                    record_hint,
                    false,
                    gamepad_focus,
                )
                .on_press(|s: &mut AppState| {
                    s.capture_menu_open = false;
                    s.capture_act("record");
                }),
            )
            .child(
                popover_row(
                    "cap-menu-snip",
                    "Snip",
                    icon_scissors(16.0, FG),
                    snip_hint,
                    false,
                    gamepad_focus,
                )
                .on_press(|s: &mut AppState| {
                    s.capture_menu_open = false;
                    s.capture_act("snip");
                }),
            )
            .child(divider)
            .child(
                popover_row(
                    "cap-menu-captures",
                    "Captures",
                    icon_gallery(16.0, FG),
                    None,
                    false,
                    gamepad_focus,
                )
                .on_press(|s: &mut AppState| {
                    s.capture_menu_open = false;
                    s.open_captures(None);
                }),
            );
    } else {
        menu = menu.child(
            popover_row(
                "cap-menu-captures",
                "Captures",
                icon_gallery(16.0, FG),
                None,
                false,
                gamepad_focus,
            )
            .on_press(|s: &mut AppState| {
                s.capture_menu_open = false;
                s.open_captures(None);
            }),
        );
    }

    vec![menu]
}

fn clip_card(item: &CaptureItem, s: &AppState, scale: f32, badge: Option<String>) -> El {
    let thumb = item
        .thumb
        .as_deref()
        .filter(|u| !u.is_empty())
        .and_then(|u| s.capture_thumb_image(u, scale))
        .filter(|img| img.is_ready() && img.error().is_none())
        .or_else(|| {
            (item.kind == "image" && !item.url.is_empty())
                .then_some(item.url.as_str())
                .filter(|u| item.thumb.as_deref() != Some(*u))
                .and_then(|u| s.capture_thumb_image(u, scale))
                .filter(|img| img.is_ready() && img.error().is_none())
        });
    let selecting = s.media.captures_ui.selection.as_ref();
    let is_selected = selecting.is_some_and(|set| set.contains(&item.id));

    let placeholder = el()
        .key(format!("cap-card-placeholder-{}", item.id))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(subtle_fill())
        .center()
        .child(if item.kind == "video" {
            icon_film(24.0, fg_muted())
        } else {
            icon_camera(24.0, fg_muted())
        });

    let mut preview = el()
        .w_full()
        .aspect_ratio(16.0 / 9.0)
        .radius(RADIUS_SMALL)
        .clip_rounded(RADIUS_SMALL)
        .fill(art_surface_fill())
        .border(1.0, card_border());
    if let Some(img) = thumb {
        preview = preview.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(img.pixels(), SurfaceFit::Fill),
        );
    } else {
        preview = preview.child(placeholder);
    }

    let mut overlay = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    if let Some(b) = badge {
        overlay = overlay.child(
            el().pin(Some(6.0), Some(6.0), None, None)
                .px(8.0)
                .py(2.0)
                .radius(RADIUS_PILL)
                .fill(glass_plate_fill())
                .child(text(b).font(type_label()).color(FG)),
        );
    }
    if selecting.is_some() {
        overlay = overlay.child(
            el().pin(Some(6.0), None, None, Some(6.0))
                .size(22.0, 22.0)
                .radius(RADIUS_PILL)
                .fill(if is_selected { FG } else { glass_plate_fill() })
                .border(1.0, glass_rim())
                .center()
                .children(is_selected.then(|| icon_check(12.0, PRIMARY_FG))),
        );
    } else if item.favourite {
        let id_fav = item.id.clone();
        overlay = overlay.child(
            row().pin(Some(6.0), None, None, Some(6.0)).gap(4.0).child(
                el().key(format!("cap-card-fav-{}", item.id))
                    .role("button")
                    .label("Remove from favorites")
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .hit()
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .size(24.0, 24.0)
                    .radius(RADIUS_PILL)
                    .fill(glass_plate_fill())
                    .hover(glass_panel_fill())
                    .hover_alone()
                    .press(BG)
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .motion(SPRING_QUICK)
                    .center()
                    .on_press(move |s: &mut AppState| {
                        s.capture_viewer_action(&id_fav, "unfavourite");
                    })
                    .child(icon_star_filled(12.0, warn())),
            ),
        );
    }
    if let Some(dur) = item.duration_ms {
        overlay = overlay.child(
            el().pin(None, None, Some(6.0), Some(6.0))
                .px(6.0)
                .py(2.0)
                .radius(RADIUS_PILL)
                .fill(glass_plate_fill())
                .child(text(format_duration_ms(dur)).font(type_label()).color(FG)),
        );
    }

    let id = item.id.clone();
    let mut card = el()
        .key(format!("cap-card-{}", item.id))
        .role("button")
        .label(item.name.clone())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .hover_group()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .grow(1.0)
        .min_w(0.0)
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .fill(TRANSPARENT)
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_MOVE)
        .on_press(move |s: &mut AppState| {
            if let Some(ref mut set) = s.media.captures_ui.selection {
                if !set.remove(&id) {
                    set.insert(id.clone());
                }
            } else {
                s.media.viewer_note = None;
                s.media.clip_editor_open = false;
                s.media.snip_editor = None;
                s.open_capture_item(&id);
            }
        });
    if selecting.is_some() {
        card = card.checked(is_selected);
    }
    if is_selected {
        card = card.outline(2.0, 2.0, FG);
    }
    let hover_sheen = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .fill(hover_fill())
        .border(1.0, FG.alpha(0.18))
        .group_opacity(0.0, 1.0)
        .inert();
    card.child(preview.child(hover_sheen).child(overlay))
}

fn send_to_dialog_overlay(s: &AppState) -> Option<El> {
    let dlg = &s.media.captures_ui.send_dialog;
    if !dlg.open {
        return None;
    }
    let w_room = if s.chrome.top_bar_width > 0.0 {
        (s.chrome.top_bar_width - 2.0 * PAGE_GUTTER).max(300.0)
    } else {
        f32::MAX
    };
    let h_room = if s.chrome.window_height > 0.0 {
        (s.chrome.window_height - TITLEBAR_HEIGHT - 2.0 * PAGE_GUTTER).max(260.0)
    } else {
        f32::MAX
    };
    let card_w = scaled(440.0).min(w_room);
    let list_max_h = scaled(260.0).min((h_room - scaled(220.0)).max(120.0));

    let q = dlg.query.text.trim().to_lowercase();
    let targets = dlg.targets.as_deref();
    let shown: Vec<&SendTarget> = targets
        .unwrap_or(&[])
        .iter()
        .filter(|t| {
            q.is_empty()
                || t.name.to_lowercase().contains(&q)
                || t.place
                    .as_deref()
                    .is_some_and(|p| p.to_lowercase().contains(&q))
        })
        .take(60)
        .collect();

    let mut list = col()
        .key("cap-send-list")
        .role("listbox")
        .label("Conversations")
        .w_full()
        .min_h(scaled(120.0).min(list_max_h))
        .max_h(list_max_h)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(18.0)));

    if targets.is_none() || dlg.loading {
        list = list.child(
            row()
                .w_full()
                .py(12.0)
                .gap(8.0)
                .center_y()
                .child(spinner("cap-send-spinner", 14.0, fg_muted()))
                .child(
                    text("Loading conversations…")
                        .font(type_small())
                        .color(fg_muted()),
                ),
        );
    } else if targets.is_some_and(|t| t.is_empty()) {
        list = list.child(
            text("Nowhere to send to. Sign in to Discord in Exo first.")
                .font(type_small())
                .color(fg_muted())
                .wrap(),
        );
    } else if shown.is_empty() {
        list = list.child(
            text("No matching conversations")
                .font(type_small())
                .color(fg_muted())
                .wrap(),
        );
    } else {
        for t in shown {
            let on = dlg.picked.contains(&t.id);
            let tid = t.id.clone();
            let title_text = if t.dm {
                t.name.clone()
            } else {
                format!("#{}", t.name)
            };
            let row_label = match t.place.as_deref() {
                Some(place) if !place.is_empty() => format!("{title_text}, {place}"),
                _ => title_text.clone(),
            };
            list = list.child(
                row()
                    .key(format!("cap-send-row-{}", t.id))
                    .role("option")
                    .label(row_label)
                    .checked(on)
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .hit()
                    .press_on_down()
                    .press_scale(ROW_PRESS_SCALE)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .px(10.0)
                    .py(8.0)
                    .gap(8.0)
                    .radius(RADIUS_SMALL)
                    .fill(if on { selected_fill() } else { TRANSPARENT })
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .motion(SPRING_QUICK)
                    .justify_between()
                    .center_y()
                    .on_press(move |s: &mut AppState| {
                        let picked = &mut s.media.captures_ui.send_dialog.picked;
                        if let Some(pos) = picked.iter().position(|x| x == &tid) {
                            picked.remove(pos);
                        } else if picked.len() < 5 {
                            picked.push(tid.clone());
                        }
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .child(text(title_text).font(type_body()).color(FG).truncate())
                            .children(t.place.as_ref().map(|p| {
                                text(p.clone())
                                    .font(type_small())
                                    .color(fg_muted())
                                    .truncate()
                            })),
                    )
                    .child(
                        el().size(18.0, 18.0)
                            .radius(4.0)
                            .fill(if on {
                                good()
                            } else {
                                glass_still_control_fill()
                            })
                            .border(1.0, card_border())
                            .center()
                            .children(on.then(|| icon_check(11.0, PRIMARY_FG))),
                    ),
            );
        }
    }

    let send_label = if dlg.picked.len() > 1 {
        format!("Send to {}", dlg.picked.len())
    } else {
        "Send".into()
    };

    let card = apply_glass_over(
        col()
            .key("cap-send-modal")
            .role("dialog")
            .label("Send to")
            .w(card_w)
            .max_h(h_room)
            .padding(20.0)
            .gap(12.0)
            .radius(RADIUS_SHEET)
            .continuous_corners()
            .clip_rounded(RADIUS_SHEET)
            .hit()
            .cursor(Cursor::Default),
        ExoGlass::Sheet,
        GlassBackdrop::Black,
    )
    .transition(modal_card_transition())
    .focus_return("cap-viewer-share")
    .child(text("Send to").font(type_title()).color(FG))
    .child(
        row()
            .w_full()
            .h(34.0)
            .px(10.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(glass_still_control_fill())
            .border(1.0, card_border())
            .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .child(
                text_input(&dlg.query, type_body())
                    .key("cap-send-search")
                    .label("Search conversations")
                    .autofocus()
                    .single_line()
                    .grow(1.0)
                    .color(FG)
                    .placeholder("Search", fg_muted())
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.media.captures_ui.send_dialog.query
                    })),
            ),
    )
    .child(exo_kit::ExoScrollBar::amoled_scroll_bar(list))
    .child(
        row()
            .w_full()
            .h(34.0)
            .px(10.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(glass_still_control_fill())
            .border(1.0, card_border())
            .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .child(
                text_input(&dlg.note, type_body())
                    .key("cap-send-note")
                    .label("Optional message")
                    .single_line()
                    .grow(1.0)
                    .color(FG)
                    .placeholder("Add an optional message", fg_muted())
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.media.captures_ui.send_dialog.note
                    }))
                    .on_submit(|s: &mut AppState, _| s.capture_send_to_discord()),
            ),
    )
    .children(dlg.error.as_ref().map(|err| {
        text(err.clone())
            .font(type_small())
            .color(bad())
            .w_full()
            .wrap()
    }))
    .child(
        row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(
                Btn::secondary("cap-send-cancel", "Cancel")
                    .disabled(dlg.busy)
                    .on_press(|s: &mut AppState| {
                        s.media.captures_ui.send_dialog.open = false;
                    }),
            )
            .child(
                Btn::primary("cap-send-go", send_label)
                    .disabled(dlg.picked.is_empty())
                    .busy(dlg.busy)
                    .on_press(|s: &mut AppState| s.capture_send_to_discord()),
            ),
    );

    let card = if dlg.busy {
        card.modal_trap()
            .modal_live(["top-bar"])
            .modal_scrim(scrim_fill())
    } else {
        card.modal(true, |s: &mut AppState| {
            s.media.captures_ui.send_dialog.open = false;
        })
        .modal_live(["top-bar"])
        .modal_scrim(scrim_fill())
    };

    Some(
        el().key("cap-send-scrim")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .padding(PAGE_GUTTER)
            .center()
            .transition(Transition::none())
            .child(card),
    )
}

fn clip_editor_view(s: &AppState, item: &CaptureItem) -> El {
    let dur_ms = item.duration_ms.unwrap_or(30_000.0).max(1000.0);
    let start_pct = s.media.trim_start_pct.clamp(0.0, 0.97);
    let end_pct = s.media.trim_end_pct.clamp((start_pct + 0.03).min(1.0), 1.0);
    let start_ms = dur_ms * start_pct as f64;
    let end_ms = dur_ms * end_pct as f64;
    let kept_ms = (end_ms - start_ms).max(0.0);
    let trimmed = start_ms > 250.0 || end_ms < dur_ms - 250.0;
    let ui = &s.media.captures_ui;
    let busy = ui.clip_export_busy.is_some();
    let speed = if ui.clip_speed > 0.1 {
        ui.clip_speed
    } else {
        1.0
    };

    let id_trim = item.id.clone();
    let top_bar = row()
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
        .child(
            Btn::secondary("clip-ed-revert", "Revert")
                .disabled(!trimmed || busy)
                .on_press(|s: &mut AppState| {
                    s.media.trim_start_pct = 0.0;
                    s.media.trim_end_pct = 1.0;
                    s.set_clip_speed(1.0);
                    s.set_clip_loop(false);
                }),
        )
        .child(el().grow(1.0))
        .child(
            Btn::secondary("clip-ed-cancel", "Cancel")
                .disabled(busy)
                .on_press(|s: &mut AppState| {
                    s.media.clip_editor_open = false;
                    s.set_clip_speed(1.0);
                }),
        )
        .child(
            Btn::primary(
                "clip-ed-save",
                if ui.clip_export_busy.as_deref() == Some("trim") {
                    "Saving…"
                } else {
                    "Save trim"
                },
            )
            .disabled(!trimmed)
            .busy(busy)
            .on_press(move |s: &mut AppState| s.capture_clip_export(&id_trim, "trim")),
        );

    let video_cursor = if s.top_bar_hides_video_cursor() {
        Cursor::Hidden
    } else {
        Cursor::Default
    };
    let stage = if let Some(ref player) = s.media.clip_player {
        el().key("clip-ed-video")
            .hit()
            .cursor(video_cursor)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .radius(RADIUS_PANEL)
            .clip_rounded(RADIUS_PANEL)
            .fill(BG)
            .border(1.0, card_border())
            .video(player, SurfaceFit::Fit)
    } else {
        el().key("clip-ed-video")
            .hit()
            .cursor(video_cursor)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .radius(RADIUS_PANEL)
            .fill(art_surface_fill())
            .border(1.0, card_border())
            .center()
            .child(icon_film(40.0, fg_muted()))
    };

    let kept_frac = (end_pct - start_pct).max(0.03);
    let right_frac = (1.0 - end_pct).max(0.0);
    let start_handle = slider_range(
        el().key("clip-trim-start")
            .role("slider")
            .label("Trim start")
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .w(10.0)
            .h_full()
            .fill(FG)
            .radius(2.0)
            .center()
            .child(el().size(2.0, 14.0).radius(1.0).fill(PRIMARY_FG)),
        f64::from(start_pct),
        0.0,
        f64::from((end_pct - 0.03).max(0.0)),
        0.02,
        true,
        |s: &mut AppState, v| {
            s.media.trim_start_pct = (v as f32).clamp(0.0, (s.media.trim_end_pct - 0.03).max(0.0));
        },
    );
    let end_handle = slider_range(
        el().key("clip-trim-end")
            .role("slider")
            .label("Trim end")
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .w(10.0)
            .h_full()
            .fill(FG)
            .radius(2.0)
            .center()
            .child(el().size(2.0, 14.0).radius(1.0).fill(PRIMARY_FG)),
        f64::from(end_pct),
        f64::from((start_pct + 0.03).min(1.0)),
        1.0,
        0.02,
        true,
        |s: &mut AppState, v| {
            s.media.trim_end_pct = (v as f32).clamp((s.media.trim_start_pct + 0.03).min(1.0), 1.0);
        },
    );

    let trim_strip = row()
        .key("clip-trim-bar")
        .role("group")
        .label("Trim range")
        .w_full()
        .max_w(scaled(720.0))
        .h(36.0)
        .radius(RADIUS_SMALL)
        .clip_rounded(RADIUS_SMALL)
        .fill(glass_still_control_fill())
        .border(1.0, card_border())
        .cursor(Cursor::Grab)
        .hit()
        .on_drag(move |s: &mut AppState, d, _| {
            let ratio = (d.x / d.w.max(1.0)).clamp(0.0, 1.0);
            match d.phase {
                Phase::Down => {
                    let dist_start = (ratio - s.media.trim_start_pct).abs();
                    let dist_end = (ratio - s.media.trim_end_pct).abs();
                    d.data = if dist_start <= dist_end { 0.0 } else { 1.0 };
                }
                Phase::Move | Phase::Up if !d.cancelled() => {
                    if d.data < 0.5 {
                        s.media.trim_start_pct = ratio.min((s.media.trim_end_pct - 0.03).max(0.0));
                    } else {
                        s.media.trim_end_pct = ratio.max((s.media.trim_start_pct + 0.03).min(1.0));
                    }
                }
                _ => {}
            }
        })
        .child(el().w_frac(start_pct).h_full().fill(scrim_fill()).inert())
        .child(
            row()
                .w_frac(kept_frac)
                .min_w(24.0)
                .h_full()
                .radius(4.0)
                .border(2.0, FG)
                .justify_between()
                .center_y()
                .child(start_handle)
                .child(end_handle),
        )
        .child(el().w_frac(right_frac).h_full().fill(scrim_fill()).inert());

    let transport = row()
        .gap(8.0)
        .center_y()
        .child(
            Btn::secondary(
                "clip-ed-play",
                if s.media.clip_playing {
                    "Pause clip"
                } else {
                    "Play clip"
                },
            )
            .icon(if s.media.clip_playing {
                icon_pause(14.0, FG)
            } else {
                icon_play(14.0, FG)
            })
            .on_press(|s: &mut AppState| s.toggle_clip_play()),
        )
        .child(
            Btn::secondary(
                "clip-ed-mute",
                if s.media.clip_muted {
                    "Unmute clip"
                } else {
                    "Mute clip"
                },
            )
            .icon(if s.media.clip_muted {
                icon_volume_off(14.0, FG)
            } else {
                icon_volume(14.0, FG)
            })
            .checked(s.media.clip_muted)
            .on_press(|s: &mut AppState| s.toggle_clip_mute()),
        )
        .child(
            text(format!(
                "{} – {} ({})",
                format_duration_ms(start_ms),
                format_duration_ms(end_ms),
                format_duration_ms(dur_ms)
            ))
            .font(type_small())
            .color(fg_muted()),
        );

    let left_col = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .padding(16.0)
        .gap(12.0)
        .items_center()
        .child(stage)
        .child(trim_strip)
        .child(transport);

    let tabs = chip_row([
        Chip::new("clip-tab-trim", "Trim", ui.clip_tab == ClipEditorTab::Trim)
            .on_press(|s: &mut AppState| s.media.captures_ui.clip_tab = ClipEditorTab::Trim),
        Chip::new(
            "clip-tab-export",
            "Export",
            ui.clip_tab == ClipEditorTab::Export,
        )
        .on_press(|s: &mut AppState| s.media.captures_ui.clip_tab = ClipEditorTab::Export),
    ]);

    let mut panel = col().w_full().gap(12.0);
    if ui.clip_tab == ClipEditorTab::Trim {
        let speeds = chip_row(
            [(0.5_f32, "0.5×"), (1.0, "1×"), (2.0, "2×")]
                .into_iter()
                .map(|(rate, lbl)| {
                    Chip::new(format!("clip-spd-{lbl}"), lbl, (speed - rate).abs() < 0.05)
                        .role("button")
                        .on_press(move |s: &mut AppState| s.set_clip_speed(rate))
                }),
        );
        panel = panel
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text("Kept").font(type_small()).color(fg_muted()))
                    .child(
                        text(format!(
                            "{} of {}",
                            format_duration_ms(kept_ms),
                            format_duration_ms(dur_ms)
                        ))
                        .font(type_body().features("'tnum' 1"))
                        .color(FG),
                    ),
            )
            .child(
                text(
                    "Drag the ends of the strip, or focus a handle and use the arrow keys. Save keeps the trim as a new clip; the original stays.",
                )
                .font(type_small())
                .color(fg_muted())
                .w_full()
                .wrap(),
            )
            .child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(text("Preview speed").font(type_small()).color(fg_muted()))
                    .child(speeds),
            )
            .child(
                row().child(
                    Chip::new("clip-loop", "Loop preview", ui.clip_loop)
                        .role("button")
                        .on_press(|s: &mut AppState| {
                            s.set_clip_loop(!s.media.captures_ui.clip_loop)
                        }),
                ),
            )
            .child(
                text("Speed and loop are for preview only.")
                    .font(type_small())
                    .color(fg_muted())
                    .w_full()
                    .wrap(),
            );
    } else {
        let preset_rows: Vec<El> = [
            ("discord", "Discord", "Under 10 MB"),
            ("youtube", "16:9", "Full quality"),
            ("vertical", "9:16", "Shorts and Reels"),
        ]
        .into_iter()
        .map(|(preset, label, detail)| {
            let cid = item.id.clone();
            let this_busy = ui.clip_export_busy.as_deref() == Some(preset);
            ListRow::new(label)
                .detail(Some(detail))
                .control(
                    Btn::secondary(
                        format!("clip-exp-{preset}"),
                        if this_busy { "Saving…" } else { "Save copy" },
                    )
                    .compact()
                    .disabled(busy && !this_busy)
                    .busy(this_busy)
                    .on_press(move |s: &mut AppState| s.capture_clip_export(&cid, preset)),
                )
                .build()
        })
        .collect();
        panel = panel.child(list_card(None, None, preset_rows)).child(
            text(if trimmed {
                format!("A copy of the {} you kept.", format_duration_ms(kept_ms))
            } else {
                "A copy of the whole clip; trim it first to keep less.".into()
            })
            .font(type_small())
            .color(fg_muted())
            .w_full()
            .wrap(),
        );
    }

    if let Some((ref msg, is_bad)) = ui.clip_note {
        panel = panel.child(
            text(msg.clone())
                .font(type_small())
                .color(if is_bad { bad() } else { good() })
                .w_full()
                .wrap(),
        );
    }

    let inspector = exo_kit::ExoScrollBar::amoled_scroll_bar(
        col()
            .key("clip-ed-inspector")
            .w(scaled(300.0).min(340.0))
            .h_full()
            .min_h(0.0)
            .padding(16.0)
            .gap(16.0)
            .border_sides([0.0, 0.0, 0.0, 1.0], hairline())
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(20.0)))
            .child(tabs)
            .child(panel),
    );

    col()
        .key("clip-editor-root")
        .w_full()
        .h_full()
        .child(top_bar)
        .child(
            row()
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .child(left_col)
                .child(inspector),
        )
}

fn viewer_view(s: &AppState, item: &CaptureItem, scale: f32) -> El {
    if item.kind == "image" && s.media.snip_editor.is_some() {
        return snip_editor::view(s, item);
    }
    if item.kind == "video" && s.media.clip_editor_open {
        return clip_editor_view(s, item);
    }

    let ui = &s.media.captures_ui;
    let busy = ui.send_dialog.open || ui.viewer_shrinking;
    let id_edit = item.id.clone();
    let id_fav = item.id.clone();
    let id_del = item.id.clone();
    let is_img = item.kind == "image";
    let is_fav = item.favourite;

    let info_btn = if ui.viewer_info_open {
        IconBtn::primary("cap-viewer-info", "Info", icon_info(14.0, PRIMARY_FG))
    } else {
        IconBtn::secondary("cap-viewer-info", "Info", icon_info(14.0, FG))
    }
    .checked(ui.viewer_info_open)
    .on_press(|s: &mut AppState| {
        s.media.captures_ui.viewer_info_open = !s.media.captures_ui.viewer_info_open;
    });

    let bar = row()
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
        .child(
            Btn::secondary("cap-viewer-back", "Back to captures")
                .icon(icon_back(14.0, FG))
                .on_press(|s: &mut AppState| s.close_capture_item()),
        )
        .child(
            col()
                .gap(2.0)
                .min_w(0.0)
                .child(
                    text(item.game.clone())
                        .font(type_section())
                        .color(FG)
                        .truncate(),
                )
                .child(
                    text(format_capture_taken(&item.created))
                        .font(type_small())
                        .color(fg_muted()),
                ),
        )
        .child(el().grow(1.0))
        .child(
            Btn::primary(
                if is_img {
                    "cap-viewer-edit"
                } else {
                    "cap-trim-go"
                },
                "Edit",
            )
            .icon(icon_scissors(14.0, PRIMARY_FG))
            .on_press(move |s: &mut AppState| {
                if is_img {
                    s.open_snip_editor(&id_edit);
                } else {
                    s.media.captures_ui.clip_note = None;
                    s.set_clip_speed(1.0);
                    s.media.clip_editor_open = true;
                }
            }),
        )
        .child(
            Btn::secondary("cap-viewer-share", "Share")
                .icon(icon_external(14.0, FG))
                .disabled(busy)
                .expanded(ui.viewer_share_open)
                .on_press(|s: &mut AppState| {
                    s.media.captures_ui.viewer_share_open = !s.media.captures_ui.viewer_share_open;
                    s.media.captures_ui.viewer_more_open = false;
                }),
        )
        .child(
            IconBtn::secondary(
                "cap-viewer-fav",
                if is_fav {
                    "Remove from favorites"
                } else {
                    "Add to favorites"
                },
                if is_fav {
                    icon_star_filled(14.0, warn())
                } else {
                    icon_star(14.0, FG)
                },
            )
            .checked(is_fav)
            .on_press(move |s: &mut AppState| {
                s.capture_viewer_action(&id_fav, if is_fav { "unfavourite" } else { "favourite" });
            }),
        )
        .child(info_btn)
        .child(
            IconBtn::danger("cap-viewer-del", "Delete capture", icon_trash(14.0, bad()))
                .on_press(move |s: &mut AppState| s.capture_viewer_action(&id_del, "delete")),
        )
        .child(
            IconBtn::secondary(
                "cap-viewer-more",
                "Open capture options",
                icon_more_horiz(16.0, FG),
            )
            .disabled(busy)
            .expanded(ui.viewer_more_open)
            .on_press(|s: &mut AppState| {
                s.media.captures_ui.viewer_more_open = !s.media.captures_ui.viewer_more_open;
                s.media.captures_ui.viewer_share_open = false;
            }),
        );

    let stage = if item.kind == "video" {
        let video_cursor = if s.top_bar_hides_video_cursor() {
            Cursor::Hidden
        } else {
            Cursor::Default
        };
        if let Some(ref player) = s.media.clip_player {
            col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .padding(16.0)
                .gap(10.0)
                .items_center()
                .child(
                    el().key("cap-viewer-video")
                        .hit()
                        .cursor(video_cursor)
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .radius(RADIUS_PANEL)
                        .clip_rounded(RADIUS_PANEL)
                        .fill(BG)
                        .border(1.0, card_border())
                        .video(player, SurfaceFit::Fit),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(
                            Btn::secondary(
                                "cap-play-toggle",
                                if s.media.clip_playing {
                                    "Pause clip"
                                } else {
                                    "Play clip"
                                },
                            )
                            .icon(if s.media.clip_playing {
                                icon_pause(14.0, FG)
                            } else {
                                icon_play(14.0, FG)
                            })
                            .on_press(|s: &mut AppState| s.toggle_clip_play()),
                        )
                        .child(
                            Btn::secondary(
                                "cap-mute-toggle",
                                if s.media.clip_muted {
                                    "Unmute clip"
                                } else {
                                    "Mute clip"
                                },
                            )
                            .icon(if s.media.clip_muted {
                                icon_volume_off(14.0, FG)
                            } else {
                                icon_volume(14.0, FG)
                            })
                            .checked(s.media.clip_muted)
                            .on_press(|s: &mut AppState| s.toggle_clip_mute()),
                        ),
                )
        } else {
            el().grow(1.0).min_w(0.0).h_full().padding(16.0).child(
                el().key("cap-viewer-video")
                    .hit()
                    .cursor(video_cursor)
                    .w_full()
                    .h_full()
                    .radius(RADIUS_PANEL)
                    .fill(art_surface_fill())
                    .border(1.0, card_border())
                    .center()
                    .child(icon_film(36.0, fg_muted())),
            )
        }
    } else if let Some(img) = s.capture_full_image(&item.url, scale) {
        let cur_url = item.url.clone();
        el().grow(1.0).min_w(0.0).h_full().px(12.0).pb(12.0).child(
            el().key("cap-viewer-img-zoom")
                .role("button")
                .label("Open full-screen image viewer")
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .hit()
                .w_full()
                .h_full()
                .radius(RADIUS_SMALL)
                .clip_rounded(RADIUS_SMALL)
                .fill(BG)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .motion(SPRING_QUICK)
                .pixels_fit(img.pixels(), SurfaceFit::Fit)
                .on_press(move |s: &mut AppState| {
                    let urls: Vec<String> = s
                        .media
                        .capture_items
                        .iter()
                        .filter(|c| c.kind == "image" && !c.url.is_empty())
                        .map(|c| c.url.clone())
                        .collect();
                    let idx = urls.iter().position(|u| u == &cur_url).unwrap_or(0);
                    s.media.lightbox_urls = if urls.is_empty() {
                        vec![cur_url.clone()]
                    } else {
                        urls
                    };
                    s.media.lightbox.open(idx);
                }),
        )
    } else {
        el().grow(1.0).min_w(0.0).h_full().padding(16.0).child(
            el().w_full()
                .h_full()
                .radius(RADIUS_PANEL)
                .fill(art_surface_fill())
                .border(1.0, card_border())
                .center()
                .child(icon_camera(40.0, fg_muted())),
        )
    };

    let info_pane = ui.viewer_info_open.then(|| {
        let mut facts = vec![
            ("Game", item.game.clone()),
            ("Taken", format_capture_taken(&item.created)),
            (
                "Kind",
                if item.kind == "image" {
                    "Screenshot".into()
                } else if item.derived {
                    "Clip made from another clip".into()
                } else {
                    "Clip".into()
                },
            ),
        ];
        if let Some(dur) = item.duration_ms {
            facts.push(("Length", format_duration_ms(dur)));
        }
        facts.push(("Size", format_size_mb_gb(item.size)));
        facts.push(("Folder", format!("Exo Captures › {}", item.game)));

        let info_transition = Transition::asymmetric(
            Transition::offset(16.0, 0.0).combined(Transition::opacity()),
            Transition::offset(12.0, 0.0).combined(Transition::opacity()),
        )
        .springs(SpringPair::new(SPRING_MOVE, SPRING_QUICK));

        col()
            .key("cap-viewer-info-pane")
            .w(scaled(280.0).min(320.0))
            .h_full()
            .min_h(0.0)
            .padding(20.0)
            .gap(12.0)
            .border_sides([0.0, 0.0, 0.0, 1.0], hairline())
            .transition(info_transition)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(20.0)))
            .child(text("Info").font(type_section()).color(FG))
            .children(facts.into_iter().map(|(k, v)| {
                col()
                    .w_full()
                    .gap(2.0)
                    .child(text(k).font(type_small()).color(fg_muted()))
                    .child(text(v).font(type_body()).color(FG).w_full().wrap())
            }))
    });

    el().key("cap-viewer-root").w_full().h_full().child(
        col()
            .w_full()
            .h_full()
            .child(bar)
            .child(
                row()
                    .grow(1.0)
                    .w_full()
                    .min_h(0.0)
                    .child(stage)
                    .children(info_pane),
            )
            .children(s.media.viewer_note.as_ref().map(|(msg, is_bad)| {
                el().w_full().px(20.0).py(10.0).child(
                    text(msg.clone())
                        .font(type_small())
                        .color(if *is_bad { bad() } else { good() })
                        .w_full()
                        .wrap(),
                )
            })),
    )
}

fn loading_state() -> El {
    el().key("cap-loading-state")
        .w_full()
        .grow(1.0)
        .center()
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(spinner("cap-loading-spinner", 16.0, fg_muted()))
                .child(
                    text("Loading captures…")
                        .font(type_body())
                        .color(fg_muted()),
                ),
        )
}

fn empty_state(s: &AppState) -> El {
    let status = s.media.capture_status.as_ref();
    let live = status.and_then(|st| st.state.as_ref());
    let cfg = status.and_then(|st| st.settings.as_ref());
    let present = live.map_or(status.is_none_or(|st| st.present), |l| l.present);

    if !present {
        return el().w_full().grow(1.0).center().px(24.0).child(
            text("Exo Capture is missing from this install. Reinstall Exo to repair it.")
                .font(type_title())
                .color(FG)
                .wrap(),
        );
    }

    let way_btn = |key: &'static str,
                   label: &'static str,
                   icon: El,
                   hint: Option<String>,
                   action: &'static str| {
        row()
            .key(key)
            .role("button")
            .label(label)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .hit()
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .h(42.0)
            .px(16.0)
            .gap(10.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(glass_still_control_fill())
            .border(1.0, card_border())
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .on_press(move |s: &mut AppState| {
                s.media.captures_ui.empty_note = None;
                let st = s.media.capture_status.as_ref();
                let buffering = st
                    .and_then(|x| x.state.as_ref())
                    .is_some_and(|l| l.buffering);
                let mode = st
                    .and_then(|x| x.settings.as_ref())
                    .map(|c| c.replay_mode.as_str())
                    .unwrap_or("games");
                if action == "saveReplay" && !buffering {
                    let msg = match mode {
                        "off" => "Instant replay is off. Turn it on in Capture settings.",
                        "games" => "Instant replay runs only while a game is open.",
                        _ => "Instant replay isn’t running. Turn it on in Capture settings, then try again.",
                    };
                    s.media.captures_ui.empty_note = Some(msg.into());
                    return;
                }
                s.capture_act(action);
            })
            .child(icon)
            .child(text(label).font(type_control()).color(FG))
            .children(hint.map(|h| status_badge(h, BadgeTone::Neutral)))
    };

    let mode_off = cfg.is_some_and(|c| c.replay_mode == "off");
    col()
        .key("cap-empty-state")
        .w_full()
        .grow(1.0)
        .px(24.0)
        .center()
        .gap(16.0)
        .child(text("No captures yet").font(type_title()).color(FG))
        .children(
            s.media
                .captures_ui
                .empty_note
                .as_ref()
                .map(|m| text(m.clone()).font(type_small()).color(bad()).wrap()),
        )
        .children(
            (s.media.captures_ui.empty_note.is_some() && mode_off).then(|| {
                Btn::secondary("cap-empty-settings", "Capture settings")
                    .icon(icon_settings(14.0, FG))
                    .on_press(|s: &mut AppState| s.open_capture_settings())
            }),
        )
        .child(
            row()
                .gap(10.0)
                .flex_wrap()
                .justify_center()
                .child(way_btn(
                    "cap-empty-replay",
                    "Save replay",
                    icon_replay(16.0, FG),
                    cfg.map(|c| keys_label(&c.save_replay_keys))
                        .filter(|k| !k.is_empty())
                        .or_else(|| Some("Ctrl + Alt + F10".into())),
                    "saveReplay",
                ))
                .child(way_btn(
                    "cap-empty-record",
                    "Record",
                    icon_record_dot(16.0, FG),
                    cfg.map(|c| keys_label(&c.record_keys))
                        .filter(|k| !k.is_empty())
                        .or_else(|| Some("Ctrl + Alt + F9".into())),
                    "record",
                ))
                .child(way_btn(
                    "cap-empty-snip",
                    "Snip",
                    icon_scissors(16.0, FG),
                    cfg.map(|c| keys_label(&c.snip_keys))
                        .filter(|k| !k.is_empty())
                        .or_else(|| Some("Ctrl + Alt + F8".into())),
                    "snip",
                )),
        )
}

fn settings_err_for(s: &AppState, row_key: &str) -> Option<String> {
    s.media
        .captures_ui
        .settings_row_error
        .as_ref()
        .filter(|(k, _)| k == row_key)
        .map(|(_, m)| m.clone())
}

struct SettingsChoiceSpec<'a> {
    row_key: &'static str,
    highlight_id: &'static str,
    label: &'static str,
    detail: Option<String>,
    current: &'a str,
    choices: &'static [(&'static str, &'static str)],
    disabled: bool,
}

fn is_capture_setting_highlighted(s: &AppState, id: &str) -> bool {
    s.wp4.highlight_row.is_some_and(|(rid, _)| rid == id)
}

fn settings_choice_rows(
    s: &AppState,
    spec: SettingsChoiceSpec<'_>,
    on_pick: impl Fn(&mut AppState, &'static str) + Clone + 'static,
) -> Vec<El> {
    let row_key = spec.row_key;
    let is_open = s.media.captures_ui.settings_open_choice.as_deref() == Some(row_key);
    let cur_lbl = spec
        .choices
        .iter()
        .find(|(v, _)| *v == spec.current)
        .map(|(_, l)| *l)
        .unwrap_or(spec.current);
    let err = settings_err_for(s, row_key);
    let mut out = vec![crate::settings::set_row(
        spec.label,
        spec.detail.as_deref(),
        err.as_deref(),
        is_capture_setting_highlighted(s, spec.highlight_id),
        Btn::secondary(format!("cap-set-ch-{row_key}"), cur_lbl)
            .icon(if is_open {
                icon_chevron_up(12.0, fg_muted())
            } else {
                icon_chevron_down(12.0, fg_muted())
            })
            .expanded(is_open)
            .disabled(spec.disabled)
            .on_press(move |s: &mut AppState| {
                s.media.captures_ui.settings_open_choice =
                    if is_open { None } else { Some(row_key.into()) };
            }),
    )];
    if is_open {
        let pills = spec.choices.iter().map(|(val, lbl)| {
            let v = *val;
            let f = on_pick.clone();
            Chip::new(
                format!("cap-set-opt-{row_key}-{val}"),
                *lbl,
                *val == spec.current,
            )
            .role("button")
            .disabled(spec.disabled)
            .on_press(move |s: &mut AppState| f(s, v))
        });
        out.push(crate::settings_shell::card_block(chip_row(pills)));
    }
    out
}

pub(crate) fn settings_body(s: &AppState) -> Vec<crate::settings_shell::Group> {
    let status = s.media.capture_status.as_ref();
    let live = status.and_then(|st| st.state.as_ref());
    let cfg = status.and_then(|st| st.settings.as_ref());
    if !live.map_or(status.is_none_or(|st| st.present), |l| l.present) {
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

    let mut rec_rows = Vec::new();
    rec_rows.extend(settings_choice_rows(
        s,
        SettingsChoiceSpec {
            row_key: "mode",
            highlight_id: "capture-replay-mode",
            label: "Instant replay",
            detail: None,
            current: mode,
            choices: &[
                ("games", "While playing"),
                ("always", "Always"),
                ("off", "Off"),
            ],
            disabled,
        },
        |s, v| s.capture_save_settings_patch("mode", json!({ "replayMode": v })),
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
        rec_rows.extend(settings_choice_rows(
            s,
            SettingsChoiceSpec {
                row_key: "length",
                highlight_id: "capture-replay-length",
                label: "Replay length",
                detail,
                current: &replay_secs,
                choices: &[
                    ("30", "30 s"),
                    ("60", "1 min"),
                    ("120", "2 min"),
                    ("300", "5 min"),
                    ("600", "10 min"),
                ],
                disabled,
            },
            |s, v| {
                let n = v.parse::<i32>().unwrap_or(60);
                s.capture_save_settings_patch("length", json!({ "replaySeconds": n }));
            },
        ));
    }

    let call_err = settings_err_for(s, "callVoices");
    let call_sw = {
        let sw = switch_pill("cap-set-call", "Record voice chat", call_voices)
            .disabled(disabled)
            .focusable(!disabled)
            .cursor(if disabled {
                Cursor::NotAllowed
            } else {
                Cursor::Pointer
            })
            .opacity(if disabled { DISABLED_ALPHA } else { 1.0 });
        if disabled {
            sw
        } else {
            sw.on_press(move |s: &mut AppState| {
                s.capture_save_settings_patch("callVoices", json!({ "callVoices": !call_voices }));
            })
        }
    };
    rec_rows.push(crate::settings::set_row(
        "Record voice chat",
        None,
        call_err.as_deref(),
        is_capture_setting_highlighted(s, "capture-voice-chat"),
        call_sw,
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
        hotkey_rows.push(crate::settings::set_row(
            label,
            None,
            err.as_deref(),
            is_capture_setting_highlighted(s, highlight_id),
            Btn::secondary(format!("cap-hk-{field}"), btn_lbl)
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
    let prt_sw = {
        let sw = switch_pill("cap-set-prtsc", "Print Screen snips", print_screen)
            .disabled(disabled)
            .focusable(!disabled)
            .cursor(if disabled {
                Cursor::NotAllowed
            } else {
                Cursor::Pointer
            })
            .opacity(if disabled { DISABLED_ALPHA } else { 1.0 });
        if disabled {
            sw
        } else {
            sw.on_press(move |s: &mut AppState| {
                s.capture_save_settings_patch(
                    "printScreen",
                    json!({ "printScreen": !print_screen }),
                );
            })
        }
    };
    hotkey_rows.push(crate::settings::set_row(
        "Print Screen snips",
        None,
        prt_err.as_deref(),
        is_capture_setting_highlighted(s, "capture-print-screen"),
        prt_sw,
    ));

    let folder_detail = cfg
        .map(|c| c.folder.clone())
        .filter(|f| !f.is_empty())
        .or_else(|| status.and_then(|st| st.folder.clone()));
    let folder_err = settings_err_for(s, "folder");
    let mut storage_rows = vec![crate::settings::set_row(
        "Save to",
        folder_detail.as_deref(),
        folder_err.as_deref(),
        is_capture_setting_highlighted(s, "capture-folder"),
        row()
            .gap(8.0)
            .center_y()
            .child(
                Btn::secondary("cap-set-folder-open", "Open")
                    .disabled(disabled)
                    .on_press(|s: &mut AppState| s.capture_open_folder()),
            )
            .child(
                Btn::secondary("cap-set-folder-change", "Change")
                    .disabled(disabled)
                    .busy(s.media.captures_ui.picking_folder)
                    .on_press(|s: &mut AppState| s.capture_pick_folder()),
            ),
    )];

    storage_rows.extend(settings_choice_rows(
        s,
        SettingsChoiceSpec {
            row_key: "gb",
            highlight_id: "capture-max-storage",
            label: "Max storage",
            detail: None,
            current: &keep_gb,
            choices: &[
                ("0", "No limit"),
                ("25", "25 GB"),
                ("50", "50 GB"),
                ("100", "100 GB"),
            ],
            disabled,
        },
        |s, v| {
            let n = v.parse::<i32>().unwrap_or(0);
            s.capture_save_settings_patch("gb", json!({ "keepGb": n }));
        },
    ));

    storage_rows.extend(settings_choice_rows(
        s,
        SettingsChoiceSpec {
            row_key: "days",
            highlight_id: "capture-auto-delete",
            label: "Auto-delete after",
            detail: None,
            current: &keep_days,
            choices: &[
                ("0", "Never"),
                ("7", "7 days"),
                ("30", "30 days"),
                ("90", "90 days"),
            ],
            disabled,
        },
        |s, v| {
            let n = v.parse::<i32>().unwrap_or(0);
            s.capture_save_settings_patch("days", json!({ "keepDays": n }));
        },
    ));

    vec![
        crate::settings_shell::group("Recording", rec_rows),
        crate::settings_shell::group("Hotkeys", hotkey_rows),
        crate::settings_shell::group("Storage", storage_rows),
    ]
}

fn reel_banner(s: &AppState) -> Option<El> {
    let reel = &s.media.captures_ui.reel;
    match reel.phase {
        ReelPhase::Working => Some(
            row()
                .w_full()
                .padding(12.0)
                .gap(12.0)
                .center_y()
                .radius(RADIUS_PANEL)
                .fill(glass_still_control_fill())
                .border(1.0, card_border())
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .child(
                            text(format!("Making your reel · {:.0}%", reel.percent))
                                .font(type_body())
                                .color(FG),
                        )
                        .child(
                            progress_bar_fill((reel.percent / 100.0) as f32).max_w(scaled(260.0)),
                        ),
                )
                .child(
                    Btn::secondary("cap-reel-cancel", "Cancel")
                        .on_press(|s: &mut AppState| s.capture_cancel_reel()),
                ),
        ),
        ReelPhase::Waiting => Some(
            row()
                .w_full()
                .padding(12.0)
                .gap(12.0)
                .justify_between()
                .center_y()
                .radius(RADIUS_PANEL)
                .fill(glass_still_control_fill())
                .border(1.0, card_border())
                .child(
                    text("Waiting for your game to end")
                        .font(type_body())
                        .color(FG)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    Btn::secondary("cap-reel-cancel", "Cancel")
                        .on_press(|s: &mut AppState| s.capture_cancel_reel()),
                ),
        ),
        ReelPhase::Idle => {
            let msg = reel.message.as_ref()?;
            if reel.can_wait {
                let ids = reel.ids.clone();
                Some(
                    row()
                        .w_full()
                        .padding(12.0)
                        .gap(12.0)
                        .justify_between()
                        .center_y()
                        .radius(RADIUS_PANEL)
                        .fill(glass_still_control_fill())
                        .border(1.0, card_border())
                        .child(
                            text(msg.clone())
                                .font(type_small())
                                .color(FG)
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap(),
                        )
                        .child(Btn::secondary("cap-reel-wait", "Wait").on_press(
                            move |s: &mut AppState| s.capture_make_reel(ids.clone(), true),
                        )),
                )
            } else {
                Some(
                    el().w_full().py(6.0).child(
                        text(msg.clone())
                            .font(type_small())
                            .color(bad())
                            .w_full()
                            .wrap(),
                    ),
                )
            }
        }
    }
}

fn viewer_menu_layers(s: &AppState) -> Vec<El> {
    let Some(item) = s
        .media
        .open_capture_id
        .as_deref()
        .and_then(|id| s.media.capture_items.iter().find(|c| c.id == id))
    else {
        return Vec::new();
    };
    if (item.kind == "image" && s.media.snip_editor.is_some())
        || (item.kind == "video" && s.media.clip_editor_open)
    {
        return Vec::new();
    }
    let ui = &s.media.captures_ui;
    let is_img = item.kind == "image";
    let gamepad_focus = s.input_mode == InputMode::Gamepad;

    if ui.viewer_share_open {
        let id_send = item.id.clone();
        let id_copy = item.id.clone();
        return exo_kit::context_menu_layers_with_cursor(
            exo_kit::ContextMenuSpec {
                id: "cap-viewer-share".into(),
                anchor: exo_kit::MenuAnchor::Element {
                    key: "cap-viewer-share".into(),
                    side: Side::Bottom,
                    align: Align::End,
                    gap: 6.0,
                },
                width: 200.0,
                open_submenu: None,
                return_focus: Some("cap-viewer-share".into()),
                gamepad_focus,
                entries: vec![
                    exo_kit::MenuEntry::item(
                        exo_kit::MenuItem::new("cap-share-discord", "Send to Discord").on_select(
                            move |s: &mut AppState, _| s.capture_open_send_dialog(&id_send),
                        ),
                    ),
                    exo_kit::MenuEntry::item(
                        exo_kit::MenuItem::new(
                            "cap-share-copy",
                            if is_img { "Copy picture" } else { "Copy file" },
                        )
                        .on_select(move |s: &mut AppState, _| {
                            s.capture_viewer_action(&id_copy, "copy");
                        }),
                    ),
                ],
                on_dismiss: std::rc::Rc::new(|s: &mut AppState, _| {
                    s.media.captures_ui.viewer_share_open = false;
                }),
                on_submenu: std::rc::Rc::new(|_: &mut AppState, _, _| {}),
            },
            &["top-bar", "cap-viewer-share"],
            Cursor::Pointer,
        );
    }

    if ui.viewer_more_open {
        let id_extra = item.id.clone();
        let id_rev = item.id.clone();
        let extra_entry = if is_img {
            exo_kit::MenuEntry::item(
                exo_kit::MenuItem::new("cap-more-ocr", "Copy text")
                    .on_select(move |s: &mut AppState, _| s.capture_viewer_copy_text(&id_extra)),
            )
        } else {
            exo_kit::MenuEntry::item(
                exo_kit::MenuItem::new("cap-more-shrink", "Make smaller")
                    .disabled(ui.viewer_shrinking)
                    .on_select(move |s: &mut AppState, _| {
                        if !s.media.captures_ui.viewer_shrinking {
                            s.capture_viewer_action(&id_extra, "shrink");
                        }
                    }),
            )
        };
        return exo_kit::context_menu_layers_with_cursor(
            exo_kit::ContextMenuSpec {
                id: "cap-viewer-more".into(),
                anchor: exo_kit::MenuAnchor::Element {
                    key: "cap-viewer-more".into(),
                    side: Side::Bottom,
                    align: Align::End,
                    gap: 6.0,
                },
                width: 200.0,
                open_submenu: None,
                return_focus: Some("cap-viewer-more".into()),
                gamepad_focus,
                entries: vec![
                    extra_entry,
                    exo_kit::MenuEntry::item(
                        exo_kit::MenuItem::new("cap-more-reveal", "Show in folder").on_select(
                            move |s: &mut AppState, _| {
                                s.capture_viewer_action(&id_rev, "reveal");
                            },
                        ),
                    ),
                ],
                on_dismiss: std::rc::Rc::new(|s: &mut AppState, _| {
                    s.media.captures_ui.viewer_more_open = false;
                }),
                on_submenu: std::rc::Rc::new(|_: &mut AppState, _, _| {}),
            },
            &["top-bar", "cap-viewer-more"],
            Cursor::Pointer,
        );
    }

    Vec::new()
}

pub fn view(s: &AppState, scale: f32) -> El {
    let viewer_open = s.media.open_capture_id.is_some();
    let sheet_inner = if let Some(item) = s
        .media
        .open_capture_id
        .as_deref()
        .and_then(|id| s.media.capture_items.iter().find(|c| c.id == id))
    {
        viewer_view(s, item, scale)
    } else {
        let ui = &s.media.captures_ui;
        let present = s
            .media
            .capture_status
            .as_ref()
            .and_then(|st| st.state.as_ref())
            .is_none_or(|l| l.present);
        let any_items = !s.media.capture_items.is_empty();
        let selecting = ui.selection.as_ref();

        let top_month = s
            .media
            .capture_items
            .first()
            .and_then(|it| capture_local_month_title(&it.created));

        let mut head_actions = row().gap(8.0).center_y();
        if let Some(sel) = selecting {
            let picked_videos = reel_of_picked(&s.media.capture_items, sel);
            let reel_n = picked_videos.len();
            let reel_disabled = reel_n < 2 || ui.bulk_deleting || ui.reel.phase != ReelPhase::Idle;
            let del_n = sel.len();
            let sel_ids: Vec<String> = sel.iter().cloned().collect();
            head_actions = head_actions
                .child(
                    Btn::secondary(
                        "cap-sel-reel",
                        if reel_n > 1 {
                            format!("Make reel {reel_n}")
                        } else {
                            "Make reel".into()
                        },
                    )
                    .disabled(reel_disabled)
                    .on_press(move |s: &mut AppState| {
                        s.capture_make_reel(picked_videos.clone(), false);
                    }),
                )
                .child(
                    Btn::danger(
                        "cap-sel-delete",
                        if del_n > 0 {
                            format!("Delete {del_n}")
                        } else {
                            "Delete captures".into()
                        },
                    )
                    .icon(icon_trash(14.0, bad()))
                    .disabled(del_n == 0)
                    .busy(ui.bulk_deleting)
                    .on_press(move |s: &mut AppState| s.capture_bulk_delete(sel_ids.clone())),
                )
                .child(
                    Btn::secondary("cap-sel-cancel", "Cancel")
                        .disabled(ui.bulk_deleting)
                        .on_press(|s: &mut AppState| {
                            s.media.captures_ui.selection = None;
                        }),
                );
        } else {
            if any_items {
                head_actions = head_actions.child(
                    Btn::secondary("cap-select-btn", "Select captures").on_press(
                        |s: &mut AppState| {
                            s.media.captures_ui.selection = Some(HashSet::new());
                            s.media.captures_ui.sheet_note = None;
                        },
                    ),
                );
            }
            if present {
                head_actions = head_actions.child(
                    Btn::secondary("cap-open-settings", "Open capture settings")
                        .icon(icon_settings(14.0, FG))
                        .on_press(|s: &mut AppState| s.open_capture_settings()),
                );
            }
            if present {
                head_actions = head_actions.child(
                    Btn::primary("cap-act-snip", "Snip")
                        .icon(icon_scissors(14.0, PRIMARY_FG))
                        .on_press(|s: &mut AppState| {
                            s.close_captures();
                            s.capture_act("snip");
                        }),
                );
            }
        }
        head_actions = head_actions.child(
            IconBtn::quiet("cap-close", "Close captures", icon_close(16.0, FG))
                .on_press(|s: &mut AppState| s.close_captures())
                .autofocus(),
        );

        let header = row()
            .w_full()
            .h(70.0)
            .px(20.0)
            .pt(20.0)
            .pb(14.0)
            .justify_between()
            .center_y()
            .child(
                row()
                    .gap(10.0)
                    .center_y()
                    .child(text("Captures").font(type_page()).color(FG))
                    .children(
                        any_items
                            .then(|| top_month.map(|m| status_badge(m, BadgeTone::Neutral)))
                            .flatten(),
                    ),
            )
            .child(head_actions);

        let body = if s.media.captures_loading
            && s.media.capture_items.is_empty()
            && !ui.list_failed
        {
            loading_state()
        } else if s.media.capture_items.is_empty() && !ui.list_failed {
            empty_state(s)
        } else {
            let mut game_groups: Vec<(String, String)> = Vec::new();
            let mut seen_games: HashSet<String> = HashSet::new();
            for item in &s.media.capture_items {
                let key = item.game_id.clone().unwrap_or_else(|| item.game.clone());
                if seen_games.insert(key.clone()) {
                    let title = item
                        .game_id
                        .as_deref()
                        .and_then(|gid| s.games.iter().find(|g| g.id == gid))
                        .map(|g| g.title.clone())
                        .unwrap_or_else(|| item.game.clone());
                    game_groups.push((key, title));
                }
            }

            let in_game = |it: &CaptureItem| -> bool {
                match s.media.capture_game_filter.as_deref() {
                    None => true,
                    Some(gf) => {
                        it.game_id.as_deref() == Some(gf) || it.game.eq_ignore_ascii_case(gf)
                    }
                }
            };

            let filtered: Vec<&CaptureItem> = s
                .media
                .capture_items
                .iter()
                .filter(|c| {
                    let kind_ok = match s.media.capture_filter {
                        CaptureFilter::All => true,
                        CaptureFilter::Videos => c.kind == "video",
                        CaptureFilter::Screenshots => c.kind == "image",
                        CaptureFilter::Favorites => c.favourite,
                    };
                    let fav_ok = !ui.filter_favorites || c.favourite;
                    kind_ok && fav_ok && in_game(c)
                })
                .collect();

            let game_reel_ids = if s.media.capture_game_filter.is_some() && selecting.is_none() {
                let game_items: Vec<&CaptureItem> = s
                    .media
                    .capture_items
                    .iter()
                    .filter(|c| in_game(c))
                    .collect();
                reel_of_game(&game_items)
            } else {
                Vec::new()
            };

            let mut filter_chips = vec![
                Chip::new(
                    "cap-filter-clips",
                    "Clips",
                    s.media.capture_filter == CaptureFilter::Videos,
                )
                .role("button")
                .on_press(|s: &mut AppState| {
                    s.media.capture_filter = if s.media.capture_filter == CaptureFilter::Videos {
                        CaptureFilter::All
                    } else {
                        CaptureFilter::Videos
                    };
                }),
                Chip::new(
                    "cap-filter-shots",
                    "Screenshots",
                    s.media.capture_filter == CaptureFilter::Screenshots,
                )
                .role("button")
                .on_press(|s: &mut AppState| {
                    s.media.capture_filter = if s.media.capture_filter == CaptureFilter::Screenshots
                    {
                        CaptureFilter::All
                    } else {
                        CaptureFilter::Screenshots
                    };
                }),
                Chip::new(
                    "cap-filter-favs",
                    "Favorites",
                    ui.filter_favorites || s.media.capture_filter == CaptureFilter::Favorites,
                )
                .role("button")
                .on_press(|s: &mut AppState| {
                    s.media.captures_ui.filter_favorites = !s.media.captures_ui.filter_favorites;
                    if s.media.capture_filter == CaptureFilter::Favorites {
                        s.media.capture_filter = CaptureFilter::All;
                    }
                }),
            ];

            if game_groups.len() > 1 || s.media.capture_game_filter.is_some() {
                for (gk, title) in &game_groups {
                    let on = s.media.capture_game_filter.as_deref() == Some(gk.as_str());
                    let gk_c = gk.clone();
                    filter_chips.push(
                        Chip::new(format!("cap-game-{gk}"), title.clone(), on)
                            .role("button")
                            .on_press(move |s: &mut AppState| {
                                s.media.capture_game_filter =
                                    if on { None } else { Some(gk_c.clone()) };
                            }),
                    );
                }
            }

            let mut chips_bar = row()
                .w_full()
                .pb(12.0)
                .gap(8.0)
                .flex_wrap()
                .center_y()
                .child(chip_row(filter_chips));

            if game_reel_ids.len() >= 2 {
                let n = game_reel_ids.len();
                let busy = ui.reel.phase != ReelPhase::Idle;
                chips_bar = chips_bar.child(
                    Btn::secondary("cap-game-reel", format!("Make reel {n}"))
                        .compact()
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| {
                            s.capture_make_reel(game_reel_ids.clone(), false);
                        }),
                );
            }

            let plain_filter = s.media.capture_filter == CaptureFilter::All
                && !ui.filter_favorites
                && s.media.capture_game_filter.is_none();
            let resurfaced = if plain_filter {
                on_this_day_items(&s.media.capture_items, current_ymd())
            } else {
                Vec::new()
            };

            let mut days: Vec<(String, Vec<&CaptureItem>)> = Vec::new();
            for item in &filtered {
                let day = capture_local_day_key(&item.created);
                if let Some(last) = days.last_mut()
                    && last.0 == day
                {
                    last.1.push(*item);
                } else {
                    days.push((day, vec![*item]));
                }
            }

            let mut scroll_col = col()
                .key("cap-grid-scroll")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .px(20.0)
                .pb(20.0)
                .gap(16.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(ScrollFade::strength(16.0).with_end(ScrollFade::strength(28.0)))
                .child(chips_bar);

            if let Some(ref note) = ui.sheet_note {
                scroll_col = scroll_col.child(
                    text(note.clone())
                        .font(type_small())
                        .color(bad())
                        .w_full()
                        .wrap(),
                );
            }
            if ui.list_failed {
                scroll_col = scroll_col.child(
                    row()
                        .gap(10.0)
                        .center_y()
                        .child(
                            text("Exo couldn’t read the captures folder.")
                                .font(type_small())
                                .color(bad()),
                        )
                        .child(
                            Btn::secondary("cap-retry-list", "Try again")
                                .on_press(|s: &mut AppState| s.load_captures()),
                        ),
                );
            }
            if let Some(rb) = reel_banner(s) {
                scroll_col = scroll_col.child(rb);
            }

            if !resurfaced.is_empty() {
                let mut otd_rows = col().w_full().gap(6.0);
                for chunk in resurfaced.chunks(4) {
                    let mut r = row().w_full().gap(6.0);
                    for (it, years) in chunk {
                        let badge = if *years == 1 {
                            "1 year ago".into()
                        } else {
                            format!("{years} years ago")
                        };
                        r = r.child(clip_card(it, s, scale, Some(badge)));
                    }
                    for _ in chunk.len()..4 {
                        r = r.child(el().grow(1.0).min_w(0.0));
                    }
                    otd_rows = otd_rows.child(r);
                }
                scroll_col = scroll_col.child(
                    col()
                        .w_full()
                        .gap(8.0)
                        .child(text("On this day").font(type_section()).color(FG))
                        .child(otd_rows),
                );
            }

            if filtered.is_empty() && any_items {
                scroll_col = scroll_col.child(
                    text("Nothing here with those filters")
                        .font(type_body())
                        .color(fg_muted()),
                );
            } else {
                for (day, list) in days {
                    let mut day_col = col().w_full().gap(8.0).child(
                        text(format_capture_day(&day))
                            .font(type_section())
                            .color(fg_muted()),
                    );
                    for chunk in list.chunks(5) {
                        let mut r = row().w_full().gap(6.0);
                        for it in chunk {
                            r = r.child(clip_card(it, s, scale, None));
                        }
                        for _ in chunk.len()..5 {
                            r = r.child(el().grow(1.0).min_w(0.0));
                        }
                        day_col = day_col.child(r);
                    }
                    scroll_col = scroll_col.child(day_col);
                }
            }
            exo_kit::ExoScrollBar::amoled_scroll_bar(scroll_col)
        };

        col().w_full().h_full().child(header).child(body)
    };

    let lb_overlay = if s.media.lightbox.is_open() {
        let slides: Vec<LightboxItem> = s
            .media
            .lightbox_urls
            .iter()
            .filter_map(|u| s.capture_thumb_image(u, scale))
            .map(|img| LightboxItem::new(img.pixels().clone()))
            .collect();
        if slides.is_empty() {
            None
        } else {
            lightbox(
                "captures-lightbox",
                slides,
                |s: &AppState| &s.media.lightbox,
                |s: &mut AppState| &mut s.media.lightbox,
            )
            .backdrop_color(BG.alpha(0.92))
            .surface_color(glass_panel_fill())
            .text_color(FG)
            .border_color(glass_rim())
            .on_index_change(|s: &mut AppState, _, _| s.wake_top_bar_from_input())
            .on_close(|s: &mut AppState, _| s.wake_top_bar_from_input())
            .build(s)
            .map(|viewer| {
                let viewer = viewer
                    .modal_live(["top-bar", "top-bar-drag-strip"])
                    .on_pointer_move_local(|s: &mut AppState, p, tx| {
                        s.note_top_bar_pointer_move(p.window_y, tx);
                    });
                el().key("captures-lightbox-frame")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .on_key(|s: &mut AppState, _, _| {
                        s.wake_top_bar_from_input();
                        false
                    })
                    .child(viewer)
            })
        }
    } else {
        None
    };

    let viewer_menus = viewer_menu_layers(s);
    let send_ov = viewer_open.then(|| send_to_dialog_overlay(s)).flatten();

    el().key("captures-sheet-backdrop")
        .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
        .modal(false, |s: &mut AppState| {
            s.dismiss_captures_layer();
        })
        .modal_live(["top-bar", "top-bar-drag-strip"])
        .modal_scrim(scrim_fill())
        .focus_return("top-capture-btn")
        .on_pointer_move_local(|s: &mut AppState, p, tx| {
            s.note_top_bar_pointer_move(p.window_y, tx);
        })
        .on_key(|s: &mut AppState, _, _| {
            s.wake_top_bar_from_input();
            false
        })
        .child(
            el().key("captures-sheet-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG.alpha(0.01))
                .hit()
                .on_press(|s: &mut AppState| {
                    if !s.media.snip_editor.as_ref().is_some_and(|e| e.busy)
                        && !s.media.captures_ui.send_dialog.busy
                        && s.media.captures_ui.clip_export_busy.is_none()
                    {
                        s.close_captures();
                    }
                }),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .padding(PAGE_GUTTER)
                .center()
                .child(
                    apply_glass_over(
                        el().key("captures-sheet")
                            .role("dialog")
                            .label("Captures")
                            .w_full()
                            .max_w(1280.0)
                            .h_full()
                            .max_h(900.0)
                            .radius(RADIUS_SHEET)
                            .continuous_corners()
                            .clip_rounded(RADIUS_SHEET)
                            .hit()
                            .on_press(|_: &mut AppState| {})
                            .cursor(Cursor::Default),
                        ExoGlass::Sheet,
                        GlassBackdrop::Black,
                    )
                    .transition(modal_card_transition())
                    .child(sheet_inner),
                ),
        )
        .children(viewer_menus)
        .children(send_ov)
        .children(lb_overlay)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_item(id: &str, kind: &str, created: &str, fav: bool, derived: bool) -> CaptureItem {
        CaptureItem {
            id: id.into(),
            kind: kind.into(),
            game: "CS2".into(),
            game_id: Some("steam:730".into()),
            name: id.into(),
            created: created.into(),
            size: 10_000_000,
            duration_ms: (kind == "video").then_some(30_000.0),
            favourite: fav,
            url: String::new(),
            thumb: None,
            derived,
        }
    }

    #[test]
    fn on_this_day_matches_earlier_years_only() {
        let items = vec![
            mk_item("a", "video", "2026-11-23T12:00:00Z", false, false),
            mk_item("b", "video", "2025-11-23T15:00:00Z", false, false),
            mk_item("c", "image", "2024-11-23T08:00:00Z", true, false),
            mk_item("d", "video", "2025-11-22T15:00:00Z", false, false),
        ];
        let hits = on_this_day_items(&items, (2026, 11, 23));
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].0.id, "b");
        assert_eq!(hits[0].1, 1);
        assert_eq!(hits[1].0.id, "c");
        assert_eq!(hits[1].1, 2);
    }

    #[test]
    fn reel_of_game_picks_newest_session_and_prefers_two_starred() {
        let items = [
            mk_item("v1", "video", "2026-11-23T20:00:00Z", true, false),
            mk_item("v2", "video", "2026-11-23T19:00:00Z", false, false),
            mk_item("v3", "video", "2026-11-23T18:30:00Z", true, false),
            mk_item("old", "video", "2026-11-23T10:00:00Z", true, false),
            mk_item("drv", "video", "2026-11-23T19:30:00Z", true, true),
        ];
        let refs: Vec<&CaptureItem> = items.iter().collect();
        let ids = reel_of_game(&refs);
        assert_eq!(ids, vec!["v1".to_string(), "v3".to_string()]);
    }

    #[test]
    fn format_size_mb_gb_matches_react() {
        assert_eq!(format_size_mb_gb(2_000_000_000), "1.9 GB");
        assert_eq!(format_size_mb_gb(50 * 1024 * 1024), "50.0 MB");
    }

    #[test]
    fn capture_viewer_more_and_share_menus_anchor_to_buttons_and_close_with_viewer() {
        let mut s = AppState::default();
        s.media.captures_open = true;
        s.media.capture_items = vec![mk_item("c1", "image", "2026-11-24T18:15:00Z", false, false)];
        s.open_capture_item("c1");

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (more_btn, _) = rt.presented("cap-viewer-more").expect("more btn");
        let (mx, my) = rt.find("cap-viewer-more").expect("find more");
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        assert!(rt.state.media.captures_ui.viewer_more_open);
        let (more_menu, _) = rt.presented("cap-viewer-more-menu").expect("more menu");
        assert!(
            (more_menu[1] - (more_btn[1] + more_btn[3])).abs() <= 20.0,
            "expected more menu just below more button {more_btn:?}, got {more_menu:?}"
        );
        assert!(
            ((more_menu[0] + more_menu[2]) - (more_btn[0] + more_btn[2])).abs() <= 20.0,
            "expected more menu right-aligned to more button {more_btn:?}, got {more_menu:?}"
        );

        let (share_btn, _) = rt.presented("cap-viewer-share").expect("share btn");
        rt.update(|st, _| {
            st.media.captures_ui.viewer_more_open = false;
            st.media.captures_ui.viewer_share_open = true;
        });
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        let (share_menu, _) = rt.presented("cap-viewer-share-menu").expect("share menu");
        assert!(
            (share_menu[1] - (share_btn[1] + share_btn[3])).abs() <= 20.0,
            "expected share menu below share button {share_btn:?}, got {share_menu:?}"
        );

        rt.update(|st, _| st.close_capture_item());
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.media.captures_ui.viewer_more_open);
        assert!(!rt.state.media.captures_ui.viewer_share_open);
        assert!(rt.presented("cap-viewer-share-menu").is_none());
        assert!(rt.presented("cap-viewer-more-menu").is_none());
    }

    #[test]
    fn clip_speed_and_loop_are_preview_only_and_do_not_mark_clip_dirty() {
        let mut s = AppState::default();
        s.media.captures_open = true;
        s.media.capture_items = vec![mk_item("v1", "video", "2026-11-24T18:15:00Z", false, false)];
        s.open_capture_item("v1");
        s.media.clip_editor_open = true;

        let mut tx = Tx::default();
        assert!(s.handle_captures_key(
            &KeyEvent {
                key: Key::Text("]".into()),
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert!((s.media.captures_ui.clip_speed - 2.0).abs() < 0.01);

        assert!(s.handle_captures_key(
            &KeyEvent {
                key: Key::Text("[".into()),
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert!((s.media.captures_ui.clip_speed - 1.0).abs() < 0.01);

        assert!(s.handle_captures_key(
            &KeyEvent {
                key: Key::Text("l".into()),
                mods: rune::Mods::default(),
            },
            &mut tx,
        ));
        assert!(s.media.captures_ui.clip_loop);

        s.set_clip_speed(2.0);
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (save_r, _) = rt.presented("clip-ed-save").expect("save trim button");
        rt.pointer_down(save_r[0] + save_r[2] * 0.5, save_r[1] + save_r[3] * 0.5);
        rt.pointer_up(save_r[0] + save_r[2] * 0.5, save_r[1] + save_r[3] * 0.5);
        rt.frame(2.0 / 60.0);
        assert!(
            rt.state.media.captures_ui.clip_note.is_none(),
            "speed/loop alone must not enable Save trim"
        );
    }

    #[test]
    fn clip_trim_strip_fits_viewport_and_keyboard_handles_move_trim() {
        let mut s = AppState::default();
        s.media.captures_open = true;
        s.media.capture_items = vec![mk_item("v1", "video", "2026-11-24T18:15:00Z", false, false)];
        s.open_capture_item("v1");
        s.media.clip_editor_open = true;

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (bar, _) = rt.presented("clip-trim-bar").expect("clip-trim-bar");
        assert!(bar[2] > 200.0 && bar[0] + bar[2] <= 1280.0, "bar={bar:?}");

        rt.update(|_, tx| tx.focus("clip-trim-start", false));
        rt.frame(2.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::Right,
            mods: rune::Mods::default(),
        });
        rt.frame(3.0 / 60.0);
        assert!(
            rt.state.media.trim_start_pct > 0.01,
            "Right arrow on focused trim start handle should move start forward"
        );

        rt.update(|_, tx| tx.focus("clip-trim-end", false));
        rt.frame(4.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::Left,
            mods: rune::Mods::default(),
        });
        rt.frame(5.0 / 60.0);
        assert!(
            rt.state.media.trim_end_pct < 0.99,
            "Left arrow on focused trim end handle should move end backward"
        );
    }

    #[test]
    fn captures_loading_state_shows_spinner_before_empty_state() {
        let mut s = AppState::default();
        s.media.captures_open = true;
        s.media.captures_loading = true;
        s.media.capture_items.clear();

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.presented("cap-loading-state").is_some());
        assert!(rt.presented("cap-empty-state").is_none());

        rt.update(|st, _| st.media.captures_loading = false);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        assert!(rt.presented("cap-loading-state").is_none());
        assert!(rt.presented("cap-empty-state").is_some());
    }

    #[test]
    fn captures_escape_closes_innermost_layer_and_lightbox_blocks_viewer_keys() {
        let mut s = AppState::default();
        s.media.captures_open = true;
        s.media.capture_items = vec![
            mk_item("c1", "image", "2026-11-24T18:15:00Z", false, false),
            mk_item("c2", "image", "2026-11-24T17:15:00Z", false, false),
        ];
        s.open_capture_item("c1");
        s.media.captures_ui.viewer_info_open = true;
        s.media.captures_ui.viewer_more_open = true;
        s.media.captures_ui.send_dialog.open = true;
        s.media.lightbox.open(0);

        let mut tx = Tx::default();
        let esc = KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        };
        let right = KeyEvent {
            key: Key::Right,
            mods: rune::Mods::default(),
        };

        assert!(!s.handle_captures_key(&esc, &mut tx));
        assert!(!s.handle_captures_key(&right, &mut tx));
        assert_eq!(s.media.open_capture_id.as_deref(), Some("c1"));
        assert!(s.media.captures_ui.send_dialog.open);

        s.media.lightbox.close();
        assert!(s.handle_captures_key(&esc, &mut tx));
        assert!(!s.media.captures_ui.send_dialog.open);
        assert!(s.media.captures_ui.viewer_more_open);

        assert!(s.handle_captures_key(&right, &mut tx));
        assert_eq!(
            s.media.open_capture_id.as_deref(),
            Some("c1"),
            "arrows must not step viewer while more menu is open"
        );
        assert!(s.handle_captures_key(&esc, &mut tx));
        assert!(!s.media.captures_ui.viewer_more_open);
        assert!(s.media.captures_ui.viewer_info_open);

        assert!(s.handle_captures_key(&esc, &mut tx));
        assert!(!s.media.captures_ui.viewer_info_open);
        assert_eq!(s.media.open_capture_id.as_deref(), Some("c1"));

        assert!(s.handle_captures_key(&esc, &mut tx));
        assert!(s.media.open_capture_id.is_none());
        assert!(s.media.captures_open);

        s.media.captures_ui.selection = Some(HashSet::new());
        assert!(s.handle_captures_key(&esc, &mut tx));
        assert!(s.media.captures_ui.selection.is_none());
        assert!(s.media.captures_open);

        assert!(s.handle_captures_key(&esc, &mut tx));
        assert!(!s.media.captures_open);
    }

    #[test]
    fn captures_sheet_sits_below_titlebar_and_closes_on_outside_click() {
        let mut s = AppState::default();
        s.media.captures_open = true;
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (backdrop, _) = rt
            .presented("captures-sheet-backdrop")
            .expect("captures backdrop");
        assert!(
            backdrop[1] >= TITLEBAR_HEIGHT - 0.5,
            "captures backdrop must sit below titlebar: {backdrop:?}"
        );
        let (sheet, _) = rt.presented("captures-sheet").expect("captures sheet");
        assert!(sheet[1] >= TITLEBAR_HEIGHT, "sheet={sheet:?}");
        assert!(sheet[0] + sheet[2] <= 1280.0, "sheet={sheet:?}");
        assert!(sheet[1] + sheet[3] <= 800.0, "sheet={sheet:?}");

        rt.pointer_down(4.0, TITLEBAR_HEIGHT + 4.0);
        rt.pointer_up(4.0, TITLEBAR_HEIGHT + 4.0);
        rt.frame(2.0 / 60.0);
        assert!(
            !rt.state.media.captures_open,
            "clicking outside captures sheet should close it"
        );
    }

    #[test]
    fn local_time_helpers_and_key_labels_format_as_expected() {
        let iso = "2026-07-15T02:30:00Z";
        let secs = iso_to_epoch_secs(iso).expect("epoch secs");
        let ld = to_local_date(secs);
        assert_eq!(capture_local_day_key(iso), ld.iso_day());
        let taken = format_capture_taken(iso);
        assert!(taken.contains(&ld.clock_24h()), "taken={taken}");
        assert!(taken.contains(&ld.day.to_string()), "taken={taken}");
        assert_eq!(
            keys_label("Ctrl+Alt+PrintScreen"),
            "Ctrl + Alt + Print Screen"
        );
        assert_eq!(keys_label("Shift+PageUp"), "Shift + Page Up");
        assert_eq!(keys_label("Alt+PageDown"), "Alt + Page Down");
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_captures_overlays_proof() {
        std::thread::Builder::new()
            .name("exo-captures-proof".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(render_captures_overlays_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_captures_overlays_proof_inner() {
        use crate::downloads::{DownloadLine, DownloadsList};
        use crate::notice::{NoticeActionKind, NoticeActionSpec, RichNoticeSpec};
        use crate::snip_editor::SnipEditorState;
        use crate::state::NoticeTone;
        use crate::whats_new::{WhatsNewItemWire, WhatsNewMode, WhatsNewRelease};
        use exo_kit::{EXO_GLASS_POLICY, EXO_MAX_BACKDROP_BLURS, FONT_FAMILIES, FONTS};
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        use rune::{Env, Pixels, Runtime};

        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let make_demo_pixels = |w: u32, h: u32, tint: (u8, u8, u8)| -> Pixels {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * w + x) * 4) as usize;
                    let gx = (x * 255 / w.max(1)) as u8;
                    let gy = (y * 255 / h.max(1)) as u8;
                    let grid = if x % 64 < 2 || y % 64 < 2 { 28 } else { 0 };
                    rgba[i] = ((tint.0 as u16 * 3 + gx as u16) / 4).min(255) as u8;
                    rgba[i + 1] = ((tint.1 as u16 * 3 + gy as u16) / 4).min(255) as u8;
                    rgba[i + 2] = (tint.2 as u16 + grid).min(255) as u8;
                    rgba[i + 3] = 255;
                }
            }
            let px = Pixels::new();
            px.set(w, h, rgba);
            px
        };

        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

        let mut capture = |name: String, configure: &dyn Fn(&mut AppState), (w, h): (u32, u32)| {
            let mut state = AppState::with_demo_games();
            state.chrome.top_bar_width = w as f32;
            state.chrome.window_height = h as f32;
            configure(&mut state);
            let text_sys = rune::text::TextSystem::for_window(FONTS, FONT_FAMILIES);
            let mut rt = Runtime::with_text(
                state,
                crate::shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
                text_sys,
            );
            rt.set_max_backdrop_blurs(EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(EXO_GLASS_POLICY);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
            rt.settle_all();
            rt.frame(4.0 / 60.0);
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                .expect("save proof png");
        };

        let sample_items = || {
            vec![
                CaptureItem {
                    id: "cap-1".into(),
                    kind: "video".into(),
                    game: "Counter-Strike 2".into(),
                    game_id: Some("steam:730".into()),
                    name: "Clutch on Mirage".into(),
                    created: "2026-11-24T19:15:00Z".into(),
                    size: 48_000_000,
                    duration_ms: Some(32_000.0),
                    favourite: true,
                    url: "http://127.0.0.1/clip1.mp4".into(),
                    thumb: None,
                    derived: false,
                },
                CaptureItem {
                    id: "cap-2".into(),
                    kind: "image".into(),
                    game: "Cyberpunk 2077".into(),
                    game_id: Some("steam:1091500".into()),
                    name: "Night City skyline".into(),
                    created: "2026-11-24T18:10:00Z".into(),
                    size: 4_200_000,
                    duration_ms: None,
                    favourite: false,
                    url: "http://127.0.0.1/shot2.png".into(),
                    thumb: None,
                    derived: false,
                },
                CaptureItem {
                    id: "cap-3".into(),
                    kind: "video".into(),
                    game: "Counter-Strike 2".into(),
                    game_id: Some("steam:730".into()),
                    name: "Ace round".into(),
                    created: "2026-11-23T21:40:00Z".into(),
                    size: 62_000_000,
                    duration_ms: Some(45_000.0),
                    favourite: false,
                    url: "http://127.0.0.1/clip3.mp4".into(),
                    thumb: None,
                    derived: true,
                },
            ]
        };

        for size in [(1920u32, 1080u32), (1280u32, 800u32)] {
            let tag = format!("{}x{}", size.0, size.1);

            capture(
                format!("captures-grid-{tag}.png"),
                &|s| {
                    s.media.captures_open = true;
                    s.media.capture_items = sample_items();
                },
                size,
            );
            capture(
                format!("captures-empty-{tag}.png"),
                &|s| {
                    s.media.captures_open = true;
                    s.media.capture_items.clear();
                },
                size,
            );
            capture(
                format!("captures-loading-{tag}.png"),
                &|s| {
                    s.media.captures_open = true;
                    s.media.captures_loading = true;
                    s.media.capture_items.clear();
                },
                size,
            );
            capture(
                format!("captures-viewer-info-{tag}.png"),
                &|s| {
                    s.media.captures_open = true;
                    s.media.capture_items = sample_items();
                    s.open_capture_item("cap-2");
                    s.media.captures_ui.viewer_info_open = true;
                },
                size,
            );
            capture(
                format!("captures-clip-editor-{tag}.png"),
                &|s| {
                    s.media.captures_open = true;
                    s.media.capture_items = sample_items();
                    s.open_capture_item("cap-1");
                    s.media.clip_editor_open = true;
                    s.media.trim_start_pct = 0.15;
                    s.media.trim_end_pct = 0.78;
                    s.media.captures_ui.clip_speed = 2.0;
                    s.media.captures_ui.clip_loop = true;
                },
                size,
            );
            capture(
                format!("captures-snip-editor-{tag}.png"),
                &|s| {
                    s.media.captures_open = true;
                    s.media.capture_items = sample_items();
                    s.open_capture_item("cap-2");
                    let px = make_demo_pixels(960, 540, (44, 68, 128));
                    let mut ed = SnipEditorState::new("cap-2".into(), Some(px));
                    ed.canvas.push_annotation(rune::CanvasAnnotation::Arrow {
                        from: [180.0, 140.0],
                        to: [560.0, 320.0],
                        color: bad(),
                        width: 6.0,
                    });
                    s.media.snip_editor = Some(ed);
                },
                size,
            );
            capture(
                format!("captures-send-dialog-{tag}.png"),
                &|s| {
                    s.media.captures_open = true;
                    s.media.capture_items = sample_items();
                    s.open_capture_item("cap-2");
                    s.capture_open_send_dialog("cap-2");
                    s.media.captures_ui.send_dialog.picked = vec!["dm-1".into(), "ch-1".into()];
                },
                size,
            );
            capture(
                format!("downloads-empty-{tag}.png"),
                &|s| {
                    s.downloads.open = true;
                    s.downloads.list = Some(DownloadsList::default());
                },
                size,
            );
            capture(
                format!("downloads-loading-{tag}.png"),
                &|s| {
                    s.downloads.open = true;
                    s.downloads.loading = true;
                    s.downloads.list = None;
                },
                size,
            );
            capture(
                format!("downloads-active-{tag}.png"),
                &|s| {
                    s.downloads.open = true;
                    s.downloads.list = Some(DownloadsList {
                        lines: vec![
                            DownloadLine {
                                game_id: "g1".into(),
                                title: "Cyberpunk 2077".into(),
                                store: "steam".into(),
                                state: "running".into(),
                                can_pause: true,
                                auto_update: true,
                            },
                            DownloadLine {
                                game_id: "g2".into(),
                                title: "Counter-Strike 2".into(),
                                store: "steam".into(),
                                state: "queued".into(),
                                can_pause: true,
                                auto_update: true,
                            },
                            DownloadLine {
                                game_id: "g3".into(),
                                title: "Baldur’s Gate 3".into(),
                                store: "gog".into(),
                                state: "paused".into(),
                                can_pause: false,
                                auto_update: false,
                            },
                        ],
                        paused_by_player: false,
                        held: None,
                    });
                    s.install_progress = Some(exo_rpc::InstallProgress {
                        game_id: Some("g1".into()),
                        percent: 62.0,
                        phase: "downloading".into(),
                        status: Some("42.5 MB/s · 12 min left".into()),
                        is_active: true,
                        ..Default::default()
                    });
                },
                size,
            );
            capture(
                format!("toast-progress-{tag}.png"),
                &|s| {
                    s.push_rich_notice(RichNoticeSpec {
                        key_id: Some("proof-prog".into()),
                        title: Some("Exo 4.1.0".into()),
                        text: "Downloading · 64%".into(),
                        progress: Some(Some(0.64)),
                        sticky: Some(true),
                        ..RichNoticeSpec::default()
                    });
                    s.push_rich_notice(RichNoticeSpec {
                        key_id: Some("proof-act".into()),
                        title: Some("Steam".into()),
                        text: "Steam is having trouble. Try again in a moment.".into(),
                        tone: NoticeTone::Bad,
                        sticky: Some(true),
                        action: Some(NoticeActionSpec {
                            label: "Try again".into(),
                            primary: true,
                            danger: false,
                            busy: false,
                            confirm: None,
                            kind: NoticeActionKind::InstallAppUpdate,
                        }),
                        ..RichNoticeSpec::default()
                    });
                },
                size,
            );
            capture(
                format!("whats-new-{tag}.png"),
                &|s| {
                    s.whats_new.mode = Some(WhatsNewMode::All);
                    s.whats_new.current_version = Some("4.0.0".into());
                    s.whats_new.latest = Some("4.1.0".into());
                    s.whats_new.upcoming = Some(WhatsNewRelease {
                        version: "4.1.0".into(),
                        items: vec![
                            WhatsNewItemWire {
                                icon: "Scissors".into(),
                                title: "Faster clip trimming".into(),
                                detail: "Trim clips with keyboard handles and live preview speed."
                                    .into(),
                            },
                            WhatsNewItemWire {
                                icon: "Download".into(),
                                title: "Clearer downloads".into(),
                                detail: "Proportional progress bars and instant retry.".into(),
                            },
                        ],
                    });
                },
                size,
            );
            capture(
                format!("update-sheet-{tag}.png"),
                &|s| {
                    s.whats_new.sheet_open = true;
                    s.whats_new.latest = Some("4.1.0".into());
                    s.whats_new.not_now = true;
                },
                size,
            );
            capture(
                format!("report-modal-{tag}.png"),
                &|s| {
                    s.wp4.report_open = true;
                    s.wp4.report_showing_excerpt = true;
                    s.wp4.report_excerpt = Some(
                        "2026-11-28 INFO Launcher started\n2026-11-28 INFO Connected to host"
                            .into(),
                    );
                },
                size,
            );
            capture(
                format!("key-modal-{tag}.png"),
                &|s| {
                    s.key_modal_open = true;
                    s.key_input.text = "ABCDE-FGHIJ-KLMNO".into();
                    s.key_input.sync_invariants();
                },
                size,
            );
            capture(
                format!("island-call-{tag}.png"),
                &|s| {
                    s.discord.voice.state = "connected".into();
                    s.discord.voice.channel_id = Some("vc-1".into());
                    s.discord.voice.guild_id = Some("g-1".into());
                    s.island.call_started_at = Some(0.0);
                    s.island.place_channel = Some("Squad Voice".into());
                    s.island.place_server = Some("Night Owls".into());
                    s.island.place_members = vec![
                        exo_rpc::DiscordVoiceMember {
                            id: "u1".into(),
                            name: "Alex".into(),
                            avatar: None,
                            ..Default::default()
                        },
                        exo_rpc::DiscordVoiceMember {
                            id: "u2".into(),
                            name: "Sam".into(),
                            avatar: None,
                            ..Default::default()
                        },
                    ];
                    s.discord.speaking.insert("u1".into());
                    s.island_open_person_menu_anchored(
                        "u1".into(),
                        "Alex".into(),
                        0.0,
                        0.0,
                        Some("island-face-u1".into()),
                    );
                },
                size,
            );
        }
    }

    #[test]
    fn capture_hotkey_recording_works_inside_settings_and_folder_updates_art_base() {
        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.switch_room(crate::state::Room::Settings);
        s.pc.settings_section = crate::pc_state::SettingsSection::InGame;
        assert!(!s.media.captures_open);

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let mut t = 2.0 / 60.0;
        let mut clicked = false;
        for _ in 0..12 {
            if let Some((rect, _)) = rt.presented("cap-hk-saveReplayKeys") {
                let hx = rect[0] + rect[2] * 0.5;
                let hy = rect[1] + rect[3] * 0.5;
                if rt.element_at(hx, hy).is_some() && rt.contains("cap-hk-saveReplayKeys", hx, hy) {
                    rt.pointer_move(hx, hy);
                    rt.pointer_down(hx, hy);
                    rt.pointer_up(hx, hy);
                    rt.frame(t);
                    clicked = true;
                    break;
                }
            }
            rt.wheel_xy(1100.0, 540.0, 0.0, -240.0);
            rt.frame(t);
            t += 1.0 / 60.0;
            rt.settle_all();
        }
        assert!(clicked, "Save replay hotkey button must be clickable");
        assert_eq!(
            rt.state.media.captures_ui.listening_hotkey.as_deref(),
            Some("saveReplayKeys")
        );

        let ev = KeyEvent {
            key: Key::Text("r".into()),
            mods: rune::Mods {
                ctrl: true,
                shift: true,
                ..Default::default()
            },
        };
        rt.update(|st, tx| {
            assert!(st.handle_captures_key(&ev, tx));
        });
        assert!(rt.state.media.captures_ui.listening_hotkey.is_none());
        assert_eq!(
            rt.state
                .media
                .capture_status
                .as_ref()
                .and_then(|c| c.settings.as_ref())
                .map(|c| c.save_replay_keys.as_str()),
            Some("Ctrl+Shift+R")
        );

        rt.state.media.captures_ui.listening_hotkey = Some("snipKeys".into());
        assert!(rt.state.dismiss_captures_layer());
        assert!(rt.state.media.captures_ui.listening_hotkey.is_none());

        rt.state
            .capture_save_settings_patch("folder", json!({ "folder": "D:\\CapturesNew" }));
        assert_eq!(
            rt.state.art_base.captures_dir.as_deref(),
            Some("D:\\CapturesNew")
        );
    }

    #[test]
    fn captures_sheet_reserves_card_size_shows_placeholder_and_empty_space_does_not_close() {
        let mut s = AppState::with_demo_games();
        s.media.captures_open = true;
        let first_id = s.media.capture_items[0].id.clone();
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let card_rect = rt
            .presented(&format!("cap-card-{first_id}"))
            .expect("capture card on first frame")
            .0;
        assert!(card_rect[2] > 100.0 && card_rect[3] > 50.0);
        assert!(
            rt.presented(&format!("cap-card-placeholder-{first_id}"))
                .is_some(),
            "placeholder must be shown until thumbnail is ready"
        );

        let sheet_rect = rt.presented("captures-sheet").expect("captures-sheet").0;
        let empty_x = sheet_rect[0] + sheet_rect[2] - 40.0;
        let empty_y = sheet_rect[1] + sheet_rect[3] - 40.0;
        rt.pointer_move(empty_x, empty_y);
        rt.pointer_down(empty_x, empty_y);
        rt.pointer_up(empty_x, empty_y);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(
            rt.state.media.captures_open,
            "clicking empty space inside captures sheet must not close it"
        );

        rt.pointer_move(4.0, 100.0);
        rt.pointer_down(4.0, 100.0);
        rt.pointer_up(4.0, 100.0);
        rt.frame(4.0 / 60.0);
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(!rt.state.media.captures_open);
    }

    #[test]
    fn captures_viewer_info_button_uses_info_icon() {
        let mut s = AppState::with_demo_games();
        s.media.captures_open = true;
        let first_id = s.media.capture_items[0].id.clone();
        s.media.open_capture_id = Some(first_id);
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("cap-viewer-info").is_some());
        let src = include_str!("captures.rs");
        let info_block = src
            .split("let info_btn =")
            .nth(1)
            .and_then(|rest| rest.split("let bar =").next())
            .expect("info_btn block");
        assert!(info_block.contains("icon_info("));
        assert!(!info_block.contains("icon_sparkles("));
    }

    #[test]
    fn capture_sheet_loads_local_thumbnail_even_from_store_room() {
        let dir = std::env::temp_dir().join(format!("exo-cap-thumb-test-{}", std::process::id()));
        let game_dir = dir.join("DemoGame");
        std::fs::create_dir_all(&game_dir).expect("create temp capture dir");
        let thumb_path = game_dir.join("shot.png");
        let img = image::RgbaImage::from_pixel(32, 18, image::Rgba([40, 140, 220, 255]));
        img.save(&thumb_path).expect("write temp png");

        let mut s = AppState::with_demo_games();
        s.room = crate::state::Room::Store;
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.art_base.captures_dir = Some(dir.to_string_lossy().to_string());
        s.media.captures_open = true;
        s.media.capture_items = vec![exo_rpc::CaptureItem {
            id: "local-thumb-1".into(),
            kind: "image".into(),
            game: "DemoGame".into(),
            game_id: None,
            name: "shot.png".into(),
            url: "https://captures.exo-launcher.local/tok123/DemoGame/shot.png".into(),
            thumb: Some("https://captures.exo-launcher.local/tok123/DemoGame/shot.png".into()),
            size: 1024,
            created: "2026-11-28T12:00:00Z".into(),
            duration_ms: None,
            derived: false,
            favourite: false,
        }];

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let mut loaded = false;
        for step in 2..=80 {
            rt.update(|st, _| {
                let _ = st
                    .images
                    .borrow_mut()
                    .settle_pending_for_room(st.current_cache_room());
            });
            rt.frame(step as f64 / 60.0);
            if rt.presented("cap-card-placeholder-local-thumb-1").is_none() {
                loaded = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            loaded,
            "local capture thumbnail must load even when Captures sheet opens over Store room"
        );
    }
}
