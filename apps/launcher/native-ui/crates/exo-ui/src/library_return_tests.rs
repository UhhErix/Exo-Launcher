use crate::state::AppState;
use exo_kit::proof::{Proof, settle};
use rune::{Key, KeyEvent, Mods, PointerButton, Runtime};

const SIZES: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)];

pub(crate) fn proof_sizes() -> Vec<(u32, u32)> {
    let listed = std::env::var("EXO_PROOF_SIZES").unwrap_or_default();
    if listed.trim().is_empty() {
        return SIZES.to_vec();
    }
    listed
        .split(',')
        .map(|part| {
            let (w, h) = part.trim().split_once('x').unwrap();
            (w.trim().parse().unwrap(), h.trim().parse().unwrap())
        })
        .collect()
}

fn mount(size: (u32, u32)) -> Runtime<AppState> {
    let mut s = AppState::with_demo_games();
    s.settings.reduce_motion = true;
    s.games = (0..160)
        .map(|i| exo_rpc::Game {
            id: format!("local:{i:03}"),
            store: "local".into(),
            title: format!("Star Voyage {i:03}"),
            installed: true,
            owned: true,
            ..Default::default()
        })
        .collect();
    s.selected_game_id = Some(s.games[0].id.clone());
    s.bump_library_revision();
    crate::typecast::home(&mut s);
    let dims = (size.0 as f32, size.1 as f32);
    s.chrome.top_bar_width = dims.0;
    s.chrome.window_height = dims.1;
    let mut rt = Proof::runtime(s, crate::shell::view, dims, 1.0);
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    rt
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    rt.try_click(key).unwrap();
    settle(rt);
}

fn page(rt: &Runtime<AppState>, width: u32) {
    let [x, _, w, _] = rt.presented("gp2-page").expect("game page").0;
    assert!(x.abs() < 0.5 && (w * rt.env().scale - width as f32).abs() < 1.0);
    assert!(rt.presented("library-list").is_none());
    assert!(rt.presented("library-all-games-grid").is_none());
    assert!(rt.presented("gp2-back").is_some());
}

fn show_settings(rt: &mut Runtime<AppState>) {
    rt.update(|s, _| s.props_open = true);
    settle(rt);
    assert!(rt.presented("gp2-options").is_some());
    assert_eq!(rt.presented_focus_key(), Some("props-launch-trigger"));
}

fn back(rt: &mut Runtime<AppState>, way: u8) {
    match way {
        0 => {
            rt.update(|_, tx| tx.scroll_key_to("gp2-back", 64.0));
            settle(rt);
            click(rt, "gp2-back");
        }
        1 => {
            rt.key(Key::Escape.into());
        }
        2 => {
            let (x, y) = rt.find("gp2-page").unwrap();
            rt.button_down(x, y, PointerButton::Back);
            rt.button_up(x, y, PointerButton::Back);
        }
        _ => rt.update(|s, tx| s.apply_gamepad_action(crate::gamepad::GamepadAction::Back, tx)),
    }
    settle(rt);
}

fn open_scrolled_tile(rt: &mut Runtime<AppState>, size: (u32, u32), way: u8) {
    rt.update(|_, tx| tx.scroll_to_instant("library-all-games-scroll", 0.0, 680.0));
    settle(rt);
    let offset = rt.state.chrome.library_grid_y.get();
    assert!(offset > 500.0);
    let key = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|k| {
            k.starts_with("grid-tile-")
                && rt.presented(k).is_some_and(|([_, y, _, h], _)| {
                    y > 100.0 && y + h < crate::library::viewport(&rt.state).1 - 20.0
                })
        })
        .expect("fully visible card");
    let before = rt.presented(&key).unwrap().0;
    click(rt, &key);
    page(rt, size.0);
    back(rt, way);
    assert!(rt.presented("library-all-games-grid").is_some());
    assert!((rt.state.chrome.library_grid_y.get() - offset).abs() < 1.0);
    assert_eq!(rt.presented_focus_key(), Some(key.as_str()));
    assert_eq!(rt.presented(&key).unwrap().0, before);
}

#[test]
fn every_game_entry_fills_the_window_and_back_restores_the_origin() {
    for size in SIZES {
        let mut rt = mount(size);
        click(&mut rt, "typecast-next");
        let id = rt.state.selected_game_id.clone();
        for way in 0..4 {
            click(&mut rt, "typecast-details");
            page(&rt, size.0);
            back(&mut rt, way);
            assert!(rt.presented("typecast-strip").is_some());
            assert_eq!(rt.state.selected_game_id, id);
            rt.key(KeyEvent {
                key: Key::Command('k'),
                mods: Mods {
                    ctrl: true,
                    ..Default::default()
                },
            });
            settle(&mut rt);
            rt.key(Key::Text("Voyage 032".into()).into());
            settle(&mut rt);
            click(&mut rt, "command-palette-pal-game-local:032");
            page(&rt, size.0);
            back(&mut rt, way);
            assert!(rt.presented("palette-input").is_some());
            assert_eq!(rt.state.palette_query.text, "Voyage 032");
            assert!(rt.presented("command-palette-pal-game-local:032").is_some());
            rt.key(Key::Escape.into());
            settle(&mut rt);
        }
        click(&mut rt, "home-all-games");
        click(&mut rt, "all-games-groups");
        let [x, _, w, _] = rt.presented("library-all-games-groups").unwrap().0;
        assert!(x.abs() < 0.5 && (w * rt.env().scale - size.0 as f32).abs() < 1.0);
        assert!(rt.presented("library-list").unwrap().0[2] > 0.8 * w);
        assert!(rt.presented("gp2-page").is_none());
        let gid = rt.state.selected_game_id.clone().expect("selected game");
        click(&mut rt, &format!("tile-{gid}"));
        page(&rt, size.0);
        back(&mut rt, 3);
        assert!(rt.presented("library-all-games-groups").is_some());
        assert!(rt.presented("gp2-page").is_none());
        click(&mut rt, "all-games-groups");
        for way in 0..4 {
            open_scrolled_tile(&mut rt, size, way);
        }
        rt.key(KeyEvent {
            key: Key::Command('f'),
            mods: Mods {
                ctrl: true,
                ..Default::default()
            },
        });
        settle(&mut rt);
        rt.key(Key::Text("Voyage 013".into()).into());
        settle(&mut rt);
        click(&mut rt, "grid-tile-local:013");
        page(&rt, size.0);
        back(&mut rt, 1);
        assert_eq!(rt.state.library_search.text, "Voyage 013");
        assert!(rt.presented("grid-tile-local:013").is_some());
    }
}

fn pad(rt: &mut Runtime<AppState>, action: crate::gamepad::GamepadAction) {
    rt.update(|s, tx| s.apply_gamepad_action(action, tx));
    settle(rt);
}

#[test]
fn controller_visits_title_actions_and_settings_and_backs_out_in_one_step() {
    use crate::gamepad::GamepadAction::{Back, Down, Left, Right};
    for size in SIZES {
        let mut rt = mount(size);
        let id = rt.state.selected_game_id.clone();
        click(&mut rt, "typecast-details");
        assert_eq!(rt.presented_focus_key(), Some("gp2-back"));
        for (action, key) in [
            (Down, "gp2-hero-title"),
            (Down, "gp-play"),
            (Right, "gp2-pin-button"),
            (Right, "gp2-captures-button"),
            (Left, "gp2-pin-button"),
            (Left, "gp-play"),
        ] {
            pad(&mut rt, action);
            assert_eq!(rt.presented_focus_key(), Some(key), "{size:?}");
        }
        for _ in 0..3 {
            pad(&mut rt, Down);
            if rt.presented_focus_key() != Some("gp2-see-all") {
                break;
            }
        }
        let setting = rt.presented_focus_key().unwrap().to_owned();
        let [x, y, w, h] = rt.presented(&setting).unwrap().0;
        let [sx, sy, sw, sh] = rt.presented("gp2-options").unwrap().0;
        assert!(
            x >= sx && x + w <= sx + sw && y >= sy && y + h <= sy + sh,
            "{size:?}: Down from Play reaches the settings, got {setting}"
        );
        assert!(
            y >= exo_kit::TOP_BAR_ROOM_INSET && y + h <= size.1 as f32,
            "{size:?}: the setting the controller reached is on screen: {setting}"
        );
        pad(&mut rt, Back);
        assert!(rt.presented("typecast-strip").is_some());
        assert_eq!(rt.state.selected_game_id, id);
    }
}

#[tear_pbt::test(runs = 24)]
fn repeated_settings_visits_and_returns_preserve_the_opened_grid_card() {
    use tear_pbt::prelude::*;
    let way = r#gen::constant_from([0u8, 1, 2, 3]);
    property(r#gen::vec(way, 1..=5), |_cx, ways| {
        let size = (1920, 1080);
        let mut rt = mount(size);
        click(&mut rt, "home-all-games");
        let key = "grid-tile-local:000";
        let card = rt.presented(key).unwrap().0;
        for way in ways {
            click(&mut rt, key);
            page(&rt, size.0);
            show_settings(&mut rt);
            back(&mut rt, way);
            assert_eq!(rt.presented_focus_key(), Some(key));
            assert_eq!(rt.presented(key).unwrap().0, card);
            assert!(rt.presented("gp2-page").is_none());
        }
    })
    .seed(0x1412_2026)
    .id("gamepage-grid-return")
    .check();
}

#[test]
fn groups_row_activation_opens_the_page_without_launching() {
    let mut rt = mount((1920, 1080));
    click(&mut rt, "home-all-games");
    click(&mut rt, "all-games-groups");
    assert!(rt.presented("library-all-games-groups").is_some());

    // Single click opens the full page; Back restores the same row and focus.
    click(&mut rt, "tile-local:003");
    assert!(rt.presented("gp2-page").is_some());
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:003"));
    assert!(rt.state.feedback.invoked.is_none());
    assert!(rt.state.lib.game_holds.is_empty());
    click(&mut rt, "gp2-back");
    assert!(rt.presented("library-all-games-groups").is_some());
    assert_eq!(rt.presented_focus_key(), Some("tile-local:003"));

    // Enter opens the focused tile without launching or installing.
    rt.update(|_, tx| tx.focus("tile-local:001", true));
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.presented("gp2-page").is_some());
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:001"));
    assert!(rt.state.feedback.invoked.is_none());
    assert!(rt.state.lib.game_holds.is_empty());
    click(&mut rt, "gp2-back");
    assert_eq!(rt.presented_focus_key(), Some("tile-local:001"));

    // Space activates the focused row like a grid card.
    rt.update(|_, tx| tx.focus("tile-local:002", true));
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.presented("gp2-page").is_some());
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:002"));
    assert!(rt.state.feedback.invoked.is_none());
    assert!(rt.state.lib.game_holds.is_empty());
    click(&mut rt, "gp2-back");
    assert_eq!(rt.presented_focus_key(), Some("tile-local:002"));

    // Double-click by pointer also opens the page, not launch or install.
    let (x, y) = rt.find("tile-local:010").expect("tile");
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }
    settle(&mut rt);
    assert!(rt.presented("gp2-page").is_some());
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:010"));
    assert!(rt.state.feedback.invoked.is_none());
    assert!(rt.state.lib.game_holds.is_empty());
}

#[test]
fn backspace_returns_to_the_origin_from_the_top_and_from_the_settings() {
    let mut rt = mount((1920, 1080));
    click(&mut rt, "home-all-games");
    click(&mut rt, "grid-tile-local:000");
    page(&rt, 1920);
    rt.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.presented("gp2-page").is_none());
    assert!(rt.presented("library-all-games-grid").is_some());
    assert_eq!(rt.presented_focus_key(), Some("grid-tile-local:000"));

    click(&mut rt, "grid-tile-local:000");
    page(&rt, 1920);
    show_settings(&mut rt);
    rt.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.presented("gp2-page").is_none());
    assert!(rt.presented("library-all-games-grid").is_some());
    assert_eq!(rt.presented_focus_key(), Some("grid-tile-local:000"));
}

fn ring_shown(rt: &Runtime<AppState>) -> bool {
    rt.elements().iter().any(|e| e.focus_visible)
}

#[test]
fn arriving_focus_shows_its_ring_for_keys_and_the_controller_never_for_the_mouse() {
    let mut rt = mount((1920, 1080));
    click(&mut rt, "home-all-games");
    let tile = "grid-tile-local:000";
    click(&mut rt, tile);
    page(&rt, 1920);
    assert_eq!(rt.presented_focus_key(), Some("gp2-back"));
    assert!(!ring_shown(&rt), "mouse open");
    show_settings(&mut rt);
    assert!(!ring_shown(&rt), "settings asked for without a key");
    back(&mut rt, 0);
    assert_eq!(rt.presented_focus_key(), Some(tile));
    assert!(!ring_shown(&rt), "mouse return to the grid");

    click(&mut rt, tile);
    rt.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some(tile));
    assert!(ring_shown(&rt), "key return");

    click(&mut rt, tile);
    page(&rt, 1920);
    assert!(!ring_shown(&rt), "mouse open after a key return");
    show_settings(&mut rt);
    assert!(!ring_shown(&rt), "settings after a key return");
    pad(&mut rt, crate::gamepad::GamepadAction::Back);
    assert_eq!(rt.presented_focus_key(), Some(tile));
    assert!(ring_shown(&rt), "controller return");
}

#[test]
fn the_mouse_side_button_returns_without_a_ring_even_while_keyboard_focus_shows() {
    let mut rt = mount((1920, 1080));
    click(&mut rt, "home-all-games");
    let tile = "grid-tile-local:000";
    for from in ["props-launch-trigger", "gp2-back"] {
        click(&mut rt, tile);
        page(&rt, 1920);
        if from != "gp2-back" {
            show_settings(&mut rt);
        }
        rt.update(move |_, tx| tx.focus(from, true));
        settle(&mut rt);
        assert!(ring_shown(&rt), "{from}: keyboard focus shows on the page");
        back(&mut rt, 2);
        assert!(rt.presented("library-all-games-grid").is_some());
        assert_eq!(rt.presented_focus_key(), Some(tile));
        assert!(!ring_shown(&rt), "{from}: side button back to the grid");
    }
}

#[test]
fn a_mouse_open_after_the_controller_draws_no_ring() {
    use crate::gamepad::GamepadAction::Back;
    let mut rt = mount((1920, 1080));
    click(&mut rt, "typecast-details");
    page(&rt, 1920);
    pad(&mut rt, Back);
    assert!(rt.presented("typecast-strip").is_some());
    assert!(ring_shown(&rt), "controller return to the filmstrip");
    click(&mut rt, "typecast-details");
    page(&rt, 1920);
    assert_eq!(rt.presented_focus_key(), Some("gp2-back"));
    assert!(!ring_shown(&rt), "mouse details after the controller");
    show_settings(&mut rt);
    assert!(!ring_shown(&rt), "settings after the controller");
    back(&mut rt, 0);
    assert!(rt.presented("typecast-strip").is_some());
    assert!(!ring_shown(&rt), "mouse return to the filmstrip");
}

#[test]
fn properties_chosen_by_key_rings_the_first_setting_and_by_mouse_does_not() {
    for keys in [true, false] {
        let mut rt = mount((1920, 1080));
        click(&mut rt, "home-all-games");
        rt.update(|_, tx| tx.focus("grid-tile-local:000", true));
        settle(&mut rt);
        rt.key(KeyEvent {
            key: Key::ContextMenu,
            mods: Mods::default(),
        });
        settle(&mut rt);
        if keys {
            rt.update(|_, tx| tx.focus("ctx-game-props", true));
            settle(&mut rt);
            rt.key(Key::Enter.into());
            settle(&mut rt);
        } else {
            click(&mut rt, "ctx-game-props");
        }
        page(&rt, 1920);
        assert_eq!(rt.presented_focus_key(), Some("props-launch-trigger"));
        assert_eq!(ring_shown(&rt), keys, "keys={keys}");
    }
}

#[test]
fn groups_context_menu_dismiss_returns_focus_to_the_tile_row() {
    let mut rt = mount((1920, 1080));
    click(&mut rt, "home-all-games");
    click(&mut rt, "all-games-groups");
    rt.update(|_, tx| tx.focus("tile-local:000", true));
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::ContextMenu,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.presented("exo-ctx-menu").is_some());
    rt.key(Key::Escape.into());
    settle(&mut rt);
    assert!(rt.presented("exo-ctx-menu").is_none());
    assert_eq!(rt.presented_focus_key(), Some("tile-local:000"));
}

#[test]
fn palette_between_games_back_restores_the_first_page_and_its_place() {
    for options in [false, true] {
        let mut rt = mount((1280, 720));
        click(&mut rt, "typecast-details");
        page(&rt, 1280);
        let top = rt.presented("gp2-hero-title").unwrap().0;
        if options {
            show_settings(&mut rt);
            assert!(
                rt.presented("gp2-hero-title").unwrap().0[1] < top[1] - 40.0,
                "this page must scroll for the check below to mean anything"
            );
        }
        rt.key(KeyEvent {
            key: Key::Command('k'),
            mods: Mods {
                ctrl: true,
                ..Default::default()
            },
        });
        settle(&mut rt);
        assert!(rt.presented("palette-input").is_some());
        rt.key(Key::Text("Voyage 001".into()).into());
        settle(&mut rt);
        click(&mut rt, "command-palette-pal-game-local:001");
        page(&rt, 1280);
        assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:001"));
        assert_eq!(
            rt.presented("gp2-hero-title").unwrap().0,
            top,
            "options={options}: the next game's page starts at its top"
        );

        rt.key(Key::Escape.into());
        settle(&mut rt);
        rt.frame(0.2);
        settle(&mut rt);
        assert_eq!(
            rt.state.selected_game_id.as_deref(),
            Some("local:000"),
            "options={options}: Back must restore page A"
        );
        assert!(rt.presented("palette-input").is_some());
        assert_eq!(rt.presented_focus_key(), Some("palette-input"));
        assert_eq!(rt.state.palette_query.text, "Voyage 001");
        assert!(rt.state.lib.collection_entry_id.as_deref() == Some("local:000"));

        rt.key(Key::Escape.into());
        settle(&mut rt);
        rt.frame(0.2);
        settle(&mut rt);
        assert!(!rt.state.palette_open);
        assert_eq!(rt.state.selected_game_id.as_deref(), Some("local:000"));
        assert!(rt.presented("gp2-page").is_some());
        let title = rt.presented("gp2-hero-title").unwrap().0;
        assert_eq!(
            title[1] < top[1] - 40.0,
            options,
            "options={options}: the first page comes back where it was left: {title:?}"
        );
    }
}

fn assert_single_folder_editor(rt: &Runtime<AppState>) {
    let field = "folder-rename-input";
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref() == Some(field))
            .count(),
        1
    );
    assert!(rt.presented(field).is_some());
    assert_eq!(rt.presented_focus_key(), Some(field));
}

#[test]
fn grouped_search_and_empty_results_keep_one_focused_new_folder_editor() {
    use crate::library_state::LibraryFilter;
    for (grouped, query, filter, matches) in [
        (true, "Voyage 013", LibraryFilter::Installed, 1),
        (true, "Beyond the stars", LibraryFilter::Installed, 0),
        (false, "Beyond the stars", LibraryFilter::Installed, 0),
        (true, "", LibraryFilter::Installed, 160),
        (true, "", LibraryFilter::Store("GOG".into()), 0),
    ] {
        let mut rt = mount((1280, 720));
        click(&mut rt, "home-all-games");
        if !query.is_empty() {
            rt.key(KeyEvent {
                key: Key::Command('f'),
                mods: Mods {
                    ctrl: true,
                    ..Default::default()
                },
            });
            settle(&mut rt);
            rt.key(Key::Text(query.into()).into());
            settle(&mut rt);
        }
        if grouped {
            click(&mut rt, "all-games-groups");
        }
        rt.update(|s, _| s.set_library_filter(filter.clone()));
        settle(&mut rt);
        assert_eq!(rt.state.library_snapshot().visible_tiles().len(), matches);
        click(&mut rt, "home-add-btn");
        click(&mut rt, "lib-add-folder");
        assert!(!rt.state.library_add_open);
        assert_single_folder_editor(&rt);
        assert_eq!(rt.presented("library-list-empty").is_some(), matches == 0);
        rt.key(Key::Text("Trips".into()).into());
        settle(&mut rt);
        assert_eq!(rt.state.lib.folder_name_edit.text, "Trips");
        rt.key(Key::Escape.into());
        settle(&mut rt);
        assert!(rt.presented("folder-rename-input").is_none());
        assert!(rt.state.lib.folder_edit.is_none());
        assert_eq!(rt.state.lib.grouped, grouped);
        assert_eq!(rt.state.library_search.text, query);
        assert_eq!(rt.state.lib.filter, filter.into());
        assert_eq!(rt.state.library_snapshot().visible_tiles().len(), matches);
    }
}

#[test]
fn starting_a_new_folder_keeps_search_filter_and_the_grid_view() {
    use crate::library_state::LibraryFilter;
    let mut rt = mount((1920, 1080));
    click(&mut rt, "home-all-games");
    rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: Mods {
            ctrl: true,
            ..Default::default()
        },
    });
    settle(&mut rt);
    rt.key(Key::Text("Voyage 013".into()).into());
    settle(&mut rt);
    rt.update(|s, _| s.set_library_filter(LibraryFilter::Installed));
    settle(&mut rt);
    assert!(rt.presented("grid-tile-local:013").is_some());
    let search_before = rt.state.library_search.text.clone();
    rt.update(|s, tx| s.start_new_folder(Some("local:013".into()), Some(tx)));
    settle(&mut rt);
    assert_single_folder_editor(&rt);
    assert_eq!(rt.state.library_search.text, search_before);
    assert_eq!(rt.state.lib.filter, LibraryFilter::Installed.into());
    assert!(rt.state.library_all_games);
    rt.key(Key::Text("Action".into()).into());
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    let folder = rt
        .state
        .library_folders()
        .into_iter()
        .find(|f| f.name == "Action")
        .expect("folder committed");
    assert!(folder.game_ids.iter().any(|id| id == "local:013"));
    assert_eq!(rt.state.library_search.text, search_before);
    assert_eq!(rt.state.lib.filter, LibraryFilter::Installed.into());
    assert!(rt.presented("library-all-games-grid").is_some());
    assert!(rt.presented("library-list").is_none());
    assert!(rt.presented("grid-tile-local:013").is_some());
}

#[test]
fn removing_the_open_game_closes_the_page_to_its_saved_origin() {
    let mut rt = mount((1920, 1080));
    click(&mut rt, "home-all-games");
    click(&mut rt, "grid-tile-local:000");
    page(&rt, 1920);
    let mut games = rt.state.games.clone();
    games.retain(|g| g.id != "local:000");
    rt.update(move |s, _| {
        s.apply_library(exo_rpc::LibraryPayload {
            games,
            ..Default::default()
        });
    });
    settle(&mut rt);
    assert!(rt.presented("gp2-page").is_none());
    assert!(rt.presented("library-all-games-grid").is_some());
    assert!(rt.state.library_all_games);
    assert!(rt.state.lib.collection_entry_id.is_none());
    let replacement = rt.state.selected_game_id.clone().expect("selection");
    assert_ne!(replacement, "local:000");
    click(&mut rt, &format!("grid-tile-{replacement}"));
    page(&rt, 1920);
    click(&mut rt, "gp2-back");
    assert!(rt.presented("library-all-games-grid").is_some());
}

#[test]
fn a_group_rows_play_child_button_keeps_its_own_arrow_keys() {
    let mut rt = mount((1920, 1080));
    click(&mut rt, "home-all-games");
    click(&mut rt, "all-games-groups");
    rt.update(|_, tx| tx.focus("play-selected", true));
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("play-selected"));
    for key in [Key::Right, Key::Left] {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut rt);
        assert!(rt.presented("gp2-page").is_none(), "arrow opened the page");
        let focus = rt.presented_focus_key().unwrap_or("");
        assert!(
            focus == "play-selected" || focus.starts_with("tile-local:000"),
            "focus left the row controls: {focus}"
        );
    }
}

#[ignore = "manual PNG proofs"]
#[test]
fn render_all_games_after_return() {
    let mut proof = Proof::new();
    let out = exo_kit::proof::out_dir("exo-proof-game-page-v2");
    for size in proof_sizes() {
        let mut rt = mount(size);
        click(&mut rt, "home-all-games");
        open_scrolled_tile(&mut rt, size, 0);
        proof.save(
            &mut rt,
            size,
            &out.join(format!("returned-grid-{}x{}.png", size.0, size.1)),
        );
    }
}

/// The Stage shows its own game when a list is left, whatever page was opened from the list:
/// the game is selected, its details are the ones on screen, and the keyboard is back on the
/// control that opened the list.
#[test]
fn leaving_all_games_after_a_page_brings_the_stage_game_back_with_its_details() {
    let far = "local:150";
    for way in ["escape", "backspace", "button"] {
        let mut rt = mount((1920, 1080));
        let stage = rt.state.selected_game_id.clone().expect("the Stage's game");
        // A game that is not installed has no place on the Stage's strip.
        rt.update(|s, _| {
            s.games[150].installed = false;
            s.bump_library_revision();
        });
        settle(&mut rt);
        assert!(
            !rt.state
                .library_snapshot()
                .landing_indices
                .iter()
                .any(|&i| rt.state.games[i].id == far),
            "the far game must not be on the Stage's strip"
        );
        let meta = |rt: &Runtime<AppState>| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("typecast-meta"))
                .and_then(|e| e.text)
                .unwrap_or_default()
        };
        rt.update(|s, _| {
            s.status = crate::state::HostStatus::Connected;
            for (id, studio) in [(stage.as_str(), "Stage Studio"), (far, "Far Studio")] {
                s.game_page.details_cache.insert(
                    id.to_string(),
                    exo_rpc::GameDetails {
                        ok: true,
                        id: id.to_string(),
                        developer: Some(studio.into()),
                        ..Default::default()
                    },
                );
            }
            s.load_game_page_data(&stage);
        });
        settle(&mut rt);
        assert_eq!(meta(&rt), "Stage Studio", "{way}");

        click(&mut rt, "home-all-games");
        rt.update(|s, tx| s.select_game_in_library(far, Some(tx)));
        settle(&mut rt);
        page(&rt, 1920);
        assert_eq!(
            rt.state.selected_game_details().map(|d| d.id.as_str()),
            Some(far),
            "{way}"
        );
        rt.key(Key::Escape.into());
        settle(&mut rt);
        assert!(
            rt.presented("gp2-page").is_none() && rt.state.library_all_games,
            "{way}: Back from the page returns to the list"
        );
        match way {
            "escape" => rt.key(Key::Escape.into()),
            "backspace" => rt.key(Key::Backspace.into()),
            _ => click(&mut rt, "all-games-close"),
        }
        settle(&mut rt);
        assert!(!rt.state.library_all_games, "{way}");
        assert_eq!(
            rt.state.selected_game_id.as_deref(),
            Some(stage.as_str()),
            "{way}: the Stage's game is the selection again"
        );
        assert_eq!(
            meta(&rt),
            "Stage Studio",
            "{way}: the line above the title is the Stage game's own"
        );
        assert_eq!(
            rt.presented_focus_key(),
            Some("home-all-games"),
            "{way}: the keyboard returns to the control that opened the list"
        );
    }
}
