use super::*;

#[test]
fn immersive_lyrics_keep_the_current_line_forty_percent_down_at_every_size() {
    assert!((exo_kit::lyric_sung().a - 0.36).abs() < 0.005);
    assert!((exo_kit::lyric_ahead().a - 0.52).abs() < 0.005);
    for (w, h) in [
        (1280.0_f32, 720.0_f32),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3840.0, 2160.0),
    ] {
        for playing in [false, true] {
            let mut s = sample_playing_state();
            s.room = Room::Music;
            s.media.music_immersion = true;
            s.media.music_track_uri = "spotify:track:imm-1".into();
            s.media.music_lyrics_uri = "spotify:track:imm-1".into();
            s.media.music_lyrics_synced = true;
            s.media.music_lyrics_lines = (0..26)
                .map(|i| exo_rpc::LyricsLine {
                    start: (i as f64) * 4000.0,
                    text: format!("Lyric line number {i} with words"),
                    ..Default::default()
                })
                .collect();
            if let Some(ref mut pb) = s.media.playback {
                pb.status = if playing { "playing" } else { "paused" }.into();
                pb.position_ms = Some(58_000);
            }
            s.media.music_clock_s = 0.0;
            s.media.music_playback_anchor_s = 0.0;
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            if playing {
                rt.update(|st, tx| {
                    st.music_tick_with_tx(0.1, Some(tx));
                });
            }
            for i in 2..=90 {
                rt.frame(i as f64 / 60.0);
            }
            rt.settle_all();
            rt.frame(2.0);
            let vp = rect_of(&rt, "music-immersion-lyrics");
            let line = rect_of(&rt, "music-lyric-14");
            let clear = rt.state.media.music_lyrics_viewport_rect.get();
            let dock = rect_of(&rt, "music-immersion-dock");
            assert!(clear[1] + clear[3] <= dock[1] && vp[1] + vp[3] >= dock[1] + dock[3] - 1.0);
            let ratio = (line[1] + line[3] * 0.5 - vp[1]) / clear[3];
            assert!(
                (0.34..=0.46).contains(&ratio),
                "{w}x{h} playing={playing}: the current line sits {ratio:.3} down the viewport: vp={vp:?} line={line:?}"
            );
            assert!(
                line[1] >= vp[1] && line[1] + line[3] <= dock[1],
                "{w}x{h}: the current line leaves the viewport: {line:?} {vp:?}"
            );
        }
    }
}

#[test]
fn immersion_keeps_lyrics_and_queue_reachable_without_lyrics() {
    let mut state = stage_proof::base();
    state.media.music_immersion = true;
    state.media.music_lyrics_lines.clear();
    state.media.music_lyrics_loading = false;
    let mut rt = settled(state, (1920.0, 1080.0), 1.0);
    assert!(rt.presented("music-lyrics-empty").is_some());
    assert!(rt.presented("music-immersion-tab-lyrics").is_some());
    rt.try_click("music-immersion-tab-queue").unwrap();
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("music-immersion-drawer").is_some());
    rt.try_click("music-immersion-tab-lyrics").unwrap();
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("music-lyrics-empty").is_some());
}

#[test]
fn immersion_view_renders_living_eq_karaoke_and_zero_backdrop_blur() {
    use exo_rpc::{LyricsLine, LyricsWord, MusicPlayback};
    use rune::render::KIND_BACKDROP_BLUR;

    let mut state = AppState::default();
    state.room = Room::Music;
    state.media.music_room_state = MusicRoomState::Running;
    state.media.music_immersion = true;
    state.media.music_track_uri = "am:songs:1".into();
    state.media.music_player_title = Some("Starlight".into());
    state.media.music_clock_s = 1.5;
    state.media.music_playback_anchor_s = 0.0;
    state.media.playback = Some(MusicPlayback {
        title: "Starlight".into(),
        artist: "Muse".into(),
        status: "playing".into(),
        position_ms: Some(2500),
        duration_ms: Some(240_000),
        can_seek: true,
        can_play: true,
        can_pause: true,
        ..Default::default()
    });
    state.media.music_lyrics_synced = true;
    state.media.music_lyrics_lines = vec![
        LyricsLine {
            start: 1000.0,
            text: "Far away".into(),
            words: vec![
                LyricsWord {
                    start: 1000.0,
                    end: 2000.0,
                    text: "Far".into(),
                    bg: false,
                },
                LyricsWord {
                    start: 2000.0,
                    end: 3500.0,
                    text: "away".into(),
                    bg: false,
                },
            ],
            agent: None,
        },
        LyricsLine {
            start: 6000.0,
            text: "This ship is taking me".into(),
            words: vec![],
            agent: None,
        },
    ];

    let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    assert!(rt.presented("music-immersion-room").is_some());
    assert!(
        rt.presented("music-immerse-bg-bloom").is_none(),
        "level visual must stay hidden when no real audio level has arrived"
    );
    assert!(rt.presented("music-immersion-controls").is_some());
    assert!(rt.presented("music-lyric-0").is_some());

    let glass_count = rt
        .instances
        .iter()
        .filter(|i| i.params[1] == KIND_BACKDROP_BLUR)
        .count();
    assert_eq!(
        glass_count, 0,
        "expected pure AMOLED with zero backdrop blur in immersive mode, got {glass_count}"
    );
}

#[test]
fn immersion_view_never_clips_buttons_or_lyrics_at_720p_and_1080p() {
    use exo_rpc::{LyricsLine, MusicPlayback};

    for (w, h) in [(1280.0f32, 720.0f32), (1920.0f32, 1080.0f32)] {
        let mut state = AppState::default();
        state.room = Room::Music;
        state.media.music_service = MusicService::YouTube;
        state.media.music_room_state = MusicRoomState::Running;
        state.media.music_immersion = true;
        state.media.music_can_shuffle = true;
        state.media.music_can_repeat = true;
        state.media.music_track_uri = "yt:video:abc123".into();
        state.media.music_player_title = Some("A Very Long Immersive Track Title".into());
        state.media.playback = Some(MusicPlayback {
            title: "A Very Long Immersive Track Title".into(),
            artist: "Artist Name".into(),
            status: "playing".into(),
            position_ms: Some(15_000),
            duration_ms: Some(210_000),
            can_seek: true,
            can_play: true,
            can_pause: true,
            can_prev: true,
            can_next: true,
            ..Default::default()
        });
        state.media.music_lyrics_synced = true;
        state.media.music_lyrics_lines = (0..18)
                .map(|i| LyricsLine {
                    start: (i as f64) * 4000.0,
                    text: format!(
                        "Line {i}: This is a longer lyric line that wraps cleanly inside the lyrics column without clipping"
                    ),
                    words: vec![],
                    agent: None,
                })
                .collect();

        let mut rt = Runtime::new(state, shell::view, (w, h), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0);
        let (w, h) = rt.viewport();

        let (dock, _) = rt
            .presented("music-immersion-dock")
            .expect("transport dock");
        let (controls, _) = rt
            .presented("music-immersion-controls")
            .expect("controls row");
        let (volume, _) = rt
            .presented("music-immersion-volume")
            .expect("volume group");
        let (lyrics, _) = rt
            .presented("music-immersion-lyrics")
            .expect("lyrics viewport");

        assert!(
            dock[0] >= 0.0
                && dock[0] + dock[2] <= w + 0.5
                && dock[1] >= 0.0
                && dock[1] + dock[3] <= h + 0.5,
            "{w}x{h}: transport dock clipped outside viewport: {dock:?}"
        );
        assert!(
            controls[0] >= dock[0] - 0.5
                && controls[0] + controls[2] <= dock[0] + dock[2] + 0.5
                && controls[1] >= dock[1] - 0.5
                && controls[1] + controls[3] <= dock[1] + dock[3] + 0.5,
            "{w}x{h}: controls row clipped outside dock: controls={controls:?} dock={dock:?}"
        );
        assert!(
            volume[0] >= controls[0] - 0.5
                && volume[0] + volume[2] <= controls[0] + controls[2] + 0.5
                && volume[1] >= controls[1] - 0.5
                && volume[1] + volume[3] <= controls[1] + controls[3] + 0.5,
            "{w}x{h}: volume group clipped outside controls row: volume={volume:?} controls={controls:?}"
        );
        assert!(
            lyrics[0] >= 0.0
                && lyrics[0] + lyrics[2] <= w + 0.5
                && lyrics[1] >= TOP_BAR_ROOM_INSET - 0.5
                && (lyrics[1] + lyrics[3] - h).abs() <= 1.0
                && lyrics[3] >= h * 0.3,
            "{w}x{h}: lyrics viewport mis-sized or clipped: lyrics={lyrics:?} dock={dock:?}"
        );

        for key in [
            "music-immersion-like",
            "music-immersion-dislike",
            "music-immersion-more",
            "music-immersion-close",
        ] {
            let (r, _) = rt
                .presented(key)
                .unwrap_or_else(|| panic!("{w}x{h}: missing {key}"));
            assert!(
                r[0] >= 0.0
                    && r[0] + r[2] <= w + 0.5
                    && r[1] >= TOP_BAR_ROOM_INSET - 0.5
                    && r[1] + r[3] <= dock[1] + 0.5,
                "{w}x{h}: {key} leaves the stage: {r:?} dock={dock:?}"
            );
        }
        let button_keys = [
            "music-immersion-shuffle",
            "music-immersion-prev",
            "music-immersion-toggle",
            "music-immersion-next",
            "music-immersion-repeat",
            "music-immersion-mute",
        ];
        let mut rects = Vec::new();
        for key in button_keys {
            let (r, _) = rt
                .presented(key)
                .unwrap_or_else(|| panic!("{w}x{h}: missing button {key}"));
            assert!(
                r[0] >= controls[0] - 0.5
                    && r[0] + r[2] <= controls[0] + controls[2] + 0.5
                    && r[1] >= controls[1] - 0.5
                    && r[1] + r[3] <= controls[1] + controls[3] + 0.5,
                "{w}x{h}: button {key} clipped outside controls pill: btn={r:?} pill={controls:?}"
            );
            rects.push((key, r));
        }
        for pair in rects.windows(2) {
            let (k0, r0) = pair[0];
            let (k1, r1) = pair[1];
            assert!(
                r0[0] + r0[2] <= r1[0] + 0.5,
                "{w}x{h}: buttons overlap: {k0}={r0:?} vs {k1}={r1:?}"
            );
        }

        let (lyric0, _) = rt.presented("music-lyric-0").expect("music-lyric-0");
        assert!(
            lyric0[0] >= lyrics[0] - 0.5 && lyric0[0] + lyric0[2] <= lyrics[0] + lyrics[2] + 0.5,
            "{w}x{h}: lyric row clipped horizontally: row={lyric0:?} viewport={lyrics:?}"
        );
    }
}

#[test]
fn immersion_focus_matched_flight_and_zero_idle_redraws() {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.chrome.window_focused = true;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_track_uri = "spotify:track:starlight".into();
    s.media.music_player_title = Some("Starlight".into());
    s.media.music_panel = Some(MusicPanel::NowPlaying);
    s.media.music_playback_anchor_s = 0.0;
    s.media.playback = Some(exo_rpc::MusicPlayback {
        title: "Starlight".into(),
        artist: "Muse".into(),
        status: "playing".into(),
        position_ms: Some(30_000),
        duration_ms: Some(240_000),
        can_seek: true,
        can_play: true,
        can_pause: true,
        ..Default::default()
    });

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.on_key = Some(handle_key);
    rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut Tx| st.music_tick_with_tx(now, Some(tx)));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let commits_before = rt.stats.commits;
    rt.frame(2.0);
    assert_eq!(
        rt.stats.commits, commits_before,
        "NowPlaying playback progress tick must not rebuild the view"
    );
    assert!(
        rt.wake_deadline().is_none(),
        "Music room without live seek bar or synced lyrics must stay idle during playback"
    );

    let (ix, iy) = rt
        .find("music-bar-art")
        .expect("the dock art opens the player");
    rt.pointer_down(ix, iy);
    rt.pointer_up(ix, iy);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.media.music_immersion);
    assert!(
        !rt.matched_handovers().is_empty(),
        "expected shared-element matched handover for music cover art"
    );
    let elems = rt.elements();
    assert!(
        elems.iter().all(|e| e.blur == 0.0),
        "immersion view must not use blur(64) that disables partial redraw"
    );
    let close_el = elems
        .iter()
        .find(|e| e.key.as_deref() == Some("music-immersion-close"))
        .expect("music-immersion-close");
    assert!(
        close_el.focused,
        "immersion open should move focus into immersion"
    );

    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let before_pos = rt.state.media.music_live_pos_text.get();
    let before_fill = rt.state.media.music_live_imm_fill.get();
    let commits_imm = rt.stats.commits;
    rt.frame(2.0);
    assert_eq!(
        rt.stats.commits, commits_imm,
        "immersion playback progress tick must update live bindings without rebuilding the view"
    );
    assert_ne!(rt.state.media.music_live_pos_text.get(), before_pos);
    assert!(rt.state.media.music_live_imm_fill.get()[2] > before_fill[2]);
    assert!(rt.wake_deadline().is_some());

    rt.state.chrome.window_focused = false;
    let commits_unfocused = rt.stats.commits;
    rt.frame(1.0);
    assert_eq!(
        rt.stats.commits, commits_unfocused,
        "unfocused immersion must not rebuild the view"
    );
    assert!(
        rt.wake_deadline().is_none(),
        "unfocused immersion must not schedule wakes"
    );

    rt.state.chrome.window_focused = true;
    if let Some(ref mut pb) = rt.state.media.playback {
        pb.status = "paused".into();
    }
    let commits_paused = rt.stats.commits;
    rt.frame(1.0);
    assert_eq!(
        rt.stats.commits, commits_paused,
        "paused immersion must not rebuild the view"
    );
    assert!(
        rt.wake_deadline().is_none(),
        "paused immersion must not schedule wakes"
    );

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.media.music_immersion);
    let trigger_el = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("music-bar-art"))
        .expect("the dock art");
    assert!(
        trigger_el.focused,
        "closing immersion should restore focus to its trigger"
    );
}

#[test]
fn immersion_interactions_up_next_auto_fade_and_drawer_escape() {
    use exo_rpc::{MusicPlayback, PlayerArtist, PlayerTrack, PlayerViewData};

    let mut state = AppState::default();
    state.room = Room::Music;
    state.media.music_service = MusicService::Spotify;
    state.media.music_room_state = MusicRoomState::Running;
    state.media.music_immersion = true;
    state.media.music_track_uri = "spotify:track:t1".into();
    state.media.music_volume = 0.50;
    state.media.music_volume_known = true;
    state.media.music_clock_s = 1.0;
    state.media.music_immersion_last_activity_s.set(1.0);
    state.media.playback = Some(MusicPlayback {
        title: "Midnight City".into(),
        artist: "M83".into(),
        album: "Hurry Up, We're Dreaming".into(),
        status: "playing".into(),
        position_ms: Some(20_000),
        duration_ms: Some(243_000),
        can_seek: true,
        can_play: true,
        can_pause: true,
        ..Default::default()
    });
    state.media.music_queue_data = Some(PlayerViewData {
        queued: vec![
            PlayerTrack {
                uri: "spotify:track:q1".into(),
                uid: "u1".into(),
                title: "Let It Happen".into(),
                artists: vec![PlayerArtist {
                    name: "Tame Impala".into(),
                    uri: String::new(),
                }],
                ..Default::default()
            },
            PlayerTrack {
                uri: "spotify:track:q2".into(),
                uid: "u2".into(),
                title: "Instant Crush".into(),
                artists: vec![PlayerArtist {
                    name: "Daft Punk".into(),
                    uri: String::new(),
                }],
                ..Default::default()
            },
            PlayerTrack {
                uri: "spotify:track:q3".into(),
                uid: "u3".into(),
                title: "Resonance".into(),
                artists: vec![PlayerArtist {
                    name: "HOME".into(),
                    uri: String::new(),
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    });

    let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.on_key = Some(handle_key);
    rt.frame(1.0);
    rt.settle_all();
    rt.frame(1.1);

    assert!(rt.presented("music-lyrics-empty").is_some());
    assert!(rt.presented("music-immersion-tab-queue").is_some());
    assert!(rt.presented("music-immersion-tab-lyrics").is_some());
    assert!(rt.presented("music-immersion-devices").is_some());

    let redraw = rt.state.music_tick(6.0);
    assert!(!redraw, "controls fade must be live-only with zero redraw");
    assert!(rt.state.media.music_immersion_chrome_faded.get());
    assert_eq!(rt.state.media.music_live_imm_chrome_opacity.get(), 0.0);

    rt.check_live_only(false);
    let commits_before_move = rt.stats.commits;
    rt.pointer_move(400.0, 400.0);
    rt.frame(6.05);
    assert!(!rt.state.media.music_immersion_chrome_faded.get());
    assert_eq!(rt.state.media.music_live_imm_chrome_opacity.get(), 1.0);
    assert_eq!(
        rt.stats.commits, commits_before_move,
        "waking faded controls on pointer move must take zero commits"
    );

    let before_pos = rt.state.media.current_position_ms().unwrap();
    rt.key(KeyEvent {
        key: Key::Right,
        mods: rune::Mods::default(),
    });
    rt.frame(6.06);
    let after_right = rt.state.media.current_position_ms().unwrap();
    assert!((after_right - (before_pos + 5000.0)).abs() < 200.0);

    rt.key(KeyEvent {
        key: Key::Left,
        mods: rune::Mods::default(),
    });
    rt.frame(6.07);
    let after_left = rt.state.media.current_position_ms().unwrap();
    assert!((after_left - before_pos).abs() < 200.0);

    rt.key(KeyEvent {
        key: Key::Up,
        mods: rune::Mods::default(),
    });
    rt.frame(6.08);
    assert!((rt.state.media.music_volume - 0.55).abs() < 0.01);

    rt.key(KeyEvent {
        key: Key::Down,
        mods: rune::Mods::default(),
    });
    rt.frame(6.09);
    assert!((rt.state.media.music_volume - 0.50).abs() < 0.01);

    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: rune::Mods::default(),
    });
    rt.frame(6.10);
    assert!(!rt.state.media.playback.as_ref().unwrap().is_playing());

    let (art_x, art_y) = rt
        .find("music-immerse-art-spotify:track:t1")
        .expect("cover art");
    for _ in 0..2 {
        rt.pointer_move(art_x, art_y);
        rt.pointer_down(art_x, art_y);
        rt.frame(1.0 / 120.0);
        rt.pointer_up(art_x, art_y);
        rt.frame(1.0 / 120.0);
    }
    assert!(
        rt.state.media.music_fullscreen,
        "double press on immersive cover should enter fullscreen"
    );
    rt.update(exit_music_fullscreen);
    rt.frame(1.0 / 60.0);

    rt.update(|st, _| {
        st.media.music_lyrics_lines = vec![exo_rpc::LyricsLine {
            start: 0.0,
            text: "A line".into(),
            words: vec![],
            agent: None,
        }];
    });
    rt.frame(6.20);
    assert!(rt.presented("music-immersion-lyrics").is_some());
    assert!(rt.presented("music-immersion-up-next").is_none());
    assert!(rt.presented("music-immersion-next-1").is_none());
    let (qx, qy) = rt.find("music-immersion-tab-queue").expect("up next tab");
    rt.pointer_move(qx, qy);
    rt.pointer_down(qx, qy);
    rt.pointer_up(qx, qy);
    rt.frame(6.30);
    assert_eq!(
        rt.state.media.music_immersion_drawer,
        Some(MusicPanel::Queue)
    );
    assert!(rt.presented("music-immersion-drawer").is_some());

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(6.35);
    assert_eq!(rt.state.media.music_immersion_drawer, None);
    assert!(rt.state.media.music_immersion);

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(6.40);
    assert!(!rt.state.media.music_immersion);
}

#[test]
fn music_immersion_lyrics_scroll_smoothly_near_forty_percent_from_top() {
    let mut s = sample_playing_state();
    s.room = Room::Music;
    s.media.music_immersion = true;
    s.media.music_track_uri = "spotify:track:imm-1".into();
    s.media.music_lyrics_uri = "spotify:track:imm-1".into();
    s.media.music_lyrics_synced = true;
    s.media.music_lyrics_lines = (0..26)
        .map(|i| exo_rpc::LyricsLine {
            start: (i as f64) * 4000.0,
            text: format!("Lyric line number {i} with enough words to measure clearly"),
            ..Default::default()
        })
        .collect();
    if let Some(ref mut pb) = s.media.playback {
        pb.status = "playing".into();
        pb.position_ms = Some(58_000);
    }
    s.media.music_clock_s = 0.0;
    s.media.music_playback_anchor_s = 0.0;

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    rt.update(|st, tx| {
        st.music_tick_with_tx(0.1, Some(tx));
    });
    for i in 2..=90 {
        rt.frame(i as f64 / 60.0);
    }
    rt.settle_all();
    rt.frame(2.0);

    let (vp, _) = rt
        .presented("music-immersion-lyrics")
        .expect("music-immersion-lyrics");
    let (active_rect, _) = rt.presented("music-lyric-14").expect("music-lyric-14");
    let clear = rt.state.media.music_lyrics_viewport_rect.get();
    let active_mid_ratio = ((active_rect[1] + active_rect[3] * 0.5) - vp[1]) / clear[3];
    assert!(
        (0.25..=0.55).contains(&active_mid_ratio),
        "active lyric must sit near ~40% from top of viewport, not bottom edge; got ratio={active_mid_ratio:.3}, vp={vp:?}, active={active_rect:?}"
    );
}

#[test]
fn music_immersion_five_seconds_playback_has_zero_per_frame_commits() {
    let mut s = sample_playing_state();
    s.room = Room::Music;
    s.media.music_immersion = true;
    s.media.music_track_uri = "spotify:track:imm-cpu".into();
    s.media.music_lyrics_uri = "spotify:track:imm-cpu".into();
    s.media.music_lyrics_synced = true;
    s.media.music_lyrics_lines = vec![
        exo_rpc::LyricsLine {
            start: 500.0,
            text: "Starlight I will be chasing a starlight tonight".into(),
            words: vec![
                exo_rpc::LyricsWord {
                    start: 500.0,
                    end: 1400.0,
                    text: "Starlight".into(),
                    bg: false,
                },
                exo_rpc::LyricsWord {
                    start: 1400.0,
                    end: 2100.0,
                    text: "I".into(),
                    bg: false,
                },
                exo_rpc::LyricsWord {
                    start: 2100.0,
                    end: 2900.0,
                    text: "will".into(),
                    bg: false,
                },
                exo_rpc::LyricsWord {
                    start: 2900.0,
                    end: 3700.0,
                    text: "be".into(),
                    bg: false,
                },
                exo_rpc::LyricsWord {
                    start: 3700.0,
                    end: 4800.0,
                    text: "chasing".into(),
                    bg: false,
                },
                exo_rpc::LyricsWord {
                    start: 4800.0,
                    end: 5600.0,
                    text: "a".into(),
                    bg: false,
                },
                exo_rpc::LyricsWord {
                    start: 5600.0,
                    end: 6500.0,
                    text: "starlight".into(),
                    bg: false,
                },
                exo_rpc::LyricsWord {
                    start: 6500.0,
                    end: 7500.0,
                    text: "tonight".into(),
                    bg: false,
                },
            ],
            agent: None,
        },
        exo_rpc::LyricsLine {
            start: 9000.0,
            text: "Next verse starts well after five seconds".into(),
            words: vec![],
            agent: None,
        },
    ];
    if let Some(ref mut pb) = s.media.playback {
        pb.status = "playing".into();
        pb.position_ms = Some(1000);
        pb.duration_ms = Some(240_000);
    }
    s.media.music_clock_s = 0.0;
    s.media.music_playback_anchor_s = 0.0;

    let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.poll =
        Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.music_tick_with_tx(now, Some(tx)));
    rt.frame(0.0);
    rt.settle_all();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }

    let commits_before = rt.stats.commits;
    let word4_before = rt.state.media.music_live_word_colors[4].get();
    let wall = std::time::Instant::now();
    for _ in 1..=300 {
        rt.frame(1.0 / 60.0);
    }
    let elapsed_ms = wall.elapsed().as_secs_f64() * 1000.0;
    let commits_delta = rt.stats.commits.saturating_sub(commits_before);
    let word4_after = rt.state.media.music_live_word_colors[4].get();
    eprintln!("MUSIC_IMMERSION_5S commits={commits_delta} frames=300 wall_ms={elapsed_ms:.2}");
    assert_eq!(
        commits_delta, 0,
        "5s of immersive playback with karaoke words and audio levels must perform zero view commits"
    );
    assert_ne!(
        word4_before, word4_after,
        "live word color channel must still animate karaoke progress without committing views"
    );
}

#[test]
fn music_immersion_steady_playback_skips_redundant_live_dirtying() {
    let mut s = sample_playing_state();
    s.room = Room::Music;
    s.media.music_immersion = true;
    s.media.music_clock_s = 10.0;
    s.media.music_playback_anchor_s = 10.0;
    s.media.music_immersion_last_activity_s.set(-20.0);
    s.media.music_immersion_chrome_faded.set(true);
    s.media.music_live_imm_chrome_opacity.set(0.0);
    s.media.music_live_pos_text.set("0:05");
    s.media.music_live_rem_text.set("-3:55");

    let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.5));
    rt.poll = Some(crate::poll_state);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let before_pos = rt.state.media.music_live_pos_text.get();
    let before_fill = rt.state.media.music_live_imm_fill.get();
    for _ in 0..10 {
        rt.frame(0.15);
    }
    assert_eq!(
        rt.state.media.music_live_pos_text.get(),
        before_pos,
        "faded immersion chrome must not dirty hidden progress clock text"
    );
    assert_eq!(
        rt.state.media.music_live_imm_fill.get(),
        before_fill,
        "faded immersion chrome must not dirty hidden seek bar geometry"
    );

    rt.state.wake_immersion_controls(None);
    assert!(
        !rt.state.media.music_immersion_chrome_faded.get(),
        "waking immersion controls must clear faded state"
    );
    assert_ne!(
        rt.state.media.music_live_pos_text.get(),
        before_pos,
        "waking immersion controls must immediately refresh progress clock text"
    );
}

#[test]
fn full_player_wash_is_visible_behind_art_fades_to_black_and_keeps_contrast() {
    let mut proof = exo_kit::proof::Proof::new();
    for (art_idx, expect_visible) in [(0_usize, true), (90, true)] {
        let mut state = stage_proof::base();
        state.media.music_immersion = true;
        state.media.music_lyrics_uri = state.media.music_track_uri.clone();
        let url = stage_proof::art_url(art_idx);
        state.media.music_player_image = Some(url.clone());
        if let Some(pb) = state.media.playback.as_mut() {
            pb.artwork_url = Some(url);
        }
        let mut rt = exo_kit::proof::Proof::runtime(state, shell::view, (1920.0, 1080.0), 1.0);
        exo_kit::proof::settle(&mut rt);
        let shot = proof.render(&mut rt, (1920, 1080));
        let art = rect_of(&rt, "music-immerse-art-spotify:track:3");
        let meta = rect_of(&rt, "music-immersion-meta");

        let k = rt.env().scale;
        let art_side_x = ((art[0] - 28.0).max(40.0) * k) as u32;
        let art_side_y = ((art[1] + art[3] * 0.35) * k) as u32;
        let left_px = exo_kit::proof::pixel(&shot, 1920, art_side_x, art_side_y);
        let right_px = exo_kit::proof::pixel(&shot, 1920, 1860, art_side_y);
        let left_peak = left_px[0].max(left_px[1]).max(left_px[2]);
        let right_peak = right_px[0].max(right_px[1]).max(right_px[2]);
        let bg_srgb = (rune::color::srgb_encode(BG.r) * 255.0).round() as u8;
        if expect_visible {
            assert!(
                left_peak >= bg_srgb + 20 && left_peak > right_peak + 14,
                "art {art_idx}: wash must be visible behind art and fade toward right edge: left={left_px:?} right={right_px:?}"
            );
        }
        assert!(
            right_peak <= bg_srgb + 2,
            "art {art_idx}: right edge must fade to room ground ({bg_srgb}): {right_px:?}"
        );

        let body_alpha = fg_on_art_body().a;
        let sample_y = ((meta[1] - 4.0).max(art[1] + art[3] + 4.0) * k) as u32;
        for step in 0..8 {
            let x = ((meta[0] + meta[2] * (step as f32 / 8.0)) * k) as u32;
            let px = exo_kit::proof::pixel(&shot, 1920, x, sample_y);
            let bg = [px[0], px[1], px[2]];
            let title_c = exo_kit::proof::contrast([255, 255, 255], bg);
            let sub_c = exo_kit::proof::contrast(
                exo_kit::proof::srgb_over([255, 255, 255], body_alpha, bg),
                bg,
            );
            assert!(
                title_c >= 4.5 && sub_c >= 4.5,
                "art {art_idx} at ({x},{sample_y}) bg={bg:?}: title={title_c:.2} sub={sub_c:.2}"
            );
        }
    }
}

#[test]
fn v6_music_full_player_sound_and_queue_use_kit_controls_and_zero_grey_fills() {
    let mut imm = stage_proof::base();
    imm.media.music_immersion = true;
    imm.media.music_player_image = None;
    if let Some(ref mut pb) = imm.media.playback {
        pb.artwork_url = None;
    }
    let rt = settled(imm, (2560.0, 1440.0), 1.0);
    let close = rect_of(&rt, "music-immersion-close");
    assert!(
        (close[0] - room_gutter(2560.0)).abs() <= 1.0
            && (close[1] - TOP_BAR_ROOM_INSET).abs() <= 1.0
            && close[2] > 48.0,
        "full player close aligns with room gutter and TOP_BAR_ROOM_INSET as labeled Back button at 1440p: {close:?}"
    );
    let placeholder = exo_kit::placeholder_fill();
    let on_art = exo_kit::on_art_fill();
    for el in rt.elements() {
        if let Some(k) = el.key.as_deref()
            && k.starts_with("music-immerse-art-")
        {
            assert_ne!(
                el.fill, placeholder,
                "full player art must not use grey placeholder fill"
            );
        }
        if el.key.as_deref() == Some("bar") {
            assert_ne!(
                el.fill, on_art,
                "seek slider track must use track_fill, not grey on_art_fill"
            );
        }
    }

    let mut sound = stage_proof::base();
    sound.media.music_panel = Some(MusicPanel::Sound);
    sound.media.music_sound_spotify = Some(exo_rpc::SpotifyAudio {
        quality: Some(4),
        exclusive: Some(false),
        crossfade: true,
        crossfade_ms: 6000,
        gapless: true,
        auto_mix: false,
        normalize: true,
        smart_shuffle: Some(true),
        mono: false,
        equalizer: exo_rpc::SpotifyEq::default(),
        ..Default::default()
    });
    let s_rt = settled(sound, (1920.0, 1080.0), 1.0);
    let panel = rect_of(&s_rt, "music-side-panel");
    let slider = rect_of(&s_rt, "music-sound-crossfade-slider");
    assert!(
        slider[2] >= panel[2] - 56.0,
        "crossfade slider spans panel inner width: panel={panel:?} slider={slider:?}"
    );
}

#[test]
fn v7_music_full_player_caps_queue_width_and_uses_back_button() {
    for (w, h) in [
        (1280.0_f32, 720.0_f32),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3440.0, 1440.0),
    ] {
        let mut state = stage_proof::base();
        state.media.music_immersion = true;
        state.media.music_lyrics_lines.clear();
        let mut rt = settled(state, (w, h), 1.0);
        rt.try_click("music-immersion-tab-queue")
            .expect("open queue");
        exo_kit::proof::settle(&mut rt);
        assert!(rt.presented("music-immersion-drawer").is_some());
        let close = rect_of(&rt, "music-immersion-close");
        let side = rect_of(&rt, "music-immersion-side");
        let queue = rect_of(&rt, "music-immersion-drawer-scroll");
        assert!(
            (queue[1] + queue[3] - rt.viewport().1).abs() <= 1.0,
            "queue under dock {queue:?}"
        );
        assert!(
            (close[0] - room_gutter(w)).abs() <= 1.0
                && (close[1] - TOP_BAR_ROOM_INSET).abs() <= 1.0,
            "full player back button at {w}x{h}: {close:?}"
        );
        assert!(
            side[2] <= STAGE_QUEUE_MAX_W + 1.0,
            "full player queue column capped at {STAGE_QUEUE_MAX_W} at {w}x{h}: {side:?}"
        );
        let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(texts.iter().any(|t| t == "Back"));
        assert!(texts.iter().any(|t| t == "Queue"));
        assert!(!texts.iter().any(|t| t == "Up next"));
    }
}

#[test]
fn v7_livefix_music_dock_shows_queued_track_and_pending_play_state() {
    let mut s = stage_proof::base();
    s.media.playback = None;
    s.media.music_player_title = Some("One More Time".into());
    s.media.music_player_artists = vec![exo_rpc::PlayerArtist {
        name: "Daft Punk".into(),
        uri: "am:artists:5468295".into(),
    }];
    let rt_queued = settled(s, (1920.0, 1080.0), 1.0);
    let texts: Vec<String> = rt_queued
        .elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect();
    assert!(
        texts.iter().any(|t| t == "One More Time"),
        "dock must show queued track instead of Nothing playing: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t == "Nothing playing"),
        "dock must not revert to Nothing playing while a track is queued"
    );

    let mut pending = stage_proof::base();
    pending.media.playback = None;
    pending.media.music_player_title = Some("One More Time".into());
    pending.media.music_play_pending = Some(("am:albums:697194953".into(), 20.0));
    let rt_pending = settled(pending, (1920.0, 1080.0), 1.0);
    let ptexts: Vec<String> = rt_pending
        .elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect();
    assert!(
        ptexts.iter().any(|t| t == "Starting playback…"),
        "dock must show Starting playback… while play is pending: {ptexts:?}"
    );
    assert!(
        rt_pending.presented("music-toggle-spinner").is_some(),
        "dock play button must show spinner while play is pending"
    );
}
