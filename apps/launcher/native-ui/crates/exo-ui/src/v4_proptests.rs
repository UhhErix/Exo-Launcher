use crate::downloads;
use crate::game_actions::format_relative_last_played;
use crate::gamepad::stick_direction;
use crate::image_cache::{CacheRoom, ImageLruCache};
use crate::library_look::content_bounds_rgba;
use crate::state::{AppState, HostStatus, LibrarySort, parse_iso_utc_ms};
use crate::whats_new::update_words;
use proptest::prelude::*;
use rune::ImageCache;
use std::sync::Arc;

#[test]
fn c02_core01_update_words_multibyte_char_before_mb_never_panics() {
    let (label, pct) = update_words("Downloading ·12 MB", None);
    assert_eq!(label, "Downloading · 12 MB");
    assert_eq!(pct, None);
}

#[test]
fn c02_core01_format_relative_last_played_utf8_fallback_never_panics() {
    let _ = format_relative_last_played(Some("2020-00-01éextra"));
    let _ = format_relative_last_played(Some("012345678é"));
    let _ = format_relative_last_played(Some("2020-01-01Té2:00:00"));
}

#[test]
fn proof_clock_guard_freezes_relative_timestamps() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    assert_eq!(
        format_relative_last_played(Some("2026-12-07T09:00:00Z")).as_deref(),
        Some("19 hr ago")
    );
    assert_eq!(
        format_relative_last_played(Some("2026-12-07T08:00:00Z")).as_deref(),
        Some("20 hr ago")
    );
}

#[test]
fn core04_image_cache_hot_eviction_blocks_byte_budget_thrash() {
    let ic = ImageCache::new(Arc::new(|| {}));
    let mut cache = ImageLruCache::new(1 << 20, 64);
    let big_a = ic.rgba(512, 384, vec![0x80u8; 512 * 384 * 4]);
    let big_b = ic.rgba(512, 384, vec![0x80u8; 512 * 384 * 4]);
    let _ = big_a.wait();
    let _ = big_b.wait();
    cache.insert("big-a".into(), Some(big_a), CacheRoom::Library, 512.0, 1.0);
    cache.insert("big-b".into(), Some(big_b), CacheRoom::Library, 512.0, 1.0);
    assert!(
        cache.is_hot_evicted("big-a"),
        "CORE-04 byte-budget victim must stay hot-evicted while re-inserting it would overflow max_bytes"
    );
}

#[test]
fn core07_repeated_failures_answer_again() {
    let mut s = AppState::default();
    let mut tx = rune::Tx::default();
    for now in [1.0, 2.0] {
        s.game_failed("game", "Couldn't install", "Disk full while installing");
        assert!(s.answers.tick(now, &mut tx));
    }
    assert!(!s.answers.tick(5.0, &mut tx));
    assert_eq!(
        s.game_answer("game").unwrap().reason(),
        Some("Disk full while installing")
    );
    assert!(s.answers.tick(6.0, &mut tx));
}

#[test]
fn core10_retry_boot_bootstrap_without_rpc_does_not_wedge_connecting() {
    let mut s = AppState::for_host_pipe();
    s.status = HostStatus::Error("disconnected".into());
    s.retry_boot_bootstrap();
    assert!(
        matches!(s.status, HostStatus::Error(_)),
        "CORE-10 retry_boot_bootstrap wedged in {:?}",
        s.status
    );
}

#[test]
fn captures_close_evicts_captures_images() {
    let mut s = AppState::with_demo_games();
    let ic = ImageCache::new(Arc::new(|| {}));
    let img = ic.rgba(64, 64, vec![0x55u8; 64 * 64 * 4]);
    let _ = img.wait();
    s.image_cache = Some(ic);
    s.media.captures_ui.open = true;
    s.images.borrow_mut().insert(
        "cap:test-thumb".into(),
        Some(img),
        CacheRoom::Captures,
        64.0,
        1.0,
    );
    assert_eq!(s.images.borrow().room_count(CacheRoom::Captures), 1);
    s.close_captures();
    assert_eq!(s.images.borrow().room_count(CacheRoom::Captures), 0);
}

#[test]
fn core09_exhaustive_library_sort_wire_id_bijection() {
    for sort in LibrarySort::ALL {
        let id = sort.id();
        assert_eq!(LibrarySort::from_id(id), sort);
        assert!(!sort.label().is_empty());
    }
    assert_eq!(LibrarySort::from_id("unknown-sort-key"), LibrarySort::Title);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 512,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]


    #[test]
    fn prop_c02_core01_update_words_never_panics_on_arbitrary_utf8(
        prefix in prop_oneof![Just("Downloading "), Just("Preparing "), Just("Installing "), Just("")],
        middle in "\\PC{0,24}",
        tail in prop_oneof![Just(" MB"), Just(" KB"), Just("")],
        pct in proptest::option::of(any::<f64>()),
    ) {
        let status = format!("{prefix}{middle}{tail}");
        let (label, frac) = update_words(&status, pct);
        prop_assert!(!label.is_empty());
        if let Some(f) = frac {
            prop_assert!((0.0..=1.0).contains(&f));
        }
    }

    #[test]
    fn prop_c02_c15_core01_parse_iso_utc_ms_safe_on_utf8_calendar_and_tz(
        raw in "\\PC{0,40}",
        year in 1900i32..=2100,
        month in 0u32..=15,
        day in 0u32..=35,
        tz_hours in -1000i64..=1000,
    ) {
        let _ = parse_iso_utc_ms(&raw);
        let stamp = format!("{year:04}-{month:02}-{day:02}T12:00:00Z");
        let parsed = parse_iso_utc_ms(&stamp);
        let valid = (1..=12).contains(&month)
            && day >= 1
            && day <= exo_rpc::local_time::days_in_month(year, month);
        prop_assert_eq!(parsed.is_some(), valid, "stamp={}", stamp);
        let huge_tz = format!("2026-01-01T00:00:00+{}:00", i64::MAX / 2);
        prop_assert_eq!(parse_iso_utc_ms(&huge_tz), None);
        let bad_tz = format!("2026-01-01T00:00:00+{tz_hours}:00");
        if !(0..=23).contains(&tz_hours) {
            prop_assert_eq!(parse_iso_utc_ms(&bad_tz), None);
        }
    }

    #[test]
    fn prop_c09_downloads_format_eta_never_emits_60_minutes(
        done in 0u64..100_000,
        delta in 0u64..20_000,
        bps in 0u64..10,
    ) {
        let total = done.saturating_add(delta);
        let out = downloads::format_eta(done, total, bps);
        if bps == 0 || total <= done {
            prop_assert_eq!(out, None);
        } else {
            let label = out.expect("some eta");
            prop_assert!(
                !label.contains("60 min"),
                "C-09 invalid 60-minute ETA: {} (done={}, total={}, bps={})",
                label,
                done,
                total,
                bps
            );
            prop_assert!(label.ends_with(" left"));
        }
    }

    #[test]
    fn prop_core14_content_bounds_rgba_within_dimensions(
        w in 0u32..48,
        h in 0u32..48,
        rgba in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        let b = content_bounds_rgba(w, h, &rgba);
        prop_assert_eq!(b.full, [w, h]);
        prop_assert!(b.x.saturating_add(b.w) <= w);
        prop_assert!(b.y.saturating_add(b.h) <= h);
    }

    #[test]
    fn prop_core16_stick_direction_cardinal_and_i16_min_safe(
        buttons in any::<u16>(),
        lx in any::<i16>(),
        ly in any::<i16>(),
        focused_before in any::<bool>(),
        focused_after in any::<bool>(),
        gen_before in 0u64..8,
        gen_after in 0u64..8,
        last_seen_gen in 0u64..8,
    ) {
        let (dx, dy) = stick_direction(lx, ly);
        prop_assert!((-1..=1).contains(&dx));
        prop_assert!((-1..=1).contains(&dy));
        prop_assert!(dx == 0 || dy == 0);
        let (ddx, ddy) = crate::gamepad::decode_dpad_axes(buttons);
        prop_assert!((-1..=1).contains(&ddx));
        prop_assert!((-1..=1).contains(&ddy));
        if (buttons & 0x000C) == 0x000C {
            prop_assert_eq!(ddx, 0);
        }
        if (buttons & 0x0003) == 0x0003 {
            prop_assert_eq!(ddy, 0);
        }
        let emit = crate::gamepad::should_emit_gamepad_sample(
            focused_before,
            gen_before,
            focused_after,
            gen_after,
            last_seen_gen,
        );
        let expected = focused_before
            && focused_after
            && gen_before == gen_after
            && gen_after == last_seen_gen;
        prop_assert_eq!(
            emit,
            expected,
            "CORE-16 gamepad emit allowed across focus/gen transition"
        );
    }

    #[test]
    fn prop_c08_core04_image_lru_cache_stateful_invariants(
        ops in proptest::collection::vec((0u8..6, 0u8..16, 0u8..4, 16u32..192), 1..48),
    ) {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut cache = ImageLruCache::new(1 << 20, 10);
        for (op, key_id, room_id, dim) in ops {
            let key = format!("k-{key_id}");
            let room = match room_id {
                0 => CacheRoom::Global,
                1 => CacheRoom::Library,
                2 => CacheRoom::Music,
                _ => CacheRoom::Music,
            };
            match op {
                0 | 1 => {
                    let img = ic.rgba(dim, dim, vec![0x7fu8; (dim as usize) * (dim as usize) * 4]);
                    let _ = img.wait();
                    cache.insert(key, Some(img), room, dim as f32, 1.0);
                }
                2 => {
                    let _ = cache.get(&key, Some(&ic));
                }
                3 => {
                    cache.mark_failed(key, room);
                }
                4 => {
                    cache.evict_room(room);
                }
                _ => {
                    let _ = cache.settle_pending_for_room(room);
                }
            }
            cache.assert_invariants();
            prop_assert!(cache.len() <= cache.max_entries());
            prop_assert!(cache.total_bytes() <= cache.max_bytes());
        }
    }

    #[test]
    fn prop_music_07_0dbc81ae_apply_music_playback_idempotent_without_artwork(
        title in "[a-zA-Z0-9 ]{0,24}",
        artist in "[a-zA-Z0-9 ]{0,24}",
        album in "[a-zA-Z0-9 ]{0,24}",
        playing in any::<bool>(),
        empty_url in any::<bool>(),
        pos_ms in 0i64..300_000,
        dur_ms in 1i64..600_000,
    ) {
        let mut s = AppState::default();
        let pb = exo_rpc::MusicPlayback {
            provider: "spotify".into(),
            source: "page".into(),
            status: if playing { "playing" } else { "paused" }.into(),
            title,
            artist,
            album,
            artwork_url: empty_url.then(String::new),
            artwork_data_url: None,
            position_ms: Some(pos_ms),
            duration_ms: Some(dur_ms),
            ..Default::default()
        };
        let first = s.apply_music_playback(Some(pb.clone()));
        prop_assert!(first, "MUSIC-07 first playback snapshot must trigger redraw");
        let second = s.apply_music_playback(Some(pb));
        prop_assert!(
            !second,
            "MUSIC-07 identical playback without artwork must not dirty UI on repeat"
        );
    }

    #[test]
    fn v5_image_cache_room_budget_eviction_preserves_other_rooms(
        lib_count in 1usize..24,
        music_count in 1usize..12,
        cap_entries in 0usize..12,
    ) {
        let ic = ImageCache::new(Arc::new(|| {}));
        let mut lru = ImageLruCache::new(64 << 20, 128);
        for i in 0..lib_count {
            let img = ic.rgba(4, 4, vec![(i % 250) as u8; 64]);
            let _ = img.wait();
            lru.insert(format!("lib-{i}"), Some(img), CacheRoom::Library, 64.0, 1.0);
        }
        for i in 0..music_count {
            let img = ic.rgba(4, 4, vec![((i + 7) % 250) as u8; 64]);
            let _ = img.wait();
            lru.insert(format!("mus-{i}"), Some(img), CacheRoom::Music, 64.0, 1.0);
        }
        lru.evict_room_to_budget(CacheRoom::Library, 64 << 20, cap_entries);
        prop_assert!(lru.room_count(CacheRoom::Library) <= cap_entries);
        prop_assert_eq!(lru.room_count(CacheRoom::Music), music_count);
    }

    #[test]
    fn v5_bucket_dim_is_monotone_and_bounded(a in 0.0f32..4500.0, b in 0.0f32..4500.0) {
        let lo = a.min(b);
        let hi = a.max(b);
        let b_lo = crate::image_cache::bucket_dim(lo);
        let b_hi = crate::image_cache::bucket_dim(hi);
        prop_assert!(b_lo <= b_hi);
        prop_assert!((64.0..=3840.0).contains(&b_lo));
        prop_assert!((64.0..=3840.0).contains(&b_hi));
        if lo <= 3840.0 {
            prop_assert!(b_lo >= lo);
        }
    }
}

#[test]
fn v5_library_game_hero_flight_and_selection_pill_settle_to_zero_idle_frames() {
    for reduce_motion in [false, true] {
        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = reduce_motion;
        let gid0 = s.games[0].id.clone();
        let gid1 = s.games[1].id.clone();
        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        let mut t = 0.0_f64;
        rt.frame(t);
        rt.settle_all();
        t += 1.0 / 60.0;
        rt.frame(t);

        rt.state.selected_game_id = Some(gid1.clone());
        for _ in 0..30 {
            t += 1.0 / 60.0;
            let _ = rt.frame(t);
        }
        assert!(
            !rt.frame(t + 1.0 / 60.0),
            "selection pill must reach 0 idle frames (reduce_motion={reduce_motion})"
        );

        let open_id = gid0.clone();
        rt.update(move |st, tx| {
            st.select_game_in_library(&open_id, Some(tx));
            st.game_props = Some(crate::game_actions::demo_game_properties());
        });
        for _ in 0..36 {
            t += 1.0 / 60.0;
            let _ = rt.frame(t);
        }
        assert!(
            !rt.frame(t + 1.0 / 60.0),
            "right pane crossfade must reach 0 idle frames (reduce_motion={reduce_motion})"
        );

        let next_id = gid1.clone();
        rt.update(move |st, tx| {
            st.select_game_in_library(&next_id, Some(tx));
        });
        for _ in 0..36 {
            t += 1.0 / 60.0;
            let _ = rt.frame(t);
        }
        assert!(
            !rt.frame(t + 1.0 / 60.0),
            "second game selection crossfade must reach 0 idle frames (reduce_motion={reduce_motion})"
        );
    }
}
