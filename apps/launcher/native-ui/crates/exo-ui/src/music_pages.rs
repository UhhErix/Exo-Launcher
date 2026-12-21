use crate::media_state::{
    MusicMenu, MusicNav, MusicRoomState, PlaylistSheetState, format_commas, page_for_card,
};
use crate::music::{
    CardRef, Frame, Shelf, back_row, card_tile_ref, folder_name_row, hash_card, hash_frame,
    is_liked_card, library_notices, library_row, list_columns, list_rows, render_art,
    render_art_image, shelf, shelf_section, tile_columns, tile_line, tile_rows,
};
use crate::music_look::{DOCK_RESERVE, MUSIC_ROW_ART, MUSIC_TILE_GAP};
use crate::music_sound::toggle_track_like;
use crate::state::AppState;
use exo_kit::IdlePlaceholder;
use exo_kit::{
    ACTION_GAP, BG, Btn, CONTROL_GAP, CONTROL_H, CONTROL_H_HERO, CONTROL_ICON_GAP, CONTROL_PAD_X,
    Chip, EmptyState, ExoScrollBar, FG, FIELD_PAD_X, FIELD_PAD_Y, Ground, GroundScope, INLINE_GAP,
    IconBtn, LoadingState, MEDIA_ACTIONS_W, MEDIA_LEAD_W, MEDIA_ROW_H, MEDIA_ROW_PAD_X,
    MEDIA_ROW_TALL_H, MEDIA_THUMB, MEDIA_TIME_W, MUSIC_ITEM_ART_WIDE_MAX,
    MUSIC_TRACK_TWO_COL_MIN_COUNT, MediaRow, PAGE_BOTTOM, PRIMARY_FG, PRIMARY_HERO_PAD_X,
    PageBottom, PageScaffold, PageTitle, RADIUS_COVER, RADIUS_FIELD, RADIUS_PILL, RADIUS_SMALL_ART,
    READING_MAX_W, ROW_H, SECTION_GAP, SHEET_BODY_PAD_Y, SHEET_PAD, SHELF_HEAD_TO_CONTENT, SPACE_2,
    SPACE_4, SPACE_8, SPACE_12, SPACE_16, SPACE_24, SPACE_48, SPLIT_GAP, SPLIT_STACK_BELOW,
    Skeleton, Space, TOP_BAR_ROOM_INSET, Tag, bad, chip_row, close_group, compact_scroll_fade,
    divider_strong, fg_on_art, fg_secondary, fg_tertiary, focus_within_rings, good, hairline,
    icon_check, icon_chevron_left, icon_clock, icon_download, icon_filter, icon_heart_outline,
    icon_more_horiz, icon_pause_filled, icon_play, icon_plus, icon_shuffle, icon_sort,
    item_art_size, media_detail, media_link, media_list_head_capped, modal_host, playing_bars,
    room_gutter, scaled, scrim_fill, search_field, section_action, shadow_cover_lifted,
    sheet_header, shelf_head, stack, text_field_for, type_body, type_control, type_detail,
    type_item_title, type_page_title, type_section, type_tabular,
};
use exo_rpc::{
    PlayerArtist, PlayerCard, PlayerHeader, PlayerLink, PlayerSection, PlayerTrack, PlayerViewData,
    format_duration_ms,
};
use rune::{
    Cursor, El, FileDialogOptions, GrowthSpec, Key, ScrollSpec, Shadow, col, edit_access, el, row,
    text, text_input,
};
use serde_json::json;
use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

const ITEM_BACK_TOP: f32 = TOP_BAR_ROOM_INSET;
pub(crate) const ITEM_TOP: f32 = ITEM_BACK_TOP + CONTROL_H + SPACE_16;
const ITEM_STACK_BELOW: f32 = SPLIT_STACK_BELOW;
const ITEM_ART_FLOOR: f32 = 160.0;
const ITEM_ART_MAX: f32 = 420.0;
const ITEM_WORDS_WIDE: f32 = 400.0;
const ITEM_WORDS_TOP: f32 = SPACE_24;
const ITEM_ACTIONS_TOP: f32 = ACTION_GAP;
const ITEM_NOTES_TOP: f32 = SPACE_12;
const ALBUM_COLUMN_FROM: f32 = 640.0;
const DATE_COLUMN_FROM: f32 = 860.0;
const ARTIST_ART: f32 = 168.0;
const SHEET_W: f32 = 440.0;

fn state_screen(s: &AppState, key: &str, body: El) -> El {
    let vw = crate::music::viewport(s).0;
    let gutter = room_gutter(vw);
    let content_w = (vw - gutter * 2.0).max(280.0);
    let title = PageTitle::new("Home")
        .key("music-state-head")
        .title_key("music-page-title")
        .for_width(content_w)
        .action(change_service_button());
    col()
        .key(key.to_string())
        .w_full()
        .h_full()
        .px(gutter)
        .pb(PAGE_BOTTOM)
        .child(title.build())
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .center()
                .child(el().max_w(READING_MAX_W).child(body)),
        )
}

pub(crate) fn sign_in_view(s: &AppState, not_premium: bool) -> El {
    let svc = s.media.music_service;
    let upgrade_url = not_premium.then(|| svc.premium_url()).flatten();
    let busy = s.media.music_sign_in_busy;
    let apple_window_open = !not_premium
        && svc == crate::media_state::MusicService::Apple
        && s.media.music_sign_in_pending
        && !busy;
    let btn_label: &'static str = match (upgrade_url.is_some(), apple_window_open, svc) {
        (true, _, _) => "Get Spotify Premium",
        (false, true, _) => "Bring Apple window forward",
        (false, false, crate::media_state::MusicService::Spotify) => "Sign in to Spotify",
        (false, false, crate::media_state::MusicService::Apple) => "Sign in to Apple Music",
        (false, false, crate::media_state::MusicService::YouTube) => "Sign in to YouTube Music",
    };
    let heading = if not_premium {
        format!("{} Premium required", svc.label())
    } else {
        format!("Sign in to {}", svc.label())
    };
    let (detail, is_error) = if let Some(ref err) = s.media.music_sign_in_message
        && !err.is_empty()
    {
        (err.clone(), true)
    } else if let Some(ref status) = s.media.music_sign_in_status
        && !status.is_empty()
    {
        (status.clone(), false)
    } else if apple_window_open {
        ("Finish signing in in the Apple window".to_string(), false)
    } else if let Some(ref note) = s.media.music_room_message
        && !note.is_empty()
    {
        (note.clone(), false)
    } else if not_premium {
        (
            format!(
                "A {} Premium account is required to play music in Exo.",
                svc.label()
            ),
            false,
        )
    } else if svc == crate::media_state::MusicService::Apple
        && let Some(ref notice) = s.media.music_engine_notice
        && !notice.trim().is_empty()
    {
        (
            format!(
                "Sign in to browse your {} library and play music in Exo. {}",
                svc.label(),
                notice
            ),
            false,
        )
    } else {
        (
            format!(
                "Sign in to browse your {} library and play music in Exo.",
                svc.label()
            ),
            false,
        )
    };
    let sign_btn = Btn::primary(
        if not_premium {
            "music-switch-acct"
        } else {
            "music-sign-in-btn"
        },
        btn_label,
    )
    .hero()
    .busy(busy)
    .on_press(move |s: &mut AppState| {
        if let Some(url) = upgrade_url {
            s.music_open_external_url(url);
        } else {
            s.music_sign_in();
        }
    });
    let body = EmptyState::new(heading, detail)
        .key("music-signin-empty")
        .error(is_error)
        .action(sign_btn)
        .build();
    state_screen(s, "music-signin-screen", body)
}

pub(crate) fn error_view(s: &AppState, msg: &str) -> El {
    let svc = s.media.music_service;
    let detail = if msg.is_empty() {
        format!("Exo couldn’t open {}.", svc.label())
    } else {
        msg.to_string()
    };
    let body = EmptyState::new(format!("{} unavailable", svc.label()), detail)
        .key("music-error-empty")
        .error(true)
        .action(
            Btn::primary("music-retry-btn", "Try again")
                .hero()
                .on_press(|s: &mut AppState| s.load_music_room()),
        )
        .build();
    state_screen(s, "music-error-screen", body)
}

pub(crate) fn play_error_banner(s: &AppState) -> Option<El> {
    if let Some(err) = s.media.music_page_failed.as_ref()
        && !err.trim().is_empty()
    {
        let can_retry = s.media.music_last_play_retry.is_some();
        let mut bar = row()
            .key("music-play-error")
            .w_full()
            .mb(SPACE_12)
            .gap(CONTROL_GAP * 1.5)
            .center_y()
            .child(
                text(err.clone())
                    .font(type_detail())
                    .color(bad())
                    .min_w(0.0)
                    .wrap(),
            );
        if can_retry {
            bar = bar.child(
                Btn::plain("music-play-retry", "Retry")
                    .compact()
                    .on_press(|s: &mut AppState| s.music_retry_play()),
            );
        }
        return Some(bar);
    }
    if s.media.music_service == crate::media_state::MusicService::Apple
        && let Some(notice) = s.media.music_engine_notice.as_ref()
        && !notice.trim().is_empty()
    {
        return Some(
            row()
                .key("music-engine-fallback")
                .w_full()
                .mb(SPACE_12)
                .center_y()
                .child(
                    text(notice.clone())
                        .font(type_detail())
                        .color(fg_secondary())
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }
    None
}

pub(crate) fn change_service_button() -> El {
    Btn::plain("music-change-service", "Change in Settings")
        .pad_x(0.0)
        .on_press(|s: &mut AppState| s.open_music_settings())
}

pub(crate) fn rows_skeleton(key: &str, count: usize) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .children((0..count).map(|i| {
            let w1 = 150.0 + ((i * 37) % 130) as f32;
            let w2 = 90.0 + ((i * 29) % 80) as f32;
            row()
                .key(format!("{key}-{i}"))
                .w_full()
                .h(ROW_H)
                .px(MEDIA_ROW_PAD_X)
                .gap(SPACE_16)
                .center_y()
                .child(Skeleton::rect(
                    MUSIC_ROW_ART,
                    MUSIC_ROW_ART,
                    RADIUS_SMALL_ART,
                ))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(SPACE_4)
                        .child(Skeleton::line(w1))
                        .child(Skeleton::rect(w2, 12.0, RADIUS_PILL)),
                )
                .child(Skeleton::rect(32.0, 12.0, RADIUS_PILL))
        }))
}

pub(crate) fn shelf_skeleton(f: Frame, prefix: &str, idx: usize) -> El {
    let (columns, width) = tile_columns(f);
    let tiles = (0..columns).map(|j| {
        let tw = (width * (0.48 + ((idx * 7 + j * 13) % 28) as f32 / 100.0)).round();
        let sw = (width * (0.30 + ((idx * 5 + j * 11) % 22) as f32 / 100.0)).round();
        col()
            .key(format!("{prefix}-{idx}-{j}"))
            .w(width)
            .child(Skeleton::rect(width, width, RADIUS_COVER))
            .child(Skeleton::line(tw.min(width)).mt(SPACE_12))
            .child(Skeleton::rect(sw.min(width), 12.0, RADIUS_PILL).mt(SPACE_4))
    });
    col()
        .key(format!("{prefix}-shelf-{idx}"))
        .w_full()
        .child(row().w_full().h(CONTROL_H).center_y().child(Skeleton::rect(
            if idx == 0 { 156.0 } else { 128.0 },
            20.0,
            RADIUS_PILL,
        )))
        .child(el().h(SHELF_HEAD_TO_CONTENT))
        .child(tile_line().children(tiles))
}

pub(crate) fn shelves_skeleton(f: Frame) -> El {
    stack(Space::SECTION)
        .key("music-shelves-wait")
        .child(shelf_skeleton(f, "music-shelves-wait", 0))
        .child(shelf_skeleton(f, "music-shelves-wait", 1))
}

fn picks_skeleton(s: &AppState, f: Frame) -> El {
    let (columns, width) = crate::music::pick_columns(f);
    col()
        .key("music-wait-picks")
        .w_full()
        .child(
            row()
                .key("music-wait-status")
                .w_full()
                .h(CONTROL_H)
                .center_y()
                .child(
                    LoadingState::new(
                        "music-wait-loading",
                        format!("Opening {}…", s.media.music_service.label()),
                    )
                    .build(),
                ),
        )
        .child(el().h(SHELF_HEAD_TO_CONTENT))
        .child(
            row()
                .w_full()
                .gap(MUSIC_TILE_GAP)
                .items_start()
                .children((0..columns).map(|j| {
                    let ew = 72.0 + ((j * 19) % 44) as f32;
                    col()
                        .key(format!("music-wait-pick-cell-{j}"))
                        .w(width)
                        .child(
                            row()
                                .w(width)
                                .h(crate::music_look::PICK_LABEL_H)
                                .center_y()
                                .child(Skeleton::rect(ew.min(width), 12.0, RADIUS_PILL)),
                        )
                        .child(
                            Skeleton::rect(
                                width,
                                width + crate::music_look::PICK_BAND_H,
                                RADIUS_COVER,
                            )
                            .key(format!("music-wait-pick-{j}")),
                        )
                })),
        )
}

pub(crate) fn wait_view(s: &AppState, f: Frame) -> El {
    stack(Space::SECTION)
        .key("music-wait-bones")
        .child(picks_skeleton(s, f))
        .child(shelf_skeleton(f, "music-wait-recent", 0))
}

pub(crate) fn music_wait_room(s: &AppState, f: Frame) -> El {
    let title = PageTitle::new("Home")
        .key("music-wait-head")
        .title_key("music-page-title")
        .for_width(f.content_w);
    el().key("music-room").w_full().h_full().child(
        PageScaffold::new(f.vw)
            .scroll_key("music-wait-main")
            .title(title)
            .bottom(PageBottom::Standard)
            .child(wait_view(s, f))
            .build(),
    )
}

pub(crate) fn folder_title(s: &AppState) -> Option<String> {
    let top = s.media.music_folder_stack.last()?;
    Some(
        s.media
            .music_folder_ref
            .as_ref()
            .map(|f| f.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| top.title.clone()),
    )
}

pub(crate) fn filter_select(s: &AppState) -> Option<El> {
    let options = if s.media.music_library_top_filters.is_empty() {
        &s.media.music_library_filters
    } else {
        &s.media.music_library_top_filters
    };
    if options.is_empty() && s.media.music_library_sorts.is_empty() {
        return None;
    }
    let shown = options
        .iter()
        .find(|f| f.id == s.media.music_library_filter)
        .map(|f| f.name.as_str());
    let order = s
        .media
        .music_library_sorts
        .iter()
        .find(|so| so.id == s.media.music_library_sort)
        .map(|so| so.name.as_str());
    let label = match (shown, order) {
        (Some(a), Some(b)) => format!("{a} · {b}"),
        (Some(a), None) => a.to_string(),
        (None, Some(b)) => b.to_string(),
        (None, None) => "All".to_string(),
    };
    let open = matches!(s.media.music_menu, Some(MusicMenu::LibraryShowSort));
    let name = format!("Filter and sort your library: {label}");
    Some(
        IconBtn::plain("music-lib-filter", name, icon_filter(16.0, FG))
            .expanded(open)
            .on_press(|s: &mut AppState| {
                s.media.music_menu = match s.media.music_menu {
                    Some(MusicMenu::LibraryShowSort) => None,
                    _ => Some(MusicMenu::LibraryShowSort),
                };
            }),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LibraryLook {
    Covers,
    Rows,
}

fn library_look(cards: &[PlayerCard]) -> LibraryLook {
    let covers = !cards.is_empty()
        && cards.iter().all(|c| {
            matches!(
                c.kind.as_str(),
                "album" | "artist" | "show" | "playlist" | "collection" | "folder"
            )
        });
    if covers {
        LibraryLook::Covers
    } else {
        LibraryLook::Rows
    }
}

fn library_cover(s: &AppState, f: Frame, i: usize, width: f32) -> El {
    let Some(card) = s.media.music_library.get(i) else {
        return el().key(format!("music-lib-empty-{i}")).w(width);
    };
    let more_key = format!("music-lib-{i}-more");
    let lib_key = format!("music-lib-{i}");
    let hovered = s.media.music_hover_card.as_deref() == Some(lib_key.as_str())
        || s.media.music_hover_control.as_deref() == Some(lib_key.as_str());
    let folders = s.media.music_service.has_folders();
    let in_folder = !s.media.music_folder_stack.is_empty();
    let menu = folders.then(|| MusicMenu::LibraryRow {
        card: card.clone(),
        in_folder,
        anchor_key: more_key.clone(),
    });
    let more = menu.clone().map(|menu| {
        let open = matches!(
            s.media.music_menu,
            Some(MusicMenu::LibraryRow { ref anchor_key, .. }) if anchor_key == &more_key
        );
        let control_lib_key = lib_key.clone();
        let button = IconBtn::plain(
            more_key.clone(),
            format!("More for {}", card.title),
            icon_more_horiz(16.0, FG),
        )
        .size_px(32.0)
        .icon_size(16.0)
        .on_art(true)
        .expanded(open);
        let button = button.on_press(move |s: &mut AppState| {
            let same = matches!(
                (&s.media.music_menu, &menu),
                (
                    Some(MusicMenu::LibraryRow { anchor_key: a, .. }),
                    MusicMenu::LibraryRow { anchor_key: b, .. }
                ) if a == b
            );
            s.media.music_menu = if same { None } else { Some(menu.clone()) };
        });
        let button = button.on_hover_change(move |s: &mut AppState, inside, _| {
            if inside {
                s.media.music_hover_control = Some(control_lib_key.clone());
            } else if s.media.music_hover_control.as_deref() == Some(control_lib_key.as_str()) {
                s.media.music_hover_control = None;
            }
        });
        if exo_kit::glass::liquid() {
            exo_kit::glass::portal_above_capture(
                format!("{more_key}-anchor"),
                32.0,
                32.0,
                button,
                open || hovered,
            )
        } else {
            exo_kit::art_disc(32.0, button)
        }
    });
    let (cover, caption) = card_tile_ref(
        s,
        f,
        (
            format!("music-lib-{i}"),
            format!("music-lib-play-{i}"),
            CardRef::Library(i),
        ),
        card,
        width,
        more,
        menu,
    );
    col()
        .key(format!("music-lib-cell-{i}"))
        .w(width)
        .child(cover)
        .child(caption)
}

pub(crate) fn library_page(s: &AppState, f: Frame) -> El {
    let count = s.media.music_library.len();
    let mut body = col().key("music-library").w_full();
    if !s.media.music_folder_stack.is_empty() {
        body = body.child(
            row().w_full().mb(SPACE_16).child(
                Btn::plain("music-folder-back", "Library")
                    .aria_label("Back to the folder above")
                    .pad_x(0.0)
                    .icon(icon_chevron_left(16.0, FG))
                    .on_press(|s: &mut AppState| s.music_folder_back()),
            ),
        );
    }
    body = body.child(el().h(SPACE_8));
    if let Some(notice) = library_notices(s) {
        body = body.child(el().w_full().py(SPACE_8).child(notice));
    }
    if s.media.music_folder_naming.as_deref() == Some("new") {
        body = body.child(folder_name_row(s, "music-folder-new-input"));
    }
    if count == 0 {
        if s.media.music_library_error.is_some() {
            return body;
        }
        return body.child(if s.media.music_library_loaded {
            el().w_full().py(SPACE_48).center().child(
                el().w_full().max_w(READING_MAX_W).child(
                    EmptyState::new(
                        "Nothing in your library yet",
                        "Playlists, albums, and artists you save will show up here.",
                    )
                    .key("music-library-empty")
                    .action(
                        Btn::primary("music-library-empty-refresh", "Refresh")
                            .on_press(|s: &mut AppState| s.load_music_library()),
                    )
                    .build(),
                ),
            )
        } else {
            rows_skeleton("music-library-wait", 6)
        });
    }
    let ground = f.ground;
    match library_look(&s.media.music_library) {
        LibraryLook::Covers => {
            let (columns, width) = tile_columns(f);
            let lines = count.div_ceil(columns);
            let line_h = width + 10.0 + scaled(18.0) + 2.0 + scaled(16.0) + 24.0;
            body.child(
                col()
                    .key("music-library-rows")
                    .w_full()
                    .pt(SPACE_16)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        lines,
                        line_h,
                        |_s: &AppState, r| Cow::Owned(format!("music-lib-line-{r}")),
                        move |s: &AppState, r| {
                            let _scope = GroundScope::enter(ground);
                            let start = r * columns;
                            let end = (start + columns).min(s.media.music_library.len());
                            row()
                                .w_full()
                                .h(line_h)
                                .gap(MUSIC_TILE_GAP)
                                .items_start()
                                .children((start..end).map(|i| library_cover(s, f, i, width)))
                        },
                    ),
            )
        }
        LibraryLook::Rows => {
            let columns = list_columns(f.content_w);
            let lines = count.div_ceil(columns);
            let line_h = scaled(ROW_H).max(ROW_H);
            let scale = f.scale;
            body.child(
                col()
                    .key("music-library-rows")
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        lines,
                        line_h,
                        |_s: &AppState, r| Cow::Owned(format!("music-lib-line-{r}")),
                        move |s: &AppState, r| {
                            let _scope = GroundScope::enter(ground);
                            let start = r * columns;
                            let end = (start + columns).min(s.media.music_library.len());
                            let cells = (start..end)
                                .filter_map(|i| {
                                    let card = s.media.music_library.get(i)?;
                                    Some(library_row(s, i, card, false, scale))
                                })
                                .collect();
                            list_rows(columns, cells).h(line_h)
                        },
                    ),
            )
        }
    }
}

fn more_button(key: &str, loading: bool, on_press: impl Fn(&mut AppState) + 'static) -> El {
    row().w_full().mt(SPACE_16).child(
        Btn::plain(key, if loading { "Loading…" } else { "Show more" })
            .busy(loading)
            .on_press(on_press),
    )
}

/// A single track table stops growing here. Wider rooms get a second table column instead, so
/// a 3440/3840px window never stretches one row's title across two to three thousand pixels.
const TRACK_TABLE_MAX_W: f32 = 1720.0;
/// Narrowest column that still fits the lead, a readable title, actions and a duration.
const TRACK_TABLE_MIN_COL_W: f32 = 820.0;

/// How many track tables a list of this width gets, and how wide each of them is.
fn track_columns(list_w: f32) -> (usize, f32) {
    let two = list_w >= scaled(TRACK_TABLE_MIN_COL_W) * 2.0 + SPLIT_GAP;
    if two {
        let each = ((list_w - SPLIT_GAP) * 0.5)
            .floor()
            .min(scaled(TRACK_TABLE_MAX_W));
        (2, each)
    } else {
        (1, single_track_table_w(list_w))
    }
}

/// Width of a single-column track table: uses the available space up to `TRACK_TABLE_MAX_W`
/// without dropping to the half-width column of a two-column split.
fn single_track_table_w(list_w: f32) -> f32 {
    list_w.floor().min(scaled(TRACK_TABLE_MAX_W))
}

fn album_width(list_w: f32, show_album: bool) -> f32 {
    if show_album && list_w >= ALBUM_COLUMN_FROM {
        (list_w * 0.26).clamp(180.0, 380.0).floor()
    } else {
        0.0
    }
}

fn date_width(list_w: f32, show_date: bool) -> f32 {
    if show_date && list_w >= DATE_COLUMN_FROM.max(1100.0) {
        (list_w * 0.13).clamp(112.0, 164.0).floor()
    } else {
        0.0
    }
}

fn has_track_dates(tracks: &[PlayerTrack]) -> bool {
    tracks
        .iter()
        .any(|t| !t.is_episode() && t.date.as_deref().is_some_and(|d| !d.trim().is_empty()))
}

fn format_track_date(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((day, _)) = trimmed.split_once('T')
        && day.len() == 10
    {
        return day.to_string();
    }
    trimmed.to_string()
}

fn track_head(first: &str, album_w: f32, date_w: f32, title_max_w: Option<f32>) -> El {
    let ink = if Ground::current().is_art() {
        fg_on_art()
    } else {
        fg_tertiary()
    };
    let font = type_section();
    let mut columns = Vec::new();
    if album_w > 0.0 {
        columns.push(el().w(album_w).child(text("Album").font(font).color(ink)));
    }
    if date_w > 0.0 {
        columns.push(
            el().w(date_w)
                .child(text("Date added").font(font).color(ink)),
        );
    }
    columns.push(el().w(MEDIA_ACTIONS_W));
    columns.push(
        row()
            .w(scaled(MEDIA_TIME_W))
            .justify_end()
            .role("img")
            .label("Duration")
            .child(icon_clock(16.0, ink)),
    );
    media_list_head_capped(first, title_max_w, columns)
}

pub(crate) fn songs_page(s: &AppState, f: Frame) -> El {
    let indices: Option<Rc<Vec<usize>>> = (!s.media.music_songs_removed.is_empty()).then(|| {
        Rc::new(
            s.media
                .music_songs_tracks
                .iter()
                .enumerate()
                .filter_map(|(raw_idx, t)| {
                    let k = if t.uid.is_empty() { &t.uri } else { &t.uid };
                    (!s.media.music_songs_removed.contains(k)).then_some(raw_idx)
                })
                .collect(),
        )
    });
    let shown_len = indices
        .as_ref()
        .map_or(s.media.music_songs_tracks.len(), |v| v.len());
    let total = (s.media.music_songs_total as usize)
        .saturating_sub(s.media.music_songs_removed.len())
        .max(shown_len);
    let first_playable = match indices.as_ref() {
        Some(idxs) => idxs
            .first()
            .and_then(|&idx| s.media.music_songs_tracks.get(idx)),
        None => s.media.music_songs_tracks.first(),
    }
    .filter(|t| t.playable);
    let sort_label = s
        .media
        .music_songs_sorts
        .iter()
        .find(|o| o.id == s.media.music_songs_sort)
        .map(|o| o.name.as_str())
        .unwrap_or("Sort");

    let mut play_btn = Btn::primary("music-songs-play", "Play")
        .icon(icon_play(16.0, PRIMARY_FG))
        .disabled(first_playable.is_none())
        .on_press(|s: &mut AppState| {
            if let Some(first) = s
                .media
                .music_songs_tracks
                .iter()
                .find(|t| {
                    let k = if t.uid.is_empty() { &t.uri } else { &t.uid };
                    !s.media.music_songs_removed.contains(k) && t.playable
                })
                .cloned()
            {
                let ctx = s.media.music_songs_context_uri.clone();
                let q = format!(
                    "{}|{}",
                    s.media.music_songs_sort, s.media.music_songs_applied_filter
                );
                s.music_play_uri_ordered(&first.uri, Some(&ctx), Some(0), Some(&q));
            }
        });
    if first_playable.is_none() {
        play_btn = play_btn.help("No song here can be played");
    }

    let filter_box = search_field(
        "music-songs-filter-input",
        &s.media.music_songs_filter,
        "Filter your songs",
    )
    .placeholder("Filter")
    .clear_key("music-songs-filter-clear")
    .clear_label("Clear filter")
    .width(220.0)
    .on_submit(|s: &mut AppState| s.load_music_songs(false))
    .on_edit_with_clear(
        |s: &mut AppState| &mut s.media.music_songs_filter,
        |s: &mut AppState| {
            s.media.music_songs_filter.text.clear();
            s.media.music_songs_filter.sync_invariants();
            s.load_music_songs(false);
        },
    )
    .key("music-songs-filter");

    let mut head = row()
        .w_full()
        .mb(SPACE_16)
        .gap(CONTROL_GAP)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(SPACE_12)
                .items_end()
                .children((total > 0).then(|| {
                    text(format!(
                        "{} {}",
                        format_commas(total as u64),
                        if total == 1 { "song" } else { "songs" }
                    ))
                    .font(type_detail())
                    .color(fg_tertiary())
                })),
        )
        .child(filter_box);

    if !s.media.music_songs_sorts.is_empty() {
        let sort_open = matches!(s.media.music_menu, Some(MusicMenu::SongsSort));
        head = head.child(
            IconBtn::plain(
                "music-songs-sort-btn",
                format!("Sort songs: {sort_label}"),
                icon_sort(16.0, FG),
            )
            .expanded(sort_open)
            .on_press(|s: &mut AppState| {
                s.media.music_menu = match s.media.music_menu {
                    Some(MusicMenu::SongsSort) => None,
                    _ => Some(MusicMenu::SongsSort),
                };
            }),
        );
    }
    head = head.child(play_btn);

    let mut body = col().w_full().child(head).children(play_error_banner(s));
    if let Some(ref err) = s.media.music_songs_error {
        body = body.child(
            row()
                .w_full()
                .mb(SPACE_12)
                .gap(CONTROL_GAP * 1.5)
                .center_y()
                .child(
                    text(err.clone())
                        .font(type_detail())
                        .color(bad())
                        .min_w(0.0)
                        .wrap(),
                )
                .child(
                    Btn::plain("music-songs-retry", "Try again")
                        .compact()
                        .on_press(|s: &mut AppState| s.load_music_songs(false)),
                ),
        );
    } else if !s.media.music_songs_loaded {
        body = body.child(rows_skeleton("music-songs-wait", 8));
    } else if total == 0 {
        let filtered = !s.media.music_songs_applied_filter.is_empty();
        let (title, detail) = if filtered {
            (
                format!("No songs match “{}”", s.media.music_songs_applied_filter),
                "Try a different filter or clear it to see all saved songs.",
            )
        } else {
            (
                "No songs in your library yet".into(),
                "Songs you save will show up here.",
            )
        };
        let empty = if filtered {
            EmptyState::new(title, detail)
                .key("music-songs-empty")
                .action(
                    Btn::primary("music-songs-empty-clear", "Clear filter").on_press(
                        |s: &mut AppState| {
                            s.media.music_songs_filter.text.clear();
                            s.media.music_songs_filter.sync_invariants();
                            s.media.music_songs_applied_filter.clear();
                            s.load_music_songs(false);
                        },
                    ),
                )
                .build()
        } else {
            EmptyState::new(title, detail)
                .key("music-songs-empty")
                .action(
                    Btn::primary("music-songs-empty-refresh", "Refresh")
                        .on_press(|s: &mut AppState| s.load_music_songs(false)),
                )
                .build()
        };
        body = body.child(
            el().w_full()
                .py(SPACE_48)
                .center()
                .child(el().w_full().max_w(READING_MAX_W).child(empty)),
        );
    }

    if shown_len > 0 {
        let liked_page = s.media.music_songs_liked;
        let whole = shown_len >= total;
        let selected_song = (!s.media.music_track_uri.is_empty())
            .then(|| {
                (0..shown_len).find(|&i| {
                    let raw = indices.as_ref().map_or(i, |idxs| idxs[i]);
                    s.media
                        .music_songs_tracks
                        .get(raw)
                        .is_some_and(|t| t.uri == s.media.music_track_uri)
                })
            })
            .flatten();
        let (cols, two_col_w) = track_columns(f.content_w + MEDIA_ROW_PAD_X * 2.0);
        let two = cols == 2 && shown_len >= MUSIC_TRACK_TWO_COL_MIN_COUNT;
        if two {
            let split = shown_len.div_ceil(2);
            let col_w = two_col_w;
            let album_w = album_width(col_w, true);
            let date_w = date_width(col_w, has_track_dates(&s.media.music_songs_tracks));
            let spec = SongsRowsSpec {
                total: shown_len,
                whole,
                liked_page,
                album_w,
                date_w,
                ground: f.ground,
                scale: f.scale,
            };
            let left_col = col()
                .w(col_w)
                .min_w(0.0)
                .child(track_head("", album_w, date_w, None))
                .child(songs_rows_range(
                    &indices,
                    selected_song,
                    spec,
                    0,
                    split,
                    "music-songs-rows",
                ));
            let right_col = col()
                .w(col_w)
                .min_w(0.0)
                .child(track_head("", album_w, date_w, None))
                .child(songs_rows_range(
                    &indices,
                    selected_song,
                    spec,
                    split,
                    shown_len,
                    "music-songs-rows-right",
                ));
            let down_from = split.saturating_sub(1);
            let up_to = split;
            let cols_row = row()
                .key("music-songs-heads")
                .w(col_w * 2.0 + SPLIT_GAP)
                .gap(SPLIT_GAP)
                .items_start()
                .child(left_col)
                .child(right_col)
                .on_key(
                    move |_s: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
                        // The right column starts the second half of the list, so Down at the
                        // foot of the left column continues with the next track instead of
                        // jumping below the table, and Up returns.
                        let down_key = format!("music-song-row-{down_from}");
                        let up_key = format!("music-song-row-{up_to}");
                        if ev.key == Key::Down && tx.focused() == Some(down_key.as_str()) {
                            tx.focus(up_key.clone(), false);
                            tx.scroll_into_view(up_key);
                            return true;
                        }
                        if ev.key == Key::Up && tx.focused() == Some(up_key.as_str()) {
                            tx.focus(down_key.clone(), false);
                            tx.scroll_into_view(down_key);
                            return true;
                        }
                        false
                    },
                );
            body = body.child(el().mx(-MEDIA_ROW_PAD_X).child(cols_row));
        } else {
            let single_w = single_track_table_w(f.content_w);
            let table_w = single_w + MEDIA_ROW_PAD_X * 2.0;
            let album_w = album_width(single_w, true);
            let date_w = date_width(single_w, has_track_dates(&s.media.music_songs_tracks));
            let spec = SongsRowsSpec {
                total: shown_len,
                whole,
                liked_page,
                album_w,
                date_w,
                ground: f.ground,
                scale: f.scale,
            };
            let list = songs_rows_range(
                &indices,
                selected_song,
                spec,
                0,
                shown_len,
                "music-songs-rows",
            )
            .max_w(table_w);
            let head = el()
                .key("music-songs-head")
                .w_full()
                .child(track_head("", album_w, date_w, None));
            let table = col().w_full().max_w(table_w).child(head).child(list);
            body = body.child(el().mx(-MEDIA_ROW_PAD_X).child(table));
        }

        if s.media.music_songs_tracks.len() < total {
            let loading = s.media.music_songs_loading_more;
            body = body.child(more_button("music-songs-more", loading, |s| {
                s.load_music_songs(true)
            }));
        }
    }

    body
}

#[derive(Clone, Copy)]
struct SongsRowsSpec {
    total: usize,
    whole: bool,
    liked_page: bool,
    album_w: f32,
    date_w: f32,
    ground: Ground,
    scale: f32,
}

fn songs_track_row(
    s: &AppState,
    indices: &Option<Rc<Vec<usize>>>,
    spec: &SongsRowsSpec,
    idx: usize,
) -> El {
    let _scope = GroundScope::enter(spec.ground);
    let raw_idx = match indices.as_ref() {
        Some(idxs) => match idxs.get(idx) {
            Some(&raw) => raw,
            None => return col(),
        },
        None => idx,
    };
    let Some(track) = s.media.music_songs_tracks.get(raw_idx) else {
        return col();
    };
    track_row_full(
        s,
        TrackRowArgs {
            idx,
            total: spec.total,
            track,
            source: TrackSource::Song(raw_idx),
            show_album: true,
            album_w: spec.album_w,
            date_w: spec.date_w,
            title_max_w: None,
            page_artists: None,
            numbered: false,
            liked_page: spec.liked_page,
            can_move: false,
            whole: spec.whole,
            scale: spec.scale,
            key_prefix: "music-song-row",
        },
    )
}

/// One virtual column of saved songs (`start..end`). Two-column layout renders two of these
/// side by side so Tab, Gamepad D-pad, and Arrow keys follow the track list top to bottom,
/// left column first.
fn songs_rows_range(
    indices: &Option<Rc<Vec<usize>>>,
    selected: Option<usize>,
    spec: SongsRowsSpec,
    start: usize,
    end: usize,
    key: &'static str,
) -> El {
    let range_len = end.saturating_sub(start);
    let indices_for_build = indices.clone();
    let mut list = col()
        .key(key)
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            range_len,
            row_height(false),
            move |_s: &AppState, offset| Cow::Owned(format!("music-song-row-{}", start + offset)),
            move |s: &AppState, offset| {
                songs_track_row(s, &indices_for_build, &spec, start + offset)
            },
        );
    if let Some(sel) = selected
        && sel >= start
        && sel < end
    {
        let sel_key = format!("music-song-row-{sel}");
        list = list.virtual_selected_row(Some(sel_key.as_str()));
    }
    list
}
fn row_height(numbered: bool) -> f32 {
    let base = if numbered {
        MEDIA_ROW_H
    } else {
        MEDIA_ROW_TALL_H
    };
    scaled(base).max(base)
}

const SEARCH_GROUPS: [(&str, &str); 7] = [
    ("artists", "Artists"),
    ("albums", "Albums"),
    ("playlists", "Playlists"),
    ("stations", "Stations"),
    ("videos", "Music videos"),
    ("shows", "Podcasts"),
    ("audiobooks", "Audiobooks"),
];

fn search_group_cards<'a>(data: &'a PlayerViewData, key: &str) -> &'a [PlayerCard] {
    match key {
        "artists" => &data.artists,
        "albums" => &data.albums,
        "playlists" => &data.playlists,
        "stations" => &data.stations,
        "videos" => &data.videos,
        "shows" => &data.shows,
        "audiobooks" => &data.audiobooks,
        _ => &[],
    }
}

fn kind_display(kind: &str) -> &'static str {
    match kind {
        "artist" => "Artist",
        "album" => "Album",
        "playlist" => "Playlist",
        "show" => "Podcast",
        "episode" => "Episode",
        "track" => "Song",
        "station" => "Station",
        _ => "",
    }
}

fn track_stack(
    s: &AppState,
    f: Frame,
    tracks: &[PlayerTrack],
    prefix: &'static str,
    show_album: bool,
    album_w: f32,
    is_episodes: bool,
) -> El {
    let count = tracks.len();
    col()
        .w_full()
        .children(tracks.iter().enumerate().map(|(i, t)| {
            track_row_full(
                s,
                TrackRowArgs {
                    idx: i,
                    total: count,
                    track: t,
                    source: if is_episodes {
                        TrackSource::PageEpisode(i)
                    } else {
                        TrackSource::PageTrack(i)
                    },
                    show_album,
                    album_w,
                    date_w: 0.0,
                    title_max_w: None,
                    page_artists: None,
                    numbered: false,
                    liked_page: false,
                    can_move: false,
                    whole: true,
                    scale: f.scale,
                    key_prefix: prefix,
                },
            )
        }))
}

pub(crate) fn search_page(s: &AppState, f: Frame, data: &PlayerViewData) -> El {
    let query = s.media.music_search_edit.text.trim().to_string();
    let only = s.media.music_search_only.as_str();
    let filter = data.filter.as_deref().unwrap_or("");
    let groups: Vec<(&str, &str)> = SEARCH_GROUPS
        .iter()
        .copied()
        .filter(|(k, _)| !search_group_cards(data, k).is_empty())
        .collect();
    let has_songs = !data.tracks.is_empty() || !data.episodes.is_empty();
    let top = data.top.first();

    let mut body = stack(Space::SECTION).children(play_error_banner(s));

    if !data.filters.is_empty() {
        let mut chips = Vec::with_capacity(data.filters.len() + 1);
        chips.push(
            Chip::new("music-search-f-all", "All", filter.is_empty())
                .on_press(|s: &mut AppState| s.music_set_search_filter(String::new())),
        );
        for opt in &data.filters {
            let oid = opt.id.clone();
            chips.push(
                Chip::new(
                    format!("music-search-f-{}", opt.id),
                    &opt.name,
                    filter == opt.id,
                )
                .on_press(move |s: &mut AppState| s.music_set_search_filter(oid.clone())),
            );
        }
        body = body.child(el().w_full().child(chip_row(chips)));
    } else {
        let mut kinds: Vec<(&str, &str)> = Vec::new();
        if !data.tracks.is_empty() {
            kinds.push(("tracks", "Songs"));
        }
        kinds.extend(groups.iter().copied());
        if !data.episodes.is_empty() {
            kinds.push(("episodes", "Episodes"));
        }
        if kinds.len() > 1 {
            let mut chips = Vec::with_capacity(kinds.len() + 1);
            chips.push(
                Chip::new("music-search-k-all", "All", only.is_empty())
                    .on_press(|s: &mut AppState| s.media.music_search_only.clear()),
            );
            for (kid, kname) in kinds {
                let kid_owned = kid.to_string();
                chips.push(
                    Chip::new(format!("music-search-k-{kid}"), kname, only == kid).on_press(
                        move |s: &mut AppState| s.media.music_search_only = kid_owned.clone(),
                    ),
                );
            }
            body = body.child(el().w_full().child(chip_row(chips)));
        }
    }

    if top.is_none() && groups.is_empty() && !has_songs {
        return body.child(
            el().w_full().py(SPACE_48).center().child(
                el().w_full().max_w(READING_MAX_W).child(
                    EmptyState::new(
                        format!("No results for “{query}”"),
                        "Check the spelling or try searching for another song, album, or artist.",
                    )
                    .key("music-search-empty")
                    .action(
                        Btn::primary("music-search-empty-clear", "Clear search").on_press(
                            |s: &mut AppState| {
                                s.media.music_search_edit.text.clear();
                                s.media.music_search_edit.sync_invariants();
                                s.media.music_search_only.clear();
                                s.media.music_page_data = None;
                                s.media.music_page_error = None;
                            },
                        ),
                    )
                    .build(),
                ),
            ),
        );
    }

    let whole = !filter.is_empty() || !only.is_empty();
    let songs_title = data
        .filters
        .iter()
        .find(|o| o.id == filter)
        .map(|o| o.name.as_str())
        .unwrap_or("Songs");
    let top_w = (f.content_w * 0.30).clamp(300.0, 480.0).floor();

    if only.is_empty()
        && let Some(top_card) = top
        && !data.tracks.is_empty()
        && !whole
        && f.content_w >= 860.0
    {
        let songs_w = f.content_w - top_w - SPLIT_GAP;
        body = body.child(
            row()
                .w_full()
                .gap(SPLIT_GAP)
                .items_start()
                .child(el().w(top_w).child(top_result(s, f, top_card)))
                .child(el().grow(1.0).w(0.0).min_w(0.0).child(search_songs_section(
                    s,
                    f,
                    SearchSongsSpec {
                        title: "Songs",
                        tracks: &data.tracks,
                        whole: false,
                        show_album: songs_w >= ALBUM_COLUMN_FROM,
                        is_episodes: false,
                        limit: 4,
                        width: songs_w,
                    },
                ))),
        );
    } else {
        if only.is_empty()
            && let Some(top_card) = top
        {
            body = body.child(el().w(top_w.max(420.0)).child(top_result(s, f, top_card)));
        }
        if (only.is_empty() || only == "tracks") && !data.tracks.is_empty() {
            body = body.child(search_songs_section(
                s,
                f,
                SearchSongsSpec {
                    title: songs_title,
                    tracks: &data.tracks,
                    whole,
                    show_album: true,
                    is_episodes: false,
                    limit: 6,
                    width: f.content_w,
                },
            ));
        }
    }

    for (g_idx, (key, name)) in groups.iter().enumerate() {
        if !only.is_empty() && only != *key {
            continue;
        }
        let cards = search_group_cards(data, key);
        if cards.is_empty() {
            continue;
        }
        let idx = 100 + g_idx;
        body = body.child(shelf(
            s,
            f,
            Shelf {
                id: format!("music-shelf-{idx}"),
                key: format!("music-card-{idx}"),
                title: name,
                items: cards,
                more: None,
                whole: !only.is_empty(),
            },
        ));
    }

    if (only.is_empty() || only == "episodes") && !data.episodes.is_empty() {
        body = body.child(search_songs_section(
            s,
            f,
            SearchSongsSpec {
                title: "Episodes",
                tracks: &data.episodes,
                whole,
                show_album: false,
                is_episodes: true,
                limit: 6,
                width: f.content_w,
            },
        ));
    }

    body
}

fn top_result(s: &AppState, f: Frame, card: &PlayerCard) -> El {
    let is_artist = card.kind == "artist";
    let art_r = if is_artist { RADIUS_PILL } else { RADIUS_COVER };
    let kind = kind_display(&card.kind);
    let sub = [kind, card.subtitle.as_str()]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let card_open = card.clone();
    let card_play = card.clone();
    let line = MediaRow::new("music-search-top", card.title.clone())
        .height(112.0)
        .divider(false)
        .lead(render_art(
            s,
            &card.image,
            Some(88.0),
            art_r,
            is_liked_card(s, card),
            f.scale,
        ))
        .sub_text(sub)
        .trailing(
            IconBtn::plain(
                "music-search-top-play",
                format!("Play {}", card.title),
                icon_play(20.0, FG),
            )
            .size_px(CONTROL_H_HERO)
            .on_press(move |s: &mut AppState| s.music_play_card(&card_play)),
        )
        .build_with(move |node| {
            node.on_press(move |s: &mut AppState| {
                if let Some(nav) = page_for_card(&card_open) {
                    s.music_open_nav(nav);
                } else {
                    s.music_play_card(&card_open);
                }
            })
        });
    col()
        .w_full()
        .child(shelf_head("Top result", None).min_h(CONTROL_H))
        .child(el().h(SHELF_HEAD_TO_CONTENT))
        .child(el().mx(-MEDIA_ROW_PAD_X).child(line))
}

struct SearchSongsSpec<'a> {
    title: &'a str,
    tracks: &'a [PlayerTrack],
    whole: bool,
    show_album: bool,
    is_episodes: bool,
    limit: usize,
    width: f32,
}

fn search_songs_section(s: &AppState, f: Frame, spec: SearchSongsSpec<'_>) -> El {
    let SearchSongsSpec {
        title,
        tracks,
        whole,
        show_album,
        is_episodes,
        limit,
        width,
    } = spec;
    let slice = if whole {
        tracks
    } else {
        &tracks[..tracks.len().min(limit)]
    };
    let count = slice.len();
    let table_w = single_track_table_w(width);
    let album_w = album_width(table_w, show_album);
    let ground = f.ground;
    let scale = f.scale;
    let rows = if whole && count > 20 {
        let list_key = if is_episodes {
            "music-search-episodes-rows"
        } else {
            "music-search-tracks-rows"
        };
        col()
            .key(list_key)
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                row_height(false),
                |_s: &AppState, i| Cow::Owned(format!("music-search-track-{i}")),
                move |s: &AppState, i| {
                    let _scope = GroundScope::enter(ground);
                    let Some(data) = s.media.music_page_data.as_ref() else {
                        return col();
                    };
                    let list = if is_episodes {
                        &data.episodes
                    } else {
                        &data.tracks
                    };
                    let Some(track) = list.get(i) else {
                        return col();
                    };
                    track_row_full(
                        s,
                        TrackRowArgs {
                            idx: i,
                            total: count,
                            track,
                            source: if is_episodes {
                                TrackSource::PageEpisode(i)
                            } else {
                                TrackSource::PageTrack(i)
                            },
                            show_album,
                            album_w,
                            date_w: 0.0,
                            title_max_w: None,
                            page_artists: None,
                            numbered: false,
                            liked_page: false,
                            can_move: false,
                            whole: true,
                            scale,
                            key_prefix: "music-search-track",
                        },
                    )
                },
            )
    } else {
        track_stack(
            s,
            f,
            slice,
            "music-search-track",
            show_album,
            album_w,
            is_episodes,
        )
    };
    col()
        .w_full()
        .child(shelf_head(title, None).min_h(CONTROL_H))
        .child(el().h(SHELF_HEAD_TO_CONTENT))
        .child(el().mx(-MEDIA_ROW_PAD_X).child(rows.max_w(table_w)))
}

pub(crate) fn browse_page(s: &AppState, f: Frame, data: &PlayerViewData) -> El {
    let title = match &s.media.music_nav {
        MusicNav::Browse {
            uri: Some(_),
            title,
        } => data
            .header
            .as_ref()
            .map(|h| h.title.clone())
            .filter(|t| !t.is_empty())
            .or_else(|| title.clone()),
        _ => None,
    };
    let empty = match &s.media.music_nav {
        MusicNav::Browse { uri: None, .. } => "Nothing new yet",
        _ => "Nothing here yet",
    };

    let mut body = stack(Space::SECTION).children(play_error_banner(s));
    if let Some(t) = title {
        body = body.child(
            text(t)
                .font(type_page_title())
                .color(FG)
                .role("heading")
                .wrap(),
        );
    }
    if !data.tracks.is_empty() {
        let count = data.tracks.len();
        let table_w = single_track_table_w(f.content_w);
        let album_w = album_width(table_w, true);
        let ground = f.ground;
        let scale = f.scale;
        let rows = if count > 20 {
            col()
                .key("music-browse-track-rows")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    row_height(false),
                    |_s: &AppState, i| Cow::Owned(format!("music-browse-track-{i}")),
                    move |s: &AppState, i| {
                        let _scope = GroundScope::enter(ground);
                        let Some(track) = s
                            .media
                            .music_page_data
                            .as_ref()
                            .and_then(|d| d.tracks.get(i))
                        else {
                            return col();
                        };
                        track_row_full(
                            s,
                            TrackRowArgs {
                                idx: i,
                                total: count,
                                track,
                                source: TrackSource::PageTrack(i),
                                show_album: true,
                                album_w,
                                date_w: 0.0,
                                title_max_w: None,
                                page_artists: None,
                                numbered: false,
                                liked_page: false,
                                can_move: false,
                                whole: true,
                                scale,
                                key_prefix: "music-browse-track",
                            },
                        )
                    },
                )
        } else {
            track_stack(
                s,
                f,
                &data.tracks,
                "music-browse-track",
                true,
                album_w,
                false,
            )
        };
        body = body.child(el().mx(-MEDIA_ROW_PAD_X).child(rows.max_w(table_w)));
    }

    let mut any_section = false;
    for (idx, section) in data.sections.iter().enumerate() {
        if section.items.is_empty() {
            continue;
        }
        any_section = true;
        if section.items.iter().all(|c| c.kind == "mood") {
            body = body.child(mood_section(idx, section));
        } else {
            body = body.child(shelf_section(s, f, 200 + idx, section));
        }
    }

    if !any_section && data.tracks.is_empty() {
        body = body.child(
            el().w_full().py(SPACE_48).center().child(
                el().w_full().max_w(READING_MAX_W).child(
                    EmptyState::new(empty, "Check back later or return to Home.")
                        .key("music-browse-empty")
                        .action(
                            Btn::primary("music-browse-empty-home", "Back to Home")
                                .on_press(|s: &mut AppState| s.music_reset_nav(MusicNav::Home)),
                        )
                        .build(),
                ),
            ),
        );
    }
    body
}

fn mood_section(idx: usize, section: &PlayerSection) -> El {
    let mut c = stack(Space::SHELF_TO_CONTENT);
    if !section.title.is_empty() {
        c = c.child(shelf_head(&section.title, None).min_h(CONTROL_H));
    }
    c.child(row().w_full().gap(CONTROL_GAP).flex_wrap().children(
        section.items.iter().enumerate().map(|(j, card)| {
            let uri = card.uri.clone();
            let title = card.title.clone();
            Btn::plain(format!("music-mood-{idx}-{j}"), card.title.clone()).on_press(
                move |s: &mut AppState| {
                    s.music_open_nav(MusicNav::Browse {
                        uri: Some(uri.clone()),
                        title: Some(title.clone()),
                    });
                },
            )
        }),
    ))
}

pub(crate) fn discography_page(s: &AppState, f: Frame, data: &PlayerViewData) -> El {
    let artist_name = match &s.media.music_nav {
        MusicNav::Discography { title, .. } => title.clone(),
        _ => String::new(),
    };
    let mut body = col().w_full().child(
        col()
            .w_full()
            .mb(SPACE_24)
            .gap(SPACE_4)
            .child(
                text("Discography")
                    .font(type_page_title())
                    .color(FG)
                    .role("heading"),
            )
            .children(
                (!artist_name.is_empty())
                    .then(|| text(artist_name).font(type_body()).color(fg_secondary())),
            ),
    );
    if !data.items.is_empty() {
        let (columns, width) = tile_columns(f);
        let tiles = data.items.iter().enumerate().map(|(j, card)| {
            card_tile_ref(
                s,
                f,
                (
                    format!("music-card-300-{j}"),
                    format!("music-card-300-play-{j}"),
                    CardRef::PageItem(j),
                ),
                card,
                width,
                None,
                None,
            )
        });
        body = body.child(tile_rows(columns, tiles));
        let total = data.total.unwrap_or(0) as usize;
        if data.items.len() < total {
            let loading = s.media.music_page_more_loading;
            body = body.child(more_button("music-discog-more", loading, |s| {
                s.load_music_page_more()
            }));
        }
    } else {
        body = body.child(
            el().w_full().py(SPACE_24).child(
                EmptyState::new("No releases yet", "Albums and singles will show up here.")
                    .key("music-discography-empty")
                    .action(
                        Btn::primary("music-discography-empty-back", "Go back")
                            .on_press(|s: &mut AppState| crate::music::go_back(s)),
                    )
                    .build(),
            ),
        );
    }
    if let Some(banner) = play_error_banner(s) {
        body = body.child(banner);
    }
    body
}

fn column_frame(f: Frame) -> (f32, f32) {
    let width = (f.main_w() - f.gutter * 2.0).max(240.0);
    (f.gutter, width)
}

fn pinned_back(s: &AppState, f: Frame) -> El {
    let (left, width) = column_frame(f);
    el().key("music-back-layer")
        .pin(Some(left), Some(ITEM_BACK_TOP), None, None)
        .w(width)
        .child(back_row(s))
}

pub(crate) fn detail_shell(s: &AppState, f: Frame, body: El) -> El {
    let offset = s.chrome.music_y.clone();
    el().key("music-detail")
        .w_full()
        .h_full()
        .child(
            col()
                .key("music-main-scroll")
                .on_scroll_offset(move |pos| offset.set(pos.offset[1]))
                .w_full()
                .h_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_resize_proportion(true)
                .scroll_margin(ITEM_TOP.max(DOCK_RESERVE))
                .scroll_fade(compact_scroll_fade())
                .child(
                    col()
                        .w_full()
                        .pt(ITEM_TOP + SPACE_4)
                        .px(f.gutter)
                        .pb(DOCK_RESERVE + PAGE_BOTTOM)
                        .child(body),
                )
                .exo_page_scroll_bar(),
        )
        .child(pinned_back(s, f))
}

fn page_kind(s: &AppState) -> (&str, &str, &str) {
    match &s.media.music_nav {
        MusicNav::Collection {
            uri, kind, title, ..
        } => (uri.as_str(), kind.as_str(), title.as_str()),
        _ => ("", "", ""),
    }
}

fn kind_word(kind: &str) -> &'static str {
    match kind {
        "album" => "Album",
        "playlist" => "Playlist",
        "show" => "Podcast",
        "collection" => "Collection",
        "artist" => "Artist",
        _ => "",
    }
}

fn release_year(date: Option<&str>) -> Option<&str> {
    let year = date?.get(..4)?;
    year.bytes().all(|b| b.is_ascii_digit()).then_some(year)
}

pub(crate) fn length_words(ms: f64) -> Option<String> {
    if !ms.is_finite() || ms < 30_000.0 {
        return None;
    }
    let minutes = (ms / 60_000.0).round() as u64;
    Some(if minutes < 60 {
        format!("{minutes} min")
    } else if minutes.is_multiple_of(60) {
        format!("{} hr", minutes / 60)
    } else {
        format!("{} hr {} min", minutes / 60, minutes % 60)
    })
}

fn count_words(kind: &str, count: usize) -> Option<String> {
    (count > 0).then(|| {
        let noun = if kind == "show" { "episode" } else { "song" };
        format!(
            "{} {noun}{}",
            format_commas(count as u64),
            if count == 1 { "" } else { "s" }
        )
    })
}

pub(crate) fn header_meta(kind: &str, header: &PlayerHeader, count: usize) -> Vec<String> {
    let counted = count_words(kind, count);
    let length = header.duration_ms.and_then(length_words);
    if header.artists.is_empty() {
        if !header.subtitle.is_empty() {
            return vec![header.subtitle.clone()];
        }
        return counted.into_iter().chain(length).collect();
    }
    let year = release_year(header.date.as_deref());
    let mut words: Vec<String> = header
        .subtitle
        .split(" · ")
        .map(str::trim)
        .filter(|part| {
            !part.is_empty()
                && Some(*part) != year
                && header.date.as_deref() != Some(*part)
                && !header
                    .artists
                    .iter()
                    .any(|a| a.name.eq_ignore_ascii_case(part))
                && *part
                    != header
                        .artists
                        .iter()
                        .map(|a| a.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
        })
        .map(String::from)
        .collect();
    let has = |words: &[String], needle: &str| words.iter().any(|w| w.contains(needle));
    if let Some(counted) = counted
        && !has(&words, " song")
        && !has(&words, " episode")
    {
        words.push(counted);
    }
    if let Some(length) = length
        && !has(&words, " min")
        && !has(&words, " hr")
    {
        words.push(length);
    }
    words
}

fn meta_dot() -> El {
    text("·").font(type_body()).color(fg_on_art()).mx(SPACE_2)
}

fn artist_link(key: String, artist: &PlayerArtist, style: rune::TextStyle, ink: rune::Color) -> El {
    if artist.uri.is_empty() {
        return text(artist.name.clone()).font(style).color(ink).truncate();
    }
    let uri = artist.uri.clone();
    let name = artist.name.clone();
    media_link(key, artist.name.clone(), artist.name.clone(), style, ink).on_press(
        move |s: &mut AppState| {
            s.music_open_nav(MusicNav::Collection {
                uri: uri.clone(),
                kind: "artist".into(),
                title: name.clone(),
                edit: false,
            });
        },
    )
}

fn header_words(s: &AppState, f: Frame, header: &PlayerHeader, count: usize, width: f32) -> El {
    let (_, kind, nav_title) = page_kind(s);
    let title = if header.title.is_empty() {
        nav_title
    } else {
        header.title.as_str()
    };
    let kind_line = match (kind_word(kind), release_year(header.date.as_deref())) {
        ("", Some(y)) => y.to_string(),
        (k, Some(y)) => format!("{k} · {y}"),
        (k, None) => k.to_string(),
    };

    let mut words = col().key("music-item-words").w(width).min_w(0.0);
    if !kind_line.is_empty() {
        words = words.child(text(kind_line).font(type_section()).color(fg_on_art()));
    }
    words = words.child(
        text(title.to_string())
            .font(type_item_title(f.main_w()))
            .color(FG)
            .role("heading")
            .w_full()
            .max_lines(3)
            .wrap()
            .mt(SPACE_8),
    );
    let meta = header_meta(kind, header, count);
    if !meta.is_empty() || !header.artists.is_empty() {
        let mut line = row()
            .w_full()
            .mt(SPACE_12)
            .gap(SPACE_8)
            .center_y()
            .flex_wrap();
        for (i, artist) in header.artists.iter().enumerate() {
            line = line.child(artist_link(
                format!("music-page-artist-{i}"),
                artist,
                type_control(),
                FG,
            ));
        }
        for (i, part) in meta.into_iter().enumerate() {
            if i > 0 || !header.artists.is_empty() {
                line = line.child(meta_dot());
            }
            line = line.child(
                text(part)
                    .font(type_body())
                    .color(fg_on_art())
                    .max_w(width)
                    .wrap(),
            );
        }
        words = words.child(line);
    }
    if !header.badges.is_empty() {
        words = words.child(
            row()
                .mt(SPACE_12)
                .gap(SPACE_8)
                .flex_wrap()
                .children(header.badges.iter().map(|b| Tag::new(b.clone()).build())),
        );
    }
    if let Some(ref desc) = header.description
        && !desc.is_empty()
    {
        words = words.child(
            text(desc.clone())
                .font(type_detail())
                .color(fg_on_art())
                .w_full()
                .max_lines(3)
                .wrap()
                .mt(SPACE_12),
        );
    }
    words
}

fn page_actions(
    s: &AppState,
    header: &PlayerHeader,
    context: &str,
    can_play: bool,
    width: f32,
) -> El {
    let (pills, widths) = page_pills(s, header, context, can_play);
    action_row(pills, &widths, width)
}

fn word_width(label: &str) -> f32 {
    rune::text::advance(label, type_control()) + CONTROL_PAD_X * 2.0 + 16.0 + CONTROL_ICON_GAP
}

fn hero_word_width(label: &str) -> f32 {
    rune::text::advance(label, type_control()) + PRIMARY_HERO_PAD_X * 2.0 + 18.0 + CONTROL_ICON_GAP
}

fn page_pills(
    s: &AppState,
    header: &PlayerHeader,
    context: &str,
    can_play: bool,
) -> (Vec<El>, Vec<f32>) {
    let (page_uri, kind, nav_title) = page_kind(s);
    let svc = s.media.music_service;
    let is_artist = kind == "artist";
    let title = if header.title.is_empty() {
        nav_title
    } else {
        header.title.as_str()
    };
    let play_context = context.to_string();
    let play_pending = s.media.music_play_pending.is_some();
    let play_label = if play_pending { "Starting…" } else { "Play" };
    let mut play = Btn::primary("music-page-play", play_label)
        .hero()
        .icon(icon_play(18.0, PRIMARY_FG))
        .busy(play_pending)
        .disabled(!can_play)
        .on_press(move |s: &mut AppState| s.music_play_context(&play_context));
    if !can_play {
        play = play.help("Nothing here can be played");
    }
    let shuffle_context = context.to_string();
    let shuffle_uri = if header.uri.is_empty() {
        page_uri.to_string()
    } else {
        header.uri.clone()
    };
    let shuffle = IconBtn::plain("music-page-shuffle-btn", "Shuffle", icon_shuffle(16.0, FG))
        .on_art(true)
        .icon_size(16.0)
        .disabled(!can_play)
        .on_press(move |s: &mut AppState| s.music_shuffle_page(&shuffle_context, &shuffle_uri))
        .help(if can_play {
            "Shuffle"
        } else {
            "Shuffle. Nothing here can be played"
        });
    let mut pills = vec![play, shuffle];
    let mut widths = vec![hero_word_width(play_label), CONTROL_H];

    if svc.has_station()
        && let Some(ref station_uri) = header.station
        && !station_uri.is_empty()
    {
        let station = station_uri.clone();
        pills.push(
            Btn::plain("music-page-station", "Station")
                .on_art(true)
                .pad_x(CONTROL_PAD_X)
                .on_press(move |s: &mut AppState| {
                    s.music_act_simple("station", json!({ "uri": station }))
                }),
        );
        widths.push(word_width("Station"));
    }

    if let Some(save_act) = save_action_for(kind, header, svc) {
        let saved = s
            .media
            .music_page_saved
            .unwrap_or_else(|| header.saved.unwrap_or(false));
        let uri = header.uri.clone();
        let toggle = move |s: &mut AppState| {
            let next = !saved;
            s.media.music_page_saved = Some(next);
            s.music_act_simple(save_act, json!({ "uri": uri, "on": next }));
        };
        if is_artist && !svc.has_station() {
            widths.push(word_width("Follow"));
            pills.push(
                Btn::plain("music-page-save", "Follow")
                    .on_art(true)
                    .pad_x(CONTROL_PAD_X)
                    .icon(icon_heart_outline(16.0, FG))
                    .checked_icon(exo_kit::icon_heart(16.0, FG))
                    .checked(saved)
                    .on_press(toggle),
            );
        } else {
            let (name, off, on) = if is_artist {
                (
                    "Favorite",
                    icon_heart_outline(16.0, FG),
                    exo_kit::icon_heart(16.0, FG),
                )
            } else if svc.has_library() {
                ("Add to library", icon_plus(16.0, FG), icon_check(16.0, FG))
            } else {
                (
                    "Save",
                    icon_heart_outline(16.0, FG),
                    exo_kit::icon_heart(16.0, FG),
                )
            };
            widths.push(CONTROL_H);
            pills.push(
                IconBtn::plain("music-page-save", name, off)
                    .on_art(true)
                    .icon_size(16.0)
                    .checked_icon(on)
                    .checked(saved)
                    .on_press(toggle),
            );
        }
    }

    let more_open = matches!(s.media.music_menu, Some(MusicMenu::PageMore { .. }));
    pills.push(
        IconBtn::plain(
            "music-page-more-btn",
            format!("More for {title}"),
            icon_more_horiz(16.0, FG),
        )
        .on_art(true)
        .icon_size(16.0)
        .answer(s.answers.get("music-page-more-btn"))
        .expanded(more_open)
        .on_press(|s: &mut AppState| {
            s.media.music_menu = match s.media.music_menu {
                Some(MusicMenu::PageMore { .. }) => None,
                _ => Some(MusicMenu::PageMore {
                    anchor_key: "music-page-more-btn".into(),
                }),
            };
        }),
    );
    widths.push(CONTROL_H);
    (pills, widths)
}

fn action_row(pills: Vec<El>, widths: &[f32], width: f32) -> El {
    let mut row_el = row()
        .key("music-page-actions")
        .w(width)
        .gap(CONTROL_GAP)
        .center_y()
        .flex_wrap();
    if !exo_kit::glass::liquid() {
        return row_el.children(pills);
    }
    for (i, pill) in pills.into_iter().enumerate() {
        let height = if i == 0 { CONTROL_H_HERO } else { CONTROL_H };
        let pill_w = widths.get(i).copied().unwrap_or(height);
        row_el = row_el.child(exo_kit::glass::portal_above_capture(
            format!("music-page-action-anchor-{i}"),
            pill_w,
            height,
            pill,
            true,
        ));
    }
    row_el
}

fn page_notes(s: &AppState, header: &PlayerHeader) -> Option<El> {
    let downloaded = header.downloaded.as_ref().and_then(|dl| {
        if dl.as_bool() == Some(true) {
            Some("Downloaded")
        } else if dl.as_str() == Some("downloading") {
            Some("Downloading")
        } else {
            None
        }
    });
    let failed = s.media.music_page_failed.clone();
    if downloaded.is_none() && failed.is_none() {
        return None;
    }
    Some(
        col()
            .key("music-page-notes")
            .gap(SPACE_8)
            .children(downloaded.map(|words| {
                row()
                    .gap(INLINE_GAP)
                    .center_y()
                    .child(icon_download(16.0, good()))
                    .child(text(words).font(type_detail()).color(FG))
            }))
            .children(play_error_banner(s).or_else(|| {
                failed.map(|words| text(words).font(type_detail()).color(bad()).wrap())
            })),
    )
}

fn has_page_notes(s: &AppState, header: &PlayerHeader) -> bool {
    let downloaded = header
        .downloaded
        .as_ref()
        .is_some_and(|dl| dl.as_bool() == Some(true) || dl.as_str() == Some("downloading"));
    downloaded || s.media.music_page_failed.is_some()
}

fn visible_tracks(s: &AppState, data: &PlayerViewData) -> Option<Rc<Vec<usize>>> {
    (!s.media.music_page_removed.is_empty()).then(|| {
        Rc::new(
            data.tracks
                .iter()
                .enumerate()
                .filter_map(|(raw_idx, t)| {
                    let k = if t.uid.is_empty() { &t.uri } else { &t.uid };
                    (!s.media.music_page_removed.contains(k)).then_some(raw_idx)
                })
                .collect(),
        )
    })
}

fn has_visible_tracks(s: &AppState, data: &PlayerViewData) -> bool {
    if s.media.music_page_removed.is_empty() {
        return !data.tracks.is_empty();
    }
    data.tracks.iter().any(|t| {
        let k = if t.uid.is_empty() { &t.uri } else { &t.uid };
        !s.media.music_page_removed.contains(k)
    })
}

fn page_context<'a>(s: &'a AppState, data: &'a PlayerViewData) -> &'a str {
    data.context_uri
        .as_deref()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| page_kind(s).0)
}

struct PageTrackRowsSpec {
    indices: Option<Rc<Vec<usize>>>,
    start: usize,
    end: usize,
    shown: usize,
    album_w: f32,
    date_w: f32,
    title_max_w: Option<f32>,
    rows_key: &'static str,
}

fn page_track_rows_range(
    s: &AppState,
    f: Frame,
    data: &PlayerViewData,
    spec: PageTrackRowsSpec,
) -> El {
    let PageTrackRowsSpec {
        indices,
        start,
        end,
        shown,
        album_w,
        date_w,
        title_max_w,
        rows_key,
    } = spec;
    let (_, kind, _) = page_kind(s);
    let is_album = kind == "album";
    let is_show = kind == "show";
    let is_collection = kind == "collection";
    let has_editable = data
        .header
        .as_ref()
        .is_some_and(|h| h.editable.unwrap_or(false));
    let can_move = has_editable
        && s.media.music_service.has_playlists()
        && s.media.music_page_removed.is_empty();
    let total = data.total.unwrap_or(0) as usize;
    let whole = shown >= total;
    let ground = f.ground;
    let scale = f.scale;
    let show_album = !is_album && !is_show;
    let range_len = end.saturating_sub(start);
    let selected_track = (!s.media.music_track_uri.is_empty())
        .then(|| {
            (start..end).find(|&i| {
                let raw = indices.as_ref().map_or(i, |idxs| idxs[i]);
                data.tracks
                    .get(raw)
                    .is_some_and(|t| t.uri == s.media.music_track_uri)
            })
        })
        .flatten();
    let mut rows = col()
        .key(rows_key)
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            range_len,
            row_height(is_album),
            move |_s: &AppState, offset| Cow::Owned(format!("music-page-track-{}", start + offset)),
            move |s: &AppState, offset| {
                let _scope = GroundScope::enter(ground);
                let i = start + offset;
                let raw_idx = match indices.as_ref() {
                    Some(idxs) => match idxs.get(i) {
                        Some(&raw) => raw,
                        None => return col(),
                    },
                    None => i,
                };
                let Some(data) = s.media.music_page_data.as_ref() else {
                    return col();
                };
                let Some(track) = data.tracks.get(raw_idx) else {
                    return col();
                };
                track_row_full(
                    s,
                    TrackRowArgs {
                        idx: i,
                        total: shown,
                        track,
                        source: TrackSource::PageTrack(raw_idx),
                        show_album,
                        album_w,
                        date_w,
                        title_max_w,
                        page_artists: if is_album {
                            data.header.as_ref().map(|h| h.artists.as_slice())
                        } else {
                            None
                        },
                        numbered: is_album,
                        liked_page: is_collection,
                        can_move,
                        whole,
                        scale,
                        key_prefix: "music-page-track",
                    },
                )
            },
        );
    if let Some(sel) = selected_track {
        let sel_key = format!("music-page-track-{sel}");
        rows = rows.virtual_selected_row(Some(sel_key.as_str()));
    }
    rows
}

fn has_page_shelves(data: &PlayerViewData) -> bool {
    !data.albums.is_empty()
        || !data.singles.is_empty()
        || !data.related.is_empty()
        || data.sections.iter().any(|sec| !sec.items.is_empty())
}

fn item_list(
    s: &AppState,
    f: Frame,
    data: &PlayerViewData,
    list_w: f32,
    facts_in_hero: bool,
) -> El {
    let (_, kind, _) = page_kind(s);
    let is_album = kind == "album";
    let is_show = kind == "show";
    let indices = visible_tracks(s, data);
    let shown = indices.as_ref().map_or(data.tracks.len(), |v| v.len());
    let total = data.total.unwrap_or(0) as usize;
    let show_dates = !is_album && !is_show && has_track_dates(&data.tracks);
    let (table_cols, table_w) = track_columns(list_w);
    let two_cols = table_cols == 2 && !is_show && shown >= MUSIC_TRACK_TWO_COL_MIN_COUNT;
    let mut list = col().key("music-item-list").w_full();
    if shown > 0 {
        if two_cols {
            let split = shown.div_ceil(2);
            let col_w = table_w;
            let col_album_w = album_width(col_w, !is_album);
            let head_first = if is_album { "#" } else { "" };
            let left_col = col()
                .w(col_w)
                .min_w(0.0)
                .child(track_head(head_first, col_album_w, 0.0, None))
                .child(page_track_rows_range(
                    s,
                    f,
                    data,
                    PageTrackRowsSpec {
                        indices: indices.clone(),
                        start: 0,
                        end: split,
                        shown,
                        album_w: col_album_w,
                        date_w: 0.0,
                        title_max_w: None,
                        rows_key: "music-page-track-rows",
                    },
                ));
            let right_col = col()
                .w(col_w)
                .min_w(0.0)
                .child(track_head(head_first, col_album_w, 0.0, None))
                .child(page_track_rows_range(
                    s,
                    f,
                    data,
                    PageTrackRowsSpec {
                        indices,
                        start: split,
                        end: shown,
                        shown,
                        album_w: col_album_w,
                        date_w: 0.0,
                        title_max_w: None,
                        rows_key: "music-page-track-rows-right",
                    },
                ));
            let down_from = split.saturating_sub(1);
            let up_to = split;
            list = list.child(
                row()
                    .key("music-item-track-cols")
                    .w_full()
                    .gap(SPLIT_GAP)
                    .items_start()
                    .child(left_col)
                    .child(right_col)
                    .on_key(
                        move |_s: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| {
                            // The right column starts the second half of the list, so Down at the
                            // foot of the left column continues with the next track number instead
                            // of jumping below the table, and Up returns.
                            let down_key = format!("music-page-track-{down_from}");
                            let up_key = format!("music-page-track-{up_to}");
                            if ev.key == Key::Down && tx.focused() == Some(down_key.as_str()) {
                                tx.focus(up_key.clone(), false);
                                return true;
                            }
                            if ev.key == Key::Up && tx.focused() == Some(up_key.as_str()) {
                                tx.focus(down_key.clone(), false);
                                return true;
                            }
                            false
                        },
                    ),
            );
        } else {
            let single_w = single_track_table_w(list_w);
            let album_w = album_width(single_w, !is_album && !is_show);
            let date_w = date_width(single_w, show_dates);
            let table = col()
                .w_full()
                .max_w(single_w)
                .child(track_head(
                    if is_album { "#" } else { "" },
                    album_w,
                    date_w,
                    None,
                ))
                .child(page_track_rows_range(
                    s,
                    f,
                    data,
                    PageTrackRowsSpec {
                        indices,
                        start: 0,
                        end: shown,
                        shown,
                        album_w,
                        date_w,
                        title_max_w: None,
                        rows_key: "music-page-track-rows",
                    },
                ));
            list = list.child(table);
        }
        let page_size = if is_show { 50 } else { 100 };
        if shown < total && data.tracks.len() >= page_size.min(total) {
            let loading = s.media.music_page_more_loading;
            list = list.child(more_button("music-page-show-more", loading, |s| {
                s.load_music_page_more()
            }));
        }
        if !facts_in_hero && let Some(ref header) = data.header {
            let facts = build_page_facts(header, total.max(shown));
            if !facts.is_empty() {
                list = list.child(el().px(MEDIA_ROW_PAD_X).child(facts_list(&facts)));
            }
        }
    } else {
        let (title, body) = if is_show {
            (
                "No episodes here yet",
                "Episodes in this show will appear here.",
            )
        } else {
            (
                "No songs here yet",
                "Songs in this collection will appear here.",
            )
        };
        list = list.child(
            el().px(MEDIA_ROW_PAD_X)
                .py(SPACE_24)
                .child(EmptyState::new(title, body).key("music-page-empty").build()),
        );
    }
    list
}

fn item_cover(s: &AppState, f: Frame, header: &PlayerHeader, size: f32) -> El {
    let (_, kind, _) = page_kind(s);
    el().key("music-item-cover")
        .size(size, size)
        .radius(RADIUS_COVER)
        .box_shadow(Shadow {
            y: 30.0,
            blur: 80.0,
            color: shadow_cover_lifted(),
            ..Shadow::default()
        })
        .child(render_art(
            s,
            &header.image,
            Some(size),
            RADIUS_COVER,
            kind == "collection",
            f.scale,
        ))
}

fn wrapped_lines(widths: impl Iterator<Item = f32>, gap: f32, room: f32) -> usize {
    let mut lines = 0;
    let mut used = 0.0;
    for width in widths {
        if lines == 0 || used + gap + width > room {
            lines += 1;
            used = width;
        } else {
            used += gap + width;
        }
    }
    lines
}

fn line_h(style: rune::TextStyle) -> f32 {
    if style.line_height > 0.0 {
        style.line_height
    } else {
        style.size * 1.25
    }
}

fn text_lines(words: &str, style: rune::TextStyle, room: f32) -> usize {
    let space = rune::text::advance(" ", style);
    let widths = words
        .split_whitespace()
        .map(|word| rune::text::advance(word, style));
    wrapped_lines(widths, space, room).min(3)
}

fn words_height(f: Frame, title: &str, header: &PlayerHeader, meta: &[String], width: f32) -> f32 {
    let big = type_item_title(f.main_w());
    let mut height =
        line_h(type_section()) + SPACE_8 + text_lines(title, big, width) as f32 * line_h(big);
    let body = type_body();
    if !header.artists.is_empty() || !meta.is_empty() {
        let dot = rune::text::advance("·", body) + SPACE_8;
        let widths = header
            .artists
            .iter()
            .map(|a| rune::text::advance(&a.name, body) + dot)
            .chain(meta.iter().map(|m| rune::text::advance(m, body) + dot));
        height += SPACE_12 + wrapped_lines(widths, SPACE_8, width + dot) as f32 * line_h(body);
    }
    if !header.badges.is_empty() {
        height += SPACE_12 + exo_kit::TAG_H;
    }
    if let Some(desc) = header.description.as_deref().filter(|d| !d.is_empty()) {
        let small = type_detail();
        height += SPACE_12 + text_lines(desc, small, width) as f32 * line_h(small);
    }
    height
}

fn hero_fit(
    s: &AppState,
    f: Frame,
    header: &PlayerHeader,
    count: usize,
    pills: &[f32],
    art: f32,
) -> (f32, f32) {
    let (_, kind, nav_title) = page_kind(s);
    let title = if header.title.is_empty() {
        nav_title
    } else {
        header.title.as_str()
    };
    let meta = header_meta(kind, header, count);
    let big = type_item_title(f.main_w());
    let word = header
        .title
        .split_whitespace()
        .map(|word| rune::text::advance(word, big))
        .fold(0.0, f32::max)
        .ceil()
        .min(f.content_w * 0.5);
    let column = art.max(word);
    let room = f.vh - ITEM_TOP - DOCK_RESERVE - SPACE_24;
    let notes = if has_page_notes(s, header) {
        ITEM_NOTES_TOP + line_h(type_detail())
    } else {
        0.0
    };
    let below = |width: f32| {
        let rows = wrapped_lines(pills.iter().copied(), CONTROL_GAP, width).max(1);
        ITEM_WORDS_TOP
            + words_height(f, title, header, &meta, width)
            + ITEM_ACTIONS_TOP
            + CONTROL_H_HERO
            + rows.saturating_sub(1) as f32 * (CONTROL_H + CONTROL_GAP)
            + notes
    };
    let fit = (room - below(column)).floor();
    if fit >= art {
        return (column, art);
    }
    if fit >= (art * 0.85).max(word) && room - below(fit) >= fit {
        return (fit, fit);
    }
    let wide = ITEM_WORDS_WIDE.min(f.content_w * 0.42).max(column).floor();
    let short = (room - below(wide))
        .floor()
        .clamp(ITEM_ART_FLOOR.min(art), art);
    (wide, short)
}

fn item_page_hash(s: &AppState, f: Frame, data: &PlayerViewData) -> u64 {
    let mut h = DefaultHasher::new();
    hash_frame(&mut h, f);
    s.effective_reduce_motion().hash(&mut h);
    s.image_cache.is_some().hash(&mut h);
    #[cfg(test)]
    s.images.borrow().len().hash(&mut h);
    s.media.music_item_art_gate.token().hash(&mut h);
    std::mem::discriminant(&s.media.music_service).hash(&mut h);
    page_kind(s).hash(&mut h);
    s.media.music_history.len().hash(&mut h);
    s.media.music_revision.hash(&mut h);
    s.media.music_track_likes.len().hash(&mut h);
    s.media.music_track_less.len().hash(&mut h);
    s.media.music_track_in_lib.len().hash(&mut h);
    s.media.music_page_removed.hash(&mut h);
    s.media.music_track_uri.hash(&mut h);
    s.media.music_last_play_request.hash(&mut h);
    // Shelf covers on a detail page show their glass play button on hover (card_tile_ref).
    s.media.music_hover_card.hash(&mut h);
    s.media.music_hover_control.hash(&mut h);
    s.media
        .playback
        .as_ref()
        .map(|p| (p.is_playing(), p.album.as_str()))
        .hash(&mut h);
    s.media.music_page_saved.hash(&mut h);
    s.answers.get("music-page-more-btn").hash(&mut h);
    s.media.music_page_failed.hash(&mut h);
    s.media.music_play_pending.is_some().hash(&mut h);
    s.media.music_page_more_loading.hash(&mut h);
    s.media
        .music_track_feedback
        .as_ref()
        .map(|(u, msg, err, _)| (u.as_str(), msg.as_str(), *err))
        .hash(&mut h);
    match &s.media.music_menu {
        Some(MusicMenu::TrackMore { anchor_key, .. }) => (1u8, Some(anchor_key.as_str())),
        Some(MusicMenu::CardMore { card, .. }) => (2u8, Some(card.uri.as_str())),
        Some(MusicMenu::PageMore { .. }) => (3u8, None),
        _ => (0u8, None),
    }
    .hash(&mut h);
    data.context_uri.hash(&mut h);
    data.total.hash(&mut h);
    if let Some(ref hdr) = data.header {
        true.hash(&mut h);
        hdr.uri.hash(&mut h);
        hdr.title.hash(&mut h);
        hdr.subtitle.hash(&mut h);
        hdr.image.hash(&mut h);
        hdr.description.hash(&mut h);
        hdr.owned.hash(&mut h);
        hdr.date.hash(&mut h);
        hdr.facts.hash(&mut h);
        hdr.copyright.hash(&mut h);
        hdr.duration_ms.map(f64::to_bits).hash(&mut h);
        hdr.label.hash(&mut h);
        hdr.station.hash(&mut h);
        hdr.saved.hash(&mut h);
        hdr.editable.hash(&mut h);
        hdr.downloaded
            .as_ref()
            .map(|d| (d.as_bool(), d.as_str()))
            .hash(&mut h);
        hdr.badges.hash(&mut h);
        hdr.artists.len().hash(&mut h);
        for a in &hdr.artists {
            a.uri.hash(&mut h);
            a.name.hash(&mut h);
        }
    } else {
        false.hash(&mut h);
    }
    data.tracks.len().hash(&mut h);
    for t in &data.tracks {
        t.uri.hash(&mut h);
        t.uid.hash(&mut h);
        t.title.hash(&mut h);
        t.image.hash(&mut h);
        t.duration_ms.to_bits().hash(&mut h);
        t.playable.hash(&mut h);
        t.liked.hash(&mut h);
        t.played.hash(&mut h);
    }
    data.items.len().hash(&mut h);
    for item in &data.items {
        hash_card(&mut h, item);
    }
    data.sections.len().hash(&mut h);
    for sec in &data.sections {
        sec.title.hash(&mut h);
        sec.items.len().hash(&mut h);
        for item in &sec.items {
            hash_card(&mut h, item);
        }
    }
    h.finish()
}

pub(crate) fn item_page(s: &AppState, f: Frame, data: &PlayerViewData) -> El {
    let version = item_page_hash(s, f, data);
    rune::memo("music-detail", version, || {
        let _scope = GroundScope::enter(f.ground);
        s.media.music_art_pending.set(false);
        let built = item_page_build(s, f, data);
        s.media
            .music_item_art_gate
            .finish(s.media.music_art_pending.get());
        built
    })
}

fn item_page_build(s: &AppState, f: Frame, data: &PlayerViewData) -> El {
    let context = page_context(s, data);
    let can_play = has_visible_tracks(s, data);
    let art_cap = if f.vw >= exo_kit::GAME_WIDE_SPLIT_FROM {
        MUSIC_ITEM_ART_WIDE_MAX
    } else {
        ITEM_ART_MAX
    };
    let art = item_art_size(f.main_w(), f.vh).min(art_cap);
    let stacked = f.content_w < ITEM_STACK_BELOW;
    let fallback;
    let header = match data.header.as_ref() {
        Some(h) => h,
        None => {
            fallback = PlayerHeader {
                title: page_kind(s).2.to_string(),
                ..Default::default()
            };
            &fallback
        }
    };
    let count = (data.total.unwrap_or(0) as usize).max(data.tracks.len());
    let shelves = has_page_shelves(data).then(|| {
        el().key("music-item-shelves")
            .w_full()
            .mt(SECTION_GAP)
            .child(page_shelves(s, f, data))
    });
    if stacked {
        let art = art.min(220.0);
        let words_w = (f.content_w - art - SPACE_24).max(220.0);
        let hero = row()
            .key("music-item-hero")
            .w_full()
            .gap(SPACE_24)
            .items_end()
            .mb(SPACE_24)
            .child(item_cover(s, f, header, art))
            .child(
                col()
                    .gap(SPACE_16)
                    .child(header_words(s, f, header, count, words_w))
                    .child(page_actions(s, header, context, can_play, words_w))
                    .children(page_notes(s, header)),
            );
        let list = el().mx(-MEDIA_ROW_PAD_X).child(item_list(
            s,
            f,
            data,
            f.content_w + MEDIA_ROW_PAD_X * 2.0,
            false,
        ));
        return detail_shell(
            s,
            f,
            col().w_full().child(hero).child(list).children(shelves),
        );
    }
    let (pills, widths) = page_pills(s, header, context, can_play);
    let (column, art) = hero_fit(s, f, header, count, &widths, art);
    let actions = action_row(pills, &widths, column);
    let list_w = (f.content_w - column - SPLIT_GAP).floor();
    let facts = data
        .header
        .as_ref()
        .map(|h| build_page_facts(h, count))
        .filter(|v| !v.is_empty());
    let hero = col()
        .key("music-item-hero")
        .w(column)
        .child(item_cover(s, f, header, art))
        .child(header_words(s, f, header, count, column).mt(ITEM_WORDS_TOP))
        .child(actions.mt(ITEM_ACTIONS_TOP))
        .children(page_notes(s, header).map(|n| n.mt(ITEM_NOTES_TOP)))
        .children(facts.as_deref().map(facts_list));
    let list = col()
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .child(item_list(s, f, data, list_w, true));
    let body = col()
        .w_full()
        .child(
            row()
                .w_full()
                .gap(SPLIT_GAP)
                .items_start()
                .child(hero)
                .child(list),
        )
        .children(shelves);
    detail_shell(s, f, body)
}

pub(crate) fn item_skeleton(s: &AppState, f: Frame) -> El {
    let art_cap = if f.vw >= exo_kit::GAME_WIDE_SPLIT_FROM {
        MUSIC_ITEM_ART_WIDE_MAX
    } else {
        ITEM_ART_MAX
    };
    let art = item_art_size(f.main_w(), f.vh)
        .min(art_cap)
        .min(f.content_w * 0.4);
    let body = row()
        .key("music-item-wait")
        .w_full()
        .gap(SPLIT_GAP)
        .items_start()
        .child(
            col()
                .w(art)
                .child(Skeleton::rect(art, art, RADIUS_COVER))
                .child(Skeleton::rect(96.0, 12.0, RADIUS_PILL).mt(ITEM_WORDS_TOP))
                .child(Skeleton::rect((art * 0.72).round(), 36.0, RADIUS_COVER).mt(SPACE_12))
                .child(Skeleton::line((art * 0.55).round()).mt(SPACE_12))
                .child(
                    row()
                        .mt(ITEM_ACTIONS_TOP)
                        .gap(CONTROL_GAP)
                        .center_y()
                        .child(Skeleton::rect(96.0, CONTROL_H_HERO, RADIUS_PILL))
                        .child(Skeleton::circle(CONTROL_H))
                        .child(Skeleton::circle(CONTROL_H)),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .child(
                    text("Loading tracks…")
                        .font(type_body())
                        .color(fg_secondary())
                        .role("status")
                        .h(exo_kit::MEDIA_LIST_HEAD_H),
                )
                .child(divider_strong())
                .child(rows_skeleton("music-item-wait-row", 9)),
        );
    detail_shell(s, f, body)
}

fn page_shelves(s: &AppState, f: Frame, data: &PlayerViewData) -> El {
    let by = data
        .header
        .as_ref()
        .and_then(|h| h.artists.first())
        .map(|a| a.name.as_str())
        .filter(|n| !n.is_empty());
    let mut c = stack(Space::SECTION);
    let add = |c: El, idx: usize, title: &str, items: &[PlayerCard], more: Option<&PlayerLink>| {
        if items.is_empty() {
            return c;
        }
        c.child(shelf(
            s,
            f,
            Shelf {
                id: format!("music-shelf-{idx}"),
                key: format!("music-card-{idx}"),
                title,
                items,
                more,
                whole: false,
            },
        ))
    };
    let more_by = by
        .map(|n| format!("More by {n}"))
        .unwrap_or_else(|| "Albums".into());
    c = add(c, 500, &more_by, &data.albums, None);
    c = add(c, 501, "Singles and EPs", &data.singles, None);
    c = add(c, 502, "Fans also like", &data.related, None);
    for (idx, sec) in data.sections.iter().enumerate() {
        c = add(c, 510 + idx, &sec.title, &sec.items, sec.more.as_ref());
    }
    c
}

pub(crate) fn artist_page(s: &AppState, f: Frame, data: &PlayerViewData) -> El {
    let (page_uri, _, page_title) = page_kind(s);
    let fallback;
    let header = match data.header.as_ref() {
        Some(h) => h,
        None => {
            fallback = PlayerHeader {
                title: page_title.to_string(),
                ..Default::default()
            };
            &fallback
        }
    };
    let context = page_context(s, data);
    let indices = visible_tracks(s, data);
    let shown = indices.as_ref().map_or(data.tracks.len(), |v| v.len());
    let mut body = stack(Space::SECTION).children(play_error_banner(s));

    let two_col_hero = f.content_w >= ITEM_STACK_BELOW && shown > 0;
    let hero_w = (f.content_w * 0.26).clamp(320.0, 440.0).floor();
    let mut show_portrait = !header.image.is_empty();
    let banner = header.banner.as_deref().filter(|b| !b.is_empty());
    if let Some(banner) = banner
        && let Some(banner_img) = crate::music::lookup_art_image(s, banner, f.content_w, f.scale)
    {
        let mut height = (f.vh * 0.24).clamp(240.0, 280.0).round();
        let title = if header.title.is_empty() {
            page_title
        } else {
            header.title.as_str()
        };
        let words_w = if two_col_hero { hero_w } else { f.content_w };
        let words = words_height(f, title, header, &header_meta("artist", header, 0), words_w);
        let room = f.vh - ITEM_TOP - DOCK_RESERVE - words - SPACE_16 - CONTROL_H_HERO;
        if room < height + SECTION_GAP + ARTIST_ART + SPACE_16 {
            show_portrait = false;
            height = height.min((room - SPACE_48).max(CONTROL_H_HERO).floor());
            body = body.gap(SPACE_24);
        }
        body = body.child(
            el().key("music-artist-banner")
                .w_full()
                .h(height)
                .radius(RADIUS_COVER)
                .clip_rounded(RADIUS_COVER)
                .child(
                    render_art_image(Some(banner_img), None, RADIUS_COVER, false)
                        .aspect_ratio(f.content_w / height),
                ),
        );
    }

    let art = if show_portrait { ARTIST_ART } else { 0.0 };
    let top_action = data.more.as_ref().map(|more| {
        let uri = more.uri.clone();
        let kind = more.kind.clone();
        section_action(
            "music-head-more-400",
            "See all",
            "See all, Top songs".into(),
        )
        .on_press(move |s: &mut AppState| {
            s.music_open_card(uri.clone(), kind.clone(), "Top songs".into());
        })
    });

    if two_col_hero {
        let tracks_w = (f.content_w - hero_w - SPLIT_GAP).max(320.0);
        let table_w = single_track_table_w(tracks_w);
        let album_w = album_width(table_w, true);
        let date_w = date_width(table_w, has_track_dates(&data.tracks));
        let mut hero_col = col().key("music-item-hero").w(hero_w).gap(SPACE_16);
        if art > 0.0 {
            hero_col = hero_col.child(render_art(
                s,
                &header.image,
                Some(art),
                RADIUS_PILL,
                false,
                f.scale,
            ));
        }
        hero_col = hero_col
            .child(header_words(s, f, header, 0, hero_w))
            .child(page_actions(s, header, context, true, hero_w))
            .children(page_notes(s, header));
        let top_tracks = col()
            .grow(1.0)
            .w(0.0)
            .min_w(0.0)
            .child(shelf_head("Top songs", top_action).min_h(CONTROL_H))
            .child(el().h(SHELF_HEAD_TO_CONTENT))
            .child(
                el().mx(-MEDIA_ROW_PAD_X).child(
                    col()
                        .w_full()
                        .max_w(table_w)
                        .child(track_head("", album_w, date_w, None))
                        .child(page_track_rows_range(
                            s,
                            f,
                            data,
                            PageTrackRowsSpec {
                                indices,
                                start: 0,
                                end: shown,
                                shown,
                                album_w,
                                date_w,
                                title_max_w: None,
                                rows_key: "music-page-track-rows",
                            },
                        )),
                ),
            );
        body = body.child(
            row()
                .key("music-artist-split")
                .w_full()
                .gap(SPLIT_GAP)
                .items_start()
                .child(hero_col)
                .child(top_tracks),
        );
    } else {
        let words_w =
            (f.content_w - art - if art > 0.0 { SPACE_24 } else { 0.0 }).clamp(240.0, 820.0);
        let mut identity = row()
            .key("music-item-hero")
            .w_full()
            .gap(SPACE_24)
            .center_y();
        if art > 0.0 {
            identity = identity.child(render_art(
                s,
                &header.image,
                Some(art),
                RADIUS_PILL,
                false,
                f.scale,
            ));
        }
        identity = identity.child(
            col()
                .gap(SPACE_16)
                .child(header_words(s, f, header, 0, words_w))
                .child(page_actions(s, header, context, true, words_w))
                .children(page_notes(s, header)),
        );
        body = body.child(identity);

        if shown > 0 {
            let table_w = single_track_table_w(f.content_w);
            let album_w = album_width(table_w, true);
            let date_w = date_width(table_w, has_track_dates(&data.tracks));
            let top_tracks = col()
                .w_full()
                .max_w(table_w)
                .child(track_head("", album_w, date_w, None))
                .child(page_track_rows_range(
                    s,
                    f,
                    data,
                    PageTrackRowsSpec {
                        indices,
                        start: 0,
                        end: shown,
                        shown,
                        album_w,
                        date_w,
                        title_max_w: None,
                        rows_key: "music-page-track-rows",
                    },
                ));
            body = body.child(
                col()
                    .w_full()
                    .child(shelf_head("Top songs", top_action).min_h(CONTROL_H))
                    .child(el().h(SHELF_HEAD_TO_CONTENT))
                    .child(el().mx(-MEDIA_ROW_PAD_X).child(top_tracks)),
            );
        }
    }
    body = body.child(artist_sections(s, f, page_uri, page_title, data));
    detail_shell(s, f, body)
}

fn artist_sections(
    s: &AppState,
    f: Frame,
    page_uri: &str,
    page_title: &str,
    data: &PlayerViewData,
) -> El {
    let svc = s.media.music_service;
    let name = data
        .header
        .as_ref()
        .map(|h| h.title.as_str())
        .filter(|t| !t.is_empty())
        .unwrap_or(page_title);
    let all_link = (!page_uri.is_empty() && svc.has_discography()).then(|| PlayerLink {
        uri: page_uri.to_string(),
        kind: "discography".into(),
    });

    let mut c = stack(Space::SECTION);
    let add = |c: El, idx: usize, title: &str, items: &[PlayerCard], more: Option<&PlayerLink>| {
        if items.is_empty() {
            return c;
        }
        c.child(shelf(
            s,
            f,
            Shelf {
                id: format!("music-shelf-{idx}"),
                key: format!("music-card-{idx}"),
                title,
                items,
                more,
                whole: false,
            },
        ))
    };
    c = add(c, 600, "Albums", &data.albums, all_link.as_ref());
    c = add(
        c,
        601,
        "Singles and EPs",
        &data.singles,
        if data.albums.is_empty() {
            all_link.as_ref()
        } else {
            None
        },
    );
    c = add(c, 602, "Compilations", &data.compilations, None);
    c = add(c, 603, &format!("Featuring {name}"), &data.featuring, None);
    c = add(c, 604, "Fans also like", &data.related, None);
    c = add(c, 605, "Appears on", &data.appears_on, None);
    c = add(c, 606, "Discovered on", &data.discovered_on, None);
    c = add(
        c,
        607,
        &format!("{name}’s playlists"),
        &data.playlists,
        None,
    );
    for (idx, sec) in data.sections.iter().enumerate() {
        c = add(c, 620 + idx, &sec.title, &sec.items, sec.more.as_ref());
    }
    c
}

fn facts_list(facts: &[String]) -> El {
    stack(Space::S4)
        .mt(SPACE_16)
        .children(facts.iter().map(|f| media_detail(f.clone())))
}

#[derive(Clone, Copy, Hash)]
pub(crate) enum TrackSource {
    PageTrack(usize),
    PageEpisode(usize),
    Song(usize),
}

impl TrackSource {
    fn resolve(self, s: &AppState) -> Option<&PlayerTrack> {
        match self {
            Self::PageTrack(i) => s.media.music_page_data.as_ref()?.tracks.get(i),
            Self::PageEpisode(i) => s.media.music_page_data.as_ref()?.episodes.get(i),
            Self::Song(i) => s.media.music_songs_tracks.get(i),
        }
    }
}

pub(crate) struct TrackRowArgs<'a> {
    pub idx: usize,
    pub total: usize,
    pub track: &'a PlayerTrack,
    pub source: TrackSource,
    pub show_album: bool,
    pub album_w: f32,
    pub date_w: f32,
    pub title_max_w: Option<f32>,
    pub page_artists: Option<&'a [PlayerArtist]>,
    pub numbered: bool,
    pub liked_page: bool,
    pub can_move: bool,
    pub whole: bool,
    pub scale: f32,
    pub key_prefix: &'static str,
}

fn swap_layers(rest: El, hover: El) -> El {
    let layer = |child: El, at_rest: f32, hovered: f32| {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .group_opacity(at_rest, hovered)
            .child(child)
    };
    el().size(MEDIA_LEAD_W, MEDIA_LEAD_W)
        .child(layer(rest, 1.0, 0.0))
        .child(layer(hover, 0.0, 1.0))
}

pub(crate) fn track_row_full(s: &AppState, a: TrackRowArgs<'_>) -> El {
    let ground = Ground::current();
    let active = !s.media.music_track_uri.is_empty() && s.media.music_track_uri == a.track.uri;
    let playing = active && s.media.playback.as_ref().is_some_and(|p| p.is_playing());
    let liked_now = s
        .media
        .music_track_likes
        .get(&a.track.uri)
        .copied()
        .or(a.track.liked)
        .unwrap_or(a.liked_page);
    let feedback = s
        .media
        .music_track_feedback
        .as_ref()
        .filter(|(u, _, _, _)| u == &a.track.uri)
        .map(|(_, word, err, _)| (word.as_str(), *err));
    let more_open = matches!(
        s.media.music_menu,
        Some(MusicMenu::TrackMore { ref anchor_key, .. })
            if anchor_key.len() == a.key_prefix.len() + 6 + digit_len(a.idx)
                && anchor_key.starts_with(a.key_prefix)
                && anchor_key[a.key_prefix.len()..].starts_with("-more-")
                && anchor_key[a.key_prefix.len() + 6..].parse::<usize>().ok() == Some(a.idx)
    );
    let mut h = DefaultHasher::new();
    a.idx.hash(&mut h);
    a.total.hash(&mut h);
    a.source.hash(&mut h);
    a.show_album.hash(&mut h);
    a.album_w.to_bits().hash(&mut h);
    a.date_w.to_bits().hash(&mut h);
    a.title_max_w.map(f32::to_bits).hash(&mut h);
    a.numbered.hash(&mut h);
    a.liked_page.hash(&mut h);
    a.can_move.hash(&mut h);
    a.whole.hash(&mut h);
    a.scale.to_bits().hash(&mut h);
    a.key_prefix.hash(&mut h);
    std::mem::discriminant(&ground).hash(&mut h);
    scaled(1.0).to_bits().hash(&mut h);
    std::mem::discriminant(&s.media.music_service).hash(&mut h);
    active.hash(&mut h);
    playing.hash(&mut h);
    liked_now.hash(&mut h);
    feedback.hash(&mut h);
    more_open.hash(&mut h);
    if let Some(pa) = a.page_artists {
        pa.len().hash(&mut h);
        for artist in pa {
            artist.name.hash(&mut h);
        }
    }
    a.track.uri.hash(&mut h);
    a.track.uid.hash(&mut h);
    a.track.title.hash(&mut h);
    a.track.image.hash(&mut h);
    a.track.duration_ms.to_bits().hash(&mut h);
    a.track.playable.hash(&mut h);
    a.track.explicit.hash(&mut h);
    a.track.played.hash(&mut h);
    a.track.date.hash(&mut h);
    a.track.progress_ms.map(f64::to_bits).hash(&mut h);
    a.track.artists.len().hash(&mut h);
    for artist in &a.track.artists {
        artist.uri.hash(&mut h);
        artist.name.hash(&mut h);
    }
    a.track
        .album
        .as_ref()
        .map(|al| (al.uri.as_str(), al.name.as_str()))
        .hash(&mut h);
    if !a.numbered && !a.track.image.is_empty() {
        s.image_cache.is_some().hash(&mut h);
        s.music_remote_image_sized(&a.track.image, MEDIA_THUMB, a.scale)
            .is_some_and(|i| i.is_ready())
            .hash(&mut h);
        #[cfg(test)]
        s.images.borrow().len().hash(&mut h);
    }
    let key = format!("{}-{}", a.key_prefix, a.idx);
    rune::memo(key, h.finish(), || {
        let _scope = GroundScope::enter(ground);
        track_row_full_build(s, a)
    })
}

fn digit_len(mut n: usize) -> usize {
    let mut len = 1;
    while n >= 10 {
        n /= 10;
        len += 1;
    }
    len
}

fn track_row_full_build(s: &AppState, a: TrackRowArgs<'_>) -> El {
    let active = !s.media.music_track_uri.is_empty() && s.media.music_track_uri == a.track.uri;
    let playing = active && s.media.playback.as_ref().is_some_and(|p| p.is_playing());
    let idx = a.idx;
    let source = a.source;
    let key_prefix = a.key_prefix;
    let more_key = format!("{key_prefix}-more-{idx}");
    let ground = Ground::current();
    let quiet = if ground.is_art() {
        fg_on_art()
    } else {
        fg_tertiary()
    };
    let playable = a.track.playable;

    let row_ink = if active { exo_kit::fg_quiet() } else { quiet };
    let feedback = s
        .media
        .music_track_feedback
        .as_ref()
        .filter(|(u, _, _, _)| u == &a.track.uri);
    let dur = if let Some((_, word, _, _)) = feedback {
        word.clone()
    } else if a.track.duration_ms > 0.0 {
        format_duration_ms(a.track.duration_ms)
    } else {
        String::new()
    };

    let custom_lead = if a.numbered {
        if active {
            None
        } else {
            let number = text(format!("{}", a.idx + 1))
                .font(type_tabular(type_control()))
                .color(quiet);
            let node = if playable {
                swap_layers(number, icon_play(16.0, FG))
            } else {
                el().size(MEDIA_LEAD_W, MEDIA_LEAD_W).center().child(number)
            };
            Some(el().w(MEDIA_LEAD_W).child(node))
        }
    } else {
        let mut art = el()
            .size(MEDIA_THUMB, MEDIA_THUMB)
            .radius(RADIUS_SMALL_ART)
            .clip_rounded(RADIUS_SMALL_ART)
            .child(render_art(
                s,
                &a.track.image,
                Some(MEDIA_THUMB),
                RADIUS_SMALL_ART,
                false,
                a.scale,
            ));
        if active || playable {
            let mut veil = el()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(scrim_fill())
                .center()
                .child(if playing {
                    playing_bars(FG)
                } else if active {
                    icon_pause_filled(16.0, FG)
                } else {
                    icon_play(16.0, FG)
                });
            if !active {
                veil = veil.group_opacity(0.0, 1.0);
            }
            art = art.child(veil);
        }
        Some(el().w(MEDIA_THUMB).child(art))
    };

    let explicit = a
        .track
        .explicit
        .then(|| Tag::new("E").build().role("img").label("Explicit"));

    let own_artists = a.page_artists.is_none_or(|page| {
        a.track.artists.len() != page.len()
            || a.track
                .artists
                .iter()
                .zip(page)
                .any(|(t, p)| t.name != p.name)
    });
    let artist_node = (!a.track.artists.is_empty() && own_artists).then(|| {
        let has_uri = !a.track.artists[0].uri.is_empty();
        let line = a.track.artist_line();
        if !has_uri {
            return if active {
                text(line).font(type_detail()).color(row_ink).truncate()
            } else {
                media_detail(line)
            };
        }
        let key = format!("{key_prefix}-artist-{idx}");
        media_link(key, line.clone(), line, type_detail(), row_ink)
            .shrink()
            .on_press(move |s: &mut AppState| {
                if let Some(first) = source.resolve(s).and_then(|t| t.artists.first()).cloned() {
                    s.music_open_nav(MusicNav::Collection {
                        uri: first.uri,
                        kind: "artist".into(),
                        title: first.name,
                        edit: false,
                    });
                }
            })
    });

    let mut episode = None;
    if a.track.is_episode() {
        let mut ep_parts = Vec::new();
        if let Some(ref d) = a.track.date
            && !d.is_empty()
        {
            ep_parts.push(d.clone());
        }
        if a.track.played == Some(true) {
            ep_parts.push("Played".into());
        } else if let Some(prog) = a.track.progress_ms
            && a.track.duration_ms > prog
            && prog > 0.0
        {
            let left = ((a.track.duration_ms - prog) / 60_000.0).round().max(1.0) as u64;
            ep_parts.push(format!("{left} min left"));
        }
        if !ep_parts.is_empty() {
            let line = ep_parts.join(" · ");
            episode = Some(if active {
                text(line).font(type_detail()).color(row_ink).truncate()
            } else {
                media_detail(line)
            });
        }
    }

    let (aside, sub) = if a.numbered {
        (artist_node, episode)
    } else {
        let line = (episode.is_some() || artist_node.is_some()).then(|| {
            row()
                .w_full()
                .min_w(0.0)
                .gap(CONTROL_GAP)
                .center_y()
                .children(episode)
                .children(artist_node)
        });
        (None, line)
    };

    let mut line = MediaRow::new(format!("{}-{}", a.key_prefix, a.idx), a.track.title.clone())
        .height(if a.numbered {
            MEDIA_ROW_H
        } else {
            MEDIA_ROW_TALL_H
        })
        .selected(active)
        .tag(explicit)
        .aside(aside)
        .second_line(sub);
    if let Some(cap) = a.title_max_w {
        line = line.title_max_w(cap);
    }
    line = match custom_lead {
        Some(lead) => line.lead(lead),
        None => line.playing_lead(playing),
    };

    if a.show_album && a.album_w > 0.0 {
        let cell = el().w(a.album_w).min_w(0.0);
        line = line.column(match a.track.album {
            Some(ref album) if !album.uri.is_empty() => cell.child(
                media_link(
                    format!("{key_prefix}-album-{idx}"),
                    album.name.clone(),
                    album.name.clone(),
                    type_detail(),
                    row_ink,
                )
                .shrink()
                .on_press(move |s: &mut AppState| {
                    if let Some(alb) = source.resolve(s).and_then(|t| t.album.as_ref()).cloned() {
                        s.music_open_nav(MusicNav::Collection {
                            uri: alb.uri,
                            kind: "album".into(),
                            title: alb.name,
                            edit: false,
                        });
                    }
                }),
            ),
            Some(ref album) => cell.child(if active {
                text(album.name.clone())
                    .font(type_detail())
                    .color(row_ink)
                    .truncate()
            } else {
                media_detail(album.name.clone())
            }),
            None => cell,
        });
    }

    if a.date_w > 0.0 {
        let cell = el().w(a.date_w).min_w(0.0);
        let date_str = a
            .track
            .date
            .as_deref()
            .filter(|d| !d.trim().is_empty())
            .map(format_track_date);
        line = line.column(match date_str {
            Some(d) => cell.child(
                text(d)
                    .font(type_tabular(type_detail()))
                    .color(row_ink)
                    .truncate(),
            ),
            None => cell,
        });
    }

    let liked_now = s
        .media
        .music_track_likes
        .get(&a.track.uri)
        .copied()
        .or(a.track.liked)
        .unwrap_or(a.liked_page);

    let like = {
        let liked_name = if a.track.is_episode() && s.media.music_service.has_shows() {
            "Episodes"
        } else {
            s.media.music_service.liked_name()
        };
        let label = format!("Save {} to {liked_name}", a.track.title);
        let liked_page = a.liked_page;
        let button = IconBtn::plain(
            format!("{key_prefix}-like-{idx}"),
            label,
            icon_heart_outline(16.0, row_ink),
        )
        .checked_icon(exo_kit::icon_heart(16.0, row_ink))
        .checked(liked_now)
        .on_press(move |s: &mut AppState| {
            if let Some((u, uid)) = source.resolve(s).map(|t| (t.uri.clone(), t.uid.clone())) {
                toggle_track_like(s, &u, &uid, liked_now, liked_page);
            }
        });
        el().size(CONTROL_H, CONTROL_H)
            .group_opacity(if liked_now { 1.0 } else { 0.0 }, 1.0)
            .child(button)
    };

    let menu_total = a.total;
    let menu_show_album = a.show_album;
    let menu_liked_page = a.liked_page;
    let menu_can_move = a.can_move;
    let menu_whole = a.whole;
    let open_track_menu = move |s: &mut AppState, point: Option<(f32, f32)>| {
        let Some(track) = source.resolve(s).cloned() else {
            return;
        };
        let playlist = match source {
            TrackSource::PageTrack(_) if key_prefix == "music-page-track" => s
                .media
                .music_page_data
                .as_ref()
                .and_then(|d| d.header.as_ref())
                .filter(|h| h.editable.unwrap_or(false))
                .map(|h| h.uri.clone()),
            _ => None,
        };
        s.load_music_user_playlists();
        s.media.music_menu = Some(MusicMenu::TrackMore {
            track,
            index: idx,
            total: menu_total,
            playlist,
            show_album: menu_show_album,
            liked_page: menu_liked_page,
            can_move: menu_can_move,
            whole: menu_whole,
            anchor_key: format!("{key_prefix}-more-{idx}"),
            point,
            open_submenu: None,
        });
    };

    let more_open = matches!(
        s.media.music_menu,
        Some(MusicMenu::TrackMore { ref anchor_key, .. }) if anchor_key == &more_key
    );
    let more_key_toggle = more_key.clone();
    let more = IconBtn::plain(
        more_key,
        format!("More for {}", a.track.title),
        icon_more_horiz(16.0, row_ink),
    )
    .expanded(more_open)
    .on_press(move |s: &mut AppState| {
        if matches!(
            s.media.music_menu,
            Some(MusicMenu::TrackMore { ref anchor_key, .. }) if anchor_key == &more_key_toggle
        ) {
            s.media.music_menu = None;
        } else {
            open_track_menu(s, None);
        }
    });

    line = line.trailing(
        row()
            .w(MEDIA_ACTIONS_W)
            .gap(CONTROL_GAP)
            .justify_end()
            .center_y()
            .child(like)
            .child(
                el().size(CONTROL_H, CONTROL_H)
                    .group_opacity(if more_open { 1.0 } else { 0.0 }, 1.0)
                    .child(more),
            ),
    );
    line = match feedback {
        Some((_, _, is_err, _)) => line.trailing(
            row().w(scaled(MEDIA_TIME_W)).justify_end().child(
                text(dur)
                    .font(type_tabular(type_detail()))
                    .color(if *is_err { bad() } else { FG }),
            ),
        ),
        None => line.duration(dur),
    };

    let row = line.build_with(move |node| {
        let node = node.on_secondary_press(move |s: &mut AppState, p, _| {
            open_track_menu(s, Some((p.x, p.y)));
        });
        if playable {
            node.on_press(move |s: &mut AppState| {
                let Some(uri) = source.resolve(s).map(|t| t.uri.clone()) else {
                    return;
                };
                match source {
                    TrackSource::Song(_) => {
                        let ctx = s.media.music_songs_context_uri.clone();
                        let q_ord = format!(
                            "{}|{}",
                            s.media.music_songs_sort, s.media.music_songs_applied_filter
                        );
                        s.music_play_uri_ordered(&uri, Some(&ctx), Some(idx), Some(&q_ord));
                    }
                    TrackSource::PageTrack(_) if key_prefix == "music-page-track" => {
                        let ctx = s
                            .media
                            .music_page_data
                            .as_ref()
                            .map(|d| page_context(s, d))
                            .filter(|c| !c.is_empty())
                            .map(String::from);
                        s.music_play_uri_ordered(&uri, ctx.as_deref(), Some(idx), None);
                    }
                    _ => {
                        s.music_play_uri_ordered(&uri, None, Some(idx), None);
                    }
                }
            })
        } else {
            node.help("Not available to play")
                .cursor(Cursor::NotAllowed)
        }
    });

    if playable { row } else { row.dim(0.55) }
}

fn save_action_for(
    page_kind: &str,
    hdr: &PlayerHeader,
    svc: crate::media_state::MusicService,
) -> Option<&'static str> {
    if matches!(page_kind, "album" | "show" | "artist") {
        return Some("like");
    }
    if page_kind != "playlist" || hdr.editable.unwrap_or(false) || hdr.owned.unwrap_or(false) {
        return None;
    }
    if svc.has_library() {
        if hdr.uri.contains(":library-") {
            return None;
        }
        return Some("library");
    }
    if hdr.saved.is_some()
        || (svc.has_playlists() && !hdr.uri.ends_with(":VLLM") && !hdr.uri.ends_with(":VLSE"))
    {
        Some("like")
    } else {
        None
    }
}

fn build_page_facts(hdr: &PlayerHeader, count: usize) -> Vec<String> {
    if !hdr.facts.is_empty() {
        return hdr.facts.clone();
    }
    if hdr.date.is_none() && hdr.label.is_none() && hdr.copyright.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let minutes = hdr
        .duration_ms
        .map(|ms| (ms / 60_000.0).round() as u64)
        .unwrap_or(0);
    let mut summary = Vec::new();
    if let Some(ref d) = hdr.date
        && !d.is_empty()
    {
        summary.push(d.clone());
    }
    summary.push(format!(
        "{count} {}",
        if count == 1 { "song" } else { "songs" }
    ));
    if minutes > 0 {
        summary.push(format!("{minutes} min"));
    }
    out.push(summary.join(" · "));
    if let Some(ref lbl) = hdr.label
        && !lbl.is_empty()
    {
        out.push(lbl.clone());
    }
    out.extend(hdr.copyright.iter().cloned());
    out
}

pub(crate) fn playlist_sheet_overlay(s: &AppState, sheet: &PlaylistSheetState, scale: f32) -> El {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let creating = sheet.uri.is_none();
    let heading = if creating {
        "New playlist"
    } else {
        "Edit details"
    };
    let can_save = !sheet.busy && !sheet.name_edit.text.trim().is_empty();
    let return_focus = sheet.return_focus.clone().unwrap_or_else(|| {
        if creating {
            "music-lib-create".to_string()
        } else {
            "music-page-more-btn".to_string()
        }
    });

    let header = sheet_header(
        heading,
        None,
        vec![close_group(
            "music-sheet-close",
            "Close dialog",
            |s: &mut AppState| s.media.music_playlist_sheet = None,
        )],
    );

    let mut children: Vec<El> = Vec::new();
    if s.media.music_service.has_cover() {
        let preview = if let Some(ref img) = sheet.cover_preview {
            render_art_image(Some(img.clone()), Some(140.0), RADIUS_COVER, false)
        } else {
            render_art(s, &sheet.image_url, Some(140.0), RADIUS_COVER, false, scale)
        };
        children.push(
            row()
                .w_full()
                .gap(SPACE_16)
                .center_y()
                .child(preview)
                .child(
                    Btn::plain("music-sheet-pick-cover", "Choose picture").on_press_tx(
                        |_: &mut AppState, tx| {
                            let opts = FileDialogOptions::default()
                                .filter("Pictures", &["jpg", "jpeg", "png"]);
                            tx.open_file(opts, |s: &mut AppState, res, _| {
                                if let Ok(Some(path)) = res
                                    && let Some(handle) = s.handle.clone()
                                {
                                    std::thread::Builder::new()
                                        .name("exo-music-cover-read".into())
                                        .spawn(move || {
                                            if let Ok(bytes) = std::fs::read(path) {
                                                handle.update(move |s, _| {
                                                    s.music_playlist_sheet_pick_file(bytes)
                                                });
                                            }
                                        })
                                        .ok();
                                }
                            });
                        },
                    ),
                ),
        );
    }

    let name_field = text_field_for::<AppState>(
        "music-sheet-name-input",
        text_input(&sheet.name_edit, type_body())
            .key("music-sheet-name-input")
            .label("Name")
            .autofocus()
            .single_line()
            .placeholder_when_idle(&sheet.name_edit, "Playlist name", fg_secondary())
            .on_edit(edit_access(|s: &mut AppState| {
                match s.media.music_playlist_sheet.as_mut() {
                    Some(sheet) => &mut sheet.name_edit,
                    None => &mut s.ui_discard_edit,
                }
            }))
            .on_submit(|s: &mut AppState, _| s.music_playlist_sheet_save()),
    );

    let desc_field = focus_within_rings(
        el().role("textbox")
            .w_full()
            .min_h(76.0)
            .px(FIELD_PAD_X)
            .py(FIELD_PAD_Y)
            .radius(RADIUS_FIELD)
            .cursor(Cursor::Text)
            .hit()
            .on_background_press(|_: &mut AppState, tx: &mut rune::Tx| {
                tx.focus("music-sheet-desc-input", false)
            })
            .fill(BG)
            .box_shadow(Shadow {
                spread: 1.0,
                color: hairline(),
                inset: true,
                ..Shadow::default()
            }),
        text_input(&sheet.desc_edit, type_body())
            .key("music-sheet-desc-input")
            .label("Description")
            .w_full()
            .color(FG)
            .placeholder_when_idle(
                &sheet.desc_edit,
                "Add an optional description",
                fg_secondary(),
            )
            .on_edit(edit_access(|s: &mut AppState| {
                match s.media.music_playlist_sheet.as_mut() {
                    Some(sheet) => &mut sheet.desc_edit,
                    None => &mut s.ui_discard_edit,
                }
            })),
        RADIUS_FIELD,
    );

    children.push(
        stack(Space::S8)
            .child(text("Name").font(type_detail()).color(fg_secondary()))
            .child(name_field),
    );
    children.push(
        stack(Space::S8)
            .child(
                text("Description")
                    .font(type_detail())
                    .color(fg_secondary()),
            )
            .child(desc_field),
    );

    if let Some(ref cur_priv) = sheet.privacy {
        let priv_chips = [
            ("PUBLIC", "Public"),
            ("UNLISTED", "Unlisted"),
            ("PRIVATE", "Private"),
        ]
        .into_iter()
        .map(|(id, lbl)| {
            let next_p = id.to_string();
            Chip::new(format!("music-sheet-priv-{id}"), lbl, cur_priv == id).on_press(
                move |s: &mut AppState| {
                    if let Some(ref mut sh) = s.media.music_playlist_sheet {
                        sh.privacy = Some(next_p.clone());
                    }
                },
            )
        });
        children.push(
            stack(Space::S8)
                .child(text("Privacy").font(type_detail()).color(fg_secondary()))
                .child(chip_row(priv_chips)),
        );
    }

    if let Some(ref err) = sheet.error {
        children.push(text(err.clone()).font(type_detail()).color(bad()).wrap());
    }

    let footer = row()
        .w_full()
        .px(SHEET_PAD)
        .pt(SPACE_16)
        .pb(SHEET_PAD)
        .justify_end()
        .center_y()
        .gap(ACTION_GAP)
        .child(
            Btn::plain("music-sheet-cancel", "Cancel")
                .on_press(|s: &mut AppState| s.media.music_playlist_sheet = None),
        )
        .child(
            Btn::primary(
                "music-sheet-save",
                if sheet.busy {
                    if creating { "Creating…" } else { "Saving…" }
                } else if creating {
                    "Create playlist"
                } else {
                    "Save playlist"
                },
            )
            .busy(sheet.busy)
            .disabled(!can_save)
            .on_press(|s: &mut AppState| s.music_playlist_sheet_save()),
        );

    let vp_h = if s.chrome.window_height > 0.0 {
        s.chrome.window_height
    } else {
        720.0
    };
    let max_h = (vp_h - TOP_BAR_ROOM_INSET - 48.0).clamp(280.0, 640.0);

    modal_host("music-playlist-sheet", |s: &mut AppState| {
        s.media.music_playlist_sheet = None;
    })
    .label(heading)
    .width(SHEET_W)
    .max_h(max_h)
    .return_focus(return_focus)
    .header(header)
    .footer(footer)
    .body_padding(SHEET_PAD, SHEET_BODY_PAD_Y)
    .body_gap(SPACE_16)
    .children(children)
    .build()
}

pub(crate) fn room_state_replaces_chrome(state: &MusicRoomState) -> bool {
    matches!(
        state,
        MusicRoomState::SignedOut | MusicRoomState::NotPremium | MusicRoomState::Error(_)
    )
}
