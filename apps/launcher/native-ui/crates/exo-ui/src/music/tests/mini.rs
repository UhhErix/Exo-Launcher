use super::*;

#[test]
fn mini_player_stays_visible_when_capture_or_library_menu_opens() {
    for capture in [true, false] {
        let mut state = AppState::default();
        state.room = Room::Library;
        state.media.playback = Some(exo_rpc::MusicPlayback {
            status: "playing".into(),
            title: "Track".into(),
            artist: "Artist".into(),
            ..Default::default()
        });
        if capture {
            state.open_context_menu(crate::state::ContextMenuTarget::CaptureButton, 1740.0, 30.0);
        } else {
            state.library_more_open = true;
        }

        assert!(mini_player(&state, 1.0, 416.0).is_some());

        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.find("music-mini-player").is_some());
        let glass_draws = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR)
            .count();
        assert!(
            glass_draws <= 10,
            "mini-player with a menu open: {glass_draws} Liquid Glass draws, bound 10"
        );
    }
}

#[test]
fn mini_player_seek_rail_stays_visible_and_thumb_and_times_reveal_on_hover() {
    let mut state = AppState::default();
    state.room = Room::Library;
    state.media.music_volume = 0.5;
    state.media.playback = Some(exo_rpc::MusicPlayback {
        status: "playing".into(),
        title: "Track".into(),
        artist: "Artist".into(),
        position_ms: Some(60_000),
        duration_ms: Some(240_000),
        can_seek: true,
        can_play: true,
        can_pause: true,
        ..Default::default()
    });
    let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    let settle = |rt: &mut Runtime<AppState>| {
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
    };
    settle(&mut rt);

    let (seek, _) = rt.presented("mini-seek").expect("mini seek");
    assert!((seek[3] - MINI_SEEK_HIT).abs() < 0.05, "seek h={}", seek[3]);
    let rail = rt.presented("mini-seek/bar").unwrap();
    assert_eq!(rail.1, 1.0);
    let x = rail.0[0] + rail.0[2] * 0.75;
    for key in ["mini-elapsed", "mini-remaining"] {
        assert_eq!(rt.presented(key).unwrap().1, 0.0);
    }
    assert_eq!(rt.presented("mini-seek/thumb").expect("seek thumb").1, 0.0);
    assert!((rt.presented("mini-seek/bar").expect("seek bar").0[3] - MINI_SEEK_TRACK).abs() < 0.05);
    let title_before = rt.presented("mini-open-music").expect("title").0;
    assert!(
        title_before[0] + title_before[2] <= seek[0] + 0.1,
        "mini-seek {seek:?} overlapped mini-open-music {title_before:?}"
    );

    let y = seek[1] + seek[3] * 0.5;
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert!((rt.presented("mini-seek/thumb").expect("seek thumb").1 - 1.0).abs() < 1e-3);
    assert!((rt.presented("mini-seek/bar").unwrap().1 - 1.0).abs() < 1e-3);
    assert_eq!(
        rt.presented("mini-open-music").expect("title").0,
        title_before
    );
    assert_eq!(rt.presented("mini-seek").expect("mini seek").0, seek);

    for key in ["mini-elapsed", "mini-remaining"] {
        assert!(rt.presented(key).unwrap().1 > 0.99);
    }
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    settle(&mut rt);
    let pos = rt
        .state
        .media
        .playback
        .as_ref()
        .and_then(|p| p.position_ms)
        .expect("position");
    assert!((pos - 180_000).abs() <= 1_000, "seeked to {pos}");

    let tx = title_before[0] + 10.0;
    let ty = title_before[1] + title_before[3] - 2.0;
    rt.pointer_move(tx, ty);
    rt.pointer_down(tx, ty);
    rt.pointer_up(tx, ty);
    rt.frame(2.0);
    assert_eq!(rt.state.room, Room::Music);
    let pos_after_title_click = rt
        .state
        .media
        .playback
        .as_ref()
        .and_then(|p| p.position_ms)
        .expect("position after title click");
    assert_eq!(pos_after_title_click, pos);
}

#[test]
fn top_bar_mini_player_layout_steps_and_non_overlap_across_widths() {
    let mut seen = Vec::new();

    for (vw, vh) in [
        (840.0_f32, 720.0_f32),
        (1020.0, 720.0),
        (1100.0, 720.0),
        (1180.0, 800.0),
        (1280.0, 720.0),
        (1440.0, 900.0),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3440.0, 1440.0),
    ] {
        let mut state = sample_playing_state();
        let track = state.media.playback.as_mut().unwrap();
        track.title = "Silver Path".into();
        track.artist = "Ember Foundry".into();
        state.media.music_track_uri = "spotify:track:demo".into();
        let mut rt = exo_kit::proof::Proof::runtime(state, shell::view, (vw, vh), 1.0);
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0);

        let (search, _) = rt.presented("titlebar-left").expect("left cluster");
        let (nav, _) = rt.presented("nav-capsule").expect("nav-capsule");
        let (mini, _) = rt
            .presented("music-mini-player")
            .expect("music-mini-player");
        let (tools, _) = rt.presented("titlebar-tools").expect("titlebar-tools");

        let nav_center = nav[0] + nav[2] * 0.5;
        assert!(
            (nav_center - rt.viewport().0 * 0.5).abs() < 1.5,
            "nav not centered at {vw}: center={nav_center}"
        );

        let capsules = [
            ("search", search),
            ("nav", nav),
            ("mini", mini),
            ("tools", tools),
        ];
        for i in 0..capsules.len() {
            for j in (i + 1)..capsules.len() {
                assert!(
                    !rects_intersect(capsules[i].1, capsules[j].1),
                    "capsules {} {:?} and {} {:?} intersected at {vw}",
                    capsules[i].0,
                    capsules[i].1,
                    capsules[j].0,
                    capsules[j].1
                );
            }
        }
        assert!(
            mini[0] >= search[0] + search[2] + 7.5,
            "mini too close to search at {vw}: search={search:?} mini={mini:?}"
        );
        assert!(
            mini[0] + mini[2] <= nav[0] - 7.5,
            "mini too close to nav at {vw}: mini={mini:?} nav={nav:?}"
        );
        assert!((mini[3] - MINI_H).abs() < 0.5, "mini h={} at {vw}", mini[3]);
        assert!((mini[1] - 8.0).abs() < 0.5, "mini y={} at {vw}", mini[1]);
        assert!(rt.presented("mini-volume-slider").is_none(), "{vw}");
        assert!(rt.presented("mini-mute").is_none());
        assert!(rt.presented("mini-volume").is_some());
        let available = nav[0] - (search[0] + search[2]) - 2.0 * exo_kit::TOP_BAR_CAPSULE_GAP;
        let step = MiniStep::from_available(available);
        assert!((mini[2] - available.min(MINI_MAX_W)).abs() < 0.5);
        seen.push(step);
        if step == MiniStep::Full {
            let (title, _) = rt.presented("mini-title").expect("mini-title");
            let (artist, _) = rt.presented("mini-artist").expect("mini-artist");
            let (seek, _) = rt.presented("mini-seek").expect("mini-seek");
            let (prev, _) = rt.presented("mini-prev").expect("mini-prev");
            assert!(
                (title[0] - artist[0]).abs() <= 0.5
                    && artist[1] >= title[1] + title[3] - 0.5
                    && artist[1] + artist[3] <= mini[1] + MINI_H + 0.5,
                "title {title:?} and artist {artist:?} stack in the text column at {vw}"
            );
            assert!(artist[0] + artist[2] <= prev[0] - SPACE_8 + 0.5);
            let rail = rt.presented("mini-seek/bar").unwrap().0;
            if seek[3] >= 24.0 {
                let next = rt.presented("mini-next").unwrap().0;
                assert!(
                    next[0] + next[2] <= seek[0] && rail[2] >= 140.0,
                    "{vw}: {seek:?}"
                );
                if rail[2] < 200.0 {
                    assert!(rt.presented("mini-elapsed").is_none());
                    assert!(rt.presented("mini-like").is_none());
                }
                if vw >= 1920.0 {
                    for key in ["mini-title", "mini-artist"] {
                        let node = rt
                            .elements()
                            .into_iter()
                            .find(|e| e.key.as_deref() == Some(key))
                            .unwrap();
                        assert!(
                            !node.text_cut,
                            "{vw}: {:?} cut in {:?}",
                            node.text, node.rect
                        );
                    }
                    assert!(rt.presented("mini-like").is_some());
                    assert!(rt.presented("mini-elapsed").is_some());
                    assert!((200.0..=320.0).contains(&rail[2]));
                }
            } else {
                assert!(vw < 1280.0, "compact scrubber at {vw}");
                assert!(seek[3] >= 15.9);
                assert!(
                    (rail[0] - mini[0] - SPACE_8).abs() < 0.5
                        && (mini[0] + mini[2] - rail[0] - rail[2] - SPACE_8).abs() < 0.5,
                    "{vw}: {rail:?} across {mini:?}"
                );
                assert!(
                    rail[1] - artist[1] - artist[3] >= 1.95,
                    "{vw}: rail {rail:?} crosses artist {artist:?}"
                );
                assert!((mini[1] + mini[3] - rail[1] - rail[3] - 2.0).abs() < 0.5);
                let (x, y) = rt.find("mini-seek").unwrap();
                rt.pointer_move(x, y);
                for _ in 0..24 {
                    rt.frame(1.0 / 60.0);
                }
                assert!(rt.presented("mini-seek/bar").unwrap().1 > 0.99);
                rt.try_click("mini-next").unwrap();
                assert!(!rt.state.chrome.mini_dragging_seek);
            }
            assert!(rt.presented("mini-toggle").is_some());
            assert!(rt.presented("mini-next").is_some());
        } else if step == MiniStep::Medium {
            assert!(rt.presented("mini-title").is_none(), "no text at {vw}");
            assert!(rt.presented("mini-seek").is_none());
            assert!(rt.presented("mini-art").is_some());
            assert!(rt.presented("mini-prev").is_some());
            assert!(rt.presented("mini-toggle-medium").is_some());
            assert!(rt.presented("mini-next").is_some());
        } else {
            assert!(rt.presented("mini-open-music").is_some());
            assert!(rt.presented("mini-toggle-compact").is_some());
            assert!(rt.presented("mini-seek").is_none());
        }

        let glass_draws = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR)
            .count();
        assert!(
            glass_draws <= 9,
            "top bar glass budget exceeded at {vw}: {glass_draws}"
        );
        if (vw - 1280.0).abs() < 1.0 {
            assert_eq!(
                step,
                MiniStep::Full,
                "1280 fits the stacked track and artist"
            );
        }
        if (vw - 1920.0).abs() < 1.0 {
            assert_eq!(step, MiniStep::Full, "1920 shows the text");
        }
    }
    for want in [MiniStep::Full, MiniStep::Medium] {
        assert!(seen.contains(&want), "no width reached {want:?}: {seen:?}");
    }
}

#[test]
fn top_bar_mini_player_keeps_cover_and_play_when_narrow_and_hides_with_nothing_playing() {
    for vw in (1020..=1260).rev().step_by(20) {
        let vw = vw as f32;
        let mut rt = Runtime::new(
            sample_playing_state(),
            shell::view,
            (vw, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0);
        let (mini, _) = rt
            .presented("music-mini-player")
            .unwrap_or_else(|| panic!("the mini player stays at {vw}"));
        let (search, _) = rt.presented("search-capsule").expect("search");
        let (nav, _) = rt.presented("nav-capsule").expect("nav");
        assert!(
            !rects_intersect(search, mini),
            "search/mini overlap at {vw}"
        );
        assert!(!rects_intersect(mini, nav), "mini/nav overlap at {vw}");
        assert!(
            ["mini-toggle", "mini-toggle-medium", "mini-toggle-compact"]
                .iter()
                .any(|k| rt.presented(k).is_some()),
            "play or pause stays at {vw}"
        );
    }

    let mut idle = sample_playing_state();
    idle.media.playback = None;
    idle.media.music_recent.clear();
    idle.media.music_home_sections.clear();
    idle.media.music_library.clear();
    let mut rt_idle = Runtime::new(idle, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt_idle.frame(0.0);
    rt_idle.frame(1.0 / 60.0);
    rt_idle.settle_all();
    rt_idle.frame(1.0);
    assert!(
        rt_idle.presented("music-mini-player").is_none(),
        "empty player must not render top bar mini player capsule"
    );

    let mut disconnected = sample_playing_state();
    disconnected.media.playback = None;
    disconnected.media.music_room_state = MusicRoomState::Loading;
    let mut rt_disc = Runtime::new(
        disconnected,
        shell::view,
        (1920.0, 1080.0),
        Env::new(true, 1.0),
    );
    rt_disc.frame(0.0);
    rt_disc.frame(1.0 / 60.0);
    assert!(rt_disc.presented("music-mini-player").is_none());

    let mut rt_art = Runtime::new(
        sample_playing_state(),
        shell::view,
        (1920.0, 1080.0),
        Env::new(true, 1.0),
    );
    rt_art.frame(0.0);
    rt_art.frame(1.0 / 60.0);
    rt_art.settle_all();
    rt_art.frame(1.0);
    let (art_x, art_y) = rt_art.find("mini-art").expect("mini-art");
    rt_art.pointer_move(art_x, art_y);
    rt_art.pointer_down(art_x, art_y);
    rt_art.pointer_up(art_x, art_y);
    rt_art.frame(2.0);
    assert_eq!(rt_art.state.room, Room::Music);
}

#[test]
fn top_bar_mini_player_appears_only_when_track_is_loaded() {
    let mut s = sample_playing_state();
    s.room = Room::Music;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.playback = None;
    s.media.music_home_sections = vec![PlayerSection {
        title: "Quick Picks".into(),
        items: vec![PlayerCard {
            uri: "spotify:track:fallback-1".into(),
            title: "Fallback Track".into(),
            kind: "track".into(),
            ..Default::default()
        }],
        ..Default::default()
    }];
    s.switch_room(Room::Library);

    let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("music-mini-player").is_none(),
        "visiting Music and leaving with no loaded track must not show mini player capsule"
    );

    rt.update(|st, _| {
        st.apply_music_playback(Some(exo_rpc::MusicPlayback {
            status: "paused".into(),
            title: "Midnight City".into(),
            artist: "M83".into(),
            duration_ms: Some(243_000),
            position_ms: Some(45_000),
            can_play: true,
            can_pause: true,
            can_next: true,
            can_prev: true,
            can_seek: true,
            ..Default::default()
        }));
        st.on_music_playback_changed();
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("music-mini-player").is_some(),
        "loading a paused track must show the top bar mini player capsule"
    );
    assert!(
        rt.presented("mini-toggle").is_some(),
        "paused mini player must expose play control"
    );

    rt.update(|st, _| {
        st.apply_music_playback(None);
        st.on_music_playback_changed();
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("music-mini-player").is_none(),
        "clearing the track must hide the top bar mini player capsule"
    );

    rt.update(|st, _| {
        st.apply_music_playback(Some(exo_rpc::MusicPlayback {
            status: "none".into(),
            title: String::new(),
            ..Default::default()
        }));
        st.on_music_playback_changed();
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("music-mini-player").is_none(),
        "status=none playback must not show the top bar mini player capsule"
    );
}

#[test]
fn mini_player_carries_volume_and_stays_visible_under_palette() {
    for width in [1296.0_f32, 1920.0_f32] {
        let mut s = sample_playing_state();
        s.settings.reduce_motion = true;
        s.room = Room::Library;
        s.chrome.top_bar_width = width;

        let mut rt = Runtime::new(s, shell::view, (width, 900.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.presented("music-mini-player").is_some());
        let tree = rt.accessibility_tree();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Music volume")),
            "the bar capsule exposes volume at width={width}"
        );

        rt.update(|st, tx| st.open_palette(tx));
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        rt.frame(4.0 / 60.0);
        assert!(rt.presented("palette-input").is_some());
        assert!(
            rt.presented("music-mini-player").is_some(),
            "mini player must remain visible (dimmed) while Ctrl+K palette is open at width={width}"
        );

        rt.update(|st, _| {
            st.close_palette();
            st.switch_room(Room::Music);
        });
        rt.frame(5.0 / 60.0);
        rt.settle_all();
        rt.frame(6.0 / 60.0);
        assert!(
            rt.presented("music-mini-player").is_none(),
            "top bar mini player must hide while Music room is open at width={width}"
        );
        assert!(
            rt.presented("music-transport").is_some(),
            "Music room keeps its own dock at width={width}"
        );
    }
}

#[test]
fn dock_player_renders_single_line_title_and_dim_artist_truncating_artist_first() {
    let mut s = sample_playing_state();
    s.room = Room::Music;
    s.media.music_room_state = MusicRoomState::Running;
    s.settings.reduce_motion = true;
    if let Some(ref mut pb) = s.media.playback {
        pb.title = "Lotus Inn".into();
        pb.artist =
            "Why Don't We And An Extraordinarily Long Collaborator Name That Must Truncate".into();
    }
    let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let title_r = rect_of(&rt, "music-bar-title");
    let detail_r = rect_of(&rt, "music-bar-detail");
    let title_mid_y = title_r[1] + title_r[3] * 0.5;
    let detail_mid_y = detail_r[1] + detail_r[3] * 0.5;
    assert!(
        (title_mid_y - detail_mid_y).abs() <= 1.0,
        "dock title and artist must share one line: title={title_r:?} detail={detail_r:?}"
    );
    assert!(
        detail_r[0] >= title_r[0] + title_r[2] + MINI_TEXT_GAP - 1.0,
        "artist must sit right of title on the same line: title={title_r:?} detail={detail_r:?}"
    );
    let full_title_w = rune::text::measure("Lotus Inn", &[], type_control(), None).0;
    assert!(
        title_r[2] >= full_title_w,
        "title must stay untruncated while artist truncates first: title={title_r:?} full={full_title_w}"
    );

    rt.update(|st, _| {
            if let Some(ref mut pb) = st.media.playback {
                pb.title =
                    "An Extremely Long Song Title That Easily Fills The Entire Dock Player Capsule Width Even On Wide Monitors Without Leaving Space"
                        .into();
            }
        });
    rt.frame(2.0 / 60.0);
    rt.settle_all();
    rt.frame(3.0 / 60.0);
    assert!(
        rt.presented("music-bar-title").is_some() && rt.presented("music-bar-detail").is_none(),
        "artist must drop once title fills the available dock width"
    );
}

#[test]
fn exhaustive_music_09_mini_step_boundaries_and_monotonicity_a88d5e71() {
    let rank = |step: MiniStep| match step {
        MiniStep::Hidden => 0u8,
        MiniStep::Tiny => 1,
        MiniStep::Small => 2,
        MiniStep::Medium => 3,
        MiniStep::Full => 4,
    };
    assert_eq!(MiniStep::from_available(f32::NAN), MiniStep::Hidden);
    assert_eq!(MiniStep::from_available(-10.0), MiniStep::Hidden);
    assert_eq!(
        MiniStep::from_available(MINI_TINY_MIN_W - 0.01),
        MiniStep::Hidden
    );
    assert_eq!(MiniStep::from_available(MINI_TINY_MIN_W), MiniStep::Tiny);
    assert_eq!(
        MiniStep::from_available(MINI_SMALL_MIN_W - 0.01),
        MiniStep::Tiny
    );
    assert_eq!(MiniStep::from_available(MINI_SMALL_MIN_W), MiniStep::Small);
    assert_eq!(
        MiniStep::from_available(MINI_MEDIUM_MIN_W - 0.01),
        MiniStep::Small
    );
    assert_eq!(
        MiniStep::from_available(MINI_MEDIUM_MIN_W),
        MiniStep::Medium
    );
    assert_eq!(
        MiniStep::from_available(MINI_FULL_MIN_W - 0.01),
        MiniStep::Medium
    );
    assert_eq!(MiniStep::from_available(MINI_FULL_MIN_W), MiniStep::Full);
    assert_eq!(MiniStep::from_available(f32::INFINITY), MiniStep::Full);
    let mut prev = 0u8;
    for w in 0..=1000 {
        let cur = rank(MiniStep::from_available(w as f32));
        assert!(cur >= prev, "a88d5e71 MiniStep must be monotonic at w={w}");
        prev = cur;
    }
}
