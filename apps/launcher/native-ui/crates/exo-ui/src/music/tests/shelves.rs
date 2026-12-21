use super::*;

#[test]
fn top_picks_take_one_card_from_each_home_shelf_and_label_it_with_that_shelf() {
    let mut state = stage_proof::base();
    let sample = state.media.music_home_sections[0].clone();
    state.media.music_home_sections = vec![
        PlayerSection {
            title: "Made for you".into(),
            ..sample.clone()
        },
        PlayerSection {
            title: "New this week".into(),
            items: sample.items.iter().rev().cloned().collect(),
            ..sample.clone()
        },
    ];
    let picks = top_picks(&state, 4);
    assert_eq!(
        picks.iter().map(|(_, reason)| *reason).collect::<Vec<_>>(),
        [
            Some("Made for you"),
            Some("New this week"),
            Some("Made for you"),
            Some("New this week")
        ]
    );
    let mut uris: Vec<&str> = picks.iter().map(|(card, _)| card.uri.as_str()).collect();
    uris.dedup();
    assert_eq!(uris.len(), 4, "a card is picked once");

    state.media.music_home_sections = vec![sample];
    assert!(
        top_picks(&state, 4)
            .iter()
            .all(|(_, reason)| reason.is_none()),
        "one shelf gives no reason labels: nothing is invented"
    );
    state.media.music_home_sections.clear();
    assert!(top_picks(&state, 4).is_empty());
}

#[test]
fn home_card_play_buttons_play_without_opening_card() {
    let mut state = AppState::default();
    state.room = Room::Music;
    state.media.music_room_state = MusicRoomState::Running;
    state.media.music_nav = MusicNav::Home;
    state.media.music_recent = vec![PlayerCard {
        uri: "am:playlists:pl.recent-0".into(),
        kind: "playlist".into(),
        title: "Midnight Focus".into(),
        subtitle: "Playlist".into(),
        image: String::new(),
        ..Default::default()
    }];
    state.media.music_home_sections = vec![PlayerSection {
        title: "Made for you".into(),
        more: None,
        items: vec![
            PlayerCard {
                uri: "am:albums:1440935467".into(),
                kind: "album".into(),
                title: "Currents".into(),
                subtitle: "Tame Impala".into(),
                image: String::new(),
                ..Default::default()
            },
            PlayerCard {
                uri: "am:stations:ra.12345".into(),
                kind: "station".into(),
                title: "Discovery Station".into(),
                subtitle: "Station".into(),
                image: String::new(),
                ..Default::default()
            },
        ],
    }];

    let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let (rx, ry) = rt
        .find("music-recent-play-0")
        .expect("music-recent-play-0 button");
    rt.pointer_move(rx, ry);
    rt.pointer_down(rx, ry);
    rt.pointer_up(rx, ry);
    rt.frame(2.0 / 60.0);
    assert_eq!(rt.state.media.music_nav, MusicNav::Home);
    assert_eq!(
        rt.state.media.music_last_play_request.as_deref(),
        Some("am:playlists:pl.recent-0")
    );

    let (cx, cy) = rt
        .find("music-pick-play-0")
        .expect("music-pick-play-0 button");
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(3.0 / 60.0);
    assert_eq!(rt.state.media.music_nav, MusicNav::Home);
    assert_eq!(
        rt.state.media.music_last_play_request.as_deref(),
        Some("am:albums:1440935467")
    );

    let (sx, sy) = rt
        .find("music-pick-play-1")
        .expect("music-pick-play-1 button");
    rt.pointer_move(sx, sy);
    rt.pointer_down(sx, sy);
    rt.pointer_up(sx, sy);
    rt.frame(4.0 / 60.0);
    assert_eq!(rt.state.media.music_nav, MusicNav::Home);
    assert_eq!(
        rt.state.media.music_last_play_request.as_deref(),
        Some("am:stations:ra.12345")
    );

    let (rect, _) = rt.presented("music-recent-0").expect("music-recent-0 rect");
    let open_x = rect[0] + 24.0;
    let open_y = rect[1] + rect[3] * 0.5;
    rt.pointer_move(open_x, open_y);
    rt.pointer_down(open_x, open_y);
    rt.pointer_up(open_x, open_y);
    rt.frame(5.0 / 60.0);
    assert!(
        matches!(rt.state.media.music_nav, MusicNav::Collection { ref uri, .. } if uri == "am:playlists:pl.recent-0"),
        "clicking recent tile body should open collection, got {:?}",
        rt.state.media.music_nav
    );
}

#[test]
fn music_home_cards_open_context_menu_on_right_click() {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_nav = MusicNav::Home;
    s.media.music_recent = vec![PlayerCard {
        uri: "spotify:playlist:recent-0".into(),
        title: "Night Drive".into(),
        kind: "playlist".into(),
        ..Default::default()
    }];
    s.media.music_home_sections = vec![exo_rpc::PlayerSection {
        title: "Jump back in".into(),
        items: vec![PlayerCard {
            uri: "spotify:album:shelf-0".into(),
            title: "Currents".into(),
            kind: "album".into(),
            ..Default::default()
        }],
        ..Default::default()
    }];

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let (rx, ry) = rt.find("music-recent-0").expect("music-recent-0");
    rt.pointer_move(rx, ry);
    rt.secondary_down(rx, ry);
    rt.frame(2.0 / 60.0);
    rt.secondary_up(rx, ry);
    rt.frame(3.0 / 60.0);
    assert!(
        matches!(
            rt.state.media.music_menu,
            Some(crate::media_state::MusicMenu::CardMore { ref card, .. })
                if card.uri == "spotify:playlist:recent-0"
        ),
        "right-clicking recent card must open CardMore menu"
    );

    rt.update(|st, _| st.media.music_menu = None);
    rt.frame(4.0 / 60.0);

    let (sx, sy) = rt.find("music-pick-0").expect("music-pick-0");
    rt.pointer_move(sx, sy);
    rt.secondary_down(sx, sy);
    rt.frame(5.0 / 60.0);
    rt.secondary_up(sx, sy);
    rt.frame(6.0 / 60.0);
    assert!(
        matches!(
            rt.state.media.music_menu,
            Some(crate::media_state::MusicMenu::CardMore { ref card, .. })
                if card.uri == "spotify:album:shelf-0"
        ),
        "right-clicking shelf card must open CardMore menu"
    );
}

#[test]
fn shelf_card_hover_reveals_play_without_size_change() {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_home_sections = vec![PlayerSection {
        title: "New this week".into(),
        items: vec![PlayerCard {
            uri: "spotify:album:hover-0".into(),
            title: "Synth Horizon".into(),
            subtitle: "Demo Artist".into(),
            kind: "album".into(),
            ..Default::default()
        }],
        ..Default::default()
    }];

    let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let at = |rt: &Runtime<AppState>, key: &str| {
        rt.presented(key).unwrap_or_else(|| panic!("missing {key}"))
    };
    let (card_before, _) = at(&rt, "music-pick-0");
    let (play_rest, op_rest) = at(&rt, "music-pick-play-0");
    assert!(
        op_rest <= 0.01,
        "shelf card play must be hidden at rest, got {op_rest}"
    );

    let cx = card_before[0] + card_before[2] * 0.35;
    let cy = card_before[1] + card_before[3] * 0.35;
    rt.pointer_move(cx, cy);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }

    let (card_after, _) = at(&rt, "music-pick-0");
    let (play_lit, op_lit) = at(&rt, "music-pick-play-0");
    assert!(
        op_lit >= 0.99,
        "shelf card play must reach full opacity on hover, got {op_lit}"
    );
    assert_eq!(
        card_before, card_after,
        "hovering shelf card must not change card size or position"
    );
    assert_eq!(
        play_rest, play_lit,
        "the revealed play button must not move"
    );
    assert!(
        play_lit[0] >= card_after[0]
            && play_lit[1] >= card_after[1]
            && play_lit[0] + play_lit[2] <= card_after[0] + card_after[2]
            && play_lit[1] + play_lit[3] <= card_after[1] + card_after[3],
        "play must sit on the cover: {play_lit:?} {card_after:?}"
    );

    rt.pointer_down(cx, cy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(cx, cy);
    rt.frame(1.0 / 60.0);
    assert!(
        matches!(
            rt.state.media.music_nav,
            MusicNav::Collection { ref uri, .. } if uri == "spotify:album:hover-0"
        ),
        "the hover reveal must not block pressing the shelf card"
    );
}

#[test]
fn music_home_shelves_stay_stable_after_playback_starts() {
    let mut s = AppState::with_demo_games();
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_home_sections = vec![PlayerSection {
        title: "Best New Songs".into(),
        items: vec![PlayerCard {
            uri: "spotify:track:orig-1".into(),
            title: "Original Song".into(),
            kind: "track".into(),
            ..Default::default()
        }],
        ..Default::default()
    }];
    s.music_play_uri("spotify:track:orig-1", None, None);
    assert!(s.media.music_home_frozen);

    let replacement = vec![PlayerSection {
        title: "Best New Songs".into(),
        items: vec![PlayerCard {
            uri: "spotify:track:new-1".into(),
            title: "Replaced Song".into(),
            kind: "track".into(),
            ..Default::default()
        }],
        ..Default::default()
    }];
    s.apply_music_home_sections(replacement.clone(), false);
    assert_eq!(
        s.media.music_home_sections[0].items[0].title, "Original Song",
        "background home refresh must not replace visible shelves after playback starts"
    );

    s.apply_music_home_sections(replacement, true);
    assert_eq!(
        s.media.music_home_sections[0].items[0].title, "Replaced Song",
        "explicit home refresh must update shelves"
    );
}

#[test]
fn music_home_skeleton_ends_in_plain_state_with_retry_when_live_data_never_arrives() {
    let mut s = AppState::default();
    s.status = crate::state::HostStatus::Connected;
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_home_sections.clear();
    s.media.music_recent.clear();
    s.load_music_room();

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.poll =
        Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.music_tick_with_tx(now, Some(tx)));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("music-wait-bones").is_some(),
        "Music Home must show loading skeleton while waiting for first live data"
    );
    assert!(rt.presented("music-home-retry").is_none());

    rt.frame(crate::media_state::MUSIC_HOME_LOAD_TIMEOUT_S + 0.5);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("music-wait-bones").is_none(),
        "loading skeleton must not spin forever when live data never arrives"
    );
    assert!(
        rt.presented("music-home-empty-state").is_some(),
        "timed-out Home load must render plain one-line state"
    );
    assert!(
        rt.presented("music-home-retry").is_some(),
        "timed-out Home load must offer a retry button"
    );
    let a11y = rt.a11y_json();
    assert!(
        a11y.contains("Couldn’t load Spotify Home."),
        "timed-out Home load must explain the failure plainly: {a11y}"
    );

    let (rx, ry) = rt.find("music-home-retry").expect("music-home-retry pos");
    rt.pointer_down(rx, ry);
    rt.pointer_up(rx, ry);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.media.music_home_loading,
        "clicking retry must restart loading"
    );
    assert!(rt.state.media.music_home_error.is_none());
    assert!(rt.presented("music-wait-bones").is_some());

    rt.update(|st, _| {
        let _ = crate::media_state::apply_music_start_reply(
            &mut st.media,
            true,
            Ok(exo_rpc::PlayerStartReply {
                ok: false,
                state: "signedOut".into(),
                message: None,
                ..Default::default()
            }),
            0,
        );
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.media.music_home_loading);
    assert!(rt.presented("music-signin-screen").is_some());

    rt.update(|st, _| {
        st.media.music_room_state = MusicRoomState::Loading;
        st.media.music_home_loading = true;
        let _ = crate::media_state::apply_music_start_reply(
            &mut st.media,
            true,
            Err("offline".into()),
            0,
        );
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.media.music_home_loading);
    assert!(rt.presented("music-error-screen").is_some());
    assert!(rt.presented("music-retry-btn").is_some());
}

#[test]
fn music_home_opens_with_skeleton_freezes_first_real_data_and_applies_later_refresh_on_next_visit()
{
    let mut s = AppState::default();
    s.status = crate::state::HostStatus::Connected;
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_home_sections.clear();
    s.media.music_recent.clear();

    s.load_music_room();
    assert!(
        s.media.music_home_loading,
        "opening Music Home with empty shelves must show loading skeleton"
    );
    assert!(s.media.music_home_sections.is_empty());
    assert!(!s.media.music_home_frozen);

    let first_real = vec![
        PlayerSection {
            title: "Jump back in".into(),
            items: vec![PlayerCard {
                uri: "spotify:album:first-1".into(),
                title: "First Real Album".into(),
                kind: "album".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
        PlayerSection {
            title: "New releases".into(),
            items: vec![],
            ..Default::default()
        },
    ];
    s.apply_music_home_sections(first_real, false);
    assert!(!s.media.music_home_loading);
    assert!(
        s.media.music_home_frozen,
        "first real Home shelves must freeze immediately"
    );
    assert_eq!(
        s.media.music_home_sections[0].items[0].title,
        "First Real Album"
    );

    let late_background = vec![
        PlayerSection {
            title: "Jump back in".into(),
            items: vec![PlayerCard {
                uri: "spotify:album:late-1".into(),
                title: "Late Swapped Album".into(),
                kind: "album".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
        PlayerSection {
            title: "New releases".into(),
            items: vec![PlayerCard {
                uri: "spotify:album:fill-empty".into(),
                title: "Filled Empty Shelf".into(),
                kind: "album".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    ];
    s.apply_music_home_sections(late_background, false);
    assert_eq!(
        s.media.music_home_sections[0].items[0].title, "First Real Album",
        "background update must not replace already-populated shelf"
    );
    assert_eq!(
        s.media.music_home_sections[1].items.len(),
        1,
        "background update may fill an empty shelf"
    );
    assert_eq!(
        s.media.music_home_sections[1].items[0].title,
        "Filled Empty Shelf"
    );
    assert!(s.media.music_home_pending.is_some());

    s.load_music_room();
    assert_eq!(
        s.media.music_home_sections[0].items[0].title, "Late Swapped Album",
        "pending fresh Home shelves must apply on the next visit"
    );
    assert!(s.media.music_home_pending.is_none());
    assert!(s.media.music_home_frozen);

    let explicit = vec![PlayerSection {
        title: "Jump back in".into(),
        items: vec![PlayerCard {
            uri: "spotify:album:explicit-1".into(),
            title: "Explicit Refresh Album".into(),
            kind: "album".into(),
            ..Default::default()
        }],
        ..Default::default()
    }];
    s.apply_music_home_sections(explicit, true);
    assert_eq!(
        s.media.music_home_sections[0].items[0].title,
        "Explicit Refresh Album"
    );
}

#[test]
fn music_home_waits_for_top_picks_when_recent_arrives_first() {
    let mut s = AppState::for_host_pipe();
    s.room = Room::Music;
    s.settings
        .ui_prefs
        .insert("exo.musicWebService".into(), serde_json::json!("apple"));
    s.media.music_service = MusicService::Apple;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_nav = MusicNav::Home;
    s.media.music_home_sections.clear();
    s.media.music_recent.clear();
    s.load_music_room();
    assert!(s.media.music_home_loading);

    s.apply_music_recent(
        vec![PlayerCard {
            uri: "am:albums:recent-1".into(),
            title: "Recent Album".into(),
            kind: "album".into(),
            ..Default::default()
        }],
        false,
    );
    assert!(
        s.media.music_home_loading,
        "recent arriving early must not clear home loading before top picks arrive"
    );

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("music-wait-bones").is_some(),
        "home must keep waiting rather than flashing without Top picks for you"
    );
    assert!(rt.presented("music-top-picks").is_none());

    rt.update(|st, _| {
        st.apply_music_home_sections(
            vec![PlayerSection {
                title: "Best New Songs".into(),
                items: vec![PlayerCard {
                    uri: "am:albums:pick-1".into(),
                    title: "Pick Album".into(),
                    kind: "album".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            false,
        );
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.media.music_home_loading);
    assert!(rt.presented("music-wait-bones").is_none());
    assert!(rt.presented("music-top-picks").is_some());
    assert!(rt.presented("music-recent-shelf").is_some());

    let mut timeout_s = AppState::for_host_pipe();
    timeout_s.room = Room::Music;
    timeout_s
        .settings
        .ui_prefs
        .insert("exo.musicWebService".into(), serde_json::json!("apple"));
    timeout_s.media.music_service = MusicService::Apple;
    timeout_s.media.music_room_state = MusicRoomState::Running;
    timeout_s.media.music_nav = MusicNav::Home;
    timeout_s.media.music_home_sections.clear();
    timeout_s.media.music_recent.clear();
    timeout_s.load_music_room();
    timeout_s.apply_music_recent(
        vec![PlayerCard {
            uri: "am:albums:recent-2".into(),
            title: "Fallback Recent".into(),
            kind: "album".into(),
            ..Default::default()
        }],
        false,
    );
    let mut rt2 = Runtime::new(timeout_s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt2.poll =
        Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.music_tick_with_tx(now, Some(tx)));
    rt2.frame(0.0);
    rt2.settle_all();
    rt2.frame(1.0 / 60.0);
    assert!(rt2.presented("music-wait-bones").is_some());
    rt2.frame(crate::media_state::MUSIC_HOME_LOAD_TIMEOUT_S + 0.5);
    rt2.settle_all();
    rt2.frame(1.0 / 60.0);
    assert!(!rt2.state.media.music_home_loading);
    assert!(rt2.presented("music-wait-bones").is_none());
    assert!(rt2.presented("music-recent-shelf").is_some());
    assert!(rt2.presented("music-home-empty-state").is_none());
    assert!(rt2.presented("music-home-partial-error").is_some());
    assert!(rt2.presented("music-home-retry").is_some());
    let (rx, ry) = rt2.find("music-home-retry").expect("retry button");
    rt2.pointer_down(rx, ry);
    rt2.pointer_up(rx, ry);
    rt2.frame(1.0 / 60.0);
    assert!(rt2.state.media.music_home_loading);
    assert!(rt2.state.media.music_home_error.is_none());
}

#[test]
fn music_home_failed_library_refresh_over_cached_content_hides_error_and_partial_failure_is_quiet()
{
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_service = MusicService::Apple;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_nav = MusicNav::Home;
    s.media.music_home_sections = vec![exo_rpc::PlayerSection {
        title: "Top picks for you".into(),
        items: vec![PlayerCard {
            uri: "am:albums:1".into(),
            title: "Discovery".into(),
            subtitle: "Daft Punk".into(),
            kind: "album".into(),
            ..Default::default()
        }],
        more: None,
    }];
    s.media.music_library = vec![PlayerCard {
        uri: "am:library-playlists:1".into(),
        title: "My Mix".into(),
        kind: "playlist".into(),
        ..Default::default()
    }];
    s.media.music_library_loaded = true;
    s.media.music_library_loaded_query = Some("{\"query\":\"|\",\"view\":\"library\"}".into());

    s.apply_music_library_failure(
        MusicService::Apple,
        "{\"query\":\"|\",\"view\":\"library\"}",
        Some("Apple Music could not load this page.".into()),
    );
    assert!(
        s.media.music_library_error.is_none(),
        "failed background refresh over cached library must not set a page error"
    );

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("music-home-library-error").is_none());
    assert!(rt.presented("music-home-partial-error").is_none());
    assert!(rt.presented("music-lib-error").is_none());

    rt.update(|st, _| {
        st.media.music_library.clear();
        st.media.music_library_loaded = false;
        st.media.music_library_loaded_query = None;
        st.apply_music_library_failure(
            MusicService::Apple,
            "{\"query\":\"|\",\"view\":\"library\"}",
            Some("Apple Music could not load this page.".into()),
        );
    });
    rt.settle_all();
    rt.frame(2.0 / 60.0);
    assert_eq!(
        rt.state.media.music_library_error.as_deref(),
        Some("Apple Music couldn’t load your library. Try again.")
    );
    assert!(rt.presented("music-home-library-error").is_some());
    assert!(rt.presented("music-lib-retry").is_some());
    assert!(rt.presented("music-lib-error").is_none());
    assert!(rt.presented("music-home-empty-state").is_none());
}

#[test]
fn home_shelf_headers_clear_the_dock_at_rest_and_4k_shelves_fill_width() {
    for (w, h) in [
        (1280.0_f32, 720.0_f32),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3840.0, 2160.0),
    ] {
        let rt = settled(stage_proof::base(), (w, h), 1.0);
        let dock = rect_of(&rt, "music-transport");
        let scroll = rect_of(&rt, "music-main-scroll");
        let scroll_bottom = rt.viewport().1 - DOCK_RESERVE;
        assert!(
            (scroll[1] + scroll[3] - rt.viewport().1).abs() <= 1.0,
            "{w}x{h}: scroll viewport {scroll:?} must extend beneath dock {dock:?}"
        );
        for key in [
            "music-top-picks-head",
            "music-recent-shelf-head",
            "music-home-library-head",
            "music-shelf-0-head",
            "music-shelf-1-head",
        ] {
            if let Some((r, _)) = rt.presented(key) {
                let above_fold = r[1] + r[3] <= scroll_bottom + 0.5;
                let below_fold = r[1] >= rt.viewport().1 - 0.5;
                assert!(
                    above_fold || below_fold,
                    "{w}x{h}: {key} {r:?} straddles bottom fold {scroll_bottom} above dock {dock:?}"
                );
            }
        }
    }

    let mut s4k = stage_proof::base();
    let extra_recent = s4k.media.music_recent.clone();
    s4k.media.music_recent.extend(extra_recent);
    let rt = settled(s4k, (3840.0, 2160.0), 1.0);
    let view_w = rt.viewport().0;
    let col_left = room_gutter(view_w);
    let col_right = view_w - col_left;
    let dock = rect_of(&rt, "music-transport");
    assert!(
        dock[2] <= DOCK_MAX_W + 0.5 && (dock[0] + dock[2] * 0.5 - view_w * 0.5).abs() <= 1.0,
        "4K dock must stay bounded and centered: {dock:?}"
    );
    let (cols, _) = tile_columns(Frame::of(&rt.state, 1.0, Ground::Void));
    assert!(cols > 8, "4K shelf adds columns beyond 8: {cols}");
    let first = rect_of(&rt, "music-recent-0");
    let last = rect_of(&rt, &format!("music-recent-{}", cols - 1));
    assert!(
        (first[0] - col_left).abs() <= 1.0 && (last[0] + last[2] - col_right).abs() <= cols as f32,
        "4K Recently played must span gutter to gutter: first={first:?} last={last:?}"
    );
}

#[test]
fn home_shelf_chevrons_appear_only_when_the_shelf_opens_a_page() {
    let mut state = stage_proof::base();
    if let Some(first) = state.media.music_home_sections.get_mut(0) {
        first.more = Some(exo_rpc::PlayerLink {
            uri: "am:section:made-for-you".into(),
            kind: "section".into(),
        });
    }
    if let Some(second) = state.media.music_home_sections.get_mut(1) {
        second.more = None;
    }
    let rt = settled(state, (1920.0, 1080.0), 1.0);
    assert!(rt.presented("music-recent-shelf-expand").is_none());
    assert!(rt.presented("music-recent-shelf-more").is_none());
    assert!(rt.presented("music-home-library-all").is_some());
    assert!(rt.presented("music-shelf-0-more").is_some());
    assert!(rt.presented("music-shelf-1-more").is_none());
    assert!(rt.presented("music-shelf-1-expand").is_none());
}

#[test]
fn v7_music_home_error_never_shows_above_loaded_sections() {
    let mut loaded = stage_proof::base();
    loaded.media.music_home_error = Some("Stale error".into());
    let rt_loaded = settled(loaded, (1920.0, 1080.0), 1.0);
    assert!(
        rt_loaded.presented("music-home-partial-error").is_none(),
        "home error line must not show above loaded home sections"
    );

    let mut partial = stage_proof::base();
    partial.media.music_home_sections.clear();
    partial.media.music_home_error = Some("Couldn’t load Spotify Home.".into());
    let rt_partial = settled(partial, (1920.0, 1080.0), 1.0);
    assert!(
        rt_partial.presented("music-home-partial-error").is_some(),
        "partial error still shows when sections are empty alongside recent/library"
    );
}
