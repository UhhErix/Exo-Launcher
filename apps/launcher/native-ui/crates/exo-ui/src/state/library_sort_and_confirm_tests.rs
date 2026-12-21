use super::artwork::{ART_SETTLE_POLL_SECS, ART_UPLOAD_LOOKS, light_logo_rgba};
use super::memory::{MAX_MUSIC_HISTORY, MAX_MUSIC_QUEUE_HISTORY};
use super::*;

fn mk_game(
    id: &str,
    title: &str,
    installed: bool,
    owned: bool,
    last_played_utc: Option<&str>,
) -> Game {
    Game {
        id: id.into(),
        title: title.into(),
        store: "steam".into(),
        stores: vec!["steam".into()],
        installed,
        owned,
        last_played_utc: last_played_utc.map(str::to_string),
        ..Default::default()
    }
}

#[test]
fn current_open_id_tracks_the_active_copy_even_when_a_refresh_removes_it() {
    let mut s = AppState::default();
    let mut card = mk_game("steam:a", "Title", true, true, None);
    card.playtime_minutes = 7;
    card.variants = vec![
        exo_rpc::GameVariant {
            id: card.id.clone(),
            store: "old".into(),
            ..Default::default()
        },
        exo_rpc::GameVariant {
            id: "gog:b".into(),
            store: "gog".into(),
            playtime_minutes: Some(11),
            ..Default::default()
        },
    ];
    s.selected_game_id = Some(card.id.clone());
    s.games = vec![card];
    for copies in [2, 1, 0] {
        s.games[0].variants.truncate(copies);
        for source in [None, Some("steam:a"), Some("gog:b"), Some("missing")] {
            s.game_page.selected_variant_id = source.map(str::to_owned);
            let other = copies == 2 && source == Some("gog:b");
            let view = s.active_game_view(&s.games[0]);
            let expected = if other {
                ("gog:b", "gog", false, 11)
            } else {
                ("steam:a", "steam", true, 7)
            };
            assert_eq!(
                (
                    view.id.as_str(),
                    view.store.as_str(),
                    view.installed,
                    view.playtime_minutes
                ),
                expected
            );
            assert_eq!(s.current_open_game_id().as_deref(), Some(view.id.as_str()));
            assert_eq!(view.title, "Title");
            assert_eq!(s.games[0].id, "steam:a");
        }
    }
    s.games.clear();
    assert_eq!(s.current_open_game_id().as_deref(), Some("steam:a"));
    s.selected_game_id = None;
    assert_eq!(s.current_open_game_id(), None);
}

#[test]
fn last_launched_sort_matches_react_timestamps_tiebreaks_and_hygiene() {
    let mut s = AppState::with_demo_games();
    s.settings.show_library_tools = false;
    s.settings.hidden_games = vec!["steam:hidden".into()];
    s.recent_ids = vec!["steam:tie-first".into(), "steam:tie-second".into()];
    s.sort = LibrarySort::LastLaunched;
    s.games = vec![
        mk_game(
            "steam:older-z",
            "Older Z",
            true,
            true,
            Some("2026-04-10T10:00:00Z"),
        ),
        mk_game(
            "steam:newer-frac",
            "Newer Fractional",
            false,
            true,
            Some("2026-04-10T10:00:00.5000000Z"),
        ),
        mk_game(
            "steam:offset",
            "Offset Newer",
            false,
            true,
            Some("2026-04-10T12:00:01+02:00"),
        ),
        mk_game("steam:never-b", "Beta Never", true, true, None),
        mk_game("steam:never-a", "alpha never", false, true, None),
        mk_game("steam:tie-second", "Tie Alpha", true, true, None),
        mk_game("steam:tie-first", "Tie Zulu", false, true, None),
        mk_game(
            "steam:hidden",
            "Hidden Game",
            true,
            true,
            Some("2026-05-01T00:00:00Z"),
        ),
        mk_game(
            "steam:demo",
            "Cool Game Demo",
            true,
            true,
            Some("2026-05-02T00:00:00Z"),
        ),
        mk_game(
            "steam:unowned",
            "Not Owned",
            false,
            false,
            Some("2026-05-03T00:00:00Z"),
        ),
    ];

    let ids: Vec<&str> = s
        .filtered_games()
        .into_iter()
        .map(|g| g.id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            "steam:offset",
            "steam:newer-frac",
            "steam:older-z",
            "steam:tie-first",
            "steam:tie-second",
            "steam:never-a",
            "steam:never-b",
        ]
    );
}

#[test]
fn confirm_button_arms_disarms_on_escape_timeout_and_fires_on_second_press() {
    let mut s = AppState::with_demo_games();
    let mut tx = Tx::default();
    assert!(!s.is_confirm_armed("gp-uninstall"));

    s.arm_or_confirm_game_uninstall("demo:cyberpunk", &mut tx);
    assert!(s.is_confirm_armed("gp-uninstall"));
    assert!(s.feedback.invoked.is_none());

    assert!(s.dismiss_top_layer());
    assert!(!s.is_confirm_armed("gp-uninstall"));

    s.clock_secs = 10.0;
    s.arm_or_confirm_game_uninstall("demo:cyberpunk", &mut tx);
    assert!(s.is_confirm_armed("gp-uninstall"));
    s.tick_ui(13.5, &mut tx);
    assert!(s.is_confirm_armed("gp-uninstall"));
    s.tick_ui(14.0, &mut tx);
    assert!(!s.is_confirm_armed("gp-uninstall"));

    s.arm_or_confirm_game_uninstall("demo:cyberpunk", &mut tx);
    assert!(s.is_confirm_armed("gp-uninstall"));
    s.arm_or_confirm_game_uninstall("demo:cyberpunk", &mut tx);
    assert!(!s.is_confirm_armed("gp-uninstall"));
    assert_eq!(
        s.feedback.invoked,
        Some(format!("{}:demo:cyberpunk", exo_rpc::METHOD_GAME_UNINSTALL))
    );
}

fn tiny_png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]))
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode png");
    out.into_inner()
}

#[tear_pbt::test(runs = 128)]
fn typing_preserves_stage_and_pin_order_and_matches_a_fresh_search() {
    use crate::library_state::FAVORITES_PREF;
    use tear_pbt::prelude::*;

    let op = r#gen::u8_range(0..=17);
    property(r#gen::vec(op, 1..=24), |_, steps| {
        let mut s = AppState::with_demo_games();
        let pin = s.games[0].id.clone();
        s.settings
            .ui_prefs
            .insert(FAVORITES_PREF.into(), serde_json::json!([pin]));
        s.recent_ids = vec![pin.clone(), s.games[2].id.clone()];
        s.bump_library_revision();
        let cold = s.library_snapshot_builds.get();
        s.library_snapshot();
        assert_eq!(s.library_snapshot_builds.get(), cold + 1);
        let queries = [
            "",
            " ",
            "e",
            "ELDEN",
            "o'ver 2 hrs",
            "big",
            "small",
            "令",
            "İ",
            "games",
            "no-match",
        ];
        for op in steps {
            let held = (op % 2 == 0).then(|| s.library_snapshot());
            let prior = held.as_ref().map(|s| s.view_tiles.clone());
            match op {
                11 => s.toggle_pin_game(&pin),
                12 => s.toggle_hide_game(&pin),
                13 => s.library_show_hidden = !s.library_show_hidden,
                14 => s.settings.show_library_tools = !s.settings.show_library_tools,
                15 => s.sort = LibrarySort::Title,
                16 => s.sort = LibrarySort::Installed,
                17 => s.recent_ids.reverse(),
                i => s.library_search.text = queries[usize::from(i)].into(),
            }
            let before = s.library_snapshot_builds.get();
            let snap = s.library_snapshot();
            if op < 11 || op == 13 {
                assert_eq!(before, s.library_snapshot_builds.get());
            }
            if let Some(held) = held {
                assert_eq!(Some(&held.view_tiles), prior.as_ref());
            }
            s.bump_library_revision();
            let expected = s.library_snapshot();
            assert_eq!(snap.view_tiles, expected.view_tiles);
            assert_eq!(snap.filtered_indices, expected.filtered_indices);
            assert_eq!(snap.landing_indices, expected.landing_indices);
            assert_eq!(snap.landing_front, expected.landing_front);
            assert_eq!(snap.title_sorted_indices, expected.title_sorted_indices);
        }
    })
    .example(vec![2, 3, 0, 11, 5, 13, 2, 12, 0, 13, 6])
    .check();
}

#[test]
fn h2_library_snapshot_computes_once_across_100_rebuilds_and_invalidates_on_mutations() {
    let mut s = AppState::with_demo_games();
    s.games = (0..500)
        .map(|i| {
            mk_game(
                &format!("steam:{i}"),
                &format!("Game {i:03}"),
                i % 2 == 0,
                true,
                Some("2026-04-10T10:00:00Z"),
            )
        })
        .collect();
    s.settings.hidden_games = vec!["steam:5".into(), "steam:15".into()];
    s.bump_library_revision();
    s.library_snapshot_builds.set(0);

    s.library_all_games = false;
    for _ in 0..100 {
        let _ = crate::library::view(&s, 1.0);
    }
    assert_eq!(s.library_snapshot_builds.get(), 1);

    s.library_all_games = true;
    for _ in 0..100 {
        let _ = crate::library::view(&s, 1.0);
    }
    assert_eq!(s.library_snapshot_builds.get(), 1);

    s.set_library_sort(LibrarySort::Title);
    for _ in 0..20 {
        let _ = crate::library::view(&s, 1.0);
    }
    assert_eq!(s.library_snapshot_builds.get(), 2);

    s.toggle_hide_game("steam:10");
    let _ = crate::library::view(&s, 1.0);
    assert_eq!(s.library_snapshot_builds.get(), 3);

    s.apply_library(LibraryPayload {
        games: vec![mk_game("steam:999", "Fresh", true, true, None)],
        ..Default::default()
    });
    let _ = crate::library::view(&s, 1.0);
    assert_eq!(s.library_snapshot_builds.get(), 4);
}

#[test]
fn h3_library_row_hover_is_zero_commits() {
    let mut s_grid = AppState::with_demo_games();
    s_grid.room = Room::Library;
    s_grid.library_all_games = true;
    let mut rt_grid = rune::Runtime::new(
        s_grid,
        crate::shell::view,
        (1440.0, 900.0),
        rune::Env::new(true, 1.0),
    );
    rt_grid.check_live_only(false);
    rt_grid.frame(0.0);
    rt_grid.settle_all();
    rt_grid.frame(0.016);
    // All games is the whole room: the pointer crosses its covers.
    let tile_keys = [
        "grid-tile-demo:cyberpunk",
        "grid-tile-demo:cs2",
        "grid-tile-demo:elden",
        "grid-tile-demo:valorant",
    ];
    let centers: Vec<(f32, f32)> = tile_keys.iter().filter_map(|k| rt_grid.find(k)).collect();
    assert!(centers.len() >= 3);
    let before_grid = rune::commit_generation();
    let skips_before = rt_grid.live_only_events();
    for &(cx, cy) in &centers {
        rt_grid.pointer_move(cx, cy);
        rt_grid.frame(0.016);
    }
    rt_grid.pointer_move(4.0, 4.0);
    rt_grid.frame(0.016);
    assert_eq!(rune::commit_generation() - before_grid, 0);
    assert!(rt_grid.live_only_events() > skips_before);
}

#[tear_pbt::test(runs = 48)]
fn running_state_tracks_game_replies_events_and_stops_without_a_poll() {
    use tear_pbt::prelude::*;

    property(r#gen::vec(r#gen::u8_range(0..=13), 1..=18), |_, steps| {
        let mut s = AppState::with_demo_games();
        for step in steps {
            let index = usize::from(step % 2);
            let id = s.games[index].id.clone();
            match step / 2 {
                0 | 1 => {
                    let mut fresh = s.games[index].clone();
                    fresh.is_running = step < 2;
                    fresh.can_stop = fresh.is_running;
                    s.apply_game_refresh(fresh);
                }
                2 => s.stop_game_page(&id),
                3 | 4 => s.apply_game_run_state(GameRunStateEvent {
                    id,
                    is_running: step < 8,
                    can_stop: step < 8,
                }),
                _ => s.apply_launch_status(LaunchStatusEvent {
                    game_id: id,
                    phase: if step < 12 { "running" } else { "stopped" }.into(),
                    ok: true,
                    ..Default::default()
                }),
            }
            assert_eq!(s.games[index].is_running, matches!(step / 2, 0 | 3 | 5));
            assert_eq!(s.any_game_running, s.games.iter().any(|g| g.is_running));
        }
    })
    .example(vec![0, 1, 4, 5, 12, 10, 2])
    .check();
}

#[test]
fn dismiss_top_layer_closes_innermost_first() {
    let mut s = AppState::with_demo_games();
    let mut tx = Tx::default();

    s.settings_open = true;
    s.wp4.account_menu_store = Some("steam".into());
    s.open_context_menu(ContextMenuTarget::SettingsButton, 10.0, 10.0);
    s.open_dropdown = Some(OpenDropdown::TextSize);

    assert!(s.dismiss_top_layer_tx(&mut tx));
    assert!(s.context_menu.is_none());
    assert!(s.open_dropdown.is_some());

    assert!(s.dismiss_top_layer_tx(&mut tx));
    assert!(s.open_dropdown.is_none());
    assert!(s.wp4.account_menu_store.is_some());

    assert!(s.dismiss_top_layer_tx(&mut tx));
    assert!(s.wp4.account_menu_store.is_none());
    assert!(s.settings_open);

    assert!(s.dismiss_top_layer_tx(&mut tx));
    assert!(!s.settings_open);

    s.enter_select_mode();
    assert!(s.lib.selecting);
    assert!(s.dismiss_top_layer_tx(&mut tx));
    assert!(!s.lib.selecting);
}

#[test]
fn followup_dismiss_layers_closes_account_menu_before_settings() {
    let mut s = AppState::with_demo_games();
    let mut tx = Tx::default();

    s.settings_open = true;
    s.wp4.account_menu_store = Some("steam".into());
    s.wp4.account_menu_confirm_id = Some("acc-1".into());

    assert!(s.dismiss_top_layer_tx(&mut tx));
    assert!(s.wp4.account_menu_store.is_none());
    assert!(s.wp4.account_menu_confirm_id.is_none());
    assert!(s.settings_open);

    assert!(s.dismiss_top_layer_tx(&mut tx));
    assert!(!s.settings_open);
}

mod artwork;
mod memory;
mod uploads;
