use super::*;

#[test]
fn rebuilding_shaders_keeps_its_row_and_answer_at_zero() {
    let mut rt = store_options("steam", (1920, 1080));
    rt.frame(0.3);
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("gp-rebuild-shaders"));
    settle(&mut rt);
    click_key(&mut rt, "gp-rebuild-shaders");
    rt.frame(0.2);
    assert!(
        rt.state.is_confirm_armed("gp-rebuild-shaders"),
        "first press arms the rebuild"
    );
    click_key(&mut rt, "gp-rebuild-shaders");
    rt.frame(0.3);
    assert_eq!(
        rt.state.game_props.as_ref().unwrap().shader_cache_bytes,
        Some(0),
        "confirming clears the shader cache"
    );
    assert!(rt.presented("gp-row-shaders").is_some(), "row stays");
    let rebuild = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("gp-rebuild-shaders"))
        .expect("rebuild control stays presented");
    assert!(
        rebuild.disabled,
        "rebuild is disabled while builds at next start"
    );
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        texts.iter().any(|t| t == "Builds at next start"),
        "state row remains visible: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == "Saved."),
        "in-place answer remains visible: {texts:?}"
    );
}

#[test]
fn global_shortcuts_stay_blocked_inside_options_text_fields() {
    for kind in ["launch-options", "beta-code"] {
        let mut rt = store_options("steam", (1920, 1080));
        rt.frame(0.3);
        settle(&mut rt);
        let field = match kind {
            "launch-options" => {
                click_key(&mut rt, "props-launch-trigger");
                settle(&mut rt);
                assert!(rt.state.game_page.launch_opts_editing);
                "props-launch-input"
            }
            _ => {
                rt.update(|_, tx| tx.scroll_into_view("gp-beta-code-input"));
                settle(&mut rt);
                click_key(&mut rt, "gp-beta-code-input");
                settle(&mut rt);
                "gp-beta-code-input"
            }
        };
        rt.frame(0.2);
        settle(&mut rt);
        let before = rt.presented_focus_key().map(str::to_string);
        assert_eq!(before.as_deref(), Some(field), "{kind}");
        for command in ['f', '1'] {
            rt.key(KeyEvent {
                key: Key::Command(command),
                mods: Mods {
                    ctrl: true,
                    ..Default::default()
                },
            });
            settle(&mut rt);
            rt.frame(0.2);
            assert!(
                rt.presented("gp2-options").is_some(),
                "{kind}: Ctrl+{command} must not leave Options"
            );
            assert!(
                !rt.state.library_search_open,
                "{kind}: Ctrl+{command} must not open library search"
            );
            assert_eq!(rt.state.room, crate::state::Room::Library, "{kind}");
            assert_eq!(
                rt.presented_focus_key(),
                before.as_deref(),
                "{kind}: Ctrl+{command} must not move focus"
            );
        }
    }
    let mut rt = store_options("riot", (1920, 1080));
    rt.frame(0.3);
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("gp-starting-hours-input"));
    settle(&mut rt);
    click_key(&mut rt, "gp-starting-hours-input");
    settle(&mut rt);
    let before = rt.presented_focus_key().map(str::to_string);
    for command in ['f', '1'] {
        rt.key(KeyEvent {
            key: Key::Command(command),
            mods: Mods {
                ctrl: true,
                ..Default::default()
            },
        });
        settle(&mut rt);
        rt.frame(0.2);
        assert!(rt.presented("gp2-options").is_some());
        assert!(!rt.state.library_search_open);
        assert_eq!(rt.state.room, crate::state::Room::Library);
        assert_eq!(rt.presented_focus_key(), before.as_deref());
    }
}

#[test]
fn options_beta_code_field_is_two_hundred_points_with_a_full_placeholder() {
    let mut proof = Proof::new();
    for size in [(1280u32, 720u32), (1920, 1080), (2560, 1440), (3440, 1440)] {
        let mut rt = store_options("steam", size);
        rt.frame(0.3);
        settle(&mut rt);
        let field = rect(&rt, "gp-beta-code-input");
        assert!(
            (field[2] - 200.0).abs() <= 1.0,
            "{size:?}: access code field must be 200 pt wide: {field:?}"
        );
        let pixels = proof.render(&mut rt, size);
        let dev = exo_kit::proof::to_device(&rt, field);
        let x0 = (dev[0].ceil() as u32).min(size.0 - 1);
        let y0 = (dev[1].ceil() as u32).min(size.1 - 1);
        let x1 = ((dev[0] + dev[2]).floor() as u32 + 1).min(size.0);
        let y1 = ((dev[1] + dev[3]).floor() as u32 + 1).min(size.1);
        let mut ink = 0u32;
        let mut min_x = u32::MAX;
        let mut max_x = 0u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * size.0 + x) * 4) as usize;
                let brightest = pixels[i].max(pixels[i + 1]).max(pixels[i + 2]);
                if brightest > 25 {
                    ink += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        assert!(
            ink >= 80,
            "{size:?}: placeholder \"Enter code\" has no ink in {field:?}: {ink} px"
        );
        assert!(
            max_x.saturating_sub(min_x) as f32 >= dev[2] * 0.25,
            "{size:?}: placeholder \"Enter code\" is truncated ({min_x}..{max_x} of {dev:?})"
        );
        let check_disabled = |rt: &Runtime<AppState>| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("gp-beta-code-check"))
                .map(|e| e.disabled)
        };
        assert_eq!(check_disabled(&rt), Some(true), "{size:?}");
        rt.update(|_, tx| tx.scroll_into_view("gp-beta-code-input"));
        settle(&mut rt);
        rt.try_click("gp-beta-code-input").unwrap();
        settle(&mut rt);
        rt.key(KeyEvent {
            key: Key::Text("BETA".into()),
            mods: Mods::default(),
        });
        settle(&mut rt);
        assert_eq!(check_disabled(&rt), Some(false), "{size:?}");
    }
}

/// The access code is a secret once someone starts on it, and costs nothing before that: a
/// masked field is shaped afresh on every build of the page it is on.
#[test]
fn the_access_code_field_is_masked_from_the_first_touch_and_free_until_then() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    assert!(rt.presented("gp-beta-code-input").is_some());
    for _ in 0..3 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.stats.shaped, 0,
            "an untouched page shapes no text when it is built again"
        );
    }
    rt.update(|_, tx| tx.scroll_into_view("gp-beta-code-input"));
    settle(&mut rt);
    rt.try_click("gp-beta-code-input").unwrap();
    settle(&mut rt);
    rt.key(KeyEvent {
        key: Key::Text("BETA".into()),
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.state.game_page.beta_code.text, "BETA");
    assert!(
        rt.state.game_page.beta_code.is_masked(),
        "what was typed is drawn as bullets"
    );
    assert!(
        !rt.a11y_json().contains("BETA"),
        "the code is not readable from the accessibility tree"
    );
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains("BETA"))),
        "the code is not in any element's text"
    );
}

/// The box drawn around the access code is the field: a press on its padding puts the caret in
/// it, and it stays where it is when the first character makes Check available.
#[test]
fn the_whole_access_code_box_takes_the_press_and_stays_put_when_a_code_is_typed() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("gp-beta-code-input"));
    settle(&mut rt);
    let (before, _) = rt.presented("gp-beta-code-input").unwrap();
    let (x, y) = (before[0] + before[2] * 0.5, before[1] - 5.0);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(
        rt.presented_focus_key(),
        Some("gp-beta-code-input"),
        "a press above the text, inside the box, focuses the field"
    );
    for ch in ["B", "E", "T", "A"] {
        rt.key(KeyEvent {
            key: Key::Text(ch.into()),
            mods: Mods::default(),
        });
        rt.invalidate();
        settle(&mut rt);
    }
    assert_eq!(rt.state.game_page.beta_code.text, "BETA");
    assert!(rt.state.game_page.beta_code.is_masked());
    assert_eq!(rt.presented_focus_key(), Some("gp-beta-code-input"));
    let (after, _) = rt.presented("gp-beta-code-input").unwrap();
    assert_eq!(
        before, after,
        "the field does not move when Check lights up"
    );
    rt.key(Key::Backspace.into());
    settle(&mut rt);
    assert_eq!(
        rt.state.game_page.beta_code.text, "BET",
        "Backspace edits the code and does not leave the page"
    );
    assert!(rt.presented("gp-beta-code-input").is_some());
}

#[test]
fn closing_manage_discards_start_options_for_every_way_back() {
    for way in ["back", "escape", "mouse-back", "controller-b"] {
        let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
        rt.on_key = Some(crate::on_key);
        open_settings(&mut rt);
        rt.frame(0.2);
        click_key(&mut rt, "props-launch-trigger");
        rt.frame(0.3);
        rt.key(KeyEvent {
            key: Key::Text(" --windowed".into()),
            mods: Mods::default(),
        });
        rt.settle_all();
        rt.frame(0.4);
        assert!(rt.state.game_page.launch_opts_editing, "{way}");
        let draft = rt.state.props_launch_opts.text.clone();
        assert_ne!(draft, "-skipStartScreen", "{way}: typing changes draft");
        match way {
            "back" => {
                click_key(&mut rt, "gp2-back");
                rt.frame(0.5);
            }
            "escape" => {
                rt.key(KeyEvent {
                    key: Key::Escape,
                    mods: Mods::default(),
                });
                rt.settle_all();
                rt.frame(0.45);
                if rt.state.game_page.launch_opts_editing {
                    rt.key(KeyEvent {
                        key: Key::Escape,
                        mods: Mods::default(),
                    });
                    rt.settle_all();
                    rt.frame(0.5);
                }
            }
            "mouse-back" => {
                let (x, y) = rt.find("props-launch-input").expect("the open editor");
                rt.button_down(x, y, rune::PointerButton::Back);
                rt.button_up(x, y, rune::PointerButton::Back);
                rt.settle_all();
                rt.frame(0.5);
            }
            _ => {
                rt.update(|s, tx| {
                    s.apply_gamepad_action(crate::gamepad::GamepadAction::Back, tx);
                });
                rt.settle_all();
                rt.frame(0.5);
            }
        }
        assert!(
            !rt.state.game_page.launch_opts_editing,
            "{way}: editor closes"
        );
        assert!(
            rt.presented("gp2-page").is_some(),
            "{way}: the first step back only drops the edit, the page stays"
        );
        assert_eq!(
            rt.state
                .game_props
                .as_ref()
                .and_then(|p| p.launch_options.as_deref()),
            Some("-skipStartScreen"),
            "{way}: stepping back must not commit the draft"
        );
        assert_eq!(
            rt.state.props_launch_opts.text, "-skipStartScreen",
            "{way}: the editor shows the saved value again"
        );
    }

    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    open_settings(&mut rt);
    rt.frame(0.2);
    click_key(&mut rt, "props-launch-trigger");
    rt.frame(0.3);
    rt.key(KeyEvent {
        key: Key::Text(" --windowed".into()),
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.4);
    click_key(&mut rt, "gp2-back");
    rt.frame(0.5);
    show_groups(&mut rt, true);
    let before = rt.state.selected_game_id.clone();
    rt.update(|_, tx| tx.blur());
    rt.frame(0.6);
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.7);
    assert_ne!(
        rt.state.selected_game_id, before,
        "Down must walk the grouped list once the edit is dropped"
    );
}

#[test]
fn a_pending_property_choice_does_not_survive_closing_manage() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    click_key(&mut rt, "gp-dlc-2138330");
    rt.frame(0.4);
    assert!(
        rt.state.game_page.pending_choice.is_some(),
        "the DLC switch must arm a pending confirmation first"
    );
    click_key(&mut rt, "gp2-back");
    rt.frame(0.5);
    assert!(
        rt.state.game_page.pending_choice.is_none(),
        "Back must discard a pending property confirmation"
    );
    assert!(
        rt.presented("gp2-page").is_some() && rt.presented("gp2-options").is_some(),
        "that first Back only drops the confirmation, the page stays"
    );
}

#[test]
fn leaving_manage_for_settings_cancels_the_start_options_draft_and_restores_keys() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    open_settings(&mut rt);
    rt.frame(0.2);
    assert!(
        rt.presented("gp2-options").is_some(),
        "Manage must open first"
    );
    click_key(&mut rt, "props-launch-trigger");
    rt.frame(0.3);
    assert!(
        rt.state.game_page.launch_opts_editing,
        "Start options must be in its editor"
    );
    assert_eq!(rt.state.props_launch_opts.text, "-skipStartScreen");
    rt.key(KeyEvent {
        key: Key::Text(" --windowed".into()),
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.4);
    assert_ne!(
        rt.state.props_launch_opts.text, "-skipStartScreen",
        "typing must land in the editor's draft"
    );
    assert!(
        rt.state.props_launch_opts.text.contains("--windowed"),
        "typing must land in the editor's draft: {:?}",
        rt.state.props_launch_opts.text
    );

    // Settings is a page exit: the sheet goes with the page, and so does
    // everything it owns. Opening it while the editor is live must not leave
    // the editor's flag (or its draft) behind.
    ctrl_key(&mut rt, ',');
    rt.frame(0.4);
    assert!(rt.state.settings_open, "Settings must open over Manage");
    assert!(
        !rt.state.game_page.launch_opts_editing,
        "Settings must take the Start options editor down with the sheet"
    );
    assert_eq!(
        rt.state.props_launch_opts.text, "-skipStartScreen",
        "the unsubmitted draft must be restored, not saved"
    );
    assert_eq!(
        rt.state
            .game_props
            .as_ref()
            .and_then(|p| p.launch_options.as_deref()),
        Some("-skipStartScreen"),
        "the draft must not have been written to the host"
    );

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.5);
    assert!(!rt.state.settings_open, "Escape must close Settings");

    show_groups(&mut rt, true);
    let before = rt.state.selected_game_id.clone();
    rt.update(|_, tx| tx.blur());
    rt.frame(0.6);
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.7);
    assert_ne!(
        rt.state.selected_game_id, before,
        "with the sheet gone, Down must walk the grouped list again"
    );
}

#[test]
fn leaving_manage_for_settings_disarms_an_armed_uninstall() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    rt.on_key = Some(crate::on_key);
    open_settings(&mut rt);
    rt.frame(0.2);
    assert!(
        rt.presented("gp2-options").is_some(),
        "Manage must open first"
    );
    click_key(&mut rt, "gp-uninstall");
    rt.frame(0.3);
    assert!(
        rt.state.is_confirm_armed("gp-uninstall"),
        "the first press must arm the uninstall, not run it"
    );

    ctrl_key(&mut rt, ',');
    rt.frame(0.4);
    assert!(rt.state.settings_open, "Settings must open");
    assert!(
        !rt.state.is_confirm_armed("gp-uninstall"),
        "the armed confirmation must not survive the page exit"
    );

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.5);
    assert!(
        !rt.state.settings_open,
        "one Escape must close Settings once nothing is armed"
    );
    assert!(
        rt.state.feedback.invoked.is_none(),
        "a modal must not invoke an underlying game action"
    );
}
