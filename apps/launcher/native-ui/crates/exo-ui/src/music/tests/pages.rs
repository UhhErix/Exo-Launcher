use super::*;

#[test]
fn a_playlist_moves_the_quiet_highlight_and_keeps_its_links_readable() {
    let mut state = stage_proof::playlist_state();
    state.media.music_track_uri = "spotify:track:0".into();
    state.settings.reduce_motion = true;
    let mut rt = settled(state, (1920.0, 1080.0), 1.0);
    for i in 0..2 {
        if i > 0 {
            rt.update(|s, _| s.media.music_track_uri = "spotify:track:1".into());
            exo_kit::proof::settle(&mut rt);
        }
        let nodes = rt.elements();
        let find = |key: &str| {
            nodes
                .iter()
                .find(|n| n.key.as_deref() == Some(key) && !n.exiting)
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let current = find(&format!("music-page-track-{i}"));
        let other = find(&format!("music-page-track-{}", 1 - i));
        assert_eq!(current.fill, exo_kit::selected_row_fill());
        assert_eq!(other.fill, rune::Color::TRANSPARENT);
        let [x, y, w, h] = current.rect;
        let mut count = 0;
        for label in nodes.iter().filter(|n| {
            n.text.is_some()
                && !n.exiting
                && n.rect[0] >= x
                && n.rect[0] < x + w
                && n.rect[1] >= y
                && n.rect[1] < y + h
        }) {
            assert!(
                label
                    .text_color
                    .is_some_and(|c| c == FG || c == exo_kit::fg_quiet()),
                "{:?} {:?}",
                label.text,
                label.text_color
            );
            count += 1;
        }
        assert!(count >= 3, "track, artist and duration");
        assert!(find(&format!("music-page-track-artist-{i}")).focusable);
    }
}

#[test]
fn music_library_and_track_lists_are_virtualized() {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_nav = MusicNav::Songs;
    s.media.music_songs_loaded = true;
    s.media.music_songs_total = 200;
    s.media.music_library_loaded = true;
    s.media.music_library = (0..500)
        .map(|i| PlayerCard {
            uri: format!("spotify:playlist:{i}"),
            title: format!("Playlist {i}"),
            kind: "playlist".into(),
            ..Default::default()
        })
        .collect();
    s.media.music_songs_tracks = (0..200)
        .map(|i| exo_rpc::PlayerTrack {
            uri: format!("spotify:track:{i}"),
            uid: format!("uid-{i}"),
            title: format!("Track {i}"),
            duration_ms: 180_000.0,
            playable: true,
            ..Default::default()
        })
        .collect();

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let mounted = |rt: &Runtime<AppState>, prefix: &str| {
        rt.elements()
            .iter()
            .filter(|e| {
                e.key.as_deref().is_some_and(|k| {
                    k.strip_prefix(prefix)
                        .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
                })
            })
            .count()
    };
    let mounted_songs = mounted(&rt, "music-song-row-");
    assert!(
        mounted_songs > 0 && mounted_songs < 80,
        "songs list should virtualize 200 items, mounted {mounted_songs}"
    );

    rt.update(|st, _| st.music_open_nav(MusicNav::Library));
    rt.frame(2.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0);
    let lib: Vec<[f32; 4]> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key.as_deref().is_some_and(|k| {
                k.strip_prefix("music-lib-")
                    .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
            })
        })
        .map(|e| e.rect)
        .collect();
    let left = lib.iter().map(|r| r[0]).fold(f32::MAX, f32::min);
    let lines = lib.iter().filter(|r| (r[0] - left).abs() < 1.0).count();
    assert!(
        lines > 0 && lines < 80 && lib.len() <= 100,
        "library should virtualize 500 items, mounted {} in {lines} lines",
        lib.len()
    );
}

#[test]
fn item_page_actions_stay_above_the_player_on_short_windows_and_large_text() {
    for (size, text_size, panel) in [
        ((1280.0, 800.0), None, None),
        ((1280.0, 800.0), Some("large"), None),
        ((1280.0, 800.0), None, Some(MusicPanel::Queue)),
        ((1024.0, 640.0), None, None),
        ((1920.0, 1080.0), None, None),
    ] {
        let mut s = sample_playing_state();
        s.room = Room::Music;
        s.settings.text_size = text_size.map(str::to_string);
        s.media.music_service = MusicService::Spotify;
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_panel = panel;
        let uri = "spotify:album:1".to_string();
        s.media.music_nav = MusicNav::Collection {
            uri: uri.clone(),
            kind: "album".into(),
            title: "Underworld Sessions".into(),
            edit: false,
        };
        s.media.music_page_data = Some(exo_rpc::PlayerViewData {
            header: Some(exo_rpc::PlayerHeader {
                uri,
                title: "Underworld Sessions".into(),
                artists: vec![exo_rpc::PlayerArtist {
                    uri: "spotify:artist:1".into(),
                    name: "Ember Foundry".into(),
                }],
                saved: Some(true),
                ..Default::default()
            }),
            tracks: (0..18)
                .map(|i| exo_rpc::PlayerTrack {
                    uri: format!("spotify:track:{i}"),
                    title: format!("Track {i}"),
                    playable: true,
                    duration_ms: 200_000.0,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });

        let mut rt = Runtime::new(s, shell::view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let rect = |key: &str| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("missing {key} at {size:?} {text_size:?}"))
                .0
        };
        let bar = rect("music-transport-bar");
        let hero = rect("music-item-hero");
        for key in [
            "music-page-play",
            "music-page-shuffle-btn",
            "music-page-save",
            "music-page-more-btn",
        ] {
            let pill = rect(key);
            assert!(
                pill[1] + pill[3] <= bar[1] + 0.5 && pill[0] + pill[2] <= hero[0] + hero[2] + 0.5,
                "{key} {pill:?} is covered at {size:?} {text_size:?}: bar={bar:?} hero={hero:?}"
            );
        }
        let words = rect("music-item-words");
        let list = rect("music-main-scroll");
        if list[0] > words[0] {
            assert!(
                words[0] + words[2] <= list[0] + 0.5,
                "words run into the track list at {size:?}: {words:?} list={list:?}"
            );
        }
        let panel_w = if panel.is_some() {
            rect("music-side-panel")[2]
        } else {
            0.0
        };
        let word = rune::text::advance("Underworld", exo_kit::type_item_title(size.0 - panel_w));
        assert!(
            word <= words[2] + 0.5,
            "title clips at {size:?}: {word} in {words:?}"
        );
    }
    exo_kit::set_text_scale(1.0);
}

#[test]
fn v6_music_headers_back_affordance_and_empty_states_align() {
    for (w, h) in [(1920.0_f32, 1080.0_f32), (2560.0, 1440.0)] {
        let gutter = room_gutter(w);
        let wide_left = gutter;

        let home_rt = settled(stage_proof::base(), (w, h), 1.0);
        let home_title = rect_of(&home_rt, "music-page-title");
        assert!(
            (home_title[1] - PAGE_TITLE_TOP).abs() <= 0.5
                && (home_title[0] - wide_left).abs() <= 0.5,
            "home header aligned at {w}x{h}: {home_title:?}"
        );

        let mut signed_out = stage_proof::base();
        signed_out.media.music_room_state = MusicRoomState::SignedOut;
        signed_out.media.playback = None;
        let so_rt = settled(signed_out, (w, h), 1.0);
        let so_head = rect_of(&so_rt, "music-state-head");
        let so_title = rect_of(&so_rt, "music-page-title");
        assert!(
            (so_title[1] - PAGE_TITLE_TOP).abs() <= 0.5 && (so_title[0] - wide_left).abs() <= 0.5,
            "signed-out header matches home top y at {w}x{h}: {so_title:?}"
        );
        assert!(so_rt.presented("music-signin-empty").is_some());
        assert!(so_rt.presented("music-sign-in-btn").is_some());
        let chg = rect_of(&so_rt, "music-change-service");
        assert!(
            chg[1] >= so_head[1] - 0.5 && chg[1] + chg[3] <= so_head[1] + so_head[3] + 0.5,
            "change service sits in signed-out header row at {w}x{h}: head={so_head:?} chg={chg:?}"
        );

        let mut err_state = stage_proof::base();
        err_state.media.music_room_state =
            MusicRoomState::Error("Service temporarily unavailable.".into());
        err_state.media.playback = None;
        let err_rt = settled(err_state, (w, h), 1.0);
        assert!(err_rt.presented("music-error-empty").is_some());
        assert!(err_rt.presented("music-retry-btn").is_some());
        let err_title = rect_of(&err_rt, "music-page-title");
        assert!((err_title[1] - PAGE_TITLE_TOP).abs() <= 0.5);

        let album_rt = settled(stage_proof::album_state(0), (w, h), 1.0);
        let back = rect_of(&album_rt, "music-back-btn");
        assert!(
            (back[0] - wide_left).abs() <= 1.0 && (back[1] - TOP_BAR_ROOM_INSET).abs() <= 1.0,
            "album back button matches centered WIDE_MAX_W column and TOP_BAR_ROOM_INSET at {w}x{h}: {back:?}"
        );
        let back_el = album_rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("music-back-btn"))
            .expect("music-back-btn");
        assert!(
            back_el.rect[2] > 48.0,
            "album back button renders icon + destination word: {:?}",
            back_el.rect
        );
    }
}

#[test]
fn v7_music_columns_cap_widths_and_stack_cleanly_at_narrow_panel() {
    for (w, h) in [
        (1280.0_f32, 720.0_f32),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3440.0, 1440.0),
    ] {
        let album_rt = settled(stage_proof::album_state(0), (w, h), 1.0);
        let view_w = album_rt.viewport().0;
        let gutter = room_gutter(view_w);
        let wide_w = (view_w - gutter * 2.0).max(320.0);
        let wide_left = gutter;
        assert!(album_rt.presented("music-search-open").is_none());
        let back = rect_of(&album_rt, "music-back-btn");
        let track0 = rect_of(&album_rt, "music-page-track-0");
        assert!(
            (back[0] - wide_left).abs() <= 1.0 && (back[1] - TOP_BAR_ROOM_INSET).abs() <= 1.0,
            "album back aligned at {w}x{h}: {back:?}"
        );
        assert!(
            track0[0] + track0[2] <= wide_left + wide_w + 1.5,
            "album track stays inside page gutters at {w}x{h}: {track0:?}"
        );

        let artist_rt = settled(stage_proof::artist_state(), (w, h), 1.0);
        assert!(artist_rt.presented("music-search-open").is_none());
        let banner = rect_of(&artist_rt, "music-artist-banner");
        let top_track = rect_of(&artist_rt, "music-page-track-0");
        let play = rect_of(&artist_rt, "music-page-play");
        let dock = rect_of(&artist_rt, "music-transport");
        assert!(
            play[1] + play[3] <= dock[1],
            "artist Play is above the player at {w}x{h}: {play:?}, dock={dock:?}"
        );
        assert!(
            (banner[2] - wide_w).abs() <= 2.0 && banner[3] >= 240.0 && banner[3] <= 280.5,
            "artist banner spans gutter to gutter at {w}x{h}: {banner:?}"
        );
        assert!(
            top_track[0] + top_track[2] <= wide_left + wide_w + 25.0,
            "artist top track fits inside page gutters at {w}x{h}: {top_track:?}"
        );
    }

    let mut stacked_album = stage_proof::album_state(0);
    stacked_album.media.music_panel = Some(MusicPanel::Queue);
    let rt = settled(stacked_album, (1280.0, 720.0), 1.0);
    let hero = rect_of(&rt, "music-item-hero");
    let track0 = rect_of(&rt, "music-page-track-0");
    assert!(
        track0[1] >= hero[1] + hero[3] - 1.0,
        "album stacks hero above tracks when Queue narrows main pane below SPLIT_STACK_BELOW: hero={hero:?} track0={track0:?}"
    );
}

#[test]
fn v7_space_album_playlist_and_artist_use_wide_stage_two_cols_and_full_width_shelves() {
    // Windows whose zoomed page is still wide: 2752 and 3072 view points.
    for (w, h) in [(3440.0_f32, 1440.0_f32), (3840.0, 2160.0)] {
        let album_rt = settled(stage_proof::album_state(0), (w, h), 1.0);
        let view_w = album_rt.viewport().0;
        let gutter = room_gutter(view_w);
        let full_w = view_w - gutter * 2.0;
        let cover = rect_of(&album_rt, "music-item-cover");
        let cols = rect_of(&album_rt, "music-item-track-cols");
        let t0 = rect_of(&album_rt, "music-page-track-0");
        let t9 = rect_of(&album_rt, "music-page-track-9");
        let shelves = rect_of(&album_rt, "music-item-shelves");
        assert!(
            (cover[2] - exo_kit::MUSIC_ITEM_ART_WIDE_MAX).abs() <= 1.0,
            "album cover grows to 480 at {w}x{h}: {cover:?}"
        );
        assert!(
            (t0[1] - t9[1]).abs() <= 1.0 && t9[0] > t0[0] + t0[2],
            "18-track album uses two track columns at {w}x{h}: t0={t0:?} t9={t9:?} cols={cols:?}"
        );
        assert!(
            (shelves[2] - full_w).abs() <= 2.0,
            "More by shelf spans gutter to gutter at {w}x{h}: {shelves:?} expected {full_w}"
        );

        let playlist_rt = settled(stage_proof::playlist_state(), (w, h), 1.0);
        let p_hero = rect_of(&playlist_rt, "music-item-hero");
        let p_t0 = rect_of(&playlist_rt, "music-page-track-0");
        let p_cols = rect_of(&playlist_rt, "music-item-track-cols");
        assert!(
            p_t0[0] > p_hero[0] + p_hero[2] && p_t0[2] <= 1800.0 && p_cols[2] <= full_w + 1.0,
            "playlist track tables stay beside the hero, split into readable columns at {w}x{h}: hero={p_hero:?} t0={p_t0:?} cols={p_cols:?}"
        );
        let p_texts: Vec<String> = playlist_rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect();
        assert!(
            p_texts.iter().any(|t| t == "Album"),
            "playlist track list names its album column when wide at {w}x{h}"
        );

        let artist_rt = settled(stage_proof::artist_state(), (w, h), 1.0);
        let banner = rect_of(&artist_rt, "music-artist-banner");
        let a_hero = rect_of(&artist_rt, "music-item-hero");
        let a_t0 = rect_of(&artist_rt, "music-page-track-0");
        assert!(
            (banner[2] - full_w).abs() <= 2.0,
            "artist banner spans gutter to gutter at {w}x{h}: {banner:?}"
        );
        assert!(
            a_t0[0] > a_hero[0] + a_hero[2] && a_t0[2] <= 1800.0,
            "artist Top songs sits beside the identity with a readable table at {w}x{h}: hero={a_hero:?} t0={a_t0:?}"
        );

        let songs_rt = settled(stage_proof::songs_state(), (w, h), 1.0);
        let s_heads = rect_of(&songs_rt, "music-songs-heads");
        let s_t9 = rect_of(&songs_rt, "music-song-row-9");
        assert!(
            s_t9[2] <= 1800.0 && s_heads[2] <= 2.0 * 1800.0 + 48.5 && s_heads[2] > 1000.0,
            "Songs page splits into two readable columns at {w}x{h}: heads={s_heads:?} tenth={s_t9:?}"
        );
        let s_texts: Vec<String> = songs_rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect();
        let wide_enough_for_dates = w >= 3000.0;
        assert!(
            s_texts.iter().any(|t| t == "Album")
                && (!wide_enough_for_dates || s_texts.iter().any(|t| t == "Date added")),
            "Songs page shows its Album column (and Date added when the column is wide) at {w}x{h}"
        );
    }
}

#[test]
fn two_column_track_list_follows_track_numbers_with_down_and_up() {
    let mut rt = settled(stage_proof::album_state(0), (3440.0, 1440.0), 1.0);
    assert!(
        rt.presented("music-page-track-9").is_some(),
        "the album has an 18-track two-column table"
    );
    let mut t = 1.0_f64;
    rt.update(|_, tx| tx.focus("music-page-track-8", false));
    fs_frame(&mut rt, &mut t);
    assert_eq!(focused_key(&rt).as_deref(), Some("music-page-track-8"));
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    fs_frame(&mut rt, &mut t);
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some("music-page-track-9"),
        "Down at the foot of the left column continues with track 10, not below the table"
    );
    rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::default(),
    });
    fs_frame(&mut rt, &mut t);
    assert_eq!(focused_key(&rt).as_deref(), Some("music-page-track-8"));
}

#[test]
fn single_column_songs_page_caps_row_width_and_aligns_with_header_when_wide() {
    for (w, h) in [(3440.0_f32, 1440.0_f32), (3840.0, 2160.0)] {
        let mut s = stage_proof::songs_state();
        s.media.music_songs_tracks.truncate(8);
        s.media.music_songs_total = 8;
        let rt = settled(s, (w, h), 1.0);
        let head = rect_of(&rt, "music-songs-head");
        let row0 = rect_of(&rt, "music-song-row-0");
        let row7 = rect_of(&rt, "music-song-row-7");
        assert!(
            row0[2] <= 1800.0 && row7[2] <= 1800.0,
            "single-column Songs rows must stay capped <= 1800px at {w}x{h}: row0={row0:?} row7={row7:?}"
        );
        assert!(
            (head[0] - row0[0]).abs() <= 1.0 && (head[2] - row0[2]).abs() <= 1.0,
            "single-column Songs rows must align with their header at {w}x{h}: head={head:?} row0={row0:?}"
        );
    }

    // Artist Top Songs at 2576x1456 uses single-column width up to TRACK_TABLE_MAX_W
    // rather than half-width, keeping Date added visible.
    let artist_rt = settled(stage_proof::artist_state(), (2576.0, 1456.0), 1.0);
    let a_t0 = rect_of(&artist_rt, "music-page-track-0");
    assert!(
        a_t0[2] > 1200.0 && a_t0[2] <= 1800.0,
        "artist Top songs uses readable single-column width at 2576x1456: t0={a_t0:?}"
    );
}

#[test]
fn two_column_songs_page_follows_track_order_with_arrows_tab_and_gamepad() {
    let mut rt = settled(stage_proof::songs_state(), (3440.0, 1440.0), 1.0);
    let mut t = 1.0_f64;
    // Verify two distinct columns and no duplicate row keys.
    let r0 = rect_of(&rt, "music-song-row-0");
    let r8 = rect_of(&rt, "music-song-row-8");
    let r9 = rect_of(&rt, "music-song-row-9");
    assert!(
        r9[0] > r0[0] + r0[2] && (r0[0] - r8[0]).abs() <= 1.0,
        "Songs page puts tracks 0..9 on the left and 9..18 on the right: r0={r0:?} r8={r8:?} r9={r9:?}"
    );
    let row0_count = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some("music-song-row-0"))
        .count();
    assert_eq!(
        row0_count, 1,
        "virtual row key must not collide with the inner track row key"
    );

    // Down/Up across the split: track 9 (index 8) -> track 10 (index 9) and back.
    rt.update(|_, tx| tx.focus("music-song-row-8", false));
    fs_frame(&mut rt, &mut t);
    assert_eq!(focused_key(&rt).as_deref(), Some("music-song-row-8"));
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    fs_frame(&mut rt, &mut t);
    assert_eq!(
        focused_key(&rt).as_deref(),
        Some("music-song-row-9"),
        "Down at the foot of the left column continues with track 10"
    );
    rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::default(),
    });
    fs_frame(&mut rt, &mut t);
    assert_eq!(focused_key(&rt).as_deref(), Some("music-song-row-8"));

    // Tab walks tracks 0..9 in order before entering the right column at 9..18.
    let song_row_index =
        |key: &str| -> Option<usize> { key.strip_prefix("music-song-row-")?.parse::<usize>().ok() };
    rt.update(|_, tx| tx.focus("music-song-row-0", false));
    fs_frame(&mut rt, &mut t);
    let mut tab_rows = vec![0usize];
    for _ in 0..160 {
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        fs_frame(&mut rt, &mut t);
        if let Some(k) = focused_key(&rt)
            && let Some(idx) = song_row_index(&k)
            && tab_rows.last().copied() != Some(idx)
        {
            tab_rows.push(idx);
            if tab_rows.len() == 12 {
                break;
            }
        }
    }
    assert_eq!(
        tab_rows,
        vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        "Tab order on two-column Songs must follow track numbers, not interleave columns"
    );

    // Gamepad D-pad Down/Up also follows track numbers across the split.
    rt.update(|_, tx| tx.focus("music-song-row-7", false));
    fs_frame(&mut rt, &mut t);
    let mut gp_rows = vec![7usize];
    for _ in 0..40 {
        rt.update(|s, tx| {
            s.apply_gamepad_action(crate::gamepad::GamepadAction::Down, tx);
        });
        fs_frame(&mut rt, &mut t);
        if let Some(k) = focused_key(&rt)
            && let Some(idx) = song_row_index(&k)
            && gp_rows.last().copied() != Some(idx)
        {
            gp_rows.push(idx);
            if gp_rows.len() == 4 {
                break;
            }
        }
    }
    assert_eq!(
        gp_rows,
        vec![7, 8, 9, 10],
        "Gamepad D-pad Down must follow track numbers across the two-column split"
    );

    // N1: two-column Playlist header does not show a "#" track-number column.
    let pl_rt = settled(stage_proof::playlist_state(), (3840.0, 2160.0), 1.0);
    let has_hash = pl_rt
        .elements()
        .into_iter()
        .any(|e| e.text.as_deref() == Some("#"));
    assert!(
        !has_hash,
        "two-column Playlist table must not render a '#' header when rows show thumbnails"
    );
}
