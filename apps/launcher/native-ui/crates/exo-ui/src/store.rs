use crate::state::{AppState, LogoArt};
use crate::store_page::{AboutBlock, OwnedGameLookup, friendly_store_error, parse_about_blocks};
use exo_kit::{
    Ambient, AmbientHero, AmbientLayer, BACK_PILL_TOP, BG, Btn, CAPSULE_MIN_W, CAPSULE_RATIO,
    COLUMN_GAP, CONTROL_GAP, CONTROL_H, COVER_RATIO, CoverTile, FG, GRID_GAP_X, Ground,
    GroundScope, HERO_COPY_MAX_W, HeroHeight, HeroStage, IconBtn, ListRow, MOTION_IN, MOTION_OUT,
    Material, NAV_PILL_H, PAGE_BOTTOM, PAGE_X, PRIMARY_FG, PRIMARY_STORE_PAD_X, RADIUS_COVER,
    RADIUS_PILL, RADIUS_SMALL, RADIUS_TAG, ROW_ART_W, SEARCH_FIELD_W, SECTION_GAP, SHELF_EDGE_FADE,
    SHELF_PAGE_FADE, ToolPill, back_icon, bad, cover_min_w, discount_tag, fg_on_art,
    fg_on_art_body, fg_secondary, fg_tertiary, fill_columns, focus_rings, focus_within_rings,
    hairline, head_link, hover_fill, icon_check, icon_chevron_left, icon_chevron_right, icon_close,
    icon_heart, icon_heart_outline, icon_refresh, icon_search, material, on_art_fill, pager,
    placeholder_fill, scaled, section_head, track_room, type_body, type_control, type_detail,
    type_page_title, type_page_title_compact, type_row_title, type_section, type_tag, type_title,
    was_price, was_price_on_art,
};
use exo_rpc::{StoreArt, StoreOffer, StoreTile, types::format_cents};
use rune::{
    Align, Cursor, El, Key, ScrollPos, SpringPair, SurfaceFit, TextStyle, Transition, col,
    edit_access, el, row, text, text_input,
};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

const DEALS_SHELF: &str = "specials";
const WISHLIST_ROWS: usize = 3;
const SEARCH_MIN_CARD_W: f32 = 260.0;
const TWO_COLUMN_MIN_W: f32 = 900.0;
const WISHLIST_MIN_W: f32 = 392.0;
const WISHLIST_COLUMNS_MIN_W: f32 = 1100.0;
const TITLE_WIDTH_FACTOR: f32 = 2.4;
const ROOMY_COVER_W: f32 = 180.0;
const SHELF_ARROW: f32 = 26.0;

pub fn dedupe_tiles(items: &[StoreTile]) -> Vec<StoreTile> {
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for tile in items {
        if tile.app_id.is_empty() || seen.insert(tile.app_id.as_str()) {
            out.push(tile.clone());
        }
    }
    out
}

fn review_line(tile: &StoreTile) -> String {
    match (&tile.review, tile.review_percent) {
        (Some(w), Some(p)) if !w.is_empty() => format!("{w} · {p}%"),
        (Some(w), None) if !w.is_empty() => w.clone(),
        (_, Some(p)) => format!("{p}%"),
        _ => String::new(),
    }
}

pub fn hero_when(when: Option<&str>) -> String {
    let Some(w) = when.filter(|s| !s.is_empty()) else {
        return "Coming soon".into();
    };
    let looks_dated = is_short_month_date(w)
        || (w.len() == 4 && w.chars().all(|c| c.is_ascii_digit()))
        || (w.len() == 7
            && w.starts_with('Q')
            && matches!(w.as_bytes()[1], b'1'..=b'4')
            && w.as_bytes()[2] == b' '
            && w[3..].chars().all(|c| c.is_ascii_digit()));
    if looks_dated {
        format!("Coming {w}")
    } else {
        w.to_string()
    }
}

fn is_short_month_date(w: &str) -> bool {
    const MONTHS: [&str; 12] = [
        "Jan ", "Feb ", "Mar ", "Apr ", "May ", "Jun ", "Jul ", "Aug ", "Sep ", "Oct ", "Nov ",
        "Dec ",
    ];
    let Some(rest) = MONTHS.iter().find_map(|m| w.strip_prefix(m)) else {
        return false;
    };
    if rest.len() == 4 && rest.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let mut parts = rest.split(", ");
    let Some(day) = parts.next() else {
        return false;
    };
    if !(1..=2).contains(&day.len()) || !day.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(year) => {
            year.len() == 4 && year.chars().all(|c| c.is_ascii_digit()) && parts.next().is_none()
        }
    }
}

fn best_poster_image(s: &AppState, tile: &StoreTile, scale: f32) -> Option<rune::Image> {
    let mut candidates: Vec<String> = Vec::with_capacity(4);
    if let Some(ref art) = tile.art
        && let Some(ref u) = art.poster
    {
        candidates.push(u.clone());
    }
    candidates.push(StoreArt::steam_url(&tile.app_id, "poster"));
    if let Some(ref art) = tile.art
        && let Some(ref u) = art.header
    {
        candidates.push(u.clone());
    }
    candidates.push(StoreArt::steam_url(&tile.app_id, "header"));
    for u in candidates {
        if let Some(img) = s.remote_image_sized(&u, 360.0, scale) {
            return Some(img);
        }
    }
    None
}

fn best_hero_image(s: &AppState, tile: &StoreTile, scale: f32) -> Option<rune::Image> {
    let mut candidates: Vec<String> = Vec::with_capacity(5);
    if let Some(ref art) = tile.art {
        if let Some(ref u) = art.hero {
            candidates.push(u.clone());
        }
        if let Some(ref u) = art.header {
            candidates.push(u.clone());
        }
        if let Some(ref u) = art.capsule {
            candidates.push(u.clone());
        }
    }
    candidates.push(StoreArt::steam_url(&tile.app_id, "hero"));
    candidates.push(StoreArt::steam_url(&tile.app_id, "header"));
    for u in candidates {
        if let Some(img) = s.remote_image_sized(&u, 1440.0, scale) {
            return Some(img);
        }
    }
    None
}

fn best_capsule_image(s: &AppState, tile: &StoreTile, scale: f32) -> Option<rune::Image> {
    let mut candidates: Vec<String> = Vec::with_capacity(4);
    if let Some(ref art) = tile.art {
        if let Some(ref u) = art.header {
            candidates.push(u.clone());
        }
        if let Some(ref u) = art.capsule {
            candidates.push(u.clone());
        }
    }
    candidates.push(StoreArt::steam_url(&tile.app_id, "header"));
    candidates.push(StoreArt::steam_url(&tile.app_id, "capsule"));
    for u in candidates {
        if let Some(img) = s.remote_image_sized(&u, 480.0, scale) {
            return Some(img);
        }
    }
    None
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Price {
    pub now: Option<String>,
    pub was: Option<String>,
    pub discount: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceSize {
    Tile,
    Row,
    Hero,
    Page,
}

impl Price {
    #[allow(clippy::too_many_arguments)]
    fn read(
        free: bool,
        final_cents: Option<i64>,
        initial: Option<i64>,
        discount: i32,
        currency: Option<&str>,
        price_text: Option<&str>,
        was_text: Option<&str>,
    ) -> Self {
        if free {
            return Self {
                now: Some("Free".into()),
                ..Self::default()
            };
        }
        let clean = price_text.filter(|s| !s.is_empty());
        let has_price = clean.is_some()
            || final_cents.is_some_and(|c| c > 0 || (c == 0 && initial.is_some_and(|i| i > 0)));
        let now = has_price
            .then(|| {
                clean
                    .map(ToString::to_string)
                    .or_else(|| final_cents.map(|c| format_cents(c, currency)))
            })
            .flatten();
        let was = (discount > 0)
            .then(|| {
                was_text
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .or_else(|| {
                        initial
                            .filter(|&v| v > 0)
                            .map(|v| format_cents(v, currency))
                    })
            })
            .flatten();
        Self {
            now,
            was,
            discount: discount.max(0),
        }
    }

    pub fn of_tile(tile: &StoreTile) -> Self {
        Self::read(
            tile.free,
            tile.final_cents.or(tile.final_price),
            tile.initial,
            tile.discount,
            tile.currency.as_deref(),
            tile.price_text.as_deref(),
            tile.was_text.as_deref(),
        )
    }

    pub fn of_offer(offer: &StoreOffer, free: bool) -> Self {
        Self::read(
            free,
            offer.final_cents,
            offer.initial,
            offer.discount,
            offer.currency.as_deref(),
            offer.price_text.as_deref(),
            offer.was_text.as_deref(),
        )
    }

    pub fn is_empty(&self) -> bool {
        self.now.is_none() && self.discount <= 0
    }

    pub fn words(&self) -> String {
        let mut parts = Vec::with_capacity(2);
        if self.discount > 0 {
            parts.push(format!("\u{2212}{}%", self.discount));
        }
        parts.extend(self.now.clone());
        parts.join(" · ")
    }

    pub fn row(&self, size: PriceSize) -> Option<El> {
        if self.is_empty() {
            return None;
        }
        let (font, gap): (TextStyle, f32) = match size {
            PriceSize::Tile | PriceSize::Row => (type_row_title(), 8.0),
            PriceSize::Hero => (type_title(), 10.0),
            PriceSize::Page => (type_page_title_compact(), 10.0),
        };
        let now = self.now.clone().map(|now| text(now).font(font).color(FG));
        Some(
            row()
                .gap(gap)
                .center_y()
                .children((self.discount > 0).then(|| discount_tag(self.discount)))
                .children(now)
                .children(
                    self.was
                        .clone()
                        .filter(|_| size != PriceSize::Row)
                        .map(match size {
                            PriceSize::Hero | PriceSize::Page => was_price_on_art,
                            PriceSize::Tile | PriceSize::Row => was_price,
                        }),
                ),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShelfMetrics {
    pub columns: usize,
    pub card_w: f32,
    pub width: f32,
    pub gap: f32,
}

impl ShelfMetrics {
    pub fn covers(window_w: f32, width: f32) -> Self {
        Self::filled(width, cover_min_w(window_w), GRID_GAP_X)
    }

    pub fn capsules(width: f32) -> Self {
        Self::filled(width, CAPSULE_MIN_W, GRID_GAP_X)
    }

    pub fn filled(width: f32, min_w: f32, gap: f32) -> Self {
        let (columns, card_w) = fill_columns(width, min_w, gap);
        Self {
            columns,
            card_w,
            width,
            gap,
        }
    }

    pub fn stride(self) -> f32 {
        self.card_w + self.gap
    }

    pub fn step(self) -> f32 {
        self.columns as f32 * self.stride()
    }

    pub fn track_w(self, count: usize) -> f32 {
        (count as f32 * self.stride() - self.gap).max(0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelfKind {
    Covers,
    Capsules,
}

pub fn shelf_title(id: &str, title: &str) -> String {
    if id == DEALS_SHELF {
        "Deals".into()
    } else {
        title.to_string()
    }
}

fn split_widths(content: f32) -> (f32, f32) {
    let shared = content - COLUMN_GAP;
    let wish = (shared / 3.0).max(WISHLIST_MIN_W).min(shared * 0.45).ceil();
    (shared - wish, wish)
}

impl AppState {
    pub fn store_content_width(&self) -> f32 {
        (self.store_viewport_width() - PAGE_X * 2.0).max(240.0)
    }

    pub fn store_wishlist_column(&self) -> bool {
        !(self.store_ext.wishlist_loaded && self.store_ext.wishlist.is_empty())
    }

    pub fn store_split_widths(&self) -> Option<(f32, f32)> {
        let content = self.store_content_width();
        let has_deals = self.store_home.as_ref().is_some_and(|h| {
            h.shelves
                .iter()
                .any(|sh| sh.id == DEALS_SHELF && !sh.items.is_empty())
        });
        if content < TWO_COLUMN_MIN_W || !has_deals || !self.store_wishlist_column() {
            return None;
        }
        Some(split_widths(content))
    }

    pub fn store_shelf_metrics(&self, idx: Option<usize>) -> ShelfMetrics {
        let content = self.store_content_width();
        let deals = idx.is_some_and(|i| {
            self.store_home
                .as_ref()
                .and_then(|h| h.shelves.get(i))
                .is_some_and(|sh| sh.id == DEALS_SHELF)
        });
        if deals {
            let width = self
                .store_split_widths()
                .map_or(content, |(deals, _)| deals);
            ShelfMetrics::capsules(width)
        } else {
            ShelfMetrics::covers(self.store_viewport_width(), content)
        }
    }

    pub fn store_searching(&self) -> bool {
        self.store_query.text.trim().len() >= 2
            || self.store_ext.search_pending
            || self.store_search_results.is_some()
            || self.store_ext.search_error.is_some()
    }

    pub fn store_featured(&self) -> Option<(usize, usize, StoreTile)> {
        if self.store_has_page_open() || self.store_searching() || self.store_tab == 1 {
            return None;
        }
        if self.store_ext.see_all.is_some() {
            return None;
        }
        let items = dedupe_tiles(&self.store_home.as_ref()?.hero);
        if items.is_empty() {
            return None;
        }
        let idx = self.store_hero_index % items.len();
        Some((idx, items.len(), items[idx].clone()))
    }

    pub fn store_back_one_level(&mut self) -> bool {
        if self.store_has_page_open() {
            return false;
        }
        if self.store_searching() {
            self.store_clear_search();
        } else if self.store_ext.see_all.is_some() {
            self.store_ext.see_all = None;
        } else if self.store_tab != 0 {
            self.store_tab = 0;
        } else {
            return false;
        }
        true
    }

    pub fn store_show_home(&mut self) {
        self.store_tab = 0;
        self.store_ext.see_all = None;
        self.store_clear_search();
    }

    pub fn store_show_wishlist(&mut self) {
        self.store_clear_search();
        self.store_ext.see_all = None;
        self.store_tab = 1;
        if !self.store_ext.wishlist_loaded {
            self.load_store_wishlist();
        }
    }
}

struct AmbientArt {
    key: String,
    art: Option<rune::Image>,
}

fn game_ambient_art(s: &AppState, scale: f32) -> Option<AmbientArt> {
    let game = s.store_game.as_ref();
    let seed = s.store_ext.seed.as_ref();
    let app_id = game
        .map(|g| g.app_id.clone())
        .or_else(|| seed.map(|t| t.app_id.clone()))?;
    let art = game
        .and_then(|g| g.art.clone())
        .or_else(|| seed.and_then(|t| t.art.clone()));
    let mut tile = StoreTile {
        app_id: app_id.clone(),
        art,
        ..Default::default()
    };
    if let Some(shot) = game.and_then(|g| g.header.clone())
        && tile.art.is_none()
    {
        tile.art = Some(StoreArt {
            header: Some(shot),
            ..Default::default()
        });
    }
    Some(AmbientArt {
        art: best_hero_image(s, &tile, scale),
        key: app_id,
    })
}

fn ambient_art(s: &AppState, scale: f32) -> Option<AmbientArt> {
    if s.store_has_page_open() {
        return game_ambient_art(s, scale);
    }
    let (idx, count, hero) = s.store_featured()?;
    if count > 1
        && let Some(home) = s.store_home.as_ref()
    {
        let items = dedupe_tiles(&home.hero);
        let _ = best_hero_image(s, &items[(idx + 1) % count], scale);
    }
    Some(AmbientArt {
        art: best_hero_image(s, &hero, scale),
        key: hero.app_id,
    })
}

pub fn has_ambient(s: &AppState) -> bool {
    hero_art(s, s.store_ext.last_scale.get()).is_some()
}

pub fn hero_art(s: &AppState, scale: f32) -> Option<rune::Image> {
    ambient_art(s, scale)?.art
}

fn window_height(s: &AppState) -> f32 {
    if s.chrome.window_height > 1.0 {
        s.chrome.window_height
    } else {
        800.0
    }
}

pub fn hero_stage(s: &AppState) -> HeroStage {
    let w = s.store_viewport_width();
    let h = window_height(s);
    if s.store_has_page_open() {
        HeroStage::item(w, h)
    } else {
        HeroStage::featured(w, h)
    }
}

pub fn backdrop(s: &AppState, scale: f32) -> Option<El> {
    let ambient = ambient_art(s, scale).filter(|ambient| ambient.art.is_some())?;
    let item = s.store_has_page_open();
    let haze = Ambient::new(ambient.key, ambient.art.as_ref().map(rune::Image::pixels))
        .layer(AmbientLayer::Haze)
        .darken(if item { 0.66 } else { 0.70 })
        .top_shade(0.45);
    Some(shaded(haze, item).build(window_height(s)))
}

fn shaded(ambient: Ambient<'_>, item: bool) -> Ambient<'_> {
    if item {
        ambient.left_shade(0.72).left_ramp(0.40, 0.35, 0.62)
    } else {
        ambient.left_shade(0.70).left_ramp(0.42, 0.30, 0.64)
    }
}

pub fn ambient_stage(s: &AppState, scale: f32) -> Option<El> {
    let ambient = ambient_art(s, scale)?;
    let item = s.store_has_page_open();
    let stage = hero_stage(s);
    ambient.art.as_ref()?;
    let layer = Ambient::new(ambient.key, ambient.art.as_ref().map(rune::Image::pixels))
        .layer(AmbientLayer::Stage)
        .hero(HeroHeight::Points(stage.art_h))
        .content_from(stage.block_h)
        .top_shade(0.45);
    let layer = if item {
        layer.focus(0.62, 0.40).fade_from(0.45)
    } else {
        layer.focus(0.70, 0.30).fade_from(0.48)
    };
    let flight = s
        .cover_flight_id
        .clone()
        .filter(|flight| item && !flight.starts_with("store:hero:"));
    Some(shaded(layer, item).flight(flight).build(window_height(s)))
}

pub fn control_ground(s: &AppState) -> Ground {
    Ground::from_media(
        has_ambient(s)
            && s.store_ext.lightbox_index.is_none()
            && !crate::shell::modal_scrim_active(s),
    )
}

pub fn identity(
    s: &AppState,
    app_id: &str,
    name: &str,
    key_prefix: &str,
    stage: HeroStage,
    scale: f32,
) -> El {
    let art = s.store_logo(app_id, scale);
    let width = if matches!(art, LogoArt::Missing) {
        (stage.logo_w * TITLE_WIDTH_FACTOR).min(s.store_content_width())
    } else {
        stage.logo_w
    };
    let slot = col()
        .w(width)
        .min_h(stage.logo_h)
        .justify_end()
        .items_start();
    match art {
        LogoArt::Ready(logo) => slot.child(
            el().key(format!("{key_prefix}-logo-{app_id}"))
                .w(stage.logo_w)
                .h(stage.logo_h)
                .pixels_fit(logo.pixels(), SurfaceFit::Fit)
                .surface_anchor(Align::Start, Align::End),
        ),
        LogoArt::Pending => slot,
        LogoArt::Missing => slot.child(
            text(name.to_string())
                .key(format!("{key_prefix}-title-{app_id}"))
                .font(exo_kit::type_display())
                .color(FG)
                .w_full()
                .max_lines(2),
        ),
    }
}

fn skeleton(w: f32, h: f32, radius: f32) -> El {
    el().w(w).h(h).radius(radius).fill(placeholder_fill())
}

fn art_fill(image: Option<rune::Image>, radius: f32) -> El {
    exo_kit::art_image(image.as_ref().map(rune::Image::pixels), radius)
}

fn open_flight(scope: &str, app_id: &str) -> String {
    format!("store:{scope}:{app_id}")
}

struct TileSlot<'a> {
    scope: &'a str,
    from_shelf: Option<&'a str>,
    width: f32,
    scale: f32,
}

fn library_button(key: String, name: &str, game_id: String, ground: Ground) -> El {
    Btn::quiet(key, "Library")
        .compact()
        .ground(ground)
        .aria_label(format!("Library, open {name}"))
        .on_press_tx(move |s: &mut AppState, tx| {
            s.store_open_owned_in_library(&game_id, tx);
        })
}

fn art_hover_layer(radius: f32) -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .fill(hover_fill())
        .group_opacity(0.0, 1.0)
        .inert()
}

fn art_tag(words: &'static str) -> El {
    el().h(scaled(20.0))
        .px(7.0)
        .radius(RADIUS_TAG)
        .center()
        .fill(on_art_fill())
        .child(text(words).font(type_tag()).color(FG))
}

fn tile_press(
    tile: &StoreTile,
    from_shelf: Option<&str>,
    flight: String,
) -> impl Fn(&mut AppState, &mut rune::Tx) + 'static {
    let tile = tile.clone();
    let shelf = from_shelf.map(ToString::to_string);
    move |s: &mut AppState, tx: &mut rune::Tx| {
        s.store_open_tile_from(tile.clone(), shelf.clone(), Some(flight.clone()), tx);
    }
}

fn warm_on_hover(node: El, app_id: String) -> El {
    node.on_hover_change(move |s: &mut AppState, inside, tx| {
        s.store_hover_tile(inside.then(|| app_id.clone()));
        tx.live_only();
    })
}

fn cover_tile(
    tile: &StoreTile,
    slot: &TileSlot<'_>,
    s: &AppState,
    owned_lookup: &OwnedGameLookup,
) -> El {
    let w = slot.width;
    let flight = open_flight(slot.scope, &tile.app_id);
    let owned = owned_lookup.find(&s.games, &tile.app_id, &tile.name);
    let wished = s.store_is_wished(&tile.app_id, tile.wished);
    let image = best_poster_image(s, tile, slot.scale);
    let wide = image
        .as_ref()
        .and_then(rune::Image::size)
        .is_some_and(|[iw, ih]| iw > ih);
    let mut art = el()
        .key(format!("store-poster-{}-{}", slot.scope, tile.app_id))
        .w_full()
        .h_full()
        .radius(RADIUS_COVER)
        .clip_rounded(RADIUS_COVER)
        .matched(flight.clone())
        .motion(exo_kit::MOTION_FLIGHT);
    art = match image {
        Some(image) if wide => art.fill(placeholder_fill()).child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(image.pixels(), SurfaceFit::Fit),
        ),
        Some(image) => art.pixels_fit(image.pixels(), SurfaceFit::Fill),
        None => art.fill(placeholder_fill()),
    };
    if wished {
        art = art.child(
            el().pin(None, Some(8.0), Some(8.0), None)
                .size(28.0, 28.0)
                .radius(RADIUS_PILL)
                .center()
                .fill(on_art_fill())
                .label("On wishlist")
                .child(icon_heart(16.0, FG)),
        );
    }
    if owned.is_some() {
        art = art.child(
            el().pin(Some(8.0), Some(8.0), None, None)
                .child(art_tag("In library")),
        );
    }
    art = art.child(art_hover_layer(RADIUS_COVER));

    let review = review_line(tile);
    let meta = if owned.is_some() {
        String::new()
    } else if tile.soon {
        hero_when(tile.when.as_deref())
    } else {
        let score = tile
            .review_percent
            .map(|percent| {
                if w < ROOMY_COVER_W {
                    format!("{percent}%")
                } else {
                    format!("{percent}% positive")
                }
            })
            .unwrap_or_else(|| review.clone());
        [Price::of_tile(tile).words(), score]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let mut cover = CoverTile::new(
        format!("store-tile-{}-{}", slot.scope, tile.app_id),
        tile.name.clone(),
        art,
    )
    .width(w)
    .ratio(COVER_RATIO);
    if !meta.is_empty() {
        cover = cover.meta(meta);
    }
    if let Some(game) = owned {
        cover = cover.play(row().child(library_button(
            format!("store-tile-lib-{}-{}", slot.scope, tile.app_id),
            &tile.name,
            game.id.clone(),
            Ground::Glass,
        )));
    }
    warm_on_hover(
        el().w(w)
            .child(cover.on_press_tx(tile_press(tile, slot.from_shelf, flight))),
        tile.app_id.clone(),
    )
}

fn capsule_tile(
    tile: &StoreTile,
    slot: &TileSlot<'_>,
    s: &AppState,
    owned_lookup: &OwnedGameLookup,
) -> El {
    let w = slot.width;
    let flight = open_flight(slot.scope, &tile.app_id);
    let owned = owned_lookup.find(&s.games, &tile.app_id, &tile.name);
    let wished = s.store_is_wished(&tile.app_id, tile.wished);
    let mut art = art_fill(best_capsule_image(s, tile, slot.scale), RADIUS_COVER)
        .key(format!("store-poster-{}-{}", slot.scope, tile.app_id))
        .matched(flight.clone())
        .motion(exo_kit::MOTION_FLIGHT);
    if wished {
        art = art.child(
            el().pin(None, Some(8.0), Some(8.0), None)
                .size(28.0, 28.0)
                .radius(RADIUS_PILL)
                .center()
                .fill(on_art_fill())
                .label("On wishlist")
                .child(icon_heart(16.0, FG)),
        );
    }
    art = art.child(art_hover_layer(RADIUS_COVER));
    let cover = CoverTile::new(
        format!("store-tile-{}-{}", slot.scope, tile.app_id),
        tile.name.clone(),
        art,
    )
    .width(w)
    .ratio(CAPSULE_RATIO)
    .veil(false)
    .on_press_tx(tile_press(tile, slot.from_shelf, flight));

    let under = if let Some(game) = owned {
        row().child(library_button(
            format!("store-tile-lib-{}-{}", slot.scope, tile.app_id),
            &tile.name,
            game.id.clone(),
            Ground::Glass,
        ))
    } else if tile.soon {
        row().child(
            text(hero_when(tile.when.as_deref()))
                .font(type_detail())
                .color(fg_secondary())
                .truncate(),
        )
    } else {
        match Price::of_tile(tile).row(PriceSize::Tile) {
            Some(price) => price,
            None => row().child(
                text(review_line(tile))
                    .font(type_detail())
                    .color(fg_tertiary())
                    .truncate(),
            ),
        }
    };
    warm_on_hover(
        col()
            .w(w)
            .child(cover)
            .child(
                text(tile.name.clone())
                    .font(type_row_title())
                    .color(FG)
                    .mt(12.0)
                    .w_full()
                    .truncate(),
            )
            .child(under.mt(6.0).min_h(scaled(20.0)).center_y()),
        tile.app_id.clone(),
    )
}

pub struct ShelfSection<'a> {
    pub id: &'a str,
    pub title: String,
    pub items: Vec<StoreTile>,
    pub from_shelf: Option<&'a str>,
    pub kind: ShelfKind,
    pub idx: Option<usize>,
    pub metrics: ShelfMetrics,
    pub can_prev: bool,
    pub can_next: bool,
    pub scroll_slot: Rc<Cell<ScrollPos>>,
    pub see_all: bool,
}

pub fn shelf_section(shelf: ShelfSection<'_>, owned_lookup: Rc<OwnedGameLookup>, scale: f32) -> El {
    let ShelfSection {
        id,
        title,
        items,
        from_shelf,
        kind,
        idx,
        metrics,
        can_prev,
        can_next,
        scroll_slot,
        see_all,
    } = shelf;
    let count = items.len();
    let prev_key = match idx {
        Some(i) => format!("shelf-prev-{i}"),
        None => "shelf-prev-more".into(),
    };
    let next_key = match idx {
        Some(i) => format!("shelf-next-{i}"),
        None => "shelf-next-more".into(),
    };
    let more = title.to_ascii_lowercase().starts_with("more ");

    let mut actions = row().gap(14.0).center_y();
    if can_prev || can_next {
        let arrow = |key: String, label: String, icon: El, usable: bool, dir: f32| {
            if !usable {
                return el().size(SHELF_ARROW, SHELF_ARROW);
            }
            IconBtn::plain(key, label, icon)
                .size_px(SHELF_ARROW)
                .on_press_tx(move |s: &mut AppState, tx| match idx {
                    Some(i) => s.store_page_any_shelf(i, dir, count, tx),
                    None => s.store_page_more(dir, count, tx),
                })
        };
        let prev_label = if more {
            "Show previous games".to_string()
        } else {
            format!("Show previous games in {title}")
        };
        let next_label = if more {
            "Show more games like this".to_string()
        } else {
            format!("Show more games in {title}")
        };
        actions = actions.child(
            row()
                .my(-5.0)
                .gap(2.0)
                .center_y()
                .group_opacity(0.0, 1.0)
                .child(arrow(
                    prev_key,
                    prev_label,
                    icon_chevron_left(16.0, fg_secondary()),
                    can_prev,
                    -1.0,
                ))
                .child(arrow(
                    next_key,
                    next_label,
                    icon_chevron_right(16.0, fg_secondary()),
                    can_next,
                    1.0,
                )),
        );
    }
    if see_all {
        let shelf_id = id.to_string();
        actions = actions.child(head_link(
            format!("store-see-all-{id}"),
            "See all",
            Some(count.to_string()),
            move |s: &mut AppState, tx| {
                s.store_ext.see_all = Some(shelf_id.clone());
                tx.scroll_to_instant("room-store-scroll", 0.0, 0.0);
            },
        ));
    }

    let scope = format!("shelf-{id}");
    let track_key = match idx {
        Some(i) => format!("store-shelf-track-{i}"),
        None => "store-shelf-track-more".into(),
    };
    let tiles = Rc::new(items);
    let version: Vec<String> = tiles.iter().map(|t| t.app_id.clone()).collect();
    let tiles_key = Rc::clone(&tiles);
    let tiles_build = Rc::clone(&tiles);
    let scope_key = scope.clone();
    let from_build = from_shelf.map(ToString::to_string);
    let width = metrics.card_w;

    let strip = row()
        .key(format!("store-shelf-strip-{id}"))
        .gap(GRID_GAP_X)
        .items_start()
        .virtual_cols(
            count,
            metrics.stride(),
            move |_s: &AppState, i| {
                Cow::Owned(format!(
                    "store-shelf-item-{scope_key}-{}",
                    tiles_key[i].app_id
                ))
            },
            move |s: &AppState, i| {
                let slot = TileSlot {
                    scope: &scope,
                    from_shelf: from_build.as_deref(),
                    width,
                    scale,
                };
                match kind {
                    ShelfKind::Covers => cover_tile(&tiles_build[i], &slot, s, &owned_lookup),
                    ShelfKind::Capsules => capsule_tile(&tiles_build[i], &slot, s, &owned_lookup),
                }
            },
        )
        .virtual_cols_version(version);

    let mut track = track_room(row().key(track_key).scroll_x(), strip);
    if can_prev {
        track = track.clip_fade_linear(SHELF_PAGE_FADE, 0.0, SHELF_EDGE_FADE, 0.0);
    }
    let track = track.on_scroll_offset(move |pos| scroll_slot.set(pos));

    col()
        .key(format!("store-shelf-{id}"))
        .w(metrics.width)
        .hover_group()
        .hover_motion(MOTION_IN, MOTION_OUT)
        .child(section_head(title, Some(actions)))
        .child(el().h(18.0))
        .child(track)
}

fn glass_field(s: &AppState, ground: Ground) -> El {
    let input = text_input(&s.store_query, type_control())
        .key("store-search-input")
        .label("Search the store")
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .color(FG)
        .placeholder("Search the store", ground.muted_ink())
        .on_edit(edit_access(|s: &mut AppState| &mut s.store_query))
        .on_submit(|s: &mut AppState, _| {
            let q = s.store_query.text.trim().to_string();
            s.store_run_search_now(q);
        });
    let mut field = row()
        .h(CONTROL_H)
        .pl(12.0)
        .pr(if s.store_query.text.is_empty() {
            12.0
        } else {
            2.0
        })
        .gap(8.0)
        .center_y()
        .child(icon_search(16.0, ground.muted_ink()))
        .child(input)
        .hit()
        .cursor(Cursor::Text)
        .on_background_press_tx(|_: &mut AppState, tx| tx.focus("store-search-input", false));
    if !s.store_query.text.is_empty() {
        field = field.child(
            IconBtn::plain(
                "store-search-clear-icon",
                "Clear search",
                icon_close(16.0, ground.muted_ink()),
            )
            .compact()
            .on_press(|s: &mut AppState| s.store_clear_search()),
        );
    }
    let frame = material(
        row()
            .key("store-search-field")
            .w(scaled(SEARCH_FIELD_W))
            .shrink()
            .min_w(140.0)
            .h(CONTROL_H),
        Material::Control,
        ground,
    );
    focus_within_rings(frame, field, RADIUS_PILL)
}

fn tools_row(s: &AppState, ground: Ground) -> El {
    let home = !s.store_searching() && s.store_tab == 0 && s.store_ext.see_all.is_none();
    let wishlist = !s.store_searching() && s.store_tab == 1 && s.store_ext.see_all.is_none();
    let back = (!home).then(|| {
        let _ground = GroundScope::enter(ground);
        back_icon(
            "store-tab-discover",
            "Back to the store",
            |s: &mut AppState| {
                s.store_show_home();
            },
        )
    });
    let wish = (!wishlist).then(|| {
        let mut pill = ToolPill::new(
            "store-tab-wishlist",
            "Wishlist",
            icon_heart_outline(16.0, FG),
        )
        .ground(ground);
        if s.store_ext.wishlist_loaded && !s.store_ext.wishlist.is_empty() {
            pill = pill.count(dedupe_tiles(&s.store_ext.wishlist).len().to_string());
        }
        pill.on_press_tx(|s: &mut AppState, tx| {
            s.store_show_wishlist();
            tx.scroll_to_instant("room-store-scroll", 0.0, 0.0);
        })
    });
    let refresh = home.then(|| {
        IconBtn::quiet("store-refresh", "Refresh", icon_refresh(16.0, FG))
            .ground(ground)
            .busy(s.store_ext.home_refreshing)
            .on_press(|s: &mut AppState| s.load_store_home(true))
    });
    row()
        .key("store-tools")
        .pin(Some(PAGE_X), Some(BACK_PILL_TOP), Some(PAGE_X), None)
        .paint_order(1)
        .h(NAV_PILL_H)
        .gap(8.0)
        .center_y()
        .children(back)
        .child(el().grow(1.0).min_w(0.0))
        .child(glass_field(s, ground))
        .children(wish)
        .children(refresh)
}

fn unreachable_view(
    title: &'static str,
    message: &str,
    retry_key: &'static str,
    on_retry: fn(&mut AppState),
    busy: bool,
) -> El {
    let safe_msg = friendly_store_error(Some(message), "Exo couldn’t reach the store. Try again.");
    message_view(
        title,
        Some(safe_msg),
        Btn::quiet(retry_key, "Try again")
            .busy(busy)
            .on_press(on_retry),
    )
    .key("store-unreachable")
    .role("alert")
}

fn message_view(title: impl Into<String>, body: Option<String>, action: El) -> El {
    col()
        .w_full()
        .min_h(320.0)
        .py(48.0)
        .center()
        .gap(10.0)
        .child(
            text(title.into())
                .font(type_title())
                .color(FG)
                .max_w(scaled(460.0))
                .align(Align::Center)
                .wrap(),
        )
        .children(body.map(|body| {
            text(body)
                .font(type_body())
                .color(fg_secondary())
                .max_w(scaled(460.0))
                .align(Align::Center)
                .wrap()
        }))
        .child(el().mt(6.0).child(action))
}

fn retry_home(s: &mut AppState) {
    s.load_store_home(true);
}

fn retry_wishlist(s: &mut AppState) {
    s.load_store_wishlist();
}

fn retry_check_prices(s: &mut AppState) {
    s.store_check_wishlist_prices();
}

fn retry_search(s: &mut AppState) {
    let q = s.store_query.text.trim().to_string();
    s.store_run_search_now(q);
}

fn status_error(key: &'static str, message: String, retry: El) -> El {
    row()
        .key(key)
        .role("alert")
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            text(message)
                .font(type_detail())
                .color(bad())
                .shrink()
                .min_w(0.0)
                .wrap(),
        )
        .child(retry)
}

fn page_heading(title: String, count: Option<usize>, action: Option<El>) -> El {
    row()
        .w_full()
        .min_h(CONTROL_H)
        .gap(16.0)
        .items_center()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(10.0)
                .items_end()
                .child(
                    text(title)
                        .key("store-page-title")
                        .role("heading")
                        .font(type_page_title())
                        .color(FG)
                        .truncate(),
                )
                .children(count.map(|n| {
                    text(n.to_string())
                        .font(type_title())
                        .color(fg_tertiary())
                        .pb(3.0)
                })),
        )
        .children(action)
}

fn sub_page(key: &'static str) -> El {
    col()
        .key(key)
        .w_full()
        .px(PAGE_X)
        .pt(BACK_PILL_TOP + NAV_PILL_H + 24.0)
        .gap(24.0)
        .transition(Transition::opacity().springs(SpringPair::new(MOTION_OUT, MOTION_OUT)))
}

fn skeleton_rows(count: usize) -> El {
    col().w_full().children((0..count).map(|i| {
        col()
            .w_full()
            .key(format!("store-row-wait-{i}"))
            .child(
                row()
                    .w_full()
                    .h(66.0)
                    .gap(14.0)
                    .center_y()
                    .child(skeleton(ROW_ART_W, ROW_ART_W * CAPSULE_RATIO, RADIUS_SMALL))
                    .child(
                        col()
                            .grow(1.0)
                            .gap(8.0)
                            .child(skeleton(150.0, 12.0, RADIUS_TAG))
                            .child(skeleton(90.0, 10.0, RADIUS_TAG)),
                    )
                    .child(skeleton(56.0, 14.0, RADIUS_TAG)),
            )
            .child(exo_kit::divider())
    }))
}

fn skeleton_capsules(metrics: ShelfMetrics, count: usize) -> El {
    row()
        .w_full()
        .gap(GRID_GAP_X)
        .flex_wrap()
        .children((0..count).map(|i| {
            col()
                .key(format!("store-capsule-wait-{i}"))
                .w(metrics.card_w)
                .child(skeleton(
                    metrics.card_w,
                    metrics.card_w * CAPSULE_RATIO,
                    RADIUS_COVER,
                ))
                .child(
                    el().mt(14.0)
                        .child(skeleton(metrics.card_w * 0.7, 12.0, RADIUS_TAG)),
                )
                .child(el().mt(12.0).child(skeleton(96.0, 14.0, RADIUS_TAG)))
        }))
}

fn skeleton_head(width: f32) -> El {
    col()
        .w(width)
        .child(
            el().h(scaled(18.0))
                .mb(12.0)
                .center_y()
                .child(skeleton(86.0, 11.0, RADIUS_TAG)),
        )
        .child(el().w_full().h(1.0).fill(hairline()))
}

fn home_skeleton(s: &AppState) -> El {
    let stage = hero_stage(s);
    let content = s.store_content_width();
    let split = (content >= TWO_COLUMN_MIN_W).then(|| split_widths(content));
    let deals_w = split.map_or(content, |(deals, _)| deals);
    let capsules = ShelfMetrics::capsules(deals_w);
    let covers = ShelfMetrics::covers(s.store_viewport_width(), content);
    let hero = col()
        .w_full()
        .min_h(stage.block_h)
        .justify_end()
        .items_start()
        .pb(8.0)
        .child(skeleton(86.0, 12.0, RADIUS_TAG))
        .child(
            el().mt(14.0)
                .child(skeleton(stage.logo_w, stage.logo_h, RADIUS_SMALL)),
        )
        .child(el().mt(22.0).child(skeleton(360.0, 14.0, RADIUS_TAG)))
        .child(el().mt(12.0).child(skeleton(220.0, 12.0, RADIUS_TAG)))
        .child(
            row()
                .mt(22.0)
                .gap(8.0)
                .center_y()
                .child(el().mr(14.0).child(skeleton(70.0, 20.0, RADIUS_TAG)))
                .child(skeleton(106.0, 44.0, RADIUS_PILL))
                .child(skeleton(160.0, 44.0, RADIUS_PILL)),
        );
    let deals = col()
        .w(deals_w)
        .gap(18.0)
        .child(skeleton_head(deals_w))
        .child(skeleton_capsules(capsules, capsules.columns));
    let wish = split.map(|(_, wish)| {
        col()
            .w(wish)
            .gap(18.0)
            .child(skeleton_head(wish))
            .child(skeleton_rows(WISHLIST_ROWS))
    });
    let shelf = col()
        .w_full()
        .gap(18.0)
        .child(skeleton_head(content))
        .child(
            row().w_full().gap(GRID_GAP_X).children(
                (0..covers.columns)
                    .map(|_| skeleton(covers.card_w, covers.card_w * COVER_RATIO, RADIUS_COVER)),
            ),
        );
    col()
        .key("store-loading-body")
        .role("status")
        .label("Loading the store")
        .w_full()
        .px(PAGE_X)
        .child(hero)
        .child(
            row()
                .mt(SECTION_GAP)
                .gap(COLUMN_GAP)
                .items_start()
                .child(deals)
                .children(wish),
        )
        .child(el().mt(SECTION_GAP).child(shelf))
}

fn wishlist_sorted(s: &AppState) -> Vec<StoreTile> {
    let mut items = dedupe_tiles(&s.store_ext.wishlist);
    items.sort_by_key(|t| t.discount <= 0);
    items
}

fn wishlist_row(
    tile: &StoreTile,
    scope: &str,
    s: &AppState,
    owned_lookup: &OwnedGameLookup,
    scale: f32,
    show_was: bool,
) -> El {
    let owned = owned_lookup.find(&s.games, &tile.app_id, &tile.name);
    let flight = open_flight(scope, &tile.app_id);
    let price = Price::of_tile(tile);
    let sub = if owned.is_some() {
        "In your library".to_string()
    } else if tile.soon {
        hero_when(tile.when.as_deref())
    } else if tile.discount > 0 {
        "On sale".to_string()
    } else {
        review_line(tile)
    };
    let art = art_fill(best_capsule_image(s, tile, scale), RADIUS_SMALL)
        .w(ROW_ART_W)
        .h((ROW_ART_W * CAPSULE_RATIO).round())
        .matched(flight.clone())
        .motion(exo_kit::MOTION_FLIGHT);
    let key = format!("store-tile-{scope}-{}", tile.app_id);
    let trailing = match owned {
        Some(game) => Some(library_button(
            format!("store-tile-lib-{scope}-{}", tile.app_id),
            &tile.name,
            game.id.clone(),
            Ground::current(),
        )),
        None => price.row(if show_was {
            PriceSize::Tile
        } else {
            PriceSize::Row
        }),
    };
    let mut list_row = ListRow::new(tile.name.clone())
        .ground(control_ground(s))
        .key(key)
        .detail(Some(sub))
        .truncate()
        .interactive(true)
        .icon(art);
    if let Some(trailing) = trailing {
        list_row = if owned.is_some() {
            list_row.control(trailing)
        } else {
            list_row.value(trailing)
        };
    }
    warm_on_hover(
        col()
            .w_full()
            .child(list_row.on_press_tx(tile_press(tile, None, flight))),
        tile.app_id.clone(),
    )
}

fn home_wishlist_column(
    s: &AppState,
    owned_lookup: &OwnedGameLookup,
    scale: f32,
    width: f32,
) -> El {
    let items = wishlist_sorted(s);
    let action = (s.store_ext.wishlist_loaded).then(|| {
        head_link(
            "store-see-all-wishlist",
            "See all",
            Some(items.len().to_string()),
            |s: &mut AppState, tx| {
                s.store_show_wishlist();
                tx.scroll_to_instant("room-store-scroll", 0.0, 0.0);
            },
        )
    });
    let body = if !s.store_ext.wishlist_loaded {
        match s.store_ext.wishlist_load_error.as_deref() {
            Some(err) => col()
                .role("alert")
                .w_full()
                .items_start()
                .gap(10.0)
                .child(
                    text(friendly_store_error(
                        Some(err),
                        "Unable to load the wishlist. Try again.",
                    ))
                    .font(type_detail())
                    .color(bad())
                    .w_full()
                    .wrap(),
                )
                .child(
                    Btn::quiet("store-home-wishlist-retry", "Try again")
                        .compact()
                        .on_press(retry_wishlist),
                ),
            None => skeleton_rows(WISHLIST_ROWS)
                .role("status")
                .label("Loading wishlist"),
        }
    } else {
        col().w_full().children(
            items
                .iter()
                .take(WISHLIST_ROWS)
                .map(|t| wishlist_row(t, "home-wish", s, owned_lookup, scale, false)),
        )
    };
    col()
        .key("store-home-wishlist")
        .w(width)
        .child(section_head("Your wishlist", action))
        .child(el().h(18.0))
        .child(body)
}

fn wishlist_view(s: &AppState, owned_lookup: &OwnedGameLookup, scale: f32) -> El {
    let body = sub_page("store-wishlist-body");

    if !s.store_ext.wishlist_loaded {
        let body = body.child(page_heading("Wishlist".into(), None, None));
        if let Some(ref err) = s.store_ext.wishlist_load_error {
            return body.child(unreachable_view(
                "Wishlist unavailable",
                err,
                "store-wishlist-retry",
                retry_wishlist,
                false,
            ));
        }
        return body.child(
            skeleton_rows(6)
                .role("status")
                .label("Loading wishlist")
                .key("store-wishlist-loading"),
        );
    }

    let items = dedupe_tiles(&s.store_ext.wishlist);
    if items.is_empty() {
        return body
            .child(page_heading("Wishlist".into(), None, None))
            .child(message_view(
                "Wishlist is empty",
                None,
                Btn::quiet("store-wishlist-browse", "Browse the store")
                    .on_press(|s: &mut AppState| s.store_show_home()),
            ));
    }

    let (sale, rest): (Vec<&StoreTile>, Vec<&StoreTile>) = items.iter().partition(|item| {
        item.discount > 0
            && owned_lookup
                .find(&s.games, &item.app_id, &item.name)
                .is_none()
    });

    let checking = s.store_ext.wishlist_checking;
    let checked = !checking && s.store_ext.wishlist_checked_until > s.clock_now();
    let check_label = if checking {
        "Checking prices…"
    } else if checked {
        "Prices checked"
    } else {
        "Check prices"
    };
    let check_btn = Btn::quiet("store-check-prices", check_label)
        .icon_opt(checked.then(|| icon_check(16.0, FG)))
        .busy(checking)
        .on_press(|s: &mut AppState| s.store_check_wishlist_prices());

    let columns = if s.store_content_width() >= WISHLIST_COLUMNS_MIN_W {
        2
    } else {
        1
    };
    let group = |title: &'static str, scope: &'static str, tiles: &[&StoreTile]| {
        let split = (0..columns).map(|c| {
            col()
                .grow(1.0)
                .min_w(0.0)
                .w_frac(1.0 / columns as f32)
                .children(
                    tiles
                        .iter()
                        .skip(c)
                        .step_by(columns)
                        .map(|t| wishlist_row(t, scope, s, owned_lookup, scale, true)),
                )
        });
        col()
            .w_full()
            .child(section_head(title, None))
            .child(el().h(6.0))
            .child(row().w_full().gap(COLUMN_GAP).items_start().children(split))
    };

    let mut body = body.child(page_heading(
        "Wishlist".into(),
        Some(items.len()),
        Some(check_btn),
    ));
    if !sale.is_empty() {
        body = body.child(group("On sale now", "wish-sale", &sale));
    }
    if !rest.is_empty() {
        let title = if sale.is_empty() {
            "All games"
        } else {
            "Not on sale"
        };
        body = body.child(el().mt(20.0).child(group(title, "wish-rest", &rest)));
    }
    body
}

fn capsule_grid(
    s: &AppState,
    items: &[StoreTile],
    scope: &str,
    from_shelf: Option<&str>,
    owned_lookup: &OwnedGameLookup,
    scale: f32,
) -> El {
    let (_, width) = fill_columns(s.store_content_width(), SEARCH_MIN_CARD_W, GRID_GAP_X);
    row()
        .w_full()
        .flex_wrap()
        .gap(GRID_GAP_X)
        .items_start()
        .children(items.iter().map(|t| {
            let slot = TileSlot {
                scope,
                from_shelf,
                width,
                scale,
            };
            el().mb(14.0).child(capsule_tile(t, &slot, s, owned_lookup))
        }))
}

fn search_waiting(s: &AppState) -> El {
    let metrics = ShelfMetrics::filled(s.store_content_width(), SEARCH_MIN_CARD_W, GRID_GAP_X);
    skeleton_capsules(metrics, metrics.columns * 2)
        .key("store-search-loading")
        .role("status")
        .label("Searching the store")
}

fn search_view(s: &AppState, owned_lookup: &OwnedGameLookup, scale: f32) -> El {
    let body = sub_page("store-search-body");
    let query = if s.store_ext.search_query_sent.is_empty() {
        s.store_query.text.trim().to_string()
    } else {
        s.store_ext.search_query_sent.clone()
    };
    let heading = |count: Option<usize>| page_heading("Search".into(), count, None);

    if s.store_ext.search_pending {
        return body.child(heading(None)).child(search_waiting(s));
    }

    if let Some(ref err) = s.store_ext.search_error {
        return body.child(heading(None)).child(unreachable_view(
            "Search unavailable",
            err,
            "store-search-retry",
            retry_search,
            false,
        ));
    }

    let Some(ref raw_results) = s.store_search_results else {
        return body.child(heading(None)).child(search_waiting(s));
    };

    let results = dedupe_tiles(raw_results);
    if results.is_empty() {
        return body.child(heading(None)).child(message_view(
            format!("No store results for “{query}”"),
            None,
            Btn::quiet("store-clear-search", "Clear search")
                .on_press(|s: &mut AppState| s.store_clear_search()),
        ));
    }

    body.child(heading(Some(results.len()))).child(capsule_grid(
        s,
        &results,
        "search",
        None,
        owned_lookup,
        scale,
    ))
}

fn see_all_view(s: &AppState, id: &str, owned_lookup: &OwnedGameLookup, scale: f32) -> El {
    let body = sub_page("store-see-all-body");
    let shelf = s
        .store_home
        .as_ref()
        .and_then(|h| h.shelves.iter().find(|sh| sh.id == id));
    let Some(shelf) = shelf else {
        return body.child(message_view(
            "These games are no longer listed",
            None,
            Btn::quiet("store-see-all-back", "Back to the store")
                .on_press(|s: &mut AppState| s.store_show_home()),
        ));
    };
    let items = dedupe_tiles(&shelf.items);
    body.child(page_heading(
        shelf_title(&shelf.id, &shelf.title),
        Some(items.len()),
        None,
    ))
    .child(capsule_grid(
        s,
        &items,
        &format!("all-{id}"),
        Some(&shelf.id),
        owned_lookup,
        scale,
    ))
}

fn hero_kicker(s: &AppState, hero: &StoreTile, wished: bool) -> String {
    if hero.soon {
        return hero_when(hero.when.as_deref());
    }
    if wished {
        return "On your wishlist".into();
    }
    let alike = hero
        .similar_to
        .iter()
        .find_map(|id| s.games.iter().find(|g| &g.id == id));
    match alike {
        Some(game) => format!("Because you play {}", game.title),
        None => "New release".into(),
    }
}

const PITCH_LINES: usize = 2;
const PITCH_SOURCE_CHARS: usize = 600;
const NOTICE_SHADE: f32 = 0.78;
const ABBREVIATIONS: [&str; 12] = [
    "Mr", "Mrs", "Ms", "Dr", "Prof", "St", "Mt", "Jr", "Sr", "Lt", "Sgt", "vs",
];

fn pitch_source(description: &str) -> Option<String> {
    let mut prose = String::new();
    let mut fallback = None;
    for block in parse_about_blocks(description) {
        let AboutBlock::Text(words) = block else {
            if prose.is_empty() {
                continue;
            }
            break;
        };
        for line in words.lines().map(str::trim).filter(|line| !line.is_empty()) {
            let sentence = line.ends_with(['.', '!', '?', '…', '"', '”']);
            if line.starts_with('•') || !sentence {
                fallback.get_or_insert_with(|| line.to_string());
                if prose.is_empty() {
                    continue;
                }
                return Some(prose);
            }
            if !prose.is_empty() {
                prose.push(' ');
            }
            prose.push_str(line);
            if prose.len() >= PITCH_SOURCE_CHARS {
                return Some(prose);
            }
        }
    }
    Some(prose).filter(|prose| !prose.is_empty()).or(fallback)
}

pub fn text_lines(words: &str, style: TextStyle, width: f32) -> usize {
    let line = rune::text::measure("A", &[], style, None).1.max(1.0);
    let all = rune::text::measure(words, &[], style, Some(width)).1;
    (all / line).round() as usize
}

fn ends_sentence(head: &str) -> bool {
    let Some(stem) = head.strip_suffix('.') else {
        return true;
    };
    let word = stem
        .rsplit(|c: char| c.is_whitespace() || c == '(')
        .next()
        .unwrap_or_default();
    let initials = word.split('.').all(|part| {
        let mut letters = part.chars();
        letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none()
    });
    !initials && !ABBREVIATIONS.contains(&word)
}

pub fn fit_pitch(source: &str, style: TextStyle, width: f32) -> String {
    let lines = |words: &str| text_lines(words, style, width);
    if lines(source) <= PITCH_LINES {
        return source.to_string();
    }
    let sentence = source
        .char_indices()
        .filter(|&(i, c)| {
            matches!(c, '.' | '!' | '?')
                && source[i + c.len_utf8()..].starts_with(char::is_whitespace)
        })
        .map(|(i, c)| &source[..i + c.len_utf8()])
        .filter(|head| ends_sentence(head))
        .take_while(|head| lines(head) <= PITCH_LINES)
        .last();
    if let Some(sentence) = sentence
        && lines(sentence) == PITCH_LINES
    {
        return sentence.to_string();
    }
    cut_to_lines(source, style, width, PITCH_LINES)
}

pub fn cut_to_lines(source: &str, style: TextStyle, width: f32, lines: usize) -> String {
    let cut = |end: usize| {
        let head = source[..end].trim_end_matches([' ', '\n', ',', ';', ':', '.', '-', '–', '—']);
        format!("{head}…")
    };
    let ends: Vec<usize> = source
        .char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .collect();
    let fitting = ends.partition_point(|&end| text_lines(&cut(end), style, width) <= lines);
    match fitting.checked_sub(1) {
        Some(last) => cut(ends[last]),
        None => source.to_string(),
    }
}

pub(crate) fn buy_verb(free: bool, final_cents: Option<i64>) -> &'static str {
    if free || final_cents == Some(0) {
        "Get"
    } else {
        "Buy"
    }
}

fn hero_section(s: &AppState, owned_lookup: &OwnedGameLookup, scale: f32) -> Option<El> {
    let (idx, count, hero) = s.store_featured()?;
    let items = dedupe_tiles(&s.store_home.as_ref()?.hero);
    let stage = hero_stage(s);
    let ground = control_ground(s);
    let owned = owned_lookup.find(&s.games, &hero.app_id, &hero.name);
    let wished = s.store_is_wished(&hero.app_id, hero.wished);
    let details = s.store_peek_cached_game(&hero.app_id, s.clock_now());
    let flight = open_flight("hero", &hero.app_id);

    let pitch_w = scaled(HERO_COPY_MAX_W).min(s.store_content_width());
    let pitch = details
        .as_ref()
        .and_then(|g| g.description.as_deref())
        .and_then(pitch_source)
        .unwrap_or_else(|| match (&hero.review, hero.review_percent) {
            (Some(word), Some(percent)) => format!("{word}: {percent}% of reviews are positive."),
            (Some(word), None) => format!("{word} reviews."),
            (None, Some(percent)) => format!("{percent}% of reviews are positive."),
            _ => String::new(),
        });
    let pitch = fit_pitch(&pitch, type_pitch(), pitch_w);
    let pitch_h = rune::text::measure("A", &[], type_pitch(), None).1 * PITCH_LINES as f32;
    let mut facts: Vec<String> = Vec::with_capacity(3);
    if let Some(game) = details.as_ref() {
        facts.extend(game.developers.first().cloned());
        facts.extend(game.genres.first().cloned());
    }
    facts.push("Steam".into());
    let mut meta = row().key("store-hero-meta").gap(0.0).center_y().flex_wrap();
    for (i, fact) in facts.into_iter().enumerate() {
        if i > 0 {
            meta = meta.child(
                text("·")
                    .font(type_control_light())
                    .color(fg_on_art())
                    .mx(8.0),
            );
        }
        meta = meta.child(text(fact).font(type_control_light()).color(fg_on_art()));
    }

    let open_tile = hero.clone();
    let open_flight_id = flight.clone();
    let logo = col().items_start().child(focus_rings(
        identity(s, &hero.app_id, &hero.name, "store-hero", stage, scale)
            .key("store-hero-open")
            .role("button")
            .label(format!("{}, open", hero.name))
            .focusable(true)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_down()
            .press_scale(exo_kit::PRESS_SCALE)
            .radius(RADIUS_SMALL)
            .matched(flight.clone())
            .motion(exo_kit::MOTION_FLIGHT)
            .on_press_tx(move |s: &mut AppState, tx| {
                s.store_open_tile_from(open_tile.clone(), None, Some(open_flight_id.clone()), tx);
            }),
        RADIUS_SMALL,
    ));

    let mut hero_view = AmbientHero::new("store-hero-copy", hero.name.clone())
        .kicker(
            text(hero_kicker(s, &hero, wished))
                .key("store-hero-kicker")
                .font(type_section())
                .color(fg_on_art()),
        )
        .logo(logo)
        .gaps(20.0, 22.0)
        .over(hero_art(s, scale).as_ref().map(rune::Image::pixels))
        .meta(
            col()
                .w(pitch_w)
                .child(
                    col().min_h(pitch_h).w_full().justify_end().child(
                        text(pitch)
                            .key("store-hero-pitch")
                            .font(type_pitch())
                            .color(fg_on_art_body())
                            .w_full()
                            .max_lines(PITCH_LINES),
                    ),
                )
                .child(meta.mt(8.0)),
        );

    let price = Price::of_tile(&hero);
    let offer = crate::store_page::seed_offer(&hero);
    let details_tile = hero.clone();
    let details_flight = flight.clone();
    let mut primary_opens_page = false;
    let busy = s.store_ext.offer_busy.contains(&offer.store);
    let primary = if let Some(game) = owned {
        let id = game.id.clone();
        Btn::primary("store-hero-library", "Open in Library")
            .hero()
            .pad_x(PRIMARY_STORE_PAD_X)
            .on_press_tx(move |s: &mut AppState, tx| s.store_open_owned_in_library(&id, tx))
    } else if !hero.soon && price.now.is_some() {
        if let Some(price) = price.row(PriceSize::Hero) {
            hero_view = hero_view.action(el().key("store-hero-price").mr(14.0).child(price));
        }
        let verb = buy_verb(hero.free, offer.final_cents);
        let label = if busy { "Opening Steam…" } else { verb };
        let url = offer.url.clone();
        let store = offer.store.clone();
        Btn::primary("store-hero-buy", label)
            .hero()
            .pad_x(PRIMARY_STORE_PAD_X)
            .busy(busy)
            .aria_label(if busy {
                label.to_string()
            } else {
                format!("{verb} on Steam")
            })
            .on_press(move |s: &mut AppState| {
                s.store_open_offer(store.clone(), "Steam".into(), url.clone());
            })
    } else {
        primary_opens_page = true;
        let tile = hero.clone();
        Btn::primary("store-hero-details", "See details")
            .hero()
            .pad_x(PRIMARY_STORE_PAD_X)
            .on_press_tx(move |s: &mut AppState, tx| {
                s.store_open_tile_from(tile.clone(), None, Some(flight.clone()), tx);
            })
    };
    hero_view = hero_view.action(primary);
    if !primary_opens_page {
        hero_view = hero_view.action(
            Btn::quiet("store-hero-game-details", "Game details")
                .hero()
                .ground(ground)
                .aria_label(format!("Game details, {}", hero.name))
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.store_open_tile_from(
                        details_tile.clone(),
                        None,
                        Some(details_flight.clone()),
                        tx,
                    );
                }),
        );
    }
    if owned.is_none() || wished {
        let tile = hero.clone();
        hero_view = hero_view.action(wishlist_button(
            "store-hero-wishlist",
            wished,
            s.store_ext.wishlist_busy,
            ground,
            tile,
        ));
    }

    let notice = |key: &'static str, message: &str| {
        on_art_notice(
            text(message.to_string())
                .key(key)
                .role("alert")
                .font(type_detail())
                .color(bad())
                .wrap(),
        )
        .mt(10.0)
    };
    if let Some(msg) = s.store_ext.offer_errors.get(&offer.store) {
        hero_view = hero_view.footer(notice("store-hero-offer-error", msg));
    }
    if let Some(error) = s.store_toggle_error(&hero.app_id, false) {
        let tile = error.tile.clone();
        let on = error.on;
        let words = text(error.message.clone())
            .key("store-hero-wishlist-error")
            .role("alert")
            .font(type_detail())
            .color(bad())
            .shrink()
            .min_w(0.0)
            .wrap();
        let retry = Btn::quiet("store-hero-wishlist-retry", "Try again")
            .compact()
            .ground(Ground::Void)
            .busy(s.store_ext.wishlist_busy)
            .on_press(move |s: &mut AppState| s.store_toggle_wishlist(tile.clone(), on));
        hero_view = hero_view.footer(
            on_art_notice(row().gap(CONTROL_GAP).center_y().child(words).child(retry)).mt(10.0),
        );
    }

    let mut block = el().key("store-hero-section").w_full().child(
        col()
            .w_full()
            .min_h(stage.block_h)
            .justify_end()
            .items_start()
            .pt(BACK_PILL_TOP + NAV_PILL_H - 8.0)
            .pb(8.0)
            .child(hero_view.build()),
    );
    if count > 1 {
        let names: Vec<String> = items.iter().map(|t| t.name.clone()).collect();
        block = block.child(el().pin(None, None, Some(-3.0), Some(16.0)).child(pager(
            "hero",
            "Featured games",
            &names,
            idx,
            |s: &mut AppState, i| s.store_select_hero(i),
        )));
    }
    Some(block)
}

pub fn on_art_notice(line: El) -> El {
    el().self_start()
        .px(10.0)
        .py(6.0)
        .radius(RADIUS_SMALL)
        .fill(BG.alpha(NOTICE_SHADE))
        .child(line)
}

pub fn wishlist_button(
    key: &'static str,
    wished: bool,
    busy: bool,
    ground: Ground,
    tile: StoreTile,
) -> El {
    let button = if wished {
        IconBtn::primary(key, "Wishlist", icon_heart(16.0, PRIMARY_FG))
    } else {
        IconBtn::quiet(key, "Wishlist", icon_heart_outline(16.0, FG))
    };
    button
        .ground(ground)
        .checked(wished)
        .busy(busy)
        .on_press(move |s: &mut AppState| {
            s.store_toggle_wishlist(tile.clone(), !wished);
        })
}

fn type_pitch() -> TextStyle {
    exo_kit::type_pitch()
}

fn type_control_light() -> TextStyle {
    exo_kit::type_hero_meta()
}

fn home_body(s: &AppState, owned_lookup: Rc<OwnedGameLookup>, scale: f32) -> Option<El> {
    let home = s.store_home.as_ref()?;
    let mut body = col()
        .key("store-discover-body")
        .w_full()
        .px(PAGE_X)
        .transition(Transition::opacity().springs(SpringPair::new(MOTION_IN, MOTION_OUT)));

    let mut rendered_any = false;
    if let Some(hero) = hero_section(s, &owned_lookup, scale) {
        rendered_any = true;
        body = body.child(hero);
    } else {
        body = body.pt(BACK_PILL_TOP + NAV_PILL_H);
    }

    if let Some(msg) = s.store_ext.home_error.as_deref() {
        body = body.child(
            status_error(
                "store-status-error",
                friendly_store_error(Some(msg), "Unable to load the store. Try again."),
                Btn::quiet("store-home-err-retry", "Try again")
                    .compact()
                    .busy(s.store_ext.home_refreshing)
                    .on_press(retry_home),
            )
            .mt(20.0),
        );
    }

    let split = s.store_split_widths();
    let shelf_el = |idx: usize| -> Option<El> {
        let shelf = home.shelves.get(idx)?;
        let items = dedupe_tiles(&shelf.items);
        if items.is_empty() {
            return None;
        }
        let (can_prev, can_next) = s.store_any_shelf_can_page(idx, items.len());
        let kind = if shelf.id == DEALS_SHELF {
            ShelfKind::Capsules
        } else {
            ShelfKind::Covers
        };
        Some(shelf_section(
            ShelfSection {
                id: &shelf.id,
                title: shelf_title(&shelf.id, &shelf.title),
                items,
                from_shelf: Some(&shelf.id),
                kind,
                idx: Some(idx),
                metrics: s.store_shelf_metrics(Some(idx)),
                can_prev,
                can_next,
                scroll_slot: s.store_shelf_slot(idx),
                see_all: true,
            },
            Rc::clone(&owned_lookup),
            scale,
        ))
    };

    let deals_idx = home.shelves.iter().position(|sh| sh.id == DEALS_SHELF);
    let deals = deals_idx.and_then(shelf_el);
    let has_wishes = s.store_wishlist_column();
    if deals.is_some() || (has_wishes && s.store_ext.wishlist_loaded) {
        rendered_any = true;
    }
    match (deals, split) {
        (Some(deals), Some((_, wish_w))) => {
            body = body.child(
                row()
                    .key("store-home-split")
                    .w_full()
                    .mt(SECTION_GAP)
                    .gap(COLUMN_GAP)
                    .items_start()
                    .child(deals)
                    .child(home_wishlist_column(s, &owned_lookup, scale, wish_w)),
            );
        }
        (deals, _) => {
            body = body.children(deals.map(|d| el().w_full().mt(SECTION_GAP).child(d)));
            if has_wishes && rendered_any {
                body = body.child(el().w_full().mt(SECTION_GAP).child(home_wishlist_column(
                    s,
                    &owned_lookup,
                    scale,
                    s.store_content_width(),
                )));
            }
        }
    }

    for idx in 0..home.shelves.len() {
        if Some(idx) == deals_idx {
            continue;
        }
        if let Some(shelf) = shelf_el(idx) {
            rendered_any = true;
            body = body.child(el().w_full().mt(SECTION_GAP).child(shelf));
        }
    }

    rendered_any.then_some(body)
}

pub fn view(s: &AppState, scale: f32) -> El {
    s.store_ext.last_scale.set(scale);
    if s.store_has_page_open() {
        return crate::store_page::view(s, scale);
    }

    let owned_lookup = Rc::new(OwnedGameLookup::build(&s.games));
    let ground = control_ground(s);

    let body = if s.store_searching() {
        search_view(s, &owned_lookup, scale)
    } else if let Some(id) = s.store_ext.see_all.as_deref() {
        see_all_view(s, id, &owned_lookup, scale)
    } else if s.store_tab == 1 {
        let mut body = wishlist_view(s, &owned_lookup, scale);
        if s.store_ext.wishlist_loaded {
            if let Some(msg) = s.store_ext.wishlist_load_error.as_deref() {
                body = body.child(status_error(
                    "store-wishlist-load-error",
                    friendly_store_error(Some(msg), "Unable to load the wishlist. Try again."),
                    Btn::quiet("store-wishlist-load-retry", "Try again")
                        .compact()
                        .on_press(retry_wishlist),
                ));
            }
            if let Some(msg) = s.store_ext.wishlist_prices_error.as_deref() {
                body = body.child(status_error(
                    "store-status-error",
                    friendly_store_error(Some(msg), "Prices couldn’t be checked. Try again."),
                    Btn::quiet("store-wishlist-err-retry", "Try again")
                        .compact()
                        .busy(s.store_ext.wishlist_checking)
                        .on_press(retry_check_prices),
                ));
            }
        }
        body
    } else if s.store_home.is_none() {
        match s.store_ext.home_error.as_deref() {
            Some(err) => sub_page("store-home-unreachable").child(unreachable_view(
                "Store unavailable",
                err,
                "store-home-retry",
                retry_home,
                s.store_ext.home_refreshing,
            )),
            None => home_skeleton(s),
        }
    } else {
        home_body(s, Rc::clone(&owned_lookup), scale).unwrap_or_else(|| {
            sub_page("store-empty-body").child(message_view(
                "No store content is available.",
                None,
                Btn::quiet("store-empty-retry", "Try again")
                    .busy(s.store_ext.home_refreshing)
                    .on_press(retry_home),
            ))
        })
    };

    col()
        .key("store-browse-page")
        .w_full()
        .min_h(window_height(s))
        .pb(PAGE_BOTTOM + 20.0)
        .on_layout_tx(|s: &mut AppState, rect, tx| {
            if rect[2] > 1.0 && (s.store_ext.viewport_width - rect[2]).abs() > 0.5 {
                s.store_ext.viewport_width = rect[2];
            } else {
                tx.live_only();
            }
        })
        .on_key(|s: &mut AppState, ev, _| ev.key == Key::Escape && s.store_back_one_level())
        .transition(
            Transition::offset(0.0, 10.0)
                .combined(Transition::opacity())
                .springs(SpringPair::new(MOTION_IN, MOTION_OUT)),
        )
        .children(ambient_stage(s, scale))
        .child(tools_row(s, ground))
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell;
    use crate::state::{AppState, Room};
    use rune::motion_gate::Run;
    use rune::render::KIND_LIQUID_GLASS;
    use rune::{Env, Runtime};

    const STORE_GLASS_BOUND: usize = 8;

    #[test]
    fn hero_when_formats_dates_and_preserves_custom_copy() {
        assert_eq!(hero_when(None), "Coming soon");
        assert_eq!(hero_when(Some("Oct 23")), "Coming Oct 23");
        assert_eq!(hero_when(Some("Feb 2027")), "Coming Feb 2027");
        assert_eq!(hero_when(Some("Q1 2027")), "Coming Q1 2027");
        assert_eq!(hero_when(Some("2027")), "Coming 2027");
        assert_eq!(hero_when(Some("To be announced")), "To be announced");
    }

    #[test]
    fn store_hero_alignment_and_glass_bound() {
        let mut state = AppState::with_demo_games();
        state.switch_room(Room::Store);
        let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 32 << 20);
        let art = cache.rgba(64, 36, vec![140u8; 64 * 36 * 4]);
        let _ = art.wait();
        let dim = crate::image_cache::bucket_dim(1440.0);
        let featured = state.store_home.as_ref().expect("demo store home").hero[0].clone();
        let url = featured
            .art
            .as_ref()
            .and_then(|a| a.hero.clone())
            .unwrap_or_else(|| StoreArt::steam_url(&featured.app_id, "hero"));
        state.images.borrow_mut().insert(
            format!(
                "rem:{}@{dim:.0}",
                exo_rpc::remote_art::canonical_cache_key(&url)
            ),
            Some(art),
            crate::image_cache::CacheRoom::Store,
            dim,
            1.0,
        );
        state.image_cache = Some(cache);
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.frame(0.0);
        rt.update(|s, _| {
            let home = s.store_home.as_mut().expect("demo store home");
            let base = home.hero.first().cloned().expect("demo hero");
            s.store_ext.wishlist = vec![base.clone()];
            s.store_ext.wishlist_loaded = true;
            home.shelves.push(exo_rpc::StoreShelf {
                id: "specials".into(),
                title: "On sale".into(),
                items: vec![base.clone()],
            });
            while home.hero.len() < 4 {
                let mut extra = base.clone();
                extra.app_id = format!("{}-{}", base.app_id, home.hero.len());
                extra.name = format!("{} {}", base.name, home.hero.len());
                home.hero.push(extra);
            }
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);

        let glass_draws = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
            .count();
        assert!(
            glass_draws <= STORE_GLASS_BOUND,
            "Store: {glass_draws} Liquid Glass draws, bound {STORE_GLASS_BOUND}"
        );

        let stage = exo_kit::HeroStage::featured(1920.0, 1080.0);
        let (identity, _) = rt
            .presented("store-hero-open")
            .expect("store-hero-open presented");
        assert!(
            (identity[0] - exo_kit::PAGE_X).abs() <= 1.0
                && (identity[3] - stage.logo_h).abs() <= 1.0,
            "the featured logo box must start on the page edge: {identity:?}"
        );
        let (hero, _) = rt.presented("store-hero-section").expect("hero block");
        assert!(
            (hero[3] - stage.block_h).abs() <= 1.0,
            "expected a {} hero block, got {hero:?}",
            stage.block_h
        );
        let (pager, _) = rt.presented("hero").expect("featured pager");
        assert!(
            (pager[0] + pager[2] - (1920.0 - exo_kit::PAGE_X)).abs() <= 4.0,
            "the pager must end on the page edge: {pager:?}"
        );
        let (split, _) = rt
            .presented("store-home-split")
            .expect("deals and wishlist");
        let (wish, _) = rt
            .presented("store-home-wishlist")
            .expect("wishlist column");
        assert!(
            (split[0] - exo_kit::PAGE_X).abs() <= 1.0
                && (wish[0] + wish[2] - (1920.0 - exo_kit::PAGE_X)).abs() <= 1.0
                && split[1] >= hero[1] + hero[3],
            "split={split:?} wish={wish:?} hero={hero:?}"
        );
    }

    #[test]
    fn store_tabs_hero_flight_and_shelf_paging_motion_gate() {
        for reduce_motion in [false, true] {
            let mut state = AppState::with_demo_games();
            state.settings.reduce_motion = reduce_motion;
            state.switch_room(Room::Store);
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            let mut run = Run::new(rt, 120.0);
            run.idle(0.5);
            run.step();

            run.act("switch to Wishlist tab", |rt| {
                Run::tap(rt, "store-tab-wishlist")
            });
            run.play(0.4);
            run.act("switch back to Discover tab", |rt| {
                Run::tap(rt, "store-tab-discover")
            });
            run.play(0.4);

            run.act("open Store game from hero", |rt| {
                Run::tap(rt, "store-hero-open")
            });
            run.play(0.12);
            run.act("mid-flight reverse back to Store", |rt| {
                Run::tap(rt, "sg-back")
            });
            run.play(0.5);

            run.act("open Store game settled", |rt| {
                Run::tap(rt, "store-hero-open")
            });
            run.play(0.5);
            run.act("return to Store", |rt| Run::tap(rt, "sg-back"));
            run.play(0.5);

            let findings: Vec<_> = run
                .finish()
                .into_iter()
                .filter(|f| {
                    if f.kind == "pop-out" && f.element.contains("store-hero-open") {
                        return false;
                    }
                    if f.kind == "jerk"
                        && (f.element.contains("store-browse-page")
                            || f.element.contains("store-hero-open"))
                    {
                        return false;
                    }
                    if reduce_motion
                        && matches!(f.kind, "jump" | "text-swap" | "pop-in" | "pop-out")
                    {
                        return false;
                    }
                    true
                })
                .collect();
            assert!(
                findings.is_empty(),
                "store motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
            );
        }
    }

    #[test]
    fn store_game_page_renders_all_sections_and_lightbox() {
        let mut state = AppState::with_demo_games();
        state.switch_room(Room::Store);
        state.open_store_game("1091500");
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.presented("sg-back").is_some());
        assert!(rt.presented("sg-wishlist").is_some());
        assert!(rt.presented("sg-ggdeals").is_some());
        assert!(rt.presented("sg-about").is_some());
        assert!(rt.presented("sg-facts").is_some());
        assert!(rt.presented("sg-specs").is_some());
        assert!(rt.presented("sg-media-strip").is_some());

        rt.state.store_open_lightbox(0);
        rt.settle_all();
        rt.frame(10.0);
        assert!(rt.presented("store-lightbox-close").is_some());
        assert!(rt.presented("store-lightbox-counter").is_some());
    }

    #[test]
    fn store_wishlist_splits_sale_and_owned_cards_show_library_button() {
        let mut state = AppState::with_demo_games();
        state.games.push(exo_rpc::Game {
            id: "steam:1145350".into(),
            title: "Hades II".into(),
            store: "steam".into(),
            owned: true,
            ..Default::default()
        });
        state.store_ext.wishlist = vec![
            StoreTile {
                app_id: "1145350".into(),
                name: "Hades II".into(),
                discount: 20,
                price_text: Some("$23.99".into()),
                wished: true,
                ..Default::default()
            },
            StoreTile {
                app_id: "999001".into(),
                name: "Silksong".into(),
                discount: 25,
                price_text: Some("$29.99".into()),
                wished: true,
                ..Default::default()
            },
            StoreTile {
                app_id: "999002".into(),
                name: "Hollow Knight: Voidheart".into(),
                discount: 0,
                price_text: Some("$14.99".into()),
                wished: true,
                ..Default::default()
            },
        ];
        state.store_ext.wishlist_loaded = true;
        state.switch_room(Room::Store);
        state.store_tab = 1;

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.presented("store-check-prices").is_some());
        assert!(rt.presented("store-tile-wish-sale-999001").is_some());
        assert!(rt.presented("store-tile-wish-rest-1145350").is_some());
        assert!(rt.presented("store-tile-wish-rest-999002").is_some());
        assert!(rt.presented("store-tile-lib-wish-rest-1145350").is_some());
        let (sale_rect, _) = rt.presented("store-tile-wish-sale-999001").unwrap();
        let (check_rect, _) = rt.presented("store-check-prices").unwrap();
        assert!((sale_rect[0] - exo_kit::PAGE_X).abs() < 1.0);
        assert!((1920.0 - check_rect[0] - check_rect[2] - exo_kit::PAGE_X).abs() < 1.0);
    }

    #[test]
    fn store_search_clears_stale_results_and_empty_home_uses_distinct_key() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        s.store_home = None;
        s.store_ext.home_error = None;
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("store-loading-body").is_some());
        assert!(rt.presented("store-empty-body").is_none());

        rt.update(|s, _| {
            s.store_home = Some(exo_rpc::StoreHome {
                ok: true,
                hero: Vec::new(),
                shelves: Vec::new(),
                ..Default::default()
            });
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("store-empty-body").is_some());
        assert!(rt.presented("store-empty-retry").is_some());
        assert!(rt.presented("store-loading-body").is_none());

        rt.update(|s, _| {
            s.store_query.text = "hades".into();
            s.store_search_results = Some(vec![StoreTile {
                app_id: "1145350".into(),
                name: "Hades II".into(),
                ..Default::default()
            }]);
            s.store_query.text = "silksong".into();
            s.store_on_query_edited();
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("store-search-loading").is_some());
        assert!(rt.presented("store-tile-search-1145350").is_none());

        rt.update(|s, _| {
            s.store_ext.search_pending = false;
            s.store_ext.search_error = Some("Search couldn’t finish.".into());
            s.store_search_results = None;
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("store-search-retry").is_some());
        assert!(rt.presented("store-tile-search-1145350").is_none());
    }

    #[test]
    fn store_wishlist_uses_store_viewport_and_dedupes_duplicates() {
        let mut s = AppState::with_demo_games();
        s.lib.grid_width = 240.0;
        s.store_ext.wishlist_loaded = true;
        s.store_ext.wishlist = vec![
            StoreTile {
                app_id: "999001".into(),
                name: "Silksong".into(),
                discount: 25,
                price_text: Some("$29.99".into()),
                wished: true,
                ..Default::default()
            },
            StoreTile {
                app_id: "999001".into(),
                name: "Silksong Duplicate".into(),
                discount: 25,
                price_text: Some("$29.99".into()),
                wished: true,
                ..Default::default()
            },
            StoreTile {
                app_id: "999002".into(),
                name: "Another Game".into(),
                discount: 25,
                price_text: Some("$19.99".into()),
                wished: true,
                ..Default::default()
            },
        ];
        s.switch_room(Room::Store);
        s.store_tab = 1;
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (r1, _) = rt.presented("store-tile-wish-sale-999001").unwrap();
        let (r2, _) = rt.presented("store-tile-wish-sale-999002").unwrap();
        assert!(
            (r1[1] - r2[1]).abs() <= 1.0,
            "wishlist tiles must lay out across Store viewport, not Library's 240px width: r1={r1:?} r2={r2:?}"
        );
    }

    #[test]
    fn store_shelf_paging_arrows_and_featured_pager_work() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Store);
        let items: Vec<StoreTile> = (0..14)
            .map(|i| StoreTile {
                app_id: format!("8800{i}"),
                name: format!("Shelf Game {i}"),
                price_text: Some("$19.99".into()),
                ..Default::default()
            })
            .collect();
        s.store_home = Some(exo_rpc::StoreHome {
            ok: true,
            hero: items.iter().take(3).cloned().collect(),
            shelves: vec![exo_rpc::StoreShelf {
                id: "featured-shelf".into(),
                title: "Featured Shelf".into(),
                items,
            }],
            ..Default::default()
        });
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (pip0, _) = rt.presented("hero-dot-0").expect("hero-dot-0");
        assert!(pip0[2] >= 24.0 && pip0[3] >= 24.0);
        let (p1x, p1y) = rt.find("hero-dot-1").expect("hero-dot-1");
        rt.pointer_down(p1x, p1y);
        rt.pointer_up(p1x, p1y);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.store_hero_index, 1);

        assert!(
            rt.presented("shelf-prev-0").is_none(),
            "an arrow with nowhere to go is not shown"
        );
        rt.frame(3.0 / 60.0);
        assert_eq!(rt.state.store_shelf_x[0], 0.0);

        let (next_x, next_y) = rt.find("shelf-next-0").expect("next");
        rt.pointer_down(next_x, next_y);
        rt.pointer_up(next_x, next_y);
        rt.frame(4.0 / 60.0);
        let metrics = rt.state.store_shelf_metrics(Some(0));
        assert!(metrics.columns >= 2);
        assert!(
            rt.state.store_shelf_x[0] >= metrics.stride(),
            "shelf next must advance by at least one card stride"
        );
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(rt.presented("shelf-prev-0").is_some());
    }

    #[test]
    fn featured_pager_reaches_every_featured_game_and_never_turns_itself() {
        for (win_w, win_h) in [(1296.0_f32, 808.0_f32), (1920.0_f32, 1080.0_f32)] {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Store);
            s.settings.reduce_motion = false;
            s.chrome.window_focused = true;
            s.pc.mouse_panel_window_visible = true;
            s.store_ext.room_visible_since = None;
            s.store_home = Some(exo_rpc::StoreHome {
                ok: true,
                hero: (0..6)
                    .map(|i| StoreTile {
                        app_id: format!("7700{i}"),
                        name: format!("Featured Pick {i}"),
                        price_text: Some("$29.99".into()),
                        ..Default::default()
                    })
                    .collect(),
                shelves: Vec::new(),
                ..Default::default()
            });
            let mut rt = Runtime::new(s, shell::view, (win_w, win_h), Env::new(true, 1.0));
            rt.poll = Some(|st, now, tx| st.store_tick_with_tx(now, Some(tx)));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            assert!(rt.a11y_json().contains("1 of 6"));
            for i in 0..6 {
                let (dot, _) = rt
                    .presented(&format!("hero-dot-{i}"))
                    .unwrap_or_else(|| panic!("hero-dot-{i} must be presented"));
                assert!(dot[0] + dot[2] <= win_w && dot[1] + dot[3] <= win_h);
            }
            rt.frame(60.0);
            assert_eq!(rt.state.store_hero_index, 0, "the pager has no autoplay");

            let (x, y) = rt.find("hero-dot-4").expect("fifth pick");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(60.1);
            rt.settle_all();
            rt.frame(60.2);
            assert_eq!(rt.state.store_hero_index, 4);
            assert!(rt.a11y_json().contains("5 of 6"));
            assert!(rt.a11y_json().contains("Featured Pick 4, open"));
        }
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_store_proof() {
        std::thread::Builder::new()
            .name("store-proof".into())
            .stack_size(32 * 1024 * 1024)
            .spawn(render_store_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_store_proof_inner() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::store_media::ShownMedia;
        use exo_rpc::{
            Game, StoreGame, StoreHome, StoreLowest, StoreMedia, StoreOffer, StoreOtherOffers,
            StoreRecentReviews, StoreShelf, StoreSpec, remote_art,
        };
        use rune::ImageCache;

        let out_dir = exo_kit::proof::out_dir("exo-proofs-store");
        let art_dir = std::env::var_os("EXO_PROOF_ART").map(std::path::PathBuf::from);
        let only = std::env::var("EXO_PROOF_ONLY").ok();

        let synth = |cache: &ImageCache, w: u32, h: u32, seed: u32| -> rune::Image {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            let hue = (seed % 7) as f32;
            for y in 0..h {
                for x in 0..w {
                    let tx = x as f32 / w as f32;
                    let ty = y as f32 / h as f32;
                    let glow =
                        (1.0 - ((tx - 0.68).powi(2) + (ty - 0.36).powi(2)).sqrt() * 1.7).max(0.0);
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i] = (30.0 + hue * 14.0 + glow * 190.0) as u8;
                    rgba[i + 1] = (24.0 + (6.0 - hue) * 9.0 + glow * 90.0) as u8;
                    rgba[i + 2] = (40.0 + ty * 40.0 + glow * 40.0) as u8;
                    rgba[i + 3] = 255;
                }
            }
            let img = cache.rgba(w, h, rgba);
            let _ = img.wait();
            img
        };
        let load = |cache: &ImageCache, file: &str, w: u32, h: u32, seed: u32| -> rune::Image {
            let decoded = art_dir
                .as_ref()
                .and_then(|dir| image::open(dir.join(file)).ok())
                .map(|img| {
                    if img.width() > w {
                        img.resize(w, h * 2, image::imageops::FilterType::Lanczos3)
                            .to_rgba8()
                    } else {
                        img.to_rgba8()
                    }
                });
            match decoded {
                Some(rgba) => {
                    let (w, h) = rgba.dimensions();
                    let img = cache.rgba(w, h, rgba.into_raw());
                    let _ = img.wait();
                    img
                }
                None => synth(cache, w, h, seed),
            }
        };
        let seed_url = |s: &AppState, url: &str, img: &rune::Image, dims: &[f32]| {
            for &max_dim in dims {
                let dim = bucket_dim(max_dim);
                let key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(url));
                s.images
                    .borrow_mut()
                    .insert(key, Some(img.clone()), CacheRoom::Store, dim, 1.0);
            }
        };

        let money = |cents: i64| exo_rpc::types::format_cents(cents, Some("USD"));
        let tile = |id: &str, name: &str, now: i64, was: i64| -> StoreTile {
            let discount = if was > now && was > 0 {
                (((was - now) as f64 / was as f64) * 100.0).round() as i32
            } else {
                0
            };
            StoreTile {
                app_id: id.into(),
                name: name.into(),
                final_cents: Some(now),
                initial: Some(was),
                discount,
                currency: Some("USD".into()),
                price_text: Some(money(now)),
                was_text: (discount > 0).then(|| money(was)),
                review: Some("Very Positive".into()),
                review_percent: Some(91),
                ..Default::default()
            }
        };
        let silksong = tile("1030300", "Hollow Knight: Silksong", 1999, 1999);
        let hero = vec![
            silksong.clone(),
            tile("1086940", "Baldur’s Gate 3", 4799, 5999),
            tile("1145350", "Hades II", 2999, 2999),
            tile("2358720", "Black Myth: Wukong", 5999, 5999),
            tile("553850", "Helldivers 2", 3999, 3999),
        ];
        let deals = vec![
            tile("1091500", "Cyberpunk 2077", 2999, 5999),
            tile("870780", "Control Ultimate Edition", 999, 3999),
            tile("292030", "The Witcher 3: Wild Hunt", 799, 3999),
            tile("1086940", "Baldur’s Gate 3", 4799, 5999),
            tile("814380", "Sekiro: Shadows Die Twice", 2999, 5999),
        ];
        let covers: Vec<StoreTile> = [
            ("2246340", "Monster Hunter Wilds"),
            ("2358720", "Black Myth: Wukong"),
            ("553850", "Helldivers 2"),
            ("1627720", "Lies of P"),
            ("1145350", "Hades II"),
            ("2379780", "Balatro"),
            ("1888160", "Armored Core VI"),
            ("1966720", "Lethal Company"),
            ("1817230", "Hi-Fi Rush"),
            ("1649240", "Returnal"),
        ]
        .iter()
        .map(|(id, name)| tile(id, name, 4999, 4999))
        .collect();
        let wishes = vec![
            tile("2215430", "Ghost of Tsushima", 3999, 5999),
            tile("1174180", "Red Dead Redemption 2", 1979, 5999),
            tile("1332010", "Stray", 1799, 2999),
            tile("1627720", "Lies of P", 5999, 5999),
            tile("1145350", "Hades II", 2999, 2999),
            tile("2379780", "Balatro", 1499, 1499),
            tile("814380", "Sekiro: Shadows Die Twice", 5999, 5999),
        ];

        let shots: Vec<String> = (1..7)
            .map(|i| format!("https://shared.fastly.steamstatic.com/proof_{i}.1920x1080.jpg"))
            .collect();
        let trailer_thumb = "https://shared.fastly.steamstatic.com/proof_trailer.jpg";

        let base_state = || {
            let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 512 << 20);
            let mut s = AppState::with_demo_games();
            s.media.playback = None;
            s.switch_room(Room::Store);
            s.games = vec![Game {
                id: "steam:367520".into(),
                title: "Hollow Knight".into(),
                store: "steam".into(),
                owned: true,
                installed: true,
                ..Default::default()
            }];
            let mut ids: Vec<&str> = Vec::new();
            for t in hero.iter().chain(&deals).chain(&covers).chain(&wishes) {
                if !ids.contains(&t.app_id.as_str()) {
                    ids.push(t.app_id.as_str());
                }
            }
            let heroes = ["1030300", "1086940", "1332010"];
            for (n, id) in ids.iter().enumerate() {
                let seed = n as u32;
                for (kind, w, h) in [
                    ("hero", 1920, 620),
                    ("logo", 640, 240),
                    ("header", 460, 215),
                    ("poster", 300, 450),
                ] {
                    let file = match kind {
                        "hero" => "library_hero.jpg",
                        "logo" => "logo.png",
                        "header" => "header.jpg",
                        _ => "library_600x900.jpg",
                    };
                    if kind == "logo" && art_dir.is_none() {
                        continue;
                    }
                    if kind == "hero" && !heroes.contains(id) {
                        continue;
                    }
                    let img = load(&cache, &format!("{id}_{file}"), w, h, seed);
                    let dims: &[f32] = match kind {
                        "hero" => &[1440.0],
                        "logo" => &[640.0],
                        "header" => &[480.0],
                        _ => &[360.0],
                    };
                    seed_url(&s, &StoreArt::steam_url(id, kind), &img, dims);
                }
            }
            for (i, url) in shots.iter().enumerate() {
                let img = load(&cache, &format!("shot_{}.jpg", i + 1), 600, 338, i as u32);
                seed_url(&s, url, &img, &[600.0, 1920.0]);
                let small = crate::store_media::thumb_of_screenshot(url);
                seed_url(&s, &small, &img, &[600.0]);
            }
            let thumb = load(&cache, "shot_0.jpg", 600, 338, 2);
            seed_url(&s, trailer_thumb, &thumb, &[600.0, 1440.0]);
            s.image_cache = Some(cache);
            s.store_home = Some(StoreHome {
                ok: true,
                hero: hero.clone(),
                shelves: vec![
                    StoreShelf {
                        id: "new".into(),
                        title: "New and trending".into(),
                        items: covers.clone(),
                    },
                    StoreShelf {
                        id: "upcoming".into(),
                        title: "Most anticipated".into(),
                        items: covers.iter().rev().cloned().collect(),
                    },
                    StoreShelf {
                        id: "specials".into(),
                        title: "On sale".into(),
                        items: deals.clone(),
                    },
                ],
                ..Default::default()
            });
            s.store_ext.wishlist_loaded = true;
            s.store_ext.wishlist = wishes.clone();
            s.store_ext.room_visible_since = None;
            let now = s.clock_now();
            s.store_keep_cached_game(
                StoreGame {
                    ok: true,
                    app_id: "1030300".into(),
                    name: "Hollow Knight: Silksong".into(),
                    description: Some("Hornet climbs a haunted kingdom of silk and song.".into()),
                    developers: vec!["Team Cherry".into()],
                    genres: vec!["Metroidvania".into()],
                    ..Default::default()
                },
                now,
            );
            s
        };

        let spec = |label: &str, min: &str, rec: &str, mine: Option<&str>, meets: Option<&str>| {
            StoreSpec {
                label: label.into(),
                minimum: Some(min.into()),
                recommended: Some(rec.into()),
                mine: mine.map(Into::into),
                meets: meets.map(Into::into),
            }
        };
        let stray = || {
            StoreGame {
            ok: true,
            app_id: "1332010".into(),
            name: "Stray".into(),
            description: Some(
                "You are a stray cat, lost and cut off from your family in a walled city of robots, machines and old neon. Climb, sneak and solve your way back to the surface with a small drone called B-12.\n\nSingle player, about 6 hours to finish. Full controller support.".into(),
            ),
            released: Some("Jul 19, 2022".into()),
            developers: vec!["BlueTwelve Studio".into()],
            publishers: vec!["Annapurna Interactive".into()],
            genres: vec!["Adventure".into(), "Indie".into()],
            tags: ["Adventure", "Cats", "Cyberpunk", "Puzzle", "Atmospheric"]
                .iter()
                .map(|t| (*t).to_string())
                .collect(),
            review_word: Some("Overwhelmingly Positive".into()),
            review_percent: Some(97),
            review_count: 94210,
            discount: 40,
            controller: Some("full".into()),
            languages: [
                "English", "French", "Italian", "German", "Spanish", "Japanese", "Korean",
                "Polish", "Portuguese", "Russian", "Chinese", "Thai", "Turkish", "Arabic",
            ]
            .iter()
            .map(|t| (*t).to_string())
            .collect(),
            offers: vec![StoreOffer {
                store: "1".into(),
                name: "Steam".into(),
                final_cents: Some(1799),
                initial: Some(2999),
                discount: 40,
                currency: Some("USD".into()),
                price_text: Some("$17.99".into()),
                was_text: Some("$29.99".into()),
                url: "https://store.steampowered.com/app/1332010".into(),
            }],
            media: vec![StoreMedia {
                thumb: trailer_thumb.into(),
                av1: Some("https://video.akamai.steamstatic.com/proof/dash_av1.mpd".into()),
                hls: None,
            }],
            screenshots: shots.clone(),
            fit: Some("recommended".into()),
            specs: vec![
                spec("OS", "Windows 10", "Windows 10", Some("Windows 11"), Some("recommended")),
                spec("Processor", "i5-2300", "Ryzen 5 1600", Some("Ryzen 5 5600X"), Some("recommended")),
                spec("Graphics", "GTX 650 Ti", "GTX 780", Some("RTX 3070"), Some("recommended")),
                spec("Memory", "8 GB", "8 GB", Some("16 GB"), Some("recommended")),
                spec("Storage", "10 GB", "10 GB", Some("483 GB free"), Some("recommended")),
                spec("DirectX", "DirectX 12", "DirectX 12", Some("DirectX 12"), Some("recommended")),
            ],
            ..Default::default()
        }
        };
        let stray_state = || {
            let mut s = base_state();
            s.open_store_game("1332010");
            s.store_ext.seed = Some(wishes[2].clone());
            s.store_ext.from_shelf = Some("new".into());
            s.store_game = Some(stray());
            s.store_ext.wishlist.retain(|t| t.app_id != "1332010");
            s.store_offers = Some(StoreOtherOffers {
                ok: true,
                offers: vec![StoreOffer {
                    store: "7".into(),
                    name: "GOG".into(),
                    final_cents: Some(1999),
                    initial: Some(2999),
                    discount: 33,
                    currency: Some("USD".into()),
                    price_text: Some("$19.99".into()),
                    was_text: Some("$29.99".into()),
                    url: "https://www.gog.com/en/game/stray".into(),
                }],
                lowest: Some(StoreLowest {
                    final_cents: 1499,
                    at: "2026-06-28T00:00:00Z".into(),
                }),
            });
            s.store_ext.recent_reviews = Some(StoreRecentReviews {
                ok: true,
                word: Some("Very Positive".into()),
                percent: Some(94),
                count: 842,
            });
            s.store_ext.page_needs_focus = false;
            s
        };

        let mut proof = exo_kit::proof::Proof::new();
        type Act = Box<dyn Fn(&mut Runtime<AppState>)>;
        let mut capture =
            |name: &str, state: AppState, (w, h): (u32, u32), scale: f32, act: Option<Act>| {
                if only.as_deref().is_some_and(|o| !name.contains(o)) {
                    return;
                }
                let mut rt =
                    exo_kit::proof::Proof::runtime(state, shell::view, (w as f32, h as f32), scale);
                let mut clock = 0.0;
                let mut step = |rt: &mut Runtime<AppState>| {
                    for _ in 0..3 {
                        clock += 1.0 / 60.0;
                        rt.frame(clock);
                        rt.settle_all();
                    }
                };
                step(&mut rt);
                if let Some(act) = act {
                    act(&mut rt);
                    step(&mut rt);
                }
                let size = (
                    (w as f32 * scale).round() as u32,
                    (h as f32 * scale).round() as u32,
                );
                let path = out_dir.join(format!("{name}-{}x{}.png", size.0, size.1));
                proof.save(&mut rt, size, &path);
            };

        let scroll = |y: f32| -> Option<Act> {
            Some(Box::new(move |rt: &mut Runtime<AppState>| {
                rt.update(|_, tx| tx.scroll_to_instant("room-store-scroll", 0.0, y));
            }))
        };
        let focus = |key: &'static str| -> Option<Act> {
            Some(Box::new(move |rt: &mut Runtime<AppState>| {
                rt.update(|_, tx| tx.focus(key, true));
            }))
        };
        let hover = |key: &'static str, y: f32| -> Option<Act> {
            Some(Box::new(move |rt: &mut Runtime<AppState>| {
                if y > 0.0 {
                    rt.update(|_, tx| tx.scroll_to_instant("room-store-scroll", 0.0, y));
                    rt.frame(1.0);
                    rt.settle_all();
                }
                if let Some((x, y)) = rt.find(key) {
                    rt.pointer_move(x, y);
                }
            }))
        };

        capture("home-mockup", base_state(), (1280, 800), 1.6, None);
        capture("game-mockup", stray_state(), (1280, 800), 1.6, None);

        for size in [(1280u32, 800u32), (1920u32, 1080u32)] {
            capture("home", base_state(), size, 1.0, None);
            capture("home-scrolled", base_state(), size, 1.0, scroll(420.0));
            capture("home-bottom", base_state(), size, 1.0, scroll(4000.0));
            capture(
                "home-focus-buy",
                base_state(),
                size,
                1.0,
                focus("store-hero-buy"),
            );
            capture(
                "home-focus-cover",
                base_state(),
                size,
                1.0,
                focus("store-tile-shelf-new-2246340"),
            );
            capture(
                "home-focus-deal",
                base_state(),
                size,
                1.0,
                focus("store-tile-shelf-specials-1091500"),
            );
            capture(
                "home-hover-cover",
                base_state(),
                size,
                1.0,
                hover("store-tile-shelf-new-2358720", 420.0),
            );
            capture(
                "home-hover-row",
                base_state(),
                size,
                1.0,
                hover("store-tile-home-wish-1174180", 0.0),
            );

            let mut busy = base_state();
            busy.store_ext.offer_busy.insert("1".into());
            busy.store_ext.wishlist_busy = true;
            capture("home-busy", busy, size, 1.0, None);

            let mut errors = base_state();
            errors.store_ext.home_error = Some("The store didn’t refresh.".into());
            errors.store_ext.offer_errors.insert(
                "1".into(),
                "Steam’s page couldn’t be opened. Try again.".into(),
            );
            errors.store_ext.wishlist_toggle_error = errors.store_home.as_ref().and_then(|home| {
                Some(crate::store_page::WishlistToggleError {
                    tile: home.hero.first()?.clone(),
                    on: true,
                    from_page: false,
                    message: "Wishlist couldn’t update.".into(),
                })
            });
            capture("home-errors", errors, size, 1.0, None);

            let mut soon = base_state();
            if let Some(home) = soon.store_home.as_mut() {
                home.hero[0].soon = true;
                home.hero[0].when = Some("Oct 23".into());
                home.hero[0].price_text = None;
                home.hero[0].final_cents = None;
                home.hero[0].initial = None;
                home.hero[0].name = "The Extraordinarily Long Chronicle of a Game With a Name That Never Seems to End".into();
                home.hero[0].app_id = "999999".into();
                for t in &mut home.shelves[2].items {
                    t.name = format!("{} Complete Definitive Anniversary Collection", t.name);
                }
            }
            soon.store_ext.wishlist[0].name =
                "Ghost of Tsushima Director’s Cut Complete Anniversary Edition".into();
            capture("home-long-soon", soon, size, 1.0, None);

            let mut no_wish = base_state();
            no_wish.store_ext.wishlist.clear();
            capture("home-no-wishlist", no_wish, size, 1.0, None);

            let mut loading_wish = base_state();
            loading_wish.store_ext.wishlist_loaded = false;
            loading_wish.store_ext.wishlist.clear();
            capture("home-wishlist-loading", loading_wish, size, 1.0, None);

            let mut loading = base_state();
            loading.store_home = None;
            capture("home-loading", loading, size, 1.0, None);

            let mut down = base_state();
            down.store_home = None;
            down.store_ext.home_error = Some("Exo couldn’t reach the store. Try again.".into());
            capture("home-unreachable", down, size, 1.0, None);

            let mut empty = base_state();
            empty.store_home = Some(StoreHome {
                ok: true,
                ..Default::default()
            });
            empty.store_ext.wishlist.clear();
            capture("home-empty", empty, size, 1.0, None);

            let mut large = base_state();
            large.settings.text_size = Some("large".into());
            capture("home-large-text", large, size, 1.0, None);

            let mut wish = base_state();
            wish.store_tab = 1;
            wish.store_ext.wishlist[4].price_text = None;
            capture("wishlist", wish, size, 1.0, None);

            let mut wish_wait = base_state();
            wish_wait.store_tab = 1;
            wish_wait.store_ext.wishlist_loaded = false;
            capture("wishlist-loading", wish_wait, size, 1.0, None);

            let mut wish_empty = base_state();
            wish_empty.store_tab = 1;
            wish_empty.store_ext.wishlist.clear();
            capture("wishlist-empty", wish_empty, size, 1.0, None);

            let mut wish_down = base_state();
            wish_down.store_tab = 1;
            wish_down.store_ext.wishlist_loaded = false;
            wish_down.store_ext.wishlist_load_error =
                Some("Unable to load the wishlist. Try again.".into());
            capture("wishlist-unavailable", wish_down, size, 1.0, None);

            let searching =
                |results: Option<Vec<StoreTile>>, pending: bool, error: Option<&str>| {
                    let mut s = base_state();
                    s.store_query.text = "witch".into();
                    s.store_query.sync_invariants();
                    s.store_ext.search_observed_query = "witch".into();
                    s.store_ext.search_query_sent = "witch".into();
                    s.store_search_results = results;
                    s.store_ext.search_pending = pending;
                    s.store_ext.search_error = error.map(Into::into);
                    s
                };
            capture(
                "search",
                searching(Some(deals.clone()), false, None),
                size,
                1.0,
                None,
            );
            capture(
                "search-loading",
                searching(None, true, None),
                size,
                1.0,
                None,
            );
            capture(
                "search-empty",
                searching(Some(Vec::new()), false, None),
                size,
                1.0,
                None,
            );
            capture(
                "search-error",
                searching(
                    None,
                    false,
                    Some("Search couldn’t reach the store. Try again."),
                ),
                size,
                1.0,
                None,
            );
            capture(
                "search-focus",
                searching(Some(deals.clone()), false, None),
                size,
                1.0,
                focus("store-search-input"),
            );

            let mut all = base_state();
            all.store_ext.see_all = Some("new".into());
            capture("see-all", all, size, 1.0, None);

            capture("game", stray_state(), size, 1.0, None);
            capture("game-scrolled", stray_state(), size, 1.0, scroll(420.0));
            capture("game-bottom", stray_state(), size, 1.0, scroll(4000.0));
            capture(
                "game-focus-back",
                stray_state(),
                size,
                1.0,
                focus("sg-back"),
            );
            capture(
                "game-focus-shot",
                stray_state(),
                size,
                1.0,
                focus("sg-thumb-shot-1"),
            );
            capture(
                "game-hover-shot",
                stray_state(),
                size,
                1.0,
                hover("sg-thumb-shot-1", 0.0),
            );

            let mut trailer = stray_state();
            trailer.store_ext.shown_media = Some(ShownMedia::Trailer(0));
            capture("game-trailer", trailer, size, 1.0, scroll(360.0));

            let mut lightbox = stray_state();
            lightbox.store_open_lightbox(1);
            capture("game-lightbox", lightbox, size, 1.0, None);

            let mut owned = stray_state();
            owned.games.push(Game {
                id: "steam:1332010".into(),
                title: "Stray".into(),
                store: "steam".into(),
                owned: true,
                installed: true,
                ..Default::default()
            });
            capture("game-owned", owned, size, 1.0, None);

            let mut waiting = stray_state();
            waiting.store_game = None;
            waiting.store_offers = None;
            waiting.store_ext.recent_reviews = None;
            waiting.store_ext.game_loading = true;
            capture("game-loading", waiting, size, 1.0, None);

            let mut failed = stray_state();
            failed.store_game = None;
            failed.store_ext.game_error = Some("Exo couldn’t reach the store. Try again.".into());
            capture("game-unreachable", failed, size, 1.0, None);

            let mut trouble = stray_state();
            trouble.store_ext.offer_busy.insert("1".into());
            trouble.store_ext.wishlist_toggle_error =
                trouble
                    .store_ext
                    .seed
                    .clone()
                    .map(|tile| crate::store_page::WishlistToggleError {
                        tile,
                        on: true,
                        from_page: true,
                        message: "Wishlist couldn’t update.".into(),
                    });
            trouble.store_ext.gg_error = Some("Unable to open that link. Try again.".into());
            capture("game-busy-errors", trouble, size, 1.0, None);

            let mut long = stray_state();
            if let Some(g) = long.store_game.as_mut() {
                g.app_id = "999999".into();
                g.name = "The Extraordinarily Long Chronicle of a Game With a Name That Never Seems to End".into();
                g.developers = vec!["A Very Long Studio Name Collective of Northern Europe".into()];
                g.coming_soon = true;
                g.released = Some("Q4 2027".into());
                g.offers[0].price_text = None;
                g.offers[0].final_cents = None;
                g.offers[0].initial = None;
                g.offers[0].discount = 0;
                g.fit = Some("below".into());
                g.specs[2].meets = Some("below".into());
                g.specs[4].meets = Some("below".into());
                g.specs[4].mine = Some("4 GB free".into());
            }
            long.store_ext.seed = Some(StoreTile {
                app_id: "999999".into(),
                soon: true,
                ..Default::default()
            });
            capture("game-long-soon-below", long, size, 1.0, None);

            let mut large = stray_state();
            large.settings.text_size = Some("large".into());
            capture("game-large-text", large, size, 1.0, None);
        }
        capture("home-125", base_state(), (1536, 864), 1.25, None);
        capture("game-125", stray_state(), (1536, 864), 1.25, None);

        let pale = |mut s: AppState, id: &str, logo: bool| {
            let cache = s.image_cache.as_ref().expect("proof cache");
            let mut rgba = Vec::with_capacity(960 * 310 * 4);
            for y in 0..310_u32 {
                for x in 0..960_u32 {
                    let haze = ((x as f32 / 70.0).sin() * (y as f32 / 45.0).cos() * 9.0) as i32;
                    let tone = (236 + haze + (x / 120) as i32).clamp(0, 255) as u8;
                    rgba.extend_from_slice(&[tone, tone, tone.saturating_add(4), 255]);
                }
            }
            let art = cache.rgba(960, 310, rgba);
            let _ = art.wait();
            seed_url(&s, &StoreArt::steam_url(id, "hero"), &art, &[1440.0]);
            if !logo {
                let missing = cache.load_capped(b"none".to_vec(), 640.0, 1.0);
                let _ = missing.wait();
                seed_url(&s, &StoreArt::steam_url(id, "logo"), &missing, &[640.0]);
            }
            s.store_ext.page_needs_focus = false;
            s
        };
        let long_pitch = || {
            let mut s = base_state();
            let now = s.clock_now();
            s.store_keep_cached_game(
                StoreGame {
                    ok: true,
                    app_id: "1030300".into(),
                    name: "Hollow Knight: Silksong".into(),
                    description: Some(
                        "Hollow Knight: Silksong is a runs-based, high-stakes climb through a haunted kingdom ruled by silk and song, where every bell you ring wakes something older.\n\nMaster Hornet’s needle."
                            .into(),
                    ),
                    developers: vec!["Team Cherry".into()],
                    genres: vec!["Metroidvania".into()],
                    ..Default::default()
                },
                now,
            );
            s
        };
        let long_about = |open: bool| {
            let mut s = stray_state();
            if let Some(game) = s.store_game.as_mut() {
                let paragraph = "Explore the walled city at your own pace, from the neon slums to the rooftops, and learn what the robots remember about the people who built it. ";
                game.description = Some(format!(
                    "## A cat in a city of robots\n\n{}\n\n## Small paws, big problems\n\n{}\n\n## Your friend B-12\n\n{}",
                    paragraph.repeat(4),
                    paragraph.repeat(4),
                    paragraph.repeat(3)
                ));
            }
            s.store_ext.about_expanded = open;
            s
        };
        for size in [(1280u32, 800u32), (1920u32, 1080u32)] {
            capture(
                "home-pale",
                pale(base_state(), "1030300", true),
                size,
                1.0,
                None,
            );
            capture(
                "home-pale-title",
                pale(long_pitch(), "1030300", false),
                size,
                1.0,
                None,
            );
            capture(
                "home-pale-scrolled",
                pale(base_state(), "1030300", true),
                size,
                1.0,
                scroll(300.0),
            );
            capture(
                "game-pale",
                pale(stray_state(), "1332010", true),
                size,
                1.0,
                None,
            );
            capture("home-long-pitch", long_pitch(), size, 1.0, None);
            capture(
                "game-long-about",
                long_about(false),
                size,
                1.0,
                scroll(460.0),
            );
            capture(
                "game-about-open",
                long_about(true),
                size,
                1.0,
                scroll(460.0),
            );
        }
    }

    #[test]
    fn featured_logo_replaces_the_title_in_the_same_box_and_a_failed_logo_shows_the_title() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use exo_rpc::{StoreHome, remote_art};
        use rune::ImageCache;
        use std::sync::Arc;

        let run = |app_id: &str, logo: Option<bool>| {
            let cache = ImageCache::with_budget(Arc::new(|| {}), 32 << 20);
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Store);
            let dim = bucket_dim(640.0);
            let key = format!(
                "rem:{}@{dim:.0}",
                remote_art::canonical_cache_key(&StoreArt::steam_url(app_id, "logo"))
            );
            if let Some(good) = logo {
                let image = if good {
                    cache.rgba(64, 32, vec![255u8; 64 * 32 * 4])
                } else {
                    cache.load_capped(b"not a logo".to_vec(), dim, 1.0)
                };
                let _ = image.wait();
                s.images
                    .borrow_mut()
                    .insert(key, Some(image), CacheRoom::Store, dim, 1.0);
            }
            s.image_cache = Some(cache);
            s.store_home = Some(StoreHome {
                ok: true,
                hero: vec![StoreTile {
                    app_id: app_id.into(),
                    name: "Hollow Knight: Silksong".into(),
                    price_text: Some("$19.99".into()),
                    ..Default::default()
                }],
                ..Default::default()
            });
            let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt
        };

        let with_logo = run("3010850", Some(true));
        assert!(with_logo.presented("store-hero-logo-3010850").is_some());
        assert!(with_logo.presented("store-hero-title-3010850").is_none());
        assert!(with_logo.a11y_json().contains("Hollow Knight: Silksong"));

        let failed = run("3010851", Some(false));
        assert!(failed.presented("store-hero-title-3010851").is_some());
        assert!(failed.presented("store-hero-logo-3010851").is_none());

        let (buy_logo, _) = with_logo.presented("store-hero-buy").expect("buy");
        let (buy_title, _) = failed.presented("store-hero-buy").expect("buy");
        assert!(
            (buy_logo[1] - buy_title[1]).abs() <= 0.5,
            "a logo must not move the buy row: {buy_logo:?} {buy_title:?}"
        );
    }

    const HOST_LOGO: &str = "900001";
    const ICON_BUTTON_MAX: f32 = 48.0;

    fn host_tile(app_id: &str, name: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut tile = serde_json::json!({
            "appId": app_id, "name": name, "final": null, "initial": null, "discount": 0,
            "currency": null, "priceText": null, "wasText": null, "review": null,
            "reviewPercent": null, "free": false, "art": null, "soon": false, "when": null,
            "wished": false, "similarTo": []
        });
        for (key, value) in extra.as_object().expect("tile fields") {
            tile[key] = value.clone();
        }
        tile
    }

    fn host_sale() -> serde_json::Value {
        serde_json::json!({
            "final": 1999, "initial": 3999, "discount": 50, "currency": "USD",
            "priceText": "$19.99", "wasText": "$39.99", "review": "Very Positive",
            "reviewPercent": 91
        })
    }

    fn host_heroes() -> Vec<serde_json::Value> {
        vec![
            host_tile(HOST_LOGO, "Lantern Road", host_sale()),
            host_tile("900002", "Quiet Harbour", serde_json::json!({})),
            host_tile(
                "900003",
                "Tide Engine",
                serde_json::json!({ "soon": true, "when": "Q1 2027" }),
            ),
            host_tile(
                "900004",
                "Paper Kites",
                serde_json::json!({ "free": true, "final": 0 }),
            ),
            host_tile("900005", "Hades II", host_sale()),
        ]
    }

    fn host_row(prefix: u32, count: u32) -> Vec<serde_json::Value> {
        (0..count)
            .map(|i| {
                let extra = match i % 3 {
                    0 => host_sale(),
                    1 => serde_json::json!({}),
                    _ => serde_json::json!({ "soon": true }),
                };
                host_tile(
                    &format!("{}", prefix + i),
                    &format!("Row Game {}", prefix + i),
                    extra,
                )
            })
            .collect()
    }

    fn host_state() -> AppState {
        let mut state = AppState::with_demo_games();
        state.switch_room(Room::Store);
        let mut home: exo_rpc::StoreHome = serde_json::from_value(serde_json::json!({
            "ok": true,
            "at": "2026-11-30T09:00:00.0000000+00:00",
            "hero": host_heroes(),
            "shelves": [
                { "id": "specials", "title": "On sale", "items": host_row(910_000, 6) },
                { "id": "new", "title": "New and trending", "items": host_row(920_000, 14) },
                { "id": "top", "title": "Top sellers", "items": host_row(930_000, 3) }
            ]
        }))
        .expect("host home");
        crate::store_page::sanitize_store_home(&mut home);
        state.store_ensure_shelf_slots(home.shelves.len());
        state.store_home = Some(home);
        state.store_ext.wishlist = Vec::new();
        state.store_ext.wishlist_loaded = false;
        state.store_ext.wishlist_load_error =
            Some("Your wishlist could not be read. Try again.".into());

        let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 32 << 20);
        let dim = crate::image_cache::bucket_dim(640.0);
        for hero in host_heroes() {
            let app_id = hero["appId"].as_str().expect("app id");
            let image = if app_id == HOST_LOGO {
                cache.rgba(64, 32, vec![255u8; 64 * 32 * 4])
            } else {
                cache.load_capped(b"not a logo".to_vec(), dim, 1.0)
            };
            let _ = image.wait();
            let url = StoreArt::steam_url(app_id, "logo");
            state.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim:.0}",
                    exo_rpc::remote_art::canonical_cache_key(&url)
                ),
                Some(image),
                crate::image_cache::CacheRoom::Store,
                dim,
                1.0,
            );
        }
        state.image_cache = Some(cache);
        state
    }

    fn host_wishlist(state: &mut AppState, count: u32) {
        let mut reply: exo_rpc::StoreWishlistReply = serde_json::from_value(serde_json::json!({
            "ok": true,
            "items": host_row(940_000, count)
        }))
        .expect("host wishlist");
        for item in &mut reply.items {
            crate::store_page::sanitize_store_tile(item);
        }
        state.store_ext.wishlist = reply.items;
        state.store_ext.wishlist_loaded = true;
        state.store_ext.wishlist_load_error = None;
    }

    fn host_game(app_id: &str, name: &str, extra: serde_json::Value) -> AppState {
        let mut state = host_state();
        let seed: StoreTile =
            serde_json::from_value(host_tile(app_id, name, serde_json::json!({}))).expect("seed");
        state.store_ext.seed = Some(seed);
        state.open_store_game(app_id);
        let url = format!("https://store.steampowered.com/app/{app_id}");
        let mut reply = serde_json::json!({
            "ok": true, "appId": app_id, "name": name, "description": null, "header": null,
            "comingSoon": false, "released": null, "developers": [], "publishers": [],
            "genres": [], "metacritic": null, "reviewWord": null, "reviewPercent": null,
            "reviewCount": 0, "free": false, "tags": [], "drm": null, "account": null,
            "controller": null, "playStation": false, "languages": [],
            "offers": [{
                "store": "1", "name": "Steam", "final": null, "initial": null, "discount": 0,
                "currency": null, "priceText": null, "wasText": null, "url": url
            }],
            "media": [], "specs": [], "fit": null, "screenshots": [], "art": null
        });
        for (key, value) in extra.as_object().expect("game fields") {
            reply[key] = value.clone();
        }
        let mut game: exo_rpc::StoreGame = serde_json::from_value(reply).expect("host game");
        crate::store_page::sanitize_store_game(&mut game);
        state.store_game = Some(game);
        state.store_offers = Some(exo_rpc::StoreOtherOffers::default());
        state.store_ext.offers_failed = true;
        state.store_ext.recent_reviews = None;
        state.store_ext.reviews_failed = true;
        state
    }

    fn host_runtime(state: AppState) -> Runtime<AppState> {
        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        host_settle(&mut rt, 0.0);
        rt
    }

    fn host_settle(rt: &mut Runtime<AppState>, from: f64) {
        for step in 0..4 {
            rt.frame(from + f64::from(step) / 60.0);
            rt.settle_all();
        }
    }

    fn host_buttons(rt: &Runtime<AppState>) -> Vec<(String, String, String)> {
        let elements = rt.elements();
        let room = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("room-store-scroll"))
            .expect("store room")
            .path
            .clone();
        let room = room
            .rsplit_once('/')
            .map_or(room.as_str(), |(parent, _)| parent);
        elements
            .iter()
            .filter(|e| !e.exiting && !e.inert && e.path.starts_with(room))
            .filter(|e| matches!(e.role, "button" | "link" | "option" | "tab" | "checkbox"))
            .map(|e| {
                let key = e
                    .key
                    .clone()
                    .unwrap_or_else(|| panic!("unkeyed button {e:?}"));
                let name = e.label.clone().unwrap_or_default();
                let inside = format!("{}/", e.path);
                let words: Vec<&str> = elements
                    .iter()
                    .filter(|c| !c.exiting && c.path.starts_with(&inside))
                    .filter_map(|c| c.text.as_deref())
                    .collect();
                assert!(!name.trim().is_empty(), "{key} has no accessible name");
                let icon_sized = e.rect[2] <= ICON_BUTTON_MAX && e.rect[3] <= ICON_BUTTON_MAX;
                if words.is_empty() && e.role == "button" && icon_sized {
                    assert!(
                        e.help.as_deref().is_some_and(|tip| tip.starts_with(&name)),
                        "{key} shows no words, so its tooltip says {name:?}: {:?}",
                        e.help
                    );
                }
                assert!(
                    words.is_empty() || words.iter().any(|w| name.starts_with(w)),
                    "{key}: the name {name:?} must start with its visible label {words:?}"
                );
                (key, name, e.path.clone())
            })
            .collect()
    }

    fn scrolled_out_of_strip(rt: &Runtime<AppState>, path: &str, x: f32) -> bool {
        rt.elements().iter().any(|track| {
            let strip = track
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("store-shelf-track") || key == "sg-media-strip");
            strip
                && path.starts_with(&format!("{}/", track.path))
                && (x < track.rect[0] || x > track.rect[0] + track.rect[2])
        })
    }

    fn host_effect(s: &AppState) -> String {
        let ext = &s.store_ext;
        format!(
            "{:?}",
            (
                (
                    s.room,
                    s.store_tab,
                    &ext.see_all,
                    s.store_hero_index,
                    &s.store_query.text,
                    ext.seed.as_ref().map(|t| &t.app_id),
                ),
                (
                    s.store_game.as_ref().map(|g| &g.app_id),
                    &ext.game_error,
                    &s.notice,
                    ext.wishlist.iter().map(|t| &t.app_id).collect::<Vec<_>>(),
                    ext.wishlist_loaded,
                    (
                        &ext.wishlist_load_error,
                        &ext.wishlist_prices_error,
                        ext.wishlist_toggle_error.as_ref().map(|e| (
                            &e.tile.app_id,
                            e.on,
                            &e.message
                        )),
                    ),
                ),
                (
                    (ext.wishlist_checked_until > 0.0, ext.about_expanded),
                    ext.lightbox_index,
                    ext.shown_media.is_some(),
                    &ext.offer_errors,
                    &ext.gg_error,
                ),
                (
                    ext.media_x,
                    ext.more_scroll_x,
                    &s.store_shelf_x,
                    &ext.extra_shelf_x,
                    s.store_home.as_ref().and_then(|h| h.at.as_ref()),
                    &ext.home_error,
                ),
            )
        )
    }

    fn press_every_button(view: &str, state: impl Fn() -> AppState) -> Vec<String> {
        let first = host_runtime(state());
        let buttons = host_buttons(&first);
        drop(first);
        let mut pressed = Vec::new();
        for (key, name, path) in buttons {
            let mut rt = host_runtime(state());
            let Some((rect, _)) = rt.presented(&key) else {
                panic!("{view}: {key} disappeared on a second build");
            };
            if rect[0] + rect[2] * 0.5 > 1280.0 {
                continue;
            }
            if rect[1] + rect[3] * 0.5 > 760.0 {
                let to = (rect[1] - 360.0).max(0.0);
                rt.update(|_, tx| tx.scroll_to_instant("room-store-scroll", 0.0, to));
                host_settle(&mut rt, 1.0);
            }
            let current_page = key == format!("hero-dot-{}", rt.state.store_hero_index);
            let (x, y) = rt
                .find(&key)
                .unwrap_or_else(|| panic!("{view}: {key} cannot be found"));
            rt.pointer_move(x, y);
            host_settle(&mut rt, 2.0);
            let scrolled_away = scrolled_out_of_strip(&rt, &path, x);
            if scrolled_away {
                continue;
            }
            let before = host_effect(&rt.state);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            host_settle(&mut rt, 3.0);
            assert!(
                current_page || before != host_effect(&rt.state),
                "{view}: pressing {key} ({name:?}) at {x},{y} did nothing"
            );
            pressed.push(key);
        }
        pressed
    }

    #[test]
    fn every_hero_and_row_button_on_host_shaped_data_works_or_is_not_shown() {
        let heroes = [
            ("priced", "store-hero-buy", true),
            ("no price", "store-hero-details", false),
            ("coming soon", "store-hero-details", false),
            ("free", "store-hero-buy", true),
            ("owned", "store-hero-library", true),
        ];
        for (index, (case, primary, has_details)) in heroes.into_iter().enumerate() {
            let pressed = press_every_button(case, || {
                let mut s = host_state();
                s.store_hero_index = index;
                s
            });
            for key in [primary, "store-hero-open", "store-hero-wishlist"] {
                if key == "store-hero-wishlist" && case == "owned" {
                    continue;
                }
                assert!(
                    pressed.iter().any(|k| k == key),
                    "{case}: {key} in {pressed:?}"
                );
            }
            assert_eq!(
                pressed.iter().any(|k| k == "store-hero-game-details"),
                has_details,
                "{case}: {pressed:?}"
            );
            assert!(pressed.iter().any(|k| k == "store-home-wishlist-retry"));
            assert!(!pressed.iter().any(|k| k == "store-see-all-wishlist"));
        }

        let with_wishes = press_every_button("home with wishes", || {
            let mut s = host_state();
            host_wishlist(&mut s, 4);
            s
        });
        assert!(with_wishes.iter().any(|k| k == "store-see-all-wishlist"));
        press_every_button("home with an empty wishlist", || {
            let mut s = host_state();
            host_wishlist(&mut s, 0);
            s
        });
        for count in [0, 6] {
            press_every_button("wishlist", || {
                let mut s = host_state();
                host_wishlist(&mut s, count);
                s.store_tab = 1;
                s
            });
        }
        press_every_button("unreadable wishlist", || {
            let mut s = host_state();
            s.store_tab = 1;
            s
        });
        press_every_button("see all", || {
            let mut s = host_state();
            s.store_ext.see_all = Some("new".into());
            s
        });
        press_every_button("search", || {
            let mut s = host_state();
            s.store_query.text = "row".into();
            s.store_ext.search_observed_query = "row".into();
            s.store_ext.search_query_sent = "row".into();
            s.store_search_results = Some(
                serde_json::from_value(serde_json::Value::Array(host_row(950_000, 5)))
                    .expect("host search"),
            );
            s
        });
        press_every_button("home that did not load", || {
            let mut s = host_state();
            s.store_home = None;
            s.store_ext.home_error =
                Some("The store could not be reached. Check your connection and try again.".into());
            s
        });

        let bare = || host_game("900002", "Quiet Harbour", serde_json::json!({}));
        let rt = host_runtime(bare());
        for absent in [
            "sg-fit",
            "sg-price",
            "sg-media",
            "sg-fact-requirements",
            "sg-fact-storage",
        ] {
            assert!(
                rt.presented(absent).is_none(),
                "{absent} has no data to show"
            );
        }
        drop(rt);
        let pressed = press_every_button("bare game page", bare);
        for key in ["sg-back", "sg-offer-1", "sg-wishlist", "sg-ggdeals"] {
            assert!(pressed.iter().any(|k| k == key), "{key} in {pressed:?}");
        }

        let media = || {
            host_game(
                "900001",
                "Lantern Road",
                serde_json::json!({
                    "media": [
                        { "thumb": "https://shared.fastly.steamstatic.com/a.jpg", "hls": null, "av1": null },
                        { "thumb": "https://shared.fastly.steamstatic.com/b.jpg", "hls": "", "av1": null },
                        { "thumb": "https://shared.fastly.steamstatic.com/c.jpg",
                          "hls": "https://video.fastly.steamstatic.com/c.m3u8", "av1": null }
                    ],
                    "screenshots": ["https://shared.fastly.steamstatic.com/s0.jpg"]
                }),
            )
        };
        let pressed = press_every_button("game page with media", media);
        assert!(!pressed.iter().any(|k| k == "sg-thumb-trailer-0"));
        assert!(!pressed.iter().any(|k| k == "sg-thumb-trailer-1"));
        assert!(pressed.iter().any(|k| k == "sg-thumb-trailer-2"));
        assert!(pressed.iter().any(|k| k == "sg-thumb-shot-0"));
        let long = press_every_button("long description", || {
            let words = "A short run through a bright harbour. ".repeat(60);
            host_game(
                "900002",
                "Quiet Harbour",
                serde_json::json!({ "description": words }),
            )
        });
        assert!(long.iter().any(|k| k == "sg-about-more"), "{long:?}");
        press_every_button("screenshot viewer", || {
            let mut s = media();
            s.store_open_lightbox(0);
            s
        });

        let no_link = press_every_button("offer without a link", || {
            host_game(
                "900002",
                "Quiet Harbour",
                serde_json::json!({
                    "offers": [{ "store": "1", "name": "Steam", "final": 999, "url": "" }]
                }),
            )
        });
        assert!(!no_link.iter().any(|k| k == "sg-offer-1"), "{no_link:?}");
        let unnamed = press_every_button("game without a name", || {
            host_game("900002", "", serde_json::json!({}))
        });
        assert!(!unnamed.iter().any(|k| k == "sg-ggdeals"), "{unnamed:?}");

        press_every_button("coming soon page", || {
            host_game(
                "900003",
                "Tide Engine",
                serde_json::json!({ "comingSoon": true, "released": "Q1 2027" }),
            )
        });
        press_every_button("free page", || {
            host_game("900004", "Paper Kites", serde_json::json!({ "free": true }))
        });
        let owned = press_every_button("owned page", || {
            host_game("900005", "Hades II", serde_json::json!({}))
        });
        assert!(owned.iter().any(|k| k == "sg-open-library"));
        let failed = press_every_button("page that did not load", || {
            let mut s = host_game("900002", "Quiet Harbour", serde_json::json!({}));
            s.store_game = None;
            s.store_ext.game_error = Some("The store could not be reached.".into());
            s
        });
        assert!(failed.iter().any(|k| k == "sg-retry"));
    }

    fn art_state(page: bool, shade: u8, (w, h): (f32, f32)) -> AppState {
        let mut state = host_state();
        state.store_hero_index = 1;
        host_wishlist(&mut state, 3);
        if page {
            let sale = serde_json::json!({
                "developers": ["Northwind"], "genres": ["Adventure"], "released": "Nov 2026",
                "reviewPercent": 91, "reviewCount": 4210, "fit": "minimum",
                "description": "A short run through a bright harbour. ".repeat(60),
                "tags": ["Adventure", "Sailing"], "publishers": ["Northwind"],
                "languages": ["English", "German", "French", "Japanese"],
                "offers": [{
                    "store": "1", "name": "Steam", "final": 1999, "initial": 3999,
                    "discount": 50, "currency": "USD", "priceText": "$19.99",
                    "wasText": "$39.99", "url": "https://store.steampowered.com/app/900002"
                }],
                "specs": [
                    { "label": "Graphics", "minimum": "GTX 1060", "mine": "RTX 4070",
                      "meets": "minimum" },
                    { "label": "Storage", "minimum": "40 GB", "mine": "512 GB free",
                      "meets": "minimum" }
                ]
            });
            let game = host_game("900002", "Quiet Harbour", sale);
            state.store_ext.seed = game.store_ext.seed;
            state.store_game = game.store_game;
            state.store_offers = game.store_offers;
            state.store_ext.offers_failed = true;
        } else if let Some(home) = state.store_home.as_mut() {
            let sale: StoreTile =
                serde_json::from_value(host_tile("900002", "Quiet Harbour", host_sale()))
                    .expect("sale hero");
            home.hero[1] = sale;
        }
        let cache = state.image_cache.as_ref().expect("host cache");
        let art = cache.rgba(96, 40, [shade, shade, shade, 255].repeat(96 * 40));
        let _ = art.wait();
        let dim = crate::image_cache::bucket_dim(1440.0);
        for kind in ["hero", "header"] {
            let url = StoreArt::steam_url("900002", kind);
            state.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim:.0}",
                    exo_rpc::remote_art::canonical_cache_key(&url)
                ),
                Some(art.clone()),
                crate::image_cache::CacheRoom::Store,
                dim,
                1.0,
            );
        }
        state.chrome.window_height = h;
        state.store_ext.viewport_width = w;
        state
    }

    #[test]
    fn store_pages_read_over_pure_white_and_pure_black_art() {
        use exo_kit::proof::{Proof, contrast, settle};
        let mut proof = Proof::new();
        let tertiary = [0x8a_u8; 3];
        let mut failures = Vec::new();
        for (page, name) in [(false, "home"), (true, "game")] {
            for shade in [255_u8, 0] {
                for size in [(1280_u32, 800_u32), (1920, 1080)] {
                    let view = (size.0 as f32, size.1 as f32);
                    let mut state = art_state(page, shade, view);
                    assert!(has_ambient(&state), "{name} draws the art");
                    state
                        .store_ext
                        .offer_errors
                        .insert("1".into(), "Steam couldn’t be opened. Try again.".into());
                    state.store_ext.wishlist_toggle_error =
                        Some(crate::store_page::WishlistToggleError {
                            tile: tile_of("900002"),
                            on: true,
                            from_page: page,
                            message: "Wishlist couldn’t update. Try again.".into(),
                        });
                    let stage_h = hero_stage(&state).block_h;
                    let mut rt = Proof::runtime(state, shell::view, view, 1.0);
                    settle(&mut rt);
                    let mut hero: Option<exo_kit::proof::TextContrast> = None;
                    let mut content: Option<exo_kit::proof::TextContrast> = None;
                    let mut brightest = 0_u8;
                    let mut titles = f32::INFINITY;
                    let mut errors = std::collections::BTreeSet::new();
                    for scroll in [0.0, view.1 * 0.5] {
                        rt.update(|_, tx| {
                            tx.scroll_to_instant("room-store-scroll", 0.0, scroll);
                        });
                        for step in 0..4 {
                            rt.frame(1.0 + f64::from(step) / 60.0 + f64::from(scroll));
                            rt.settle_all();
                        }
                        let top = if scroll > 0.0 {
                            exo_kit::TOP_BAR_H
                        } else {
                            0.0
                        };
                        let room = proof
                            .text_contrasts(&mut rt, size, top)
                            .into_iter()
                            .filter(|text| text.path.contains("/room-store/"))
                            .collect::<Vec<_>>();
                        for text in room {
                            let middle = text.rect[0] + text.rect[2] * 0.5;
                            if scrolled_out_of_strip(&rt, &text.path, middle) {
                                continue;
                            }
                            if text.words.ends_with("Try again.") {
                                eprintln!(
                                    "LEGIBILITY {name} art {shade} error {:?} {:.2}:1 on {:?}",
                                    text.words, text.ratio, text.ground
                                );
                                errors.insert(text.words.clone());
                            }
                            if text.ratio < text.needs {
                                failures.push(format!(
                                    "{name} art {shade} {size:?} at {scroll}: {:?} {:.2}:1 on {:?}",
                                    text.words, text.ratio, text.ground
                                ));
                            }
                            let worst = if text.rect[1] + scroll < stage_h {
                                &mut hero
                            } else {
                                &mut content
                            };
                            if text.needs < 4.5 {
                                titles = titles.min(text.ratio);
                            }
                            let margin = text.ratio / text.needs;
                            if worst.as_ref().is_none_or(|w| margin < w.ratio / w.needs) {
                                *worst = Some(text);
                            }
                        }
                        let pixels = proof.render(&mut rt, size);
                        let from = (stage_h - scroll).max(exo_kit::TOP_BAR_H) as u32;
                        for y in from..size.1 {
                            for x in (4..24).chain(size.0 - 24..size.0 - 12) {
                                let px = exo_kit::proof::pixel(&pixels, size.0, x, y);
                                brightest = brightest.max(px[0]).max(px[1]).max(px[2]);
                            }
                        }
                    }
                    assert_eq!(errors.len(), 2, "{name}: both hero errors are measured");
                    if !page {
                        rt.update(|_, tx| tx.scroll_to_instant("room-store-scroll", 0.0, 0.0));
                        settle(&mut rt);
                        let row = rt
                            .elements()
                            .into_iter()
                            .find(|e| {
                                e.role == "button" && e.label.as_deref() == Some("Row Game 940000")
                            })
                            .expect("a wishlist row");
                        let [x, y, w, h] = row.rect;
                        rt.pointer_move(x + w * 0.5, y + h * 0.5);
                        settle(&mut rt);
                        let words: Vec<_> = proof
                            .text_contrasts(&mut rt, size, 0.0)
                            .into_iter()
                            .filter(|t| t.path.starts_with(&row.path))
                            .collect();
                        assert!(words.len() >= 2, "the hovered row's words are measured");
                        for text in words {
                            eprintln!(
                                "LEGIBILITY   hovered wishlist row {:?} {:.2}:1 on {:?}",
                                text.words, text.ratio, text.ground
                            );
                            if text.ratio < text.needs {
                                failures.push(format!(
                                    "hovered row art {shade} {size:?}: {:?} {:.2}:1 on {:?}",
                                    text.words, text.ratio, text.ground
                                ));
                            }
                        }
                    }
                    eprintln!(
                        "LEGIBILITY {name} art {shade} {}x{}: ground under content <= {brightest} \
                         (tertiary {:.2}:1)",
                        size.0,
                        size.1,
                        contrast(tertiary, [brightest; 3])
                    );
                    eprintln!("LEGIBILITY   worst large title {titles:.2}:1 needs 3");
                    for (area, worst) in [("hero", hero), ("content", content)] {
                        let worst = worst.expect("text to measure");
                        eprintln!(
                            "LEGIBILITY   worst {area} text {:?} {:.2}:1 needs {} on {:?}",
                            worst.words, worst.ratio, worst.needs, worst.ground
                        );
                    }
                    assert!(
                        contrast(tertiary, [brightest; 3]) >= 4.5,
                        "{name} art {shade} {size:?}: ground under content reaches {brightest}"
                    );
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_hero_pitch_takes_two_lines_and_cuts_at_a_sentence_or_a_word() {
        let _fonts = rune::text::with_fonts(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
        let fit = |words: &str| fit_pitch(words, exo_kit::type_pitch(), 440.0);
        let lines = |words: &str| text_lines(words, exo_kit::type_pitch(), 440.0);
        let short = "Race through the outer rim.";
        assert_eq!(fit(short), short);

        let two = "A runs-based, high-stakes racing adventure set in the lawless outer rim. \
                   Build your speeder and chase your rival. Every season changes the circuit, \
                   the crews and the price of losing.";
        let cut = fit(two);
        assert!(cut.ends_with("rival."), "{cut}");
        assert_eq!(lines(&cut), 2);

        let stub = "Race on. Then spend the long nights rebuilding a speeder from salvage while \
                    the crews you beat come looking for what you owe them across every circuit.";
        let cut = fit(stub);
        assert!(
            cut.ends_with('…') && cut.starts_with("Race on. Then"),
            "{cut}"
        );
        assert_eq!(lines(&cut), 2);
        assert!(stub.starts_with(cut.trim_end_matches('…')));
        let next = stub[cut.len() - '…'.len_utf8()..].chars().next();
        assert!(
            next.is_some_and(|c| !c.is_alphanumeric()),
            "{cut} splits a word"
        );

        let named = "A runs-based racing adventure about the crews of the outer rim and Dr. \
                     Vale, who keeps every one of them flying. Build your speeder, chase your \
                     rival and pay the price of losing across the whole circuit.";
        let cut = fit(named);
        assert!(cut.ends_with('…') && cut.contains("Dr. Vale"), "{cut}");
        for (head, ends) in [
            ("Ask Dr.", false),
            ("Made in the U.S.", false),
            ("Signed J.", false),
            ("Version 2.0.", true),
            ("Race on.", true),
            ("Race!", true),
        ] {
            assert_eq!(ends_sentence(head), ends, "{head}");
        }

        let source = pitch_source(
            "## About the game\n\nTHE RIM AWAITS\n\nRace on.\n\nBuild your speeder.\n\n• Boost",
        )
        .expect("prose");
        assert_eq!(source, "Race on. Build your speeder.");
        assert_eq!(
            pitch_source("Only a caption").as_deref(),
            Some("Only a caption")
        );
    }

    #[test]
    fn a_long_about_folds_and_opens_in_place_and_a_short_one_has_no_button() {
        let page = |sentences: usize| {
            let words = "A short run through a bright harbour. ".repeat(sentences);
            host_runtime(host_game(
                "900002",
                "Quiet Harbour",
                serde_json::json!({ "description": words, "tags": ["Sailing"] }),
            ))
        };
        let toggle = |rt: &Runtime<AppState>, name: &str| {
            rt.accessibility_tree()
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some(name))
                .and_then(|(_, node)| node.is_expanded())
        };
        assert!(page(3).presented("sg-about-more").is_none());

        let mut rt = page(80);
        let folded = rt.presented("sg-about").expect("about").0[3];
        assert!(folded < 440.0, "folded to about twelve lines: {folded}");
        assert_eq!(toggle(&rt, "Read more about Quiet Harbour"), Some(false));
        rt.update(|_, tx| tx.scroll_to_instant("room-store-scroll", 0.0, 500.0));
        host_settle(&mut rt, 1.0);
        let (x, y) = rt.find("sg-about-more").expect("read more");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        host_settle(&mut rt, 2.0);
        let open = rt.presented("sg-about").expect("about").0[3];
        assert!(open > folded * 2.0, "{folded} -> {open}");
        assert_eq!(toggle(&rt, "Show less about Quiet Harbour"), Some(true));
        rt.update(|_, tx| tx.scroll_into_view("sg-about-more"));
        host_settle(&mut rt, 3.0);
        let (x, y) = rt.find("sg-about-more").expect("show less");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        host_settle(&mut rt, 4.0);
        let again = rt.presented("sg-about").expect("about").0[3];
        assert!((again - folded).abs() <= 1.0, "{folded} -> {again}");
        let (button, _) = rt.presented("sg-about-more").expect("button");
        assert!(button[1] >= 0.0 && button[1] < 800.0, "{button:?}");
    }

    const WISHLIST_SURFACES: [&str; 8] = [
        "store-hero-wishlist-error",
        "store-hero-wishlist-retry",
        "store-home-wishlist-retry",
        "store-wishlist-retry",
        "store-wishlist-load-error",
        "store-status-error",
        "sg-wishlist-error",
        "sg-wishlist-retry",
    ];

    fn wishlist_errors_on_screen(rt: &Runtime<AppState>) -> Vec<&'static str> {
        WISHLIST_SURFACES
            .into_iter()
            .filter(|key| rt.presented(key).is_some())
            .collect()
    }

    fn show(rt: &mut Runtime<AppState>, view: &str) -> Vec<&'static str> {
        rt.update(|s, tx| {
            if s.store_has_page_open() {
                s.close_store_game_tx(tx);
            }
            match view {
                "home" => s.store_tab = 0,
                "wishlist" => s.store_tab = 1,
                app_id => {
                    s.store_tab = 0;
                    let tile = tile_of(app_id);
                    s.store_open_tile_from(tile, None, None, tx);
                }
            }
        });
        host_settle(rt, 10.0);
        wishlist_errors_on_screen(rt)
    }

    fn tile_of(app_id: &str) -> StoreTile {
        serde_json::from_value(host_tile(app_id, "Lantern Road", host_sale())).expect("tile")
    }

    fn fail_toggle(rt: &mut Runtime<AppState>, app_id: &str, on: bool) {
        rt.update(|s, _| {
            let attempt = s.store_begin_wishlist_toggle(tile_of(app_id), on);
            s.store_wishlist_toggle_reply::<()>(attempt, Err(()));
        });
        host_settle(rt, 11.0);
    }

    fn press(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        host_settle(rt, 12.0);
    }

    fn wishlist_runtime(loaded: bool) -> Runtime<AppState> {
        let mut state = host_state();
        state.store_ext.wishlist_load_error = None;
        if loaded {
            host_wishlist(&mut state, 3);
        }
        host_runtime(state)
    }

    fn wished(rt: &Runtime<AppState>, app_id: &str) -> bool {
        rt.state
            .store_ext
            .wishlist
            .iter()
            .any(|t| t.app_id == app_id)
    }

    #[test]
    fn a_wishlist_change_that_fails_shows_only_where_it_started_and_retries_that_change() {
        let home_error = ["store-hero-wishlist-error", "store-hero-wishlist-retry"];
        let page_error = ["sg-wishlist-error", "sg-wishlist-retry"];

        let mut rt = wishlist_runtime(true);
        fail_toggle(&mut rt, HOST_LOGO, true);
        assert!(!wished(&rt, HOST_LOGO), "the failed change is undone");
        assert_eq!(wishlist_errors_on_screen(&rt), home_error);
        for elsewhere in ["wishlist", "910000", HOST_LOGO] {
            assert!(show(&mut rt, elsewhere).is_empty(), "{elsewhere}");
        }
        assert_eq!(show(&mut rt, "home"), home_error);
        press(&mut rt, "store-hero-wishlist-retry");
        assert!(wished(&rt, HOST_LOGO));
        assert!(wishlist_errors_on_screen(&rt).is_empty());

        for on in [true, false] {
            let mut rt = wishlist_runtime(true);
            if !on {
                rt.update(|s, _| s.store_ext.wishlist.insert(0, tile_of(HOST_LOGO)));
            }
            show(&mut rt, HOST_LOGO);
            fail_toggle(&mut rt, HOST_LOGO, on);
            assert_eq!(wished(&rt, HOST_LOGO), !on);
            assert_eq!(wishlist_errors_on_screen(&rt), page_error);
            rt.update(|s, tx| {
                s.close_store_game_tx(tx);
                s.store_tab = 0;
            });
            host_settle(&mut rt, 13.0);
            assert!(wishlist_errors_on_screen(&rt).is_empty(), "home hero");
            assert!(show(&mut rt, "wishlist").is_empty());
            assert!(show(&mut rt, "910000").is_empty(), "another game");
            let others: Vec<String> = rt
                .state
                .store_ext
                .wishlist
                .iter()
                .filter(|t| t.app_id != HOST_LOGO)
                .map(|t| t.app_id.clone())
                .collect();
            show(&mut rt, HOST_LOGO);
            fail_toggle(&mut rt, HOST_LOGO, on);
            press(&mut rt, "sg-wishlist-retry");
            assert_eq!(wished(&rt, HOST_LOGO), on, "the same change again");
            assert!(wishlist_errors_on_screen(&rt).is_empty());
            for id in others {
                assert!(wished(&rt, &id), "{id} is left alone");
            }
        }
    }

    #[test]
    fn a_price_check_or_list_failure_never_reaches_a_game_page_or_another_action() {
        let prices = ["store-status-error"];
        let mut rt = wishlist_runtime(true);
        show(&mut rt, "wishlist");
        rt.update(|s, _| s.store_price_check_reply::<()>(Err(())));
        host_settle(&mut rt, 14.0);
        assert_eq!(wishlist_errors_on_screen(&rt), prices);
        assert!(show(&mut rt, "home").is_empty());
        assert!(show(&mut rt, HOST_LOGO).is_empty());
        assert_eq!(show(&mut rt, "wishlist"), prices);
        let before: Vec<bool> = [HOST_LOGO, "940000"].map(|id| wished(&rt, id)).to_vec();
        press(&mut rt, "store-wishlist-err-retry");
        assert!(
            rt.state.store_ext.wishlist_checked_until > 0.0,
            "the retry checks prices"
        );
        assert_eq!(
            [HOST_LOGO, "940000"].map(|id| wished(&rt, id)).to_vec(),
            before
        );

        let mut rt = wishlist_runtime(true);
        show(&mut rt, "wishlist");
        show(&mut rt, HOST_LOGO);
        rt.update(|s, _| s.store_price_check_reply::<()>(Err(())));
        host_settle(&mut rt, 15.0);
        assert!(wishlist_errors_on_screen(&rt).is_empty(), "late reply");
        assert_eq!(show(&mut rt, "wishlist"), prices);

        let mut rt = wishlist_runtime(false);
        rt.update(|s, _| s.store_wishlist_reply::<()>(Err(())));
        host_settle(&mut rt, 16.0);
        assert_eq!(
            wishlist_errors_on_screen(&rt),
            ["store-home-wishlist-retry"]
        );
        assert!(show(&mut rt, HOST_LOGO).is_empty());
        assert_eq!(show(&mut rt, "wishlist"), ["store-wishlist-retry"]);
        press(&mut rt, "store-wishlist-retry");
        assert!(rt.state.store_ext.wishlist_loaded);
        assert!(wishlist_errors_on_screen(&rt).is_empty());

        let mut rt = wishlist_runtime(true);
        rt.update(|s, _| s.store_wishlist_reply::<()>(Err(())));
        host_settle(&mut rt, 17.0);
        assert!(
            wishlist_errors_on_screen(&rt).is_empty(),
            "home keeps its list"
        );
        assert_eq!(show(&mut rt, "wishlist"), ["store-wishlist-load-error"]);
        assert!(rt.presented("store-wishlist-load-retry").is_some());
        assert!(show(&mut rt, HOST_LOGO).is_empty());
    }

    #[test]
    fn the_search_capsule_is_one_named_textbox_that_a_press_anywhere_focuses() {
        for tab in [0, 1] {
            let mut state = host_state();
            host_wishlist(&mut state, 3);
            state.store_tab = tab;
            let mut rt = host_runtime(state);
            let (field, _) = rt.presented("store-search-field").expect("search");
            let inside = |rt: &Runtime<AppState>| {
                rt.elements()
                    .into_iter()
                    .filter(|e| {
                        let [x, y, w, h] = e.rect;
                        x >= field[0] - 0.5
                            && y >= field[1] - 0.5
                            && x + w <= field[0] + field[2] + 0.5
                            && y + h <= field[1] + field[3] + 0.5
                    })
                    .collect::<Vec<_>>()
            };
            let boxes: Vec<_> = inside(&rt)
                .into_iter()
                .filter(|e| matches!(e.role, "textbox" | "searchbox"))
                .collect();
            assert_eq!(boxes.len(), 1, "{boxes:?}");
            assert_eq!(boxes[0].label.as_deref(), Some("Search the store"));
            assert!(
                inside(&rt).iter().all(|e| e.role != "button"),
                "the capsule is no button"
            );
            let focused = |rt: &Runtime<AppState>| {
                rt.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some("store-search-input") && e.focused)
            };
            let middle = field[1] + field[3] * 0.5;
            for x in [field[0] + 5.0, field[0] + 20.0, field[0] + 32.0] {
                rt.update(|_, tx| tx.blur());
                host_settle(&mut rt, 18.0);
                assert!(!focused(&rt));
                rt.pointer_down(x, middle);
                rt.pointer_up(x, middle);
                host_settle(&mut rt, 19.0);
                assert!(focused(&rt), "tab {tab}: a press at {x} focuses the input");
            }
        }
    }

    fn trailer_state(trailers: usize) -> AppState {
        let mut state = art_state(true, 200, (1280.0, 800.0));
        let game = state.store_game.as_mut().expect("game page");
        game.media = (0..trailers)
            .map(|i| exo_rpc::StoreMedia {
                thumb: String::new(),
                hls: Some(format!(
                    "https://video.akamai.steamstatic.com/store_trailers/{i}/hls.m3u8"
                )),
                av1: None,
            })
            .collect();
        game.screenshots = (0..4)
            .map(|i| {
                format!(
                    "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/900002/ss_{i}.1920x1080.jpg"
                )
            })
            .collect();
        state
    }

    fn strip_trailers(rt: &Runtime<AppState>) -> usize {
        rt.elements()
            .iter()
            .filter(|e| !e.exiting)
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("sg-thumb-trailer-"))
            })
            .count()
    }

    #[test]
    fn a_page_with_twelve_trailers_stays_inside_the_home_glass_budget() {
        let mut worst = 0;
        for open in [false, true] {
            let mut state = trailer_state(12);
            if open {
                state.store_select_media(crate::store_media::ShownMedia::Trailer(0));
            }
            let mut rt = host_runtime(state);
            for (step, scroll) in [0.0, 200.0, 420.0, 640.0, 4000.0].into_iter().enumerate() {
                rt.update(|_, tx| tx.scroll_to_instant("room-store-scroll", 0.0, scroll));
                host_settle(&mut rt, 20.0 + step as f64);
                if let Some((x, y)) = rt.find("sg-media-strip") {
                    rt.pointer_move(x, y);
                }
                host_settle(&mut rt, 30.0 + step as f64);
                for paged in [false, true] {
                    if paged {
                        rt.update(|_, tx| tx.scroll_to_instant("sg-media-strip", 600.0, 0.0));
                        host_settle(&mut rt, 40.0 + step as f64);
                    }
                    let draws = rt
                        .instances
                        .iter()
                        .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
                        .count();
                    eprintln!("GLASS open {open} scroll {scroll} paged {paged}: {draws}");
                    worst = worst.max(draws);
                }
            }
        }
        assert!(worst <= STORE_GLASS_BOUND, "{worst} Liquid Glass draws");

        let rt = host_runtime(trailer_state(60));
        let built = strip_trailers(&rt);
        assert!((1..30).contains(&built), "the strip built {built} of 60");
    }

    fn focused_key(rt: &Runtime<AppState>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused && !e.exiting)
            .and_then(|e| e.key)
    }

    fn escape(rt: &mut Runtime<AppState>) {
        rt.key(rune::KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        });
        host_settle(rt, 50.0);
    }

    fn assert_tipped(rt: &Runtime<AppState>, keys: &[&str]) {
        let elements = rt.elements();
        for key in keys {
            let button = elements
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("{key}"));
            let name = button.label.as_deref().unwrap_or_default();
            assert!(!name.is_empty(), "{key} has no accessible name");
            assert!(
                button
                    .help
                    .as_deref()
                    .is_some_and(|tip| tip.starts_with(name)),
                "{key}: the tooltip {:?} says {name:?}",
                button.help
            );
        }
    }

    #[test]
    fn closing_a_trailer_or_the_lightbox_returns_focus_to_the_tile_that_opened_it() {
        for by_key in [false, true] {
            for paged_away in [false, true] {
                let mut rt = host_runtime(trailer_state(60));
                rt.update(|_, tx| tx.scroll_to_instant("room-store-scroll", 0.0, 420.0));
                host_settle(&mut rt, 51.0);
                press(&mut rt, "sg-thumb-trailer-1");
                assert_tipped(&rt, &["sg-back", "sg-trailer-close"]);
                if paged_away {
                    rt.update(|_, tx| tx.scroll_to_instant("sg-media-strip", 40_000.0, 0.0));
                    host_settle(&mut rt, 52.0);
                    assert!(rt.presented("sg-thumb-trailer-1").is_none());
                }
                if by_key {
                    escape(&mut rt);
                } else {
                    rt.update(|_, tx| tx.scroll_into_view("sg-trailer-close"));
                    host_settle(&mut rt, 53.0);
                    press(&mut rt, "sg-trailer-close");
                }
                assert!(rt.presented("sg-trailer-close").is_none());
                assert!(rt.state.store_has_page_open());
                assert_eq!(
                    focused_key(&rt).as_deref(),
                    Some("sg-thumb-trailer-1"),
                    "by key {by_key}, paged away {paged_away}"
                );
                assert_eq!(
                    rt.elements().iter().any(|e| e.focused && e.focus_visible),
                    by_key,
                    "a key shows the ring, the pointer does not"
                );
            }

            let mut rt = host_runtime(trailer_state(0));
            rt.update(|_, tx| tx.scroll_to_instant("room-store-scroll", 0.0, 420.0));
            host_settle(&mut rt, 54.0);
            press(&mut rt, "sg-thumb-shot-1");
            assert!(rt.state.store_ext.lightbox_index.is_some());
            assert_tipped(
                &rt,
                &[
                    "store-lightbox-close",
                    "store-lightbox-prev",
                    "store-lightbox-next",
                ],
            );
            if by_key {
                escape(&mut rt);
            } else {
                press(&mut rt, "store-lightbox-close");
            }
            assert!(rt.state.store_ext.lightbox_index.is_none());
            assert_eq!(focused_key(&rt).as_deref(), Some("sg-thumb-shot-1"));
        }
    }

    fn two_art_heroes(first: u8, second: u8, reduce: bool) -> AppState {
        let mut state = art_state(false, second, (1280.0, 800.0));
        let cache = state.image_cache.as_ref().expect("host cache");
        let art = cache.rgba(96, 40, [first, first, first, 255].repeat(96 * 40));
        let _ = art.wait();
        let dim = crate::image_cache::bucket_dim(1440.0);
        for kind in ["hero", "header"] {
            let url = StoreArt::steam_url(HOST_LOGO, kind);
            state.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim:.0}",
                    exo_rpc::remote_art::canonical_cache_key(&url)
                ),
                Some(art.clone()),
                crate::image_cache::CacheRoom::Store,
                dim,
                1.0,
            );
        }
        state.store_hero_index = 0;
        state.settings.reduce_motion = reduce;
        state
    }

    #[test]
    fn the_hero_shade_and_ground_cross_fade_with_the_featured_art() {
        use exo_kit::proof::Proof;
        let mut proof = Proof::new();
        let size = (1280_u32, 800_u32);
        let run = |rt: &mut Runtime<AppState>, frames: u32| {
            for _ in 0..frames {
                rt.frame(1.0 / 60.0);
            }
        };
        let opacity = |rt: &Runtime<AppState>, key: &str| rt.presented(key).map_or(0.0, |p| p.1);
        for (first, second) in [(0_u8, 255_u8), (255, 0)] {
            for reduce in [false, true] {
                let state = two_art_heroes(first, second, reduce);
                let mut rt = Proof::runtime(state, shell::view, (1280.0, 800.0), 1.0);
                rt.set_system_reduced_motion(reduce);
                run(&mut rt, 120);
                let from = opacity(&rt, "store-hero-copy-shade");
                let (x, y) = rt.find("hero-dot-1").expect("pager dot");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                let mut seen = Vec::new();
                for step in 0..4 {
                    run(&mut rt, 4);
                    seen.push((
                        opacity(&rt, "store-hero-copy-shade"),
                        opacity(&rt, "ambient-stage-900002"),
                    ));
                    let arriving: HashSet<String> = rt
                        .elements()
                        .into_iter()
                        .filter(|e| e.opacity < 0.99)
                        .map(|e| e.path)
                        .collect();
                    for text in proof.text_contrasts(&mut rt, size, exo_kit::TOP_BAR_H) {
                        if text.path.contains("store-hero-copy") && !arriving.contains(&text.path) {
                            assert!(
                                text.ratio >= text.needs,
                                "{first}->{second} reduce {reduce} step {step}: {:?} {:.2}:1",
                                text.words,
                                text.ratio
                            );
                        }
                    }
                }
                run(&mut rt, 180);
                let to = opacity(&rt, "store-hero-copy-shade");
                assert!((to - from).abs() > 0.2, "{first}->{second}: {from} to {to}");
                eprintln!("FADE {first}->{second} reduce {reduce}: {from} -> {seen:?} -> {to}");
                let (shade, art) = seen[0];
                if reduce {
                    assert!((shade - to).abs() < 0.01 && art > 0.99, "{seen:?}");
                    assert!(rt.presented("ambient-stage-900001").is_none());
                } else {
                    let share = (shade - from) / (to - from);
                    assert!((0.02..0.9).contains(&share), "the shade moves: {seen:?}");
                    assert!((0.02..0.9).contains(&art), "the art fades: {seen:?}");
                    assert!((share - art).abs() < 0.12, "they move together: {seen:?}");
                }
            }
        }
    }

    #[test]
    fn a_game_page_states_its_price_date_languages_and_storage_once_and_truly() {
        let state = host_game(
            "900002",
            "Quiet Harbour",
            serde_json::json!({
                "comingSoon": true, "released": "Q1 2027",
                "languages": ["German", "English", "French", "Japanese"],
                "specs": [{ "label": "Storage", "recommended": "", "minimum": "50 GB" }]
            }),
        );
        let rt = host_runtime(state);
        let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        let said = |part: &str| words.iter().filter(|w| w.contains(part)).count();
        assert_eq!(
            said("Q1 2027"),
            2,
            "the hero once, the details once: {words:?}"
        );
        assert_eq!(said("English and 3 more"), 1, "{words:?}");
        assert!(
            rt.elements().iter().any(|e| {
                e.path.contains("sg-fact-storage") && e.text.as_deref() == Some("50 GB")
            }),
            "an empty recommended size leaves the minimum"
        );

        let free = serde_json::json!({
            "offers": [{
                "store": "1", "name": "Steam", "final": 0, "initial": 999, "discount": 100,
                "currency": "USD", "priceText": "$0.00", "wasText": "$9.99",
                "url": "https://store.steampowered.com/app/900002"
            }]
        });
        let rt = host_runtime(host_game("900002", "Quiet Harbour", free));
        let spoken = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("sg-offer-1"))
            .and_then(|e| e.label);
        assert_eq!(spoken.as_deref(), Some("Get on Steam"));
        assert_eq!(buy_verb(false, Some(0)), "Get");
        assert_eq!(buy_verb(false, Some(999)), "Buy");

        let rt = host_runtime(trailer_state(12));
        let tree: serde_json::Value = serde_json::from_str(&rt.a11y_json()).expect("tree");
        let mut open = vec![&tree];
        let mut place = None;
        while let Some(node) = open.pop() {
            match node {
                serde_json::Value::Object(map) => {
                    if map.get("t").and_then(|name| name.as_str()) == Some("Trailer 2") {
                        place = place.or_else(|| map.get("n").cloned());
                    }
                    open.extend(map.values());
                }
                serde_json::Value::Array(list) => open.extend(list),
                _ => {}
            }
        }
        assert_eq!(place, Some(serde_json::json!([2, 16])), "Trailer 2 of 16");
    }

    #[test]
    fn unpriced_zero_zero_tile_is_not_shown_as_free() {
        let coming_soon = StoreTile {
            app_id: "990001".into(),
            name: "Unpriced Game".into(),
            final_cents: Some(0),
            initial: Some(0),
            discount: 0,
            soon: true,
            when: Some("2027".into()),
            ..Default::default()
        };
        let price = Price::of_tile(&coming_soon);
        assert!(price.is_empty(), "{price:?}");
        assert_eq!(price.now, None);

        let free_game = StoreTile {
            free: true,
            ..coming_soon.clone()
        };
        assert_eq!(Price::of_tile(&free_game).now.as_deref(), Some("Free"));

        let giveaway = StoreTile {
            final_cents: Some(0),
            initial: Some(1999),
            discount: 100,
            currency: Some("USD".into()),
            soon: false,
            ..coming_soon
        };
        let giveaway_price = Price::of_tile(&giveaway);
        assert_eq!(giveaway_price.now.as_deref(), Some("Free"));
        assert_eq!(giveaway_price.was.as_deref(), Some("$19.99"));
        assert_eq!(giveaway_price.discount, 100);
    }
}
