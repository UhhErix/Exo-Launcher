mod copy_text;
mod trim;
pub(crate) use copy_text::TextRead;

use crate::captures_view::{day_bucket_label, format_file_size, thumb_image};
use crate::state::{
    AppState, HostStatus, Room, WAKE_CAPTURE_COPIED, WAKE_CAPTURE_DECODE, WAKE_CAPTURE_SAVE,
    WAKE_CAPTURE_VIDEO,
};
use exo_kit::LightboxState;
#[allow(unused_imports)]
use exo_kit::PixelsExt;
use exo_kit::image_canvas::{
    CanvasAnnotation, CanvasTool, CropRect, ImageCanvas, ImageCanvasState,
};
use exo_kit::{
    BG, Btn, BtnSize, FG, IconBtn, MOTION_FAST, MOTION_IN, MOTION_OUT, MOTION_REDUCED, RADIUS_PILL,
    SPACE_4, SPACE_8, SPACE_12, SPACE_16, SPACE_24, Slider, TOP_BAR_H, bad, fg_secondary,
    fg_tertiary, icon_arrow_right, icon_borderless, icon_check, icon_chevron_left,
    icon_chevron_right, icon_close, icon_collapse, icon_copy, icon_download, icon_edit,
    icon_folder_open, icon_forward, icon_fullscreen, icon_notes, icon_pause_filled, icon_play,
    icon_rotate_ccw, icon_snip, icon_sparkles, icon_trash, icon_volume, icon_volume_low,
    icon_volume_off, motion_reduced, scrim_fill, slider_drag_fraction, type_body, type_control,
    type_detail, type_tabular,
};
use exo_rpc::{
    CaptureItemDto, CaptureSaveEditReply, CaptureSavedEvent, METHOD_CAPTURE_SAVE_EDIT,
    format_duration_ms,
};
use rune::{
    ClipboardContent, ClipboardImage, Color, El, Key, KeyEvent, LineCap, MagnifyEvent,
    Path as ShapePath, Phase, Pixels, Player, PlayerState, Shape, SpringPair, SurfaceFit,
    Transition, Tx, WheelEvent, canvas, col, el, row, text,
};
use serde_json::json;
use std::collections::VecDeque;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

const MAX_ZOOM: f32 = 8.0;
const COPIED_FEEDBACK_SECS: f64 = 1.8;
const VIDEO_SEEK_STEP_SECS: f64 = 5.0;
const EDITOR_COMPACT_BELOW: f32 = 960.0;
const VIEWER_COMPACT_BELOW: f32 = 820.0;
pub(crate) const VIDEO_BAR_H: f32 = 56.0;
pub const MAX_UNDO_STEPS: usize = 64;
pub const MAX_DECODE_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_DECODE_DIM: u32 = 16_384;
pub const MAX_DECODE_PIXELS: u64 = 64_000_000;
const SAVE_EDIT_CHUNK_BYTES: usize = 384 * 1024;

const PEN_COLOR: Color = Color {
    r: 0.96,
    g: 0.24,
    b: 0.20,
    a: 1.0,
};
const HIGHLIGHTER_COLOR: Color = Color {
    r: 1.0,
    g: 0.88,
    b: 0.12,
    a: 0.38,
};
const PEN_WIDTH: f32 = 4.0;
const HIGHLIGHTER_WIDTH: f32 = 18.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnipTool {
    Crop,
    Pen,
    Highlighter,
    Arrow,
    Rect,
}

impl SnipTool {
    pub const ALL: [Self; 5] = [
        Self::Crop,
        Self::Pen,
        Self::Highlighter,
        Self::Arrow,
        Self::Rect,
    ];

    pub fn apply(self, canvas: &mut ImageCanvasState) {
        match self {
            Self::Crop => canvas.set_tool(CanvasTool::Crop),
            Self::Pen => {
                canvas.set_tool(CanvasTool::Freehand);
                canvas.set_color(PEN_COLOR);
                canvas.set_stroke_width(PEN_WIDTH);
            }
            Self::Highlighter => {
                canvas.set_tool(CanvasTool::Freehand);
                canvas.set_color(HIGHLIGHTER_COLOR);
                canvas.set_stroke_width(HIGHLIGHTER_WIDTH);
            }
            Self::Arrow => {
                canvas.set_tool(CanvasTool::Arrow);
                canvas.set_color(PEN_COLOR);
                canvas.set_stroke_width(PEN_WIDTH);
            }
            Self::Rect => {
                canvas.set_tool(CanvasTool::Rect);
                canvas.set_color(PEN_COLOR);
                canvas.set_stroke_width(PEN_WIDTH);
                canvas.set_rect_fill(None);
            }
        }
    }

    pub fn step(self, delta: isize) -> Self {
        let cur = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        let len = Self::ALL.len() as isize;
        let next = (cur as isize + delta).rem_euclid(len) as usize;
        Self::ALL[next]
    }
}

#[derive(Clone)]
pub struct DecodedCapture {
    pub path: Option<PathBuf>,
    pub pixels: Pixels,
    pub size: [u32; 2],
    pub decode_count: usize,
}

impl std::fmt::Debug for DecodedCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecodedCapture")
            .field("path", &self.path)
            .field("size", &self.size)
            .field("decode_count", &self.decode_count)
            .finish()
    }
}

pub enum DecodeOutcome {
    Ok(DecodedCapture),
    TooLarge(String),
    Failed(String),
}

pub struct PendingDecode {
    pub generation: u64,
}

impl std::fmt::Debug for PendingDecode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingDecode")
            .field("generation", &self.generation)
            .finish()
    }
}

struct DecodeJob {
    generation: u64,
    path: PathBuf,
}

/// One bounded decode thread shared by every slide. A newer request bumps
/// the latest generation; the worker drops any queued job that is no longer
/// the latest before it reads or decodes a single byte, so quickly flipping
/// through captures can never run more than one full-image decode at a time.
pub struct DecodeWorker {
    jobs: mpsc::Sender<DecodeJob>,
    results: mpsc::Receiver<(u64, DecodeOutcome)>,
    latest: Arc<AtomicU64>,
    #[cfg(test)]
    starts: Arc<AtomicUsize>,
    #[cfg(test)]
    skipped: Arc<AtomicUsize>,
    #[cfg(test)]
    peak: Arc<AtomicUsize>,
}

impl std::fmt::Debug for DecodeWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecodeWorker").finish()
    }
}

/// Identity of one editor session and one save started from it. A worker or
/// host reply may only touch the editor it came from, and only while that
/// editor is still showing the same save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveOpId {
    pub editor: u64,
    pub generation: u64,
}

#[derive(Clone)]
struct SaveTarget {
    id: SaveOpId,
    revision: u64,
    content: EditorSnapshot,
    original_item_id: String,
    original_rel_path: String,
    original_source_path: Option<PathBuf>,
}

struct SaveJob {
    target: SaveTarget,
    image: Arc<DecodedCapture>,
    chunked: bool,
}

enum SaveWorkerOutcome {
    Ready {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        clipboard: Option<ClipboardImage>,
        png: Option<Vec<u8>>,
        chunk_base64: Vec<String>,
    },
    Failed(String),
}

struct SaveWorkerResult {
    target: SaveTarget,
    outcome: SaveWorkerOutcome,
}

/// One bounded save worker. Export, PNG encoding and chunk base64 all happen
/// here, never on the UI thread, so a 5K snip keeps the editor responsive.
pub struct SaveWorker {
    jobs: mpsc::Sender<SaveJob>,
    results: mpsc::Receiver<SaveWorkerResult>,
}

impl std::fmt::Debug for SaveWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaveWorker").finish()
    }
}

pub struct SaveUpload {
    target: SaveTarget,
    chunks: Arc<Vec<String>>,
    next: usize,
    token: Option<String>,
    id_opt: Option<String>,
    rel_opt: Option<String>,
    exported: (u32, u32, Vec<u8>),
}

impl SaveUpload {
    #[cfg(test)]
    pub(crate) fn op(&self) -> SaveOpId {
        self.target.id
    }
}

impl std::fmt::Debug for SaveUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaveUpload")
            .field("op", &self.target.id)
            .field("next", &self.next)
            .finish()
    }
}

impl DecodeWorker {
    #[cfg(test)]
    pub(crate) fn starts(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn skipped(&self) -> usize {
        self.skipped.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn peak_concurrency(&self) -> usize {
        self.peak.load(Ordering::SeqCst)
    }
}

/// The one element focus lands on once a deferred room switch runs. A bumper
/// carries the tab it asked for, so the controller reaches it after the save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusTarget {
    pub key: String,
    pub ring: bool,
}

/// Where the user asked to go, held while a dirty editor asks first.
/// Stores the whole compound action (room + tour start, room + Spotify URI,
/// page + filter, etc.) so accepting executes the exact request and Keep
/// editing runs none of it.
#[derive(Debug, Clone)]
pub enum PendingNav {
    Room {
        room: Room,
        focus: Option<FocusTarget>,
    },
    DiscordMessage {
        id: String,
        channel: String,
    },
    /// A back/forward history move: the index and the room change together,
    /// and only once the editor has been answered.
    History {
        room: Room,
        index: usize,
    },
    /// The Captures page: it lives in the Library room.
    Captures {
        game_filter: Option<String>,
    },
    /// Start or jump to a Guided Tour step.
    Tour {
        start: bool,
        step: usize,
    },
    /// Open Music room and play or navigate to a resolved Spotify URI.
    SpotifyUri {
        uri: String,
        kind: String,
    },
    /// Open Music room to a specific panel (Sound / Queue) and exit immersion.
    MusicPanel {
        panel: crate::media_state::MusicPanel,
    },
    /// Open Library and select a specific game.
    LibraryGame {
        id: String,
        record_history: bool,
    },
    LibraryNewFolder,
    LibraryAddGame,
    LibraryRefresh,
}

/// Every leave action names its destination. One decision function
/// (request_destination) takes it, so no caller can discard strokes on its own.
#[derive(Debug, Clone)]
pub enum Destination {
    Nav(PendingNav),
    /// Escape on a dirty editor: the destination is leaving the editor itself.
    Close,
}

/// The only question a dirty editor ever asks. It owns its destination and the
/// editor session it belongs to; nothing else may hold either.
#[derive(Debug, Clone)]
pub struct PromptState {
    pub destination: Destination,
    pub editor: Option<u64>,
}

/// A save the user answered for. The destination is captured when the answer
/// is given, not read back from whatever prompt happens to be visible when the
/// host replies; a later tab or notice cannot redirect it.
#[derive(Debug, Clone)]
pub struct PendingAfterSave {
    pub op: SaveOpId,
    pub destination: Destination,
}

#[derive(Clone, PartialEq)]
pub(crate) struct EditorSnapshot {
    annotations: Vec<CanvasAnnotation>,
    crop: Option<CropRect>,
}

pub struct CaptureViewerState {
    pub item: CaptureItemDto,
    pub path: Option<PathBuf>,
    pub slides: Vec<CaptureItemDto>,
    pub lightbox: LightboxState,
    pub stage_size: [f32; 2],
    pub pan_drag_origin: Option<[f32; 2]>,
    pub image: Option<DecodedCapture>,
    pub decode_error: Option<String>,
    pub decoding: bool,
    pub player: Option<Player>,
    pub video_playing: bool,
    pub video_time: f64,
    pub video_duration: f64,
    pub video_volume: f32,
    pub video_muted: bool,
    pub video_fullscreen: bool,
    pub video_scrubbing: bool,
    trim: Option<trim::Trim>,
    pub copied_feedback_until: Option<f64>,
}

impl std::fmt::Debug for CaptureViewerState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureViewerState")
            .field("item_id", &self.item.id)
            .field("kind", &self.item.kind)
            .field("slides", &self.slides.len())
            .field("video_playing", &self.video_playing)
            .field("video_fullscreen", &self.video_fullscreen)
            .finish()
    }
}

pub struct SnipEditorState {
    pub exec_id: u64,
    pub item: CaptureItemDto,
    pub original_item_id: String,
    pub original_rel_path: String,
    pub original_source_path: Option<PathBuf>,
    pub path: Option<PathBuf>,
    pub image: Arc<DecodedCapture>,
    revision: u64,
    pub decode_error: Option<String>,
    pub decoding: bool,
    pub canvas: ImageCanvasState,
    annotations: Vec<CanvasAnnotation>,
    crop: Option<CropRect>,
    undo_history: VecDeque<EditorSnapshot>,
    redo_history: Vec<EditorSnapshot>,
    pub tool: SnipTool,
    pub stage_size: [f32; 2],
    pub saving: bool,
    save_generation: u64,
    pub saved_edited_path: Option<PathBuf>,
    pub copied_feedback_until: Option<f64>,
}

impl std::fmt::Debug for SnipEditorState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnipEditorState")
            .field("item_id", &self.item.id)
            .field("tool", &self.tool)
            .field("dirty", &self.is_dirty())
            .field("saving", &self.saving)
            .field("decode_count", &self.image.decode_count)
            .finish()
    }
}

impl SnipEditorState {
    pub fn is_dirty(&self) -> bool {
        if !self.annotations.is_empty() {
            return true;
        }
        let [w, h] = self.image.size;
        self.crop.is_some_and(|c| c != CropRect::full(w, h))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_history.is_empty()
    }

    #[cfg(test)]
    pub fn undo_len(&self) -> usize {
        self.undo_history.len()
    }

    #[cfg(test)]
    pub fn annotations_len(&self) -> usize {
        self.annotations.len()
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub(crate) fn snapshot(&self) -> EditorSnapshot {
        EditorSnapshot {
            annotations: self.annotations.clone(),
            crop: self.crop,
        }
    }

    fn push_undo_snapshot(&mut self, snap: EditorSnapshot) {
        if self.undo_history.len() >= MAX_UNDO_STEPS {
            self.undo_history.pop_front();
        }
        self.undo_history.push_back(snap);
        self.redo_history.clear();
    }

    fn reset_live_canvas(&mut self) {
        let mut live = ImageCanvasState::new(self.image.size[0], self.image.size[1]);
        self.tool.apply(&mut live);
        if let Some(c) = self.crop {
            live.set_crop(Some(c));
        }
        self.canvas = live;
    }

    #[cfg(test)]
    pub fn push_annotation_bounded(&mut self, ann: CanvasAnnotation) {
        let prev = self.snapshot();
        self.push_undo_snapshot(prev);
        self.annotations.push(ann);
        self.bump_revision();
        self.reset_live_canvas();
    }

    #[cfg(test)]
    pub fn set_crop_bounded(&mut self, crop: Option<CropRect>) {
        let [nw, nh] = self.image.size;
        let clamped =
            crop.map(|c| CropRect::clamped(c.x, c.y, c.w, c.h, nw as f32, nh as f32, 16.0));
        if self.crop == clamped {
            return;
        }
        let prev = self.snapshot();
        self.push_undo_snapshot(prev);
        self.crop = clamped;
        self.bump_revision();
        self.reset_live_canvas();
    }

    fn commit_live_canvas_change(&mut self) {
        let new_anns: Vec<CanvasAnnotation> = self.canvas.annotations().to_vec();
        let live_crop = self.canvas.crop();
        let crop_changed = live_crop != self.crop
            && !(self.crop.is_none()
                && live_crop == Some(CropRect::full(self.image.size[0], self.image.size[1])));
        if new_anns.is_empty() && !crop_changed {
            return;
        }
        let prev = self.snapshot();
        self.push_undo_snapshot(prev);
        self.annotations.extend(new_anns);
        if crop_changed {
            self.crop = live_crop;
        }
        self.bump_revision();
        self.reset_live_canvas();
    }

    fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_history.pop_back() else {
            return false;
        };
        let cur = self.snapshot();
        self.redo_history.push(cur);
        self.annotations = prev.annotations;
        self.crop = prev.crop;
        self.bump_revision();
        self.reset_live_canvas();
        true
    }

    fn redo(&mut self) -> bool {
        let Some(next) = self.redo_history.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.undo_history.len() >= MAX_UNDO_STEPS {
            self.undo_history.pop_front();
        }
        self.undo_history.push_back(cur);
        self.annotations = next.annotations;
        self.crop = next.crop;
        self.bump_revision();
        self.reset_live_canvas();
        true
    }

    fn reset_after_save(&mut self, w: u32, h: u32, rgba: Vec<u8>, new_path: Option<PathBuf>) {
        self.image = Arc::new(DecodedCapture {
            path: new_path.or_else(|| self.path.clone()),
            pixels: Pixels::from_rgba(w, h, rgba),
            size: [w, h],
            decode_count: self.image.decode_count,
        });
        self.annotations.clear();
        self.crop = None;
        self.undo_history.clear();
        self.redo_history.clear();
        self.bump_revision();
        self.reset_live_canvas();
    }
}

impl DecodedCapture {
    fn export_edit(
        &self,
        annotations: &[CanvasAnnotation],
        crop: Option<CropRect>,
    ) -> Result<(u32, u32, Vec<u8>), rune::ImageError> {
        let mut tmp = ImageCanvasState::new(self.size[0], self.size[1]);
        for ann in annotations {
            tmp.push_annotation(ann.clone());
        }
        if let Some(c) = crop {
            tmp.set_crop(Some(c));
        }
        tmp.export_rgba(&self.pixels)
    }
}

#[derive(Debug)]
pub enum CaptureOverlay {
    Viewer(Box<CaptureViewerState>),
    Editor(Box<SnipEditorState>),
}

fn overlay_transition() -> Transition {
    let pair = if motion_reduced() {
        SpringPair::new(MOTION_REDUCED, MOTION_REDUCED)
    } else {
        SpringPair::new(MOTION_IN, MOTION_OUT)
    };
    Transition::opacity().springs(pair)
}

fn quiet_control_surface() -> Color {
    FG.alpha(0.08)
}

pub(crate) fn compute_viewer_image_layout(
    img_px: [u32; 2],
    stage: [f32; 2],
    scale: f32,
    zoom: f32,
) -> (f32, f32, f32, i32) {
    let s = scale.max(0.5);
    let nat_w = (img_px[0] as f32 / s).max(1.0);
    let nat_h = (img_px[1] as f32 / s).max(1.0);
    let sw = stage[0].max(64.0);
    let sh = stage[1].max(64.0);
    let fit_scale = (sw / nat_w).min(sh / nat_h).min(1.0);
    let effective = (fit_scale * zoom.max(0.1)).clamp(0.05, MAX_ZOOM);
    let disp_w = (nat_w * effective).round().max(1.0);
    let disp_h = (nat_h * effective).round().max(1.0);
    let pct = (effective * 100.0).round() as i32;
    (disp_w, disp_h, fit_scale, pct)
}

fn clamp_viewer_pan(pan: [f32; 2], disp: [f32; 2], stage: [f32; 2]) -> [f32; 2] {
    let max_x = ((disp[0] - stage[0]) * 0.5).max(0.0);
    let max_y = ((disp[1] - stage[1]) * 0.5).max(0.0);
    [pan[0].clamp(-max_x, max_x), pan[1].clamp(-max_y, max_y)]
}

pub(crate) fn is_safe_relative_capture_path(rel: &str) -> bool {
    let trimmed = rel.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || trimmed.contains(':')
        || trimmed.contains('\0')
    {
        return false;
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return false;
    }
    let mut normal_count = 0usize;
    for comp in p.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s.ends_with('.') || s.ends_with(' ') {
                    return false;
                }
                normal_count += 1;
            }
            _ => return false,
        }
    }
    normal_count > 0
}

pub(crate) fn current_capture_status_folder(s: &AppState) -> Option<&str> {
    s.media
        .capture_status
        .as_ref()
        .and_then(|st| st.folder.as_deref())
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .or_else(|| {
            s.media
                .capture_status
                .as_ref()
                .and_then(|st| st.settings.as_ref())
                .map(|cfg| cfg.folder.trim())
                .filter(|f| !f.is_empty())
        })
}

pub(crate) fn same_capture_folder(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> &str {
        s.trim().trim_end_matches(['\\', '/'])
    }
    norm(a).eq_ignore_ascii_case(norm(b))
}

fn captures_root_folder(s: &AppState) -> Option<&str> {
    current_capture_status_folder(s)
        .or(s.media.captures_ui.catalog_folder.as_deref())
        .or_else(|| {
            s.media
                .captures_ui
                .list
                .as_ref()
                .and_then(|l| l.folder.as_deref())
        })
        .map(str::trim)
        .filter(|f| !f.is_empty())
}

pub(crate) fn resolve_capture_path(s: &AppState, item: &CaptureItemDto) -> Option<PathBuf> {
    let rel = item.rel_path.trim();
    if !is_safe_relative_capture_path(rel) {
        return None;
    }
    let root = captures_root_folder(s)?;
    Some(PathBuf::from(root).join(rel))
}

pub(crate) fn decode_capture_image_checked(path: &Path) -> DecodeOutcome {
    let Ok(meta) = std::fs::metadata(path) else {
        return DecodeOutcome::Failed("Exo couldn’t read that capture image.".into());
    };
    if meta.len() > MAX_DECODE_FILE_BYTES {
        return DecodeOutcome::TooLarge(
            "This image is too large to open in Exo (over 64 MB).".into(),
        );
    }
    let probed_dims = std::fs::File::open(path)
        .ok()
        .and_then(|mut f| {
            use std::io::Read;
            let mut hdr = [0u8; 24];
            f.read_exact(&mut hdr).ok()?;
            if &hdr[0..8] == b"\x89PNG\r\n\x1a\n" && &hdr[12..16] == b"IHDR" {
                let w = u32::from_be_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
                let h = u32::from_be_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]);
                Some((w, h))
            } else {
                None
            }
        })
        .or_else(|| image::image_dimensions(path).ok());
    if let Some((w, h)) = probed_dims {
        if w == 0 || h == 0 {
            return DecodeOutcome::Failed("That capture image has invalid dimensions.".into());
        }
        if w > MAX_DECODE_DIM
            || h > MAX_DECODE_DIM
            || (u64::from(w) * u64::from(h)) > MAX_DECODE_PIXELS
        {
            return DecodeOutcome::TooLarge(format!(
                "This image ({w} × {h}) is too large to open in Exo."
            ));
        }
    }
    let Ok(bytes) = std::fs::read(path) else {
        return DecodeOutcome::Failed("Exo couldn’t read that capture image.".into());
    };
    if bytes.len() as u64 > MAX_DECODE_FILE_BYTES {
        return DecodeOutcome::TooLarge(
            "This image is too large to open in Exo (over 64 MB).".into(),
        );
    }
    let pixels = if let Ok(px) = Pixels::from_png(&bytes) {
        px
    } else {
        let Ok(img) = image::load_from_memory(&bytes) else {
            return DecodeOutcome::Failed("Exo couldn’t decode that capture image.".into());
        };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        if w == 0 || h == 0 {
            return DecodeOutcome::Failed("That capture image has invalid dimensions.".into());
        }
        if w > MAX_DECODE_DIM
            || h > MAX_DECODE_DIM
            || (u64::from(w) * u64::from(h)) > MAX_DECODE_PIXELS
        {
            return DecodeOutcome::TooLarge(format!(
                "This image ({w} × {h}) is too large to open in Exo."
            ));
        }
        Pixels::from_rgba(w, h, rgba.into_raw())
    };
    let (w, h) = pixels.size();
    if w == 0 || h == 0 {
        return DecodeOutcome::Failed("That capture image has invalid dimensions.".into());
    }
    if w > MAX_DECODE_DIM || h > MAX_DECODE_DIM || (u64::from(w) * u64::from(h)) > MAX_DECODE_PIXELS
    {
        return DecodeOutcome::TooLarge(format!(
            "This image ({w} × {h}) is too large to open in Exo."
        ));
    }
    DecodeOutcome::Ok(DecodedCapture {
        path: Some(path.to_path_buf()),
        pixels,
        size: [w, h],
        decode_count: 1,
    })
}

fn fallback_decoded_capture(s: &AppState, item: &CaptureItemDto) -> DecodedCapture {
    if let Some(img) = thumb_image(s, item, 1280.0, s.effective_scale()) {
        let (w, h) = img.pixels().size();
        if w > 0 && h > 0 {
            return DecodedCapture {
                path: None,
                pixels: img.pixels().clone(),
                size: [w, h],
                decode_count: 0,
            };
        }
    }
    let placeholder = Pixels::from_rgba(2, 2, [16, 16, 16, 255].repeat(4));
    DecodedCapture {
        path: None,
        pixels: placeholder,
        size: [2, 2],
        decode_count: 0,
    }
}

pub(crate) fn beside_edited_path(source: &Path) -> PathBuf {
    let dir = source.parent().unwrap_or_else(|| Path::new("."));
    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("capture");
    let first = dir.join(format!("{stem} edited.png"));
    if !first.exists() {
        return first;
    }
    for n in 2..=9999 {
        let cand = dir.join(format!("{stem} edited {n}.png"));
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{stem} edited.png"))
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn run_save_job(job: &SaveJob) -> SaveWorkerOutcome {
    let edits = &job.target.content;
    let Ok((width, height, rgba)) = job.image.export_edit(&edits.annotations, edits.crop) else {
        return SaveWorkerOutcome::Failed("Exo couldn’t export that edited snip.".into());
    };
    let Ok(png) = rune::encode_png_rgba8(width, height, &rgba) else {
        return SaveWorkerOutcome::Failed("Exo couldn’t encode that edited PNG.".into());
    };
    let chunk_base64 = if job.chunked {
        png.chunks(SAVE_EDIT_CHUNK_BYTES)
            .map(base64_encode)
            .collect()
    } else {
        Vec::new()
    };
    let clipboard = ClipboardImage::from_rgba(width, height, &rgba);
    SaveWorkerOutcome::Ready {
        width,
        height,
        rgba,
        clipboard,
        png: (!job.chunked).then_some(png),
        chunk_base64,
    }
}

impl CaptureViewerState {
    fn sync_video_clock(&mut self, time: f64, state: PlayerState) -> bool {
        let playing = match state {
            PlayerState::Playing => true,
            PlayerState::Loading => self.video_playing,
            _ => false,
        };
        let changed = self.video_playing != playing;
        self.video_playing = playing;
        if self.video_scrubbing {
            return changed;
        }
        // The decoder shows the previous picture at a cut. Keep the cursor on the cut for replay.
        if matches!(state, PlayerState::Ready)
            && self
                .trim_bounds()
                .is_some_and(|(_, end)| self.video_time == end)
        {
            return changed;
        }
        let time = if matches!(state, PlayerState::Ended) && self.video_duration > 0.0 {
            self.video_duration
        } else {
            time
        };
        if time != self.video_time
            && (!playing
                || time.floor() != self.video_time.floor()
                || (time - self.video_time).abs() > 0.05)
        {
            self.video_time = time;
            return true;
        }
        changed
    }
}

fn format_viewer_time(secs: f64) -> String {
    let secs = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
    format_duration_ms(secs * 1000.0)
}

fn format_meta_line(item: &CaptureItemDto, image_size: Option<[u32; 2]>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let game = item.game.trim();
    parts.push(if game.is_empty() {
        "Desktop".to_string()
    } else {
        game.to_string()
    });
    let date = day_bucket_label(&item.saved_at);
    if !date.is_empty() {
        parts.push(date);
    }
    let size = format_file_size(item.size_bytes);
    if size != "—" {
        parts.push(size);
    }
    if item.kind == "screenshot" {
        if let Some([w, h]) = image_size
            && w > 2
            && h > 2
        {
            parts.push(format!("{w} \u{00d7} {h}"));
        }
    } else if let Some(ms) = item.duration_ms
        && ms > 0.0
    {
        parts.push(format_duration_ms(ms));
    }
    parts.join(" · ")
}

fn make_video_player(path: &Path, volume: f32, muted: bool) -> Option<Player> {
    if !path.is_file() {
        return None;
    }
    let player = Player::file(path);
    player.set_volume(volume.clamp(0.0, 1.0));
    #[cfg(test)]
    {
        let _ = muted;
        player.set_muted(true);
    }
    #[cfg(not(test))]
    {
        player.set_muted(muted);
        player.play();
    }
    Some(player)
}

fn rect_shape_path(x: f32, y: f32, w: f32, h: f32) -> ShapePath {
    ShapePath::new()
        .move_to([x, y])
        .line_to([x + w, y])
        .line_to([x + w, y + h])
        .line_to([x, y + h])
        .close()
}

fn arrow_wings(from: [f32; 2], to: [f32; 2], width: f32) -> Option<([f32; 2], [f32; 2])> {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let len = dx.hypot(dy);
    if len < 1.0 {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    let head = (width * 3.5).max(12.0).min(len * 0.45);
    let wing = head * 0.55;
    let bx = to[0] - ux * head;
    let by = to[1] - uy * head;
    Some((
        [bx - uy * wing, by + ux * wing],
        [bx + uy * wing, by - ux * wing],
    ))
}

fn paint_committed_annotations(annotations: &[CanvasAnnotation], natural: [u32; 2]) -> Shape {
    let nw = natural[0].max(1) as f32;
    let nh = natural[1].max(1) as f32;
    let mut shape = Shape::new().view_box(nw, nh);
    for ann in annotations {
        match ann {
            CanvasAnnotation::Stroke {
                points,
                color,
                width,
            } => {
                if points.len() == 1 {
                    let p = points[0];
                    shape = shape.line(p, [p[0] + 0.01, p[1]], *width, LineCap::Round, *color);
                } else if points.len() >= 2 {
                    shape = shape.stroke(points.clone(), *width, *color);
                }
            }
            CanvasAnnotation::Arrow {
                from,
                to,
                color,
                width,
            } => {
                shape = shape.line(*from, *to, *width, LineCap::Round, *color);
                if let Some((w1, w2)) = arrow_wings(*from, *to, *width) {
                    shape = shape.line(*to, w1, *width, LineCap::Round, *color);
                    shape = shape.line(*to, w2, *width, LineCap::Round, *color);
                }
            }
            CanvasAnnotation::Rect {
                x,
                y,
                w,
                h,
                color,
                width,
                fill,
            } => {
                let path = rect_shape_path(*x, *y, *w, *h);
                if let Some(bg) = fill {
                    shape = shape.fill_path(&path, *bg);
                }
                if *width > 0.0 {
                    shape = shape.stroke_path(&path, *width, LineCap::Butt, *color);
                }
            }
        }
    }
    // The ImageCanvas below already paints the crop scrim, border and handles.
    // Painting a second scrim here double-darkened the cropped-out area and
    // dimmed the handles; this layer carries only the committed marks.
    shape
}

impl AppState {
    pub fn capture_overlay_open(&self) -> bool {
        self.media.captures_ui.overlay.is_some()
    }

    pub fn capture_viewer_open(&self) -> bool {
        matches!(
            self.media.captures_ui.overlay,
            Some(CaptureOverlay::Viewer(_))
        )
    }

    pub fn snip_editor_open(&self) -> bool {
        matches!(
            self.media.captures_ui.overlay,
            Some(CaptureOverlay::Editor(_))
        )
    }

    pub fn capture_viewer_fullscreen(&self) -> bool {
        matches!(
            self.media.captures_ui.overlay,
            Some(CaptureOverlay::Viewer(ref v)) if v.video_fullscreen
        )
    }

    /// Whether a new snip must stay quiet because a game owns the screen.
    ///
    /// The daemon inspects the real foreground window (full-monitor borderless
    /// or exclusive window, including an F11 browser) and reports it as
    /// inGame. A tracked game merely running minimised or in the background no
    /// longer suppresses the editor: that used to hide the snip editor behind
    /// an ordinary browser or desktop.
    pub fn is_in_fullscreen_game(&self, ev_in_game: bool) -> bool {
        ev_in_game
    }

    pub fn has_blocking_modal_for_snip(&self) -> bool {
        self.today.messages_open
            || self.settings_open
            || (self.media.captures_ui.open && self.media.captures_ui.clips.dialog_open())
            || self.downloads.open
            || self.key_modal_open
            || self.wp4.report_open
            || self.palette_open
            || self.whats_new.sheet_open
            || self.chrome.shortcuts_open
            || self.web_host.is_open()
            || self.props_open
            || self.setup.beat.is_some()
    }

    pub fn capture_overlay_blocks_snip(&self) -> bool {
        match self.media.captures_ui.overlay {
            Some(CaptureOverlay::Editor(ref ed)) => ed.is_dirty() || ed.saving,
            Some(CaptureOverlay::Viewer(ref v)) => v.video_fullscreen,
            None => false,
        }
    }

    fn ensure_decode_worker(&mut self) -> bool {
        if self.media.captures_ui.decode_worker.is_some() {
            return true;
        }
        let (job_tx, job_rx) = mpsc::channel::<DecodeJob>();
        let (res_tx, res_rx) = mpsc::channel::<(u64, DecodeOutcome)>();
        let latest = Arc::new(AtomicU64::new(self.media.captures_ui.decode_gen));
        let latest_thread = Arc::clone(&latest);
        #[cfg(test)]
        let starts = Arc::new(AtomicUsize::new(0));
        #[cfg(test)]
        let skipped = Arc::new(AtomicUsize::new(0));
        #[cfg(test)]
        let peak = Arc::new(AtomicUsize::new(0));
        #[cfg(test)]
        let starts_thread = Arc::clone(&starts);
        #[cfg(test)]
        let skipped_thread = Arc::clone(&skipped);
        #[cfg(test)]
        let peak_thread = Arc::clone(&peak);
        #[cfg(test)]
        let live_thread = Arc::new(AtomicUsize::new(0));
        let handle = self.handle.clone();
        let spawned = std::thread::Builder::new()
            .name("exo-cap-decode".into())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    if latest_thread.load(Ordering::SeqCst) != job.generation {
                        #[cfg(test)]
                        skipped_thread.fetch_add(1, Ordering::SeqCst);
                        continue;
                    }
                    #[cfg(test)]
                    {
                        starts_thread.fetch_add(1, Ordering::SeqCst);
                        let live = live_thread.fetch_add(1, Ordering::SeqCst) + 1;
                        peak_thread.fetch_max(live, Ordering::SeqCst);
                    }
                    let outcome = decode_capture_image_checked(&job.path);
                    #[cfg(test)]
                    live_thread.fetch_sub(1, Ordering::SeqCst);
                    if latest_thread.load(Ordering::SeqCst) != job.generation {
                        continue;
                    }
                    if res_tx.send((job.generation, outcome)).is_err() {
                        break;
                    }
                    if let Some(ref h) = handle {
                        h.wake();
                    }
                }
            });
        if spawned.is_err() {
            return false;
        }
        self.media.captures_ui.decode_worker = Some(DecodeWorker {
            jobs: job_tx,
            results: res_rx,
            latest,
            #[cfg(test)]
            starts,
            #[cfg(test)]
            skipped,
            #[cfg(test)]
            peak,
        });
        true
    }

    fn fail_capture_decode(&mut self, message: &str) {
        self.media.captures_ui.decode_pending = None;
        match self.media.captures_ui.overlay {
            Some(CaptureOverlay::Viewer(ref mut v)) => {
                v.decoding = false;
                v.decode_error = Some(message.to_string());
            }
            Some(CaptureOverlay::Editor(ref mut ed)) => {
                ed.decoding = false;
                ed.decode_error = Some(message.to_string());
            }
            None => {}
        }
    }

    pub(crate) fn cancel_capture_decode(&mut self) {
        let ui = &mut self.media.captures_ui;
        ui.decode_pending = None;
        ui.decode_gen = ui.decode_gen.wrapping_add(1).max(1);
        if let Some(ref worker) = ui.decode_worker {
            worker.latest.store(ui.decode_gen, Ordering::SeqCst);
        }
    }

    fn start_capture_decode(&mut self, path: PathBuf) {
        let generation = self.media.captures_ui.decode_gen.wrapping_add(1).max(1);
        self.media.captures_ui.decode_gen = generation;
        if !self.ensure_decode_worker() {
            self.fail_capture_decode("Exo couldn’t start reading that capture.");
            return;
        }
        let sent = {
            let worker = self
                .media
                .captures_ui
                .decode_worker
                .as_ref()
                .expect("decode worker just ensured");
            worker.latest.store(generation, Ordering::SeqCst);
            worker.jobs.send(DecodeJob { generation, path }).is_ok()
        };
        if !sent {
            self.media.captures_ui.decode_worker = None;
            self.fail_capture_decode("Exo couldn’t start reading that capture.");
            return;
        }
        self.media.captures_ui.decode_pending = Some(PendingDecode { generation });
    }

    fn apply_decode_outcome(&mut self, outcome: DecodeOutcome) {
        match self.media.captures_ui.overlay {
            Some(CaptureOverlay::Viewer(ref mut v)) => {
                v.decoding = false;
                match outcome {
                    DecodeOutcome::Ok(decoded) => {
                        v.image = Some(decoded);
                        v.decode_error = None;
                    }
                    DecodeOutcome::TooLarge(msg) | DecodeOutcome::Failed(msg) => {
                        v.image = None;
                        v.decode_error = Some(msg);
                    }
                }
            }
            Some(CaptureOverlay::Editor(ref mut ed)) => {
                ed.decoding = false;
                match outcome {
                    DecodeOutcome::Ok(decoded) => {
                        let [w, h] = decoded.size;
                        ed.image = Arc::new(decoded);
                        ed.decode_error = None;
                        if !ed.is_dirty() {
                            ed.canvas = ImageCanvasState::new(w, h);
                            ed.tool.apply(&mut ed.canvas);
                        }
                    }
                    DecodeOutcome::TooLarge(msg) | DecodeOutcome::Failed(msg) => {
                        ed.decode_error = Some(msg);
                    }
                }
            }
            None => {}
        }
    }

    pub(crate) fn poll_capture_decode(&mut self, mut tx: Option<&mut Tx>) -> bool {
        #[cfg(test)]
        if self.media.captures_ui.hold_decode_in_tests {
            return false;
        }
        let Some(generation) = self
            .media
            .captures_ui
            .decode_pending
            .as_ref()
            .map(|p| p.generation)
        else {
            if let Some(tx) = tx {
                tx.cancel_wake(WAKE_CAPTURE_DECODE);
            }
            return false;
        };
        loop {
            let received = self
                .media
                .captures_ui
                .decode_worker
                .as_ref()
                .map(|worker| worker.results.try_recv());
            match received {
                Some(Ok((result_generation, outcome))) => {
                    if result_generation != generation
                        || result_generation != self.media.captures_ui.decode_gen
                    {
                        continue;
                    }
                    self.media.captures_ui.decode_pending = None;
                    if let Some(tx) = tx {
                        tx.cancel_wake(WAKE_CAPTURE_DECODE);
                    }
                    self.apply_decode_outcome(outcome);
                    return true;
                }
                Some(Err(mpsc::TryRecvError::Empty)) => {
                    if let Some(tx) = tx.as_deref_mut() {
                        tx.wake_after_key(WAKE_CAPTURE_DECODE, Duration::from_millis(16));
                    }
                    return false;
                }
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    self.media.captures_ui.decode_worker = None;
                    if let Some(tx) = tx {
                        tx.cancel_wake(WAKE_CAPTURE_DECODE);
                    }
                    self.fail_capture_decode("Exo couldn’t finish reading that capture.");
                    return true;
                }
                None => {
                    self.media.captures_ui.decode_pending = None;
                    if let Some(tx) = tx {
                        tx.cancel_wake(WAKE_CAPTURE_DECODE);
                    }
                    return false;
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn wait_for_capture_decode_in_tests(&mut self) -> bool {
        if self.media.captures_ui.hold_decode_in_tests {
            return false;
        }
        let Some(pending) = self.media.captures_ui.decode_pending.take() else {
            return false;
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return false;
            }
            let received = self
                .media
                .captures_ui
                .decode_worker
                .as_ref()
                .map(|worker| worker.results.recv_timeout(left));
            match received {
                Some(Ok((generation, outcome)))
                    if generation == pending.generation
                        && generation == self.media.captures_ui.decode_gen =>
                {
                    self.apply_decode_outcome(outcome);
                    return true;
                }
                Some(Ok(_)) => continue,
                Some(Err(_)) | None => return false,
            }
        }
    }

    pub fn capture_open(&mut self, id: &str) {
        let slides = self.visible_capture_items();
        let found_idx = slides.iter().position(|it| it.id == id);
        let (slides, idx) = match found_idx {
            Some(i) => (slides, i),
            None => {
                let fallback = self
                    .media
                    .captures_ui
                    .list
                    .as_ref()
                    .and_then(|l| l.items.iter().find(|it| it.id == id).cloned());
                let Some(item) = fallback else {
                    return;
                };
                (vec![item], 0)
            }
        };
        self.dismiss_capture_highlight(&slides[idx].id);
        self.media.captures_ui.selected_id = Some(slides[idx].id.clone());
        self.open_capture_viewer_slides(slides, idx, None);
    }

    /// Whether the open editor holds work that must not be dropped.
    pub fn snip_editor_dirty_or_saving(&self) -> bool {
        matches!(
            self.media.captures_ui.overlay,
            Some(CaptureOverlay::Editor(ref ed)) if ed.is_dirty() || ed.saving
        )
    }

    fn open_editor_id(&self) -> Option<u64> {
        match self.media.captures_ui.overlay {
            Some(CaptureOverlay::Editor(ref ed)) => Some(ed.exec_id),
            _ => None,
        }
    }

    /// The one decision every leave-or-replace action goes through. It either
    /// runs the destination now, or asks the editor session that was open when
    /// the user asked. Nothing else may consume a capture or discard strokes.
    pub(crate) fn request_destination(
        &mut self,
        destination: Destination,
        tx: Option<&mut Tx>,
    ) -> bool {
        // One question at a time: while it is up, later navigation input is
        // ignored instead of replacing the destination already being asked
        // about. Nothing may redirect the answer the user can see.
        if self.media.captures_ui.prompt_open() {
            return false;
        }
        if self.snip_editor_dirty_or_saving() {
            self.arm_decision(destination);
            return false;
        }
        self.clear_decision();
        self.execute_destination(destination, tx);
        true
    }

    fn arm_decision(&mut self, destination: Destination) {
        if matches!(
            destination,
            Destination::Nav(PendingNav::DiscordMessage { .. })
        ) {
            self.today_close();
        }
        let editor = self.open_editor_id();
        self.media.captures_ui.prompt = Some(PromptState {
            destination,
            editor,
        });
    }

    /// Drops the one question and the destination an accepted Save was still
    /// waiting to run, Done's close included. Keep editing and a failed save
    /// both come here, so the write keeps going while every navigation it
    /// would have caused is revoked. Nothing else is touched.
    fn clear_decision(&mut self) {
        self.media.captures_ui.prompt = None;
        self.media.captures_ui.open_pending_after_save = None;
    }

    /// A prompt belongs to the editor session that was open when it was armed.
    /// A different editor can never answer it.
    fn decision_is_about_open_editor(&self) -> bool {
        match self.media.captures_ui.prompt.as_ref() {
            Some(prompt) => prompt.editor == self.open_editor_id(),
            None => true,
        }
    }

    /// The destination the visible question is asking about, if the question
    /// still belongs to the editor that is open now.
    fn prompt_destination(&mut self) -> Option<Destination> {
        self.media.captures_ui.prompt.as_ref()?;
        if !self.decision_is_about_open_editor() {
            self.clear_decision();
            return None;
        }
        self.media
            .captures_ui
            .prompt
            .as_ref()
            .map(|prompt| prompt.destination.clone())
    }

    fn take_pending_destination(&mut self) -> Option<Destination> {
        if !self.decision_is_about_open_editor() {
            self.media.captures_ui.prompt = None;
            return None;
        }
        self.media
            .captures_ui
            .prompt
            .take()
            .map(|prompt| prompt.destination)
    }

    fn execute_destination(&mut self, destination: Destination, tx: Option<&mut Tx>) {
        match destination {
            Destination::Nav(nav) => self.open_pending_nav(nav, tx),
            Destination::Close => self.close_capture_overlay(tx),
        }
    }

    pub fn snip_editor_save_and_open_pending(&mut self, tx: &mut Tx) -> bool {
        let accept = self.prompt_destination();
        self.snip_editor_save_with_answer(tx, false, accept)
    }

    pub fn snip_replace_discard_and_open(&mut self, tx: &mut Tx) {
        let destination = self.take_pending_destination();
        self.close_capture_overlay_for_navigation(Some(tx));
        if let Some(destination) = destination {
            self.execute_destination(destination, Some(tx));
        }
    }

    /// Keep editing (or Escape on the question): the pending destination is
    /// dropped and never runs, and a Save already accepted for this editor —
    /// Save & leave or Done — loses its authorization to navigate or close.
    pub fn snip_replace_cancel(&mut self) {
        self.clear_decision();
    }

    fn take_accepted_destination(&mut self, id: SaveOpId) -> Option<Destination> {
        if self
            .media
            .captures_ui
            .open_pending_after_save
            .as_ref()
            .is_none_or(|p| p.op != id)
        {
            return None;
        }
        self.media
            .captures_ui
            .open_pending_after_save
            .take()
            .map(|p| p.destination)
    }

    /// A failed save ends the answer it was started for. The editor keeps its
    /// strokes and the capture stays as its notice; no later Escape or Done may
    /// navigate for a save that never happened.
    fn abort_pending_after_save(&mut self, id: SaveOpId) {
        if self
            .media
            .captures_ui
            .open_pending_after_save
            .as_ref()
            .is_some_and(|p| p.op == id)
        {
            self.clear_decision();
        }
    }

    /// A settled save executes only the destination the user answered for when
    /// it began. A prompt that appeared during the save was not answered by it,
    /// and a save begun with no prompt cannot authorize a later one. Once the
    /// save lands the editor is clean, so any question still up has nothing to
    /// ask and is taken away without touching the automatic arrival.
    fn finish_pending_after_save(&mut self, id: SaveOpId, applied: bool, tx: Option<&mut Tx>) {
        let accepted = self.take_accepted_destination(id);
        let target_matches = self.save_target_matches(id);
        if accepted.is_none() && !target_matches {
            return;
        }
        self.media.captures_ui.prompt = None;
        let Some(destination) = accepted else {
            return;
        };
        if applied {
            self.execute_destination(destination, tx);
        }
    }

    fn open_pending_nav(&mut self, nav: PendingNav, mut tx: Option<&mut Tx>) {
        match nav {
            PendingNav::History { room, index } => {
                self.chrome.room_history_index =
                    index.min(self.chrome.room_history.len().saturating_sub(1));
                self.switch_room_without_history(room, tx);
            }
            PendingNav::DiscordMessage { id, channel } => {
                self.switch_room_tx(Room::Discord, tx);
                self.today_finish_conversation(&id, channel);
            }
            PendingNav::Room { room, focus } => {
                self.switch_room_tx(room, tx.as_deref_mut());
                // The destination tab takes focus only now, when the switch
                // really happens and not when the question was shown.
                if let Some(focus) = focus
                    && let Some(tx) = tx
                {
                    tx.focus(focus.key, focus.ring);
                }
            }
            PendingNav::Captures { game_filter } => {
                // Switch to Library (closing any overlay/settings) before
                // opening Captures, unless already cleanly in Library.
                if self.room != Room::Library || self.capture_overlay_open() || self.settings_open {
                    self.switch_room_tx(Room::Library, tx);
                }
                self.open_captures_now(game_filter);
            }
            PendingNav::Tour { start, step } => {
                self.execute_tour_destination(start, step, tx);
            }
            PendingNav::SpotifyUri { uri, kind } => {
                self.switch_room_tx(Room::Music, tx);
                self.apply_resolved_spotify_uri(&uri, &kind);
            }
            PendingNav::MusicPanel { panel } => {
                self.switch_room_tx(Room::Music, tx);
                self.media.music_immersion = false;
                self.music_open_panel(panel);
            }
            PendingNav::LibraryGame { id, record_history } => {
                if self.room != Room::Library || self.capture_overlay_open() {
                    self.switch_room_tx(Room::Library, tx.as_deref_mut());
                }
                self.apply_select_game_in_library(&id, record_history, tx);
            }
            PendingNav::LibraryNewFolder => {
                self.switch_room_tx(Room::Library, tx.as_deref_mut());
                self.library_all_games = false;
                self.start_new_folder(None, tx);
            }
            PendingNav::LibraryAddGame => {
                self.switch_room_tx(Room::Library, tx);
                self.library_all_games = true;
                self.add_portable_program();
            }
            PendingNav::LibraryRefresh => {
                self.switch_room_tx(Room::Library, tx);
                self.refresh_library_all();
            }
        }
    }

    pub fn open_snip_editor_from_event(&mut self, ev: &CaptureSavedEvent, tx: Option<&mut Tx>) {
        let safe_rel = ev
            .rel_path
            .as_deref()
            .filter(|p| is_safe_relative_capture_path(p))
            .unwrap_or_default()
            .to_string();
        let item = CaptureItemDto {
            id: ev.id.clone().unwrap_or_default(),
            kind: "screenshot".into(),
            game: ev.game.clone(),
            name: ev.name.clone(),
            duration_ms: None,
            saved_at: ev.saved_at.clone().unwrap_or_default(),
            size_bytes: ev.size_bytes,
            thumb: None,
            rel_path: safe_rel,
        };
        let path = resolve_capture_path(self, &item);
        self.open_snip_editor(item, path, None, tx);
    }

    fn visible_capture_items(&self) -> Vec<CaptureItemDto> {
        let ui = &self.media.captures_ui;
        let Some(list) = ui.list.as_ref() else {
            return Vec::new();
        };
        let active_tab = crate::captures_view::tab_kind(&ui.tab);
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
            .filter(|it| game_filter.is_none_or(|gf| it.game.eq_ignore_ascii_case(gf)))
            .cloned()
            .collect()
    }

    fn open_capture_viewer_slides(
        &mut self,
        slides: Vec<CaptureItemDto>,
        idx: usize,
        override_path: Option<PathBuf>,
    ) {
        if slides.is_empty() {
            return;
        }
        self.close_context_menu();
        self.close_dropdown();
        self.disarm_confirm();
        self.cancel_capture_decode();
        let idx = idx.min(slides.len() - 1);
        let item = slides[idx].clone();
        let path = override_path.or_else(|| resolve_capture_path(self, &item));
        let mut lb = LightboxState::new().with_zoom_bounds(1.0, MAX_ZOOM);
        lb.open(idx);

        let is_video = item.kind != "screenshot";
        let (image, decoding) = if is_video {
            (None, false)
        } else {
            let needs_decode = path.as_deref().is_some_and(Path::is_file);
            (Some(fallback_decoded_capture(self, &item)), needs_decode)
        };
        let duration_secs = item.duration_ms.unwrap_or(0.0).max(0.0) / 1000.0;
        let player = if is_video {
            path.as_deref()
                .and_then(|p| make_video_player(p, 1.0, false))
        } else {
            None
        };
        let video_playing = is_video && {
            #[cfg(test)]
            {
                true
            }
            #[cfg(not(test))]
            {
                player.as_ref().is_some_and(Player::is_playing) || player.is_none()
            }
        };

        let decode_path = if decoding { path.clone() } else { None };
        self.media.captures_ui.overlay =
            Some(CaptureOverlay::Viewer(Box::new(CaptureViewerState {
                item,
                path,
                slides,
                lightbox: lb,
                stage_size: [0.0, 0.0],
                pan_drag_origin: None,
                image,
                decode_error: None,
                decoding,
                player,
                video_playing,
                video_time: 0.0,
                video_duration: duration_secs,
                video_volume: 1.0,
                video_muted: false,
                video_fullscreen: false,
                video_scrubbing: false,
                trim: None,
                copied_feedback_until: None,
            })));
        if let Some(p) = decode_path {
            self.start_capture_decode(p);
        }
    }

    pub fn open_snip_editor(
        &mut self,
        item: CaptureItemDto,
        path: Option<PathBuf>,
        existing: Option<DecodedCapture>,
        tx: Option<&mut Tx>,
    ) {
        self.close_context_menu();
        self.close_dropdown();
        self.disarm_confirm();
        self.cancel_capture_decode();
        if let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay {
            if let Some(ref p) = v.player {
                p.pause();
            }
            if v.video_fullscreen
                && let Some(tx) = tx
            {
                self.media.captures_ui.fullscreen_exit_requests = self
                    .media
                    .captures_ui
                    .fullscreen_exit_requests
                    .saturating_add(1);
                tx.set_full_screen(false);
            }
        }
        let resolved = path.or_else(|| resolve_capture_path(self, &item));
        let (image, decoding) = match existing {
            Some(decoded) => (decoded, false),
            None => {
                let needs_decode = resolved.as_deref().is_some_and(Path::is_file);
                (fallback_decoded_capture(self, &item), needs_decode)
            }
        };
        let mut canvas = ImageCanvasState::new(image.size[0], image.size[1]);
        let tool = SnipTool::Pen;
        tool.apply(&mut canvas);
        let original_item_id = item.id.clone();
        let original_rel_path = item.rel_path.clone();
        let original_source_path = resolved.clone();
        let decode_path = if decoding { resolved.clone() } else { None };
        let exec_id = self.media.captures_ui.next_editor_id.wrapping_add(1).max(1);
        self.media.captures_ui.next_editor_id = exec_id;
        // A brand-new editor session owns no earlier question.
        self.media.captures_ui.prompt = None;
        self.media.captures_ui.overlay = Some(CaptureOverlay::Editor(Box::new(SnipEditorState {
            exec_id,
            item,
            original_item_id,
            original_rel_path,
            original_source_path,
            path: resolved,
            image: Arc::new(image),
            revision: 0,
            decode_error: None,
            decoding,
            canvas,
            annotations: Vec::new(),
            crop: None,
            undo_history: VecDeque::new(),
            redo_history: Vec::new(),
            tool,
            stage_size: [0.0, 0.0],
            saving: false,
            save_generation: 0,
            saved_edited_path: None,
            copied_feedback_until: None,
        })));
        if let Some(p) = decode_path {
            self.start_capture_decode(p);
        }
    }

    /// Closing an overlay never opens another one as a side effect: a capture
    /// that could not open when it arrived is only a notice, and a held
    /// decision runs only when the user answers it.
    pub fn close_capture_overlay(&mut self, tx: Option<&mut Tx>) {
        self.close_capture_overlay_with(tx);
    }

    /// The close a room change uses. It behaves exactly like any other close:
    /// what could not open on arrival waits for an explicit click, never for a
    /// room change to open it behind the user's back.
    pub(crate) fn close_capture_overlay_for_navigation(&mut self, tx: Option<&mut Tx>) {
        self.close_capture_overlay_with(tx);
    }

    fn close_capture_overlay_with(&mut self, tx: Option<&mut Tx>) {
        self.disarm_confirm();
        self.cancel_capture_decode();
        if let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay {
            if let Some(ref p) = v.player {
                p.pause();
            }
            if v.video_fullscreen
                && let Some(tx) = tx
            {
                self.media.captures_ui.fullscreen_exit_requests = self
                    .media
                    .captures_ui
                    .fullscreen_exit_requests
                    .saturating_add(1);
                tx.set_full_screen(false);
            }
        }
        self.clear_decision();
        self.media.captures_ui.overlay = None;
    }

    pub fn capture_viewer_switch_slide(&mut self, delta: isize, tx: Option<&mut Tx>) -> bool {
        let (target_idx, slides, volume, muted, fullscreen) = match self.media.captures_ui.overlay {
            Some(CaptureOverlay::Viewer(ref mut v)) => {
                let count = v.slides.len();
                if v.trim.is_some() || count <= 1 {
                    return false;
                }
                let changed = if delta < 0 {
                    v.lightbox.prev(count)
                } else {
                    v.lightbox.next(count)
                };
                if !changed {
                    return false;
                }
                if let Some(ref p) = v.player {
                    p.pause();
                }
                let idx = v.lightbox.current_index(count).unwrap_or(0);
                (
                    idx,
                    v.slides.clone(),
                    v.video_volume,
                    v.video_muted,
                    v.video_fullscreen,
                )
            }
            _ => return false,
        };
        self.disarm_confirm();
        self.cancel_capture_decode();
        let item = slides[target_idx].clone();
        self.media.captures_ui.selected_id = Some(item.id.clone());
        let path = resolve_capture_path(self, &item);
        let is_video = item.kind != "screenshot";
        if fullscreen
            && !is_video
            && let Some(tx) = tx
        {
            tx.set_full_screen(false);
        }
        let (image, decoding) = if is_video {
            (None, false)
        } else {
            let needs_decode = path.as_deref().is_some_and(Path::is_file);
            (Some(fallback_decoded_capture(self, &item)), needs_decode)
        };
        let duration_secs = item.duration_ms.unwrap_or(0.0).max(0.0) / 1000.0;
        let player = if is_video {
            path.as_deref()
                .and_then(|p| make_video_player(p, volume, muted))
        } else {
            None
        };
        let decode_path = if decoding { path.clone() } else { None };
        if let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay {
            v.item = item;
            v.path = path;
            v.pan_drag_origin = None;
            v.image = image;
            v.decode_error = None;
            v.decoding = decoding;
            v.player = player;
            v.video_playing = is_video;
            v.video_time = 0.0;
            v.video_duration = duration_secs;
            v.video_fullscreen = is_video && fullscreen;
            v.video_scrubbing = false;
            v.copied_feedback_until = None;
        }
        if let Some(p) = decode_path {
            self.start_capture_decode(p);
        }
        true
    }

    pub fn capture_viewer_toggle_fit_100(&mut self) {
        let scale = self.effective_scale();
        let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay else {
            return;
        };
        if v.lightbox.is_zoomed() {
            v.lightbox.reset_zoom();
            return;
        }
        let Some(ref decoded) = v.image else {
            v.lightbox.toggle_zoom();
            return;
        };
        let stage = if v.stage_size[0] > 64.0 && v.stage_size[1] > 64.0 {
            v.stage_size
        } else {
            [
                (self.chrome.top_bar_width.max(640.0) - 96.0).max(200.0),
                (self.chrome.window_height.max(400.0) - TOP_BAR_H - 120.0).max(160.0),
            ]
        };
        let (_, _, fit_scale, _) = compute_viewer_image_layout(decoded.size, stage, scale, 1.0);
        let target = if fit_scale < 0.99 {
            (1.0 / fit_scale).clamp(1.0, MAX_ZOOM)
        } else {
            2.0
        };
        v.lightbox.set_zoom(target);
    }

    pub fn capture_viewer_toggle_play(&mut self) {
        let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay else {
            return;
        };
        if v.item.kind == "screenshot" {
            return;
        }
        if !v.video_playing
            && let Some((start, end)) = v.trim_bounds()
            && (v.video_time < start || v.video_time >= end - 0.01)
        {
            v.video_time = start;
            if let Some(player) = &v.player {
                player.seek(start);
            }
        }
        v.video_playing = !v.video_playing;
        if let Some(ref p) = v.player {
            if v.video_playing {
                #[cfg(not(test))]
                p.play();
            } else {
                p.pause();
            }
        }
    }

    pub fn capture_viewer_seek(&mut self, seconds: f64, fast: bool) {
        let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay else {
            return;
        };
        let max_t = v.video_duration.max(0.0);
        let clamped = if max_t > 0.0 {
            seconds.clamp(0.0, max_t)
        } else {
            seconds.max(0.0)
        };
        let clamped = v
            .trim_bounds()
            .map_or(clamped, |(start, end)| clamped.clamp(start, end));
        v.video_time = clamped;
        if let Some(ref p) = v.player {
            if fast {
                p.seek_fast(clamped);
            } else {
                let target = v.trim_preview_time(clamped, p.frame_duration());
                p.seek(target);
            }
        }
    }

    pub fn capture_viewer_set_volume(&mut self, volume: f32) {
        let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay else {
            return;
        };
        let vol = volume.clamp(0.0, 1.0);
        v.video_volume = vol;
        v.video_muted = vol <= 0.001;
        if let Some(ref p) = v.player {
            p.set_volume(vol);
            #[cfg(not(test))]
            p.set_muted(v.video_muted);
        }
    }

    pub fn capture_viewer_toggle_mute(&mut self) {
        let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay else {
            return;
        };
        v.video_muted = !v.video_muted;
        if !v.video_muted && v.video_volume <= 0.001 {
            v.video_volume = 0.5;
        }
        if let Some(ref p) = v.player {
            p.set_volume(v.video_volume);
            #[cfg(not(test))]
            p.set_muted(v.video_muted);
        }
    }

    pub fn capture_viewer_toggle_fullscreen(&mut self, tx: &mut Tx) {
        let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay else {
            return;
        };
        if v.item.kind == "screenshot" {
            return;
        }
        v.video_fullscreen = !v.video_fullscreen;
        tx.set_full_screen(v.video_fullscreen);
    }

    pub fn capture_viewer_enter_editor(&mut self) {
        let taken = match self.media.captures_ui.overlay.take() {
            Some(CaptureOverlay::Viewer(v)) => v,
            other => {
                self.media.captures_ui.overlay = other;
                return;
            }
        };
        if taken.item.kind != "screenshot" || taken.decode_error.is_some() {
            self.media.captures_ui.overlay = Some(CaptureOverlay::Viewer(taken));
            return;
        }
        let existing = taken.image.filter(|img| img.decode_count > 0);
        self.open_snip_editor(taken.item, taken.path, existing, None);
    }

    pub fn capture_viewer_copy(&mut self, tx: &mut Tx) -> bool {
        let now = self.clock_secs_now().max(tx.clock());
        let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay else {
            return false;
        };
        let Some(ref decoded) = v.image else {
            return false;
        };
        let clip = decoded
            .pixels
            .with_rgba(ClipboardImage::from_rgba)
            .flatten();
        let Some(img) = clip else {
            return false;
        };
        tx.copy_rich(ClipboardContent::default().with_image(img));
        v.copied_feedback_until = Some(now + COPIED_FEEDBACK_SECS);
        tx.wake_after_key(
            WAKE_CAPTURE_COPIED,
            Duration::from_secs_f64(COPIED_FEEDBACK_SECS),
        );
        true
    }

    pub fn capture_overlay_arm_or_delete(&mut self, tx: &mut Tx) -> bool {
        self.capture_overlay_arm_or_delete_ex(tx, false)
    }

    pub fn capture_overlay_arm_or_delete_ex(&mut self, tx: &mut Tx, from_key: bool) -> bool {
        let (id, is_viewer) = match self.media.captures_ui.overlay {
            Some(CaptureOverlay::Viewer(ref v)) if v.trim.is_some() => return false,
            Some(CaptureOverlay::Viewer(ref v)) => (v.item.id.clone(), true),
            Some(CaptureOverlay::Editor(ref e)) => (e.item.id.clone(), false),
            None => return false,
        };
        if id.is_empty() {
            return false;
        }
        let confirm_key = Self::capture_delete_confirm_key(&id);
        if !self.is_confirm_armed(&confirm_key) {
            self.arm_confirm_key(&confirm_key, tx);
            if from_key {
                self.delete_key_held = true;
            }
            return false;
        }
        if !self.is_confirm_ready(&confirm_key, tx, from_key) {
            return false;
        }
        self.disarm_confirm();
        let next_id = self.capture_delete_now(&id, tx);
        if is_viewer {
            let remaining = self.visible_capture_items();
            if remaining.is_empty() {
                self.close_capture_overlay(Some(tx));
                if self.media.captures_ui.open {
                    tx.focus_when_shown("captures-empty-settings", false);
                }
            } else {
                let target = next_id
                    .as_deref()
                    .and_then(|nid| remaining.iter().position(|it| it.id == nid))
                    .unwrap_or(0);
                self.media.captures_ui.selected_id = Some(remaining[target].id.clone());
                // The replacement viewer starts windowed. Leaving the OS window
                // fullscreen is the delete's job, or it stays stuck with no button
                // to recover when the next capture is a screenshot.
                if self.capture_viewer_fullscreen() {
                    self.media.captures_ui.fullscreen_exit_requests = self
                        .media
                        .captures_ui
                        .fullscreen_exit_requests
                        .saturating_add(1);
                    tx.set_full_screen(false);
                }
                self.open_capture_viewer_slides(remaining, target, None);
                tx.focus_when_shown("cap-viewer", false);
            }
        } else {
            self.close_capture_overlay(Some(tx));
            if self.media.captures_ui.open
                && let Some(ref next) = next_id
            {
                tx.focus_when_shown(format!("cap-tile-{next}"), false);
            }
        }
        true
    }

    pub fn snip_editor_set_tool(&mut self, tool: SnipTool) {
        self.disarm_confirm();
        if let Some(CaptureOverlay::Editor(ref mut ed)) = self.media.captures_ui.overlay
            && !ed.decoding
        {
            ed.tool = tool;
            ed.reset_live_canvas();
        }
    }

    pub(crate) fn snip_editor_commit_canvas_change(&mut self) {
        if let Some(CaptureOverlay::Editor(ref mut ed)) = self.media.captures_ui.overlay {
            ed.commit_live_canvas_change();
        }
    }

    pub fn snip_editor_undo(&mut self) -> bool {
        let undone = if let Some(CaptureOverlay::Editor(ref mut ed)) =
            self.media.captures_ui.overlay
            && !ed.decoding
        {
            ed.undo()
        } else {
            false
        };
        if undone {
            self.sync_decision_ui_to_editor();
        }
        undone
    }

    pub fn snip_editor_redo(&mut self) -> bool {
        let redone = if let Some(CaptureOverlay::Editor(ref mut ed)) =
            self.media.captures_ui.overlay
            && !ed.decoding
        {
            ed.redo()
        } else {
            false
        };
        if redone {
            self.sync_decision_ui_to_editor();
        }
        redone
    }

    /// Undo can take the editor back to clean while the Save / Discard prompt
    /// is up. The question then has nothing to ask, so it is cancelled exactly
    /// like Keep editing: the held destination is dropped and can never run on
    /// a later close, while the capture and its notice stay reachable.
    fn sync_decision_ui_to_editor(&mut self) {
        if self.media.captures_ui.prompt_open() && !self.snip_editor_dirty_or_saving() {
            self.snip_replace_cancel();
        }
    }

    pub fn snip_editor_copy(&mut self, tx: &mut Tx) -> bool {
        self.cancel_snip_text();
        let now = self.clock_secs_now().max(tx.clock());
        let Some(CaptureOverlay::Editor(ref mut ed)) = self.media.captures_ui.overlay else {
            return false;
        };
        if ed.decode_error.is_some() || ed.decoding {
            return false;
        }
        let clip = if ed.is_dirty() {
            ed.image
                .export_edit(&ed.annotations, ed.crop)
                .ok()
                .and_then(|(w, h, rgba)| ClipboardImage::from_rgba(w, h, &rgba))
        } else {
            ed.image
                .pixels
                .with_rgba(ClipboardImage::from_rgba)
                .flatten()
        };
        let Some(img) = clip else {
            return false;
        };
        tx.copy_rich(ClipboardContent::default().with_image(img));
        ed.copied_feedback_until = Some(now + COPIED_FEEDBACK_SECS);
        tx.wake_after_key(
            WAKE_CAPTURE_COPIED,
            Duration::from_secs_f64(COPIED_FEEDBACK_SECS),
        );
        true
    }

    pub fn snip_editor_save(&mut self, tx: &mut Tx, close_after: bool) -> bool {
        // A save while the question is up is the Save answer. Ctrl+S and Done
        // therefore accept the destination that was visible at the keypress,
        // never one that appears later.
        let accept = self.prompt_destination();
        self.snip_editor_save_with_answer(tx, close_after, accept)
    }

    fn snip_editor_save_with_answer(
        &mut self,
        tx: &mut Tx,
        close_after: bool,
        accept: Option<Destination>,
    ) -> bool {
        let (has_editor, saving, has_error, decoding, dirty) = match self.media.captures_ui.overlay
        {
            Some(CaptureOverlay::Editor(ref ed)) => (
                true,
                ed.saving,
                ed.decode_error.is_some(),
                ed.decoding,
                ed.is_dirty(),
            ),
            _ => (false, false, false, false, false),
        };
        if !has_editor {
            return false;
        }
        // Save used to be re-entrant: the buttons are disabled while saving,
        // but a held Ctrl+S still exported and uploaded again and again.
        if saving {
            if let Some(destination) = accept
                && let Some(CaptureOverlay::Editor(ref ed)) = self.media.captures_ui.overlay
            {
                self.media.captures_ui.open_pending_after_save = Some(PendingAfterSave {
                    op: SaveOpId {
                        editor: ed.exec_id,
                        generation: ed.save_generation,
                    },
                    destination,
                });
                self.media.captures_ui.prompt = None;
                return true;
            }
            return false;
        }
        if has_error || decoding || !dirty {
            if let Some(destination) = accept
                && !decoding
            {
                self.clear_decision();
                self.close_capture_overlay_for_navigation(Some(tx));
                self.execute_destination(destination, Some(tx));
                return true;
            }
            // Done has nothing to write, so its close happens now; the same
            // answer given while saving is recorded below and can be revoked.
            if close_after && !decoding {
                self.close_capture_overlay(Some(tx));
            }
            return false;
        }
        self.cancel_snip_text();
        let generation = self.media.captures_ui.save_gen.wrapping_add(1).max(1);
        self.media.captures_ui.save_gen = generation;
        let chunked = self.status != HostStatus::Standalone;
        let job = {
            let Some(CaptureOverlay::Editor(ref mut ed)) = self.media.captures_ui.overlay else {
                return false;
            };
            ed.saving = true;
            ed.save_generation = generation;
            SaveJob {
                target: SaveTarget {
                    id: SaveOpId {
                        editor: ed.exec_id,
                        generation,
                    },
                    revision: ed.revision,
                    content: ed.snapshot(),
                    original_item_id: ed.original_item_id.clone(),
                    original_rel_path: ed.original_rel_path.clone(),
                    original_source_path: ed.original_source_path.clone(),
                },
                image: Arc::clone(&ed.image),
                chunked,
            }
        };
        let id = job.target.id;
        let started = self.ensure_save_worker()
            && self
                .media
                .captures_ui
                .save_worker
                .as_ref()
                .is_some_and(|worker| worker.jobs.send(job).is_ok());
        if !started {
            self.media.captures_ui.save_worker = None;
            self.clear_editor_saving(id);
            // Nothing was written, so the answer that asked for the save and
            // its destination are both gone: the editor keeps its strokes and
            // no later Done or Escape can run the navigation it never earned.
            self.clear_decision();
            self.capture_error(
                "cap-editor-save",
                "Couldn't save",
                "Exo couldn’t start saving that snip.",
            );
            return false;
        }
        self.media.captures_ui.save_jobs.push(id);
        // Done's close is a destination like any other: it waits for this save
        // and Keep editing revokes it, without cancelling the write.
        if let Some(destination) = accept.or_else(|| close_after.then_some(Destination::Close)) {
            self.media.captures_ui.open_pending_after_save = Some(PendingAfterSave {
                op: id,
                destination,
            });
            self.media.captures_ui.prompt = None;
        }
        tx.wake_after_key(WAKE_CAPTURE_SAVE, Duration::from_millis(16));
        true
    }

    fn ensure_save_worker(&mut self) -> bool {
        if self.media.captures_ui.save_worker.is_some() {
            return true;
        }
        let (job_tx, job_rx) = mpsc::channel::<SaveJob>();
        let (res_tx, res_rx) = mpsc::channel::<SaveWorkerResult>();
        let handle = self.handle.clone();
        let spawned = std::thread::Builder::new()
            .name("exo-cap-save".into())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let outcome = run_save_job(&job);
                    if res_tx
                        .send(SaveWorkerResult {
                            target: job.target,
                            outcome,
                        })
                        .is_err()
                    {
                        break;
                    }
                    if let Some(ref h) = handle {
                        h.wake();
                    }
                }
            });
        if spawned.is_err() {
            return false;
        }
        self.media.captures_ui.save_worker = Some(SaveWorker {
            jobs: job_tx,
            results: res_rx,
        });
        true
    }

    fn save_target_matches(&self, id: SaveOpId) -> bool {
        matches!(
            self.media.captures_ui.overlay,
            Some(CaptureOverlay::Editor(ref ed))
                if ed.exec_id == id.editor && ed.save_generation == id.generation
        )
    }

    fn clear_editor_saving(&mut self, id: SaveOpId) {
        if let Some(CaptureOverlay::Editor(ref mut ed)) = self.media.captures_ui.overlay
            && ed.exec_id == id.editor
            && ed.save_generation == id.generation
        {
            ed.saving = false;
        }
    }

    /// Undo can restore the saved content without restoring its revision.
    /// A different stroke or crop always keeps the editor open.
    fn apply_saved_to_editor(
        &mut self,
        target: &SaveTarget,
        item: Option<CaptureItemDto>,
        new_path: Option<PathBuf>,
        exported: Option<(u32, u32, Vec<u8>)>,
    ) -> bool {
        let Some(CaptureOverlay::Editor(ref mut ed)) = self.media.captures_ui.overlay else {
            return false;
        };
        if ed.exec_id != target.id.editor
            || !ed.saving
            || ed.save_generation != target.id.generation
        {
            return false;
        }
        ed.saving = false;
        if ed.revision != target.revision
            && (ed.crop != target.content.crop || ed.annotations != target.content.annotations)
        {
            // The user kept editing while the save ran. The file holds the
            // version they asked to save; the newer strokes stay unsaved.
            return false;
        }
        if let Some(ref path) = new_path {
            ed.saved_edited_path = Some(path.clone());
            ed.path = Some(path.clone());
        }
        if let Some(item) = item {
            ed.item = item;
        }
        if let Some((w, h, rgba)) = exported {
            ed.reset_after_save(w, h, rgba, new_path);
        }
        true
    }

    fn finish_standalone_save(
        &mut self,
        target: SaveTarget,
        exported: (u32, u32, Vec<u8>),
        png: Vec<u8>,
        tx: Option<&mut Tx>,
    ) {
        let (w, h, rgba) = exported;
        let Some(src) = target.original_source_path.clone() else {
            // Never close on a save that wrote nothing: the annotations would
            // vanish without the user being told.
            self.clear_editor_saving(target.id);
            self.abort_pending_after_save(target.id);
            self.capture_error(
                "cap-editor-save",
                "Couldn't save",
                "Exo couldn’t find the original capture, so the edit wasn’t saved.",
            );
            return;
        };
        let out = beside_edited_path(&src);
        if std::fs::write(&out, &png).is_err() {
            self.clear_editor_saving(target.id);
            self.abort_pending_after_save(target.id);
            self.capture_error(
                "cap-editor-save",
                "Couldn't save",
                "Couldn’t write the edited PNG.",
            );
            return;
        }
        let size_bytes = png.len() as u64;
        let root = captures_root_folder(self).map(PathBuf::from);
        let new_rel = root
            .as_deref()
            .and_then(|r| out.strip_prefix(r).ok())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| target.original_rel_path.clone());
        let mut item = None;
        if let Some(CaptureOverlay::Editor(ref ed)) = self.media.captures_ui.overlay
            && ed.exec_id == target.id.editor
        {
            let mut next = ed.item.clone();
            next.size_bytes = size_bytes;
            next.name = out
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&next.name)
                .to_string();
            next.rel_path = new_rel;
            item = Some(next);
        }
        let applied = self.apply_saved_to_editor(&target, item, Some(out), Some((w, h, rgba)));
        // The destination (including Done's close) is executed by
        // finish_pending_after_save, so it runs at most once and only if it is
        // still the answer the user has not revoked.
        if applied {
            self.answers
                .stage("cap-editor-save", exo_kit::Answer::done("Saved"));
        }
        self.finish_pending_after_save(target.id, applied, tx);
    }

    fn finish_save_worker(&mut self, result: SaveWorkerResult, mut tx: Option<&mut Tx>) {
        let id = result.target.id;
        self.media.captures_ui.save_jobs.retain(|op| *op != id);
        match result.outcome {
            SaveWorkerOutcome::Failed(message) => {
                self.clear_editor_saving(id);
                self.abort_pending_after_save(id);
                self.capture_error("cap-editor-save", "Couldn't save", message);
            }
            SaveWorkerOutcome::Ready {
                width,
                height,
                rgba,
                clipboard,
                png,
                chunk_base64,
            } => {
                if let Some(tx) = tx.as_deref_mut()
                    && self.save_target_matches(id)
                    && let Some(img) = clipboard
                {
                    tx.copy_rich(ClipboardContent::default().with_image(img));
                }
                if let Some(png) = png {
                    self.finish_standalone_save(result.target, (width, height, rgba), png, tx);
                    return;
                }
                let target = result.target;
                let id_opt =
                    (!target.original_item_id.is_empty()).then(|| target.original_item_id.clone());
                let rel_opt = is_safe_relative_capture_path(&target.original_rel_path)
                    .then(|| target.original_rel_path.clone());
                let upload = SaveUpload {
                    target,
                    chunks: Arc::new(chunk_base64),
                    next: 0,
                    token: None,
                    id_opt,
                    rel_opt,
                    exported: (width, height, rgba),
                };
                self.media.captures_ui.save_uploads.push(upload);
                self.send_save_upload_chunk(id);
            }
        }
    }

    fn send_save_upload_chunk(&mut self, op: SaveOpId) {
        let payload = {
            let Some(upload) = self
                .media
                .captures_ui
                .save_uploads
                .iter_mut()
                .find(|upload| upload.target.id == op)
            else {
                return;
            };
            if upload.next >= upload.chunks.len() {
                return;
            }
            let index = upload.next;
            let total = upload.chunks.len();
            let chunk = upload.chunks[index].clone();
            if index + 1 == total {
                json!({
                    "id": upload.id_opt,
                    "relPath": upload.rel_opt,
                    "token": upload.token,
                    "chunkIndex": index,
                    "totalChunks": total,
                    "chunkBase64": chunk,
                })
            } else {
                json!({
                    "token": upload.token,
                    "chunkIndex": index,
                    "totalChunks": total,
                    "chunkBase64": chunk,
                })
            }
        };
        #[cfg(test)]
        self.media
            .captures_ui
            .test_save_uploads
            .push(payload.clone());
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, CaptureSaveEditReply>(METHOD_CAPTURE_SAVE_EDIT, &payload, move |res| {
                let mapped = res.map_err(|e| e.to_string());
                // The reply may run the room the user answered for, and
                // focus must land on its tab exactly as a click's would,
                // so the host reply keeps the frame's Tx.
                handle.update(move |s, tx| s.capture_save_edit_replied(op, mapped, Some(tx)));
            });
        }
        #[cfg(not(windows))]
        let _ = payload;
    }

    pub(crate) fn capture_save_edit_replied(
        &mut self,
        op: SaveOpId,
        result: Result<CaptureSaveEditReply, String>,
        tx: Option<&mut Tx>,
    ) {
        let Some(pos) = self
            .media
            .captures_ui
            .save_uploads
            .iter()
            .position(|upload| upload.target.id == op)
        else {
            return;
        };
        let has_more = {
            let upload = &self.media.captures_ui.save_uploads[pos];
            upload.next + 1 < upload.chunks.len()
        };
        match result {
            Ok(reply) if reply.ok && has_more => {
                let upload = &mut self.media.captures_ui.save_uploads[pos];
                upload.token = reply.token.or_else(|| upload.token.clone());
                upload.next += 1;
                self.send_save_upload_chunk(op);
            }
            Ok(reply) => {
                let upload = self.media.captures_ui.save_uploads.remove(pos);
                self.settle_save_upload(upload, Some(reply), tx);
            }
            Err(_) => {
                let upload = self.media.captures_ui.save_uploads.remove(pos);
                self.settle_save_upload(upload, None, tx);
            }
        }
    }

    fn settle_save_upload(
        &mut self,
        upload: SaveUpload,
        reply: Option<CaptureSaveEditReply>,
        tx: Option<&mut Tx>,
    ) {
        let id = upload.target.id;
        match reply {
            Some(r) if r.ok => {
                let resolved = r
                    .item
                    .as_ref()
                    .and_then(|item| resolve_capture_path(self, item));
                let applied = self.apply_saved_to_editor(
                    &upload.target,
                    r.item,
                    resolved,
                    Some(upload.exported),
                );
                if self.media.captures_ui.open {
                    self.captures_load();
                }
                if applied {
                    self.answers
                        .stage("cap-editor-save", exo_kit::Answer::done("Saved"));
                }
                self.finish_pending_after_save(id, applied, tx);
            }
            Some(r) => {
                self.clear_editor_saving(id);
                self.abort_pending_after_save(id);
                self.capture_error(
                    "cap-editor-save",
                    "Couldn't save",
                    r.message
                        .unwrap_or_else(|| "Exo couldn’t save the edited capture.".into()),
                );
            }
            None => {
                if let Some(token) = upload.token {
                    #[cfg(windows)]
                    self.call_host_async(
                        METHOD_CAPTURE_SAVE_EDIT,
                        json!({
                            "token": token,
                            "cancel": true,
                        }),
                        |_s, _res: Result<CaptureSaveEditReply, String>| {},
                    );
                    #[cfg(not(windows))]
                    let _ = token;
                }
                self.clear_editor_saving(id);
                self.abort_pending_after_save(id);
                self.capture_error(
                    "cap-editor-save",
                    "Couldn't save",
                    "Exo couldn’t save the edited capture.",
                );
            }
        }
    }

    pub(crate) fn poll_capture_save(&mut self, mut tx: Option<&mut Tx>) -> bool {
        if self.media.captures_ui.save_worker.is_none() {
            if let Some(tx) = tx {
                tx.cancel_wake(WAKE_CAPTURE_SAVE);
            }
            return false;
        }
        let mut changed = false;
        loop {
            let received = self
                .media
                .captures_ui
                .save_worker
                .as_ref()
                .map(|worker| worker.results.try_recv());
            match received {
                Some(Ok(result)) => {
                    self.finish_save_worker(result, tx.as_deref_mut());
                    changed = true;
                }
                Some(Err(mpsc::TryRecvError::Empty)) => {
                    if let Some(tx) = tx.as_deref_mut() {
                        tx.wake_after_key(WAKE_CAPTURE_SAVE, Duration::from_millis(16));
                    }
                    break;
                }
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    self.media.captures_ui.save_worker = None;
                    let ids = std::mem::take(&mut self.media.captures_ui.save_jobs);
                    for id in ids {
                        self.clear_editor_saving(id);
                        self.abort_pending_after_save(id);
                    }
                    self.capture_error(
                        "cap-editor-save",
                        "Couldn't save",
                        "Exo couldn’t finish saving that snip.",
                    );
                    changed = true;
                    break;
                }
                None => break,
            }
        }
        if self.media.captures_ui.save_jobs.is_empty()
            && let Some(tx) = tx
        {
            tx.cancel_wake(WAKE_CAPTURE_SAVE);
        }
        changed
    }

    #[cfg(test)]
    pub(crate) fn install_dead_save_worker_in_tests(&mut self) {
        let (job_tx, _job_rx) = mpsc::channel::<SaveJob>();
        let (_res_tx, res_rx) = mpsc::channel::<SaveWorkerResult>();
        self.media.captures_ui.save_worker = Some(SaveWorker {
            jobs: job_tx,
            results: res_rx,
        });
    }

    #[cfg(test)]
    pub(crate) fn install_dead_decode_worker_in_tests(&mut self) {
        let (job_tx, _job_rx) = mpsc::channel::<DecodeJob>();
        let (_res_tx, res_rx) = mpsc::channel::<(u64, DecodeOutcome)>();
        self.media.captures_ui.decode_worker = Some(DecodeWorker {
            jobs: job_tx,
            results: res_rx,
            latest: Arc::new(AtomicU64::new(self.media.captures_ui.decode_gen)),
            starts: Arc::new(AtomicUsize::new(0)),
            skipped: Arc::new(AtomicUsize::new(0)),
            peak: Arc::new(AtomicUsize::new(0)),
        });
    }

    #[cfg(test)]
    pub(crate) fn install_disconnected_save_worker_in_tests(&mut self) {
        let (job_tx, _job_rx) = mpsc::channel::<SaveJob>();
        let (res_tx, res_rx) = mpsc::channel::<SaveWorkerResult>();
        drop(res_tx);
        self.media.captures_ui.save_worker = Some(SaveWorker {
            jobs: job_tx,
            results: res_rx,
        });
        self.media.captures_ui.save_jobs.push(SaveOpId {
            editor: 1,
            generation: 1,
        });
    }

    #[cfg(test)]
    pub(crate) fn wait_for_save_jobs_in_tests(&mut self, tx: &mut Tx) {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !self.media.captures_ui.save_jobs.is_empty() {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return;
            }
            let received = self
                .media
                .captures_ui
                .save_worker
                .as_ref()
                .map(|worker| worker.results.recv_timeout(left));
            match received {
                Some(Ok(result)) => self.finish_save_worker(result, Some(tx)),
                _ => return,
            }
        }
    }
    pub(crate) fn capture_viewer_tick(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = self.poll_capture_decode(Some(tx));
        changed |= self.poll_capture_save(Some(tx));
        changed |= self.poll_snip_text(tx);
        match self.media.captures_ui.overlay {
            Some(CaptureOverlay::Viewer(ref mut v)) => {
                if let Some(until) = v.copied_feedback_until {
                    if now >= until {
                        v.copied_feedback_until = None;
                        tx.cancel_wake(WAKE_CAPTURE_COPIED);
                        changed = true;
                    } else {
                        tx.wake_at_key(WAKE_CAPTURE_COPIED, until);
                    }
                } else {
                    tx.cancel_wake(WAKE_CAPTURE_COPIED);
                }
                if v.item.kind == "screenshot" {
                    tx.cancel_wake(WAKE_CAPTURE_VIDEO);
                    return changed;
                }
                if let Some(ref p) = v.player {
                    if let Some(dur) = p.duration().filter(|d| *d > 0.0)
                        && dur != v.video_duration
                    {
                        v.video_duration = dur;
                        changed = true;
                    }
                    let mut state = p.state();
                    let mut seeking = p.is_seeking();
                    let mut time = p.time();
                    if !v.video_scrubbing
                        && !seeking
                        && let Some((_, end)) = v.trim_bounds()
                        && (matches!(state, PlayerState::Playing) && time >= end
                            || matches!(state, PlayerState::Ended) && end < v.video_duration)
                    {
                        p.pause();
                        p.seek(v.trim_preview_time(end, p.frame_duration()));
                        state = PlayerState::Ready;
                        seeking = true;
                        time = end;
                    }
                    changed |= v.sync_video_clock(time, state);
                    if v.video_playing || seeking {
                        tx.wake_after_key(WAKE_CAPTURE_VIDEO, Duration::from_millis(33));
                    } else {
                        tx.cancel_wake(WAKE_CAPTURE_VIDEO);
                    }
                } else {
                    tx.cancel_wake(WAKE_CAPTURE_VIDEO);
                }
            }
            Some(CaptureOverlay::Editor(ref mut ed)) => {
                tx.cancel_wake(WAKE_CAPTURE_VIDEO);
                if let Some(until) = ed.copied_feedback_until {
                    if now >= until {
                        ed.copied_feedback_until = None;
                        tx.cancel_wake(WAKE_CAPTURE_COPIED);
                        changed = true;
                    } else {
                        tx.wake_at_key(WAKE_CAPTURE_COPIED, until);
                    }
                } else {
                    tx.cancel_wake(WAKE_CAPTURE_COPIED);
                }
            }
            None => {
                tx.cancel_wake(WAKE_CAPTURE_VIDEO);
                tx.cancel_wake(WAKE_CAPTURE_COPIED);
            }
        }
        changed
    }

    pub fn dismiss_capture_overlay_escape(&mut self, tx: &mut Tx) -> bool {
        if self.disarm_confirm() {
            return true;
        }
        if self.media.captures_ui.prompt_open() {
            // Escape means the same thing as Keep editing: the destination the
            // notice asked for is dropped, so a later Done or Ctrl+S cannot
            // still yank the user away from the editor.
            self.snip_replace_cancel();
            return true;
        }
        if self.snip_editor_open() {
            if self.snip_editor_dirty_or_saving() {
                // Escape is a leave attempt too: unsaved strokes are never
                // thrown away without the one question, and a Save that
                // answers it leaves the editor only when the save succeeds.
                self.request_destination(Destination::Close, Some(tx));
            } else {
                self.close_capture_overlay(Some(tx));
            }
            return true;
        }
        if let Some(CaptureOverlay::Viewer(ref mut v)) = self.media.captures_ui.overlay {
            if v.video_fullscreen {
                v.video_fullscreen = false;
                tx.set_full_screen(false);
                return true;
            }
            if v.cancel_trim() {
                tx.focus("cap-viewer-trim", false);
                return true;
            }
            if v.trim.is_some() {
                return true;
            }
            if v.item.kind == "screenshot" && v.lightbox.is_zoomed() {
                v.lightbox.reset_zoom();
                return true;
            }
            self.close_capture_overlay(Some(tx));
            return true;
        }
        false
    }
}

pub(crate) fn overlay_layers(s: &AppState, scale: f32) -> Vec<El> {
    match s.media.captures_ui.overlay.as_ref() {
        Some(CaptureOverlay::Viewer(v)) => viewer_layers(s, v, scale),
        Some(CaptureOverlay::Editor(ed)) => editor_layers(s, ed, scale),
        None => Vec::new(),
    }
}

fn viewer_layers(s: &AppState, v: &CaptureViewerState, scale: f32) -> Vec<El> {
    let win_w = if s.chrome.top_bar_width > 1.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let win_h = if s.chrome.window_height > 1.0 {
        s.chrome.window_height
    } else {
        800.0
    };
    let compact = win_w < VIEWER_COMPACT_BELOW;
    let total = v.slides.len();
    let idx = v.lightbox.current_index(total).unwrap_or(0);
    let can_prev = v.lightbox.can_prev(total);
    let can_next = v.lightbox.can_next(total);
    let is_video = v.item.kind != "screenshot";
    let zoom = v.lightbox.zoom();
    let pan = v.lightbox.pan();
    let can_zoom_out = v.lightbox.is_zoomed();
    let can_zoom_in = zoom < MAX_ZOOM - 0.01;
    let top_inset = if v.video_fullscreen { 0.0 } else { TOP_BAR_H };

    let stage_w = if v.stage_size[0] > 64.0 {
        v.stage_size[0]
    } else {
        (win_w - if total > 1 { 112.0 } else { 32.0 }).max(160.0)
    };
    let stage_h = if v.stage_size[1] > 64.0 {
        v.stage_size[1]
    } else {
        (win_h - top_inset - 124.0).max(160.0)
    };

    let (disp_w, disp_h, zoom_pct) = match v.image.as_ref() {
        Some(decoded) => {
            let (dw, dh, _, pct) =
                compute_viewer_image_layout(decoded.size, [stage_w, stage_h], scale, zoom);
            (dw, dh, pct)
        }
        None => (0.0, 0.0, (zoom * 100.0).round() as i32),
    };

    let can_delete = !v.item.id.is_empty();
    let confirm_key = AppState::capture_delete_confirm_key(&v.item.id);
    let delete_armed = can_delete && s.is_confirm_armed(&confirm_key);
    let copied_now = v
        .copied_feedback_until
        .is_some_and(|until| s.clock_secs_now() < until);
    let reveal_id = v.item.id.clone();
    let meta_text = v.trim.as_ref().map_or_else(
        || format_meta_line(&v.item, v.image.as_ref().map(|i| i.size)),
        trim::Trim::subtitle,
    );
    let display_name = if v.item.name.trim().is_empty() {
        if is_video { "Clip" } else { "Screenshot" }
    } else {
        v.item.name.as_str()
    };

    let mut title_block = col().grow(1.0).min_w(0.0).gap(SPACE_4).child(
        row()
            .gap(SPACE_8)
            .center_y()
            .child(
                text(display_name.to_string())
                    .key("cap-viewer-name")
                    .font(type_control())
                    .color(FG)
                    .min_w(0.0)
                    .truncate(),
            )
            .children((total > 1).then(|| {
                text(format!("{} / {}", idx + 1, total))
                    .key("cap-viewer-counter")
                    .font(type_tabular(type_detail()))
                    .color(fg_secondary())
            })),
    );
    if !meta_text.is_empty() {
        title_block = title_block.child(
            text(meta_text)
                .key("cap-viewer-meta")
                .font(type_detail())
                .color(fg_secondary())
                .min_w(0.0)
                .truncate(),
        );
    }

    let mut top_actions = row().gap(SPACE_8).center_y();
    if !is_video {
        if !compact {
            top_actions = top_actions
                .child(
                    IconBtn::quiet(
                        "cap-viewer-zoom-out",
                        "Zoom out",
                        exo_kit::icon_zoom_out(16.0, if can_zoom_out { FG } else { fg_tertiary() }),
                    )
                    .compact()
                    .keys("-")
                    .disabled(!can_zoom_out)
                    .on_press(move |st: &mut AppState| {
                        if let Some(CaptureOverlay::Viewer(ref mut vw)) =
                            st.media.captures_ui.overlay
                        {
                            vw.lightbox.zoom_out();
                        }
                    })
                    .press_on_return(),
                )
                .child(
                    Btn::quiet("cap-viewer-zoom-reset", format!("{zoom_pct}%"))
                        .compact()
                        .pad_x(SPACE_8)
                        .aria_label(format!("Reset zoom, {zoom_pct}%"))
                        .tip("Reset zoom to fit")
                        .keys("0")
                        .on_press(|st: &mut AppState| {
                            if let Some(CaptureOverlay::Viewer(ref mut vw)) =
                                st.media.captures_ui.overlay
                            {
                                vw.lightbox.reset_zoom();
                            }
                        })
                        .press_on_return(),
                )
                .child(
                    IconBtn::quiet(
                        "cap-viewer-zoom-in",
                        "Zoom in",
                        exo_kit::icon_zoom_in(16.0, if can_zoom_in { FG } else { fg_tertiary() }),
                    )
                    .compact()
                    .keys("+")
                    .disabled(!can_zoom_in)
                    .on_press(move |st: &mut AppState| {
                        if let Some(CaptureOverlay::Viewer(ref mut vw)) =
                            st.media.captures_ui.overlay
                        {
                            vw.lightbox.zoom_in();
                        }
                    })
                    .press_on_return(),
                );
        }
        top_actions = top_actions
            .child(if compact {
                IconBtn::quiet(
                    "cap-viewer-copy",
                    if copied_now { "Copied" } else { "Copy image" },
                    if copied_now {
                        icon_check(16.0, FG)
                    } else {
                        icon_copy(16.0, FG)
                    },
                )
                .compact()
                .keys("Ctrl+C")
                .disabled(v.decode_error.is_some())
                .on_press_tx(|st: &mut AppState, tx| {
                    st.capture_viewer_copy(tx);
                })
                .press_on_return()
            } else {
                Btn::quiet(
                    "cap-viewer-copy",
                    if copied_now { "Copied" } else { "Copy" },
                )
                .compact()
                .pad_x(SPACE_12)
                .icon(if copied_now {
                    icon_check(16.0, FG)
                } else {
                    icon_copy(16.0, FG)
                })
                .aria_label(if copied_now { "Copied" } else { "Copy image" })
                .tip("Copy image to clipboard")
                .keys("Ctrl+C")
                .disabled(v.decode_error.is_some())
                .on_press_tx(|st: &mut AppState, tx| {
                    st.capture_viewer_copy(tx);
                })
                .press_on_return()
            })
            .child(if compact {
                IconBtn::quiet("cap-viewer-edit", "Edit screenshot", icon_edit(16.0, FG))
                    .compact()
                    .keys("E")
                    .disabled(v.decode_error.is_some())
                    .on_press(|st: &mut AppState| st.capture_viewer_enter_editor())
                    .press_on_return()
            } else {
                Btn::quiet("cap-viewer-edit", "Edit")
                    .compact()
                    .pad_x(SPACE_12)
                    .icon(icon_edit(16.0, FG))
                    .aria_label("Edit screenshot")
                    .tip("Crop or annotate screenshot")
                    .keys("E")
                    .disabled(v.decode_error.is_some())
                    .on_press(|st: &mut AppState| st.capture_viewer_enter_editor())
                    .press_on_return()
            });
    } else {
        let id = v.item.id.clone();
        let shrink = move |s: &mut AppState, tx: &mut Tx| s.shrink_clip(&id, tx);
        top_actions = top_actions
            .child(trim::button(s, v, compact))
            .child(if compact {
                IconBtn::quiet("cap-viewer-shrink", "Shrink", icon_collapse(16.0, FG))
                    .answer(s.answers.get("cap-viewer-shrink"))
                    .compact()
                    .disabled(v.item.id.is_empty())
                    .on_press_tx(shrink)
                    .press_on_return()
            } else {
                Btn::quiet("cap-viewer-shrink", "Shrink")
                    .answer(s.answers.get("cap-viewer-shrink"))
                    .icon(icon_collapse(16.0, FG))
                    .compact()
                    .tip("Save a smaller copy with all audio tracks")
                    .disabled(v.item.id.is_empty())
                    .on_press_tx(shrink)
                    .press_on_return()
            });
    }

    let delete_label = if delete_armed {
        if compact {
            "Delete?"
        } else {
            "Delete capture?"
        }
    } else {
        "Delete"
    };

    top_actions = top_actions
        .child(if compact {
            IconBtn::quiet(
                "cap-viewer-reveal",
                "Show in folder",
                icon_folder_open(16.0, FG),
            )
            .answer(s.answers.get("captures-reveal"))
            .compact()
            .disabled(reveal_id.is_empty())
            .on_press(move |st: &mut AppState| st.capture_reveal(&reveal_id))
            .press_on_return()
        } else {
            Btn::quiet("cap-viewer-reveal", "Show in folder")
                .answer(s.answers.get("captures-reveal"))
                .compact()
                .pad_x(SPACE_12)
                .icon(icon_folder_open(16.0, FG))
                .aria_label("Show in folder")
                .tip("Show capture in File Explorer")
                .disabled(reveal_id.is_empty())
                .on_press(move |st: &mut AppState| st.capture_reveal(&reveal_id))
                .press_on_return()
        })
        .child(if compact && !delete_armed {
            IconBtn::destructive(
                "cap-viewer-delete",
                "Delete capture",
                icon_trash(16.0, bad()),
            )
            .compact()
            .keys("Delete")
            .answer(s.answers.get(&format!("captures-delete:{}", v.item.id)))
            .disabled(!can_delete)
            .on_press_tx(|st: &mut AppState, tx| {
                st.capture_overlay_arm_or_delete(tx);
            })
            .press_on_return()
        } else {
            Btn::destructive("cap-viewer-delete", delete_label)
                .compact()
                .pad_x(if compact { SPACE_8 } else { SPACE_12 })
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
                .answer(s.answers.get(&format!("captures-delete:{}", v.item.id)))
                .disabled(!can_delete)
                .on_press_tx(|st: &mut AppState, tx| {
                    st.capture_overlay_arm_or_delete(tx);
                })
                .press_on_return()
        })
        .child(
            IconBtn::quiet("cap-viewer-close", "Close viewer", icon_close(16.0, FG))
                .compact()
                .keys("Esc")
                .on_press_tx(|st: &mut AppState, tx| {
                    st.close_capture_overlay(Some(tx));
                })
                .press_on_return(),
        );

    let top_actions = v.trim.as_ref().map_or(top_actions, |trim| trim.actions(s));
    let top_bar = row()
        .key("cap-viewer-topbar")
        .w_full()
        .h(if compact { 52.0 } else { 60.0 })
        .px(if compact { SPACE_12 } else { SPACE_24 })
        .gap(SPACE_12)
        .center_y()
        .justify_between()
        .fill(BG)
        .hit()
        .child(title_block)
        .child(top_actions);

    let stage_child = if is_video {
        let poster =
            thumb_image(s, &v.item, stage_w.max(stage_h), scale).map(|img| img.pixels().clone());
        let mut video_el = if let Some(ref player) = v.player {
            // The poster stands in until the first picture lands (presented_time), or when the
            // clip failed. It must go then: a video moved to its own layer under the UI shows only
            // through its own element, and a poster painted on this one would cover it. Loading
            // alone is not enough: Windows reports the clip ready before decoding its first frame.
            let mut vel = el()
                .key("cap-viewer-video")
                .role("img")
                .label(format!("Video capture: {display_name}"))
                .w_full()
                .h_full();
            if let Some(p) = poster
                && (player.presented_time().is_none()
                    || matches!(player.state(), PlayerState::Failed(_)))
            {
                vel = vel.pixels_fit(&p, SurfaceFit::Fit);
            }
            vel.child(
                el().key("cap-viewer-video-frames")
                    .w_full()
                    .h_full()
                    .video(player, SurfaceFit::Fit),
            )
        } else {
            let mut vel = el()
                .key("cap-viewer-video")
                .role("img")
                .label(format!("Video capture: {display_name}"))
                .w_full()
                .h_full()
                .center()
                .fill(BG);
            if let Some(p) = poster {
                vel = vel.pixels_fit(&p, SurfaceFit::Fit);
            } else {
                vel = vel.child(
                    text(if v.video_playing {
                        "Playing clip"
                    } else {
                        "Paused"
                    })
                    .font(type_body())
                    .color(fg_secondary()),
                );
            }
            vel
        };
        video_el = video_el
            .hit()
            .on_press(|st: &mut AppState| st.capture_viewer_toggle_play())
            .on_double_press(|st: &mut AppState, tx: &mut Tx| {
                st.capture_viewer_toggle_fullscreen(tx);
            });
        video_el
    } else if let Some(ref err) = v.decode_error {
        col()
            .key("cap-viewer-error")
            .center()
            .gap(SPACE_8)
            .px(SPACE_24)
            .child(
                text(err.clone())
                    .key("cap-viewer-error-text")
                    .font(type_body())
                    .color(fg_secondary()),
            )
    } else if let Some(ref decoded) = v.image {
        el().key("cap-viewer-image")
            .role("img")
            .label(display_name.to_string())
            .w(disp_w.max(1.0))
            .h(disp_h.max(1.0))
            .pixels_fit(&decoded.pixels, SurfaceFit::Fit)
            .offset(pan[0], pan[1])
            .inert()
    } else {
        col().key("cap-viewer-empty").center().child(
            text("Capture preview unavailable.")
                .font(type_body())
                .color(fg_secondary()),
        )
    };

    let mut stage = el()
        .key("cap-viewer-stage")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .clip_rounded(0.0)
        .center()
        .hit()
        .on_layout(|st: &mut AppState, r| {
            if r[2] > 1.0
                && r[3] > 1.0
                && let Some(CaptureOverlay::Viewer(ref mut vw)) = st.media.captures_ui.overlay
                && ((vw.stage_size[0] - r[2]).abs() > 1.0 || (vw.stage_size[1] - r[3]).abs() > 1.0)
            {
                vw.stage_size = [r[2], r[3]];
            }
        })
        .on_magnify(|st: &mut AppState, ev: MagnifyEvent, _| {
            if let Some(CaptureOverlay::Viewer(ref mut vw)) = st.media.captures_ui.overlay
                && vw.item.kind == "screenshot"
            {
                let factor = (1.0 + ev.delta).max(0.1);
                vw.lightbox.zoom_by(factor);
                return true;
            }
            false
        })
        .on_wheel(|st: &mut AppState, ev: WheelEvent, _| {
            if let Some(CaptureOverlay::Viewer(ref mut vw)) = st.media.captures_ui.overlay
                && vw.item.kind == "screenshot"
            {
                let factor = (1.0 + ev.dy / 200.0).max(0.1);
                vw.lightbox.zoom_by(factor);
                return true;
            }
            false
        })
        .child(stage_child);

    if !is_video {
        stage = stage
            .on_double_press(|st: &mut AppState| st.capture_viewer_toggle_fit_100())
            .on_drag(move |st: &mut AppState, drag, _| {
                let scale_now = st.effective_scale();
                let Some(CaptureOverlay::Viewer(ref mut vw)) = st.media.captures_ui.overlay else {
                    return;
                };
                if !vw.lightbox.is_zoomed() {
                    vw.pan_drag_origin = None;
                    return;
                }
                let Some(ref img) = vw.image else {
                    return;
                };
                let st_sz = if vw.stage_size[0] > 64.0 && vw.stage_size[1] > 64.0 {
                    vw.stage_size
                } else {
                    [stage_w, stage_h]
                };
                let (dw, dh, _, _) =
                    compute_viewer_image_layout(img.size, st_sz, scale_now, vw.lightbox.zoom());
                match drag.phase {
                    Phase::Down => {
                        vw.pan_drag_origin = Some(vw.lightbox.pan());
                    }
                    Phase::Move => {
                        if let Some(origin) = vw.pan_drag_origin {
                            let next = clamp_viewer_pan(
                                [origin[0] + drag.dx, origin[1] + drag.dy],
                                [dw, dh],
                                st_sz,
                            );
                            vw.lightbox.set_pan(next);
                        }
                    }
                    Phase::Up => {
                        if drag.cancelled()
                            && let Some(origin) = vw.pan_drag_origin
                        {
                            vw.lightbox.set_pan(origin);
                        }
                        vw.pan_drag_origin = None;
                    }
                }
            });
    }

    let mut middle = row()
        .key("cap-viewer-middle")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(if compact { SPACE_8 } else { SPACE_16 })
        .py(SPACE_8)
        .gap(if compact { SPACE_8 } else { SPACE_12 })
        .center_y()
        .fill(BG);

    if total > 1 && v.trim.is_none() {
        let prev_btn = IconBtn::quiet(
            "cap-viewer-prev",
            "Previous capture",
            icon_chevron_left(20.0, if can_prev { FG } else { fg_tertiary() }),
        )
        .keys("Left")
        .disabled(!can_prev)
        .on_press_tx(|st: &mut AppState, tx| {
            st.capture_viewer_switch_slide(-1, Some(tx));
        })
        .press_on_return();
        middle = middle.child(
            el().radius(RADIUS_PILL)
                .fill(quiet_control_surface())
                .child(prev_btn),
        );
    }

    middle = middle.child(stage);

    if total > 1 && v.trim.is_none() {
        let next_btn = IconBtn::quiet(
            "cap-viewer-next",
            "Next capture",
            icon_chevron_right(20.0, if can_next { FG } else { fg_tertiary() }),
        )
        .keys("Right")
        .disabled(!can_next)
        .on_press_tx(|st: &mut AppState, tx| {
            st.capture_viewer_switch_slide(1, Some(tx));
        })
        .press_on_return();
        middle = middle.child(
            el().radius(RADIUS_PILL)
                .fill(quiet_control_surface())
                .child(next_btn),
        );
    }

    let video_controls = is_video.then(|| {
        let dur = v.video_duration.max(0.0);
        let frac = if dur > 0.001 {
            (v.video_time / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let time_label = format!(
            "{} / {}",
            format_viewer_time(v.video_time),
            format_viewer_time(dur)
        );
        let vol_icon = if v.video_muted || v.video_volume <= 0.001 {
            icon_volume_off(16.0, FG)
        } else if v.video_volume < 0.5 {
            icon_volume_low(16.0, FG)
        } else {
            icon_volume(16.0, FG)
        };
        let vol_w = if compact { 56.0 } else { 96.0 };
        let time_est = (time_label.len() as f32 * 8.5).max(88.0);
        let fixed_chrome = if compact {
            24.0 + 36.0 * 3.0 + 8.0 * 5.0 + vol_w + time_est + 16.0
        } else {
            48.0 + 36.0 * 3.0 + 12.0 * 5.0 + vol_w + time_est + 24.0
        };
        let scrub_w = (win_w - fixed_chrome).clamp(72.0, 900.0);
        let scrub_frac = frac;
        let vol_frac = if v.video_muted { 0.0 } else { v.video_volume };

        let bar = row()
            .key("cap-viewer-video-bar")
            .w_full()
            .h(VIDEO_BAR_H)
            .px(if compact { SPACE_12 } else { SPACE_24 })
            .gap(if compact { SPACE_8 } else { SPACE_12 })
            .center_y()
            .justify_center()
            .fill(BG)
            .hit()
            .child(
                IconBtn::quiet(
                    "cap-viewer-play",
                    if v.video_playing { "Pause" } else { "Play" },
                    if v.video_playing {
                        icon_pause_filled(16.0, FG)
                    } else {
                        icon_play(16.0, FG)
                    },
                )
                .compact()
                .keys("Space")
                .on_press(|st: &mut AppState| st.capture_viewer_toggle_play())
                .press_on_return(),
            );
        let bar = if let Some(rail) = v.trim.as_ref().and_then(|edit| {
            edit.timeline(
                win_w - fixed_chrome + time_est,
                v.video_time,
                s.text_scale(),
            )
        }) {
            bar.child(rail)
        } else {
            bar.child(
                text(time_label)
                    .key("cap-viewer-time")
                    .font(type_tabular(type_detail()))
                    .color(fg_secondary()),
            )
            .child(
                Slider::new("cap-viewer-scrub", "Playback position", scrub_w, scrub_frac)
                    .dragging(v.video_scrubbing)
                    .build()
                    .help("Seek video")
                    .on_drag(move |st: &mut AppState, d, _| {
                        let next_frac = slider_drag_fraction(d, scrub_frac);
                        let dur_now = match st.media.captures_ui.overlay {
                            Some(CaptureOverlay::Viewer(ref mut vw)) => {
                                vw.video_scrubbing = d.phase != Phase::Up;
                                vw.video_duration.max(0.0)
                            }
                            _ => return,
                        };
                        let target = f64::from(next_frac) * dur_now;
                        st.capture_viewer_seek(target, d.phase != Phase::Up);
                    }),
            )
        };
        bar.child(
            IconBtn::quiet(
                "cap-viewer-mute",
                if v.video_muted { "Unmute" } else { "Mute" },
                vol_icon,
            )
            .compact()
            .keys("M")
            .on_press(|st: &mut AppState| st.capture_viewer_toggle_mute())
            .press_on_return(),
        )
        .child(
            Slider::new("cap-viewer-volume", "Volume", vol_w, vol_frac)
                .build()
                .help("Volume")
                .on_drag(move |st: &mut AppState, d, _| {
                    let next_vol = slider_drag_fraction(d, vol_frac);
                    st.capture_viewer_set_volume(next_vol);
                }),
        )
        .child(
            IconBtn::quiet(
                "cap-viewer-fullscreen",
                if v.video_fullscreen {
                    "Exit fullscreen"
                } else {
                    "Fullscreen"
                },
                if v.video_fullscreen {
                    icon_collapse(16.0, FG)
                } else {
                    icon_fullscreen(16.0, FG)
                },
            )
            .compact()
            .keys("F")
            .on_press_tx(|st: &mut AppState, tx| {
                st.capture_viewer_toggle_fullscreen(tx);
            })
            .press_on_return(),
        )
    });

    let shell_card = col()
        .key("cap-viewer")
        .role("dialog")
        .label_static("Capture viewer")
        .focusable(true)
        .tab_index(-1)
        .autofocus()
        .w_full()
        .h_full()
        .fill(BG)
        .hit()
        .child(top_bar)
        .child(middle)
        .children(video_controls);

    let frame = el()
        .key("cap-viewer-frame")
        .pin(Some(0.0), Some(top_inset), Some(0.0), Some(0.0))
        .fill(BG)
        .transition(overlay_transition())
        .modal_tx(false, |st: &mut AppState, tx| {
            if !st.dismiss_capture_overlay_escape(tx) {
                tx.focus("cap-viewer", false);
            }
        })
        .modal_live(["top-bar", "top-bar-drag-strip", "cap-clip-bar"])
        .on_key(|st: &mut AppState, ev: &KeyEvent, tx| {
            if ev.mods.alt || ev.mods.logo || ev.mods.cmd {
                return false;
            }
            if ev.mods.ctrl {
                if ev.mods.shift {
                    return false;
                }
                return match &ev.key {
                    Key::Text(t) if t.eq_ignore_ascii_case("c") => st.capture_viewer_copy(tx),
                    Key::Command('c' | 'C') => st.capture_viewer_copy(tx),
                    _ => false,
                };
            }
            match &ev.key {
                Key::Left => {
                    if ev.mods.shift {
                        let cur = match st.media.captures_ui.overlay {
                            Some(CaptureOverlay::Viewer(ref vw)) => vw.video_time,
                            _ => 0.0,
                        };
                        st.capture_viewer_seek(cur - VIDEO_SEEK_STEP_SECS, false);
                        true
                    } else {
                        st.capture_viewer_switch_slide(-1, Some(tx));
                        true
                    }
                }
                Key::Right => {
                    if ev.mods.shift {
                        let cur = match st.media.captures_ui.overlay {
                            Some(CaptureOverlay::Viewer(ref vw)) => vw.video_time,
                            _ => 0.0,
                        };
                        st.capture_viewer_seek(cur + VIDEO_SEEK_STEP_SECS, false);
                        true
                    } else {
                        st.capture_viewer_switch_slide(1, Some(tx));
                        true
                    }
                }
                Key::Delete => {
                    if tx.key_repeat() {
                        return true;
                    }
                    st.capture_overlay_arm_or_delete_ex(tx, true);
                    true
                }
                Key::Escape | Key::Backspace => st.dismiss_capture_overlay_escape(tx),
                Key::Text(t) if t == " " => {
                    if ev.mods.shift || tx.text_focused() {
                        return false;
                    }
                    let focused = tx.focused();
                    if focused.is_none()
                        || matches!(
                            focused,
                            Some("cap-viewer" | "cap-viewer-stage" | "cap-viewer-video")
                        )
                    {
                        st.capture_viewer_toggle_play();
                        true
                    } else {
                        false
                    }
                }
                Key::Text(t)
                    if !ev.mods.shift && !tx.text_focused() && t.eq_ignore_ascii_case("k") =>
                {
                    st.capture_viewer_toggle_play();
                    true
                }
                Key::Text(t)
                    if !ev.mods.shift && !tx.text_focused() && t.eq_ignore_ascii_case("m") =>
                {
                    st.capture_viewer_toggle_mute();
                    true
                }
                Key::Text(t)
                    if !ev.mods.shift && !tx.text_focused() && t.eq_ignore_ascii_case("f") =>
                {
                    st.capture_viewer_toggle_fullscreen(tx);
                    true
                }
                Key::Text(t)
                    if !ev.mods.shift && !tx.text_focused() && t.eq_ignore_ascii_case("e") =>
                {
                    st.capture_viewer_enter_editor();
                    true
                }
                Key::Text(t) if !tx.text_focused() && (t == "+" || t == "=") => {
                    if let Some(CaptureOverlay::Viewer(ref mut vw)) = st.media.captures_ui.overlay {
                        vw.lightbox.zoom_in();
                    }
                    true
                }
                Key::Text(t) if !tx.text_focused() && (t == "-" || t == "_") => {
                    if let Some(CaptureOverlay::Viewer(ref mut vw)) = st.media.captures_ui.overlay {
                        vw.lightbox.zoom_out();
                    }
                    true
                }
                Key::Text(t) if !ev.mods.shift && !tx.text_focused() && t == "0" => {
                    if let Some(CaptureOverlay::Viewer(ref mut vw)) = st.media.captures_ui.overlay {
                        vw.lightbox.reset_zoom();
                    }
                    true
                }
                _ => false,
            }
        })
        .on_key_up(|st: &mut AppState, ev: &KeyEvent, _| {
            if ev.key == Key::Delete {
                st.note_delete_key_up();
                return true;
            }
            false
        })
        .child(shell_card);

    let mut out = Vec::new();
    if !v.video_fullscreen {
        out.push(
            el().key("cap-viewer-titlebar-scrim")
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(TOP_BAR_H)
                .fill(scrim_fill())
                .inert(),
        );
    }
    out.push(frame);
    if let Some(edit) = &v.trim {
        out.extend(edit.menu());
    }
    out
}

fn editor_layers(s: &AppState, ed: &SnipEditorState, _scale: f32) -> Vec<El> {
    let win_w = if s.chrome.top_bar_width > 1.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let win_h = if s.chrome.window_height > 1.0 {
        s.chrome.window_height
    } else {
        800.0
    };
    let compact = win_w < EDITOR_COMPACT_BELOW * s.text_scale().max(1.0);
    let dirty = ed.is_dirty();
    let can_undo = ed.can_undo();
    let can_redo = ed.can_redo();
    let can_delete = !ed.item.id.is_empty();
    let confirm_key = AppState::capture_delete_confirm_key(&ed.item.id);
    let delete_armed = can_delete && s.is_confirm_armed(&confirm_key);
    let copied_now = ed
        .copied_feedback_until
        .is_some_and(|until| s.clock_secs_now() < until);
    // Nothing may edit or export the 2x2 fallback placeholder: until the real
    // pixels arrive the canvas is display-only and the tools are off.
    let blocked = ed.decode_error.is_some() || ed.decoding;
    // The Save / Discard question only exists while there is work to save. An
    // undo back to clean takes it away instead of claiming edits that are gone.
    let prompt_up = s.media.captures_ui.prompt.is_some() && (dirty || ed.saving);

    let tool_btn =
        |tool: SnipTool, key: &'static str, label: &'static str, keys: &'static str, icon: El| {
            let active = ed.tool == tool;
            el().radius(RADIUS_PILL)
                .fill(if active {
                    FG.alpha(0.16)
                } else {
                    quiet_control_surface()
                })
                .motion(MOTION_FAST)
                .child(
                    IconBtn::quiet(key, label, icon)
                        .compact()
                        .checked(active)
                        .keys(keys)
                        .disabled(blocked)
                        .on_press(move |st: &mut AppState| {
                            st.snip_editor_set_tool(tool);
                        })
                        .press_on_return(),
                )
        };

    let tools_strip = row()
        .key("cap-editor-tools")
        .gap(SPACE_4)
        .center_y()
        .child(tool_btn(
            SnipTool::Crop,
            "cap-editor-tool-crop",
            "Crop",
            "C",
            icon_snip(16.0, FG),
        ))
        .child(tool_btn(
            SnipTool::Pen,
            "cap-editor-tool-pen",
            "Pen",
            "P",
            icon_edit(16.0, FG),
        ))
        .child(tool_btn(
            SnipTool::Highlighter,
            "cap-editor-tool-highlighter",
            "Highlighter",
            "H",
            icon_sparkles(16.0, FG),
        ))
        .child(tool_btn(
            SnipTool::Arrow,
            "cap-editor-tool-arrow",
            "Arrow",
            "A",
            icon_arrow_right(16.0, FG),
        ))
        .child(tool_btn(
            SnipTool::Rect,
            "cap-editor-tool-rect",
            "Rectangle",
            "R",
            icon_borderless(16.0, FG),
        ))
        .child(el().w(SPACE_8).h(1.0).inert())
        .child(
            IconBtn::quiet(
                "cap-editor-undo",
                "Undo",
                icon_rotate_ccw(16.0, if can_undo { FG } else { fg_tertiary() }),
            )
            .compact()
            .keys("Ctrl+Z")
            .disabled(!can_undo || blocked)
            .on_press(|st: &mut AppState| {
                st.snip_editor_undo();
            })
            .press_on_return(),
        )
        .child(
            IconBtn::quiet(
                "cap-editor-redo",
                "Redo",
                icon_forward(16.0, if can_redo { FG } else { fg_tertiary() }),
            )
            .compact()
            .keys("Ctrl+Y")
            .disabled(!can_redo || blocked)
            .on_press(|st: &mut AppState| {
                st.snip_editor_redo();
            })
            .press_on_return(),
        );

    let copy_ctrl = if compact {
        IconBtn::quiet(
            "cap-editor-copy",
            if copied_now { "Copied" } else { "Copy" },
            if copied_now {
                icon_check(16.0, FG)
            } else {
                icon_copy(16.0, FG)
            },
        )
        .compact()
        .tip(if dirty {
            "Copy edited snip to clipboard"
        } else {
            "Copy snip to clipboard (already copied automatically)"
        })
        .keys("Ctrl+C")
        .disabled(blocked)
        .on_press_tx(|st: &mut AppState, tx| {
            st.snip_editor_copy(tx);
        })
        .press_on_return()
    } else {
        Btn::quiet(
            "cap-editor-copy",
            if copied_now { "Copied" } else { "Copy" },
        )
        .compact()
        .pad_x(SPACE_12)
        .icon(if copied_now {
            icon_check(16.0, FG)
        } else {
            icon_copy(16.0, FG)
        })
        .aria_label(if copied_now { "Copied" } else { "Copy image" })
        .tip(if dirty {
            "Copy edited snip to clipboard"
        } else {
            "Copy snip to clipboard (already copied automatically)"
        })
        .keys("Ctrl+C")
        .disabled(blocked)
        .on_press_tx(|st: &mut AppState, tx| {
            st.snip_editor_copy(tx);
        })
        .press_on_return()
    };

    let reading = s.media.captures_ui.text_read.is_some();
    let text_label = if reading { "Reading…" } else { "Copy text" };
    let text_tip = if ed.crop.is_some() {
        "Copy text from this crop using Windows text recognition"
    } else {
        "Copy text using Windows text recognition"
    };
    let text_disabled = reading || prompt_up || !ed.can_read_text() || !cfg!(windows);
    let copy_text_ctrl = if compact {
        IconBtn::quiet("cap-editor-copy-text", text_label, icon_notes(16.0, FG))
            .answer(s.answers.get("cap-editor-copy-text"))
            .compact()
            .tip(text_tip)
            .keys("Ctrl+Shift+C")
            .disabled(text_disabled)
            .on_press(|st: &mut AppState| st.snip_editor_copy_text())
            .press_on_return()
    } else {
        Btn::quiet("cap-editor-copy-text", text_label)
            .answer(s.answers.get("cap-editor-copy-text"))
            .compact()
            .pad_x(SPACE_12)
            .icon(icon_notes(16.0, FG))
            .tip(text_tip)
            .keys("Ctrl+Shift+C")
            .disabled(text_disabled)
            .on_press(|st: &mut AppState| st.snip_editor_copy_text())
            .press_on_return()
    };

    let save_ctrl = if compact {
        IconBtn::quiet(
            "cap-editor-save",
            if ed.saving {
                "Saving…"
            } else if dirty {
                "Save edit"
            } else {
                "Already saved"
            },
            if dirty {
                icon_download(16.0, FG)
            } else {
                icon_check(16.0, fg_secondary())
            },
        )
        .answer(s.answers.get("cap-editor-save"))
        .compact()
        .tip(if dirty {
            "Save edited copy beside original"
        } else {
            "Already saved in your captures folder"
        })
        .keys("Ctrl+S")
        .disabled(!dirty || ed.saving || blocked)
        .on_press_tx(|st: &mut AppState, tx| {
            st.snip_editor_save(tx, false);
        })
        .press_on_return()
    } else {
        Btn::quiet(
            "cap-editor-save",
            if ed.saving {
                "Saving…"
            } else if dirty {
                "Save"
            } else {
                "Saved"
            },
        )
        .answer(s.answers.get("cap-editor-save"))
        .compact()
        .pad_x(SPACE_12)
        .icon(if dirty {
            icon_download(16.0, FG)
        } else {
            icon_check(16.0, fg_secondary())
        })
        .aria_label(if ed.saving {
            "Saving…"
        } else if dirty {
            "Save edited copy"
        } else {
            "Already saved"
        })
        .tip(if ed.saving {
            "Saving your edits"
        } else if dirty {
            "Save edited copy beside original"
        } else {
            "Already saved in your captures folder"
        })
        .keys("Ctrl+S")
        .disabled(!dirty || ed.saving || blocked)
        .on_press_tx(|st: &mut AppState, tx| {
            st.snip_editor_save(tx, false);
        })
        .press_on_return()
    };

    let delete_label = if delete_armed {
        if compact {
            "Delete?"
        } else {
            "Delete capture?"
        }
    } else {
        "Delete"
    };

    let delete_ctrl = if compact && !delete_armed {
        IconBtn::destructive("cap-editor-delete", "Delete snip", icon_trash(16.0, bad()))
            .compact()
            .keys("Delete")
            .disabled(!can_delete)
            .on_press_tx(|st: &mut AppState, tx| {
                st.capture_overlay_arm_or_delete(tx);
            })
            .press_on_return()
    } else {
        Btn::destructive("cap-editor-delete", delete_label)
            .compact()
            .pad_x(if compact { SPACE_8 } else { SPACE_12 })
            .icon(icon_trash(16.0, bad()))
            .aria_label(if delete_armed {
                "Confirm delete snip"
            } else {
                "Delete snip"
            })
            .tip(if delete_armed {
                "Click again to move to the Recycle Bin"
            } else {
                "Delete snip"
            })
            .keys("Delete")
            .disabled(!can_delete)
            .on_press_tx(|st: &mut AppState, tx| {
                st.capture_overlay_arm_or_delete(tx);
            })
            .press_on_return()
    };

    // Only one white action at a time: while the replace prompt asks Save or
    // Discard, "Save & open" is the primary choice and Done steps back.
    let done_ctrl = if prompt_up {
        Btn::quiet("cap-editor-done", "Done")
    } else {
        Btn::primary("cap-editor-done", "Done")
    }
    .size(BtnSize::Compact)
    .pad_x(SPACE_16)
    .aria_label("Done editing")
    .tip(if dirty {
        "Save edited copy and close"
    } else {
        "Close snip editor"
    })
    .keys("Enter")
    // The handler refuses to close while the decode is still running, so the
    // button must look and behave disabled instead of being a silent no-op.
    .disabled(ed.saving || ed.decoding)
    .on_press_tx(|st: &mut AppState, tx| {
        st.snip_editor_save(tx, true);
    })
    .press_on_return();

    let right_strip = row()
        .key("cap-editor-actions")
        .gap(SPACE_8)
        .center_y()
        .child(copy_ctrl)
        .child(copy_text_ctrl)
        .child(save_ctrl)
        .child(delete_ctrl)
        .child(done_ctrl);

    let top_bar = if compact && delete_armed {
        col()
            .key("cap-editor-topbar")
            .w_full()
            .px(SPACE_12)
            .py(SPACE_8)
            .gap(SPACE_8)
            .fill(BG)
            .hit()
            .child(
                row()
                    .w_full()
                    .justify_center()
                    .center_y()
                    .child(tools_strip),
            )
            .child(row().w_full().justify_end().center_y().child(right_strip))
    } else if compact {
        col()
            .key("cap-editor-topbar")
            .w_full()
            .px(SPACE_12)
            .py(SPACE_8)
            .gap(SPACE_8)
            .fill(BG)
            .hit()
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .gap(SPACE_8)
                    .child(tools_strip)
                    .child(right_strip),
            )
    } else {
        let name = if ed.item.name.trim().is_empty() {
            "Snip"
        } else {
            ed.item.name.as_str()
        };
        let status_words = if dirty {
            "Unsaved edits"
        } else {
            "Saved · Copied"
        };
        col()
            .key("cap-editor-topbar")
            .w_full()
            .fill(BG)
            .hit()
            .child(
                row()
                    .w_full()
                    .h(60.0)
                    .px(SPACE_24)
                    .gap(SPACE_16)
                    .center_y()
                    .justify_between()
                    .child(
                        col()
                            .shrink()
                            .gap(SPACE_4)
                            .child(
                                text(name.to_string())
                                    .key("cap-editor-name")
                                    .font(type_control())
                                    .color(FG)
                                    .truncate(),
                            )
                            .child(
                                text(status_words)
                                    .key("cap-editor-status")
                                    .font(type_detail())
                                    .color(fg_secondary())
                                    .truncate(),
                            ),
                    )
                    .child(tools_strip)
                    .child(right_strip),
            )
    };

    let stage_w = if ed.stage_size[0] > 64.0 {
        ed.stage_size[0]
    } else {
        (win_w - SPACE_32_FALLBACK).max(160.0)
    };
    let stage_h = if ed.stage_size[1] > 64.0 {
        ed.stage_size[1]
    } else {
        (win_h - TOP_BAR_H - 96.0).max(160.0)
    };

    let nw = ed.image.size[0].max(1) as f32;
    let nh = ed.image.size[1].max(1) as f32;
    let fit_k = (stage_w / nw).min(stage_h / nh);
    let fw = (nw * fit_k).max(1.0);
    let fh = (nh * fit_k).max(1.0);

    let stage_body = if let Some(ref err) = ed.decode_error {
        col()
            .key("cap-editor-error")
            .center()
            .gap(SPACE_8)
            .px(SPACE_24)
            .child(
                text(err.clone())
                    .key("cap-editor-error-text")
                    .font(type_body())
                    .color(fg_secondary()),
            )
    } else {
        let canvas_base = ImageCanvas::<AppState>::new(&ed.canvas, &ed.image.pixels)
            .key("cap-editor-canvas")
            .size(stage_w, stage_h)
            .crop_scrim(BG.alpha(0.65))
            .crop_border(FG)
            .handle_color(FG);
        // A drawing before the decode lands would mark the 2x2 placeholder
        // dirty and pin the canvas at that size: take input only once decoded.
        let canvas_el = if ed.decoding {
            canvas_base.build()
        } else {
            canvas_base
                .on_state(|st: &mut AppState| match st.media.captures_ui.overlay {
                    Some(CaptureOverlay::Editor(ref mut editor)) => &mut editor.canvas,
                    _ => unreachable!("ImageCanvas active only while SnipEditor is open"),
                })
                .on_change(|st: &mut AppState, _| {
                    st.snip_editor_commit_canvas_change();
                })
                .build()
        };

        let committed_overlay = (!ed.annotations.is_empty()).then(|| {
            let committed_shape = paint_committed_annotations(&ed.annotations, ed.image.size);
            el().key("cap-editor-committed-overlay")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .inert()
                .child(
                    canvas(committed_shape)
                        .size(fw, fh)
                        .instant_changes()
                        .inert(),
                )
        });

        el().size(stage_w, stage_h)
            .center()
            .child(canvas_el)
            .children(committed_overlay)
    };

    let stage = el()
        .key("cap-editor-stage")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(if compact { SPACE_8 } else { SPACE_24 })
        .py(if compact { SPACE_8 } else { SPACE_16 })
        .center()
        .fill(BG)
        .hit()
        .on_layout(move |st: &mut AppState, r| {
            let pad_x = if compact { SPACE_16 } else { SPACE_24 * 2.0 };
            let pad_y = if compact { SPACE_16 } else { SPACE_16 * 2.0 };
            let iw = (r[2] - pad_x).max(64.0);
            let ih = (r[3] - pad_y).max(64.0);
            if let Some(CaptureOverlay::Editor(ref mut editor)) = st.media.captures_ui.overlay
                && ((editor.stage_size[0] - iw).abs() > 1.0
                    || (editor.stage_size[1] - ih).abs() > 1.0)
            {
                editor.stage_size = [iw, ih];
            }
        })
        .child(stage_body);

    let replace_prompt = prompt_up.then(|| {
        let ui = &s.media.captures_ui;
        let (body, discard_label, save_label) = match ui.prompt_nav() {
            Some(_) => (
                "Save or discard these edits to leave.",
                "Discard & leave",
                "Save & leave",
            ),
            None => (
                "Save or discard these edits to close.",
                "Discard & close",
                "Save & close",
            ),
        };
        let words = col()
            .min_w(0.0)
            .gap(SPACE_4)
            .child(text("Unsaved edits").font(type_control()).color(FG))
            .child(
                text(body)
                    .font(type_detail())
                    .color(fg_secondary())
                    .truncate(),
            );
        let buttons = row()
            .gap(SPACE_8)
            .center_y()
            .child(
                Btn::quiet("cap-editor-replace-cancel", "Keep editing")
                    .compact()
                    .on_press(|st: &mut AppState| st.snip_replace_cancel())
                    .press_on_return(),
            )
            .child(
                Btn::quiet("cap-editor-replace-discard", discard_label)
                    .compact()
                    .on_press_tx(|st: &mut AppState, tx| {
                        st.snip_replace_discard_and_open(tx);
                    })
                    .press_on_return(),
            )
            .child(
                Btn::primary("cap-editor-replace-save", save_label)
                    .compact()
                    .on_press_tx(|st: &mut AppState, tx| {
                        st.snip_editor_save_and_open_pending(tx);
                    })
                    .press_on_return(),
            );
        // A narrow window cannot hold the sentence and three buttons on one
        // line: stack them so neither is clipped at 640x400.
        let body = if compact {
            col()
                .w_full()
                .gap(SPACE_8)
                .child(words)
                .child(row().w_full().justify_end().center_y().child(buttons))
        } else {
            row()
                .w_full()
                .gap(SPACE_12)
                .center_y()
                .justify_between()
                .child(words)
                .child(buttons)
        };
        body.key("cap-editor-replace-prompt")
            .px(if compact { SPACE_12 } else { SPACE_24 })
            .py(SPACE_8)
            .fill(FG.alpha(0.08))
            .hit()
    });

    let editor_shell = col()
        .key("cap-editor")
        .role("dialog")
        .label_static("Snip editor")
        .focusable(true)
        .tab_index(-1)
        .autofocus()
        .w_full()
        .h_full()
        .fill(BG)
        .hit()
        .child(top_bar)
        .children(replace_prompt)
        .child(stage);

    let frame = el()
        .key("cap-editor-frame")
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .fill(BG)
        .transition(overlay_transition())
        .modal_tx(false, |st: &mut AppState, tx| {
            if !st.dismiss_capture_overlay_escape(tx) {
                tx.focus("cap-editor", false);
            }
        })
        .modal_live(["top-bar", "top-bar-drag-strip"])
        .on_key(|st: &mut AppState, ev: &KeyEvent, tx| {
            if ev.mods.alt || ev.mods.logo || ev.mods.cmd {
                return false;
            }
            if ev.mods.ctrl {
                if ev.mods.shift
                    && (matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("c"))
                        || matches!(ev.key, Key::Command('c' | 'C')))
                {
                    if !tx.key_repeat() {
                        st.snip_editor_copy_text();
                    }
                    return true;
                }
                return match &ev.key {
                    Key::Text(t) if !ev.mods.shift && t.eq_ignore_ascii_case("c") => {
                        st.snip_editor_copy(tx)
                    }
                    Key::Command('c' | 'C') if !ev.mods.shift => st.snip_editor_copy(tx),
                    Key::Text(t) if !ev.mods.shift && t.eq_ignore_ascii_case("s") => {
                        if tx.key_repeat() {
                            return true;
                        }
                        st.snip_editor_save(tx, false);
                        true
                    }
                    Key::Command('s' | 'S') if !ev.mods.shift => {
                        if tx.key_repeat() {
                            return true;
                        }
                        st.snip_editor_save(tx, false);
                        true
                    }
                    Key::Text(t) if t.eq_ignore_ascii_case("z") && ev.mods.shift => {
                        st.snip_editor_redo();
                        true
                    }
                    Key::Text(t) if t.eq_ignore_ascii_case("z") => {
                        st.snip_editor_undo();
                        true
                    }
                    Key::Command('z' | 'Z') if ev.mods.shift => {
                        st.snip_editor_redo();
                        true
                    }
                    Key::Command('z' | 'Z') => {
                        st.snip_editor_undo();
                        true
                    }
                    Key::Text(t) if !ev.mods.shift && t.eq_ignore_ascii_case("y") => {
                        st.snip_editor_redo();
                        true
                    }
                    Key::Command('y' | 'Y') if !ev.mods.shift => {
                        st.snip_editor_redo();
                        true
                    }
                    _ => false,
                };
            }
            match &ev.key {
                Key::Escape => st.dismiss_capture_overlay_escape(tx),
                Key::Enter => {
                    if ev.mods.shift || tx.text_focused() {
                        return false;
                    }
                    let focused = tx.focused();
                    if focused.is_none()
                        || matches!(
                            focused,
                            Some("cap-editor" | "cap-editor-stage" | "cap-editor-canvas")
                        )
                    {
                        if !tx.key_repeat() {
                            st.snip_editor_save(tx, true);
                        }
                        true
                    } else {
                        false
                    }
                }
                Key::Delete => {
                    if tx.key_repeat() {
                        return true;
                    }
                    st.capture_overlay_arm_or_delete_ex(tx, true);
                    true
                }
                Key::Text(t)
                    if !ev.mods.shift && !tx.text_focused() && t.eq_ignore_ascii_case("c") =>
                {
                    st.snip_editor_set_tool(SnipTool::Crop);
                    true
                }
                Key::Text(t)
                    if !ev.mods.shift && !tx.text_focused() && t.eq_ignore_ascii_case("p") =>
                {
                    st.snip_editor_set_tool(SnipTool::Pen);
                    true
                }
                Key::Text(t)
                    if !ev.mods.shift && !tx.text_focused() && t.eq_ignore_ascii_case("h") =>
                {
                    st.snip_editor_set_tool(SnipTool::Highlighter);
                    true
                }
                Key::Text(t)
                    if !ev.mods.shift && !tx.text_focused() && t.eq_ignore_ascii_case("a") =>
                {
                    st.snip_editor_set_tool(SnipTool::Arrow);
                    true
                }
                Key::Text(t)
                    if !ev.mods.shift && !tx.text_focused() && t.eq_ignore_ascii_case("r") =>
                {
                    st.snip_editor_set_tool(SnipTool::Rect);
                    true
                }
                _ => false,
            }
        })
        .on_key_up(|st: &mut AppState, ev: &KeyEvent, _| {
            if ev.key == Key::Delete {
                st.note_delete_key_up();
                return true;
            }
            false
        })
        .child(editor_shell);

    vec![
        el().key("cap-editor-titlebar-scrim")
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(TOP_BAR_H)
            .fill(scrim_fill())
            .inert(),
        frame,
    ]
}

const SPACE_32_FALLBACK: f32 = 48.0;
