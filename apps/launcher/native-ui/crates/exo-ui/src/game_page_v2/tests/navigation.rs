use super::*;

#[test]
fn options_dpad_and_arrows_move_between_columns_as_drawn() {
    use crate::gamepad::GamepadAction;
    for size in [(1920u32, 1080u32), (2560, 1440)] {
        for keyboard in [false, true] {
            let mut rt = store_options("steam", size);
            rt.frame(0.3);
            settle(&mut rt);
            assert_eq!(rt.presented_focus_key(), Some("props-launch-trigger"));
            let first = rect(&rt, "props-launch-trigger");
            let step = |rt: &mut Runtime<AppState>, action: GamepadAction| {
                if keyboard {
                    let key = match action {
                        GamepadAction::Right => Key::Right,
                        GamepadAction::Left => Key::Left,
                        GamepadAction::Down => Key::Down,
                        _ => Key::Up,
                    };
                    rt.key(KeyEvent {
                        key,
                        mods: Mods::default(),
                    });
                } else {
                    rt.update(|s, tx| s.apply_gamepad_action(action, tx));
                }
                settle(rt);
            };
            step(&mut rt, GamepadAction::Right);
            let right_key = rt
                .presented_focus_key()
                .expect("focus after Right")
                .to_string();
            let right = rect(&rt, &right_key);
            let col0 = rect(&rt, "gp2-options-column-0");
            assert!(
                right[0] >= col0[0] + col0[2] - 1.0,
                "{size:?} keyboard={keyboard}: Right landed on {right_key} {right:?} not in the next column"
            );
            assert!(right[0] > first[0], "{size:?}: {right_key}");
            step(&mut rt, GamepadAction::Left);
            let left_key = rt
                .presented_focus_key()
                .expect("focus after Left")
                .to_string();
            let left = rect(&rt, &left_key);
            assert!(
                left[0] < col0[0] + col0[2],
                "{size:?} keyboard={keyboard}: Left landed on {left_key} {left:?}, not back in General"
            );
            step(&mut rt, GamepadAction::Right);
            let down_from = rt.presented_focus_key().expect("focus").to_string();
            let cols: Vec<[f32; 4]> = (0..3)
                .filter_map(|i| {
                    rt.presented(&format!("gp2-options-column-{i}"))
                        .map(|p| p.0)
                })
                .collect();
            let column_of = |r: [f32; 4]| {
                let cx = r[0] + r[2] * 0.5;
                cols.iter()
                    .position(|c| cx >= c[0] - 1.0 && cx <= c[0] + c[2] + 1.0)
            };
            step(&mut rt, GamepadAction::Down);
            let down_key = rt
                .presented_focus_key()
                .expect("focus after Down")
                .to_string();
            let from = rect(&rt, &down_from);
            let down = rect(&rt, &down_key);
            assert!(
                down[1] > from[1] + 4.0
                    && column_of(from).is_some()
                    && column_of(from) == column_of(down),
                "{size:?} keyboard={keyboard}: Down must move down in the same column: {down_from} {from:?} -> {down_key} {down:?}"
            );
        }
    }
}

#[test]
fn options_focus_rings_fit_inside_each_column() {
    let outset = exo_kit::FOCUS_RING_OFFSET + exo_kit::FOCUS_RING_WIDTH;
    for size in [(1280u32, 720u32), (1920, 1080), (2560, 1440), (3440, 1440)] {
        let mut rt = store_options("steam", size);
        rt.update(|s, _| {
            s.game_page.beta_code.text = "BETA".into();
            s.game_page.beta_code.sync_invariants();
        });
        rt.frame(0.3);
        settle(&mut rt);
        let column_keys: Vec<String> = (0..3)
            .filter(|i| rt.presented(&format!("gp2-options-column-{i}")).is_some())
            .map(|i| format!("gp2-options-column-{i}"))
            .collect();
        for column_key in column_keys {
            let mut controls: Vec<(String, [f32; 4])> = rt
                .elements()
                .into_iter()
                .filter(|e| {
                    e.focusable
                        && !e.disabled
                        && !e.exiting
                        && e.path.split('/').any(|part| part == column_key)
                })
                .filter_map(|e| e.key.map(|key| (key, e.rect)))
                .collect();
            controls.sort_by(|a, b| {
                a.1[1]
                    .total_cmp(&b.1[1])
                    .then_with(|| a.1[0].total_cmp(&b.1[0]))
            });
            let mut seen = Vec::new();
            controls.retain(|(key, _)| {
                if seen.contains(key) {
                    false
                } else {
                    seen.push(key.clone());
                    true
                }
            });
            assert!(!controls.is_empty(), "{size:?}: {column_key} has controls");
            let picks = [
                controls.first().unwrap().0.clone(),
                controls.last().unwrap().0.clone(),
            ];
            for key in picks {
                rt.update(|_, tx| {
                    tx.scroll_into_view(key.clone());
                    tx.focus(key.clone(), true);
                });
                settle(&mut rt);
                rt.frame(0.1);
                settle(&mut rt);
                assert_eq!(
                    rt.presented_focus_key(),
                    Some(key.as_str()),
                    "{size:?}: {column_key} {key}"
                );
                let ring = rect(&rt, &key);
                let clip = rect(&rt, "gp2-scroll");
                assert!(
                    ring[0] - outset >= clip[0] - 0.5
                        && ring[0] + ring[2] + outset <= clip[0] + clip[2] + 0.5,
                    "{size:?}: {column_key} {key} focus ring {ring:?} outset {outset} clipped horizontally by {clip:?}"
                );
                assert!(
                    ring[1] - outset >= exo_kit::TOP_BAR_ROOM_INSET - 0.5
                        && ring[1] + ring[3] + outset <= clip[1] + clip[3] + 0.5,
                    "{size:?}: {column_key} {key} focus ring {ring:?} outset {outset} hidden by the bar or the window edge {clip:?}"
                );
            }
        }
    }
}

#[test]
fn achievement_sheet_scrolls_with_wheel_keys_and_controller() {
    use crate::gamepad::GamepadAction;
    let mut rt = runtime(Case::Everything, (1600., 900.), 1.);
    rt.on_key = Some(crate::on_key);
    rt.update(|s, _| s.game_extras = Some(serde_json::from_value(achievement_rows()).unwrap()));
    let mut at = 1.;
    crate::settings_host_tests::press(&mut rt, "gp2-see-all", &mut at);
    let first_y = |rt: &Runtime<AppState>| rect(rt, "gp2-award-0")[1];
    let top = first_y(&rt);
    let (x, y) = rt.find("gp2-achievements-sheet-scroll").unwrap();
    rt.wheel(x, y, -250.);
    settle(&mut rt);
    let wheel = first_y(&rt);
    assert!(wheel < top, "wheel: {wheel} vs {top}");
    rt.key(KeyEvent {
        key: Key::PageDown,
        mods: Mods::default(),
    });
    settle(&mut rt);
    let page = first_y(&rt);
    assert!(page < wheel, "keyboard: {page} vs {wheel}");
    gamepad(&mut rt, GamepadAction::Down, 2.);
    settle(&mut rt);
    assert!(first_y(&rt) < page, "controller");
    rt.key(KeyEvent {
        key: Key::End,
        mods: Mods::default(),
    });
    settle(&mut rt);
    let view = rect(&rt, "gp2-achievements-sheet-scroll");
    let last = rect(&rt, "gp2-award-35");
    assert!(last[1] >= view[1] && last[1] + last[3] <= view[1] + view[3] + 1.);
    gamepad(&mut rt, GamepadAction::Up, 3.);
    settle(&mut rt);
    assert!(rect(&rt, "gp2-award-35")[1] > last[1]);
    rt.key(KeyEvent {
        key: Key::Home,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!((first_y(&rt) - top).abs() < 1.);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("steam:730"));
}

#[test]
fn arrows_and_the_dpad_walk_the_page_in_reading_order() {
    use crate::gamepad::GamepadAction;
    for (dims, scale) in [
        ((1280.0, 720.0), 1.0),
        ((1920.0, 1080.0), 1.0),
        ((2560.0, 1440.0), 1.25),
    ] {
        for pad in [false, true] {
            let mut rt = runtime(Case::Everything, dims, scale);
            rt.on_key = Some(crate::on_key);
            rt.update(|_, tx| tx.focus("gp2-back", true));
            settle(&mut rt);
            let step = |rt: &mut Runtime<AppState>, down: bool| {
                if pad {
                    let action = if down {
                        GamepadAction::Down
                    } else {
                        GamepadAction::Up
                    };
                    rt.update(move |s, tx| s.apply_gamepad_action(action, tx));
                } else {
                    rt.key(KeyEvent {
                        key: if down { Key::Down } else { Key::Up },
                        mods: Mods::default(),
                    });
                }
                settle(rt);
                rt.frame(0.4);
                settle(rt);
                let key = rt.presented_focus_key().expect("focus").to_owned();
                let r = rect(rt, &key);
                assert!(
                    r[1] >= 0.0 && r[1] + r[3] <= dims.1 / scale + 0.5,
                    "{dims:?} pad={pad}: {key} is focused out of view at {r:?}"
                );
                key
            };
            let context = format!("{dims:?} pad={pad}");
            for expected in [
                "gp2-hero-title",
                "gp-play",
                "gp2-about-more",
                "props-launch-trigger",
            ] {
                assert_eq!(step(&mut rt, true), expected, "{context}");
            }
            if pad {
                let mut seen = vec!["props-launch-trigger".to_owned()];
                loop {
                    let key = step(&mut rt, true);
                    assert!(
                        rt.state.open_dropdown.is_none(),
                        "{context}: the d-pad walks past {key}, it does not open it"
                    );
                    if seen.last() == Some(&key) {
                        break;
                    }
                    assert!(!seen.contains(&key), "{context}: {key} twice in {seen:?}");
                    seen.push(key);
                }
                assert!(seen.len() >= 5, "{context}: {seen:?}");
                let bottom = rect(&rt, "gp2-options");
                let last = rect(&rt, seen.last().unwrap());
                assert!(
                    last[1] + last[3] > bottom[1] + bottom[3] - 200.0,
                    "{context}: Down reaches the end of the settings: {seen:?}"
                );
                for _ in 0..seen.len() + 4 {
                    step(&mut rt, false);
                }
            } else {
                for expected in ["gp2-about-more", "gp-play", "gp2-hero-title", "gp2-back"] {
                    assert_eq!(step(&mut rt, false), expected, "{context}");
                }
            }
            assert_eq!(rt.presented_focus_key(), Some("gp2-back"), "{context}");
            assert_eq!(rt.state.selected_game_id.as_deref(), Some("steam:730"));
        }
    }
}

#[test]
fn page_up_and_page_down_scroll_the_page_from_any_focus() {
    for focus in [None, Some("gp2-back"), Some("gp-play")] {
        let mut rt = runtime(Case::Everything, (1280.0, 720.0), 1.0);
        rt.on_key = Some(crate::on_key);
        if let Some(key) = focus {
            rt.update(move |_, tx| tx.focus(key, true));
            settle(&mut rt);
        }
        let rest = rect(&rt, "gp2-hero-title");
        rt.key(KeyEvent {
            key: Key::PageDown,
            mods: Mods::default(),
        });
        settle(&mut rt);
        rt.frame(0.6);
        settle(&mut rt);
        let down = rect(&rt, "gp2-hero-title");
        assert!(
            down[1] < rest[1] - 300.0 && down[1] > rest[1] - 720.0,
            "{focus:?}: Page Down moves the page one screenful: {rest:?} -> {down:?}"
        );
        assert!(rt.presented("gp2-page").is_some(), "{focus:?}");
        rt.key(KeyEvent {
            key: Key::PageUp,
            mods: Mods::default(),
        });
        settle(&mut rt);
        rt.frame(0.6);
        settle(&mut rt);
        let up = rect(&rt, "gp2-hero-title");
        assert!(
            (up[1] - rest[1]).abs() < 1.0,
            "{focus:?}: Page Up brings it back: {up:?}"
        );
    }
}

#[test]
fn another_game_opened_from_a_scrolled_page_starts_at_its_top() {
    let mut rt = runtime(Case::Everything, (1280.0, 720.0), 1.0);
    let rest = rect(&rt, "gp2-hero");
    let pinned = rect(&rt, "gp2-back");
    open_settings(&mut rt);
    rt.frame(0.3);
    assert_eq!(
        rect(&rt, "gp2-back"),
        pinned,
        "Back stays where it is while the page scrolls under it"
    );
    assert!(
        rect(&rt, "gp2-hero")[1] < rest[1] - 200.0,
        "the fixture's page must scroll for this check to mean anything"
    );
    let other = rt.state.games[1].id.clone();
    rt.update(move |s, tx| s.select_game_in_library(&other, Some(tx)));
    settle(&mut rt);
    rt.frame(0.5);
    settle(&mut rt);
    let back = rect(&rt, "gp2-hero");
    let end = rect(&rt, "gp2-options");
    assert!(
        end[1] + end[3] > 720.0,
        "the next page must be able to scroll too: {end:?}"
    );
    assert!(
        (back[1] - rest[1]).abs() < 0.5,
        "the next game's page starts at its top, not where the last one was left: {back:?}"
    );
}

#[test]
fn real_page_sheets_and_viewer_leave_with_their_room() {
    use crate::state::Room;

    // A click on the live Discord tab over an open About sheet takes the
    // room, the sheet and the scrim with it, and Discord's '?' still works.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    click_key(&mut rt, "gp2-about-more");
    rt.frame(0.2);
    assert!(rt.state.game_page.description_open);
    assert!(shell::modal_scrim_active(&rt.state));
    click_key(&mut rt, "nav-discord");
    rt.frame(0.3);
    assert_eq!(rt.state.room, Room::Discord);
    assert!(
        !rt.state.game_page.description_open,
        "leaving the game page must close its About sheet"
    );
    assert!(
        rt.presented("gp2-description-sheet").is_none(),
        "the About sheet must not hang over Discord"
    );
    assert!(
        !shell::modal_scrim_active(&rt.state),
        "a sheet left open behind the room switch must not keep the scrim"
    );
    shortcuts_open_in_discord(&mut rt, 0.4);

    // The same sheet with a room switch that never touches the scrim
    // (palette, gamepad, history): the page still owns its layers.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    click_key(&mut rt, "gp2-about-more");
    rt.frame(0.2);
    assert!(rt.state.game_page.description_open);
    rt.update(|s, _| {
        s.switch_room(Room::Discord);
    });
    rt.frame(0.3);
    assert_eq!(rt.state.room, Room::Discord);
    assert!(
        !rt.state.game_page.description_open,
        "a non-click room switch must close the About sheet too"
    );
    assert!(rt.presented("gp2-description-sheet").is_none());
    assert!(
        !shell::modal_scrim_active(&rt.state),
        "the closed About sheet must not keep the scrim in Discord"
    );
    shortcuts_open_in_discord(&mut rt, 0.4);

    // A half-edited setting: same trip, same rules, and Discord's '?' still
    // works through the live handler.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    open_settings(&mut rt);
    click_key(&mut rt, "props-launch-trigger");
    rt.frame(0.2);
    assert!(rt.state.game_page.launch_opts_editing);
    assert!(!shell::modal_scrim_active(&rt.state));
    rt.update(|s, _| {
        s.switch_room(Room::Discord);
    });
    rt.frame(0.3);
    assert_eq!(rt.state.room, Room::Discord);
    assert!(
        !rt.state.game_page.launch_opts_editing,
        "leaving the game page must drop its half-edited setting"
    );
    assert!(rt.presented("gp2-options").is_none());
    assert!(!shell::modal_scrim_active(&rt.state));
    shortcuts_open_in_discord(&mut rt, 0.4);

    // Settings paints above the page: Escape closes Settings, not a sheet.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    open_settings(&mut rt);
    click_key(&mut rt, "props-launch-trigger");
    rt.frame(0.2);
    assert!(rt.state.game_page.launch_opts_editing);
    rt.key(KeyEvent {
        key: Key::Command(','),
        mods: Mods {
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.settle_all();
    rt.frame(0.3);
    assert!(rt.state.settings_open);
    assert!(
        !rt.state.game_page.launch_opts_editing,
        "Settings must take the page's half-edited setting down with it"
    );
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.4);
    assert!(
        !rt.state.settings_open,
        "Escape must close the Settings sheet on top first"
    );
    assert!(rt.presented("gp2-page").is_some());
}

#[test]
fn page_overlays_own_up_down_page_and_ctrl_a() {
    let press = |rt: &mut Runtime<AppState>, key: Key, mods: Mods, t: f64| {
        rt.key(KeyEvent { key, mods });
        rt.settle_all();
        rt.frame(t);
    };
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    for overlay in ["gp2-about-more"] {
        let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
        rt.on_key = Some(crate::on_key);
        let before = rt.state.selected_game_id.clone();
        click_key(&mut rt, overlay);
        rt.frame(0.2);
        assert!(
            rt.state.game_page_sheet_open(),
            "{overlay}: the overlay must be open for this proof"
        );
        for (key, mods, t) in [
            (Key::Down, Mods::default(), 0.3),
            (Key::PageDown, Mods::default(), 0.4),
            (Key::Command('a'), ctrl, 0.5),
        ] {
            press(&mut rt, key.clone(), mods, t);
            assert_eq!(
                rt.state.selected_game_id, before,
                "{overlay}: {key:?} must not move the sidebar selection behind it"
            );
            assert!(
                !rt.state.library_all_games,
                "{overlay}: Ctrl+A must not open All games behind it"
            );
        }
    }

    // A control on the page itself holds the keyboard: Up/Down scroll or do
    // nothing there, they never walk the grouped list under the user.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    let before = rt.state.selected_game_id.clone();
    rt.update(|_, tx| tx.focus("gp2-pin-button", false));
    rt.frame(0.2);
    press(&mut rt, Key::Down, Mods::default(), 0.3);
    press(&mut rt, Key::PageDown, Mods::default(), 0.4);
    assert_eq!(
        rt.state.selected_game_id, before,
        "focus on the game page must keep Up/Down out of the sidebar"
    );
}

#[test]
fn hidden_page_sheet_does_not_hold_the_scrim_or_eat_escape() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    click_key(&mut rt, "gp2-about-more");
    rt.frame(0.2);
    assert!(rt.state.game_page.description_open);

    // Captures (the palette's and the capture menu's own command) opens over
    // the page: the sheet is off screen, so it must stop holding the shell
    // and Escape must close Captures, not the hidden sheet.
    rt.update(|s, _| s.open_captures());
    rt.frame(0.3);
    assert!(rt.state.media.captures_ui.open);
    assert!(rt.presented("gp2-description-sheet").is_none());
    assert!(
        !shell::modal_scrim_active(&rt.state),
        "a sheet the Captures room hides must not keep the modal scrim"
    );
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.4);
    assert!(
        !rt.state.media.captures_ui.open,
        "Escape must close the Captures room it can see"
    );
    assert!(
        rt.state.game_page.description_open,
        "the About sheet belongs to the page it comes back with"
    );
    assert!(shell::modal_scrim_active(&rt.state));

    // The gamepad's tab toggle replaces the page with All games the same way.
    rt.update(|s, tx| {
        let _ = s.apply_gamepad_action_if(crate::gamepad::GamepadAction::NextTab, tx);
    });
    rt.frame(0.5);
    assert!(
        rt.state.library_all_games,
        "the gamepad tab toggle opens All games"
    );
    assert!(
        !rt.state.game_page.description_open,
        "All games must take the page's sheet down with the page"
    );
    assert!(
        !shell::modal_scrim_active(&rt.state),
        "All games must not inherit the page's scrim"
    );
}

/// A merged two-store card pinned through its alternate copy. Pin belongs
/// to the library card, so the single rail card moves into Pinned and reads
/// as pinned from either copy.
#[test]
fn pinning_an_alternate_store_copy_pins_its_library_card() {
    const BASE: &str = "steam:730";
    const OTHER: &str = "epic:expedition";
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.games[0].variants = vec![
        exo_rpc::GameVariant {
            id: BASE.into(),
            store: "steam".into(),
            installed: true,
            owned: true,
            ..Default::default()
        },
        exo_rpc::GameVariant {
            id: OTHER.into(),
            store: "epic".into(),
            installed: true,
            owned: true,
            ..Default::default()
        },
    ];
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);
    assert!(
        rt.presented("list-head-pinned").is_none(),
        "nothing is pinned yet"
    );

    let pin_pressed = |rt: &Runtime<AppState>| -> Option<bool> {
        let a11y = rt.a11y_json();
        a11y.split("},{")
            .find(|item| item.contains("gp2-pin-button"))
            .and_then(|item| item.split("\"pr\":\"").nth(1))
            .map(|rest| rest.starts_with("true"))
    };

    // Choose the non-base copy in the page's settings.
    open_settings(&mut rt);
    rt.frame(0.2);
    click_key(&mut rt, &format!("gp-sources-{OTHER}"));
    rt.frame(0.3);
    assert_eq!(
        rt.state.game_page.selected_variant_id.as_deref(),
        Some(OTHER),
        "the alternate copy is the one Play would start"
    );

    // Pin saves the card, not the copy.
    click_key(&mut rt, "gp2-pin-button");
    rt.frame(0.5);
    assert_eq!(
        rt.state.pinned_games(),
        vec![BASE.to_string()],
        "Pin must save the base library card's id"
    );
    assert_eq!(
        pin_pressed(&rt),
        Some(true),
        "the button reads as pinned while the alternate copy is shown"
    );
    show_groups(&mut rt, true);
    let head = rect(&rt, "list-head-pinned");
    let tile = rect(&rt, &format!("tile-{BASE}"));
    assert!(
        tile[1] >= head[1] + head[3] - 0.5 && tile[1] <= head[1] + head[3] + 8.0,
        "the single card moves into the Pinned section: {tile:?} under {head:?}"
    );
    assert_eq!(
        count_key(&rt, &format!("tile-{BASE}")),
        1,
        "the game appears once in the rail, not twice"
    );

    show_groups(&mut rt, false);
    // Back on the base copy it still reads as pinned, and unpinning there
    // takes the card out of Pinned.
    open_settings(&mut rt);
    rt.frame(0.6);
    click_key(&mut rt, &format!("gp-sources-{BASE}"));
    rt.frame(0.7);
    assert_eq!(
        rt.state.game_page.selected_variant_id.as_deref(),
        Some(BASE),
        "the base copy is the one selected again"
    );
    assert_eq!(
        pin_pressed(&rt),
        Some(true),
        "the base copy reads the card's pinned state"
    );
    click_key(&mut rt, "gp2-pin-button");
    rt.frame(0.9);
    assert!(rt.state.pinned_games().is_empty(), "unpin removes the card");
    show_groups(&mut rt, true);
    assert!(
        rt.presented("list-head-pinned").is_none(),
        "the Pinned section goes away with its last card"
    );
    show_groups(&mut rt, false);
    assert_eq!(pin_pressed(&rt), Some(false), "the button reads unpinned");
}

#[test]
fn captures_from_the_palette_takes_the_page_layers_and_unlocks_room_keys() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    // Two games in history so Alt+Left has somewhere to go.
    rt.update(|s, _| s.select_game_in_library("demo:cs2", None));
    rt.frame(0.1);
    rt.update(|s, _| s.select_game_in_library("steam:730", None));
    rt.frame(0.1);
    click_key(&mut rt, "gp2-about-more");
    rt.frame(0.2);
    assert!(
        rt.state.game_page.description_open,
        "the About sheet must be open"
    );

    ctrl_key(&mut rt, 'k');
    rt.frame(0.1);
    assert!(
        rt.state.palette_open,
        "Ctrl+K must open the palette over the sheet"
    );
    rt.update(|s, _| {
        s.palette_query.text = "captures".into();
        s.palette_index = 0;
    });
    rt.frame(0.05);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.3);
    assert!(
        rt.state.media.captures_ui.open,
        "the palette's Captures must open"
    );
    assert!(
        !rt.state.game_page_sheet_open(),
        "a sheet left on the page behind Captures must not count as open"
    );
    assert!(
        rt.presented("captures-view").is_some(),
        "the hidden About sheet must not replace the Captures page"
    );

    let before = rt.state.selected_game_id.clone();
    rt.key(KeyEvent {
        key: Key::Left,
        mods: Mods {
            alt: true,
            ..Mods::default()
        },
    });
    rt.frame(0.2);
    assert_ne!(
        rt.state.selected_game_id, before,
        "Alt+Left must still walk the game history while Captures is open"
    );
    ctrl_key(&mut rt, '2');
    rt.frame(0.2);
    assert_eq!(
        rt.state.room,
        crate::state::Room::Discord,
        "Ctrl+2 must switch rooms while Captures is open"
    );

    // The room shortcut with Captures still open. The block above reached
    // it only after Alt+Left had already closed Captures and cleared the
    // page sheet, so prove the open Captures case on its own.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    rt.update(|s, _| s.open_captures());
    rt.frame(0.2);
    assert!(
        rt.state.media.captures_ui.open,
        "Captures must be open for the shortcut test"
    );
    assert!(
        rt.presented("captures-view").is_some(),
        "the Captures room must be the page"
    );
    ctrl_key(&mut rt, '2');
    rt.frame(0.2);
    assert_eq!(
        rt.state.room,
        crate::state::Room::Discord,
        "Ctrl+2 must switch rooms while Captures is still open"
    );
}

#[test]
fn every_page_exit_action_drops_the_page_sheets_and_viewer() {
    // Room switches and Settings are the visible exits; these are the ones
    // that never touch the scrim (All games, another game, select mode) and
    // so used to carry the About sheet and the shared viewer along.
    for action in ["all games", "select mode", "another game"] {
        let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
        click_key(&mut rt, "gp2-about-more");
        rt.frame(0.2);
        assert!(
            rt.state.game_page.description_open,
            "{action}: the About sheet must open first"
        );
        exit_page(&mut rt, action);
        assert!(
            !rt.state.game_page.description_open,
            "{action}: the About sheet must not outlive the page"
        );
        assert!(
            rt.presented("gp2-description-sheet").is_none(),
            "{action}: the About sheet must not be painted anywhere else"
        );
        assert!(
            !shell::modal_scrim_active(&rt.state),
            "{action}: the closed About sheet must not keep the scrim"
        );
    }
}

/// A tear property over the page's stateful flows: settings shown, edited,
/// confirmed and backed out of; the About sheet and the screenshot viewer
/// opened over room moves; and the controller walking the page. tear draws
/// the action order, shrinks a failure to the shortest
/// tape that shows it, and prints a replay token.
///
/// Whatever order the actions arrive in: a page that left the screen never
/// leaves its Start options editor live or a pending choice armed, a live
/// sheet is always painted, and the viewer and the room agree.
#[tear_pbt::test]
fn settings_sheets_and_controller_flows_never_strand_the_page() {
    use crate::gamepad::GamepadAction;
    use crate::state::Room;
    use tear_pbt::prelude::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Op {
        ShowSettings,
        EditStartOptions,
        TypeDraft,
        ArmPropertyChoice,
        BackButton,
        Escape,
        OpenAbout,
        OpenViewer,
        Confirm,
        Down,
        Back,
        RoomShortcut,
    }

    let op = r#gen::constant_from([
        Op::ShowSettings,
        Op::EditStartOptions,
        Op::TypeDraft,
        Op::ArmPropertyChoice,
        Op::BackButton,
        Op::Escape,
        Op::OpenAbout,
        Op::OpenViewer,
        Op::Confirm,
        Op::Down,
        Op::Back,
        Op::RoomShortcut,
    ]);
    // A random tail alone almost never spells out the three-step flows that
    // matter, so every case also starts from one of them and then lets the
    // tape wander.
    let script = r#gen::constant_from([
        vec![
            Op::ShowSettings,
            Op::EditStartOptions,
            Op::TypeDraft,
            Op::BackButton,
        ],
        vec![
            Op::ShowSettings,
            Op::EditStartOptions,
            Op::TypeDraft,
            Op::Escape,
        ],
        vec![
            Op::ShowSettings,
            Op::ArmPropertyChoice,
            Op::BackButton,
            Op::BackButton,
        ],
        vec![Op::OpenAbout, Op::Down, Op::Confirm, Op::Back],
        vec![Op::OpenViewer, Op::Confirm, Op::Down, Op::Back],
        vec![Op::Confirm, Op::Down, Op::Back],
        Vec::new(),
    ]);
    let tail = r#gen::vec(op, 0..=8);

    property((script, tail), |_cx, (script, tail)| {
            let ops: Vec<Op> = script.into_iter().chain(tail).collect();
            let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
            rt.on_key = Some(crate::on_key);
            for (step, op) in ops.iter().enumerate() {
                let t = 0.2 + step as f64 * 0.1;
                match op {
                    Op::ShowSettings => {
                        if rt.state.game_overview_visible() {
                            open_settings(&mut rt);
                        }
                    }
                    Op::EditStartOptions => {
                        if rt.presented("props-launch-trigger").is_some() {
                            click_key(&mut rt, "props-launch-trigger");
                        }
                    }
                    Op::TypeDraft => {
                        if rt.state.game_page.launch_opts_editing {
                            rt.key(KeyEvent {
                                key: Key::Text(" --windowed".into()),
                                mods: Mods::default(),
                            });
                            rt.settle_all();
                        }
                    }
                    Op::ArmPropertyChoice => {
                        if rt.presented("gp-dlc-2138330").is_some() {
                            click_key(&mut rt, "gp-dlc-2138330");
                        }
                    }
                    Op::BackButton => {
                        if rt.state.game_overview_visible() && rt.presented("gp2-back").is_some() {
                            click_key(&mut rt, "gp2-back");
                        }
                    }
                    Op::Escape => {
                        rt.key(KeyEvent {
                            key: Key::Escape,
                            mods: Mods::default(),
                        });
                        rt.settle_all();
                    }
                    Op::OpenAbout => {
                        if rt.presented("gp2-about-more").is_some() {
                            click_key(&mut rt, "gp2-about-more");
                        }
                    }
                    Op::OpenViewer => {
                        if rt.presented("gp2-shot-0").is_some() {
                            click_key(&mut rt, "gp2-shot-0");
                        }
                    }
                    Op::Confirm => gamepad(&mut rt, GamepadAction::Confirm, t),
                    Op::Down => gamepad(&mut rt, GamepadAction::Down, t),
                    Op::Back => gamepad(&mut rt, GamepadAction::Back, t),
                    Op::RoomShortcut => {
                        let to_library = rt.state.room != Room::Library;
                        if to_library {
                            ctrl_key(&mut rt, '1');
                        } else {
                            ctrl_key(&mut rt, '2');
                        }
                        rt.settle_all();
                    }
                }
                rt.frame(t);

                let page = &rt.state.game_page;
                let settings_shown = rt.presented("gp2-options").is_some();
                assert!(
                    settings_shown || !page.launch_opts_editing,
                    "{ops:?} at step {step}: a page that left the screen kept its Start options \
                     editor live, which blocks the room's keys with nothing on screen"
                );
                assert!(
                    settings_shown || page.pending_choice.is_none(),
                    "{ops:?} at step {step}: a page that left the screen kept a pending choice armed"
                );
                assert!(
                    !page.manage_open && !rt.state.props_open,
                    "{ops:?} at step {step}: a request to show settings outlived the frame that drew them"
                );
                let page_layers_live = rt.state.room == Room::Library
                    && !rt.state.library_all_games
                    && !rt.state.media.captures_ui.open;
                if page_layers_live {
                    assert_eq!(
                        page.description_open,
                        rt.presented("gp2-description-sheet").is_some(),
                        "{ops:?} at step {step}: About's flag and its painted sheet disagree"
                    );
                }
                assert!(
                    rt.state.room == Room::Library || !rt.state.game_page_sheet_open(),
                    "{ops:?} at step {step}: a page sheet stayed open over another room"
                );
            }
        })
        // A pinned seed keeps the gate deterministic; PBT_SEED=... or a failing
        // run's replay token explores other tapes.
        .seed(0x5eed_9a1e)
        .runs(24)
        .id("manage-controller-flows")
        .check();
}

#[test]
fn controller_back_dismisses_the_open_page_layer_before_pane_focus() {
    use crate::gamepad::GamepadAction;

    // A confirmation armed by pointer while the controller owns the pane:
    // Back must drop it on the first press, not drop pane focus and leave
    // it armed on the page.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    click_key(&mut rt, "gp-dlc-2138330");
    rt.frame(0.2);
    assert!(
        rt.state.game_page.pending_choice.is_some(),
        "the DLC switch must arm a pending confirmation first"
    );
    gamepad(&mut rt, GamepadAction::Back, 0.3);
    assert!(
        rt.state.game_page.pending_choice.is_none(),
        "the first Back must drop the confirmation, not just pane focus"
    );
    assert!(
        rt.presented("gp2-page").is_some(),
        "that Back stays on the page"
    );

    // The About sheet with pane focus false: Down and Confirm must stay on
    // the page layer instead of walking the sidebar or launching behind it.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    click_key(&mut rt, "gp2-about-more");
    rt.frame(0.2);
    assert!(rt.state.game_page.description_open);
    let before = rt.state.selected_game_id.clone();
    gamepad(&mut rt, GamepadAction::Down, 0.3);
    gamepad(&mut rt, GamepadAction::Confirm, 0.4);
    assert_eq!(
        rt.state.selected_game_id, before,
        "controller input under the About sheet must not select another game"
    );
    assert!(
        rt.state.feedback.invoked.is_none(),
        "a modal must not invoke an underlying game action"
    );
}

#[test]
fn page_modals_own_controller_navigation_and_confirm() {
    use crate::gamepad::GamepadAction;

    // A focused setting keeps the controller on the page: Down must not walk
    // the sidebar and Confirm must not launch the game.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    open_settings(&mut rt);
    rt.frame(0.2);
    assert!(rt.presented("gp2-options").is_some());
    let before = rt.state.selected_game_id.clone();
    gamepad(&mut rt, GamepadAction::Down, 0.3);
    assert!(
        rt.presented("gp2-options").is_some(),
        "Down from a setting must stay on the page"
    );
    assert_eq!(
        rt.state.selected_game_id, before,
        "Down from a setting must not select another game"
    );
    gamepad(&mut rt, GamepadAction::Confirm, 0.4);
    assert_eq!(
        rt.state.selected_game_id, before,
        "Confirm on a setting must not change the page"
    );
    assert!(
        rt.state.feedback.invoked.is_none(),
        "a modal must not invoke an underlying game action"
    );

    // The new page controls are pane focus for the controller path, so
    // Confirm activates the page instead of the sidebar tile.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.update(|_, tx| tx.focus("gp2-pin-button", false));
    rt.frame(0.2);
    let before = rt.state.selected_game_id.clone();
    gamepad(&mut rt, GamepadAction::Confirm, 0.3);
    assert_eq!(
        rt.state.pinned_games(),
        vec!["steam:730".to_string()],
        "Confirm on the focused Pin button must pin this game"
    );
    assert_eq!(
        rt.state.selected_game_id, before,
        "Confirm on a page control must not launch the sidebar's game"
    );
}
