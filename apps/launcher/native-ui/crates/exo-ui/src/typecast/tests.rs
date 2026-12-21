use super::*;
use exo_kit::proof::{Proof, settle};
use exo_rpc::{GameDetails, LibraryPayload};
use rune::{KeyEvent, Mods, Runtime};
use std::path::Path;

#[test]
fn the_poster_names_the_lead_studio_only() {
    assert_eq!(lead_studio("Treyarch, Raven Software, Beenox"), "Treyarch");
    assert_eq!(lead_studio("Riot Games"), "Riot Games");
}

fn library() -> AppState {
    let mut state = AppState::for_host_pipe();
    state.apply_library(LibraryPayload {
        games: (0..19)
            .map(|i| Game {
                id: format!("local:{i}"),
                title: format!("The Long Journey {i:02}"),
                store: "Local".into(),
                installed: true,
                owned: true,
                ..Game::default()
            })
            .collect(),
        ..Default::default()
    });
    state
}

fn mount(mut state: AppState, size: (u32, u32)) -> Runtime<AppState> {
    state.whats_new.boot_hold_active = false;
    assert!(!state.should_show_boot_gate());
    let dims = (size.0 as f32, size.1 as f32);
    state.chrome.top_bar_width = dims.0;
    state.chrome.window_height = dims.1;
    let mut rt = Proof::runtime(state, crate::shell::view, dims, 1.0);
    settle(&mut rt);
    rt
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
#[ignore = "writes keyboard focus and pointer selection proofs for the Library filmstrip"]
fn render_typecast_focus() {
    let output = exo_kit::proof::out_dir("exo-typecast-focus");
    let mut proof = Proof::new();
    for size in [(1024, 640), (1280, 720), (1920, 1080), (2560, 1440)] {
        let mut rt = mount(library(), size);
        let selected = rt.state.selected_game_id.clone();
        for (name, card, keyboard) in [
            ("pointer", "typecast-card-local:0", false),
            ("current", "typecast-card-local:0", true),
            ("other", "typecast-card-local:1", true),
        ] {
            rt.update(|_, tx| tx.focus(card, keyboard));
            settle(&mut rt);
            assert_eq!(rt.presented_focus_key(), Some(card));
            assert_eq!(rt.state.selected_game_id, selected);
            proof.save(
                &mut rt,
                size,
                &output.join(format!("filmstrip-{name}-{}x{}.png", size.0, size.1)),
            );
        }
    }
}

#[test]
fn landing_selects_without_launching_and_opens_the_real_game_and_grid() {
    let mut rt = mount(library(), (1280, 720));
    assert!(rt.presented("typecast-title").is_some());
    assert!(rt.presented("gp-play").is_some());
    assert!(rt.presented("library-list").is_none());
    click(&mut rt, "typecast-prev");
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:18"));
    rt.update(|s, tx| {
        assert!(crate::on_key(
            s,
            &KeyEvent {
                key: Key::Right,
                mods: Mods::default()
            },
            tx
        ));
    });
    settle(&mut rt);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:0"));
    click(&mut rt, "typecast-card-local:1");
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:1"));
    assert!(!rt.state.game_page.primary_busy && rt.state.lib.game_holds.is_empty());
    click(&mut rt, "typecast-details");
    assert!(rt.presented("gp2-action-row").is_some());
    assert!(rt.presented("library-list").is_none());
    assert_eq!(rt.presented("library-detail-pane").unwrap().0[2], 1280.0);
    click(&mut rt, "nav-library");
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:1"));
    assert!(rt.presented("typecast-title").is_some());
    click(&mut rt, "home-all-games");
    assert!(rt.presented("library-all-games-grid").is_some());
    assert!(rt.presented("typecast-title").is_none());
}

#[test]
fn the_wheel_leaves_the_landing_alone_and_the_controller_still_confirms() {
    use crate::gamepad::GamepadAction;
    let mut rt = mount(library(), (1280, 720));
    let start = rt.state.selected_game_id.clone();
    assert_eq!(start.as_deref(), Some("local:0"));
    for (dx, dy) in [(0.0, -48.0), (0.0, 120.0), (-48.0, 0.0)] {
        rt.wheel_event(rune::WheelEvent::new(dx, dy).at(580.0, 400.0));
        settle(&mut rt);
        assert_eq!(rt.state.selected_game_id, start);
    }
    let strip = rt.find("typecast-card-local:2").expect("filmstrip card");
    rt.wheel_xy(strip.0, strip.1, 0.0, -120.0);
    settle(&mut rt);
    assert_eq!(rt.state.selected_game_id, start);
    rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::Right, tx));
    settle(&mut rt);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:1"));
    assert_eq!(rt.state.lib.pane_art_pending_id.as_deref(), Some("local:1"));
    rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::Confirm, tx));
    settle(&mut rt);
    assert!(rt.presented("gp2-action-row").is_some());
    assert_eq!(rt.state.lib.pane_art_ready_id.as_deref(), Some("local:1"));
    assert!(rt.state.lib.pane_art_pending_id.is_none());
    rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::Back, tx));
    settle(&mut rt);
    assert!(rt.presented("typecast-title").is_some());
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:1"));
    assert!(rt.state.lib.game_holds.is_empty());
}

#[test]
fn opening_a_preview_before_debounce_uses_the_new_games_launch_settings() {
    let mut s = library();
    s.game_props = Some(exo_rpc::GameProperties {
        launch_options: Some("previous settings".into()),
        ..Default::default()
    });
    s.game_page.props_cache.insert(
        "local:1".into(),
        exo_rpc::GameProperties {
            launch_options: Some("selected settings".into()),
            ..Default::default()
        },
    );
    let mut rt = mount(s, (1280, 720));
    rt.update(|s, tx| {
        let (key, mods) = (rune::Key::Right, Mods::default());
        assert!(crate::on_key(s, &KeyEvent { key, mods }, tx));
    });
    assert_eq!(rt.state.lib.pane_art_pending_id.as_deref(), Some("local:1"));
    click(&mut rt, "typecast-card-local:1");
    assert!(rt.presented("gp2-action-row").is_some());
    assert_eq!(rt.state.props_launch_opts.text, "selected settings");
    assert!(rt.state.lib.pane_art_pending_id.is_none());
}

#[test]
fn search_and_grid_escape_restore_the_poster_and_its_selection() {
    let mut rt = mount(library(), (1280, 720));
    click(&mut rt, "typecast-next");
    let key = |rt: &mut Runtime<AppState>, key, mods| {
        rt.update(|s, tx| assert!(crate::on_key(s, &KeyEvent { key, mods }, tx)));
        settle(rt);
    };
    key(
        &mut rt,
        Key::Command('f'),
        Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    );
    assert!(rt.presented("library-search-input").is_some());
    rt.update(|_, tx| assert_eq!(tx.focused(), Some("library-search-input")));
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.presented("typecast-title").is_some());
    click(&mut rt, "home-all-games");
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.presented("typecast-title").is_some());
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:1"));
}

#[test]
fn the_landing_holds_installed_games_and_the_one_installing() {
    let mut s = library();
    s.games[0].installed = false;
    s.games[0].can_install = true;
    s.bump_library_revision();
    let mut rt = mount(s, (1280, 720));
    // A game that isn't installed waits in All games; the poster's game can launch.
    assert!(rt.presented("typecast-card-local:0").is_none());
    assert!(rt.presented("gp-play").is_some());
    assert!(rt.presented("gp-install").is_none());
    rt.update(|s, _| {
        s.install_progress = Some(exo_rpc::InstallProgress {
            game_id: Some("local:0".into()),
            is_active: true,
            ..Default::default()
        });
        s.bump_library_revision();
    });
    settle(&mut rt);
    // Once it installs it joins the landing, and its poster shows the transfer.
    click(&mut rt, "typecast-card-local:0");
    assert!(rt.presented("gp-transfer").is_some());
    assert!(rt.presented("gp-install").is_none());
}

#[test]
fn the_landing_starts_on_the_most_recently_played_installed_game() {
    let mut s = AppState::for_host_pipe();
    let played = |day: u32| Some(format!("2026-12-{day:02}T12:00:00Z"));
    let game = |i: usize, installed: bool, last: Option<String>| Game {
        id: format!("local:{i}"),
        title: format!("The Long Journey {i:02}"),
        store: "Local".into(),
        installed,
        owned: true,
        last_played_utc: last,
        ..Game::default()
    };
    s.apply_library(LibraryPayload {
        games: vec![
            game(0, true, played(2)),
            game(1, false, played(12)),
            game(2, true, played(9)),
            game(3, true, None),
            game(4, true, played(5)),
        ],
        ..Default::default()
    });
    let rt = mount(s, (1920, 1080));
    let snap = rt.state.library_snapshot();
    let order: Vec<&str> = snap
        .landing_indices
        .iter()
        .map(|&i| rt.state.games[i].id.as_str())
        .collect();
    assert_eq!(order, ["local:2", "local:4", "local:0", "local:3"]);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:2"));
    assert!(rt.presented("typecast-card-local:1").is_none());
    let first = rt.presented("typecast-card-local:2").expect("front card").0;
    for id in ["local:4", "local:0", "local:3"] {
        let card = rt
            .presented(&format!("typecast-card-{id}"))
            .expect("card")
            .0;
        assert!(card[0] > first[0], "{id} sits after the most recent game");
    }
}
#[test]
fn a_pinned_game_leads_the_filmstrip_and_all_games_until_it_is_unpinned() {
    fn landing(rt: &Runtime<AppState>) -> Vec<String> {
        let snap = rt.state.library_snapshot();
        snap.landing_indices
            .iter()
            .map(|&i| rt.state.games[i].id.clone())
            .collect()
    }
    fn card_x(rt: &Runtime<AppState>, id: &str) -> f32 {
        rt.presented(&format!("typecast-card-{id}"))
            .unwrap_or_else(|| panic!("card {id}"))
            .0[0]
    }

    let mut s = AppState::for_host_pipe();
    let played = |day: u32| Some(format!("2026-12-{day:02}T12:00:00Z"));
    let game = |i: usize, installed: bool, last: Option<String>| Game {
        id: format!("local:{i}"),
        title: format!("The Long Journey {i:02}"),
        store: "Local".into(),
        installed,
        owned: true,
        last_played_utc: last,
        ..Game::default()
    };
    s.apply_library(LibraryPayload {
        games: vec![
            game(0, true, played(2)),
            game(1, false, played(12)),
            game(2, true, played(9)),
            game(3, true, None),
            game(4, true, played(5)),
        ],
        ..Default::default()
    });
    let mut rt = mount(s, (1920, 1080));
    assert_eq!(landing(&rt), ["local:2", "local:4", "local:0", "local:3"]);

    // The game played longest ago is pinned: it moves to the front of the strip.
    rt.update(|s, _| s.toggle_pin_game("local:3"));
    settle(&mut rt);
    assert_eq!(landing(&rt), ["local:3", "local:2", "local:4", "local:0"]);
    assert!(
        card_x(&rt, "local:3") < card_x(&rt, "local:2"),
        "the pinned game is drawn before the most recent one"
    );

    // A second pin follows the first: pins keep the order they were made in.
    rt.update(|s, _| s.toggle_pin_game("local:0"));
    settle(&mut rt);
    assert_eq!(landing(&rt), ["local:3", "local:0", "local:2", "local:4"]);
    assert!(card_x(&rt, "local:0") < card_x(&rt, "local:2"));

    // All games puts every pin first, a game that is not installed included; the filmstrip
    // still shows installed games only.
    rt.update(|s, _| s.toggle_pin_game("local:1"));
    settle(&mut rt);
    let tiles: Vec<String> = {
        let snap = rt.state.library_snapshot();
        snap.view_tiles
            .iter()
            .map(|&i| rt.state.games[i].id.clone())
            .collect()
    };
    assert_eq!(&tiles[..3], ["local:3", "local:0", "local:1"]);
    assert_eq!(tiles.len(), 5, "pinning neither adds nor drops a game");
    assert!(!landing(&rt).contains(&"local:1".to_string()));

    // Unpinned, each game goes back to where its last play puts it.
    for id in ["local:3", "local:0", "local:1"] {
        rt.update(|s, _| s.toggle_pin_game(id));
    }
    settle(&mut rt);
    assert_eq!(landing(&rt), ["local:2", "local:4", "local:0", "local:3"]);
}

#[test]
fn stage_strip_and_grid_agree_for_every_three_game_membership() {
    for mask in 0u16..512 {
        let member = |i: usize, flag: usize| mask & (1u16 << (3 * i + flag)) != 0;
        let id = |i| format!("steam:{i}");
        let pins: Vec<_> = [1, 0, 2].into_iter().filter(|&i| member(i, 0)).collect();
        let mut s = AppState::for_host_pipe();
        s.sort = crate::state::LibrarySort::Title;
        s.settings.ui_prefs.insert(
            crate::library_state::FAVORITES_PREF.into(),
            serde_json::json!(pins.iter().copied().map(id).collect::<Vec<_>>()),
        );
        s.settings.hidden_games = (0..3).filter(|&i| member(i, 1)).map(id).collect();
        s.apply_library(LibraryPayload {
            games: (0..3)
                .map(|i| Game {
                    id: id(i),
                    title: format!("Title {i}"),
                    store: "Steam".into(),
                    owned: true,
                    installed: member(i, 2),
                    last_played_utc: Some(format!("2026-12-0{}T12:00:00Z", i + 1)),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
        let snap = s.library_snapshot();
        let visible = |&i: &usize| !member(i, 1);
        let installed = |&i: &usize| member(i, 2);
        let rest = || (0..3).filter(|i| !pins.contains(i));
        let grid: Vec<_> = pins.iter().copied().chain(rest()).filter(visible).collect();
        let strip: Vec<_> = pins
            .iter()
            .copied()
            .chain(rest().rev())
            .filter(visible)
            .filter(installed)
            .collect();
        let newest = (0..3).rev().filter(visible).find(installed).map(id);
        assert_eq!(snap.view_tiles, grid, "grid: {mask:09b}");
        assert_eq!(snap.landing_indices, strip, "strip: {mask:09b}");
        assert_eq!(
            featured(&s, &snap).map(|g| &g.id),
            newest.as_ref(),
            "stage: {mask:09b}"
        );
        if newest.is_some() {
            assert_eq!(s.selected_game_id, newest, "selection: {mask:09b}");
        }
    }
}

#[test]
fn the_stage_opens_on_the_most_recent_game_with_a_pin_ahead_of_it() {
    let mut s = AppState::for_host_pipe();
    // A pin made long ago: Exo starts again with the pin saved before the library arrives.
    s.settings
        .ui_prefs
        .insert("favoriteGames".into(), serde_json::json!(["local:0"]));
    let game = |i: usize, day: u32| Game {
        id: format!("local:{i}"),
        title: format!("The Long Journey {i:02}"),
        store: "Local".into(),
        installed: true,
        owned: true,
        last_played_utc: Some(format!("2026-12-{day:02}T12:00:00Z")),
        ..Game::default()
    };
    s.apply_library(LibraryPayload {
        games: vec![game(0, 2), game(1, 15), game(2, 9)],
        ..Default::default()
    });
    let rt = mount(s, (1920, 1080));
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:1"));
    let snap = rt.state.library_snapshot();
    let strip: Vec<&str> = snap
        .landing_indices
        .iter()
        .map(|&i| rt.state.games[i].id.as_str())
        .collect();
    assert_eq!(
        strip,
        ["local:0", "local:1", "local:2"],
        "the pin leads the strip"
    );
    assert_eq!(
        featured(&rt.state, &snap).map(|g| g.id.as_str()),
        Some("local:1"),
        "the Stage starts on the most recently played game"
    );
}

#[test]
fn hidden_selection_cannot_leak_into_the_poster_or_its_shortcuts() {
    let mut state = library();
    state.settings.hidden_games = vec!["local:0".into()];
    state.bump_library_revision();
    let rt = mount(state, (1280, 720));
    assert!(rt.presented("typecast-card-local:0").is_none());
    assert_eq!(
        crate::library::home_active_id(&rt.state).as_deref(),
        Some("local:1")
    );
}

#[test]
fn stage_names_both_destinations_and_fits_three_lines_above_the_filmstrip() {
    for (size, text_size, controller) in [
        ((900, 520), "large", true),
        ((1280, 720), "small", false),
        ((1920, 1080), "normal", false),
        ((2560, 1440), "large", true),
        ((3440, 1440), "normal", true),
        ((3440, 520), "large", true),
    ] {
        let mut state = library();
        state.gamepad_connected = controller;
        state.settings.text_size = Some(text_size.into());
        state.settings.reduce_motion = true;
        state.games[0].title = "The Last Train to the Silent Mountains and Beyond ".repeat(4);
        state.games[0].playtime_minutes = 1745;
        state.bump_library_revision();
        let mut rt = mount(state, size);
        let rect = |rt: &Runtime<AppState>, key: &str| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("{size:?} {key}"))
                .0
        };
        for transfer in [false, true] {
            if transfer {
                rt.update(|s, _| {
                    s.games[0].title = "VeryLongUnbrokenTitle".repeat(12);
                    s.install_progress = Some(exo_rpc::InstallProgress {
                        game_id: Some("local:0".into()),
                        is_active: true,
                        phase: "downloading".into(),
                        percent: 24.0,
                        ..Default::default()
                    });
                    s.bump_library_revision();
                });
                settle(&mut rt);
            }
            let title = rect(&rt, "typecast-title");
            let meta = rect(&rt, "typecast-meta");
            let actions = rect(&rt, "typecast-actions");
            let strip = rect(&rt, "typecast-strip");
            let details = rect(&rt, "typecast-details");
            let next = rect(&rt, "typecast-next");
            let all = rect(&rt, "home-all-games");
            let info = rect(&rt, "typecast-info");
            let nodes = rt.elements();
            for (label, button) in [("Details", details), ("All games", all)] {
                let words = nodes
                    .iter()
                    .find(|n| n.text.as_deref() == Some(label) && !n.exiting)
                    .unwrap_or_else(|| panic!("missing {label} at {size:?}"));
                assert!(!words.text_cut && words.rect[2] > 0.0);
                assert!(
                    words.rect[0] >= button[0] - 0.5
                        && words.rect[0] + words.rect[2] <= button[0] + button[2] + 0.5,
                    "{size:?} {label} {:?} in {button:?}",
                    words.rect
                );
            }
            assert!(meta[1] >= TOP_BAR_ROOM_INSET - 0.5, "{size:?}: {meta:?}");
            assert!(meta[1] + meta[3] < title[1] && title[1] + title[3] < actions[1]);
            assert!(actions[1] + actions[3] <= info[1] + info[3] + 1.0);
            assert!(info[1] + info[3] < strip[1]);
            assert!(details[0] + details[2] < size.0 as f32);
            assert!(next[0] + next[2] < all[0]);
            assert!(all[0] + all[2] <= strip[0] + strip[2]);
            assert!(strip[0] >= 0.0 && strip[0] + strip[2] <= size.0 as f32);
            if transfer {
                let status = rect(&rt, "typecast-status");
                assert!(
                    status[1] > actions[1] + actions[3]
                        && status[1] + status[3] <= info[1] + info[3] + 1.0
                );
            }
            let expected = nodes
                .iter()
                .find(|n| n.key.as_deref() == Some("typecast-title") && !n.exiting)
                .unwrap()
                .text_style
                .as_ref()
                .unwrap()
                .line_height;
            assert!(
                (title[3] - expected * 3.0).abs() <= 2.0,
                "{size:?}: {title:?}, line {expected}"
            );
        }
    }
}

#[test]
fn stage_art_controls_keep_their_backing_while_held_without_a_compositor() {
    fn controls(_: &(), _: &mut rune::Cx<()>) -> El {
        row()
            .w_full()
            .h_full()
            .center()
            .gap(SPACE_12)
            .child(art_control(
                exo_kit::Btn::quiet("details", "Details")
                    .hero()
                    .ground(Ground::Art)
                    .pad_x(SPACE_24)
                    .on_press(|_: &mut ()| {}),
            ))
            .child(art_control(
                exo_kit::Btn::plain("retry", "Retry refresh")
                    .compact()
                    .pad_x(0.0)
                    .on_press(|_: &mut ()| {})
                    .px(SPACE_12),
            ))
    }
    for key in ["details", "retry"] {
        let mut rt = Proof::runtime((), controls, (900.0, 520.0), 1.0);
        settle(&mut rt);
        assert!(!exo_kit::glass::liquid() && !exo_kit::glass::solid_fallback());
        let button = |rt: &Runtime<()>| {
            rt.elements()
                .into_iter()
                .find(|n| n.key.as_deref() == Some(key) && !n.exiting)
                .unwrap()
        };
        let base = button(&rt).effective_fill.expect("frosted control");
        assert!(base.a >= 0.8, "{key} {base:?}");
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        let hovered = button(&rt).effective_fill.expect("hovered backing");
        rt.pointer_down(x, y);
        settle(&mut rt);
        let held = button(&rt);
        assert!(held.press > 0.5, "{key}");
        let fill = held.effective_fill.expect("pressed backing");
        assert!(
            fill.a >= base.a && fill.r < 0.1 && fill.r < hovered.r,
            "{key} {fill:?} vs {hovered:?}"
        );
        rt.pointer_move(0.0, 0.0);
        rt.pointer_up(0.0, 0.0);
    }
}

#[test]
fn stage_refresh_failure_keeps_its_warning_and_white_words_over_art() {
    for (size, installed, contrast) in [
        ((1280, 720), false, false),
        ((1280, 720), true, false),
        ((1920, 1080), true, true),
    ] {
        let _reset = crate::liquid_glass_proof::Frost;
        let _scale = exo_kit::TextScaleScope::enter(1.0);
        let _glass = installed.then(exo_kit::glass::compositor);
        let mut state = library();
        state.settings.text_size = Some("large".into());
        state.settings.reduce_motion = true;
        state.lib.refresh_error = Some("Unable to refresh Rockstar Games".into());
        state.answers.stage(
            "library-refresh",
            exo_kit::Answer::failed("Retry Rockstar Games + 2", "Sync unavailable"),
        );
        let mut rt = mount(state, size);
        rt.set_system_increased_contrast(contrast);
        settle(&mut rt);
        let nodes = rt.elements();
        let find = |key: &str| {
            nodes
                .iter()
                .find(|n| n.key.as_deref() == Some(key) && !n.exiting)
                .unwrap_or_else(|| panic!("{size:?} {key}"))
        };
        let retry = find("library-retry-refresh");
        let warning = find("library-retry-refresh-answer-warning");
        let glyph = find("library-retry-refresh-warning");
        assert_eq!(glyph.text_color, Some(FG));
        assert_eq!(warning.text_color, Some(FG));
        assert_eq!(warning.text.as_deref(), Some("Retry Rockstar Games + 2"));
        assert!(!warning.text_cut);
        assert!(retry.focusable && retry.rect[0] + retry.rect[2] < size.0 as f32);
        for item in [glyph, warning] {
            for axis in 0..2 {
                let start = item.rect[axis];
                let extent = item.rect[axis + 2];
                assert!(extent > 0.0 && start + 0.5 >= retry.rect[axis]);
                assert!(
                    start + extent <= retry.rect[axis] + retry.rect[axis + 2] + 0.5,
                    "{size:?} {:?} in {:?}",
                    item.rect,
                    retry.rect
                );
            }
        }
        assert!(glyph.rect[0] + glyph.rect[2] <= warning.rect[0]);
        let details = find("typecast-details");
        assert!(details.rect[0] + details.rect[2] < retry.rect[0]);
        if !installed {
            assert!(!exo_kit::glass::liquid() && !exo_kit::glass::solid_fallback());
            for control in [retry, details] {
                assert_eq!(control.fill, exo_kit::BG);
                assert_eq!(control.backdrop_blur, 0.0);
            }
        } else if contrast {
            assert_eq!(retry.fill, exo_kit::bar_still());
            assert_eq!(details.fill, exo_kit::bar_still());
        } else {
            assert!(exo_kit::glass::liquid());
            assert_eq!(retry.fill.a, 0.0);
            assert_eq!(details.fill.a, 0.0);
        }
    }
}

#[test]
fn the_album_tint_ignores_empty_and_transparent_pixels() {
    assert_eq!(cover_tint(&rune::Pixels::new()), None);
    let clear = rune::Pixels::from_rgba(1, 1, vec![120, 30, 50, 0]);
    assert_eq!(cover_tint(&clear), None);
    let mixed = rune::Pixels::from_rgba(2, 1, vec![20, 95, 250, 255, 255, 0, 0, 0]);
    assert_eq!(cover_tint(&mixed), Some(rune::Color::srgb_u8(20, 95, 250)));
    let red = rune::Pixels::from_rgba(7, 13, [255, 0, 0, 255].repeat(7 * 13));
    assert_eq!(cover_tint(&red), Some(rune::Color::srgb_u8(255, 0, 0)));
    red.set(1, 1, vec![0, 180, 0, 255]);
    assert_eq!(cover_tint(&red), Some(rune::Color::srgb_u8(0, 180, 0)));
}

#[test]
fn the_album_with_loaded_covers_never_blurs_the_backdrop() {
    let mut state = library();
    state.set_library_layout(LibraryLayout::Album);
    state.hold_proof_image_budget();
    crate::shell_proof::attach_demo_covers(&mut state);
    let mut rt = mount(state, (1280, 720));
    assert!(rt.presented("typecast-cover").is_some());
    assert!(rt.presented("typecast-scene").is_some());
    assert!(rt.presented("album-played").is_none());
    assert!(rt.presented("album-last-played").is_none());
    assert!(
        rt.instances
            .iter()
            .all(|i| i.params[1] != rune::render::KIND_BACKDROP_BLUR)
    );
    assert!(rt.backdrop_filters().is_empty());
    if let Some(dir) = std::env::var_os("EXO_ALBUM_PROOFS") {
        let mut proof = Proof::new();
        for size in [(1024, 640), (1280, 720), (1920, 1080), (3440, 1440)] {
            let dims = (size.0 as f32, size.1 as f32);
            rt.update(|s, _| {
                s.chrome.top_bar_width = dims.0;
                s.chrome.window_height = dims.1;
            });
            rt.set_viewport(dims, 1.0);
            settle(&mut rt);
            proof.save(
                &mut rt,
                size,
                &Path::new(&dir).join(format!("album-{}x{}.png", size.0, size.1)),
            );
        }
    }
}

#[test]
fn album_columns_show_only_the_available_play_history() {
    for (played, last) in [(true, false), (false, true), (true, true)] {
        let mut state = library();
        state.set_library_layout(LibraryLayout::Album);
        for game in &mut state.games {
            game.playtime_minutes = if played { 145 } else { 0 };
            game.last_played_utc = last.then(|| "2026-10-15T17:22:00Z".into());
        }
        let rt = mount(state, (1280, 720));
        assert_eq!(rt.presented("album-played").is_some(), played);
        assert_eq!(rt.presented("album-last-played").is_some(), last);
    }
}

#[test]
fn minimum_stage_and_album_keep_game_and_library_actions_separate() {
    for layout in [LibraryLayout::Stage, LibraryLayout::Album] {
        let mut state = library();
        state.set_library_layout(layout);
        state.gamepad_connected = true;
        state.settings.text_size = Some("large".into());
        state.settings.reduce_motion = true;
        state.games[0].playtime_minutes = 1745;
        state.games[0].title = "The Last Train to the Silent Mountains and Beyond ".repeat(3);
        state.lib.refresh_error = Some("The library could not refresh".into());
        state.install_progress = Some(exo_rpc::InstallProgress {
            game_id: Some("local:0".into()),
            is_active: true,
            phase: "downloading".into(),
            percent: 24.0,
            bytes_downloaded: 2_000_000_000,
            bytes_to_download: 8_000_000_000,
            control: exo_rpc::TransferControl::Pause,
            ..Default::default()
        });
        state.bump_library_revision();
        let mut rt = mount(state, (900, 520));
        for queued in [false, true] {
            if queued {
                rt.update(|s, _| {
                    s.install_progress = None;
                    s.install_queue = Some(exo_rpc::events::InstallQueueEvent {
                        queued_game_ids: vec!["local:0".into()],
                        ..Default::default()
                    });
                    s.bump_library_revision();
                });
                settle(&mut rt);
                click(&mut rt, "gp-queued");
                assert!(rt.state.is_confirm_armed("gp-dequeue-transfer"));
            }
            let rect = |key: &str| {
                rt.presented(key)
                    .unwrap_or_else(|| panic!("{layout:?} {key} queued={queued}"))
                    .0
            };
            let primary = if queued { "gp-queued" } else { "gp-transfer" };
            let nodes = rt.elements();
            let find = |key: &str| {
                nodes
                    .iter()
                    .find(|n| n.key.as_deref() == Some(key) && !n.exiting)
                    .unwrap_or_else(|| panic!("missing {key} in {layout:?}"))
            };
            let info = rect("typecast-info");
            let strip = rect("typecast-strip");
            let details = find("typecast-details");
            assert_eq!(details.label.as_deref(), Some("Game details"));
            assert!(details.fill.a > 0.0);
            if layout == LibraryLayout::Stage {
                assert!(find("library-retry-refresh").fill.a > 0.0);
            }
            assert!(rect(primary)[0] + rect(primary)[2] < details.rect[0]);
            assert!(details.rect[0] + details.rect[2] <= info[0] + info[2] + 1.0);
            let keys = [
                primary,
                "typecast-details",
                "library-retry-refresh",
                "home-all-games",
            ];
            for (i, key) in keys.iter().enumerate() {
                let [x, y, w, h] = rect(key);
                assert!(x >= 0.0 && y >= TOP_BAR_ROOM_INSET && w > 0.0 && h > 0.0);
                assert!(
                    x + w <= 900.5 && y + h <= 520.5 - crate::gamepad::BAR_ROOM_INSET,
                    "{layout:?} {key} {:?}",
                    rect(key)
                );
                assert!(
                    find(key).focusable && rt.find(key).is_some(),
                    "{layout:?} {key}"
                );
                for other in &keys[..i] {
                    let [l, t, width, height] = rect(other);
                    assert!(
                        x + w <= l || l + width <= x || y + h <= t || t + height <= y,
                        "{layout:?} {key} overlaps {other}"
                    );
                }
                assert!(
                    nodes.iter().any(|n| !n.exiting
                        && !n.text_cut
                        && n.text.as_ref().is_some_and(|s| !s.is_empty())
                        && n.rect[0] >= x - 0.5
                        && n.rect[1] >= y - 0.5
                        && n.rect[0] + n.rect[2] <= x + w + 0.5
                        && n.rect[1] + n.rect[3] <= y + h + 0.5),
                    "{layout:?} {key} label"
                );
            }
            if queued {
                assert_eq!(
                    find(primary).label.as_deref(),
                    Some("Remove this game from the download queue?")
                );
                assert!(
                    nodes
                        .iter()
                        .any(|n| n.text.as_deref() == Some("Remove from queue?") && !n.text_cut)
                );
            } else {
                let status = find("typecast-status");
                assert!(
                    !status.text_cut && status.text.as_deref().unwrap().contains("Downloading")
                );
                assert!(status.rect[1] > details.rect[1] + details.rect[3]);
                assert!(status.rect[1] + status.rect[3] < strip[1]);
            }
            if layout == LibraryLayout::Album {
                let title = find("typecast-title");
                let line = title.text_style.as_ref().unwrap().line_height;
                assert!((title.rect[3] - line).abs() <= 1.0);
                assert!(strip[1] + strip[3] <= info[1] + info[3] + 1.0);
            }
        }
    }
}

#[test]
fn title_and_actions_survive_missing_art_and_short_or_wide_windows() {
    for size in [
        (1024, 600),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3440, 1440),
    ] {
        let mut state = library();
        state.games.truncate(1);
        state.bump_library_revision();
        let mut rt = mount(state, size);
        for name in [
            "Ice",
            "The Long Journey",
            "夜の森",
            "Étoile • An exceptionally long name with punctuation",
        ] {
            rt.update(|s, _| {
                s.games[0].title = name.into();
                s.bump_library_revision();
            });
            settle(&mut rt);
            let rect = |k: &str| {
                rt.presented(k)
                    .unwrap_or_else(|| panic!("{k} at {size:?}"))
                    .0
            };
            let title = rect("typecast-title");
            let actions = rect("typecast-actions");
            let strip = rect("typecast-strip");
            assert!(title[1] >= TOP_BAR_ROOM_INSET && title[1] + title[3] <= actions[1]);
            assert!(actions[1] + actions[3] < strip[1]);
            assert!(strip[1] + strip[3] <= size.1 as f32);
            assert!(rect("gp-play")[2] > 50.0);
            assert!(rt.presented("typecast-card-local:0").is_some());
        }
    }
}

#[test]
fn a_decoded_banner_cannot_displace_the_drawable_preview_before_upload() {
    let mut state = library();
    state.install_waker(std::sync::Arc::new(|| {}));
    let cache = state.image_cache.as_ref().unwrap();
    let game = &state.games[0];
    let preview = cache.rgba(192, 64, [180, 40, 20, 255].repeat(192 * 64));
    let full = cache.rgba(720, 240, [180, 40, 20, 255].repeat(720 * 240));
    for (dim, image) in [(192, &preview), (720, &full)] {
        image.wait().unwrap();
        state.images.borrow_mut().insert(
            format!("hero:{}#0@{dim}", game.id),
            Some(image.clone()),
            crate::image_cache::CacheRoom::Library,
            dim as f32,
            1.0,
        );
    }
    assert!(!full.is_resident());
    let source = |dim| state.hero_image_sized(game, dim, 1.0).unwrap().size();
    assert_eq!(source(192.0), Some([192, 64]));
    assert_eq!(source(720.0), Some([720, 240]));
}

#[test]
fn the_selected_card_keeps_its_tile_while_the_large_banner_uploads() {
    let mut state = library();
    let (tx, rx) = std::sync::mpsc::channel();
    state.install_waker(std::sync::Arc::new(move || {
        let _ = tx.send(());
    }));
    state.hold_proof_image_budget();
    let cache = state.image_cache.as_ref().unwrap();
    let tile = cache.rgba(128, 48, [222, 36, 18, 255].repeat(128 * 48));
    let full = cache.rgba(1920, 620, [18, 176, 42, 255].repeat(1920 * 620));
    for (dim, image) in [(128, &tile), (1920, &full)] {
        image.wait().unwrap();
        state.images.borrow_mut().insert(
            format!("hero:local:0#0@{dim}"),
            Some(image.clone()),
            crate::image_cache::CacheRoom::Library,
            dim as f32,
            1.0,
        );
    }
    let size = (1280, 720);
    let mut rt = mount(state, size);
    let (x, y) = rt.find("typecast-card-local:0").unwrap();
    let center = |rgba: &[u8]| exo_kit::proof::pixel(rgba, size.0, x as u32, y as u32);
    let resident_at_mount = full.is_resident();
    let mut proof = Proof::new();
    let before = center(&proof.render(&mut rt, size));
    let resident_before_warm = resident_at_mount || full.is_resident();
    let tile_shown = before[0] > 160 && before[1] < 90;
    let banner_shown = before[1] > 125 && before[0] < 90;
    assert!(
        tile_shown || (banner_shown && resident_before_warm),
        "the card shows its tile until the banner is resident: {before:?}"
    );
    full.warm();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !full.is_resident() {
        rx.recv_timeout(until.saturating_duration_since(std::time::Instant::now()))
            .expect("banner upload should wake the window");
    }
    // Under a full parallel test run the swap can land a frame or two after the upload wakes
    // the window; the app keeps drawing on wakes, so wait (bounded) for the banner instead of
    // judging the very first redraw.
    let mut after = [0; 4];
    for _ in 0..30 {
        rt.invalidate();
        settle(&mut rt);
        after = center(&proof.render(&mut rt, size));
        if after[1] > 125 && after[0] < 90 {
            break;
        }
        let _ = rx.recv_timeout(std::time::Duration::from_millis(50));
    }
    assert!(after[1] > 125 && after[0] < 90, "poster: {after:?}");
}

#[test]
fn the_stage_holds_the_last_picture_until_the_next_is_ready_then_fades() {
    let mut state = library();
    state.install_waker(std::sync::Arc::new(|| {}));
    let cache = state.image_cache.as_ref().unwrap();
    for (id, shade) in [("local:0", 200_u8), ("local:1", 60)] {
        let image = cache.rgba(1920, 620, [shade, 90, 40, 255].repeat(1920 * 620));
        image.wait().unwrap();
        state.images.borrow_mut().insert(
            format!("hero:{id}#0@1920"),
            Some(image),
            crate::image_cache::CacheRoom::Library,
            1920.0,
            1.0,
        );
    }
    let mut rt = mount(state, (1280, 720));
    let heroes = |rt: &Runtime<AppState>| -> Vec<(String, bool)> {
        rt.elements()
            .into_iter()
            .filter_map(|e| {
                let key = e.key.filter(|k| k.starts_with("typecast-hero-"))?;
                Some((key, e.exiting))
            })
            .collect()
    };
    let first = heroes(&rt);
    assert_eq!(
        first,
        [("typecast-hero-local:0".to_owned(), false)],
        "one sharp picture at rest"
    );
    rt.update(|s, _| s.select_game_in_library_deferred("local:1", None));
    rt.frame(0.0);
    assert_eq!(
        heroes(&rt),
        first,
        "the old picture stays up while the next one is not asked for yet"
    );
    assert!(
        rt.presented("typecast-preview").is_none(),
        "no blurred stand-in replaces a sharp picture"
    );
    rt.update(|s, _| s.settle_pane_art());
    rt.frame(0.016);
    let during = heroes(&rt);
    assert!(
        during.contains(&("typecast-hero-local:1".to_owned(), false)),
        "the next picture arrives: {during:?}"
    );
    assert!(
        rt.presented("typecast-under").is_some(),
        "the old picture lies under the new one while it fades in: {during:?}"
    );
    settle(&mut rt);
    assert_eq!(
        heroes(&rt),
        [("typecast-hero-local:1".to_owned(), false)],
        "one picture again"
    );
}

#[test]
fn warm_neighbours_stay_through_a_rest_on_screen_and_nothing_is_loaded_for_them_again() {
    let size = (1280, 720);
    let mut state = library();
    state.window_visible = true;
    state.art_uploader = Some(false);
    state.install_waker(std::sync::Arc::new(|| {}));
    state.chrome.top_bar_width = size.0 as f32;
    state.chrome.window_height = size.1 as f32;
    let dim = AppState::hero_physical_dim(hero_width(&state), 1.0);
    let cache = state.image_cache.as_ref().unwrap();
    for i in 0..19 {
        let image = cache.rgba(64, 24, [40 + i as u8, 90, 40, 255].repeat(64 * 24));
        image.wait().unwrap();
        state.images.borrow_mut().insert(
            format!("hero:local:{i}#0@{dim:.0}"),
            Some(image),
            crate::image_cache::CacheRoom::Library,
            dim,
            1.0,
        );
    }
    let mut rt = mount(state, size);
    assert!(
        !rt.state.images.borrow().has_room_to_warm("hero:", dim, 1.0),
        "nothing settles pending art here, so the warm-up has no room to load"
    );
    let banners = |rt: &Runtime<AppState>| {
        let mut images = rt.state.images.borrow_mut();
        (0..19)
            .filter(|i| {
                images
                    .get(&format!("hero:local:{i}#0@{dim:.0}"), None)
                    .is_some()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(banners(&rt).len(), 19);
    rt.update(|s, tx| {
        s.on_rest(tx);
    });
    let kept = banners(&rt);
    assert!(
        kept.contains(&17) && kept.contains(&18),
        "the two games behind the one on the Stage have no card that asks for them: {kept:?}"
    );
    assert!(kept.len() < 19, "what nothing asks for goes: {kept:?}");
    rt.update(|s, _| {
        s.today.clock = Some(crate::today::ClockText {
            time: "9:41".into(),
            date: "Wednesday, December 16".into(),
            twelve_hour: false,
        });
    });
    settle(&mut rt);
    rt.update(|s, tx| {
        s.on_rest(tx);
    });
    assert_eq!(
        banners(&rt),
        kept,
        "the next minute and the next rest change nothing"
    );
}
#[test]
fn a_click_on_the_dock_asks_for_its_picture_at_once() {
    let mut rt = mount(library(), (1280, 720));
    click(&mut rt, "typecast-card-local:1");
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:1"));
    assert!(
        rt.state.lib.pane_art_pending_id.is_none(),
        "a click is one deliberate choice: no wait before its art loads"
    );
    rt.update(|s, tx| {
        let (key, mods) = (rune::Key::Right, Mods::default());
        assert!(crate::on_key(s, &KeyEvent { key, mods }, tx));
    });
    assert_eq!(
        rt.state.lib.pane_art_pending_id.as_deref(),
        Some("local:2"),
        "held arrow keys still wait, so passing games are not decoded"
    );
}
#[test]
fn cold_remote_portrait_does_not_hide_the_filmstrip_preview() {
    let mut state = library();
    state.install_waker(std::sync::Arc::new(|| {}));
    state.remote_cache_dir = None;
    // A portrait host the candidate filter accepts: a bare file on shared.fastly is
    // not an official Steam portrait, so it never reached the remote lookup at all.
    let url = "https://cdn.akamai.steamstatic.com/custom_preview.jpg";
    state.games[0].cover_url = Some(url.into());
    let cache = state.image_cache.as_ref().unwrap();
    let canonical = exo_rpc::remote_art::canonical_cache_key(url);
    for h in [192, 480] {
        let w = h * 2 / 3;
        let img = cache.rgba(w, h, [16, 20, 90, 255].repeat((w * h) as usize));
        img.wait().unwrap();
        assert!(!img.is_resident());
        state.images.borrow_mut().insert(
            format!("rem:{canonical}@{h}"),
            Some(img),
            crate::image_cache::CacheRoom::Library,
            h as f32,
            1.0,
        );
    }
    let game = &state.games[0];
    let portrait = |dim| state.hero_image_sized(game, dim, 1.0).unwrap().size();
    assert_eq!(portrait(192.0), Some([128, 192]));
    assert_eq!(portrait(480.0), Some([320, 480]));
}

fn real_state(root: &Path, waker: impl Fn() + Send + Sync + 'static) -> AppState {
    let cache = std::fs::read(root.join("library-cache.json")).unwrap();
    let data: LibraryPayload = serde_json::from_slice(&cache).unwrap();
    let mut state = AppState::for_host_pipe();
    state.apply_library(data);
    state.art_base.covers_dir = Some(root.join("covers").to_string_lossy().into_owned());
    state.remote_cache_dir = None;
    state.install_waker(std::sync::Arc::new(waker));
    let layout = |name: &str| std::env::var(name).ok();
    state.settings.ui_prefs.insert(
        crate::layouts::LAYOUTS_PREF.into(),
        serde_json::json!({
            "library": layout("EXO_TYPECAST_LAYOUT"),
            "gamePage": layout("EXO_GAME_PAGE_LAYOUT"),
        }),
    );
    if let Ok(files) = std::fs::read_dir(root.join("game-details")) {
        for file in files.flatten() {
            if let Ok(raw) = std::fs::read(file.path())
                && let Ok(detail) = serde_json::from_slice::<GameDetails>(&raw)
                && !detail.id.is_empty()
            {
                state
                    .game_page
                    .details_cache
                    .insert(detail.id.clone(), detail);
            }
        }
    }
    if let Ok(name) = std::env::var("EXO_TYPECAST_GAME") {
        let id = state
            .games
            .iter()
            .find(|g| g.title == name)
            .unwrap()
            .id
            .clone();
        state.select_game_in_library(&id, None);
        home(&mut state);
    }
    state
}

#[test]
fn render_typecast_library() {
    let Some(root) = std::env::var_os("EXO_PROOF_REAL_DATA") else {
        return;
    };
    let root = Path::new(&root);
    let output = exo_kit::proof::out_dir("exo-typecast");
    let mut proof = Proof::new();
    let (notify, wakes) = std::sync::mpsc::channel();
    let state = real_state(root, move || {
        let _ = notify.send(());
    });
    let wait_for_poster = |rt: &mut Runtime<AppState>| {
        let s = &rt.state;
        let snapshot = s.library_snapshot();
        let game = featured(s, &snapshot).unwrap();
        let view = s.active_game_view(game);
        let Some(img) = s.hero_image_sized(&view, hero_width(s), 1.0).filter(ready) else {
            return;
        };
        if img.size().is_some_and(|[w, h]| w.max(h) > 256) {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !img.is_resident() {
                wakes
                    .recv_timeout(until.saturating_duration_since(std::time::Instant::now()))
                    .expect("the poster upload must wake the window");
            }
            rt.invalidate();
            settle(rt);
        }
    };
    let mut rt = mount(state, (1280, 720));
    for size in [
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3440, 1440),
        (1024, 640),
    ] {
        let dims = (size.0 as f32, size.1 as f32);
        rt.update(|s, _| {
            s.chrome.top_bar_width = dims.0;
            s.chrome.window_height = dims.1;
        });
        rt.set_viewport(dims, 1.0);
        settle(&mut rt);
        rt.state.images.borrow_mut().wait_pending();
        rt.invalidate();
        settle(&mut rt);
        proof.save(
            &mut rt,
            size,
            &output.join(format!("handoff-{}x{}.png", size.0, size.1)),
        );
        wait_for_poster(&mut rt);
        proof.save(
            &mut rt,
            size,
            &output.join(format!("home-{}x{}.png", size.0, size.1)),
        );
    }
    let size = (1024, 640);
    let (x, y) = rt.find("typecast-next").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    proof.save(&mut rt, size, &output.join("hover.png"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.08);
    proof.save(&mut rt, size, &output.join("switch.png"));
    rt.update(|s, tx| {
        s.tick_library_with_tx(s.lib.pane_art_due_secs + 0.01, Some(tx));
    });
    settle(&mut rt);
    rt.state.images.borrow_mut().wait_pending();
    rt.invalidate();
    settle(&mut rt);
    proof.save(&mut rt, size, &output.join("promote.png"));
    wait_for_poster(&mut rt);
    proof.save(&mut rt, size, &output.join("settled.png"));
    let mut state = library();
    state.games.truncate(1);
    state.games[0].title = "The Last Night: An Anniversary Collector's Edition".into();
    state.bump_library_revision();
    let mut rt = mount(state, (1280, 720));
    proof.save(&mut rt, (1280, 720), &output.join("no-art.png"));
    rt.update(|s, _| {
        s.games[0].title = "夜の森".into();
        s.bump_library_revision();
    });
    settle(&mut rt);
    proof.save(&mut rt, (1280, 720), &output.join("fallback.png"));
}

#[test]
fn render_typecast_glass() {
    let Some(root) = std::env::var_os("EXO_PROOF_REAL_DATA") else {
        return;
    };
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _frost = crate::liquid_glass_proof::Frost;
    let output = exo_kit::proof::out_dir("exo-typecast");
    for size in [(1920.0, 1080.0), (1280.0, 720.0), (2560.0, 1440.0)] {
        let mut state = real_state(Path::new(&root), || {});
        let page = std::env::var("EXO_GAME_PAGE_LAYOUT").ok();
        if page.is_some() {
            let id = state.selected_game_id.clone().unwrap();
            state.open_game_page(&id);
        }
        state.whats_new.boot_hold_active = false;
        state.chrome.top_bar_width = size.0;
        state.chrome.window_height = size.1;
        let mut spec = rune::AppSpec::new(
            "Exo Launcher",
            size,
            crate::AppState::default,
            crate::shell::view,
        );
        spec.fonts = exo_kit::FONTS;
        spec.families = exo_kit::FONT_FAMILIES;
        let mut step = rune::App::new(spec)
            .effect_compositor(exo_kit::glass::compositor())
            .headless_stepper(rune::tooling::HeadlessStepperConfig {
                size: Some(size),
                scale: 1.0,
                gpu_timestamps: false,
                ..Default::default()
            })
            .unwrap();
        *step.state_mut() = state;
        for frame in 0..160 {
            step.runtime_mut().invalidate();
            step.step_frame().unwrap();
            step.runtime_mut().settle_all();
            step.state_mut().images.borrow_mut().wait_pending();
            std::thread::sleep(std::time::Duration::from_millis(25));
            let s = step.state();
            if frame >= 60 && s.images.borrow().pending_len() == 0 {
                break;
            }
        }
        step.runtime_mut().invalidate();
        step.step_frame().unwrap();
        assert_eq!(exo_kit::glass::fallback_draws_last_frame(), 0);
        let frame = step.read_rgba_buffer().unwrap();
        let image = image::RgbaImage::from_raw(frame.width, frame.height, frame.bytes).unwrap();
        let stem = format!(
            "{}-{}x{}",
            page.as_deref().unwrap_or("glass"),
            frame.width,
            frame.height
        );
        image.save(output.join(format!("{stem}.png"))).unwrap();
        if page.is_some() {
            continue;
        }
        let [x, y, w, h] = exo_kit::proof::to_device(
            step.runtime(),
            step.runtime().presented("typecast-strip").unwrap().0,
        );
        let left = (x - 24.0).max(0.0) as u32;
        let top = (y - 24.0).max(0.0) as u32;
        let width = ((x + w + 24.0) as u32).min(image.width()) - left;
        let height = ((y + h + 24.0) as u32).min(image.height()) - top;
        image::imageops::crop_imm(&image, left, top, width, height)
            .to_image()
            .save(output.join(format!("{stem}-dock.png")))
            .unwrap();
    }
}
#[test]
#[ignore = "frame sequence for a room switch under real glass; needs EXO_PROOF_REAL_DATA"]
fn render_room_switch_glass() {
    let Some(root) = std::env::var_os("EXO_PROOF_REAL_DATA") else {
        return;
    };
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _frost = crate::liquid_glass_proof::Frost;
    let output = exo_kit::proof::out_dir("exo-room-switch");
    let size = (1920.0, 1080.0);
    let mut state = real_state(Path::new(&root), || {});
    state.whats_new.boot_hold_active = false;
    state.chrome.top_bar_width = size.0;
    state.chrome.window_height = size.1;
    let mut spec = rune::AppSpec::new(
        "Exo Launcher",
        size,
        crate::AppState::default,
        crate::shell::view,
    );
    spec.fonts = exo_kit::FONTS;
    spec.families = exo_kit::FONT_FAMILIES;
    let mut step = rune::App::new(spec)
        .effect_compositor(exo_kit::glass::compositor())
        .headless_stepper(rune::tooling::HeadlessStepperConfig {
            size: Some(size),
            scale: 1.0,
            gpu_timestamps: false,
            ..Default::default()
        })
        .unwrap();
    *step.state_mut() = state;
    let warm = |step: &mut rune::tooling::HeadlessStepper<AppState>, frames: usize| {
        for _ in 0..frames {
            step.runtime_mut().invalidate();
            step.step_frame().unwrap();
            step.state_mut().images.borrow_mut().wait_pending();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    };
    warm(&mut step, 30);
    step.update(|s, _| {
        s.switch_room(crate::state::Room::Discord);
    });
    warm(&mut step, 30);
    step.update(|s, tx| {
        s.on_rest(tx);
        s.switch_room(crate::state::Room::Library);
    });
    let mut strip = image::RgbaImage::new(1920, 40 * 72);
    for frame_index in 0..40u32 {
        step.runtime_mut().invalidate();
        step.step_frame().unwrap();
        let frame = step.read_rgba_buffer().unwrap();
        let image = image::RgbaImage::from_raw(frame.width, frame.height, frame.bytes).unwrap();
        if matches!(frame_index, 0 | 39) {
            image
                .save(output.join(format!("frame-{frame_index:02}.png")))
                .unwrap();
        }
        let bar = image::imageops::crop_imm(&image, 0, 0, 1920, 72).to_image();
        image::imageops::replace(&mut strip, &bar, 0, i64::from(frame_index) * 72);
        eprintln!(
            "switch frame {frame_index}: fallback={} surfaces={} dark={} captures={}",
            exo_kit::glass::fallback_draws_last_frame(),
            exo_kit::glass::surfaces_total_last_frame(),
            exo_kit::glass::surfaces_dark_last_frame(),
            exo_kit::glass::backdrop_captures_last_frame(),
        );
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    strip.save(output.join("bar-frames.png")).unwrap();
}

#[test]
fn the_album_layout_is_picked_in_settings_and_keeps_the_landing_working() {
    let mut rt = mount(library(), (1920, 1080));
    assert!(rt.presented("typecast-prev").is_some());
    assert!(rt.presented("typecast-cover").is_none());
    rt.update(|s, _| {
        s.pc.settings_section = crate::settings_state::SettingsSection::Library;
        s.open_settings();
    });
    settle(&mut rt);
    click(&mut rt, "set-layout-library-album");
    settle(&mut rt);
    assert_eq!(
        rt.state.library_layout(),
        crate::layouts::LibraryLayout::Album
    );
    rt.update(|s, _| s.close_settings());
    settle(&mut rt);
    for size in [(1920, 1080), (1280, 720), (1024, 640), (3440, 1440)] {
        let dims = (size.0 as f32, size.1 as f32);
        rt.update(|s, _| {
            s.chrome.top_bar_width = dims.0;
            s.chrome.window_height = dims.1;
        });
        rt.set_viewport(dims, 1.0);
        settle(&mut rt);
        assert!(rt.presented("typecast-prev").is_none());
        let rect = |key: &str| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("{key} {size:?}"))
                .0
        };
        let cover = rect("typecast-cover");
        let title = rect("typecast-title");
        let list = rect("typecast-strip");
        let all = rect("home-all-games");
        assert!(cover[0] + cover[2] < title[0], "{size:?}");
        assert!(title[1] + title[3] <= list[1], "{size:?}");
        assert!(all[1] + all[3] <= cover[1] + cover[3] + 1.0, "{size:?}");
        assert!(list[0] + list[2] <= dims.0, "{size:?}");
        assert!(cover[1] + cover[3] <= dims.1, "{size:?}");
    }
    let before = rt.state.selected_game_id.clone();
    let other = rt
        .state
        .games
        .iter()
        .map(|g| g.id.clone())
        .find(|id| {
            Some(id) != before.as_ref() && rt.presented(&format!("typecast-card-{id}")).is_some()
        })
        .unwrap();
    click(&mut rt, &format!("typecast-card-{other}"));
    settle(&mut rt);
    assert_eq!(rt.state.selected_game_id.as_ref(), Some(&other));
    assert!(rt.presented("typecast-cover").is_some());
    click(&mut rt, "home-all-games");
    settle(&mut rt);
    assert!(rt.state.library_all_games);
    assert!(rt.presented("typecast-cover").is_none());
}

#[test]
#[ignore]
fn render_layout_picker() {
    let Some(root) = std::env::var_os("EXO_PROOF_REAL_DATA") else {
        return;
    };
    let output = exo_kit::proof::out_dir("exo-typecast");
    let mut proof = Proof::new();
    let mut state = real_state(Path::new(&root), || {});
    state.pc.settings_section = crate::settings_state::SettingsSection::Library;
    state.open_settings();
    let mut rt = mount(state, (1920, 1080));
    for _ in 0..20 {
        rt.state.images.borrow_mut().wait_pending();
        rt.invalidate();
        settle(&mut rt);
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    proof.save(&mut rt, (1920, 1080), &output.join("layout-picker.png"));
}
#[test]
#[ignore]
fn render_all_games() {
    let Some(root) = std::env::var_os("EXO_PROOF_REAL_DATA") else {
        return;
    };
    let output = exo_kit::proof::out_dir("exo-typecast");
    let mut proof = Proof::new();
    let mut state = real_state(Path::new(&root), || {});
    state.open_all_games();
    let mut rt = mount(state, (1920, 1080));
    let mut shoot = |rt: &mut Runtime<AppState>, name: &str| {
        for _ in 0..24 {
            rt.state.images.borrow_mut().wait_pending();
            rt.invalidate();
            settle(rt);
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        proof.save(rt, (1920, 1080), &output.join(format!("{name}.png")));
    };
    shoot(&mut rt, "all-grid");
    rt.update(|s, _| s.lib.grouped = true);
    shoot(&mut rt, "all-groups");
}

#[test]
fn a_stand_in_and_the_sharp_picture_share_one_framing() {
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let striped = |w: u32, h: u32, at: f32| {
        let mut rgba = [20u8, 28, 40, 255].repeat((w * h) as usize);
        let from = (w as f32 * at) as u32;
        for y in 0..h {
            for x in from..(from + (w / 40).max(2)).min(w) {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        let image = cache.rgba(w, h, rgba);
        let _ = image.wait();
        image
    };
    let (small, sharp) = (striped(192, 108, 0.40), striped(1600, 900, 0.70));
    let alone = (
        focal_point(&striped(192, 108, 0.40), None),
        focal_point(&striped(1600, 900, 0.70), None),
    );
    assert!(
        (alone.0 - alone.1).abs() > 0.1,
        "the two pictures must read differently for this to mean anything: {alone:?}"
    );
    clear_cache();
    let first = focal_point(&small, Some(7));
    assert_eq!(first, alone.0);
    assert_eq!(
        focal_point(&sharp, Some(7)),
        first,
        "the sharp picture lands where its stand-in was"
    );
    assert_eq!(
        focal_point(&sharp, None),
        first,
        "and stays there while it is held under the next game"
    );
    let other = striped(1600, 900, 0.55);
    assert_eq!(
        focal_point(&other, Some(8)),
        focal_point(&other, None),
        "another game's picture is framed on its own"
    );
}

fn stage_png(shade: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(32, 16, image::Rgba([shade, shade, shade, 255]))
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode png");
    out.into_inner()
}

#[test]
fn the_stage_holds_the_last_picture_only_while_the_next_one_is_on_its_way() {
    let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
    let a = cache.load(stage_png(40));
    a.wait().expect("decoded");
    let s = AppState::default();
    let id = |shown: Option<(String, Image)>| shown.map(|(id, _)| id);

    let (shown, _) = held(&s, "a", Some(&a), false);
    assert_eq!(id(shown).as_deref(), Some("a"));
    // B's art is still loading: A stays up instead of the stage flashing black.
    let (shown, _) = held(&s, "b", None, true);
    assert_eq!(id(shown).as_deref(), Some("a"), "held while B's art loads");
    // Nothing is coming for B (no art, or it failed): A must not stand in for it.
    let (shown, under) = held(&s, "b", None, false);
    assert!(
        shown.is_none() && under.is_none(),
        "B shows no other game's picture"
    );
    // Back on A, its own picture returns.
    let (shown, _) = held(&s, "a", Some(&a), false);
    assert_eq!(id(shown).as_deref(), Some("a"));
}
