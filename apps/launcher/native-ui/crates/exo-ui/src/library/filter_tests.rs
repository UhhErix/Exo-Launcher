use super::tests::runtime;
use super::*;
use crate::gamepad::GamepadAction;
use crate::library_state::FAVORITES_PREF;
use exo_kit::proof::settle;
use rune::Runtime;

fn mixed_library() -> AppState {
    let mut s = AppState::with_demo_games();
    s.open_all_games();
    s.games.truncate(5);
    let stores = ["steam", "steam", "epic", "steam", "epic"];
    for (i, game) in s.games.iter_mut().enumerate() {
        game.id = format!("test:{i}");
        game.title = format!("Voyage {i}");
        game.installed = i != 1;
        game.owned = true;
        game.store = stores[i].into();
        game.update_available = false;
        game.is_running = false;
        game.can_stop = false;
    }
    s.settings.ui_prefs.insert(
        FAVORITES_PREF.into(),
        serde_json::json!(["TEST:2", "test:1", "test:0"]),
    );
    s.bump_library_revision();
    s
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    rt.try_click(key).unwrap();
    settle(rt);
}

#[test]
fn grid_reuses_its_order_until_the_visible_games_change() {
    let mut s = mixed_library();
    let (all, all_version) = s.library_snapshot().grid_order();
    assert_eq!(all.len(), 5);
    s.selected_game_id = Some("test:1".into());
    let (again, same_version) = s.library_snapshot().grid_order();
    assert!(Rc::ptr_eq(&all, &again));
    assert_eq!(all_version, same_version);

    s.library_search.text = "Voyage 3".into();
    let (first, first_version) = s.library_snapshot().grid_order();
    s.library_search.text = "Voyage 2".into();
    let (second, second_version) = s.library_snapshot().grid_order();
    assert_eq!(&*first, &[3]);
    assert_eq!(&*second, &[2]);
    assert_ne!(first_version, second_version);
    assert_eq!(all.len(), 5);

    s.library_search.text.clear();
    s.lib.filter.pinned = true;
    let (pins, pins_version) = s.library_snapshot().grid_order();
    assert_eq!(&*pins, &[2, 1, 0]);
    assert_ne!(pins_version, all_version);
    s.lib.filter.pinned = false;
    assert_eq!(s.library_snapshot().grid_order(), (all, all_version));
    s.bump_library_revision();
    assert_ne!(s.library_snapshot().grid_order().1, all_version);
}

#[test]
fn grouped_selection_keeps_titles_actions_and_bulk_checks_readable() {
    let mut s = mixed_library();
    s.lib.grouped = true;
    s.selected_game_id = Some("test:0".into());
    let mut rt = runtime(s, (880.0, 720.0));
    let selected = exo_kit::selected_row_fill();
    let find = |rt: &Runtime<AppState>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|n| n.key.as_deref() == Some(key) && !n.exiting)
            .unwrap_or_else(|| panic!("missing {key}"))
    };
    let row = find(&rt, "tile-test:0");
    assert_eq!(find(&rt, "library-selected-pill-bg").fill, selected);
    assert_eq!(
        find(&rt, "row-status-test:0").text_color,
        Some(exo_kit::fg_quiet())
    );
    for label in ["Voyage 0", "Play"] {
        assert!(
            rt.elements()
                .iter()
                .any(|n| n.text.as_deref() == Some(label)
                    && n.rect[1] >= row.rect[1]
                    && n.rect[1] < row.rect[1] + row.rect[3]
                    && n.text_color == Some(FG)),
            "{label}"
        );
    }
    let (x, y) = rt.find("tile-test:0").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    let hovered = find(&rt, "library-selected-pill-bg")
        .effective_fill
        .unwrap();
    assert!(
        hovered.r < selected.r && hovered.a == selected.a,
        "{hovered:?}"
    );
    rt.update(|s, _| s.enter_select_mode());
    settle(&mut rt);
    assert!(!rt.state.lib.grouped);
    for checked in [true, false] {
        click(&mut rt, "grid-tile-test:0");
        assert_eq!(rt.state.lib.picked.contains("test:0"), checked);
        let tree = rt.accessibility_tree();
        let (_, option) = tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.label()
                    .is_some_and(|label| label.starts_with("Voyage 0, "))
            })
            .unwrap();
        use rune::rune_a11y::Toggled;
        assert_eq!(
            option.toggled(),
            Some(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
        );
    }
}

#[test]
fn combined_chips_share_results_with_keyboard_groups_and_bulk_actions() {
    let mut rt = runtime(mixed_library(), (1280.0, 720.0));
    rt.on_key = Some(crate::on_key);
    let builds = rt.state.library_snapshot_builds.get();
    click(&mut rt, "library-filter-installed");
    rt.update(|_, tx| tx.focus("library-filter-favorites", true));
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("library-filter-favorites"));
    rt.key(Key::Enter.into());
    settle(&mut rt);
    assert!(rt.state.lib.filter.pinned);
    rt.update(|_, tx| tx.focus("library-filter-store-steam", true));
    settle(&mut rt);
    rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::Confirm, tx));
    settle(&mut rt);
    assert_eq!(rt.state.library_snapshot().visible_tiles(), [0]);
    assert_eq!(list_ids(&rt.state), ["test:0"]);
    assert!(rt.presented("grid-tile-test:0").is_some());
    assert!(rt.presented("grid-tile-test:1").is_none());
    click(&mut rt, "all-games-groups");
    assert!(rt.presented("tile-test:0").is_some());
    assert!(rt.presented("tile-test:2").is_none());
    click(&mut rt, "library-filter-store-epic");
    assert_eq!(list_ids(&rt.state), ["test:2"]);
    rt.update(|s, _| {
        s.enter_select_mode();
        s.pick_all_visible();
        assert_eq!(s.lib.picked.len(), 1);
        assert!(s.lib.picked.contains("test:2"));
    });
    settle(&mut rt);
    click(&mut rt, "library-filter-all");
    assert!(rt.state.lib.picked.is_empty());
    assert!(!rt.state.lib.filter.active());
    assert_eq!(rt.state.library_snapshot().visible_tiles().len(), 5);
    assert_eq!(rt.state.library_snapshot_builds.get(), builds);
}

#[test]
fn store_picker_keeps_installed_and_pinned_on_compact_windows() {
    let mut s = mixed_library();
    s.games[3].store = "gog".into();
    s.games[4].store = "xbox".into();
    let mut rt = runtime(s, (800.0, 600.0));
    click(&mut rt, "library-filter-installed");
    click(&mut rt, "library-filter-favorites");
    click(&mut rt, "library-store-filter");
    click(&mut rt, "dd-library-store-opt-Epic");
    assert_eq!(rt.state.library_snapshot().visible_tiles(), [2]);
    click(&mut rt, "library-store-filter");
    click(&mut rt, "dd-library-store-opt-all");
    assert_eq!(rt.state.library_snapshot().visible_tiles(), [2, 0]);
    click(&mut rt, "library-filter-favorites");
    assert_eq!(rt.state.library_snapshot().visible_tiles().len(), 4);
}

#[test]
fn hidden_search_and_empty_filter_recovery_keep_actions_in_the_visible_set() {
    let mut s = mixed_library();
    s.settings.hidden_games = vec!["test:0".into(), "test:3".into()];
    s.library_search.text = "Voyage 3".into();
    s.library_search.sync_invariants();
    let mut rt = runtime(s, (1280.0, 720.0));
    click(&mut rt, "library-filter-installed");
    assert!(rt.presented("library-list-empty").is_some());
    rt.update(|s, tx| s.show_hidden_library(true, tx));
    settle(&mut rt);
    assert_eq!(rt.state.library_snapshot().visible_tiles(), [3]);
    assert_eq!(list_ids(&rt.state), ["test:3"]);
    rt.update(|s, _| s.pick_all_visible());
    assert_eq!(rt.state.lib.picked.len(), 1);
    assert!(rt.state.lib.picked.contains("test:3"));
    click(&mut rt, "library-filter-all");
    assert!(!rt.state.library_show_hidden);
    assert!(rt.state.lib.picked.is_empty());
    assert_eq!(rt.state.library_search.text, "Voyage 3");
    click(&mut rt, "reset-filters");
    assert_eq!(rt.state.library_snapshot().visible_tiles().len(), 3);
}

#[test]
#[ignore = "writes All games filter PNGs to EXO_PROOF_DIR"]
fn render_library_filters() {
    let mut proof = exo_kit::proof::Proof::new();
    let dir = exo_kit::proof::out_dir("exo-library-filter-proof");
    for (w, h) in [(800, 600), (1280, 720), (1920, 1080)] {
        let mut s = mixed_library();
        s.games[3].store = "gog".into();
        s.games[4].store = "xbox".into();
        let mut rt = runtime(s, (w as f32, h as f32));
        proof.save(&mut rt, (w, h), &dir.join(format!("filters-{w}.png")));
        click(&mut rt, "library-filter-installed");
        click(&mut rt, "library-filter-favorites");
        proof.save(&mut rt, (w, h), &dir.join(format!("combined-{w}.png")));
    }
}

#[test]
fn quick_play_respects_the_focused_result_and_rechecks_availability() {
    for grouped in [false, true] {
        let mut s = mixed_library();
        s.lib.grouped = grouped;
        s.selected_game_id = Some("test:0".into());
        s.set_library_filter(LibraryFilter::Store("Epic".into()));
        let mut rt = runtime(s, (1280.0, 720.0));
        rt.on_key = Some(crate::on_key);
        assert_eq!(home_active_id(&rt.state).as_deref(), Some("test:2"));
        rt.update(|s, tx| {
            s.apply_gamepad_action(GamepadAction::QuickPlay, tx);
            quick_play::play_visible(s, "test:0", None);
        });
        assert!(rt.state.feedback.invoked.is_none());
        let key = if grouped {
            "tile-test:2"
        } else {
            "grid-tile-test:2"
        };
        rt.update(|_, tx| tx.focus(key, true));
        settle(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some(key));
        rt.update(|s, tx| {
            s.games[2].update_available = true;
            s.apply_gamepad_action(GamepadAction::QuickPlay, tx);
            s.games[2].update_available = false;
            s.lib.selecting = true;
            s.apply_gamepad_action(GamepadAction::QuickPlay, tx);
            s.lib.selecting = false;
        });
        assert!(rt.state.feedback.invoked.is_none());
        rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::QuickPlay, tx));
        assert_eq!(rt.state.feedback.invoked.as_deref(), Some("launch:test:2"));
    }
}

#[test]
fn a_stale_hidden_filter_is_visible_and_removable_without_leaving_hidden() {
    let mut s = mixed_library();
    s.settings.hidden_games = vec!["test:0".into(), "test:2".into()];
    s.library_show_hidden = true;
    s.set_library_filter(LibraryFilter::Store("Steam".into()));
    let mut rt = runtime(s, (1280.0, 720.0));
    assert_eq!(rt.state.library_snapshot().visible_tiles(), [0]);
    click(&mut rt, "library-hidden-filter");
    assert!(rt.state.library_show_hidden);
    assert!(!rt.state.lib.filter.active());
    assert_eq!(rt.state.library_snapshot().visible_tiles().len(), 2);
}

#[test]
fn an_empty_filtered_collection_with_saved_folders_offers_recovery() {
    let mut s = mixed_library();
    s.start_new_folder(Some("test:0".into()), None);
    s.lib.folder_name_edit.text = "Trips".into();
    s.lib.folder_name_edit.sync_invariants();
    assert!(s.commit_folder_edit());
    s.open_all_games();
    s.set_library_filter(LibraryFilter::Store("GOG".into()));
    let mut rt = runtime(s, (1280.0, 720.0));
    assert!(rt.presented("library-list-empty").is_some());
    assert_eq!(home_active_id(&rt.state), None);
    click(&mut rt, "reset-filters");
    assert_eq!(rt.state.library_snapshot().visible_tiles().len(), 5);
    assert_eq!(rt.state.library_folders()[0].name, "Trips");
}

#[test]
fn controller_moves_from_the_focused_grouped_result_after_filtering() {
    let mut s = mixed_library();
    s.lib.grouped = true;
    s.selected_game_id = Some("test:0".into());
    s.set_library_filter(LibraryFilter::Store("Epic".into()));
    let mut rt = runtime(s, (1280.0, 720.0));
    rt.on_key = Some(crate::on_key);
    assert_eq!(list_ids(&rt.state), ["test:2", "test:4"]);
    rt.update(|_, tx| tx.focus("nav-library", true));
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("nav-library"));
    for key in ["tile-test:2", "tile-test:4"] {
        rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::Down, tx));
        settle(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some(key));
    }
}

#[test]
fn controller_cannot_start_a_library_game_during_onboarding_or_from_a_sheet() {
    let mut s = mixed_library();
    s.selected_game_id = Some("test:0".into());
    let mut rt = runtime(s, (1280.0, 720.0));
    rt.update(|s, tx| {
        s.setup.beat = Some(0);
        s.apply_gamepad_action(GamepadAction::QuickPlay, tx);
        quick_play::play_visible(s, "test:0", None);
        s.setup.beat = None;
        s.chrome.shortcuts_open = true;
        s.apply_gamepad_action(GamepadAction::QuickPlay, tx);
        quick_play::play_visible(s, "test:0", None);
    });
    assert!(rt.state.feedback.invoked.is_none());
}

#[test]
fn quick_play_checks_the_selected_store_copy_at_the_time_of_activation() {
    for (installed, keyboard) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut s = mixed_library();
        s.selected_game_id = Some("test:0".into());
        s.games[0].variants = vec![
            exo_rpc::GameVariant {
                id: "test:0".into(),
                store: "steam".into(),
                installed: true,
                owned: true,
                ..Default::default()
            },
            exo_rpc::GameVariant {
                id: "gog:other".into(),
                store: "gog".into(),
                installed,
                owned: true,
                ..Default::default()
            },
        ];
        s.select_game_source("gog:other");
        s.open_all_games();
        let mut rt = runtime(s, (1280.0, 720.0));
        rt.on_key = Some(crate::on_key);
        rt.update(|s, tx| {
            quick_play::play_visible(s, "test:0", Some("test:0"));
            tx.focus("grid-tile-test:0", true);
        });
        settle(&mut rt);
        assert!(rt.state.feedback.invoked.is_none());
        assert_eq!(rt.presented_focus_key(), Some("grid-tile-test:0"));
        if keyboard {
            rt.key(rune::KeyEvent {
                key: Key::Enter,
                mods: rune::Mods {
                    ctrl: true,
                    ..Default::default()
                },
            });
        } else {
            rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::QuickPlay, tx));
        }
        settle(&mut rt);
        assert_eq!(
            rt.state.feedback.invoked.as_deref(),
            installed.then_some("launch:gog:other")
        );
        assert!(rt.state.browsing_games());
    }
}

#[test]
fn the_boot_gate_owns_the_controller_and_the_first_start_note_does_not() {
    let mut s = mixed_library();
    s.selected_game_id = Some("test:0".into());
    let mut rt = runtime(s, (1280.0, 720.0));
    rt.update(|s, tx| {
        s.boot.intro = crate::boot::BootIntro::Playing { start: 0.0 };
        assert!(!quick_play::allowed(s));
        s.apply_gamepad_action(GamepadAction::QuickPlay, tx);
        quick_play::play_visible(s, "test:0", None);
    });
    assert!(rt.state.feedback.invoked.is_none());

    let mut s = mixed_library();
    s.selected_game_id = Some("test:0".into());
    s.setup = crate::setup::SetupFlow::first_run();
    let rt = runtime(s, (1280.0, 720.0));
    assert!(rt.state.setup.welcome && quick_play::allowed(&rt.state));
}

fn with_second_store(grouped: bool) -> AppState {
    let mut s = mixed_library();
    s.lib.grouped = grouped;
    s.selected_game_id = Some("test:0".into());
    s.games[0].canonical_title_key = Some("voyage".into());
    s.games[0].variants = vec![
        exo_rpc::GameVariant {
            id: "test:0".into(),
            store: "steam".into(),
            installed: true,
            owned: true,
            ..Default::default()
        },
        exo_rpc::GameVariant {
            id: "gog:other".into(),
            store: "gog".into(),
            installed: true,
            owned: true,
            ..Default::default()
        },
    ];
    s
}

#[test]
fn regrouping_updates_every_bulk_pick_and_keeps_the_range_anchor() {
    for keep_first in [true, false] {
        let mut s = with_second_store(false);
        s.enter_select_mode();
        s.selected_game_id = Some("test:4".into());
        s.toggle_pick_game("test:2", false);
        s.toggle_pick_game("test:0", false);
        assert_eq!(s.lib.pick_anchor.as_deref(), Some("test:0"));
        let mut cards = s.games.clone();
        let mut next = cards[0].for_copy(&cards[0].variants[1]);
        next.variants.swap(0, 1);
        if !keep_first {
            next.variants.clear();
        }
        cards[0] = next;
        assert!(s.apply_library_event(exo_rpc::LibraryPayload {
            games: cards,
            ..Default::default()
        }));
        assert_eq!(s.lib.pick_anchor.as_deref(), Some("gog:other"));
        assert_eq!(s.lib.picked.len(), 2);
        assert!(s.lib.picked.contains("gog:other"));
        assert!(s.lib.picked.contains("test:2"));
        let ids = s.picked_visible_games().0;
        assert_eq!(ids.len(), 2);
        s.toggle_pick_game("test:4", true);
        assert!(s.lib.picked.contains("test:4"));
        assert_eq!(s.lib.pick_anchor.as_deref(), Some("gog:other"));
    }
}

#[test]
fn game_menus_use_the_displayed_store_but_organize_the_whole_card() {
    for grouped in [false, true] {
        for (item, expected) in [
            ("ctx-game-primary", "launch:gog:other"),
            ("ctx-game-primary", "game.update:gog:other"),
            ("ctx-game-primary", "game.install:gog:other"),
            ("ctx-game-folder", "game.openFolder:gog:other"),
            ("ctx-game-pin", "unpin"),
            ("ctx-game-props", "properties"),
        ] {
            let mut s = with_second_store(grouped);
            s.games[0].variants[1].update_available = expected.starts_with("game.update");
            s.games[0].variants[1].installed = !expected.starts_with("game.install");
            s.select_game_source("gog:other");
            s.open_all_games();
            s.set_library_filter(LibraryFilter::Store("GOG".into()));
            let mut rt = runtime(s, (1280.0, 720.0));
            let tile = if grouped {
                "tile-test:0"
            } else {
                "grid-tile-test:0"
            };
            let (x, y) = rt.find(tile).unwrap();
            rt.secondary_down(x, y);
            rt.secondary_up(x, y);
            settle(&mut rt);
            assert!(matches!(rt.state.context_menu.as_ref().map(|m| &m.target),
                Some(ContextMenuTarget::GameCard(id)) if id == "test:0"));
            click(&mut rt, item);
            match expected {
                "unpin" => {
                    assert!(!rt.state.is_pinned_game("test:0"));
                    assert!(!rt.state.is_pinned_game("gog:other"));
                }
                "properties" => {
                    rt.frame(0.2);
                    settle(&mut rt);
                    assert!(rt.state.game_overview_visible());
                    let heading = rt.presented("gp2-options-heading").unwrap().0;
                    assert!(
                        heading[1] >= exo_kit::TOP_BAR_ROOM_INSET - 0.5
                            && heading[1] + heading[3] <= 720.0,
                        "settings heading {heading:?}"
                    );
                    assert!(!rt.state.props_open);
                    assert_eq!(rt.state.selected_game_id.as_deref(), Some("test:0"));
                    assert_eq!(
                        rt.state.active_game_view(&rt.state.games[0]).id,
                        "gog:other"
                    );
                }
                _ => assert_eq!(
                    rt.state.feedback.invoked.as_deref(),
                    Some(expected),
                    "{tile} {item}"
                ),
            }
        }
    }
}

#[test]
fn saved_sibling_ids_keep_grouped_games_hidden_pinned_and_in_their_folders() {
    use crate::library_state::FOLDERS_PREF;
    let mut s = with_second_store(true);
    s.settings.hidden_games = vec!["GOG:OTHER".into(), "missing:game".into()];
    s.settings.ui_prefs.insert(
        FAVORITES_PREF.into(),
        serde_json::json!(["GOG:OTHER", "missing:pin"]),
    );
    s.apply_library(exo_rpc::LibraryPayload {
        games: s.games.clone(),
        ..Default::default()
    });
    assert!(s.library_snapshot().hidden_indices.contains(&0));
    assert!(s.is_pinned_game("test:0"));
    assert_eq!(s.pinned_games(), ["test:0", "missing:pin"]);
    s.toggle_hide_game("test:0");
    assert_eq!(s.settings.hidden_games, ["missing:game"]);
    assert!(s.library_snapshot().library_indices.contains(&0));
    s.toggle_pin_game("test:0");
    assert_eq!(s.pinned_games(), ["missing:pin"]);
    s.settings.ui_prefs.insert(
        FOLDERS_PREF.into(),
        serde_json::json!([
            {"id":"one","name":"Favorites","gameIds":["GOG:OTHER","test:0","missing:folder"]}
        ]),
    );
    assert_eq!(s.folder_for_game("test:0").as_deref(), Some("one"));
    assert_eq!(
        s.library_folders()[0].game_ids,
        ["test:0", "missing:folder"]
    );
    s.toggle_pin_game("test:0");
    assert!(s.folder_for_game("test:0").is_none());
    assert_eq!(s.library_folders()[0].game_ids, ["missing:folder"]);
    assert_eq!(s.pinned_games(), ["missing:pin", "test:0"]);
}

#[cfg(windows)]
#[test]
fn library_edits_keep_unrelated_settings_and_coalesce_fast_hide_changes() {
    let mut s = with_second_store(true);
    let host = crate::host_recorder::RecordingHost::responding(|method, args| {
        (method == "settings.set").then(|| {
            Ok(serde_json::json!({
                "hiddenGames":args["hiddenGames"], "preferredGameSources":{"voyage":"test:0"}
            }))
        })
    });
    host.attach(&mut s);
    s.toggle_hide_game("test:0");
    let first = host.take_replies();
    s.toggle_hide_game("test:1");
    s.toggle_hide_game("test:0");
    s.settings
        .preferred_game_sources
        .insert("voyage".into(), "gog:other".into());
    let sent = || {
        host.sent()
            .into_iter()
            .filter(|(m, _)| m == "settings.set")
            .map(|(_, v)| v["hiddenGames"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(sent(), [serde_json::json!(["test:0"])]);
    first(&mut s);
    let second = host.take_replies();
    assert_eq!(sent(), [serde_json::json!(["test:1"])]);
    assert_eq!(s.settings.hidden_games, ["test:1"]);
    second(&mut s);
    assert_eq!(s.settings.preferred_game_sources["voyage"], "gog:other");
    assert_eq!(s.settings.hidden_games, ["test:1"]);
    s.toggle_hide_game("test:3");
    let stale = host.take_replies();
    s.host_disconnected("disconnect".into());
    s.rpc_generation += 1;
    host.attach(&mut s);
    s.settings.hidden_games = vec!["test:4".into()];
    stale(&mut s);
    assert_eq!(s.settings.hidden_games, ["test:4"]);
}

#[cfg(windows)]
#[test]
fn a_folder_move_saves_pins_and_folders_together_and_rolls_both_back_on_failure() {
    use crate::library_state::FOLDERS_PREF;
    let mut s = with_second_store(true);
    s.settings.ui_prefs.insert(
        FOLDERS_PREF.into(),
        serde_json::json!([
            {"id":"one","name":"Favorites","gameIds":[]}
        ]),
    );
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "settings.set").then(|| Err("write failed".into()))
    });
    host.attach(&mut s);
    s.move_game_to_folder("test:0", "one");
    let finish = host.take_replies();
    let patches: Vec<_> = host
        .sent()
        .into_iter()
        .filter(|(m, _)| m == "settings.set")
        .collect();
    assert_eq!(patches.len(), 1);
    assert_eq!(
        patches[0].1["uiPrefs"][FAVORITES_PREF],
        serde_json::json!(["TEST:2", "test:1"])
    );
    assert_eq!(
        patches[0].1["uiPrefs"][FOLDERS_PREF][0]["gameIds"],
        serde_json::json!(["test:0"])
    );
    assert!(!s.is_pinned_game("test:0"));
    assert!(s.folder_for_game("test:0").is_some());
    finish(&mut s);
    assert!(s.is_pinned_game("test:0"));
    assert!(s.folder_for_game("test:0").is_none());
}

#[cfg(windows)]
#[test]
fn a_failed_folder_deletion_cannot_steal_the_new_folders_id_or_lose_its_game() {
    use crate::library_state::FOLDERS_PREF;
    let mut s = with_second_store(true);
    s.settings.ui_prefs.insert(
        FOLDERS_PREF.into(),
        serde_json::json!([
            {"id":"folder-1","name":"Old","gameIds":["test:4"]}
        ]),
    );
    let mut first = true;
    let host = crate::host_recorder::RecordingHost::responding(move |method, args| {
        (method == "settings.set").then(|| {
            if std::mem::take(&mut first) {
                Err("disk full".into())
            } else {
                Ok(serde_json::json!({"uiPrefs":args["uiPrefs"]}))
            }
        })
    });
    host.attach(&mut s);
    s.delete_folder("folder-1");
    let fail = host.take_replies();
    s.start_new_folder(Some("test:0".into()), None);
    assert_ne!(s.lib.folder_edit.as_ref().unwrap().folder_id, "folder-1");
    fail(&mut s);
    assert!(s.lib.last_deleted_folder.is_none());
    s.lib.folder_edit.as_mut().unwrap().folder_id = "folder-1".into();
    s.lib.folder_name_edit.text = "New".into();
    assert!(s.commit_folder_edit());
    host.take_replies()(&mut s);
    assert_eq!(s.library_folders().len(), 2);
    assert_eq!(s.folder_for_game("test:4").as_deref(), Some("folder-1"));
    assert!(
        s.folder_for_game("test:0")
            .is_some_and(|id| id != "folder-1")
    );
    assert!(!s.is_pinned_game("test:0"));
    s.undo_delete_folder();
    assert_eq!(s.library_folders().len(), 2);
}

#[cfg(windows)]
#[test]
fn moving_to_a_new_folder_does_not_save_an_empty_folder_first() {
    use crate::library_state::FOLDERS_PREF;
    let mut s = with_second_store(true);
    let host = crate::host_recorder::RecordingHost::responding(|method, args| {
        (method == "settings.set").then(|| Ok(serde_json::json!({"uiPrefs":args["uiPrefs"]})))
    });
    host.attach(&mut s);
    s.start_new_folder(Some("test:0".into()), None);
    s.lib.folder_name_edit.text = "Favorites".into();
    assert!(s.commit_folder_edit());
    let done = host.take_replies();
    let sent = host.sent();
    let patches: Vec<_> = sent.iter().filter(|(m, _)| m == "settings.set").collect();
    assert_eq!(patches.len(), 1);
    assert_eq!(
        patches[0].1["uiPrefs"][FOLDERS_PREF][0]["gameIds"],
        serde_json::json!(["test:0"])
    );
    assert!(!s.is_pinned_game("test:0"));
    done(&mut s);
    assert!(s.folder_for_game("test:0").is_some());
    assert!(!host.sent().iter().any(|(m, _)| m == "settings.set"));
}

#[test]
fn preferred_sources_survive_grouped_navigation_and_drive_the_store_filter() {
    let mut s = with_second_store(true);
    assert!(!library_stores(&s).contains(&"GOG"));
    s.select_game_source("gog:other");
    s.open_all_games();
    assert!(library_stores(&s).contains(&"GOG"));
    let mut rt = runtime(s, (1280.0, 720.0));
    rt.on_key = Some(crate::on_key);
    rt.update(|_, tx| tx.focus("tile-test:0", true));
    settle(&mut rt);
    for (action, key) in [
        (GamepadAction::Up, "tile-test:1"),
        (GamepadAction::Down, "tile-test:0"),
    ] {
        rt.update(|s, tx| s.apply_gamepad_action(action, tx));
        settle(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some(key));
    }
    assert!(rt.state.game_page.selected_variant_id.is_none());
    rt.update(|s, tx| {
        s.set_library_filter(LibraryFilter::Store("Steam".into()));
        assert!(!s.library_snapshot().visible_tiles().contains(&0));
        s.apply_gamepad_action(GamepadAction::QuickPlay, tx);
        assert!(s.feedback.invoked.is_none());
        s.set_library_filter(LibraryFilter::Store("GOG".into()));
        assert_eq!(s.library_snapshot().visible_tiles(), [0]);
        s.apply_gamepad_action(GamepadAction::QuickPlay, tx);
    });
    assert_eq!(
        rt.state.feedback.invoked.as_deref(),
        Some("launch:gog:other")
    );
    rt.update(|s, _| {
        s.settings.preferred_game_sources.clear();
        assert!(s.library_snapshot().visible_tiles().is_empty());
    });
}

#[test]
fn the_hover_control_plays_without_opening_the_page_or_moving_the_grid() {
    let mut rt = runtime(mixed_library(), (1280.0, 720.0));
    let tile = "grid-tile-test:2";
    let play = "grid-play-test:2";
    let before = rt.presented(tile).unwrap().0;
    assert!(rt.presented(play).unwrap().1 < 0.01);
    assert!(rt.presented("grid-play-test:1").is_none());
    let (x, y) = rt.find(tile).unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    let (button, opacity) = rt.presented(play).unwrap();
    assert!(opacity > 0.99, "hover opacity {opacity}");
    assert_eq!(rt.presented(tile).unwrap().0, before);
    let cover = rt.presented("grid-cover-test:2").unwrap().0;
    assert!(button[0] > cover[0] && button[1] > cover[1]);
    assert!(button[0] + button[2] < cover[0] + cover[2]);
    assert!(button[1] + button[3] < cover[1] + cover[3]);
    click(&mut rt, play);
    assert_eq!(rt.state.feedback.invoked.as_deref(), Some("launch:test:2"));
    assert!(rt.state.browsing_games());
}

#[test]
fn pressing_the_unrevealed_corner_does_not_launch_a_game() {
    let mut rt = runtime(mixed_library(), (1280.0, 720.0));
    let (rect, opacity) = rt.presented("grid-play-test:2").unwrap();
    assert!(opacity < 0.01);
    let x = rect[0] + rect[2] * 0.5;
    let y = rect[1] + rect[3] * 0.5;
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.state.feedback.invoked.is_none());
    assert!(rt.state.game_overview_visible());
}

#[test]
fn quick_play_only_appears_on_idle_playable_games() {
    let mut rt = runtime(mixed_library(), (1280.0, 720.0));
    let play = "grid-play-test:2";
    assert!(rt.presented(play).is_some());
    for state in 0..9 {
        rt.update(|s, _| {
            let g = &mut s.games[2];
            g.update_available = state == 0;
            g.is_running = state == 1;
            g.entitlement_state = (state == 2).then(|| "notOwned".into());
            s.lib.selecting = state == 3;
            s.game_page.primary_busy = state == 4;
            s.feedback.installing = (state == 5).then(|| "test:2".into());
            s.install_progress = (state == 6).then(|| InstallProgress {
                game_id: Some("test:2".into()),
                is_active: true,
                ..Default::default()
            });
            s.install_queue = (state == 7).then(|| exo_rpc::InstallQueueEvent {
                queued_game_ids: vec!["test:2".into()],
                ..Default::default()
            });
        });
        settle(&mut rt);
        assert_eq!(rt.presented(play).is_some(), state == 8, "state {state}");
        if state < 8 {
            rt.update(|s, _| quick_play::play_visible(s, "test:2", Some("test:2")));
            assert!(rt.state.feedback.invoked.is_none());
        }
    }
}

#[test]
fn missing_covers_use_names_and_keep_the_store_mark_inside_the_caption() {
    let mut s = mixed_library();
    s.games[0].title = "Gold® Rush 2".into();
    s.games[1].title = "透明な夜に".into();
    s.games[2].title = "A Long Title With A VeryLongSingleWordAndMore™".into();
    let rt = runtime(s, (1280.0, 720.0));
    for game in &rt.state.games {
        let cover = rt.presented(&format!("grid-cover-{}", game.id)).unwrap().0;
        let store = rt.presented(&format!("grid-store-{}", game.id)).unwrap().0;
        assert!(store[1] >= cover[1] + cover[3]);
        assert!(store[0] + store[2] <= cover[0] + cover[2] + 1.0);
        let title = display_title(&game.title);
        assert!(
            rt.elements()
                .iter()
                .filter(|node| node.text.as_deref() == Some(title.as_ref()))
                .count()
                >= 2,
            "poster and caption: {title}"
        );
    }
}
