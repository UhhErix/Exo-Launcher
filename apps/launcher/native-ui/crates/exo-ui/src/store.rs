use crate::state::{AppState, InputMode};
use crate::store_page::{OwnedGameLookup, friendly_store_error};
use exo_kit::{
    BG, BadgeTone, Btn, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, GlassBackdrop, IconBtn,
    PAGE_GUTTER, PRESS_SCALE, PRIMARY_FG, RADIUS_CARD, RADIUS_PANEL, RADIUS_PILL, RADIUS_SMALL,
    SEARCH_FIELD_H, SPRING_BASE, SPRING_FLIGHT, SPRING_MOVE, SPRING_QUICK, TITLEBAR_HEIGHT,
    TRANSPARENT, apply_glass_over, bad, card_border, control_border, discount_badge, fg_faint,
    fg_muted, focus_ring_color, glass_plate_fill, good, hover_fill, icon_arrow_right,
    icon_bookmark_filled, icon_check, icon_chevron_left, icon_chevron_right, icon_close,
    icon_refresh, icon_search, pressed_fill, scaled, selected_fill, spinner, status_badge,
    subtle_fill, surface_card, type_body, type_control, type_first_run, type_label, type_read,
    type_section, type_small, type_title,
};
use exo_rpc::{StoreArt, StoreTile, types::format_cents};
use rune::{
    Cursor, El, ScrollPos, SpringPair, SurfaceFit, Transition, col, edit_access, el, row, text,
    text_input,
};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

pub const STORE_SHELF_CARD_W: f32 = 168.0;
pub const STORE_TILE_GAP: f32 = 16.0;
pub const STORE_SHELF_STRIDE: f32 = STORE_SHELF_CARD_W + STORE_TILE_GAP;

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

fn focus_ring_style(gamepad: bool) -> (f32, f32, rune::Color) {
    if gamepad {
        (2.0, 3.0, FG)
    } else {
        (FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
    }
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

fn best_pick_image(s: &AppState, tile: &StoreTile, scale: f32) -> Option<rune::Image> {
    let mut candidates: Vec<String> = Vec::with_capacity(4);
    if let Some(ref art) = tile.art {
        if let Some(ref u) = art.capsule {
            candidates.push(u.clone());
        }
        if let Some(ref u) = art.header {
            candidates.push(u.clone());
        }
    }
    candidates.push(StoreArt::steam_url(&tile.app_id, "capsule"));
    candidates.push(StoreArt::steam_url(&tile.app_id, "header"));
    for u in candidates {
        if let Some(img) = s.remote_image_sized(&u, 220.0, scale) {
            return Some(img);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn render_price(
    free: bool,
    final_cents: Option<i64>,
    initial: Option<i64>,
    discount: i32,
    currency: Option<&str>,
    price_text: Option<&str>,
    was_text: Option<&str>,
    on_primary: bool,
    on_glass: bool,
) -> Option<El> {
    let now_fg = if on_primary { PRIMARY_FG } else { FG };
    let was_fg = if on_primary {
        PRIMARY_FG.alpha(0.72)
    } else if on_glass {
        FG.alpha(0.82)
    } else {
        fg_faint()
    };
    if free {
        return Some(
            row()
                .gap(8.0)
                .center_y()
                .child(text("Free").font(type_body()).color(now_fg)),
        );
    }
    let clean_price = price_text.filter(|s| !s.is_empty());
    let has_price = clean_price.is_some()
        || (final_cents.is_some() && !(final_cents == Some(0) && initial.is_none()));
    if !has_price && discount <= 0 {
        return None;
    }
    let now_str = if has_price {
        clean_price
            .map(ToString::to_string)
            .or_else(|| final_cents.map(|c| format_cents(c, currency)))
            .unwrap_or_default()
    } else {
        String::new()
    };

    let mut r = row().gap(8.0).center_y();
    if discount > 0 {
        r = r.child(if on_primary {
            discount_badge(discount)
        } else {
            status_badge(format!("-{discount}%"), BadgeTone::Good)
        });
    }
    if !now_str.is_empty() {
        r = r.child(text(now_str).font(type_body()).color(now_fg));
    }
    if discount > 0 {
        let was = was_text
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| {
                initial
                    .filter(|&v| v > 0)
                    .map(|v| format_cents(v, currency))
            });
        if let Some(w) = was {
            let len = w.len();
            r = r.child(
                text(w)
                    .font(type_small())
                    .color(was_fg)
                    .strike(0, len, None),
            );
        }
    }
    Some(r)
}

fn tile_meta_row(tile: &StoreTile) -> Option<El> {
    if tile.soon {
        let label = hero_when(tile.when.as_deref());
        return Some(
            row()
                .w_full()
                .h(scaled(22.0))
                .gap(8.0)
                .center_y()
                .child(text(label).font(type_small()).color(fg_muted()).truncate()),
        );
    }
    render_price(
        tile.free,
        tile.final_cents.or(tile.final_price),
        tile.initial,
        tile.discount,
        tile.currency.as_deref(),
        tile.price_text.as_deref(),
        tile.was_text.as_deref(),
        false,
        false,
    )
    .map(|price_el| row().w_full().h(scaled(22.0)).center_y().child(price_el))
}

pub fn store_grid_card_width(viewport_w: f32) -> f32 {
    let usable = (viewport_w - PAGE_GUTTER * 2.0).max(120.0);
    let gap = STORE_TILE_GAP;
    let cols = (((usable + gap) / (156.0 + gap)).floor() as usize).max(1);
    ((usable - (cols.saturating_sub(1) as f32) * gap) / cols as f32)
        .max(120.0)
        .min(usable)
}

fn store_tile_card_with_owned(
    tile: &StoreTile,
    scope: &str,
    from_shelf: Option<&str>,
    s: &AppState,
    owned_lookup: &OwnedGameLookup,
    scale: f32,
    card_w: f32,
) -> El {
    let card_h = card_w * 1.5;
    let img = best_poster_image(s, tile, scale);
    let card_key = format!("store-tile-{scope}-{}", tile.app_id);
    let flight_id = format!("store:{scope}:{}", tile.app_id);
    let wished = s.store_is_wished(&tile.app_id, tile.wished);
    let owned = owned_lookup.find(&s.games, &tile.app_id, &tile.name);
    let gamepad = s.input_mode == InputMode::Gamepad;
    let (ring_w, ring_off, ring_col) = focus_ring_style(gamepad);

    let mut poster = el()
        .key(format!("store-poster-{scope}-{}", tile.app_id))
        .size(card_w, card_h)
        .mb(4.0)
        .radius(RADIUS_CARD)
        .continuous_corners()
        .clip_rounded(RADIUS_CARD)
        .matched(flight_id.clone())
        .motion(SPRING_FLIGHT);
    if let Some(loaded) = img {
        let is_wide = loaded.size().is_some_and(|[iw, ih]| iw > ih);
        if is_wide {
            poster = poster.fill(BG).child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(loaded.pixels(), SurfaceFit::Fit),
            );
        } else {
            poster = poster.pixels_fit(loaded.pixels(), SurfaceFit::Fill);
        }
    } else {
        poster = poster.fill(BG).border(1.0, card_border());
    }

    if wished {
        poster = poster.child(
            el().pin(None, Some(8.0), Some(8.0), None)
                .size(28.0, 28.0)
                .radius(RADIUS_PILL)
                .center()
                .fill(glass_plate_fill())
                .child(icon_bookmark_filled(14.0, FG)),
        );
    }
    poster = poster.child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(RADIUS_CARD)
            .continuous_corners()
            .fill(hover_fill())
            .border(1.0, FG.alpha(0.18))
            .group_opacity(0.0, 1.0)
            .inert(),
    );

    let rev = review_line(tile);
    let tile_owned = tile.clone();
    let warm_app_id = tile.app_id.clone();
    let shelf_owned = from_shelf.map(ToString::to_string);

    let mut card = col()
        .key(card_key)
        .role("button")
        .label(tile.name.clone())
        .focusable(true)
        .focus_ring(ring_w, ring_off, ring_col)
        .hit()
        .cursor(Cursor::Pointer)
        .hover_group()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .w(card_w)
        .gap(4.0)
        .radius(RADIUS_CARD)
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_MOVE)
        .on_hover_change(move |s: &mut AppState, inside, tx| {
            if inside {
                s.store_hover_tile(Some(warm_app_id.clone()));
            } else {
                s.store_hover_tile(None);
            }
            tx.live_only();
        })
        .on_press_tx(move |s: &mut AppState, tx| {
            s.store_open_tile_from(
                tile_owned.clone(),
                shelf_owned.clone(),
                Some(flight_id.clone()),
                tx,
            );
        })
        .child(poster)
        .child(
            text(tile.name.clone())
                .font(type_control())
                .color(FG)
                .truncate(),
        );

    if owned.is_none() {
        card = card.children(tile_meta_row(tile)).children(
            (!rev.is_empty()).then(|| text(rev).font(type_small()).color(fg_muted()).truncate()),
        );
    }

    if let Some(lib_game) = owned {
        let gid = lib_game.id.clone();
        let lib_btn = Btn::secondary(format!("store-tile-lib-{scope}-{}", tile.app_id), "Library")
            .compact()
            .aria_label(format!("Open {} in Library", tile.name))
            .icon(icon_arrow_right(14.0, FG))
            .on_press_tx(move |s: &mut AppState, tx| {
                s.store_open_owned_in_library(&gid, tx);
            });
        col()
            .w(card_w)
            .items_start()
            .gap(6.0)
            .child(card)
            .child(lib_btn)
    } else {
        card
    }
}

#[allow(clippy::too_many_arguments)]
pub fn store_shelf_row(
    _s: &AppState,
    id: &str,
    title: &str,
    items: &[StoreTile],
    from_shelf: Option<&str>,
    can_prev: bool,
    can_next: bool,
    scroll_slot: Rc<Cell<ScrollPos>>,
    owned_lookup: Rc<OwnedGameLookup>,
    scale: f32,
    shelf_idx: Option<usize>,
) -> El {
    let visible_count = items.len();
    let prev_key = match shelf_idx {
        Some(i) => format!("shelf-prev-{i}"),
        None => "shelf-prev-more".into(),
    };
    let next_key = match shelf_idx {
        Some(i) => format!("shelf-next-{i}"),
        None => "shelf-next-more".into(),
    };

    let mut header = row()
        .w_full()
        .pt(8.0)
        .px(PAGE_GUTTER)
        .pb(6.0)
        .gap(12.0)
        .justify_between()
        .center_y()
        .child(
            text(title.to_string())
                .font(type_title())
                .color(FG)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );

    if can_prev || can_next {
        let prev_label = if title.to_ascii_lowercase().starts_with("more ") {
            "Show previous games".to_string()
        } else {
            format!("Show previous games in {title}")
        };
        let prev_btn = IconBtn::secondary(prev_key, prev_label, icon_chevron_left(14.0, FG))
            .disabled(!can_prev)
            .on_press_tx(move |s: &mut AppState, tx| {
                if let Some(i) = shelf_idx {
                    s.store_page_any_shelf(i, -1.0, visible_count, tx);
                } else {
                    s.store_page_more(-1.0, visible_count, tx);
                }
            });

        let next_label = if title.to_ascii_lowercase().starts_with("more ") {
            "Show more games like this".to_string()
        } else {
            format!("Show more games in {title}")
        };
        let next_btn = IconBtn::secondary(next_key, next_label, icon_chevron_right(14.0, FG))
            .disabled(!can_next)
            .on_press_tx(move |s: &mut AppState, tx| {
                if let Some(i) = shelf_idx {
                    s.store_page_any_shelf(i, 1.0, visible_count, tx);
                } else {
                    s.store_page_more(1.0, visible_count, tx);
                }
            });

        header = header.child(row().gap(4.0).center_y().child(prev_btn).child(next_btn));
    }

    let scope = format!("shelf-{id}");
    let track_key = match shelf_idx {
        Some(i) => format!("store-shelf-track-{i}"),
        None => "store-shelf-track-more".into(),
    };

    let tiles_rc: Rc<Vec<StoreTile>> = Rc::new(items.to_vec());
    let version: Vec<String> = tiles_rc.iter().map(|t| t.app_id.clone()).collect();
    let tiles_key = Rc::clone(&tiles_rc);
    let tiles_build = Rc::clone(&tiles_rc);
    let scope_key = scope.clone();
    let scope_build = scope;
    let from_build = from_shelf.map(ToString::to_string);

    let strip = row()
        .key(format!("store-shelf-strip-{id}"))
        .gap(STORE_TILE_GAP)
        .items_start()
        .virtual_cols(
            visible_count,
            STORE_SHELF_STRIDE,
            move |_s: &AppState, i| {
                Cow::Owned(format!(
                    "store-shelf-item-{scope_key}-{}",
                    tiles_key[i].app_id
                ))
            },
            move |s: &AppState, i| {
                store_tile_card_with_owned(
                    &tiles_build[i],
                    &scope_build,
                    from_build.as_deref(),
                    s,
                    &owned_lookup,
                    scale,
                    STORE_SHELF_CARD_W,
                )
            },
        )
        .virtual_cols_version(version);

    let track = row()
        .key(track_key)
        .w_full()
        .pt(8.0)
        .px(PAGE_GUTTER)
        .pb(4.0)
        .scroll_x()
        .clip_fade_linear(
            if can_prev { 44.0 } else { 0.0 },
            0.0,
            if can_next { 44.0 } else { 0.0 },
            0.0,
        )
        .on_scroll_offset(move |pos| scroll_slot.set(pos))
        .child(strip);

    col().w_full().mt(24.0).child(header).child(track)
}

fn tab_pill(key: &'static str, label: &'static str, active: bool, gamepad: bool) -> El {
    let (ring_w, ring_off, ring_col) = focus_ring_style(gamepad);
    let mut base_label =
        text(label)
            .font(type_control())
            .color(if active { TRANSPARENT } else { FG.alpha(0.85) });
    if active {
        base_label = base_label.a11y_hidden();
    }
    let mut tab = el()
        .key(key)
        .role("tab")
        .label(label)
        .checked(active)
        .focus_selected(active)
        .focusable(true)
        .focus_ring(ring_w, ring_off, ring_col)
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .h(28.0)
        .px(12.0)
        .center()
        .radius(RADIUS_PILL)
        .fill(TRANSPARENT)
        .hover(if active { TRANSPARENT } else { hover_fill() })
        .press(if active { TRANSPARENT } else { pressed_fill() })
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .child(base_label);
    if active {
        tab = tab.child(
            row()
                .key("store-tab-pill")
                .matched("store-tab-pill")
                .matched_crop()
                .motion(SPRING_MOVE)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .px(12.0)
                .center()
                .radius(RADIUS_PILL)
                .fill(FG)
                .child(text(label).font(type_control()).color(PRIMARY_FG)),
        );
    }
    tab
}

fn unreachable_view(
    title: &'static str,
    message: &str,
    retry_key: &'static str,
    on_retry: fn(&mut AppState),
    busy: bool,
) -> El {
    let safe_msg = friendly_store_error(Some(message), "Exo couldn’t reach the store. Try again.");
    col()
        .key("store-unreachable")
        .role("alert")
        .w_full()
        .min_h(260.0)
        .px(PAGE_GUTTER)
        .py(32.0)
        .center()
        .gap(10.0)
        .child(text(title).font(type_read()).color(FG))
        .child(
            text(safe_msg)
                .font(type_body())
                .color(fg_muted())
                .max_w(460.0)
                .wrap(),
        )
        .child(
            Btn::secondary(retry_key, "Try again")
                .busy(busy)
                .on_press(on_retry),
        )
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

fn wishlist_view(s: &AppState, owned_lookup: &OwnedGameLookup, scale: f32) -> El {
    let mut body = col()
        .key("store-wishlist-body")
        .w_full()
        .transition(Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)));

    if !s.store_ext.wishlist_loaded {
        if let Some(ref err) = s.store_ext.wishlist_error {
            return body.child(unreachable_view(
                "Wishlist unavailable",
                err,
                "store-wishlist-retry",
                retry_wishlist,
                false,
            ));
        }
        return body.child(
            col()
                .role("status")
                .label("Loading wishlist")
                .w_full()
                .h(220.0)
                .center()
                .gap(10.0)
                .child(spinner("store-wishlist-loading-spinner", 18.0, fg_muted()))
                .child(
                    text("Loading wishlist…")
                        .font(type_section())
                        .color(fg_muted()),
                ),
        );
    }

    let items = dedupe_tiles(&s.store_ext.wishlist);
    if items.is_empty() {
        return body.child(
            col()
                .w_full()
                .min_h(260.0)
                .center()
                .gap(14.0)
                .child(text("Wishlist is empty").font(type_control()).color(FG))
                .child(
                    Btn::secondary("store-wishlist-browse", "Browse the store").on_press(
                        |s: &mut AppState| {
                            s.store_tab = 0;
                            s.store_clear_search();
                        },
                    ),
                ),
        );
    }

    let mut sale: Vec<&StoreTile> = Vec::new();
    let mut rest: Vec<&StoreTile> = Vec::new();
    for item in &items {
        if item.discount > 0
            && owned_lookup
                .find(&s.games, &item.app_id, &item.name)
                .is_none()
        {
            sale.push(item);
        } else {
            rest.push(item);
        }
    }

    let checking = s.store_ext.wishlist_checking;
    let checked = !checking && s.store_ext.wishlist_checked_until > s.clock_now();
    let check_label = if checking {
        "Checking prices…"
    } else if checked {
        "Prices checked"
    } else {
        "Check prices"
    };
    let check_btn = Btn::secondary("store-check-prices", check_label)
        .icon_opt(checked.then(|| icon_check(14.0, good())))
        .busy(checking)
        .on_press(|s: &mut AppState| s.store_check_wishlist_prices());

    let mut head = row()
        .w_full()
        .pt(4.0)
        .px(PAGE_GUTTER)
        .pb(6.0)
        .justify_between()
        .center_y();
    if !sale.is_empty() {
        head = head.child(text("On sale now").font(type_title()).color(FG));
    } else {
        head = head.child(el().w(1.0).h(1.0));
    }
    head = head.child(check_btn);

    let grid_card_w = store_grid_card_width(s.store_viewport_width());
    let first_items: Vec<&StoreTile> = if sale.is_empty() {
        items.iter().collect()
    } else {
        sale.clone()
    };
    body = body.child(head).child(
        row()
            .w_full()
            .pt(8.0)
            .px(PAGE_GUTTER)
            .flex_wrap()
            .gap(STORE_TILE_GAP)
            .children(first_items.into_iter().map(|t| {
                store_tile_card_with_owned(
                    t,
                    "wish-sale",
                    None,
                    s,
                    owned_lookup,
                    scale,
                    grid_card_w,
                )
            })),
    );

    if !sale.is_empty() && !rest.is_empty() {
        body = body
            .child(
                row()
                    .w_full()
                    .mt(32.0)
                    .pt(4.0)
                    .px(PAGE_GUTTER)
                    .pb(6.0)
                    .child(text("Not on sale").font(type_title()).color(FG)),
            )
            .child(
                row()
                    .w_full()
                    .pt(8.0)
                    .px(PAGE_GUTTER)
                    .flex_wrap()
                    .gap(STORE_TILE_GAP)
                    .children(rest.into_iter().map(|t| {
                        store_tile_card_with_owned(
                            t,
                            "wish-rest",
                            None,
                            s,
                            owned_lookup,
                            scale,
                            grid_card_w,
                        )
                    })),
            );
    }
    body
}

fn search_view(s: &AppState, owned_lookup: &OwnedGameLookup, scale: f32) -> El {
    let body = col()
        .key("store-search-body")
        .w_full()
        .transition(Transition::opacity().springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK)));

    if s.store_ext.search_pending {
        return body.child(
            col()
                .key("store-search-loading")
                .role("status")
                .label("Searching the store")
                .w_full()
                .h(220.0)
                .center()
                .gap(10.0)
                .child(spinner("store-search-spinner", 18.0, fg_muted()))
                .child(text("Searching…").font(type_section()).color(fg_muted())),
        );
    }

    if let Some(ref err) = s.store_ext.search_error {
        return body.child(unreachable_view(
            "Search unavailable",
            err,
            "store-search-retry",
            retry_search,
            false,
        ));
    }

    let Some(ref raw_results) = s.store_search_results else {
        return body.child(
            col()
                .key("store-search-loading")
                .role("status")
                .label("Searching the store")
                .w_full()
                .h(220.0)
                .center()
                .gap(10.0)
                .child(spinner("store-search-spinner", 18.0, fg_muted()))
                .child(text("Searching…").font(type_section()).color(fg_muted())),
        );
    };

    let results = dedupe_tiles(raw_results);
    if results.is_empty() {
        let shown_q = if s.store_ext.search_query_sent.is_empty() {
            s.store_query.text.trim().to_string()
        } else {
            s.store_ext.search_query_sent.clone()
        };
        return body.child(
            col()
                .w_full()
                .py(96.0)
                .center()
                .gap(16.0)
                .child(
                    text(format!("No store results for “{shown_q}”"))
                        .font(type_control())
                        .color(FG),
                )
                .child(
                    Btn::secondary("store-clear-search", "Clear search")
                        .on_press(|s: &mut AppState| s.store_clear_search()),
                ),
        );
    }

    let grid_card_w = store_grid_card_width(s.store_viewport_width());
    body.child(
        row()
            .w_full()
            .pt(8.0)
            .px(PAGE_GUTTER)
            .flex_wrap()
            .gap(STORE_TILE_GAP)
            .children(results.iter().map(|t| {
                store_tile_card_with_owned(t, "search", None, s, owned_lookup, scale, grid_card_w)
            })),
    )
}

pub fn hero_height_for_window(window_height: f32) -> f32 {
    let win_h = if window_height > 1.0 {
        window_height
    } else {
        800.0
    };
    (win_h * 0.52).clamp(380.0, 560.0)
}

pub fn hero_side_list_visible_count(hero_h: f32) -> usize {
    let list_h = (hero_h - 18.0).max(0.0);
    let header_h = 26.0;
    let row_h = 76.0;
    let gap = 6.0;
    (((list_h - header_h + gap) / (row_h + gap)).floor() as isize).max(1) as usize
}

pub fn hero_visible_count(total: usize, viewport_w: f32, window_height: f32) -> usize {
    if total == 0 {
        return 0;
    }
    let show_side_list = total >= 4 && viewport_w >= 860.0;
    if show_side_list {
        hero_side_list_visible_count(hero_height_for_window(window_height)).min(total)
    } else {
        total
    }
}

fn hero_section(s: &AppState, hero_items: &[StoreTile], scale: f32) -> El {
    let gamepad = s.input_mode == InputMode::Gamepad;
    let (ring_w, ring_off, ring_col) = focus_ring_style(gamepad);
    let count = hero_items.len();
    let show_side_list = count >= 4 && s.store_viewport_width() >= 860.0;
    let hero_h = hero_height_for_window(s.chrome.window_height);
    let visible_count = hero_visible_count(count, s.store_viewport_width(), s.chrome.window_height)
        .max(1)
        .min(count);
    let active_idx = s.store_hero_index % visible_count;
    let hero = &hero_items[active_idx];
    let hero_img = best_hero_image(s, hero, scale);
    let hero_wished = s.store_is_wished(&hero.app_id, hero.wished);
    let hero_tile = hero.clone();
    let hero_flight = format!("store:hero:{}", hero.app_id);

    let mut banner_art = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(RADIUS_PANEL)
        .continuous_corners()
        .clip_rounded(RADIUS_PANEL);
    let has_hero_art = hero_img.is_some();
    if let Some(img) = hero_img {
        banner_art = banner_art.pixels_fit(img.pixels(), SurfaceFit::Fill);
    } else {
        banner_art = banner_art.fill(BG).border(1.0, card_border());
    }
    banner_art = banner_art
        .child(
            el().key("store-hero-scrim-v")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .linear_gradient(
                    std::f32::consts::PI,
                    [
                        (0.0, BG.alpha(0.0)),
                        (0.45, BG.alpha(0.08)),
                        (0.76, BG.alpha(0.58)),
                        (1.0, BG.alpha(0.90)),
                    ],
                ),
        )
        .child(
            el().key("store-hero-scrim-h")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [
                        (0.0, BG.alpha(0.68)),
                        (0.42, BG.alpha(0.24)),
                        (0.75, BG.alpha(0.0)),
                    ],
                ),
        );

    let mut copy_col = col()
        .pin(Some(32.0), None, Some(32.0), Some(28.0))
        .gap(12.0)
        .items_start();

    let hero_backdrop =
        GlassBackdrop::from_media(has_hero_art && !crate::shell::modal_scrim_active(s));
    if hero.soon || hero_wished {
        let mut tags = row().gap(8.0).center_y().flex_wrap();
        if hero.soon {
            tags = tags.child(apply_glass_over(
                el().px(12.0).py(4.0).radius(RADIUS_PILL).child(
                    text(hero_when(hero.when.as_deref()))
                        .font(type_small())
                        .color(FG),
                ),
                ExoGlass::ClearMedia,
                hero_backdrop,
            ));
        }
        if hero_wished {
            tags = tags.child(apply_glass_over(
                row()
                    .px(12.0)
                    .py(4.0)
                    .gap(6.0)
                    .center_y()
                    .radius(RADIUS_PILL)
                    .child(icon_bookmark_filled(12.0, FG))
                    .child(text("On wishlist").font(type_small()).color(FG)),
                ExoGlass::ClearMedia,
                hero_backdrop,
            ));
        }
        copy_col = copy_col.child(tags);
    }

    copy_col = copy_col.child(
        text(hero.name.clone())
            .key(format!("store-hero-title-{}", hero.app_id))
            .font(type_first_run())
            .color(FG)
            .w_full()
            .max_w(560.0)
            .wrap(),
    );

    if let Some(price_el) = render_price(
        hero.free,
        hero.final_cents.or(hero.final_price),
        hero.initial,
        hero.discount,
        hero.currency.as_deref(),
        hero.price_text.as_deref(),
        hero.was_text.as_deref(),
        false,
        true,
    ) {
        copy_col = copy_col.child(apply_glass_over(
            row()
                .h(32.0)
                .px(14.0)
                .gap(8.0)
                .center_y()
                .radius(RADIUS_PILL)
                .child(price_el),
            ExoGlass::ClearMedia,
            hero_backdrop,
        ));
    }

    let main_banner = el()
        .key("store-hero-open")
        .role("button")
        .label(format!("Open {}", hero.name))
        .focusable(true)
        .focus_ring(ring_w, ring_off, ring_col)
        .hit()
        .hover_group()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .grow(1.0)
        .min_w(0.0)
        .h(hero_h)
        .radius(RADIUS_PANEL)
        .continuous_corners()
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .matched(hero_flight.clone())
        .motion(SPRING_FLIGHT)
        .on_press_tx(move |s: &mut AppState, tx| {
            s.store_open_tile_from(hero_tile.clone(), None, Some(hero_flight.clone()), tx);
        })
        .child(banner_art)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RADIUS_PANEL)
                .continuous_corners()
                .fill(hover_fill())
                .border(1.0, FG.alpha(0.16))
                .group_opacity(0.0, 1.0)
                .inert(),
        )
        .child(copy_col);

    let hero_dots = (visible_count >= 2 && !show_side_list).then(|| {
        row()
            .key("store-hero-dots")
            .pin(None, None, Some(24.0), Some(22.0))
            .gap(4.0)
            .center_y()
            .children((0..visible_count).map(|i| {
                let on = i == active_idx;
                let item_name = &hero_items[i].name;
                el().key(format!("hero-pip-{i}"))
                    .role("button")
                    .label(format!("Show {item_name}"))
                    .checked(on)
                    .focusable(true)
                    .focus_ring(ring_w, ring_off, ring_col)
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .size(28.0, 24.0)
                    .center()
                    .radius(RADIUS_PILL)
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .motion(SPRING_QUICK)
                    .on_press(move |s: &mut AppState| s.store_select_hero(i))
                    .child(
                        el().size(if on { 18.0 } else { 8.0 }, 8.0)
                            .radius(RADIUS_PILL)
                            .fill(if on { FG } else { FG.alpha(0.38) })
                            .motion(SPRING_QUICK),
                    )
            }))
    });

    let mut hero_row = row()
        .key("store-hero-section")
        .w_full()
        .px(PAGE_GUTTER)
        .gap(16.0)
        .items_start()
        .on_hover_change(|s: &mut AppState, inside, tx| {
            s.store_ext.hero_hovered = inside;
            if !inside {
                s.store_ext.hero_timer_start = s.clock_now();
                s.store_wake();
            }
            tx.live_only();
        })
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .child(main_banner.w_full())
                .children(hero_dots),
        );

    if show_side_list {
        let turns = !s.effective_reduce_motion();
        let row_gap = 6.0;
        let scroll_avail = (hero_h - 42.0).max(76.0);
        let pick_h = ((scroll_avail - row_gap * (visible_count.saturating_sub(1) as f32))
            / visible_count as f32)
            .floor()
            .max(76.0);
        let pick_rows = hero_items[..visible_count]
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let is_on = i == active_idx;
                let thumb_img = best_pick_image(s, item, scale);
                let mut thumb = el()
                    .key(format!("hero-thumb-{i}"))
                    .size(106.0, 62.0)
                    .radius(RADIUS_SMALL)
                    .continuous_corners()
                    .clip_rounded(RADIUS_SMALL);
                if let Some(img) = thumb_img {
                    thumb = thumb.pixels_fit(img.pixels(), SurfaceFit::Fill);
                } else {
                    thumb = thumb.fill(BG);
                }

                let mut meta_col = col().grow(1.0).min_w(0.0).gap(4.0).child(
                    text(item.name.clone())
                        .font(if is_on {
                            type_section()
                        } else {
                            type_control()
                        })
                        .color(if is_on { FG } else { fg_muted() })
                        .w_full()
                        .max_lines(2),
                );
                if item.soon {
                    meta_col = meta_col.child(
                        text(hero_when(item.when.as_deref()))
                            .font(type_small())
                            .color(fg_muted())
                            .truncate(),
                    );
                } else if let Some(price_el) = render_price(
                    item.free,
                    item.final_cents.or(item.final_price),
                    item.initial,
                    item.discount,
                    item.currency.as_deref(),
                    item.price_text.as_deref(),
                    item.was_text.as_deref(),
                    false,
                    false,
                ) {
                    meta_col = meta_col.child(price_el);
                }

                let item_tile = item.clone();
                let pick_flight = format!("store:hero:{}", item.app_id);
                let pick_label = if is_on {
                    format!("Open {}", item.name)
                } else {
                    format!("Show {}", item.name)
                };
                let mut pick = row()
                    .key(format!("hero-dot-{i}"))
                    .role("button")
                    .label(pick_label)
                    .checked(is_on)
                    .focusable(true)
                    .focus_ring(ring_w, ring_off, ring_col)
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .w_full()
                    .h(pick_h)
                    .px(8.0)
                    .py(7.0)
                    .gap(12.0)
                    .center_y()
                    .radius(RADIUS_CARD)
                    .continuous_corners()
                    .clip_rounded(RADIUS_CARD)
                    .fill(if is_on { selected_fill() } else { TRANSPARENT })
                    .hover(if is_on { subtle_fill() } else { hover_fill() })
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .motion(SPRING_QUICK)
                    .on_press_tx(move |s: &mut AppState, tx| {
                        if is_on {
                            s.store_open_tile_from(
                                item_tile.clone(),
                                None,
                                Some(pick_flight.clone()),
                                tx,
                            );
                        } else {
                            s.store_select_hero(i);
                        }
                    })
                    .child(thumb)
                    .child(meta_col);
                if is_on && turns && visible_count > 1 {
                    pick = pick.child(
                        row()
                            .key("store-hero-step-indicator")
                            .pin(Some(10.0), None, Some(10.0), Some(0.0))
                            .h(2.0)
                            .gap(3.0)
                            .children((0..visible_count).map(|step| {
                                el().key(format!("store-hero-step-{step}"))
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .h(2.0)
                                    .radius(RADIUS_PILL)
                                    .fill(if step <= active_idx {
                                        FG.alpha(0.55)
                                    } else {
                                        FG.alpha(0.16)
                                    })
                            })),
                    );
                }
                pick
            });

        let side_list = col()
            .key("store-hero-side-list")
            .w(316.0)
            .h(hero_h)
            .padding(8.0)
            .gap(6.0)
            .radius(RADIUS_PANEL)
            .continuous_corners()
            .clip_rounded(RADIUS_PANEL)
            .fill(surface_card())
            .border(1.0, card_border())
            .child(
                row()
                    .w_full()
                    .h(20.0)
                    .px(8.0)
                    .justify_between()
                    .center_y()
                    .child(text("Featured").font(type_label()).color(fg_muted()))
                    .child(
                        text(format!("{}/{}", active_idx + 1, visible_count))
                            .key("store-hero-counter")
                            .font(type_label().features("'tnum' 1"))
                            .color(fg_muted()),
                    ),
            )
            .child(
                col()
                    .key("store-hero-side-scroll")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .gap(row_gap)
                    .children(pick_rows),
            );
        hero_row = hero_row.child(side_list);
    }

    hero_row
}

pub fn view(s: &AppState, scale: f32) -> El {
    s.store_ext.last_scale.set(scale);
    if s.store_has_page_open() {
        return crate::store_page::view(s, scale);
    }

    let gamepad = s.input_mode == InputMode::Gamepad;
    let owned_lookup = Rc::new(OwnedGameLookup::build(&s.games));
    let searching = s.store_query.text.trim().len() >= 2
        || s.store_ext.search_pending
        || s.store_search_results.is_some()
        || s.store_ext.search_error.is_some();
    let active_home = !searching && s.store_tab == 0;
    let active_wish = !searching && s.store_tab == 1;

    let search_input = text_input(&s.store_query, type_body())
        .key("store-search-input")
        .label("Search the store")
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .color(FG)
        .placeholder("Search the store", FG.alpha(0.78))
        .on_edit(edit_access(|s: &mut AppState| &mut s.store_query))
        .on_submit(|s: &mut AppState, _| {
            let q = s.store_query.text.trim().to_string();
            s.store_run_search_now(q);
        });

    let mut search_bar = apply_glass_over(
        row()
            .role("textbox")
            .grow(1.0)
            .min_w(140.0)
            .max_w(360.0)
            .h(SEARCH_FIELD_H)
            .pl(12.0)
            .pr(if s.store_query.text.is_empty() {
                12.0
            } else {
                4.0
            })
            .gap(8.0)
            .center_y()
            .hit()
            .cursor(Cursor::Text)
            .radius(RADIUS_PILL)
            .border(1.0, control_border())
            .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .child(icon_search(14.0, FG.alpha(0.82)))
            .child(search_input),
        ExoGlass::Control,
        GlassBackdrop::Black,
    );

    if !s.store_query.text.is_empty() {
        search_bar = search_bar.child(
            IconBtn::quiet(
                "store-search-clear-icon",
                "Clear search",
                icon_close(12.0, FG.alpha(0.82)),
            )
            .compact()
            .on_press(|s: &mut AppState| s.store_clear_search()),
        );
    }

    let tab_group = apply_glass_over(
        row()
            .role("tablist")
            .label("Store sections")
            .focus_group()
            .h(32.0)
            .px(2.0)
            .py(2.0)
            .center_y()
            .radius(RADIUS_PILL)
            .border(1.0, control_border())
            .child(
                tab_pill("store-tab-discover", "Discover", active_home, gamepad).on_press(
                    |s: &mut AppState| {
                        s.store_tab = 0;
                        s.store_clear_search();
                    },
                ),
            )
            .child(
                tab_pill("store-tab-wishlist", "Wishlist", active_wish, gamepad).on_press(
                    |s: &mut AppState| {
                        s.store_tab = 1;
                        s.store_clear_search();
                        if !s.store_ext.wishlist_loaded {
                            s.load_store_wishlist();
                        }
                    },
                ),
            ),
        ExoGlass::Control,
        GlassBackdrop::Black,
    );

    struct StatusError<'a> {
        msg: &'a str,
        retry_key: &'static str,
        on_retry: fn(&mut AppState),
        busy: bool,
    }
    let status_err: Option<StatusError<'_>> = if searching {
        None
    } else if s.store_tab == 1 {
        s.store_ext
            .wishlist_loaded
            .then_some(s.store_ext.wishlist_error.as_deref())
            .flatten()
            .map(|msg| StatusError {
                msg,
                retry_key: "store-wishlist-err-retry",
                on_retry: retry_check_prices,
                busy: s.store_ext.wishlist_checking,
            })
    } else {
        s.store_home
            .as_ref()
            .and(s.store_ext.home_error.as_deref())
            .map(|msg| StatusError {
                msg,
                retry_key: "store-home-err-retry",
                on_retry: retry_home,
                busy: s.store_ext.home_refreshing,
            })
    };

    let mut right_tools = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .justify_end()
        .center_y()
        .child(search_bar);
    if active_home {
        let refresh_btn = IconBtn::secondary(
            "store-refresh",
            if s.store_ext.home_refreshing {
                "Refreshing the store"
            } else {
                "Refresh the store"
            },
            icon_refresh(14.0, FG),
        )
        .busy(s.store_ext.home_refreshing)
        .on_press(|s: &mut AppState| s.load_store_home(true));
        right_tools = right_tools.child(refresh_btn);
    } else {
        right_tools = right_tools.child(el().size(32.0, 32.0));
    }

    let sub_bar = row()
        .w_full()
        .pt(12.0)
        .px(PAGE_GUTTER)
        .pb(16.0)
        .gap(12.0)
        .justify_between()
        .center_y()
        .child(tab_group)
        .child(right_tools);

    let mut page = col()
        .key("store-browse-page")
        .w_full()
        .fill(BG)
        .pt(TITLEBAR_HEIGHT)
        .pb(56.0)
        .on_layout_tx(|s: &mut AppState, rect, tx| {
            if rect[2] > 1.0 && (s.store_ext.viewport_width - rect[2]).abs() > 0.5 {
                s.store_ext.viewport_width = rect[2];
            } else {
                tx.live_only();
            }
        })
        .transition(
            Transition::offset(0.0, 10.0)
                .combined(Transition::opacity())
                .springs(SpringPair::new(SPRING_BASE, SPRING_QUICK)),
        )
        .child(sub_bar);

    if let Some(err) = status_err {
        let safe_msg = friendly_store_error(Some(err.msg), "Unable to load the store. Try again.");
        page = page.child(
            row()
                .key("store-status-error")
                .role("alert")
                .w_full()
                .px(PAGE_GUTTER)
                .pb(12.0)
                .gap(12.0)
                .center_y()
                .child(
                    col().grow(1.0).min_w(0.0).child(
                        text(safe_msg)
                            .font(type_small())
                            .color(bad())
                            .w_full()
                            .wrap(),
                    ),
                )
                .child(
                    Btn::secondary(err.retry_key, "Try again")
                        .compact()
                        .busy(err.busy)
                        .on_press(err.on_retry),
                ),
        );
    }

    if searching {
        return page.child(search_view(s, &owned_lookup, scale));
    }

    if s.store_tab == 1 {
        return page.child(wishlist_view(s, &owned_lookup, scale));
    }

    let Some(ref home) = s.store_home else {
        if let Some(ref err) = s.store_ext.home_error {
            return page.child(unreachable_view(
                "Store unavailable",
                err,
                "store-home-retry",
                retry_home,
                s.store_ext.home_refreshing,
            ));
        }
        return page.child(
            col()
                .key("store-loading-body")
                .role("status")
                .label("Loading the store")
                .w_full()
                .h(220.0)
                .center()
                .gap(10.0)
                .child(spinner("store-home-loading-spinner", 18.0, fg_muted()))
                .child(
                    text("Loading the store…")
                        .font(type_section())
                        .color(fg_muted()),
                ),
        );
    };

    let mut discover = col().key("store-discover-body").w_full().transition(
        Transition::offset(0.0, 8.0)
            .combined(Transition::opacity())
            .springs(SpringPair::new(SPRING_BASE, SPRING_QUICK)),
    );

    let mut rendered_any = false;
    let hero_items = dedupe_tiles(&home.hero);
    if !hero_items.is_empty() {
        rendered_any = true;
        discover = discover.child(hero_section(s, &hero_items, scale));
    }

    for (idx, shelf) in home.shelves.iter().enumerate() {
        let deduped = dedupe_tiles(&shelf.items);
        if deduped.is_empty() {
            continue;
        }
        rendered_any = true;
        let (can_prev, can_next) = s.store_any_shelf_can_page(idx, deduped.len());
        let slot = s.store_shelf_slot(idx);
        discover = discover.child(store_shelf_row(
            s,
            &shelf.id,
            &shelf.title,
            &deduped,
            Some(&shelf.id),
            can_prev,
            can_next,
            slot,
            Rc::clone(&owned_lookup),
            scale,
            Some(idx),
        ));
    }

    if !rendered_any {
        return page.child(
            col()
                .key("store-empty-body")
                .w_full()
                .min_h(260.0)
                .center()
                .gap(14.0)
                .child(
                    text("No store content is available.")
                        .font(type_control())
                        .color(FG),
                )
                .child(
                    Btn::secondary("store-empty-retry", "Try again")
                        .busy(s.store_ext.home_refreshing)
                        .on_press(retry_home),
                ),
        );
    }

    page.child(discover)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell;
    use crate::state::{AppState, Room};
    use rune::motion_gate::Run;
    use rune::render::KIND_LIQUID_GLASS;
    use rune::{Env, Runtime};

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
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.frame(0.0);
        rt.update(|s, _| {
            let home = s.store_home.as_mut().expect("demo store home");
            let base = home.hero.first().cloned().expect("demo hero");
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
            glass_draws <= 6,
            "Store: {glass_draws} Liquid Glass draws, bound 6"
        );

        let (hero_rect, _) = rt
            .presented("store-hero-open")
            .expect("store-hero-open presented");
        assert!(
            (hero_rect[3] - 560.0).abs() <= 1.0,
            "expected 560px hero height, got {}",
            hero_rect[3]
        );
        let (side_rect, _) = rt
            .presented("store-hero-side-list")
            .expect("store-hero-side-list presented with four featured games");
        assert!(
            (side_rect[1] - hero_rect[1]).abs() <= 1.0
                && (side_rect[3] - hero_rect[3]).abs() <= 1.0,
            "expected side-picker flush with hero banner: hero={hero_rect:?} side={side_rect:?}"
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
                    if f.kind == "pop-out"
                        && (f.element.contains("store-tab-pill")
                            || f.element.contains("store-hero-open")
                            || f.element.contains("sg-banner-"))
                    {
                        return false;
                    }
                    if f.kind == "jerk"
                        && (f.element.contains("store-browse-page")
                            || f.element.contains("store-hero-open")
                            || f.element.contains("sg-banner-"))
                    {
                        return false;
                    }
                    if f.kind == "jiggle" && f.element.contains("store-hero-scrim-") {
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
        assert!((sale_rect[0] - exo_kit::PAGE_GUTTER).abs() < 1.0);
        assert!((1920.0 - check_rect[0] - check_rect[2] - exo_kit::PAGE_GUTTER).abs() < 1.0);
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
    fn store_shelf_paging_disabled_arrows_and_hero_pips_work() {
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

        let (pip0, _) = rt.presented("hero-pip-0").expect("hero-pip-0");
        assert!(pip0[2] >= 24.0 && pip0[3] >= 24.0);
        let (p1x, p1y) = rt.find("hero-pip-1").expect("hero-pip-1");
        rt.pointer_down(p1x, p1y);
        rt.pointer_up(p1x, p1y);
        rt.frame(2.0 / 60.0);
        assert_eq!(rt.state.store_hero_index, 1);

        let (prev_rect, _) = rt.presented("shelf-prev-0").expect("prev presented");
        rt.pointer_down(
            prev_rect[0] + prev_rect[2] * 0.5,
            prev_rect[1] + prev_rect[3] * 0.5,
        );
        rt.pointer_up(
            prev_rect[0] + prev_rect[2] * 0.5,
            prev_rect[1] + prev_rect[3] * 0.5,
        );
        rt.frame(3.0 / 60.0);
        assert_eq!(rt.state.store_shelf_x[0], 0.0);

        let (next_x, next_y) = rt.find("shelf-next-0").expect("next");
        rt.pointer_down(next_x, next_y);
        rt.pointer_up(next_x, next_y);
        rt.frame(4.0 / 60.0);
        assert!(
            rt.state.store_shelf_x[0] >= STORE_SHELF_STRIDE,
            "shelf next must advance by at least one card stride"
        );
    }

    #[test]
    fn store_hero_side_list_shows_only_fully_fitting_picks_at_1280x800() {
        let make_state = || {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Store);
            s.settings.reduce_motion = false;
            s.chrome.window_focused = true;
            s.pc.mouse_panel_window_visible = true;
            s.store_ext.room_visible_since = None;
            let hero_items: Vec<StoreTile> = (0..6)
                .map(|i| StoreTile {
                    app_id: format!("7700{i}"),
                    name: format!("Featured Pick {i}"),
                    price_text: Some("$29.99".into()),
                    ..Default::default()
                })
                .collect();
            s.store_home = Some(exo_rpc::StoreHome {
                ok: true,
                hero: hero_items,
                shelves: Vec::new(),
                ..Default::default()
            });
            s
        };

        let mut rt = Runtime::new(
            make_state(),
            shell::view,
            (1296.0, 808.0),
            Env::new(true, 1.0),
        );
        rt.poll = Some(|st, now, tx| st.store_tick_with_tx(now, Some(tx)));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (side_rect, _) = rt
            .presented("store-hero-side-list")
            .expect("store-hero-side-list");
        let expected_fit = hero_side_list_visible_count(side_rect[3]);
        assert_eq!(expected_fit, 4, "4 picks fit fully at 1296x808");

        let side_bottom = side_rect[1] + side_rect[3];
        let mut last_bottom = 0.0_f32;
        for i in 0..expected_fit {
            let (pick_rect, _) = rt
                .presented(&format!("hero-dot-{i}"))
                .unwrap_or_else(|| panic!("hero-dot-{i} must be presented"));
            assert!(
                pick_rect[1] >= side_rect[1] && pick_rect[1] + pick_rect[3] <= side_bottom - 1.0,
                "pick {i} clipped outside side list: pick={pick_rect:?} side={side_rect:?}"
            );
            last_bottom = pick_rect[1] + pick_rect[3];
        }
        assert!(
            side_bottom - last_bottom <= 16.0,
            "side list must not leave a large blank gap below the last pick: side_bottom={side_bottom} last_bottom={last_bottom}"
        );
        assert!(rt.presented("hero-dot-4").is_none());
        assert!(rt.presented("hero-dot-5").is_none());

        assert!(rt.a11y_json().contains("1/4"));
        assert!(!rt.a11y_json().contains("/6"));
        for step in 0..4 {
            assert!(rt.presented(&format!("store-hero-step-{step}")).is_some());
        }
        assert!(rt.presented("store-hero-step-4").is_none());

        let mut visited = vec![rt.state.store_hero_index];
        for _ in 0..4 {
            rt.frame(crate::store_page::HERO_ROTATE_SECS + 0.1);
            visited.push(rt.state.store_hero_index);
        }
        assert_eq!(
            visited,
            vec![0, 1, 2, 3, 0],
            "rotation at 1296x808 must cycle exactly across the 4 visible picks"
        );
        assert!(rt.a11y_json().contains("1/4"));

        let mut rt_hd = Runtime::new(
            make_state(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt_hd.poll = Some(|st, now, tx| st.store_tick_with_tx(now, Some(tx)));
        rt_hd.frame(0.0);
        rt_hd.settle_all();
        rt_hd.frame(1.0 / 60.0);

        for i in 0..6 {
            assert!(rt_hd.presented(&format!("hero-dot-{i}")).is_some());
            assert!(rt_hd.presented(&format!("store-hero-step-{i}")).is_some());
        }
        assert!(rt_hd.a11y_json().contains("1/6"));
        let mut visited_hd = vec![rt_hd.state.store_hero_index];
        for _ in 0..6 {
            rt_hd.frame(crate::store_page::HERO_ROTATE_SECS + 0.1);
            visited_hd.push(rt_hd.state.store_hero_index);
        }
        assert_eq!(
            visited_hd,
            vec![0, 1, 2, 3, 4, 5, 0],
            "rotation at 1920x1080 must cycle across all 6 visible picks"
        );
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_store_proof() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use exo_rpc::{
            Game, StoreGame, StoreHome, StoreLowest, StoreOffer, StoreOtherOffers,
            StoreRecentReviews, StoreShelf, StoreSpec, remote_art,
        };
        use rune::ImageCache;
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};

        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let make_art = |cache: &ImageCache,
                        w: u32,
                        h: u32,
                        c0: [u8; 3],
                        c1: [u8; 3],
                        accent: [u8; 3]|
         -> rune::Image {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                let ty = y as f32 / (h.max(1) - 1).max(1) as f32;
                for x in 0..w {
                    let tx = x as f32 / (w.max(1) - 1).max(1) as f32;
                    let diag = ((tx * 0.65 + ty * 0.35) * 6.0).sin() * 0.5 + 0.5;
                    let glow_dx = tx - 0.68;
                    let glow_dy = ty - 0.36;
                    let glow = (1.0 - (glow_dx * glow_dx + glow_dy * glow_dy).sqrt() * 1.9)
                        .clamp(0.0, 1.0);
                    let r = c0[0] as f32 * (1.0 - ty)
                        + c1[0] as f32 * ty
                        + accent[0] as f32 * glow * 0.55
                        + diag * 12.0;
                    let g = c0[1] as f32 * (1.0 - ty)
                        + c1[1] as f32 * ty
                        + accent[1] as f32 * glow * 0.55
                        + diag * 10.0;
                    let b = c0[2] as f32 * (1.0 - ty)
                        + c1[2] as f32 * ty
                        + accent[2] as f32 * glow * 0.55
                        + diag * 16.0;
                    let idx = ((y * w + x) * 4) as usize;
                    rgba[idx] = r.clamp(0.0, 255.0) as u8;
                    rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
                    rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
                    rgba[idx + 3] = 255;
                }
            }
            let img = cache.rgba(w, h, rgba);
            let _ = img.wait();
            img
        };

        let seed_url = |s: &AppState, url: &str, max_dim: f32, img: rune::Image| {
            let dim = bucket_dim(max_dim);
            let key = format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(url));
            s.images
                .borrow_mut()
                .insert(key, Some(img), CacheRoom::Store, dim, 1.0);
        };

        let palettes: [([u8; 3], [u8; 3], [u8; 3]); 8] = [
            ([26, 38, 68], [14, 18, 30], [235, 115, 65]),
            ([44, 24, 58], [18, 12, 26], [190, 95, 240]),
            ([20, 56, 54], [10, 24, 26], [70, 220, 175]),
            ([64, 30, 24], [24, 12, 14], [245, 175, 60]),
            ([24, 44, 72], [12, 18, 32], [80, 185, 250]),
            ([52, 42, 22], [22, 18, 12], [230, 195, 90]),
            ([30, 52, 34], [12, 22, 16], [135, 225, 95]),
            ([56, 26, 44], [22, 12, 20], [240, 105, 155]),
        ];

        let catalog = vec![
            (
                "1091500",
                "Cyberpunk 2077",
                50,
                Some(2999),
                Some(5999),
                "$29.99",
                Some("$59.99"),
                Some("Very Positive"),
                Some(86),
                false,
                None,
            ),
            (
                "1145350",
                "Hades II",
                20,
                Some(2399),
                Some(2999),
                "$23.99",
                Some("$29.99"),
                Some("Overwhelmingly Positive"),
                Some(96),
                false,
                None,
            ),
            (
                "1245620",
                "Elden Ring",
                30,
                Some(4199),
                Some(5999),
                "$41.99",
                Some("$59.99"),
                Some("Very Positive"),
                Some(93),
                false,
                None,
            ),
            (
                "1086940",
                "Baldur’s Gate 3",
                15,
                Some(5099),
                Some(5999),
                "$50.99",
                Some("$59.99"),
                Some("Overwhelmingly Positive"),
                Some(97),
                false,
                None,
            ),
            (
                "2358720",
                "Black Myth: Wukong",
                0,
                Some(5999),
                Some(5999),
                "$59.99",
                None,
                Some("Overwhelmingly Positive"),
                Some(96),
                false,
                None,
            ),
            (
                "1030300",
                "Hollow Knight: Silksong",
                0,
                None,
                None,
                "",
                None,
                None,
                None,
                true,
                Some("Q4 2026"),
            ),
            (
                "1174180",
                "Red Dead Redemption 2",
                67,
                Some(1979),
                Some(5999),
                "$19.79",
                Some("$59.99"),
                Some("Very Positive"),
                Some(91),
                false,
                None,
            ),
            (
                "1817070",
                "Marvel’s Spider-Man",
                40,
                Some(3599),
                Some(5999),
                "$35.99",
                Some("$59.99"),
                Some("Overwhelmingly Positive"),
                Some(96),
                false,
                None,
            ),
        ];

        let tiles: Vec<StoreTile> = catalog
            .iter()
            .map(
                |&(id, name, disc, fc, init, pt, wt, rev, rev_pct, soon, when)| StoreTile {
                    app_id: id.into(),
                    name: name.into(),
                    discount: disc,
                    final_cents: fc,
                    initial: init,
                    currency: Some("USD".into()),
                    price_text: (!pt.is_empty()).then(|| pt.into()),
                    was_text: wt.map(Into::into),
                    review: rev.map(Into::into),
                    review_percent: rev_pct,
                    soon,
                    when: when.map(Into::into),
                    wished: id == "1145350" || id == "1030300" || id == "1245620",
                    similar_to: vec!["The Witcher 3".into(), "Deus Ex".into()],
                    art: Some(StoreArt {
                        poster: Some(StoreArt::steam_url(id, "poster")),
                        capsule: Some(StoreArt::steam_url(id, "capsule")),
                        header: Some(StoreArt::steam_url(id, "header")),
                        hero: Some(StoreArt::steam_url(id, "hero")),
                    }),
                    ..Default::default()
                },
            )
            .collect();

        let seed_all_art = |s: &AppState, cache: &ImageCache| {
            for (i, t) in tiles.iter().enumerate() {
                let (c0, c1, ac) = palettes[i % palettes.len()];
                let cover = make_art(cache, 300, 450, c0, c1, ac);
                let header = make_art(cache, 460, 215, c0, c1, ac);
                let hero = make_art(cache, 960, 540, c0, c1, ac);
                seed_url(
                    s,
                    &StoreArt::steam_url(&t.app_id, "poster"),
                    360.0,
                    cover.clone(),
                );
                seed_url(
                    s,
                    &StoreArt::steam_url(&t.app_id, "capsule"),
                    220.0,
                    header.clone(),
                );
                seed_url(
                    s,
                    &StoreArt::steam_url(&t.app_id, "header"),
                    220.0,
                    header.clone(),
                );
                seed_url(s, &StoreArt::steam_url(&t.app_id, "header"), 360.0, cover);
                seed_url(s, &StoreArt::steam_url(&t.app_id, "header"), 1920.0, header);
                seed_url(s, &StoreArt::steam_url(&t.app_id, "hero"), 1920.0, hero);
            }
            for i in 0..4 {
                let (c0, c1, ac) = palettes[(i + 2) % palettes.len()];
                let shot_url =
                    format!("https://shared.fastly.steamstatic.com/proof_ss_{i}.1920x1080.jpg");
                let thumb_url =
                    format!("https://shared.fastly.steamstatic.com/proof_ss_{i}.600x338.jpg");
                let full_img = make_art(cache, 960, 540, c0, c1, ac);
                let thumb_img = make_art(cache, 320, 180, c0, c1, ac);
                seed_url(s, &shot_url, 1920.0, full_img.clone());
                seed_url(s, &shot_url, 1440.0, full_img);
                seed_url(s, &thumb_url, 320.0, thumb_img);
            }
        };

        let base_state = || {
            let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 256 << 20);
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Store);
            s.games = vec![Game {
                id: "steam:1086940".into(),
                title: "Baldur’s Gate 3".into(),
                store: "steam".into(),
                owned: true,
                ..Default::default()
            }];
            seed_all_art(&s, &cache);
            s.image_cache = Some(cache);
            s.store_home = Some(StoreHome {
                ok: true,
                hero: tiles.iter().take(6).cloned().collect(),
                shelves: vec![
                    StoreShelf {
                        id: "top-sellers".into(),
                        title: "Top sellers".into(),
                        items: tiles.clone(),
                    },
                    StoreShelf {
                        id: "big-savings".into(),
                        title: "Big savings".into(),
                        items: tiles.iter().rev().cloned().collect(),
                    },
                ],
                ..Default::default()
            });
            s.store_ext.wishlist_loaded = true;
            s.store_ext.wishlist = vec![
                tiles[1].clone(),
                tiles[2].clone(),
                tiles[3].clone(),
                tiles[5].clone(),
            ];
            s
        };

        let game_page_state = || {
            let mut s = base_state();
            s.open_store_game("1091500");
            s.store_ext.seed = Some(tiles[0].clone());
            s.store_ext.from_shelf = Some("top-sellers".into());
            let shots: Vec<String> = (0..4)
                .map(|i| {
                    format!("https://shared.fastly.steamstatic.com/proof_ss_{i}.1920x1080.jpg")
                })
                .collect();
            s.store_game = Some(StoreGame {
                ok: true,
                app_id: "1091500".into(),
                name: "Cyberpunk 2077".into(),
                description: Some(
                    "Cyberpunk 2077 is an open-world, action-adventure RPG set in the megalopolis of Night City, where you play as a mercenary wrapped up in a do-or-die fight for survival. Upgrade your cyberware, master high-tech weaponry, and forge your own legend across dense districts.".into(),
                ),
                header: Some(StoreArt::steam_url("1091500", "header")),
                released: Some("Dec 10, 2020".into()),
                developers: vec!["CD PROJEKT RED".into()],
                publishers: vec!["CD PROJEKT RED".into()],
                genres: vec!["RPG".into(), "Action".into()],
                tags: vec![
                    "Cyberpunk".into(),
                    "Open World".into(),
                    "RPG".into(),
                    "Sci-fi".into(),
                    "Story Rich".into(),
                ],
                review_word: Some("Very Positive".into()),
                review_percent: Some(86),
                review_count: 724810,
                price_text: Some("$29.99".into()),
                was_text: Some("$59.99".into()),
                discount: 50,
                controller: Some("full".into()),
                play_station: true,
                languages: vec![
                    "English".into(),
                    "French".into(),
                    "German".into(),
                    "Japanese".into(),
                ],
                offers: vec![StoreOffer {
                    store: "1".into(),
                    name: "Steam".into(),
                    final_cents: Some(2999),
                    initial: Some(5999),
                    discount: 50,
                    currency: Some("USD".into()),
                    price_text: Some("$29.99".into()),
                    was_text: Some("$59.99".into()),
                    url: "https://store.steampowered.com/app/1091500".into(),
                }],
                screenshots: shots,
                art: tiles[0].art.clone(),
                fit: Some("recommended".into()),
                specs: vec![
                    StoreSpec {
                        label: "OS".into(),
                        minimum: Some("64-bit Windows 10".into()),
                        recommended: Some("64-bit Windows 10".into()),
                        mine: Some("Windows 11 Pro 64-bit (24H2)".into()),
                        meets: Some("recommended".into()),
                    },
                    StoreSpec {
                        label: "Processor".into(),
                        minimum: Some("Core i7-6700 or Ryzen 5 1600".into()),
                        recommended: Some("Core i7-12700 or Ryzen 7 7800X3D".into()),
                        mine: Some("AMD Ryzen 7 9800X3D 8-Core Processor".into()),
                        meets: Some("recommended".into()),
                    },
                    StoreSpec {
                        label: "Graphics".into(),
                        minimum: Some("GTX 1060 6GB or RX 580".into()),
                        recommended: Some("RTX 2060 SUPER or RX 5700 XT".into()),
                        mine: Some("NVIDIA GeForce RTX 4080 SUPER Founders Edition".into()),
                        meets: Some("below".into()),
                    },
                    StoreSpec {
                        label: "Memory".into(),
                        minimum: Some("12 GB RAM".into()),
                        recommended: Some("16 GB RAM".into()),
                        mine: Some("32 GB DDR5".into()),
                        meets: Some("recommended".into()),
                    },
                    StoreSpec {
                        label: "Storage".into(),
                        minimum: Some("70 GB SSD".into()),
                        recommended: Some("70 GB NVMe SSD".into()),
                        mine: Some("1.4 TB free NVMe".into()),
                        meets: Some("minimum".into()),
                    },
                    StoreSpec {
                        label: "DirectX".into(),
                        minimum: Some("Version 12".into()),
                        recommended: Some("Version 12".into()),
                        mine: None,
                        meets: None,
                    },
                ],
                ..Default::default()
            });
            s.store_offers = Some(StoreOtherOffers {
                ok: true,
                offers: vec![
                    StoreOffer {
                        store: "7".into(),
                        name: "GOG".into(),
                        final_cents: Some(2699),
                        initial: Some(5999),
                        discount: 55,
                        currency: Some("USD".into()),
                        price_text: Some("$26.99".into()),
                        was_text: Some("$59.99".into()),
                        url: "https://www.gog.com/en/game/cyberpunk_2077".into(),
                    },
                    StoreOffer {
                        store: "25".into(),
                        name: "Epic".into(),
                        final_cents: Some(2999),
                        initial: Some(5999),
                        discount: 50,
                        currency: Some("USD".into()),
                        price_text: Some("$29.99".into()),
                        was_text: Some("$59.99".into()),
                        url: "https://store.epicgames.com/p/cyberpunk-2077".into(),
                    },
                ],
                lowest: Some(StoreLowest {
                    final_cents: 2399,
                    at: "2026-06-28T00:00:00Z".into(),
                }),
                ..Default::default()
            });
            s.store_ext.recent_reviews = Some(StoreRecentReviews {
                ok: true,
                word: Some("Overwhelmingly Positive".into()),
                percent: Some(95),
                count: 8420,
            });
            s.store_sync_trailer_for_game();
            s
        };

        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let mut capture = |name: String, state: AppState, (w, h): (u32, u32), scroll_y: f32| {
            let mut rt = Runtime::new(
                state,
                shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
            );
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(rune::GlassPolicy::Glass);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            if scroll_y > 0.0 {
                rt.update(|_, tx| {
                    tx.scroll_to_instant("room-store-scroll", 0.0, scroll_y);
                });
            }
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
            rt.settle_all();
            rt.frame(4.0 / 60.0);
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let pixels = target.read(&gpu.device);
            image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                .expect("save proof png");
        };

        for size in [(1920u32, 1080u32), (1280u32, 800u32)] {
            capture(
                format!("proof-store-home-{}x{}.png", size.0, size.1),
                base_state(),
                size,
                0.0,
            );

            let mut wish = base_state();
            wish.store_tab = 1;
            capture(
                format!("proof-store-wishlist-{}x{}.png", size.0, size.1),
                wish,
                size,
                0.0,
            );

            let mut search = base_state();
            search.store_query.text = "cyber".into();
            search.store_ext.search_observed_query = "cyber".into();
            search.store_ext.search_query_sent = "cyber".into();
            search.store_search_results = Some(tiles.iter().take(5).cloned().collect());
            capture(
                format!("proof-store-search-{}x{}.png", size.0, size.1),
                search,
                size,
                0.0,
            );

            capture(
                format!("proof-store-game-top-{}x{}.png", size.0, size.1),
                game_page_state(),
                size,
                0.0,
            );

            capture(
                format!("proof-store-game-scrolled-{}x{}.png", size.0, size.1),
                game_page_state(),
                size,
                560.0,
            );

            let mut lb = game_page_state();
            lb.store_open_lightbox(1);
            capture(
                format!("proof-store-lightbox-{}x{}.png", size.0, size.1),
                lb,
                size,
                0.0,
            );
        }
    }

    #[test]
    fn store_hero_always_renders_text_title_and_never_requests_or_swaps_to_logo() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use exo_rpc::{StoreHome, remote_art};
        use rune::ImageCache;
        use std::sync::{Arc, Mutex};

        let cache = ImageCache::with_budget(Arc::new(|| {}), 32 << 20);
        let logo_img_0 = cache.rgba(64, 32, vec![255u8; 64 * 32 * 4]);
        let logo_img_1 = cache.rgba(64, 32, vec![220u8; 64 * 32 * 4]);
        let _ = logo_img_0.wait();
        let _ = logo_img_1.wait();

        let requested: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let requested_cb = Arc::clone(&requested);
        let tmp_dir =
            std::env::temp_dir().join(format!("exo-store-hero-no-logo-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);

        let picks = vec![
            StoreTile {
                app_id: "3010850".into(),
                name: "Gears of War: E-Day".into(),
                soon: true,
                when: Some("2026".into()),
                ..Default::default()
            },
            StoreTile {
                app_id: "3010851".into(),
                name: "STAR WARS: Galactic Racer".into(),
                soon: true,
                when: Some("2026".into()),
                ..Default::default()
            },
            StoreTile {
                app_id: "3010852".into(),
                name: "FINAL FANTASY VII REVELATION".into(),
                ..Default::default()
            },
            StoreTile {
                app_id: "3010853".into(),
                name: "Hollow Knight: Silksong".into(),
                ..Default::default()
            },
        ];

        let mut s = AppState::with_demo_games();
        s.image_cache = Some(cache);
        s.remote_cache_dir = Some(tmp_dir.clone());
        s.switch_room(Room::Store);
        s.test_remote_fetcher = Some(Arc::new(move |url, _dir| {
            requested_cb.lock().expect("lock").push(url.to_string());
            None
        }));
        s.store_home = Some(StoreHome {
            ok: true,
            hero: picks,
            ..Default::default()
        });

        for (app_id, img) in [("3010850", logo_img_0), ("3010851", logo_img_1)] {
            let logo_url = StoreArt::steam_url(app_id, "logo");
            let dim = bucket_dim(640.0);
            let key = format!(
                "rem:{}@{dim:.0}",
                remote_art::canonical_cache_key(&logo_url)
            );
            s.images
                .borrow_mut()
                .insert(key, Some(img), CacheRoom::Store, dim, 1.0);
        }

        let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.presented("store-hero-title-3010850").is_some(),
            "first hero pick must render its text title even when a logo is cached"
        );
        assert!(
            rt.presented("store-hero-logo-3010850").is_none(),
            "hero must never swap to a logo image"
        );
        assert!(rt.a11y_json().contains("Gears of War: E-Day"));

        let (px, py) = rt.find("hero-dot-1").expect("hero-dot-1");
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        assert!(
            rt.presented("store-hero-title-3010851").is_some(),
            "second hero pick must also render its text title"
        );
        assert!(
            rt.presented("store-hero-logo-3010851").is_none(),
            "second hero pick must never render a logo image"
        );
        assert!(rt.a11y_json().contains("STAR WARS: Galactic Racer"));

        let urls = requested.lock().expect("lock").clone();
        assert!(
            urls.iter().any(|u| u.contains("library_hero")),
            "expected hero banner art requests to hit fetcher, got {urls:?}"
        );
        assert!(
            !urls.iter().any(|u| u.contains("logo")),
            "store hero must never request logo art, got {urls:?}"
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
