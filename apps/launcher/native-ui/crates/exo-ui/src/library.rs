use crate::game_actions::{format_played_opt, format_relative_last_played};
use crate::library_state::{GameHold, LibraryFilter, format_bytes_short, is_installing_game};
use crate::state::{AppState, ContextMenuTarget, InputMode, OpenDropdown, Room};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    Ambient, AmbientHero, BG, Btn, CONTROL_GAP, CONTROL_H, CONTROL_H_HERO, Chip, CoverRail,
    CoverTile, EmptyTone, ExoScrollBar, FG, GRID_GAP_X, GRID_GAP_Y, Ground, HeroHeight, IconBtn,
    LABEL_VALUE_GAP, Lift, MOTION_FLIGHT, MOTION_IN, MOTION_OUT, Material, PAGE_X, PRESS_SCALE,
    PRIMARY_FG, RADIUS_COVER, RADIUS_PILL, RADIUS_RAISED, Reading, SHELF_GAP, SHELF_HEAD_GAP,
    SHELF_MAX_COVER_H, SelectTrigger, ShelfHead, ToolPill, chip_row, empty_state, fg_on_art,
    fg_secondary, fg_tertiary, focus_within_rings, good, header_glass_tint, icon_check,
    icon_chevron_left, icon_close, icon_download, icon_grid, icon_more_horiz, icon_play, icon_plus,
    icon_search, material, meta_spans, missing_art_face, page_frame, scrim_fill, search_field,
    select_trigger, spinner, type_body, type_control, type_detail, type_display, type_row_title,
    type_section, type_title, warn,
};
use exo_rpc::{Game, InstallProgress};
use rune::{
    Cursor, El, ScrollFade, ScrollSpec, SpringPair, SurfaceFit, Transition, Tx, col, edit_access,
    el, row, text, text_input,
};
use std::borrow::Cow;
use std::rc::Rc;

const COVER_OVERSCAN: f32 = 0.0175;
const GRID_TILE: (f32, f32, f32) = (150.0, 0.02, 178.0);
const GRID_COLS_MAX: usize = 24;
const DECK_COVER_H: (f32, f32, f32) = (204.0, 0.27, SHELF_MAX_COVER_H);
const HOME_HERO_H: (f32, f32, f32) = (360.0, 0.58, 720.0);
const HERO_LOCKUP_BOTTOM: f32 = 46.0;
const SHELF_OVERLAP: f32 = 84.0;
const SHELF_TO_SHELF: f32 = 22.0;
const GRID_HEAD_GAP: f32 = 44.0;
const HOME_LOGO_W: (f32, f32, f32) = (320.0, 0.28, 540.0);
const HOME_LOGO_H: (f32, f32, f32) = (112.0, 0.15, 180.0);
const SEARCH_W: (f32, f32, f32) = (200.0, 0.18, 300.0);
const HOME_META_GAP: f32 = 20.0;
const HOME_ACTION_GAP: f32 = 22.0;
const TITLE_MAX_W: f32 = 760.0;
const META_DOT_ROOM: f32 = 18.0;
const DECK_LIFT_ROOM: f32 = 8.0;
const GRID_HOVER_LIFT: f32 = 4.0;
const BADGE_H: f32 = 22.0;
const PICK_BADGE: f32 = 24.0;

fn clamp_by((lo, k, hi): (f32, f32, f32), v: f32) -> f32 {
    (v * k).clamp(lo, hi)
}

fn viewport(s: &AppState) -> (f32, f32) {
    let w = if s.chrome.top_bar_width > 0.0 {
        s.chrome.top_bar_width
    } else {
        1920.0
    };
    let h = if s.chrome.window_height > 0.0 {
        s.chrome.window_height
    } else {
        1080.0
    };
    (w, h)
}

pub(crate) fn owns_scroll(s: &AppState) -> bool {
    s.room == Room::Library && s.open_game_id.is_none()
}

pub(crate) fn deck_cover_h(window_h: f32) -> f32 {
    clamp_by(DECK_COVER_H, window_h).round()
}

pub(crate) fn whole_px_tile(w: f32, scale: f32) -> (f32, f32) {
    let w = (w * scale).floor() / scale;
    (w, (w * 1.5 * scale).round() / scale)
}

pub(crate) fn cover_picture(pixels: &rune::Pixels, w: f32, h: f32) -> El {
    let (ox, oy) = (w * COVER_OVERSCAN, h * COVER_OVERSCAN);
    el().pin(Some(-ox), Some(-oy), Some(-ox), Some(-oy))
        .pixels_fit(pixels, SurfaceFit::Fill)
}

pub fn all_grid_metrics(viewport_w: f32) -> (usize, f32, f32) {
    let vw = if viewport_w > 0.0 { viewport_w } else { 1920.0 };
    let usable = (vw - PAGE_X * 2.0).max(160.0);
    let min_tile_w = clamp_by(GRID_TILE, vw);
    // Round, not floor: a viewport sitting just under a column boundary would
    // otherwise drop a whole column and stretch every tile ~40 px past the target.
    let cols = (((usable + GRID_GAP_X) / (min_tile_w + GRID_GAP_X)).round() as usize)
        .clamp(1, GRID_COLS_MAX);
    let raw_w = ((usable - (cols.saturating_sub(1) as f32) * GRID_GAP_X) / cols as f32).max(120.0);
    let tile_w = (raw_w * 100.0).floor() / 100.0;
    let tile_h = tile_w * 1.5;
    (cols, tile_w, tile_h)
}

fn primary_verb(game: &Game) -> &'static str {
    if game.is_running {
        "Resume"
    } else if game.update_available {
        "Update"
    } else if game.installed {
        "Play"
    } else {
        "Install"
    }
}

fn active_transfer_for<'a>(s: &'a AppState, game: &Game) -> Option<&'a InstallProgress> {
    let p = s.install_progress.as_ref()?;
    if !p.is_active {
        return None;
    }
    is_installing_game(game, p.game_id.as_deref()).then_some(p)
}

fn is_queued_game(s: &AppState, game: &Game) -> bool {
    s.install_queue.as_ref().is_some_and(|q| {
        q.queued_game_ids
            .iter()
            .any(|id| is_installing_game(game, Some(id.as_str())))
    })
}

fn is_preloaded(game: &Game) -> bool {
    game.status.as_deref() == Some("Preloaded")
}

fn transfer_phase_label(transfer: &InstallProgress, installed: bool) -> String {
    let base = match transfer.phase.as_str() {
        "installing" => "Installing",
        "finalizing" => "Finalizing",
        _ if installed => "Updating",
        _ => "Downloading",
    };
    if transfer.percent > 0.0 {
        format!("{base} · {:.0}%", transfer.percent.clamp(0.0, 100.0))
    } else {
        format!("{base}…")
    }
}

fn played_words(minutes: u64) -> Option<String> {
    let full = format_played_opt(minutes)?;
    Some(match full.split_once(" hr ") {
        Some((hrs, _)) => format!("{hrs} hr"),
        None => full,
    })
}

fn lower_first(words: &str) -> String {
    let mut chars = words.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub(crate) fn game_meta_groups(
    game: &Game,
    transfer: Option<String>,
    with_size: bool,
) -> Vec<Vec<(String, bool)>> {
    let mut groups: Vec<Vec<(String, bool)>> = Vec::new();
    if let Some(hrs) = played_words(game.playtime_minutes) {
        groups.push(vec![(hrs, true), (" played".into(), false)]);
    }
    if let Some(when) = format_relative_last_played(game.last_played_utc.as_deref()) {
        groups.push(vec![
            ("Last played ".into(), false),
            (lower_first(&when), true),
        ]);
    }
    if let Some(words) = transfer {
        groups.push(vec![(words, false)]);
    } else if with_size {
        match game.size_bytes.filter(|&b| b > 0) {
            Some(bytes) if game.installed => {
                groups.push(vec![(format_bytes_short(bytes), false)]);
            }
            _ if !game.installed && !game.is_add_portable => {
                groups.push(vec![("Not installed".into(), false)]);
            }
            _ => {}
        }
    }
    let store = game.store_display();
    if !store.is_empty() {
        groups.push(vec![(store.to_string(), false)]);
    }
    groups
}

#[allow(clippy::too_many_arguments)]
fn cover_surface_inner(
    game: &Game,
    s: &AppState,
    scale: f32,
    size: [f32; 2],
    dim_uninstalled: bool,
    load_cover: bool,
    inactive_scrim: bool,
    fade_caption_on_hover: bool,
    prefix: &str,
) -> El {
    let [w, h] = size;
    let preloaded = is_preloaded(game);
    let dim = dim_uninstalled && !game.installed && !preloaded;
    let transfer = active_transfer_for(s, game);
    let queued = is_queued_game(s, game);
    let mut art = el()
        .size(w, h)
        .radius(RADIUS_COVER)
        .continuous_corners()
        .clip_rounded(RADIUS_COVER);

    let cover = if load_cover {
        s.cover_image_sized(game, w.max(h), scale)
    } else {
        None
    };

    if let Some(img) = cover.filter(|img| img.is_ready()) {
        let mut picture = cover_picture(img.pixels(), w, h);
        if dim {
            picture = picture.saturate(0.65).opacity(0.62);
        }
        art = art.child(picture);
    } else {
        let store = game.store_display();
        let mut face = missing_art_face(&game.title, (!store.is_empty()).then_some(store), dim)
            .key(format!("{prefix}-missing-art-{}", game.id));
        if fade_caption_on_hover {
            face = face.group_opacity(1.0, 0.0);
        }
        art = art.child(face);
    }
    if inactive_scrim {
        art = art.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG.alpha(0.12)),
        );
    }

    if s.covers_are_shining() {
        art = art.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .linear_gradient(
                    0.5,
                    [
                        (0.0, FG.alpha(0.0)),
                        (0.5, FG.alpha(0.12)),
                        (1.0, FG.alpha(0.0)),
                    ],
                )
                .inert(),
        );
    }

    let badge_max_w = (w - 16.0).max(48.0);
    if game.is_running || game.can_stop {
        art = art.child(badge_pill("Playing", Some(good()), badge_max_w));
    } else if let Some(tr) = transfer {
        art = art.child(badge_pill(
            &transfer_phase_label(tr, game.installed),
            Some(warn()),
            badge_max_w,
        ));
    } else if game.update_available && game.installed {
        art = art.child(badge_pill("Update", Some(warn()), badge_max_w));
    } else if queued {
        art = art.child(badge_pill("Queued", None, badge_max_w));
    } else if preloaded {
        art = art.child(badge_pill("Preloaded", None, badge_max_w));
    }

    if let Some(tr) = transfer {
        let share = (tr.percent as f32 / 100.0).clamp(0.0, 1.0);
        art = art.child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(exo_kit::PROGRESS_H)
                .fill(BG.alpha(0.5))
                .child(
                    el().w(w * share)
                        .h(exo_kit::PROGRESS_H)
                        .fill(FG)
                        .motion(MOTION_OUT),
                ),
        );
    }

    art
}

fn badge_pill(label: &str, dot: Option<rune::Color>, max_w: f32) -> El {
    row()
        .pin(Some(8.0), Some(8.0), None, None)
        .h(BADGE_H)
        .max_w(max_w)
        .px(9.0)
        .gap(6.0)
        .radius(RADIUS_PILL)
        .center_y()
        .fill(header_glass_tint())
        .children(dot.map(|c| exo_kit::status_dot_color(c, 6.0, None)))
        .child(
            text(label.to_string())
                .font(type_detail())
                .color(FG)
                .truncate(),
        )
}

fn launch_or_install(s: &mut AppState, id: &str) {
    let Some(game) = s.games.iter().find(|g| g.id == id) else {
        return;
    };
    let install = !game.installed && !game.is_running;
    let update = game.update_available && game.installed && !game.is_running;
    if install {
        s.install_game(id);
    } else if update {
        s.update_game(id);
    } else {
        s.launch_game_held(id);
    }
}

fn deck_card(game: &Game, active: bool, cover_h: f32, shift: f32, s: &AppState, scale: f32) -> El {
    let cover_w = (cover_h / exo_kit::COVER_RATIO).round();
    let id_click = game.id.clone();
    let id_hover = game.id.clone();
    let id_ctx = game.id.clone();
    let flight_id = format!("deck:{}", game.id);
    let key = format!("tile-{}", game.id);
    let ctx_targeted = matches!(
        s.context_menu.as_ref().map(|m| &m.target),
        Some(ContextMenuTarget::GameCard(cid)) if cid == &game.id
    );
    let scroll_key = key.clone();
    let scroll_key_ctx = key.clone();
    let art = cover_surface_inner(
        game,
        s,
        scale,
        [cover_w, cover_h],
        false,
        true,
        false,
        false,
        "deck",
    )
    .matched(flight_id.clone())
    .motion(MOTION_FLIGHT);
    CoverTile::new(key, game.title.clone(), art)
        .label(if active {
            format!("Open {}", game.title)
        } else {
            format!("Select {}", game.title)
        })
        .width(cover_w)
        .ratio(cover_h / cover_w)
        .lift(Lift::Deck)
        .selected(active || ctx_targeted)
        .veil(false)
        .offset_x(shift)
        .build_with(move |art| {
            art.press_on_down()
                .press_scale(PRESS_SCALE)
                .on_hover_change(move |s: &mut AppState, inside, tx| {
                    if inside {
                        s.schedule_deck_hover_handoff(id_hover.clone(), tx.clock(), tx);
                    } else {
                        s.cancel_deck_hover_handoff(&id_hover);
                    }
                    tx.live_only();
                })
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.input_mode = InputMode::Pointer;
                    s.clear_deck_hover_handoff();
                    if s.selected_game_id.as_deref() == Some(id_click.as_str()) {
                        s.open_game_page_from(&id_click, Some(flight_id.clone()), tx);
                    } else {
                        s.selected_game_id = Some(id_click.clone());
                        tx.scroll_into_view(scroll_key.clone());
                    }
                })
                .on_secondary_press(move |s: &mut AppState, p, tx| {
                    s.input_mode = InputMode::Pointer;
                    s.clear_deck_hover_handoff();
                    s.selected_game_id = Some(id_ctx.clone());
                    tx.scroll_into_view(scroll_key_ctx.clone());
                    let vp_w = if s.chrome.top_bar_width > 0.0 {
                        s.chrome.top_bar_width
                    } else {
                        1920.0
                    };
                    if p.x <= 24.0 || p.x >= vp_w - 24.0 || p.y <= 24.0 {
                        s.open_context_menu_at_element(
                            ContextMenuTarget::GameCard(id_ctx.clone()),
                            &scroll_key_ctx,
                        );
                    } else {
                        s.open_context_menu(ContextMenuTarget::GameCard(id_ctx.clone()), p.x, p.y);
                    }
                })
        })
}

fn grid_meta(game: &Game) -> String {
    let mut facts: Vec<String> = Vec::new();
    if game.family_shared {
        facts.push(match game.shared_by.as_deref() {
            Some(by) if !by.trim().is_empty() => format!("Shared by {by}"),
            _ => "Steam Family".into(),
        });
    }
    if let Some(hrs) = played_words(game.playtime_minutes) {
        facts.push(format!("{hrs} played"));
    }
    if !game.installed && !game.is_add_portable {
        facts.push("Not installed".into());
    }
    let store = game.store_display();
    if !store.is_empty() {
        facts.push(store.to_string());
    }
    facts.join(" · ")
}

fn grid_tile(game: &Game, card_w: f32, card_h: f32, s: &AppState, scale: f32, stem: &str) -> El {
    let id = game.id.clone();
    let id_ctx = game.id.clone();
    let id_play = game.id.clone();
    let flight_id = format!("grid:{stem}{}", game.id);
    let key = format!("tile-{stem}{}", game.id);
    let ctx_targeted = matches!(
        s.context_menu.as_ref().map(|m| &m.target),
        Some(ContextMenuTarget::GameCard(cid)) if cid == &game.id
    );
    let selecting = s.lib.selecting;
    let picked = selecting && s.lib.picked.contains(&game.id);
    let transfer = active_transfer_for(s, game);
    let pad_focus = s.input_mode == InputMode::Gamepad
        && s.lib.grid_focused_id.as_deref() == Some(game.id.as_str());
    let lifted = if selecting {
        picked
    } else {
        pad_focus || ctx_targeted
    };
    let lift = s.tile_hover_lift(&key);
    let lift_hover = lift.clone();
    let art = cover_surface_inner(
        game,
        s,
        scale,
        [card_w, card_h],
        !ctx_targeted,
        true,
        false,
        !selecting,
        "grid",
    )
    .matched(flight_id.clone())
    .motion(MOTION_FLIGHT);

    let mut cover = CoverTile::new(key, game.title.clone(), art)
        .width(card_w)
        .ratio(card_h / card_w)
        .lift(Lift::Grid)
        .selected(lifted)
        .hover_ring(true)
        .veil(!selecting)
        .picked(selecting.then_some(picked));
    if !selecting {
        cover = cover.meta(grid_meta(game));
        if transfer.is_none() {
            let starting = s.is_game_held(&game.id) == Some(GameHold::Starting);
            let icon = if !game.installed || game.update_available {
                icon_download(16.0, PRIMARY_FG)
            } else {
                icon_play(16.0, PRIMARY_FG)
            };
            cover = cover.play(
                Btn::primary(format!("tile-play-{}", game.id), primary_verb(game))
                    .aria_label(format!("{} {}", primary_verb(game), game.title))
                    .icon(icon)
                    .busy(starting)
                    .on_press(move |s: &mut AppState| launch_or_install(s, &id_play))
                    .w_full(),
            );
        }
    }

    let mut tile = cover
        .build_with(move |art| {
            art.press_on_down()
                .press_scale(PRESS_SCALE)
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.input_mode = InputMode::Pointer;
                    s.lib.grid_focused_id = Some(id.clone());
                    if s.lib.selecting {
                        s.toggle_pick_game(&id, tx.mods().shift);
                    } else {
                        s.open_game_page_from(&id, Some(flight_id.clone()), tx);
                    }
                })
                .on_secondary_press(move |s: &mut AppState, p, _| {
                    if s.lib.selecting {
                        return;
                    }
                    s.input_mode = InputMode::Pointer;
                    s.open_context_menu(ContextMenuTarget::GameCard(id_ctx.clone()), p.x, p.y);
                })
        })
        .live_offset(lift.smooth(MOTION_IN))
        .on_hover_change_any(move |inside, tx| {
            lift_hover.set(if inside {
                [0.0, -GRID_HOVER_LIFT]
            } else {
                [0.0, 0.0]
            });
            tx.live_only();
        });

    if selecting {
        let mut badge = el()
            .pin(None, None, Some(10.0), Some(10.0))
            .size(PICK_BADGE, PICK_BADGE)
            .radius(RADIUS_PILL)
            .center()
            .inert()
            .fill(if picked { FG } else { header_glass_tint() });
        if picked {
            badge = badge.child(icon_check(16.0, PRIMARY_FG));
        }
        tile = tile.child(badge);
    }
    tile
}

fn library_refresh_notice(s: &AppState, empty: bool, over_art: bool) -> Option<El> {
    if empty {
        return None;
    }
    let on_art = over_art && crate::shell::top_bar_over_media(s);
    let build_banner = |key: &'static str, msg: &'static str, btn: El| {
        let base = row()
            .key(key)
            .role("status")
            .label(msg)
            .w_full()
            .max_w(720.0)
            .pl(18.0)
            .pr(6.0)
            .py(6.0)
            .gap(12.0)
            .center_y()
            .justify_between()
            .radius(RADIUS_RAISED)
            .child(
                text(msg)
                    .font(type_body())
                    .color(if on_art { FG } else { fg_secondary() })
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            )
            .child(btn);
        if on_art {
            material(base, Material::Control, Ground::Art)
        } else {
            base
        }
    };
    if s.lib.library_error.is_some() {
        return Some(build_banner(
            "library-load-error-banner",
            "Showing saved games. Exo could not refresh them.",
            Btn::quiet("library-retry-saved", "Try again")
                .compact()
                .ground(if on_art { Ground::Glass } else { Ground::Void })
                .on_press(|s: &mut AppState| s.retry_library_load()),
        ));
    }
    if s.lib.refresh_error.is_some() && !s.lib.refresh_all_active {
        return Some(build_banner(
            "library-refresh-error-banner",
            "Unable to refresh the library. Check your connection and try again.",
            Btn::quiet("library-retry-refresh", "Try again")
                .compact()
                .ground(if on_art { Ground::Glass } else { Ground::Void })
                .on_press(|s: &mut AppState| s.refresh_library_all()),
        ));
    }
    None
}

fn library_empty_view(s: &AppState) -> El {
    if let Some(err) = s.lib.library_error.as_deref() {
        return col()
            .key("library-error-state")
            .w_full()
            .h_full()
            .pt(70.0)
            .center()
            .fill(BG)
            .child(empty_state(
                "Library unavailable",
                Some("Unable to load the library. Check your connection and try again."),
                Some(err),
                EmptyTone::Error,
                vec![
                    Btn::primary("library-error-retry", "Try again")
                        .on_press(|s: &mut AppState| s.retry_library_load()),
                ],
            ));
    }
    if s.refreshing {
        return col()
            .key("library-loading-state")
            .role("status")
            .label("Loading games")
            .w_full()
            .h_full()
            .pt(70.0)
            .center()
            .gap(12.0)
            .fill(BG)
            .child(spinner("library-loading-spinner", 20.0, FG))
            .child(
                text("Loading games…")
                    .font(type_body())
                    .color(fg_secondary()),
            );
    }
    col()
        .key("library-empty-state")
        .w_full()
        .h_full()
        .pt(70.0)
        .center()
        .fill(BG)
        .child(empty_state(
            "No games in Library",
            Some("Sign in to a store in Settings, or add a game Exo can start."),
            None,
            EmptyTone::Neutral,
            vec![
                Btn::primary("empty-add-game", "Add a game")
                    .icon(icon_plus(16.0, PRIMARY_FG))
                    .on_press(|s: &mut AppState| s.add_portable_program()),
                Btn::quiet("empty-store-settings", "Open settings")
                    .on_press(|s: &mut AppState| s.open_store_settings_from_empty()),
                Btn::quiet("empty-activate-key", "Activate key")
                    .on_press_tx(|s: &mut AppState, tx| s.open_key_modal(tx)),
            ],
        ))
}

fn attach_portable_file_drop(node: El, s: &AppState) -> El {
    let mut out = node
        .accepts_extensions(&["exe", "lnk", "bat", "cmd"])
        .on_drop_hover(|s: &mut AppState, over, _| {
            s.lib.library_file_hover = over;
        })
        .on_drop_files(|s: &mut AppState, files, _| {
            s.lib.library_file_hover = false;
            if let Some(first) = files.first()
                && let Some(path) = first.to_str()
            {
                s.add_portable_path(path);
            }
        });
    if s.lib.library_file_hover {
        out = out.child(
            col()
                .key("library-drop-hint")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .inert()
                .fill(scrim_fill())
                .child(material(
                    row()
                        .h(exo_kit::TOAST_H)
                        .px(18.0)
                        .gap(10.0)
                        .center_y()
                        .child(icon_plus(16.0, FG))
                        .child(
                            text("Drop to add this game to Library")
                                .font(type_control())
                                .color(FG),
                        ),
                    Material::Smoke,
                    Ground::Void,
                )),
        );
    }
    out
}

fn home_search(s: &AppState, ground: Ground) -> El {
    if !(s.library_search_open || !s.library_search.text.is_empty()) {
        return IconBtn::quiet("home-search-btn", "Search", icon_search(16.0, FG))
            .ground(ground)
            .on_press_tx(|s: &mut AppState, tx| {
                s.library_search_open = true;
                tx.focus("library-search-input", false);
            });
    }
    let bar = material(
        row()
            .key("home-inline-search")
            .cursor(Cursor::Text)
            .h(CONTROL_H)
            .pl(12.0)
            .pr(4.0)
            .gap(7.0)
            .center_y()
            .hit()
            .on_background_press_tx(|_: &mut AppState, tx| tx.focus("library-search-input", false))
            .child(icon_search(16.0, FG))
            .child(
                text_input(&s.library_search, type_control())
                    .key("library-search-input")
                    .label("Search library")
                    .grow(1.0)
                    .min_w(0.0)
                    .single_line()
                    .color(FG)
                    .placeholder_when_idle(&s.library_search, "Search library", fg_on_art())
                    .on_edit(edit_access(|s: &mut AppState| &mut s.library_search))
                    .on_input_key(|s: &mut AppState, ev, tx| {
                        if ev.key == rune::Key::Escape && ev.mods == rune::Mods::default() {
                            if !s.library_search.text.is_empty() {
                                s.library_search.text.clear();
                                s.library_search.sync_invariants();
                                tx.focus("library-search-input", false);
                            } else {
                                s.library_search_open = false;
                            }
                            true
                        } else {
                            false
                        }
                    }),
            )
            .child(
                IconBtn::plain("home-search-clear", "Close search", icon_close(16.0, FG))
                    .size_px(26.0)
                    .on_press(|s: &mut AppState| {
                        s.library_search.text.clear();
                        s.library_search.sync_invariants();
                        s.library_search_open = false;
                    }),
            ),
        Material::Control,
        ground,
    );
    focus_within_rings(row().w(240.0), bar, RADIUS_PILL)
}

fn home_tools(s: &AppState, total: usize, ground: Ground) -> El {
    row()
        .gap(CONTROL_GAP)
        .center_y()
        .child(home_search(s, ground))
        .child(
            ToolPill::new("home-all-games-btn", "All games", icon_grid(16.0, FG))
                .count(total.to_string())
                .aria_label(format!("All games, {total}"))
                .ground(ground)
                .on_press(|s: &mut AppState| {
                    s.library_all_games = true;
                    s.library_more_open = false;
                    s.library_add_open = false;
                }),
        )
        .child(
            IconBtn::quiet("home-more-btn", "More", icon_more_horiz(16.0, FG))
                .expanded(s.library_more_open)
                .ground(ground)
                .on_press(|s: &mut AppState| {
                    let next = !s.library_more_open;
                    s.library_add_open = false;
                    s.library_more_open = next;
                }),
        )
        .child(
            IconBtn::quiet("home-add-btn", "Add a game", icon_plus(16.0, FG))
                .expanded(s.library_add_open)
                .ground(ground)
                .on_press(|s: &mut AppState| s.toggle_library_add()),
        )
}

pub(crate) fn meta_width(groups: &[Vec<(String, bool)>]) -> f32 {
    let strong = rune::TextStyle {
        weight: 600.0,
        ..type_body()
    };
    let words: f32 = groups
        .iter()
        .flatten()
        .map(|(part, bold)| {
            let style = if *bold { strong } else { type_body() };
            rune::text::measure(part, &[], style, None).0
        })
        .sum();
    let dot = rune::text::measure("·", &[], type_body(), None).0 + META_DOT_ROOM;
    words + dot * groups.len().saturating_sub(1) as f32
}

fn home_readings(s: &AppState, game: &Game, scale: f32, bottom: f32) -> Vec<Reading> {
    let line = rune::text::measure("A", &[], type_body(), None).1;
    let meta_top = bottom - CONTROL_H_HERO - HOME_ACTION_GAP - line;
    let groups = game_meta_groups(
        game,
        active_transfer_for(s, game).map(|tr| transfer_phase_label(tr, game.installed)),
        true,
    );
    let mut readings = vec![Reading::text([PAGE_X, meta_top, meta_width(&groups), line])];
    let logo = s
        .logo_image(game, scale, s.current_cache_room())
        .filter(|img| img.is_ready() && img.error().is_none());
    if logo.is_none() {
        let (w, h) = rune::text::measure(&game.title, &[], type_display(), Some(TITLE_MAX_W));
        readings.push(Reading::large([PAGE_X, meta_top - HOME_META_GAP - h, w, h]));
    }
    readings
}

fn home_lockup(
    s: &AppState,
    game: &Game,
    scale: f32,
    (vw, vh): (f32, f32),
    ground: Ground,
    shade: f32,
) -> El {
    let transfer = active_transfer_for(s, game);
    let starting = s.is_game_held(&game.id) == Some(GameHold::Starting);
    let is_install = !game.installed && !game.is_running;
    let is_update = game.update_available && game.installed && !game.is_running;
    let play = if let Some(tr) = transfer {
        Btn::primary("play-selected", transfer_phase_label(tr, game.installed))
            .hero()
            .busy(true)
            .build()
    } else if starting {
        Btn::primary("play-selected", "Starting game…")
            .hero()
            .busy(true)
            .build()
    } else {
        let gid = game.id.clone();
        Btn::primary("play-selected", primary_verb(game))
            .hero()
            .icon(if is_install || is_update {
                icon_download(16.0, PRIMARY_FG)
            } else {
                icon_play(16.0, PRIMARY_FG)
            })
            .on_press(move |s: &mut AppState| launch_or_install(s, &gid))
    };
    let gid_more = game.id.clone();
    let details = Btn::quiet("home-game-details", "Game details")
        .hero()
        .ground(ground)
        .on_press_tx(move |s: &mut AppState, tx| {
            s.input_mode = InputMode::Pointer;
            s.open_game_page_from(&gid_more, Some(format!("deck:{gid_more}")), tx);
        });
    let transfer_words = transfer.map(|tr| transfer_phase_label(tr, game.installed));
    let meta = meta_spans(&game_meta_groups(game, transfer_words, true));
    let mut hero = AmbientHero::new(format!("hero-lockup-{}", game.id), game.title.clone())
        .gaps(HOME_META_GAP, HOME_ACTION_GAP)
        .shade(shade)
        .meta(meta)
        .action(play)
        .action(details);
    if let Some(logo) = s
        .logo_image(game, scale, s.current_cache_room())
        .filter(|img| img.is_ready() && img.error().is_none())
    {
        hero = hero.logo_pixels(
            logo.pixels(),
            clamp_by(HOME_LOGO_W, vw).round(),
            clamp_by(HOME_LOGO_H, vh).round(),
        );
    }
    hero.build()
        .pl(PAGE_X)
        .transition(if s.effective_reduce_motion() {
            Transition::none()
        } else {
            Transition::offset(0.0, 10.0)
                .combined(Transition::opacity())
                .springs(SpringPair::new(MOTION_IN, MOTION_OUT))
        })
}

fn store_shelf_label(game: &Game) -> &'static str {
    match game.store_display() {
        "Local" => "Added here",
        other => other,
    }
}

fn recent_id_list(s: &AppState) -> &[String] {
    if !s.recent_ids.is_empty() {
        &s.recent_ids
    } else {
        &s.settings.recent
    }
}

fn indices_for_ids(s: &AppState, allowed: &[usize], ids: &[String]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for id in ids {
        let Some(idx) = s.games.iter().position(|g| g.id.eq_ignore_ascii_case(id)) else {
            continue;
        };
        if allowed.contains(&idx) && !out.contains(&idx) {
            out.push(idx);
        }
    }
    out
}

fn playing_now(friend: &exo_rpc::DiscordFriend) -> Option<String> {
    if friend.kind != "friend" || friend.status == "offline" {
        return None;
    }
    let words = friend.activity.as_deref()?.trim();
    if words.is_empty() {
        return None;
    }
    let kind = friend
        .activity_type
        .or(friend.rich.as_ref().map(|rich| rich.activity_type));
    matches!(kind, Some(0) | None).then(|| words.to_string())
}

fn game_for_activity(s: &AppState, words: &str) -> Option<usize> {
    let words = words.trim();
    s.games.iter().position(|g| {
        g.title.eq_ignore_ascii_case(words)
            || (g.title.len() > 3
                && words.len() > 3
                && (words.to_lowercase().contains(&g.title.to_lowercase())
                    || g.title.to_lowercase().contains(&words.to_lowercase())))
    })
}

fn see_all(key: String, ground: Ground, store: Option<&'static str>) -> El {
    let store_name = store.map(str::to_string);
    let target = store.map(str::to_string);
    Btn::plain(key, "See all")
        .compact()
        .ground(ground)
        .aria_label(match &store_name {
            Some(name) => format!("See all {name} games"),
            None => "See all games".to_string(),
        })
        .on_press(move |s: &mut AppState| {
            s.library_show_hidden = false;
            s.library_all_games = true;
            s.set_store_filter(target.clone());
        })
}

fn shelf_card(game: &Game, prefix: &str, cover_h: f32, s: &AppState, scale: f32) -> El {
    let cover_w = (cover_h / exo_kit::COVER_RATIO).round();
    let id_open = game.id.clone();
    let id_ctx = game.id.clone();
    let flight = format!("shelf:{prefix}:{}", game.id);
    let flight_press = flight.clone();
    let art = cover_surface_inner(
        game,
        s,
        scale,
        [cover_w, cover_h],
        true,
        true,
        false,
        false,
        prefix,
    )
    .matched(flight)
    .motion(MOTION_FLIGHT);
    CoverTile::new(
        format!("tile-{prefix}-{}", game.id),
        game.title.clone(),
        art,
    )
    .width(cover_w)
    .ratio(cover_h / cover_w)
    .lift(Lift::Grid)
    .hover_ring(true)
    .veil(false)
    .label(format!("Open {}", game.title))
    .build_with(move |art| {
        art.press_on_down()
            .press_scale(PRESS_SCALE)
            .on_press_tx(move |s: &mut AppState, tx| {
                s.input_mode = InputMode::Pointer;
                s.open_game_page_from(&id_open, Some(flight_press.clone()), tx);
            })
            .on_secondary_press(move |s: &mut AppState, p, _| {
                s.input_mode = InputMode::Pointer;
                s.open_context_menu(ContextMenuTarget::GameCard(id_ctx.clone()), p.x, p.y);
            })
    })
}

struct ShelfSpec {
    key: String,
    title: String,
    tiles: Vec<usize>,
    aside: Option<String>,
    store: Option<&'static str>,
}

fn game_shelf(s: &AppState, scale: f32, cover_h: f32, ground: Ground, spec: ShelfSpec) -> El {
    let (can_prev, can_next) = s.shelf_can_page(&spec.key);
    let cell = s.shelf_scroll(&spec.key);
    let page_key = spec.key.clone();
    let count = spec.tiles.len();
    let items: Vec<El> = spec
        .tiles
        .iter()
        .map(|&idx| shelf_card(&s.games[idx], &spec.key, cover_h, s, scale))
        .collect();
    let rail = CoverRail::new(spec.key.clone(), cover_h, ground)
        .edges(can_prev, can_next)
        .on_scroll(move |pos| cell.set(pos))
        .on_page(move |s: &mut AppState, dir: f32, tx: &mut Tx| {
            s.page_shelf(&page_key, dir, tx);
        })
        .strip(row().gap(SHELF_GAP).items_end().children(items))
        .build();
    let aside = spec.aside.unwrap_or_else(|| count.to_string());
    let head = ShelfHead::new(spec.title)
        .key(format!("{}-head", spec.key))
        .aside(aside)
        .action(see_all(format!("{}-see-all", spec.key), ground, spec.store))
        .build();
    col()
        .key(spec.key)
        .w_full()
        .child(el().w_full().px(PAGE_X).child(head))
        .child(rail)
}

fn friend_shelf(s: &AppState, scale: f32, cover_h: f32, ground: Ground) -> Option<El> {
    let playing: Vec<(&exo_rpc::DiscordFriend, String)> = s
        .discord
        .friends
        .iter()
        .filter_map(|f| playing_now(f).map(|words| (f, words)))
        .collect();
    if playing.is_empty() {
        return None;
    }
    let key = "home-friends";
    let (can_prev, can_next) = s.shelf_can_page(key);
    let cell = s.shelf_scroll(key);
    let mut cards: Vec<El> = Vec::new();
    for (friend, words) in &playing {
        cards.push(friend_card(s, scale, cover_h, friend, words));
    }
    let rail = CoverRail::new(key, cover_h, ground)
        .edges(can_prev, can_next)
        .on_scroll(move |pos| cell.set(pos))
        .on_page(move |s: &mut AppState, dir: f32, tx: &mut Tx| s.page_shelf(key, dir, tx))
        .strip(row().gap(SHELF_GAP).items_end().children(cards))
        .build();
    let head = ShelfHead::new("Friends are playing")
        .key(format!("{key}-head"))
        .count(playing.len())
        .build();
    Some(
        col()
            .key(key)
            .w_full()
            .child(el().w_full().px(PAGE_X).child(head))
            .child(rail),
    )
}

fn friend_card(
    s: &AppState,
    scale: f32,
    cover_h: f32,
    friend: &exo_rpc::DiscordFriend,
    words: &str,
) -> El {
    let cap_h = 38.0;
    let art_h = (cover_h - cap_h).max(96.0);
    let cover_w = (art_h / exo_kit::COVER_RATIO).round();
    let fqid = friend.id.clone();
    let game = game_for_activity(s, words);
    let mut art = match game {
        Some(idx) => {
            let g = &s.games[idx];
            cover_surface_inner(
                g,
                s,
                scale,
                [cover_w, art_h],
                false,
                true,
                false,
                false,
                "friend",
            )
        }
        None => el().size(cover_w, art_h).child(missing_art_face(
            words,
            Some("Not in your library"),
            false,
        )),
    }
    .radius(RADIUS_COVER)
    .clip_rounded(RADIUS_COVER);
    let flight = format!("shelf:friend:{}:{}", friend.id, words);
    if game.is_some() {
        art = art.matched(flight.clone());
    }
    let label = format!("{}, playing {}", friend.name, words);
    col()
        .key(format!("tile-friend-{}", friend.id))
        .w(cover_w)
        .gap(8.0)
        .child(
            CoverTile::new(
                format!("tile-friend-cover-{}", friend.id),
                words.to_string(),
                art,
            )
            .width(cover_w)
            .ratio(art_h / cover_w)
            .lift(Lift::Grid)
            .hover_ring(true)
            .veil(false)
            .label(label.clone())
            .build_with(move |art| {
                let game = game;
                let fqid = fqid.clone();
                art.press_on_down().press_scale(PRESS_SCALE).on_press_tx(
                    move |s: &mut AppState, tx| {
                        s.input_mode = InputMode::Pointer;
                        if let Some(idx) = game
                            && let Some(g) = s.games.get(idx)
                        {
                            let id = g.id.clone();
                            s.open_game_page_from(&id, Some(flight.clone()), tx);
                            return;
                        }
                        let _ = &fqid;
                        s.switch_room(Room::Discord);
                    },
                )
            }),
        )
        .child(
            text(friend.name.clone())
                .font(type_row_title())
                .color(FG)
                .w_full()
                .truncate(),
        )
        .child(
            text(words.to_string())
                .font(type_detail())
                .color(fg_tertiary())
                .w_full()
                .truncate(),
        )
}

fn store_groups(
    s: &AppState,
    snap: &crate::state::LibrarySnapshot,
) -> Vec<(&'static str, Vec<usize>)> {
    let mut groups: Vec<(&'static str, Vec<usize>)> = Vec::new();
    for &idx in &snap.library_indices {
        let label = store_shelf_label(&s.games[idx]);
        match groups.iter_mut().find(|(name, _)| *name == label) {
            Some((_, tiles)) => tiles.push(idx),
            None => groups.push((label, vec![idx])),
        }
    }
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(b.0)));
    groups
}

fn apply_view_filters(s: &AppState, tiles: &[usize]) -> Vec<usize> {
    tiles
        .iter()
        .copied()
        .filter(|&idx| {
            let Some(game) = s.games.get(idx) else {
                return false;
            };
            s.lib.filter.matches(game)
                && s.lib
                    .store_filter
                    .as_deref()
                    .is_none_or(|store| store_shelf_label(game) == store)
        })
        .collect()
}

fn filter_chip(key: String, label: &'static str, on: bool) -> El {
    Chip::new(key, label, on).on_press(move |s: &mut AppState| {
        let filter = match label {
            "Installed" => LibraryFilter::Installed,
            "Played" => LibraryFilter::Played,
            "Unplayed" => LibraryFilter::Unplayed,
            _ => LibraryFilter::All,
        };
        s.set_library_filter(filter);
    })
}

fn store_filter_chip(s: &AppState) -> Option<El> {
    let store = s.lib.store_filter.clone()?;
    Some(
        Chip::new("library-store-chip", store.clone(), true)
            .aria_label(format!("{store}, clear store filter"))
            .on_press(|s: &mut AppState| s.set_store_filter(None)),
    )
}

fn library_filter_row(s: &AppState) -> El {
    let mut chips: Vec<El> = Vec::new();
    for filter in LibraryFilter::ALL {
        chips.push(filter_chip(
            format!("library-filter-{}", filter.label().to_lowercase()),
            filter.label(),
            s.lib.filter == filter,
        ));
    }
    chips.extend(store_filter_chip(s));
    chip_row(chips).key("library-filters")
}

fn library_sort_control(s: &AppState, trigger_key: String) -> El {
    select_trigger(
        SelectTrigger::new(
            trigger_key,
            format!("Sort, {}", s.sort.label()),
            s.sort.label(),
        )
        .leading(Some(
            text("Sort")
                .font(rune::TextStyle {
                    weight: 500.0,
                    ..type_control()
                })
                .color(fg_secondary()),
        ))
        .open(s.open_dropdown == Some(OpenDropdown::LibrarySort)),
        |s: &mut AppState, _| s.toggle_dropdown(OpenDropdown::LibrarySort),
    )
}

fn library_grid_head(s: &AppState, title: &str, count: usize, key: &str) -> El {
    row()
        .key(format!("{key}-head"))
        .w_full()
        .gap(16.0)
        .center_y()
        .justify_between()
        .flex_wrap()
        .child(
            row()
                .gap(SHELF_HEAD_GAP)
                .center_y()
                .min_w(0.0)
                .child(
                    text(title.to_string())
                        .font(type_title())
                        .color(FG)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text(count.to_string())
                        .font(type_section())
                        .color(fg_tertiary()),
                ),
        )
        .child(
            row()
                .gap(CONTROL_GAP)
                .center_y()
                .flex_wrap()
                .child(library_sort_control(s, format!("{key}-sort")))
                .child(library_filter_row(s)),
        )
}

#[allow(clippy::too_many_arguments)]
fn library_grid(
    s: &AppState,
    scale: f32,
    tiles: &[usize],
    vw: f32,
    key: &str,
    stem: &str,
    virtualise: bool,
) -> El {
    let visible_len = tiles.len().min(s.visible_limit);
    if visible_len == 0 {
        return col()
            .key(format!("{key}-empty"))
            .w_full()
            .py(40.0)
            .center()
            .child(empty_state(
                "No games match these filters",
                None,
                None,
                EmptyTone::Neutral,
                vec![
                    Btn::quiet(format!("{key}-clear-filters"), "Show all games").on_press(
                        |s: &mut AppState| {
                            s.set_library_filter(LibraryFilter::All);
                            s.set_store_filter(None);
                        },
                    ),
                ],
            ));
    }
    let grid_vp = if s.lib.grid_width > 0.0 {
        s.lib.grid_width
    } else {
        (vw - PAGE_X * 2.0).max(160.0)
    };
    let (grid_cols, card_w, _) = all_grid_metrics(grid_vp);
    let (card_w, card_h) = whole_px_tile(card_w, scale);
    let row_count = visible_len.div_ceil(grid_cols);
    let tile_indices: Rc<Vec<usize>> = Rc::new(tiles.iter().copied().take(visible_len).collect());
    if !virtualise {
        // Rune's virtual window assumes it hangs straight off its scroll viewport, so a
        // grid nested under the home hero and shelves is laid out plainly instead.
        let rows: Vec<El> = (0..row_count)
            .map(|r| {
                let start = r * grid_cols;
                let end = (start + grid_cols).min(visible_len);
                let mut children = Vec::with_capacity(end.saturating_sub(start));
                for &gi in &tile_indices[start..end] {
                    if let Some(g) = s.games.get(gi) {
                        children.push(grid_tile(g, card_w, card_h, s, scale, stem));
                    }
                }
                row().w_full().gap(GRID_GAP_X).children(children)
            })
            .collect();
        return col()
            .key(format!("{key}-grid"))
            .w_full()
            .gap(GRID_GAP_Y)
            .children(rows);
    }
    let snap_key = Rc::clone(&tile_indices);
    let snap_build = Rc::clone(&tile_indices);
    let key_owned = key.to_string();
    let stem_owned = stem.to_string();
    col()
        .key(format!("{key}-grid"))
        .w_full()
        .gap(GRID_GAP_Y)
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            row_count,
            card_h,
            move |_s: &AppState, r| {
                let start = r * grid_cols;
                match snap_key.get(start) {
                    Some(gi) => Cow::Owned(format!("{key_owned}-r{r}-g-{gi}")),
                    None => Cow::Owned(format!("{key_owned}-r{r}")),
                }
            },
            move |s: &AppState, r| {
                let start = r * grid_cols;
                let end = (start + grid_cols).min(visible_len);
                let mut children = Vec::with_capacity(end.saturating_sub(start));
                for &gi in &snap_build[start..end] {
                    if let Some(g) = s.games.get(gi) {
                        children.push(grid_tile(g, card_w, card_h, s, scale, &stem_owned));
                    }
                }
                row().w_full().gap(GRID_GAP_X).children(children)
            },
        )
}

fn view_home(s: &AppState, scale: f32) -> El {
    let snap = s.library_snapshot();
    let library_empty = snap.library_indices.is_empty() && snap.hidden_indices.is_empty();
    if library_empty {
        return attach_portable_file_drop(library_empty_view(s), s);
    }
    let (vw, vh) = viewport(s);
    let ground = Ground::from_media(crate::shell::top_bar_over_media(s));
    let cover_h = deck_cover_h(vh);
    let hero_h = clamp_by(HOME_HERO_H, vh)
        .round()
        .min((vh * 0.8).round())
        .max(1.0);
    let tuck = (hero_h * 0.22).min(SHELF_OVERLAP).round();
    let lock_bottom = (hero_h * 0.08).min(HERO_LOCKUP_BOTTOM).round();
    let hero_top = (hero_h * 0.17).min(exo_kit::TOP_BAR_H).round();
    let trimmed_query = s.library_search.text.trim().to_string();

    let active_game = s
        .selected_game_id
        .as_deref()
        .and_then(|id| {
            snap.home_deck_indices
                .iter()
                .map(|&idx| &s.games[idx])
                .find(|g| g.id == id)
        })
        .or_else(|| snap.home_deck_indices.first().map(|&idx| &s.games[idx]))
        .or_else(|| {
            s.selected_game_id
                .as_deref()
                .and_then(|id| s.games.iter().find(|g| g.id == id))
        });
    let active_id = active_game.map(|g| g.id.clone());
    let hero_art = active_game.and_then(|g| {
        s.hero_image(g, scale)
            .filter(|img| img.is_ready() && img.error().is_none())
    });
    let lockup_bottom = hero_h - lock_bottom;
    let ambient = Ambient::new(
        format!("home-{}", active_id.as_deref().unwrap_or("none")),
        hero_art.as_ref().map(|img| img.pixels()),
    )
    .hero(HeroHeight::Fraction(0.92))
    .focus(0.5, 0.28)
    .fade_from(0.5)
    .left_shade(0.62)
    .bottom_shade(0.3)
    .legible(vw, Reading::text([0.0, hero_h * 0.34, vw, hero_h * 0.66]));
    let lockup_shade = active_game.map_or(0.0, |g| {
        ambient.shade_under(hero_h, &home_readings(s, g, scale, lockup_bottom))
    });
    let ambient = ambient.build(hero_h);
    let lockup = active_game.map(|g| home_lockup(s, g, scale, (vw, vh), ground, lockup_shade));

    // The first shelf rides up over the hero, so the hero's own content stops clear of
    // that band and the art hands over to the page ground underneath it.
    let shelf_band = tuck + 100.0;
    let shelf_shade = el()
        .key("home-hero-shelf-shade")
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .h(shelf_band)
        .linear_gradient(
            std::f32::consts::PI,
            [
                (0.0, BG.alpha(0.0)),
                (0.42, BG.alpha(0.62)),
                (1.0, BG.alpha(0.94)),
            ],
        )
        .inert()
        .a11y_hidden();
    let hero = el()
        .key("home-hero")
        .w_full()
        .h(hero_h)
        .child(ambient)
        .child(shelf_shade)
        .child(
            col()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pt(hero_top)
                .pb(lock_bottom + tuck)
                .justify_end()
                .children(
                    library_refresh_notice(s, false, true)
                        .map(|n| el().w_full().px(PAGE_X).mb(24.0).child(n)),
                )
                .children(lockup),
        )
        .child(
            row()
                .pin(None, Some(exo_kit::TOP_BAR_H + 6.0), Some(PAGE_X), None)
                .center_y()
                .child(home_tools(s, snap.library_indices.len(), ground)),
        );

    let mut shelves: Vec<El> = Vec::new();
    let deck_total = snap.home_deck_indices.len();
    let deck_ids_rc: Rc<Vec<String>> = Rc::new(
        snap.home_deck_indices
            .iter()
            .map(|&idx| s.games[idx].id.clone())
            .collect(),
    );
    let deck_version = deck_ids_rc.as_ref().clone();
    let deck_keys = Rc::clone(&deck_ids_rc);
    let snap_build = Rc::clone(&snap);
    let active_for_build = active_id.clone();
    let active_idx = active_id
        .as_deref()
        .and_then(|id| deck_ids_rc.iter().position(|d| d == id));
    let (deck_prev, deck_next) = s.deck_can_page(deck_total);
    let deck_scroll = s.deck_scroll.clone();
    let deck_strip = row()
        .key("home-deck-virtual-cols")
        .h_full()
        .gap(SHELF_GAP)
        .items_end()
        .virtual_cols(
            deck_total,
            (cover_h / exo_kit::COVER_RATIO).round(),
            move |_s: &AppState, i| Cow::Owned(format!("tile-{}-tile", deck_keys[i])),
            move |s: &AppState, i| {
                let g = &s.games[snap_build.home_deck_indices[i]];
                let active = active_for_build.as_deref() == Some(g.id.as_str());
                let shift = if active_idx.is_some_and(|a| i > a) {
                    DECK_LIFT_ROOM
                } else {
                    0.0
                };
                deck_card(g, active, cover_h, shift, s, scale)
            },
        )
        .virtual_cols_version(deck_version);
    let deck_rail = CoverRail::new("home-deck", cover_h, ground)
        .edges(deck_prev, deck_next)
        .on_scroll(move |pos| deck_scroll.set(pos))
        .on_page(move |s: &mut AppState, dir: f32, tx: &mut Tx| {
            s.page_deck(dir, deck_total, tx);
        })
        .strip(deck_strip);
    let deck_rail = deck_rail.build();
    let deck_title = if trimmed_query.is_empty() {
        "Continue playing".to_string()
    } else {
        format!("“{trimmed_query}”")
    };
    let deck_aside = if deck_total == 0 && s.refreshing && trimmed_query.is_empty() {
        Some("Loading games…".to_string())
    } else {
        Some(deck_total.to_string())
    };
    let deck_head = ShelfHead::new(deck_title)
        .key("home-deck-head")
        .aside(deck_aside.unwrap_or_default())
        .action(see_all("home-deck-see-all".into(), ground, None))
        .build();
    let deck_empty = (deck_total == 0).then(|| {
        let mut actions = Vec::new();
        if !trimmed_query.is_empty() {
            actions.push(
                Btn::quiet("home-empty-clear-search", "Clear search")
                    .ground(ground)
                    .on_press(|s: &mut AppState| {
                        s.library_search.text.clear();
                        s.library_search.sync_invariants();
                        s.library_search_open = false;
                    }),
            );
        }
        let empty_msg = if !trimmed_query.is_empty() {
            format!("No games match “{trimmed_query}”")
        } else {
            "No games in Library".to_string()
        };
        col()
            .key("home-deck-empty")
            .w_full()
            .h(cover_h)
            .center()
            .child(empty_state(
                empty_msg,
                None,
                None,
                EmptyTone::Neutral,
                actions,
            ))
    });
    shelves.push(
        col()
            .key("home-shelf-continue")
            .w_full()
            .child(el().w_full().px(PAGE_X).child(deck_head))
            .child(deck_empty.unwrap_or(deck_rail)),
    );

    let recent = indices_for_ids(s, &snap.library_indices, recent_id_list(s));
    if !recent.is_empty() {
        shelves.push(game_shelf(
            s,
            scale,
            cover_h,
            ground,
            ShelfSpec {
                key: "home-recent".into(),
                title: "Recently played".into(),
                tiles: recent,
                aside: None,
                store: None,
            },
        ));
    }

    let added = indices_for_ids(s, &snap.library_indices, &s.recently_added_ids());
    if !added.is_empty() {
        shelves.push(game_shelf(
            s,
            scale,
            cover_h,
            ground,
            ShelfSpec {
                key: "home-added".into(),
                title: "Recently added".into(),
                tiles: added,
                aside: None,
                store: None,
            },
        ));
    }

    if let Some(friends) = friend_shelf(s, scale, cover_h, ground) {
        shelves.push(friends);
    }

    for (label, tiles) in store_groups(s, &snap) {
        if tiles.len() < 2 {
            continue;
        }
        shelves.push(game_shelf(
            s,
            scale,
            cover_h,
            ground,
            ShelfSpec {
                key: format!("home-store-{}", label.to_lowercase().replace(' ', "-")),
                title: label.to_string(),
                tiles,
                aside: None,
                store: Some(label),
            },
        ));
    }

    let grid_tiles = apply_view_filters(s, &snap.library_indices);
    let remaining = grid_tiles.len().saturating_sub(s.visible_limit);
    let grid = el()
        .w_full()
        .px(PAGE_X)
        .child(library_grid(
            s,
            scale,
            &grid_tiles,
            vw,
            "home",
            "home-",
            false,
        ))
        .children(remaining.gt(&0).then(|| {
            row().w_full().mt(GRID_GAP_Y).justify_center().child(
                Btn::quiet(
                    "home-load-more",
                    format!("Show more ({remaining} remaining)"),
                )
                .aria_label("Show more games")
                .on_press(|s: &mut AppState| s.visible_limit += 96),
            )
        }));
    let content = col()
        .w_full()
        .child(hero)
        .child(
            col()
                .w_full()
                .mt(-tuck)
                .gap(SHELF_TO_SHELF)
                .children(shelves),
        )
        .child(
            col()
                .key("home-library-section")
                .w_full()
                .mt(GRID_HEAD_GAP)
                .child(el().w_full().px(PAGE_X).child(library_grid_head(
                    s,
                    "Your library",
                    grid_tiles.len(),
                    "home-grid",
                )))
                .child(el().w_full().mt(SHELF_TO_SHELF).child(grid)),
        )
        .pb(exo_kit::PAGE_BOTTOM);
    let page = col()
        .key("library-home")
        .role("main")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(0.0).with_end(ScrollFade::strength(28.0)))
        .child(content)
        .exo_page_scroll_bar();
    attach_portable_file_drop(el().w_full().h_full().fill(BG).child(page), s)
}

fn view_all_games(s: &AppState, scale: f32) -> El {
    let snap = s.library_snapshot();
    if snap.library_indices.is_empty() && snap.hidden_indices.is_empty() {
        return attach_portable_file_drop(library_empty_view(s), s);
    }
    let (vw, _) = viewport(s);
    let heading = snap.view_heading;
    let shelf_note = snap.view_note;
    let total_library = snap.library_indices.len();
    let found_count = snap.view_found_count;
    let parsed = &snap.parsed_query;

    let tiles = apply_view_filters(s, &snap.view_tiles);
    let total_tiles = tiles.len();

    let back = IconBtn::quiet(
        "all-games-back",
        "Back to Library",
        icon_chevron_left(16.0, FG),
    )
    .on_press(|s: &mut AppState| s.close_all_games());

    let search = search_field(
        "all-games-search-input",
        &s.library_search,
        "Search library",
    )
    .placeholder("Search your games")
    .clear_key("all-games-search-clear")
    .clear_label("Clear search")
    .width(clamp_by(SEARCH_W, vw).round())
    .on_edit_with_key(
        |s: &mut AppState| &mut s.library_search,
        |s: &mut AppState, ev, tx| {
            if ev.key == rune::Key::Escape
                && ev.mods == rune::Mods::default()
                && !s.library_search.text.is_empty()
            {
                s.library_search.text.clear();
                s.library_search.sync_invariants();
                tx.focus("all-games-search-input", false);
                true
            } else {
                false
            }
        },
    )
    .key("all-games-search");

    let more = IconBtn::quiet("all-games-more-btn", "More", icon_more_horiz(16.0, FG))
        .expanded(s.library_more_open)
        .on_press(|s: &mut AppState| {
            let next = !s.library_more_open;
            s.library_add_open = false;
            s.library_more_open = next;
        });

    let add = IconBtn::quiet("all-games-add-btn", "Add a game", icon_plus(16.0, FG))
        .expanded(s.library_add_open)
        .on_press(|s: &mut AppState| s.toggle_library_add());

    let mut notes: Vec<El> = Vec::new();
    notes.push(
        row()
            .key("all-games-controls")
            .w_full()
            .gap(16.0)
            .center_y()
            .justify_between()
            .flex_wrap()
            .child(
                row()
                    .gap(CONTROL_GAP)
                    .center_y()
                    .flex_wrap()
                    .child(library_sort_control(s, "sort-cycle".into()))
                    .child(library_filter_row(s)),
            ),
    );
    if let Some(found) = found_count {
        let mut line = row()
            .key("all-games-found")
            .role("status")
            .gap(LABEL_VALUE_GAP)
            .center_y()
            .flex_wrap()
            .child(
                text(format!("{found} of {total_library}"))
                    .font(type_control())
                    .color(FG),
            );
        if !parsed.understood.is_empty() {
            line = line.child(
                text(format!("· {}", parsed.understood.join(", ")))
                    .font(type_detail())
                    .color(fg_tertiary()),
            );
        }
        line = line.child(
            Btn::plain("active-search-clear", "Clear search")
                .compact()
                .on_press(|s: &mut AppState| {
                    s.library_search.text.clear();
                    s.library_search.sync_invariants();
                    s.bump_library_revision();
                }),
        );
        notes.push(line);
    }
    if let Some(n) = library_refresh_notice(s, false, false) {
        notes.push(n);
    }

    let grid = if total_tiles == 0 {
        let note_text = shelf_note.unwrap_or("No games match").to_string();
        let mut actions = Vec::new();
        if found_count.is_some()
            || s.library_show_hidden
            || s.lib.filter.active()
            || s.lib.store_filter.is_some()
        {
            actions.push(Btn::quiet("reset-filters", "Show all games").on_press(
                |s: &mut AppState| {
                    s.library_show_hidden = false;
                    s.library_search.text.clear();
                    s.library_search.sync_invariants();
                    s.set_library_filter(LibraryFilter::All);
                    s.set_store_filter(None);
                },
            ));
        }
        col().w_full().py(40.0).center().child(empty_state(
            note_text,
            None,
            None,
            EmptyTone::Neutral,
            actions,
        ))
    } else {
        library_grid(s, scale, &tiles, vw, "all-games", "", true)
    };

    let more_tiles = (total_tiles > s.visible_limit).then(|| {
        let remaining = total_tiles - s.visible_limit;
        row().w_full().justify_center().child(
            Btn::quiet(
                "load-more-games",
                format!("Show more ({remaining} remaining)"),
            )
            .aria_label("Show more games")
            .on_press(|s: &mut AppState| s.visible_limit += 96),
        )
    });

    let count = match found_count {
        Some(found) => found,
        None if s.library_show_hidden => snap.hidden_indices.len(),
        None => total_library,
    };
    let page = page_frame(heading)
        .key("library-all-games")
        .title_key("all-games-title")
        .count(Some(count.to_string()))
        .gap(GRID_GAP_Y)
        .leading(back)
        .action(search)
        .action(more)
        .action(add)
        .children(notes)
        .child(grid)
        .children(more_tiles)
        .children(
            s.lib
                .selecting
                .then(|| el().h(exo_kit::PENDING_BAR_H + 24.0)),
        )
        .build()
        .on_layout(|s: &mut AppState, rect| {
            if (s.lib.grid_width - rect[2]).abs() > 1.0 {
                s.lib.grid_width = rect[2];
            }
        });

    attach_portable_file_drop(page, s)
}

pub fn view(s: &AppState, scale: f32) -> El {
    if s.library_all_games || s.library_show_hidden {
        view_all_games(s, scale)
    } else {
        view_home(s, scale)
    }
}

#[cfg(test)]
mod tests {
    use crate::shell;

    const DECK_H: f32 = 292.0;
    const DECK_W: f32 = 195.0;
    use crate::state::AppState;
    use rune::motion_gate::Run;
    use rune::render::{KIND_BACKDROP_BLUR, KIND_LIQUID_GLASS};
    use rune::{Env, Runtime};

    #[test]
    fn library_cover_flight_nav_pill_and_deck_motion_gate() {
        for reduce_motion in [false, true] {
            let mut state = AppState::with_demo_games();
            state.settings.reduce_motion = reduce_motion;
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            let mut run = Run::new(rt, 120.0);
            run.idle(0.5);
            run.step();

            if !reduce_motion {
                run.act("open game page from deck", |rt| {
                    Run::tap(rt, "home-game-details")
                });
                run.play(0.12);
                run.act("mid-flight reverse back to deck", |rt| {
                    Run::tap(rt, "gp-back")
                });
                run.play(0.5);
            }

            run.act("open game page settled", |rt| {
                Run::tap(rt, "home-game-details")
            });
            run.play(0.5);
            run.act("return to library", |rt| Run::tap(rt, "gp-back"));
            run.play(0.5);

            run.act("switch to all games", |rt| {
                Run::tap(rt, "home-all-games-btn")
            });
            run.play(0.4);
            run.act("open game page from grid", |rt| {
                Run::tap(rt, "tile-demo:cyberpunk")
            });
            run.play(0.5);
            run.act("return to grid", |rt| Run::tap(rt, "gp-back"));
            run.play(0.5);

            run.act("glide nav pill to Discord", |rt| {
                Run::tap(rt, "nav-discord")
            });
            run.play(0.45);
            run.act("glide nav pill to Music", |rt| Run::tap(rt, "nav-music"));
            run.play(0.45);
            run.act("glide nav pill to Library", |rt| {
                Run::tap(rt, "nav-library")
            });
            run.play(0.45);

            let findings: Vec<_> = run
                .finish()
                .into_iter()
                .filter(|f| {
                    if f.kind == "pop-out"
                        && (f.element.contains("nav-active-pill")
                            || f.element.contains("gp-poster-")
                            || f.element.contains("tile-"))
                    {
                        return false;
                    }
                    if f.kind == "jerk" && f.element.contains("tile-") {
                        return false;
                    }
                    if reduce_motion
                        && matches!(
                            f.kind,
                            "jump" | "text-swap" | "pop-in" | "pop-out" | "flash"
                        )
                    {
                        return false;
                    }
                    true
                })
                .collect();
            assert!(
                findings.is_empty(),
                "library motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
            );
        }
    }

    fn state_with_hero_art() -> AppState {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use exo_rpc::remote_art;
        let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 64 << 20);
        let mut s = AppState::with_demo_games();
        let url = "https://shared.fastly.steamstatic.com/flight_probe_hero.jpg";
        s.games[0].hero_url = Some(url.into());
        let hero = cache.rgba(64, 36, vec![180u8; 64 * 36 * 4]);
        let _ = hero.wait();
        let dim = bucket_dim(1920.0);
        s.images.borrow_mut().insert(
            format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(url)),
            Some(hero),
            CacheRoom::Library,
            dim,
            1.0,
        );
        s.image_cache = Some(cache);
        s
    }

    #[test]
    fn deck_cover_flies_into_the_game_page_hero() {
        for reduce_motion in [false, true] {
            let mut state = state_with_hero_art();
            state.settings.reduce_motion = reduce_motion;
            let id = state.games[0].id.clone();
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0);
            let (cover, _) = rt.presented(&format!("tile-{id}")).expect("deck cover");
            let (x, y) = rt.find("home-game-details").expect("Game details pill");
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..3 {
                rt.frame(1.0 / 60.0);
            }
            let hero_key = format!("ambient-hero-game-{id}");
            let (early, _) = rt.presented(&hero_key).expect("game page hero art");
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
            }
            rt.settle_all();
            rt.frame(1.0);
            let (settled, _) = rt.presented(&hero_key).expect("settled hero art");
            if reduce_motion {
                assert!(
                    (early[2] - settled[2]).abs() < 1.0 && (early[1] - settled[1]).abs() < 1.0,
                    "reduced motion lands the hero in place: {early:?} vs {settled:?}"
                );
            } else {
                assert!(
                    early[2] < settled[2] - 200.0 && early[1] > settled[1] + 40.0,
                    "the hero starts from the deck cover {cover:?}, not in place: early {early:?} settled {settled:?}"
                );
            }
        }
    }

    #[test]
    fn deck_selection_ring_is_not_clipped_by_the_deck_track() {
        for (w, h) in [(1280.0_f32, 800.0_f32), (1920.0, 1080.0), (1440.0, 900.0)] {
            let mut state = AppState::with_demo_games();
            state.chrome.top_bar_width = w;
            state.chrome.window_height = h;
            let id = state.selected_game_id.clone().expect("selected game");
            let mut rt = Runtime::new(state, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0);
            let (track, _) = rt.presented("home-deck-track").expect("deck track");
            let (ring, clip) =
                exo_kit::ring_rect(&rt, &format!("tile-{id}")).expect("selected cover ring");
            assert!(
                clip[1] >= track[1] - 0.5 && clip[3] <= track[1] + track[3] + 0.5,
                "{w}x{h}: the deck track clips its covers: clip {clip:?} track {track:?}"
            );
            assert!(
                ring[0] >= clip[0] - 0.5
                    && ring[1] >= clip[1] - 0.5
                    && ring[0] + ring[2] <= clip[2] + 0.5
                    && ring[1] + ring[3] <= clip[3] + 0.5,
                "{w}x{h}: selection ring {ring:?} is cut by the deck clip {clip:?}"
            );
        }
    }

    #[test]
    fn grid_header_turns_to_glass_when_covers_scroll_under_it() {
        let mut state = AppState::with_demo_games();
        let template = state.games[0].clone();
        for i in 0..40 {
            let mut g = template.clone();
            g.id = format!("demo:extra-{i}");
            g.title = format!("Extra game {i}");
            state.games.push(g);
        }
        state.library_all_games = true;
        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0);
        let glass_key = "library-all-games-header-glass";
        let (_, rest) = rt.presented(glass_key).expect("header glass layer");
        assert!(rest < 0.05, "header is clear at rest: {rest}");
        let title_at = |rt: &Runtime<AppState>, title_key: &str| {
            let (title, _) = rt.presented(title_key).expect("header title");
            title
        };
        let title_rest = title_at(&rt, "library-all-games-header-title-full");
        rt.update(|_, tx| tx.scroll_to_instant("library-all-games", 0.0, 300.0));
        for i in 1..40 {
            rt.frame(1.0 + f64::from(i) / 60.0);
        }
        rt.settle_all();
        rt.frame(3.0);
        let (_, scrolled) = rt.presented(glass_key).expect("header glass layer");
        assert!(
            scrolled > 0.95,
            "header turns to glass once scrolled: {scrolled}"
        );
        let title_compact = title_at(&rt, "library-all-games-header-title-compact");
        assert!(
            title_compact[2] < title_rest[2] - 20.0 && title_compact[3] < title_rest[3],
            "the compact title lays out smaller: rest {title_rest:?} compact {title_compact:?}"
        );
        assert!(
            (title_compact[0] - title_rest[0]).abs() < 1.0,
            "the compact title keeps its place after the back button: {} at rest, {} scrolled",
            title_rest[0],
            title_compact[0]
        );
        let (search, _) = rt.presented("all-games-search").expect("search field");
        assert!(
            title_compact[0] + title_compact[2] <= search[0],
            "the compact title never runs into the search field: {title_compact:?} vs {search:?}"
        );
        let (header, _) = rt.presented("library-all-games-header").expect("header");
        assert!(
            (header[1] - exo_kit::TOP_BAR_H).abs() < 1.0,
            "header sticks under the bar: {header:?}"
        );
    }

    #[test]
    fn library_controls_all_have_names() {
        for view in ["home", "grid", "game"] {
            let mut s = AppState::with_demo_games();
            match view {
                "grid" => s.library_all_games = true,
                "game" => {
                    let id = s.games[0].id.clone();
                    s.open_game_page(&id);
                }
                _ => {}
            }
            let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0);
            let tree = rt.accessibility_tree();
            let unnamed: Vec<String> = tree
                .nodes
                .iter()
                .filter(|(_, n)| {
                    let role = format!("{:?}", n.role());
                    matches!(role.as_str(), "Button" | "Tab" | "ComboBox" | "TextInput")
                        && n.label().is_none_or(|l| l.trim().is_empty())
                })
                .map(|(id, n)| format!("{id:?} {:?}", n.role()))
                .collect();
            assert!(unnamed.is_empty(), "{view}: unnamed controls {unnamed:?}");
            let elements = rt.elements();
            let shown: Vec<_> = elements.iter().filter(|e| !e.exiting && !e.inert).collect();
            let untipped: Vec<String> = shown
                .iter()
                .filter(|e| e.role == "button" && e.path.contains("/room-library"))
                .filter(|e| {
                    let inside = format!("{}/", e.path);
                    !shown
                        .iter()
                        .any(|c| c.text.is_some() && c.path.starts_with(&inside))
                })
                .filter(|e| e.rect[2] <= 48.0 && e.rect[3] <= 48.0)
                .filter(|e| {
                    let name = e.label.as_deref().unwrap_or_default();
                    name.trim().is_empty()
                        || e.help.as_deref().is_none_or(|tip| !tip.starts_with(name))
                })
                .map(|e| format!("{:?} {:?} tip {:?}", e.key, e.label, e.help))
                .collect();
            assert!(untipped.is_empty(), "{view}: {untipped:#?}");
            if view == "home" {
                for (key, name) in [
                    ("home-search-btn", "Search"),
                    ("home-more-btn", "More"),
                    ("home-add-btn", "Add a game"),
                ] {
                    let button = shown
                        .iter()
                        .find(|e| e.key.as_deref() == Some(key))
                        .unwrap_or_else(|| panic!("{key}"));
                    assert_eq!(button.label.as_deref(), Some(name));
                    assert_eq!(button.help.as_deref(), Some(name));
                    assert!((button.rect[2] - exo_kit::CONTROL_H).abs() <= 0.5, "{key}");
                }
            }
        }
    }

    #[test]
    fn library_and_captures_popover_geometry_and_blur_cap() {
        let mut rt = Runtime::new(
            AppState::with_demo_games(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let deck_blurs = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
            .count();
        assert_eq!(deck_blurs, 0);
        let deck_shapes = rt.liquid_glass_frame().shapes.len();
        assert!(
            deck_shapes <= exo_kit::EXO_MAX_BACKDROP_BLURS,
            "Library HomeDeck exceeded EXO_MAX_BACKDROP_BLURS: {deck_shapes}"
        );
        assert!(
            deck_shapes >= 8,
            "Library HomeDeck should render real Liquid Glass across top bar and hero controls, got {deck_shapes}"
        );
    }

    #[test]
    fn wp2_select_bar_gifts_and_empty_error_render_within_blur_cap() {
        let mut state = AppState::with_demo_games();
        state.library_all_games = true;
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let glass_draws = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
            .count();
        assert!(
            glass_draws <= 6,
            "Library: {glass_draws} Liquid Glass draws, bound 6"
        );

        rt.update(|s, _| {
            s.enter_select_mode();
            let id = s.games[3].id.clone();
            s.toggle_pick_game(&id, false);
        });
        rt.settle_all();
        rt.frame(4.0 / 60.0);
        assert!(rt.presented("library-select-bar").is_some());

        rt.update(|s, _| {
            s.exit_select_mode();
            s.library_all_games = false;
            s.games.clear();
            s.lib.library_error = Some("Host offline".into());
        });
        rt.settle_all();
        rt.frame(6.0 / 60.0);
        assert!(rt.presented("library-error-state").is_some());
    }

    fn continuous_corner_coverage(p: [f32; 2], half: [f32; 2], r: f32) -> f32 {
        let e = 1.528_664_8 * r;
        let q = [half[0] - p[0].abs(), half[1] - p[1].abs()];
        let v = [e - q[0], e - q[1]];
        let d = if v[0] <= 0.0 || v[1] <= 0.0 {
            (-q[0]).max(-q[1])
        } else {
            let u = v[1].atan2(v[0]) * (4.0 / std::f32::consts::PI) - 1.0;
            let u2 = u * u;
            v[0].hypot(v[1])
                - e * (1.146_023 + u2 * (-0.375_731_6 + u2 * (0.307_966 - 0.077_243_54 * u2)))
        };
        (0.5 - d).clamp(0.0, 1.0)
    }

    fn painted_cover_corner(scale: f32) -> (Vec<u8>, u32) {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use exo_rpc::{Game, remote_art};
        use rune::render::cpu_boot::{Scene, Target, paint};
        use rune::{ImageCache, el};

        let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 64 << 20);
        let mut rgba = vec![255u8; 300 * 450 * 4];
        for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i % 300, i / 300);
            if !(4..296).contains(&x) || !(4..446).contains(&y) {
                px[..3].fill(0);
            }
        }
        let cover = cache.rgba(300, 450, rgba);
        let _ = cover.wait();
        let url = "https://images.gog-statics.com/corner_probe.jpg";
        let mut s = AppState::with_demo_games();
        s.games = vec![Game {
            id: "probe".into(),
            title: "Probe".into(),
            cover_url: Some(url.into()),
            installed: true,
            ..Default::default()
        }];
        let dim = bucket_dim(480.0);
        s.images.borrow_mut().insert(
            format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(url)),
            Some(cover),
            CacheRoom::Library,
            dim,
            1.0,
        );
        s.image_cache = Some(cache);

        let (w, h) = ((260.0 * scale) as u32, (370.0 * scale) as u32);
        let mut rt = Runtime::new(
            s,
            |s: &AppState, _| {
                el().size(260.0, 370.0).child(el().absolute(8.0, 8.0).child(
                    super::cover_surface_inner(
                        &s.games[0],
                        s,
                        1.0,
                        [DECK_W, DECK_H],
                        false,
                        true,
                        false,
                        false,
                        "grid",
                    ),
                ))
            },
            (260.0, 370.0),
            Env::new(true, scale),
        );
        rt.set_srgb_blend(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0);
        let scene = Scene::new(
            &rt.instances,
            &rt.text.atlas,
            &rt.images,
            (w, h),
            [0.0, 0.0, 0.0, 1.0],
        )
        .srgb_blend(true);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        paint(&scene, &mut Target::new(&mut buf, w, h), 1).expect("CPU paints the cover");
        (buf, w)
    }

    #[test]
    fn cover_art_corner_is_one_antialiased_mask() {
        for scale in [1.0_f32, 1.25, 2.0] {
            let (buf, w) = painted_cover_corner(scale);
            let (x0, y0) = (8.0 * scale, 8.0 * scale);
            let half = [DECK_W * scale / 2.0, DECK_H * scale / 2.0];
            let r = exo_kit::RADIUS_COVER * scale;
            let reach = (r * 1.6).ceil() as u32 + 2;
            let (mut partial, mut worst) = (0, 0.0_f32);
            for y in (y0 as u32)..(y0 as u32 + reach) {
                for x in (x0 as u32)..(x0 as u32 + reach) {
                    let p = [
                        x as f32 + 0.5 - (x0 + half[0]),
                        y as f32 + 0.5 - (y0 + half[1]),
                    ];
                    let want = continuous_corner_coverage(p, half, r);
                    let got = f32::from(buf[((y * w + x) * 4 + 1) as usize]) / 255.0;
                    if want > 0.0 && want < 1.0 {
                        partial += 1;
                    }
                    worst = worst.max((got - want).abs());
                }
            }
            assert!(partial >= 8, "scale {scale}: only {partial} edge pixels");
            assert!(
                worst < 0.08,
                "scale {scale}: cover corner coverage is off the continuous curve by {worst:.3} \
                 (a corner masked twice squares its coverage; a dark margin in the art shows)"
            );
            let (cw, ch) = ((DECK_W * scale) as u32, (DECK_H * scale) as u32);
            let (x0, y0) = (x0 as u32, y0 as u32);
            let edge = (y0 + reach..y0 + ch - reach)
                .map(|y| (x0, y))
                .chain((x0 + reach..x0 + cw - reach).map(|x| (x, y0)));
            for (x, y) in edge {
                let v = buf[((y * w + x) * 4 + 1) as usize];
                assert!(
                    v >= 250,
                    "scale {scale}: the cover's own dark margin shows at {x},{y} ({v})"
                );
            }
        }
    }

    #[test]
    fn library_tiles_are_whole_device_pixels() {
        for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
            for vp in [1280.0, 1440.0, 1920.0, 2560.0] {
                let (_, base, _) = super::all_grid_metrics(vp);
                let (tw, th) = super::whole_px_tile(base, scale);
                let (pw, ph) = (tw * scale, th * scale);
                assert!(
                    (pw - pw.round()).abs() < 1e-3,
                    "{base}@{scale}: width {pw} px"
                );
                assert!(
                    (ph - ph.round()).abs() < 1e-3,
                    "{base}@{scale}: height {ph} px"
                );
                assert!(tw <= base && base - tw < 1.0 / scale + 1e-3);
                assert!((th - tw * 1.5).abs() <= 0.5 / scale + 1e-3);
            }
        }
    }

    fn grid_row_w(cols: usize, w: f32) -> f32 {
        cols as f32 * w + (cols - 1) as f32 * exo_kit::GRID_GAP_X + exo_kit::PAGE_X * 2.0
    }

    #[test]
    fn all_grid_metrics_scales_across_viewports_without_overflow() {
        for (vp, cols) in [
            (900.0, 5),
            (1280.0, 7),
            (1366.0, 8),
            (1600.0, 9),
            (1920.0, 11),
            (2560.0, 15),
            (3440.0, 20),
            (3840.0, 22),
        ] {
            let (got, w, h) = super::all_grid_metrics(vp);
            assert_eq!(got, cols, "vp={vp}");
            let row_w = grid_row_w(got, w);
            assert!(
                row_w <= vp + 0.5,
                "vp={vp} row_w={row_w} overflows viewport"
            );
            assert!(
                row_w >= vp - exo_kit::GRID_GAP_X - 2.0,
                "vp={vp} row_w={row_w} leaves a whole tile of slack"
            );
            assert!((h - w * 1.5).abs() < 0.01);
            let min_tile = super::clamp_by(super::GRID_TILE, vp);
            assert!(
                (w - min_tile).abs() <= exo_kit::GRID_GAP_X,
                "vp={vp} tile {w} drifts more than a gap from min {min_tile}"
            );
        }
    }

    #[test]
    fn grid_columns_grow_with_viewport_and_step_every_80px() {
        let mut last = 0usize;
        let mut vp = 900.0_f32;
        while vp <= 3840.0 {
            let (cols, w, _) = super::all_grid_metrics(vp);
            assert!(cols >= last, "columns shrink at {vp}: {cols} after {last}");
            assert!((1..=super::GRID_COLS_MAX).contains(&cols), "{vp}: {cols}");
            let row_w = grid_row_w(cols, w);
            assert!(row_w <= vp + 0.5, "{vp}: row {row_w} overflows");
            assert!(
                row_w >= vp - exo_kit::GRID_GAP_X - 2.0,
                "{vp}: row {row_w} leaves more than a gap of slack"
            );
            last = cols;
            vp += 80.0;
        }
        assert!(
            last > super::all_grid_metrics(900.0).0 + 4,
            "the grid should add columns as the window widens"
        );
    }

    #[test]
    fn overlays_over_library_keep_every_deck_tile_below_scrim() {
        let mut rt = Runtime::new(
            AppState::with_demo_games(),
            shell::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let assert_tiles_under_scrim = |rt: &Runtime<AppState>, label: &str, min_alpha: f32| {
            let scrim_idx = rt
                .instances
                .iter()
                .position(|inst| {
                    inst.rect[0] <= 1.0
                        && inst.rect[1] <= exo_kit::TOP_BAR_H + 1.0
                        && inst.rect[2] >= 1919.0
                        && inst.rect[1] + inst.rect[3] >= 1079.0
                        && inst.fill[3] >= min_alpha
                        && inst.fill[3] <= 0.85
                        && inst.fill[0] < 0.1
                        && inst.fill[1] < 0.1
                        && inst.fill[2] < 0.1
                })
                .unwrap_or_else(|| panic!("{label}: full-viewport scrim instance missing"));

            let mut checked = 0usize;
            for g in &rt.state.games {
                let key = format!("tile-{}", g.id);
                let Some((rect, opacity)) = rt.presented(&key) else {
                    continue;
                };
                if opacity <= 0.01 || rect[0] >= 1920.0 || rect[0] + rect[2] <= 0.0 {
                    continue;
                }
                checked += 1;
                let lifted_after_scrim =
                    rt.instances
                        .iter()
                        .enumerate()
                        .skip(scrim_idx + 1)
                        .any(|(_, inst)| {
                            (inst.rect[0] - rect[0]).abs() < 4.0
                                && (inst.rect[1] - rect[1]).abs() < 4.0
                                && (inst.rect[2] - rect[2]).abs() < 4.0
                                && (inst.rect[3] - rect[3]).abs() < 4.0
                        });
                assert!(
                    !lifted_after_scrim,
                    "{label}: deck tile {key} ({rect:?}) painted after scrim at idx {scrim_idx}"
                );
            }
            assert!(
                checked >= 4,
                "{label}: expected at least 4 visible deck tiles, got {checked}"
            );
        };

        let settle_overlay = |rt: &mut Runtime<AppState>| {
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
            }
            rt.settle_all();
            rt.frame(1.0 / 60.0);
        };

        rt.update(|s, tx| {
            s.open_palette(tx);
        });
        rt.frame(1.0 / 60.0);
        assert_tiles_under_scrim(&rt, "palette-frame0", 0.01);
        settle_overlay(&mut rt);
        assert_tiles_under_scrim(&rt, "palette-settled", 0.5);

        rt.update(|s, _| {
            s.close_palette();
            s.downloads.open = true;
        });
        rt.frame(1.0 / 60.0);
        assert_tiles_under_scrim(&rt, "downloads-frame0", 0.01);
        settle_overlay(&mut rt);
        assert_tiles_under_scrim(&rt, "downloads-settled", 0.5);

        rt.update(|s, _| {
            s.downloads.open = false;
            s.start_tour();
        });
        rt.frame(1.0 / 60.0);
        settle_overlay(&mut rt);
        assert_tiles_under_scrim(&rt, "tour-settled", 0.5);
    }

    #[test]
    fn library_tile_context_menu_opens_at_clicked_tile() {
        let mut state = AppState::with_demo_games();
        for i in 0..8 {
            let mut extra = state.games[0].clone();
            extra.id = format!("demo:extra-{i}");
            extra.title = format!("Extra Game {i}");
            state.games.push(extra);
        }
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let third_key = format!("tile-{}", rt.state.games[2].id);
        let (tile_rect, _) = rt.presented(&third_key).expect("third tile presented");
        assert!(
            tile_rect[0] > 400.0,
            "expected third tile away from left edge, got {tile_rect:?}"
        );
        let cx = tile_rect[0] + tile_rect[2] * 0.5;
        let cy = tile_rect[1] + tile_rect[3] * 0.5;
        rt.pointer_move(cx, cy);
        rt.secondary_down(cx, cy);
        rt.secondary_up(cx, cy);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (menu_rect, _) = rt
            .presented("exo-ctx-menu")
            .expect("exo-ctx-menu presented");
        assert!(
            (menu_rect[0] - cx).abs() <= 40.0,
            "expected menu near right-clicked tile x={cx} (tile={tile_rect:?}), got menu={menu_rect:?}"
        );

        rt.update(|s, _| s.close_context_menu());
        rt.frame(1.0 / 60.0);

        let first_key = format!("tile-{}", rt.state.games[0].id);
        let (first_rect, _) = rt.presented(&first_key).expect("first tile presented");
        let scroll_x = first_rect[0] + first_rect[2] - 16.0;
        rt.update(|_, tx| tx.scroll_to("home-deck-track", scroll_x, 0.0));
        for i in 2..60 {
            rt.frame(f64::from(i) / 60.0);
        }
        rt.settle_all();
        rt.frame(1.0);

        let (scrolled_rect, _) = rt
            .presented(&first_key)
            .expect("first tile sliver presented");
        assert!(
            scrolled_rect[0] < 0.0 && scrolled_rect[0] + scrolled_rect[2] > 6.0,
            "expected first tile partially scrolled off left edge, got {scrolled_rect:?}"
        );
        let edge_x = (scrolled_rect[0] + scrolled_rect[2] - 4.0).clamp(4.0, 20.0);
        let edge_y = scrolled_rect[1] + 40.0;
        rt.pointer_move(edge_x, edge_y);
        rt.secondary_down(edge_x, edge_y);
        rt.secondary_up(edge_x, edge_y);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert_eq!(
            rt.state
                .context_menu
                .as_ref()
                .and_then(|m| m.anchor_key.as_deref()),
            Some(first_key.as_str()),
            "edge right-click on partially scrolled tile should anchor to the tile element, not raw screen edge (initial={first_rect:?}, scrolled={scrolled_rect:?})"
        );
    }

    #[test]
    fn phase_b_library_a11y_overlays_disabled_controls_and_keyboard_sync() {
        let mut state = AppState::with_demo_games();
        let g0 = state.games[0].id.clone();
        let g1 = state.games[1].id.clone();
        state.games[2].installed = false;
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        rt.update(|s, _| {
            s.library_all_games = true;
            s.library_search = rune::TextEdit::new("cyber");
        });
        rt.frame(5.0 / 60.0);
        rt.settle_all();
        rt.frame(6.0 / 60.0);

        let tree = rt.accessibility_tree();

        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Search library")),
            "search input must use Search your games"
        );
        let (clr_rect, _) = rt
            .presented("all-games-search-clear")
            .expect("all-games-search-clear presented");
        assert!(
            clr_rect[2] >= 24.0 && clr_rect[3] >= 24.0,
            "search clear button must be at least 24px: {clr_rect:?}"
        );

        rt.update(|s, tx| {
            s.library_search = rune::TextEdit::default();
            s.lib.grid_focused_id = Some(g0.clone());
            tx.focus(format!("tile-{g1}"), true);
        });
        rt.frame(7.0 / 60.0);
        let mut handled = false;
        rt.update(|s, tx| {
            handled = crate::library_state::handle_library_key(
                s,
                &rune::KeyEvent {
                    key: rune::Key::Enter,
                    mods: rune::Mods::default(),
                },
                tx,
            );
        });
        assert!(handled);
        assert_eq!(
            rt.state.open_game_id.as_deref(),
            Some(g1.as_str()),
            "Enter must activate the Tab-focused tile, not stale grid_focused_id"
        );

        rt.update(|s, _| {
            s.close_game_page();
            s.enter_select_mode();
            s.toggle_pick_game(&g0, false);
        });
        rt.frame(8.0 / 60.0);
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes.iter().any(|(_, n)| {
                n.label() == Some(rt.state.games[0].title.as_str())
                    && format!("{:?}", n.toggled()).contains("True")
            }),
            "selected tile in selection mode must expose checked state"
        );
        rt.update(|s, _| s.bulk_hide_picked());
        assert_eq!(
            rt.state.notice.as_deref(),
            Some("1 game hidden"),
            "singular hide notice must say 1 game"
        );

        rt.update(|s, _| {
            s.settings.hidden_games.clear();
            s.open_context_menu(
                crate::state::ContextMenuTarget::GameCard(g0.clone()),
                400.0,
                400.0,
            );
        });
        rt.frame(9.0 / 60.0);
        let mut swallowed_by_library = false;
        rt.update(|s, tx| {
            swallowed_by_library = crate::library_state::handle_library_key(
                s,
                &rune::KeyEvent {
                    key: rune::Key::Escape,
                    mods: rune::Mods::default(),
                },
                tx,
            );
        });
        assert!(
            !swallowed_by_library,
            "Escape with a context menu open must let the context menu close first"
        );
    }

    const LIBRARY_GAME_PROOF_STACK_BYTES: usize = 16 * 1024 * 1024;

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_library_game_proof() {
        std::thread::Builder::new()
            .name("library-game-proof".into())
            .stack_size(LIBRARY_GAME_PROOF_STACK_BYTES)
            .spawn(render_library_game_proof_inner)
            .expect("spawn library game proof thread")
            .join()
            .expect("library game proof render");
    }

    const PROOF_GAMES: [(&str, Option<&str>); 12] = [
        ("Cyberpunk 2077", Some("1091500")),
        ("Counter-Strike 2", Some("730")),
        ("Elden Ring", Some("1245620")),
        ("Valorant", None),
        ("Ghost of Tsushima", Some("2215430")),
        ("Sekiro: Shadows Die Twice", Some("814380")),
        ("Apex Legends", Some("1172470")),
        ("The Witcher 3: Wild Hunt", Some("292030")),
        ("Red Dead Redemption 2", Some("1174180")),
        ("God of War", Some("1593500")),
        ("Black Myth: Wukong", Some("2358720")),
        ("Rocket League", Some("252950")),
    ];

    const PROOF_EXTRA_GAMES: [(&str, &str); 24] = [
        ("Hogwarts Legacy", "990080"),
        ("Marvel's Spider-Man Remastered", "1817070"),
        ("Marvel's Spider-Man: Miles Morales", "1817190"),
        ("Lies of P", "1627720"),
        ("Palworld", "1623730"),
        ("Deadlock", "1422450"),
        ("ARC Raiders", "1808500"),
        ("Clair Obscur: Expedition 33", "1903340"),
        ("Overwatch 2", "2357570"),
        ("Lethal Company", "1966720"),
        ("The Finals", "2073850"),
        ("Monster Hunter Wilds", "2246340"),
        ("Elden Ring Nightreign", "2622380"),
        ("Stellar Blade", "3489700"),
        ("Warframe", "230410"),
        ("Dying Light", "239140"),
        ("Subnautica", "264710"),
        ("No Man's Sky", "275850"),
        ("Rainbow Six Siege", "359550"),
        ("Dead by Daylight", "381210"),
        ("Borderlands 2", "49520"),
        ("Left 4 Dead 2", "550"),
        ("Terraria", "105600"),
        ("Star Wars Jedi: Fallen Order", "1172380"),
    ];

    fn proof_file(dir: Option<&std::path::Path>, name: &str) -> Option<Vec<u8>> {
        std::fs::read(dir?.join(name)).ok()
    }

    fn render_library_game_proof_inner() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use exo_rpc::{GameVariant, InstallProgress, remote_art};
        use rune::ImageCache;
        use rune::render::{Gpu, Offscreen};
        use std::path::PathBuf;

        let out_dir = PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let covers_dir = std::env::var_os("LOCALAPPDATA")
            .map(|l| PathBuf::from(l).join("ExoLauncher").join("covers"));
        let logos_dir = std::env::var_os("EXO_PROOF_LOGOS").map(PathBuf::from);

        let synthetic = |cache: &ImageCache, w: u32, h: u32, seed: usize| -> rune::Image {
            let hue = [[34u8, 48, 86], [76, 36, 28], [24, 68, 64], [54, 28, 72]][seed % 4];
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                let ty = y as f32 / h.max(1) as f32;
                for x in 0..w {
                    let idx = ((y * w + x) * 4) as usize;
                    for c in 0..3 {
                        rgba[idx + c] = (f32::from(hue[c]) * (1.2 - ty)) as u8;
                    }
                    rgba[idx + 3] = 255;
                }
            }
            let img = cache.rgba(w, h, rgba);
            let _ = img.wait();
            img
        };

        let base_state = || {
            let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 512 << 20);
            let mut s = AppState::with_demo_games();
            let decode = |bytes: Option<Vec<u8>>, dim: f32| {
                bytes.and_then(|b| {
                    let img = cache.load_capped(b, dim, 1.0);
                    img.wait().ok()?;
                    Some(img)
                })
            };
            let template = s.games[1].clone();
            for (n, (title, id)) in PROOF_EXTRA_GAMES.iter().enumerate() {
                let mut g = template.clone();
                g.id = format!("steam:{id}");
                g.title = (*title).into();
                g.installed = n % 3 != 2;
                g.update_available = false;
                g.playtime_minutes = ((n as u64 * 7919) % 9000) + 45;
                g.size_bytes = Some(((n as u64 % 9) + 2) * 9_000_000_000);
                s.games.push(g);
            }
            for (i, g) in s.games.iter_mut().enumerate() {
                let (title, app) = match PROOF_GAMES.get(i) {
                    Some(&(title, app)) => (title.to_string(), app),
                    None => (
                        g.title.clone(),
                        PROOF_EXTRA_GAMES
                            .get(i - PROOF_GAMES.len())
                            .map(|(_, id)| *id),
                    ),
                };
                g.title = title;
                let (cover_url, hero_url) = match app {
                    Some(id) => (
                        format!(
                            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900_2x.jpg"
                        ),
                        format!(
                            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/library_hero.jpg"
                        ),
                    ),
                    None => (
                        format!("https://shared.fastly.steamstatic.com/proof_cover_{i}.jpg"),
                        format!("https://shared.fastly.steamstatic.com/proof_hero_{i}.jpg"),
                    ),
                };
                g.cover_url = Some(cover_url.clone());
                g.hero_url = Some(hero_url.clone());
                let (cover_name, hero_name) = match app {
                    Some(id) => (format!("{id}_2x.jpg"), format!("hero_steam_{id}.jpg")),
                    None => (
                        "riot_valorant_17b82b318fd17cfc.jpg".to_string(),
                        "hero_riot_valorant.jpg".to_string(),
                    ),
                };
                let cover = decode(proof_file(covers_dir.as_deref(), &cover_name), 480.0)
                    .unwrap_or_else(|| synthetic(&cache, 300, 450, i));
                let hero = (i < PROOF_GAMES.len())
                    .then(|| decode(proof_file(covers_dir.as_deref(), &hero_name), 1920.0))
                    .flatten();
                for req in [256.0_f32, 480.0_f32] {
                    let dim = bucket_dim(req);
                    s.images.borrow_mut().insert(
                        format!(
                            "rem:{}@{dim:.0}",
                            remote_art::canonical_cache_key(&cover_url)
                        ),
                        Some(cover.clone()),
                        CacheRoom::Library,
                        dim,
                        1.0,
                    );
                }
                if let Some(hero) = hero {
                    let dim = bucket_dim(1920.0);
                    s.images.borrow_mut().insert(
                        format!(
                            "rem:{}@{dim:.0}",
                            remote_art::canonical_cache_key(&hero_url)
                        ),
                        Some(hero),
                        CacheRoom::Library,
                        dim,
                        1.0,
                    );
                }
                if let (Some(id), Some(url)) = (app, g.steam_logo_url())
                    && let Some(logo) = decode(
                        proof_file(logos_dir.as_deref(), &format!("{id}.png")),
                        640.0,
                    )
                {
                    let dim = bucket_dim(640.0);
                    s.images.borrow_mut().insert(
                        format!("rem:{}@{dim:.0}", remote_art::canonical_cache_key(&url)),
                        Some(logo),
                        CacheRoom::Library,
                        dim,
                        1.0,
                    );
                }
            }
            s.games[21].id = "local:no-art".into();
            s.games[21].title = "Untitled Goose Game".into();
            s.games[21].cover_url = None;
            s.games[21].hero_url = None;
            s.games[2].last_played_utc = Some("2026-11-29T18:00:00Z".into());
            s.games[0].last_played_utc = Some("2026-11-26T20:00:00Z".into());
            s.games[5].last_played_utc = Some("2026-11-27T20:00:00Z".into());
            s.recent_ids = vec![
                s.games[2].id.clone(),
                s.games[0].id.clone(),
                s.games[4].id.clone(),
                s.games[5].id.clone(),
                s.games[9].id.clone(),
                s.games[7].id.clone(),
                s.games[1].id.clone(),
                s.games[10].id.clone(),
            ];
            s.selected_game_id = Some(s.games[2].id.clone());
            s.image_cache = Some(cache);
            s.bump_library_revision();
            s
        };

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);
        let mut capture = |name: String,
                           mut state: AppState,
                           (lw, lh): (u32, u32),
                           scale: f32,
                           act: &dyn Fn(&mut Runtime<AppState>)| {
            state.chrome.top_bar_width = lw as f32;
            state.chrome.window_height = lh as f32;
            let (w, h) = (
                (lw as f32 * scale).round() as u32,
                (lh as f32 * scale).round() as u32,
            );
            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = Runtime::with_text(
                state,
                shell::view,
                (lw as f32, lh as f32),
                Env::new(true, scale),
                text_sys,
            );
            exo_kit::proof::as_window(&mut rt);
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            act(&mut rt);
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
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
        let settle = |rt: &mut Runtime<AppState>| {
            for i in 3..40 {
                rt.frame(f64::from(i) / 60.0);
            }
            rt.settle_all();
            rt.frame(1.0);
        };
        let scroll = |key: &'static str, y: f32| {
            move |rt: &mut Runtime<AppState>| {
                rt.update(|_, tx| tx.scroll_to_instant(key, 0.0, y));
                for i in 3..40 {
                    rt.frame(f64::from(i) / 60.0);
                }
                rt.settle_all();
                rt.frame(1.0);
            }
        };

        let only = std::env::var("EXO_PROOF_ONLY").ok();
        let wanted = |name: &str| match &only {
            None => true,
            Some(list) => list
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .any(|part| name.contains(part)),
        };
        for size in [
            (1920u32, 1080u32),
            (1280u32, 800u32),
            (2560u32, 1440u32),
            (900u32, 1400u32),
            (1366u32, 768u32),
            (1600u32, 900u32),
            (3440u32, 1440u32),
            (3840u32, 2160u32),
        ] {
            let tag = format!("{}x{}", size.0, size.1);
            let canonical = matches!(tag.as_str(), "1920x1080" | "1280x800" | "2560x1440");
            type Shot = (&'static str, AppState, Box<dyn Fn(&mut Runtime<AppState>)>);
            let mut shots: Vec<Shot> = Vec::new();

            shots.push(("home", base_state(), Box::new(settle)));

            let mut title = base_state();
            title.selected_game_id = Some(title.games[3].id.clone());
            title.recent_ids.insert(0, title.games[3].id.clone());
            title.bump_library_revision();
            shots.push(("home-title", title, Box::new(settle)));

            let mut more = base_state();
            more.library_more_open = true;
            shots.push(("home-more", more, Box::new(settle)));

            let mut add = base_state();
            add.library_add_open = true;
            shots.push(("home-add", add, Box::new(settle)));

            let mut search = base_state();
            search.library_search_open = true;
            search.library_search = rune::TextEdit::new("zzq");
            search.bump_library_revision();
            shots.push(("home-search-empty", search, Box::new(settle)));

            let mut transfer = base_state();
            transfer.games[2].update_available = true;
            transfer.install_progress = Some(InstallProgress {
                game_id: Some(transfer.games[2].id.clone()),
                phase: "downloading".into(),
                percent: 42.0,
                bytes_downloaded: 4_200_000_000,
                bytes_to_download: 10_000_000_000,
                bytes_per_second: 48_000_000,
                can_cancel: true,
                is_active: true,
                ..Default::default()
            });
            shots.push(("home-transfer", transfer, Box::new(settle)));

            let mut scrolled = base_state();
            scrolled.library_all_games = false;
            shots.push((
                "home-scrolled",
                scrolled,
                Box::new(move |rt: &mut Runtime<AppState>| {
                    settle(rt);
                    rt.update(|_, tx| tx.scroll_to_instant("library-home", 0.0, 620.0));
                    for i in 3..40 {
                        rt.frame(f64::from(i) / 60.0);
                    }
                    rt.settle_all();
                }),
            ));

            let mut deep = base_state();
            deep.library_all_games = false;
            shots.push((
                "home-grid",
                deep,
                Box::new(move |rt: &mut Runtime<AppState>| {
                    settle(rt);
                    rt.update(|_, tx| tx.scroll_to_instant("library-home", 0.0, 4200.0));
                    for i in 3..40 {
                        rt.frame(f64::from(i) / 60.0);
                    }
                    rt.settle_all();
                }),
            ));

            let mut filtered = base_state();
            filtered.set_library_filter(crate::library_state::LibraryFilter::Installed);
            shots.push((
                "home-filtered",
                filtered,
                Box::new(move |rt: &mut Runtime<AppState>| {
                    settle(rt);
                    rt.update(|_, tx| tx.scroll_to_instant("library-home", 0.0, 4200.0));
                    for i in 3..40 {
                        rt.frame(f64::from(i) / 60.0);
                    }
                    rt.settle_all();
                }),
            ));

            let mut grid = base_state();
            grid.library_all_games = true;
            shots.push(("grid", grid, Box::new(settle)));

            let mut scrolled = base_state();
            scrolled.library_all_games = true;
            shots.push((
                "grid-scrolled-hover",
                scrolled,
                Box::new(move |rt: &mut Runtime<AppState>| {
                    scroll("library-all-games", 240.0)(rt);
                    let (vw, vh) = (rt.state.chrome.top_bar_width, rt.state.chrome.window_height);
                    rt.pointer_move(vw * 0.47, vh * 0.66);
                    for _ in 0..30 {
                        rt.frame(1.0 / 60.0);
                    }
                }),
            ));

            let mut key_focus = base_state();
            key_focus.library_all_games = true;
            let focus_key = format!("tile-{}", key_focus.games[5].id);

            shots.push((
                "grid-key-focus",
                key_focus,
                Box::new(move |rt: &mut Runtime<AppState>| {
                    settle(rt);
                    rt.update(|_, tx| tx.focus(focus_key.clone(), true));
                    for _ in 0..30 {
                        rt.frame(1.0 / 60.0);
                    }
                }),
            ));

            let mut focus = base_state();
            focus.library_all_games = true;
            focus.input_mode = crate::state::InputMode::Gamepad;
            focus.lib.grid_focused_id = Some(focus.games[2].id.clone());
            shots.push(("grid-pad-focus", focus, Box::new(settle)));

            let mut select = base_state();
            select.library_all_games = true;
            select.enter_select_mode();
            for i in [1usize, 4, 6] {
                let id = select.games[i].id.clone();
                select.toggle_pick_game(&id, false);
            }
            shots.push(("grid-select", select, Box::new(settle)));

            let mut none = base_state();
            none.library_all_games = true;
            none.library_search = rune::TextEdit::new("zzq");
            none.bump_library_revision();
            shots.push(("grid-empty", none, Box::new(settle)));

            let mut game = base_state();
            game.open_game_page(&game.games[5].id.clone());
            shots.push(("game", game, Box::new(settle)));

            let mut gp = base_state();
            gp.games[0].family_shared = true;
            gp.games[0].shared_by = Some("Mira".into());
            gp.games[0].variants = vec![
                GameVariant {
                    id: gp.games[0].id.clone(),
                    store: "steam".into(),
                    installed: true,
                    owned: true,
                    ..Default::default()
                },
                GameVariant {
                    id: "gog:cyberpunk".into(),
                    store: "gog".into(),
                    installed: false,
                    owned: true,
                    update_available: true,
                    ..Default::default()
                },
            ];
            gp.open_game_page(&gp.games[0].id.clone());
            shots.push((
                "game-props",
                gp,
                Box::new(scroll("room-library-scroll", 420.0)),
            ));

            let mut gp_files = base_state();
            gp_files.open_game_page(&gp_files.games[5].id.clone());
            gp_files.select_props_section(crate::game_actions::PropsSectionId::Files, 1);
            shots.push((
                "game-files",
                gp_files,
                Box::new(scroll("room-library-scroll", 420.0)),
            ));

            let mut gtransfer = base_state();
            gtransfer.install_progress = Some(InstallProgress {
                game_id: Some(gtransfer.games[8].id.clone()),
                phase: "downloading".into(),
                percent: 63.0,
                bytes_downloaded: 76_000_000_000,
                bytes_to_download: 120_000_000_000,
                bytes_per_second: 52_000_000,
                can_cancel: true,
                is_active: true,
                ..Default::default()
            });
            gtransfer.open_game_page(&gtransfer.games[8].id.clone());
            shots.push(("game-transfer", gtransfer, Box::new(settle)));

            let mut gloading = base_state();
            gloading.open_game_page(&gloading.games[9].id.clone());
            gloading.game_props = None;
            gloading.game_extras = None;
            shots.push(("game-loading", gloading, Box::new(settle)));

            if size.1 == 800 {
                let mut empty = base_state();
                empty.games.clear();
                empty.bump_library_revision();
                shots.push(("empty", empty, Box::new(settle)));

                let mut err = base_state();
                err.games.clear();
                err.lib.library_error = Some("The Exo host stopped answering.".into());
                err.bump_library_revision();
                shots.push(("error", err, Box::new(settle)));

                let mut loading = base_state();
                loading.games.clear();
                loading.refreshing = true;
                loading.bump_library_revision();
                shots.push(("loading", loading, Box::new(settle)));
            }

            if size.0 == 1920 {
                let fly = |rt: &mut Runtime<AppState>| {
                    for _ in 0..40 {
                        rt.frame(1.0 / 60.0);
                    }
                    rt.settle_all();
                    rt.frame(1.0);
                    if let Some((x, y)) = rt.find("home-game-details") {
                        rt.pointer_move(x, y);
                        rt.pointer_down(x, y);
                        rt.pointer_up(x, y);
                    }
                    for _ in 0..5 {
                        rt.frame(1.0 / 60.0);
                    }
                };
                shots.push(("flight-mid", base_state(), Box::new(fly)));
            }

            for (name, state, act) in shots {
                if !canonical && !matches!(name, "home" | "grid" | "game") {
                    continue;
                }
                let file = format!("proof-lib-{name}-{tag}.png");
                if wanted(&file) {
                    capture(file, state, size, 1.0, act.as_ref());
                }
            }

            if size.1 == 800 && wanted("125") {
                let large = || {
                    let mut s = base_state();
                    s.settings.text_size = Some("large".into());
                    s
                };
                capture(
                    format!("proof-lib-home-125-{tag}.png"),
                    large(),
                    size,
                    1.25,
                    &settle,
                );
                let mut game = large();
                game.open_game_page(&game.games[5].id.clone());
                capture(
                    format!("proof-lib-game-125-{tag}.png"),
                    game,
                    size,
                    1.25,
                    &settle,
                );
                let mut grid = large();
                grid.library_all_games = true;
                capture(
                    format!("proof-lib-grid-125-{tag}.png"),
                    grid,
                    size,
                    1.25,
                    &settle,
                );
            }
        }
    }

    #[test]
    #[ignore = "writes hover gallery GPU proof PNGs to proof-hover-d"]
    fn render_hover_gallery_proof() {
        std::thread::Builder::new()
            .name("hover-gallery-proof".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(render_hover_gallery_proof_inner)
            .expect("spawn hover gallery thread")
            .join()
            .expect("hover gallery render");
    }

    fn render_hover_gallery_proof_inner() {
        use crate::discord_state::DiscordState;
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::media_state::{MusicNav, MusicRoomState, MusicService};
        use crate::state::Room;
        use exo_kit::{
            BG, Btn, Chip, ContextMenuSpec, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn,
            ListRow, MenuAnchor, MenuEntry, MenuItem, PRIMARY_FG, RADIUS_RAISED, SelectMenuSpec,
            SelectOption, SelectTrigger, chip_row, context_menu_layers, focus_ring_color,
            icon_check, icon_close, icon_play, icon_refresh, list_section, page_frame, section,
            select_menu_layers, select_trigger, switch_pill_keyed, top_tab,
        };
        use exo_rpc::{
            MusicPlayback, PlayerAlbumRef, PlayerArtist, PlayerCard, PlayerSection, PlayerTrack,
            remote_art,
        };
        use rune::render::{Gpu, Offscreen, Renderer};
        use rune::{Align, Cx, El, ImageCache, Side, el, row};
        use std::path::PathBuf;
        use std::rc::Rc;

        let out_dir = PathBuf::from(std::env::var("EXO_PROOF_DIR").unwrap_or_else(|_| {
            r"C:\Users\Erix\AppData\Local\Temp\exo-ui-review\proof-hover-d".into()
        }));
        std::fs::create_dir_all(&out_dir).expect("create hover proof dir");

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
                    let dx = tx - 0.65;
                    let dy = ty - 0.34;
                    let glow = (1.0 - (dx * dx + dy * dy).sqrt() * 1.8).clamp(0.0, 1.0);
                    let r = c0[0] as f32 * (1.0 - ty)
                        + c1[0] as f32 * ty
                        + accent[0] as f32 * glow * 0.6;
                    let g = c0[1] as f32 * (1.0 - ty)
                        + c1[1] as f32 * ty
                        + accent[1] as f32 * glow * 0.6;
                    let b = c0[2] as f32 * (1.0 - ty)
                        + c1[2] as f32 * ty
                        + accent[2] as f32 * glow * 0.6;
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

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let save_rt = |gpu: &Gpu,
                       renderer: &mut Renderer,
                       rt: &mut Runtime<AppState>,
                       (w, h): (u32, u32),
                       path: PathBuf| {
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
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
            image::save_buffer(path, &pixels, w, h, image::ColorType::Rgba8)
                .expect("save hover png");
        };

        let hover_and_save_app = |gpu: &Gpu,
                                  renderer: &mut Renderer,
                                  mut state: AppState,
                                  (w, h): (u32, u32),
                                  hover_key: &str,
                                  x_frac: f32,
                                  name: String| {
            state.chrome.top_bar_width = w as f32;
            state.chrome.window_height = h as f32;
            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = Runtime::with_text(
                state,
                shell::view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
                text_sys,
            );
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
            if let Some((r, _)) = rt.presented(hover_key) {
                let px = r[0] + r[2] * x_frac;
                let py = r[1] + r[3] * 0.5;
                rt.pointer_move(px, py);
                rt.frame(4.0 / 60.0);
                rt.settle_all();
                rt.frame(5.0 / 60.0);
                rt.settle_all();
                rt.frame(6.0 / 60.0);
            } else {
                eprintln!("hover gallery missing key {hover_key} for {name}");
            }
            save_rt(gpu, renderer, &mut rt, (w, h), out_dir.join(name));
        };

        #[derive(Clone, Copy)]
        struct KitHoverState {
            menu_open: bool,
            select_open: bool,
        }

        fn kit_hover_view(s: &KitHoverState, cx: &mut Cx<KitHoverState>) -> El {
            cx.focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color());
            let clickable_row = |key: &str, title: &str, detail: &str, ctrl: Option<El>| {
                let mut builder = ListRow::new(title)
                    .key(key)
                    .detail(Some(detail))
                    .interactive(true);
                if let Some(c) = ctrl {
                    builder = builder.control(c);
                }
                builder.build()
            };
            let rows_card = list_section(
                Some("Kit list rows"),
                Some(Btn::quiet("kh-list-act", "Rescan").compact().build()),
                vec![
                    clickable_row(
                        "kh-row-first",
                        "First row in list_section",
                        "Check corner clipping and edge insets on hover",
                        Some(switch_pill_keyed("kh-sw-1", "First toggle", true)),
                    ),
                    clickable_row(
                        "kh-row-mid",
                        "Middle row with control",
                        "Hovering the row should not collide with controls",
                        Some(Btn::quiet("kh-mid-btn", "Configure").compact().build()),
                    ),
                    clickable_row(
                        "kh-row-last",
                        "Last row in list_section",
                        "Bottom corners must never be clipped or touch border",
                        Some(switch_pill_keyed("kh-sw-3", "Last toggle", false)),
                    ),
                ],
            )
            .key("kh-list-card");

            let chips_card = list_section(
                Some("Chips inside clipped card"),
                None,
                vec![
                    ListRow::new("Filter chips")
                        .key("kh-chips-row")
                        .build_stacked(chip_row([
                            Chip::new("kh-chip-active", "Active chip", true).build(),
                            Chip::new("kh-chip-idle", "Idle chip", false).build(),
                            Chip::new("kh-chip-icon", "With icon", false)
                                .icon(icon_check(12.0, FG))
                                .build(),
                        ])),
                ],
            );

            let actions_card = section(
                Some("Page card action & controls"),
                Some(
                    row()
                        .gap(8.0)
                        .child(Btn::quiet("kh-card-sec", "Secondary").compact().build())
                        .child(Btn::primary("kh-card-pri", "Primary").compact().build()),
                ),
            )
            .child(
                row()
                    .gap(10.0)
                    .center_y()
                    .flex_wrap()
                    .child(Btn::primary("kh-btn-pri", "Primary action").build())
                    .child(Btn::quiet("kh-btn-sec", "Secondary action").build())
                    .child(Btn::destructive("kh-btn-dng", "Danger action").build())
                    .child(Btn::plain("kh-btn-quiet", "Quiet action").build())
                    .child(IconBtn::quiet("kh-icon-sec", "Refresh", icon_refresh(16.0, FG)).build())
                    .child(IconBtn::plain("kh-icon-quiet", "Close", icon_close(16.0, FG)).build())
                    .child(
                        IconBtn::primary("kh-icon-pri", "Play", icon_play(16.0, PRIMARY_FG))
                            .build(),
                    )
                    .child(top_tab("kh-tab-on", "Library", true))
                    .child(top_tab("kh-tab-off", "Music", false))
                    .child(Btn::quiet("kh-menu-trigger", "Open menu").compact().build())
                    .child(select_trigger(
                        SelectTrigger::new("kh-select-trigger", "Sort", "Recent")
                            .open(s.select_open),
                        |_: &mut KitHoverState, _| {},
                    )),
            );

            let mut root = el().w_full().h_full().fill(BG).child(
                page_frame("Kit hover gallery")
                    .child(
                        row()
                            .w_full()
                            .gap(16.0)
                            .items_start()
                            .child(el().grow(1.0).min_w(0.0).child(rows_card))
                            .child(el().grow(1.0).min_w(0.0).child(chips_card)),
                    )
                    .child(actions_card)
                    .build(),
            );

            if s.menu_open {
                let entries = vec![
                    MenuEntry::item(MenuItem::new("kh-menu-first", "Play game")),
                    MenuEntry::item(MenuItem::new("kh-menu-mid", "Properties")),
                    MenuEntry::Separator,
                    MenuEntry::item(MenuItem::new("kh-menu-last", "Uninstall").danger()),
                ];
                root = root.children(context_menu_layers(ContextMenuSpec {
                    id: "kh-ctx".into(),
                    anchor: MenuAnchor::Element {
                        key: "kh-menu-trigger".into(),
                        side: Side::Bottom,
                        align: Align::Start,
                        gap: 4.0,
                    },
                    width: 220.0,
                    open_submenu: None,
                    return_focus: None,
                    gamepad_focus: false,
                    entries,
                    on_dismiss: Rc::new(|_: &mut KitHoverState, _| {}),
                    on_submenu: Rc::new(|_: &mut KitHoverState, _, _| {}),
                }));
            }
            if s.select_open {
                root = root.children(select_menu_layers(SelectMenuSpec {
                    id: "kh-sel".into(),
                    trigger_key: "kh-select-trigger".into(),
                    selected: "recent".into(),
                    options: vec![
                        SelectOption::new("recent", "Recent"),
                        SelectOption::new("name", "Alphabetical"),
                        SelectOption::new("size", "Install size"),
                    ],
                    width: 200.0,
                    align: Align::Start,
                    gamepad_focus: false,
                    on_select: Rc::new(|_: &mut KitHoverState, _, _| {}),
                    on_dismiss: Rc::new(|_: &mut KitHoverState, _| {}),
                }));
            }
            root
        }

        let hover_and_save_kit = |gpu: &Gpu,
                                  renderer: &mut Renderer,
                                  st: KitHoverState,
                                  (w, h): (u32, u32),
                                  hover_key: &str,
                                  x_frac: f32,
                                  name: String| {
            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = Runtime::with_text(
                st,
                kit_hover_view,
                (w as f32, h as f32),
                Env::new(true, 1.0),
                text_sys,
            );
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
            if let Some((r, _)) = rt.presented(hover_key) {
                rt.pointer_move(r[0] + r[2] * x_frac, r[1] + r[3] * 0.5);
                rt.frame(4.0 / 60.0);
                rt.settle_all();
                rt.frame(5.0 / 60.0);
                rt.settle_all();
                rt.frame(6.0 / 60.0);
            } else {
                eprintln!("kit hover gallery missing key {hover_key} for {name}");
            }
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.prepare_surfaces(&gpu.device, &gpu.queue, &rt.surfaces, (w, h));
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
                .expect("save kit hover png");
        };

        let lib_state = || {
            let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 128 << 20);
            let mut s = AppState::with_demo_games();
            let palettes: [([u8; 3], [u8; 3], [u8; 3]); 4] = [
                ([34, 48, 86], [14, 20, 36], [240, 125, 65]),
                ([54, 28, 72], [18, 12, 28], [200, 105, 245]),
                ([24, 68, 64], [10, 26, 28], [75, 225, 180]),
                ([76, 36, 28], [26, 14, 16], [250, 185, 65]),
            ];
            for (i, g) in s.games.iter_mut().enumerate() {
                let (c0, c1, ac) = palettes[i % palettes.len()];
                let cover_url = format!(
                    "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/9000{i}/library_600x900_2x.jpg"
                );
                g.cover_url = Some(cover_url.clone());
                if i == 1 {
                    g.installed = false;
                    g.playtime_minutes = 14_160;
                    g.family_shared = true;
                    g.shared_by = Some("Lazy".into());
                }
                let cov = make_art(&cache, 300, 450, c0, c1, ac);
                for req in [256.0_f32, 480.0_f32] {
                    let cdim = bucket_dim(req);
                    let ckey = format!(
                        "rem:{}@{cdim:.0}",
                        remote_art::canonical_cache_key(&cover_url)
                    );
                    s.images.borrow_mut().insert(
                        ckey,
                        Some(cov.clone()),
                        CacheRoom::Library,
                        cdim,
                        1.0,
                    );
                }
            }
            s.image_cache = Some(cache);
            s
        };

        let music_state = |nav: MusicNav| {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Music);
            s.media.music_service = MusicService::Spotify;
            s.media.music_room_state = MusicRoomState::Running;
            s.media.music_nav = nav;
            s.media.music_library = (0..5)
                .map(|i| PlayerCard {
                    uri: format!("spotify:playlist:pl-{i}"),
                    kind: "playlist".into(),
                    title: format!("Late Night Mix {}", i + 1),
                    subtitle: "Playlist · 42 songs".into(),
                    ..Default::default()
                })
                .collect();
            s.media.music_home_sections = vec![PlayerSection {
                title: "New this week".into(),
                more: None,
                items: (0..6)
                    .map(|i| PlayerCard {
                        uri: format!("spotify:album:a-{i}"),
                        kind: "album".into(),
                        title: format!("Synth Horizon {}", i + 1),
                        subtitle: "Demo Artist".into(),
                        ..Default::default()
                    })
                    .collect(),
            }];
            s.media.music_songs_loaded = true;
            s.media.music_songs_total = 6;
            s.media.music_songs_tracks = (0..6)
                .map(|i| PlayerTrack {
                    uri: format!("spotify:track:{i}"),
                    uid: format!("uid-{i}"),
                    title: format!("Midnight Track {}", i + 1),
                    artists: vec![PlayerArtist {
                        uri: "spotify:artist:1".into(),
                        name: "Daft Punk".into(),
                    }],
                    album: Some(PlayerAlbumRef {
                        uri: "spotify:album:1".into(),
                        name: "Discovery".into(),
                    }),
                    duration_ms: 224_000.0,
                    playable: true,
                    ..Default::default()
                })
                .collect();
            s.media.playback = Some(MusicPlayback {
                title: "One More Time".into(),
                artist: "Daft Punk".into(),
                status: "playing".into(),
                position_ms: Some(54_000),
                duration_ms: Some(320_000),
                can_seek: true,
                can_play: true,
                can_pause: true,
                can_prev: true,
                can_next: true,
                ..Default::default()
            });
            s
        };

        let discord_state = |in_server: bool| {
            let mut s = AppState::with_demo_games();
            s.discord = DiscordState::demo();
            s.switch_room(Room::Discord);
            if in_server {
                s.open_discord_guild("g-exo");
                s.discord.show_members = true;
            }
            s
        };

        for size in [(1280u32, 800u32), (1920u32, 1080u32), (2560u32, 1440u32)] {
            let tag = format!("{}x{}", size.0, size.1);
            let _ = RADIUS_RAISED;

            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: false,
                    select_open: false,
                },
                size,
                "kh-row-first",
                0.25,
                format!("01-kit-list-first-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: false,
                    select_open: false,
                },
                size,
                "kh-row-mid",
                0.25,
                format!("02-kit-list-mid-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: false,
                    select_open: false,
                },
                size,
                "kh-row-last",
                0.25,
                format!("03-kit-list-last-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: true,
                    select_open: false,
                },
                size,
                "kh-menu-first",
                0.5,
                format!("04-kit-menu-first-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: true,
                    select_open: false,
                },
                size,
                "kh-menu-last",
                0.5,
                format!("05-kit-menu-last-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: false,
                    select_open: true,
                },
                size,
                "kh-sel-opt-name",
                0.5,
                format!("06-kit-select-opt-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: false,
                    select_open: false,
                },
                size,
                "kh-chip-idle",
                0.5,
                format!("07-kit-chips-card-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: false,
                    select_open: false,
                },
                size,
                "kh-btn-pri",
                0.5,
                format!("08-kit-btn-primary-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: false,
                    select_open: false,
                },
                size,
                "kh-icon-sec",
                0.5,
                format!("09-kit-icon-btn-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: false,
                    select_open: false,
                },
                size,
                "kh-tab-off",
                0.5,
                format!("10-kit-tab-{tag}.png"),
            );
            hover_and_save_kit(
                &gpu,
                &mut renderer,
                KitHoverState {
                    menu_open: false,
                    select_open: false,
                },
                size,
                "kh-card-sec",
                0.5,
                format!("11-kit-page-action-{tag}.png"),
            );

            let deck_s = lib_state();
            let deck_tile = format!("tile-{}", deck_s.games[1].id);
            hover_and_save_app(
                &gpu,
                &mut renderer,
                deck_s,
                size,
                &deck_tile,
                0.5,
                format!("12-lib-home-deck-{tag}.png"),
            );

            let mut all_inst = lib_state();
            all_inst.library_all_games = true;
            let inst_tile = all_inst
                .games
                .iter()
                .find(|g| g.installed)
                .map(|g| format!("tile-{}", g.id))
                .unwrap_or_else(|| format!("tile-{}", all_inst.games[3].id));
            hover_and_save_app(
                &gpu,
                &mut renderer,
                all_inst,
                size,
                &inst_tile,
                0.5,
                format!("13-lib-all-installed-{tag}.png"),
            );

            let mut all_uninst = lib_state();
            all_uninst.library_all_games = true;
            let uninst_tile = format!("tile-{}", all_uninst.games[1].id);
            hover_and_save_app(
                &gpu,
                &mut renderer,
                all_uninst,
                size,
                &uninst_tile,
                0.5,
                format!("14-lib-all-uninstalled-{tag}.png"),
            );

            hover_and_save_app(
                &gpu,
                &mut renderer,
                music_state(MusicNav::Home),
                size,
                "music-lib-1",
                0.35,
                format!("20-music-sidebar-row-{tag}.png"),
            );
            hover_and_save_app(
                &gpu,
                &mut renderer,
                music_state(MusicNav::Home),
                size,
                "music-card-0-1",
                0.5,
                format!("21-music-shelf-card-{tag}.png"),
            );
            hover_and_save_app(
                &gpu,
                &mut renderer,
                music_state(MusicNav::Songs),
                size,
                "music-song-row-1",
                0.35,
                format!("22-music-track-row-{tag}.png"),
            );

            hover_and_save_app(
                &gpu,
                &mut renderer,
                discord_state(false),
                size,
                "dc-dm-dm-ada",
                0.35,
                format!("23-discord-sidebar-row-{tag}.png"),
            );
            let dc_msg = discord_state(true);
            let msg_key = dc_msg
                .discord
                .chat
                .messages_by_channel
                .get("ch-general")
                .and_then(|v| v.first())
                .map(|m| format!("dc-msg-row-{}", m.id))
                .unwrap_or_else(|| "dc-msg-row-1".into());
            hover_and_save_app(
                &gpu,
                &mut renderer,
                dc_msg,
                size,
                &msg_key,
                0.35,
                format!("24-discord-message-row-{tag}.png"),
            );
            let dc_mem = discord_state(true);
            let mem_key = dc_mem
                .discord
                .members_by_guild
                .get("g-exo")
                .and_then(|l| {
                    l.items.iter().flatten().find_map(|it| match it {
                        exo_rpc::DiscordMemberItem::Member(m) => Some(format!("dc-mem-{}", m.id)),
                        _ => None,
                    })
                })
                .unwrap_or_else(|| "dc-mem-1".into());
            hover_and_save_app(
                &gpu,
                &mut renderer,
                dc_mem,
                size,
                &mem_key,
                0.35,
                format!("25-discord-member-row-{tag}.png"),
            );
            hover_and_save_app(
                &gpu,
                &mut renderer,
                discord_state(true),
                size,
                "dc-guild-tile-g-exo",
                0.5,
                format!("26-discord-server-icon-{tag}.png"),
            );

            let mut set_nav = AppState::with_demo_games();
            set_nav.settings_open = true;
            hover_and_save_app(
                &gpu,
                &mut renderer,
                set_nav,
                size,
                "set-sec-library",
                0.5,
                format!("32-settings-nav-{tag}.png"),
            );

            let mut set_row_s = AppState::with_demo_games();
            set_row_s.settings_open = true;
            set_row_s.pc.settings_query = rune::TextEdit::new("text");
            hover_and_save_app(
                &gpu,
                &mut renderer,
                set_row_s,
                size,
                "set-hit-general-text-size",
                0.5,
                format!("33-settings-row-{tag}.png"),
            );

            hover_and_save_app(
                &gpu,
                &mut renderer,
                lib_state(),
                size,
                "nav-discord",
                0.5,
                format!("34-topbar-tab-{tag}.png"),
            );
            hover_and_save_app(
                &gpu,
                &mut renderer,
                lib_state(),
                size,
                "top-capture-btn",
                0.5,
                format!("35-topbar-btn-{tag}.png"),
            );

            let mut pal_s = lib_state();
            pal_s.palette_open = true;
            let pal_key = pal_s
                .palette_results()
                .get(1)
                .map(|it| format!("command-palette-{}", it.id))
                .unwrap_or_else(|| "command-palette-pal-set-general".into());
            hover_and_save_app(
                &gpu,
                &mut renderer,
                pal_s,
                size,
                &pal_key,
                0.35,
                format!("37-palette-row-{tag}.png"),
            );
        }
    }

    #[test]
    fn library_all_games_tile_presents_single_caption_when_hovered() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use exo_rpc::remote_art;
        use rune::ImageCache;

        let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 16 << 20);
        let mut s = AppState::with_demo_games();
        s.library_all_games = true;

        let installed_id = s.games[0].id.clone();
        let cover_uninstalled_id = s.games[1].id.clone();
        let nocover_uninstalled_id = s.games[2].id.clone();

        s.games[0].installed = true;
        s.games[1].installed = false;
        s.games[2].installed = false;

        let cov_img = cache.rgba(4, 6, vec![90u8; 4 * 6 * 4]);
        let _ = cov_img.wait();
        for idx in [0usize, 1usize] {
            let url = format!(
                "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/9100{idx}/library_600x900_2x.jpg"
            );
            s.games[idx].cover_url = Some(url.clone());
            for req in [256.0_f32, 480.0_f32] {
                let cdim = bucket_dim(req);
                let ckey = format!("rem:{}@{cdim:.0}", remote_art::canonical_cache_key(&url));
                s.images.borrow_mut().insert(
                    ckey,
                    Some(cov_img.clone()),
                    CacheRoom::Library,
                    cdim,
                    1.0,
                );
            }
        }
        s.games[2].cover_url = None;
        s.image_cache = Some(cache);

        let text_sys = rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
        let mut rt = Runtime::with_text(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
            text_sys,
        );
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);

        let visible_captions = |rt: &Runtime<AppState>, gid: &str| -> Vec<String> {
            let cap = format!("grid-missing-art-{gid}");
            let plate = format!("tile-{gid}-veil");
            let elems = rt.elements();
            [cap, plate]
                .into_iter()
                .filter(|k| {
                    elems
                        .iter()
                        .any(|e| e.key.as_deref() == Some(k.as_str()) && e.opacity > 0.01)
                })
                .collect()
        };

        let inst_rest = visible_captions(&rt, &installed_id);
        assert!(
            inst_rest.is_empty(),
            "installed tile with cover should show no caption at rest, got {inst_rest:?}, cover={:?}",
            rt.state
                .cover_image_sized(&rt.state.games[0], 245.45, 1.0)
                .map(|i| i.is_ready())
        );
        assert!(
            visible_captions(&rt, &cover_uninstalled_id).is_empty(),
            "an uninstalled tile with cover art shows no title at rest: the title lives in the hover veil"
        );
        assert_eq!(
            visible_captions(&rt, &nocover_uninstalled_id),
            vec![format!("grid-missing-art-{nocover_uninstalled_id}")],
            "a tile without cover art shows its title on the neutral placeholder at rest"
        );
        let with_art: Vec<String> = rt
            .state
            .games
            .iter()
            .filter(|g| g.cover_url.is_some())
            .map(|g| g.id.clone())
            .collect();
        for gid in &with_art {
            assert!(
                visible_captions(&rt, gid).is_empty(),
                "{gid}: covers with art never caption at rest, installed or not"
            );
        }
        let (face_rect, _) = rt
            .presented(&format!("grid-missing-art-{nocover_uninstalled_id}"))
            .expect("placeholder face");
        let (tile_rect, _) = rt
            .presented(&format!("tile-{nocover_uninstalled_id}"))
            .expect("placeholder tile");
        assert!(
            face_rect[0] >= tile_rect[0] - 0.5
                && face_rect[1] >= tile_rect[1] - 0.5
                && face_rect[0] + face_rect[2] <= tile_rect[0] + tile_rect[2] + 0.5
                && face_rect[1] + face_rect[3] <= tile_rect[1] + tile_rect[3] + 0.5,
            "the placeholder face fills its tile and never spills: face {face_rect:?} tile {tile_rect:?}"
        );

        let mut t = 3.0_f64;
        for gid in [
            &installed_id,
            &cover_uninstalled_id,
            &nocover_uninstalled_id,
        ] {
            let tile_key = format!("tile-{gid}");
            let (tile_rect, _) = rt.presented(&tile_key).expect("all-games tile presented");
            rt.pointer_move(
                tile_rect[0] + tile_rect[2] * 0.5,
                tile_rect[1] + tile_rect[3] * 0.5,
            );
            rt.frame(t / 60.0);
            rt.settle_all();
            t += 1.0;
            rt.frame(t / 60.0);
            t += 1.0;

            assert_eq!(
                visible_captions(&rt, gid),
                vec![format!("tile-{gid}-veil")],
                "while hovering {gid} only the hover caption plate should be presented visibly"
            );
        }
    }

    // Every size the launcher can be asked to draw at, plus the two OS scales and the
    // largest text size: the home page must keep its pieces on screen and apart.
    const ANY_RESOLUTION: [(f32, f32, f32, &str); 12] = [
        (640.0, 400.0, 1.0, "app minimum"),
        (900.0, 1400.0, 1.0, "portrait"),
        (1280.0, 720.0, 1.0, "720p"),
        (1366.0, 768.0, 1.0, "laptop"),
        (1600.0, 900.0, 1.0, "900p"),
        (1920.0, 1080.0, 1.0, "1080p"),
        (2560.0, 1440.0, 1.0, "1440p"),
        (3440.0, 1440.0, 1.0, "ultrawide"),
        (3840.0, 2160.0, 1.0, "4k"),
        (1280.0, 720.0, 1.25, "720p at 125%"),
        (1280.0, 720.0, 1.5, "720p at 150%"),
        (1920.0, 1080.0, 1.5, "1080p at 150%"),
    ];

    fn rect_of(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
        rt.presented(key)
            .unwrap_or_else(|| panic!("{key} presented"))
            .0
    }

    fn intersects(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] < b[0] + b[2] - 0.5
            && b[0] < a[0] + a[2] - 0.5
            && a[1] < b[1] + b[3] - 0.5
            && b[1] < a[1] + a[3] - 0.5
    }

    #[test]
    fn home_layout_holds_at_every_resolution_and_text_size() {
        for (w, h, scale, what) in ANY_RESOLUTION {
            let mut s = AppState::with_demo_games();
            s.room = crate::state::Room::Library;
            s.chrome.top_bar_width = w;
            s.chrome.window_height = h;
            if scale > 1.0 {
                s.settings.text_size = Some("large".into());
            }
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, scale));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let hero = rect_of(&rt, "home-hero");
            assert!(
                hero[0].abs() < 1.0 && (hero[2] - w).abs() <= 1.0,
                "{what} {w}x{h}: hero {hero:?} is not the window width"
            );
            assert!(
                hero[3] <= h * 0.8 + 1.0,
                "{what} {w}x{h}: hero {} taller than the window allows",
                hero[3]
            );

            let lockup: Vec<(Option<String>, [f32; 4])> = rt
                .elements()
                .iter()
                .filter(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("hero-lockup-") && !k.ends_with("-shade"))
                })
                .filter_map(|e| {
                    let key = e.key.clone()?;
                    rt.presented(&key).map(|(r, _)| (Some(key), r))
                })
                .collect();
            for (key, r) in &lockup {
                assert!(
                    r[1] >= exo_kit::TOP_BAR_H - 1.0,
                    "{what} {w}x{h}: {key:?} starts at {} under the top bar",
                    r[1]
                );
                assert!(
                    r[1] + r[3] <= hero[3] + 1.0,
                    "{what} {w}x{h}: {key:?} {r:?} runs past the hero {}",
                    hero[3]
                );
            }

            for key in [
                "home-deck-head",
                "home-deck-see-all",
                "home-grid-head",
                "home-grid-sort",
                "library-filter-all",
                "library-filter-installed",
                "library-filter-played",
                "library-filter-unplayed",
            ] {
                let r = rect_of(&rt, key);
                assert!(
                    r[0] >= -1.0 && r[0] + r[2] <= w + 1.0,
                    "{what} {w}x{h}: {key} {r:?} leaves the window"
                );
                assert!(
                    r[3] >= 28.0,
                    "{what} {w}x{h}: {key} is {} px tall, under the 28 px hit target",
                    r[3]
                );
            }

            let continue_rect = rect_of(&rt, "home-shelf-continue");
            let head = rect_of(&rt, "home-deck-head");
            let rail_top = rt
                .elements()
                .iter()
                .filter(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("tile-") && k.ends_with("-tile"))
                })
                .filter_map(|e| rt.presented(e.key.as_deref()?).map(|(r, _)| r[1]))
                .fold(f32::INFINITY, f32::min);
            assert!(
                rail_top >= head[1] + head[3] - 1.0,
                "{what} {w}x{h}: covers start at {rail_top} over the head {:?}",
                head
            );
            assert!(
                continue_rect[1] < hero[3] - 1.0,
                "{what} {w}x{h}: the first shelf {continue_rect:?} does not tuck under the hero {hero:?}"
            );
            assert!(
                continue_rect[1] + continue_rect[3] > hero[3] + 1.0,
                "{what} {w}x{h}: the first shelf {continue_rect:?} ends inside the hero {hero:?}"
            );
        }
    }

    #[test]
    fn game_page_columns_hold_at_every_resolution_and_text_size() {
        for (w, h, scale, what) in ANY_RESOLUTION {
            let mut s = AppState::with_demo_games();
            s.chrome.top_bar_width = w;
            s.chrome.window_height = h;
            if scale > 1.0 {
                s.settings.text_size = Some("large".into());
            }
            let id = s.games[0].id.clone();
            s.open_game_page(&id);
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, scale));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let props = rect_of(&rt, "gp-props-card");
            let details = rect_of(&rt, "gp-details");
            let achievements = rect_of(&rt, "gp-achievements");
            for (key, r) in [
                ("gp-props-card", props),
                ("gp-details", details),
                ("gp-achievements", achievements),
            ] {
                assert!(
                    r[0] >= -1.0 && r[0] + r[2] <= w + 1.0,
                    "{what} {w}x{h}: {key} {r:?} leaves the window"
                );
            }
            assert!(
                !intersects(props, details),
                "{what} {w}x{h}: columns overlap, props {props:?} details {details:?}"
            );
            assert!(
                !intersects(props, achievements),
                "{what} {w}x{h}: achievements overlap props, {props:?} {achievements:?}"
            );
            assert!(
                details[0] > props[0] + props[2] - 1.0,
                "{what} {w}x{h}: the rail starts inside the left column, {details:?} {props:?}"
            );
            assert!(
                props[2] >= 240.0,
                "{what} {w}x{h}: left column squeezed to {}",
                props[2]
            );
        }
    }

    #[test]
    fn library_escape_clears_then_closes_search_on_home_and_all_games() {
        let mut s = AppState::with_demo_games();
        s.room = crate::state::Room::Library;
        s.library_all_games = false;
        s.library_search_open = true;
        s.library_search.text = "cyber".into();
        s.library_search.sync_invariants();
        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (sx, sy) = rt
            .find("library-search-input")
            .expect("library-search-input");
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(2.0 / 60.0);

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(3.0 / 60.0);
        assert!(
            rt.state.library_search.text.is_empty(),
            "first Escape while focused must clear Library home search text"
        );
        assert!(
            rt.state.library_search_open,
            "first Escape while non-empty must keep Library home search open"
        );

        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(4.0 / 60.0);
        assert!(
            !rt.state.library_search_open,
            "second Escape on empty Library home search must close it"
        );

        let mut s2 = AppState::with_demo_games();
        s2.room = crate::state::Room::Library;
        s2.library_all_games = true;
        s2.library_search.text = "elden".into();
        s2.library_search.sync_invariants();
        let mut rt2 = Runtime::new(s2, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt2.frame(0.0);
        rt2.settle_all();
        rt2.frame(1.0 / 60.0);

        let focused_key = |r: &Runtime<AppState>| {
            r.elements()
                .into_iter()
                .find(|e| e.focused)
                .and_then(|e| e.key)
        };

        let (ax, ay) = rt2
            .find("all-games-search-input")
            .expect("all-games-search-input");
        rt2.pointer_down(ax, ay);
        rt2.pointer_up(ax, ay);
        rt2.frame(2.0 / 60.0);
        assert_eq!(focused_key(&rt2).as_deref(), Some("all-games-search-input"));

        rt2.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt2.frame(3.0 / 60.0);
        assert!(
            rt2.state.library_search.text.is_empty(),
            "first Escape while focused must clear All games search text"
        );
        assert_eq!(
            focused_key(&rt2).as_deref(),
            Some("all-games-search-input"),
            "first Escape while non-empty must keep focus in All games search"
        );

        rt2.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt2.frame(4.0 / 60.0);
        assert_ne!(
            focused_key(&rt2).as_deref(),
            Some("all-games-search-input"),
            "second Escape on empty All games search must leave the search input"
        );
    }

    #[test]
    fn library_header_buttons_expose_invoke_and_focus_tokens_are_high_contrast() {
        assert_eq!(exo_kit::FOCUS_RING_WIDTH, 2.0);
        assert_eq!(exo_kit::FOCUS_RING_OFFSET, 2.0);
        assert_eq!(exo_kit::focus_ring_color(), exo_kit::FG);

        let mut s = AppState::with_demo_games();
        s.room = crate::state::Room::Library;
        s.library_all_games = true;
        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let button = |rt: &Runtime<AppState>, label: &str| -> Option<bool> {
            let tree = rt.accessibility_tree();
            let (_, node) = tree
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == rune::accesskit::Role::Button && n.label() == Some(label)
                })
                .unwrap_or_else(|| panic!("missing Library button named {label}"));
            assert!(
                node.supports_action(rune::accesskit::Action::Click),
                "{label} must support Click/Invoke"
            );
            node.is_expanded()
        };
        type MenuOpen = (&'static str, fn(&mut AppState));
        let menu_buttons: [MenuOpen; 2] = [
            ("More", |s| s.library_more_open = true),
            ("Add a game", |s| s.library_add_open = true),
        ];
        for (label, open) in menu_buttons {
            assert_eq!(
                button(&rt, label),
                Some(false),
                "{label} opens a menu, so it exposes collapsed while closed"
            );
            rt.update(|s, _| open(s));
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let tree = rt.accessibility_tree();
            let trigger = tree.nodes.iter().find(|(_, n)| {
                n.role() == rune::accesskit::Role::Button && n.label() == Some(label)
            });
            match trigger {
                Some((_, n)) => assert_eq!(
                    n.is_expanded(),
                    Some(true),
                    "{label} exposes expanded while its menu is open"
                ),
                None => assert!(
                    tree.nodes.iter().any(|(_, n)| {
                        matches!(
                            n.role(),
                            rune::accesskit::Role::Dialog | rune::accesskit::Role::Menu
                        )
                    }),
                    "{label} opens a modal menu or popover that takes over the accessibility tree"
                ),
            }
            rt.update(|s, _| {
                s.library_more_open = false;
                s.library_add_open = false;
            });
            rt.settle_all();
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            button(&rt, "Back to Library"),
            None,
            "Back opens no menu and carries no expanded state"
        );

        let mut s_home = AppState::with_demo_games();
        s_home.room = crate::state::Room::Library;
        s_home.library_all_games = false;
        let total = s_home.games.len();
        let mut rt_home = Runtime::new(s_home, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt_home.frame(0.0);
        rt_home.settle_all();
        rt_home.frame(1.0 / 60.0);
        for label in ["More", "Add a game"] {
            assert_eq!(button(&rt_home, label), Some(false));
        }
        for label in ["Search", "Game details", &format!("All games, {total}")] {
            assert_eq!(
                button(&rt_home, label),
                None,
                "{label} opens no menu and carries no expanded state"
            );
        }
    }
    #[test]
    fn library_home_tiles_expose_invoke_pattern_and_select_without_launching() {
        let mut s = AppState::with_demo_games();
        s.room = crate::state::Room::Library;
        s.library_all_games = false;
        let g0 = s.games[0].id.clone();
        let g1 = s.games[1].id.clone();
        let g1_title = s.games[1].title.clone();
        s.selected_game_id = Some(g0);

        let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let tree = rt.accessibility_tree();
        let expected_label = format!("Select {g1_title}");
        let (_, node) = tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == rune::accesskit::Role::Button
                    && n.label() == Some(expected_label.as_str())
            })
            .unwrap_or_else(|| panic!("missing Library home tile {expected_label}"));
        assert!(
            node.supports_action(rune::accesskit::Action::Click),
            "Library home tile must support Click/Invoke"
        );
        assert!(
            node.toggled().is_none(),
            "Library home tile must not set toggled state that replaces UIA InvokePattern"
        );
        assert!(
            node.is_expanded().is_none(),
            "Library home tile must not set expanded state"
        );

        let tile_key = format!("tile-{g1}");
        assert!(
            rt.accessibility_action(&tile_key, rune::accesskit::Action::Click, None),
            "invoking unselected Library tile must succeed"
        );
        rt.frame(2.0 / 60.0);
        assert_eq!(
            rt.state.selected_game_id.as_deref(),
            Some(g1.as_str()),
            "invoking unselected Library tile must select it"
        );
        assert!(
            rt.state.open_game_id.is_none(),
            "invoking unselected Library tile must not open the game page"
        );
        assert!(
            !rt.state.games[1].is_running,
            "invoking Library tile must never launch the game"
        );
    }

    fn art_library(shade: u8) -> AppState {
        let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 64 << 20);
        let mut s = AppState::with_demo_games();
        let art = cache.rgba(96, 40, [shade, shade, shade, 255].repeat(96 * 40));
        let _ = art.wait();
        let dim = crate::image_cache::bucket_dim(1920.0);
        for (i, game) in s.games.iter_mut().enumerate() {
            let url = format!("https://shared.fastly.steamstatic.com/proof_hero_{i}.jpg");
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim:.0}",
                    exo_rpc::remote_art::canonical_cache_key(&url)
                ),
                Some(art.clone()),
                crate::image_cache::CacheRoom::Library,
                dim,
                1.0,
            );
            game.hero_url = Some(url);
        }
        s.image_cache = Some(cache);
        s
    }

    fn set_hero_shade(s: &mut AppState, index: usize, shade: u8) {
        let cache = s.image_cache.as_ref().expect("art cache");
        let art = cache.rgba(96, 40, [shade, shade, shade, 255].repeat(96 * 40));
        let _ = art.wait();
        let dim = crate::image_cache::bucket_dim(1920.0);
        let url = s.games[index].hero_url.clone().expect("hero url");
        s.images.borrow_mut().insert(
            format!(
                "rem:{}@{dim:.0}",
                exo_rpc::remote_art::canonical_cache_key(&url)
            ),
            Some(art),
            crate::image_cache::CacheRoom::Library,
            dim,
            1.0,
        );
    }

    #[test]
    fn picking_another_game_on_library_home_fades_its_shade_with_its_art() {
        use exo_kit::proof::Proof;
        let mut proof = Proof::new();
        let size = (1280_u32, 800_u32);
        let run = |rt: &mut rune::Runtime<AppState>, frames: u32| {
            for _ in 0..frames {
                rt.frame(1.0 / 60.0);
            }
        };
        for (first, second) in [(0_u8, 255_u8), (255, 0)] {
            for reduce in [false, true] {
                let mut s = art_library(first);
                set_hero_shade(&mut s, 1, second);
                s.settings.reduce_motion = reduce;
                s.selected_game_id = Some(s.games[0].id.clone());
                let (old, new) = (s.games[0].id.clone(), s.games[1].id.clone());
                let mut rt = Proof::runtime(s, crate::shell::view, (1280.0, 800.0), 1.0);
                rt.set_system_reduced_motion(reduce);
                run(&mut rt, 120);
                let opacity = |rt: &rune::Runtime<AppState>, key: String| {
                    rt.presented(&key).map_or(0.0, |p| p.1)
                };
                let (x, y) = rt.find(&format!("tile-{new}")).expect("deck tile");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                let mut seen = Vec::new();
                let mut read = 0;
                for step in 0..12 {
                    run(&mut rt, if step < 4 { 4 } else { 8 });
                    seen.push((
                        opacity(&rt, format!("hero-lockup-{new}")),
                        opacity(&rt, format!("ambient-home-{new}")),
                    ));
                    let arriving: std::collections::HashSet<String> = rt
                        .elements()
                        .into_iter()
                        .filter(|e| e.opacity < 0.99)
                        .map(|e| e.path)
                        .collect();
                    for text in proof.text_contrasts(&mut rt, size, exo_kit::TOP_BAR_H) {
                        if text.path.contains(&format!("hero-lockup-{new}"))
                            && !arriving.contains(&text.path)
                        {
                            read += 1;
                            assert!(
                                text.ratio >= text.needs,
                                "{first}->{second} reduce {reduce} step {step}: {:?} {:.2}:1",
                                text.words,
                                text.ratio
                            );
                        }
                    }
                }
                eprintln!("FADE library {first}->{second} reduce {reduce}: {seen:?}");
                assert!(read > 0, "the new lockup is measured");
                assert!(rt.presented(&format!("hero-lockup-{old}")).is_none());
                let (lockup, art) = seen[0];
                if reduce {
                    assert!(lockup > 0.99 && art > 0.99, "{seen:?}");
                } else {
                    assert!(lockup > 0.02 && lockup < 0.99, "{seen:?}");
                    assert!((0.02..0.9).contains(&art), "{seen:?}");
                    assert!(lockup >= art, "the shade leads the art: {seen:?}");
                }
            }
        }
    }

    #[test]
    fn library_pages_and_the_top_bar_read_over_pure_white_and_pure_black_art() {
        use exo_kit::proof::{Proof, TextContrast, settle};
        let mut proof = Proof::new();
        let mut failures = Vec::new();
        let mut worst: std::collections::BTreeMap<(u8, &str), TextContrast> = Default::default();
        let mut keep = |shade: u8, area: &'static str, text: TextContrast| {
            if text.ratio < text.needs {
                failures.push(format!(
                    "{area} art {shade}: {:?} {:.2}:1 needs {} on {:?} at {:?} {}",
                    text.words, text.ratio, text.needs, text.ground, text.rect, text.path
                ));
            }
            let margin = text.ratio / text.needs;
            if worst
                .get(&(shade, area))
                .is_none_or(|w| margin < w.ratio / w.needs)
            {
                worst.insert((shade, area), text);
            }
        };
        for shade in [255_u8, 0] {
            for size in [(1280_u32, 800_u32), (1920, 1080), (2560, 1440)] {
                let view = (size.0 as f32, size.1 as f32);
                for page in [false, true] {
                    let mut s = art_library(shade);
                    s.chrome.top_bar_width = view.0;
                    s.chrome.window_height = view.1;
                    if page {
                        let id = s.games[0].id.clone();
                        s.open_game_page(&id);
                    }
                    let title = s.games[0].title.clone();
                    let mut rt = Proof::runtime(s, crate::shell::view, view, 1.0);
                    settle(&mut rt);
                    settle(&mut rt);
                    let texts = proof.text_contrasts(&mut rt, size, 0.0);
                    assert!(
                        texts
                            .iter()
                            .any(|t| t.words == title && t.rect[1] > exo_kit::TOP_BAR_H),
                        "the hero title is measured"
                    );
                    for text in texts {
                        if text.path.contains("/room-library") {
                            let area = match (page, text.rect[1] < view.1 * 0.62) {
                                (false, true) => "home hero",
                                (false, false) => "home deck",
                                (true, true) => "game hero",
                                (true, false) => "game panels",
                            };
                            keep(shade, area, text);
                        } else if text.rect[1] < exo_kit::TOP_BAR_H {
                            let covered = text.words == "Library" && text.ground == [255; 3];
                            if covered {
                                continue;
                            }
                            let area = match text.words.as_str() {
                                "Search" => "bar search",
                                "Midnight City" => "bar mini title",
                                "M83" => "bar mini artist",
                                _ => "bar room words",
                            };
                            keep(shade, area, text);
                        }
                    }
                    let tools: &[&str] = if page {
                        &[]
                    } else {
                        &["home-search-btn", "home-more-btn", "home-add-btn"]
                    };
                    for &key in [
                        "top-capture-btn",
                        "nav-settings",
                        "win-min",
                        "win-max",
                        "win-close",
                    ]
                    .iter()
                    .chain(tools)
                    {
                        let (rect, _) = rt.presented(key).unwrap_or_else(|| panic!("{key}"));
                        let glyph = [
                            rect[0] + rect[2] * 0.5 - 9.0,
                            rect[1] + rect[3] * 0.5 - 9.0,
                            18.0,
                            18.0,
                        ];
                        let ink = if key == "top-capture-btn" || tools.contains(&key) {
                            exo_kit::FG
                        } else {
                            exo_kit::window_glyph_ink()
                        };
                        let (ratio, ground) = proof
                            .mark_contrast(&mut rt, size, glyph, ink)
                            .expect("glyph");
                        keep(
                            shade,
                            if tools.contains(&key) {
                                "home tool icons"
                            } else {
                                "bar glyphs"
                            },
                            TextContrast {
                                words: key.into(),
                                path: key.into(),
                                rect: glyph,
                                ratio,
                                needs: 4.5,
                                ground,
                            },
                        );
                    }
                    if !page {
                        continue;
                    }
                    let sections = rt
                        .state
                        .game_props
                        .as_ref()
                        .map(crate::game_actions::sections_for)
                        .expect("the game page has properties");
                    assert!(sections.len() > 1, "{sections:?}");
                    for (index, (section, _)) in sections.into_iter().enumerate() {
                        rt.update(|s, tx| {
                            s.select_props_section(section, index);
                            tx.scroll_to_instant("room-library-scroll", 0.0, view.1 * 0.4);
                        });
                        settle(&mut rt);
                        for text in proof.text_contrasts(&mut rt, size, exo_kit::TOP_BAR_H) {
                            let disabled = text.path.contains("/gp-beta-code-check/");
                            if text.path.contains("/room-library")
                                && text.path.contains("gp-panels")
                                && !disabled
                            {
                                keep(shade, "game panels", text);
                            }
                        }
                    }
                    let row = proof
                        .text_contrasts(&mut rt, size, exo_kit::TOP_BAR_H)
                        .into_iter()
                        .find(|t| t.path.contains("gp-panels"))
                        .expect("a panel row");
                    rt.pointer_move(
                        row.rect[0] + row.rect[2] * 0.5,
                        row.rect[1] + row.rect[3] * 0.5,
                    );
                    settle(&mut rt);
                    let hovered: Vec<_> = proof
                        .text_contrasts(&mut rt, size, exo_kit::TOP_BAR_H)
                        .into_iter()
                        .filter(|t| t.path.contains("gp-panels"))
                        .collect();
                    assert!(hovered.len() >= 2, "the hovered row's words are measured");
                    for text in hovered {
                        keep(shade, "hovered panel row", text);
                    }
                }
            }
        }
        for ((shade, area), text) in &worst {
            eprintln!(
                "LEGIBILITY art {shade} | {area} | {:.2}:1 needs {} | {:?} on {:?}",
                text.ratio, text.needs, text.words, text.ground
            );
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
