use crate::library_look::{ArtBounds, art_card_cropped, art_content_bounds};
use crate::state::AppState;
use exo_kit::{BG, RADIUS_COVER, blurred_wash_pixels, scaled};
use exo_rpc::Game;
use rune::{El, Image, SurfaceFit, el};

pub(crate) const WASH_OPACITY: f32 = 0.60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArtKind {
    Banner,
    Cover,
    None,
}

pub(super) struct Plan {
    pub kind: ArtKind,
    pub cover_size: Option<(f32, f32)>,
    image: Option<Image>,
    bounds: Option<ArtBounds>,
    cover: Option<Image>,
    wash: Option<Image>,
}

pub(super) struct Hero {
    pub frame: Option<El>,
    pub cover: Option<El>,
}

fn bounds(image: &Image) -> Option<ArtBounds> {
    let [w, h] = image.size()?;
    let b = art_content_bounds(image.pixels()).unwrap_or_else(|| ArtBounds::uncropped(w, h));
    (b.w > 0 && b.h > 0).then_some(b)
}

impl Plan {
    pub(super) fn wide(&self) -> bool {
        self.kind == ArtKind::Banner && self.image.is_some()
    }
}

pub(super) fn backdrop(plan: &Plan, (w, h): (f32, f32), art: u64) -> Option<El> {
    let image = plan.image.as_ref()?;
    let whole = plan
        .bounds
        .is_none_or(|b| b == ArtBounds::uncropped(b.full[0], b.full[1]));
    let card = match image.size().filter(|_| whole) {
        Some(size) => el().key("gp2-hero-art-wide").size(w, h).child(
            crate::typecast::wide_art(
                image,
                size,
                (w, h),
                crate::typecast::STAGE_SUBJECT_X,
                Some(art),
            )
            .key("gp2-hero-art-media"),
        ),
        None => art_card_cropped(
            "gp2-hero-art-wide".into(),
            "gp2-hero-art-media".into(),
            image.pixels(),
            plan.bounds,
            (w, h),
            0.0,
        ),
    };
    #[cfg(test)]
    let card = card.mark(crate::state::art_mark(image));
    Some(
        el().key("gp2-hero-art")
            .size(w, h)
            .clip_rounded(0.0)
            .fill(BG)
            .inert()
            .a11y_hidden()
            .child(card),
    )
}

pub(super) fn plan(
    s: &AppState,
    game: &Game,
    base_id: &str,
    width: f32,
    scale: f32,
    cover_first: bool,
) -> Plan {
    let pending = s.lib.pane_art_pending_id.as_deref() == Some(base_id)
        && s.lib.pane_art_ready_id.as_deref() != Some(base_id);
    #[cfg(test)]
    let pending = pending || s.hold_hero_art;
    let scale = scale.max(0.1);
    if pending {
        return Plan {
            kind: ArtKind::Banner,
            cover_size: None,
            image: None,
            bounds: None,
            cover: None,
            wash: None,
        };
    }
    let source = s.hero_image_direct_sized(game, width.max(crate::typecast::hero_width(s)), scale);
    let art = source.clone().and_then(|img| s.drawable_art(img, None));
    let full = art.as_ref().map(|a| a.1);
    let image = art.map(|a| a.0);
    let cover_first = cover_first
        && s.cover_image_sized(game, 256.0, 1.0)
            .and_then(|img| s.drawable_art(img, None))
            .is_some();
    let wide = full
        .filter(|&[w, h]| w >= 1000 && [w, h] != [1024, 768] && w > h)
        .filter(|_| !cover_first);
    if let (Some(img), Some([fw, fh])) = (image.clone(), wide) {
        let b = source
            .as_ref()
            .and_then(bounds)
            .unwrap_or_else(|| ArtBounds::uncropped(fw, fh));
        let wash = s
            .hero_image_direct_sized(game, 256.0, 1.0)
            .and_then(|img| s.drawable_art(img, None).map(|a| a.0))
            .or_else(|| image.clone());
        return Plan {
            kind: ArtKind::Banner,
            cover_size: None,
            image: Some(img),
            bounds: Some(b),
            cover: None,
            wash,
        };
    }
    let max_cover_h = if width <= 1280.0 {
        scaled(200.0)
    } else {
        scaled(300.0)
    };
    let cover = s
        .cover_image_sized(game, (max_cover_h * scale).ceil().max(256.0), 1.0)
        .and_then(|img| s.drawable_art(img, None));
    let cover_size = cover.as_ref().and_then(|&(_, [w, h])| {
        if w == 0 || h == 0 {
            return None;
        }
        let max_cover_w = (max_cover_h * 2.0 / 3.0).round();
        let ratio = (max_cover_h / h as f32).min(1.0 / scale);
        let device_h = (h as f32 * ratio * scale).floor().max(1.0);
        let target_w = if (w as f32 / h as f32) <= 0.95 {
            (device_h * 2.0 / 3.0).round().min(max_cover_w * scale)
        } else {
            (w as f32 * ratio * scale).floor().min(max_cover_w * scale)
        };
        let device_w = target_w.max(1.0);
        Some((device_w / scale, device_h / scale))
    });
    let cover = cover.map(|a| a.0);
    if cover.is_some() {
        let wash = s
            .hero_image_direct_sized(game, 256.0, 1.0)
            .and_then(|img| s.drawable_art(img, None).map(|a| a.0))
            .or_else(|| image.clone())
            .or_else(|| cover.clone());
        Plan {
            kind: ArtKind::Cover,
            cover_size,
            image: None,
            bounds: None,
            cover,
            wash,
        }
    } else {
        Plan {
            kind: ArtKind::None,
            cover_size: None,
            image: None,
            bounds: None,
            cover: None,
            wash: None,
        }
    }
}

pub(super) fn view(plan: &Plan, size: (f32, f32)) -> Hero {
    if plan.kind == ArtKind::None {
        return Hero {
            frame: None,
            cover: None,
        };
    }
    let mut art = el()
        .key("gp2-hero-art-layer")
        .size(size.0, size.1)
        .inert()
        .a11y_hidden();
    // Without art to wash from, the hero is pure Void: colour only ever comes from art.
    if let Some(source) = plan.wash.as_ref() {
        let blur = blurred_wash_pixels(source.pixels(), 1.45);
        art = art.child(
            el().key("gp2-hero-art-blur")
                .size(size.0, size.1)
                .pixels_fit(&blur, SurfaceFit::Fill)
                .opacity(WASH_OPACITY),
        );
    }
    let cover = plan.cover.as_ref().and_then(|image| {
        let (w, h) = plan.cover_size?;
        Some(
            el().key("gp2-hero-portrait")
                .size(w, h)
                .radius(RADIUS_COVER)
                .continuous_corners()
                .clip_rounded(RADIUS_COVER)
                .child(crate::library_look::cover_face(
                    image.pixels(),
                    image.size(),
                    (w, h),
                ))
                .inert()
                .a11y_hidden(),
        )
    });
    Hero {
        frame: Some(art),
        cover,
    }
}
