use crate::folders::folder_card_snapshot;
use crate::gifts::gifts_pill;
use crate::library_state::{
    GameHold, LibraryDragPayload, format_bytes_short, format_playtime_short, is_installing_game,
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
    focus_ring_color, glass_icon_circle_opt, glass_panel_fill, glass_plate_fill, glass_rim,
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
const ALL_GRID_GAP: f32 = 14.0;
const COVER_OVERSCAN: f32 = 0.0175;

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
    cover_surface_inner(
        game,
        s,
        scale,
        size,
        dim_uninstalled,
        load_cover,
        inactive_scrim,
        false,
    )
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
        .clip_rounded(RADIUS_CARD);

    let cover = if load_cover {
        s.cover_image_sized(game, w.max(h), scale)
    } else {
        None
    };

    if dim {
        art = art.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(surface_card()),
        );
    }

    let has_cover_img = cover.as_ref().is_some_and(|img| img.is_ready());
    if let Some(img) = cover.filter(|img| img.is_ready()) {
        let mut picture = cover_picture(img.pixels(), w, h);
        if dim {
            picture = picture.saturate(0.65).opacity(0.62);
        }
        art = art.child(picture);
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
        let mut fallback_caption = col()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .px(12.0)
            .py(12.0)
            .justify_end()
            .inert()
            .child(
                text(game.title.clone())
                    .font(type_section())
                    .color(FG)
                    .w_full()
                    .wrap(),
            );
        if fade_caption_on_hover {
            fallback_caption = fallback_caption
                .key(format!("tile-caption-{}", game.id))
                .group_opacity(1.0, 0.0);
        }
        art = art.child(grad).child(fallback_caption);
    }

    if dim && has_cover_img {
        let mut dim_caption = col()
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
            );
        if fade_caption_on_hover {
            dim_caption = dim_caption
                .key(format!("tile-caption-{}", game.id))
                .group_opacity(1.0, 0.0);
        }
        art = art.child(dim_caption);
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

fn hover_veil(ring: bool) -> El {
    let veil = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(RADIUS_CARD)
        .continuous_corners()
        .fill(hover_fill())
        .group_opacity(0.0, 1.0)
        .inert();
    if ring {
        veil.outline(1.0, 2.0, FG.alpha(0.18))
    } else {
        veil
    }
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
        .label(if active {
            format!("Open {}", game.title)
        } else {
            format!("Select {}", game.title)
        })
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .hover_group()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .size(DECK_CARD_W, DECK_CARD_H)
        .radius(RADIUS_CARD)
        .continuous_corners()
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
        .child(art)
        .child(hover_veil(!active && !game.is_running));

    if active {
        card = card.outline(1.0, 2.0, FG.alpha(0.35));
    } else if game.is_running {
        card = card.outline(1.5, 2.0, good().alpha(0.82));
    }
    card = card.focus_ring(2.5, 4.0, FG);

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
                Btn::secondary("library-filter-clear", "Clear filters")
                    .compact()
                    .on_press(|s: &mut AppState| {
                        s.filters.clear();
                        s.bump_library_revision();
                    }),
            ),
        );
    }
    let panel = exo_kit::apply_glass_over(
        col()
            .key("library-filter-pop")
            .role("dialog")
            .label("Filter games")
            .w(420.0)
            .radius(RADIUS_CARD)
            .continuous_corners()
            .clip_rounded(RADIUS_CARD)
            .hit()
            .cursor(Cursor::Default)
            .transition(popover_transition_for(Side::Bottom, Align::End))
            .focus_group()
            .focus_return("all-games-filter")
            .anchored_fit("all-games-filter", Side::Bottom, Align::End, 4.0)
            .pt(4.0)
            .px(12.0)
            .pb(14.0)
            .gap(2.0)
            .children(sections),
        ExoGlass::Popover,
        exo_kit::GlassBackdrop::Black,
    )
    .raise();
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
    let show_plate = !ctx_targeted && transfer.is_none();
    let art = cover_surface_inner(
        game,
        s,
        scale,
        [card_w, card_h],
        !ctx_targeted,
        true,
        false,
        show_plate,
    )
    .matched(flight_id.clone())
    .motion(SPRING_FLIGHT);

    let mut tile = el()
        .key(hover_key)
        .role("button")
        .label(game.title.clone())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .hover_group()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(card_w, card_h)
        .radius(RADIUS_CARD)
        .continuous_corners()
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
        .child(art)
        .child(hover_veil(selecting || !game.is_running));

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
    tile = tile.focus_ring(2.5, 4.0, FG);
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
        if over_art && crate::shell::top_bar_over_media(s) {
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
                .glass(over_art && crate::shell::top_bar_over_media(s))
                .on_press(|s: &mut AppState| s.retry_library_load()),
        ));
    }
    if s.lib.refresh_error.is_some() && !s.lib.refresh_all_active {
        return Some(build_banner(
            "library-refresh-error-banner",
            "Unable to refresh the library. Check your connection and try again.",
            Btn::secondary("library-retry-refresh", "Try again")
                .glass(over_art && crate::shell::top_bar_over_media(s))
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
            .w_full()
            .h_full()
            .pt(70.0)
            .center()
            .gap(12.0)
            .fill(BG)
            .child(spinner("library-loading-spinner", 20.0, FG))
            .child(text("Loading games…").font(type_body()).color(fg_muted()));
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
            "Starting game…".to_string()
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
                .label("Starting game…")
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
                .child(
                    text("Starting game…")
                        .font(type_section())
                        .color(PRIMARY_FG),
                )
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

        let hero_glass = crate::shell::top_bar_over_media(s);
        let more_btn = glass_icon_circle_opt(
            "home-game-details",
            "Open game details",
            40.0,
            icon_more_horiz(16.0, FG),
            hero_glass,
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

    let hero_glass = crate::shell::top_bar_over_media(s);
    let inline_search = if s.library_search_open || !s.library_search.text.is_empty() {
        exo_kit::apply_glass_over(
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
                        .label("Search library")
                        .grow(1.0)
                        .min_w(0.0)
                        .single_line()
                        .color(FG)
                        .placeholder("Search library", FG.alpha(0.78))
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
            exo_kit::GlassBackdrop::from_media(hero_glass),
        )
    } else {
        glass_icon_circle_opt(
            "home-search-btn",
            "Search library",
            34.0,
            icon_search(15.0, FG),
            hero_glass,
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
            glass_icon_circle_opt(
                "home-all-games-btn",
                "Show all games",
                34.0,
                icon_grid(15.0, FG),
                hero_glass,
            )
            .on_press(|s: &mut AppState| {
                s.library_all_games = true;
                s.library_more_open = false;
                s.library_add_open = false;
                s.lib.gifts_open = false;
            }),
        )
        .child(
            glass_icon_circle_opt(
                "home-more-btn",
                "Open library options",
                34.0,
                icon_more_horiz(15.0, FG),
                hero_glass,
            )
            .on_press(|s: &mut AppState| {
                let next = !s.library_more_open;
                s.library_add_open = false;
                s.lib.gifts_open = false;
                s.library_more_open = next;
            }),
        )
        .child(
            glass_icon_circle_opt(
                "home-add-btn",
                "Add game or folder",
                34.0,
                icon_plus(15.0, FG),
                hero_glass,
            )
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
                    glass_icon_circle_opt(
                        "deck-prev",
                        "Show previous games",
                        34.0,
                        icon_chevron_left(16.0, FG),
                        hero_glass,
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
                    glass_icon_circle_opt(
                        "deck-next",
                        "Show next games",
                        34.0,
                        icon_chevron_right(16.0, FG),
                        hero_glass,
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
            "No games in Library".to_string()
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

    let back_btn = Btn::secondary("all-games-back", "Back to Library")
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
                "Search library",
            )
            .placeholder("Search library")
            .clear_key("all-games-search-clear")
            .clear_label("Clear search")
            .on_edit_with_key(
                |s: &mut AppState| &mut s.library_search,
                |s: &mut AppState, ev, tx| {
                    if ev.key == rune::Key::Escape && ev.mods == rune::Mods::default() {
                        if !s.library_search.text.is_empty() {
                            s.library_search.text.clear();
                            s.library_search.sync_invariants();
                            tx.focus("all-games-search-input", false);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                },
            ),
        );

    let filter_count = s.filters.len();
    let filter_aria = if filter_count > 0 {
        format!("Filter library ({filter_count})")
    } else {
        "Filter library".to_string()
    };

    let mut filter_btn = row()
        .key("all-games-filter")
        .role("button")
        .label(filter_aria)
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
                        .font(type_small().features("'tnum' 1"))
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
        "Open library options",
        icon_more_horiz(16.0, FG),
    )
    .on_press(|s: &mut AppState| {
        let next = !s.library_more_open;
        s.library_add_open = false;
        s.library_more_open = next;
    });

    let add_btn = Btn::primary("all-games-add-btn", "Add game or folder")
        .icon(icon_plus(14.0, PRIMARY_FG))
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
                    Btn::secondary("active-chips-clear", "Clear search and filters")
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
            actions.push(
                Btn::secondary("reset-filters", "Clear search and filters").on_press(
                    |s: &mut AppState| {
                        s.filters.clear();
                        s.library_show_hidden = false;
                        s.library_search.text.clear();
                        s.library_search.sync_invariants();
                        s.bump_library_revision();
                    },
                ),
            );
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
        let (grid_cols, card_w, _) = all_grid_metrics(grid_vp);
        let (card_w, card_h) = whole_px_tile(card_w, scale);
        let row_count = visible_len.div_ceil(grid_cols);
        let snap_k = Rc::clone(&snap);
        let snap_b = Rc::clone(&snap);
        col()
            .key("all-games-virtual-grid")
            .w_full()
            .pt(8.0)
            .px(PAGE_GUTTER)
            .gap(ALL_GRID_GAP)
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                row_count,
                card_h,
                move |_s: &AppState, r| {
                    let start = r * grid_cols;
                    match snap_k.view_tiles.get(start) {
                        Some(SnapshotTile::Folder(sf)) => {
                            Cow::Owned(format!("ag-r{r}-f-{}", sf.id))
                        }
                        Some(SnapshotTile::Game(gi)) => Cow::Owned(format!("ag-r{r}-g-{gi}")),
                        None => Cow::Owned(format!("ag-r{r}")),
                    }
                },
                move |s: &AppState, r| {
                    let start = r * grid_cols;
                    let end = (start + grid_cols).min(visible_len);
                    let mut children = Vec::with_capacity(end.saturating_sub(start));
                    for (ti, tile) in snap_b.view_tiles[start..end].iter().enumerate() {
                        let tile_idx = start + ti;
                        match tile {
                            SnapshotTile::Folder(sf) => {
                                children.push(folder_card_snapshot(
                                    sf, tile_idx, card_w, card_h, s, scale,
                                ));
                            }
                            SnapshotTile::Game(gi) => {
                                if let Some(g) = s.games.get(*gi) {
                                    children
                                        .push(all_games_poster_tile(g, card_w, card_h, s, scale));
                                }
                            }
                        }
                    }
                    row().w_full().gap(ALL_GRID_GAP).children(children)
                },
            )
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
        for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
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
                el().size(260.0, 370.0)
                    .child(el().absolute(8.0, 8.0).child(super::cover_surface(
                        &s.games[0],
                        s,
                        1.0,
                        [super::DECK_CARD_W, super::DECK_CARD_H],
                        false,
                        true,
                        false,
                    )))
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
            let half = [
                super::DECK_CARD_W * scale / 2.0,
                super::DECK_CARD_H * scale / 2.0,
            ];
            let r = exo_kit::RADIUS_CARD * scale;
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
            let (cw, ch) = (
                (super::DECK_CARD_W * scale) as u32,
                (super::DECK_CARD_H * scale) as u32,
            );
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
                let (_, w, _) = super::all_grid_metrics(vp);
                for base in [w, super::ALL_CARD_W] {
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
                .any(|(_, n)| n.label() == Some("Show 1 gift") && n.is_expanded() == Some(false)),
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
                .any(|(_, n)| n.label() == Some("Show 1 gift") && n.is_expanded() == Some(false)),
            "gifts pill must not remain expanded=false while gifts popover is open"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Decline gift") && n.is_disabled()),
            "gift decline button must be disabled while busy"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Accepting gift…")
                    && n.is_disabled()
                    && n.is_busy()),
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
                format!("{:?}", n.role()) == "Button" && n.label() == Some("Clear filters")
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
            Some("1 game hidden"),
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
        use crate::devices_audio::AudioEqUiState;
        use crate::discord_state::DiscordState;
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::media_state::{MusicNav, MusicRoomState, MusicService};
        use crate::state::Room;
        use exo_kit::{
            BG, Btn, Chip, ContextMenuSpec, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn,
            ListRow, MenuAnchor, MenuEntry, MenuItem, PRIMARY_FG, RADIUS_PANEL, SelectMenuSpec,
            SelectOption, SelectTrigger, chip_row, context_menu_layers, focus_ring_color,
            icon_check, icon_close, icon_play, icon_refresh, icon_settings, icon_sliders,
            list_card, nav_tab, page_card, page_frame, select_menu_layers, select_trigger,
            switch_pill_keyed,
        };
        use exo_rpc::{
            CaptureItem, LibraryFolder, MusicPlayback, PlayerAlbumRef, PlayerArtist, PlayerCard,
            PlayerSection, PlayerTrack, remote_art,
        };
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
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
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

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
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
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
            let rows_card = list_card(
                Some("Kit list rows"),
                Some(Btn::secondary("kh-list-act", "Rescan").compact().build()),
                vec![
                    clickable_row(
                        "kh-row-first",
                        "First row in list_card",
                        "Check corner clipping and edge insets on hover",
                        Some(switch_pill_keyed("kh-sw-1", "First toggle", true)),
                    ),
                    clickable_row(
                        "kh-row-mid",
                        "Middle row with control",
                        "Hovering the row should not collide with controls",
                        Some(Btn::secondary("kh-mid-btn", "Configure").compact().build()),
                    ),
                    clickable_row(
                        "kh-row-last",
                        "Last row in list_card",
                        "Bottom corners must never be clipped or touch border",
                        Some(switch_pill_keyed("kh-sw-3", "Last toggle", false)),
                    ),
                ],
            )
            .key("kh-list-card");

            let chips_card = list_card(
                Some("Chips inside clipped card"),
                None,
                vec![
                    ListRow::new("Filter chips")
                        .key("kh-chips-row")
                        .build_stacked(chip_row([
                            Chip::new("kh-chip-active", "Active chip", true).build(),
                            Chip::new("kh-chip-idle", "Idle chip", false).build(),
                            Chip::new("kh-chip-icon", "With icon", false)
                                .icon(icon_check(13.0, FG))
                                .build(),
                        ])),
                ],
            );

            let actions_card = page_card(
                Some("Page card action & controls"),
                Some(
                    row()
                        .gap(8.0)
                        .child(Btn::secondary("kh-card-sec", "Secondary").compact().build())
                        .child(Btn::primary("kh-card-pri", "Primary").compact().build()),
                ),
            )
            .child(
                row()
                    .gap(10.0)
                    .center_y()
                    .flex_wrap()
                    .child(Btn::primary("kh-btn-pri", "Primary action").build())
                    .child(Btn::secondary("kh-btn-sec", "Secondary action").build())
                    .child(Btn::danger("kh-btn-dng", "Danger action").build())
                    .child(Btn::quiet("kh-btn-quiet", "Quiet action").build())
                    .child(
                        IconBtn::secondary("kh-icon-sec", "Refresh", icon_refresh(14.0, FG))
                            .build(),
                    )
                    .child(IconBtn::quiet("kh-icon-quiet", "Close", icon_close(14.0, FG)).build())
                    .child(
                        IconBtn::primary("kh-icon-pri", "Play", icon_play(14.0, PRIMARY_FG))
                            .build(),
                    )
                    .child(nav_tab(
                        "kh-tab-on",
                        "Library",
                        true,
                        icon_settings(14.0, PRIMARY_FG),
                    ))
                    .child(nav_tab(
                        "kh-tab-off",
                        "Store",
                        false,
                        icon_sliders(14.0, FG),
                    ))
                    .child(
                        Btn::secondary("kh-menu-trigger", "Open menu")
                            .compact()
                            .build(),
                    )
                    .child(select_trigger(
                        SelectTrigger::new("kh-select-trigger", "Sort", "Recent")
                            .flat(true)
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
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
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
            let g0 = s.games[0].id.clone();
            let g2 = s.games[2].id.clone();
            s.settings.library_folders = vec![LibraryFolder {
                id: "f1".into(),
                name: "Favorites".into(),
                color: Some("blue".into()),
                sort: Some("folder".into()),
                art: None,
                games: vec![g0, g2],
            }];
            s.image_cache = Some(cache);
            s
        };

        let store_state = || {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Store);
            if let Some(ref mut home) = s.store_home {
                let base = home.hero[0].clone();
                while home.hero.len() < 5 {
                    let mut extra = base.clone();
                    extra.app_id = format!("{}-{}", base.app_id, home.hero.len());
                    extra.name = format!("Featured Game {}", home.hero.len() + 1);
                    home.hero.push(extra);
                }
                if let Some(shelf) = home.shelves.first_mut() {
                    let item_base = shelf.items[0].clone();
                    while shelf.items.len() < 12 {
                        let mut extra = item_base.clone();
                        extra.app_id = format!("shelf-extra-{}", shelf.items.len());
                        extra.name = format!("Shelf Game {}", shelf.items.len() + 1);
                        shelf.items.push(extra);
                    }
                }
            }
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

        for size in [(1280u32, 800u32), (1920u32, 1080u32)] {
            let tag = format!("{}x{}", size.0, size.1);
            let _ = RADIUS_PANEL;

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
                .find(|g| {
                    g.installed
                        && !all_inst
                            .settings
                            .library_folders
                            .iter()
                            .any(|f| f.games.iter().any(|id| id == &g.id))
                })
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

            let mut all_folder = lib_state();
            all_folder.library_all_games = true;
            hover_and_save_app(
                &gpu,
                &mut renderer,
                all_folder,
                size,
                "tile-folder:f1",
                0.5,
                format!("15-lib-folder-{tag}.png"),
            );

            let mut all_filter = lib_state();
            all_filter.library_all_games = true;
            all_filter.library_filter_open = true;
            all_filter
                .filters
                .push(crate::state::LibraryChip::Installed);
            hover_and_save_app(
                &gpu,
                &mut renderer,
                all_filter,
                size,
                "library-filter-chip-installed",
                0.5,
                format!("16-lib-filter-chip-{tag}.png"),
            );

            let st_tile = store_state();
            let first_shelf_id = st_tile
                .store_home
                .as_ref()
                .and_then(|h| h.shelves.first())
                .map(|sh| format!("store-tile-shelf-{}-{}", sh.id, sh.items[0].app_id))
                .unwrap_or_default();
            hover_and_save_app(
                &gpu,
                &mut renderer,
                st_tile,
                size,
                &first_shelf_id,
                0.5,
                format!("17-store-tile-{tag}.png"),
            );
            hover_and_save_app(
                &gpu,
                &mut renderer,
                store_state(),
                size,
                "hero-dot-1",
                0.5,
                format!("18-store-hero-pick-{tag}.png"),
            );
            hover_and_save_app(
                &gpu,
                &mut renderer,
                store_state(),
                size,
                "shelf-next-0",
                0.5,
                format!("19-store-shelf-arrow-{tag}.png"),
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

            let mut dev_grid = AppState::with_demo_games();
            dev_grid.switch_room(Room::Devices);
            let dev_card_key = dev_grid
                .pc
                .devices
                .as_ref()
                .and_then(|d| d.devices.first())
                .map(|d| format!("dev-card-{}", d.id))
                .unwrap_or_else(|| "dev-card-dev:mouse".into());
            hover_and_save_app(
                &gpu,
                &mut renderer,
                dev_grid,
                size,
                &dev_card_key,
                0.5,
                format!("27-devices-card-{tag}.png"),
            );

            let mut dev_audio = AppState::with_demo_games();
            dev_audio.switch_room(Room::Devices);
            dev_audio.pc.selected_device_id = Some("dev:out".into());
            dev_audio.pc.audio_ui = AudioEqUiState::demo();
            dev_audio.pc.audio_ui.headphones_loading = false;
            dev_audio.pc.audio_ui.headphones_list = Some(vec![
                exo_rpc::EqHeadphone {
                    id: "sennheiser-hd-600".into(),
                    name: "Sennheiser HD 600".into(),
                    source: "oratory1990".into(),
                    form: "over-ear".into(),
                },
                exo_rpc::EqHeadphone {
                    id: "sennheiser-hd-660s2".into(),
                    name: "Sennheiser HD 660S2".into(),
                    source: "oratory1990".into(),
                    form: "over-ear".into(),
                },
            ]);
            dev_audio.pc.audio_ui.headphone_picker_open = true;
            dev_audio.pc.audio_ui.headphone_query = rune::TextEdit::new("hd");
            hover_and_save_app(
                &gpu,
                &mut renderer,
                dev_audio,
                size,
                "eq-hp-opt-sennheiser-hd-600",
                0.35,
                format!("28-devices-row-{tag}.png"),
            );

            let mut apps_s = AppState::with_demo_games();
            apps_s.switch_room(Room::Apps);
            apps_s.pc.apps_sub_tab = crate::pc_state::AppsSubTab::Startup;
            apps_s.pc.startup_list = Some(exo_rpc::StartupListReply {
                ok: true,
                message: None,
                items: vec![exo_rpc::StartupItem {
                    id: "task:bg1".into(),
                    name: "Background Helper".into(),
                    source: "task".into(),
                    enabled: true,
                    ..Default::default()
                }],
                removed: vec![],
                ..Default::default()
            });
            hover_and_save_app(
                &gpu,
                &mut renderer,
                apps_s,
                size,
                "startup-bg-toggle",
                0.35,
                format!("29-apps-row-{tag}.png"),
            );

            let mut ai_cell = AppState::with_demo_games();
            ai_cell.switch_room(Room::ExoAi);
            hover_and_save_app(
                &gpu,
                &mut renderer,
                ai_cell,
                size,
                "live-tile-gpu",
                0.5,
                format!("30-exoai-cell-{tag}.png"),
            );

            let mut ai_stage = AppState::with_demo_games();
            ai_stage.switch_room(Room::ExoAi);
            hover_and_save_app(
                &gpu,
                &mut renderer,
                ai_stage,
                size,
                "ai-run-again",
                0.5,
                format!("31-exoai-stage-{tag}.png"),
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
                "nav-store",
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

            let mut cap_s = AppState::with_demo_games();
            cap_s.media.captures_open = true;
            cap_s.media.capture_items = vec![CaptureItem {
                id: "cap-hov-1".into(),
                kind: "video".into(),
                game: "Counter-Strike 2".into(),
                name: "Ace clutch on Mirage".into(),
                created: "2026-11-24T19:15:00Z".into(),
                duration_ms: Some(24_000.0),
                favourite: true,
                ..Default::default()
            }];
            hover_and_save_app(
                &gpu,
                &mut renderer,
                cap_s,
                size,
                "cap-card-cap-hov-1",
                0.5,
                format!("36-captures-card-{tag}.png"),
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
            let cap = format!("tile-caption-{gid}");
            let plate = format!("tile-plate-{gid}");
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
        assert_eq!(
            visible_captions(&rt, &cover_uninstalled_id),
            vec![format!("tile-caption-{cover_uninstalled_id}")],
            "uninstalled tile with cover should show only normal caption at rest"
        );
        assert_eq!(
            visible_captions(&rt, &nocover_uninstalled_id),
            vec![format!("tile-caption-{nocover_uninstalled_id}")],
            "uninstalled tile without cover should show only fallback caption at rest"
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
                vec![format!("tile-plate-{gid}")],
                "while hovering {gid} only the hover caption plate should be presented visibly"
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

        let tree = rt.accessibility_tree();
        for label in [
            "Filter library",
            "Open library options",
            "Add game or folder",
        ] {
            let (_, node) = tree
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == rune::accesskit::Role::Button && n.label() == Some(label)
                })
                .unwrap_or_else(|| panic!("missing All games header button {label}"));
            assert!(
                node.supports_action(rune::accesskit::Action::Click),
                "{label} must support Click/Invoke"
            );
            assert!(
                node.is_expanded().is_none(),
                "{label} must not set expanded state that suppresses UIA InvokePattern"
            );
        }

        let mut s_home = AppState::with_demo_games();
        s_home.room = crate::state::Room::Library;
        s_home.library_all_games = false;
        let mut rt_home = Runtime::new(s_home, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt_home.frame(0.0);
        rt_home.settle_all();
        rt_home.frame(1.0 / 60.0);
        let home_tree = rt_home.accessibility_tree();
        for label in ["Open library options", "Add game or folder"] {
            let (_, node) = home_tree
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == rune::accesskit::Role::Button && n.label() == Some(label)
                })
                .unwrap_or_else(|| panic!("missing Library home button {label}"));
            assert!(node.supports_action(rune::accesskit::Action::Click));
            assert!(node.is_expanded().is_none());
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
}
