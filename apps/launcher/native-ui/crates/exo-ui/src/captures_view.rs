use crate::image_cache::CacheRoom;
use crate::state::{AppState, HostStatus};
use exo_kit::{
    ACTION_GAP, ART_RING_WIDTH, BAR_FOCUS_RING_OFFSET, BG, Btn, BtnSize, CONTENT_MAX_W,
    ContentColumn, ExoScrollBar, FG, HOVER_MARK_W_ICON, MOTION_FAST, PAGE_BOTTOM, PillTabs,
    RADIUS_COVER, RADIUS_PILL, SECTION_GAP_COMPACT, SPACE_4, SPACE_8, SPACE_16, SPACE_24,
    SPLIT_GAP, Space, TOP_BAR_ROOM_INSET, TRANSPARENT, TwoColSplit, WIDE_MAX_W, art_ring, bad,
    fg_secondary, focus_rings_at, good, hairline, hover_mark_anim, hover_mark_in, icon_play,
    icon_trash, image_fade_in, page_scroll_fade, placeholder_fill, pressed_ink, room_gutter,
    scrim_fill, stack, type_body, type_control, type_display, type_hero_title, type_label,
    type_page_title, type_tabular, type_tag, type_title,
};
use exo_rpc::{
    ActionResult, CaptureItemDto, CaptureListReply, METHOD_CAPTURE_DELETE, METHOD_CAPTURE_LIST,
    format_duration_ms,
};
use rune::{Cursor, El, Key, ScrollSpec, SurfaceFit, Tx, col, el, row, text};
use serde_json::json;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const PHOTO_DIM_CACHE: usize = 512;
const FILTER_PAGE_LIMIT: u32 = 200;
const STAT_COL_MAX_W: f32 = 208.0;
const STAT_COL_GAP: f32 = SPACE_16;

pub(crate) const PAGE_LIMIT: u32 = 60;
pub(crate) const TILE_GAP: f32 = SPACE_16;
pub(crate) const TILE_RADIUS: f32 = RADIUS_COVER;
const DESIGN_W: f32 = 1920.0;
const HERO_MAX_W: f32 = 720.0;
const HERO_GAP: f32 = SPLIT_GAP;
pub(crate) const PAGE_TOP: f32 = TOP_BAR_ROOM_INSET;
const POLL_FAST: Duration = Duration::from_millis(1500);
const POLL_PAUSED: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Metrics {
    pub side: f32,
    pub avail: f32,
    pub hero_avail: f32,
    pub hero_w: f32,
    pub hero_h: f32,
    pub hero_gap: f32,
    pub cols: usize,
    pub tile_w: f32,
    pub tile_h: f32,
    pub big_title: bool,
}

pub(crate) fn metrics(view_width: f32) -> Metrics {
    let vw = if view_width > 1.0 {
        view_width
    } else {
        DESIGN_W
    };
    let side = room_gutter(vw);
    let avail = (vw - side * 2.0).clamp(320.0, WIDE_MAX_W);
    let hero_avail = avail.min(CONTENT_MAX_W);
    let hero_gap = HERO_GAP;
    let stacked = exo_kit::split_should_stack(hero_avail, exo_kit::SPLIT_STACK_BELOW);
    let hero_w = if stacked {
        hero_avail.min(HERO_MAX_W).round()
    } else {
        (hero_avail * 0.56).min(HERO_MAX_W).round()
    };
    let hero_h = (hero_w * 9.0 / 16.0).round();
    let cols = if avail >= 1400.0 {
        6
    } else if avail >= 1100.0 {
        5
    } else if avail >= 820.0 {
        4
    } else {
        3
    };
    let tile_w = ((avail - TILE_GAP * (cols as f32 - 1.0)) / cols as f32).floor();
    let tile_h = (tile_w * 9.0 / 16.0).round();
    Metrics {
        side,
        avail,
        hero_avail,
        hero_w,
        hero_h,
        hero_gap,
        cols,
        tile_w,
        tile_h,
        big_title: !stacked && hero_avail - hero_w - hero_gap >= 440.0,
    }
}

pub(crate) fn tab_kind(tab: &str) -> &'static str {
    match tab {
        "clips" => "clips",
        "screenshots" => "screenshots",
        _ => "all",
    }
}

pub(crate) fn badge_label(item: &CaptureItemDto) -> Option<String> {
    if item.kind == "screenshot" {
        return None;
    }
    Some(
        item.duration_ms
            .map_or_else(|| "Clip".into(), format_duration_ms),
    )
}

pub(crate) fn length_words(ms: f64) -> String {
    let secs = (ms.max(0.0) / 1000.0).round() as u64;
    if secs < 60 {
        format!("{secs} sec")
    } else if secs.is_multiple_of(60) {
        format!("{} min", secs / 60)
    } else {
        format!("{} min {} sec", secs / 60, secs % 60)
    }
}

pub(crate) fn replay_length_words(s: &AppState) -> String {
    let settings = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.settings.as_ref());
    let Some(c) = settings else {
        return "—".into();
    };
    if c.replay_mode == "off" {
        return "Off".into();
    }
    length_words(f64::from(c.replay_seconds.max(0)) * 1000.0)
}

/// The replay length as said in a sentence: "minute", "30 seconds", "2 minutes", "90 seconds".
pub(crate) fn replay_length_phrase(seconds: i32) -> String {
    match seconds.max(1) {
        60 => "minute".into(),
        1 => "second".into(),
        s if s % 60 == 0 => format!("{} minutes", s / 60),
        s => format!("{s} seconds"),
    }
}

#[cfg(test)]
pub(crate) fn fit_inside(box_w: f32, box_h: f32, px: [f32; 2], scale: f32) -> Option<[f32; 2]> {
    let scale = scale.max(0.1);
    let (iw, ih) = (px[0] / scale, px[1] / scale);
    if iw <= 0.0 || ih <= 0.0 {
        return None;
    }
    if iw >= box_w && ih >= box_h {
        return None;
    }
    let k = (box_w / iw).min(box_h / ih).min(1.0);
    Some([(iw * k).floor().max(1.0), (ih * k).floor().max(1.0)])
}

pub(crate) fn fit_whole(box_w: f32, box_h: f32, px: [f32; 2], scale: f32) -> Option<[f32; 2]> {
    let scale = scale.max(0.1);
    let (iw, ih) = (px[0] / scale, px[1] / scale);
    if iw <= 0.0 || ih <= 0.0 {
        return None;
    }
    let k = (box_w / iw).min(box_h / ih).min(1.0);
    Some([(iw * k).floor().max(1.0), (ih * k).floor().max(1.0)])
}

/// Capture folders are named for the game by the recorder, which drops
/// punctuation (a colon becomes a gap), so matching ignores punctuation and
/// spacing differences between the folder name and the game title. Exact
/// names still match, and a sequel with extra words normalizes to a different
/// string, so it never rides along with the game it follows.
pub fn capture_matches_game(capture_game: &str, title: &str) -> bool {
    fn norm(s: &str) -> String {
        s.chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_lowercase().next().unwrap_or(c)
                } else {
                    ' '
                }
            })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
    !capture_game.trim().is_empty() && !title.trim().is_empty() && norm(capture_game) == norm(title)
}

impl AppState {
    #[cfg(test)]
    pub fn open_captures(&mut self) {
        self.open_captures_filtered(None, None);
    }

    pub fn open_captures_tx(&mut self, tx: Option<&mut rune::Tx>) {
        self.open_captures_filtered(None, tx);
    }

    pub fn open_captures_for_game(&mut self, game_title: &str) {
        let trimmed = game_title.trim();
        let filter = (!trimmed.is_empty()).then(|| trimmed.to_string());
        self.open_captures_filtered(filter, None);
    }

    /// Every route to the Captures page goes through request_destination. With
    /// nothing in the way it opens straight away; over an editor — dirty or
    /// clean, in any room — the guard either closes it or asks first, and the
    /// page opens only for an answer.
    fn open_captures_filtered(&mut self, game_filter: Option<String>, tx: Option<&mut rune::Tx>) {
        self.request_destination(
            crate::captures_viewer::Destination::Nav(
                crate::captures_viewer::PendingNav::Captures { game_filter },
            ),
            tx,
        );
    }

    /// Opens the page in the room it needs, with nothing left to ask. Only an
    /// accepted destination reaches this.
    pub(crate) fn open_captures_now(&mut self, game_filter: Option<String>) {
        self.feedback.capture_failed = false;
        self.close_context_menu();
        self.close_dropdown();
        if self.settings_open {
            self.hide_settings();
        }
        if self.palette_open {
            self.close_palette();
        }
        self.downloads.open = false;
        // The shared screenshot viewer paints above the page and above the
        // Captures grid, so it cannot outlive the page it was opened from. The
        // page's sheets stay for the page (game_page_sheet_open() already hides
        // them while Captures is open); the viewer is closed with that page.
        self.media.request_exit_music_fullscreen();
        let ui = &mut self.media.captures_ui;
        ui.open = true;
        ui.clips.reset_selection();
        ui.tab = "all".into();
        ui.game_filter = game_filter;
        ui.selected_id = None;
        ui.loading_more = false;
        if !ui.list_kind.is_empty() && ui.list_kind != "all" {
            ui.list = None;
            ui.list_kind.clear();
        }
        self.disarm_confirm();
        self.show_interrupted_clip();
        self.captures_load();
    }

    pub fn captures_clear_game_filter(&mut self) {
        let ui = &mut self.media.captures_ui;
        ui.game_filter = None;
        ui.clips.reset_selection();
        ui.selected_id = None;
        self.disarm_confirm();
        self.captures_load();
    }

    pub fn close_captures(&mut self) {
        let was_open = self.media.captures_ui.open;
        let ui = &mut self.media.captures_ui;
        ui.open = false;
        ui.clips.reset_selection();
        ui.loading_more = false;
        ui.next_poll = None;
        ui.visit_highlight_after = None;
        ui.dismissed_highlights.clear();
        self.disarm_confirm();
        if was_open {
            self.images.borrow_mut().evict_room(CacheRoom::Captures);
        }
    }

    pub fn captures_set_tab(&mut self, tab: &str) {
        let ui = &mut self.media.captures_ui;
        if tab_kind(&ui.tab) == tab_kind(tab) {
            return;
        }
        ui.tab = tab_kind(tab).to_string();
        ui.clips.reset_selection();
        ui.selected_id = None;
        ui.loading_more = false;
        self.disarm_confirm();
        self.captures_load();
    }

    /// Selects one capture in the grid. The page's old recent-captures strip was
    /// the only caller that opened Captures straight onto a capture; the proofs
    /// and the benchmark still drive the grid this way.
    #[cfg(test)]
    pub fn capture_select(&mut self, id: &str) {
        let ui = &mut self.media.captures_ui;
        if ui.selected_id.as_deref() != Some(id) {
            self.disarm_confirm();
        }
        self.media.captures_ui.selected_id = Some(id.to_string());
    }

    pub fn captures_load(&mut self) {
        if self.status == HostStatus::Standalone {
            return;
        }
        let kind = if self.media.captures_ui.open {
            tab_kind(&self.media.captures_ui.tab)
        } else {
            "all"
        };
        let limit = if self.media.captures_ui.open && self.media.captures_ui.game_filter.is_some() {
            FILTER_PAGE_LIMIT
        } else {
            PAGE_LIMIT
        };
        let ui = &mut self.media.captures_ui;
        ui.list_gen = ui.list_gen.wrapping_add(1);
        let generation = ui.list_gen;
        ui.loading = true;
        ui.loading_more = false;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_CAPTURE_LIST,
            json!({ "kind": kind, "offset": 0, "limit": limit }),
            move |s, res: Result<CaptureListReply, String>| {
                s.captures_loaded_gen(generation, kind, res.ok());
            },
        );
        #[cfg(not(windows))]
        let _ = (generation, kind, limit);
    }

    pub fn captures_load_more(&mut self) {
        if self.status == HostStatus::Standalone || self.media.captures_ui.loading_more {
            return;
        }
        let Some(offset) = self
            .media
            .captures_ui
            .list
            .as_ref()
            .map(|l| l.items.len() as u32)
        else {
            return;
        };
        let generation = self.media.captures_ui.list_gen;
        let kind = tab_kind(&self.media.captures_ui.tab);
        self.media.captures_ui.loading_more = true;
        #[cfg(windows)]
        self.call_host_async(
            METHOD_CAPTURE_LIST,
            json!({ "kind": kind, "offset": offset, "limit": PAGE_LIMIT }),
            move |s, res: Result<CaptureListReply, String>| {
                s.captures_more_loaded_gen(generation, kind, res.ok());
            },
        );
        #[cfg(not(windows))]
        let _ = (generation, kind, offset);
    }

    #[cfg(test)]
    pub(crate) fn captures_more_loaded(&mut self, kind: &str, reply: Option<CaptureListReply>) {
        let generation = self.media.captures_ui.list_gen;
        self.captures_more_loaded_gen(generation, kind, reply);
    }

    pub(crate) fn captures_more_loaded_gen(
        &mut self,
        generation: u64,
        kind: &str,
        reply: Option<CaptureListReply>,
    ) {
        let expected_folder =
            crate::captures_viewer::current_capture_status_folder(self).map(str::to_string);
        let ui = &mut self.media.captures_ui;
        if generation != ui.list_gen || tab_kind(&ui.tab) != kind {
            return;
        }
        ui.loading_more = false;
        if let Some(page) = reply
            && page.ok
            && expected_folder
                .as_deref()
                .zip(page.folder.as_deref())
                .is_none_or(|(exp, got)| crate::captures_viewer::same_capture_folder(exp, got))
            && let Some(ref mut list) = ui.list
        {
            for item in page.items {
                if !list.items.iter().any(|existing| existing.id == item.id) {
                    list.items.push(item);
                }
            }
            list.total = page.total;
            list.total_bytes = page.total_bytes;
            list.thumbs_pending = page.thumbs_pending;
            list.thumbs_paused = page.thumbs_paused;
        }
    }

    #[cfg(test)]
    pub(crate) fn captures_loaded(&mut self, kind: &str, reply: Option<CaptureListReply>) {
        let generation = self.media.captures_ui.list_gen;
        self.captures_loaded_gen(generation, kind, reply);
    }

    pub(crate) fn captures_loaded_gen(
        &mut self,
        generation: u64,
        kind: &str,
        reply: Option<CaptureListReply>,
    ) {
        let expected_folder =
            crate::captures_viewer::current_capture_status_folder(self).map(str::to_string);
        let ui = &mut self.media.captures_ui;
        let expected_kind = if ui.open { tab_kind(&ui.tab) } else { "all" };
        if generation != ui.list_gen || expected_kind != kind {
            return;
        }
        if let Some(ref list) = reply
            && list.ok
            && let (Some(exp), Some(got)) = (expected_folder.as_deref(), list.folder.as_deref())
            && !crate::captures_viewer::same_capture_folder(exp, got)
        {
            return;
        }
        ui.loading = false;
        match reply {
            Some(list) if list.ok => {
                ui.list_failed = false;
                if let Some(crate::captures_viewer::CaptureOverlay::Editor(ref mut ed)) = ui.overlay
                    && ed.item.id.is_empty()
                    && let Some(found) = list.items.iter().find(|it| {
                        (!ed.original_rel_path.is_empty()
                            && it.rel_path.eq_ignore_ascii_case(&ed.original_rel_path))
                            || (!ed.item.name.is_empty() && it.name == ed.item.name)
                    })
                {
                    ed.item.id = found.id.clone();
                    if ed.original_item_id.is_empty() {
                        ed.original_item_id = found.id.clone();
                    }
                }
                if list.folder.is_some() {
                    ui.catalog_folder.clone_from(&list.folder);
                }
                if ui.list.as_ref() != Some(&list) {
                    ui.list = Some(list);
                }
                ui.list_kind = kind.to_string();
            }
            _ => {
                if ui.open || ui.list.is_none() {
                    ui.list_failed = true;
                }
            }
        }
    }

    pub(crate) fn captures_poll(&mut self, tx: &mut Tx) {
        let focused = self.chrome.window_focused;
        let ui = &mut self.media.captures_ui;
        let wait = match ui.list.as_ref() {
            Some(list) if ui.open && focused && list.thumbs_pending > 0 => {
                if list.thumbs_paused {
                    POLL_PAUSED
                } else {
                    POLL_FAST
                }
            }
            _ => {
                ui.next_poll = None;
                tx.cancel_wake(crate::state::WAKE_CAPTURES_POLL);
                return;
            }
        };
        let now = Instant::now();
        match ui.next_poll {
            Some(at) if at > now => tx.wake_after_key(crate::state::WAKE_CAPTURES_POLL, at - now),
            Some(_) => {
                ui.next_poll = Some(now + wait);
                tx.wake_after_key(crate::state::WAKE_CAPTURES_POLL, wait);
                if !ui.loading {
                    self.captures_load();
                }
            }
            None => {
                ui.next_poll = Some(now + wait);
                tx.wake_after_key(crate::state::WAKE_CAPTURES_POLL, wait);
            }
        }
    }

    pub fn capture_visible_ids(&self) -> Vec<String> {
        let ui = &self.media.captures_ui;
        let Some(list) = ui.list.as_ref() else {
            return Vec::new();
        };
        let active_tab = tab_kind(&ui.tab);
        let game_filter = ui
            .game_filter
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty());
        list.items
            .iter()
            .filter(|it| match active_tab {
                "clips" => it.kind != "screenshot",
                "screenshots" => it.kind == "screenshot",
                _ => true,
            })
            .filter(|it| game_filter.is_none_or(|gf| capture_matches_game(&it.game, gf)))
            .map(|it| it.id.clone())
            .collect()
    }

    pub fn capture_delete_confirm_key(id: &str) -> String {
        format!("cap-delete-{id}")
    }

    pub fn capture_arm_or_delete(&mut self, id: &str, tx: &mut Tx) -> bool {
        self.capture_arm_or_delete_ex(id, tx, false)
    }

    pub fn capture_arm_or_delete_ex(&mut self, id: &str, tx: &mut Tx, from_key: bool) -> bool {
        let confirm_key = Self::capture_delete_confirm_key(id);
        if self.is_confirm_armed(&confirm_key) {
            if !self.is_confirm_ready(&confirm_key, tx, from_key) {
                return false;
            }
            self.disarm_confirm();
            self.capture_delete_now(id, tx);
            true
        } else {
            self.answers.clear(&format!("captures-delete:{id}"));
            self.arm_confirm_key(&confirm_key, tx);
            if from_key {
                self.delete_key_held = true;
            }
            false
        }
    }

    pub fn capture_delete_now(&mut self, id: &str, tx: &mut Tx) -> Option<String> {
        self.disarm_confirm();
        self.feedback.failed_tiles.remove(id);
        self.answers.clear(&format!("captures-delete:{id}"));
        let next_id = self.next_capture_after_removing(id);
        let removed = self.remove_capture_locally(id);
        self.media.captures_ui.selected_id = next_id.clone();
        if self.media.captures_ui.open {
            if let Some(ref next) = next_id {
                tx.focus_when_shown(format!("cap-tile-{next}"), false);
            } else {
                tx.focus_when_shown("captures-empty-settings", false);
            }
        }
        self.capture_delete_call(
            id,
            removed,
            "Windows couldn’t move that capture to the Recycle Bin.",
        );
        next_id
    }

    pub(crate) fn next_capture_after_removing(&self, id: &str) -> Option<String> {
        let ids = self.capture_visible_ids();
        let pos = ids.iter().position(|x| x == id)?;
        if pos + 1 < ids.len() {
            Some(ids[pos + 1].clone())
        } else if pos > 0 {
            Some(ids[pos - 1].clone())
        } else {
            None
        }
    }

    pub(crate) fn remove_capture_locally(&mut self, id: &str) -> Option<(usize, CaptureItemDto)> {
        let list = self.media.captures_ui.list.as_mut()?;
        let pos = list.items.iter().position(|it| it.id == id)?;
        let removed = list.items.remove(pos);
        list.total = list.total.saturating_sub(1);
        list.total_bytes = list.total_bytes.saturating_sub(removed.size_bytes);
        if removed.kind == "screenshot" {
            list.screenshots = list.screenshots.saturating_sub(1);
        } else {
            list.clips = list.clips.saturating_sub(1);
        }
        if list.latest.as_ref().is_some_and(|l| l.id == id) {
            list.latest = list.items.first().cloned();
        }
        Some((pos, removed))
    }

    pub(crate) fn restore_capture_locally(&mut self, pos: usize, item: CaptureItemDto) {
        let Some(list) = self.media.captures_ui.list.as_mut() else {
            return;
        };
        if list.items.iter().any(|it| it.id == item.id) {
            return;
        }
        let at = pos.min(list.items.len());
        list.total = list.total.saturating_add(1);
        list.total_bytes = list.total_bytes.saturating_add(item.size_bytes);
        if item.kind == "screenshot" {
            list.screenshots = list.screenshots.saturating_add(1);
        } else {
            list.clips = list.clips.saturating_add(1);
        }
        list.items.insert(at, item);
        if at == 0 {
            list.latest = list.items.first().cloned();
        }
    }

    pub fn capture_step_selection(&mut self, delta: isize) -> bool {
        let ids = self.capture_visible_ids();
        if ids.is_empty() {
            return false;
        }
        let ui = &self.media.captures_ui;
        let cur = ui
            .selected_id
            .as_deref()
            .and_then(|sid| ids.iter().position(|id| id == sid))
            .unwrap_or(0);
        let next = (cur as isize + delta).clamp(0, ids.len().saturating_sub(1) as isize) as usize;
        if next == cur && ui.selected_id.as_deref() == Some(ids[next].as_str()) {
            return false;
        }
        self.disarm_confirm();
        self.media.captures_ui.selected_id = Some(ids[next].clone());
        true
    }

    fn capture_delete_call(
        &mut self,
        id: &str,
        rollback: Option<(usize, CaptureItemDto)>,
        fallback: &'static str,
    ) {
        if self.status == HostStatus::Standalone {
            return;
        }
        #[cfg(windows)]
        self.call_host_async(
            METHOD_CAPTURE_DELETE,
            json!({ "id": id }),
            move |s, res: Result<ActionResult, String>| {
                s.capture_delete_settled(res.ok(), fallback, rollback);
            },
        );
        #[cfg(not(windows))]
        let _ = (id, rollback, fallback);
    }

    pub(crate) fn capture_delete_settled(
        &mut self,
        reply: Option<ActionResult>,
        fallback: &str,
        rollback: Option<(usize, CaptureItemDto)>,
    ) {
        let error = match reply {
            Some(r) if r.ok => {
                if self.media.captures_ui.open {
                    self.captures_load();
                }
                return;
            }
            Some(r) => r.message.unwrap_or_else(|| fallback.to_owned()),
            None => fallback.to_owned(),
        };
        let Some((pos, item)) = rollback else {
            self.capture_error("top-capture-btn", "Couldn't delete", error);
            self.captures_load();
            return;
        };
        let id = item.id.clone();
        self.feedback.failed_tiles.insert(id.clone(), error.clone());
        self.restore_capture_locally(pos, item);
        self.capture_error(&format!("captures-delete:{id}"), "Couldn't delete", error);
        self.captures_load();
    }
}

fn with_thumb_path<T>(
    s: &AppState,
    item: &CaptureItemDto,
    read: impl FnOnce(&PathBuf) -> Option<T>,
) -> Option<T> {
    let dir = s
        .media
        .captures_ui
        .list
        .as_ref()
        .and_then(|l| l.thumbs_dir.as_deref())?;
    let leaf = item.thumb.as_deref()?;
    if leaf.contains(['/', '\\', ':']) || leaf.contains("..") {
        return None;
    }
    thread_local! {
        static PATH: RefCell<PathBuf> = RefCell::new(PathBuf::with_capacity(128));
    }
    PATH.with(|buf| {
        let mut path = buf.borrow_mut();
        path.clear();
        path.push(dir);
        path.push(leaf);
        read(&path)
    })
}

pub(crate) fn thumb_bucket_dim(max_dim: f32) -> f32 {
    crate::image_cache::bucket_dim(max_dim).min(crate::state::HERO_IMAGE_DIM)
}

thread_local! {
    static PHOTO_DIMS: RefCell<HashMap<PathBuf, Option<[u32; 2]>>> = RefCell::new(HashMap::new());
}

pub(crate) fn clear_photo_dim_cache() {
    PHOTO_DIMS.with(|c| {
        let mut map = c.borrow_mut();
        map.clear();
        map.shrink_to_fit();
    });
}

fn cached_image_dimensions(path: &std::path::Path) -> Option<[u32; 2]> {
    if let Some(hit) = PHOTO_DIMS.with(|c| c.borrow().get(path).copied()) {
        return hit;
    }
    let dims = image::image_dimensions(path)
        .ok()
        .filter(|&(w, h)| w > 0 && h > 0)
        .map(|(w, h)| [w, h]);
    PHOTO_DIMS.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() >= PHOTO_DIM_CACHE {
            map.clear();
        }
        map.insert(path.to_path_buf(), dims);
    });
    dims
}

pub(crate) fn thumb_image(
    s: &AppState,
    item: &CaptureItemDto,
    max_dim: f32,
    scale: f32,
) -> Option<rune::Image> {
    let dim = thumb_bucket_dim(max_dim);
    let sb = crate::image_cache::scale_bucket(scale);
    thread_local! {
        static KEY_BUF: RefCell<String> = RefCell::new(String::with_capacity(64));
    }
    if let Some(cache) = s.image_cache.as_ref() {
        let sized_hit = KEY_BUF.with(|buf| {
            let mut key = buf.borrow_mut();
            key.clear();
            let _ = write!(&mut *key, "cap:{}@{}@s{sb}", item.id, dim as u32);
            s.images.borrow_mut().get(key.as_str(), Some(cache))
        });
        if let Some(Some(img)) = sized_hit
            && img.error().is_none()
        {
            return Some(img);
        }
    }
    with_thumb_path(s, item, |path| {
        let has_disk_image = cached_image_dimensions(path).is_some();
        if !has_disk_image && let Some(cache) = s.image_cache.as_ref() {
            let legacy_hit = KEY_BUF.with(|buf| {
                let mut key = buf.borrow_mut();
                key.clear();
                let _ = write!(&mut *key, "cap:{}", item.id);
                s.images.borrow_mut().get(key.as_str(), Some(cache))
            });
            if let Some(Some(img)) = legacy_hit
                && img.error().is_none()
            {
                return Some(img);
            }
        }
        let sized_key = format!("cap:{}@{}@s{sb}", item.id, dim as u32);
        s.local_file_image(
            sized_key,
            std::slice::from_ref(path),
            dim,
            scale,
            CacheRoom::Captures,
        )
    })
}

fn media_dimensions(
    s: &AppState,
    item: &CaptureItemDto,
    img: Option<&rune::Image>,
) -> Option<[u32; 2]> {
    if let Some(dims) = with_thumb_path(s, item, |path| cached_image_dimensions(path)) {
        return Some(dims);
    }
    img.and_then(rune::Image::size)
        .filter(|[w, h]| *w > 0 && *h > 0)
}

fn render_whole_media(
    img: &rune::Image,
    source_px: Option<[u32; 2]>,
    w: f32,
    h: f32,
    scale: f32,
    media_key: Option<String>,
) -> El {
    let sized = source_px
        .or_else(|| img.size())
        .and_then(|px| fit_whole(w, h, [px[0] as f32, px[1] as f32], scale));
    match sized {
        Some([iw, ih]) => {
            let mut inner = el()
                .size(iw, ih)
                .pixels_fit(img.pixels(), SurfaceFit::Fit)
                .inert();
            #[cfg(test)]
            {
                inner = inner.mark(crate::state::art_mark(img));
            }
            if let Some(key) = media_key {
                inner = inner.key(key);
            }
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .inert()
                .child(inner)
        }
        None => {
            let mut inner = el()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(img.pixels(), SurfaceFit::Fit)
                .inert();
            #[cfg(test)]
            {
                inner = inner.mark(crate::state::art_mark(img));
            }
            if let Some(key) = media_key {
                inner = inner.key(key);
            }
            inner
        }
    }
}

fn thumb(
    s: &AppState,
    item: &CaptureItemDto,
    w: f32,
    h: f32,
    scale: f32,
    media_key: Option<String>,
) -> Option<El> {
    let img = thumb_image(s, item, w.max(h), scale)?;
    let source_px = media_dimensions(s, item, Some(&img));
    let (img, _) = s.drawable_art(img, None)?;
    Some(render_whole_media(&img, source_px, w, h, scale, media_key))
}

fn badge(key: String, words: String) -> El {
    row()
        .key(key)
        .pin(None, None, Some(SPACE_8), Some(SPACE_8))
        .h(24.0)
        .px(SPACE_8)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(scrim_fill())
        .border(1.0, hairline())
        .inert()
        .child(text(words).font(type_tabular(type_tag())).color(FG))
}

fn tile(
    s: &AppState,
    item: &CaptureItemDto,
    m: &Metrics,
    scale: f32,
    selected: bool,
    is_new: bool,
) -> El {
    let id = item.id.clone();
    let menu_id = (item.kind == "clip").then(|| id.clone());
    let selecting = s.media.captures_ui.clips.picked.is_some();
    let (enter, exit) = hover_mark_anim();
    let what = if item.kind == "screenshot" {
        "screenshot"
    } else {
        "clip"
    };
    let name = match (item.game.is_empty(), selected) {
        (true, true) => format!("{what}, selected"),
        (true, false) => format!("Select {what}"),
        (false, true) => format!("{what} from {}, selected", item.game),
        (false, false) => format!("Select {what} from {}", item.game),
    };
    let thumb_el = thumb(
        s,
        item,
        m.tile_w,
        m.tile_h,
        scale,
        Some(format!("cap-tile-media-{}", item.id)),
    )
    .map(image_fade_in);
    let ring = selected.then(|| {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(TILE_RADIUS)
            .border(ART_RING_WIDTH, art_ring())
            .inert()
    });
    let art = el()
        .w_full()
        .h_full()
        .radius(TILE_RADIUS)
        .clip_rounded(TILE_RADIUS)
        .fill(if thumb_el.is_some() {
            BG
        } else {
            placeholder_fill()
        })
        .border(1.0, hairline())
        .children(thumb_el)
        .children(ring);
    let badge_el =
        badge_label(item).map(|words| badge(format!("cap-tile-badge-{}", item.id), words));
    let check = (selecting && selected).then(|| {
        el().key(format!("cap-picked-{}", item.id))
            .pin(Some(SPACE_8), Some(SPACE_8), None, None)
            .size(24.0, 24.0)
            .radius(RADIUS_PILL)
            .fill(FG)
            .center()
            .inert()
            .child(exo_kit::icon_check(16.0, exo_kit::PRIMARY_FG))
    });
    let new_badge = (is_new && !selecting).then(|| {
        row()
            .key(format!("cap-tile-new-{}", item.id))
            .pin(Some(SPACE_8), Some(SPACE_8), None, None)
            .h(22.0)
            .px(SPACE_8)
            .gap(SPACE_4)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(exo_kit::FG)
            .inert()
            .child(el().size(6.0, 6.0).radius(RADIUS_PILL).fill(good()))
            .child(text("New").font(type_label()).color(exo_kit::PRIMARY_FG))
    });
    focus_rings_at(
        el().role("button")
            .label(name)
            .help(if selecting {
                "Toggle selection"
            } else {
                "Open capture in Exo"
            })
            .focusable(true)
            .press_on_return()
            .hit()
            .cursor(Cursor::Pointer)
            .size(m.tile_w, m.tile_h)
            .radius(TILE_RADIUS)
            .hover_motion(enter, exit)
            .motion(MOTION_FAST)
            .on_press(move |s: &mut AppState| s.press_capture(&id))
            .on_secondary_press(move |s: &mut AppState, point, _| {
                if let Some(id) = menu_id.as_ref()
                    && !selecting
                {
                    s.open_context_menu(
                        crate::state::ContextMenuTarget::Clip(id.clone()),
                        point.x,
                        point.y,
                    );
                }
            })
            .child(art)
            .children(check)
            .children(new_badge)
            .children(s.feedback.failed_tiles.get(&item.id).map(|why| {
                row()
                    .key(format!("cap-failed-{}", item.id))
                    .pin(Some(SPACE_8), None, None, Some(SPACE_8))
                    .fill(BG)
                    .radius(RADIUS_PILL)
                    .px(SPACE_8)
                    .center_y()
                    .gap(exo_kit::SPACE_4)
                    .help(why.clone())
                    .child(exo_kit::icon_alert(16.0, exo_kit::bad()))
                    .child(text("Failed").font(type_label()).color(exo_kit::bad()))
            }))
            .children(badge_el),
        TILE_RADIUS,
        BAR_FOCUS_RING_OFFSET,
    )
}

fn hero(
    item: &CaptureItemDto,
    img: Option<&rune::Image>,
    source_px: Option<[u32; 2]>,
    card_size: [f32; 2],
    scale: f32,
) -> El {
    let clip = item.kind != "screenshot";
    let (enter, exit) = hover_mark_anim();
    let hero_id = item.id.clone();
    let hero_label = if item.name.trim().is_empty() {
        if clip {
            "Open clip".into()
        } else {
            "Open screenshot".into()
        }
    } else {
        item.name.clone()
    };
    let mut card = el()
        .key("captures-hero")
        .role("button")
        .label(hero_label)
        .help("Open capture in Exo")
        .focusable(true)
        .press_on_return()
        .hit()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut AppState| s.capture_open(&hero_id))
        .size(card_size[0], card_size[1])
        .radius(RADIUS_COVER)
        .continuous_corners()
        .clip_rounded(RADIUS_COVER)
        .fill(if img.is_some() {
            BG
        } else {
            placeholder_fill()
        })
        .border(1.0, hairline());
    card = card.children(img.map(|i| {
        image_fade_in(
            el().key(format!("captures-hero-frame-{}", item.id))
                .w_full()
                .h_full()
                .child(render_whole_media(
                    i,
                    source_px,
                    card_size[0],
                    card_size[1],
                    scale,
                    Some("captures-hero-media".into()),
                )),
        )
    }));
    if clip {
        let id = item.id.clone();
        let play = el()
            .key("captures-hero-play")
            .role("button")
            .label("Play clip")
            .help("Play clip in Exo")
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .hover_group_pointer()
            .size(44.0, 44.0)
            .center()
            .radius(RADIUS_PILL)
            .hover(TRANSPARENT)
            .press(TRANSPARENT)
            .press_color(pressed_ink())
            .hover_motion(enter, exit)
            .press_motion(enter, exit)
            .motion(MOTION_FAST)
            .on_press(move |s: &mut AppState| s.capture_open(&id))
            .child(icon_play(20.0, FG))
            .child(hover_mark_in(HOVER_MARK_W_ICON, 4.0, FG));
        let play_btn = if exo_kit::glass::liquid() {
            let control = focus_rings_at(
                exo_kit::glass::rounded_surface(play, true),
                RADIUS_PILL,
                BAR_FOCUS_RING_OFFSET,
            );
            exo_kit::glass::portal_above_capture(
                "captures-hero-play-anchor".into(),
                44.0,
                44.0,
                control,
                true,
            )
            .pin(Some(SPACE_24), None, None, Some(SPACE_24))
        } else {
            focus_rings_at(
                play.fill(if exo_kit::glass::solid_fallback() {
                    exo_kit::bar_still()
                } else {
                    BG
                })
                .pin(Some(SPACE_24), None, None, Some(SPACE_24)),
                RADIUS_PILL,
                BAR_FOCUS_RING_OFFSET,
            )
        };
        let duration_label = badge_label(item).map(|dur| {
            text(dur)
                .pin(None, None, Some(SPACE_24), Some(36.0))
                .font(type_tabular(type_label()))
                .color(FG)
                .inert()
        });
        card = card
            .child(
                el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .h(96.0)
                    .gradient(BG.alpha(0.0), BG.alpha(0.72))
                    .inert()
                    .a11y_hidden(),
            )
            .child(play_btn)
            .children(duration_label);
    }
    card
}

fn stat_col(label: &str, value: String, col_w: f32) -> El {
    col()
        .w(col_w)
        .min_w(0.0)
        .gap(SPACE_8)
        .child(
            text(label.to_string())
                .font(type_label())
                .color(fg_secondary())
                .truncate(),
        )
        .child(
            text(value)
                .font(type_tabular(type_title()))
                .color(FG)
                .truncate(),
        )
}

pub(crate) fn format_file_size(bytes: u64) -> String {
    if bytes == 0 {
        return "—".into();
    }
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let short = crate::library_state::format_bytes_short(bytes);
    if short.is_empty() {
        "—".into()
    } else {
        short
    }
}

fn quiet_rows(
    s: &AppState,
    list: Option<&CaptureListReply>,
    item: &CaptureItemDto,
    photo_px: Option<[u32; 2]>,
    col_w: f32,
) -> El {
    let used = list.map_or_else(String::new, |l| {
        crate::library_state::format_bytes_short(l.total_bytes)
    });
    let space_used = if used.is_empty() { "—".into() } else { used };
    let rows_w = col_w * 3.0 + STAT_COL_GAP * 2.0;
    if item.kind == "screenshot" {
        let dims = photo_px.map_or_else(|| "—".into(), |[w, h]| format!("{w} \u{00d7} {h}"));
        return row()
            .key("captures-rows")
            .w(rows_w)
            .gap(STAT_COL_GAP)
            .child(stat_col("Size", dims, col_w))
            .child(stat_col(
                "File size",
                format_file_size(item.size_bytes),
                col_w,
            ))
            .child(stat_col("Space used", space_used, col_w));
    }
    row()
        .key("captures-rows")
        .w(rows_w)
        .gap(STAT_COL_GAP)
        .child(stat_col("Replay length", replay_length_words(s), col_w))
        .child(stat_col(
            "Clip key",
            crate::captures::capture_key_hint(s, "saveReplay"),
            col_w,
        ))
        .child(stat_col("Space used", space_used, col_w))
}

fn side_column(
    s: &AppState,
    list: &CaptureListReply,
    item: &CaptureItemDto,
    m: &Metrics,
    side_w: f32,
    photo_px: Option<[u32; 2]>,
) -> El {
    let clip = item.kind != "screenshot";
    let generic = item.game.is_empty();
    let title = if generic {
        if clip { "Desktop" } else { "Screenshot" }.to_string()
    } else {
        item.game.clone()
    };
    let saved = crate::game_actions::format_relative_last_played(Some(&item.saved_at));
    let (open_id, reveal_id, del_id) = (item.id.clone(), item.id.clone(), item.id.clone());
    let confirm_key = AppState::capture_delete_confirm_key(&item.id);
    let delete_armed = s.is_confirm_armed(&confirm_key);
    let delete_label = if delete_armed {
        "Delete capture?"
    } else {
        "Delete"
    };
    let stat_w = ((side_w - STAT_COL_GAP * 2.0) / 3.0)
        .clamp(96.0, STAT_COL_MAX_W)
        .floor();
    let actions = row()
        .gap(ACTION_GAP)
        .mt(SPACE_24)
        .center_y()
        .flex_wrap()
        .child(
            Btn::primary("captures-open", "Open")
                .size(BtnSize::Hero)
                .pad_x(SPACE_24)
                .aria_label("Open capture")
                .tip("Open capture in Exo")
                .keys("Enter")
                .on_press(move |s: &mut AppState| s.capture_open(&open_id))
                .press_on_return(),
        )
        .child(
            Btn::quiet("captures-reveal", "Show in folder")
                .answer(s.answers.get("captures-reveal"))
                .size(BtnSize::Hero)
                .pad_x(0.0)
                .aria_label("Show in folder")
                .tip("Show capture in File Explorer")
                .on_press(move |s: &mut AppState| s.capture_reveal(&reveal_id))
                .press_on_return(),
        )
        .child(
            Btn::destructive("captures-delete", delete_label)
                .answer(s.answers.get(&format!("captures-delete:{}", item.id)))
                .size(BtnSize::Hero)
                .pad_x(0.0)
                .icon(icon_trash(16.0, bad()))
                .aria_label(if delete_armed {
                    "Confirm delete capture"
                } else {
                    "Delete capture"
                })
                .tip(if delete_armed {
                    "Click again to move to the Recycle Bin"
                } else {
                    "Delete capture"
                })
                .keys("Delete")
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.capture_arm_or_delete(&del_id, tx);
                })
                .press_on_return(),
        );
    let meta = row()
        .mt(SPACE_16)
        .gap(SPACE_24)
        .children(item.duration_ms.map(|ms| {
            row()
                .gap(SPACE_4)
                .child(
                    text(length_words(ms))
                        .font(type_tabular(type_control()))
                        .color(FG),
                )
                .child(text("clip").font(type_body()).color(fg_secondary()))
        }))
        .children(saved.map(|when| {
            row()
                .gap(SPACE_4)
                .child(text("Saved").font(type_body()).color(fg_secondary()))
                .child(text(when).font(type_tabular(type_control())).color(FG))
        }));
    let title_font = if generic || title.chars().count() > 22 || !m.big_title {
        type_page_title()
    } else if side_w < 540.0 {
        type_hero_title()
    } else {
        type_display()
    };
    let top = col()
        .w_full()
        .child(
            text(title)
                .key("captures-title")
                .font(title_font)
                .color(FG)
                .w_full()
                .max_lines(2),
        )
        .child(meta)
        .child(actions);
    stack(Space::S32)
        .key("captures-side")
        .grow(1.0)
        .min_w(0.0)
        .child(top)
        .child(quiet_rows(s, Some(list), item, photo_px, stat_w))
}

fn state_page(
    key: &'static str,
    side: f32,
    title: &str,
    body: &str,
    error: bool,
    actions: Vec<El>,
) -> El {
    let ink = if error { bad() } else { FG };
    col()
        .w_full()
        .h_full()
        .px(side)
        .pt(PAGE_TOP)
        .pb(PAGE_TOP)
        .center()
        .child(crate::desktop::invitation(
            key,
            exo_kit::icon_camera(SPACE_24, ink),
            title,
            body,
            actions,
        ))
}

fn day_bucket_at(saved_at: &str, today: i64) -> Cow<'static, str> {
    let date = saved_at.get(0..10).unwrap_or("");
    if date.len() != 10 || !date.is_ascii() {
        return Cow::Borrowed("");
    }
    if let (Some(y), Some(m), Some(d)) = (
        date[0..4].parse::<i32>().ok(),
        date[5..7].parse::<u32>().ok(),
        date[8..10].parse::<u32>().ok(),
    ) {
        let day = exo_rpc::local_time::civil_to_days(y, m, d);
        let diff = today - day;
        if diff == 0 {
            return Cow::Borrowed("Today");
        }
        if diff == 1 {
            return Cow::Borrowed("Yesterday");
        }
        let month = match m {
            1 => "Jan",
            2 => "Feb",
            3 => "Mar",
            4 => "Apr",
            5 => "May",
            6 => "Jun",
            7 => "Jul",
            8 => "Aug",
            9 => "Sep",
            10 => "Oct",
            11 => "Nov",
            12 => "Dec",
            _ => "",
        };
        if !month.is_empty() {
            return Cow::Owned(format!("{month} {d}"));
        }
    }
    Cow::Borrowed("")
}

fn current_utc_ymd() -> i64 {
    crate::state::now_unix_secs().div_euclid(86_400)
}

pub(crate) fn day_bucket_label(saved_at: &str) -> String {
    day_bucket_at(saved_at, current_utc_ymd()).into_owned()
}

fn empty_words(s: &AppState) -> String {
    let settings = s
        .media
        .capture_status
        .as_ref()
        .and_then(|st| st.settings.as_ref());
    let key = crate::captures::capture_key_hint(s, "saveReplay");
    let save = settings.map_or_else(
        || "save a replay".to_string(),
        |c| format!("save the last {}", replay_length_phrase(c.replay_seconds)),
    );
    match settings.map(|c| c.replay_mode.as_str()) {
        Some("off") => {
            "Use the camera button to record or take a screenshot. Instant replay is off.".into()
        }
        _ if key == "Keys in use" || key.is_empty() => {
            format!("Use the camera button in a game to {save}.")
        }
        _ => format!("Press {key} in a game to {save}."),
    }
}

pub(crate) fn view(s: &AppState, scale: f32) -> El {
    let ui = &s.media.captures_ui;
    let m = metrics(ui.view_width);
    let list = ui.list.as_ref();
    let measure = |root: El| {
        root.on_layout(|s: &mut AppState, rect| {
            if (s.media.captures_ui.view_width - rect[2]).abs() > 1.0 {
                s.media.captures_ui.view_width = rect[2];
            }
        })
    };
    let present = list.map_or_else(|| crate::captures::capture_present(s), |l| l.present);
    let nothing = list.is_some_and(|l| l.latest.is_none());

    if !present && (nothing || list.is_none()) {
        return measure(state_page(
            "captures-missing",
            m.side,
            "Exo Capture is missing",
            "Reinstall Exo to restore recording, instant replay and screenshots.",
            false,
            vec![],
        ));
    }
    if list.is_none() && ui.list_failed {
        return measure(state_page(
            "captures-failed",
            m.side,
            "Captures could not be listed",
            "Exo could not read the captures folder.",
            true,
            vec![
                Btn::primary("captures-retry", "Try again")
                    .size(BtnSize::Hero)
                    .pad_x(SPACE_24)
                    .on_press(|s: &mut AppState| s.captures_load()),
            ],
        ));
    }
    if nothing {
        return measure(state_page(
            "captures-empty",
            m.side,
            "No captures yet",
            &empty_words(s),
            false,
            vec![
                Btn::primary("captures-empty-settings", "Capture settings")
                    .size(BtnSize::Hero)
                    .pad_x(SPACE_24)
                    .on_press(|s: &mut AppState| s.open_capture_settings()),
            ],
        ));
    }

    let active_tab = tab_kind(&ui.tab);
    let game_filter = ui
        .game_filter
        .as_deref()
        .map(str::trim)
        .filter(|g| !g.is_empty());
    let visible_items: Vec<&CaptureItemDto> = list
        .map(|l| {
            l.items
                .iter()
                .filter(|it| match active_tab {
                    "clips" => it.kind != "screenshot",
                    "screenshots" => it.kind == "screenshot",
                    _ => true,
                })
                .filter(|it| game_filter.is_none_or(|gf| capture_matches_game(&it.game, gf)))
                .collect()
        })
        .unwrap_or_default();
    let selected_item = ui
        .selected_id
        .as_deref()
        .and_then(|sid| visible_items.iter().copied().find(|it| it.id == sid))
        .or_else(|| visible_items.first().copied());
    let selected_id = selected_item.map(|it| it.id.as_str());

    let selecting = ui.clips.picked.is_some();
    let top = match (list, selected_item.filter(|_| !selecting)) {
        (Some(l), Some(item)) => {
            let img = thumb_image(s, item, m.hero_w.max(m.hero_h), scale);
            let source_px = media_dimensions(s, item, img.as_ref());
            let img = img.and_then(|i| s.drawable_art(i, None)).map(|a| a.0);
            let photo_px = (item.kind == "screenshot").then_some(source_px).flatten();
            let card_size = [m.hero_w, m.hero_h];
            let stacked = exo_kit::split_should_stack(m.hero_avail, exo_kit::SPLIT_STACK_BELOW);
            let side_w = if stacked {
                m.hero_avail
            } else {
                (m.hero_avail - card_size[0] - m.hero_gap).max(240.0)
            };
            let split = TwoColSplit::new(
                m.hero_avail,
                hero(item, img.as_ref(), source_px, card_size, scale),
                side_column(s, l, item, &m, side_w, photo_px),
            )
            .fixed_primary(card_size[0])
            .gap(Space::SPLIT)
            .stack_gap(Space::S24)
            .build();
            Some(
                ContentColumn::standard()
                    .start()
                    .gap(Space::None)
                    .child(split)
                    .build(),
            )
        }
        (None, _) => Some(
            ContentColumn::standard()
                .start()
                .gap(Space::None)
                .child(
                    el().key("captures-hero")
                        .size(m.hero_w, m.hero_h)
                        .radius(RADIUS_COVER)
                        .fill(placeholder_fill()),
                )
                .build(),
        ),
        (Some(_), None) => None,
    };

    let tabs_bar = row()
        .key("cap-tabs-bar")
        .w_full()
        .mt(if top.is_some() {
            SECTION_GAP_COMPACT
        } else {
            0.0
        })
        .justify_between()
        .center_y()
        .gap(SPACE_16)
        .child(
            PillTabs::new(
                "captures-tabs",
                "Show",
                active_tab,
                |s: &mut AppState, v, _| {
                    let tab = match v {
                        "clips" => "clips",
                        "screenshots" => "screenshots",
                        _ => "all",
                    };
                    s.captures_set_tab(tab);
                },
            )
            .tab("all", "All")
            .tab("clips", "Clips")
            .tab("screenshots", "Screenshots")
            .build(),
        )
        .children((!selecting && active_tab != "screenshots").then(|| {
            Btn::quiet("cap-select", "Select")
                .answer(s.answers.get("cap-select"))
                .icon(exo_kit::icon_select_many(16.0, FG))
                .tip("Select clips for a reel")
                .on_press(AppState::choose_clips)
                .press_on_return()
        }))
        .children(game_filter.map(|gf| {
            row()
                .key("captures-game-filter")
                .gap(SPACE_16)
                .center_y()
                .child(
                    text(format!("Showing {gf}"))
                        .font(type_body())
                        .color(fg_secondary()),
                )
                .child(
                    Btn::plain("captures-clear-game-filter", "Show all captures")
                        .pad_x(0.0)
                        .on_press(|s: &mut AppState| s.captures_clear_game_filter()),
                )
        }));

    let more = if game_filter.is_some() {
        0
    } else {
        list.map_or(0, |l| l.total.saturating_sub(l.items.len() as u32))
    };
    let grid = {
        let today = current_utc_ymd();
        let tile_sigs: Vec<_> = visible_items
            .iter()
            .map(|item| {
                let img = thumb_image(s, item, m.tile_w.max(m.tile_h), scale);
                let source_px = img
                    .as_ref()
                    .and_then(|i| media_dimensions(s, item, Some(i)));
                let img_sig = img
                    .and_then(|i| s.drawable_art(i, None))
                    .map(|(i, size)| (i.id(), size));
                let is_new = s.is_capture_highlighted(item);
                (img_sig, source_px, is_new)
            })
            .collect();
        let grid_ver = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            list.is_some().hash(&mut h);
            active_tab.hash(&mut h);
            game_filter.hash(&mut h);
            selected_id.hash(&mut h);
            ui.clips.picked.hash(&mut h);
            s.feedback.failed_tiles.hash(&mut h);
            m.cols.hash(&mut h);
            m.tile_w.to_bits().hash(&mut h);
            m.tile_h.to_bits().hash(&mut h);
            scale.to_bits().hash(&mut h);
            exo_kit::text_scale().to_bits().hash(&mut h);
            today.hash(&mut h);
            more.hash(&mut h);
            ui.loading_more.hash(&mut h);
            visible_items.len().hash(&mut h);
            for (item, (img_sig, source_px, is_new)) in visible_items.iter().zip(tile_sigs.iter()) {
                item.id.hash(&mut h);
                item.kind.hash(&mut h);
                item.game.hash(&mut h);
                item.saved_at.hash(&mut h);
                item.duration_ms.map(f64::to_bits).hash(&mut h);
                img_sig.hash(&mut h);
                source_px.hash(&mut h);
                is_new.hash(&mut h);
            }
            h.finish()
        };
        rune::memo("captures-grid", grid_ver, || {
            let mut grid = col()
                .w_full()
                .mt(SECTION_GAP_COMPACT)
                .gap(SECTION_GAP_COMPACT)
                .directional_focus();
            if visible_items.is_empty() && list.is_some() {
                let (empty_title, empty_body) = match (game_filter, active_tab) {
                    (Some(gf), "clips") => (
                        format!("No clips for {gf} yet"),
                        "Clear the game filter to see captures from other games.".into(),
                    ),
                    (Some(gf), "screenshots") => (
                        format!("No screenshots for {gf} yet"),
                        "Clear the game filter to see captures from other games.".into(),
                    ),
                    (Some(gf), _) => (
                        format!("No captures for {gf} yet"),
                        "Clear the game filter to see captures from other games.".into(),
                    ),
                    (None, "clips") => (
                        "No clips yet".into(),
                        "Save a replay or start a recording to see clips here.".into(),
                    ),
                    (None, "screenshots") => (
                        "No screenshots yet".into(),
                        "Take a screenshot in a game to see it here.".into(),
                    ),
                    (None, _) => ("No captures yet".into(), empty_words(s)),
                };
                let empty = crate::desktop::invitation(
                    "captures-tab-empty",
                    exo_kit::icon_camera(SPACE_24, FG),
                    &empty_title,
                    &empty_body,
                    vec![],
                );
                grid = grid.child(
                    row()
                        .w_full()
                        .justify_center()
                        .py(exo_kit::SPACE_64)
                        .child(empty),
                );
            } else {
                type CaptureDayGroup<'a> = (Cow<'static, str>, Vec<(&'a CaptureItemDto, usize)>);
                let mut groups: Vec<CaptureDayGroup<'_>> = Vec::new();
                for (idx, item) in visible_items.iter().enumerate() {
                    let bucket = day_bucket_at(&item.saved_at, today);
                    if groups.last().is_some_and(|(b, _)| *b == bucket) {
                        groups.last_mut().expect("group").1.push((*item, idx));
                    } else {
                        groups.push((bucket, vec![(*item, idx)]));
                    }
                }
                for (gi, (bucket, group_items)) in groups.into_iter().enumerate() {
                    let mut section = col()
                        .key(format!("cap-group-{gi}-{bucket}"))
                        .w_full()
                        .gap(SPACE_16);
                    if !bucket.is_empty() {
                        section = section.child(
                            text(bucket.into_owned())
                                .font(type_label())
                                .color(fg_secondary()),
                        );
                    }
                    for (ri, line) in group_items.chunks(m.cols).enumerate() {
                        let row_key = line.first().map_or_else(
                            || format!("cap-row-{gi}-{ri}"),
                            |(it, _)| format!("cap-row-{}", it.id),
                        );
                        section = section.child(row().key(row_key).gap(TILE_GAP).children(
                            line.iter().map(|&(item, idx)| {
                                let selected = ui.clips.picked.as_ref().map_or_else(
                                    || selected_id == Some(item.id.as_str()),
                                    |ids| ids.contains_key(&item.id),
                                );
                                let (img_sig, source_px, is_new) = tile_sigs[idx];
                                let ver = (
                                    item.id.as_str(),
                                    item.kind.as_str(),
                                    item.game.as_str(),
                                    item.duration_ms.map(f64::to_bits),
                                    m.tile_w.to_bits(),
                                    m.tile_h.to_bits(),
                                    scale.to_bits(),
                                    exo_kit::text_scale().to_bits(),
                                    (selecting, selected, s.feedback.failed_tiles.get(&item.id)),
                                    img_sig,
                                    source_px,
                                    is_new,
                                );
                                rune::memo(format!("cap-tile-{}", item.id), ver, || {
                                    tile(s, item, &m, scale, selected, is_new)
                                })
                            }),
                        ));
                    }
                    grid = grid.child(section);
                }
            }
            if more > 0 {
                let load_label = if ui.loading_more {
                    "Loading…"
                } else {
                    "Load more"
                };
                grid = grid.child(
                    row()
                        .key("captures-more-footer")
                        .gap(SPACE_24)
                        .py(SPACE_8)
                        .center_y()
                        .child(
                            text(format!(
                                "{more} older {}",
                                if more == 1 { "capture" } else { "captures" }
                            ))
                            .font(type_label())
                            .color(fg_secondary()),
                        )
                        .child(
                            Btn::plain("captures-load-more", load_label)
                                .pad_x(0.0)
                                .tip("Load older captures")
                                .disabled(ui.loading_more)
                                .on_press(|s: &mut AppState| s.captures_load_more())
                                .press_on_return(),
                        )
                        .child(
                            Btn::plain("captures-open-folder", "Open folder")
                                .pad_x(0.0)
                                .tip("Open captures folder in File Explorer")
                                .on_press(|s: &mut AppState| s.capture_open_folder())
                                .press_on_return(),
                        ),
                );
            }
            grid
        })
    };

    let bar_clearance =
        crate::capture_jobs::bar_bottom(s).map_or(0.0, |bottom| bottom + exo_kit::PENDING_BAR_H);
    let page = col()
        .w_full()
        .px(m.side)
        .pt(PAGE_TOP)
        .pb(PAGE_BOTTOM + bar_clearance)
        .child(
            ContentColumn::wide()
                .center()
                .gap(Space::None)
                .children(top)
                .child(tabs_bar)
                .child(grid)
                .build(),
        );

    let selected_for_key = selected_id.map(str::to_string);
    let key_cols = m.cols as isize;
    let mut scroll = col()
        .key("captures-view")
        .w_full()
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_resize_proportion(true)
        .scroll_margin(TOP_BAR_ROOM_INSET.max(bar_clearance))
        .scroll_fade(page_scroll_fade())
        .on_key(move |s: &mut AppState, ev, tx| {
            if ev.mods.ctrl || ev.mods.alt || ev.mods.logo || ev.mods.cmd {
                return false;
            }
            match ev.key {
                Key::Left => s.capture_step_selection(-1),
                Key::Right => s.capture_step_selection(1),
                Key::Up => s.capture_step_selection(-key_cols),
                Key::Down => s.capture_step_selection(key_cols),
                Key::Enter => {
                    let focused = tx.focused();
                    if (focused.is_none() || focused == Some("captures-view"))
                        && let Some(ref id) = selected_for_key
                    {
                        s.press_capture(id);
                        true
                    } else {
                        false
                    }
                }
                Key::Delete if selecting => true,
                Key::Delete => {
                    if tx.key_repeat() {
                        return true;
                    }
                    if let Some(ref id) = selected_for_key {
                        s.capture_arm_or_delete_ex(id, tx, true);
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            }
        })
        .on_key_up(|s: &mut AppState, ev, _| {
            if ev.key == Key::Delete {
                s.note_delete_key_up();
                return true;
            }
            false
        });
    if more > 0 && !ui.loading_more {
        scroll = scroll.on_scroll_tail_gap_if(320.0, |s: &mut AppState, far| {
            if !far
                && !s.media.captures_ui.loading_more
                && s.media.captures_ui.list.as_ref().is_some_and(|l| {
                    l.items.len() >= PAGE_LIMIT as usize && (l.total as usize) > l.items.len()
                })
            {
                s.captures_load_more();
                return true;
            }
            false
        });
    }
    // The grid can receive rows while an overlay hides it. Record the watermark only when the
    // uncovered page lays out, including when the last overlay closes without a list refresh.
    let visit = s
        .captures_page_visible()
        .then(|| {
            let previous = s.captures_last_seen_100ns();
            let (_, saved_at) = visible_items
                .iter()
                .filter_map(|it| {
                    crate::captures::parse_iso_utc_100ns(&it.saved_at).map(|ts| (ts, &it.saved_at))
                })
                .max_by_key(|(ts, _)| *ts)
                .filter(|(ts, _)| previous.is_none_or(|prev| *ts > prev))?;
            let saved_at = saved_at.clone();
            Some(
                el().key(format!("captures-visit-{saved_at}"))
                    .pin(Some(0.0), Some(0.0), None, None)
                    .on_layout_tx(move |s: &mut AppState, _, _| {
                        s.acknowledge_displayed_captures(&saved_at)
                    }),
            )
        })
        .flatten();
    measure(
        el().w_full()
            .h_full()
            .child(scroll.child(page).exo_page_scroll_bar())
            .children(visit),
    )
}
