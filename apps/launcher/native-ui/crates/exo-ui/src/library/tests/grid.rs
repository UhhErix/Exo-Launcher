use super::*;

#[test]
fn select_all_and_hide_only_act_on_the_filtered_grid() {
    let mut s = AppState::with_demo_games();
    s.library_all_games = true;
    s.games.truncate(2);
    for (i, g) in s.games.iter_mut().enumerate() {
        g.installed = i == 0;
        g.owned = true;
    }
    let allowed = s.games[0].id.clone();
    let other = s.games[1].id.clone();
    s.bump_library_revision();
    let mut rt = runtime(s, (1280.0, 800.0));
    let mut at = 1.0;
    for key in [
        "home-sort",
        "dd-library-show-installed",
        "home-sort",
        "dd-library-select",
        "select-bar-all",
    ] {
        crate::settings_host_tests::press(&mut rt, key, &mut at);
    }
    assert!(rt.presented(&format!("grid-tile-{allowed}")).is_some());
    assert!(rt.presented(&format!("grid-tile-{other}")).is_none());
    crate::settings_host_tests::press(&mut rt, "select-bar-hide", &mut at);
    assert_eq!(rt.state.settings.hidden_games, vec![allowed.clone()]);
    let snap = rt.state.library_snapshot();
    let ids = |indices: &[usize]| -> Vec<String> {
        indices
            .iter()
            .map(|&i| rt.state.games[i].id.clone())
            .collect()
    };
    assert!(ids(&snap.hidden_indices).contains(&allowed));
    assert!(!ids(&snap.library_indices).contains(&allowed));
    assert!(ids(&snap.library_indices).contains(&other));
}

#[test]
fn grid_cards_show_names_without_marks_and_one_quiet_line_until_there_is_news() {
    let mut s = AppState::with_demo_games();
    s.library_all_games = true;
    s.games[0].title = "Call of Duty\u{ae}: Modern Warfare\u{ae} 4".into();
    let id = s.games[0].id.clone();
    let mut rt = runtime(s, (1920.0, 1080.0));
    exo_kit::proof::settle(&mut rt);
    let texts: Vec<String> = rt
        .elements()
        .iter()
        .filter_map(|e| e.text.clone())
        .collect();
    assert!(
        texts.iter().any(|t| t == "Call of Duty: Modern Warfare 4"),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|t| t.contains('\u{ae}')));
    let covers = |rt: &Runtime<AppState>| -> Vec<(String, [f32; 4])> {
        let mut keys: Vec<String> = rt
            .elements()
            .iter()
            .filter_map(|e| e.key.clone())
            .filter(|k| k.starts_with("grid-cover-"))
            .collect();
        keys.sort();
        keys.dedup();
        keys.into_iter()
            .filter_map(|k| rt.presented(&k).map(|p| (k, p.0)))
            .collect()
    };
    let before = covers(&rt);
    assert!(!before.is_empty());
    assert!(
        !rt.elements().iter().any(|e| e
            .key
            .as_deref()
            .is_some_and(|k| k.starts_with("grid-action-"))),
        "a card at rest is its cover, its name and one line"
    );
    let cover = rt.presented(&format!("grid-cover-{id}")).expect("cover").0;
    assert!(cover[2] <= 200.0, "posters stay poster-sized: {cover:?}");
    rt.update(|s, _| {
        s.apply_host_event(exo_rpc::HostEvent::InstallProgress(InstallProgress {
            game_id: Some(id.clone()),
            is_active: true,
            phase: "downloading".into(),
            percent: 42.0,
            ..Default::default()
        }));
    });
    exo_kit::proof::settle(&mut rt);
    let action = rt
        .presented(&format!("grid-action-{id}"))
        .expect("the transfer's control")
        .0;
    assert!(
        (action[0] - cover[0]).abs() < 1.0,
        "action {action:?} vs cover {cover:?}"
    );
    assert_eq!(covers(&rt), before, "news never moves a card");
}

#[test]
fn grid_and_page_name_verification_patching_and_allocation() {
    let mut s = AppState::with_demo_games();
    crate::typecast::home(&mut s);
    let mut rt = runtime(s, (1920.0, 1080.0));
    rt.try_click("home-all-games").unwrap();
    settle(&mut rt);
    let id = rt
        .state
        .games
        .iter()
        .find(|g| rt.presented(&format!("grid-tile-{}", g.id)).is_some())
        .expect("visible library card")
        .id
        .clone();
    for (phase, label) in [
        ("allocating", "Preparing"),
        ("patching", "Patching"),
        ("verifying", "Verifying"),
    ] {
        rt.update(|s, _| {
            s.apply_host_event(exo_rpc::HostEvent::InstallProgress(InstallProgress {
                game_id: Some(id.clone()),
                is_active: true,
                phase: phase.into(),
                ..Default::default()
            }));
        });
        settle(&mut rt);
        let key = format!("grid-action-{id}");
        let action = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(&key))
            .expect("card action");
        assert!(
            action
                .label
                .as_deref()
                .is_some_and(|t| t.starts_with(label) && !t.contains("0%")),
            "{:?}",
            action.label
        );
    }
    rt.try_click(&format!("grid-tile-{id}")).unwrap();
    settle(&mut rt);
    let detail = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("gp2-transfer-detail"))
        .expect("game page");
    assert_eq!(detail.text.as_deref(), Some("Verifying"));
    assert!(rt.presented("gp-transfer-activity").is_some());
}

#[test]
fn grid_tile_mouse_keyboard_and_controller_open_the_same_game_menu() {
    use crate::gamepad::GamepadAction;
    use rune::{KeyEvent, Mods};
    for input in [
        "pointer",
        "keyboard",
        "controller",
        "click",
        "confirm",
        "enter",
    ] {
        let mut s = AppState::with_demo_games();
        s.games.truncate(2);
        s.library_all_games = true;
        s.bump_library_revision();
        let id = s.games[1].id.clone();
        let key = format!("grid-tile-{id}");
        let mut rt = runtime(s, (1280., 800.));
        rt.on_key = Some(crate::on_key);
        let (x, y) = rt.find(&key).expect("grid tile");
        if matches!(input, "click" | "confirm" | "enter") {
            if input != "click" {
                rt.update(|_, tx| tx.focus(key.clone(), true));
                settle(&mut rt);
                if input == "confirm" {
                    rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::Confirm, tx));
                } else {
                    rt.key(KeyEvent {
                        key: Key::Enter,
                        mods: Mods::default(),
                    });
                }
            } else {
                rt.try_click(&key).unwrap();
            }
            settle(&mut rt);
            assert_eq!(
                rt.state.selected_game_id.as_deref(),
                Some(id.as_str()),
                "{input}"
            );
            assert!(!rt.state.library_all_games);
            assert!(rt.state.feedback.invoked.is_none());
            continue;
        }
        if input == "pointer" {
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
        } else {
            rt.update(|_, tx| tx.focus(key.clone(), true));
            settle(&mut rt);
            if input == "keyboard" {
                rt.key(KeyEvent {
                    key: Key::ContextMenu,
                    mods: Mods::default(),
                });
            } else {
                rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::Settings, tx));
            }
        }
        settle(&mut rt);
        assert!(rt.presented("exo-ctx-menu").is_some(), "{input}");
        assert!(rt.presented("ctx-game-primary").is_some());
        assert!(rt.state.library_all_games && !rt.state.settings_open);
        rt.try_click("ctx-game-pin").unwrap();
        settle(&mut rt);
        assert_eq!(rt.state.pinned_games(), vec![id], "{input}");
    }
}

#[test]
fn grid_has_the_saved_queue_before_the_first_queue_event() {
    use serde_json::json;
    let mut s = AppState::with_demo_games();
    s.library_all_games = true;
    let games = json!([
        {"id":"steam:1","title":"Waiting game","store":"steam","owned":true,"canInstall":true},
        {"id":"steam:2","title":"Suspended game","store":"steam","owned":true,"canInstall":true}
    ]);
    s.apply_library(
        serde_json::from_value(json!({
            "games":games,"queuedGameIds":["steam:1"],
            "pausedDownloads":[{"gameId":"steam:2","canResume":true}]
        }))
        .unwrap(),
    );
    let mut rt = runtime(s, (1280., 800.));
    let assert_saved = |rt: &Runtime<AppState>| {
        assert!(rt.presented("grid-tile-steam:1").is_some());
        assert!(rt.presented("grid-tile-steam:2").is_some());
        // A card has one line: a waiting download shows as the control that acts on it.
        for label in ["View queue", "Resume download"] {
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some(label)),
                "{label}"
            );
        }
        for label in ["Queued", "Paused"] {
            assert!(
                !rt.elements()
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some(label)),
                "{label} would say it twice"
            );
        }
    };
    assert_saved(&rt);
    rt.update(|s, _| {
        s.apply_host_event(exo_rpc::HostEvent::LibraryUpdated(
            serde_json::from_value(json!({"games":games})).unwrap(),
        ));
    });
    settle(&mut rt);
    assert_saved(&rt);
    rt.update(|s, _| {
        s.apply_library(
            serde_json::from_value(json!({"games":games,"queuedGameIds":[],"pausedDownloads":[]}))
                .unwrap(),
        );
    });
    settle(&mut rt);
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some("Not installed"))
            .count(),
        2
    );
}

#[test]
fn grid_tiles_keep_their_status_through_live_transfer_changes() {
    let mut s = grid_status_fixture();
    s.library_all_games = true;
    let mut rt = runtime(s, (1600., 900.));
    let has = |rt: &Runtime<AppState>, id: usize, words: &str| {
        let elements = rt.elements();
        let key = format!("grid-tile-steam:{id}");
        let root = elements
            .iter()
            .position(|el| el.key.as_deref() == Some(&key) && !el.exiting)
            .unwrap();
        elements.iter().any(|el| {
            if el.exiting || !el.text.as_deref().is_some_and(|w| w.contains(words)) {
                return false;
            }
            let mut parent = el.parent;
            while let Some(i) = parent {
                if i == root {
                    return true;
                }
                parent = elements[i].parent;
            }
            false
        })
    };
    for (id, words) in [
        "Playing now",
        "Downloading 42%",
        "View queue",
        "Resume download",
        "Not installed",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(has(&rt, id, words), "{words}");
    }
    assert!(rt.presented("row-activity-steam:1").is_some());
    rt.update(|s, _| {
        let mut p = s.install_progress.clone().unwrap();
        p.bytes_downloaded = 71;
        s.apply_host_event(exo_rpc::HostEvent::InstallProgress(p));
        s.apply_host_event(exo_rpc::HostEvent::InstallQueue(Default::default()));
    });
    settle(&mut rt);
    assert!(has(&rt, 1, "Downloading 71%"));
    assert!(has(&rt, 2, "Not installed"));
    assert!(has(&rt, 3, "Not installed"));
    rt.try_click("grid-tile-steam:3").unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("steam:3"));
    assert!(rt.state.feedback.invoked.is_none());
}

#[test]
fn all_games_grid_has_room_below_each_caption_and_above_selection_controls() {
    let mut s = AppState::with_demo_games();
    s.library_all_games = true;
    s.lib.selecting = true;
    let mut rt = runtime(s, (1280.0, 720.0));
    let mut cards = rt
        .state
        .games
        .iter()
        .filter_map(|g| rt.presented(&format!("grid-tile-{}", g.id)).map(|p| p.0))
        .collect::<Vec<_>>();
    cards.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let first = cards.first().expect("a visible cover");
    let next = cards
        .iter()
        .find(|r| r[1] > first[1] + 1.0)
        .expect("a second row");
    assert!(
        next[1] - (first[1] + first[3]) >= SPACE_16,
        "caption touches next cover"
    );
    rt.update(|_, tx| tx.scroll_to_instant("library-all-games-scroll", 0.0, 100_000.0));
    settle(&mut rt);
    let bar = rect(&rt, "library-select-bar");
    let last = rt
        .state
        .games
        .iter()
        .filter_map(|g| rt.presented(&format!("grid-tile-{}", g.id)).map(|p| p.0))
        .max_by(|a, b| a[1].total_cmp(&b[1]))
        .expect("last row");
    assert!(
        last[1] + last[3] <= bar[1],
        "selection bar obscures the last caption"
    );
}

#[test]
fn all_games_grid_builds_only_the_tiles_in_view() {
    let mut s = AppState::with_demo_games();
    let template = s.games[0].clone();
    for i in 0..60 {
        let mut extra = template.clone();
        extra.id = format!("demo:grid-{i}");
        extra.title = format!("Grid Game {i}");
        s.games.push(extra);
    }
    s.library_all_games = true;
    let first_key = format!("grid-tile-{}", s.games[0].id);
    let last_key = format!("grid-tile-{}", s.games.last().expect("grid games").id);
    let mut rt = runtime(s, (800.0, 600.0));
    assert!(
        rt.presented(&first_key).is_some(),
        "first grid tile should be presented: {first_key}"
    );
    assert!(
        rt.presented(&last_key).is_none(),
        "off-screen grid tile should be virtualized away: {last_key}"
    );

    rt.update(|_, tx| tx.scroll_to_instant("library-all-games-scroll", 0.0, 100_000.0));
    for i in 0..90 {
        rt.frame(f64::from(i) / 60.0);
        rt.settle_all();
    }
    assert!(
        rt.presented(&last_key).is_some(),
        "last grid tile should be presented after scrolling the grid: {last_key}"
    );
}

#[test]
fn all_games_find_a_game_field_has_no_grey_fill() {
    let mut s = AppState::with_demo_games();
    s.library_all_games = true;
    let rt = runtime(s, (1280.0, 720.0));
    let field = rect(&rt, "home-tools");
    for inst in rt.instances() {
        let [x, y, w, h] = inst.rect;
        if (x - field[0]).abs() < 1.0
            && (y - field[1]).abs() < 1.0
            && (w - field[2]).abs() < 1.0
            && (h - field[3]).abs() < 1.0
        {
            assert_eq!(
                inst.fill[3], 0.0,
                "Find a game must sit on black without a grey pill: {:?}",
                inst.fill
            );
        }
    }
}

#[test]
fn search_clear_narrow_all_games_full_width_and_month_casing() {
    assert_eq!(lower_first("Nov 20"), "Nov 20");
    assert_eq!(lower_first("Yesterday"), "yesterday");
    assert_eq!(lower_first("Today"), "today");

    for width in [820.0, 1280.0, 1439.0, 1440.0, 1920.0] {
        let rt = runtime(AppState::with_demo_games(), (width, 720.0));
        assert_eq!(rect(&rt, "library-home")[2], width);
        assert!(rt.presented("library-list").is_none());
    }

    let mut s = AppState::with_demo_games();
    s.open_all_games();
    s.library_search.text = "Rocket".into();
    s.library_search.sync_invariants();
    s.bump_library_revision();
    let mut rt = runtime(s, (1920.0, 1080.0));
    assert!(rt.find("home-search-clear").is_some());
    let (cx, cy) = rt.find("home-search-clear").expect("clear button");
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.settle_all();
    rt.frame(1.0);
    assert!(rt.state.library_search.text.is_empty());
    assert!(rt.find("home-search-clear").is_none());

    let mut narrow = AppState::with_demo_games();
    narrow.library_all_games = true;
    let nrt = runtime(narrow, (820.0, 720.0));
    assert!(
        nrt.presented("library-all-games-grid").is_some(),
        "All games must render full-width under 900px instead of being hidden"
    );
    let back = nrt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("all-games-close"))
        .expect("narrow All games keeps the header button");
    assert!(
        back.disabled,
        "narrow All games has no filmstrip to go back to"
    );
    assert!(nrt.state.library_all_games);
    assert!(nrt.presented("library-all-games-grid").is_some());

    let mut empty = AppState::with_demo_games();
    empty.games.clear();
    empty.bump_library_revision();
    let ert = runtime(empty, (1920.0, 1080.0));
    let texts: Vec<String> = ert.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "No games yet"));
    assert!(texts.iter().any(|t| t == "Open Settings"));
}
