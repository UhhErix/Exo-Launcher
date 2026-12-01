use crate::media_state::{
    MusicMenu, MusicNav, MusicRoomState, PlaylistSheetState, format_commas, page_for_card,
};
use crate::music::{
    Frame, Shelf, TRANSPORT_CLEARANCE, back_row, card_tile, folder_name_row, is_liked_card,
    library_notices, library_row, list_columns, list_rows, render_art, render_art_image, shelf,
    shelf_section, songs_label, tile_columns, tile_rows,
};
use crate::music_sound::toggle_track_like;
use crate::state::AppState;
use exo_kit::{
    BG, Btn, COLUMN_GAP, CONTROL_GAP, CONTROL_H, CONTROL_H_HERO, CONTROL_ICON_GAP, CONTROL_PAD_X,
    Chip, ExoScrollBar, FG, Ground, GroundScope, INSET_X, INSET_Y, IconBtn, MEDIA_ACTIONS_W,
    MEDIA_LEAD_W, MEDIA_LIST_MAX_W, MEDIA_ROW_H, MEDIA_ROW_OPEN_H, MEDIA_ROW_PAD_X,
    MEDIA_ROW_TALL_H, MEDIA_THUMB, MEDIA_THUMB_OPEN, MEDIA_TILE_GAP, MEDIA_TIME_W, Material,
    MediaRow, PAGE_TOP, PAGE_X, PRIMARY_FG, RADIUS_COVER, RADIUS_FIELD, RADIUS_PILL, RADIUS_SMALL,
    RADIUS_TAG, TOP_BAR_H, bad, chip_row, divider, divider_strong, fg_on_art, fg_secondary,
    fg_tertiary, focus_within_rings, good, icon_check, icon_chevron_down, icon_chevron_left,
    icon_chevron_up, icon_clock, icon_close, icon_download, icon_external, icon_filter,
    icon_heart_outline, icon_more_horiz, icon_pause, icon_play, icon_plus, icon_shuffle, icon_sort,
    item_art_size, media_detail, media_link, media_list_head, modal_host, placeholder_fill,
    playing_bars, scaled, scrim_fill, search_field, section_action, section_head,
    shadow_cover_lifted, store_logo, tag_fill, text_field, type_body, type_control, type_count,
    type_detail, type_item_title, type_page_title, type_row_title, type_section, type_title,
};
use exo_rpc::{
    ArtistAbout, Concert, PlayerArtist, PlayerCard, PlayerHeader, PlayerLink, PlayerSection,
    PlayerTrack, PlayerViewData, format_duration_ms,
};
use rune::{
    Cursor, El, FileDialogOptions, GrowthSpec, ScrollFade, ScrollSpec, Shadow, col, edit_access,
    el, row, text, text_input,
};
use serde_json::json;
use std::borrow::Cow;
use std::rc::Rc;

pub(crate) const ITEM_TOP: f32 = 116.0;
const ITEM_BACK_TOP: f32 = 66.0;
const ITEM_STACK_BELOW: f32 = 760.0;
const ITEM_ART_FLOOR: f32 = 160.0;
const ITEM_WORDS_WIDE: f32 = 400.0;
const ITEM_WORDS_TOP: f32 = 26.0;
const ITEM_ACTIONS_TOP: f32 = 20.0;
const ITEM_NOTES_TOP: f32 = 12.0;
const ALBUM_COLUMN_FROM: f32 = 640.0;
const BACK_INSET: f32 = PAGE_X - 12.0;
const ARTIST_ART: f32 = 168.0;
const SHEET_W: f32 = 440.0;

fn bone() -> El {
    el().fill(placeholder_fill()).radius(RADIUS_TAG)
}

fn text_bone(width: f32, height: f32) -> El {
    row()
        .h(height + 6.0)
        .center_y()
        .child(bone().w(width).h(height - 2.0))
}

fn state_screen(key: &str, body: El) -> El {
    el().key(key.to_string())
        .w_full()
        .h_full()
        .fill(BG)
        .pb(PAGE_TOP)
        .center()
        .child(body)
}

pub(crate) fn sign_in_view(s: &AppState, not_premium: bool) -> El {
    let svc = s.media.music_service;
    let upgrade_url = not_premium.then(|| svc.premium_url()).flatten();
    let btn_label: &'static str = match (upgrade_url.is_some(), svc) {
        (true, _) => "Get Spotify Premium",
        (false, crate::media_state::MusicService::Spotify) => "Sign in to Spotify",
        (false, crate::media_state::MusicService::Apple) => "Sign in to Apple Music",
        (false, crate::media_state::MusicService::YouTube) => "Sign in to YouTube Music",
    };
    let busy = s.media.music_sign_in_busy;
    let mut body = col().items_center().gap(14.0);
    if let Some(logo) = store_logo(svc.logo_id(), 48.0) {
        body = body.child(logo.mb(6.0));
    }
    body = body.child(
        text(svc.label())
            .font(type_page_title())
            .color(FG)
            .role("heading"),
    );
    if let Some(ref note) = s.media.music_room_message
        && !note.is_empty()
    {
        body = body.child(
            text(note.clone())
                .font(type_body())
                .color(fg_secondary())
                .wrap()
                .max_w(420.0),
        );
    }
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
    body = body.child(el().mt(10.0).child(sign_btn));

    if let Some(ref err) = s.media.music_sign_in_message {
        body = body.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .wrap()
                .max_w(420.0),
        );
    } else if s.media.music_room_message.is_none()
        && let Some(ref status) = s.media.music_sign_in_status
    {
        body = body.child(
            text(status.clone())
                .font(type_body())
                .color(fg_secondary())
                .wrap()
                .max_w(420.0),
        );
    }

    body = body.child(change_service_button());
    state_screen("music-signin-screen", body)
}

pub(crate) fn error_view(s: &AppState, msg: &str) -> El {
    let svc = s.media.music_service;
    let detail = if msg.is_empty() {
        format!("Exo couldn’t open {}.", svc.label())
    } else {
        msg.to_string()
    };
    let body = col()
        .items_center()
        .gap(12.0)
        .child(
            text(format!("{} unavailable", svc.label()))
                .font(type_page_title())
                .color(FG)
                .role("heading"),
        )
        .child(
            text(detail)
                .font(type_body())
                .color(fg_secondary())
                .wrap()
                .max_w(420.0),
        )
        .child(
            row()
                .gap(CONTROL_GAP)
                .mt(12.0)
                .child(
                    Btn::primary("music-retry-btn", "Try again")
                        .on_press(|s: &mut AppState| s.load_music_room()),
                )
                .child(change_service_button()),
        );
    state_screen("music-error-screen", body)
}

pub(crate) fn change_service_button() -> El {
    Btn::quiet("music-change-service", "Change music service")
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
                .h(MEDIA_ROW_TALL_H)
                .px(MEDIA_ROW_PAD_X)
                .gap(14.0)
                .center_y()
                .child(
                    el().size(MEDIA_THUMB, MEDIA_THUMB)
                        .radius(RADIUS_SMALL)
                        .fill(placeholder_fill()),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text_bone(w1, 14.0))
                        .child(text_bone(w2, 12.0)),
                )
                .child(bone().w(30.0).h(10.0))
        }))
}

fn shelf_skeleton(f: Frame, prefix: &str, idx: usize) -> El {
    let (columns, width) = tile_columns(f);
    let tiles = (0..columns)
        .map(|j| {
            let tw = 64.0 + (((idx * 7 + j) * 29) % 68) as f32;
            let sw = 40.0 + (((idx * 5 + j) * 23) % 48) as f32;
            col()
                .key(format!("{prefix}-{idx}-{j}"))
                .w(width)
                .child(
                    el().size(width, width)
                        .radius(RADIUS_COVER)
                        .fill(placeholder_fill()),
                )
                .child(text_bone(tw.min(width), 14.0).mt(10.0))
                .child(text_bone(sw.min(width), 12.0).mt(2.0))
        })
        .collect();
    col()
        .w_full()
        .child(
            row()
                .w_full()
                .h(30.0)
                .child(bone().w(if idx == 0 { 104.0 } else { 86.0 }).h(11.0)),
        )
        .child(divider_strong())
        .child(el().h(14.0))
        .child(tile_rows(columns, tiles))
}

pub(crate) fn shelves_skeleton(f: Frame) -> El {
    col()
        .key("music-shelves-wait")
        .w_full()
        .gap(30.0)
        .child(shelf_skeleton(f, "music-shelves-wait", 0))
        .child(shelf_skeleton(f, "music-shelves-wait", 1))
}

pub(crate) fn wait_view(s: &AppState, f: Frame) -> El {
    let columns = list_columns(f.content_w);
    let rows = (0..columns * 3)
        .map(|i| {
            row()
                .key(format!("music-wait-row-{i}"))
                .w_full()
                .h(MEDIA_ROW_OPEN_H)
                .px(MEDIA_ROW_PAD_X)
                .gap(14.0)
                .center_y()
                .child(
                    el().size(MEDIA_THUMB_OPEN, MEDIA_THUMB_OPEN)
                        .radius(RADIUS_SMALL)
                        .fill(placeholder_fill()),
                )
                .child(
                    col()
                        .gap(2.0)
                        .child(text_bone(90.0 + ((i * 37) % 90) as f32, 14.0))
                        .child(text_bone(60.0 + ((i * 23) % 60) as f32, 12.0)),
                )
        })
        .collect();
    col()
        .key("music-wait-bones")
        .w_full()
        .gap(30.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text(format!("Opening {}…", s.media.music_service.label()))
                        .font(type_body())
                        .color(fg_secondary())
                        .role("status"),
                )
                .child(change_service_button()),
        )
        .child(shelf_skeleton(f, "music-wait-recent", 0))
        .child(shelf_skeleton(f, "music-wait-card", 1))
        .child(list_rows(columns, rows))
}

pub(crate) fn music_wait_room(s: &AppState, f: Frame) -> El {
    let pill = |w: f32| {
        el().w(w)
            .h(CONTROL_H)
            .radius(RADIUS_PILL)
            .fill(placeholder_fill())
    };
    let head = col()
        .key("music-wait-head")
        .w_full()
        .child(
            row()
                .w_full()
                .h(56.0)
                .pb(9.0)
                .items_end()
                .gap(CONTROL_GAP)
                .child(bone().w(84.0).h(24.0).mb(6.0))
                .child(pill(104.0).mr(24.0))
                .children([44.0, 52.0, 56.0, 46.0].map(|w| {
                    el().h(CONTROL_H)
                        .mx(10.0)
                        .justify_center()
                        .child(bone().w(w).h(11.0))
                }))
                .child(el().grow(1.0))
                .child(pill(220.0))
                .child(pill(118.0)),
        )
        .child(divider_strong());
    let bar = row()
        .key("music-wait-bar")
        .pin(Some(PAGE_X), None, Some(PAGE_X), Some(20.0))
        .child(
            row()
                .w_full()
                .h(72.0)
                .px(16.0)
                .gap(12.0)
                .radius(exo_kit::RADIUS_FLOAT)
                .fill(exo_kit::control_fill())
                .center_y()
                .justify_between()
                .child(
                    row()
                        .w(300.0)
                        .gap(12.0)
                        .center_y()
                        .child(
                            el().size(48.0, 48.0)
                                .radius(RADIUS_SMALL)
                                .fill(placeholder_fill()),
                        )
                        .child(
                            col()
                                .gap(2.0)
                                .child(text_bone(96.0, 14.0))
                                .child(text_bone(70.0, 12.0)),
                        ),
                )
                .child(
                    el().size(36.0, 36.0)
                        .radius(RADIUS_PILL)
                        .fill(placeholder_fill()),
                )
                .child(el().w(300.0)),
        );
    let _ = s.media.music_room_state == MusicRoomState::Loading;
    el().key("music-room")
        .w_full()
        .h_full()
        .fill(BG)
        .child(
            el().key("music-wait-main")
                .w_full()
                .h_full()
                .clip_rounded(0.0)
                .child(
                    col()
                        .w_full()
                        .pt(PAGE_TOP - 8.0)
                        .px(PAGE_X)
                        .child(head)
                        .child(el().w_full().pt(30.0).child(wait_view(s, f))),
                ),
        )
        .child(bar)
}

fn filter_select(s: &AppState) -> Option<El> {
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
        IconBtn::quiet("music-lib-filter", name, icon_filter(16.0, FG))
            .expanded(open)
            .on_press(|s: &mut AppState| {
                s.media.music_menu = match s.media.music_menu {
                    Some(MusicMenu::LibraryShowSort) => None,
                    _ => Some(MusicMenu::LibraryShowSort),
                };
            }),
    )
}

fn library_title(s: &AppState) -> String {
    if let Some(top) = s.media.music_folder_stack.last() {
        return s
            .media
            .music_folder_ref
            .as_ref()
            .map(|f| f.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| top.title.clone());
    }
    let options = if s.media.music_library_top_filters.is_empty() {
        &s.media.music_library_filters
    } else {
        &s.media.music_library_top_filters
    };
    options
        .iter()
        .find(|f| f.id == s.media.music_library_filter)
        .map(|f| f.name.clone())
        .unwrap_or_else(|| "Your library".to_string())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LibraryLook {
    Covers,
    Rows,
}

fn library_look(cards: &[PlayerCard]) -> LibraryLook {
    let covers = !cards.is_empty()
        && cards
            .iter()
            .all(|c| matches!(c.kind.as_str(), "album" | "artist" | "show"));
    if covers {
        LibraryLook::Covers
    } else {
        LibraryLook::Rows
    }
}

fn library_cover(s: &AppState, f: Frame, i: usize, width: f32) -> El {
    let Some(card) = s.media.music_library.get(i) else {
        return el().w(width);
    };
    let more_key = format!("music-lib-{i}-more");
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
        IconBtn::quiet(
            more_key.clone(),
            format!("More for {}", card.title),
            icon_more_horiz(16.0, FG),
        )
        .size_px(32.0)
        .ground(Ground::Art)
        .expanded(open)
        .on_press(move |s: &mut AppState| s.media.music_menu = Some(menu.clone()))
    });
    card_tile(
        s,
        f,
        (format!("music-lib-{i}"), format!("music-lib-play-{i}")),
        card,
        width,
        more,
        menu,
    )
}

pub(crate) fn library_page(s: &AppState, f: Frame) -> El {
    let count = s.media.music_library.len();
    let mut body = col().key("music-library").w_full();
    if !s.media.music_folder_stack.is_empty() {
        body = body.child(
            row().w_full().mb(14.0).child(
                IconBtn::quiet(
                    "music-folder-back",
                    "Back to the folder above",
                    icon_chevron_left(16.0, FG),
                )
                .on_press(|s: &mut AppState| s.music_folder_back()),
            ),
        );
    }
    body = body.child(section_head(library_title(s), filter_select(s)));
    if let Some(notice) = library_notices(s) {
        body = body.child(el().w_full().py(8.0).child(notice));
    }
    if s.media.music_folder_naming.as_deref() == Some("new") {
        body = body.child(folder_name_row(s, "music-folder-new-input"));
    }
    if count == 0 {
        if s.media.music_library_error.is_some() {
            return body;
        }
        return body.child(if s.media.music_library_loaded {
            detail_words("music-library-empty", "Nothing here yet".to_string())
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
                    .pt(14.0)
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
                                .gap(MEDIA_TILE_GAP)
                                .items_start()
                                .children((start..end).map(|i| library_cover(s, f, i, width)))
                        },
                    ),
            )
        }
        LibraryLook::Rows => {
            let columns = list_columns(f.content_w);
            let lines = count.div_ceil(columns);
            let line_h = scaled(MEDIA_ROW_OPEN_H).max(MEDIA_ROW_OPEN_H);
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

fn detail_words(key: &str, words: String) -> El {
    text(words)
        .key(key.to_string())
        .font(type_body())
        .color(if Ground::current().is_art() {
            fg_on_art()
        } else {
            fg_secondary()
        })
        .py(24.0)
        .wrap()
}

fn more_button(key: &str, loading: bool, on_press: impl Fn(&mut AppState) + 'static) -> El {
    row().w_full().mt(14.0).child(
        Btn::quiet(key, if loading { "Loading…" } else { "Show more" })
            .busy(loading)
            .on_press(on_press),
    )
}

fn album_width(list_w: f32, show_album: bool) -> f32 {
    if show_album && list_w >= ALBUM_COLUMN_FROM {
        (list_w * 0.28).clamp(180.0, 320.0).floor()
    } else {
        0.0
    }
}

fn track_head(first: &str, album_w: f32) -> El {
    let ink = if Ground::current().is_art() {
        fg_on_art()
    } else {
        fg_tertiary()
    };
    let font = rune::TextStyle {
        weight: 600.0,
        ..type_detail()
    };
    let mut columns = Vec::new();
    if album_w > 0.0 {
        columns.push(el().w(album_w).child(text("Album").font(font).color(ink)));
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
    media_list_head(first, columns)
}

pub(crate) fn songs_page(s: &AppState, f: Frame) -> El {
    let indices: Rc<Vec<usize>> = Rc::new(
        s.media
            .music_songs_tracks
            .iter()
            .enumerate()
            .filter_map(|(raw_idx, t)| {
                let k = if t.uid.is_empty() { &t.uri } else { &t.uid };
                (!s.media.music_songs_removed.contains(k)).then_some(raw_idx)
            })
            .collect(),
    );
    let total = (s.media.music_songs_total as usize)
        .saturating_sub(s.media.music_songs_removed.len())
        .max(indices.len());
    let first_playable = indices
        .first()
        .and_then(|&idx| s.media.music_songs_tracks.get(idx))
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
        .mb(14.0)
        .gap(CONTROL_GAP)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(10.0)
                .items_end()
                .child(text(songs_label(s)).font(type_title()).color(FG).truncate())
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
            IconBtn::quiet(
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

    let list_w = f.content_w.min(MEDIA_LIST_MAX_W * 1.5);
    let album_w = album_width(list_w, true);
    let mut body = col().w_full().child(head);
    if let Some(ref err) = s.media.music_songs_error {
        body = body.child(
            row()
                .w_full()
                .mb(12.0)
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
                    Btn::quiet("music-songs-retry", "Try again")
                        .compact()
                        .on_press(|s: &mut AppState| s.load_music_songs(false)),
                ),
        );
    } else if !s.media.music_songs_loaded {
        body = body.child(rows_skeleton("music-songs-wait", 8));
    } else if total == 0 {
        let msg = if !s.media.music_songs_applied_filter.is_empty() {
            format!("No songs match “{}”", s.media.music_songs_applied_filter)
        } else {
            "No songs in your library yet".into()
        };
        body = body.child(detail_words("music-songs-empty", msg));
    }

    if !indices.is_empty() {
        let ctx = s.media.music_songs_context_uri.clone();
        let query_order = format!(
            "{}|{}",
            s.media.music_songs_sort, s.media.music_songs_applied_filter
        );
        let liked_page = s.media.music_songs_liked;
        let shown_len = indices.len();
        let whole = shown_len >= total;
        let indices_for_build = Rc::clone(&indices);
        let ground = f.ground;
        let scale = f.scale;
        let list = col()
            .key("music-songs-rows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                shown_len,
                row_height(false),
                |_s: &AppState, i| Cow::Owned(format!("music-song-row-{i}")),
                move |s: &AppState, i| {
                    let _scope = GroundScope::enter(ground);
                    let Some(&raw_idx) = indices_for_build.get(i) else {
                        return col();
                    };
                    let Some(track) = s.media.music_songs_tracks.get(raw_idx) else {
                        return col();
                    };
                    track_row_full(
                        s,
                        TrackRowArgs {
                            idx: i,
                            total: shown_len,
                            track,
                            context: Some(ctx.as_str()),
                            query_order: Some(query_order.as_str()),
                            playlist: None,
                            show_album: true,
                            album_w,
                            page_artists: None,
                            numbered: false,
                            liked_page,
                            can_move: false,
                            whole,
                            scale,
                            key_prefix: "music-song-row",
                        },
                    )
                },
            );
        body = body
            .child(el().mx(-MEDIA_ROW_PAD_X).child(track_head("", album_w)))
            .child(el().mx(-MEDIA_ROW_PAD_X).child(list));

        if s.media.music_songs_tracks.len() < total {
            let loading = s.media.music_songs_loading_more;
            body = body.child(more_button("music-songs-more", loading, |s| {
                s.load_music_songs(true)
            }));
        }
    }

    body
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

#[allow(clippy::too_many_arguments)]
fn track_stack(
    s: &AppState,
    f: Frame,
    tracks: &[PlayerTrack],
    prefix: &'static str,
    show_album: bool,
    album_w: f32,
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
                    context: None,
                    query_order: None,
                    playlist: None,
                    show_album,
                    album_w,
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

    let mut body = col().w_full().gap(30.0);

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
        return body.child(detail_words(
            "music-search-empty",
            format!("No results for “{query}”"),
        ));
    }

    let whole = !filter.is_empty() || !only.is_empty();
    let songs_title = data
        .filters
        .iter()
        .find(|o| o.id == filter)
        .map(|o| o.name.as_str())
        .unwrap_or("Songs");
    let top_w = (f.content_w * 0.32).clamp(300.0, 460.0).floor();

    if only.is_empty()
        && let Some(top_card) = top
        && !data.tracks.is_empty()
        && !whole
        && f.content_w >= 860.0
    {
        let songs_w = f.content_w - top_w - COLUMN_GAP;
        body = body.child(
            row()
                .w_full()
                .gap(COLUMN_GAP)
                .items_start()
                .child(el().w(top_w).child(top_result(s, f, top_card)))
                .child(el().grow(1.0).w(0.0).min_w(0.0).child(search_songs_section(
                    s,
                    f,
                    "Songs",
                    &data.tracks,
                    false,
                    false,
                    false,
                    4,
                    songs_w,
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
                songs_title,
                &data.tracks,
                whole,
                true,
                false,
                6,
                f.content_w,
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
            "Episodes",
            &data.episodes,
            whole,
            false,
            true,
            6,
            f.content_w,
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
            IconBtn::quiet(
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
        .child(section_head("Top result", None))
        .child(el().mx(-MEDIA_ROW_PAD_X).mt(8.0).child(line))
}

#[allow(clippy::too_many_arguments)]
fn search_songs_section(
    s: &AppState,
    f: Frame,
    title: &str,
    tracks: &[PlayerTrack],
    whole: bool,
    show_album: bool,
    is_episodes: bool,
    limit: usize,
    width: f32,
) -> El {
    let slice = if whole {
        tracks
    } else {
        &tracks[..tracks.len().min(limit)]
    };
    let count = slice.len();
    let album_w = album_width(width, show_album);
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
                            context: None,
                            query_order: None,
                            playlist: None,
                            show_album,
                            album_w,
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
        track_stack(s, f, slice, "music-search-track", show_album, album_w)
    };
    col()
        .w_full()
        .child(section_head(title, None))
        .child(el().mx(-MEDIA_ROW_PAD_X).child(rows))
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
        MusicNav::Radio => "No stations yet",
        MusicNav::Browse { uri: None, .. } => "Nothing new yet",
        _ => "Nothing here yet",
    };

    let mut body = col().w_full().gap(30.0);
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
        let album_w = album_width(f.content_w, true);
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
                                context: None,
                                query_order: None,
                                playlist: None,
                                show_album: true,
                                album_w,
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
            track_stack(s, f, &data.tracks, "music-browse-track", true, album_w)
        };
        body = body.child(el().mx(-MEDIA_ROW_PAD_X).child(rows));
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
        body = body.child(detail_words("music-browse-empty", empty.to_string()));
    }
    body
}

fn mood_section(idx: usize, section: &PlayerSection) -> El {
    let mut c = col().w_full().gap(14.0);
    if !section.title.is_empty() {
        c = c.child(section_head(&section.title, None));
    }
    c.child(row().w_full().gap(CONTROL_GAP).flex_wrap().children(
        section.items.iter().enumerate().map(|(j, card)| {
            let uri = card.uri.clone();
            let title = card.title.clone();
            Btn::quiet(format!("music-mood-{idx}-{j}"), card.title.clone()).on_press(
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
            .mb(20.0)
            .gap(4.0)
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
        let tiles = data
            .items
            .iter()
            .enumerate()
            .map(|(j, card)| {
                card_tile(
                    s,
                    f,
                    (
                        format!("music-card-300-{j}"),
                        format!("music-card-300-play-{j}"),
                    ),
                    card,
                    width,
                    None,
                    None,
                )
            })
            .collect();
        body = body.child(tile_rows(columns, tiles));
        let total = data.total.unwrap_or(0) as usize;
        if data.items.len() < total {
            let loading = s.media.music_page_more_loading;
            body = body.child(more_button("music-discog-more", loading, |s| {
                s.load_music_page_more()
            }));
        }
    } else {
        body = body.child(detail_words(
            "music-discography-empty",
            "No releases yet".into(),
        ));
    }
    if let Some(ref err) = s.media.music_page_failed {
        body = body.child(text(err.clone()).font(type_detail()).color(bad()).mt(8.0));
    }
    body
}

fn pinned_back(s: &AppState, f: Frame) -> El {
    el().key("music-back-layer")
        .pin(Some(BACK_INSET), Some(ITEM_BACK_TOP), None, None)
        .w((f.vw - f.panel_w - BACK_INSET - PAGE_X).max(240.0))
        .child(back_row(s))
}

pub(crate) fn detail_shell(s: &AppState, f: Frame, body: El) -> El {
    el().key("music-detail")
        .w_full()
        .h_full()
        .pt(ITEM_TOP)
        .child(
            col()
                .key("music-main-scroll")
                .w_full()
                .h_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(ScrollFade::strength(12.0).with_end(ScrollFade::strength(28.0)))
                .child(
                    col()
                        .w_full()
                        .pt(4.0)
                        .px(PAGE_X)
                        .pb(TRANSPORT_CLEARANCE)
                        .child(body),
                )
                .exo_page_scroll_bar(),
        )
        .child(pinned_back(s, f))
}

fn page_kind(s: &AppState) -> (String, String, String) {
    match &s.media.music_nav {
        MusicNav::Collection {
            uri, kind, title, ..
        } => (uri.clone(), kind.clone(), title.clone()),
        _ => (String::new(), String::new(), String::new()),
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
    text("·").font(type_body()).color(fg_on_art()).mx(2.0)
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
        nav_title.as_str()
    } else {
        header.title.as_str()
    };
    let kind_line = [Some(kind_word(&kind)), release_year(header.date.as_deref())]
        .into_iter()
        .flatten()
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");

    let mut words = col().key("music-item-words").w(width).min_w(0.0);
    if !kind_line.is_empty() {
        words = words.child(text(kind_line).font(type_section()).color(fg_on_art()));
    }
    words = words.child(
        text(title.to_string())
            .font(type_item_title(f.vw - f.panel_w))
            .color(FG)
            .role("heading")
            .w_full()
            .max_lines(3)
            .wrap()
            .mt(8.0),
    );
    let meta = header_meta(&kind, header, count);
    if !meta.is_empty() || !header.artists.is_empty() {
        let mut line = row().w_full().mt(12.0).gap(6.0).center_y().flex_wrap();
        for (i, artist) in header.artists.iter().enumerate() {
            let style = rune::TextStyle {
                weight: 600.0,
                ..type_body()
            };
            line = line.child(artist_link(
                format!("music-page-artist-{i}"),
                artist,
                style,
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
        words = words.child(row().mt(10.0).gap(6.0).flex_wrap().children(
            header.badges.iter().map(|b| {
                el().h(exo_kit::TAG_H)
                    .px(7.0)
                    .radius(RADIUS_TAG)
                    .center()
                    .fill(tag_fill())
                    .child(text(b.clone()).font(type_detail()).color(FG))
            }),
        ));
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
                .mt(10.0),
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
    let (pills, _) = page_pills(s, header, context, can_play);
    action_row(pills, width)
}

fn word_width(label: &str) -> f32 {
    rune::text::advance(label, type_control()) + CONTROL_PAD_X * 2.0 + 16.0 + CONTROL_ICON_GAP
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
        header.title.clone()
    };
    let play_context = context.to_string();
    let mut play = Btn::primary("music-page-play", "Play")
        .icon(icon_play(16.0, PRIMARY_FG))
        .disabled(!can_play)
        .on_press(move |s: &mut AppState| s.music_play_context(&play_context));
    if !can_play {
        play = play.help("Nothing here can be played");
    }
    let shuffle_context = context.to_string();
    let shuffle_uri = if header.uri.is_empty() {
        page_uri
    } else {
        header.uri.clone()
    };
    let shuffle = IconBtn::quiet("music-page-shuffle-btn", "Shuffle", icon_shuffle(16.0, FG))
        .disabled(!can_play)
        .on_press(move |s: &mut AppState| s.music_shuffle_page(&shuffle_context, &shuffle_uri))
        .help(if can_play {
            "Shuffle"
        } else {
            "Shuffle. Nothing here can be played"
        });
    let mut pills = vec![play, shuffle];
    let mut widths = vec![word_width("Play"), CONTROL_H];

    if svc.has_station()
        && let Some(ref station_uri) = header.station
        && !station_uri.is_empty()
    {
        let station = station_uri.clone();
        pills.push(Btn::quiet("music-page-station", "Station").on_press(
            move |s: &mut AppState| s.music_act_simple("station", json!({ "uri": station })),
        ));
        widths.push(word_width("Station"));
    }

    if let Some(save_act) = save_action_for(&kind, header, svc) {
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
                Btn::quiet("music-page-save", "Follow")
                    .icon(icon_heart_outline(16.0, FG))
                    .checked_icon(exo_kit::icon_heart(16.0, FG))
                    .selected_look()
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
                IconBtn::quiet("music-page-save", name, off)
                    .checked_icon(on)
                    .selected_look()
                    .checked(saved)
                    .on_press(toggle),
            );
        }
    }

    let more_open = matches!(s.media.music_menu, Some(MusicMenu::PageMore { .. }));
    pills.push(
        IconBtn::quiet(
            "music-page-more-btn",
            format!("More for {title}"),
            icon_more_horiz(16.0, FG),
        )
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

fn action_row(pills: Vec<El>, width: f32) -> El {
    row()
        .key("music-page-actions")
        .w(width)
        .gap(CONTROL_GAP)
        .center_y()
        .flex_wrap()
        .children(pills)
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
    let status = s.media.music_page_status.as_ref().map(|(m, _)| m.clone());
    let failed = s.media.music_page_failed.clone();
    if downloaded.is_none() && status.is_none() && failed.is_none() {
        return None;
    }
    Some(
        col()
            .key("music-page-notes")
            .gap(6.0)
            .children(downloaded.map(|words| {
                row()
                    .gap(6.0)
                    .center_y()
                    .child(icon_download(16.0, good()))
                    .child(text(words).font(type_detail()).color(FG))
            }))
            .children(status.map(|words| text(words).font(type_detail()).color(FG).role("status")))
            .children(failed.map(|words| text(words).font(type_detail()).color(bad()).wrap())),
    )
}

fn visible_tracks(s: &AppState, data: &PlayerViewData) -> Rc<Vec<usize>> {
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
}

fn page_context(s: &AppState, data: &PlayerViewData) -> String {
    data.context_uri
        .clone()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| page_kind(s).0)
}

fn page_track_rows(
    s: &AppState,
    f: Frame,
    data: &PlayerViewData,
    indices: Rc<Vec<usize>>,
    album_w: f32,
) -> El {
    let (_, kind, _) = page_kind(s);
    let is_album = kind == "album";
    let is_show = kind == "show";
    let is_collection = kind == "collection";
    let context = page_context(s, data);
    let editable = data
        .header
        .as_ref()
        .filter(|h| h.editable.unwrap_or(false))
        .map(|h| h.uri.clone());
    let can_move = editable.is_some()
        && s.media.music_service.has_playlists()
        && s.media.music_page_removed.is_empty();
    let shown = indices.len();
    let total = data.total.unwrap_or(0) as usize;
    let whole = shown >= total;
    let ctx = (!context.is_empty()).then_some(context);
    let ground = f.ground;
    let scale = f.scale;
    let show_album = !is_album && !is_show;
    col()
        .key("music-page-track-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            shown,
            row_height(is_album),
            |_s: &AppState, i| Cow::Owned(format!("music-page-track-{i}")),
            move |s: &AppState, i| {
                let _scope = GroundScope::enter(ground);
                let Some(&raw_idx) = indices.get(i) else {
                    return col();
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
                        context: ctx.as_deref(),
                        query_order: None,
                        playlist: editable.as_deref(),
                        show_album,
                        album_w,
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
        )
}

fn item_list(s: &AppState, f: Frame, data: &PlayerViewData, list_w: f32) -> El {
    let (_, kind, _) = page_kind(s);
    let is_album = kind == "album";
    let is_show = kind == "show";
    let indices = visible_tracks(s, data);
    let shown = indices.len();
    let total = data.total.unwrap_or(0) as usize;
    let album_w = album_width(list_w, !is_album && !is_show);
    let inner = Frame {
        content_w: list_w,
        ..f
    };
    let mut list = col().key("music-item-list").w_full();
    if shown > 0 {
        list = list
            .child(track_head(if is_album { "#" } else { "" }, album_w))
            .child(page_track_rows(s, f, data, indices, album_w));
        let page_size = if is_show { 50 } else { 100 };
        if shown < total && data.tracks.len() >= page_size.min(total) {
            let loading = s.media.music_page_more_loading;
            list = list.child(more_button("music-page-show-more", loading, |s| {
                s.load_music_page_more()
            }));
        }
        if let Some(ref header) = data.header {
            let facts = build_page_facts(header, total.max(shown));
            if !facts.is_empty() {
                list = list.child(el().px(MEDIA_ROW_PAD_X).child(facts_list(&facts)));
            }
        }
    } else {
        list = list.child(el().px(MEDIA_ROW_PAD_X).child(detail_words(
            "music-page-empty",
            if is_show {
                "No episodes here yet".into()
            } else {
                "No songs here yet".into()
            },
        )));
    }
    list.child(
        el().w_full()
            .px(MEDIA_ROW_PAD_X)
            .mt(30.0)
            .child(page_shelves(
                s,
                Frame {
                    content_w: inner.content_w - MEDIA_ROW_PAD_X * 2.0,
                    ..inner
                },
                data,
            )),
    )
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

fn words_height(s: &AppState, f: Frame, header: &PlayerHeader, count: usize, width: f32) -> f32 {
    let (_, kind, nav_title) = page_kind(s);
    let title = if header.title.is_empty() {
        nav_title.as_str()
    } else {
        header.title.as_str()
    };
    let big = type_item_title(f.vw - f.panel_w);
    let mut height =
        line_h(type_section()) + 8.0 + text_lines(title, big, width) as f32 * line_h(big);
    let body = type_body();
    let meta = header_meta(&kind, header, count);
    let words: Vec<&str> = header
        .artists
        .iter()
        .map(|a| a.name.as_str())
        .chain(meta.iter().map(String::as_str))
        .collect();
    if !words.is_empty() {
        let dot = rune::text::advance("·", body) + 6.0;
        let widths = words
            .iter()
            .map(|word| rune::text::advance(word, body) + dot);
        height += 12.0 + wrapped_lines(widths, 6.0, width + dot) as f32 * line_h(body);
    }
    if !header.badges.is_empty() {
        height += 10.0 + exo_kit::TAG_H;
    }
    if let Some(desc) = header.description.as_deref().filter(|d| !d.is_empty()) {
        let small = type_detail();
        height += 10.0 + text_lines(desc, small, width) as f32 * line_h(small);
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
    let big = type_item_title(f.vw - f.panel_w);
    let word = header
        .title
        .split_whitespace()
        .map(|word| rune::text::advance(word, big))
        .fold(0.0, f32::max)
        .ceil()
        .min(f.content_w * 0.5);
    let column = art.max(word);
    let room = f.vh - ITEM_TOP - TRANSPORT_CLEARANCE;
    let notes = page_notes(s, header).map_or(0.0, |_| ITEM_NOTES_TOP + line_h(type_detail()));
    let below = |width: f32| {
        let rows = wrapped_lines(pills.iter().copied(), CONTROL_GAP, width).max(1);
        ITEM_WORDS_TOP
            + words_height(s, f, header, count, width)
            + ITEM_ACTIONS_TOP
            + rows as f32 * CONTROL_H
            + rows.saturating_sub(1) as f32 * CONTROL_GAP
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

pub(crate) fn item_page(s: &AppState, f: Frame, data: &PlayerViewData) -> El {
    let context = page_context(s, data);
    let can_play = !visible_tracks(s, data).is_empty();
    let art = item_art_size(f.vw - f.panel_w, f.vh);
    let stacked = f.content_w < ITEM_STACK_BELOW;
    let fallback = PlayerHeader {
        title: page_kind(s).2,
        ..Default::default()
    };
    let header = data.header.as_ref().unwrap_or(&fallback);
    let count = (data.total.unwrap_or(0) as usize).max(data.tracks.len());
    if stacked {
        let art = art.min(220.0);
        let words_w = (f.content_w - art - 24.0).max(220.0);
        let hero = row()
            .key("music-item-hero")
            .w_full()
            .gap(24.0)
            .items_end()
            .mb(24.0)
            .child(item_cover(s, f, header, art))
            .child(
                col()
                    .gap(16.0)
                    .child(header_words(s, f, header, count, words_w))
                    .child(page_actions(s, header, &context, can_play, words_w))
                    .children(page_notes(s, header)),
            );
        let list = el().mx(-MEDIA_ROW_PAD_X).child(item_list(
            s,
            f,
            data,
            f.content_w + MEDIA_ROW_PAD_X * 2.0,
        ));
        return detail_shell(s, f, col().w_full().child(hero).child(list));
    }
    let (pills, widths) = page_pills(s, header, &context, can_play);
    let (column, art) = hero_fit(s, f, header, count, &widths, art);
    let list_w = (f.content_w - column - COLUMN_GAP).floor();
    let hero = col()
        .key("music-item-hero")
        .w(column + PAGE_X)
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(0.0).with_end(ScrollFade::strength(24.0)))
        .child(
            col()
                .w_full()
                .pl(PAGE_X)
                .pb(TRANSPORT_CLEARANCE)
                .child(item_cover(s, f, header, art))
                .child(header_words(s, f, header, count, column).mt(ITEM_WORDS_TOP))
                .child(action_row(pills, column).mt(ITEM_ACTIONS_TOP))
                .children(page_notes(s, header).map(|n| n.mt(ITEM_NOTES_TOP))),
        );
    let list = col()
        .key("music-main-scroll")
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(ScrollFade::strength(8.0).with_end(ScrollFade::strength(48.0)))
        .child(
            col()
                .w_full()
                .pr(PAGE_X)
                .pb(TRANSPORT_CLEARANCE)
                .child(item_list(s, f, data, list_w)),
        )
        .exo_page_scroll_bar();
    el().key("music-detail")
        .w_full()
        .h_full()
        .pt(ITEM_TOP)
        .child(
            row()
                .w_full()
                .h_full()
                .gap(COLUMN_GAP)
                .child(hero)
                .child(list),
        )
        .child(pinned_back(s, f))
}

pub(crate) fn item_skeleton(s: &AppState, f: Frame) -> El {
    let art = item_art_size(f.vw - f.panel_w, f.vh).min(f.content_w * 0.4);
    let body = row()
        .key("music-item-wait")
        .w_full()
        .gap(COLUMN_GAP)
        .items_start()
        .child(
            col()
                .w(art)
                .child(
                    el().size(art, art)
                        .radius(RADIUS_COVER)
                        .fill(placeholder_fill()),
                )
                .child(text_bone(96.0, 13.0).mt(26.0))
                .child(bone().w((art * 0.72).round()).h(40.0).mt(10.0))
                .child(text_bone((art * 0.55).round(), 14.0).mt(12.0))
                .child(
                    row()
                        .mt(20.0)
                        .gap(CONTROL_GAP)
                        .children([78.0, 100.0, 86.0].map(|w| {
                            el().w(w)
                                .h(CONTROL_H)
                                .radius(RADIUS_PILL)
                                .fill(placeholder_fill())
                        })),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .child(
                    text("Loading…")
                        .font(type_detail())
                        .color(fg_tertiary())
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
    let mut c = col().w_full().gap(30.0);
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
    let fallback = PlayerHeader {
        title: page_title.clone(),
        ..Default::default()
    };
    let header = data.header.as_ref().unwrap_or(&fallback);
    let context = page_context(s, data);
    let indices = visible_tracks(s, data);
    let mut body = col().w_full().gap(30.0);

    let banner = header.banner.as_deref().filter(|b| !b.is_empty());
    let mut hero = col().key("music-item-hero").w_full().gap(20.0);
    if let Some(banner) = banner {
        let height = (f.vh * 0.28).clamp(190.0, 340.0).round();
        hero = hero.child(
            el().key("music-artist-banner")
                .w_full()
                .h(height)
                .radius(RADIUS_COVER)
                .clip_rounded(RADIUS_COVER)
                .child(
                    render_art(s, banner, None, RADIUS_COVER, false, f.scale)
                        .aspect_ratio(f.content_w / height),
                ),
        );
    }
    let art = if header.image.is_empty() {
        0.0
    } else {
        ARTIST_ART
    };
    let words_w = (f.content_w - art - if art > 0.0 { 28.0 } else { 0.0 }).clamp(240.0, 820.0);
    let mut identity = row().w_full().gap(28.0).center_y();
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
            .gap(18.0)
            .child(header_words(s, f, header, 0, words_w))
            .child(page_actions(s, header, &context, true, words_w))
            .children(page_notes(s, header)),
    );
    body = body.child(hero.child(identity));

    if !indices.is_empty() {
        let action = data.more.as_ref().map(|more| {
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
        let album_w = album_width(f.content_w, true);
        body = body.child(
            col()
                .w_full()
                .child(section_head("Top songs", action))
                .child(
                    el().mx(-MEDIA_ROW_PAD_X)
                        .child(page_track_rows(s, f, data, indices, album_w)),
                ),
        );
    }
    body = body.child(artist_sections(s, f, &page_uri, &page_title, data));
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

    let mut c = col().w_full().gap(30.0);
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
    if !data.concerts.is_empty() {
        c = c.child(tour_section(&data.concerts));
    }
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
    if let Some(ref about) = data.about {
        if !about.bio.is_empty() || about.listeners > 0 || about.followers > 0 {
            c = c.child(artist_about_section(s, f, about));
        }
    } else if let Some(ref hdr) = data.header
        && (hdr.about.as_deref().is_some_and(|a| !a.is_empty()) || !hdr.facts.is_empty())
    {
        c = c.child(artist_biography_section(hdr));
    }
    c
}

fn tour_section(concerts: &[Concert]) -> El {
    col()
        .w_full()
        .max_w(MEDIA_LIST_MAX_W)
        .child(section_head("On tour", None))
        .child(
            col()
                .mx(-MEDIA_ROW_PAD_X)
                .children(concerts.iter().take(8).enumerate().map(|(i, c)| {
                    let day = c.date.get(..10).unwrap_or(c.date.as_str());
                    let title = if c.place.is_empty() {
                        c.title.as_str()
                    } else {
                        c.place.as_str()
                    };
                    MediaRow::new(format!("music-tour-{i}"), title)
                        .lead(
                            el().w(scaled(80.0))
                                .child(text(day.to_string()).font(type_detail()).color(FG)),
                        )
                        .sub_text(c.venue.clone())
                        .passive()
                })),
        )
}

fn artist_about_section(s: &AppState, f: Frame, about: &ArtistAbout) -> El {
    let expanded = s.media.music_about_expanded;
    let mut stats = row().gap(16.0).flex_wrap();
    if about.rank > 0 {
        stats = stats.child(
            text(format!("#{} in the world", format_commas(about.rank)))
                .font(type_row_title())
                .color(FG),
        );
    }
    if about.listeners > 0 {
        let lbl = if about.listeners == 1 {
            "1 monthly listener".to_string()
        } else {
            format!("{} monthly listeners", format_commas(about.listeners))
        };
        stats = stats.child(text(lbl).font(type_row_title()).color(FG));
    }
    if about.followers > 0 {
        let lbl = if about.followers == 1 {
            "1 follower".to_string()
        } else {
            format!("{} followers", format_commas(about.followers))
        };
        stats = stats.child(text(lbl).font(type_body()).color(fg_on_art()));
    }

    let mut text_col = col().grow(1.0).w(0.0).min_w(0.0).gap(12.0).child(stats);
    if !about.bio.is_empty() {
        let long = about.bio.chars().count() > 320;
        let shown_bio = if long && !expanded {
            let mut clipped: String = about.bio.chars().take(320).collect();
            clipped.push('…');
            clipped
        } else {
            about.bio.clone()
        };
        text_col = text_col.child(
            text(shown_bio)
                .font(exo_kit::type_read())
                .color(fg_on_art())
                .max_w(640.0)
                .wrap(),
        );
        if long {
            let chevron = if expanded {
                icon_chevron_up(16.0, FG)
            } else {
                icon_chevron_down(16.0, FG)
            };
            text_col = text_col.child(
                row().child(
                    IconBtn::quiet("music-about-toggle", "Full biography", chevron)
                        .compact()
                        .expanded(expanded)
                        .on_press(|s: &mut AppState| {
                            s.media.music_about_expanded = !s.media.music_about_expanded;
                        }),
                ),
            );
        }
    }

    if !about.cities.is_empty() {
        text_col = text_col.child(col().w_full().max_w(420.0).children(
            about.cities.iter().take(5).map(|city| {
                let place = if city.country.is_empty() {
                    city.city.clone()
                } else {
                    format!("{}, {}", city.city, city.country)
                };
                let listeners_lbl = if city.listeners == 1 {
                    "1 listener".to_string()
                } else {
                    format!("{} listeners", format_commas(city.listeners))
                };
                col()
                    .w_full()
                    .child(
                        row()
                            .w_full()
                            .h(34.0)
                            .center_y()
                            .justify_between()
                            .child(text(place).font(type_detail()).color(FG))
                            .child(text(listeners_lbl).font(type_detail()).color(fg_on_art())),
                    )
                    .child(divider())
            }),
        ));
    }

    if !about.links.is_empty() {
        text_col = text_col.child(row().gap(CONTROL_GAP).flex_wrap().children(
            about.links.iter().enumerate().map(|(i, link)| {
                let url = link.url.clone();
                Btn::quiet(format!("music-about-link-{i}"), link.name.clone())
                    .compact()
                    .icon(icon_external(16.0, FG))
                    .on_press(move |s: &mut AppState| s.music_open_external_url(&url))
            }),
        ));
    }

    let mut body = row().w_full().gap(28.0).items_start();
    if !about.image.is_empty() {
        body = body.child(render_art(
            s,
            &about.image,
            Some(200.0),
            RADIUS_COVER,
            false,
            f.scale,
        ));
    }
    col()
        .w_full()
        .gap(16.0)
        .child(section_head("About", None))
        .child(body.child(text_col))
}

fn artist_biography_section(hdr: &PlayerHeader) -> El {
    let mut c = col()
        .w_full()
        .gap(12.0)
        .child(section_head(format!("About {}", hdr.title), None));
    if let Some(ref about) = hdr.about
        && !about.is_empty()
    {
        c = c.child(
            text(about.clone())
                .font(exo_kit::type_read())
                .color(fg_on_art())
                .max_w(640.0)
                .wrap(),
        );
    }
    if !hdr.facts.is_empty() {
        c = c.child(facts_list(&hdr.facts));
    }
    c
}

fn facts_list(facts: &[String]) -> El {
    col()
        .w_full()
        .mt(16.0)
        .gap(4.0)
        .children(facts.iter().map(|f| media_detail(f.clone())))
}

pub(crate) struct TrackRowArgs<'a> {
    pub idx: usize,
    pub total: usize,
    pub track: &'a PlayerTrack,
    pub context: Option<&'a str>,
    pub query_order: Option<&'a str>,
    pub playlist: Option<&'a str>,
    pub show_album: bool,
    pub album_w: f32,
    pub page_artists: Option<&'a [PlayerArtist]>,
    pub numbered: bool,
    pub liked_page: bool,
    pub can_move: bool,
    pub whole: bool,
    pub scale: f32,
    pub key_prefix: &'a str,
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
    let active = !s.media.music_track_uri.is_empty() && s.media.music_track_uri == a.track.uri;
    let playing = active && s.media.playback.as_ref().is_some_and(|p| p.is_playing());
    let uri = a.track.uri.clone();
    let ctx = a.context.map(String::from);
    let q_ord = a.query_order.map(String::from);
    let idx = a.idx;
    let more_key = format!("{}-more-{}", a.key_prefix, a.idx);
    let ground = Ground::current();
    let quiet = if ground.is_art() {
        fg_on_art()
    } else {
        fg_tertiary()
    };
    let playable = a.track.playable;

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
    let dur_color = match feedback {
        Some((_, _, true, _)) => bad(),
        Some((_, _, false, _)) => FG,
        None if active => FG,
        None => quiet,
    };

    let lead = if a.numbered {
        if active {
            el().size(MEDIA_LEAD_W, MEDIA_LEAD_W)
                .center()
                .role("img")
                .label(if playing { "Playing" } else { "Paused" })
                .child(if playing {
                    playing_bars(FG)
                } else {
                    icon_pause(16.0, FG)
                })
        } else {
            let number = text(format!("{}", a.idx + 1))
                .font(type_control())
                .color(quiet);
            if playable {
                swap_layers(number, icon_play(16.0, FG))
            } else {
                el().size(MEDIA_LEAD_W, MEDIA_LEAD_W).center().child(number)
            }
        }
    } else {
        let mut art = el()
            .size(MEDIA_THUMB, MEDIA_THUMB)
            .radius(RADIUS_SMALL)
            .clip_rounded(RADIUS_SMALL)
            .child(render_art(
                s,
                &a.track.image,
                Some(MEDIA_THUMB),
                RADIUS_SMALL,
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
                    icon_pause(16.0, FG)
                } else {
                    icon_play(16.0, FG)
                });
            if !active {
                veil = veil.group_opacity(0.0, 1.0);
            }
            art = art.child(veil);
        }
        art
    };

    let explicit = a.track.explicit.then(|| {
        el().size(16.0, 16.0)
            .radius(4.0)
            .fill(tag_fill())
            .center()
            .role("img")
            .label("Explicit")
            .child(text("E").font(type_count()).color(FG))
    });

    let own_artists = a.page_artists.is_none_or(|page| {
        a.track.artists.len() != page.len()
            || a.track
                .artists
                .iter()
                .zip(page)
                .any(|(t, p)| t.name != p.name)
    });
    let artist_node = (!a.track.artists.is_empty() && own_artists).then(|| {
        let first = a.track.artists[0].clone();
        let line = a.track.artist_line();
        if first.uri.is_empty() {
            return media_detail(line);
        }
        let key = format!("{}-artist-{}", a.key_prefix, a.idx);
        media_link(key, line.clone(), line, type_detail(), quiet).on_press(
            move |s: &mut AppState| {
                s.music_open_nav(MusicNav::Collection {
                    uri: first.uri.clone(),
                    kind: "artist".into(),
                    title: first.name.clone(),
                    edit: false,
                });
            },
        )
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
            episode = Some(media_detail(ep_parts.join(" · ")));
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
        .second_line(sub)
        .lead(
            el().w(if a.numbered {
                MEDIA_LEAD_W
            } else {
                MEDIA_THUMB
            })
            .child(lead),
        );

    if a.show_album && a.album_w > 0.0 {
        let cell = el().w(a.album_w).min_w(0.0);
        line = line.column(match a.track.album {
            Some(ref album) if !album.uri.is_empty() => {
                let alb_uri = album.uri.clone();
                let alb_name = album.name.clone();
                cell.child(
                    media_link(
                        format!("{}-album-{}", a.key_prefix, a.idx),
                        album.name.clone(),
                        album.name.clone(),
                        type_detail(),
                        quiet,
                    )
                    .on_press(move |s: &mut AppState| {
                        s.music_open_nav(MusicNav::Collection {
                            uri: alb_uri.clone(),
                            kind: "album".into(),
                            title: alb_name.clone(),
                            edit: false,
                        });
                    }),
                )
            }
            Some(ref album) => cell.child(media_detail(album.name.clone())),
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
        let like_uri = a.track.uri.clone();
        let like_uid = a.track.uid.clone();
        let liked_page = a.liked_page;
        let button = IconBtn::plain(
            format!("{}-like-{}", a.key_prefix, a.idx),
            label,
            icon_heart_outline(16.0, quiet),
        )
        .checked_icon(exo_kit::icon_heart(16.0, quiet))
        .selected_look()
        .checked(liked_now)
        .on_press(move |s: &mut AppState| {
            toggle_track_like(s, &like_uri, &like_uid, liked_now, liked_page)
        });
        el().size(CONTROL_H, CONTROL_H)
            .group_opacity(if liked_now { 1.0 } else { 0.0 }, 1.0)
            .child(button)
    };

    let menu_track = a.track.clone();
    let menu_pl = a.playlist.map(String::from);
    let menu_anchor = more_key.clone();
    let menu_total = a.total;
    let menu_show_album = a.show_album;
    let menu_liked_page = a.liked_page;
    let menu_can_move = a.can_move;
    let menu_whole = a.whole;
    let menu = move |point: Option<(f32, f32)>| MusicMenu::TrackMore {
        track: menu_track.clone(),
        index: idx,
        total: menu_total,
        playlist: menu_pl.clone(),
        show_album: menu_show_album,
        liked_page: menu_liked_page,
        can_move: menu_can_move,
        whole: menu_whole,
        anchor_key: menu_anchor.clone(),
        point,
        open_submenu: None,
    };
    let open_menu = menu.clone();

    let more_open = matches!(
        s.media.music_menu,
        Some(MusicMenu::TrackMore { ref anchor_key, .. }) if anchor_key == &more_key
    );
    let more = IconBtn::plain(
        more_key,
        format!("More for {}", a.track.title),
        icon_more_horiz(16.0, quiet),
    )
    .expanded(more_open)
    .on_press(move |s: &mut AppState| {
        s.load_music_user_playlists();
        s.media.music_menu = Some(open_menu(None));
    });

    line = line
        .trailing(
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
        )
        .trailing(
            row().w(scaled(MEDIA_TIME_W)).justify_end().child(
                text(dur)
                    .font(type_detail().features("'tnum' 1"))
                    .color(dur_color),
            ),
        );

    let row = line.build_with(move |node| {
        let node = node.on_secondary_press(move |s: &mut AppState, p, _| {
            s.load_music_user_playlists();
            s.media.music_menu = Some(menu(Some((p.x, p.y))));
        });
        if playable {
            node.on_press(move |s: &mut AppState| {
                s.music_play_uri_ordered(&uri, ctx.as_deref(), Some(idx), q_ord.as_deref());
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

    let header = col()
        .w_full()
        .child(
            row()
                .w_full()
                .px(INSET_X)
                .py(INSET_Y)
                .gap(12.0)
                .justify_between()
                .center_y()
                .child(text(heading).font(type_title()).color(FG))
                .child(
                    IconBtn::plain(
                        "music-sheet-close",
                        "Close dialog",
                        icon_close(16.0, fg_secondary()),
                    )
                    .compact()
                    .on_press(|s: &mut AppState| s.media.music_playlist_sheet = None),
                ),
        )
        .child(divider());

    let mut children: Vec<El> = Vec::new();
    if s.media.music_service.has_cover() {
        let preview = if let Some(ref img) = sheet.cover_preview {
            render_art_image(Some(img.clone()), Some(140.0), RADIUS_COVER, false)
        } else {
            render_art(s, &sheet.image_url, Some(140.0), RADIUS_COVER, false, scale)
        };
        children.push(row().w_full().gap(14.0).center_y().child(preview).child(
            Btn::quiet("music-sheet-pick-cover", "Choose picture").on_press_tx(
                |_: &mut AppState, tx| {
                    let opts =
                        FileDialogOptions::default().filter("Pictures", &["jpg", "jpeg", "png"]);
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
        ));
    }

    let name_field = text_field(
        text_input(&sheet.name_edit, type_body())
            .key("music-sheet-name-input")
            .label("Name")
            .autofocus()
            .single_line()
            .placeholder("Playlist name", fg_secondary())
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
            .px(12.0)
            .py(10.0)
            .cursor(Cursor::Text)
            .fill(Ground::Raised.control_fill()),
        text_input(&sheet.desc_edit, type_body())
            .key("music-sheet-desc-input")
            .label("Description")
            .w_full()
            .color(FG)
            .placeholder("Add an optional description", fg_secondary())
            .on_edit(edit_access(|s: &mut AppState| {
                match s.media.music_playlist_sheet.as_mut() {
                    Some(sheet) => &mut sheet.desc_edit,
                    None => &mut s.ui_discard_edit,
                }
            })),
        RADIUS_FIELD,
    );

    children.push(
        col()
            .w_full()
            .gap(6.0)
            .child(text("Name").font(type_detail()).color(fg_secondary()))
            .child(name_field),
    );
    children.push(
        col()
            .w_full()
            .gap(6.0)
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
            col()
                .w_full()
                .gap(6.0)
                .child(text("Privacy").font(type_detail()).color(fg_secondary()))
                .child(chip_row(priv_chips)),
        );
    }

    if let Some(ref err) = sheet.error {
        children.push(text(err.clone()).font(type_detail()).color(bad()).wrap());
    }

    let footer = row()
        .w_full()
        .px(INSET_X)
        .py(INSET_Y)
        .justify_end()
        .gap(8.0)
        .child(
            Btn::quiet("music-sheet-cancel", "Cancel")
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
    let max_h = (vp_h - TOP_BAR_H - 48.0).clamp(280.0, 640.0);

    modal_host("music-playlist-sheet", |s: &mut AppState| {
        s.media.music_playlist_sheet = None;
    })
    .label(heading)
    .material(Material::Raised)
    .width(SHEET_W)
    .max_h(max_h)
    .return_focus(return_focus)
    .header(header)
    .footer(footer)
    .body_gap(14.0)
    .children(children)
    .build()
}

pub(crate) fn room_state_replaces_chrome(state: &MusicRoomState) -> bool {
    matches!(
        state,
        MusicRoomState::SignedOut | MusicRoomState::NotPremium | MusicRoomState::Error(_)
    )
}
