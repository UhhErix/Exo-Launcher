use crate::media_state::{
    MusicMenu, MusicNav, MusicRoomState, PlaylistSheetState, format_commas, page_for_card,
};
use crate::music::{
    icon_heart, primary_circle_play_btn, render_art, render_art_image, shelf_grid, shelf_section,
};
use crate::state::AppState;
use exo_kit::{
    BG, Btn, CARD_PAD_X, CARD_PAD_Y, Chip, DISABLED_ALPHA, ExoGlass, FG, FOCUS_RING_OFFSET,
    FOCUS_RING_WIDTH, GAP, IconBtn, PRESS_SCALE, PRIMARY_FG, RADIUS_CARD, RADIUS_PANEL,
    RADIUS_PILL, RADIUS_SHEET, RADIUS_SMALL, ROW_PRESS_SCALE, SEARCH_FIELD_H, SPRING_BASE,
    SPRING_QUICK, SelectTrigger, TITLEBAR_HEIGHT, art_surface_fill, bad, card_border, chip_row,
    divider, fg_faint, fg_muted, focus_ring_color, glass_rim_bottom, glass_rim_top,
    glass_still_control_fill, good, hover_fill, icon_close, icon_download, icon_external,
    icon_more_horiz, icon_play, modal_host, pressed_fill, scrim_fill, search_field, section_head,
    select_trigger, store_logo, surface_card, text_field, type_body, type_page, type_small,
    type_title,
};
use exo_rpc::{
    ArtistAbout, Concert, PlayerCard, PlayerHeader, PlayerLink, PlayerSection, PlayerTrack,
    PlayerViewData, format_duration_ms,
};
use rune::{
    Cursor, El, FileDialogOptions, GrowthSpec, col, edit_access, el, row, text, text_input,
};
use serde_json::json;
use std::borrow::Cow;
use std::rc::Rc;

fn bone() -> El {
    el().fill(art_surface_fill()).radius(RADIUS_SMALL)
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
    let mut body = col().items_center().gap(20.0);
    if let Some(logo) = store_logo(svc.logo_id(), 56.0) {
        body = body.child(logo);
    }
    if let Some(ref note) = s.media.music_room_message
        && !note.is_empty()
    {
        body = body.child(
            text(note.clone())
                .font(type_body())
                .color(fg_muted())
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
    .busy(busy)
    .on_press(move |s: &mut AppState| {
        if let Some(url) = upgrade_url {
            s.music_open_external_url(url);
        } else {
            s.music_sign_in();
        }
    });
    body = body.child(sign_btn);

    if let Some(ref err) = s.media.music_sign_in_message {
        body = body.child(
            text(err.clone())
                .font(type_small())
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
                .color(fg_muted())
                .wrap()
                .max_w(420.0),
        );
    }

    body = body.child(change_service_button());

    el().key("music-signin-screen")
        .w_full()
        .h_full()
        .fill(BG)
        .center()
        .child(body)
}

pub(crate) fn error_view(s: &AppState, msg: &str) -> El {
    let svc = s.media.music_service;
    let detail = if msg.is_empty() {
        format!("Exo couldn’t open {}.", svc.label())
    } else {
        msg.to_string()
    };
    el().key("music-error-screen")
        .w_full()
        .h_full()
        .fill(BG)
        .center()
        .child(
            col()
                .items_center()
                .gap(12.0)
                .child(
                    text(format!("{} unavailable", svc.label()))
                        .font(type_title())
                        .color(FG),
                )
                .child(
                    text(detail)
                        .font(type_body())
                        .color(fg_muted())
                        .wrap()
                        .max_w(420.0),
                )
                .child(
                    row()
                        .gap(10.0)
                        .mt(8.0)
                        .child(
                            Btn::primary("music-retry-btn", "Try again")
                                .on_press(|s: &mut AppState| s.load_music_room()),
                        )
                        .child(change_service_button()),
                ),
        )
}

pub(crate) fn wait_view(s: &AppState) -> El {
    let recent_bones = el()
        .w_full()
        .mb(28.0)
        .equal_columns(4)
        .gap(12.0)
        .children((0..8).map(|i| {
            row()
                .key(format!("music-wait-recent-{i}"))
                .w_full()
                .h(56.0)
                .px(6.0)
                .py(6.0)
                .gap(12.0)
                .radius(RADIUS_CARD)
                .fill(surface_card())
                .border(1.0, card_border())
                .center_y()
                .child(
                    el().size(44.0, 44.0)
                        .radius(RADIUS_SMALL)
                        .fill(art_surface_fill()),
                )
                .child(bone().h(12.0).grow(1.0))
        }));

    let shelf_bones = |idx: usize| {
        col()
            .w_full()
            .mb(28.0)
            .gap(12.0)
            .child(bone().w(160.0).h(18.0))
            .child(
                el().w_full()
                    .equal_columns(5)
                    .gap(20.0)
                    .children((0..5).map(move |j| {
                        col()
                            .key(format!("music-wait-card-{idx}-{j}"))
                            .w_full()
                            .gap(8.0)
                            .child(
                                el().w_full()
                                    .aspect_ratio(1.0)
                                    .radius(RADIUS_CARD)
                                    .fill(art_surface_fill()),
                            )
                            .child(bone().w(92.0).h(12.0))
                            .child(bone().w(64.0).h(10.0))
                    })),
            )
    };

    col()
        .key("music-wait-bones")
        .w_full()
        .child(
            row()
                .w_full()
                .mb(16.0)
                .justify_between()
                .center_y()
                .child(
                    text(format!("Opening {}…", s.media.music_service.label()))
                        .font(type_body())
                        .color(fg_muted()),
                )
                .child(change_service_button()),
        )
        .child(recent_bones)
        .child(shelf_bones(0))
        .child(shelf_bones(1))
}

pub(crate) fn music_wait_room() -> El {
    let side_nav = col().w_full().gap(6.0).children((0..2).map(|i| {
        row()
            .key(format!("music-wait-nav-{i}"))
            .w_full()
            .h(36.0)
            .px(10.0)
            .gap(10.0)
            .center_y()
            .child(bone().size(16.0, 16.0))
            .child(bone().w(if i == 0 { 52.0 } else { 78.0 }).h(11.0))
    }));
    let side_rows = col().w_full().gap(6.0).children((0..12).map(|i| {
        let w1 = 76.0 + ((i * 23) % 72) as f32;
        let w2 = 44.0 + ((i * 19) % 52) as f32;
        row()
            .key(format!("music-wait-lib-{i}"))
            .w_full()
            .h(46.0)
            .px(6.0)
            .gap(10.0)
            .center_y()
            .child(
                el().size(36.0, 36.0)
                    .radius(RADIUS_SMALL)
                    .fill(art_surface_fill()),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(6.0)
                    .child(bone().w(w1).h(10.0))
                    .child(bone().w(w2).h(8.0)),
            )
    }));
    let sidebar = col()
        .key("music-wait-sidebar")
        .w(272.0)
        .h_full()
        .px(10.0)
        .py(12.0)
        .gap(12.0)
        .radius(RADIUS_PANEL)
        .fill(surface_card())
        .border(1.0, card_border())
        .clip_rounded(RADIUS_PANEL)
        .child(side_nav)
        .child(side_rows);

    let recent_bones = el()
        .w_full()
        .mb(28.0)
        .equal_columns(4)
        .gap(12.0)
        .children((0..8).map(|i| {
            let tw = 70.0 + ((i * 37) % 130) as f32;
            row()
                .key(format!("music-wait-room-recent-{i}"))
                .w_full()
                .h(56.0)
                .px(6.0)
                .py(6.0)
                .gap(12.0)
                .radius(RADIUS_CARD)
                .fill(surface_card())
                .border(1.0, card_border())
                .center_y()
                .child(
                    el().size(44.0, 44.0)
                        .radius(RADIUS_SMALL)
                        .fill(art_surface_fill()),
                )
                .child(bone().w(tw).h(11.0))
        }));

    let shelf_bones = |idx: usize| {
        col()
            .w_full()
            .mb(28.0)
            .gap(12.0)
            .child(bone().w(if idx == 0 { 130.0 } else { 220.0 }).h(16.0))
            .child(
                el().w_full()
                    .equal_columns(6)
                    .gap(20.0)
                    .children((0..6).map(move |j| {
                        let tw = 64.0 + (((idx * 7 + j) * 29) % 68) as f32;
                        let sw = 40.0 + (((idx * 5 + j) * 23) % 48) as f32;
                        col()
                            .key(format!("music-wait-room-card-{idx}-{j}"))
                            .w_full()
                            .gap(8.0)
                            .child(
                                el().w_full()
                                    .aspect_ratio(1.0)
                                    .radius(RADIUS_CARD)
                                    .fill(art_surface_fill()),
                            )
                            .child(bone().w(tw).h(11.0))
                            .child(bone().w(sw).h(9.0))
                    })),
            )
    };

    let main_pane = col()
        .key("music-wait-main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .px(24.0)
        .py(18.0)
        .radius(RADIUS_PANEL)
        .fill(surface_card())
        .border(1.0, card_border())
        .clip_rounded(RADIUS_PANEL)
        .child(
            row().w_full().mb(22.0).justify_end().center_y().child(
                el().w(260.0)
                    .h(SEARCH_FIELD_H)
                    .radius(RADIUS_PILL)
                    .fill(art_surface_fill()),
            ),
        )
        .child(recent_bones)
        .child(shelf_bones(0))
        .child(shelf_bones(1));

    let bar = row()
        .key("music-wait-bar")
        .pin(Some(288.0), None, Some(16.0), Some(18.0))
        .h(76.0)
        .justify_center()
        .center_y()
        .child(
            row()
                .w(1040.0)
                .max_w(1040.0)
                .h(76.0)
                .px(14.0)
                .radius(RADIUS_SHEET)
                .fill(glass_still_control_fill())
                .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
                .center_y()
                .child(
                    row()
                        .w(340.0)
                        .gap(12.0)
                        .center_y()
                        .child(
                            el().size(48.0, 48.0)
                                .radius(RADIUS_SMALL)
                                .fill(art_surface_fill()),
                        )
                        .child(
                            col()
                                .gap(6.0)
                                .child(bone().w(84.0).h(11.0))
                                .child(bone().w(62.0).h(9.0)),
                        ),
                )
                .child(
                    row().grow(1.0).justify_center().center_y().child(
                        el().size(40.0, 40.0)
                            .radius(RADIUS_PILL)
                            .fill(art_surface_fill()),
                    ),
                )
                .child(el().w(340.0)),
        );

    el().key("music-room")
        .w_full()
        .h_full()
        .fill(BG)
        .child(
            row()
                .w_full()
                .h_full()
                .pt(TITLEBAR_HEIGHT)
                .px(GAP)
                .pb(GAP)
                .gap(GAP)
                .child(sidebar)
                .child(main_pane),
        )
        .child(bar)
}

pub(crate) fn change_service_button() -> El {
    Btn::quiet("music-change-service", "Change music service")
        .on_press(|s: &mut AppState| s.open_music_settings())
}

pub(crate) fn songs_page(s: &AppState, scale: f32) -> El {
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

    let play_btn = Btn::primary("music-songs-play", "Play")
        .icon(icon_play(14.0, PRIMARY_FG))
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
        .pb(12.0)
        .gap(12.0)
        .center_y()
        .child(text("Songs").font(type_title()).color(FG))
        .child(el().grow(1.0))
        .child(play_btn)
        .child(filter_box);

    if !s.media.music_songs_sorts.is_empty() {
        let sort_open = matches!(s.media.music_menu, Some(MusicMenu::SongsSort));
        head = head.child(select_trigger(
            SelectTrigger::new("music-songs-sort-btn", "Sort", sort_label)
                .flat(true)
                .open(sort_open),
            |s: &mut AppState, _| {
                s.media.music_menu = if matches!(s.media.music_menu, Some(MusicMenu::SongsSort)) {
                    None
                } else {
                    Some(MusicMenu::SongsSort)
                };
            },
        ));
    }

    let mut body = col()
        .w_full()
        .child(head)
        .child(el().w_full().mb(14.0).child(divider()));
    if let Some(ref err) = s.media.music_songs_error {
        body = body.child(text(err.clone()).font(type_small()).color(bad()).mb(12.0));
    } else if !s.media.music_songs_loaded {
        body = body.child(col().w_full().gap(6.0).children((0..5).map(|i| {
            let w1 = 160.0 + ((i * 37) % 120) as f32;
            let w2 = 96.0 + ((i * 29) % 80) as f32;
            row()
                .key(format!("music-songs-wait-{i}"))
                .w_full()
                .h(52.0)
                .px(8.0)
                .gap(12.0)
                .center_y()
                .child(
                    el().size(40.0, 40.0)
                        .radius(RADIUS_SMALL)
                        .fill(art_surface_fill()),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .child(bone().w(w1).h(12.0))
                        .child(bone().w(w2).h(10.0)),
                )
        })));
    } else if total == 0 {
        let msg = if !s.media.music_songs_applied_filter.is_empty() {
            format!("No songs match “{}”", s.media.music_songs_applied_filter)
        } else {
            "No songs in your library yet".into()
        };
        body = body.child(text(msg).font(type_body()).color(fg_muted()).py(24.0));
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
        let list = col()
            .key("music-songs-rows")
            .w_full()
            .gap(2.0)
            .growth(GrowthSpec::default())
            .virtual_rows(
                shown_len,
                54.0,
                |_s: &AppState, i| Cow::Owned(format!("music-song-row-{i}")),
                move |s: &AppState, i| {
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
        body = body.child(list);

        if s.media.music_songs_tracks.len() < total {
            let loading = s.media.music_songs_loading_more;
            body = body.child(
                row().w_full().mt(16.0).child(
                    Btn::secondary(
                        "music-songs-more",
                        if loading { "Loading…" } else { "Show more" },
                    )
                    .busy(loading)
                    .on_press(|s: &mut AppState| s.load_music_songs(true)),
                ),
            );
        }
    }

    body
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

pub(crate) fn search_page(s: &AppState, data: &PlayerViewData, scale: f32) -> El {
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

    let mut body = col().w_full();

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
        body = body.child(el().w_full().mb(18.0).child(chip_row(chips)));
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
            body = body.child(el().w_full().mb(18.0).child(chip_row(chips)));
        }
    }

    if top.is_none() && groups.is_empty() && !has_songs {
        return body.child(
            text(format!("No results for “{query}”"))
                .font(type_body())
                .color(fg_muted())
                .py(24.0),
        );
    }

    let whole = !filter.is_empty() || !only.is_empty();
    let songs_title = data
        .filters
        .iter()
        .find(|o| o.id == filter)
        .map(|o| o.name.as_str())
        .unwrap_or("Songs");

    if only.is_empty()
        && let Some(top_card) = top
        && !data.tracks.is_empty()
        && !whole
    {
        let top_el = top_result_card(s, top_card, scale);
        let songs_el =
            search_songs_section(s, "Songs", &data.tracks, false, false, false, 4, scale);
        body = body.child(
            row()
                .w_full()
                .mb(28.0)
                .gap(24.0)
                .child(el().w(380.0).child(top_el))
                .child(el().grow(1.0).min_w(0.0).child(songs_el)),
        );
    } else {
        if only.is_empty()
            && let Some(top_card) = top
        {
            body = body.child(
                el().w(420.0)
                    .mb(24.0)
                    .child(top_result_card(s, top_card, scale)),
            );
        }
        if (only.is_empty() || only == "tracks") && !data.tracks.is_empty() {
            body = body.child(search_songs_section(
                s,
                songs_title,
                &data.tracks,
                whole,
                true,
                false,
                6,
                scale,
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
        if !only.is_empty() {
            body = body.child(shelf_grid(s, 100 + g_idx, name, cards, None, scale));
        } else {
            let sec = PlayerSection {
                title: (*name).into(),
                more: None,
                items: cards.to_vec(),
            };
            body = body.child(shelf_section(s, 100 + g_idx, &sec, scale));
        }
    }

    if (only.is_empty() || only == "episodes") && !data.episodes.is_empty() {
        body = body.child(search_songs_section(
            s,
            "Episodes",
            &data.episodes,
            whole,
            false,
            true,
            6,
            scale,
        ));
    }

    body
}

fn top_result_card(s: &AppState, card: &PlayerCard, scale: f32) -> El {
    let is_artist = card.kind == "artist";
    let art_r = if is_artist { RADIUS_PILL } else { RADIUS_CARD };
    let kind = kind_display(&card.kind);
    let sub = [kind, card.subtitle.as_str()]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let card_open = card.clone();
    let card_play = card.clone();

    col()
        .w_full()
        .gap(12.0)
        .child(section_head("Top result", None))
        .child(
            row()
                .key("music-search-top")
                .role("button")
                .label(card.title.clone())
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .hit()
                .cursor(Cursor::Pointer)
                .press_on_down()
                .press_scale(ROW_PRESS_SCALE)
                .w_full()
                .px(16.0)
                .py(16.0)
                .gap(16.0)
                .radius(RADIUS_PANEL)
                .fill(surface_card())
                .border(1.0, card_border())
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .motion(SPRING_QUICK)
                .center_y()
                .on_press(move |s: &mut AppState| {
                    if let Some(nav) = page_for_card(&card_open) {
                        s.music_open_nav(nav);
                    } else {
                        s.music_play_card(&card_open);
                    }
                })
                .child(render_art(s, &card.image, Some(88.0), art_r, false, scale))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            text(card.title.clone())
                                .font(type_title())
                                .color(FG)
                                .truncate(),
                        )
                        .child(text(sub).font(type_small()).color(fg_muted()).truncate()),
                )
                .child(primary_circle_play_btn(
                    "music-search-top-play",
                    format!("Play {}", card.title),
                    40.0,
                    false,
                    false,
                    move |s: &mut AppState| s.music_play_card(&card_play),
                )),
        )
}

#[allow(clippy::too_many_arguments)]
fn search_songs_section(
    s: &AppState,
    title: &str,
    tracks: &[PlayerTrack],
    whole: bool,
    show_album: bool,
    is_episodes: bool,
    limit: usize,
    scale: f32,
) -> El {
    let slice = if whole {
        tracks
    } else {
        &tracks[..tracks.len().min(limit)]
    };
    let count = slice.len();
    let rows = if whole && count > 20 {
        let list_key = if is_episodes {
            "music-search-episodes-rows"
        } else {
            "music-search-tracks-rows"
        };
        col()
            .key(list_key)
            .w_full()
            .gap(2.0)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                54.0,
                |_s: &AppState, i| Cow::Owned(format!("music-search-track-{i}")),
                move |s: &AppState, i| {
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
        col()
            .w_full()
            .gap(2.0)
            .children(slice.iter().enumerate().map(|(i, t)| {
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
                        numbered: false,
                        liked_page: false,
                        can_move: false,
                        whole: true,
                        scale,
                        key_prefix: "music-search-track",
                    },
                )
            }))
    };
    col()
        .w_full()
        .mb(24.0)
        .gap(10.0)
        .child(section_head(title, None))
        .child(rows)
}

pub(crate) fn browse_page(s: &AppState, data: &PlayerViewData, scale: f32) -> El {
    let title = match &s.media.music_nav {
        MusicNav::Explore => Some("Explore".to_string()),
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

    let mut body = col().w_full();
    if let Some(t) = title {
        body = body.child(text(t).font(type_title()).color(FG).mb(16.0));
    }
    if !data.tracks.is_empty() {
        let count = data.tracks.len();
        let rows = if count > 20 {
            col()
                .key("music-browse-track-rows")
                .w_full()
                .mb(24.0)
                .gap(2.0)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    54.0,
                    |_s: &AppState, i| Cow::Owned(format!("music-browse-track-{i}")),
                    move |s: &AppState, i| {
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
            col()
                .w_full()
                .mb(24.0)
                .gap(2.0)
                .children(data.tracks.iter().enumerate().map(|(i, t)| {
                    track_row_full(
                        s,
                        TrackRowArgs {
                            idx: i,
                            total: count,
                            track: t,
                            context: None,
                            query_order: None,
                            playlist: None,
                            show_album: true,
                            numbered: false,
                            liked_page: false,
                            can_move: false,
                            whole: true,
                            scale,
                            key_prefix: "music-browse-track",
                        },
                    )
                }))
        };
        body = body.child(rows);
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
            body = body.child(shelf_section(s, 200 + idx, section, scale));
        }
    }

    if !any_section && data.tracks.is_empty() {
        body = body.child(text(empty).font(type_body()).color(fg_muted()).py(24.0));
    }
    body
}

fn mood_section(idx: usize, section: &PlayerSection) -> El {
    let mut c = col().w_full().mb(28.0).gap(12.0);
    if !section.title.is_empty() {
        c = c.child(section_head(&section.title, None));
    }
    c.child(
        row()
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .children(section.items.iter().enumerate().map(|(j, card)| {
                let uri = card.uri.clone();
                let title = card.title.clone();
                Btn::secondary(format!("music-mood-{idx}-{j}"), card.title.clone()).on_press(
                    move |s: &mut AppState| {
                        s.music_open_nav(MusicNav::Browse {
                            uri: Some(uri.clone()),
                            title: Some(title.clone()),
                        });
                    },
                )
            })),
    )
}

pub(crate) fn discography_page(s: &AppState, data: &PlayerViewData, scale: f32) -> El {
    let artist_name = match &s.media.music_nav {
        MusicNav::Discography { title, .. } => title.clone(),
        _ => String::new(),
    };
    let mut body = col().w_full().child(
        col()
            .w_full()
            .mb(20.0)
            .gap(4.0)
            .child(text("Discography").font(type_title()).color(FG))
            .children(
                (!artist_name.is_empty())
                    .then(|| text(artist_name).font(type_body()).color(fg_muted())),
            ),
    );
    if !data.items.is_empty() {
        body = body.child(shelf_grid(s, 300, "", &data.items, None, scale));
        let total = data.total.unwrap_or(0) as usize;
        if data.items.len() < total {
            let loading = s.media.music_page_more_loading;
            body = body.child(
                row().w_full().mt(12.0).child(
                    Btn::secondary(
                        "music-discog-more",
                        if loading { "Loading…" } else { "Show more" },
                    )
                    .busy(loading)
                    .on_press(|s: &mut AppState| s.load_music_page_more()),
                ),
            );
        }
    } else {
        body = body.child(
            text("No releases yet")
                .font(type_body())
                .color(fg_muted())
                .py(24.0),
        );
    }
    if let Some(ref err) = s.media.music_page_failed {
        body = body.child(text(err.clone()).font(type_small()).color(bad()).mt(8.0));
    }
    body
}

pub(crate) fn list_page(s: &AppState, data: &PlayerViewData, scale: f32) -> El {
    let (page_uri, page_kind, page_title) = match &s.media.music_nav {
        MusicNav::Collection {
            uri, kind, title, ..
        } => (uri.clone(), kind.clone(), title.clone()),
        _ => (String::new(), String::new(), String::new()),
    };
    let is_artist = page_kind == "artist";
    let is_album = page_kind == "album";
    let is_show = page_kind == "show";
    let is_collection = page_kind == "collection";
    let context = data
        .context_uri
        .as_deref()
        .filter(|u| !u.is_empty())
        .unwrap_or(&page_uri);
    let editable_uri = data
        .header
        .as_ref()
        .filter(|h| h.editable.unwrap_or(false))
        .map(|h| h.uri.as_str());
    let indices: Rc<Vec<usize>> = Rc::new(
        data.tracks
            .iter()
            .enumerate()
            .filter_map(|(raw_idx, t)| {
                let k = if t.uid.is_empty() { &t.uri } else { &t.uid };
                (!s.media.music_page_removed.contains(k)).then_some(raw_idx)
            })
            .collect(),
    );
    let total = data.total.unwrap_or(0) as usize;
    let can_move = editable_uri.is_some()
        && s.media.music_service.has_playlists()
        && s.media.music_page_removed.is_empty();

    let mut body = col().w_full();
    if let Some(ref hdr) = data.header {
        body = body.child(page_header(
            s,
            &page_kind,
            &page_title,
            hdr,
            !indices.is_empty() || is_artist,
            context,
            scale,
        ));
    }

    if !indices.is_empty() {
        let mut section = col().w_full().mb(24.0);
        if is_artist {
            section = section.child(section_heading("Top songs", data.more.as_ref(), 400));
        }
        let shown = indices.len();
        let whole = shown >= total;
        let ctx_owned = (!context.is_empty()).then(|| context.to_string());
        let editable_owned = editable_uri.map(String::from);
        let indices_for_build = Rc::clone(&indices);
        section = section.child(
            col()
                .key("music-page-track-rows")
                .w_full()
                .gap(2.0)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    shown,
                    54.0,
                    |_s: &AppState, i| Cow::Owned(format!("music-page-track-{i}")),
                    move |s: &AppState, i| {
                        let Some(&raw_idx) = indices_for_build.get(i) else {
                            return col();
                        };
                        let Some(track) = s
                            .media
                            .music_page_data
                            .as_ref()
                            .and_then(|d| d.tracks.get(raw_idx))
                        else {
                            return col();
                        };
                        track_row_full(
                            s,
                            TrackRowArgs {
                                idx: i,
                                total: shown,
                                track,
                                context: ctx_owned.as_deref(),
                                query_order: None,
                                playlist: editable_owned.as_deref(),
                                show_album: !is_album && !is_show,
                                numbered: is_album,
                                liked_page: is_collection,
                                can_move,
                                whole,
                                scale,
                                key_prefix: "music-page-track",
                            },
                        )
                    },
                ),
        );

        if !is_artist {
            let page_size = if is_show { 50 } else { 100 };
            if shown < total && data.tracks.len() >= page_size.min(total) {
                let loading = s.media.music_page_more_loading;
                section = section.child(
                    row().w_full().mt(14.0).child(
                        Btn::secondary(
                            "music-page-show-more",
                            if loading { "Loading…" } else { "Show more" },
                        )
                        .busy(loading)
                        .on_press(|s: &mut AppState| s.load_music_page_more()),
                    ),
                );
            }
            if let Some(ref hdr) = data.header {
                let facts = build_page_facts(hdr, total.max(shown));
                if !facts.is_empty() {
                    section = section.child(facts_list(&facts));
                }
            }
        }
        body = body.child(section);
    }

    if is_artist {
        body = body.child(artist_sections(s, &page_uri, &page_title, data, scale));
    } else {
        body = body.child(page_shelves(s, data, scale));
    }

    body
}

fn page_header(
    s: &AppState,
    page_kind: &str,
    page_title: &str,
    hdr: &PlayerHeader,
    can_play: bool,
    context: &str,
    scale: f32,
) -> El {
    let svc = s.media.music_service;
    let is_artist = page_kind == "artist";
    let is_collection = page_kind == "collection";
    let art_r = if is_artist { RADIUS_PILL } else { RADIUS_CARD };
    let title = if hdr.title.is_empty() {
        page_title
    } else {
        hdr.title.as_str()
    };

    let mut head_col = col().w_full().mb(24.0).gap(16.0);
    if is_artist
        && let Some(ref banner) = hdr.banner
        && !banner.is_empty()
    {
        head_col = head_col.child(
            el().w_full()
                .h(200.0)
                .radius(RADIUS_PANEL)
                .clip_rounded(RADIUS_PANEL)
                .fill(art_surface_fill())
                .child(render_art(s, banner, None, RADIUS_PANEL, false, scale)),
        );
    }

    let mut meta = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(text(title).font(type_page()).color(FG).wrap());
    if !hdr.subtitle.is_empty() {
        meta = meta.child(
            text(hdr.subtitle.clone())
                .font(type_body())
                .color(fg_muted())
                .wrap(),
        );
    }
    if !hdr.badges.is_empty() {
        meta = meta.child(
            row()
                .gap(6.0)
                .flex_wrap()
                .children(hdr.badges.iter().map(|b| {
                    el().px(8.0)
                        .py(2.0)
                        .radius(RADIUS_SMALL)
                        .border(1.0, card_border())
                        .child(text(b.clone()).font(type_small()).color(fg_muted()))
                })),
        );
    }
    if let Some(ref desc) = hdr.description
        && !desc.is_empty()
    {
        meta = meta.child(
            text(desc.clone())
                .font(type_small())
                .color(fg_muted())
                .wrap(),
        );
    }

    let ctx_owned = context.to_string();
    let mut actions = row().mt(8.0).gap(8.0).center_y().flex_wrap().child(
        Btn::primary("music-page-play", "Play")
            .icon(icon_play(14.0, PRIMARY_FG))
            .disabled(!can_play)
            .on_press(move |s: &mut AppState| s.music_play_context(&ctx_owned)),
    );

    if svc.has_station()
        && let Some(ref station_uri) = hdr.station
        && !station_uri.is_empty()
    {
        let st_uri = station_uri.clone();
        actions = actions.child(Btn::secondary("music-page-station", "Station").on_press(
            move |s: &mut AppState| s.music_act_simple("station", json!({ "uri": st_uri })),
        ));
    }

    if let Some(save_act) = save_action_for(page_kind, hdr, svc) {
        let saved = s
            .media
            .music_page_saved
            .unwrap_or_else(|| hdr.saved.unwrap_or(false));
        let label = if is_artist {
            if svc.has_station() {
                if saved { "Favorited" } else { "Favorite" }
            } else if saved {
                "Following"
            } else {
                "Follow"
            }
        } else if svc.has_library() {
            if saved {
                "In library"
            } else {
                "Add to library"
            }
        } else if saved {
            "Saved"
        } else {
            "Save"
        };
        let hdr_uri = hdr.uri.clone();
        actions = actions.child(
            Btn::secondary("music-page-save", label)
                .checked(saved)
                .on_press(move |s: &mut AppState| {
                    let next = !saved;
                    s.media.music_page_saved = Some(next);
                    s.music_act_simple(save_act, json!({ "uri": hdr_uri, "on": next }));
                }),
        );
    }

    let more_open = matches!(s.media.music_menu, Some(MusicMenu::PageMore { .. }));
    actions = actions.child(
        IconBtn::secondary(
            "music-page-more-btn",
            format!("Open options for {title}"),
            icon_more_horiz(16.0, FG),
        )
        .expanded(more_open)
        .on_press(|s: &mut AppState| {
            s.media.music_menu = if matches!(s.media.music_menu, Some(MusicMenu::PageMore { .. })) {
                None
            } else {
                Some(MusicMenu::PageMore {
                    anchor_key: "music-page-more-btn".into(),
                })
            };
        }),
    );

    if let Some(ref dl) = hdr.downloaded {
        let dl_label = if dl.as_bool() == Some(true) {
            Some("Downloaded")
        } else if dl.as_str() == Some("downloading") {
            Some("Downloading")
        } else {
            None
        };
        if let Some(lbl) = dl_label {
            actions = actions.child(
                row()
                    .gap(4.0)
                    .center_y()
                    .child(icon_download(14.0, good()))
                    .child(text(lbl).font(type_small()).color(good())),
            );
        }
    }

    if let Some((ref status, _)) = s.media.music_page_status {
        actions = actions.child(text(status.clone()).font(type_small()).color(good()));
    }

    meta = meta.child(actions);
    if let Some(ref err) = s.media.music_page_failed {
        meta = meta.child(text(err.clone()).font(type_small()).color(bad()));
    }

    let mut header_row = row().w_full().gap(20.0).center_y();
    if !hdr.image.is_empty() || !is_artist {
        header_row = header_row.child(render_art(
            s,
            &hdr.image,
            Some(168.0),
            art_r,
            is_collection,
            scale,
        ));
    }
    head_col.child(header_row.child(meta))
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

fn section_heading(title: &str, more: Option<&PlayerLink>, idx: usize) -> El {
    let action = more.map(|m| {
        let uri = m.uri.clone();
        let kind = m.kind.clone();
        let t = title.to_string();
        Btn::quiet(format!("music-head-more-{idx}"), "Show all")
            .compact()
            .on_press(move |s: &mut AppState| {
                s.music_open_card(uri.clone(), kind.clone(), t.clone());
            })
    });
    el().w_full().mb(12.0).child(section_head(title, action))
}

fn page_shelves(s: &AppState, data: &PlayerViewData, scale: f32) -> El {
    let by = data
        .header
        .as_ref()
        .and_then(|h| h.artists.first())
        .map(|a| a.name.as_str())
        .filter(|n| !n.is_empty());
    let mut c = col().w_full();
    if !data.albums.is_empty() {
        let t = by
            .map(|n| format!("More by {n}"))
            .unwrap_or_else(|| "Albums".into());
        c = c.child(shelf_section(
            s,
            500,
            &PlayerSection {
                title: t,
                more: None,
                items: data.albums.clone(),
            },
            scale,
        ));
    }
    if !data.singles.is_empty() {
        c = c.child(shelf_section(
            s,
            501,
            &PlayerSection {
                title: "Singles and EPs".into(),
                more: None,
                items: data.singles.clone(),
            },
            scale,
        ));
    }
    if !data.related.is_empty() {
        c = c.child(shelf_section(
            s,
            502,
            &PlayerSection {
                title: "Fans also like".into(),
                more: None,
                items: data.related.clone(),
            },
            scale,
        ));
    }
    for (idx, sec) in data.sections.iter().enumerate() {
        if !sec.items.is_empty() {
            c = c.child(shelf_section(s, 510 + idx, sec, scale));
        }
    }
    c
}

fn artist_sections(
    s: &AppState,
    page_uri: &str,
    page_title: &str,
    data: &PlayerViewData,
    scale: f32,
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

    let mut c = col().w_full();
    if !data.albums.is_empty() {
        c = c.child(shelf_section(
            s,
            600,
            &PlayerSection {
                title: "Albums".into(),
                more: all_link.clone(),
                items: data.albums.clone(),
            },
            scale,
        ));
    }
    if !data.singles.is_empty() {
        c = c.child(shelf_section(
            s,
            601,
            &PlayerSection {
                title: "Singles and EPs".into(),
                more: if data.albums.is_empty() {
                    all_link
                } else {
                    None
                },
                items: data.singles.clone(),
            },
            scale,
        ));
    }
    if !data.compilations.is_empty() {
        c = c.child(shelf_section(
            s,
            602,
            &PlayerSection {
                title: "Compilations".into(),
                more: None,
                items: data.compilations.clone(),
            },
            scale,
        ));
    }
    if !data.concerts.is_empty() {
        c = c.child(tour_section(&data.concerts));
    }
    if !data.featuring.is_empty() {
        c = c.child(shelf_section(
            s,
            603,
            &PlayerSection {
                title: format!("Featuring {name}"),
                more: None,
                items: data.featuring.clone(),
            },
            scale,
        ));
    }
    if !data.related.is_empty() {
        c = c.child(shelf_section(
            s,
            604,
            &PlayerSection {
                title: "Fans also like".into(),
                more: None,
                items: data.related.clone(),
            },
            scale,
        ));
    }
    if !data.appears_on.is_empty() {
        c = c.child(shelf_section(
            s,
            605,
            &PlayerSection {
                title: "Appears on".into(),
                more: None,
                items: data.appears_on.clone(),
            },
            scale,
        ));
    }
    if !data.discovered_on.is_empty() {
        c = c.child(shelf_section(
            s,
            606,
            &PlayerSection {
                title: "Discovered on".into(),
                more: None,
                items: data.discovered_on.clone(),
            },
            scale,
        ));
    }
    if !data.playlists.is_empty() {
        c = c.child(shelf_section(
            s,
            607,
            &PlayerSection {
                title: format!("{name}’s playlists"),
                more: None,
                items: data.playlists.clone(),
            },
            scale,
        ));
    }
    for (idx, sec) in data.sections.iter().enumerate() {
        if !sec.items.is_empty() {
            c = c.child(shelf_section(s, 620 + idx, sec, scale));
        }
    }
    if let Some(ref about) = data.about {
        if !about.bio.is_empty() || about.listeners > 0 || about.followers > 0 {
            c = c.child(artist_about_section(s, about, scale));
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
        .mb(28.0)
        .gap(10.0)
        .child(section_head("On tour", None))
        .child(
            col()
                .w_full()
                .gap(6.0)
                .children(concerts.iter().take(8).enumerate().map(|(i, c)| {
                    let day = c.date.get(..10).unwrap_or(c.date.as_str());
                    let title = if c.place.is_empty() {
                        c.title.as_str()
                    } else {
                        c.place.as_str()
                    };
                    row()
                        .key(format!("music-tour-{i}"))
                        .w_full()
                        .px(12.0)
                        .py(10.0)
                        .gap(14.0)
                        .radius(RADIUS_SMALL)
                        .fill(surface_card())
                        .border(1.0, card_border())
                        .center_y()
                        .child(el().w(84.0).child(text(day).font(type_small()).color(FG)))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(title).font(type_body()).color(FG).truncate())
                                .children((!c.venue.is_empty()).then(|| {
                                    text(c.venue.clone())
                                        .font(type_small())
                                        .color(fg_muted())
                                        .truncate()
                                })),
                        )
                })),
        )
}

fn artist_about_section(s: &AppState, about: &ArtistAbout, scale: f32) -> El {
    let expanded = s.media.music_about_expanded;
    let mut stats = row().gap(16.0).flex_wrap();
    if about.rank > 0 {
        stats = stats.child(
            text(format!("#{} in the world", format_commas(about.rank)))
                .font(type_body())
                .color(FG),
        );
    }
    if about.listeners > 0 {
        let lbl = if about.listeners == 1 {
            "1 monthly listener".to_string()
        } else {
            format!("{} monthly listeners", format_commas(about.listeners))
        };
        stats = stats.child(text(lbl).font(type_body()).color(FG));
    }
    if about.followers > 0 {
        let lbl = if about.followers == 1 {
            "1 follower".to_string()
        } else {
            format!("{} followers", format_commas(about.followers))
        };
        stats = stats.child(text(lbl).font(type_body()).color(fg_muted()));
    }

    let mut text_col = col().grow(1.0).min_w(0.0).gap(10.0).child(stats);
    if !about.bio.is_empty() {
        let long = about.bio.chars().count() > 320;
        let shown_bio = if long && !expanded {
            let mut clipped: String = about.bio.chars().take(320).collect();
            clipped.push('…');
            clipped
        } else {
            about.bio.clone()
        };
        text_col = text_col.child(text(shown_bio).font(type_body()).color(fg_muted()).wrap());
        if long {
            text_col = text_col.child(
                Btn::quiet(
                    "music-about-toggle",
                    if expanded { "Show less" } else { "Show more" },
                )
                .compact()
                .expanded(expanded)
                .on_press(|s: &mut AppState| {
                    s.media.music_about_expanded = !s.media.music_about_expanded;
                }),
            );
        }
    }

    if !about.cities.is_empty() {
        text_col = text_col.child(col().w_full().gap(4.0).children(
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
                row()
                    .w_full()
                    .justify_between()
                    .child(text(place).font(type_small()).color(FG))
                    .child(text(listeners_lbl).font(type_small()).color(fg_muted()))
            }),
        ));
    }

    if !about.links.is_empty() {
        text_col = text_col.child(row().gap(8.0).flex_wrap().children(
            about.links.iter().enumerate().map(|(i, link)| {
                let url = link.url.clone();
                Btn::secondary(format!("music-about-link-{i}"), link.name.clone())
                    .compact()
                    .icon(icon_external(13.0, fg_muted()))
                    .on_press(move |s: &mut AppState| s.music_open_external_url(&url))
            }),
        ));
    }

    let mut body = row().w_full().gap(20.0);
    if !about.image.is_empty() {
        body = body.child(render_art(
            s,
            &about.image,
            Some(180.0),
            RADIUS_CARD,
            false,
            scale,
        ));
    }
    col()
        .w_full()
        .mb(28.0)
        .gap(12.0)
        .child(section_head("About", None))
        .child(body.child(text_col))
}

fn artist_biography_section(hdr: &PlayerHeader) -> El {
    let mut c = col()
        .w_full()
        .mb(28.0)
        .gap(10.0)
        .child(section_head(format!("About {}", hdr.title), None));
    if let Some(ref about) = hdr.about
        && !about.is_empty()
    {
        c = c.child(
            text(about.clone())
                .font(type_body())
                .color(fg_muted())
                .wrap(),
        );
    }
    if !hdr.facts.is_empty() {
        c = c.child(facts_list(&hdr.facts));
    }
    c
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

fn facts_list(facts: &[String]) -> El {
    col().w_full().mt(16.0).gap(4.0).children(
        facts
            .iter()
            .map(|f| text(f.clone()).font(type_small()).color(fg_faint()).wrap()),
    )
}

pub(crate) struct TrackRowArgs<'a> {
    pub idx: usize,
    pub total: usize,
    pub track: &'a PlayerTrack,
    pub context: Option<&'a str>,
    pub query_order: Option<&'a str>,
    pub playlist: Option<&'a str>,
    pub show_album: bool,
    pub numbered: bool,
    pub liked_page: bool,
    pub can_move: bool,
    pub whole: bool,
    pub scale: f32,
    pub key_prefix: &'a str,
}

pub(crate) fn track_row_full(s: &AppState, a: TrackRowArgs<'_>) -> El {
    let active = !s.media.music_track_uri.is_empty() && s.media.music_track_uri == a.track.uri;
    let uri = a.track.uri.clone();
    let ctx = a.context.map(String::from);
    let q_ord = a.query_order.map(String::from);
    let idx = a.idx;
    let more_key = format!("{}-more-{}", a.key_prefix, a.idx);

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
        Some((_, _, false, _)) => good(),
        None => fg_muted(),
    };

    let lead = if a.numbered {
        el().size(32.0, 32.0)
            .center()
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .center()
                    .group_opacity(1.0, 0.0)
                    .child(
                        text(format!("{}", a.idx + 1))
                            .font(type_small())
                            .color(if active { good() } else { fg_muted() }),
                    ),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .center()
                    .group_opacity(0.0, 1.0)
                    .child(icon_play(13.0, if active { good() } else { FG })),
            )
    } else {
        el().size(40.0, 40.0)
            .radius(RADIUS_SMALL)
            .clip_rounded(RADIUS_SMALL)
            .child(render_art(
                s,
                &a.track.image,
                Some(40.0),
                RADIUS_SMALL,
                false,
                a.scale,
            ))
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(RADIUS_SMALL)
                    .fill(scrim_fill())
                    .center()
                    .group_opacity(0.0, 1.0)
                    .child(icon_play(14.0, FG)),
            )
    };

    let mut title_row = row().w_full().gap(6.0).center_y().child(
        text(a.track.title.clone())
            .font(type_body())
            .color(if active { good() } else { FG })
            .truncate(),
    );
    if a.track.explicit {
        title_row = title_row.child(
            el().px(4.0)
                .py(1.0)
                .radius(3.0)
                .fill(pressed_fill())
                .child(text("E").font(type_small()).color(fg_muted())),
        );
    }

    let mut sub_row = row().w_full().gap(4.0).center_y();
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
            let ep_txt = ep_parts.join(" · ");
            sub_row = sub_row.child(text(ep_txt).font(type_small()).color(
                if a.track.played == Some(true) {
                    good()
                } else {
                    fg_muted()
                },
            ));
        }
    }

    if !a.track.artists.is_empty() {
        let first_artist = a.track.artists[0].clone();
        let artist_line = a.track.artist_line();
        if !first_artist.uri.is_empty() {
            sub_row = sub_row.child(
                el().key(format!("{}-artist-{}", a.key_prefix, a.idx))
                    .role("button")
                    .label(artist_line.clone())
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .hit()
                    .cursor(Cursor::Pointer)
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .min_w(24.0)
                    .min_h(24.0)
                    .px(4.0)
                    .radius(RADIUS_SMALL)
                    .hover(hover_fill())
                    .hover_alone()
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .motion(SPRING_QUICK)
                    .center_y()
                    .on_press(move |s: &mut AppState| {
                        s.music_open_nav(MusicNav::Collection {
                            uri: first_artist.uri.clone(),
                            kind: "artist".into(),
                            title: first_artist.name.clone(),
                            edit: false,
                        });
                    })
                    .child(
                        text(artist_line)
                            .font(type_small())
                            .color(fg_muted())
                            .truncate(),
                    ),
            );
        } else {
            sub_row = sub_row.child(
                text(artist_line)
                    .font(type_small())
                    .color(fg_muted())
                    .truncate(),
            );
        }
    }

    let menu_track = a.track.clone();
    let menu_pl = a.playlist.map(String::from);
    let menu_anchor = more_key.clone();
    let menu_total = a.total;
    let menu_show_album = a.show_album;
    let menu_liked_page = a.liked_page;
    let menu_can_move = a.can_move;
    let menu_whole = a.whole;

    let menu_track_r = a.track.clone();
    let menu_pl_r = a.playlist.map(String::from);
    let menu_anchor_r = more_key.clone();

    let mut r = row()
        .key(format!("{}-{}", a.key_prefix, a.idx))
        .hover_group()
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .role("button")
        .label(a.track.title.clone())
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .w_full()
        .min_h(52.0)
        .px(8.0)
        .py(4.0)
        .gap(12.0)
        .radius(RADIUS_SMALL)
        .center_y()
        .hover(hover_fill())
        .press(pressed_fill())
        .motion(SPRING_QUICK)
        .on_press(move |s: &mut AppState| {
            s.music_play_uri_ordered(&uri, ctx.as_deref(), Some(idx), q_ord.as_deref());
        })
        .on_secondary_press(move |s: &mut AppState, p, _| {
            s.load_music_user_playlists();
            s.media.music_menu = Some(MusicMenu::TrackMore {
                track: menu_track_r.clone(),
                index: idx,
                total: menu_total,
                playlist: menu_pl_r.clone(),
                show_album: menu_show_album,
                liked_page: menu_liked_page,
                can_move: menu_can_move,
                whole: menu_whole,
                anchor_key: menu_anchor_r.clone(),
                point: Some((p.x, p.y)),
                open_submenu: None,
            });
        })
        .child(lead)
        .child(col().grow(1.0).min_w(0.0).child(title_row).child(sub_row));

    if a.show_album {
        if let Some(ref alb) = a.track.album {
            let alb_uri = alb.uri.clone();
            let alb_name = alb.name.clone();
            if !alb_uri.is_empty() {
                r = r.child(
                    el().key(format!("{}-album-{}", a.key_prefix, a.idx))
                        .w(200.0)
                        .min_h(24.0)
                        .px(4.0)
                        .radius(RADIUS_SMALL)
                        .role("button")
                        .label(alb_name.clone())
                        .focusable(true)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                        .hit()
                        .cursor(Cursor::Pointer)
                        .press_on_down()
                        .press_scale(PRESS_SCALE)
                        .hover(hover_fill())
                        .hover_alone()
                        .press(pressed_fill())
                        .hover_motion(SPRING_QUICK, SPRING_BASE)
                        .motion(SPRING_QUICK)
                        .center_y()
                        .on_press(move |s: &mut AppState| {
                            s.music_open_nav(MusicNav::Collection {
                                uri: alb_uri.clone(),
                                kind: "album".into(),
                                title: alb_name.clone(),
                                edit: false,
                            });
                        })
                        .child(
                            text(alb.name.clone())
                                .font(type_small())
                                .color(fg_muted())
                                .truncate(),
                        ),
                );
            } else {
                r = r.child(
                    el().w(200.0).px(4.0).center_y().child(
                        text(alb.name.clone())
                            .font(type_small())
                            .color(fg_muted())
                            .truncate(),
                    ),
                );
            }
        } else {
            r = r.child(el().w(200.0));
        }
    }

    let liked_now = s
        .media
        .music_track_likes
        .get(&a.track.uri)
        .copied()
        .or(a.track.liked)
        .unwrap_or(a.liked_page);
    if liked_now {
        r = r.child(icon_heart(13.0, FG, true));
    }

    let more_open = matches!(
        s.media.music_menu,
        Some(MusicMenu::TrackMore { ref anchor_key, .. }) if anchor_key == &more_key
    );
    r = r
        .child(
            IconBtn::quiet(
                more_key,
                format!("Open options for {}", a.track.title),
                icon_more_horiz(15.0, fg_muted()),
            )
            .compact()
            .expanded(more_open)
            .on_press(move |s: &mut AppState| {
                s.load_music_user_playlists();
                s.media.music_menu = Some(MusicMenu::TrackMore {
                    track: menu_track.clone(),
                    index: idx,
                    total: menu_total,
                    playlist: menu_pl.clone(),
                    show_album: menu_show_album,
                    liked_page: menu_liked_page,
                    can_move: menu_can_move,
                    whole: menu_whole,
                    anchor_key: menu_anchor.clone(),
                    point: None,
                    open_submenu: None,
                });
            })
            .hover_alone(),
        )
        .child(text(dur).font(type_small()).color(dur_color).w(64.0));

    if !a.track.playable {
        r = r.dim(DISABLED_ALPHA);
    }
    r
}

pub(crate) fn playlist_sheet_overlay(s: &AppState, sheet: &PlaylistSheetState, scale: f32) -> El {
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
                .px(CARD_PAD_X)
                .py(CARD_PAD_Y)
                .gap(12.0)
                .justify_between()
                .center_y()
                .child(text(heading).font(type_title()).color(FG))
                .child(
                    IconBtn::quiet(
                        "music-sheet-close",
                        "Close dialog",
                        icon_close(14.0, fg_muted()),
                    )
                    .compact()
                    .on_press(|s: &mut AppState| s.media.music_playlist_sheet = None),
                ),
        )
        .child(divider());

    let mut children: Vec<El> = Vec::new();
    if s.media.music_service.has_cover() {
        let preview = if let Some(ref img) = sheet.cover_preview {
            render_art_image(Some(img.clone()), Some(140.0), RADIUS_CARD, false)
        } else {
            render_art(s, &sheet.image_url, Some(140.0), RADIUS_CARD, false, scale)
        };
        children.push(row().w_full().gap(14.0).center_y().child(preview).child(
            Btn::secondary("music-sheet-pick-cover", "Choose picture").on_press_tx(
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
            .placeholder("Playlist name", FG.alpha(0.78))
            .on_edit(edit_access(|s: &mut AppState| {
                match s.media.music_playlist_sheet.as_mut() {
                    Some(sheet) => &mut sheet.name_edit,
                    None => &mut s.ui_discard_edit,
                }
            }))
            .on_submit(|s: &mut AppState, _| s.music_playlist_sheet_save()),
    );

    let desc_field = el()
        .role("textbox")
        .w_full()
        .min_h(76.0)
        .px(12.0)
        .py(10.0)
        .cursor(Cursor::Text)
        .radius(RADIUS_SMALL)
        .fill(glass_still_control_fill())
        .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
        .focus_visible_within_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .child(
            text_input(&sheet.desc_edit, type_body())
                .key("music-sheet-desc-input")
                .label("Description")
                .w_full()
                .color(FG)
                .placeholder("Add an optional description", FG.alpha(0.78))
                .on_edit(edit_access(|s: &mut AppState| {
                    match s.media.music_playlist_sheet.as_mut() {
                        Some(sheet) => &mut sheet.desc_edit,
                        None => &mut s.ui_discard_edit,
                    }
                })),
        );

    children.push(
        col()
            .w_full()
            .gap(6.0)
            .child(text("Name").font(type_small()).color(fg_muted()))
            .child(name_field),
    );
    children.push(
        col()
            .w_full()
            .gap(6.0)
            .child(text("Description").font(type_small()).color(fg_muted()))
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
                .child(text("Privacy").font(type_small()).color(fg_muted()))
                .child(chip_row(priv_chips)),
        );
    }

    if let Some(ref err) = sheet.error {
        children.push(text(err.clone()).font(type_small()).color(bad()).wrap());
    }

    let footer = row()
        .w_full()
        .px(CARD_PAD_X)
        .py(CARD_PAD_Y)
        .justify_end()
        .gap(8.0)
        .child(
            Btn::secondary("music-sheet-cancel", "Cancel")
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
    let max_h = (vp_h - TITLEBAR_HEIGHT - 48.0).clamp(280.0, 640.0);

    modal_host("music-playlist-sheet", |s: &mut AppState| {
        s.media.music_playlist_sheet = None;
    })
    .label(heading)
    .surface(ExoGlass::Sheet)
    .width(440.0)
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
