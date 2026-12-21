use super::*;

#[test]
fn music_toggles_menus_and_keyboard_targets() {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_track_uri = "spotify:track:1".into();
    s.media.music_liked = true;
    s.media.music_shuffle = true;
    s.media.music_repeat = 1;
    s.media.music_muted = true;
    s.media.music_can_shuffle = true;
    s.media.music_can_repeat = true;
    s.media.music_panel = Some(MusicPanel::NowPlaying);
    s.media.music_nav = MusicNav::Songs;
    s.media.music_songs_loaded = true;
    s.media.music_songs_total = 1;
    s.media.music_songs_sorts = vec![exo_rpc::PlayerOption {
        id: "recent".into(),
        name: "Recently added".into(),
        ..Default::default()
    }];
    s.media.music_songs_sort = "recent".into();
    s.media.music_songs_tracks = vec![exo_rpc::PlayerTrack {
        uri: "spotify:track:1".into(),
        uid: "u1".into(),
        title: "Starlight".into(),
        artists: vec![exo_rpc::PlayerArtist {
            uri: "spotify:artist:1".into(),
            name: "Muse".into(),
        }],
        album: Some(exo_rpc::PlayerAlbumRef {
            uri: "spotify:album:1".into(),
            name: "Black Holes".into(),
        }),
        duration_ms: 240_000.0,
        playable: true,
        ..Default::default()
    }];
    s.media.music_library = vec![PlayerCard {
        uri: "spotify:playlist:0".into(),
        title: "Focus".into(),
        kind: "playlist".into(),
        ..Default::default()
    }];
    s.media.music_lyrics_synced = true;
    s.media.music_lyrics_lines = vec![exo_rpc::LyricsLine {
        start: 1000.0,
        text: "Far away".into(),
        words: vec![],
        agent: None,
    }];
    s.media.playback = Some(exo_rpc::MusicPlayback {
        title: "Starlight".into(),
        artist: "Muse".into(),
        status: "playing".into(),
        position_ms: Some(1500),
        duration_ms: Some(240_000),
        can_seek: true,
        can_play: true,
        can_pause: true,
        ..Default::default()
    });

    let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let target = |rt: &Runtime<AppState>, key: &str| {
        let info = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"));
        assert!(info.focusable, "{key} must be keyboard focusable");
        assert!(
            info.rect[2] >= 24.0 && info.rect[3] >= 24.0,
            "{key} target too small: {:?}",
            info.rect
        );
    };
    for key in [
        "music-song-row-artist-0",
        "music-song-row-album-0",
        "music-lyric-0",
    ] {
        target(&rt, key);
    }
    rt.update(|st, _| st.music_open_nav(MusicNav::Library));
    rt.frame(2.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0);
    for key in ["music-lib-0", "music-lib-play-0", "music-lib-0-more"] {
        target(&rt, key);
    }
    rt.update(|st, _| st.media.music_nav = MusicNav::Songs);
    rt.frame(1.0 + 1.0 / 60.0);
    rt.settle_all();
    rt.frame(2.0);

    let elems = rt.elements();
    let more_closed = elems
        .iter()
        .find(|e| e.key.as_deref() == Some("music-more"))
        .expect("music-more");
    assert_eq!(more_closed.expanded, Some(false));

    let (mx, my) = rt.find("music-more").expect("music-more pos");
    rt.pointer_down(mx, my);
    rt.pointer_up(mx, my);
    rt.frame(1.0 / 60.0);
    let more_open = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("music-more"))
        .expect("music-more open");
    assert_eq!(more_open.expanded, Some(true));
    for key in [
        "music-more-like",
        "music-more-shuffle",
        "music-more-repeat",
        "music-more-panel-Queue",
    ] {
        assert!(
            rt.presented(key).is_some(),
            "expected {key} inside dock More menu"
        );
    }

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.media.music_menu.is_none());
    let more_after = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("music-more"))
        .expect("music-more after escape");
    assert_eq!(more_after.expanded, Some(false));
    assert!(
        more_after.focused,
        "closing music menu should return focus to its trigger"
    );

    rt.update(|st, _| {
        st.room = Room::Library;
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0);
    let mini_open = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("mini-open-music"))
        .expect("mini-open-music");
    assert!(
        mini_open.focusable,
        "mini player open button must be focusable"
    );
    assert!(
        mini_open.rect[2] >= 24.0 && mini_open.rect[3] >= 22.0,
        "mini player open button too small: {:?}",
        mini_open.rect
    );
    let (art_rect, _) = rt.presented("mini-art").expect("mini-art");
    assert!(
        art_rect[2] >= 27.5 && art_rect[3] >= 27.5,
        "mini player art too small: {art_rect:?}"
    );
}

#[test]
fn playlist_sheet_is_modal_with_autofocus_and_escape_close() {
    let mut s = AppState::default();
    s.room = Room::Music;
    s.media.music_service = MusicService::YouTube;
    s.media.music_room_state = MusicRoomState::Running;
    s.music_start_new_playlist(None);

    let mut rt = Runtime::new(s, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
    rt.on_key = Some(handle_key);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);

    let elems = rt.elements();
    let dialog = elems
        .iter()
        .find(|e| e.key.as_deref() == Some("music-playlist-sheet"))
        .expect("music-playlist-sheet");
    assert_eq!(dialog.role, "dialog");
    let name_input = elems
        .iter()
        .find(|e| e.key.as_deref() == Some("music-sheet-name-input"))
        .expect("music-sheet-name-input");
    assert!(
        name_input.focused,
        "playlist sheet name field should autofocus"
    );
    let bg_nav = elems
        .iter()
        .find(|e| e.key.as_deref() == Some("music-tab-home"))
        .expect("music-tab-home");
    assert!(
        bg_nav.inert,
        "background controls should be inert under modal"
    );

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.media.music_playlist_sheet.is_none());
}

#[test]
fn music_menus_and_pickers_always_dismiss_on_outside_clicks_trigger_escape_wheel_and_nav() {
    let _reset = crate::liquid_glass_proof::Frost;
    let _glass = exo_kit::glass::compositor();
    fn click_pt(rt: &mut Runtime<AppState>, t: &mut f64, x: f32, y: f32) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        *t += 1.0 / 60.0;
        rt.frame(*t);
        rt.settle_all();
    }
    fn click_key(rt: &mut Runtime<AppState>, t: &mut f64, key: &str) {
        let (r, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing element {key}"));
        click_pt(rt, t, r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
    }
    fn press_esc(rt: &mut Runtime<AppState>, t: &mut f64) {
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        *t += 1.0 / 60.0;
        rt.frame(*t);
        rt.settle_all();
    }
    fn wheel_at(rt: &mut Runtime<AppState>, t: &mut f64, x: f32, y: f32) {
        rt.wheel(x, y, -120.0);
        *t += 1.0 / 60.0;
        rt.frame(*t);
        rt.settle_all();
    }

    let size = (2576.0, 1456.0);
    let top_bar_empty = (500.0, 24.0);

    let verify_trigger_menu = |label: &str,
                               mut state: AppState,
                               trigger_key: &str,
                               menu_key: &str,
                               empty_pt: (f32, f32),
                               dock_pt: (f32, f32)| {
        state.media.music_menu = None;
        let mut rt = settled(state, size, 1.0);
        let mut t = 1.0;

        click_key(&mut rt, &mut t, trigger_key);
        assert!(
            rt.presented(menu_key).is_some() && rt.state.media.music_menu.is_some(),
            "{label}: clicking {trigger_key} opens {menu_key}"
        );
        crate::floating_glass::check_surface(&rt, menu_key);
        click_pt(&mut rt, &mut t, empty_pt.0, empty_pt.1);
        assert!(
            rt.state.media.music_menu.is_none() && rt.presented(menu_key).is_none(),
            "{label}: clicking empty page area closes {menu_key}"
        );

        click_key(&mut rt, &mut t, trigger_key);
        assert!(rt.presented(menu_key).is_some());
        click_pt(&mut rt, &mut t, dock_pt.0, dock_pt.1);
        assert!(
            rt.state.media.music_menu.is_none() && rt.presented(menu_key).is_none(),
            "{label}: clicking player dock closes {menu_key}"
        );

        click_key(&mut rt, &mut t, trigger_key);
        assert!(rt.presented(menu_key).is_some());
        click_pt(&mut rt, &mut t, top_bar_empty.0, top_bar_empty.1);
        assert!(
            rt.state.media.music_menu.is_none() && rt.presented(menu_key).is_none(),
            "{label}: clicking top bar closes {menu_key}"
        );

        click_key(&mut rt, &mut t, trigger_key);
        assert!(rt.presented(menu_key).is_some());
        click_key(&mut rt, &mut t, trigger_key);
        assert!(
            rt.state.media.music_menu.is_none() && rt.presented(menu_key).is_none(),
            "{label}: second click on trigger {trigger_key} toggles {menu_key} closed"
        );

        click_key(&mut rt, &mut t, trigger_key);
        assert!(rt.presented(menu_key).is_some());
        press_esc(&mut rt, &mut t);
        assert!(
            rt.state.media.music_menu.is_none() && rt.presented(menu_key).is_none(),
            "{label}: Escape closes {menu_key}"
        );

        click_key(&mut rt, &mut t, trigger_key);
        assert!(rt.presented(menu_key).is_some());
        wheel_at(&mut rt, &mut t, empty_pt.0, empty_pt.1);
        assert!(
            rt.state.media.music_menu.is_none() && rt.presented(menu_key).is_none(),
            "{label}: scrolling page outside closes {menu_key}"
        );

        click_key(&mut rt, &mut t, trigger_key);
        assert!(rt.presented(menu_key).is_some());
        rt.update(|s, _| {
            s.switch_room(Room::Library);
        });
        t += 1.0 / 60.0;
        rt.frame(t);
        rt.settle_all();
        assert!(
            rt.state.media.music_menu.is_none(),
            "{label}: navigating away closes {menu_key}"
        );
    };

    let dock_bar_pt = |s: AppState| {
        let rt = settled(s, size, 1.0);
        let r = rect_of(&rt, "music-transport-bar");
        (r[0] + r[2] * 0.2, r[1] + r[3] * 0.5)
    };

    let home_state = stage_proof::base();
    let dock_pt = dock_bar_pt(stage_proof::base());
    verify_trigger_menu(
        "dock-more",
        home_state,
        "music-more",
        "music-menu-more-panels-menu",
        (20.0, 300.0),
        dock_pt,
    );

    let make_lib_state = || {
        let mut s = stage_proof::base();
        s.media.music_nav = MusicNav::Library;
        s.media.music_library_sorts = vec![exo_rpc::PlayerOption {
            id: "recent".into(),
            name: "Recents".into(),
            detail: None,
        }];
        s
    };
    verify_trigger_menu(
        "library-sort-filter",
        make_lib_state(),
        "music-lib-filter",
        "music-menu-lib-sort-menu",
        (20.0, 500.0),
        dock_pt,
    );
    verify_trigger_menu(
        "library-create",
        make_lib_state(),
        "music-lib-create",
        "music-menu-create-menu",
        (20.0, 500.0),
        dock_pt,
    );

    let mut songs_state = stage_proof::base();
    songs_state.media.music_nav = MusicNav::Songs;
    songs_state.media.music_songs_loaded = true;
    songs_state.media.music_songs_sorts = vec![exo_rpc::PlayerOption {
        id: "recent".into(),
        name: "Recently added".into(),
        detail: None,
    }];
    verify_trigger_menu(
        "songs-sort",
        songs_state,
        "music-songs-sort-btn",
        "music-menu-songs-sort-menu",
        (20.0, 500.0),
        dock_pt,
    );

    verify_trigger_menu(
        "page-more",
        stage_proof::album_state(0),
        "music-page-more-btn",
        "music-menu-page-more-menu",
        (20.0, 500.0),
        dock_pt,
    );

    {
        let mut rt = settled(stage_proof::album_state(0), size, 1.0);
        let mut t = 1.0;
        let (row_r, _) = rt.presented("music-page-track-0").expect("track 0");
        rt.pointer_move(row_r[0] + row_r[2] * 0.5, row_r[1] + row_r[3] * 0.5);
        t += 1.0 / 60.0;
        rt.frame(t);
        rt.settle_all();
        click_key(&mut rt, &mut t, "music-page-track-more-0");
        assert!(
            rt.presented("music-menu-track-menu").is_some(),
            "track more button opens track menu"
        );
        crate::floating_glass::check_surface(&rt, "music-menu-track-menu");
        click_pt(&mut rt, &mut t, 20.0, 500.0);
        assert!(
            rt.state.media.music_menu.is_none(),
            "clicking outside closes track more menu"
        );

        rt.secondary_down(row_r[0] + 60.0, row_r[1] + row_r[3] * 0.5);
        rt.secondary_up(row_r[0] + 60.0, row_r[1] + row_r[3] * 0.5);
        t += 1.0 / 60.0;
        rt.frame(t);
        rt.settle_all();
        assert!(
            rt.presented("music-menu-track-menu").is_some(),
            "right-clicking track opens context menu"
        );
        click_pt(&mut rt, &mut t, dock_pt.0, dock_pt.1);
        assert!(
            rt.state.media.music_menu.is_none(),
            "clicking dock closes track right-click context menu"
        );

        click_key(&mut rt, &mut t, "music-page-track-more-0");
        assert!(rt.presented("music-menu-track-menu").is_some());
        click_key(&mut rt, &mut t, "music-page-track-more-0");
        assert!(
            rt.state.media.music_menu.is_none(),
            "second click on track more button toggles track menu closed"
        );
    }

    {
        let mut rt = settled(stage_proof::base(), size, 1.0);
        let mut t = 1.0;
        let (card_r, _) = rt.presented("music-pick-0").expect("pick 0");
        rt.secondary_down(card_r[0] + card_r[2] * 0.5, card_r[1] + card_r[3] * 0.5);
        rt.secondary_up(card_r[0] + card_r[2] * 0.5, card_r[1] + card_r[3] * 0.5);
        t += 1.0 / 60.0;
        rt.frame(t);
        rt.settle_all();
        assert!(
            rt.presented("music-menu-card-menu").is_some(),
            "right-clicking card opens context menu"
        );
        crate::floating_glass::check_surface(&rt, "music-menu-card-menu");
        click_pt(&mut rt, &mut t, 20.0, 500.0);
        assert!(
            rt.state.media.music_menu.is_none(),
            "clicking empty page closes card context menu"
        );
    }

    {
        let mut sound_state = stage_proof::base();
        sound_state.media.music_panel = Some(MusicPanel::Sound);
        sound_state.media.music_sound_spotify = Some(exo_rpc::SpotifyAudio {
            quality: Some(3),
            lossless: true,
            ..Default::default()
        });
        for kind in ["speed", "sleep"] {
            let mut state = stage_proof::base();
            state.media.music_panel = Some(MusicPanel::Sound);
            let mut rt = settled(state, size, 1.);
            let mut t = 1.;
            click_key(&mut rt, &mut t, &format!("music-sound-{kind}-btn"));
            crate::floating_glass::check_surface(&rt, &format!("music-menu-sound-{kind}-menu"));
        }
        verify_trigger_menu(
            "sound-quality",
            sound_state,
            "music-sound-quality-btn",
            "music-menu-sound-quality-menu",
            (20.0, 500.0),
            dock_pt,
        );
    }

    {
        let mut imm = stage_proof::base();
        imm.media.music_immersion = true;
        imm.media.music_devices_loaded = true;
        imm.media.music_devices = vec![exo_rpc::PlayerDevice {
            id: "dev-1".into(),
            name: "Living room".into(),
            r#type: "speaker".into(),
            active: false,
            local: false,
        }];
        let mut rt = settled(imm, size, 1.0);
        let mut t = 1.0;
        let dock_r = rect_of(&rt, "music-immersion-dock");
        let imm_dock_pt = (dock_r[0] + dock_r[2] * 0.85, dock_r[1] + dock_r[3] * 0.5);

        click_key(&mut rt, &mut t, "music-immersion-devices");
        assert!(
            rt.presented("music-immersion-drawer").is_some(),
            "clicking device picker opens device drawer"
        );
        click_pt(&mut rt, &mut t, 20.0, 300.0);
        assert!(
            rt.state.media.music_immersion_drawer.is_none(),
            "clicking empty stage closes immersion device picker"
        );

        click_key(&mut rt, &mut t, "music-immersion-devices");
        assert!(rt.presented("music-immersion-drawer").is_some());
        click_pt(&mut rt, &mut t, imm_dock_pt.0, imm_dock_pt.1);
        assert!(
            rt.state.media.music_immersion_drawer.is_none(),
            "clicking immersion dock closes device picker"
        );

        click_key(&mut rt, &mut t, "music-immersion-devices");
        assert!(rt.presented("music-immersion-drawer").is_some());
        click_pt(&mut rt, &mut t, top_bar_empty.0, top_bar_empty.1);
        assert!(
            rt.state.media.music_immersion_drawer.is_none(),
            "clicking top bar closes device picker"
        );

        click_key(&mut rt, &mut t, "music-immersion-devices");
        assert!(rt.presented("music-immersion-drawer").is_some());
        click_key(&mut rt, &mut t, "music-immersion-devices");
        assert!(
            rt.state.media.music_immersion_drawer.is_none(),
            "second click on device picker trigger toggles it closed"
        );

        click_key(&mut rt, &mut t, "music-immersion-devices");
        assert!(rt.presented("music-immersion-drawer").is_some());
        click_key(&mut rt, &mut t, "music-device-0");
        assert!(
            rt.state.media.music_immersion_drawer.is_none(),
            "choosing a device closes device picker"
        );
    }
}

#[test]
fn dock_section_picker_puts_library_first_level_deduplicates_and_overflows_at_640px() {
    let _reset = crate::liquid_glass_proof::Frost;
    let _glass = exo_kit::glass::compositor();
    fn click_key(rt: &mut Runtime<AppState>, t: &mut f64, key: &str) {
        let (r, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing element {key}"));
        let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        *t += 1.0 / 60.0;
        rt.frame(*t);
        rt.settle_all();
    }

    let mut s = stage_proof::base();
    s.media.music_service = MusicService::Apple;
    let mut rt = settled(s, (2576.0, 1456.0), 1.0);
    let mut t = 1.0;

    for key in [
        "music-tab-home",
        "music-tab-new",
        "music-tab-radio",
        "music-tab-playlists",
        "music-tab-albums",
        "music-tab-artists",
        "music-tab-songs",
    ] {
        assert!(
            rt.presented(key).is_some(),
            "Apple Music at 2576x1456 must expose {key} directly in the dock picker"
        );
    }
    assert!(
        rt.presented("music-tab-library").is_none(),
        "old nested Library wrapper tab is replaced by direct library sections"
    );

    click_key(&mut rt, &mut t, "music-tab-albums");
    assert_eq!(rt.state.media.music_nav, MusicNav::Library);
    assert_eq!(rt.state.media.music_library_filter, "albums");
    assert!(
        rt.presented("music-lib-tab").is_none(),
        "no redundant second-level library tab bar"
    );

    click_key(&mut rt, &mut t, "music-tab-artists");
    assert_eq!(rt.state.media.music_nav, MusicNav::Library);
    assert_eq!(rt.state.media.music_library_filter, "artists");

    click_key(&mut rt, &mut t, "music-tab-songs");
    assert_eq!(rt.state.media.music_nav, MusicNav::Songs);

    click_key(&mut rt, &mut t, "music-tab-new");
    assert_eq!(rt.state.media.music_nav, tab_nav("New"));

    let home_clone = rt.state.media.music_home_sections.clone();
    rt.update(move |st, _| st.record_music_editorial_sections("browse", home_clone, false, None));
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert_eq!(
        rt.state.media.music_nav,
        tab_nav("New"),
        "a duplicate verdict that lands while the user is on New never yanks them to Home"
    );
    assert!(
        rt.presented("music-tab-new").is_some(),
        "the tab the user is on stays put until they leave it"
    );
    click_key(&mut rt, &mut t, "music-tab-home");
    assert_eq!(rt.state.media.music_nav, MusicNav::Home);
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert!(
        rt.presented("music-tab-new").is_none(),
        "New tab hides once the user leaves its duplicate page"
    );
    assert!(
        rt.presented("music-tab-radio").is_some(),
        "distinct Radio tab stays visible"
    );

    let home_clone2 = rt.state.media.music_home_sections.clone();
    rt.update(move |st, _| st.record_music_editorial_sections("radio", home_clone2, false, None));
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert!(
        rt.presented("music-tab-radio").is_none(),
        "Radio tab hides when its content duplicates Home"
    );

    let mut narrow = stage_proof::base();
    narrow.media.music_service = MusicService::Apple;
    let mut nrt = settled(narrow, (640.0, 400.0), 1.0);
    let mut nt = 1.0;
    let dock = rect_of(&nrt, "music-transport");
    let tabs = rect_of(&nrt, "music-dock-tabs");
    let player = rect_of(&nrt, "music-transport-bar");
    let search = rect_of(&nrt, "music-search-box");
    assert!(
        tabs[0] >= dock[0] - 0.5
            && tabs[0] + tabs[2] <= player[0] + 0.5
            && player[0] + player[2] <= search[0] + 0.5
            && search[0] + search[2] <= 640.0 + 0.5,
        "at 640px wide all three dock capsules fit without overlap: tabs={tabs:?} player={player:?} search={search:?}"
    );
    assert!(
        nrt.presented("music-tab-more").is_some(),
        "at 640px wide overflowed sections collapse into a More picker button"
    );
    click_key(&mut nrt, &mut nt, "music-tab-more");
    assert!(
        nrt.presented("music-menu-dock-more-menu").is_some(),
        "clicking More opens the overflow sections menu"
    );
    crate::floating_glass::check_surface(&nrt, "music-menu-dock-more-menu");
    click_key(&mut nrt, &mut nt, "music-tab-more-songs");
    assert_eq!(nrt.state.media.music_nav, MusicNav::Songs);
    assert!(
        nrt.state.media.music_menu.is_none(),
        "choosing an overflow section navigates and dismisses the More menu"
    );
}

#[test]
fn duplicate_tabs_need_a_real_copy_and_prefer_the_host_flag() {
    fn cards(n: usize, offset: usize) -> Vec<PlayerCard> {
        (0..n)
            .map(|i| PlayerCard {
                uri: format!("spotify:album:{offset}{i}"),
                ..Default::default()
            })
            .collect()
    }
    let shelf = |items: Vec<PlayerCard>| PlayerSection {
        title: "Shelf".to_string(),
        more: None,
        items,
    };
    let home = vec![shelf(cards(40, 0))];
    let four = vec![shelf(cards(4, 0))];
    assert!(
        !crate::media_state::music_sections_duplicate(&home, &four),
        "four featured cards already on a forty-card Home feed are not a duplicate page"
    );
    let copy = vec![shelf(cards(18, 500))];
    assert!(
        crate::media_state::music_sections_duplicate(&copy, &copy),
        "two pages showing the same pageful of cards are duplicates"
    );

    let mut s = stage_proof::base();
    s.media.music_service = MusicService::Apple;
    s.media.music_home_sections = home.clone();
    let mut rt = settled(s, (1440.0, 900.0), 1.0);
    let mut t = 1.0;
    let click_key = |rt: &mut Runtime<AppState>, t: &mut f64, key: &str| {
        let r = rect_of(rt, key);
        let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        *t += 1.0 / 60.0;
        rt.frame(*t);
        rt.settle_all();
    };
    assert!(rt.presented("music-tab-new").is_some());
    click_key(&mut rt, &mut t, "music-tab-new");
    assert_eq!(rt.state.media.music_nav, tab_nav("New"));

    rt.update(move |st, _| st.record_music_editorial_sections("browse", four.clone(), false, None));
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert_eq!(
        rt.state.media.music_nav,
        tab_nav("New"),
        "a small overlap answered mid-visit must not bounce the user to Home"
    );
    assert!(
        rt.presented("music-tab-new").is_some(),
        "the New tab stays for a four-card overlap"
    );

    rt.update(|st, _| st.music_open_nav(MusicNav::Home));
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    // The host flag wins even when the cards differ from Home.
    rt.update(|st, _| {
        st.record_music_editorial_sections("browse", vec![shelf(cards(9, 900))], false, Some(true))
    });
    t += 1.0 / 60.0;
    rt.frame(t);
    rt.settle_all();
    assert!(
        rt.presented("music-tab-new").is_none(),
        "the host duplicate flag hides a distinct-looking page too"
    );
}

#[test]
fn editorial_tabs_with_tracks_stay_visible_even_when_shelves_match_home() {
    let cards: Vec<PlayerCard> = (0..18)
        .map(|i| PlayerCard {
            uri: format!("apple:album:{i}"),
            title: format!("Album {i}"),
            ..Default::default()
        })
        .collect();
    let home_sections = vec![PlayerSection {
        title: "Top Picks".to_string(),
        more: None,
        items: cards,
    }];
    let unique_track = exo_rpc::PlayerTrack {
        uri: "apple:song:featured-0".into(),
        title: "Featured Single".into(),
        duration_ms: 215_000.0,
        playable: true,
        ..Default::default()
    };
    let browse_reply = exo_rpc::PlayerViewData {
        sections: home_sections.clone(),
        tracks: vec![unique_track.clone()],
        duplicate: None,
        ..Default::default()
    };
    let radio_reply = exo_rpc::PlayerViewData {
        sections: home_sections.clone(),
        tracks: vec![unique_track],
        duplicate: None,
        ..Default::default()
    };

    let mut s = stage_proof::base();
    s.media.music_service = MusicService::Apple;
    s.media.music_home_sections = home_sections.clone();
    let mut rt = settled(s, (1440.0, 900.0), 1.0);
    let mut t = 1.0_f64;

    // Open New and render a reply that carries unique tracks alongside Home-identical shelves.
    rt.update(move |st, _| {
        st.music_open_nav(tab_nav("New"));
        st.record_music_editorial_sections(
            "browse",
            browse_reply.sections.clone(),
            !browse_reply.tracks.is_empty(),
            browse_reply.duplicate,
        );
        st.media.music_page_data = Some(browse_reply);
        st.media.music_page_loading = false;
    });
    fs_frame(&mut rt, &mut t);
    assert!(
        rt.presented("music-browse-track-0").is_some(),
        "New page renders its unique track list above the shelves"
    );

    // Return to Home and record a Radio reply with tracks + identical shelves + duplicate: None.
    rt.update(move |st, _| {
        st.music_open_nav(MusicNav::Home);
        st.record_music_editorial_sections(
            "radio",
            radio_reply.sections,
            !radio_reply.tracks.is_empty(),
            radio_reply.duplicate,
        );
    });
    fs_frame(&mut rt, &mut t);
    assert!(
        rt.presented("music-tab-new").is_some(),
        "New tab must stay visible when data.tracks is non-empty and duplicate is None"
    );
    assert!(
        rt.presented("music-tab-radio").is_some(),
        "Radio tab must stay visible when data.tracks is non-empty and duplicate is None"
    );

    // An explicit host duplicate: Some(true) flag still overrides the content fallback.
    let dup_sections = home_sections.clone();
    rt.update(move |st, _| {
        st.record_music_editorial_sections("browse", dup_sections.clone(), true, Some(true));
        st.record_music_editorial_sections("radio", dup_sections, true, Some(true));
    });
    fs_frame(&mut rt, &mut t);
    assert!(
        rt.presented("music-tab-new").is_none() && rt.presented("music-tab-radio").is_none(),
        "explicit host duplicate: Some(true) still hides the tab even when tracks are present"
    );
}
