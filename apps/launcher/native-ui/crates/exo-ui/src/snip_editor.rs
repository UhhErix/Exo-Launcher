use crate::image_cache::bucket_dim;
use crate::state::{AppState, HostStatus};
use exo_kit::{
    BG, Btn, Chip, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, PAGE_GUTTER, PRESS_SCALE, PRIMARY_FG,
    RADIUS_SMALL, ROW_CONTROL_GAP, SPRING_BASE, SPRING_QUICK, TITLEBAR_HEIGHT, TRANSPARENT, bad,
    card_border, chip_row, fg_muted, focus_ring_color, folder_color_swatch, glass_rim_top,
    glass_still_panel_fill, good, hairline, hover_fill, icon_notes, icon_scissors, icon_sliders,
    icon_sparkles, pressed_fill, scaled, scrim_fill, selected_fill, spinner, subtle_fill,
    type_body, type_small,
};
use exo_rpc::{
    ArtBase, CaptureItem, CaptureSaveImageReply, CaptureTextReply, METHOD_CAPTURE_SAVE_IMAGE,
    METHOD_CAPTURE_TEXT,
};
use rune::{
    CanvasAnnotation, CanvasTool, ClipboardContent, ClipboardImage, Color, CropRect, Cursor, El,
    ImageCanvas, ImageCanvasState, Key, KeyEvent, Pixels, ScrollSpec, Tx, col, el, row, text,
};
use serde_json::json;
use std::path::PathBuf;
use std::time::Duration;

fn annotate_red() -> Color {
    bad()
}

fn highlight_yellow() -> Color {
    folder_color_swatch("yellow", 0.45)
}

fn blur_tint() -> Color {
    glass_still_panel_fill()
}

fn crop_scrim() -> Color {
    scrim_fill()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SnipTab {
    Crop,
    #[default]
    Markup,
    Blur,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SnipMarkupTool {
    #[default]
    Arrow,
    Box,
    Highlight,
    Freehand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CropShape {
    #[default]
    Free,
    Wide,
    Tall,
    Square,
}

impl CropShape {
    pub fn ratio(self) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Wide => Some(16.0 / 9.0),
            Self::Tall => Some(9.0 / 16.0),
            Self::Square => Some(1.0),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Wide => "16:9",
            Self::Tall => "9:16",
            Self::Square => "Square",
        }
    }
}

pub fn centered_crop(ratio: f32, width: u32, height: u32) -> CropRect {
    let wf = width.max(1) as f32;
    let hf = height.max(1) as f32;
    if !ratio.is_finite() || ratio <= 0.0 {
        return CropRect::clamped(0.0, 0.0, wf, hf, wf, hf, 8.0);
    }
    let w = wf.min(hf * ratio);
    let h = w / ratio;
    if !w.is_finite() || !h.is_finite() {
        return CropRect::clamped(0.0, 0.0, wf, hf, wf, hf, 8.0);
    }
    CropRect::clamped((wf - w) * 0.5, (hf - h) * 0.5, w, h, wf, hf, 8.0)
}

pub fn blur_cell_size(rect_w: f32, rect_h: f32, unit: f32) -> f32 {
    (unit * 8.0).max(rect_w.min(rect_h)).max(4.0)
}

pub fn apply_cell_blur(
    rgba: &mut [u8],
    img_w: u32,
    img_h: u32,
    rx: u32,
    ry: u32,
    rw: u32,
    rh: u32,
) {
    if img_w == 0 || img_h == 0 || rw == 0 || rh == 0 {
        return;
    }
    let unit = (img_w.max(img_h) as f32 / 400.0).round().max(2.0);
    let cell = blur_cell_size(rw as f32, rh as f32, unit).round().max(4.0) as u32;
    let x0 = rx.min(img_w);
    let y0 = ry.min(img_h);
    let x1 = rx.saturating_add(rw).min(img_w);
    let y1 = ry.saturating_add(rh).min(img_h);

    let mut by = y0;
    while by < y1 {
        let by_end = by.saturating_add(cell).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let bx_end = bx.saturating_add(cell).min(x1);
            let mut sr: u64 = 0;
            let mut sg: u64 = 0;
            let mut sb: u64 = 0;
            let mut sa: u64 = 0;
            let mut count: u64 = 0;
            for y in by..by_end {
                for x in bx..bx_end {
                    let idx = ((y as usize)
                        .saturating_mul(img_w as usize)
                        .saturating_add(x as usize))
                    .saturating_mul(4);
                    if idx + 3 < rgba.len() {
                        sr += rgba[idx] as u64;
                        sg += rgba[idx + 1] as u64;
                        sb += rgba[idx + 2] as u64;
                        sa += rgba[idx + 3] as u64;
                        count += 1;
                    }
                }
            }
            if let (Some(ar), Some(ag), Some(ab), Some(aa)) = (
                sr.checked_div(count),
                sg.checked_div(count),
                sb.checked_div(count),
                sa.checked_div(count),
            ) {
                let (ar, ag, ab, aa) = (ar as u8, ag as u8, ab as u8, aa as u8);
                for y in by..by_end {
                    for x in bx..bx_end {
                        let idx = ((y as usize)
                            .saturating_mul(img_w as usize)
                            .saturating_add(x as usize))
                        .saturating_mul(4);
                        if idx + 3 < rgba.len() {
                            rgba[idx] = ar;
                            rgba[idx + 1] = ag;
                            rgba[idx + 2] = ab;
                            rgba[idx + 3] = aa;
                        }
                    }
                }
            }
            bx = bx_end;
        }
        by = by_end;
    }
}

fn export_png_parts(canvas: &ImageCanvasState, src_pixels: &Pixels) -> Result<Vec<u8>, String> {
    let has_blur = canvas
        .annotations()
        .iter()
        .any(|a| matches!(a, CanvasAnnotation::Rect { fill: Some(c), .. } if *c == blur_tint()));
    if !has_blur {
        return canvas
            .export_png(src_pixels)
            .map_err(|_| "Exo couldn’t save the snip. Try again.".into());
    }
    let (src_w, src_h, mut rgba) = src_pixels.to_rgba8();
    let mut clean_canvas = ImageCanvasState::new(src_w, src_h);
    if let Some(crop) = canvas.crop() {
        clean_canvas.set_crop(Some(crop));
    }
    for ann in canvas.annotations() {
        match ann {
            CanvasAnnotation::Rect {
                x,
                y,
                w,
                h,
                fill: Some(c),
                ..
            } if *c == blur_tint() => {
                apply_cell_blur(
                    &mut rgba,
                    src_w,
                    src_h,
                    x.round().max(0.0) as u32,
                    y.round().max(0.0) as u32,
                    w.round().max(1.0) as u32,
                    h.round().max(1.0) as u32,
                );
            }
            other => clean_canvas.push_annotation(other.clone()),
        }
    }
    let blurred_pixels = Pixels::new();
    blurred_pixels.set(src_w, src_h, rgba);
    clean_canvas
        .export_png(&blurred_pixels)
        .map_err(|_| "Exo couldn’t save the snip. Try again.".into())
}

pub struct SnipEditorState {
    pub item_id: String,
    pub tab: SnipTab,
    pub markup: SnipMarkupTool,
    pub crop_shape: CropShape,
    pub pixels: Option<Pixels>,
    pub canvas: ImageCanvasState,
    pub loading: bool,
    pub busy: bool,
    pub reading_text: bool,
    pub vectorizing: bool,
    pub confirm_delete: bool,
    pub stage_size: Option<[f32; 2]>,
    pub said: Option<String>,
    pub error: Option<String>,
}

impl SnipEditorState {
    pub fn new(item_id: String, pixels: Option<Pixels>) -> Self {
        let (w, h) = pixels
            .as_ref()
            .map(|p| p.size())
            .filter(|(w, h)| *w > 0 && *h > 0)
            .unwrap_or((1280, 720));
        let mut canvas = ImageCanvasState::new(w, h);
        let unit = (w.max(h) as f32 / 400.0).round().max(2.0);
        canvas.set_tool(CanvasTool::Arrow);
        canvas.set_color(annotate_red());
        canvas.set_stroke_width(unit * 2.0);
        canvas.set_rect_fill(None);
        Self {
            item_id,
            tab: SnipTab::Markup,
            markup: SnipMarkupTool::Arrow,
            crop_shape: CropShape::Free,
            pixels,
            canvas,
            loading: false,
            busy: false,
            reading_text: false,
            vectorizing: false,
            confirm_delete: false,
            stage_size: None,
            said: None,
            error: None,
        }
    }

    pub fn is_dirty(&self) -> bool {
        !self.canvas.annotations().is_empty() || self.canvas.crop().is_some()
    }

    pub fn sync_tool(&mut self) {
        let [w, h] = self.canvas.natural_size();
        let unit = (w.max(h) as f32 / 400.0).round().max(2.0);
        match self.tab {
            SnipTab::Crop | SnipTab::Text => {
                self.canvas.set_tool(CanvasTool::Crop);
            }
            SnipTab::Blur => {
                self.canvas.set_tool(CanvasTool::Rect);
                self.canvas.set_color(blur_tint());
                self.canvas.set_stroke_width(1.0);
                self.canvas.set_rect_fill(Some(blur_tint()));
            }
            SnipTab::Markup => match self.markup {
                SnipMarkupTool::Arrow => {
                    self.canvas.set_tool(CanvasTool::Arrow);
                    self.canvas.set_color(annotate_red());
                    self.canvas.set_stroke_width(unit * 2.0);
                    self.canvas.set_rect_fill(None);
                }
                SnipMarkupTool::Box => {
                    self.canvas.set_tool(CanvasTool::Rect);
                    self.canvas.set_color(annotate_red());
                    self.canvas.set_stroke_width(unit * 2.0);
                    self.canvas.set_rect_fill(None);
                }
                SnipMarkupTool::Highlight => {
                    self.canvas.set_tool(CanvasTool::Rect);
                    self.canvas.set_color(TRANSPARENT);
                    self.canvas.set_stroke_width(0.0);
                    self.canvas.set_rect_fill(Some(highlight_yellow()));
                }
                SnipMarkupTool::Freehand => {
                    self.canvas.set_tool(CanvasTool::Freehand);
                    self.canvas.set_color(annotate_red());
                    self.canvas.set_stroke_width(unit * 2.0);
                    self.canvas.set_rect_fill(None);
                }
            },
        }
    }

    pub fn revert(&mut self) {
        self.canvas.clear_annotations();
        self.canvas.reset_crop();
        self.crop_shape = CropShape::Free;
        self.confirm_delete = false;
        self.said = None;
        self.error = None;
    }

    #[cfg(test)]
    pub fn export_png_bytes(&self) -> Result<Vec<u8>, String> {
        let Some(ref src_pixels) = self.pixels else {
            return Err("Exo couldn’t open the snip. Close and open it again.".into());
        };
        export_png_parts(&self.canvas, src_pixels)
    }
}

const SNIP_LOAD_ATTEMPTS: usize = 40;
const SNIP_LOAD_RETRY: Duration = Duration::from_millis(100);

pub enum SnipSource {
    Full(Pixels),
    Thumb(PathBuf),
}

fn read_snip_source(art: &ArtBase, url: &str) -> Option<SnipSource> {
    if let Some(path) = art.resolve_capture_file(url)
        && let Ok(bytes) = std::fs::read(&path)
        && let Ok(px) = Pixels::from_png(&bytes)
    {
        return Some(SnipSource::Full(px));
    }
    art.resolve_capture_thumb(url).map(SnipSource::Thumb)
}

fn copy_png_to_clipboard(png_bytes: Vec<u8>, tx: &mut Tx) -> bool {
    let Some(img) = ClipboardImage::from_png(png_bytes) else {
        return false;
    };
    tx.copy_rich(ClipboardContent::new("").with_image(img));
    true
}

impl AppState {
    pub fn open_snip_editor(&mut self, item_id: &str) {
        let pixels = (self.status == HostStatus::Standalone).then(|| {
            let (w, h) = (960u32, 540u32);
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let i = ((y * w + x) * 4) as usize;
                    let gx = (x * 255 / w) as u8;
                    let gy = (y * 255 / h) as u8;
                    rgba[i] = 18 + (gx / 5);
                    rgba[i + 1] = 24 + (gy / 4);
                    rgba[i + 2] = 44 + (gx / 3);
                    rgba[i + 3] = 255;
                }
            }
            let px = Pixels::new();
            px.set(w, h, rgba);
            px
        });
        let mut ed = SnipEditorState::new(item_id.to_string(), pixels);
        let needs_load = ed.pixels.is_none();
        if needs_load {
            ed.loading = true;
            ed.error = None;
        }
        self.media.snip_editor = Some(ed);
        if needs_load {
            self.spawn_snip_load(item_id);
        }
    }

    fn spawn_snip_load(&mut self, item_id: &str) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(url) = self
            .media
            .capture_items
            .iter()
            .find(|c| c.id == item_id)
            .map(|c| c.url.clone())
        else {
            self.fail_snip_load(item_id);
            return;
        };
        let art = self.art_base.clone();
        let item_id_owned = item_id.to_string();
        let spawned = std::thread::Builder::new()
            .name("exo-snip-load".into())
            .spawn(move || {
                let loaded = (0..SNIP_LOAD_ATTEMPTS).find_map(|attempt| {
                    if attempt > 0 {
                        std::thread::sleep(SNIP_LOAD_RETRY);
                    }
                    read_snip_source(&art, &url)
                });
                if let Some(source) = loaded {
                    handle.update_if(move |s, _| s.land_snip_source(&item_id_owned, source));
                } else {
                    handle.update_if(move |s, _| s.fail_snip_load(&item_id_owned));
                }
            });
        if spawned.is_err() {
            self.fail_snip_load(item_id);
        }
    }

    pub fn retry_snip_load(&mut self) {
        let Some(ref mut ed) = self.media.snip_editor else {
            return;
        };
        if ed.loading || ed.pixels.is_some() {
            return;
        }
        ed.loading = true;
        ed.error = None;
        let id = ed.item_id.clone();
        self.spawn_snip_load(&id);
    }

    pub fn fail_snip_load(&mut self, item_id: &str) -> bool {
        let Some(ref mut ed) = self.media.snip_editor else {
            return false;
        };
        if ed.item_id != item_id || ed.pixels.is_some() {
            return false;
        }
        ed.loading = false;
        ed.error = Some("Exo couldn’t open the snip.".into());
        true
    }

    pub fn land_snip_source(&mut self, item_id: &str, source: SnipSource) -> bool {
        let Some(ref old) = self.media.snip_editor else {
            return false;
        };
        if old.item_id != item_id || old.pixels.is_some() {
            return false;
        }
        let px = match source {
            SnipSource::Full(px) => px,
            SnipSource::Thumb(path) => {
                let Some(cache) = self.image_cache.as_ref() else {
                    return false;
                };
                cache
                    .file_capped(path, bucket_dim(320.0), 1.0)
                    .pixels()
                    .clone()
            }
        };
        let mut next = SnipEditorState::new(item_id.to_string(), Some(px));
        next.tab = old.tab;
        next.markup = old.markup;
        next.crop_shape = old.crop_shape;
        next.stage_size = old.stage_size;
        next.loading = false;
        next.error = None;
        next.sync_tool();
        self.media.snip_editor = Some(next);
        true
    }

    pub fn close_snip_editor(&mut self) {
        if self.media.snip_editor.as_ref().is_some_and(|ed| ed.busy) {
            return;
        }
        self.media.snip_editor = None;
    }

    pub fn snip_export_svg(&mut self) {
        let Some(ref mut ed) = self.media.snip_editor else {
            return;
        };
        if ed.busy || ed.vectorizing || ed.pixels.is_none() {
            return;
        }
        let item_id = ed.item_id.clone();
        let canvas_snap = ed.canvas.clone();
        let Some(pixels_snap) = ed.pixels.clone() else {
            return;
        };
        ed.vectorizing = true;
        ed.confirm_delete = false;
        ed.error = None;
        ed.said = Some("Finding shapes…".into());

        if self.status == HostStatus::Standalone {
            ed.vectorizing = false;
            ed.said = Some("Clean SVG preview ready.".into());
            return;
        }

        let capture_url = self
            .media
            .capture_items
            .iter()
            .find(|c| c.id == item_id)
            .map(|c| c.url.clone());
        let art = self.art_base.clone();

        #[cfg(windows)]
        if let Some(handle) = self.handle.clone() {
            std::thread::spawn(move || {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;

                let result: Result<(String, String), String> = (|| {
                    let png_bytes = export_png_parts(&canvas_snap, &pixels_snap)?;
                    let target_svg = capture_url
                        .as_deref()
                        .and_then(|url| art.resolve_capture_file(url))
                        .map(|p| p.with_extension("svg"))
                        .unwrap_or_else(|| {
                            std::env::temp_dir()
                                .join(format!("exo-snip-{}.svg", item_id.replace(':', "-")))
                        });

                    let tmp_in = std::env::temp_dir().join(format!(
                        "exo-ov-in-{}.png",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_nanos())
                            .unwrap_or(0)
                    ));
                    std::fs::write(&tmp_in, &png_bytes).map_err(|_| {
                        "Exo couldn’t prepare the snip for SVG export. Try again.".to_string()
                    })?;
                    if let Some(parent) = target_svg.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let in_str = tmp_in.to_string_lossy().to_string();
                    let out_str = target_svg.to_string_lossy().to_string();

                    let direct = std::process::Command::new("openvector")
                        .args(["vectorize", &in_str, "--output", &out_str])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output();
                    let ok = match direct {
                        Ok(out) if out.status.success() => true,
                        _ => std::process::Command::new("cmd")
                            .args([
                                "/C",
                                "npx",
                                "--yes",
                                "openvector",
                                "vectorize",
                                &in_str,
                                "--output",
                                &out_str,
                            ])
                            .creation_flags(CREATE_NO_WINDOW)
                            .output()
                            .map(|o| o.status.success())
                            .unwrap_or(false),
                    };
                    let _ = std::fs::remove_file(&tmp_in);
                    if !ok {
                        return Err("SVG export isn’t available on this PC.".into());
                    }
                    let svg = std::fs::read_to_string(&target_svg)
                        .map_err(|_| "Exo couldn’t read the SVG file. Try again.".to_string())?;
                    let kb = (svg.len() as f32) / 1024.0;
                    let name = target_svg
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("snip.svg");
                    Ok((svg, format!("Saved {name} ({kb:.1} KB) and copied SVG.")))
                })();

                handle.update(move |s, tx| {
                    if let Some(ref mut ed) = s.media.snip_editor {
                        ed.vectorizing = false;
                        match result {
                            Ok((svg, msg)) => {
                                tx.copy(svg);
                                ed.error = None;
                                ed.said = Some(msg);
                            }
                            Err(err) => {
                                ed.said = None;
                                ed.error = Some(err);
                            }
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (canvas_snap, pixels_snap, capture_url, art, item_id);
    }

    pub fn snip_save(&mut self, tx: Option<&mut Tx>) {
        let Some(ref mut ed) = self.media.snip_editor else {
            return;
        };
        if ed.busy || ed.pixels.is_none() {
            return;
        }
        let item_id = ed.item_id.clone();
        let canvas_snap = ed.canvas.clone();
        let Some(pixels_snap) = ed.pixels.clone() else {
            return;
        };
        ed.busy = true;
        ed.confirm_delete = false;
        ed.error = None;
        if self.status == HostStatus::Standalone {
            let png_bytes = match export_png_parts(&canvas_snap, &pixels_snap) {
                Ok(b) => b,
                Err(msg) => {
                    ed.busy = false;
                    ed.error = Some(msg);
                    return;
                }
            };
            let copied = tx.is_some_and(|t| copy_png_to_clipboard(png_bytes, t));
            ed.busy = false;
            self.media.snip_editor = None;
            self.media.viewer_note = Some((
                if copied {
                    "Saved and copied."
                } else {
                    "Saved."
                }
                .into(),
                false,
            ));
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let spawned = std::thread::Builder::new()
                .name("exo-snip-save".into())
                .spawn(move || {
                    let png_bytes = match export_png_parts(&canvas_snap, &pixels_snap) {
                        Ok(b) => b,
                        Err(msg) => {
                            handle.update(move |s, _| {
                                if let Some(ref mut ed) = s.media.snip_editor {
                                    ed.busy = false;
                                    ed.error = Some(msg);
                                }
                            });
                            return;
                        }
                    };
                    let b64 = exo_rpc::base64::encode(&png_bytes);
                    rpc.call::<_, CaptureSaveImageReply>(
                        METHOD_CAPTURE_SAVE_IMAGE,
                        &json!({ "id": item_id, "png": b64 }),
                        move |res| {
                            handle.update(move |s, tx| match res {
                                Ok(reply) if reply.ok => {
                                    if let Some(saved) = reply.item
                                        && let Some(slot) = s
                                            .media
                                            .capture_items
                                            .iter_mut()
                                            .find(|c| c.id == saved.id)
                                    {
                                        *slot = saved;
                                    }
                                    let copied = copy_png_to_clipboard(png_bytes, tx);
                                    s.media.snip_editor = None;
                                    s.media.viewer_note = Some((
                                        if copied {
                                            "Saved and copied."
                                        } else {
                                            "Saved."
                                        }
                                        .into(),
                                        false,
                                    ));
                                }
                                Ok(reply) => {
                                    if let Some(ref mut ed) = s.media.snip_editor {
                                        ed.busy = false;
                                        ed.error = Some(reply.message.unwrap_or_else(|| {
                                            "Exo couldn’t save the snip. Try again.".into()
                                        }));
                                    }
                                }
                                Err(_) => {
                                    if let Some(ref mut ed) = s.media.snip_editor {
                                        ed.busy = false;
                                        ed.error =
                                            Some("Exo couldn’t save the snip. Try again.".into());
                                    }
                                }
                            });
                        },
                    );
                });
            if spawned.is_err()
                && let Some(ref mut ed) = self.media.snip_editor
            {
                ed.busy = false;
                ed.error = Some("Exo couldn’t save the snip. Try again.".into());
            }
        }
        #[cfg(not(windows))]
        let _ = (item_id, canvas_snap, pixels_snap, tx);
    }

    pub fn snip_copy(&mut self, tx: &mut Tx) {
        let Some(ref mut ed) = self.media.snip_editor else {
            return;
        };
        if ed.busy || ed.pixels.is_none() {
            return;
        }
        ed.confirm_delete = false;
        ed.error = None;
        let canvas_snap = ed.canvas.clone();
        let Some(pixels_snap) = ed.pixels.clone() else {
            return;
        };
        #[cfg(windows)]
        if let Some(handle) = self.handle.clone() {
            let item_id = ed.item_id.clone();
            let canvas_bg = canvas_snap.clone();
            let pixels_bg = pixels_snap.clone();
            let spawned = std::thread::Builder::new()
                .name("exo-snip-copy".into())
                .spawn(move || {
                    let encoded = export_png_parts(&canvas_bg, &pixels_bg);
                    handle.update(move |s, tx| {
                        let Some(ref mut ed) = s.media.snip_editor else {
                            return;
                        };
                        if ed.item_id != item_id {
                            return;
                        }
                        match encoded {
                            Ok(png) => {
                                if copy_png_to_clipboard(png, tx) {
                                    ed.error = None;
                                    ed.said = Some("Copied.".into());
                                } else {
                                    ed.said = None;
                                    ed.error =
                                        Some("Exo couldn’t copy the snip. Try again.".into());
                                }
                            }
                            Err(_) => {
                                ed.said = None;
                                ed.error = Some("Exo couldn’t copy the snip. Try again.".into());
                            }
                        }
                    });
                });
            if spawned.is_ok() {
                return;
            }
        }
        match export_png_parts(&canvas_snap, &pixels_snap) {
            Ok(png) => {
                let copied = copy_png_to_clipboard(png, tx);
                if let Some(ref mut ed) = self.media.snip_editor {
                    if copied {
                        ed.error = None;
                        ed.said = Some("Copied.".into());
                    } else {
                        ed.said = None;
                        ed.error = Some("Exo couldn’t copy the snip. Try again.".into());
                    }
                }
            }
            Err(_) => {
                if let Some(ref mut ed) = self.media.snip_editor {
                    ed.said = None;
                    ed.error = Some("Exo couldn’t copy the snip. Try again.".into());
                }
            }
        }
    }

    pub fn snip_delete(&mut self) {
        let Some(ref mut ed) = self.media.snip_editor else {
            return;
        };
        if ed.busy {
            return;
        }
        if !ed.confirm_delete {
            ed.confirm_delete = true;
            ed.said = None;
            return;
        }
        let id = ed.item_id.clone();
        self.media.snip_editor = None;
        self.capture_viewer_action(&id, "delete");
    }

    pub fn snip_copy_text(&mut self, use_crop: bool) {
        let Some(ref mut ed) = self.media.snip_editor else {
            return;
        };
        if ed.reading_text || ed.pixels.is_none() {
            return;
        }
        let item_id = ed.item_id.clone();
        let area = if use_crop {
            ed.canvas.crop().map(|c| {
                let [w, h] = ed.canvas.natural_size();
                let (x, y, cw, ch) = c.to_pixels(w, h);
                json!({ "x": x, "y": y, "width": cw, "height": ch })
            })
        } else {
            None
        };
        ed.reading_text = true;
        ed.confirm_delete = false;
        ed.error = None;
        ed.said = None;
        if self.status == HostStatus::Standalone {
            ed.reading_text = false;
            ed.said = Some("Sample text".into());
            return;
        }
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            let payload = match area {
                Some(a) => {
                    let mut m = a.as_object().cloned().unwrap_or_default();
                    m.insert("id".into(), json!(item_id));
                    serde_json::Value::Object(m)
                }
                None => json!({ "id": item_id }),
            };
            rpc.call::<_, CaptureTextReply>(METHOD_CAPTURE_TEXT, &payload, move |res| {
                handle.update(move |s, tx| {
                    if let Some(ref mut ed) = s.media.snip_editor {
                        ed.reading_text = false;
                        match res {
                            Ok(reply) if reply.ok => {
                                if let Some(txt) = reply.text.filter(|t| !t.is_empty()) {
                                    tx.copy(txt.clone());
                                    let preview = if txt.chars().count() > 80 {
                                        let short: String = txt.chars().take(80).collect();
                                        format!("{short}…")
                                    } else {
                                        txt
                                    };
                                    ed.said = Some(format!("Copied: {preview}"));
                                } else {
                                    ed.error = Some(
                                        reply.message.unwrap_or_else(|| "No text found.".into()),
                                    );
                                }
                            }
                            Ok(reply) => {
                                ed.error =
                                    Some(reply.message.unwrap_or_else(|| "No text found.".into()));
                            }
                            Err(_) => {
                                ed.error = Some("Exo couldn’t read the text. Try again.".into());
                            }
                        }
                    }
                });
            });
        }
        #[cfg(not(windows))]
        let _ = (item_id, area);
    }

    pub fn capture_viewer_copy_text(&mut self, item_id: &str) {
        self.media.viewer_note = None;
        if self.status == HostStatus::Standalone {
            self.media.viewer_note = Some(("Sample text".into(), false));
            return;
        }
        let id = item_id.to_string();
        #[cfg(windows)]
        if let (Some(rpc), Some(handle)) = (self.rpc.clone(), self.handle.clone()) {
            rpc.call::<_, CaptureTextReply>(
                METHOD_CAPTURE_TEXT,
                &json!({ "id": id }),
                move |res| {
                    handle.update(move |s, tx| match res {
                        Ok(reply) if reply.ok => {
                            if let Some(txt) = reply.text.filter(|t| !t.is_empty()) {
                                tx.copy(txt);
                                s.media.viewer_note = Some(("Copied the text.".into(), false));
                            } else {
                                s.media.viewer_note = Some((
                                    reply.message.unwrap_or_else(|| "No text found.".into()),
                                    true,
                                ));
                            }
                        }
                        Ok(reply) => {
                            s.media.viewer_note = Some((
                                reply.message.unwrap_or_else(|| "No text found.".into()),
                                true,
                            ));
                        }
                        Err(_) => {
                            s.media.viewer_note =
                                Some(("Exo couldn’t read the text. Try again.".into(), true));
                        }
                    });
                },
            );
        }
        #[cfg(not(windows))]
        let _ = id;
    }

    pub fn handle_snip_editor_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.media.snip_editor.is_none() {
            return false;
        }
        if ev.key == Key::Escape {
            if let Some(ref mut ed) = self.media.snip_editor {
                if ed.busy {
                    return true;
                }
                if ed.confirm_delete {
                    ed.confirm_delete = false;
                    return true;
                }
                if ed.tab == SnipTab::Crop && ed.canvas.crop().is_some() {
                    ed.canvas.reset_crop();
                    ed.crop_shape = CropShape::Free;
                    return true;
                }
            }
            self.close_snip_editor();
            return true;
        }
        if ev.is_command('s') || ev.key == Key::Enter {
            self.snip_save(Some(tx));
            return true;
        }
        if ev.is_command('z') {
            if let Some(ref mut ed) = self.media.snip_editor
                && !ed.busy
            {
                if ev.mods.shift {
                    ed.canvas.redo();
                } else {
                    ed.canvas.undo();
                }
            }
            return true;
        }
        if ev.is_command('y') {
            if let Some(ref mut ed) = self.media.snip_editor
                && !ed.busy
            {
                ed.canvas.redo();
            }
            return true;
        }
        false
    }
}

fn fallback_canvas_size(s: &AppState, inspector_w: f32) -> [f32; 2] {
    let win_w = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let win_h = if s.chrome.window_height > 0.0 {
        s.chrome.window_height
    } else {
        800.0
    };
    let sheet_w = 1280.0_f32.min((win_w - 2.0 * PAGE_GUTTER).max(360.0));
    let sheet_h = 900.0_f32.min((win_h - TITLEBAR_HEIGHT - 2.0 * PAGE_GUTTER).max(280.0));
    let w = (sheet_w - inspector_w - 24.0).max(240.0);
    let h = (sheet_h - 56.0 - 28.0).max(200.0);
    [w, h]
}

pub fn view(s: &AppState, _item: &CaptureItem) -> El {
    let Some(ref ed) = s.media.snip_editor else {
        return el();
    };
    let dirty = ed.is_dirty();
    let can_undo = ed.canvas.can_undo();
    let can_redo = ed.canvas.can_redo();
    let can_save = ed.pixels.is_some() && !ed.busy;
    let inspector_w = scaled(304.0).min(340.0);

    let top_bar = row()
        .w_full()
        .px(20.0)
        .py(12.0)
        .gap(ROW_CONTROL_GAP)
        .center_y()
        .flex_wrap()
        .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
        .child(
            Btn::secondary("snip-revert", "Revert")
                .disabled(!dirty || ed.busy)
                .on_press(|s: &mut AppState| {
                    if let Some(ref mut e) = s.media.snip_editor {
                        e.revert();
                    }
                }),
        )
        .child(
            Btn::secondary("snip-undo", "Undo")
                .disabled(!can_undo || ed.busy)
                .on_press(|s: &mut AppState| {
                    if let Some(ref mut e) = s.media.snip_editor {
                        e.canvas.undo();
                    }
                }),
        )
        .child(
            Btn::secondary("snip-redo", "Redo")
                .disabled(!can_redo || ed.busy)
                .on_press(|s: &mut AppState| {
                    if let Some(ref mut e) = s.media.snip_editor {
                        e.canvas.redo();
                    }
                }),
        )
        .child(el().grow(1.0))
        .child(
            Btn::secondary("snip-cancel", "Close editor")
                .disabled(ed.busy)
                .on_press(|s: &mut AppState| s.close_snip_editor()),
        )
        .child(
            Btn::danger(
                "snip-delete",
                if ed.confirm_delete {
                    "Delete snip?"
                } else {
                    "Delete snip"
                },
            )
            .disabled(ed.busy)
            .on_press(|s: &mut AppState| s.snip_delete()),
        )
        .child(
            Btn::secondary("snip-copy", "Copy snip")
                .disabled(!can_save)
                .on_press_tx(|s: &mut AppState, tx| s.snip_copy(tx)),
        )
        .child(
            Btn::secondary(
                "snip-export-svg",
                if ed.vectorizing {
                    "Finding shapes…"
                } else {
                    "Trace SVG"
                },
            )
            .disabled(ed.pixels.is_none() || ed.busy)
            .busy(ed.vectorizing)
            .on_press(|s: &mut AppState| s.snip_export_svg()),
        )
        .child(
            Btn::primary("snip-save", if ed.busy { "Saving…" } else { "Save snip" })
                .disabled(ed.pixels.is_none())
                .busy(ed.busy)
                .on_press_tx(|s: &mut AppState, tx| s.snip_save(Some(tx))),
        );

    let [canvas_w, canvas_h] = ed
        .stage_size
        .unwrap_or_else(|| fallback_canvas_size(s, inspector_w));

    let media_stage = if let Some(ref px) = ed.pixels {
        el().key("snip-canvas-stage")
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .fill(BG)
            .px(12.0)
            .py(12.0)
            .center()
            .on_layout(|s: &mut AppState, rect| {
                let w = (rect[2] - 24.0).max(160.0);
                let h = (rect[3] - 24.0).max(120.0);
                if let Some(ref mut ed) = s.media.snip_editor {
                    let changed = ed
                        .stage_size
                        .is_none_or(|cur| (cur[0] - w).abs() > 1.0 || (cur[1] - h).abs() > 1.0);
                    if changed {
                        ed.stage_size = Some([w, h]);
                    }
                }
            })
            .child(
                ImageCanvas::new(&ed.canvas, px)
                    .key("snip-image-canvas")
                    .size(canvas_w, canvas_h)
                    .crop_scrim(crop_scrim())
                    .crop_border(FG)
                    .handle_color(FG)
                    .on_state(|s: &mut AppState| match s.media.snip_editor.as_mut() {
                        Some(ed) => &mut ed.canvas,
                        None => &mut s.ui_discard_canvas,
                    })
                    .build(),
            )
    } else if ed.loading {
        col()
            .key("snip-loading-stage")
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .fill(BG)
            .center()
            .gap(12.0)
            .child(spinner("snip-loading-spinner", 22.0, FG))
            .child(text("Loading snip…").font(type_body()).color(fg_muted()))
    } else {
        col()
            .key("snip-error-stage")
            .grow(1.0)
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .fill(BG)
            .padding(24.0)
            .center()
            .gap(12.0)
            .child(
                text(
                    ed.error
                        .clone()
                        .unwrap_or_else(|| "Exo couldn’t open the snip.".into()),
                )
                .font(type_body())
                .color(bad())
                .wrap(),
            )
            .child(
                Btn::secondary("snip-retry-load", "Try again")
                    .on_press(|s: &mut AppState| s.retry_snip_load()),
            )
    };

    let tabs_row = chip_row(
        [
            (SnipTab::Crop, "snip-tab-crop", "Crop"),
            (SnipTab::Markup, "snip-tab-markup", "Mark up"),
            (SnipTab::Blur, "snip-tab-blur", "Blur"),
            (SnipTab::Text, "snip-tab-text", "Copy text"),
        ]
        .into_iter()
        .map(|(tab, key, label)| {
            let active = ed.tab == tab;
            let ic_color = if active { PRIMARY_FG } else { FG };
            let ic = match tab {
                SnipTab::Crop => icon_scissors(14.0, ic_color),
                SnipTab::Markup => icon_sparkles(14.0, ic_color),
                SnipTab::Blur => icon_sliders(14.0, ic_color),
                SnipTab::Text => icon_notes(14.0, ic_color),
            };
            Chip::new(key, label, active)
                .icon(ic)
                .on_press(move |s: &mut AppState| {
                    if let Some(ref mut e) = s.media.snip_editor {
                        e.tab = tab;
                        e.confirm_delete = false;
                        e.said = None;
                        e.sync_tool();
                    }
                })
        }),
    )
    .w_full();

    let mut panel = col().w_full().gap(12.0);
    match ed.tab {
        SnipTab::Crop => {
            let shapes = chip_row(
                [
                    CropShape::Free,
                    CropShape::Wide,
                    CropShape::Tall,
                    CropShape::Square,
                ]
                .into_iter()
                .map(|shape| {
                    Chip::new(
                        format!("snip-crop-{}", shape.label()),
                        shape.label(),
                        ed.crop_shape == shape,
                    )
                    .on_press(move |s: &mut AppState| {
                        if let Some(ref mut e) = s.media.snip_editor {
                            e.crop_shape = shape;
                            e.confirm_delete = false;
                            e.canvas.set_tool(CanvasTool::Crop);
                            if let Some(r) = shape.ratio() {
                                let [w, h] = e.canvas.natural_size();
                                e.canvas.set_crop(Some(centered_crop(r, w, h)));
                            }
                        }
                    })
                }),
            )
            .w_full();
            let hint = if ed.crop_shape.ratio().is_some() {
                "Drag to place it, or keep the middle."
            } else {
                "Drag over what to keep."
            };
            panel = panel.child(shapes).child(
                text(hint)
                    .font(type_small())
                    .color(fg_muted())
                    .w_full()
                    .wrap(),
            );
            if ed.canvas.crop().is_some() {
                panel = panel.child(
                    row().child(
                        Btn::secondary("snip-crop-reset", "Whole picture")
                            .compact()
                            .on_press(|s: &mut AppState| {
                                if let Some(ref mut e) = s.media.snip_editor {
                                    e.canvas.reset_crop();
                                    e.crop_shape = CropShape::Free;
                                }
                            }),
                    ),
                );
            }
        }
        SnipTab::Markup => {
            let mk_tile = |tool: SnipMarkupTool, key: &'static str, label: &'static str| {
                let on = ed.markup == tool;
                col()
                    .key(key)
                    .role("button")
                    .label(label)
                    .checked(on)
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(scaled(56.0))
                    .center()
                    .radius(RADIUS_SMALL)
                    .fill(if on { selected_fill() } else { TRANSPARENT })
                    .border(1.0, if on { glass_rim_top() } else { card_border() })
                    .hover(if on { subtle_fill() } else { hover_fill() })
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .motion(SPRING_QUICK)
                    .on_press(move |s: &mut AppState| {
                        if let Some(ref mut e) = s.media.snip_editor {
                            e.markup = tool;
                            e.confirm_delete = false;
                            e.sync_tool();
                        }
                    })
                    .child(text(label).font(type_small()).color(FG))
            };
            let tools = col()
                .w_full()
                .gap(8.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(mk_tile(SnipMarkupTool::Arrow, "snip-mk-arrow", "Arrow"))
                        .child(mk_tile(SnipMarkupTool::Box, "snip-mk-box", "Box")),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(mk_tile(
                            SnipMarkupTool::Highlight,
                            "snip-mk-hl",
                            "Highlight",
                        ))
                        .child(mk_tile(SnipMarkupTool::Freehand, "snip-mk-draw", "Draw")),
                );
            let hint = match ed.markup {
                SnipMarkupTool::Arrow => "Drag from where it starts to what it points at.",
                _ => "Drag over it.",
            };
            panel = panel.child(tools).child(
                text(hint)
                    .font(type_small())
                    .color(fg_muted())
                    .w_full()
                    .wrap(),
            );
        }
        SnipTab::Blur => {
            panel = panel.child(
                text("Drag over names, chat or anything else to hide. What’s under it can’t be read back.")
                    .font(type_small())
                    .color(fg_muted())
                    .w_full()
                    .wrap(),
            );
        }
        SnipTab::Text => {
            panel = panel
                .child(
                    text("Drag over words to copy them. Windows reads them on this PC.")
                        .font(type_small())
                        .color(fg_muted())
                        .w_full()
                        .wrap(),
                )
                .child(
                    row()
                        .gap(ROW_CONTROL_GAP)
                        .flex_wrap()
                        .child(
                            Btn::secondary("snip-ocr-all", "Copy all text")
                                .disabled(ed.pixels.is_none())
                                .busy(ed.reading_text)
                                .on_press(|s: &mut AppState| s.snip_copy_text(false)),
                        )
                        .children(ed.canvas.crop().map(|_| {
                            Btn::secondary("snip-ocr-area", "Copy selected area")
                                .disabled(ed.pixels.is_none())
                                .busy(ed.reading_text)
                                .on_press(|s: &mut AppState| s.snip_copy_text(true))
                        })),
                );
        }
    }

    if let Some(ref said) = ed.said {
        panel = panel.child(
            text(said.clone())
                .font(type_small())
                .color(good())
                .w_full()
                .wrap(),
        );
    }
    if ed.pixels.is_some()
        && let Some(ref err) = ed.error
    {
        panel = panel.child(
            text(err.clone())
                .font(type_small())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let inspector = col()
        .key("snip-inspector")
        .w(inspector_w)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(16.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], hairline())
        .child(tabs_row)
        .child(
            col()
                .key("snip-inspector-scroll")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(panel),
        );

    col()
        .key("snip-editor-root")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(top_bar)
        .child(
            row()
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .child(media_stage)
                .child(inspector),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_crop_preserves_aspect_ratio() {
        let wide = centered_crop(16.0 / 9.0, 1000, 1000);
        assert!((wide.w / wide.h - 16.0 / 9.0).abs() < 0.02);
        let tall = centered_crop(9.0 / 16.0, 1920, 1080);
        assert!((tall.w / tall.h - 9.0 / 16.0).abs() < 0.02);
        let sq = centered_crop(1.0, 1920, 1080);
        assert!((sq.w - 1080.0).abs() < 1.0 && (sq.h - 1080.0).abs() < 1.0);
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let safe = centered_crop(bad, 1920, 1080);
            assert!(
                safe.x.is_finite()
                    && safe.y.is_finite()
                    && safe.w.is_finite()
                    && safe.h.is_finite()
                    && safe.w >= 8.0
                    && safe.h >= 8.0
            );
        }
    }

    #[test]
    fn cell_blur_averages_region_and_leaves_outside_intact() {
        let w = 16u32;
        let h = 16u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                rgba[idx] = if (x + y) % 2 == 0 { 200 } else { 40 };
                rgba[idx + 1] = 100;
                rgba[idx + 2] = 50;
                rgba[idx + 3] = 255;
            }
        }
        apply_cell_blur(&mut rgba, w, h, 0, 0, 8, 8);
        assert_eq!(rgba[0], 120);
        let outside = ((10 * w + 10) * 4) as usize;
        assert_eq!(rgba[outside], 200);
    }

    #[test]
    fn snip_editor_export_png_and_undo_redo() {
        let px = Pixels::new();
        px.set(32, 24, vec![128u8; 32 * 24 * 4]);
        let mut ed = SnipEditorState::new("s1".into(), Some(px));
        assert!(!ed.is_dirty());
        ed.canvas.push_annotation(CanvasAnnotation::Arrow {
            from: [2.0, 2.0],
            to: [20.0, 18.0],
            color: annotate_red(),
            width: 3.0,
        });
        assert!(ed.is_dirty());
        assert!(ed.canvas.can_undo());
        let png = ed.export_png_bytes().expect("png export");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(ed.canvas.undo());
        assert!(!ed.is_dirty());
        assert!(ed.canvas.redo());
        assert!(ed.is_dirty());
    }

    #[test]
    fn snip_pixels_land_once_on_the_matching_editor() {
        let mut s = AppState::for_host_pipe();
        s.open_snip_editor("s1");
        let ed = s.media.snip_editor.as_mut().expect("snip editor opened");
        assert!(ed.pixels.is_none());
        assert!(ed.loading);
        assert!(ed.error.is_none());
        ed.tab = SnipTab::Blur;

        let px = || {
            let px = Pixels::new();
            px.set(40, 30, vec![90u8; 40 * 30 * 4]);
            px
        };
        assert!(!s.land_snip_source("other", SnipSource::Full(px())));
        assert!(s.media.snip_editor.as_ref().unwrap().pixels.is_none());

        assert!(s.land_snip_source("s1", SnipSource::Full(px())));
        let ed = s.media.snip_editor.as_ref().unwrap();
        assert_eq!(ed.pixels.as_ref().map(|p| p.size()), Some((40, 30)));
        assert_eq!(ed.tab, SnipTab::Blur);
        assert!(!ed.loading);
        assert!(ed.error.is_none());

        assert!(!s.land_snip_source("s1", SnipSource::Full(px())));
    }

    #[test]
    fn snip_load_failure_shows_error_and_retry_reenters_loading() {
        let mut s = AppState::for_host_pipe();
        s.open_snip_editor("s1");
        assert!(s.media.snip_editor.as_ref().unwrap().loading);
        assert!(s.fail_snip_load("s1"));
        let ed = s.media.snip_editor.as_ref().unwrap();
        assert!(!ed.loading);
        assert!(ed.error.is_some());
        s.retry_snip_load();
        let ed = s.media.snip_editor.as_ref().unwrap();
        assert!(ed.loading);
        assert!(ed.error.is_none());
    }

    #[test]
    fn snip_copy_never_saves_delete_confirms_and_close_waits_while_busy() {
        let mut s = AppState::with_demo_games();
        s.open_snip_editor("demo-snip-1");
        let ed = s.media.snip_editor.as_mut().expect("snip editor opened");
        ed.canvas.push_annotation(CanvasAnnotation::Arrow {
            from: [4.0, 4.0],
            to: [40.0, 40.0],
            color: annotate_red(),
            width: 3.0,
        });
        assert!(ed.is_dirty());

        let mut rt = rune::Runtime::new(
            s,
            |s, _| {
                let item = CaptureItem {
                    id: "demo-snip-1".into(),
                    kind: "image".into(),
                    game: "Test".into(),
                    game_id: None,
                    name: "Snip".into(),
                    created: "2026-11-23T12:00:00Z".into(),
                    size: 1024,
                    duration_ms: None,
                    favourite: false,
                    url: String::new(),
                    thumb: None,
                    derived: false,
                };
                view(s, &item)
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.update(|s, tx| s.snip_copy(tx));
        assert!(
            rt.state.media.snip_editor.is_some(),
            "copy must not save or close editor"
        );
        assert_eq!(
            rt.state
                .media
                .snip_editor
                .as_ref()
                .and_then(|e| e.said.as_deref()),
            Some("Copied.")
        );

        rt.state.snip_delete();
        assert!(
            rt.state
                .media
                .snip_editor
                .as_ref()
                .is_some_and(|e| e.confirm_delete),
            "first delete click should ask for confirmation"
        );
        rt.state.snip_delete();
        assert!(
            rt.state.media.snip_editor.is_none(),
            "second delete click should delete"
        );

        rt.state.open_snip_editor("demo-snip-1");
        rt.state.media.snip_editor.as_mut().unwrap().busy = true;
        rt.state.close_snip_editor();
        assert!(
            rt.state.media.snip_editor.is_some(),
            "close while saving must not close mid-save"
        );
    }

    #[test]
    fn snip_can_save_immediately_without_edits_and_export_svg() {
        let mut s = AppState::with_demo_games();
        s.open_snip_editor("demo-snip-1");
        let ed = s.media.snip_editor.as_ref().expect("snip editor opened");
        assert!(ed.pixels.is_some());
        assert!(!ed.is_dirty());

        s.snip_export_svg();
        assert!(
            s.media
                .snip_editor
                .as_ref()
                .and_then(|e| e.said.as_deref())
                .is_some_and(|m| m.contains("SVG"))
        );

        s.snip_save(None);
        assert!(
            s.media.snip_editor.is_none(),
            "snip_save should succeed and close editor on fresh snip"
        );
        assert_eq!(s.media.viewer_note, Some(("Saved.".into(), false)));
    }
}
