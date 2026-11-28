use crate::folders::folder_card;
use crate::gifts::gifts_pill;
use crate::library_state::{
    FolderView, GameHold, LibraryDragPayload, format_bytes_short, format_playtime_short,
    is_installing_game,
};
use crate::state::{
    AppState, ContextMenuTarget, InputMode, LibraryChip, OpenDropdown, SnapshotTile,
    friends_playing_indices, title_hue,
};
use exo_kit::{
    BG, Btn, Chip, EmptyTone, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn,
    PAGE_GUTTER, PRESS_SCALE, PRIMARY_FG, RADIUS_CARD, RADIUS_PANEL, RADIUS_PILL, RADIUS_SMALL,
    SEARCH_FIELD_H, SPRING_BASE, SPRING_FLIGHT, SPRING_MOVE, SPRING_QUICK, SPRING_SMOOTH,
    SelectTrigger, amoled_card, apply_glass, empty_state, exo_play_button, fg_muted,
    focus_ring_color, glass_icon_circle, glass_panel_fill, glass_plate_fill, glass_rim,
    glass_rim_bottom, glass_rim_top, glass_still_control_fill, good, hover_fill, icon_check,
    icon_chevron_left, icon_chevron_right, icon_close, icon_download, icon_filter, icon_grid,
    icon_more_horiz, icon_play, icon_plus, icon_search, popover_transition_for, pressed_fill,
    primary_hover_fill, primary_press_fill, search_field, select_trigger, spinner, surface_card,
    type_body, type_control, type_first_run, type_section, type_small, type_title, warn,
};
use exo_rpc::{Game, InstallProgress};
use rune::{
    Align, Cursor, El, Side, SpringPair, SurfaceFit, Transition, Tx, col, edit_access, el, oklch,
    row, text, text_input,
};
use std::borrow::Cow;
use std::rc::Rc;

const HOME_EDGE: f32 = 32.0;
const DECK_CARD_W: f32 = 224.0;
const DECK_CARD_H: f32 = 336.0;
pub const ALL_CARD_W: f32 = 163.63;
pub const ALL_CARD_H: f32 = 245.45;
const ALL_GRID_GAP: f32 = 14.0;

pub fn all_grid_metrics(viewport_w: f32) -> (usize, f32, f32) {
    let usable = if viewport_w > 0.0 {
        (viewport_w - PAGE_GUTTER * 2.0).max(160.0)
    } else {
        1900.0
    };
    let min_tile_w = 152.0_f32;
    let cols =
        (((usable + ALL_GRID_GAP) / (min_tile_w + ALL_GRID_GAP)).floor() as usize).clamp(1, 12);
    let raw_w =
        ((usable - (cols.saturating_sub(1) as f32) * ALL_GRID_GAP) / cols as f32).max(120.0);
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

pub(crate) fn cover_surface(
    game: &Game,
    s: &AppState,
    scale: f32,
    size: [f32; 2],
    dim_uninstalled: bool,
    load_cover: bool,
    inactive_scrim: bool,
) -> El {
    let [w, h] = size;
    let hue = title_hue(&game.title);
    let preloaded = is_preloaded(game);
    let dim = dim_uninstalled && !game.installed && !preloaded;
    let transfer = active_transfer_for(s, game);
    let queued = is_queued_game(s, game);
    let mut art = el()
        .size(w, h)
        .radius(RADIUS_CARD)
        .continuous_corners()
        .clip_rounded(RADIUS_CARD)
        .fill(surface_card());

    let cover = if load_cover {
        s.cover_image_sized(game, w.max(h), scale)
    } else {
        None
    };

    let has_cover_img = cover.as_ref().is_some_and(|img| img.is_ready());
    if let Some(img) = cover.filter(|img| img.is_ready()) {
        if dim {
            art = art.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
                    .saturate(0.65)
                    .opacity(0.62),
            );
        } else {
            art = art.pixels_fit(img.pixels(), SurfaceFit::Fill);
        }
    } else {
        let mut grad = el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .linear_gradient(
                0.35,
                [
                    (0.0, oklch(0.38, 0.14, hue)),
                    (0.55, oklch(0.20, 0.08, (hue + 24.0) % 360.0)),
                    (1.0, oklch(0.08, 0.02, hue)),
                ],
            );
        if dim {
            grad = grad.opacity(0.62);
        }
        art = art.child(grad).child(
            col()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .px(12.0)
                .py(12.0)
                .justify_end()
                .child(
                    text(game.title.clone())
                        .font(type_section())
                        .color(FG)
                        .w_full()
                        .wrap(),
                ),
        );
    }

    if dim && has_cover_img {
        art = art.child(
            col()
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .pt(28.0)
                .px(10.0)
                .pb(10.0)
                .justify_end()
                .linear_gradient(
                    std::f32::consts::PI,
                    [
                        (0.0, BG.alpha(0.0)),
                        (0.55, BG.alpha(0.72)),
                        (1.0, BG.alpha(0.90)),
                    ],
                )
                .inert()
                .child(
                    text(game.title.clone())
                        .font(type_small())
                        .color(FG)
                        .w_full()
                        .truncate(),
                ),
        );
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
        art = art.child(badge_pill("Playing", good(), PRIMARY_FG, badge_max_w));
    } else if let Some(tr) = transfer {
        art = art.child(badge_pill(
            &transfer_phase_label(tr, game.installed),
            warn(),
            PRIMARY_FG,
            badge_max_w,
        ));
    } else if game.update_available && game.installed {
        art = art.child(badge_pill("Update", warn(), PRIMARY_FG, badge_max_w));
    } else if queued {
        art = art.child(badge_pill(
            "Queued",
            glass_still_control_fill(),
            FG,
            badge_max_w,
        ));
    } else if preloaded {
        art = art.child(badge_pill(
            "Preloaded",
            glass_still_control_fill(),
            FG,
            badge_max_w,
        ));
    }

    if let Some(tr) = transfer {
        let share = (tr.percent as f32 / 100.0).clamp(0.0, 1.0);
        art = art.child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(4.0)
                .fill(BG.alpha(0.5))
                .child(el().w(w * share).h(4.0).fill(FG).motion(SPRING_QUICK)),
        );
    }

    art
}

fn badge_pill(label: &str, fill: rune::Color, fg: rune::Color, max_w: f32) -> El {
    el().pin(Some(8.0), Some(8.0), None, None)
        .h(22.0)
        .max_w(max_w)
        .px(9.0)
        .radius(RADIUS_PILL)
        .center()
        .fill(fill)
        .child(
            text(label.to_string())
                .font(type_small())
                .color(fg)
                .truncate(),
        )
}

fn tile_plate(game: &Game) -> El {
    let mut facts: Vec<String> = Vec::new();
    if game.family_shared {
        let shared = match game.shared_by.as_deref() {
            Some(by) if !by.trim().is_empty() => format!("Shared by {by}"),
            _ => "Steam Family".into(),
        };
        facts.push(shared);
    }
    if let Some(hrs) = format_playtime_short(game.playtime_minutes) {
        facts.push(hrs);
    }
    if let Some(bytes) = game.size_bytes {
        let sz = format_bytes_short(bytes);
        if !sz.is_empty() {
            facts.push(sz);
        }
    }

    let mut plate = col()
        .key(format!("tile-plate-{}", game.id))
        .pin(Some(6.0), None, Some(6.0), Some(6.0))
        .px(10.0)
        .py(8.0)
        .gap(2.0)
        .radius(RADIUS_SMALL)
        .fill(glass_plate_fill())
        .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
        .inert()
        .child(
            text(game.title.clone())
                .font(type_section())
                .color(FG)
                .truncate(),
        );
    if !facts.is_empty() {
        plate = plate.child(
            text(facts.join(" · "))
                .font(type_small())
                .color(FG.alpha(0.84))
                .truncate(),
        );
    }
    plate
}

fn deck_poster_card(game: &Game, active: bool, load_cover: bool, s: &AppState, scale: f32) -> El {
    let id_click = game.id.clone();
    let id_hover = game.id.clone();
    let id_ctx = game.id.clone();
    let flight_id = format!("deck:{}", game.id);
    let hover_key = format!("tile-{}", game.id);
    let ctx_targeted = matches!(
        s.context_menu.as_ref().map(|m| &m.target),
        Some(ContextMenuTarget::GameCard(cid)) if cid == &game.id
    );
    let lift = s.tile_hover_lift(&hover_key);
    if active {
        lift.set([0.0, 0.0]);
    }
    let lift_hover = lift.clone();
    let lift_press = lift.clone();
    let scroll_key = hover_key.clone();
    let scroll_key_ctx = hover_key.clone();
    let art = cover_surface(
        game,
        s,
        scale,
        [DECK_CARD_W, DECK_CARD_H],
        false,
        load_cover,
        false,
    )
    .matched(flight_id.clone())
    .motion(SPRING_FLIGHT);

    let mut card = el()
        .key(hover_key)
        .role("button")
        .checked(active)
        .label(if active {
            format!("Open {}", game.title)
        } else {
            format!("Select {}", game.title)
        })
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .hover_group()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .size(DECK_CARD_W, DECK_CARD_H)
        .radius(RADIUS_CARD)
        .continuous_corners()
        .shadow(4.0, 12.0, BG.alpha(0.38))
        .offset(
            0.0,
            if active {
                -6.0
            } else if ctx_targeted {
                -4.0
            } else {
                0.0
            },
        )
        .live_offset(lift.smooth(SPRING_MOVE))
        .offset_motion(SPRING_MOVE)
        .motion(SPRING_MOVE)
        .on_hover_change(move |s: &mut AppState, inside, tx| {
            let is_active = s.selected_game_id.as_deref() == Some(id_hover.as_str());
            lift_hover.set(if inside && !is_active {
                [0.0, -4.0]
            } else {
                [0.0, 0.0]
            });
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
            lift_press.snap([0.0, 0.0]);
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
        .child(art);

    if active {
        card = card.outline(1.5, 2.0, FG.alpha(0.78));
    } else if game.is_running {
        card = card.outline(1.5, 2.0, good().alpha(0.82));
    }
    card = card.focus_ring(2.0, 3.0, FG);

    card
}

pub fn library_filter_overlay(s: &AppState) -> Vec<El> {
    if !s.library_filter_open {
        return Vec::new();
    }
    let snap = s.library_snapshot();
    let options = &snap.chip_options;
    let friends_idle =
        friends_playing_indices(&s.games, &snap.library_indices, &s.discord.friends).is_empty();
    let mut sections: Vec<El> = Vec::new();
    for section in ["Show", "Store", "Genre", "Mode"] {
        let chips: Vec<&LibraryChip> = options.iter().filter(|c| c.section() == section).collect();
        if chips.is_empty() {
            continue;
        }
        let pills: Vec<El> = chips
            .iter()
            .map(|chip| {
                let idle = friends_idle && **chip == LibraryChip::Friends;
                filter_chip(chip, s.filters.contains(chip), idle)
            })
            .collect();
        sections.push(
            col()
                .key(format!("library-filter-section-{}", section.to_lowercase()))
                .gap(4.0)
                .child(
                    el().w_full()
                        .pt(if sections.is_empty() { 8.0 } else { 10.0 })
                        .px(2.0)
                        .pb(2.0)
                        .child(text(section).font(type_small()).color(FG.alpha(0.84))),
                )
                .child(row().flex_wrap().gap(4.0).children(pills)),
        );
    }
    if !s.filters.is_empty() {
        sections.push(
            el().pt(10.0).child(
                Btn::secondary("library-filter-clear", "Clear all")
                    .compact()
                    .on_press(|s: &mut AppState| {
                        s.filters.clear();
                        s.bump_library_revision();
                    }),
            ),
        );
    }
    let panel = col()
        .key("library-filter-pop")
        .role("dialog")
        .label("Filter games")
        .w(420.0)
        .radius(RADIUS_CARD)
        .continuous_corners()
        .clip_rounded(RADIUS_CARD)
        .hit()
        .cursor(Cursor::Default)
        .liquid_glass(exo_kit::exo_glass(ExoGlass::Popover))
        .transition(popover_transition_for(Side::Bottom, Align::End))
        .focus_group()
        .focus_return("all-games-filter")
        .anchored_fit("all-games-filter", Side::Bottom, Align::End, 4.0)
        .pt(4.0)
        .px(12.0)
        .pb(14.0)
        .gap(2.0)
        .children(sections);
    vec![
        el().key("library-filter-root")
            .absolute(0.0, 0.0)
            .size(0.0, 0.0)
            .modal_tx(true, |s: &mut AppState, _: &mut Tx| {
                s.library_filter_open = false
            })
            .modal_live(["top-bar", "all-games-filter"])
            .child(panel),
    ]
}

fn filter_chip(chip: &LibraryChip, active: bool, idle: bool) -> El {
    let label = chip.label();
    let target = chip.clone();
    Chip::new(format!("library-filter-chip-{}", chip.key()), label, active)
        .role("option")
        .disabled(idle)
        .on_press(move |s: &mut AppState| {
            if s.library_show_hidden {
                s.library_show_hidden = false;
            }
            match s.filters.iter().position(|c| *c == target) {
                Some(i) => {
                    s.filters.remove(i);
                }
                None => s.filters.push(target.clone()),
            }
            s.bump_library_revision();
        })
}

fn all_games_poster_tile(game: &Game, card_w: f32, card_h: f32, s: &AppState, scale: f32) -> El {
    let id = game.id.clone();
    let id_ctx = game.id.clone();
    let id_drag = game.id.clone();
    let flight_id = format!("grid:{}", game.id);
    let hover_key = format!("tile-{}", game.id);
    let ctx_targeted = matches!(
        s.context_menu.as_ref().map(|m| &m.target),
        Some(ContextMenuTarget::GameCard(cid)) if cid == &game.id
    );
    let selecting = s.lib.selecting;
    let picked = selecting && s.lib.picked.contains(&game.id);
    let transfer = active_transfer_for(s, game);
    let lift = s.tile_hover_lift(&hover_key);
    let lift_hover = lift.clone();
    let preview_title = game.title.clone();
    let art = cover_surface(game, s, scale, [card_w, card_h], !ctx_targeted, true, false)
        .matched(flight_id.clone())
        .motion(SPRING_FLIGHT);

    let mut tile = el()
        .key(hover_key)
        .role("button")
        .label(game.title.clone())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .hover_group()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .hover(hover_fill())
        .press(pressed_fill())
        .size(card_w, card_h)
        .radius(RADIUS_CARD)
        .continuous_corners()
        .shadow(4.0, 10.0, BG.alpha(0.36))
        .offset(0.0, if ctx_targeted { -3.0 } else { 0.0 })
        .live_offset(lift.smooth(SPRING_MOVE))
        .offset_motion(SPRING_MOVE)
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_MOVE)
        .on_hover_change_any(move |inside, tx| {
            lift_hover.set(if inside { [0.0, -3.0] } else { [0.0, 0.0] });
            tx.live_only();
        })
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
        .child(art);

    if !selecting && !s.library_show_hidden && !s.settings.library_folders.is_empty() {
        tile = tile
            .draggable(move |s: &AppState| {
                (!s.lib.selecting).then(|| LibraryDragPayload::Game(id_drag.clone()))
            })
            .drag_preview(move |_: &AppState| {
                el().size(card_w * 0.72, card_h * 0.72)
                    .radius(RADIUS_CARD)
                    .fill(glass_panel_fill())
                    .border(1.0, glass_rim())
                    .center()
                    .px(8.0)
                    .child(text(preview_title.clone()).font(type_small()).color(FG))
            });
    }

    if !ctx_targeted && transfer.is_none() {
        tile = tile.child(tile_plate(game).group_opacity(0.0, 1.0));
    }

    if selecting {
        tile = tile.checked(picked);
        let mut badge = el()
            .pin(None, None, Some(8.0), Some(8.0))
            .size(24.0, 24.0)
            .radius(RADIUS_PILL)
            .center()
            .border(1.0, FG)
            .fill(if picked {
                FG
            } else {
                glass_still_control_fill()
            });
        if picked {
            badge = badge.child(icon_check(14.0, PRIMARY_FG));
        }
        tile = tile.child(badge);
    } else if game.is_running {
        tile = tile.outline(1.0, 2.0, good());
    }
    tile = tile.focus_ring(2.0, 3.0, FG);
    tile
}

fn library_refresh_notice(s: &AppState, empty: bool, over_art: bool) -> Option<El> {
    if empty {
        return None;
    }
    let build_banner = |key: &'static str, msg: &'static str, btn: El| {
        let base = row()
            .key(key)
            .w_full()
            .px(14.0)
            .py(10.0)
            .gap(12.0)
            .center_y()
            .justify_between()
            .radius(RADIUS_PANEL)
            .child(
                text(msg)
                    .font(type_body())
                    .color(if over_art { FG } else { fg_muted() })
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            )
            .child(btn);
        if over_art {
            apply_glass(base, ExoGlass::Control)
        } else {
            amoled_card(RADIUS_PANEL).w_full().child(base)
        }
    };
    if s.lib.library_error.is_some() {
        return Some(build_banner(
            "library-load-error-banner",
            "Showing saved games. Exo could not refresh them.",
            Btn::secondary("library-retry-saved", "Try again")
                .glass(over_art)
                .on_press(|s: &mut AppState| s.retry_library_load()),
        ));
    }
    if s.lib.refresh_error.is_some() && !s.lib.refresh_all_active {
        return Some(build_banner(
            "library-refresh-error-banner",
            "Exo could not refresh the library.",
            Btn::secondary("library-retry-refresh", "Try again")
                .glass(over_art)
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
                Some("Exo could not load your games."),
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
            .w_full()
            .h_full()
            .pt(70.0)
            .center()
            .gap(12.0)
            .fill(BG)
            .child(spinner("library-loading-spinner", 20.0, FG))
            .child(
                text("Loading your games…")
                    .font(type_body())
                    .color(fg_muted()),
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
            "No games yet",
            None,
            None,
            EmptyTone::Neutral,
            vec![
                Btn::secondary("empty-store-settings", "Open settings")
                    .on_press(|s: &mut AppState| s.open_store_settings_from_empty()),
                Btn::secondary("empty-add-game", "Add a game")
                    .on_press(|s: &mut AppState| s.add_portable_program()),
                Btn::secondary("empty-activate-key", "Activate key")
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
        out = out.outline(2.0, -8.0, FG.alpha(0.75));
    }
    out
}

fn view_home_deck(s: &AppState, scale: f32) -> El {
    let snap = s.library_snapshot();
    let library_empty = snap.library_indices.is_empty() && snap.hidden_indices.is_empty();
    if library_empty {
        return attach_portable_file_drop(library_empty_view(s), s);
    }

    let active_game = s
        .selected_game_id
        .as_deref()
        .and_then(|id| {
            snap.home_deck_indices
                .iter()
                .map(|&idx| &s.games[idx])
                .find(|g| g.id == id)
        })
        .or_else(|| snap.home_deck_indices.first().map(|&idx| &s.games[idx]));
    let active_id = active_game.map(|g| g.id.clone());

    let mut hero_layer = el()
        .key(format!(
            "hero-art-{}",
            active_id.as_deref().unwrap_or("none")
        ))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(BG)
        .transition(Transition::opacity().springs(SpringPair::new(SPRING_SMOOTH, SPRING_BASE)));

    if let Some(game) = active_game {
        if let Some(img) = s.hero_image(game, scale) {
            hero_layer = hero_layer
                .pixels_fit(img.pixels(), SurfaceFit::Fill)
                .surface_anchor_fraction(0.5, 0.22);
        } else {
            let hue = title_hue(&game.title);
            hero_layer = hero_layer.linear_gradient(
                0.35,
                [
                    (0.0, oklch(0.28, 0.12, hue)),
                    (0.55, oklch(0.14, 0.06, (hue + 28.0) % 360.0)),
                    (1.0, BG),
                ],
            );
        }
    }

    let hero_vignette_v = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .linear_gradient(
            std::f32::consts::PI,
            [
                (0.0, BG.alpha(0.32)),
                (0.16, BG.alpha(0.05)),
                (0.42, BG.alpha(0.0)),
                (0.68, BG.alpha(0.34)),
                (0.88, BG.alpha(0.80)),
                (1.0, BG),
            ],
        );

    let hero_vignette_h = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [
                (0.0, BG.alpha(0.56)),
                (0.32, BG.alpha(0.18)),
                (0.64, BG.alpha(0.0)),
            ],
        );

    let hero_art = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(hero_layer)
        .child(hero_vignette_v)
        .child(hero_vignette_h);

    let hero_lockup = if let Some(game) = active_game {
        let transfer = active_transfer_for(s, game);
        let starting = s.is_game_held(&game.id) == Some(GameHold::Starting);
        let working = transfer.is_some();
        let verb = if let Some(tr) = transfer {
            transfer_phase_label(tr, game.installed)
        } else if starting {
            "Preparing…".to_string()
        } else {
            primary_verb(game).to_string()
        };
        let gid_play = game.id.clone();
        let gid_more = game.id.clone();
        let is_install = !game.installed && !game.is_running;
        let is_update = game.update_available && game.installed && !game.is_running;

        let identity = if let Some(logo) = s.logo_image(game, scale) {
            let (lw, lh) = match logo.size() {
                Some([iw, ih]) if iw > 0 && ih > 0 => {
                    let s = (460.0 / iw as f32).min(112.0 / ih as f32).min(1.0);
                    (iw as f32 * s, ih as f32 * s)
                }
                _ => (400.0, 96.0),
            };
            row()
                .h(112.0)
                .items_end()
                .child(el().w(lw).h(lh).pixels_fit(logo.pixels(), SurfaceFit::Fit))
        } else {
            row().h(112.0).items_end().child(
                text(game.title.clone())
                    .font(type_first_run())
                    .color(FG)
                    .truncate(),
            )
        };

        let play_icon = if working || starting {
            None
        } else if is_install || is_update {
            Some(icon_download(14.0, PRIMARY_FG))
        } else {
            Some(icon_play(14.0, PRIMARY_FG))
        };

        let mut play_btn = if working {
            row()
                .key("play-selected")
                .role("button")
                .label(verb.clone())
                .disabled(true)
                .busy(true)
                .focusable(false)
                .cursor(Cursor::NotAllowed)
                .h(40.0)
                .min_w(112.0)
                .px(24.0)
                .gap(8.0)
                .justify_center()
                .center_y()
                .radius(RADIUS_PILL)
                .fill(FG)
                .child(spinner("play-selected-spinner", 14.0, PRIMARY_FG))
                .child(text(verb).font(type_section()).color(PRIMARY_FG))
        } else if starting {
            row()
                .key("play-selected")
                .role("button")
                .label("Preparing…")
                .disabled(true)
                .busy(true)
                .focusable(false)
                .cursor(Cursor::NotAllowed)
                .h(40.0)
                .min_w(112.0)
                .px(24.0)
                .gap(8.0)
                .justify_center()
                .center_y()
                .radius(RADIUS_PILL)
                .fill(FG)
                .child(spinner("play-selected-spinner", 14.0, PRIMARY_FG))
                .child(text("Preparing…").font(type_section()).color(PRIMARY_FG))
        } else {
            exo_play_button("play-selected", primary_verb(game), play_icon)
        };
        if !starting && !working {
            play_btn = play_btn.on_press(move |s: &mut AppState| {
                if is_install {
                    s.install_game(&gid_play);
                } else if is_update {
                    s.update_game(&gid_play);
                } else {
                    s.launch_game_held(&gid_play);
                }
            });
        }

        let more_btn = glass_icon_circle(
            "home-game-details",
            "Game details",
            40.0,
            icon_more_horiz(16.0, FG),
        )
        .on_press_tx(move |s: &mut AppState, tx| {
            s.input_mode = InputMode::Pointer;
            s.open_game_page_from(&gid_more, Some(format!("deck:{gid_more}")), tx);
        });

        let mut meta_parts: Vec<String> = Vec::new();
        let store_lbl = game.store_display();
        if !store_lbl.is_empty() {
            meta_parts.push(store_lbl.to_string());
        }
        if let Some(pt) = format_playtime_short(game.playtime_minutes) {
            meta_parts.push(format!("{pt} played"));
        }
        if let Some(sz) = game.size_bytes.filter(|&b| b > 0) {
            meta_parts.push(format_bytes_short(sz));
        } else if game.installed {
            meta_parts.push("Installed".into());
        }

        let mut lockup = col()
            .key(format!("hero-lockup-{}", game.id))
            .transition(
                Transition::offset(0.0, 10.0)
                    .combined(Transition::opacity())
                    .springs(SpringPair::new(SPRING_SMOOTH, SPRING_QUICK)),
            )
            .min_w(0.0)
            .gap(12.0)
            .max_w(600.0)
            .child(identity);
        if !meta_parts.is_empty() {
            lockup = lockup.child(
                text(meta_parts.join(" · "))
                    .font(type_small())
                    .color(FG.alpha(0.86))
                    .truncate(),
            );
        }
        lockup.child(row().gap(10.0).center_y().child(play_btn).child(more_btn))
    } else {
        col().gap(10.0)
    };

    let inline_search = if s.library_search_open || !s.library_search.text.is_empty() {
        apply_glass(
            row()
                .key("home-inline-search")
                .role("textbox")
                .cursor(Cursor::Text)
                .w(280.0)
                .min_w(180.0)
                .max_w(280.0)
                .h(SEARCH_FIELD_H)
                .pl(12.0)
                .pr(4.0)
                .gap(8.0)
                .center_y()
                .radius(RADIUS_PILL)
                .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .child(icon_search(14.0, FG.alpha(0.82)))
                .child(
                    text_input(&s.library_search, type_body())
                        .key("library-search-input")
                        .label("Search your games")
                        .grow(1.0)
                        .min_w(0.0)
                        .single_line()
                        .color(FG)
                        .placeholder("Search your games", FG.alpha(0.78))
                        .on_edit(edit_access(|s: &mut AppState| &mut s.library_search)),
                )
                .child(
                    IconBtn::quiet(
                        "home-search-clear",
                        "Close search",
                        icon_close(12.0, FG.alpha(0.82)),
                    )
                    .compact()
                    .on_press(|s: &mut AppState| {
                        s.library_search.text.clear();
                        s.library_search.sync_invariants();
                        s.library_search_open = false;
                    }),
                ),
            ExoGlass::Control,
        )
    } else {
        glass_icon_circle(
            "home-search-btn",
            "Search your games",
            34.0,
            icon_search(15.0, FG),
        )
        .on_press_tx(|s: &mut AppState, tx| {
            s.library_search_open = true;
            tx.focus("library-search-input", false);
        })
    };

    let right_tools = row()
        .gap(8.0)
        .center_y()
        .children(gifts_pill(s))
        .child(inline_search)
        .child(
            glass_icon_circle(
                "home-all-games-btn",
                "All games grid",
                34.0,
                icon_grid(15.0, FG),
            )
            .on_press(|s: &mut AppState| {
                s.library_all_games = true;
                s.library_more_open = false;
                s.library_add_open = false;
                s.lib.gifts_open = false;
            }),
        )
        .child(
            glass_icon_circle(
                "home-more-btn",
                "More library options",
                34.0,
                icon_more_horiz(15.0, FG),
            )
            .expanded(s.library_more_open)
            .on_press(|s: &mut AppState| {
                let next = !s.library_more_open;
                s.library_add_open = false;
                s.lib.gifts_open = false;
                s.library_more_open = next;
            }),
        )
        .child(
            glass_icon_circle(
                "home-add-btn",
                "Add game or folder",
                34.0,
                icon_plus(15.0, FG),
            )
            .expanded(s.library_add_open)
            .on_press(|s: &mut AppState| s.toggle_library_add()),
        );

    let foot = row()
        .w_full()
        .px(HOME_EDGE)
        .pb(16.0)
        .gap(16.0)
        .justify_between()
        .items_end()
        .flex_wrap()
        .child(hero_lockup)
        .child(right_tools);

    let stage = el()
        .w_full()
        .grow(1.0)
        .min_h(280.0)
        .clip_rounded(0.0)
        .fill(BG)
        .child(hero_art)
        .child(
            col()
                .w_full()
                .h_full()
                .pt(exo_kit::TITLEBAR_HEIGHT + 16.0)
                .justify_end()
                .children(
                    library_refresh_notice(s, false, true)
                        .map(|n| el().w_full().px(HOME_EDGE).pb(10.0).child(n)),
                )
                .child(foot),
        );

    let deck_total = snap.home_deck_indices.len();
    let trimmed_query = s.library_search.text.trim();

    let lower = if deck_total > 0 {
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

        let (can_prev, can_next) = s.deck_can_page(deck_total);
        let deck_scroll = s.deck_scroll.clone();

        let strip = row()
            .key("home-deck-virtual-cols")
            .h_full()
            .gap(14.0)
            .items_end()
            .virtual_cols(
                deck_total,
                DECK_CARD_W,
                move |_s: &AppState, i| Cow::Owned(format!("tile-{}", deck_keys[i])),
                move |s: &AppState, i| {
                    let g = &s.games[snap_build.home_deck_indices[i]];
                    let active = active_for_build.as_deref() == Some(g.id.as_str());
                    deck_poster_card(g, active, true, s, scale)
                },
            )
            .virtual_cols_version(deck_version);

        let track = row()
            .key("home-deck-track")
            .w_full()
            .h_full()
            .pt(12.0)
            .pb(6.0)
            .px(HOME_EDGE)
            .items_end()
            .scroll_x()
            .on_scroll_offset(move |pos| deck_scroll.set(pos))
            .clip_fade_linear(
                if can_prev { 44.0 } else { 0.0 },
                0.0,
                if can_next { 44.0 } else { 0.0 },
                0.0,
            )
            .child(strip);

        let mut deck_rail = el().w_full().h(DECK_CARD_H + 18.0).child(track);

        if can_prev {
            deck_rail = deck_rail.child(
                el().pin(Some(10.0), Some(160.0), None, None).child(
                    glass_icon_circle(
                        "deck-prev",
                        "Previous games",
                        34.0,
                        icon_chevron_left(16.0, FG),
                    )
                    .on_press_tx(move |s: &mut AppState, tx| {
                        s.input_mode = InputMode::Pointer;
                        s.page_deck(-1.0, deck_total, tx);
                    }),
                ),
            );
        }

        if can_next {
            deck_rail = deck_rail.child(
                el().pin(None, Some(160.0), Some(10.0), None).child(
                    glass_icon_circle(
                        "deck-next",
                        "Next games",
                        34.0,
                        icon_chevron_right(16.0, FG),
                    )
                    .on_press_tx(move |s: &mut AppState, tx| {
                        s.input_mode = InputMode::Pointer;
                        s.page_deck(1.0, deck_total, tx);
                    }),
                ),
            );
        }

        col()
            .w_full()
            .min_h(DECK_CARD_H + 30.0)
            .pb(12.0)
            .child(deck_rail)
    } else if s.refreshing && trimmed_query.is_empty() {
        col().w_full().min_h(DECK_CARD_H + 30.0).pb(12.0)
    } else {
        let empty_msg = if !trimmed_query.is_empty() {
            format!("No games match “{trimmed_query}”")
        } else {
            "No games yet".to_string()
        };
        let mut actions = Vec::new();
        if !trimmed_query.is_empty() {
            actions.push(
                Btn::secondary("home-empty-clear-search", "Clear search").on_press(
                    |s: &mut AppState| {
                        s.library_search.text.clear();
                        s.library_search.sync_invariants();
                        s.library_search_open = false;
                    },
                ),
            );
        }
        col()
            .w_full()
            .min_h(DECK_CARD_H + 30.0)
            .center()
            .child(empty_state(
                empty_msg,
                None,
                None,
                EmptyTone::Neutral,
                actions,
            ))
    };

    attach_portable_file_drop(
        col()
            .key("library-home-deck")
            .w_full()
            .h_full()
            .gap(8.0)
            .fill(BG)
            .child(stage)
            .child(lower),
        s,
    )
}

fn view_all_games(s: &AppState, scale: f32) -> El {
    let snap = s.library_snapshot();
    if snap.library_indices.is_empty() && snap.hidden_indices.is_empty() {
        return attach_portable_file_drop(library_empty_view(s), s);
    }

    let heading = snap.view_heading;
    let shelf_note = snap.view_note;
    let total_library = snap.library_indices.len();
    let found_count = snap.view_found_count;
    let parsed = &snap.parsed_query;
    let total_tiles = snap.view_tiles.len();

    let back_btn = Btn::secondary("all-games-back", "Library")
        .icon(icon_chevron_left(16.0, FG))
        .on_press(|s: &mut AppState| s.close_all_games());

    let mut head_lead = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(10.0)
        .center_y()
        .child(back_btn);
    if let Some(found) = found_count {
        head_lead = head_lead.child(
            el().h(26.0)
                .px(10.0)
                .center_y()
                .radius(RADIUS_PILL)
                .fill(surface_card())
                .border(1.0, glass_rim())
                .child(
                    text(format!("{found} of {total_library}"))
                        .font(type_small())
                        .color(fg_muted()),
                ),
        );
    }

    let search_bar = el()
        .key("all-games-search")
        .w(380.0)
        .min_w(180.0)
        .max_w(380.0)
        .child(
            search_field(
                "all-games-search-input",
                &s.library_search,
                "Search your games",
            )
            .placeholder("Search your games")
            .clear_key("all-games-search-clear")
            .clear_label("Clear search")
            .on_edit(|s: &mut AppState| &mut s.library_search),
        );

    let filter_count = s.filters.len();
    let filter_aria = if filter_count > 0 {
        format!("Filter ({filter_count})")
    } else {
        "Filter".to_string()
    };

    let mut filter_btn = row()
        .key("all-games-filter")
        .role("button")
        .label(filter_aria)
        .expanded(s.library_filter_open)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .h(32.0)
        .pl(12.0)
        .pr(if filter_count > 0 { 10.0 } else { 14.0 })
        .gap(6.0)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(glass_still_control_fill())
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
        .motion(SPRING_QUICK)
        .on_hover_change(|s: &mut AppState, inside, tx| {
            if inside {
                s.warm_library_friends();
            }
            tx.live_only();
        })
        .on_press(|s: &mut AppState| {
            s.warm_library_friends();
            s.library_filter_open = !s.library_filter_open;
        })
        .child(icon_filter(16.0, FG))
        .child(text("Filter").font(type_control()).color(FG));
    if filter_count > 0 {
        filter_btn = filter_btn.child(
            el().key("all-games-filter-count")
                .min_w(18.0)
                .h(18.0)
                .px(5.0)
                .radius(RADIUS_PILL)
                .center()
                .fill(FG)
                .child(
                    text(filter_count.to_string())
                        .font(type_small())
                        .color(PRIMARY_FG),
                ),
        );
    }

    let sort_btn = select_trigger(
        SelectTrigger::new("sort-cycle", "Sort library", s.sort.label())
            .open(s.open_dropdown == Some(OpenDropdown::LibrarySort))
            .gamepad_focus(s.input_mode == InputMode::Gamepad)
            .flat(true),
        |s: &mut AppState, _| s.toggle_dropdown(OpenDropdown::LibrarySort),
    );

    let more_btn = IconBtn::secondary(
        "all-games-more-btn",
        "More library options",
        icon_more_horiz(16.0, FG),
    )
    .expanded(s.library_more_open)
    .on_press(|s: &mut AppState| {
        let next = !s.library_more_open;
        s.library_add_open = false;
        s.library_more_open = next;
    });

    let add_btn = Btn::primary("all-games-add-btn", "Add")
        .icon(icon_plus(14.0, PRIMARY_FG))
        .expanded(s.library_add_open)
        .on_press(|s: &mut AppState| s.toggle_library_add());

    let head = row()
        .w_full()
        .pt(7.0)
        .px(PAGE_GUTTER)
        .pb(15.0)
        .gap(16.0)
        .center_y()
        .child(head_lead)
        .child(search_bar)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .justify_end()
                .gap(8.0)
                .center_y()
                .child(filter_btn)
                .child(sort_btn)
                .child(more_btn)
                .child(add_btn),
        );

    let chips_bar =
        if !s.library_show_hidden && (!s.filters.is_empty() || !parsed.understood.is_empty()) {
            let mut items: Vec<El> = Vec::new();
            for word in &parsed.understood {
                items.push(
                    row()
                        .h(28.0)
                        .px(10.0)
                        .gap(5.0)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(surface_card())
                        .border(1.0, glass_rim())
                        .child(icon_search(11.0, fg_muted()))
                        .child(text(word.clone()).font(type_small()).color(fg_muted())),
                );
            }
            for chip in &s.filters {
                let chip_rm = chip.clone();
                items.push(
                    row()
                        .key(format!("active-chip-{}", chip.key()))
                        .role("button")
                        .label(format!("Remove {}", chip.label()))
                        .focusable(true)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .press_scale(PRESS_SCALE)
                        .h(28.0)
                        .pl(12.0)
                        .pr(8.0)
                        .gap(6.0)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(FG)
                        .hover(primary_hover_fill())
                        .press(primary_press_fill())
                        .hover_motion(SPRING_QUICK, SPRING_BASE)
                        .motion(SPRING_QUICK)
                        .on_press(move |s: &mut AppState| {
                            s.filters.retain(|c| *c != chip_rm);
                            s.bump_library_revision();
                        })
                        .child(text(chip.label()).font(type_small()).color(PRIMARY_FG))
                        .child(icon_close(11.0, PRIMARY_FG)),
                );
            }
            if !s.filters.is_empty() {
                items.push(
                    Btn::secondary("active-chips-clear", "Clear")
                        .compact()
                        .on_press(|s: &mut AppState| {
                            s.filters.clear();
                            s.library_search.text.clear();
                            s.library_search.sync_invariants();
                            s.bump_library_revision();
                        }),
                );
            }
            Some(
                row()
                    .w_full()
                    .mt(-8.0)
                    .px(PAGE_GUTTER)
                    .pb(16.0)
                    .gap(6.0)
                    .flex_wrap()
                    .center_y()
                    .children(items),
            )
        } else {
            None
        };

    let shelf_head = row()
        .w_full()
        .h(37.0)
        .pt(5.0)
        .px(PAGE_GUTTER)
        .pb(5.0)
        .center_y()
        .child(text(heading).font(type_title()).color(FG).truncate());

    let visible_len = total_tiles.min(s.visible_limit);

    let grid = if visible_len == 0 {
        let note_text = shelf_note.unwrap_or("No games match").to_string();
        let mut actions = Vec::new();
        if found_count.is_some() {
            actions.push(Btn::secondary("reset-filters", "Clear search").on_press(
                |s: &mut AppState| {
                    s.filters.clear();
                    s.library_show_hidden = false;
                    s.library_search.text.clear();
                    s.library_search.sync_invariants();
                    s.bump_library_revision();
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
        let grid_vp = if s.lib.grid_width > 0.0 {
            s.lib.grid_width
        } else if s.chrome.top_bar_width > 0.0 {
            s.chrome.top_bar_width
        } else {
            1440.0
        };
        let (grid_cols, card_w, card_h) = all_grid_metrics(grid_vp);
        let mut folder_counter = 0usize;
        let rendered: Vec<El> = snap.view_tiles[..visible_len]
            .iter()
            .map(|tile| match tile {
                SnapshotTile::Folder(sf) => {
                    let idx = folder_counter;
                    folder_counter += 1;
                    let fv = FolderView {
                        id: sf.id.clone(),
                        name: sf.name.clone(),
                        color: sf.color,
                        sort: sf.sort.clone(),
                        art: sf.art.clone(),
                        games: sf
                            .game_indices
                            .iter()
                            .map(|&gi| s.games[gi].clone())
                            .collect(),
                    };
                    folder_card(&fv, idx, card_w, card_h, s, scale)
                }
                SnapshotTile::Game(gi) => {
                    all_games_poster_tile(&s.games[*gi], card_w, card_h, s, scale)
                }
            })
            .collect();

        let mut iter = rendered.into_iter();
        let mut rows: Vec<El> = Vec::with_capacity(visible_len.div_ceil(grid_cols));
        loop {
            let chunk: Vec<El> = iter.by_ref().take(grid_cols).collect();
            if chunk.is_empty() {
                break;
            }
            rows.push(row().w_full().gap(ALL_GRID_GAP).children(chunk));
        }
        col()
            .w_full()
            .pt(8.0)
            .px(PAGE_GUTTER)
            .gap(ALL_GRID_GAP)
            .children(rows)
    };

    let mut page = col()
        .key("library-all-games")
        .w_full()
        .fill(BG)
        .pt(70.0)
        .pb(if s.lib.selecting { 96.0 } else { 48.0 })
        .on_layout(|s: &mut AppState, rect| {
            if (s.lib.grid_width - rect[2]).abs() > 1.0 {
                s.lib.grid_width = rect[2];
            }
        })
        .child(head)
        .children(chips_bar)
        .children(
            library_refresh_notice(s, false, false)
                .map(|n| el().w_full().px(PAGE_GUTTER).pb(10.0).child(n)),
        )
        .child(shelf_head)
        .child(grid);

    if total_tiles > s.visible_limit {
        let remaining = total_tiles - s.visible_limit;
        page = page.child(
            row().w_full().justify_center().pt(16.0).child(
                Btn::secondary(
                    "load-more-games",
                    format!("Show more ({remaining} remaining)"),
                )
                .aria_label("Show more games")
                .on_press(|s: &mut AppState| s.visible_limit += 96),
            ),
        );
    }

    attach_portable_file_drop(page, s)
}

pub fn view(s: &AppState, scale: f32) -> El {
    if s.library_all_games || s.library_show_hidden {
        view_all_games(s, scale)
    } else {
        view_home_deck(s, scale)
    }
}

#[cfg(test)]
mod tests {
    use crate::shell;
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

            run.act("glide nav pill to Store", |rt| Run::tap(rt, "nav-store"));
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

        rt.update(|s, _| s.capture_menu_open = true);
        rt.frame(2.0 / 60.0);
        let frame0_shapes = rt.liquid_glass_frame().shapes.len();
        assert!(
            frame0_shapes > deck_shapes,
            "Captures popover must render Liquid Glass on frame 0 (deck={deck_shapes}, frame0={frame0_shapes})"
        );
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        let cap_shapes = rt.liquid_glass_frame().shapes.len();
        assert!(
            cap_shapes <= exo_kit::EXO_MAX_BACKDROP_BLURS,
            "Captures popover exceeded EXO_MAX_BACKDROP_BLURS: {cap_shapes}"
        );

        let (btn_rect, _) = rt
            .presented("top-capture-btn")
            .expect("top-capture-btn presented");
        let (menu_rect, _) = rt
            .presented("capture-popover-menu")
            .expect("capture-popover-menu presented");
        assert!(
            (menu_rect[1] - 48.0).abs() <= 1.0,
            "expected captures popover y=48.0, got {}",
            menu_rect[1]
        );
        let btn_right = btn_rect[0] + btn_rect[2];
        let menu_right = menu_rect[0] + menu_rect[2];
        assert!(
            (menu_right - btn_right).abs() <= 1.0,
            "expected captures popover right ({menu_right}) aligned to capture button right ({btn_right})"
        );
    }

    #[test]
    fn wp2_folders_select_bar_gifts_and_empty_error_render_within_blur_cap() {
        let mut state = AppState::with_demo_games();
        state.library_all_games = true;
        let g0 = state.games[0].id.clone();
        let g1 = state.games[1].id.clone();
        let g2 = state.games[2].id.clone();
        state.settings.library_folders = vec![
            exo_rpc::LibraryFolder {
                id: "f1".into(),
                name: "Favorites".into(),
                color: Some("blue".into()),
                sort: Some("folder".into()),
                art: None,
                games: vec![g0, g1],
            },
            exo_rpc::LibraryFolder {
                id: "f2".into(),
                name: "Co-op".into(),
                color: Some("green".into()),
                sort: Some("folder".into()),
                art: None,
                games: vec![g2],
            },
        ];
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("tile-folder:f1").is_some());
        assert!(rt.presented("tile-folder:f2").is_some());
        let glass_draws = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
            .count();
        assert!(
            glass_draws <= 6,
            "Library with folders: {glass_draws} Liquid Glass draws, bound 6"
        );

        rt.update(|s, _| s.open_folder_panel("f1", false));
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        assert!(rt.presented("folder-panel").is_some());

        rt.update(|s, _| {
            s.close_folder_panel();
            s.open_new_folder_sheet(vec![]);
        });
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(rt.presented("folder-sheet-dialog").is_some());

        rt.update(|s, _| {
            s.lib.folder_sheet = None;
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
            s.lib.gifts = vec![exo_rpc::StoreGift {
                store: "steam".into(),
                id: "g1".into(),
                title: "Hades II".into(),
                sender: Some("Alex".into()),
                ..Default::default()
            }];
            s.lib.gifts_open = true;
        });
        rt.settle_all();
        rt.frame(5.0 / 60.0);
        assert!(rt.presented("home-gifts-pill").is_some());
        assert!(rt.presented("gifts-popover-panel").is_some());

        rt.update(|s, _| {
            s.lib.gifts_open = false;
            s.games.clear();
            s.lib.library_error = Some("Host offline".into());
        });
        rt.settle_all();
        rt.frame(6.0 / 60.0);
        assert!(rt.presented("library-error-state").is_some());
    }

    #[test]
    fn all_grid_metrics_scales_across_viewports_without_overflow() {
        for (vp, min_cols, max_cols) in [
            (1280.0, 6, 8),
            (1440.0, 7, 9),
            (1920.0, 11, 11),
            (2560.0, 12, 12),
            (3840.0, 12, 12),
        ] {
            let (cols, w, h) = super::all_grid_metrics(vp);
            assert!(cols >= min_cols && cols <= max_cols, "vp={vp} cols={cols}");
            let row_w = cols as f32 * w
                + (cols - 1) as f32 * super::ALL_GRID_GAP
                + exo_kit::PAGE_GUTTER * 2.0;
            assert!(
                row_w <= vp + 0.5,
                "vp={vp} row_w={row_w} overflows viewport"
            );
            assert!((h - w * 1.5).abs() < 0.01);
        }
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
                        && inst.rect[1] <= exo_kit::TITLEBAR_HEIGHT + 1.0
                        && inst.rect[2] >= 1919.0
                        && inst.rect[1] + inst.rect[3] >= 1079.0
                        && inst.fill[3] >= min_alpha
                        && inst.fill[3] <= 0.75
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

        rt.update(|s, _| s.open_captures(None));
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("room-library").is_some());
        assert!(rt.presented("top-bar-scrim").is_none());
        assert_tiles_under_scrim(&rt, "captures-frame0", 0.01);
        settle_overlay(&mut rt);
        assert_tiles_under_scrim(&rt, "captures-settled", 0.5);

        rt.update(|s, tx| {
            s.close_captures();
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
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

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
        let g2 = state.games[2].id.clone();
        state.games[2].installed = false;
        state.lib.gifts = vec![exo_rpc::StoreGift {
            store: "steam".into(),
            id: "gift-1".into(),
            title: "Hades II".into(),
            sender: Some("Alex".into()),
            ..Default::default()
        }];
        let gift_k = crate::library_state::gift_key(&state.lib.gifts[0]);

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("1 Gift") && n.is_expanded() == Some(false)),
            "gifts pill must expose expanded=false when closed"
        );

        rt.update(|s, _| {
            s.lib.gifts_open = true;
            s.lib.gifts_busy.insert(gift_k.clone());
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes.iter().any(|(_, n)| {
                format!("{:?}", n.role()) == "Dialog" && n.label() == Some("Gifts waiting")
            }),
            "gifts popover must expose dialog role and label"
        );
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| n.label() == Some("1 Gift") && n.is_expanded() == Some(false)),
            "gifts pill must not remain expanded=false while gifts popover is open"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Decline") && n.is_disabled()),
            "gift decline button must be disabled while busy"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Accepting…") && n.is_disabled() && n.is_busy()),
            "gift accept button must be disabled and busy while busy"
        );

        let (dx, dy) = rt
            .find(&format!("gift-decline-{gift_k}"))
            .expect("gift decline button");
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(4.0 / 60.0);
        assert!(
            rt.state.armed_confirm.is_none(),
            "disabled gift decline button must not arm confirm"
        );

        rt.update(|s, _| {
            s.lib.gifts_open = false;
            s.library_all_games = true;
            s.library_filter_open = true;
            s.filters.push(crate::state::LibraryChip::Installed);
            s.library_search = rune::TextEdit::new("cyber");
        });
        rt.frame(5.0 / 60.0);
        rt.settle_all();
        rt.frame(6.0 / 60.0);

        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes.iter().any(|(_, n)| {
                format!("{:?}", n.role()) == "Dialog" && n.label() == Some("Filter games")
            }),
            "filter overlay must expose dialog role and label"
        );
        assert!(
            tree.nodes.iter().any(|(_, n)| {
                format!("{:?}", n.role()) == "Button" && n.label() == Some("Clear all")
            }),
            "Clear all must have role button, not option"
        );

        rt.update(|s, _| {
            s.library_filter_open = false;
        });
        rt.frame(6.5 / 60.0);
        rt.settle_all();
        rt.frame(6.75 / 60.0);
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Search your games")),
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
            s.filters.clear();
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
            Some("Hid 1 game"),
            "singular hide notice must say 1 game"
        );

        rt.update(|s, _| {
            s.settings.hidden_games.clear();
            s.settings.library_folders.push(exo_rpc::LibraryFolder {
                id: "f1".into(),
                name: "Favorites".into(),
                color: Some("blue".into()),
                sort: Some("folder".into()),
                art: None,
                games: vec![g0.clone(), g2.clone()],
            });
            s.open_folder_panel("f1", false);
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
            "Escape with context menu open must let context menu close before folder panel"
        );
        assert!(rt.state.lib.open_folder_id.is_some());

        rt.update(|s, _| {
            s.close_context_menu();
            s.close_folder_panel();
            s.open_new_folder_sheet(vec![g0.clone()]);
            let fid = s.lib.folder_sheet.as_ref().unwrap().id.clone();
            s.land_folder_cropper_image(fid, Ok((200, 200, vec![128; 200 * 200 * 4])));
        });
        rt.frame(10.0 / 60.0);
        let initial_x = rt.state.lib.folder_cropper.as_ref().unwrap().crop_x;
        let mut handled_unfocused = false;
        rt.update(|s, tx| {
            handled_unfocused = crate::library_state::handle_library_key(
                s,
                &rune::KeyEvent {
                    key: rune::Key::Right,
                    mods: rune::Mods::default(),
                },
                tx,
            );
        });
        assert!(!handled_unfocused);
        assert!(
            (rt.state.lib.folder_cropper.as_ref().unwrap().crop_x - initial_x).abs() < 0.01,
            "arrow keys must not pan cropper when crop stage does not have focus"
        );

        rt.update(|s, _| {
            s.lib.folder_cropper.as_mut().unwrap().busy = true;
        });
        rt.frame(11.0 / 60.0);
        let mut handled_busy_esc = false;
        rt.update(|s, tx| {
            handled_busy_esc = crate::library_state::handle_library_key(
                s,
                &rune::KeyEvent {
                    key: rune::Key::Escape,
                    mods: rune::Mods::default(),
                },
                tx,
            );
        });
        assert!(handled_busy_esc);
        assert!(
            rt.state.lib.folder_cropper.is_some(),
            "Escape must not close folder cropper while busy"
        );
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_library_game_proof() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use exo_rpc::{GameVariant, LibraryFolder, StoreGift, remote_art};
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
                    let dx = tx - 0.65;
                    let dy = ty - 0.34;
                    let glow = (1.0 - (dx * dx + dy * dy).sqrt() * 1.8).clamp(0.0, 1.0);
                    let r = c0[0] as f32 * (1.0 - ty)
                        + c1[0] as f32 * ty
                        + accent[0] as f32 * glow * 0.6
                        + diag * 14.0;
                    let g = c0[1] as f32 * (1.0 - ty)
                        + c1[1] as f32 * ty
                        + accent[1] as f32 * glow * 0.6
                        + diag * 12.0;
                    let b = c0[2] as f32 * (1.0 - ty)
                        + c1[2] as f32 * ty
                        + accent[2] as f32 * glow * 0.6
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

        let palettes: [([u8; 3], [u8; 3], [u8; 3]); 6] = [
            ([34, 48, 86], [14, 20, 36], [240, 125, 65]),
            ([54, 28, 72], [18, 12, 28], [200, 105, 245]),
            ([24, 68, 64], [10, 26, 28], [75, 225, 180]),
            ([76, 36, 28], [26, 14, 16], [250, 185, 65]),
            ([28, 52, 88], [12, 20, 36], [85, 195, 255]),
            ([62, 48, 26], [24, 18, 12], [235, 200, 95]),
        ];

        let base_state = || {
            let cache = ImageCache::with_budget(std::sync::Arc::new(|| {}), 256 << 20);
            let mut s = AppState::with_demo_games();
            for (i, g) in s.games.iter_mut().enumerate() {
                let (c0, c1, ac) = palettes[i % palettes.len()];
                let cover_url =
                    format!("https://shared.fastly.steamstatic.com/proof_lib_cov_{i}.jpg");
                let hero_url =
                    format!("https://shared.fastly.steamstatic.com/proof_lib_hero_{i}.jpg");
                g.cover_url = Some(cover_url.clone());
                g.hero_url = Some(hero_url.clone());
                if i >= 3 {
                    g.installed = false;
                }
                let cov = make_art(&cache, 300, 450, c0, c1, ac);
                let hero = make_art(&cache, 960, 540, c0, c1, ac);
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
                let hdim = bucket_dim(1920.0);
                let hkey = format!(
                    "rem:{}@{hdim:.0}",
                    remote_art::canonical_cache_key(&hero_url)
                );
                s.images
                    .borrow_mut()
                    .insert(hkey, Some(hero), CacheRoom::Library, hdim, 1.0);
            }
            let g0 = s.games[0].id.clone();
            let g1 = s.games[1].id.clone();
            let g2 = s.games[2].id.clone();
            s.settings.library_folders = vec![LibraryFolder {
                id: "f1".into(),
                name: "Favorites".into(),
                color: Some("blue".into()),
                sort: Some("folder".into()),
                art: None,
                games: vec![g0, g1, g2],
            }];
            s.lib.gifts = vec![StoreGift {
                store: "steam".into(),
                id: "g1".into(),
                title: "Hades II".into(),
                sender: Some("Alex".into()),
                message: Some("Happy birthday! Let’s play tonight.".into()),
                ..Default::default()
            }];
            s.image_cache = Some(cache);
            s
        };

        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let mut capture = |name: String, mut state: AppState, (w, h): (u32, u32), scroll_y: f32| {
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
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            if scroll_y > 0.0 {
                rt.update(|_, tx| {
                    tx.scroll_to_instant("room-library", 0.0, scroll_y);
                });
            }
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);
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

        for size in [(1920u32, 1080u32), (1280u32, 800u32)] {
            let tag = format!("{}x{}", size.0, size.1);

            capture(format!("proof-lib-home-{tag}.png"), base_state(), size, 0.0);

            let mut all = base_state();
            all.library_all_games = true;
            capture(format!("proof-lib-all-games-{tag}.png"), all, size, 0.0);

            let mut filt = base_state();
            filt.library_all_games = true;
            filt.library_filter_open = true;
            filt.filters.push(crate::state::LibraryChip::Installed);
            capture(format!("proof-lib-filter-{tag}.png"), filt, size, 0.0);

            let mut fpanel = base_state();
            fpanel.library_all_games = true;
            fpanel.open_folder_panel("f1", false);
            capture(
                format!("proof-lib-folder-panel-{tag}.png"),
                fpanel,
                size,
                0.0,
            );

            let mut fsheet = base_state();
            fsheet.library_all_games = true;
            fsheet.open_edit_folder_sheet("f1");
            capture(
                format!("proof-lib-folder-sheet-{tag}.png"),
                fsheet,
                size,
                0.0,
            );

            let mut fcrop = base_state();
            fcrop.library_all_games = true;
            fcrop.open_edit_folder_sheet("f1");
            let fid = fcrop.lib.folder_sheet.as_ref().unwrap().id.clone();
            let mut crop_rgba = vec![0u8; 400 * 300 * 4];
            for y in 0..300u32 {
                for x in 0..400u32 {
                    let idx = ((y * 400 + x) * 4) as usize;
                    crop_rgba[idx] = (40 + (x * 180 / 400)) as u8;
                    crop_rgba[idx + 1] = (60 + (y * 140 / 300)) as u8;
                    crop_rgba[idx + 2] = 175;
                    crop_rgba[idx + 3] = 255;
                }
            }
            fcrop.land_folder_cropper_image(fid, Ok((400, 300, crop_rgba)));
            capture(
                format!("proof-lib-folder-cropper-{tag}.png"),
                fcrop,
                size,
                0.0,
            );

            let mut gifts = base_state();
            gifts.lib.gifts_open = true;
            capture(format!("proof-lib-gifts-{tag}.png"), gifts, size, 0.0);

            let mut pal = base_state();
            pal.palette_open = true;
            capture(format!("proof-lib-palette-{tag}.png"), pal, size, 0.0);

            let mut gp = base_state();
            gp.games[0].family_shared = true;
            gp.games[0].shared_by = Some("Alex".into());
            gp.games[0].last_played_utc = Some("2026-11-26T18:00:00Z".into());
            gp.games[0].variants = vec![
                GameVariant {
                    id: "demo:cyberpunk".into(),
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
            gp.open_game_page("demo:cyberpunk");
            capture(format!("proof-lib-game-top-{tag}.png"), gp, size, 0.0);

            let mut gp_props = base_state();
            gp_props.games[0].family_shared = true;
            gp_props.games[0].shared_by = Some("Alex".into());
            gp_props.open_game_page("demo:cyberpunk");
            gp_props.select_props_section(crate::game_actions::PropsSectionId::Files, 1);
            capture(
                format!("proof-lib-game-props-{tag}.png"),
                gp_props,
                size,
                420.0,
            );
        }
    }
}
