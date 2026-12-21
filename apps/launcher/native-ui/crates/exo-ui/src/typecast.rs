//! Library landing. The collection and its game page stay one level behind the filmstrip.
#[cfg(test)]
mod tests;

use crate::game_page_v2::{details_for, release_year};
use crate::layouts::LibraryLayout;
use crate::library::{playtime_label, preview_shown, viewport};
use crate::state::{AppState, ContextMenuTarget, LibrarySnapshot};
use exo_kit::{
    BG, CONTROL_H_HERO, FG, Ground, IconBtn, Material, SPACE_8, SPACE_12, SPACE_16, SPACE_24,
    SPACE_32, SPACE_48, SPACE_96, Shape, TOP_BAR_ROOM_INSET, TRANSPARENT, hover_mark_anim,
    icon_chevron_left, icon_chevron_right, icon_grid, material, missing_art_face, scaled,
    type_body_on_art, type_detail,
};
use exo_rpc::Game;
use rune::{Cursor, El, Image, Key, SurfaceFit, Tx, col, el, row, text};

const HERO_SHARE: f32 = 1.0;
pub(crate) const STAGE_SUBJECT_X: f32 = 0.62;
/// A store banner's shape (1920 × 620, or 3840 × 1240 at double size).
const BANNER_ASPECT: f32 = 1920.0 / 620.0;

pub(crate) fn hero_width(s: &AppState) -> f32 {
    let (w, h) = viewport(s);
    // The banner fills the window vertically before clipping. Decode for the
    // drawn image rather than the narrower visible slice.
    (w * HERO_SHARE).max(h * BANNER_ASPECT)
}
const STRIP_COUNT: usize = 10;
const STRIP_MAX: usize = 24;

fn dock_thumb_h(h: f32) -> f32 {
    (h * 0.115).clamp(66.0, 168.0)
}

fn dock_gap(w: f32) -> f32 {
    (w * 0.0056).clamp(6.0, 12.0)
}

fn all_games_width() -> f32 {
    scaled(SPACE_96) + SPACE_24
}

fn dock_fixed(w: f32, count: usize) -> f32 {
    SPACE_12 * 2.0
        + CONTROL_H_HERO * 2.0
        + all_games_width()
        + dock_gap(w) * (count + 2) as f32
        + 10.0 * count.max(1) as f32
}

fn dock_count(s: &AppState, len: usize) -> usize {
    let (w, h) = viewport(s);
    let tile = dock_thumb_h(h) * COVER_ASPECT + 10.0 + dock_gap(w);
    let fit = ((w * 0.92 - dock_fixed(w, 0)) / tile).floor() as usize;
    len.min(fit.clamp(STRIP_COUNT, STRIP_MAX))
}
const COVER_ASPECT: f32 = 2.0 / 3.0;
const DOCK_RADIUS: f32 = 26.0;
const ALBUM_COVER_RADIUS: f32 = 18.0;
const ALBUM_ROW_RADIUS: f32 = 12.0;

pub(crate) fn clear_cache() {
    FOCUS.with(|cache| cache.borrow_mut().clear());
    FOCUS_BY_ART.with(|cache| cache.borrow_mut().clear());
}

pub(crate) fn active(s: &AppState) -> bool {
    s.room == crate::state::Room::Library
        && s.lib.collection_entry_id.is_none()
        && !s.library_all_games
        && !s.library_search_open
        && s.library_search.text.is_empty()
        && reachable(s)
}

/// Whether the filmstrip is where [`home`] lands from the list: the window fits it, there are
/// games for it, and nothing that belongs to the list (a filter, a selection, hidden games, a
/// folder being named) is in the way.
pub(crate) fn home_reachable(s: &AppState) -> bool {
    let (w, h) = viewport(s);
    preview_shown(w) && h >= 520.0 && !s.games.is_empty()
}

pub(crate) fn reachable(s: &AppState) -> bool {
    let (w, h) = viewport(s);
    preview_shown(w)
        && h >= 520.0
        && !s.library_show_hidden
        && !s.lib.filter.active()
        && !s.lib.selecting
        && s.lib.folder_edit.is_none()
        && s.setup.beat.is_none()
        && !s.library_snapshot().landing_indices.is_empty()
}

pub(crate) fn back(s: &mut AppState, tx: &mut Tx) -> bool {
    if active(s) {
        return false;
    }
    let (w, h) = viewport(s);
    let can_return = preview_shown(w) && h >= 520.0 && s.lib.collection_entry_id.is_some();
    if can_return && s.lib.collection_entry_id == s.selected_game_id {
        home(s);
        return true;
    }
    if s.navigate_game_history(-1, Some(tx)) {
        return true;
    }
    if can_return {
        home(s);
    }
    can_return
}

pub(crate) fn home(s: &mut AppState) {
    s.close_game_page_sheets();
    s.close_all_games();
    s.library_search_open = false;
    s.lib.collection_entry_id = None;
    s.lib.focused_folder_id = None;
    let snap = s.library_snapshot();
    if let Some(game) = featured(s, &snap) {
        let id = game.id.clone();
        if s.selected_game_id.as_deref() != Some(&id) {
            // The game shown here is not the one a page was last opened for: its details are
            // loaded now, as nothing later would ask for them.
            s.select_game_in_library_deferred(&id, None);
            s.settle_pane_art();
        }
    }
}

fn position(s: &AppState, snap: &LibrarySnapshot) -> usize {
    snap.landing_indices
        .iter()
        .position(|&i| Some(&s.games[i].id) == s.selected_game_id.as_ref())
        .unwrap_or(snap.landing_front)
}

pub(crate) fn featured<'a>(s: &'a AppState, snap: &LibrarySnapshot) -> Option<&'a Game> {
    snap.landing_indices
        .get(position(s, snap))
        .map(|&i| &s.games[i])
}

pub(crate) fn step_immediate(s: &mut AppState, delta: isize, tx: &mut Tx) {
    step(s, delta, tx);
    s.settle_pane_art();
}

pub(crate) fn step(s: &mut AppState, delta: isize, tx: &mut Tx) {
    let snap = s.library_snapshot();
    let len = snap.landing_indices.len();
    if len < 2 {
        return;
    }
    let next = (position(s, &snap) as isize + delta).rem_euclid(len as isize) as usize;
    let id = s.games[snap.landing_indices[next]].id.clone();
    s.select_game_in_library_deferred(&id, Some(tx));
}

pub(crate) fn arrow(s: &mut AppState, key: &Key, tx: &mut Tx) -> bool {
    match key {
        Key::Left | Key::Up => step(s, -1, tx),
        Key::Right | Key::Down => step(s, 1, tx),
        Key::PageDown | Key::PageUp => {
            let len = s.library_snapshot().landing_indices.len();
            let page = dock_count(s, len) as isize;
            step(s, if *key == Key::PageDown { page } else { -page }, tx)
        }
        Key::Home | Key::End => {
            let snap = s.library_snapshot();
            let indices = &snap.landing_indices;
            if let Some(&i) = if *key == Key::Home {
                indices.first()
            } else {
                indices.last()
            } {
                let id = s.games[i].id.clone();
                s.select_game_in_library_deferred(&id, Some(tx));
            }
        }
        _ => return false,
    }
    true
}

fn ready(image: &Image) -> bool {
    image.is_ready() && image.error().is_none()
}

// Wide store banners often put the subject at one edge. Find the centre of
// detail on a small mip once per decode, then reframe it clear of the lettering.
thread_local! {
    static FOCUS: std::cell::RefCell<std::collections::VecDeque<((u64, u64), f32)>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
    static FOCUS_BY_ART: std::cell::RefCell<std::collections::VecDeque<(u64, f32)>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

pub(crate) fn art_key(game: &Game) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut key = DefaultHasher::new();
    (&game.id, game.art_revision).hash(&mut key);
    key.finish()
}

fn keep<K: PartialEq>(
    cache: &mut std::collections::VecDeque<(K, f32)>,
    key: K,
    x: f32,
    room: usize,
) {
    if let Some(entry) = cache.iter_mut().find(|(k, _)| *k == key) {
        entry.1 = x;
        return;
    }
    if cache.len() == room {
        cache.pop_front();
    }
    cache.push_back((key, x));
}

fn focal_point(img: &Image, art: Option<u64>) -> f32 {
    let key = img.pixels().signature();
    let framed = art.and_then(|art| {
        FOCUS_BY_ART.with(|cache| {
            let cache = cache.borrow();
            cache.iter().find(|(k, _)| *k == art).map(|(_, x)| *x)
        })
    });
    let seen = || {
        FOCUS.with(|cache| {
            let cache = cache.borrow();
            cache.iter().find(|(k, _)| *k == key).map(|(_, x)| *x)
        })
    };
    let measured = || {
        img.mip_level_for([112.0, 36.0])
            .and_then(|level| img.with_mip(level, contrast_center))
    };
    let Some(x) = framed.or_else(seen).or_else(measured) else {
        return 0.5;
    };
    FOCUS.with(|cache| keep(&mut cache.borrow_mut(), key, x, 32));
    if let Some(art) = art {
        FOCUS_BY_ART.with(|cache| keep(&mut cache.borrow_mut(), art, x, 64));
    }
    x
}

fn contrast_center(w: u32, h: u32, data: &[u8]) -> f32 {
    let stride = w as usize * 4;
    let luma =
        |i: usize| (u32::from(data[i]) + 2 * u32::from(data[i + 1]) + u32::from(data[i + 2])) / 4;
    let mut energy = [0_u32; 32];
    for y in (1..h * 4 / 5).step_by((h as usize / 48).max(1)) {
        for x in (1..w).step_by((w as usize / 128).max(1)) {
            let i = y as usize * stride + x as usize * 4;
            let value = luma(i);
            energy[(32 * x / w) as usize] +=
                value.abs_diff(luma(i - 4)) + value.abs_diff(luma(i - stride));
        }
    }
    let mut weighted = 0.0;
    let mut total = 0.0;
    for (i, band) in energy.windows(3).enumerate() {
        let weight = (band.iter().sum::<u32>() as f32).powi(3);
        weighted += weight * (i as f32 + 1.5);
        total += weight;
    }
    if total > 0.0 {
        (weighted / (total * 32.0)).clamp(0.32, 0.82)
    } else {
        0.5
    }
}

pub(crate) fn wide_art(
    img: &Image,
    [iw, ih]: [u32; 2],
    (w, h): (f32, f32),
    target: f32,
    art: Option<u64>,
) -> El {
    let drawn_w = h * iw as f32 / ih as f32;
    let anchor = if drawn_w > w {
        ((focal_point(img, art) * drawn_w - w * target) / (drawn_w - w)).clamp(0.0, 1.0)
    } else {
        0.5
    };
    el().size(w, h)
        .pixels_fit(img.pixels(), SurfaceFit::Fill)
        .surface_anchor_fraction(anchor, 0.4)
}

#[derive(Clone, Default)]
pub(crate) struct StageArt {
    current: Option<(String, Image)>,
    previous: Option<Image>,
    since: f64,
}

impl std::fmt::Debug for StageArt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StageArt")
            .field("current", &self.current.as_ref().map(|(id, _)| id))
            .field("previous", &self.previous.is_some())
            .finish()
    }
}

const STAGE_UNDER_SECS: f64 = 1.0;

fn fills(img: &Image) -> bool {
    img.size().is_some_and(|[w, h]| w as f32 > h as f32 * 1.2)
}

/// The last picture stays up while the selected game's own art is on its way, so a switch never
/// flashes black. When nothing is coming (no art, or it failed), another game's picture must not
/// stand in for this one.
fn held(
    s: &AppState,
    id: &str,
    full: Option<&Image>,
    loading: bool,
) -> (Option<(String, Image)>, Option<Image>) {
    let mut art = s.lib.stage_art.borrow_mut();
    let now = s.clock_secs_now();
    match full {
        None if !loading && art.current.as_ref().is_some_and(|(shown, _)| shown != id) => {
            art.current = None;
            art.previous = None;
        }
        Some(img)
            if art.current.as_ref().is_none_or(|(_, shown)| {
                shown.pixels().signature() != img.pixels().signature()
            }) =>
        {
            art.previous = art.current.take().map(|(_, shown)| shown);
            art.current = Some((id.to_owned(), img.clone()));
            art.since = now;
        }
        _ if now - art.since > STAGE_UNDER_SECS => art.previous = None,
        _ => {}
    }
    (art.current.clone(), art.previous.clone())
}

fn picture(img: &Image, width: f32, h: f32, art: Option<u64>) -> Option<El> {
    let [iw, ih] = img.size()?;
    Some(if fills(img) {
        wide_art(img, [iw, ih], (width, h), STAGE_SUBJECT_X, art).absolute(0.0, 0.0)
    } else {
        // A portrait has no safe full-width crop. Keep it whole in the right half.
        el().absolute(width * 0.54, h * 0.11)
            .size(width * 0.40, h * 0.62)
            .pixels_fit(img.pixels(), SurfaceFit::Fit)
    })
}

fn backdrop(
    shown: Option<&(String, Image)>,
    under: Option<&Image>,
    preview: Option<&Image>,
    (w, h): (f32, f32),
    framing: u64,
) -> El {
    let width = w * HERO_SHARE;
    let mut art = el()
        .key("typecast-scene")
        .absolute(w - width, 0.0)
        .size(width, h)
        .clip_rounded(0.0)
        .inert()
        .a11y_hidden();
    let covered = shown.is_some_and(|(_, img)| fills(img));
    for (key, layer, shared) in [
        ("typecast-under", under.filter(|_| covered), None),
        ("typecast-preview", preview, Some(framing)),
    ] {
        if let Some(layer) = layer.and_then(|img| picture(img, width, h, shared)) {
            art = art.child(layer.key(key));
        }
    }
    if let Some((id, img)) = shown
        && let Some(layer) = picture(img, width, h, Some(framing))
    {
        art = art.child(exo_kit::image_fade_in(
            el().key(format!("typecast-hero-{id}"))
                .absolute(0.0, 0.0)
                .size(width, h)
                .child(layer),
        ));
    }
    art.child(el().w_full().h_full().linear_gradient(
        std::f32::consts::FRAC_PI_2,
        [
            (0.0, BG.alpha(0.82)),
            (0.30, BG.alpha(0.46)),
            (0.58, TRANSPARENT),
        ],
    ))
    .child(el().absolute(0.0, 0.0).size(width, h).linear_gradient(
        std::f32::consts::PI,
        [
            (0.0, BG.alpha(0.5)),
            (0.14, TRANSPARENT),
            (0.56, TRANSPARENT),
            (0.82, BG.alpha(0.6)),
            (1.0, BG.alpha(0.8)),
        ],
    ))
}

fn eyebrow(s: &AppState, game: &Game) -> String {
    let Some(rec) = details_for(s, game) else {
        return String::new();
    };
    let year = rec.release_date.as_deref().and_then(release_year);
    [
        rec.developer.as_deref().map(lead_studio),
        rec.genres.first().map(String::as_str),
        year.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .filter(|v| !v.is_empty())
    .collect::<Vec<_>>()
    .join("   ·   ")
}

fn lead_studio(names: &str) -> &str {
    names.split(", ").next().unwrap_or(names)
}

fn still(game: &Game, current: bool, width: f32, height: f32, image: Option<Image>) -> El {
    const TILE_INSET: f32 = 5.0;
    let gid = game.id.clone();
    let ctx = gid.clone();
    let hid = gid.clone();
    let missing = image.is_none();
    let art = match image {
        Some(img) => crate::library_look::cover_face(img.pixels(), img.size(), (width, height)),
        None => missing_art_face(&game.title, true).fill(FG.alpha(0.055)),
    };
    let (enter, exit) = hover_mark_anim();
    let mut tile = el()
        .key(format!("typecast-card-{gid}"))
        .role("button")
        .label(if current {
            format!("{} · Game details", game.title)
        } else {
            game.title.clone()
        })
        .focusable(true)
        .cursor(Cursor::Pointer)
        .help(game.title.clone())
        .center()
        .size(width + TILE_INSET * 2.0, height + TILE_INSET * 2.0)
        .radius(6.0 + TILE_INSET)
        .children(current.then(|| {
            let ring = el()
                .key("typecast-active-ring")
                .absolute(0.0, 0.0)
                .size(width + 2.0 * TILE_INSET, height + 2.0 * TILE_INSET)
                .inert()
                .radius(6.0 + TILE_INSET)
                .border(2.0, FG);
            if exo_kit::motion_reduced() {
                ring
            } else {
                ring.transition(rune::Transition::opacity().springs(rune::SpringPair::new(
                    exo_kit::MOTION_FAST,
                    exo_kit::MOTION_FAST,
                )))
            }
        }))
        .hover_group()
        .hover_motion(enter, exit)
        .on_hover(move |s: &mut AppState| {
            if s.lib.stage_warm_id.as_deref() != Some(hid.as_str()) {
                s.lib.stage_warm_id = Some(hid.clone());
            }
        });
    if !current && !exo_kit::motion_reduced() {
        tile = tile.hover_scale(1.03);
    }
    let mut face = art
        .size(width, height)
        .radius(5.0)
        .clip_rounded(5.0)
        .inert()
        .a11y_hidden()
        .group_opacity(if current { 1.0 } else { 0.78 }, 1.0);
    if missing {
        face = face.fill(FG.alpha(0.055));
    }
    let tile = tile
        .child(face)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if current {
                s.select_game_in_library(&gid, Some(tx));
            } else {
                s.select_game_in_library_deferred(&gid, Some(tx));
                s.settle_pane_art();
            }
        })
        .on_secondary_press(move |s: &mut AppState, p, _| {
            s.open_context_menu(ContextMenuTarget::GameCard(ctx.clone()), p.x, p.y);
        })
        .press_on_return();
    exo_kit::focus_rings_at(tile, 6.0 + TILE_INSET, 2.0)
}

fn strip(s: &AppState, snap: &LibrarySnapshot, bottom: f32, h: f32, scale: f32) -> El {
    let (w, _) = viewport(s);
    let games = &snap.landing_indices;
    let count = dock_count(s, games.len());
    let selected = position(s, snap);
    let gap = dock_gap(w);
    let button = CONTROL_H_HERO;
    let pad = SPACE_12;
    let room = w * 0.92 - dock_fixed(w, count);
    let width = (room / count as f32).min(h * COVER_ASPECT);
    let h = width / COVER_ASPECT;
    let span = dock_fixed(w, count) + width * count as f32;
    let y = bottom - h - 10.0 - pad;
    let start = selected.saturating_sub(3).min(games.len() - count);
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut version = DefaultHasher::new();
    (
        w.to_bits(),
        y.to_bits(),
        h.to_bits(),
        scale.to_bits(),
        exo_kit::text_scale().to_bits(),
    )
        .hash(&mut version);
    let mut frames = Vec::with_capacity(count);
    for slot in 0..count {
        let pos = (start + slot) % games.len();
        let game = &s.games[games[pos]];
        let current = pos == selected;
        let img = s.cover_image_sized(game, h, scale).filter(ready);
        let signature = img.as_ref().map(|i| i.pixels().signature());
        (&game.id, &game.title, current, signature).hash(&mut version);
        frames.push((game, current, width, img));
    }
    rune::memo("typecast-strip", version.finish(), || {
        let prev = IconBtn::plain(
            "typecast-prev",
            "Previous game",
            icon_chevron_left(24.0, FG),
        )
        .size_px(button)
        .icon_size(24.0)
        .ground(Ground::Glass)
        .disabled(count <= 1)
        .on_press_tx(|s, tx| step_immediate(s, -1, tx));
        let next = IconBtn::plain("typecast-next", "Next game", icon_chevron_right(24.0, FG))
            .size_px(button)
            .icon_size(24.0)
            .ground(Ground::Glass)
            .disabled(count <= 1)
            .on_press_tx(|s, tx| step_immediate(s, 1, tx));
        let all = exo_kit::Btn::plain("home-all-games", "All games")
            .hero()
            .icon(icon_grid(18.0, FG))
            .ground(Ground::Glass)
            .keys("Ctrl+A")
            .on_press(|s: &mut AppState| s.open_all_games())
            .w(all_games_width());
        let dock = row()
            .key("typecast-strip")
            .instant_changes()
            .role("group")
            .label("Games")
            .size(span, h + 10.0 + pad * 2.0)
            .gap(gap)
            .center();
        material(
            dock,
            Material::Bar.shaped(Shape::Radius(DOCK_RADIUS)),
            Ground::Art,
        )
        .absolute((w - span) * 0.5, y - pad)
        .child(prev)
        .children(
            frames
                .into_iter()
                .map(|(game, current, tile_w, image)| still(game, current, tile_w, h, image)),
        )
        .child(next)
        .child(all)
    })
}

fn head_gap(height: f32) -> f32 {
    (height * 0.032).clamp(SPACE_12, 42.0)
}

struct Head {
    meta: El,
    title: El,
    actions: El,
    detail: Option<El>,
    gap: f32,
    line: f32,
    title_line: f32,
    control: f32,
    foot: f32,
}

fn art_control(button: El) -> El {
    let (enter, exit) = hover_mark_anim();
    let button = material(button, Material::Control, Ground::Art)
        .hover_motion(enter, exit)
        .press_motion(enter, exit)
        .motion(exo_kit::MOTION_FAST);
    if exo_kit::glass::liquid() || exo_kit::glass::solid_fallback() {
        button.hover(TRANSPARENT)
    } else {
        button
            .hover(exo_kit::glass_hover_fill())
            .press(exo_kit::selected_dim_pressed())
            .press_color(FG)
    }
}

enum HeadLayout {
    Stage { room: f32 },
    Album { width: f32 },
}

fn head(s: &AppState, game: &Game, base: &Game, layout: HeadLayout) -> Head {
    let (w, h) = viewport(s);
    let span = w.min(h * 1.8);
    let ramp = (span / 1280.0).clamp(1.0, 1.43);
    let user_scale = exo_kit::text_scale();
    let _text_scale = exo_kit::TextScaleScope::enter(user_scale * ramp);
    let control = ramp * (CONTROL_H_HERO + 2.0);
    let by = type_body_on_art();
    let gap = head_gap(h);
    let (primary, detail) = crate::game_page_v2::featured_control(s, game);
    let foot = detail
        .as_ref()
        .map_or(0.0, |_| SPACE_8 + type_detail().line_px());
    let (lines, title_factor) = match layout {
        HeadLayout::Stage { .. } => (3, 1.15),
        HeadLayout::Album { .. } => (1, 0.82),
    };
    let title_scale = (span / 1920.0).clamp(0.8, 1.35) * title_factor;
    let title_style = {
        let _scope = exo_kit::TextScaleScope::enter(user_scale * title_scale);
        let style = exo_kit::type_home_title(w);
        if let HeadLayout::Stage { room } = layout {
            let available = room - by.line_px() - control - foot - gap * 1.5 - exo_kit::SPACE_4;
            let limit = (available / lines as f32).floor().max(SPACE_24);
            let fit = (limit / style.line_px()).min(1.0);
            rune::TextStyle {
                size: style.size * fit,
                line_height: style.line_px() * fit,
                tracking: style.tracking * fit,
                ..style
            }
        } else {
            style
        }
    };
    let title_line = title_style.line_px();
    let title = text(game.title.clone())
        .key("typecast-title")
        .font(title_style)
        .color(FG)
        .wrap_anywhere()
        .max_lines(lines);
    let id = base.id.clone();
    let details = exo_kit::Btn::quiet("typecast-details", "Details")
        .aria_label("Game details")
        .hero()
        .icon(exo_kit::icon_info(scaled(18.0).clamp(16.0, 24.0), FG))
        .ground(Ground::Art)
        .pad_x(scaled(exo_kit::SPACE_16))
        .on_press_tx(move |s: &mut AppState, tx| s.select_game_in_library(&id, Some(tx)))
        .h(control);
    let details = art_control(details);
    let details = if exo_kit::glass::liquid() && !exo_kit::motion_reduced() {
        details
            .hover_scale(1.019)
            .hover_motion(exo_kit::MOTION_FAST, exo_kit::MOTION_FAST)
    } else {
        details
    };
    let minutes = base.playtime_minutes;
    let playtime = if base.playtime_kind == exo_rpc::PlaytimeKind::Exact
        && minutes > 60
        && !minutes.is_multiple_of(60)
    {
        Some(format!("{}h {}m played", minutes / 60, minutes % 60))
    } else {
        playtime_label(minutes, base.playtime_kind)
    };
    let store = game.store_display();
    let labels = playtime
        .into_iter()
        .chain((!store.is_empty() && store != "Store").then(|| store.to_owned()));
    let mut actions = row()
        .key("typecast-actions")
        .h(control)
        .center_y()
        .gap(scaled(SPACE_12))
        .child(primary.h(control).min_w(142.0 * ramp))
        .child(details);
    if matches!(layout, HeadLayout::Stage { .. }) {
        let _ground = exo_kit::GroundScope::enter(Ground::Art);
        actions = actions.children(crate::library::library_refresh_status(s).map(|button| {
            let button = if s.lib.refresh_all_active {
                button
            } else {
                button.px(scaled(SPACE_12))
            };
            art_control(button)
        }));
    }
    let mut byline = eyebrow(s, game);
    let mut facts = labels.peekable();
    if matches!(layout, HeadLayout::Album { width } if width < scaled(600.0)) {
        for value in facts {
            if !byline.is_empty() {
                byline.push_str("   ·   ");
            }
            byline.push_str(&value);
        }
    } else if facts.peek().is_some() {
        actions = actions
            .child(
                el().w(1.0)
                    .h(36.0 * ramp)
                    .mx(scaled(SPACE_8))
                    .fill(FG.alpha(0.23)),
            )
            .child(col().max_w(w * 0.26).children(facts.map(|value| {
                text(value)
                    .font(type_detail())
                    .color(FG.alpha(0.89))
                    .truncate()
            })));
    }
    let line = by.line_px();
    let meta = text(byline)
        .key("typecast-meta")
        .h(line)
        .font(by)
        .color(FG)
        .truncate();
    let detail = detail.map(|value| {
        text(value)
            .key("typecast-status")
            .role("status")
            .font(type_detail())
            .mt(SPACE_8)
            .truncate()
            .color(FG)
    });
    Head {
        meta,
        title,
        actions,
        detail,
        gap,
        line,
        title_line,
        control,
        foot,
    }
}

fn bottom_inset(s: &AppState, h: f32) -> f32 {
    let bottom = (h * 0.043).clamp(22.0, 66.0);
    if s.gamepad_connected {
        bottom.max(crate::gamepad::BAR_ROOM_INSET + SPACE_16)
    } else {
        bottom
    }
}

pub(crate) fn view(s: &AppState, snap: &LibrarySnapshot, base: &Game, scale: f32) -> El {
    match s.library_layout() {
        LibraryLayout::Stage => stage(s, snap, base, scale),
        LibraryLayout::Album => album(s, snap, base, scale),
    }
}

fn warm_nearby(s: &AppState, snap: &LibrarySnapshot, scale: f32) {
    let games = &snap.landing_indices;
    let (len, at, width) = (games.len(), position(s, snap), hero_width(s));
    let hovered = s
        .lib
        .stage_warm_id
        .as_deref()
        .and_then(|id| s.games.iter().position(|g| g.id == id));
    let reach_fwd = dock_count(s, len).min(4);
    let reach_back = 2.min(len.saturating_sub(1));
    let mut near = Vec::with_capacity(reach_fwd + reach_back);
    for dist in 1..=reach_fwd {
        if dist < len {
            near.push(games[(at + dist) % len]);
        }
    }
    for dist in 1..=reach_back {
        let back = len.saturating_sub(dist);
        if back > 0 && back < len {
            let idx = games[(at + back) % len];
            if !near.contains(&idx) {
                near.push(idx);
            }
        }
    }
    // A neighbour that is already warm is asked for again on every build, room or not: the
    // pictures a view asks for are the ones a rest on screen keeps.
    for i in hovered.into_iter().chain(near) {
        let dim = crate::image_cache::bucket_dim(width);
        let game = s.active_game_view(&s.games[i]);
        let _ = if s.images.borrow().has_room_to_warm("hero:", dim, scale) {
            s.hero_image_sized(&game, width, scale)
        } else {
            s.hero_image_cached(&game, width, scale)
        };
    }
}

fn stage(s: &AppState, snap: &LibrarySnapshot, base: &Game, scale: f32) -> El {
    let game = s.active_game_view(base);
    let (w, h) = viewport(s);
    let art_pending = s.lib.pane_art_pending_id.as_deref() == Some(base.id.as_str());
    // The decoder can finish a frame before the GPU upload. Keep a shelf-sized
    // preview under the new texture through that handoff, including on resize.
    let full = if art_pending {
        None
    } else {
        s.hero_image_sized(&game, hero_width(s), scale)
    };
    if let Some(img) = &full
        && !img.is_resident()
        && img.size().is_none_or(|[w, h]| w.max(h) > 256)
    {
        img.warm();
    }
    let loading = art_pending
        || s.hero_art_downloading(&game)
        || full
            .as_ref()
            .is_some_and(|img| img.error().is_none() && !img.is_ready());
    let full = full.filter(ready);
    let settled = full.is_some();
    let (shown, under) = held(s, &base.id, full.as_ref(), loading);
    // Until the first picture is on the GPU there is nothing sharp to hold, so the
    // shelf-sized preview stands in. After that the last picture stays up instead.
    let preview = if shown.as_ref().is_some_and(|(_, img)| img.is_resident()) || under.is_some() {
        None
    } else {
        s.hero_image_sized(&game, 192.0, 1.0)
            .filter(ready)
            .or_else(|| s.cached_banner_preview(&game))
            .filter(|small| {
                shown
                    .as_ref()
                    .is_none_or(|(_, big)| big.pixels().signature() != small.pixels().signature())
            })
    };
    if settled {
        warm_nearby(s, snap, scale);
    }
    let thumb_h = dock_thumb_h(h);
    let strip_bottom = h - bottom_inset(s, h);
    let strip_y = strip_bottom - thumb_h - 10.0 - SPACE_12 * 2.0;
    let top = TOP_BAR_ROOM_INSET;
    let gap = head_gap(h);
    let head_room = strip_y - top - gap * 1.6;
    let head = head(s, &game, base, HeadLayout::Stage { room: head_room });
    let info = col()
        .key("typecast-info")
        .absolute(w * 0.05, top)
        .items_start()
        .justify_end()
        .w(w * 0.85)
        .h(head_room.max(head.line))
        .child(head.meta.w(w * 0.49))
        .child(head.title.w((w * 0.6).min(h * 1.2)).mt(gap * 0.5))
        .child(head.actions.mt(gap))
        .children(head.detail.map(|line| line.w(w * 0.65)));
    el().key("library-home")
        .instant_changes()
        .role("main")
        .w_full()
        .h_full()
        .fill(BG)
        .clip_rounded(0.0)
        .child(backdrop(
            shown.as_ref(),
            under.as_ref(),
            preview.as_ref(),
            (w, h),
            art_key(&game),
        ))
        .child(exo_kit::glass::frame_capture())
        .child(info)
        .child(strip(s, snap, strip_bottom, thumb_h, scale))
}

#[derive(Clone, Copy)]
struct AlbumColumns {
    played: Option<f32>,
    last: Option<f32>,
}

fn album_row(
    s: &AppState,
    game: &Game,
    current: bool,
    h: f32,
    scale: f32,
    columns: AlbumColumns,
) -> El {
    let gid = game.id.clone();
    let ctx = gid.clone();
    let thumb_h = h - SPACE_12;
    let thumb_w = thumb_h * COVER_ASPECT;
    let art = match s.cover_image_sized(game, thumb_h, scale).filter(ready) {
        Some(img) => crate::library_look::cover_face(img.pixels(), img.size(), (thumb_w, thumb_h)),
        None => missing_art_face(&game.title, true),
    };
    let figure = |value: String, width: f32| {
        row().w(width).justify_end().child(
            text(value)
                .font(exo_kit::type_tabular(type_detail()))
                .color(if current { FG } else { exo_kit::fg_secondary() })
                .truncate(),
        )
    };
    let (enter, exit) = hover_mark_anim();
    let tile = row()
        .key(format!("typecast-card-{gid}"))
        .role("button")
        .label(if current {
            format!("{} · Game details", game.title)
        } else {
            game.title.clone()
        })
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .h(h)
        .px(SPACE_12)
        .gap(scaled(SPACE_12))
        .center_y()
        .radius(ALBUM_ROW_RADIUS)
        .fill(if current {
            exo_kit::selected_row_fill()
        } else {
            TRANSPARENT
        })
        .hover(if current {
            exo_kit::selected_dim_hover()
        } else {
            exo_kit::hover_fill()
        })
        .press(if current {
            exo_kit::selected_dim_pressed()
        } else {
            exo_kit::pressed_fill()
        })
        .hover_motion(enter, exit)
        .press_motion(enter, exit)
        .motion(exo_kit::MOTION_FAST)
        .child(
            art.size(thumb_w, thumb_h)
                .radius(4.0)
                .clip_rounded(4.0)
                .inert()
                .a11y_hidden(),
        )
        .child(
            text(game.title.clone())
                .font(exo_kit::type_row_title())
                .color(FG)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children(columns.played.map(|width| {
            let value = playtime_label(game.playtime_minutes, game.playtime_kind)
                .map(|label| label.trim_end_matches(" played").to_owned())
                .unwrap_or_default();
            figure(value, width)
        }))
        .children(columns.last.map(|width| {
            let value =
                crate::game_actions::format_relative_last_played(game.last_played_utc.as_deref())
                    .unwrap_or_default();
            figure(value, width)
        }))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if current {
                s.select_game_in_library(&gid, Some(tx));
            } else {
                s.select_game_in_library_deferred(&gid, Some(tx));
                s.settle_pane_art();
            }
        })
        .on_secondary_press(move |s: &mut AppState, p, _| {
            s.open_context_menu(ContextMenuTarget::GameCard(ctx.clone()), p.x, p.y);
        })
        .press_on_return();
    exo_kit::focus_rings_at(tile, ALBUM_ROW_RADIUS, 2.0)
}

fn cover_tint(pixels: &rune::Pixels) -> Option<rune::Color> {
    use rune::image::CopyPixels;
    type Sample = ((u64, u64), rune::Color);
    thread_local! {
        static LAST: std::cell::Cell<Option<Sample>> = const { std::cell::Cell::new(None) };
    }
    let key = pixels.signature();
    if let Some((_, color)) = LAST.get().filter(|(prev, _)| *prev == key) {
        return Some(color);
    }
    let color = pixels
        .with_copy_pixels(|data| {
            let (width, height, rgba) = match data {
                CopyPixels::Straight {
                    width,
                    height,
                    bytes,
                } => (width, height, bytes),
                CopyPixels::PremulMip0 {
                    width,
                    height,
                    bytes,
                } => (width, height, std::borrow::Cow::Borrowed(bytes)),
            };
            let (w, h) = (width as usize, height as usize);
            if w == 0 || h == 0 {
                return None;
            }
            let mut sum = [0u32; 3];
            let mut total = 0u32;
            for row in 0..8 {
                let y = (2 * row + 1) * h / 16;
                for col in 0..8 {
                    let x = (2 * col + 1) * w / 16;
                    let i = (y * w + x) * 4;
                    let (r, g, b) = (rgba[i], rgba[i + 1], rgba[i + 2]);
                    let span = r.max(g).max(b) - r.min(g).min(b);
                    let weight = (32 + u32::from(span)) * u32::from(rgba[i + 3]);
                    total += weight;
                    for (channel, value) in sum.iter_mut().zip([r, g, b]) {
                        *channel += weight * u32::from(value);
                    }
                }
            }
            (total != 0).then(|| {
                let [r, g, b] = sum.map(|channel| (channel / total) as u8);
                rune::Color::srgb_u8(r, g, b)
            })
        })
        .flatten()?;
    LAST.set(Some((key, color)));
    Some(color)
}

fn album(s: &AppState, snap: &LibrarySnapshot, base: &Game, scale: f32) -> El {
    let game = s.active_game_view(base);
    let (w, h) = viewport(s);
    let top = TOP_BAR_ROOM_INSET + (h * 0.03).clamp(SPACE_8, SPACE_48);
    let room = h - top - bottom_inset(s, h) - (h * 0.02).clamp(0.0, SPACE_32);
    let cover_h = room.min(w * 0.3 / COVER_ASPECT);
    let cover_w = cover_h * COVER_ASPECT;
    let gutter = (w * 0.045).clamp(SPACE_24, SPACE_96);
    let text_w = (w * 0.86 - cover_w - gutter).min(cover_w * 2.1);
    let x = (w - cover_w - gutter - text_w) * 0.5;
    let y = top + (room - cover_h) * 0.5;
    let full = s.cover_image_sized(&game, cover_h, scale).filter(ready);
    let small = s.cover_image_sized(&game, 192.0, 1.0).filter(ready);
    let wash = small
        .as_ref()
        .or(full.as_ref())
        .and_then(|img| cover_tint(img.pixels()))
        .map(|tint| {
            let radius = (cover_h * 0.92).min(w * 0.46);
            let center = x + cover_w * 0.5;
            let width = (center + radius).min(w);
            el().key("typecast-scene")
                .absolute(0.0, 0.0)
                .size(width, h)
                .inert()
                .a11y_hidden()
                .radial_gradient(
                    [center / width, (y + cover_h * 0.5) / h],
                    radius,
                    [
                        (0.0, tint.alpha(0.22)),
                        (0.4, tint.alpha(0.15)),
                        (0.78, tint.alpha(0.025)),
                        (1.0, tint.alpha(0.0)),
                    ],
                )
        });
    let id = base.id.clone();
    let face = match full.as_ref().or(small.as_ref()) {
        Some(img) => crate::library_look::cover_face(img.pixels(), img.size(), (cover_w, cover_h)),
        None => missing_art_face(&game.title, true),
    };
    let cover = exo_kit::focus_rings_at(
        face.key("typecast-cover")
            .role("button")
            .label(format!("{} · Game details", game.title))
            .focusable(true)
            .cursor(Cursor::Pointer)
            .absolute(x, y)
            .size(cover_w, cover_h)
            .radius(ALBUM_COVER_RADIUS)
            .clip_rounded(ALBUM_COVER_RADIUS)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.select_game_in_library(&id, Some(tx));
            })
            .press_on_return(),
        ALBUM_COVER_RADIUS,
        2.0,
    );
    let ramp = (w.min(h * 1.8) / 1280.0).clamp(1.0, 1.43);
    let head = head(s, &game, base, HeadLayout::Album { width: text_w });
    let gap = head.gap;
    let head_h = head.line + gap * 0.4 + head.title_line + gap * 0.8 + head.control + head.foot;
    let _scope = exo_kit::TextScaleScope::enter(exo_kit::text_scale() * ramp);
    let row_h = scaled(52.0);
    let label_h = exo_kit::type_tag().line_px() + SPACE_8;
    let all_h = CONTROL_H_HERO;
    let games = &snap.landing_indices;
    let list_room = cover_h - head_h - gap * 1.2 - label_h - all_h - SPACE_8;
    let count = ((list_room / row_h).floor().max(1.0) as usize)
        .min(STRIP_COUNT)
        .min(games.len());
    let selected = position(s, snap);
    let start = selected
        .saturating_sub(count.saturating_sub(1) / 2)
        .min(games.len() - count);
    let visible = &games[start..start + count];
    let available = text_w - (row_h - SPACE_12) * COVER_ASPECT - SPACE_24 - scaled(156.0);
    let played = (available >= scaled(108.0)
        && visible.iter().any(|&idx| s.games[idx].playtime_minutes > 0))
    .then(|| scaled(96.0));
    let last = (available - played.map_or(0.0, |w| w + scaled(SPACE_12)) >= scaled(140.0)
        && visible.iter().any(|&idx| {
            s.games[idx]
                .last_played_utc
                .as_deref()
                .is_some_and(|v| !v.is_empty())
        }))
    .then(|| scaled(128.0));
    let columns = AlbumColumns { played, last };
    let column = |key: &'static str, label: &'static str, width: f32| {
        row().key(key).w(width).justify_end().child(
            text(label)
                .font(exo_kit::type_tag())
                .color(exo_kit::fg_tertiary()),
        )
    };
    let labels = row()
        .h(label_h)
        .w_full()
        .px(SPACE_12)
        .gap(scaled(SPACE_12))
        .child(
            text("Recent")
                .font(exo_kit::type_tag())
                .color(exo_kit::fg_tertiary())
                .grow(1.0),
        )
        .children(played.map(|w| column("album-played", "Played", w)))
        .children(last.map(|w| column("album-last-played", "Last played", w)));
    let total = snap.library_indices.len();
    let all = exo_kit::Btn::quiet("home-all-games", format!("All games  {total}"))
        .icon(icon_grid(18.0, FG))
        .aria_label("All games")
        .on_press(|s: &mut AppState| s.open_all_games());
    let list = col()
        .key("typecast-strip")
        .instant_changes()
        .role("group")
        .label("Games")
        .w_full()
        .child(labels)
        .children((start..start + count).map(|pos| {
            let game = &s.games[games[pos]];
            album_row(s, game, pos == selected, row_h, scale, columns)
        }))
        .child(
            row()
                .h(all_h)
                .mt(SPACE_8)
                .gap(scaled(SPACE_24))
                .center_y()
                .child(all)
                .children(crate::library::library_refresh_status(s)),
        );
    let info = col()
        .key("typecast-info")
        .absolute(x + cover_w + gutter, y)
        .items_start()
        .w(text_w)
        .h(cover_h)
        .child(head.meta.w(text_w))
        .child(head.title.w(text_w).mt(gap * 0.4))
        .child(head.actions.mt(gap * 0.8))
        .children(head.detail.map(|line| line.w(text_w)))
        .child(list.mt(gap * 1.2));
    el().key("library-home")
        .instant_changes()
        .role("main")
        .w_full()
        .h_full()
        .fill(BG)
        .clip_rounded(0.0)
        .children(wash)
        .child(exo_kit::glass::frame_capture())
        .child(cover)
        .child(info)
}
