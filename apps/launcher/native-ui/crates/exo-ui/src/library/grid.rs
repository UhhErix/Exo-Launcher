use super::groups::{grouped_games, new_folder_draft_row};
use super::*;

pub(super) fn all_games_grid_pane(
    s: &AppState,
    snap: &crate::state::LibrarySnapshot,
    scale: f32,
    pane_w: f32,
) -> El {
    let gutter = room_gutter(pane_w);
    let usable = (pane_w - gutter * 2.0).clamp(240.0, scaled(GRID_MAX_W));
    let grid_gap = if usable >= 1400.0 { SPACE_24 } else { GRID_GAP };
    // Posters keep one size and a wider window shows more of them.
    let min_w = scaled(GRID_CARD_MIN_W);
    let cols =
        (((usable + grid_gap) / (min_w + grid_gap)).floor() as usize).clamp(2, GRID_MAX_COLS);
    let card_w = ((usable - grid_gap * (cols.saturating_sub(1) as f32)) / cols as f32).floor();
    let card_h = (card_w * 1.5).round();
    let total = snap.visible_tiles().len();
    let selecting = s.lib.selecting;
    let active_id = s.selected_game_id.as_deref();
    let grouped = s.lib.grouped && !selecting;
    let tools_w = scaled(GRID_TOOLS_W).min(usable * 0.45);
    let header = row()
        .w_full()
        .center_y()
        .gap(scaled(SPACE_12))
        .child(
            IconBtn::plain("all-games-close", "Back", icon_chevron_left(16.0, FG))
                .icon_size(16.0)
                .disabled(!crate::typecast::home_reachable(s))
                .on_press_tx(|s: &mut AppState, tx| {
                    if crate::typecast::home_reachable(s) {
                        s.leave_all_games(tx);
                    }
                }),
        )
        .children((usable > 680.0).then(|| {
            text(if s.library_show_hidden {
                "Hidden games"
            } else {
                "All games"
            })
            .role("heading")
            .font(exo_kit::type_page_title())
            .color(FG)
            .truncate()
        }))
        .child(
            text(total.to_string())
                .font(type_tabular(exo_kit::type_title()))
                .color(fg_secondary()),
        )
        .child(el().grow(1.0))
        .children((!selecting).then(|| {
            Btn::plain("all-games-groups", if grouped { "Grid" } else { "Groups" })
                .compact()
                .on_press(|s: &mut AppState| {
                    s.lib.grouped = !s.lib.grouped;
                    s.lib.focused_folder_id = None;
                    s.lib.drag.clear();
                })
        }))
        .child(library_refresh_control(s))
        .child(el().w(tools_w).child(collection_tools(s)));
    let header = col()
        .w_full()
        .gap(SPACE_12)
        .child(header)
        .child(filters::filter_row(s, snap, usable));
    if grouped || total == 0 {
        let model = build_list_model(s, snap);
        return col()
            .key("library-all-games-groups")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .pt(BAR_CLEAR)
            .px(back_inset(pane_w))
            .gap(SPACE_16)
            .child(header)
            .child(grouped_games(s, scale, model, active_id));
    }

    // Rune replaces a virtual row's estimate with its measured height.
    // Put the gap on the list so measured and unmounted rows agree.
    let row_count = total.div_ceil(cols);
    let caption = if card_w >= scaled(192.0) {
        exo_kit::type_panel_title()
    } else {
        type_control()
    };
    let row_h = card_h + SPACE_8 + caption.line_px() + SPACE_2 + CONTROL_H_COMPACT;
    let (build_tiles, order_version) = snap.grid_order();
    let key_tiles = Rc::clone(&build_tiles);
    let grid_rows = col()
        .key("library-all-games-rows")
        .w_full()
        .gap(SPACE_24)
        .growth(rune::GrowthSpec::default())
        .virtual_rows(
            row_count,
            row_h,
            move |s: &AppState, r: usize| {
                let start = r.saturating_mul(cols);
                match key_tiles.get(start).and_then(|&idx| s.games.get(idx)) {
                    Some(game) => Cow::Owned(format!("grid-row-{}", game.id)),
                    None => Cow::Borrowed("grid-row-empty"),
                }
            },
            move |s: &AppState, r: usize| {
                let start = r.saturating_mul(cols);
                let Some(chunk) = build_tiles.get(start..(start + cols).min(build_tiles.len()))
                else {
                    return el().h(row_h);
                };
                let mut r_el = row().w_full().gap(grid_gap).items_start();
                for &idx in chunk {
                    let game = &s.games[idx];
                    let picked = selecting && s.lib.picked.contains(&game.id);
                    let selected = if selecting {
                        picked
                    } else {
                        s.selected_game_id.as_deref() == Some(game.id.as_str())
                    };
                    let tile = cards::tile(s, game, (card_w, card_h), scale, caption, selected);
                    r_el = r_el.child(tile);
                }
                r_el
            },
        )
        .virtual_rows_version((order_version, cols))
        .virtual_row_heights(move |_: &AppState, _: usize| row_h);

    let draft_row = new_folder_draft_row(s);
    let inner = col()
        .key("library-all-games-grid")
        .w_full()
        .pt(BAR_CLEAR)
        .px(gutter)
        .pb(if selecting {
            SECTION_GAP + exo_kit::PENDING_BAR_H + SPACE_24
        } else {
            SECTION_GAP
        })
        .child(
            ContentColumn::new(GRID_MAX_W)
                .gap(Space::S24)
                .child(header)
                .children(
                    draft_row.map(|row| col().key("library-folder-draft").w_full().child(row)),
                )
                .child(grid_rows)
                .build(),
        );

    let scroll = col()
        .key("library-all-games-scroll")
        .on_mount({
            let y = s.chrome.library_grid_y.get();
            move |_: &mut AppState, tx| {
                tx.scroll_to_instant("library-all-games-scroll", 0.0, y);
                tx.live_only();
            }
        })
        .on_scroll_offset({
            let y = s.chrome.library_grid_y.clone();
            move |pos| y.set(pos.offset[1])
        })
        .w_full()
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(exo_kit::room_scroll_fade())
        .scroll_margin(if selecting {
            exo_kit::PENDING_BAR_H + SPACE_24
        } else {
            BAR_CLEAR
        })
        .child(inner)
        .exo_page_scroll_bar();

    el().key("library-detail-pane")
        .role("region")
        .label(format!("All games, {total}"))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .clip_rounded(0.0)
        .child(scroll)
}
