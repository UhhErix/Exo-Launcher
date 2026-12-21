use crate::game_actions::{
    format_relative_last_played, is_queued_game, paused_for_game, transfer_for_game,
};
use crate::library_look::store_display_name;
use crate::library_state::{LibraryDragPayload, LibraryDropTarget, LibraryFilter};
use crate::state::{AppState, ContextMenuTarget, InputMode, OpenDropdown};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    ANIM_REDUCED, Btn, CONTROL_H, CONTROL_H_COMPACT, ContentColumn, EmptyState, ExoScrollBar, FG,
    Ground, INLINE_GAP, IconBtn, LoadingState, MOTION_FAST, MOTION_STANDARD, Material,
    PRESSED_ALPHA, PRIMARY_FG, RADIUS_COVER, RADIUS_PILL, RADIUS_SMALL_ART, ROW_H, SECTION_GAP,
    SECTION_HEAD_H, SPACE_2, SPACE_4, SPACE_8, SPACE_12, SPACE_16, SPACE_24, Space,
    TOP_BAR_ROOM_INSET, TRANSPARENT, TextField, WIDE_MAX_W, art_selection, bad, fg_secondary,
    fg_tertiary, focus_rings, hover_mark_anim, icon_check, icon_chevron_down, icon_chevron_left,
    icon_chevron_right, icon_close, icon_download, icon_folder, icon_folder_open, icon_play,
    icon_plus, icon_search, icon_sort, material, missing_art_face, motion_reduced,
    reduced_fade_transition, room_gutter, scaled, section_head_count, selection_pill,
    status_dot_color, type_body, type_control, type_detail, type_label, type_row_title,
    type_tabular,
};
use exo_rpc::{Game, InstallProgress};
use rune::{Cursor, El, Key, Phase, ScrollSpec, Tx, col, edit_access, el, row, text, text_input};
use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

mod cards;
mod drag;
#[cfg(test)]
mod filter_tests;
mod filters;
mod grid;
mod groups;
mod model;
pub(crate) mod quick_play;

pub(crate) use drag::DragGeometry;
use model::build_list_model;
#[cfg(test)]
pub(crate) use model::list_ids;
pub(crate) use model::{NavRow, default_selection_id, visible_nav_rows};

const BAR_CLEAR: f32 = TOP_BAR_ROOM_INSET;
const GROUP_HEAD_H: f32 = SECTION_HEAD_H;

const PREVIEW_HIDES_BELOW: f32 = 900.0;

/// The search field beside the grid's title: wide enough for a name, never a second heading.
const GRID_TOOLS_W: f32 = 300.0;
const CONTINUE_SHOWN: usize = 3;
const GRID_CARD_MIN_W: f32 = 160.0;
const GRID_GAP: f32 = SPACE_16;
const GRID_MAX_COLS: usize = 16;
const GRID_MAX_W: f32 = WIDE_MAX_W * 1.5;
/// An uninstalled game's cover in All games: grey and set back.
const UNINSTALLED_ART_OPACITY: f32 = 0.55;

pub(crate) fn viewport(s: &AppState) -> (f32, f32) {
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

pub(crate) fn preview_shown(viewport_w: f32) -> bool {
    viewport_w >= PREVIEW_HIDES_BELOW
}

pub(crate) fn primary_verb(game: &Game) -> &'static str {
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

pub(crate) fn active_transfer_for<'a>(s: &'a AppState, game: &Game) -> Option<&'a InstallProgress> {
    transfer_for_game(s.install_progress.as_ref(), game)
}

pub(crate) fn played_words(minutes: u64) -> Option<String> {
    if minutes == 0 {
        return None;
    }
    if minutes < 60 {
        return Some(format!("{minutes} min"));
    }
    Some(format!("{} hr", minutes / 60))
}

pub(crate) fn playtime_label(minutes: u64, kind: exo_rpc::PlaytimeKind) -> Option<String> {
    let base = played_words(minutes)?;
    Some(match kind {
        exo_rpc::PlaytimeKind::Exact => format!("{base} played"),
        exo_rpc::PlaytimeKind::LowerBound => match base.split_once(' ') {
            Some((n, unit)) => format!("{n}+ {unit} played"),
            None => format!("{base}+ played"),
        },
        exo_rpc::PlaytimeKind::Estimated => format!("~{base} played"),
        exo_rpc::PlaytimeKind::Tracked => format!("{base} in Exo"),
    })
}

pub(crate) fn lower_first(words: &str) -> String {
    if matches!(
        words.get(..3),
        Some(
            "Jan"
                | "Feb"
                | "Mar"
                | "Apr"
                | "May"
                | "Jun"
                | "Jul"
                | "Aug"
                | "Sep"
                | "Oct"
                | "Nov"
                | "Dec"
        )
    ) && words.as_bytes().get(3) == Some(&b' ')
    {
        return words.to_string();
    }
    let mut chars = words.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn card_source<'a>(s: &AppState, card: &'a Game) -> Cow<'a, Game> {
    let Some(copy) = s.selected_variant(card) else {
        return Cow::Borrowed(card);
    };
    let mut game = card.for_copy(copy);
    game.playtime_minutes = card.playtime_minutes;
    game.playtime_kind = card.playtime_kind;
    game.last_played_utc.clone_from(&card.last_played_utc);
    Cow::Owned(game)
}

pub(crate) fn launch_or_install(s: &mut AppState, id: &str) {
    let Some(card) = s
        .games
        .iter()
        .find(|g| g.id == id || g.variants.iter().any(|v| v.id == id))
    else {
        return;
    };
    let game = s.active_game_view(card);
    if card.id != id && game.id != id {
        return;
    }
    let install = !game.installed && !game.is_running;
    let update = game.update_available && game.installed && !game.is_running;
    let source = game.id.clone();
    if install {
        s.install_game(&source);
    } else if update {
        s.update_game(&source);
    } else {
        s.launch_game_held(&source);
    }
}

pub(crate) fn home_active_id(s: &AppState) -> Option<String> {
    if crate::typecast::active(s) {
        return crate::typecast::featured(s, &s.library_snapshot()).map(|g| g.id.clone());
    }
    if s.browsing_games() {
        let chosen = s.selected_game_id.as_deref();
        let pick = |i: &usize| Some(s.games[*i].id.as_str()) == chosen;
        if s.lib.grouped {
            let mut rows = visible_nav_rows(s).into_iter().filter_map(|row| match row {
                NavRow::Game(i) => Some(i),
                NavRow::Folder(_) => None,
            });
            let first = rows.next()?;
            let index = if pick(&first) {
                first
            } else {
                rows.find(pick).unwrap_or(first)
            };
            return Some(s.games[index].id.clone());
        }
        let snap = s.library_snapshot();
        let games = snap.visible_tiles();
        let index = games
            .iter()
            .copied()
            .find(pick)
            .or_else(|| games.first().copied())?;
        return Some(s.games[index].id.clone());
    }
    default_selection_id(s)
}

pub(crate) fn library_stores(s: &AppState) -> Vec<&'static str> {
    s.library_snapshot().stores.clone()
}

type LibraryCover = (rune::Image, [u32; 2]);

fn library_cover(s: &AppState, game: &Game, dim: f32, scale: f32) -> Option<LibraryCover> {
    let _row = crate::image_cache::ViewBuild::resume(&s.images);
    s.drawable_art(s.cover_image_sized(game, dim, scale)?, None)
}

fn cover_whole(
    cover: Option<LibraryCover>,
    game: &Game,
    _scale: f32,
    slot: (f32, f32),
    radius: f32,
    key: String,
) -> El {
    match cover {
        Some((img, native)) => {
            let card = el()
                .key(key)
                .size(slot.0, slot.1)
                .radius(radius)
                .continuous_corners()
                .clip_rounded(radius)
                .child(crate::library_look::cover_face(
                    img.pixels(),
                    Some(native),
                    slot,
                ));
            #[cfg(test)]
            return card.mark(crate::state::art_mark(&img));
            #[cfg(not(test))]
            card
        }
        None => missing_art_face(&game.title, slot.0 <= 64.0)
            .key(key)
            .size(slot.0, slot.1)
            .radius(radius),
    }
}

fn activity_label(s: &AppState, game: &Game) -> Option<&'static str> {
    if game.is_running || game.can_stop {
        Some("Playing now")
    } else if active_transfer_for(s, game).is_some() {
        None
    } else if paused_for_game(s, game).is_some() {
        Some("Paused")
    } else if is_queued_game(s, game) {
        Some("Queued")
    } else {
        None
    }
}

fn transfer_badge(game: &Game) -> El {
    status_dot_color(fg_secondary(), scaled(6.0), None)
        .key(format!("row-activity-{}", game.id))
        .inert()
        .a11y_hidden()
}

fn transfer_label(game: &Game, progress: &InstallProgress) -> String {
    let verb = crate::game_actions::install_verb(
        progress,
        crate::game_actions::resolve_primary_action(game),
    );
    crate::game_actions::transfer_percent(progress)
        .map_or_else(|| format!("{verb}…"), |pct| format!("{verb} {pct:.0}%"))
}

fn open_game_menu(s: &mut AppState, id: &str, key: &str, x: f32, y: f32) {
    if s.lib.selecting {
        return;
    }
    s.lib.focused_folder_id = None;
    let (vp_w, _) = viewport(s);
    if x <= 24.0 || x >= vp_w - 24.0 || y <= 24.0 {
        s.open_context_menu_at_element(ContextMenuTarget::GameCard(id.into()), key);
    } else {
        s.input_mode = InputMode::Pointer;
        s.open_context_menu(ContextMenuTarget::GameCard(id.into()), x, y);
    }
}

fn game_visual_hash(
    game: &Game,
    transfer: Option<&InstallProgress>,
    queued: bool,
    paused: Option<&exo_rpc::events::PausedDownloadItem>,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    game.id.hash(&mut h);
    game.title.hash(&mut h);
    game.store.hash(&mut h);
    game.installed.hash(&mut h);
    game.is_running.hash(&mut h);
    game.can_stop.hash(&mut h);
    game.update_available.hash(&mut h);
    game.size_bytes.hash(&mut h);
    game.playtime_minutes.hash(&mut h);
    game.playtime_kind.hash(&mut h);
    game.playtime_seed_minutes.hash(&mut h);
    game.last_played_utc.hash(&mut h);
    queued.hash(&mut h);
    paused.map(|p| (&p.game_id, p.can_resume)).hash(&mut h);
    if let Some(tr) = transfer {
        true.hash(&mut h);
        tr.phase.hash(&mut h);
        tr.percent.to_bits().hash(&mut h);
        tr.status.hash(&mut h);
        tr.bytes_downloaded.hash(&mut h);
        tr.bytes_to_download.hash(&mut h);
        (crate::game_actions::resolve_primary_action(game)
            == crate::game_actions::PrimaryActionKind::Update)
            .hash(&mut h);
    } else {
        false.hash(&mut h);
    }
    h.finish()
}

type ImageVisualSig = Option<((u64, u64), [u32; 2])>;

fn image_visual_sig(img: Option<&LibraryCover>) -> ImageVisualSig {
    img.map(|(image, native)| (image.pixels().signature(), *native))
}

fn collection_tools(s: &AppState) -> El {
    let filtered = s.lib.filter.active() || s.library_show_hidden;
    let sort_open = s.open_dropdown == Some(OpenDropdown::LibrarySort);
    let sort = el()
        .child(
            IconBtn::plain(
                "home-sort",
                if filtered {
                    format!("Sort and filter, showing {}", filter_words(s))
                } else {
                    format!("Sort and filter, sorted by {}", s.sort.label())
                },
                icon_sort(16.0, FG),
            )
            .compact()
            .icon_size(16.0)
            .answer(s.answers.get("home-sort"))
            .expanded(sort_open)
            .on_press(|s: &mut AppState| {
                s.library_add_open = false;
                s.toggle_dropdown(OpenDropdown::LibrarySort);
            }),
        )
        .children(filtered.then(|| {
            el().key("home-filter-dot")
                .pin(None, Some(4.0), Some(4.0), None)
                .size(6.0, 6.0)
                .radius(RADIUS_PILL)
                .fill(FG)
                .inert()
                .a11y_hidden()
        }));
    let has_search = !s.library_search.text.is_empty();
    let field = row()
        .key("home-inline-search")
        .cursor(Cursor::Text)
        .grow(1.0)
        .min_w(0.0)
        .h(CONTROL_H)
        .gap(SPACE_8)
        .center_y()
        .hit()
        .on_background_press(|_: &mut AppState, tx: &mut Tx| {
            tx.focus("library-search-input", false)
        })
        .child(icon_search(16.0, FG))
        .child(
            text_input(&s.library_search, type_control())
                .key("library-search-input")
                .label("Find a game")
                .grow(1.0)
                .min_w(0.0)
                .single_line()
                .color(FG)
                .placeholder_when_idle(&s.library_search, "Find a game", fg_tertiary())
                .on_edit(edit_access(|s: &mut AppState| &mut s.library_search)),
        )
        .children(has_search.then(|| {
            IconBtn::plain("home-search-clear", "Clear search", icon_close(16.0, FG))
                .compact()
                .on_press_tx(|s: &mut AppState, tx| {
                    s.library_search.text.clear();
                    s.library_search.sync_invariants();
                    tx.focus("library-search-input", false);
                })
        }));
    row()
        .key("home-tools")
        .w_full()
        .h(CONTROL_H)
        .radius(RADIUS_PILL)
        .pl(SPACE_12)
        .pr(SPACE_4)
        .center_y()
        .child(field)
        .child(sort)
        .children(s.lib.last_deleted_folder.is_some().then(|| {
            Btn::plain("undo-folder-delete", "Undo delete")
                .compact()
                .on_press(AppState::undo_delete_folder)
        }))
        .child(
            IconBtn::plain("home-add-btn", "Add", icon_plus(16.0, FG))
                .compact()
                .icon_size(16.0)
                .answer(s.answers.get("home-add-btn"))
                .expanded(s.library_add_open)
                .on_press(|s: &mut AppState| s.toggle_library_add()),
        )
}

pub(crate) fn filter_words(s: &AppState) -> String {
    if s.library_show_hidden {
        "Hidden games".into()
    } else {
        s.lib.filter.label()
    }
}

/// A game's name as Exo shows it: without ®, ™, © or ℠. Most names carry none and come back
/// borrowed, so a row that asks costs no copy.
pub(crate) fn display_title(name: &str) -> Cow<'_, str> {
    const MARKS: [char; 4] = ['®', '™', '©', '℠'];
    let name = name.trim();
    if !name.contains(MARKS) {
        return Cow::Borrowed(name);
    }
    let mut shown = String::with_capacity(name.len());
    shown.extend(name.chars().filter(|c| !MARKS.contains(c)));
    // A mark at either end can leave behind the space that set it off.
    let kept = shown.trim();
    if kept.len() == shown.len() {
        Cow::Owned(shown)
    } else {
        Cow::Owned(kept.to_owned())
    }
}

/// The library refreshes itself, so beside a game's actions the control shows only news: a refresh
/// running or one that failed.
pub(crate) fn library_refresh_status(s: &AppState) -> Option<El> {
    (s.lib.refresh_all_active
        || s.lib.library_error.is_some()
        || s.lib.refresh_error.is_some()
        || s.lib.store_warning.is_some())
    .then(|| library_refresh_control(s))
}

pub(crate) fn library_refresh_control(s: &AppState) -> El {
    let active = s.lib.refresh_all_active;
    if !active
        && let Some(reason) = s
            .lib
            .library_error
            .as_ref()
            .or(s.lib.refresh_error.as_ref())
            .or(s.lib.store_warning.as_ref())
    {
        let key = if s.lib.library_error.is_some() {
            "library-retry-saved"
        } else {
            "library-retry-refresh"
        };
        return Btn::plain(key, "Retry refresh")
            .compact()
            .pad_x(0.0)
            .tip(reason.clone())
            .answer(s.answers.get("library-refresh"))
            .on_press(AppState::refresh_library_all);
    }
    IconBtn::plain(
        "library-refresh",
        if active {
            "Refreshing library"
        } else {
            "Refresh library"
        },
        exo_kit::icon_refresh(20.0, FG),
    )
    .busy(active)
    .on_press(AppState::refresh_library_all)
}

fn library_empty_view(s: &AppState) -> El {
    let (vw, _) = viewport(s);
    let side = room_gutter(vw);
    if let Some(err) = s.lib.library_error.as_deref() {
        return col()
            .key("library-error-state")
            .w_full()
            .h_full()
            .px(side)
            .pt(BAR_CLEAR + SPACE_16)
            .gap(SPACE_12)
            .items_start()
            .child(
                el().w_full().max_w(520.0).child(
                    EmptyState::new(
                        "Library unavailable",
                        "Unable to load the library. Check your connection and try again.",
                    )
                    .action(
                        Btn::primary("library-error-retry", "Try again")
                            .answer(s.answers.get("library-refresh"))
                            .hero()
                            .on_press(|s: &mut AppState| s.retry_library_load()),
                    )
                    .build(),
                ),
            )
            .child(
                text(err.to_string())
                    .font(type_detail())
                    .color(bad())
                    .max_w(520.0)
                    .wrap(),
            );
    }
    if s.lib.refresh_all_active {
        return col()
            .pt(BAR_CLEAR + SPACE_16)
            .px(side)
            .child(library_refresh_control(s));
    }
    if s.refreshing {
        return col()
            .role("status")
            .label("Loading games")
            .w_full()
            .h_full()
            .px(side)
            .pt(BAR_CLEAR + SPACE_16)
            .items_start()
            .child(LoadingState::new("library-loading-state", "Loading games…").build());
    }
    col()
        .w_full()
        .h_full()
        .px(side)
        .pt(BAR_CLEAR + SPACE_16)
        .items_start()
        .child(library_refresh_control(s))
        .child(
            el().w_full().max_w(520.0).child(
                EmptyState::new(
                    "No games yet",
                    "Sign in to a store in Settings, or add a game Exo can start.",
                )
                .key("library-empty-state")
                .action(
                    Btn::primary("empty-add-game", "Add a game")
                        .answer(s.answers.get("home-add-btn"))
                        .hero()
                        .icon(icon_plus(16.0, PRIMARY_FG))
                        .on_press(|s: &mut AppState| s.add_portable_program()),
                )
                .action(
                    Btn::plain("empty-store-settings", "Open Settings")
                        .pad_x(0.0)
                        .on_press(|s: &mut AppState| s.open_store_settings_from_empty()),
                )
                .build(),
            ),
        )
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
                .transition(exo_kit::glass_host_transition())
                // Invisible holder: it appears at once, the card and dim inside fade themselves.
                .motion_intent(rune::MotionIntent::CUT)
                .child(exo_kit::scrim_layer("library-drop-dim", 0.0))
                .child(
                    material(
                        row()
                            .key("library-drop-card")
                            .h(exo_kit::TOAST_H)
                            .px(SPACE_16)
                            .gap(INLINE_GAP)
                            .center_y()
                            .child(icon_plus(16.0, FG))
                            .child(
                                text("Drop to add this game to Library")
                                    .font(type_control())
                                    .color(FG),
                            ),
                        Material::Smoke,
                        Ground::Void,
                    )
                    .transition(exo_kit::sheet_transition()),
                ),
        );
    }
    out
}

pub(crate) fn back_inset(width: f32) -> f32 {
    room_gutter(width).max((width - scaled(GRID_MAX_W)) * 0.5)
}

pub fn view(s: &AppState, scale: f32) -> El {
    let snap = s.library_snapshot();
    if snap.library_indices.is_empty() && snap.hidden_indices.is_empty() {
        return attach_portable_file_drop(library_empty_view(s), s);
    }
    if crate::typecast::active(s)
        && let Some(game) = crate::typecast::featured(s, &snap)
    {
        return attach_portable_file_drop(crate::typecast::view(s, &snap, game, scale), s);
    }
    let (vw, _) = viewport(s);
    let mut page = row()
        .key("library-home")
        .on_button(|s: &mut AppState, button, tx| {
            button == rune::PointerButton::Back
                && s.arriving_by(crate::library_state::Arrival::Pointer, |s| {
                    s.dismiss_top_layer_tx(tx)
                })
        })
        .role("main")
        .w_full()
        .h_full()
        .min_h(0.0);
    if !s.browsing_games()
        && let Some(game) = s.selected_game()
    {
        page = page.child(crate::game_page_v2::pane_view(s, game, vw, scale));
    } else {
        page = page.child(grid::all_games_grid_pane(s, &snap, scale, vw));
    }
    attach_portable_file_drop(el().w_full().h_full().child(page), s)
}

#[cfg(test)]
#[path = "library_return_tests.rs"]
pub(crate) mod return_tests;

#[cfg(test)]
#[path = "library_drag_tests.rs"]
mod drag_tests;

#[cfg(test)]
pub(crate) mod tests;
