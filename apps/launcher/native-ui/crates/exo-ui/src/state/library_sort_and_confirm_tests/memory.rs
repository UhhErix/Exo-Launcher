use super::*;

#[test]
fn memory_leak_regression_10k_music_pushes_stay_bounded() {
    const TINY_PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR4nGP4DwQACfsD/fteaysAAAAASUVORK5CYII=";
    let tiny_png = exo_rpc::base64::decode(TINY_PNG_B64).expect("valid png");

    let cache_dir = std::env::temp_dir().join(format!("exo-ui-leak-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache_dir);
    std::fs::create_dir_all(&cache_dir).expect("cache dir");

    let mut s = AppState::with_demo_games();
    s.remote_cache_dir = Some(cache_dir.clone());
    s.images.borrow_mut().set_budget(2 << 20, 48);
    s.install_waker(Arc::new(|| {}));
    s.room = Room::Library;

    let padded_data_url = format!("data:image/png;base64,{TINY_PNG_B64}");
    let mut music_redraws = 0usize;
    let mut paused_redraws = 0usize;

    for i in 0..10_000usize {
        let track_idx = i / 100;
        let tick = (i % 100) as i64;
        let playing = tick < 80;
        let pos_ms = if playing { tick * 200 } else { 16_000 };
        let url = format!(
            "https://shared.fastly.steamstatic.com/avatars/100/track_{track_idx}.png?ex={i:x}&is=1&hm={:x}",
            i.wrapping_mul(31)
        );
        let cached_path = remote_art::cache_path_for(&cache_dir, &url);
        if !cached_path.is_file() {
            std::fs::write(&cached_path, &tiny_png).expect("write cached art");
        }
        let pb = MusicPlayback {
            provider: "apple".into(),
            source: "apple".into(),
            status: if playing { "playing" } else { "paused" }.into(),
            title: format!("Track {track_idx}"),
            artist: "Artist".into(),
            album: "Album".into(),
            artwork_url: Some(url),
            artwork_data_url: Some(padded_data_url.clone()),
            position_ms: Some(pos_ms),
            duration_ms: Some(180_000),
            position_age_ms: None,
            rate: None,
            seq: None,
            can_play: true,
            can_pause: true,
            can_prev: true,
            can_next: true,
            can_seek: true,
        };
        let redrew = s.apply_host_event(HostEvent::MusicPlayback(Some(pb)));
        if playing {
            if redrew {
                music_redraws += 1;
            }
        } else if tick > 80 && redrew {
            paused_redraws += 1;
        }
        assert!(
            s.media
                .playback
                .as_ref()
                .and_then(|p| p.artwork_data_url.as_ref())
                .is_none()
        );
        if tick == 0 || tick == 10 {
            let _ = s.current_playback_art(1.0);
        }
    }

    assert_eq!(paused_redraws, 0);
    assert!(music_redraws < 2500, "unexpected redraws: {music_redraws}");

    let (entries, bytes, retained_count, retained_bytes) = s.cache_stats();
    let max_entries = s.images.borrow().max_entries();
    let max_bytes = s.images.borrow().max_bytes();
    assert!(entries <= max_entries, "{entries} > {max_entries}");
    assert!(bytes <= max_bytes, "{bytes} > {max_bytes}");
    assert!(
        retained_bytes <= max_bytes,
        "rune retained {retained_bytes} > {max_bytes} ({retained_count} entries)"
    );
    s.on_rest(&mut Tx::default());
    let (_, _, after_rest_retained, _) = s.cache_stats();
    assert_eq!(after_rest_retained, 0);

    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn leaving_library_reaches_idle_without_stuck_room_prune_wake() {
    let mut s = AppState::with_demo_games();
    s.clock_secs = 1.0;
    s.lib.last_rescan_secs = 10_000.0;
    s.switch_room(Room::Discord);
    assert_eq!(s.room, Room::Discord);

    let mut rt = rune::Runtime::new(
        s,
        crate::shell::view,
        (1280.0, 800.0),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(|st, now, tx| {
        st.clock_secs = now;
        let mut changed = st.tick_ui(now, tx);
        changed |= st.tick_library_with_tx(now, Some(tx));
        changed |= st.wp4_tick_with_tx(now, Some(tx));
        changed |= st.music_tick_with_tx(now, Some(tx));
        changed
    });

    rt.frame(1.0);
    rt.settle_all();
    rt.frame(2.0);
    rt.frame(62.0);
    rt.settle_all();
    rt.frame(63.0);

    assert!(
        rt.wake_deadline().is_none(),
        "expected no pending wake 60s after leaving Library, got {:?}",
        rt.wake_deadline()
    );
}

#[test]
fn dependent_timers_schedule_explicit_wakes() {
    let now = 100.0;

    let check_wake = |s: AppState, poll: fn(&mut AppState, f64, &mut Tx) -> bool, t: f64| {
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(poll);
        rt.frame(t);
        rt.wake_deadline()
    };

    let mut s_wp4 = AppState::default();
    s_wp4.wp4.highlight_row = Some(("test-row", now + 3.0));
    assert!(
        check_wake(s_wp4, |st, t, tx| st.wp4_tick_with_tx(t, Some(tx)), now)
            .is_some_and(|d| (d - (now + 3.0)).abs() < 0.01)
    );

    let mut s_music = AppState::default();
    let now_ms = now_unix_ms();
    s_music.media.music_sleep_deadline_ms = Some(now_ms + 5_000);
    assert!(
        check_wake(s_music, |st, t, tx| st.music_tick_with_tx(t, Some(tx)), now)
            .is_some_and(|d| d > now)
    );
}

#[test]
fn m2_m4_web_host_input_zero_commits_and_controller_jitter_coalesced() {
    let mut s = AppState::with_demo_games();
    s.web_host.active = Some(crate::web_host::WebSurfaceKind::SpotifyPlayer);
    let mut rt = rune::Runtime::new(
        s,
        crate::shell::view,
        (1280.0, 800.0),
        rune::Env::new(true, 1.0),
    );
    rt.check_live_only(false);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.016);
    let (cx, cy) = rt
        .find("web-host-viewport")
        .expect("web-host-viewport center");
    let before = rune::commit_generation();
    let skips_before = rt.live_only_events();
    for i in 0..10 {
        rt.pointer_move(cx + i as f32 * 2.0, cy);
        rt.frame(0.016);
    }
    rt.pointer_down(cx, cy);
    rt.frame(0.016);
    for i in 1..=8 {
        rt.pointer_move(cx + i as f32 * 4.0, cy + i as f32);
        rt.frame(0.016);
    }
    rt.pointer_up(cx + 32.0, cy + 8.0);
    rt.frame(0.016);
    assert_eq!(rune::commit_generation() - before, 0);
    assert!(rt.live_only_events() >= skips_before + 18);
}

#[test]
fn l2_l9_any_game_running_and_bounded_caches() {
    let mut s = AppState::with_demo_games();
    assert!(!s.any_game_running);
    s.apply_game_run_state(GameRunStateEvent {
        id: "demo:cyberpunk".into(),
        is_running: true,
        can_stop: true,
    });
    assert!(s.any_game_running);
    s.apply_launch_status(LaunchStatusEvent {
        game_id: "demo:cyberpunk".into(),
        phase: "stopped".into(),
        ok: true,
        ..Default::default()
    });
    assert!(!s.any_game_running);

    for _ in 0..100 {
        s.media
            .music_history
            .push(crate::media_state::MusicNav::Home);
    }
    for i in 0..260 {
        s.media.music_queue_history.push(exo_rpc::PlayerTrack {
            title: format!("t{i}"),
            ..Default::default()
        });
    }

    s.enforce_cache_bounds();

    assert!(s.media.music_history.len() <= MAX_MUSIC_HISTORY);
    assert!(s.media.music_queue_history.len() <= MAX_MUSIC_QUEUE_HISTORY);
}

#[test]
fn on_power_sleep_and_lock_reclaim_caches() {
    let mut s = AppState::with_demo_games();
    let ic = ImageCache::new(Arc::new(|| {}));
    let img = ic.rgba(4, 4, vec![255; 64]);
    s.image_cache = Some(ic);
    s.images.borrow_mut().insert(
        "k1".into(),
        Some(img.clone()),
        CacheRoom::Library,
        64.0,
        1.0,
    );
    let mut rt = rune::Runtime::new(
        s,
        |_, _| rune::el(),
        (100.0, 100.0),
        rune::Env::new(true, 1.0),
    );
    rt.update(|s, tx| s.on_power(rune::PowerEvent::DidWake { user: true }, tx));
    assert_eq!(rt.state.images.borrow().len(), 1);
    rt.update(|s, tx| s.on_power(rune::PowerEvent::ScreenLocked, tx));
    assert_eq!(rt.state.images.borrow().len(), 0);
    rt.state
        .images
        .borrow_mut()
        .insert("k2".into(), Some(img), CacheRoom::Library, 64.0, 1.0);
    rt.update(|s, tx| s.on_power(rune::PowerEvent::WillSleep, tx));
    assert_eq!(rt.state.images.borrow().len(), 0);
}
