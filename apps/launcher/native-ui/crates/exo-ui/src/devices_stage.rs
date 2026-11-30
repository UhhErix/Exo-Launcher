use crate::image_cache::{CacheRoom, bucket_dim};
use crate::state::AppState;
use exo_kit::{
    BG, COLUMN_GAP, CONTROL_GAP, DETAIL_ASIDE_MIN_W, DETAIL_ASIDE_SHARE, DETAIL_BOTTOM,
    DETAIL_METRICS_FULL_W, DETAIL_METRICS_GAP, DETAIL_METRICS_PAD, DETAIL_SECTION_GAP,
    DETAIL_SECTIONS_TOP, DETAIL_SHOT_FLOOR_H, DETAIL_SHOT_MAX_H, DETAIL_SHOT_MIN_H,
    DETAIL_SHOT_PAD_BOTTOM, DETAIL_SHOT_PAD_TOP, DETAIL_SHOT_SHARE, DETAIL_SLIDER_MAX_W,
    DETAIL_SLIDER_MIN_W, DETAIL_SLIDER_SHARE, DETAIL_TITLE_LINES, DETAIL_TOP, DEVICE_LEADING,
    ExoScrollBar, FG, LABEL_VALUE_GAP, LIST_ROW_PAD_X, ListRow, Metric, NAV_PILL_H, NOTE_PAD_Y,
    PAGE_X, PENDING_BAR_H, PRODUCT_MARKER, STATUS_DOT, STATUS_DOT_GAP, STATUS_ROW_H, Segmented,
    Switch, TOP_BAR_H, Tone, back_pill, divider_strong, fg_secondary, fg_tertiary, metric_row,
    metric_row_fit, page_scroll_fade, product_marker, scaled, section_aside, section_head,
    status_dot, type_control, type_detail, type_label, type_metric, type_page_title,
};
use exo_rpc::PeripheralPort;
use rune::{El, Image, ScrollSpec, SurfaceFit, TextStyle, col, el, row, text};
use std::cell::RefCell;
use std::collections::HashMap;

const PRODUCT_DECODE_DIM: f32 = 720.0;
const PRODUCT_SOLID_ALPHA: u8 = 96;
const PRODUCT_SIZES_MAX: usize = 64;

thread_local! {
    static PRODUCT_SIZES: RefCell<HashMap<String, (u32, u32)>> = RefCell::new(HashMap::new());
}

pub(crate) struct Product {
    pub image: Image,
    pub size: (u32, u32),
}

impl Product {
    pub fn aspect(&self) -> f32 {
        self.size.0 as f32 / self.size.1.max(1) as f32
    }
}

pub(crate) fn trim_product(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = rgba.dimensions();
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0u32, 0u32);
    for (x, y, px) in rgba.enumerate_pixels() {
        if px[3] >= PRODUCT_SOLID_ALPHA {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
    }
    if right <= left || bottom <= top {
        return None;
    }
    let cut = image::imageops::crop_imm(&rgba, left, top, right - left, bottom - top).to_image();
    Some((right - left, bottom - top, cut.into_raw()))
}

fn remember_size(key: &str, size: (u32, u32)) {
    PRODUCT_SIZES.with(|cell| {
        let mut map = cell.borrow_mut();
        if map.len() >= PRODUCT_SIZES_MAX && !map.contains_key(key) {
            map.clear();
        }
        map.insert(key.to_owned(), size);
    });
}

fn known_size(key: &str) -> Option<(u32, u32)> {
    PRODUCT_SIZES.with(|cell| cell.borrow().get(key).copied())
}

impl AppState {
    pub(crate) fn product_picture(&self, url: &str, scale: f32) -> Option<Product> {
        let cache = self.image_cache.as_ref()?;
        self.sync_budget_for_scale(scale);
        let key = format!("dev-trim:{url}");
        let cached = self.images.borrow_mut().get(&key, Some(cache));
        match cached {
            Some(Some(image)) => {
                if let Some(size) = known_size(&key) {
                    return Some(Product { image, size });
                }
            }
            Some(None) => return None,
            None => {}
        }
        let path = self.art_base.device_image_path(url)?;
        let dim = bucket_dim(PRODUCT_DECODE_DIM);
        if let Some(handle) = self.handle.clone() {
            self.images
                .borrow_mut()
                .insert(key.clone(), None, CacheRoom::Pc, dim, scale);
            let spawned = std::thread::Builder::new()
                .name("exo-product-trim".into())
                .spawn(move || {
                    let Some((w, h, rgba)) = std::fs::read(path)
                        .ok()
                        .and_then(|bytes| trim_product(&bytes))
                    else {
                        return;
                    };
                    handle.update_if(move |s, _| {
                        let Some(cache) = s.image_cache.as_ref() else {
                            return false;
                        };
                        let image = cache.rgba(w, h, rgba);
                        remember_size(&key, (w, h));
                        s.images
                            .borrow_mut()
                            .insert(key, Some(image), CacheRoom::Pc, dim, scale);
                        true
                    });
                });
            if let Err(err) = spawned {
                eprintln!("exo-ui: device picture worker failed: {err}");
            }
            return None;
        }
        let trimmed = std::fs::read(path)
            .ok()
            .and_then(|bytes| trim_product(&bytes));
        let image = trimmed.map(|(w, h, rgba)| {
            remember_size(&key, (w, h));
            (cache.rgba(w, h, rgba), (w, h))
        });
        self.images.borrow_mut().insert(
            key,
            image.as_ref().map(|(image, _)| image.clone()),
            CacheRoom::Pc,
            dim,
            scale,
        );
        image.map(|(image, size)| Product { image, size })
    }
}

pub(crate) fn fit_inside(aspect: f32, max_w: f32, max_h: f32) -> (f32, f32) {
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        1.0
    };
    if max_w / max_h.max(1.0) > aspect {
        (max_h * aspect, max_h)
    } else {
        (max_w, max_w / aspect)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Marker {
    pub number: usize,
    pub x: f32,
    pub y: f32,
    pub held: bool,
}

pub(crate) fn product_element(
    key: String,
    product: Option<Product>,
    fallback: El,
    max_w: f32,
    max_h: f32,
    markers: &[Marker],
) -> El {
    let Some(product) = product else {
        return el().key(key).center().child(fallback);
    };
    let (w, h) = fit_inside(product.aspect(), max_w, max_h);
    el().key(key)
        .size(w, h)
        .child(
            el().size(w, h)
                .a11y_hidden()
                .pixels_fit(product.image.pixels(), SurfaceFit::Fit),
        )
        .children(markers.iter().map(|m| {
            product_marker(m.number, m.held)
                .key(format!("dev-marker-{}", m.number))
                .absolute(
                    m.x * w - PRODUCT_MARKER * 0.5,
                    m.y * h - PRODUCT_MARKER * 0.5,
                )
        }))
}

pub(crate) fn viewport(s: &AppState) -> (f32, f32) {
    let w = s.chrome.top_bar_width;
    let h = s.chrome.window_height;
    (
        if w > 0.0 { w } else { 1280.0 },
        if h > 0.0 { h } else { 800.0 },
    )
}

pub(crate) fn aside_width(window_w: f32) -> f32 {
    ((window_w - 2.0 * PAGE_X - COLUMN_GAP) * DETAIL_ASIDE_SHARE).max(scaled(DETAIL_ASIDE_MIN_W))
}

fn title_height(name: &str, width: f32) -> f32 {
    let style = type_page_title();
    let (_, one) = rune::text::measure("Ag", &[], style, None);
    let (_, all) = rune::text::measure(name, &[], style, Some(width));
    all.min(one * DETAIL_TITLE_LINES as f32).max(one)
}

fn info_height(title: f32, has_metrics: bool) -> f32 {
    let line = |style: TextStyle| style.size * DEVICE_LEADING;
    let head = title + LABEL_VALUE_GAP + line(type_control());
    if !has_metrics {
        return head;
    }
    head + DETAIL_METRICS_GAP
        + DETAIL_METRICS_PAD
        + line(type_label())
        + LABEL_VALUE_GAP
        + type_metric().size
        + CONTROL_GAP
        + line(type_detail())
}

pub(crate) fn shot_height(window_h: f32, title_h: f32, has_metrics: bool) -> f32 {
    let wanted = (window_h * DETAIL_SHOT_SHARE).clamp(DETAIL_SHOT_MIN_H, DETAIL_SHOT_MAX_H);
    let room =
        window_h - DETAIL_TOP - NAV_PILL_H - DETAIL_BOTTOM - info_height(title_h, has_metrics);
    wanted.min(room).max(scaled(DETAIL_SHOT_FLOOR_H))
}

pub(crate) fn product_bounds(s: &AppState, name: &str, has_metrics: bool) -> (f32, f32) {
    let (w, h) = viewport(s);
    let width = aside_width(w);
    (
        width,
        shot_height(h, title_height(name, width), has_metrics)
            - DETAIL_SHOT_PAD_TOP
            - DETAIL_SHOT_PAD_BOTTOM,
    )
}

pub(crate) fn slider_width(s: &AppState) -> f32 {
    (viewport(s).0 * DETAIL_SLIDER_SHARE).clamp(DETAIL_SLIDER_MIN_W, DETAIL_SLIDER_MAX_W)
}

pub(crate) fn status_row(tone: Tone, words: impl Into<String>) -> El {
    let words = words.into();
    row()
        .w_full()
        .min_w(0.0)
        .min_h(scaled(STATUS_ROW_H))
        .gap(STATUS_DOT_GAP)
        .center_y()
        .child(status_dot(tone, STATUS_DOT, None))
        .child(
            text(words)
                .font(TextStyle {
                    weight: 400.0,
                    ..type_control()
                })
                .color(fg_secondary())
                .min_w(0.0)
                .truncate(),
        )
}

pub(crate) struct DetailPage {
    pub key: &'static str,
    pub name: String,
    pub tone: Tone,
    pub meta: String,
    pub metrics: Vec<Metric>,
    pub product: El,
    pub sections: Vec<El>,
    pub footnote: Option<El>,
    pub pending: Option<El>,
    pub layers: Vec<El>,
}

pub(crate) fn detail_page(
    s: &AppState,
    page: DetailPage,
    on_back: impl Fn(&mut AppState) + 'static,
) -> El {
    let DetailPage {
        key,
        name,
        tone,
        meta,
        metrics,
        product,
        sections,
        footnote,
        pending,
        layers,
    } = page;
    let (window_w, window_h) = viewport(s);
    let left_w = aside_width(window_w);
    let shot_h = shot_height(window_h, title_height(&name, left_w), !metrics.is_empty());

    let mut left = col()
        .key(format!("{key}-aside"))
        .w(left_w + PAGE_X)
        .h_full()
        .min_h(0.0)
        .pl(PAGE_X)
        .pt(DETAIL_TOP)
        .pb(DETAIL_BOTTOM)
        .child(back_pill("dev-back", "Devices", on_back))
        .child(
            col()
                .key(format!("{key}-shot"))
                .w_full()
                .h(shot_h)
                .shrink()
                .min_h(0.0)
                .pt(DETAIL_SHOT_PAD_TOP)
                .pb(DETAIL_SHOT_PAD_BOTTOM)
                .center()
                .child(product),
        )
        .child(
            text(name)
                .key(format!("{key}-title"))
                .role("heading")
                .font(type_page_title())
                .color(FG)
                .w_full()
                .wrap()
                .max_lines(DETAIL_TITLE_LINES),
        )
        .child(
            el().w_full()
                .mt(CONTROL_GAP)
                .child(status_row(tone, meta).key(format!("{key}-meta"))),
        );
    if !metrics.is_empty() {
        let crowded = metrics.len() > 2;
        let narrow = left_w < scaled(DETAIL_METRICS_FULL_W);
        let cells: Vec<El> = metrics
            .into_iter()
            .map(|metric| {
                if crowded && narrow {
                    metric.compact().build()
                } else {
                    metric.build()
                }
            })
            .collect();
        left = left.child(
            col()
                .key(format!("{key}-metrics"))
                .w_full()
                .mt(DETAIL_METRICS_GAP)
                .child(divider_strong())
                .child(el().w_full().pt(DETAIL_METRICS_PAD).child(if crowded {
                    metric_row_fit(cells)
                } else {
                    metric_row(cells)
                })),
        );
    }

    let bottom = if pending.is_some() {
        PENDING_BAR_H + 56.0
    } else {
        DETAIL_BOTTOM
    };
    let body = col()
        .key(format!("{key}-sections"))
        .w_full()
        .pt(DETAIL_SECTIONS_TOP)
        .pl(LIST_ROW_PAD_X)
        .pr(PAGE_X)
        .pb(bottom)
        .gap(DETAIL_SECTION_GAP)
        .children(sections)
        .children(footnote);
    let scroll = col()
        .key(format!("{key}-scroll"))
        .pin(Some(-LIST_ROW_PAD_X), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(page_scroll_fade())
        .child(body)
        .exo_scroll_bar();
    let right = el()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .ml(COLUMN_GAP)
        .child(scroll)
        .children(pending);

    let frame = row()
        .key(key)
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_stretch()
        .fill(BG)
        .child(left)
        .child(right);
    el().w_full()
        .h_full()
        .min_h(0.0)
        .child(frame)
        .children(layers)
}

pub(crate) fn detail_section(title: &str, aside: Option<String>, rows: Vec<El>) -> El {
    if rows.is_empty() {
        return el();
    }
    col()
        .w_full()
        .child(section_head(title, aside.map(section_aside)))
        .children(rows)
}

pub(crate) fn note_row(words: impl Into<String>) -> El {
    el().w_full().py(NOTE_PAD_Y).child(
        text(words.into())
            .font(type_detail())
            .color(fg_tertiary())
            .w_full()
            .wrap(),
    )
}

pub(crate) fn row_below(child: El) -> El {
    el().w_full().py(NOTE_PAD_Y).child(child)
}

pub(crate) fn footnote(words: &str, icon: El) -> El {
    row()
        .w_full()
        .gap(CONTROL_GAP)
        .center_y()
        .child(icon)
        .child(
            text(words)
                .font(type_detail())
                .color(fg_tertiary())
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

pub(crate) fn device_row(
    label: impl Into<String>,
    detail: Option<String>,
    error: Option<String>,
    control: Option<El>,
) -> El {
    let mut r = ListRow::new(label).detail(detail).error(error);
    if let Some(c) = control {
        r = r.control(c);
    }
    r.build()
}

pub(crate) fn value_words(words: impl Into<String>, tone: Tone) -> El {
    let words = words.into();
    if tone == Tone::Neutral {
        return text(words).font(type_control()).color(fg_secondary());
    }
    row()
        .gap(STATUS_DOT_GAP)
        .center_y()
        .child(status_dot(tone, STATUS_DOT, None))
        .child(text(words).font(type_control()).color(FG))
}

pub(crate) fn device_switch_press(
    key: impl Into<String>,
    label: impl Into<String>,
    on: bool,
    disabled: bool,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    Switch::new(key, label, on)
        .disabled(disabled)
        .on_press(on_press)
}

pub(crate) fn segmented(
    key: &str,
    label: &str,
    selected: impl Into<String>,
    options: Vec<(String, String)>,
    disabled: bool,
    on_pick: impl Fn(&mut AppState, &str) + 'static,
) -> El {
    let mut control = Segmented::new(key, label, selected, move |s: &mut AppState, value, _| {
        on_pick(s, value)
    })
    .disabled(disabled);
    for (value, words) in options {
        control = control.option(value, words);
    }
    control.build()
}

pub(crate) fn port_advice(port: &PeripheralPort) -> Option<(&'static str, &'static str)> {
    match port.better.as_deref() {
        Some("free") => Some((
            "Plug into a motherboard USB port",
            "Move to a processor USB port for full speed.",
        )),
        Some("hub") => Some((
            "Plug in without the hub",
            "Plug straight into the PC instead of a hub.",
        )),
        _ => None,
    }
}

pub(crate) fn port_advice_row(port: Option<&PeripheralPort>) -> Option<El> {
    let port = port?;
    let (title, how) = port_advice(port)?;
    let now = crate::devices_audio::port_words(port);
    Some(
        ListRow::new(title)
            .key("dev-port-advice")
            .icon(status_dot(Tone::Warn, STATUS_DOT, None))
            .detail(Some(format!("{how} It’s on: {now}.")))
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, solid: [u32; 4]) -> Vec<u8> {
        let [x0, y0, x1, y1] = solid;
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                image::Rgba([200, 200, 200, 255])
            } else if y >= y1 && y < y1 + 6 {
                image::Rgba([0, 0, 0, 20])
            } else {
                image::Rgba([0, 0, 0, 0])
            }
        });
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png)
            .expect("encode");
        out.into_inner()
    }

    #[test]
    fn product_pictures_are_cut_to_the_solid_product_so_all_share_one_baseline() {
        let (w, h, rgba) = trim_product(&png(120, 80, [30, 10, 90, 60])).expect("trimmed");
        assert_eq!((w, h), (60, 50));
        assert_eq!(rgba.len(), 60 * 50 * 4);
        assert!(trim_product(&png(40, 40, [0, 0, 0, 0])).is_none());
        assert!(trim_product(b"not a picture").is_none());
    }

    #[test]
    fn products_fit_their_box_without_stretching() {
        assert_eq!(fit_inside(2.0, 300.0, 300.0), (300.0, 150.0));
        assert_eq!(fit_inside(0.5, 300.0, 300.0), (150.0, 300.0));
        assert_eq!(fit_inside(f32::NAN, 200.0, 100.0), (100.0, 100.0));
    }

    #[test]
    fn detail_layout_matches_the_mockup_at_both_sizes() {
        assert!((aside_width(1280.0) - 398.0).abs() < 1.0);
        assert!((aside_width(1920.0) - 620.5).abs() < 1.0);
        let _fonts = rune::text::with_fonts(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
        let one = title_height("Starlight X", 398.0);
        assert!((shot_height(800.0, one, true) - 448.0).abs() < 3.0);
        assert_eq!(shot_height(1080.0, one, true), 600.0);
        assert!(shot_height(640.0, one, true) < 330.0);
        let two = title_height(
            "Logitech G PRO X SUPERLIGHT 2 DEX Limited Edition Wireless",
            398.0,
        );
        assert!(two > one * 1.8 && two < one * 2.2);
    }
}
