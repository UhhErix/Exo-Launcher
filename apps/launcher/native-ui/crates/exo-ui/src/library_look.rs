#[allow(unused_imports)]
use exo_kit::PixelsExt;
use rune::{El, Pixels, SurfaceFit, el};
use std::cell::RefCell;
use std::collections::VecDeque;

pub fn store_display_name(store: &str) -> String {
    if store.eq_ignore_ascii_case("steam") {
        "Steam".into()
    } else if store.eq_ignore_ascii_case("epic") || store.eq_ignore_ascii_case("epic games store") {
        "Epic Games".into()
    } else if store.eq_ignore_ascii_case("gog") {
        "GOG".into()
    } else if store.eq_ignore_ascii_case("ea") {
        "EA".into()
    } else if store.eq_ignore_ascii_case("riot") {
        "Riot Games".into()
    } else if store.eq_ignore_ascii_case("xbox") {
        "Xbox".into()
    } else if store.eq_ignore_ascii_case("ubisoft") || store.eq_ignore_ascii_case("ubisoft store") {
        "Ubisoft Connect".into()
    } else if store.eq_ignore_ascii_case("battlenet") {
        "Battle.net".into()
    } else if store.eq_ignore_ascii_case("amazon") {
        "Amazon Games".into()
    } else if store.eq_ignore_ascii_case("rockstar") {
        "Rockstar Games".into()
    } else if store.eq_ignore_ascii_case("itch") {
        "itch.io".into()
    } else if store.eq_ignore_ascii_case("minecraft") {
        "Minecraft".into()
    } else if store.eq_ignore_ascii_case("roblox") {
        "Roblox".into()
    } else if store.eq_ignore_ascii_case("local") {
        "Added here".into()
    } else {
        store.to_string()
    }
}

const BOUNDS_CACHE: usize = 64;
const MARGIN_MIN_ALPHA: u32 = 24;
const MARGIN_MIN_LUMA: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArtBounds {
    pub full: [u32; 2],
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl ArtBounds {
    pub fn uncropped(w: u32, h: u32) -> Self {
        Self {
            full: [w, h],
            x: 0,
            y: 0,
            w,
            h,
        }
    }
}

fn pixel_visible(rgba: &[u8], idx: usize) -> bool {
    let a = u32::from(rgba[idx + 3]);
    if a < MARGIN_MIN_ALPHA {
        return false;
    }
    let m = u32::from(rgba[idx].max(rgba[idx + 1]).max(rgba[idx + 2]));
    (m * a) / 255 > MARGIN_MIN_LUMA
}

pub fn content_bounds_rgba(w: u32, h: u32, rgba: &[u8]) -> ArtBounds {
    let full = ArtBounds::uncropped(w, h);
    let (wu, hu) = (w as usize, h as usize);
    if wu == 0 || hu == 0 || rgba.len() < wu.saturating_mul(hu).saturating_mul(4) {
        return full;
    }
    let step_y = (hu / 96).max(1);
    let col_has_content = |x: usize| -> bool {
        let (mut vis, mut total) = (0usize, 0usize);
        for y in (0..hu).step_by(step_y) {
            if pixel_visible(rgba, (y * wu + x) * 4) {
                vis += 1;
            }
            total += 1;
        }
        vis >= 2.min(total) && vis * 50 >= total
    };
    let Some(mut left) = (0..wu).find(|&x| col_has_content(x)) else {
        return full;
    };
    let Some(last_x) = (left..wu).rev().find(|&x| col_has_content(x)) else {
        return full;
    };
    let mut right = last_x + 1;
    let span_x = right - left;
    let step_x = (span_x / 96).max(1);
    let row_has_content = |y: usize| -> bool {
        let (mut vis, mut total) = (0usize, 0usize);
        for x in (left..right).step_by(step_x) {
            if pixel_visible(rgba, (y * wu + x) * 4) {
                vis += 1;
            }
            total += 1;
        }
        vis >= 2.min(total) && vis * 50 >= total
    };
    let Some(mut top) = (0..hu).find(|&y| row_has_content(y)) else {
        return full;
    };
    let Some(last_y) = (top..hu).rev().find(|&y| row_has_content(y)) else {
        return full;
    };
    let mut bottom = last_y + 1;
    let min_x = (wu / 50).max(2);
    if left < min_x {
        left = 0;
    }
    if wu - right < min_x {
        right = wu;
    }
    let min_y = (hu / 50).max(2);
    if top < min_y {
        top = 0;
    }
    if hu - bottom < min_y {
        bottom = hu;
    }
    let cw = right.saturating_sub(left);
    let ch = bottom.saturating_sub(top);
    if cw < wu / 5 || ch < hu / 5 || cw == 0 || ch == 0 {
        return full;
    }
    trim_edge_seams(rgba, wu, &mut left, &mut right, &mut top, &mut bottom);
    let cw = right.saturating_sub(left);
    let ch = bottom.saturating_sub(top);
    if cw < wu / 5 || ch < hu / 5 || cw == 0 || ch == 0 {
        return full;
    }
    ArtBounds {
        full: [w, h],
        x: left as u32,
        y: top as u32,
        w: cw as u32,
        h: ch as u32,
    }
}

fn px_diff(rgba: &[u8], a: usize, b: usize) -> u32 {
    let dr = u32::from(rgba[a].abs_diff(rgba[b]));
    let dg = u32::from(rgba[a + 1].abs_diff(rgba[b + 1]));
    let db = u32::from(rgba[a + 2].abs_diff(rgba[b + 2]));
    (dr + dg + db) / 3
}

fn col_is_edge_seam(
    rgba: &[u8],
    wu: usize,
    edge_x: usize,
    inner1_x: usize,
    inner2_x: usize,
    top: usize,
    bottom: usize,
) -> bool {
    let span = bottom.saturating_sub(top);
    if span < 16 {
        return false;
    }
    let step = (span / 64).max(1);
    let (mut sharp, mut total) = (0usize, 0usize);
    for y in (top..bottom).step_by(step) {
        let base = y * wu;
        let edge_jump = px_diff(rgba, (base + edge_x) * 4, (base + inner1_x) * 4);
        let inner_jump = px_diff(rgba, (base + inner1_x) * 4, (base + inner2_x) * 4);
        if edge_jump >= 28 && edge_jump >= inner_jump.saturating_mul(2) + 18 {
            sharp += 1;
        }
        total += 1;
    }
    total > 0 && sharp * 100 >= total * 70
}

fn row_is_edge_seam(
    rgba: &[u8],
    wu: usize,
    edge_y: usize,
    inner1_y: usize,
    inner2_y: usize,
    left: usize,
    right: usize,
) -> bool {
    let span = right.saturating_sub(left);
    if span < 16 {
        return false;
    }
    let step = (span / 64).max(1);
    let (mut sharp, mut total) = (0usize, 0usize);
    for x in (left..right).step_by(step) {
        let edge_jump = px_diff(rgba, (edge_y * wu + x) * 4, (inner1_y * wu + x) * 4);
        let inner_jump = px_diff(rgba, (inner1_y * wu + x) * 4, (inner2_y * wu + x) * 4);
        if edge_jump >= 28 && edge_jump >= inner_jump.saturating_mul(2) + 18 {
            sharp += 1;
        }
        total += 1;
    }
    total > 0 && sharp * 100 >= total * 70
}

fn trim_edge_seams(
    rgba: &[u8],
    wu: usize,
    left: &mut usize,
    right: &mut usize,
    top: &mut usize,
    bottom: &mut usize,
) {
    let mut trimmed_right = false;
    for _ in 0..2 {
        if *right >= *left + 16
            && col_is_edge_seam(rgba, wu, *right - 1, *right - 2, *right - 3, *top, *bottom)
        {
            *right -= 1;
            trimmed_right = true;
        } else {
            break;
        }
    }
    if trimmed_right && *right > *left + 16 {
        *right -= 1;
    }

    let mut trimmed_left = false;
    for _ in 0..2 {
        if *right >= *left + 16
            && col_is_edge_seam(rgba, wu, *left, *left + 1, *left + 2, *top, *bottom)
        {
            *left += 1;
            trimmed_left = true;
        } else {
            break;
        }
    }
    if trimmed_left && *right > *left + 16 {
        *left += 1;
    }

    let mut trimmed_bottom = false;
    for _ in 0..2 {
        if *bottom >= *top + 16
            && row_is_edge_seam(
                rgba,
                wu,
                *bottom - 1,
                *bottom - 2,
                *bottom - 3,
                *left,
                *right,
            )
        {
            *bottom -= 1;
            trimmed_bottom = true;
        } else {
            break;
        }
    }
    if trimmed_bottom && *bottom > *top + 16 {
        *bottom -= 1;
    }

    let mut trimmed_top = false;
    for _ in 0..2 {
        if *bottom >= *top + 16
            && row_is_edge_seam(rgba, wu, *top, *top + 1, *top + 2, *left, *right)
        {
            *top += 1;
            trimmed_top = true;
        } else {
            break;
        }
    }
    if trimmed_top && *bottom > *top + 16 {
        *top += 1;
    }
}

thread_local! {
    static ART_BOUNDS_CACHE: RefCell<VecDeque<((u64, u64), ArtBounds)>> =
        const { RefCell::new(VecDeque::new()) };
}

pub(crate) fn clear_art_bounds_cache() {
    ART_BOUNDS_CACHE.with(|c| {
        let mut q = c.borrow_mut();
        q.clear();
        q.shrink_to_fit();
    });
}

pub fn art_content_bounds(pixels: &Pixels) -> Option<ArtBounds> {
    let sig = pixels.signature();
    if let Some(hit) = ART_BOUNDS_CACHE.with(|c| {
        let mut q = c.borrow_mut();
        let at = q.iter().position(|(k, _)| *k == sig)?;
        let entry = q.remove(at)?;
        let val = entry.1;
        q.push_back(entry);
        Some(val)
    }) {
        return Some(hit);
    }
    let (w, h, rgba) = pixels.to_rgba8();
    if w == 0 || h == 0 {
        return None;
    }
    let bounds = content_bounds_rgba(w, h, &rgba);
    ART_BOUNDS_CACHE.with(|c| {
        let mut q = c.borrow_mut();
        while q.len() >= BOUNDS_CACHE {
            q.pop_front();
        }
        q.push_back((sig, bounds));
    });
    Some(bounds)
}

pub fn cover_face(pixels: &rune::Pixels, native: Option<[u32; 2]>, (w, h): (f32, f32)) -> El {
    let fits = native.is_none_or(|[pw, ph]| pw == 0 || ph == 0 || (pw as f32 / ph as f32) <= 0.95);
    if fits {
        return el()
            .size(w, h)
            .pixels_fit(pixels, SurfaceFit::Fill)
            .surface_anchor_fraction(0.5, 0.2);
    }
    el().size(w, h)
        .fill(exo_kit::BG)
        .child(
            el().absolute(0.0, 0.0)
                .size(w, h)
                .pixels_fit(&exo_kit::blurred_wash_pixels(pixels, 1.2), SurfaceFit::Fill)
                .opacity(0.6),
        )
        .child(
            el().absolute(0.0, 0.0)
                .size(w, h)
                .pixels_fit(pixels, SurfaceFit::Fit),
        )
}

/// Cover crop keeps the subject: the visible window sits over the
/// top of the image, where heads and faces usually are, not dead centre. In a short wide banner only the top slice of a tall hero survives, so the focus sits high enough that heads stay in frame.
const ART_FOCUS_Y: f32 = 0.12;

fn cover_art_inner(
    media_key: String,
    pixels: &Pixels,
    bounds: Option<ArtBounds>,
    (w, h): (f32, f32),
) -> El {
    if let Some(b) = bounds
        && b.w > 0
        && b.h > 0
        && b.full[0] > 0
        && b.full[1] > 0
    {
        let k = (w / b.w as f32).max(h / b.h as f32);
        let full_w = b.full[0] as f32 * k;
        let full_h = b.full[1] as f32 * k;
        let off_x = -(b.x as f32 * k) + (w - b.w as f32 * k) * 0.5;
        let off_y = -(b.y as f32 * k) + (h - b.h as f32 * k) * ART_FOCUS_Y;
        return el().key(media_key).size(w, h).clip_rounded(0.0).child(
            el().absolute(off_x, off_y)
                .size(full_w, full_h)
                .pixels_fit(pixels, SurfaceFit::Fill),
        );
    }
    el().key(media_key)
        .size(w, h)
        .pixels_fit(pixels, SurfaceFit::Fill)
}

pub fn art_card_cropped(
    key: String,
    media_key: String,
    pixels: &Pixels,
    bounds: Option<ArtBounds>,
    (w, h): (f32, f32),
    radius: f32,
) -> El {
    el().key(key)
        .size(w, h)
        .radius(radius)
        .continuous_corners()
        .clip_rounded(radius)
        .child(cover_art_inner(media_key, pixels, bounds, (w, h)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_bounds_crops_transparent_and_near_black_margins() {
        let (w, h) = (300u32, 100u32);
        let mut transparent_left = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 100..w {
                let i = ((y * w + x) * 4) as usize;
                transparent_left[i..i + 4].copy_from_slice(&[180, 90, 40, 255]);
            }
        }
        let b = content_bounds_rgba(w, h, &transparent_left);
        assert_eq!(
            b,
            ArtBounds {
                full: [w, h],
                x: 100,
                y: 0,
                w: 200,
                h
            }
        );

        let mut dark_left = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let rgb = if x < 80 {
                    [4, 4, 4, 255]
                } else {
                    [40, 60, 120, 255]
                };
                dark_left[i..i + 4].copy_from_slice(&rgb);
            }
        }
        let b2 = content_bounds_rgba(w, h, &dark_left);
        assert_eq!(
            b2,
            ArtBounds {
                full: [w, h],
                x: 80,
                y: 0,
                w: 220,
                h
            }
        );

        let mut full_dark_art = vec![0u8; (w * h * 4) as usize];
        for px in full_dark_art.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[24, 20, 28, 255]);
        }
        assert_eq!(
            content_bounds_rgba(w, h, &full_dark_art),
            ArtBounds::uncropped(w, h)
        );

        let all_black = vec![0u8; (w * h * 4) as usize];
        assert_eq!(
            content_bounds_rgba(w, h, &all_black),
            ArtBounds::uncropped(w, h)
        );
    }

    #[test]
    fn content_bounds_trims_one_pixel_light_edge_seam() {
        let (w, h) = (320u32, 100u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let px = if x == w - 1 {
                    [150, 125, 128, 255]
                } else {
                    [20, 4, 8, 255]
                };
                rgba[i..i + 4].copy_from_slice(&px);
            }
        }
        let b = content_bounds_rgba(w, h, &rgba);
        assert!(
            b.x == 0 && b.w <= w - 2,
            "right-edge 1px light seam + bilinear guard must be trimmed, got {b:?}"
        );
    }

    proptest::proptest! {
        #[test]
        fn prop_content_bounds_stays_inside_image_for_arbitrary_buffers(
            w in 0u32..48,
            h in 0u32..48,
            fill in proptest::collection::vec(0u8..=255, 0..128),
        ) {
            let need = (w as usize).saturating_mul(h as usize).saturating_mul(4);
            let mut rgba = Vec::with_capacity(need.min(fill.len().max(need)));
            if !fill.is_empty() && need > 0 {
                while rgba.len() < need {
                    let take = (need - rgba.len()).min(fill.len());
                    rgba.extend_from_slice(&fill[..take]);
                }
            }
            let b = content_bounds_rgba(w, h, &rgba);
            proptest::prop_assert_eq!(b.full, [w, h]);
            proptest::prop_assert!(b.x + b.w <= w);
            proptest::prop_assert!(b.y + b.h <= h);
        }
    }
}
