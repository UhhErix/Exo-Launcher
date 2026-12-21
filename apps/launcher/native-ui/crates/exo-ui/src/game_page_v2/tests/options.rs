use super::*;

fn copies(rt: &Runtime<AppState>, words: &str) -> usize {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

#[test]
fn pending_steam_input_off_keeps_an_explanation_without_offering_a_switch() {
    let mut rt = store_options("epic", (1280, 720));
    let wait = "Saved. This takes effect when Steam closes.";
    rt.update(|s, _| {
        let reply = serde_json::from_value(serde_json::json!({
            "ok": true, "pending": true, "message": wait,
            "properties": { "ok": true, "store": "epic", "throughSteam": null, "steamPendingValue": false }
        }))
        .unwrap();
        s.property_reply("epic:730", "throughSteam", "throughSteam", reply);
    });
    settle(&mut rt);
    assert!(rt.presented("gp-row-controller-through-steam").is_some());
    assert!(rt.elements().into_iter().any(|e| !e.exiting
        && e.key.as_deref() == Some("gp-throughSteam-pending-value")
        && e.text.as_deref() == Some("Off")));
    assert!(rt.presented("props-through-steam-switch").is_none());
    assert_eq!(copies(&rt, wait), 1);
    assert_eq!(
        rt.state.game_page.props_cache["epic:730"]
            .steam_pending_note
            .as_deref(),
        Some(wait)
    );
    rt.update(|s, _| {
        let mut fresh = s.game_props.clone().unwrap();
        fresh.steam_pending_note = None;
        s.show_game_properties("epic:730", fresh);
    });
    settle(&mut rt);
    assert_eq!(copies(&rt, wait), 0);
    assert!(rt.presented("gp-row-controller-through-steam").is_none());
    assert!(
        rt.state.game_page.props_cache["epic:730"]
            .steam_pending_note
            .is_none()
    );
}

#[test]
fn an_unavailable_or_changed_steam_account_never_reports_a_pending_on_choice_as_off() {
    for (store, key, toggle) in [
        ("epic", "throughSteam", "props-through-steam-switch"),
        ("steam", "steamOverlay", "props-steam-overlay-switch"),
    ] {
        let mut rt = store_options(store, (1280, 720));
        let id = format!("{store}:730");
        let wait = "Waiting for this Steam account.";
        rt.update(|s, _| {
            let reply = serde_json::from_value(serde_json::json!({
                "ok": true, "pending": true, "message": wait,
                "properties": { "ok": true, "store": store }
            }))
            .unwrap();
            s.property_reply(&id, key, key, reply);
        });
        settle(&mut rt);
        assert_eq!(copies(&rt, wait), 1);
        assert!(rt.presented(&format!("gp-{key}-pending-value")).is_none());
        assert!(rt.presented(toggle).is_none());
        let cached = &rt.state.game_page.props_cache[&id];
        assert_eq!(cached.steam_pending_note.as_deref(), Some(wait));
        assert!(cached.steam_pending_value.is_none());
        assert!(cached.through_steam.is_none());
        assert!(cached.steam_overlay.is_none());
    }
}

#[cfg(windows)]
#[test]
fn steam_settlement_during_a_save_refreshes_the_open_page_once_through_the_host() {
    use exo_rpc::{HostEvent, METHOD_GAME_PROPERTIES, METHOD_GAME_PROPERTIES_SET};
    use serde_json::json;
    let wait = "Saved. This takes effect when Steam closes.";
    let host = crate::host_recorder::RecordingHost::responding(move |method, _| match method {
        METHOD_GAME_PROPERTIES_SET => Some(Ok(json!({
            "ok": true, "pending": true, "message": wait,
            "properties": {"ok": true, "store": "steam", "steamOverlay": true, "launchOptions": "saved"}
        }))),
        METHOD_GAME_PROPERTIES => Some(Ok(json!({
            "ok": true, "store": "steam", "steamOverlay": true, "launchOptions": "saved",
            "steamOverlayNote": "Steam's global overlay is off."
        }))),
        _ => None,
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    let calls = || {
        host.sent()
            .into_iter()
            .filter(|(m, _)| {
                matches!(
                    m.as_str(),
                    METHOD_GAME_PROPERTIES | METHOD_GAME_PROPERTIES_SET
                )
            })
            .collect::<Vec<_>>()
    };
    rt.update(|s, _| {
        s.game_page.launch_opts_editing = true;
        s.props_launch_opts.text = "--draft".into();
        s.set_game_property_ex("steam:730", "steamOverlay", "on", None, "steamOverlay");
        for _ in 0..3 {
            assert!(s.apply_host_event(HostEvent::Raw {
                event: "steam.settingsApplied".into(),
                data: json!({"ids": ["steam:730"]}),
            }));
        }
    });
    assert_eq!(
        calls(),
        [(
            METHOD_GAME_PROPERTIES_SET.into(),
            json!({"id":"steam:730", "key":"steamOverlay", "value":"on"})
        )]
    );
    host.receive(&mut rt);
    assert_eq!(
        rt.state
            .game_props
            .as_ref()
            .unwrap()
            .steam_pending_note
            .as_deref(),
        Some(wait)
    );
    assert_eq!(
        calls(),
        [(METHOD_GAME_PROPERTIES.into(), json!({"id":"steam:730"}))]
    );
    host.receive(&mut rt);
    settle(&mut rt);
    assert!(calls().is_empty());
    assert_eq!(copies(&rt, wait), 0);
    assert_eq!(copies(&rt, "Steam's global overlay is off."), 1);
    assert!(
        rt.state.game_page.props_cache["steam:730"]
            .steam_pending_note
            .is_none()
    );
    assert_eq!(rt.state.props_launch_opts.text, "--draft");
}

#[cfg(windows)]
#[test]
fn a_replacement_access_code_survives_an_earlier_check_and_is_submitted_only_once() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == exo_rpc::METHOD_GAME_PROPERTIES_SET).then(|| Ok(serde_json::json!({"ok": true})))
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.frame(0.3);
    settle(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("gp-beta-code-input"));
    settle(&mut rt);
    rt.try_click("gp-beta-code-input").unwrap();
    settle(&mut rt);
    let submits = || {
        host.sent()
            .into_iter()
            .filter(|(m, _)| m == exo_rpc::METHOD_GAME_PROPERTIES_SET)
            .collect::<Vec<_>>()
    };
    assert_eq!(rt.presented_focus_key(), Some("gp-beta-code-input"));
    rt.key(Key::Text("FIRST".into()).into());
    settle(&mut rt);
    assert_eq!(rt.state.game_page.beta_code.text, "FIRST");
    rt.key(Key::Enter.into());
    settle(&mut rt);
    assert_eq!(submits().len(), 1);
    rt.key(Key::Text("SECOND".into()).into());
    settle(&mut rt);
    assert_eq!(rt.state.game_page.beta_code.text, "FIRSTSECOND");
    rt.key(Key::Enter.into());
    settle(&mut rt);
    assert!(submits().is_empty());
    host.receive(&mut rt);
    settle(&mut rt);
    assert_eq!(rt.state.game_page.beta_code.text, "FIRSTSECOND");
    assert!(rt.state.game_page.beta_code.is_secure());
    assert!(!rt.a11y_json().contains("FIRSTSECOND"));
    rt.key(Key::Enter.into());
    settle(&mut rt);
    let next = submits();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].1["secret"], "FIRSTSECOND");
    host.receive(&mut rt);
    assert!(rt.state.game_page.beta_code.text.is_empty());
}

#[cfg(windows)]
#[test]
fn failed_refresh_leaves_the_current_controls_and_a_working_retry() {
    let mut first = true;
    let host = crate::host_recorder::RecordingHost::responding(move |method, _| {
        if method != exo_rpc::METHOD_GAME_PROPERTIES {
            return None;
        }
        if std::mem::take(&mut first) {
            return Some(Err("connection interrupted".into()));
        }
        Some(Ok(serde_json::json!({
            "ok": true, "store": "steam", "steamOverlay": true, "launchOptions": "--applied"
        })))
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, _| s.reload_game_properties());
    host.receive(&mut rt);
    settle(&mut rt);
    assert!(rt.presented("props-launch-trigger").is_some());
    assert!(rt.presented("gp-props-error").is_some());
    rt.frame(0.3);
    settle(&mut rt);
    click_key(&mut rt, "gp-props-retry");
    settle(&mut rt);
    assert_eq!(
        host.sent()
            .iter()
            .filter(|(m, _)| m == exo_rpc::METHOD_GAME_PROPERTIES)
            .count(),
        2,
        "retry at {:?}, focus {:?}",
        rt.presented("gp-props-retry").map(|v| v.0),
        rt.presented_focus_key()
    );
    host.receive(&mut rt);
    settle(&mut rt);
    assert!(rt.presented("gp-props-error").is_none());
    assert_eq!(rt.state.props_launch_opts.text, "--applied");
}

#[cfg(windows)]
#[test]
fn concurrent_changes_keep_their_results_when_the_followup_read_fails() {
    use exo_rpc::{METHOD_GAME_PROPERTIES, METHOD_GAME_PROPERTIES_SET};
    use serde_json::json;

    for other in ["folder", "betaCode", "language", "content"] {
        for options_first in [false, true] {
            let host = crate::host_recorder::RecordingHost::responding(
                |method, params| match method {
                    METHOD_GAME_PROPERTIES_SET => {
                        let properties = match params["key"].as_str().unwrap() {
                            "launchOptions" => json!({"ok": true, "launchOptions": "--new"}),
                            "folder" => {
                                json!({"ok": true, "folder": "E:", "moving": {"done": 1, "total": 2}})
                            }
                            "betaCode" => {
                                json!({"ok": true, "betaCode": true, "betaChoices": [{"value": "private"}]})
                            }
                            "language" => json!({"ok": true, "language": "french"}),
                            "content" => {
                                json!({"ok": true, "content": [{"id": "2138330", "enabled": false}]})
                            }
                            _ => unreachable!(),
                        };
                        Some(Ok(json!({"ok": true, "properties": properties})))
                    }
                    METHOD_GAME_PROPERTIES => Some(Err("connection interrupted".into())),
                    _ => None,
                },
            );
            let mut rt = store_options("steam", (1920, 1080));
            host.attach(&mut rt.state);
            let mut changes = [
                (
                    other,
                    match other {
                        "folder" => "E:",
                        "language" => "french",
                        "content" => "2138330:off",
                        _ => "",
                    },
                ),
                ("launchOptions", "--new"),
            ];
            if options_first {
                changes.reverse();
            }
            rt.update(|s, _| {
                for (key, value) in changes {
                    let row = if key == "content" {
                        "content:2138330"
                    } else {
                        key
                    };
                    let code = (key == "betaCode").then_some("TEST");
                    s.set_game_property_ex("steam:730", key, value, code, row);
                }
            });
            host.receive(&mut rt);
            if rt.state.game_page.busy_property("steam:730").is_some() {
                host.receive(&mut rt);
            }
            assert_eq!(
                host.sent()
                    .iter()
                    .filter(|(m, _)| m == METHOD_GAME_PROPERTIES)
                    .count(),
                1
            );
            host.receive(&mut rt);
            assert!(rt.state.game_page.props_load_error.is_some());
            let shown = rt.state.game_props.as_ref().unwrap();
            assert_eq!(shown.launch_options.as_deref(), Some("--new"));
            match other {
                "folder" => {
                    assert_eq!(shown.folder.as_deref(), Some("E:"));
                    assert_eq!(shown.moving.as_ref().unwrap().done, 1);
                    assert!(rt.state.game_page.move_poll_due.is_some());
                }
                "betaCode" => assert!(shown.beta_choices.iter().any(|b| b.value == "private")),
                "language" => assert_eq!(shown.language.as_deref(), Some("french")),
                "content" => assert!(!shown.content.as_ref().unwrap()[0].enabled),
                _ => unreachable!(),
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn uninstall_cannot_run_twice_or_bypass_a_pending_change() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        matches!(
            method,
            exo_rpc::METHOD_GAME_PROPERTIES_SET | exo_rpc::METHOD_GAME_UNINSTALL
        )
        .then(|| Ok(serde_json::json!({"ok": false, "message": "Cancelled."})))
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    let count = || {
        host.sent()
            .iter()
            .filter(|(m, _)| m == exo_rpc::METHOD_GAME_UNINSTALL)
            .count()
    };
    rt.update(|s, _| {
        s.set_game_property_ex("steam:730", "betaCode", "", Some("TEST"), "betaCode");
        s.uninstall_game_page("steam:730");
    });
    assert_eq!(count(), 0);
    host.receive(&mut rt);
    rt.update(|s, _| {
        s.uninstall_game_page("steam:730");
        s.uninstall_game_page("steam:730");
        s.game_page.clear_for_game("steam:730", "steam");
        s.uninstall_game_page("steam:730");
    });
    assert_eq!(count(), 1);
    host.receive(&mut rt);
    assert!(rt.state.game_page.busy_property("steam:730").is_none());
}

#[cfg(windows)]
#[test]
fn reconnect_discards_old_writes_without_blocking_new_properties() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == exo_rpc::METHOD_GAME_PROPERTIES_SET).then(|| {
            Ok(serde_json::json!({
                "ok": true, "pending": true, "message": "Stale response.",
                "properties": {"ok": true, "store": "steam", "steamOverlay": true}
            }))
        })
    });
    let new_host =
        crate::host_recorder::RecordingHost::responding(|method, _| {
            (method == exo_rpc::METHOD_GAME_PROPERTIES).then(|| Ok(serde_json::json!({
            "ok": true, "store": "steam", "steamOverlay": false, "launchOptions": "--current"
        })))
        });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, _| {
        s.set_game_property_ex("steam:730", "steamOverlay", "on", None, "steamOverlay");
        assert!(s.game_page.busy_property("steam:730").is_some());
        s.host_disconnected("closed".into());
        s.rpc_generation += 1;
        new_host.attach(s);
        assert!(s.game_page.busy_property("steam:730").is_none());
        s.reload_game_properties();
    });
    new_host.receive(&mut rt);
    assert_eq!(rt.state.props_launch_opts.text, "--current");
    host.receive(&mut rt);
    assert_eq!(rt.state.props_launch_opts.text, "--current");
    assert_eq!(
        rt.state.game_props.as_ref().unwrap().steam_overlay,
        Some(false)
    );
    assert!(
        rt.state
            .game_props
            .as_ref()
            .unwrap()
            .steam_pending_note
            .is_none()
    );
    assert_eq!(
        new_host
            .sent()
            .iter()
            .filter(|(name, _)| name == exo_rpc::METHOD_GAME_PROPERTIES)
            .count(),
        1
    );
}

#[test]
fn refreshing_steam_properties_preserves_the_global_warning_errors_and_draft() {
    let mut rt = store_options("steam", (1920, 1080));
    let wait = "Saved. Waiting for Steam.";
    let warning = "Steam's global overlay is turned off.";
    let error = "The next change could not be saved.";
    rt.update(|s, _| {
        let props = serde_json::from_value(serde_json::json!({
            "ok": true, "store": "steam", "steamOverlay": true,
            "steamPendingNote": wait, "steamOverlayNote": warning
        }))
        .unwrap();
        s.show_game_properties("steam:730", props);
        s.property_reply(
            "steam:730",
            "steamOverlay",
            "steamOverlay",
            exo_rpc::GamePropertySetReply {
                ok: false,
                message: Some(error.into()),
                ..Default::default()
            },
        );
    });
    settle(&mut rt);
    for message in [wait, warning, error] {
        assert_eq!(copies(&rt, message), 1, "{message}");
    }
    rt.update(|s, _| {
        s.game_page.launch_opts_editing = true;
        s.props_launch_opts.text = "--draft".into();
        let mut fresh = s.game_props.clone().unwrap();
        fresh.steam_pending_note = None;
        fresh.launch_options = Some("--saved".into());
        s.show_game_properties("steam:730", fresh);
    });
    settle(&mut rt);
    assert_eq!(copies(&rt, wait), 0);
    assert_eq!(copies(&rt, warning), 1);
    assert_eq!(copies(&rt, error), 1);
    assert_eq!(rt.state.props_launch_opts.text, "--draft");
}

#[test]
fn a_pending_reply_without_a_message_is_never_silent() {
    let mut rt = store_options("steam", (1280, 720));
    rt.update(|s, _| {
        s.property_reply(
            "steam:730",
            "steamOverlay",
            "steamOverlay",
            exo_rpc::GamePropertySetReply {
                ok: true,
                pending: true,
                ..Default::default()
            },
        );
    });
    settle(&mut rt);
    assert_eq!(copies(&rt, "Saved. Waiting for Steam."), 1);
    assert!(!rt.state.game_page.props_notes.contains_key("steamOverlay"));
}

#[test]
fn floating_steam_selects_each_use_one_surface() {
    let _reset = crate::liquid_glass_proof::Frost;
    let _glass = exo_kit::glass::compositor();
    for menu in ["language", "beta", "folder", "anticheat"] {
        let mut rt = store_options("steam", (2560, 1440));
        let key = format!("gp-{menu}-select");
        rt.update(|_, tx| tx.scroll_into_view(key.clone()));
        settle(&mut rt);
        click_key(&mut rt, &key);
        settle(&mut rt);
        crate::floating_glass::check_surface(&rt, &format!("dd-game-{menu}-menu"));
    }
}

#[test]
fn settings_are_on_the_page_with_only_the_controls_each_store_offers() {
    for size in [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)] {
        for store in ["steam", "epic", "riot"] {
            let mut rt = store_options(store, size);
            let page = rect(&rt, "gp2-page");
            let view = rect(&rt, "gp2-options");
            assert!(
                view[0] >= page[0] - 0.5 && view[0] + view[2] <= page[0] + page[2] + 0.5,
                "{store} {size:?}: settings sit inside the page: {view:?} in {page:?}"
            );
            assert!(!shell::modal_scrim_active(&rt.state));
            assert!(
                !rt.state.game_page.manage_open && !rt.state.props_open,
                "{store} {size:?}: the request to show settings is spent once the page has scrolled"
            );
            for key in [
                "gp2-manage-sheet",
                "gp2-manage-sheet-close",
                "gp2-manage-open",
                "gp2-options-back",
                "gp2-options-scroll",
                "gp-more-options",
                "library-list",
            ] {
                assert!(rt.presented(key).is_none(), "{store}: {key}");
            }
            assert!(
                rt.presented("gp2-options-column-1").is_some(),
                "{store} {size:?}"
            );
            assert_eq!(
                rt.presented("gp2-options-column-2").is_some(),
                size.0 >= 1920,
                "{store} {size:?}: three columns from 1920 up, two below"
            );
            let steam = store == "steam";
            let epic = store == "epic";
            for (expected, keys) in [
                (
                    true,
                    &[
                        "gp2-back",
                        "gp-files",
                        "gp-library",
                        "gp-row-size-on-disk",
                        "gp-row-game-folder",
                        "gp-props-browse",
                        "gp-auto-update",
                        "gp-row-upscalers",
                        "gp-upscalers-update",
                        "gp-art-replace",
                        "gp-art-refresh",
                        "gp-uninstall",
                        "gp-hide",
                        "gp-captures",
                    ][..],
                ),
                (
                    steam || epic,
                    &[
                        "gp-general",
                        "props-launch-trigger",
                        "gp-repair",
                        "gp-dlc-2138330",
                        "gp-content",
                    ],
                ),
                (
                    steam,
                    &[
                        "gp-shared-badge",
                        "props-steam-overlay-switch",
                        "gp-language-select",
                        "gp-anticheat-select",
                        "gp-props-store-ctrl",
                        "gp-folder-select",
                        "gp-rebuild-shaders",
                        "gp-betas",
                        "gp-beta-select",
                        "gp-beta-code-input",
                        "gp-beta-code-check",
                    ],
                ),
                (epic, &["gp-props-cloud-sync", "props-through-steam-switch"]),
                (
                    store == "riot",
                    &["gp-starting-hours-input", "gp-starting-hours-save"],
                ),
            ] {
                for key in keys {
                    let presented = rt.presented(key);
                    assert_eq!(presented.is_some(), expected, "{store} {size:?}: {key}");
                    if *key != "gp2-back"
                        && let Some(([x, _, w, _], _)) = presented
                    {
                        assert!(
                            x >= view[0] - 0.5 && x + w <= view[0] + view[2] + 0.5,
                            "{store} {size:?}: {key} outside {view:?} at {x} {w}"
                        );
                    }
                }
            }
            assert!(
                !rt.elements()
                    .iter()
                    .any(|e| e.text.as_deref() == Some("Managed by Riot"))
            );
            if steam {
                let current = rt.state.game_props.as_ref().unwrap().steam_overlay;
                click_key(&mut rt, "props-steam-overlay-switch");
                settle(&mut rt);
                assert_eq!(
                    rt.state.game_props.as_ref().unwrap().steam_overlay,
                    current.map(|on| !on)
                );
                assert!(rt.presented("gp2-options").is_some());
            }
            for escape in [false, true] {
                let mut rt = store_options(store, size);
                if escape {
                    rt.key(Key::Escape.into());
                } else {
                    click_key(&mut rt, "gp2-back");
                }
                settle(&mut rt);
                rt.frame(0.6);
                settle(&mut rt);
                assert!(
                    rt.presented("gp2-page").is_none(),
                    "{store} {size:?} escape={escape}: with nothing half-edited, Back leaves the page in one step"
                );
            }
        }
    }
}

#[test]
fn a_request_for_settings_lands_on_the_first_control_and_back_has_no_tooltip() {
    for size in [(1280u32, 720u32), (1920, 1080), (2560, 1440), (3440, 1440)] {
        let dims = (size.0 as f32, size.1 as f32);
        let mut rt = runtime(Case::Everything, dims, 1.0);
        rt.on_key = Some(crate::on_key);
        let rest = rect(&rt, "gp2-options-heading");
        assert!(
            rest[1] > dims.1 * 0.5,
            "{size:?}: the page opens on the hero with its settings further down: {rest:?}"
        );
        rt.update(|s, tx| {
            tx.focus("gp2-pin-button", true);
            s.props_open = true;
        });
        settle(&mut rt);
        rt.frame(0.2);
        settle(&mut rt);
        let heading = rect(&rt, "gp2-options-heading");
        assert!(
            heading[1] >= exo_kit::TOP_BAR_ROOM_INSET - 0.5
                && heading[1] + heading[3] <= dims.1
                && heading[1] <= rest[1],
            "{size:?}: the page brings its settings into view below the bar: {heading:?} from {rest:?}"
        );
        let first = rect(&rt, "props-launch-trigger");
        assert!(
            first[1] >= exo_kit::TOP_BAR_ROOM_INSET && first[1] + first[3] <= dims.1,
            "{size:?}: the focused first control is on screen: {first:?}"
        );
        assert_eq!(
            rt.presented_focus_key(),
            Some("props-launch-trigger"),
            "{size:?}"
        );
        assert!(!rt.state.props_open && !rt.state.game_page.manage_open);
        let headings: Vec<[f32; 4]> = rt
            .elements()
            .into_iter()
            .filter(|e| e.role == "heading")
            .map(|e| e.rect)
            .collect();
        if let Some((text, tip)) = rt.help_tooltip() {
            for h in &headings {
                let overlap = tip[0] < h[0] + h[2]
                    && h[0] < tip[0] + tip[2]
                    && tip[1] < h[1] + h[3]
                    && h[1] < tip[1] + tip[3];
                assert!(
                    !overlap,
                    "{size:?}: tooltip {text:?} overlaps heading {h:?}"
                );
            }
        }
        rt.update(|_, tx| tx.focus("gp2-back", true));
        for _ in 0..50 {
            rt.frame(1.0 / 60.0);
        }
        settle(&mut rt);
        assert!(
            rt.help_tooltip().is_none(),
            "{size:?}: back button must have no tooltip"
        );
        let back = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("gp2-back"))
            .expect("back button");
        assert_eq!(back.label.as_deref(), Some("Back"));
        for controller in [false, true] {
            let mut rt = runtime(Case::Everything, dims, 1.0);
            rt.on_key = Some(crate::on_key);
            open_settings(&mut rt);
            settle(&mut rt);
            if controller {
                rt.update(|s, tx| {
                    s.apply_gamepad_action(crate::gamepad::GamepadAction::Back, tx);
                });
            } else {
                rt.key(Key::Escape.into());
            }
            settle(&mut rt);
            rt.frame(0.6);
            settle(&mut rt);
            assert!(
                rt.presented("gp2-page").is_none(),
                "{size:?} controller={controller}: Back from the settings leaves the page"
            );
        }
    }
}

#[test]
fn non_toggle_content_items_stay_as_state_rows() {
    let mut rt = store_options("steam", (1920, 1080));
    rt.frame(0.3);
    rt.update(|s, _| {
        let list = s.game_props.as_mut().unwrap().content.as_mut().unwrap();
        list.push(exo_rpc::GameContent {
            id: "soundtrack".into(),
            name: "Soundtrack".into(),
            enabled: false,
            size_bytes: None,
            toggle: false,
            state: Some("Owned".into()),
        });
        list.push(exo_rpc::GameContent {
            id: "bonus-art".into(),
            name: "Bonus art".into(),
            enabled: false,
            size_bytes: None,
            toggle: false,
            state: Some("Not owned".into()),
        });
    });
    settle(&mut rt);
    rt.frame(0.3);
    assert!(rt.presented("gp-row-soundtrack").is_some());
    assert!(rt.presented("gp-row-bonus-art").is_some());
    assert!(rt.presented("gp-dlc-soundtrack").is_none());
    assert!(rt.presented("gp-dlc-bonus-art").is_none());
    assert!(rt.presented("gp-dlc-2138330").is_some());
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "Owned"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Not owned"), "{texts:?}");
}

#[test]
fn real_buttons_open_about_and_options_and_escape_closes_them() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    click_key(&mut rt, "gp2-about-more");
    rt.frame(0.2);
    assert!(rt.state.game_page.description_open);
    assert!(shell::modal_scrim_active(&rt.state));
    for ch in ["/", "?"] {
        rt.key(KeyEvent {
            key: Key::Text(ch.into()),
            mods: Mods::default(),
        });
        rt.settle_all();
    }
    assert!(
        !rt.state.library_search_open && !rt.state.chrome.shortcuts_open,
        "open description sheet must block / and ? shell shortcuts"
    );
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some("gp2-description-full")
                && e.text.as_deref() == Some(LONG_DESCRIPTION))
    );
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.settle_all();
    rt.frame(0.3);
    assert!(!rt.state.game_page.description_open);
    assert!(rt.presented("gp2-description-sheet").is_none());

    // A fresh page: the closed sheet's backdrop is still fading above the
    // hero for one motion interval, so the settings are proven on their own page.
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    open_settings(&mut rt);
    rt.frame(0.4);
    assert_eq!(rt.presented_focus_key(), Some("props-launch-trigger"));
    assert!(!shell::modal_scrim_active(&rt.state));
    for ch in ["/", "?"] {
        rt.key(KeyEvent {
            key: Key::Text(ch.into()),
            mods: Mods::default(),
        });
        rt.settle_all();
    }
    assert!(
        !rt.state.library_search_open && !rt.state.chrome.shortcuts_open,
        "a focused setting must keep / and ? out of the Library"
    );
    assert!(rt.presented("gp2-options").is_some());
    assert!(
        rt.presented("gp-files").is_some(),
        "every settings group is on the page"
    );
}

#[test]
fn options_captures_action_opens_captures_for_game() {
    let mut rt = runtime(Case::Everything, (1920.0, 1080.0), 1.0);
    click_key(&mut rt, "gp-captures");
    rt.frame(0.3);
    assert!(rt.state.media.captures_ui.open);
    assert_eq!(
        rt.state.media.captures_ui.game_filter.as_deref(),
        Some("The Last Expedition")
    );
}

#[test]
fn manage_captures_match_a_folder_name_without_punctuation() {
    use exo_rpc::{CaptureItemDto, CaptureListReply};

    let title = "Call of Duty\u{ae}: Modern Warfare\u{ae} 4";
    let folder = "Call of Duty\u{ae}  Modern Warfare\u{ae} 4";
    let mut s = fixture(Case::Everything, (1920.0, 1080.0));
    s.games[0].title = title.into();
    let item = |id: &str, game: &str| CaptureItemDto {
        id: id.into(),
        kind: "screenshot".into(),
        game: game.into(),
        name: format!("{id} shot"),
        saved_at: "2026-12-07T08:00:00.0000000Z".into(),
        size_bytes: 512 * 1024,
        ..Default::default()
    };
    let mine = item("mw4-shot", folder);
    let sequel = item(
        "mw4-sequel-shot",
        "Call of Duty\u{ae}  Modern Warfare\u{ae} 4 II",
    );
    let unrelated = item("hades-shot", "Hades II");
    s.media.captures_ui.list = Some(CaptureListReply {
        ok: true,
        present: true,
        latest: Some(mine.clone()),
        items: vec![mine.clone(), sequel, unrelated],
        total: 3,
        screenshots: 3,
        ..Default::default()
    });
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);

    open_settings(&mut rt);
    rt.frame(0.2);
    click_key(&mut rt, "gp-captures");
    rt.frame(0.3);
    assert!(
        rt.state.media.captures_ui.open,
        "Screenshots and clips > Open must open Captures"
    );
    assert_eq!(
        rt.state.media.captures_ui.game_filter.as_deref(),
        Some(title),
        "the page scopes Captures to this game"
    );
    assert!(
        rt.presented("cap-tile-mw4-shot").is_some(),
        "the game's own captures must be visible under the sanitized folder name"
    );
    for key in ["cap-tile-mw4-sequel-shot", "cap-tile-hades-shot"] {
        assert!(
            rt.presented(key).is_none(),
            "{key} belongs to another game and must not match"
        );
    }
    assert!(
        rt.state
            .capture_visible_ids()
            .iter()
            .all(|id| id == "mw4-shot"),
        "the navigation list must use the same title match: {:?}",
        rt.state.capture_visible_ids()
    );

    click_key(&mut rt, "cap-tile-mw4-shot");
    rt.frame(0.4);
    assert!(
        rt.state.capture_viewer_open(),
        "clicking the matched tile must open it in the capture viewer"
    );
    assert!(
        matches!(
            rt.state.media.captures_ui.overlay,
            Some(crate::captures_viewer::CaptureOverlay::Viewer(ref v))
                if v.item.id == "mw4-shot"
        ),
        "the viewer must open the game's own capture"
    );
}

/// Restored from the pre-v2 page against the page's settings: an installed
/// game keeps its "Keep it updated" switch even with no downloads list, and
/// the switch reaches the host-backed state.
#[test]
fn keep_it_updated_shows_for_installed_games_without_downloads_list_and_toggles() {
    let s = fixture(Case::Everything, (1920.0, 1080.0));
    assert!(
        s.downloads.list.is_none(),
        "the test starts without the downloads list"
    );
    assert_eq!(
        s.game_page.auto_update,
        Some(true),
        "an installed game starts opted in"
    );
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);

    open_settings(&mut rt);
    rt.frame(0.3);
    assert!(
        rt.presented("gp2-options").is_some(),
        "the settings must be on the page first"
    );
    let sheet = rect(&rt, "gp2-options");
    let row = rect(&rt, "gp-row-auto-update");
    assert!(
        row[1] >= sheet[1] - 0.5 && row[1] + row[3] <= sheet[1] + sheet[3] + 0.5,
        "Keep it updated must be reachable inside the sheet: {row:?} in {sheet:?}"
    );
    assert!(
        rt.state.downloads.list.is_none(),
        "the switch must not depend on the downloads list being loaded"
    );
    click_key(&mut rt, "gp-auto-update");
    rt.frame(0.4);
    assert_eq!(
        rt.state.game_page.auto_update,
        Some(false),
        "the switch must turn the setting off"
    );
    assert_eq!(
        rt.state.game_page.auto_update_cache.get("steam:730"),
        Some(&false),
        "the switch must reach the host-backed cache"
    );
}

/// Restored from the pre-v2 page against the page's settings: a tracked
/// store (Riot) shows its kind in Your play and its starting hours live in
/// More options, where saving and clearing them own the playtime.
#[test]
fn riot_game_pane_shows_kind_and_starting_hours_in_library_options() {
    let mut s = fixture(Case::NoAchievementsOrNews, (1920.0, 1080.0));
    s.games.push(Game {
        id: "riot:valorant".into(),
        title: "VALORANT".into(),
        store: "riot".into(),
        stores: vec!["riot".into()],
        installed: true,
        owned: true,
        primary_action: Some("play".into()),
        playtime_minutes: 420,
        playtime_kind: PlaytimeKind::Tracked,
        ..Default::default()
    });
    s.open_game_page("riot:valorant");
    if let Some(p) = s.game_props.as_mut() {
        p.store = "riot".into();
        p.language = None;
        p.language_choices.clear();
        p.steam_overlay = None;
        p.cloud_sync = None;
        p.through_steam = None;
        p.content = None;
        p.beta = None;
        p.beta_choices.clear();
        p.beta_code = false;
        p.folder = None;
        p.folder_choices.clear();
        p.verify_label = None;
        p.launch_options = None;
        p.launch_options_note = Some("Managed by Riot".into());
        p.store_properties = None;
        p.anti_cheat_launch = None;
        p.shader_cache_bytes = None;
    }
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    settle(&mut rt);

    let play_tile = rect(&rt, "gp2-tile-playtime");
    let tile_texts = |rt: &Runtime<AppState>| -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter(|e| {
                e.rect[1] >= play_tile[1] - 0.5
                    && e.rect[1] + e.rect[3] <= play_tile[1] + play_tile[3] + 0.5
            })
            .filter_map(|e| e.text)
            .collect()
    };
    assert!(
        tile_texts(&rt).iter().any(|t| t == "7 hours"),
        "a tracked store must show its tracked playtime: {:?}",
        tile_texts(&rt)
    );

    open_settings(&mut rt);
    rt.frame(0.3);
    assert!(
        rt.presented("gp2-options").is_some(),
        "the settings must be on the page first"
    );
    assert!(rt.presented("gp-library").is_some());
    for key in [
        "props-launch-trigger",
        "gp-language-select",
        "gp-props-cloud-sync",
        "props-through-steam-switch",
        "props-steam-overlay-switch",
        "gp-anticheat-select",
        "gp-props-store-ctrl",
        "gp-beta-select",
        "gp-repair",
        "gp-rebuild-shaders",
        "gp-folder-select",
        "gp-content",
        "gp-shared-badge",
    ] {
        assert!(
            rt.presented(key).is_none(),
            "Riot Options must not show Steam/Epic row {key}"
        );
    }
    rt.frame(0.4);
    assert!(
        rt.presented("gp-starting-hours-input").is_some(),
        "starting hours must live under Library for a Riot game"
    );
    assert!(
        rt.presented("gp-starting-hours-save").is_some(),
        "the starting hours row must offer Save"
    );
    assert!(
        rt.presented("gp-starting-hours-clear").is_none(),
        "a game with no seed yet has nothing to clear"
    );

    rt.update(|s, _| {
        s.game_page.starting_hours.text = "212".into();
        s.game_page.starting_hours.sync_invariants();
    });
    settle(&mut rt);
    click_key(&mut rt, "gp-starting-hours-save");
    settle(&mut rt);
    let val = rt
        .state
        .games
        .iter()
        .find(|g| g.id == "riot:valorant")
        .expect("riot game");
    assert_eq!(
        val.playtime_minutes,
        212 * 60 + 420,
        "the seed must count forward from the tracked hours"
    );
    assert_eq!(val.playtime_kind, PlaytimeKind::Estimated);
    assert_eq!(val.playtime_seed_minutes, Some(212 * 60));
    assert!(
        rt.presented("gp-starting-hours-clear").is_some(),
        "a seeded game can then be cleared"
    );
    let seeded_tile = rect(&rt, "gp2-tile-playtime");
    let seeded_texts = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            e.rect[1] >= seeded_tile[1] - 0.5
                && e.rect[1] + e.rect[3] <= seeded_tile[1] + seeded_tile[3] + 0.5
        })
        .filter_map(|e| e.text)
        .collect::<Vec<_>>();
    assert!(
        seeded_texts.iter().any(|t| t == "~219 hours"),
        "the Playtime fact must pick up the seeded playtime: {seeded_texts:?}"
    );

    click_key(&mut rt, "gp-starting-hours-clear");
    settle(&mut rt);
    let val = rt
        .state
        .games
        .iter()
        .find(|g| g.id == "riot:valorant")
        .expect("riot game");
    assert_eq!(val.playtime_minutes, 420);
    assert_eq!(val.playtime_kind, PlaytimeKind::Tracked);
    assert_eq!(val.playtime_seed_minutes, None);
}

#[test]
fn a_riot_game_takes_past_hours_for_the_account_signed_in_and_keeps_minutes_exact() {
    let mut s = fixture(Case::NoAchievementsOrNews, (1920.0, 1080.0));
    s.games.push(Game {
        id: "riot:valorant".into(),
        title: "VALORANT".into(),
        store: "riot".into(),
        stores: vec!["riot".into()],
        installed: true,
        owned: true,
        primary_action: Some("play".into()),
        ..Default::default()
    });
    s.lib.riot_current_account = Some("Erix#NA1".into());
    s.open_game_page("riot:valorant");
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    open_settings(&mut rt);
    rt.frame(0.4);
    let words = |rt: &Runtime<AppState>| -> Vec<String> {
        let row = rect(rt, "gp-row-starting-hours");
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter(|e| e.rect[1] >= row[1] - 0.5 && e.rect[1] + e.rect[3] <= row[1] + row[3] + 0.5)
            .filter_map(|e| e.text)
            .collect()
    };
    let shown = words(&rt);
    assert!(shown.iter().any(|t| t == "Past hours"), "{shown:?}");
    assert!(
        shown.iter().any(|t| t.contains("Erix#NA1")),
        "the row names the account the hours are for: {shown:?}"
    );
    assert!(shown.iter().any(|t| t == "hr"), "{shown:?}");

    for _ in 0..2 {
        rt.update(|s, _| {
            if s.game_page.starting_hours.text.is_empty() {
                s.game_page.starting_hours.text = "240h 15m".into();
                s.game_page.starting_hours.sync_invariants();
            }
        });
        settle(&mut rt);
        click_key(&mut rt, "gp-starting-hours-save");
        settle(&mut rt);
        let val = rt
            .state
            .games
            .iter()
            .find(|g| g.id == "riot:valorant")
            .expect("riot game");
        assert_eq!(val.playtime_seed_minutes, Some(14_415));
        assert_eq!(val.playtime_minutes, 14_415);
        assert_eq!(rt.state.game_page.starting_hours.text, "240h 15m");
    }
    let shown = words(&rt);
    assert!(
        !shown.iter().any(|t| t == "hr"),
        "a figure that carries its own units needs no unit beside it: {shown:?}"
    );
}
