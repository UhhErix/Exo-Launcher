use super::*;

#[test]
fn music_immersion_follows_the_spec_and_keeps_the_top_bar() {
    for (w, h) in [(1920.0_f32, 1080.0_f32), (2560.0, 1440.0), (1280.0, 720.0)] {
        let mut state = stage_proof::base();
        state.media.music_immersion = true;
        state.media.music_lyrics_uri = state.media.music_track_uri.clone();
        let rt = settled(state, (w, h), 1.0);
        let (w, h) = rt.viewport();
        let fit = window_fit(w, h);
        let art = rect_of(&rt, "music-immerse-art-spotify:track:3");
        let lyrics = rect_of(&rt, "music-immersion-lyrics");
        let dock = rect_of(&rt, "music-immersion-dock");
        let close = rect_of(&rt, "music-immersion-close");
        let tabs = rect_of(&rt, "music-immersion-tab");
        let play = rect_of(&rt, "music-immersion-toggle");
        let title = rect_of(&rt, "music-immersion-title");
        assert!(
            rt.presented("top-bar").is_some(),
            "the top bar stays over the immersive player at {w}x{h}"
        );
        assert!(
            close[1] >= exo_kit::TOP_BAR_H && close[1] + close[3] <= art[1] + 0.5,
            "collapse sits under the bar and above the art at {w}x{h}: {close:?} {art:?}"
        );
        assert!(
            art[2] <= STAGE_ART * fit + 0.5 && (art[2] - art[3]).abs() <= 0.5,
            "immersive art is square and never past 520 at 1080p scale at {w}x{h}: {art:?}"
        );
        assert!(
            title[1] >= art[1] + art[3] && title[1] + title[3] <= dock[1] + 0.5,
            "the title sits under the art and above the transport at {w}x{h}: {title:?}"
        );
        assert!(
            lyrics[0] >= art[0] + art[2] - 0.5
                && if rt.state.media.music_lyrics_lines.is_empty() {
                    lyrics[1] + lyrics[3] <= dock[1] + 0.5
                } else {
                    (lyrics[1] + lyrics[3] - h).abs() <= 1.0
                }
                && tabs[0] >= play[0] + play[2]
                && tabs[0] + tabs[2] <= dock[0] + dock[2] + 0.5
                && tabs[1] >= dock[1] - 0.5
                && tabs[1] + tabs[3] <= dock[1] + dock[3] + 0.5,
            "lyrics fill the right column and the Lyrics, Up next switch sits in the transport capsule at {w}x{h}: art={art:?} tabs={tabs:?} lyrics={lyrics:?} dock={dock:?}"
        );
        assert!(
            (play[0] + play[2] * 0.5 - w * 0.5).abs() <= 1.5
                && play[2] >= TRANSPORT_PLAY_STAGE - 0.5
                && dock[1] + dock[3] <= h + 0.5,
            "the large play button is centered at the bottom at {w}x{h}: {play:?} dock={dock:?}"
        );
        assert!(
            rt.presented("music-immersion-devices").is_some()
                && rt.presented("music-immersion-device").is_none(),
            "Spotify shows the interactive devices control with no dead label"
        );
        let like = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("music-immersion-like"))
            .expect("music-immersion-like");
        assert_eq!(like.fill.a, 0.0, "immersive like button has no grey circle");
    }
    let mut apple = stage_proof::base();
    apple.media.music_service = MusicService::Apple;
    apple.media.music_immersion = true;
    let rt_apple = settled(apple, (1920.0, 1080.0), 1.0);
    assert!(
        rt_apple.presented("music-immersion-devices").is_none()
            && rt_apple.presented("music-immersion-device").is_none(),
        "Apple Music omits the output device control instead of showing a dead label"
    );
}

#[test]
fn music_shortcuts_cover_spotify_youtube_and_immersive() {
    let mut state = AppState::default();
    state.room = Room::Music;
    state.media.music_service = MusicService::Spotify;
    state.media.music_room_state = MusicRoomState::Running;
    state.media.music_can_shuffle = true;
    state.media.music_can_repeat = true;

    let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.on_key = Some(handle_key);
    rt.frame(0.0);

    rt.key(KeyEvent {
        key: Key::Text("f".into()),
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.media.music_immersion);

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(2.0 / 60.0);
    assert!(!rt.state.media.music_immersion);

    rt.key(KeyEvent {
        key: Key::Command('s'),
        mods: Mods {
            ctrl: true,
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(3.0 / 60.0);
    assert!(rt.state.media.music_shuffle);

    rt.key(KeyEvent {
        key: Key::Text("q".into()),
        mods: Mods {
            alt: true,
            shift: true,
            ..Mods::default()
        },
    });
    rt.frame(4.0 / 60.0);
    assert_eq!(rt.state.media.music_panel, Some(MusicPanel::Queue));

    rt.state.media.music_service = MusicService::YouTube;
    rt.key(KeyEvent {
        key: Key::Text("r".into()),
        mods: Mods::default(),
    });
    rt.frame(5.0 / 60.0);
    assert_eq!(rt.state.media.music_repeat, 1);
}

#[test]
fn the_full_player_backdrop_is_static_and_ignores_the_sound_level() {
    let mut state = stage_proof::base();
    state.media.music_immersion = true;
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0);
    assert!(
        rt.presented("music-immerse-bg-bloom").is_none(),
        "nothing in the full player moves with the sound level"
    );
}

#[tear_pbt::test]
fn immersion_seek_drag_keeps_the_thumb_inside_a_narrow_bar() {
    use tear_pbt::prelude::*;

    property(r#gen::vec(r#gen::i32_range(10..=90), 2..=5), |_cx, positions| {
            let mut s = sample_playing_state();
            s.room = Room::Music;
            s.media.music_immersion = true;
            s.chrome.top_bar_width = 320.0;
            s.chrome.window_height = 800.0;
            let mut rt = settled(s, (320.0, 800.0), 1.0);
            let [x, y, w, h] = rect_of(&rt, "music-immersion-seek/bar");
            assert!(w < 160.0, "fixture must present a narrow seek track: {w}");
            let center_y = y + h * 0.5;
            rt.pointer_down(x + w * 0.5, center_y);
            for position in positions.into_iter().chain([95]) {
                let pointer_x = x + w * position as f32 / 100.0;
                rt.pointer_move(pointer_x, center_y);
                rt.frame(1.0 / 60.0);
                let thumb = rect_of(&rt, "music-immersion-seek/thumb");
                let thumb_center = thumb[0] + thumb[2] * 0.5;
                assert!(
                    (thumb_center - pointer_x).abs() <= exo_kit::SLIDER_THUMB * 0.5,
                    "seek-thumb-tracks-pointer: center {thumb_center}, pointer {pointer_x}, bar width {w}"
                );
                assert!(
                    thumb[0] >= x - 1.0 && thumb[0] + thumb[2] <= x + w + 1.0,
                    "seek-thumb-stays-inside-bar: {thumb:?} outside [{x}, {}]", x + w
                );
            }
            rt.pointer_up(x + w * 0.95, center_y);
        })
        .seed(0x5ee1)
        .runs(12)
        .check();
}

#[test]
fn immersion_dock_and_sliders_stay_clipped_with_no_stray_edge_strokes() {
    use exo_rpc::MusicPlayback;

    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_immersion = true;
    s.media.music_volume = 0.75;
    s.media.music_volume_known = true;
    s.media.music_track_uri = "spotify:track:clip-check".into();
    s.media.playback = Some(MusicPlayback {
        title: "One More Time".into(),
        artist: "Daft Punk".into(),
        status: "playing".into(),
        position_ms: Some(128_000),
        duration_ms: Some(320_000),
        can_seek: true,
        can_play: true,
        can_pause: true,
        can_prev: true,
        can_next: true,
        ..Default::default()
    });

    let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let (dock, _) = rt
        .presented("music-immersion-dock")
        .expect("music-immersion-dock");
    let (seek_bar, _) = rt
        .presented("music-immersion-seek/bar")
        .expect("music-immersion-seek/bar");
    let (vol_bar, _) = rt
        .presented("music-immersion-vol-slider/bar")
        .expect("music-immersion-vol-slider/bar");

    for (name, bar) in [("seek", seek_bar), ("volume", vol_bar)] {
        assert!(
            bar[1] >= dock[1] - 0.5
                && bar[1] + bar[3] <= dock[1] + dock[3] + 0.5
                && bar[0] >= dock[0] - 0.5
                && bar[0] + bar[2] <= dock[0] + dock[2] + 0.5,
            "{name} bar {bar:?} must stay inside the transport {dock:?}"
        );
    }
    assert!(
        seek_bar[2] >= dock[2] * 0.7 && seek_bar[3] <= 6.0,
        "the progress line is thin and runs between the two times: {seek_bar:?} {dock:?}"
    );

    let capsules = rt
        .instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_BACKDROP_BLUR)
        .filter(|i| i.rect[1] >= 500.0 && i.rect[2] >= dock[2] * 0.5)
        .count();
    assert_eq!(
        capsules, 0,
        "pure AMOLED immersive transport emits zero backdrop blur"
    );
}

#[test]
fn full_player_4k_centers_vertically_scales_art_and_opens_track_menu() {
    for queue in [false, true] {
        let mut state = stage_proof::base();
        state.media.music_immersion = true;
        state.media.music_lyrics_uri = state.media.music_track_uri.clone();
        if queue {
            state.media.music_immersion_drawer = Some(MusicPanel::Queue);
            state.media.music_queue_data = Some(exo_rpc::PlayerViewData {
                current: Some(exo_rpc::PlayerTrack {
                    uri: state.media.music_track_uri.clone(),
                    title: "Silver Path".into(),
                    artists: state.media.music_player_artists.clone(),
                    playable: true,
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
        let mut rt = settled(state, (3840.0, 2160.0), 1.0);
        let art = rect_of(&rt, "music-immerse-art-spotify:track:3");
        let title = rect_of(&rt, "music-immersion-title");
        let side = rect_of(&rt, "music-immersion-side");
        let dock = rect_of(&rt, "music-immersion-dock");
        let like = rect_of(&rt, "music-immersion-like");
        let more = rect_of(&rt, "music-immersion-more");
        assert!(
            art[2] >= 720.0 && (art[2] - art[3]).abs() <= 0.5,
            "4K full player art must scale up: {art:?}"
        );
        let top_space = art[1] - TOP_BAR_ROOM_INSET;
        let bottom_space = dock[1] - (title[1] + title[3]);
        assert!(
            (top_space - bottom_space).abs() <= 220.0,
            "4K full player must be vertically centered (queue={queue}): top={top_space} bottom={bottom_space} art={art:?} title={title:?} dock={dock:?}"
        );
        assert!(
            (side[1] - art[1]).abs() <= 120.0,
            "4K right column aligns vertically with art (queue={queue}): side={side:?} art={art:?}"
        );
        assert!(
            more[0] >= like[0] + like[2] - 0.5
                && (more[1] - like[1]).abs() <= 4.0
                && more[2] >= 34.0,
            "more button sits beside favorite: like={like:?} more={more:?}"
        );
        if !queue {
            let (mx, my) = (more[0] + more[2] * 0.5, more[1] + more[3] * 0.5);
            rt.pointer_move(mx, my);
            rt.pointer_down(mx, my);
            rt.pointer_up(mx, my);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            assert!(
                matches!(
                    rt.state.media.music_menu,
                    Some(MusicMenu::TrackMore { ref anchor_key, .. })
                        if anchor_key == "music-immersion-more"
                ),
                "more button opens the track menu"
            );
            assert!(
                rt.presented("music-menu-track-menu").is_some()
                    && rt.presented("music-tr-queue").is_some(),
                "track menu overlay is presented in the full player"
            );
        }
    }
}

#[test]
fn immersion_dock_layout_never_returns_negative_or_non_finite_widths() {
    for &(vw, vh, tabs_w) in &[
        (0.0, 0.0, 0.0),
        (20.0, 300.0, 220.0),
        (480.0, 320.0, 200.0),
        (1920.0, 1080.0, 180.0),
        (f32::NAN, f32::INFINITY, f32::NAN),
    ] {
        let l = immersion_dock_layout(vw, vh, tabs_w);
        for v in [
            l.capsule_w,
            l.pad_x,
            l.seek_w,
            l.control_gap,
            l.left_w,
            l.right_w,
            l.volume_w,
        ] {
            assert!(
                v.is_finite() && v >= 0.0,
                "bad width {v} for ({vw},{vh},{tabs_w})"
            );
        }
    }
}

#[test]
fn immersion_transport_sections_fit_the_capsule_at_narrow_widths() {
    for vw in [640.0, 700.0, 800.0, 1024.0, 1440.0, 1920.0] {
        for tabs_w in [0.0, 150.0, 170.0] {
            let l = immersion_dock_layout(vw, 800.0, tabs_w);
            let inner = l.capsule_w - l.pad_x * 2.0;
            let center_w = TRANSPORT_PLAY_STAGE + TRANSPORT_BTN * 4.0 + l.control_gap * 4.0;
            let total = l.left_w + center_w + l.right_w;
            assert!(
                total <= inner + 0.5,
                "transport sections overflow at {vw} tabs={tabs_w}: left={} center={center_w} right={} inner={inner}",
                l.left_w,
                l.right_w
            );
            assert!(
                l.seek_w + (TRANSPORT_TIME_W + TRANSPORT_TIME_GAP) * 2.0 <= inner + 0.5,
                "seek slider overflows at {vw} tabs={tabs_w}: seek={} inner={inner}",
                l.seek_w
            );
            if tabs_w > 0.0 {
                assert!(
                    l.right_w + 0.5 >= tabs_w + TRANSPORT_BTN,
                    "mute and lyrics tabs do not fit their side at {vw} tabs={tabs_w}: right={}",
                    l.right_w
                );
            }
            if l.volume_w >= 48.0 {
                assert!(
                    l.right_w + 0.5 >= tabs_w + TRANSPORT_BTN + 8.0 + l.volume_w,
                    "shown volume slider does not fit its side at {vw} tabs={tabs_w}: right={} volume={}",
                    l.right_w,
                    l.volume_w
                );
            }
        }
    }
    assert_eq!(immersion_dock_layout(640.0, 800.0, 170.0).volume_w, 0.0);
    assert_eq!(immersion_dock_layout(700.0, 800.0, 170.0).volume_w, 0.0);
    assert!(immersion_dock_layout(1920.0, 800.0, 170.0).volume_w > 0.0);
    assert!(immersion_dock_layout(1920.0, 800.0, 0.0).volume_w > 0.0);
}

#[test]
fn immersion_transport_does_not_overlap_at_minimum_window() {
    for (w, h) in [(640.0, 400.0), (700.0, 500.0), (800.0, 600.0)] {
        let mut state = stage_proof::base();
        state.media.music_immersion = true;
        let rt = settled(state, (w, h), 1.0);
        let dock = rect_of(&rt, "music-immersion-dock");
        assert!(
            dock[0] >= 0.0 && dock[0] + dock[2] <= w + 0.5 && dock[1] + dock[3] <= h + 0.5,
            "immersion transport leaves the window at {w}x{h}: {dock:?}"
        );
        let inside = |key: &str| {
            let r = rect_of(&rt, key);
            assert!(
                r[0] >= dock[0] - 0.5
                    && r[0] + r[2] <= dock[0] + dock[2] + 0.5
                    && r[1] >= dock[1] - 0.5
                    && r[1] + r[3] <= dock[1] + dock[3] + 0.5,
                "{key} leaves the transport capsule at {w}x{h}: {r:?} in {dock:?}"
            );
            r
        };
        let mute = inside("music-immersion-mute");
        let tabs = inside("music-immersion-tab");
        let devices = inside("music-immersion-devices");
        let shuffle = inside("music-immersion-shuffle");
        let toggle = inside("music-immersion-toggle");
        let repeat = inside("music-immersion-repeat");
        assert!(
            !rects_intersect(mute, repeat)
                && !rects_intersect(mute, toggle)
                && !rects_intersect(tabs, repeat)
                && !rects_intersect(devices, shuffle),
            "transport controls overlap at {w}x{h}: mute={mute:?} tabs={tabs:?} devices={devices:?} shuffle={shuffle:?} toggle={toggle:?} repeat={repeat:?}"
        );
        assert!(
            mute[0] >= repeat[0] + repeat[2] - 0.5,
            "mute sits right of the centre controls at {w}x{h}: mute={mute:?} repeat={repeat:?}"
        );
    }
}

#[test]
fn music_immersive_shortcuts_and_back_navigation() {
    let mut s = stage_proof::base();
    s.media.music_immersion = true;
    s.media.music_immersion_drawer = None;
    let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();

    let mods = rune::Mods::default();
    let mut handled = false;
    rt.update(|st, tx| {
        handled = handle_key(
            st,
            &KeyEvent {
                key: Key::Text("q".into()),
                mods,
            },
            tx,
        );
    });
    assert!(handled);
    assert_eq!(
        rt.state.media.music_immersion_drawer,
        Some(MusicPanel::Queue)
    );

    rt.update(|st, tx| {
        handled = handle_key(
            st,
            &KeyEvent {
                key: Key::Text("l".into()),
                mods,
            },
            tx,
        );
    });
    assert!(handled);
    assert_eq!(rt.state.media.music_immersion_drawer, None);

    rt.update(|st, tx| {
        handled = handle_key(
            st,
            &KeyEvent {
                key: Key::Escape,
                mods,
            },
            tx,
        );
    });
    assert!(handled);
    assert!(!rt.state.media.music_immersion);

    rt.state.music_open_nav(MusicNav::Collection {
        uri: "spotify:album:under".into(),
        kind: "album".into(),
        title: "Underworld Sessions".into(),
        edit: false,
    });
    assert_eq!(rt.state.media.music_nav_dir, 1.0);
    rt.update(|st, tx| {
        handled = handle_key(
            st,
            &KeyEvent {
                key: Key::Backspace,
                mods,
            },
            tx,
        );
    });
    assert!(handled);
    assert_eq!(rt.state.media.music_nav, MusicNav::Home);
    assert_eq!(rt.state.media.music_nav_dir, -1.0);
}
