use super::*;

#[test]
fn capture_failure_answers_with_the_host_sentence() {
    let mut s = AppState::with_demo_games();
    s.capture_act_settled(Some(ActionResult {
        ok: false,
        message: Some("Exo Capture is not installed.".into()),
        ..ActionResult::default()
    }));
    assert_eq!(
        s.answers.get("top-capture-btn").unwrap().reason(),
        Some("Exo Capture is not installed.")
    );

    s.capture_act_settled(None);
    assert_eq!(
        s.answers.get("top-capture-btn").unwrap().reason(),
        Some("Exo couldn’t reach Exo Capture. Try again.")
    );
    s.answers.clear("top-capture-btn");
    s.capture_act_settled(Some(ActionResult {
        ok: true,
        ..ActionResult::default()
    }));
    assert!(s.answers.get("top-capture-btn").is_none());
}

fn start_reply(ok: bool, state: &str, message: Option<&str>) -> PlayerStartReply {
    PlayerStartReply {
        ok,
        state: state.into(),
        message: message.map(Into::into),
        ..Default::default()
    }
}

#[test]
fn music_start_loading_retries_fast_then_loads_views_when_ready() {
    let mut media = MediaState::empty_for_host();
    media.music_service = MusicService::Apple;

    let first =
        apply_music_start_reply(&mut media, true, Ok(start_reply(true, "loading", None)), 0);
    assert_eq!(media.music_room_state, MusicRoomState::Loading);
    assert_eq!(
        first,
        MusicStartAction::RetryAfter {
            delay_ms: MUSIC_START_FAST_POLL_MS,
            next_attempt: 1,
        }
    );

    let slow = apply_music_start_reply(
        &mut media,
        true,
        Ok(start_reply(true, "loading", None)),
        MUSIC_START_FAST_ATTEMPTS,
    );
    assert_eq!(
        slow,
        MusicStartAction::RetryAfter {
            delay_ms: MUSIC_START_SLOW_POLL_MS,
            next_attempt: MUSIC_START_FAST_ATTEMPTS + 1,
        }
    );

    let ready =
        apply_music_start_reply(&mut media, true, Ok(start_reply(true, "running", None)), 2);
    assert_eq!(media.music_room_state, MusicRoomState::Running);
    assert_eq!(ready, MusicStartAction::LoadViews);
}

#[test]
fn music_start_stops_when_left_room_or_attempt_limit_reached() {
    let mut media = MediaState::empty_for_host();
    media.music_service = MusicService::Apple;

    let left =
        apply_music_start_reply(&mut media, false, Ok(start_reply(true, "loading", None)), 0);
    assert_eq!(left, MusicStartAction::Stop);
    assert_eq!(media.music_room_state, MusicRoomState::Loading);

    let timed_out = apply_music_start_reply(
        &mut media,
        true,
        Ok(start_reply(true, "loading", None)),
        MUSIC_START_MAX_ATTEMPTS,
    );
    assert_eq!(timed_out, MusicStartAction::Stop);
    assert!(
        matches!(media.music_room_state, MusicRoomState::Error(ref msg) if msg.contains("Apple Music"))
    );
}

#[test]
fn music_start_keeps_running_on_transient_loading_and_polls_pending_sign_in() {
    let mut media = MediaState::demo();
    let retry =
        apply_music_start_reply(&mut media, true, Ok(start_reply(true, "loading", None)), 0);
    assert_eq!(media.music_room_state, MusicRoomState::Running);
    assert_eq!(
        retry,
        MusicStartAction::RetryAfter {
            delay_ms: MUSIC_START_FAST_POLL_MS,
            next_attempt: 1,
        }
    );

    let idle_signed_out = apply_music_start_reply(
        &mut media,
        true,
        Ok(start_reply(true, "signedOut", None)),
        0,
    );
    assert_eq!(media.music_room_state, MusicRoomState::SignedOut);
    assert_eq!(idle_signed_out, MusicStartAction::Stop);

    media.music_sign_in_pending = true;
    let polling_signed_out = apply_music_start_reply(
        &mut media,
        true,
        Ok(start_reply(true, "signedOut", None)),
        0,
    );
    assert_eq!(
        polling_signed_out,
        MusicStartAction::RetryAfter {
            delay_ms: MUSIC_SIGN_IN_POLL_MS,
            next_attempt: 1,
        }
    );

    let completed =
        apply_music_start_reply(&mut media, true, Ok(start_reply(true, "running", None)), 1);
    assert_eq!(completed, MusicStartAction::LoadViews);
    assert!(!media.music_sign_in_pending);
}

#[test]
fn sync_music_service_clears_views_and_bumps_generation_on_change() {
    let mut s = AppState::default();
    assert_eq!(s.media.music_service, MusicService::Apple);
    assert!(!s.media.music_home_sections.is_empty());
    let before_gen = s.media.music_start_gen;

    s.media.music_library_inflight = Some("albums".into());
    s.media.music_player_inflight = true;
    s.media.music_playback_inflight = true;
    s.settings
        .ui_prefs
        .insert("exo.musicWebService".into(), json!("spotify"));
    s.sync_music_service_from_settings();

    assert_eq!(s.media.music_service, MusicService::Spotify);
    assert_eq!(s.media.music_room_state, MusicRoomState::Loading);
    assert!(s.media.music_library_inflight.is_none());
    assert!(!s.media.music_player_inflight);
    assert!(!s.media.music_playback_inflight);
    assert!(s.media.music_home_sections.is_empty());
    assert!(s.media.music_recent.is_empty());
    assert!(s.media.music_library.is_empty());
    assert!(s.media.playback.is_none());
    assert_ne!(s.media.music_start_gen, before_gen);
}

#[test]
fn page_control_ok_skips_follow_up_rpcs() {
    let engine_pb = MusicPlayback {
        provider: "apple".into(),
        status: "playing".into(),
        title: "Song".into(),
        ..Default::default()
    };
    let page_pb = MusicPlayback {
        source: "page".into(),
        status: "playing".into(),
        title: "Song".into(),
        ..Default::default()
    };
    assert!(!needs_music_playback_refresh(true, Some(&engine_pb)));
    assert!(!needs_music_playback_refresh(true, Some(&page_pb)));
    assert!(!needs_music_playback_refresh(true, None));
}

#[test]
fn failed_or_headless_control_requests_single_playback_refresh() {
    let engine_pb = MusicPlayback {
        provider: "apple".into(),
        status: "playing".into(),
        title: "Song".into(),
        ..Default::default()
    };
    let gsmtc_pb = MusicPlayback {
        source: "session".into(),
        status: "playing".into(),
        title: "Song".into(),
        ..Default::default()
    };
    assert!(needs_music_playback_refresh(false, Some(&engine_pb)));
    assert!(needs_music_playback_refresh(false, None));
    assert!(needs_music_playback_refresh(true, Some(&gsmtc_pb)));
}

#[test]
fn music_control_flips_playback_optimistically() {
    let mut s = AppState::default();
    s.media.playback = Some(MusicPlayback {
        source: "page".into(),
        status: "playing".into(),
        title: "Song".into(),
        ..Default::default()
    });
    s.music_control("toggle");
    assert_eq!(s.media.playback.as_ref().unwrap().status, "paused");
    s.music_control("toggle");
    assert_eq!(s.media.playback.as_ref().unwrap().status, "playing");
    s.music_control("pause");
    assert_eq!(s.media.playback.as_ref().unwrap().status, "paused");
    s.music_control("play");
    assert_eq!(s.media.playback.as_ref().unwrap().status, "playing");
}

#[test]
fn music_play_pending_clears_on_playing_or_fails_after_timeout() {
    let mut s = AppState::default();
    s.status = HostStatus::Connected;
    s.media.playback = None;
    s.media.music_service = MusicService::Apple;
    s.media.music_clock_s = 10.0;

    // Starting context enters pending state with a 12s deadline.
    s.music_play_context("am:albums:697194953");
    assert!(s.media.music_play_pending.is_some());

    // Still pending before deadline.
    s.music_tick(15.0);
    assert!(s.media.music_play_pending.is_some());
    assert!(s.media.music_bar_failed.is_none());

    // Past deadline without playing -> clear failure in both dock and room.
    assert!(s.music_tick(23.0));
    assert!(s.media.music_play_pending.is_none());
    assert!(s.media.music_bar_failed.is_some());
    assert!(s.media.music_page_failed.is_some());

    // Starting again and receiving playing playback clears pending and failure.
    s.music_play_context("am:albums:697194953");
    assert!(s.media.music_play_pending.is_some());
    s.apply_music_playback(Some(MusicPlayback {
        provider: "applemusic".into(),
        source: "page".into(),
        status: "playing".into(),
        title: "One More Time".into(),
        artist: "Daft Punk".into(),
        ..Default::default()
    }));
    assert!(s.media.music_play_pending.is_none());
    assert!(s.media.music_bar_failed.is_none());
    assert!(s.media.music_page_failed.is_none());
}

#[test]
fn share_urls_and_act_encoding_match_react_adapters() {
    assert_eq!(
        spotify_share_url("spotify:track:4uLU6hMCjMI75M1A2tKUQC").as_deref(),
        Some("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC")
    );
    assert_eq!(
        spotify_share_url("spotify:user:erix:playlist:37i9dQZF1DXcBWIGoYBM5M").as_deref(),
        Some("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M")
    );
    assert_eq!(spotify_share_url("spotify:folder:abc"), None);

    assert_eq!(
        youtube_share_url("ytm:track:dQw4w9WgXcQ").as_deref(),
        Some("https://music.youtube.com/watch?v=dQw4w9WgXcQ")
    );
    assert_eq!(
        youtube_share_url("ytm:playlist:VLPL12345").as_deref(),
        Some("https://music.youtube.com/playlist?list=PL12345")
    );
    assert_eq!(
        youtube_share_url("ytm:artist:UC12345").as_deref(),
        Some("https://music.youtube.com/channel/UC12345")
    );

    let sp_del = encode_act_params(
        MusicService::Spotify,
        "deletePlaylist",
        json!({ "uri": "spotify:playlist:123" }),
    );
    assert_eq!(sp_del["action"], "like");
    assert_eq!(sp_del["on"], false);

    let yt_create = encode_act_params(
        MusicService::YouTube,
        "createPlaylist",
        json!({ "name": "Chill", "description": "Late night", "privacy": "PRIVATE" }),
    );
    assert_eq!(yt_create["action"], "createPlaylist");
    let parsed: Value = serde_json::from_str(yt_create["text"].as_str().unwrap()).unwrap();
    assert_eq!(parsed["name"], "Chill");
    assert_eq!(parsed["privacy"], "PRIVATE");
}

#[test]
fn lyrics_clock_and_crash_leash() {
    let lines = vec![
        LyricsLine {
            start: 5000.0,
            text: "First".into(),
            ..Default::default()
        },
        LyricsLine {
            start: 12000.0,
            text: "Second".into(),
            ..Default::default()
        },
    ];
    assert_eq!(lyrics_active_index(&lines, true, Some(4000.0)), None);
    assert_eq!(lyrics_active_index(&lines, true, Some(5500.0)), Some(0));
    assert_eq!(lyrics_active_index(&lines, true, Some(15000.0)), Some(1));
    assert_eq!(lyrics_active_index(&lines, false, Some(15000.0)), None);
    let gaps = lyrics_gaps(&lines);
    assert_eq!(gaps[0], Some((0.0, 5000.0)));

    let mut s = AppState::default();
    s.switch_room(Room::Music);
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_clock_s = 100.0;
    let ev = MusicStatusEvent {
        service: "spotify".into(),
        state: "error".into(),
        ..Default::default()
    };
    assert!(s.on_music_status(ev.clone()));
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_clock_s = 110.0;
    assert!(s.on_music_status(ev.clone()));
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_clock_s = 120.0;
    assert!(s.on_music_status(ev));
    assert!(matches!(s.media.music_room_state, MusicRoomState::Error(_)));
}

#[test]
fn sleep_timer_and_mute_restore_behave_like_react() {
    let mut s = AppState::default();
    s.media.music_volume = 0.62;
    s.media.music_last_audible_volume = 0.62;
    s.music_toggle_mute();
    assert!(s.media.music_muted);
    assert_eq!(s.media.music_volume, 0.0);
    s.music_toggle_mute();
    assert!(!s.media.music_muted);
    assert!((s.media.music_volume - 0.62).abs() < 1e-6);

    s.music_set_sleep_minutes(Some(30));
    assert!(s.media.sleep_minutes_left().is_some());
    s.media.music_sleep_deadline_ms = Some(now_epoch_ms() - 1000);
    s.media.playback = Some(MusicPlayback {
        status: "playing".into(),
        title: "Track".into(),
        ..Default::default()
    });
    assert!(s.music_tick(1.0));
    assert!(s.media.music_sleep_deadline_ms.is_none());
    assert_eq!(s.media.playback.as_ref().unwrap().status, "paused");
}

#[test]
fn lyric_word_color_position_and_seek_guard_non_finite_and_overflow() {
    let extreme = exo_rpc::LyricsWord {
        start: -1e308,
        end: 1e308,
        text: "x".into(),
        bg: false,
    };
    let c = lyric_word_color(&extreme, 1e307);
    assert!(c.a.is_finite() && (0.0..=1.0).contains(&c.a));
    let c_nan = lyric_word_color(&extreme, f64::NAN);
    assert!(c_nan.a.is_finite() && (0.0..=1.0).contains(&c_nan.a));

    let (fill, thumb) = slider_live_geometry_h(f32::INFINITY, 0.0, f32::NAN);
    assert!(fill.iter().all(|v| v.is_finite() && *v >= 0.0));
    assert!(thumb.iter().all(|v| v.is_finite()));

    let pb_inf_rate = MusicPlayback {
        status: "playing".into(),
        position_ms: Some(1000),
        duration_ms: None,
        rate: Some(f64::INFINITY),
        ..Default::default()
    };
    let pos = music_position_ms(&pb_inf_rate, 10.0, 10.0).unwrap();
    assert!(pos.is_finite() && pos >= 0.0);

    let mut s = AppState::default();
    s.media.playback = Some(MusicPlayback {
        status: "playing".into(),
        title: "Song".into(),
        position_ms: Some(5_000),
        duration_ms: Some(60_000),
        can_seek: true,
        ..Default::default()
    });
    s.music_seek_ms(f64::NAN);
    assert_eq!(s.media.playback.as_ref().unwrap().position_ms, Some(5_000));
    s.music_seek_ms(999_999.0);
    assert_eq!(s.media.playback.as_ref().unwrap().position_ms, Some(60_000));
    assert!(!s.music_seek_by_ms(f64::NAN));
}

#[test]
fn volume_guards_nan_overflow_and_bounded_track_override_maps() {
    assert!(NormalizedVolume::new(f64::NAN).is_none());
    assert!(NormalizedVolume::new(f64::INFINITY).is_none());
    assert_eq!(NormalizedVolume::new(-0.4).unwrap().get(), 0.0);
    assert_eq!(NormalizedVolume::new(2.5).unwrap().get(), 1.0);

    let mut s = AppState::default();
    s.music_set_volume(0.5, None);
    s.music_set_volume(f64::NAN, None);
    assert!((s.media.music_volume - 0.5).abs() < 1e-9);
    s.music_step_volume_pct(i32::MAX);
    assert_eq!(s.media.music_volume, 1.0);
    s.music_step_volume_pct(i32::MIN);
    assert_eq!(s.media.music_volume, 0.0);

    for i in 0..(MAX_TRACK_OVERRIDE_ENTRIES + 50) {
        set_track_override(&mut s.media.music_track_likes, format!("u:{i}"), true);
        assert!(s.media.music_track_likes.len() <= MAX_TRACK_OVERRIDE_ENTRIES);
    }
    for i in 0..(MAX_MUSIC_HISTORY + 16) {
        s.music_open_nav(MusicNav::Collection {
            uri: format!("spotify:album:{i}"),
            kind: "album".into(),
            title: format!("A{i}"),
            edit: false,
        });
        assert!(s.media.music_history.len() <= MAX_MUSIC_HISTORY);
    }
}

#[test]
fn cover_validation_and_lyrics_sanitization_guard_oversized_sos_and_unsorted() {
    let mut too_big = vec![0u8; MAX_COVER_UPLOAD_BYTES + 1];
    too_big[0] = 0xFF;
    too_big[1] = 0xD8;
    assert!(validate_cover_image(&too_big).is_err());

    let mut sos_with_fake_sof = vec![0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02];
    sos_with_fake_sof.extend_from_slice(&[
        0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x02, 0x00, 0x02, 0x00, 0x01, 0x01, 0x11, 0x00,
    ]);
    sos_with_fake_sof.resize(32, 0);
    assert!(validate_cover_image(&sos_with_fake_sof).is_err());

    let unsorted = vec![
        LyricsLine {
            start: f64::NAN,
            text: "bad".into(),
            ..Default::default()
        },
        LyricsLine {
            start: 10_000.0,
            text: "second".into(),
            ..Default::default()
        },
        LyricsLine {
            start: 5_000.0,
            text: "first".into(),
            ..Default::default()
        },
    ];
    assert_eq!(lyrics_active_index(&unsorted, true, Some(6_000.0)), Some(2));
    assert_eq!(lyrics_active_index(&unsorted, true, Some(f64::NAN)), None);
    let clean = sanitize_lyrics_lines(unsorted, true);
    assert_eq!(clean.len(), 2);
    assert_eq!(clean[0].text, "first");
    assert_eq!(clean[1].text, "second");
}

#[test]
fn exhaustive_music_03_needs_playback_refresh_and_service_enums_514993d1() {
    let sources = ["", "engine", "page", "PAGE", "bridge", "system"];
    let providers = ["", "apple", "spotify", "youtube"];
    for ok in [false, true] {
        assert_eq!(needs_music_playback_refresh(ok, None), !ok);
        for src in sources {
            let expected = !ok || (!src.is_empty() && !src.eq_ignore_ascii_case("page"));
            for prov in providers {
                let pb = MusicPlayback {
                    source: src.into(),
                    provider: prov.into(),
                    status: "playing".into(),
                    title: "Track".into(),
                    ..Default::default()
                };
                assert_eq!(
                    needs_music_playback_refresh(ok, Some(&pb)),
                    expected,
                    "514993d1 regression for ok={ok} src={src} prov={prov}"
                );
            }
        }
    }
    for svc in [
        MusicService::Spotify,
        MusicService::Apple,
        MusicService::YouTube,
    ] {
        assert_eq!(MusicService::from_pref(Some(svc.id())), svc);
        assert!(!svc.label().is_empty());
        assert!(!svc.liked_name().is_empty());
        assert!(svc.view_method().is_some());
        assert!(svc.act_method().is_some());
    }
    for panel in [
        MusicPanel::NowPlaying,
        MusicPanel::Queue,
        MusicPanel::Devices,
        MusicPanel::Sound,
    ] {
        assert!(!panel.label().is_empty());
    }
}

proptest::proptest! {
    #[test]
    fn prop_music_02_start_reply_bounds_and_service_switch_4c6ebe1b(
        in_room in proptest::bool::ANY,
        sign_in_pending in proptest::bool::ANY,
        attempt in 0u32..360u32,
        ok in proptest::bool::ANY,
        status_idx in 0usize..6usize,
        is_err in proptest::bool::ANY,
    ) {
        let statuses = ["running", "loading", "starting", "signedOut", "notPremium", "error"];
        let status = statuses[status_idx];
        let mut media = MediaState::empty_for_host();
        media.music_sign_in_pending = sign_in_pending;
        let res = if is_err {
            Err("rpc timeout".into())
        } else {
            Ok(start_reply(ok, status, None))
        };
        let action = apply_music_start_reply(&mut media, in_room, res, attempt);
        if !in_room {
            let is_retry = matches!(action, MusicStartAction::RetryAfter { .. });
            proptest::prop_assert!(!is_retry);
        }
        match action {
                MusicStartAction::LoadViews => {
                    proptest::prop_assert!(!is_err && ok && status == "running");
                    proptest::prop_assert!(!media.music_sign_in_pending);
                }
                MusicStartAction::RetryAfter { next_attempt, delay_ms } => {
                    proptest::prop_assert_eq!(next_attempt, attempt + 1);
                    proptest::prop_assert!(delay_ms > 0);
                    let cap = if sign_in_pending
                        && !is_err
                        && (status == "signedOut" || status == "notPremium")
                    {
                        MUSIC_SIGN_IN_MAX_ATTEMPTS
                    } else {
                        MUSIC_START_MAX_ATTEMPTS
                    };
                    proptest::prop_assert!(attempt < cap);
                }
                MusicStartAction::Stop => {}
        }
    }

    #[test]
    fn prop_music_04_home_load_failure_survives_recent_items_5ef1db73(
        recent_count in 0usize..6usize,
        err_suffix in "[a-z ]{1,24}",
        recent_first in proptest::bool::ANY,
    ) {
        let mut s = AppState::default();
        s.media.music_home_sections.clear();
        s.media.music_recent.clear();
        s.media.music_home_loading = true;
        s.media.music_home_error = None;
        let recent: Vec<PlayerCard> = (0..recent_count)
            .map(|i| PlayerCard {
                uri: format!("spotify:album:{i}"),
                kind: "album".into(),
                title: format!("Album {i}"),
                ..Default::default()
            })
            .collect();
        let err_msg = format!("err {err_suffix}");
        if recent_first {
            s.apply_music_recent(recent, true);
            s.fail_music_home_load(Some(err_msg));
        } else {
            s.fail_music_home_load(Some(err_msg));
            s.apply_music_recent(recent, true);
        }
        proptest::prop_assert!(!s.media.music_home_loading);
        proptest::prop_assert!(
            s.media.music_home_error.is_some(),
            "5ef1db73: music_home_error must stay set when sections are empty"
        );
    }

    #[test]
    fn prop_music_07_apply_music_playback_idempotent_0dbc81ae(
        title in "[a-zA-Z0-9 ]{0,24}",
        artist in "[a-zA-Z0-9 ]{0,24}",
        playing in proptest::bool::ANY,
        pos in proptest::option::of(0i64..600_000i64),
        dur in proptest::option::of(0i64..600_000i64),
    ) {
        let mut s = AppState::default();
        let pb = MusicPlayback {
            status: if playing { "playing" } else { "paused" }.into(),
            title,
            artist,
            artwork_url: Some("https://i.scdn.co/image/proptest".into()),
            position_ms: pos,
            duration_ms: dur,
            ..Default::default()
        };
        let _ = s.apply_music_playback(Some(pb.clone()));
        let second = s.apply_music_playback(Some(pb));
        proptest::prop_assert!(!second, "0dbc81ae: identical playback must not dirty UI");
    }

    #[test]
    fn prop_music_10_lyric_word_color_finite_and_monotonic_913d90ae(
        start in proptest::num::f64::ANY,
        end in proptest::num::f64::ANY,
        pos_ms in proptest::num::f64::ANY,
        bg in proptest::bool::ANY,
        s_fin in 0.0f64..100_000.0f64,
        span in 0.0f64..20_000.0f64,
        t1 in 0.0f64..1.0f64,
        t2 in 0.0f64..1.0f64,
    ) {
        let w_any = exo_rpc::LyricsWord {
            start,
            end,
            text: "w".into(),
            bg,
        };
        let c = lyric_word_color(&w_any, pos_ms);
        proptest::prop_assert!(c.r.is_finite() && c.g.is_finite() && c.b.is_finite() && c.a.is_finite());
        proptest::prop_assert!((0.0..=1.0).contains(&c.a));

        let w_ord = exo_rpc::LyricsWord {
            start: s_fin,
            end: s_fin + span,
            text: "w".into(),
            bg,
        };
        let (lo, hi) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
        let c1 = lyric_word_color(&w_ord, s_fin + span * lo);
        let c2 = lyric_word_color(&w_ord, s_fin + span * hi);
        proptest::prop_assert!(c1.a <= c2.a + 1e-6);
    }

    #[test]
    fn prop_m03_m08_volume_normalization_step_and_map_caps_8c3212a5(
        level in proptest::num::f64::ANY,
        step_pct in proptest::num::i32::ANY,
        muted in proptest::option::of(proptest::bool::ANY),
    ) {
        let mut s = AppState::default();
        s.music_set_volume(level, muted);
        proptest::prop_assert!(s.media.music_volume.is_finite());
        proptest::prop_assert!((0.0..=1.0).contains(&s.media.music_volume));
        if let Some(norm) = NormalizedVolume::new(level) {
            proptest::prop_assert!((0.0..=1.0).contains(&norm.get()));
            proptest::prop_assert_eq!(s.media.music_volume, norm.get());
        } else {
            proptest::prop_assert!(!level.is_finite());
        }
        s.music_step_volume_pct(step_pct);
        proptest::prop_assert!(s.media.music_volume.is_finite());
        proptest::prop_assert!((0.0..=1.0).contains(&s.media.music_volume));
    }

    #[test]
    fn prop_m04_lyrics_sanitize_and_active_index_f0ed5d4f(
        starts in proptest::collection::vec(proptest::num::f64::ANY, 0..32),
        pos in proptest::option::of(proptest::num::f64::ANY),
        synced in proptest::bool::ANY,
    ) {
        let raw_lines: Vec<LyricsLine> = starts
            .into_iter()
            .enumerate()
            .map(|(i, start)| LyricsLine {
                start,
                text: format!("L{i}"),
                words: vec![exo_rpc::LyricsWord {
                    start,
                    end: start + 100.0,
                    text: "w".into(),
                    bg: false,
                }],
                agent: None,
            })
            .collect();
        let raw_active = lyrics_active_index(&raw_lines, synced, pos);
        if let Some(idx) = raw_active {
            proptest::prop_assert!(synced);
            proptest::prop_assert!(idx < raw_lines.len());
            let p = pos.unwrap();
            proptest::prop_assert!(p.is_finite());
            proptest::prop_assert!(raw_lines[idx].start.is_finite());
            proptest::prop_assert!(raw_lines[idx].start <= p);
        }
        let clean = sanitize_lyrics_lines(raw_lines, true);
        for pair in clean.windows(2) {
            proptest::prop_assert!(pair[0].start.is_finite() && pair[1].start.is_finite());
            proptest::prop_assert!(pair[0].start <= pair[1].start);
        }
        for line in &clean {
            for w in &line.words {
                proptest::prop_assert!(w.start.is_finite() && w.end.is_finite() && w.end >= w.start);
            }
        }
    }

    #[test]
    fn prop_m05_validate_cover_image_arbitrary_bytes_f0ed5d4f(
        bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..256),
        w in 0u16..2048u16,
        h in 0u16..2048u16,
    ) {
        if let Ok(encoded) = validate_cover_image(&bytes) {
            proptest::prop_assert!(encoded.starts_with("data:image/jpeg;base64,"));
            proptest::prop_assert!(bytes.len() >= 24 && bytes.len() <= MAX_COVER_UPLOAD_BYTES);
        }
        let mut jpeg = vec![
            0xFF, 0xD8,
            0xFF, 0xC0, 0x00, 0x0B, 0x08,
            (h >> 8) as u8, (h & 0xFF) as u8,
            (w >> 8) as u8, (w & 0xFF) as u8,
            0x01, 0x01, 0x11, 0x00,
            0xFF, 0xDA, 0x00, 0x02,
        ];
        jpeg.resize(32, 0);
        let res = validate_cover_image(&jpeg);
        if u32::from(w).min(u32::from(h)) >= 300 {
            proptest::prop_assert!(res.is_ok());
        } else {
            proptest::prop_assert!(res.is_err());
        }
    }

    #[test]
    fn prop_m06_m07_position_seek_slider_and_drift_913d90ae(
        pos_ms in proptest::option::of(proptest::num::i64::ANY),
        dur_ms in proptest::option::of(proptest::num::i64::ANY),
        rate in proptest::option::of(proptest::num::f64::ANY),
        anchor_s in proptest::num::f64::ANY,
        now_s in proptest::num::f64::ANY,
        playing in proptest::bool::ANY,
        slider_w in proptest::num::f32::ANY,
        slider_frac in proptest::num::f32::ANY,
        slider_h in proptest::num::f32::ANY,
    ) {
        let pb = MusicPlayback {
            status: if playing { "playing" } else { "paused" }.into(),
            position_ms: pos_ms,
            duration_ms: dur_ms,
            rate,
            ..Default::default()
        };
        if let Some(p) = music_position_ms(&pb, anchor_s, now_s) {
            proptest::prop_assert!(p.is_finite() && p >= 0.0);
            if let Some(d) = dur_ms && d > 0 {
                proptest::prop_assert!(p <= d as f64);
            }
        }
        let _ = format_time_clock(pos_ms.map(|p| p as f64));
        let _ = format_remaining_clock(pos_ms.map(|p| p as f64), dur_ms);

        let (fill, thumb) = slider_live_geometry_h(slider_w, slider_frac, slider_h);
        proptest::prop_assert!(fill.iter().all(|v| v.is_finite() && *v >= 0.0));
        proptest::prop_assert!(thumb.iter().all(|v| v.is_finite()));

    }
}

#[test]
fn slider_live_geometry_h_does_not_overflow_near_f32_max() {
    let (fill, thumb) = slider_live_geometry_h(3.1149621e38, 1.0, 4.0);
    assert!(fill.iter().all(|v| v.is_finite() && *v >= 0.0));
    assert!(thumb.iter().all(|v| v.is_finite()));
    let (fill_max, thumb_max) = slider_live_geometry_h(f32::MAX, 1.0, 4.0);
    assert!(fill_max.iter().all(|v| v.is_finite() && *v >= 0.0));
    assert!(thumb_max.iter().all(|v| v.is_finite()));
}

#[test]
fn slider_live_geometry_leaves_the_saved_degenerate_tracks_empty() {
    for (width, fraction) in [(2.183212e38, 436103.28), (1.9235255e38, 515860.66)] {
        let (fill, thumb) = slider_live_geometry_h(width, fraction, 0.0);
        assert_eq!(fill, [0.0; 4]);
        assert_eq!(thumb[0], 0.0);
        assert!(thumb[1].is_finite());
    }
    for width in [0.0, f32::MIN_POSITIVE] {
        let (fill, thumb) = slider_live_geometry_h(width, 1.0, exo_kit::SLIDER_TRACK);
        assert_eq!(fill[2], 0.0);
        assert_eq!(thumb[0], 0.0);
    }
}
