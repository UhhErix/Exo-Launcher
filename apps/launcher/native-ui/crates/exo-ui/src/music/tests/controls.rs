use super::*;

#[test]
fn music_scroll_containers_clear_floating_transport_bar() {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_nav = MusicNav::Songs;
    s.media.music_songs_loaded = true;
    s.media.music_songs_total = 30;
    let tracks: Vec<exo_rpc::PlayerTrack> = (0..30)
        .map(|i| exo_rpc::PlayerTrack {
            uri: format!("spotify:track:{i}"),
            uid: format!("uid-{i}"),
            title: format!("Track {i}"),
            artists: vec![exo_rpc::PlayerArtist {
                uri: "spotify:artist:0".into(),
                name: "Artist".into(),
            }],
            duration_ms: 200_000.0,
            playable: true,
            ..Default::default()
        })
        .collect();
    s.media.music_songs_tracks = tracks.clone();
    s.media.music_library_loaded = true;
    s.media.music_library = (0..25)
        .map(|i| exo_rpc::PlayerCard {
            uri: format!("spotify:playlist:{i}"),
            title: format!("Playlist {i}"),
            kind: "playlist".into(),
            ..Default::default()
        })
        .collect();
    s.media.music_panel = Some(MusicPanel::Queue);
    s.media.music_queue_data = Some(exo_rpc::PlayerViewData {
        queued: tracks,
        ..Default::default()
    });

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let (bar, _) = rt.presented("music-transport-bar").expect("transport bar");
    let (main_scroll, _) = rt.presented("music-main-scroll").expect("main scroll");
    assert!(
        (main_scroll[1] + main_scroll[3] - rt.viewport().1).abs() <= 1.0,
        "scroll {main_scroll:?} must continue behind transport {bar:?}"
    );
    for _ in 0..30 {
        rt.wheel_xy(
            main_scroll[0] + main_scroll[2] * 0.5,
            main_scroll[1] + main_scroll[3] * 0.5,
            0.0,
            -400.0,
        );
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(2.0);
    let (last_track, _) = rt.presented("music-song-row-29").expect("last track row");
    assert!(
        last_track[1] + last_track[3] <= bar[1] + 0.5,
        "last main row {last_track:?} covered by transport bar {bar:?}"
    );

    let (dock, _) = rt.presented("music-transport").expect("transport dock");
    let (side_panel, _) = rt.presented("music-side-panel").expect("side panel");
    assert!(
        dock[0] + dock[2] <= side_panel[0] + 0.5,
        "dock {dock:?} must clear side panel {side_panel:?} horizontally"
    );
    let (panel_scroll, _) = rt
        .presented("music-side-panel-scroll")
        .expect("panel scroll");
    for _ in 0..30 {
        rt.wheel_xy(
            panel_scroll[0] + panel_scroll[2] * 0.5,
            panel_scroll[1] + panel_scroll[3] * 0.5,
            0.0,
            -400.0,
        );
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(4.0);
    let (last_q, _) = rt.presented("music-q-item-29").expect("last queue item");
    assert!(
        last_q[1] + last_q[3] <= side_panel[1] + side_panel[3] + 0.5,
        "last queue row {last_q:?} covered by side panel {side_panel:?}"
    );

    rt.update(|st, _| st.music_open_nav(MusicNav::Library));
    rt.frame(5.0);
    rt.settle_all();
    rt.frame(6.0);
    let (lib_scroll, _) = rt.presented("music-main-scroll").expect("library scroll");
    for _ in 0..30 {
        rt.wheel_xy(
            lib_scroll[0] + lib_scroll[2] * 0.5,
            lib_scroll[1] + lib_scroll[3] * 0.5,
            0.0,
            -400.0,
        );
        rt.frame(6.0 + 1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(7.0);
    let (last_lib, _) = rt.presented("music-lib-24").expect("last library row");
    assert!(
        last_lib[1] + last_lib[3] <= bar[1] + 0.5,
        "last library row {last_lib:?} covered by transport bar {bar:?}"
    );
}

#[test]
fn glass_dock_reveals_song_rows_for_tab_and_controller() {
    for controller in [false, true] {
        let mut s = stage_proof::songs_state();
        s.settings.reduce_motion = true;
        let mut rt = settled(s, (1280.0, 720.0), 1.0);
        let dock = rect_of(&rt, "music-transport");
        rt.update(|_, tx| tx.focus("music-song-row-0", false));
        let mut t = 1.0;
        fs_frame(&mut rt, &mut t);
        for _ in 0..160 {
            if controller {
                rt.update(|s, tx| {
                    s.apply_gamepad_action(crate::gamepad::GamepadAction::Down, tx);
                });
            } else {
                rt.key(KeyEvent {
                    key: Key::Tab,
                    mods: Mods::default(),
                });
            }
            fs_frame(&mut rt, &mut t);
            let Some(key) = focused_key(&rt) else {
                continue;
            };
            if !key.starts_with("music-song-row-") {
                continue;
            }
            let r = rect_of(&rt, &key);
            assert!(
                r[1] >= exo_kit::TOP_BAR_H - 1.0 && r[1] + r[3] <= dock[1] + 1.0,
                "controller={controller} {key} {r:?} behind chrome: {dock:?} scroll {:?} y {}",
                rect_of(&rt, "music-main-scroll"),
                rt.state.chrome.music_y.get()
            );
            if rt.state.chrome.music_y.get() > DOCK_RESERVE {
                break;
            }
        }
        assert!(
            rt.state.chrome.music_y.get() > DOCK_RESERVE,
            "controller={controller} must advance through the viewport"
        );
    }
}

#[test]
fn disabled_music_controls_ignore_clicks() {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.playback = None;
    s.media.music_can_shuffle = false;
    s.media.music_can_repeat = false;
    s.media.music_nav = MusicNav::Songs;
    s.media.music_songs_loaded = true;
    s.media.music_songs_tracks.clear();
    s.media.music_recent.clear();
    s.media.music_home_sections.clear();
    s.media.music_library.clear();

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    for key in ["music-toggle", "music-next", "music-songs-play"] {
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("expected disabled control {key}"));
        let info = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing element info for {key}"));
        assert!(
            !info.focusable,
            "{key} should not be focusable when disabled"
        );
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.media.music_shuffle);
    assert_eq!(rt.state.media.music_repeat, 0);
    assert!(rt.state.media.music_last_play_request.is_none());

    rt.state.media.music_playlist_sheet = Some(crate::media_state::PlaylistSheetState {
        uri: None,
        orig_title: String::new(),
        orig_desc: String::new(),
        orig_privacy: None,
        name_edit: rune::TextEdit::new("   "),
        desc_edit: rune::TextEdit::new(""),
        privacy: None,
        image_url: String::new(),
        cover_data_url: None,
        cover_preview: None,
        track_uri: None,
        folder_uri: None,
        return_focus: Some("music-lib-create".into()),
        busy: false,
        error: None,
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let save_info = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("music-sheet-save"))
        .expect("music-sheet-save");
    assert!(
        !save_info.focusable,
        "blank-name save button should be disabled"
    );
    let (sx, sy) = rt.find("music-sheet-save").expect("save pos");
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .media
            .music_playlist_sheet
            .as_ref()
            .is_some_and(|sh| !sh.busy),
        "clicking disabled save button must not start saving"
    );
}

#[test]
fn music_timers_schedule_wakes_and_wording_is_consistent() {
    assert_eq!(MusicService::Spotify.liked_name(), "Liked songs");
    assert_eq!(MusicService::Apple.liked_name(), "Liked songs");
    assert_eq!(MusicService::YouTube.liked_name(), "Liked songs");
    let default_state = AppState::default();
    assert_eq!(
        default_state.media.music_home_sections[0].title,
        "Best new songs"
    );

    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_bar_failed = Some(("Couldn’t skip. Try again.".into(), 25.0));
    let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.music_tick_with_tx(now, Some(tx)));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0);
    assert!(
        rt.wake_deadline().is_some(),
        "toast expiry must schedule a wake_at"
    );

    let mut s2 = AppState::default();
    s2.room = Room::Music;
    s2.media.music_room_state = MusicRoomState::Running;
    s2.media.music_sleep_deadline_ms = Some(crate::media_state::now_epoch_ms() + 60_000);
    let mut rt2 = Runtime::new(s2, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt2.poll =
        Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.music_tick_with_tx(now, Some(tx)));
    rt2.frame(0.0);
    rt2.settle_all();
    rt2.frame(1.0);
    assert!(
        rt2.wake_deadline().is_some(),
        "sleep timer must schedule a wake_at"
    );
}

#[test]
fn long_track_names_leave_room_for_the_full_seek_and_heart() {
    for size in [(1920.0, 1080.0), (2560.0, 1440.0)] {
        let mut s = sample_playing_state();
        s.media.music_track_uri = "spotify:track:2JzZzZUQj3Qff7wapcbKjc".into();
        let track = s.media.playback.as_mut().unwrap();
        track.title = "A long title ".repeat(10);
        track.artist = "A long artist name ".repeat(10);
        let mut rt = exo_kit::proof::Proof::runtime(s, shell::view, size, 1.0);
        exo_kit::proof::settle(&mut rt);
        let seek = rt.presented("mini-seek").unwrap().0;
        let rail = rt.presented("mini-seek/bar").unwrap().0;
        assert!(
            (200.0..=320.0).contains(&rail[2]) && seek[3] >= 24.0,
            "{size:?}: {rail:?}"
        );
        let elapsed = rt.presented("mini-elapsed").unwrap().0;
        let remaining = rt.presented("mini-remaining").unwrap().0;
        assert!(elapsed[0] + elapsed[2] <= rail[0] && rail[0] + rail[2] <= remaining[0]);
        for key in ["mini-elapsed", "mini-remaining", "mini-like", "mini-volume"] {
            assert!(rt.presented(key).is_some(), "{size:?}: {key}");
        }
        assert!(rt.presented("mini-volume-slider").is_none());
        let next = rt.presented("mini-next").unwrap().0;
        let heart = rt.presented("mini-like").unwrap().0;
        assert!(next[0] + next[2] <= seek[0] && seek[0] + seek[2] <= heart[0]);
    }
}

#[test]
fn music_transport_play_starts_sensible_item_or_disables_with_reason_when_empty() {
    let mut empty = AppState::default();
    empty.room = Room::Music;
    empty.media.music_service = MusicService::Spotify;
    empty.media.music_room_state = MusicRoomState::Running;
    empty.media.music_nav = MusicNav::Home;
    empty.media.playback = None;
    empty.media.music_recent.clear();
    empty.media.music_home_sections.clear();
    empty.media.music_library.clear();
    empty.media.music_songs_tracks.clear();
    empty.media.music_page_data = None;

    let mut rt_empty = Runtime::new(empty, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt_empty.frame(0.0);
    rt_empty.settle_all();
    rt_empty.frame(1.0 / 60.0);
    let toggle_info = rt_empty
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("music-toggle"))
        .expect("music-toggle");
    assert!(
        !toggle_info.focusable,
        "empty transport play must be disabled"
    );
    let tree = rt_empty.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Nothing to play")),
        "disabled transport play must expose Nothing to play label"
    );

    let mut populated = AppState::default();
    populated.room = Room::Music;
    populated.media.music_service = MusicService::Spotify;
    populated.media.music_room_state = MusicRoomState::Running;
    populated.media.music_nav = MusicNav::Home;
    populated.media.playback = None;
    populated.media.music_recent = vec![PlayerCard {
        uri: "spotify:playlist:focus".into(),
        title: "Deep Focus".into(),
        kind: "playlist".into(),
        ..Default::default()
    }];
    populated.media.music_home_sections.clear();
    populated.media.music_library.clear();

    let mut rt = Runtime::new(populated, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let toggle_ready = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("music-toggle"))
        .expect("music-toggle ready");
    assert!(
        toggle_ready.focusable,
        "transport play should be enabled when home has a playable card"
    );
    let (tx, ty) = rt.find("music-toggle").expect("music-toggle pos");
    rt.pointer_down(tx, ty);
    rt.pointer_up(tx, ty);
    rt.frame(2.0 / 60.0);
    assert_eq!(
        rt.state.media.music_last_play_request.as_deref(),
        Some("spotify:playlist:focus")
    );
}

#[test]
fn every_music_control_has_a_name_and_icon_buttons_have_a_tooltip() {
    type Setup = fn(&mut AppState);
    let cases: [(&str, Setup); 8] = [
        ("home", |_| {}),
        ("library", |s| {
            s.media.music_nav = MusicNav::Library;
            s.media.music_panel = Some(MusicPanel::Queue);
        }),
        ("songs", |s| {
            s.media.music_nav = MusicNav::Songs;
            s.media.music_panel = Some(MusicPanel::Sound);
        }),
        ("search", |s| {
            s.media.music_nav = MusicNav::Search;
            s.media.music_panel = Some(MusicPanel::NowPlaying);
        }),
        ("album", |s| {
            s.media.music_panel = Some(MusicPanel::Devices);
            s.media.music_history = vec![MusicNav::Home];
            s.media.music_nav = MusicNav::Collection {
                uri: "spotify:album:1".into(),
                kind: "album".into(),
                title: "Album".into(),
                edit: false,
            };
            s.media.music_page_data = Some(exo_rpc::PlayerViewData {
                header: Some(exo_rpc::PlayerHeader {
                    uri: "spotify:album:1".into(),
                    title: "Album".into(),
                    ..Default::default()
                }),
                tracks: vec![exo_rpc::PlayerTrack {
                    uri: "spotify:track:1".into(),
                    title: "Track".into(),
                    playable: true,
                    ..Default::default()
                }],
                ..Default::default()
            });
        }),
        ("immersive", |s| s.media.music_immersion = true),
        ("mini player", |s| s.room = Room::Library),
        ("nothing playing", |s| s.media.playback = None),
    ];
    for (name, setup) in cases {
        for width in [1296.0, 1920.0] {
            let mut s = sample_playing_state();
            s.room = Room::Music;
            s.media.music_room_state = MusicRoomState::Running;
            s.media.music_track_uri = "spotify:track:1".into();
            setup(&mut s);
            s.chrome.top_bar_width = width;
            let mut rt = Runtime::new(s, shell::view, (width, 900.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let elements = rt.elements();
            let mine = |key: &str| key.starts_with("music-") || key.starts_with("mini-");
            let mut worded = vec![false; elements.len()];
            for e in &elements {
                if e.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
                    let mut up = e.parent;
                    while let Some(at) = up {
                        worded[at] = true;
                        up = elements[at].parent;
                    }
                }
            }
            let mut icons = 0;
            for (at, e) in elements.iter().enumerate() {
                if (!e.focusable && e.help.is_none()) || e.inert || e.exiting {
                    continue;
                }
                let secure_field_rune_reports_without_its_name =
                    e.key.as_deref() == Some("gp-beta-code-input");
                if secure_field_rune_reports_without_its_name {
                    continue;
                }
                let label = e.label.as_deref().unwrap_or_default().trim().to_string();
                assert!(!label.is_empty(), "{name} {width}: nameless {}", e.path);
                let key = e.key.as_deref().unwrap_or_default();
                let icon_only = e.role == "button"
                    && mine(key)
                    && !worded[at]
                    && e.rect[2].max(e.rect[3]) <= 48.5;
                if icon_only {
                    icons += 1;
                    assert!(
                        e.help.as_deref().is_some_and(|h| {
                            h.starts_with(&label)
                                || (key == "music-side-panel-close" && h.starts_with("Close"))
                        }),
                        "{name} {width}: {key} named {label:?} has tooltip {:?}",
                        e.help
                    );
                }
            }
            assert!(icons >= 1, "{name} {width}: no icon buttons were checked");
        }
    }
}

#[test]
fn music_tools_are_icons_and_the_primary_action_keeps_its_word() {
    let mut s = sample_playing_state();
    s.room = Room::Music;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_track_uri = "spotify:track:1".into();
    s.media.music_shuffle = true;
    s.media.music_history = vec![MusicNav::Home];
    s.media.music_nav = MusicNav::Collection {
        uri: "spotify:album:1".into(),
        kind: "album".into(),
        title: "Album".into(),
        edit: false,
    };
    s.media.music_page_data = Some(exo_rpc::PlayerViewData {
        header: Some(exo_rpc::PlayerHeader {
            uri: "spotify:album:1".into(),
            title: "Album".into(),
            saved: Some(true),
            ..Default::default()
        }),
        tracks: vec![exo_rpc::PlayerTrack {
            uri: "spotify:track:1".into(),
            title: "Track".into(),
            playable: true,
            ..Default::default()
        }],
        ..Default::default()
    });
    let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let words_in = |rt: &Runtime<AppState>, key: &str| {
        let elements = rt.elements();
        let at = elements
            .iter()
            .position(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"));
        elements
            .iter()
            .filter(|e| {
                let mut up = e.parent;
                while let Some(p) = up {
                    if p == at {
                        return true;
                    }
                    up = elements[p].parent;
                }
                false
            })
            .filter_map(|e| e.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(words_in(&rt, "music-page-play"), ["Play"]);
    assert!(
        rt.presented("music-search-open").is_none(),
        "redundant top-right search icon removed on detail pages"
    );
    for key in [
        "music-page-shuffle-btn",
        "music-page-save",
        "music-page-more-btn",
        "music-toggle",
        "music-next",
        "music-more",
    ] {
        assert_eq!(words_in(&rt, key), Vec::<String>::new(), "{key}");
        let (rect, _) = rt.presented(key).unwrap_or_else(|| panic!("{key}"));
        assert!(rect[2] >= 34.0 && rect[3] >= 34.0, "{key} {rect:?}");
    }
    for moved in [
        "music-shuffle",
        "music-repeat",
        "music-bar-like",
        "music-panel-queue",
    ] {
        assert!(
            rt.presented(moved).is_none(),
            "{moved} should live in the dock More menu, not the dock capsule"
        );
    }
    let elements = rt.elements();
    let fill = |key: &str| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key}"))
            .fill
    };
    assert_eq!(
        fill("music-page-save").a,
        0.0,
        "music-page-save is on without a grey circle fill"
    );
    assert_eq!(
        fill("music-toggle").a,
        0.0,
        "dock play button has no grey circle fill"
    );
    assert_eq!(
        fill("music-next").a,
        0.0,
        "dock next button has no grey circle fill"
    );
    assert_eq!(
        fill("music-more").a,
        0.0,
        "idle dock more button has no grey circle fill"
    );
    let white: Vec<_> = elements
        .iter()
        .filter(|e| matches!(e.role, "button" | "switch") && e.fill == exo_kit::FG)
        .filter_map(|e| e.key.as_deref())
        .collect();
    assert_eq!(
        white,
        ["music-page-play"],
        "only the album's Play button is white"
    );
    assert_eq!(
        fill("music-page-track-0"),
        exo_kit::selected_row_fill(),
        "the current track keeps its quieter selection"
    );
}

#[test]
fn v6_music_dock_enters_when_ready_and_settles_with_zero_rest_frames() {
    let mut state = stage_proof::base();
    state.media.music_room_state = MusicRoomState::Loading;
    state.media.music_home_sections.clear();
    state.media.music_recent.clear();
    state.media.music_library.clear();
    state.media.playback = None;
    state.media.music_track_uri.clear();
    let mut rt = settled(state, (1920.0, 1080.0), 1.0);
    assert!(rt.presented("music-transport").is_none());

    rt.update(|s, _| {
        let mut ready = stage_proof::base();
        s.media.music_room_state = MusicRoomState::Running;
        s.media.music_home_sections = std::mem::take(&mut ready.media.music_home_sections);
        s.media.music_recent = std::mem::take(&mut ready.media.music_recent);
        s.media.music_library = std::mem::take(&mut ready.media.music_library);
        s.media.playback = ready.media.playback.take();
        s.media.music_track_uri = std::mem::take(&mut ready.media.music_track_uri);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("music-transport").is_some());
    rt.settle_all();
    for _ in 0..30 {
        assert!(
            !rt.frame(1.0 / 60.0),
            "settled music room after dock enter must produce zero frames at rest"
        );
    }
}
