use super::drag::{DragRegionKind, library_row_drag, pinned_drag_key};
use super::model::{FolderSection, GroupKind, ListModel};
use super::*;

const ROW_PILL_H: f32 = 64.0;

const COMPACT_TITLES_BELOW: f32 = 1440.0;

const ROW_PAD: f32 = SPACE_16;
const FOLDER_INDENT: f32 = SPACE_24;
const THUMB: (f32, f32) = (32.0, 48.0);

fn row_note(s: &AppState, game: &Game) -> Option<String> {
    // A transfer is the page's and the top bar's to announce. The rail keeps
    // its quiet activity dot (drawn beside this row) and never repeats the
    // transfer in words or as a percentage: the subtitle stays ordinary
    // metadata, so one download is announced once.
    if let Some(label) = activity_label(s, game) {
        return Some(label.into());
    }
    // The row with the active transfer says nothing about it: the page and the
    // top bar announce the download once, and the quiet dot is the rail's only
    // mark. "Update available" is for a game actually waiting for one, never
    // for the transfer already applying it.
    if let Some(p) = active_transfer_for(s, game) {
        let phase = crate::game_actions::transfer_phase(p);
        if matches!(phase, "Verifying" | "Patching" | "Preparing") {
            return Some(phase.into());
        }
    } else if game.update_available && game.installed {
        return Some("Update available".into());
    }
    None
}

fn row_status(s: &AppState, game: &Game, kind: GroupKind) -> String {
    if let Some(note) = row_note(s, game) {
        return note;
    }
    let store = store_display_name(&game.store);
    if !game.installed {
        let size = |bytes| crate::game_actions::format_game_size(bytes, game.size_approximate);
        return match game.size_bytes.filter(|&b| b > 0) {
            Some(bytes) if !store.is_empty() => format!("{store}, {}", size(bytes)),
            Some(bytes) => size(bytes),
            None if !store.is_empty() => store,
            None => "Not installed".into(),
        };
    }
    let last = format_relative_last_played(game.last_played_utc.as_deref())
        .map(|when| format!("Played {}", lower_first(&when)));
    let hours = playtime_label(game.playtime_minutes, game.playtime_kind);
    let words = if kind == GroupKind::Continue {
        last.or(hours)
    } else {
        hours.or(last)
    };
    words.unwrap_or_else(|| {
        if store.is_empty() {
            "Ready to play".to_string()
        } else {
            store
        }
    })
}

struct RowContext {
    kind: GroupKind,
    folder_id: Option<String>,
}

const LEDGER_FROM: f32 = 1280.0;
const LEDGER_TRAIL: f32 = 96.0;
pub(super) const LEDGER: [(&str, f32, bool); 4] = [
    ("Store", 96.0, false),
    ("Played", 96.0, true),
    ("Last played", 120.0, true),
    ("Size", 88.0, true),
];

fn ledger(s: &AppState) -> bool {
    viewport(s).0 >= LEDGER_FROM
}

fn ledger_slot(key: String, (_, width, end): (&str, f32, bool)) -> El {
    let cell = row().key(key).w(width).min_w(width).center_y();
    if end { cell.justify_end() } else { cell }
}

fn ledger_cells(game: &Game, ink: rune::Color) -> Vec<El> {
    let played = playtime_label(game.playtime_minutes, game.playtime_kind)
        .map(|words| words.trim_end_matches(" played").to_owned());
    let words = [
        Some(store_display_name(&game.store)),
        played,
        format_relative_last_played(game.last_played_utc.as_deref()),
        game.size_bytes
            .filter(|&b| b > 0)
            .map(|bytes| crate::game_actions::format_game_size(bytes, game.size_approximate)),
    ];
    LEDGER
        .into_iter()
        .zip(words)
        .map(|(column, words)| {
            ledger_slot(format!("ledger-{}-{}", column.0, game.id), column).child(
                text(words.unwrap_or_default())
                    .font(type_tabular(type_detail()))
                    .color(ink)
                    .truncate(),
            )
        })
        .collect()
}

fn list_row_memo(
    s: &AppState,
    game: &Game,
    scale: f32,
    ctx: RowContext,
    active_id: Option<&str>,
    now_minute: i64,
) -> El {
    let (vw, _) = viewport(s);
    let selecting = s.lib.selecting;
    let picked = selecting && s.lib.picked.contains(&game.id);
    let ctx_targeted = matches!(
        s.context_menu.as_ref().map(|m| &m.target),
        Some(ContextMenuTarget::GameCard(cid)) if cid == &game.id
    );
    let active = if selecting {
        picked
    } else {
        active_id == Some(game.id.as_str())
    };
    let dragging_this = matches!(
        s.lib.drag.payload.as_ref(),
        Some(LibraryDragPayload::Game { id, .. }) if id == &game.id
    );
    let drop_top = matches!(
        &s.lib.drag.target,
        Some(LibraryDropTarget::PinnedAt { anchor, after: false }) if anchor.eq_ignore_ascii_case(&game.id)
    );
    let drop_bottom = matches!(
        &s.lib.drag.target,
        Some(LibraryDropTarget::PinnedAt { anchor, after: true }) if anchor.eq_ignore_ascii_case(&game.id)
    );
    let card = game;
    let source = card_source(s, card);
    let game = source.as_ref();
    let transfer = active_transfer_for(s, game);
    let queued = is_queued_game(s, game);
    let cover_img = library_cover(s, card, THUMB.0.max(THUMB.1), scale);
    let cover_sig = image_visual_sig(cover_img.as_ref());
    let ver = (
        (
            ctx.kind as u8,
            game_visual_hash(game, transfer, queued, paused_for_game(s, game)),
            active,
            selecting,
            picked,
            ctx_targeted,
            (vw >= COMPACT_TITLES_BELOW, vw >= LEDGER_FROM),
            cover_sig,
        ),
        (
            (
                s.game_answer(&game.id),
                s.answers.get_scoped("offline", &game.store),
                s.is_confirm_armed("gp-play-offline"),
                s.uninstalling(&game.id),
            ),
            s.launch_problem(&game.id, &game.store),
            dragging_this,
            drop_top,
            drop_bottom,
            ctx.folder_id.clone(),
            s.library_search.text.trim().is_empty(),
            s.library_show_hidden,
            scale.to_bits(),
            exo_kit::text_scale().to_bits(),
            now_minute,
        ),
    );
    let key = if ctx.kind == GroupKind::Pinned {
        pinned_drag_key(&card.id)
    } else {
        format!("row-{}-{}", ctx.kind.id(), card.id)
    };
    rune::memo(key, ver, || {
        list_row(
            s,
            card,
            game,
            scale,
            ctx,
            active_id,
            dragging_this,
            drop_top,
            drop_bottom,
            cover_img,
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn list_row(
    s: &AppState,
    card: &Game,
    game: &Game,
    scale: f32,
    ctx: RowContext,
    active_id: Option<&str>,
    dragging_this: bool,
    drop_top: bool,
    drop_bottom: bool,
    cover_img: Option<LibraryCover>,
) -> El {
    let (vw, _) = viewport(s);
    let selecting = s.lib.selecting;
    let picked = selecting && s.lib.picked.contains(&card.id);
    let ctx_targeted = matches!(
        s.context_menu.as_ref().map(|m| &m.target),
        Some(ContextMenuTarget::GameCard(cid)) if cid == &card.id
    );
    let active = if selecting {
        picked
    } else {
        active_id == Some(card.id.as_str())
    };
    let sub = if active {
        exo_kit::fg_quiet()
    } else {
        fg_secondary()
    };
    let key = format!("tile-{}", card.id);
    let transfer = active_transfer_for(s, game);
    let removing = s.uninstalling(&game.id);
    let trailing = if selecting {
        picked.then(|| icon_check(16.0, FG))
    } else if s.game_answer(&game.id).is_some()
        || s.launch_problem(&game.id, &game.store).is_some()
        || s.answers.get_scoped("offline", &game.store).is_some()
    {
        let gid = game.id.clone();
        let store = game.store.clone();
        let label = s
            .launch_problem(&gid, &store)
            .map_or(primary_verb(game), |p| p.0);
        let key = if active {
            "play-selected".to_owned()
        } else {
            format!("row-primary-{gid}")
        };
        Some(
            Btn::plain(
                key,
                if label == "Play offline" && s.is_confirm_armed("gp-play-offline") {
                    "Restart Steam offline?"
                } else {
                    label
                },
            )
            .answer(
                s.game_answer(&gid)
                    .or_else(|| s.answers.get_scoped("offline", &store)),
            )
            .busy(!removing && label == "Installing requirements")
            .disabled(removing)
            .on_press_tx(move |s: &mut AppState, tx| {
                if !s.address_launch_problem(&gid, &store, tx) {
                    launch_or_install(s, &gid)
                }
            }),
        )
    } else if transfer.is_some() {
        Some(transfer_badge(game))
    } else if active {
        let gid = game.id.clone();
        let ink = if removing { exo_kit::fg_tertiary() } else { FG };
        let icon = if game.installed && !game.update_available {
            icon_play(16.0, ink)
        } else {
            icon_download(16.0, ink)
        };
        let play_btn = row()
            .key("play-selected")
            .role("button")
            .label(format!("{} {}", primary_verb(game), game.title))
            .h(CONTROL_H)
            .gap(INLINE_GAP)
            .center_y()
            .radius(RADIUS_PILL)
            .hit()
            .focusable(!removing)
            .child(icon)
            .child(text(primary_verb(game)).font(type_control()).color(ink))
            .px(SPACE_8);
        if removing {
            Some(play_btn.disabled(true).cursor(Cursor::NotAllowed))
        } else {
            let (enter, exit) = hover_mark_anim();
            let play_btn = play_btn
                .cursor(Cursor::Pointer)
                .press_on_down()
                .press_color(FG.alpha(PRESSED_ALPHA))
                .hover_group_pointer()
                .hover_motion(enter, exit)
                .press_motion(enter, exit)
                .motion(MOTION_FAST)
                .hover(exo_kit::hover_fill())
                .on_press(move |s: &mut AppState| launch_or_install(s, &gid));
            Some(focus_rings(play_btn, RADIUS_PILL))
        }
    } else if !game.installed {
        Some(icon_download(16.0, FG))
    } else {
        None
    };

    let (id_press, id_double, id_ctx) = (card.id.clone(), card.id.clone(), card.id.clone());
    let press = move |s: &mut AppState, tx: &mut Tx| {
        s.input_mode = InputMode::Pointer;
        if s.lib.selecting {
            s.toggle_pick_game(&id_press, tx.mods().shift);
        } else {
            s.select_game_in_library(&id_press, Some(tx));
        }
    };
    let key_ctx = key.clone();
    let key_focus = key.clone();
    let (enter, exit) = hover_mark_anim();
    let sliding_pill = active && !selecting;
    let mut pill = row()
        .key(key)
        .role("button")
        .label(if selecting {
            format!("Pick {}", game.title)
        } else if active {
            format!("{}, selected", game.title)
        } else {
            format!("Select {}", game.title)
        })
        .focusable(true)
        .cursor(if dragging_this {
            Cursor::Grabbing
        } else {
            Cursor::Pointer
        })
        .opacity(if dragging_this { 0.55 } else { 1.0 })
        .w_full()
        .h(ROW_PILL_H)
        .px(ROW_PAD)
        .gap(SPACE_16)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(if picked {
            exo_kit::selected_row_fill()
        } else if ctx_targeted && !active {
            exo_kit::selected_fill()
        } else {
            TRANSPARENT
        })
        .hover(if sliding_pill {
            TRANSPARENT
        } else if picked {
            exo_kit::selected_dim_hover()
        } else {
            exo_kit::hover_fill()
        })
        .hover_group_pointer()
        .hover_motion(enter, exit)
        .press_motion(enter, exit)
        .motion(MOTION_FAST);

    if selecting {
        pill = pill.checked(picked);
    }
    if sliding_pill {
        pill = pill.press_color(exo_kit::fg_quiet()).child(selection_pill(
            el().key("library-selected-pill-bg")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RADIUS_PILL)
                .fill(exo_kit::selected_row_fill())
                .group_fill(exo_kit::selected_row_hover())
                .inert()
                .a11y_hidden(),
            "library-selected-pill",
        ));
    }
    let wide = vw >= LEDGER_FROM;
    let status = if wide {
        row_note(s, game)
    } else {
        Some(row_status(s, game, ctx.kind))
    };
    let columns = if wide {
        ledger_cells(game, sub)
    } else {
        Vec::new()
    };
    let trailing = if wide {
        Some(
            row()
                .min_w(LEDGER_TRAIL)
                .center_y()
                .justify_end()
                .children(trailing),
        )
    } else {
        trailing
    };
    pill = pill
        .child(el().size(THUMB.0, THUMB.1).center().child(cover_whole(
            cover_img,
            game,
            scale,
            THUMB,
            RADIUS_SMALL_ART,
            format!("thumb-{}", card.id),
        )))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(display_title(&game.title))
                        .font(if vw >= COMPACT_TITLES_BELOW {
                            exo_kit::type_panel_title()
                        } else {
                            type_row_title()
                        })
                        .color(FG)
                        .truncate(),
                )
                .children(status.map(|words| {
                    text(words)
                        .key(format!("row-status-{}", card.id))
                        .font(type_detail())
                        .color(sub)
                        .truncate()
                })),
        )
        .children(columns)
        .children(trailing)
        .on_press(press.clone())
        .on_double_press(move |s: &mut AppState, tx: &mut Tx| {
            if !s.lib.selecting {
                s.select_game_in_library(&id_double, Some(tx));
            }
        })
        .on_secondary_press(move |s: &mut AppState, p, _| {
            open_game_menu(s, &id_ctx, &key_ctx, p.x, p.y)
        })
        .on_key(move |s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            if !matches!(ev.key, Key::Up | Key::Down | Key::Left | Key::Right) {
                return false;
            }
            if tx.focused() == Some(key_focus.as_str()) {
                crate::library_state::handle_library_key(s, ev, tx)
            } else {
                true
            }
        });

    let mut wrapper = el()
        .w_full()
        .h(ROW_H)
        .center()
        .child(focus_rings(pill, RADIUS_PILL));
    let from_pinned = ctx.kind == GroupKind::Pinned;
    if !selecting && s.library_search.text.trim().is_empty() && !s.library_show_hidden {
        wrapper = library_row_drag(
            wrapper,
            LibraryDragPayload::Game {
                id: card.id.clone(),
                from_pinned,
                from_folder: ctx.folder_id,
            },
            format!("tile-{}", card.id),
            press,
        );
    }
    if drop_top {
        wrapper = wrapper.child(
            el().key(format!("library-drop-before-{}", card.id))
                .pin(Some(ROW_PAD), Some(0.0), Some(ROW_PAD), None)
                .h(2.0)
                .radius(1.0)
                .fill(FG)
                .inert()
                .a11y_hidden(),
        );
    } else if drop_bottom {
        wrapper = wrapper.child(
            el().key(format!("library-drop-after-{}", card.id))
                .pin(Some(ROW_PAD), None, Some(ROW_PAD), Some(0.0))
                .h(2.0)
                .radius(1.0)
                .fill(FG)
                .inert()
                .a11y_hidden(),
        );
    }
    wrapper
}

fn new_folder_draft(s: &AppState) -> Option<FolderSection> {
    let edit = s.lib.folder_edit.as_ref().filter(|edit| edit.is_new)?;
    Some(FolderSection {
        id: edit.folder_id.clone(),
        name: String::new(),
        collapsed: false,
        is_new_draft: true,
        game_indices: Vec::new(),
    })
}

pub(super) fn new_folder_draft_row(s: &AppState) -> Option<El> {
    let draft = new_folder_draft(s)?;
    Some(folder_row(s, &draft))
}

fn folder_row(s: &AppState, folder: &FolderSection) -> El {
    let key = format!("folder-row-{}", folder.id);
    let editing = s
        .lib
        .folder_edit
        .as_ref()
        .is_some_and(|e| e.folder_id.eq_ignore_ascii_case(&folder.id));
    let focused = s
        .lib
        .focused_folder_id
        .as_deref()
        .is_some_and(|fid| fid.eq_ignore_ascii_case(&folder.id));
    let ctx_targeted = matches!(
        s.context_menu.as_ref().map(|m| &m.target),
        Some(ContextMenuTarget::LibraryFolder(fid)) if fid.eq_ignore_ascii_case(&folder.id)
    );
    let dragging_this = matches!(
        s.lib.drag.payload.as_ref(),
        Some(LibraryDragPayload::Folder { id }) if id.eq_ignore_ascii_case(&folder.id)
    );
    let drop_into = matches!(
        s.lib.drag.target.as_ref(),
        Some(LibraryDropTarget::IntoFolder(fid)) if fid.eq_ignore_ascii_case(&folder.id)
    );
    let drop_top = matches!(
        &s.lib.drag.target,
        Some(LibraryDropTarget::FolderAt { anchor, after: false }) if anchor == &folder.id
    );
    let drop_bottom = matches!(
        &s.lib.drag.target,
        Some(LibraryDropTarget::FolderAt { anchor, after: true }) if anchor == &folder.id
    );
    let (enter, exit) = hover_mark_anim();
    let chevron = if folder.collapsed {
        icon_chevron_right(16.0, fg_secondary())
    } else {
        icon_chevron_down(16.0, FG)
    };
    let folder_ic = if folder.collapsed {
        icon_folder(20.0, FG)
    } else {
        icon_folder_open(20.0, FG)
    };
    let count_label = text(folder.game_indices.len().to_string())
        .font(type_tabular(type_label()))
        .color(fg_secondary());

    let middle = if editing {
        let mut field_col = col().grow(1.0).min_w(0.0).gap(SPACE_2).child(
            TextField::new(
                "folder-rename-input",
                &s.lib.folder_name_edit,
                "Folder name",
            )
            .placeholder("Folder name")
            .autofocus()
            .on_edit_with_key(
                edit_access(|st: &mut AppState| &mut st.lib.folder_name_edit),
                |st: &mut AppState, ev, _| match ev.key {
                    Key::Enter => {
                        st.commit_folder_edit();
                        true
                    }
                    Key::Escape => {
                        st.cancel_folder_edit();
                        true
                    }
                    _ => {
                        st.lib.folder_edit_error = None;
                        false
                    }
                },
            ),
        );
        if let Some(ref err) = s.lib.folder_edit_error {
            field_col = field_col.child(text(err.clone()).font(type_detail()).color(bad()));
        }
        field_col
    } else {
        text(folder.name.clone())
            .font(type_row_title())
            .color(FG)
            .grow(1.0)
            .min_w(0.0)
            .truncate()
    };

    let (fid_click, fid_ctx) = (folder.id.clone(), folder.id.clone());
    let press = move |s: &mut AppState, _: &mut Tx| {
        s.input_mode = InputMode::Pointer;
        s.lib.focused_folder_id = Some(fid_click.clone());
        s.toggle_folder_collapsed(&fid_click);
    };
    let key_ctx = key.clone();
    let mut pill = row()
        .key(key)
        .role("button")
        .label(if folder.collapsed {
            format!(
                "{}, folder, {} games, collapsed",
                folder.name,
                folder.game_indices.len()
            )
        } else {
            format!(
                "{}, folder, {} games, expanded",
                folder.name,
                folder.game_indices.len()
            )
        })
        .focusable(!editing)
        .cursor(if dragging_this {
            Cursor::Grabbing
        } else if editing {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .opacity(if dragging_this { 0.55 } else { 1.0 })
        .w_full()
        .h(ROW_PILL_H)
        .px(ROW_PAD)
        .gap(SPACE_12)
        .center_y()
        .radius(RADIUS_PILL)
        .fill(if ctx_targeted || focused || drop_into {
            exo_kit::selected_fill()
        } else {
            TRANSPARENT
        })
        .hover(exo_kit::hover_fill())
        .press(exo_kit::pressed_fill())
        .hover_group_pointer()
        .hover_motion(enter, exit)
        .press_motion(enter, exit)
        .motion(MOTION_FAST)
        .child(chevron)
        .child(folder_ic)
        .child(middle)
        .children((!editing).then_some(count_label));

    if !editing {
        pill = pill
            .on_press(press.clone())
            .on_secondary_press(move |s: &mut AppState, p, _| {
                s.input_mode = InputMode::Pointer;
                s.lib.focused_folder_id = Some(fid_ctx.clone());
                let (vp_w, _) = viewport(s);
                if p.x <= 24.0 || p.x >= vp_w - 24.0 || p.y <= 24.0 {
                    s.open_context_menu_at_element(
                        ContextMenuTarget::LibraryFolder(fid_ctx.clone()),
                        &key_ctx,
                    );
                } else {
                    s.open_context_menu(
                        ContextMenuTarget::LibraryFolder(fid_ctx.clone()),
                        p.x,
                        p.y,
                    );
                }
            });
    }

    let mut wrapper = el()
        .w_full()
        .h(ROW_H)
        .center()
        .child(focus_rings(pill, RADIUS_PILL));
    if !editing {
        wrapper = library_row_drag(
            wrapper,
            LibraryDragPayload::Folder {
                id: folder.id.clone(),
            },
            format!("folder-row-{}", folder.id),
            press,
        );
    }
    if drop_top {
        wrapper = wrapper.child(
            el().key(format!("library-drop-before-{}", folder.id))
                .pin(Some(ROW_PAD), Some(0.0), Some(ROW_PAD), None)
                .h(2.0)
                .radius(1.0)
                .fill(FG)
                .inert()
                .a11y_hidden(),
        );
    } else if drop_bottom {
        wrapper = wrapper.child(
            el().key(format!("library-drop-after-{}", folder.id))
                .pin(Some(ROW_PAD), None, Some(ROW_PAD), Some(0.0))
                .h(2.0)
                .radius(1.0)
                .fill(FG)
                .inert()
                .a11y_hidden(),
        );
    }
    wrapper
}

fn group_head(kind: GroupKind, count: usize, drop_highlight: bool, wide: bool) -> El {
    let count_str = (kind != GroupKind::Continue).then(|| count.to_string());
    let line = if wide {
        let caption = |words: String| {
            text(words)
                .font(type_tabular(exo_kit::type_section()))
                .color(fg_secondary())
        };
        row()
            .w_full()
            .h(SECTION_HEAD_H)
            .gap(SPACE_16)
            .center_y()
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(SPACE_8)
                    .center_y()
                    .child(caption(kind.label().to_owned()).truncate())
                    .children(count_str.map(|count| caption(count).color(exo_kit::fg_tertiary()))),
            )
            .children(LEDGER.into_iter().map(|column| {
                ledger_slot(format!("ledger-{}-head-{}", column.0, kind.id()), column)
                    .child(caption(column.0.to_owned()).inert().a11y_hidden())
            }))
            .child(el().w(LEDGER_TRAIL))
    } else {
        section_head_count(kind.label(), count_str.as_deref())
    };
    let mut head = el()
        .key(format!("list-head-{}", kind.id()))
        .role("heading")
        .label(format!("{}, {count}", kind.label()))
        .w_full()
        .px(ROW_PAD)
        .child(line);
    if drop_highlight {
        head = head.child(
            el().pin(Some(ROW_PAD), None, Some(ROW_PAD), Some(0.0))
                .h(2.0)
                .radius(1.0)
                .fill(FG)
                .inert()
                .a11y_hidden(),
        );
    }
    head
}

#[derive(Clone, Copy, Hash)]
enum FlatEntry {
    Head(GroupKind, usize, bool),
    Game(GroupKind, usize),
}

pub(super) fn grouped_games(
    s: &AppState,
    scale: f32,
    model: ListModel,
    active_id: Option<&str>,
) -> El {
    let query = s.library_search.text.trim();
    let mut body: Vec<El> = Vec::new();
    if !model.folders.iter().any(|folder| folder.is_new_draft)
        && let Some(row) = new_folder_draft_row(s)
    {
        body.push(group_head(GroupKind::Folders, 0, false, ledger(s)));
        body.push(row);
    }

    // Keep geometry for mounted rows only. Rune publishes their drawn rects together on
    // each frame, so a scroll or relayout refreshes the cache without keyed tree lookups.
    let mut geometry = s.lib.drag_geometry.borrow_mut();
    let mut region_count = 0;
    let mut drag_region = |kind, row| geometry.bind(&mut region_count, kind, row);

    let has_results = !model.pinned.is_empty()
        || model.folders.iter().any(|f| !f.game_indices.is_empty())
        || model.flat_groups.iter().any(|(_, t)| !t.is_empty());
    if !model.has_any_content() || (s.lib.filter.active() && !has_results) {
        let words = if !query.is_empty() {
            format!("No games match “{query}”")
        } else if s.library_show_hidden {
            "No hidden games".to_string()
        } else if s.refreshing {
            "Loading games…".to_string()
        } else {
            format!("No games under {}", filter_words(s))
        };
        body.push(
            col()
                .key("library-list-empty")
                .w_full()
                .px(ROW_PAD)
                .py(SPACE_24)
                .gap(SPACE_8)
                .items_start()
                .child(text(words).font(type_body()).color(fg_secondary()).wrap())
                .child(
                    Btn::plain("reset-filters", "Show all games")
                        .pad_x(0.0)
                        .on_press(|s: &mut AppState| {
                            s.close_all_games();
                            s.open_all_games();
                        }),
                ),
        );
    }
    if model.has_any_content() {
        let now_minute = crate::state::now_unix_secs().div_euclid(60);

        if !model.pinned.is_empty() {
            body.push(drag_region(
                DragRegionKind::PinnedHead,
                group_head(GroupKind::Pinned, model.pinned.len(), false, ledger(s)),
            ));
            for &gi in &model.pinned {
                if let Some(game) = s.games.get(gi) {
                    body.push(drag_region(
                        DragRegionKind::PinnedRow(game.id.clone()),
                        list_row_memo(
                            s,
                            game,
                            scale,
                            RowContext {
                                kind: GroupKind::Pinned,
                                folder_id: None,
                            },
                            active_id,
                            now_minute,
                        ),
                    ));
                }
            }
        }

        if !model.folders.is_empty() {
            let folder_count = model.folders.iter().filter(|f| !f.is_new_draft).count();
            body.push(drag_region(
                DragRegionKind::FoldersHead,
                group_head(GroupKind::Folders, folder_count, false, ledger(s)),
            ));
            let reduced = motion_reduced();
            for f in &model.folders {
                let row = folder_row(s, f);
                if f.is_new_draft {
                    body.push(row);
                } else {
                    body.push(drag_region(DragRegionKind::FolderRow(f.id.clone()), row));
                }
                if !f.game_indices.is_empty() {
                    if reduced {
                        if !f.collapsed {
                            let child_rows: Vec<El> = f
                                .game_indices
                                .iter()
                                .filter_map(|&gi| {
                                    let game = s.games.get(gi)?;
                                    Some(list_row_memo(
                                        s,
                                        game,
                                        scale,
                                        RowContext {
                                            kind: GroupKind::Folders,
                                            folder_id: Some(f.id.clone()),
                                        },
                                        active_id,
                                        now_minute,
                                    ))
                                })
                                .collect();
                            body.push(
                                col()
                                    .key(format!("folder-body-{}", f.id))
                                    .w_full()
                                    .pl(FOLDER_INDENT)
                                    .transition(reduced_fade_transition())
                                    .transition_motion(ANIM_REDUCED, ANIM_REDUCED)
                                    .children(child_rows),
                            );
                        }
                    } else {
                        let target_h = if f.collapsed {
                            0.0
                        } else {
                            f.game_indices.len() as f32 * ROW_H
                        };
                        let child_rows: Vec<El> = f
                            .game_indices
                            .iter()
                            .filter_map(|&gi| {
                                let game = s.games.get(gi)?;
                                Some(list_row_memo(
                                    s,
                                    game,
                                    scale,
                                    RowContext {
                                        kind: GroupKind::Folders,
                                        folder_id: Some(f.id.clone()),
                                    },
                                    active_id,
                                    now_minute,
                                ))
                            })
                            .collect();
                        let mut container = col()
                            .key(format!("folder-body-{}", f.id))
                            .w_full()
                            .h(target_h)
                            .pl(FOLDER_INDENT)
                            .clip_rounded(0.0)
                            .motion(MOTION_STANDARD)
                            .children(child_rows);
                        if f.collapsed {
                            container = container.inert().a11y_hidden();
                        }
                        body.push(container);
                    }
                }
            }
        }

        if !model.flat_groups.is_empty() {
            let remove_highlight =
                matches!(s.lib.drag.target, Some(LibraryDropTarget::RemoveFromFolder));
            let flat_total: usize = model.flat_groups.iter().map(|(_, t)| t.len()).sum();
            let mut entries: Vec<FlatEntry> =
                Vec::with_capacity(flat_total + model.flat_groups.len());
            for (gi_sec, (kind, tiles)) in model.flat_groups.into_iter().enumerate() {
                entries.push(FlatEntry::Head(
                    kind,
                    tiles.len(),
                    remove_highlight && gi_sec == 0,
                ));
                entries.extend(tiles.into_iter().map(|idx| FlatEntry::Game(kind, idx)));
            }
            let selected_row_key: Option<String> = active_id.and_then(|aid| {
                entries.iter().find_map(|entry| match *entry {
                    FlatEntry::Game(kind, gi)
                        if s.games.get(gi).is_some_and(|g| g.id.as_str() == aid) =>
                    {
                        Some(format!("row-{}-{aid}", kind.id()))
                    }
                    _ => None,
                })
            });
            let count = entries.len();
            let entries = Rc::new(entries);
            let (for_key, for_row, for_h) = (
                Rc::clone(&entries),
                Rc::clone(&entries),
                Rc::clone(&entries),
            );
            let active: Option<Rc<str>> = active_id.map(Rc::from);
            body.push(drag_region(
                DragRegionKind::NormalSection,
                col()
                    .key("library-list-rows")
                    .w_full()
                    .growth(rune::GrowthSpec::default())
                    .reveal_selected(true)
                    .virtual_selected_row(selected_row_key.as_deref())
                    .virtual_rows(
                        count,
                        ROW_H,
                        move |s: &AppState, r| match for_key.get(r).copied() {
                            Some(FlatEntry::Head(kind, _, _)) => {
                                Cow::Owned(format!("list-head-{}", kind.id()))
                            }
                            Some(FlatEntry::Game(kind, gi)) => match s.games.get(gi) {
                                Some(game) => Cow::Owned(format!("row-{}-{}", kind.id(), game.id)),
                                None => Cow::Owned(format!("row-{}-{r}", kind.id())),
                            },
                            None => Cow::Owned(format!("row-empty-{r}")),
                        },
                        move |s: &AppState, r| match for_row.get(r).copied() {
                            Some(FlatEntry::Head(kind, n, hl)) => {
                                group_head(kind, n, hl, ledger(s))
                            }
                            Some(FlatEntry::Game(kind, gi)) => match s.games.get(gi) {
                                Some(game) => list_row_memo(
                                    s,
                                    game,
                                    scale,
                                    RowContext {
                                        kind,
                                        folder_id: None,
                                    },
                                    active.as_deref(),
                                    now_minute,
                                ),
                                None => el().h(ROW_H),
                            },
                            None => el().h(ROW_H),
                        },
                    )
                    .virtual_rows_version((s.library_revision, entries.as_slice()))
                    .virtual_overscan(0.55, 0.18)
                    .virtual_row_heights(move |_: &AppState, r| match for_h.get(r).copied() {
                        Some(FlatEntry::Head(_, _, _)) => GROUP_HEAD_H,
                        Some(FlatEntry::Game(_, _)) | None => ROW_H,
                    }),
            ));
        }
    }
    geometry.finish_layout(region_count);

    col()
        .key("library-list")
        .on_scroll_offset({
            let y = s.chrome.library_list_y.clone();
            move |pos| y.set(pos.offset[1])
        })
        .on_mount({
            let y = s.chrome.library_list_y.get();
            move |_: &mut AppState, tx| {
                tx.scroll_to_instant("library-list", 0.0, y);
                tx.live_only();
            }
        })
        .role("list")
        .label("Game groups")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pb(SECTION_GAP)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_resize_proportion(true)
        .children(body)
        .exo_page_scroll_bar()
}
