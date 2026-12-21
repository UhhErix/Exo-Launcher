#[allow(unused_imports)]
use exo_kit::PixelsExt;
use exo_kit::{
    BG, DOCK_CLEARANCE as KIT_DOCK_CLEARANCE, SPACE_16, SPACE_24, SPACE_32, WIDE_MAX_W, art_tone,
    shade_for,
};
use rune::{El, Pixels, SurfaceFit, el};
use std::cell::RefCell;
use std::collections::HashMap;

pub(crate) const DOCK_H: f32 = 56.0;
pub(crate) const DOCK_BOTTOM: f32 = SPACE_24;
pub(crate) const DOCK_GAP: f32 = SPACE_16;
pub(crate) const DOCK_PAD: f32 = 6.0;
pub(crate) const DOCK_ART: f32 = 36.0;
pub(crate) const DOCK_SEARCH_W: f32 = 380.0;
pub(crate) const DOCK_SEARCH_MIN_W: f32 = 150.0;
pub(crate) const DOCK_COMPACT_BELOW: f32 = 820.0;
pub(crate) const DOCK_MORE_FROM: f32 = 240.0;
pub(crate) const DOCK_FULLSCREEN_FROM: f32 = 290.0;
pub(crate) const DOCK_LYRICS_FROM: f32 = 440.0;
pub(crate) const DOCK_PLAYER_TARGET_W: f32 = 520.0;
pub(crate) const DOCK_SEARCH_FLOOR_W: f32 = 180.0;

pub(crate) const DOCK_WORDS_FROM: f32 = 220.0;
pub(crate) const STAGE_CAPSULE_MIN_W: f32 = 860.0;
pub(crate) const DOCK_RESERVE: f32 = KIT_DOCK_CLEARANCE;
pub(crate) const MUSIC_TILE_GAP: f32 = SPACE_32;
pub(crate) const MUSIC_ROW_ART: f32 = 48.0;
pub(crate) const PICK_MIN_W: f32 = 236.0;
pub(crate) const PICK_BAND_H: f32 = 76.0;
pub(crate) const PICK_LABEL_H: f32 = 24.0;
pub(crate) const STAGE_CAPSULE_W: f32 = 1280.0;
pub(crate) const STAGE_CAPSULE_H: f32 = 112.0;
pub(crate) const STAGE_CAPSULE_PAD_X: f32 = 44.0;
pub(crate) const DOCK_MAX_W: f32 = WIDE_MAX_W;

pub(crate) const TILE_ROW_GAP: f32 = SPACE_24;
pub(crate) const FOLD_MARGIN: f32 = SPACE_16;
pub(crate) const STAGE_ART_SHARE: f32 = 0.56;
pub(crate) const STAGE_GROUND_CAP: f32 = 86.0;
pub(crate) const STAGE_WASH_DARKEN: f32 = 0.14;
pub(crate) const PICK_BLEED_DARKEN: f32 = 0.48;

pub(crate) fn header_under_dock(top: f32, head_h: f32, vh: f32) -> bool {
    let fold_y = (vh - DOCK_RESERVE).max(0.0);
    top < fold_y && top + head_h > fold_y - FOLD_MARGIN
}

pub(crate) fn stage_wash_darken(art: &Pixels) -> f32 {
    STAGE_WASH_DARKEN.max(shade_for(art_tone(art).haze, STAGE_GROUND_CAP))
}

pub(crate) fn pick_bleed_darken(art: &Pixels) -> f32 {
    PICK_BLEED_DARKEN.max(shade_for(art_tone(art).haze, STAGE_GROUND_CAP))
}

#[cfg(test)]
pub(crate) fn stage_wash_ground(peak_srgb: f32) -> u8 {
    let under = rune::color::srgb_encode(BG.r) * 255.0;
    let darken = STAGE_WASH_DARKEN.max(shade_for(peak_srgb, STAGE_GROUND_CAP));
    (peak_srgb + darken * (under - peak_srgb))
        .clamp(0.0, 255.0)
        .round() as u8
}

const MAX_WASH_CACHE: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum WashKind {
    Stage,
    PickBand,
}

type WashKey = ((u64, u64), WashKind);

thread_local! {
    static WASH_CACHE: RefCell<HashMap<WashKey, Pixels>> = RefCell::new(HashMap::new());
}

fn build_blurred_wash(
    art: &Pixels,
    out_w: usize,
    out_h: usize,
    y_start_frac: f32,
    passes: usize,
    sat: f32,
) -> Pixels {
    let (src_w, src_h, rgba) = art.to_rgba8();
    let (sw, sh) = (src_w as usize, src_h as usize);
    let px = Pixels::new();
    if sw == 0 || sh == 0 || rgba.len() < sw * sh * 4 {
        return px;
    }
    let y0 = ((sh as f32 * y_start_frac).floor() as usize).min(sh - 1);
    let y_span = (sh - y0).max(1);
    let mut buf = vec![[0.0_f32; 3]; out_w * out_h];
    for oy in 0..out_h {
        let sy0 = y0 + (oy * y_span) / out_h;
        let sy1 = (y0 + ((oy + 1) * y_span) / out_h).max(sy0 + 1).min(sh);
        for ox in 0..out_w {
            let sx0 = (ox * sw) / out_w;
            let sx1 = (((ox + 1) * sw) / out_w).max(sx0 + 1).min(sw);
            let mut acc = [0.0_f32; 3];
            let mut count = 0.0_f32;
            let sy_step = ((sy1 - sy0) / 4).max(1);
            let sx_step = ((sx1 - sx0) / 4).max(1);
            let mut sy = sy0;
            while sy < sy1 {
                let row_off = sy * sw * 4;
                let mut sx = sx0;
                while sx < sx1 {
                    let i = row_off + sx * 4;
                    acc[0] += f32::from(rgba[i]);
                    acc[1] += f32::from(rgba[i + 1]);
                    acc[2] += f32::from(rgba[i + 2]);
                    count += 1.0;
                    sx += sx_step;
                }
                sy += sy_step;
            }
            let inv = if count > 0.0 { 1.0 / count } else { 0.0 };
            buf[oy * out_w + ox] = [acc[0] * inv, acc[1] * inv, acc[2] * inv];
        }
    }
    let mut tmp = vec![[0.0_f32; 3]; out_w * out_h];
    for _ in 0..passes {
        for y in 0..out_h {
            let row = y * out_w;
            for x in 0..out_w {
                let mut acc = [0.0_f32; 3];
                for dx in -2_isize..=2 {
                    let nx = (x as isize + dx).clamp(0, out_w as isize - 1) as usize;
                    let c = buf[row + nx];
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                }
                tmp[row + x] = [acc[0] * 0.2, acc[1] * 0.2, acc[2] * 0.2];
            }
        }
        for y in 0..out_h {
            for x in 0..out_w {
                let mut acc = [0.0_f32; 3];
                for dy in -2_isize..=2 {
                    let ny = (y as isize + dy).clamp(0, out_h as isize - 1) as usize;
                    let c = tmp[ny * out_w + x];
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                }
                buf[y * out_w + x] = [acc[0] * 0.2, acc[1] * 0.2, acc[2] * 0.2];
            }
        }
    }
    let mut out = Vec::with_capacity(out_w * out_h * 4);
    for c in buf {
        let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        out.push((luma + (c[0] - luma) * sat).clamp(0.0, 255.0).round() as u8);
        out.push((luma + (c[1] - luma) * sat).clamp(0.0, 255.0).round() as u8);
        out.push((luma + (c[2] - luma) * sat).clamp(0.0, 255.0).round() as u8);
        out.push(255);
    }
    px.set(out_w as u32, out_h as u32, out);
    px
}

fn cached_wash(art: &Pixels, kind: WashKind) -> Pixels {
    let key = (art.signature(), kind);
    if let Some(hit) = WASH_CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let built = match kind {
        WashKind::Stage => build_stage_wash(art),
        WashKind::PickBand => build_blurred_wash(art, 32, 12, 0.72, 3, 1.5),
    };
    WASH_CACHE.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() >= MAX_WASH_CACHE {
            map.clear();
        }
        map.insert(key, built.clone());
    });
    built
}

pub(crate) fn pick_bleed_wash(art: &Pixels) -> Pixels {
    cached_wash(art, WashKind::PickBand)
}

fn horiz_wash_shade(u: f32) -> f32 {
    const STOPS: [(f32, f32); 6] = [
        (0.0, 0.32),
        (0.20, 0.0),
        (0.38, 0.10),
        (0.58, 0.53),
        (0.92, 1.0),
        (1.0, 1.0),
    ];
    for w in STOPS.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if u <= x1 {
            let k = ((u - x0) / (x1 - x0).max(1e-6)).clamp(0.0, 1.0);
            return y0 + (y1 - y0) * k;
        }
    }
    1.0
}

fn build_stage_wash(art: &Pixels) -> Pixels {
    let base = build_blurred_wash(art, 64, 64, 0.0, 4, 1.65);
    let (w, h, mut rgba) = base.to_rgba8();
    let (wi, hi) = (w as usize, h as usize);
    if wi == 0 || hi == 0 || rgba.len() < wi * hi * 4 {
        return base;
    }
    let darken = stage_wash_darken(art);
    let keep_dark = 1.0 - darken;
    for y in 0..hi {
        let v = (y as f32 + 0.5) / hi as f32;
        let keep_top = if v < 0.18 {
            1.0 - 0.55 * (1.0 - v / 0.18)
        } else {
            1.0
        };
        let keep_bot = if v >= 0.96 {
            0.0
        } else if v > 0.52 {
            1.0 - ((v - 0.52) / 0.44).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let vy = keep_dark * keep_top * keep_bot;
        for x in 0..wi {
            let u = (x as f32 + 0.5) / wi as f32;
            let k = (vy * (1.0 - horiz_wash_shade(u))).clamp(0.0, 1.0);
            let i = (y * wi + x) * 4;
            rgba[i] = (f32::from(rgba[i]) * k).round().clamp(0.0, 255.0) as u8;
            rgba[i + 1] = (f32::from(rgba[i + 1]) * k).round().clamp(0.0, 255.0) as u8;
            rgba[i + 2] = (f32::from(rgba[i + 2]) * k).round().clamp(0.0, 255.0) as u8;
            rgba[i + 3] = 255;
        }
    }
    let out = Pixels::new();
    out.set(w, h, rgba);
    out
}

pub(crate) fn stage_wash(key: String, art: Option<&Pixels>, transition: rune::Transition) -> El {
    let base = el()
        .key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .a11y_hidden()
        .transition(transition);
    let Some(art) = art else {
        return base.fill(BG);
    };
    let wash = cached_wash(art, WashKind::Stage);
    base.pixels_fit(&wash, SurfaceFit::Fill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_kit::fg_on_art_body;
    use exo_kit::proof::{contrast, srgb_over};

    #[test]
    fn stage_wash_keeps_title_and_artist_readable_over_any_art_color() {
        let steps = [0.0_f32, 0.2, 0.4, 0.6, 0.8, 1.0];
        let body_alpha = fg_on_art_body().a;
        let muted_alpha = exo_kit::fg_on_art().a;
        for r in steps {
            for g in steps {
                for b in steps {
                    let peak = (r.max(g).max(b) * 255.0).round();
                    let g_val = stage_wash_ground(peak);
                    let bg = [g_val, g_val, g_val];
                    let title = contrast([255, 255, 255], bg);
                    let body = contrast(srgb_over([255, 255, 255], body_alpha, bg), bg);
                    let muted = contrast(srgb_over([255, 255, 255], muted_alpha, bg), bg);
                    assert!(
                        title >= 4.5 && body >= 4.5 && muted >= 4.5,
                        "art ({r},{g},{b}) wash ground {bg:?}: title {title:.2}, body {body:.2}, muted {muted:.2}"
                    );
                }
            }
        }
        assert!(
            stage_wash_ground(180.0) >= 60,
            "mid-bright art keeps a visible wash instead of flattening to black: {}",
            stage_wash_ground(180.0)
        );
    }
}
