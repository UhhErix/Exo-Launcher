use super::*;

fn removal_host() -> crate::host_recorder::RecordingHost {
    crate::host_recorder::RecordingHost::responding(|method, _| {
        matches!(
            method,
            exo_rpc::METHOD_GAME_UNINSTALL
                | exo_rpc::METHOD_GAME_PROPERTIES_SET
                | exo_rpc::METHOD_GAME_REPAIR
                | exo_rpc::METHOD_PLAYTIME_SET_SEED
        )
        .then(|| Ok(serde_json::json!({"ok": false, "message": "Cancelled."})))
    })
}

#[test]
fn removal_blocks_prepared_changes_without_losing_the_confirmation_or_error() {
    let host = removal_host();
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    let id = "steam:730";
    rt.update(|s, _| {
        s.game_page.pending_choice = Some(crate::game_actions::PendingChoice {
            row: "folder".into(),
            key: "folder".into(),
            value: "E:".into(),
            question: "Move game?".into(),
            danger: false,
        });
        s.game_page.set_note("folder", "Disk is full.", true);
        s.uninstall_game_page(id);
        assert!(s.primary_blocked(id));
        assert_eq!(s.game_page.busy_property(id), Some("uninstall"));
        s.set_game_property_ex(id, "folder", "E:", None, "folder");
        s.set_game_property_ex(id, "content", "2138330:off", None, "content:2138330");
        s.set_game_property_ex(id, "betaCode", "", Some("TEST"), "betaCode");
        s.set_game_property_ex(id, "launchOptions", "--new", None, "launchOptions");
        s.clear_starting_hours(id);
        s.repair_game_props(id);
        assert_eq!(s.game_page.props_notes["folder"].text, "Disk is full.");
        assert_eq!(s.game_page.pending_choice.as_ref().unwrap().row, "folder");
    });
    settle(&mut rt);
    for key in [
        "gp-confirm-folder",
        "gp-dlc-2138330",
        "props-launch-trigger",
        "gp-uninstall",
    ] {
        let control = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"));
        assert!(control.disabled, "{key}");
    }
    let calls: Vec<_> = host
        .sent()
        .into_iter()
        .filter(|(m, _)| m.starts_with("game.") || m == exo_rpc::METHOD_PLAYTIME_SET_SEED)
        .collect();
    assert_eq!(
        calls,
        [(
            exo_rpc::METHOD_GAME_UNINSTALL.into(),
            serde_json::json!({"id": id})
        )]
    );
    host.receive(&mut rt);
    assert!(rt.state.game_page.busy_property(id).is_none());
}

#[test]
fn page_and_bulk_removals_share_reservations_through_navigation_in_both_directions() {
    let host = removal_host();
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    let id = "steam:730";
    let pick = |s: &mut AppState| {
        s.enter_select_mode();
        s.toggle_pick_game(id, false);
        assert_eq!(s.picked_visible_games().0.len(), 1);
    };
    let removals = || {
        host.sent()
            .into_iter()
            .filter(|(m, _)| m == exo_rpc::METHOD_GAME_UNINSTALL)
            .map(|(_, params)| params["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    for row in ["betaCode", "verify", "uninstall"] {
        rt.update(|s, tx| {
            match row {
                "uninstall" => s.uninstall_game_page(id),
                "verify" => s.repair_game_props(id),
                _ => s.set_game_property_ex(id, row, "", Some("TEST"), row),
            }
            pick(s);
            s.game_page.clear_for_game(id, "steam");
            assert_eq!(s.game_page.busy_property(id), Some(row));
            s.bulk_uninstall_picked(tx);
            s.bulk_uninstall_picked(tx);
            assert!(!s.is_confirm_armed("select-bar-uninstall"));
            s.close_all_games();
        });
        host.receive(&mut rt);
        assert_eq!(removals().len(), usize::from(row == "uninstall"));
        assert!(rt.state.game_page.busy_property(id).is_none());
    }
    rt.update(|s, tx| {
        pick(s);
        s.bulk_uninstall_picked(tx);
        assert!(s.is_confirm_armed("select-bar-uninstall"));
        s.bulk_uninstall_picked(tx);
        assert_eq!(s.game_page.busy_property(id), Some("uninstall"));
        s.bulk_uninstall_picked(tx);
        s.close_all_games();
        s.game_page.clear_for_game(id, "steam");
        s.uninstall_game_page(id);
        s.set_game_property_ex(id, "folder", "E:", None, "folder");
    });
    host.receive(&mut rt);
    assert_eq!(removals(), [id]);
    assert!(rt.state.game_page.busy_property(id).is_none());
}

#[test]
fn a_new_store_copy_requires_a_new_confirmation_and_only_that_copy_is_removed() {
    let host = removal_host();
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, tx| {
        s.games[0].variants = ["steam:730", "epic:730"]
            .map(|id| exo_rpc::GameVariant {
                id: id.into(),
                store: id.split_once(':').unwrap().0.into(),
                installed: true,
                ..Default::default()
            })
            .into();
        s.bump_library_revision();
        s.enter_select_mode();
        s.toggle_pick_game("steam:730", false);
        s.bulk_uninstall_picked(tx);
        assert!(s.is_confirm_armed("select-bar-uninstall"));
        s.game_page.selected_variant_id = Some("epic:730".into());
        s.bulk_uninstall_picked(tx);
        assert!(s.is_confirm_armed("select-bar-uninstall"));
        assert!(s.game_page.pending_tasks.is_empty());
        s.bulk_uninstall_picked(tx);
        assert_eq!(s.game_page.busy_property("epic:730"), Some("uninstall"));
        assert!(s.game_page.busy_property("steam:730").is_none());
    });
    host.receive(&mut rt);
    let calls: Vec<_> = host
        .sent()
        .into_iter()
        .filter(|(m, _)| m == exo_rpc::METHOD_GAME_UNINSTALL)
        .collect();
    assert_eq!(
        calls,
        [(
            exo_rpc::METHOD_GAME_UNINSTALL.into(),
            serde_json::json!({"id": "epic:730"})
        )]
    );
    assert!(rt.state.game_page.pending_tasks.is_empty());
}

fn removal_ids(host: &crate::host_recorder::RecordingHost) -> Vec<String> {
    host.sent()
        .into_iter()
        .filter(|(method, _)| method == exo_rpc::METHOD_GAME_UNINSTALL)
        .map(|(_, args)| args["id"].as_str().unwrap().to_owned())
        .collect()
}

fn removal_count(host: &crate::host_recorder::RecordingHost) -> usize {
    removal_ids(host).len()
}

#[test]
fn a_failed_page_uninstall_has_to_show_the_question_before_retrying() {
    let host = removal_host();
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, _| s.uninstall_game_page("steam:730"));
    host.receive(&mut rt);
    assert_eq!(removal_count(&host), 1);
    rt.update(|_, tx| tx.scroll_into_view("gp-uninstall"));
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|t| t == "Couldn't uninstall"));
    rt.try_click("gp-uninstall").unwrap();
    settle(&mut rt);
    assert!(rt.state.is_confirm_armed("gp-uninstall"));
    assert_eq!(removal_count(&host), 0);
    let words = texts(&rt);
    assert!(!words.iter().any(|t| t == "Couldn't uninstall"));
    assert!(
        words
            .iter()
            .any(|t| t.starts_with("Uninstall ") && t.ends_with('?'))
    );
    rt.try_click("gp-uninstall").unwrap();
    settle(&mut rt);
    assert_eq!(removal_count(&host), 1);
    host.receive(&mut rt);
}

#[test]
fn failed_bulk_feedback_belongs_to_the_displayed_copy_and_yields_to_confirmation() {
    let host = removal_host();
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, tx| {
        s.games[0].canonical_title_key = Some("game".into());
        s.games[0].variants = ["steam:730", "epic:730"]
            .map(|id| exo_rpc::GameVariant {
                id: id.into(),
                store: id.split_once(':').unwrap().0.into(),
                installed: true,
                ..Default::default()
            })
            .into();
        s.bump_library_revision();
        s.enter_select_mode();
        s.toggle_pick_game("steam:730", false);
        s.bulk_uninstall_picked(tx);
        s.bulk_uninstall_picked(tx);
    });
    host.receive(&mut rt);
    settle(&mut rt);
    assert_eq!(removal_count(&host), 1);
    assert!(texts(&rt).iter().any(|t| t == "Couldn't uninstall"));
    rt.update(|s, _| s.select_game_source("epic:730"));
    settle(&mut rt);
    assert!(!texts(&rt).iter().any(|t| t == "Couldn't uninstall"));
    rt.update(|s, _| s.select_game_source("steam:730"));
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|t| t == "Couldn't uninstall"));
    rt.try_click("select-bar-uninstall").unwrap();
    settle(&mut rt);
    assert_eq!(removal_count(&host), 0);
    let words = texts(&rt);
    assert!(!words.iter().any(|t| t == "Couldn't uninstall"));
    assert!(
        words
            .iter()
            .any(|t| t.starts_with("Uninstall 1 game") && t.ends_with('?'))
    );
    rt.update(|s, _| {
        s.toggle_pick_game("steam:730", false);
        s.toggle_pick_game("steam:730", false);
    });
    settle(&mut rt);
    assert!(!rt.state.is_confirm_armed("select-bar-uninstall"));
    rt.try_click("select-bar-uninstall").unwrap();
    settle(&mut rt);
    assert_eq!(removal_count(&host), 0);
    rt.try_click("select-bar-uninstall").unwrap();
    settle(&mut rt);
    host.receive(&mut rt);
    assert_eq!(removal_ids(&host), ["steam:730"]);
}

#[test]
fn play_and_update_show_the_removal_reservation_until_the_host_answers() {
    for (case, key) in [(Case::Everything, "gp-play"), (Case::Updating, "gp-update")] {
        let host = removal_host();
        let mut rt = primary_fixture(case);
        host.attach(&mut rt.state);
        let disabled = |rt: &Runtime<AppState>| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
                .disabled
        };
        assert!(!disabled(&rt));
        rt.update(|s, _| s.uninstall_game_page("steam:730"));
        settle(&mut rt);
        assert_eq!(removal_count(&host), 1);
        assert!(disabled(&rt), "{key}");
        assert!(rt.presented(&format!("{key}-spinner")).is_none());
        host.receive(&mut rt);
        settle(&mut rt);
        assert!(!disabled(&rt), "{key}");
    }
}

#[test]
fn selecting_a_previous_moving_source_rechecks_it_without_replacing_the_open_page() {
    use exo_rpc::METHOD_GAME_PROPERTIES;
    let mut reads = 0;
    let host = crate::host_recorder::RecordingHost::responding(move |method, params| {
        if method != METHOD_GAME_PROPERTIES || params["id"] != "steam:730" {
            return None;
        }
        reads += 1;
        Some(match reads {
            1 => Err("interrupted".into()),
            2 => Ok(serde_json::json!({"ok": true, "moving": {"done": 6, "total": 12}})),
            3 => Ok(serde_json::json!({"ok": true, "moveChecked": false, "moving": null})),
            _ => Ok(serde_json::json!({"ok": true, "moveChecked": true, "folder": "E:"})),
        })
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    let id = "steam:730";
    rt.update(|s, tx| {
        let mut props = demo_game_properties();
        props.moving = Some(exo_rpc::game_types::MovingProgress { done: 3, total: 12 });
        s.show_game_properties(id, props);
        let mut other = s.games[0].clone();
        other.id = "steam:999".into();
        other.title = "Second game".into();
        s.games.push(other);
        s.bump_library_revision();
        s.open_game_page("steam:999");
        let mut shown = demo_game_properties();
        shown.launch_options = Some("--other".into());
        s.show_game_properties("steam:999", shown);
        s.enter_select_mode();
        s.tick_game_page_timers(9.0, tx);
    });
    let queries = || {
        host.sent()
            .into_iter()
            .filter(|(m, p)| m == METHOD_GAME_PROPERTIES && p["id"] == id)
            .count()
    };
    assert_eq!(queries(), 0);
    rt.update(|s, _| s.toggle_pick_game(id, false));
    for (step, busy) in [(10.0, true), (20.0, true), (30.0, true), (40.0, false)] {
        rt.update(|s, tx| {
            assert!(s.removal_target(&s.games[0]).unwrap().busy);
            s.tick_game_page_timers(step, tx);
            s.tick_game_page_timers(step + 0.1, tx);
            s.bulk_uninstall_picked(tx);
            assert!(!s.is_confirm_armed("select-bar-uninstall"));
        });
        assert_eq!(queries(), 1);
        host.receive(&mut rt);
        assert_eq!(
            rt.state.removal_target(&rt.state.games[0]).unwrap().busy,
            busy
        );
        assert_eq!(rt.state.props_launch_opts.text, "--other");
        assert!(rt.state.game_page.props_load_error.is_none());
    }
    rt.update(|s, tx| {
        s.tick_game_page_timers(60.0, tx);
        s.bulk_uninstall_picked(tx);
        assert!(s.is_confirm_armed("select-bar-uninstall"));
    });
    assert_eq!(queries(), 0);
}

#[test]
fn a_move_accepted_after_leaving_the_page_still_reserves_its_exact_source() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
        exo_rpc::METHOD_GAME_PROPERTIES_SET => Some(Ok(serde_json::json!({
            "ok": true, "properties": {"ok": true, "moving": {"done": 1, "total": 12}}
        }))),
        _ => None,
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, _| {
        s.set_game_property_ex("steam:730", "folder", "1", None, "folder");
        s.selected_game_id = None;
        s.game_page.clear_for_game("", "");
        s.enter_select_mode();
        s.toggle_pick_game("steam:730", false);
    });
    host.receive(&mut rt);
    rt.update(|s, tx| {
        assert!(s.game_page.busy_property("steam:730").is_none());
        assert!(s.removal_target(&s.games[0]).unwrap().busy);
        s.bulk_uninstall_picked(tx);
        assert!(!s.is_confirm_armed("select-bar-uninstall"));
    });
    assert_eq!(removal_count(&host), 0);
}

#[test]
fn a_partial_failure_stays_with_the_failed_game_across_library_refreshes() {
    let host = crate::host_recorder::RecordingHost::responding(|method, args| {
        (method == exo_rpc::METHOD_GAME_UNINSTALL)
            .then(|| Ok(serde_json::json!({"ok": args["id"] == "steam:731"})))
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, tx| {
        let mut second = s.games[0].clone();
        second.id = "steam:731".into();
        second.title = "Other game".into();
        s.games.push(second);
        s.bump_library_revision();
        s.enter_select_mode();
        s.toggle_pick_game("steam:730", false);
        s.toggle_pick_game("steam:731", false);
        s.bulk_uninstall_picked(tx);
        s.bulk_uninstall_picked(tx);
    });
    host.receive(&mut rt);
    assert_eq!(removal_count(&host), 2);
    let failed = rt.state.games[0].clone();
    let mut removed = rt
        .state
        .games
        .iter()
        .find(|game| game.id == "steam:731")
        .unwrap()
        .clone();
    let mut replacement = removed.clone();
    replacement.installed = false;
    replacement.canonical_title_key = Some("alternate".into());
    replacement.variants = ["steam:731", "epic:731"]
        .map(|id| exo_rpc::GameVariant {
            id: id.into(),
            store: id.split_once(':').unwrap().0.into(),
            installed: id == "epic:731",
            ..Default::default()
        })
        .into();
    rt.update(|s, _| {
        s.settings
            .preferred_game_sources
            .insert("alternate".into(), "epic:731".into());
        s.apply_library(exo_rpc::LibraryPayload {
            games: vec![replacement, failed.clone()],
            ..Default::default()
        });
        let cards = s.picked_visible_games().0;
        assert_eq!(cards.len(), 2);
        assert_eq!(s.removal_target(&s.games[0]).unwrap().id, "epic:731");
        assert_eq!(
            s.removal_answer(&cards).unwrap().words(),
            "Couldn't uninstall"
        );
        s.toggle_pick_game("steam:730", false);
        assert!(s.removal_answer(&s.picked_visible_games().0).is_none());
        s.toggle_pick_game("steam:730", false);
    });
    for refreshed in [
        vec![removed.clone(), failed.clone()],
        {
            removed.installed = false;
            vec![removed, failed.clone()]
        },
        vec![failed],
    ] {
        rt.update(|s, _| {
            s.apply_library(exo_rpc::LibraryPayload {
                games: refreshed,
                ..Default::default()
            });
        });
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|t| t == "Couldn't uninstall"));
    }
    rt.try_click("select-bar-uninstall").unwrap();
    settle(&mut rt);
    assert_eq!(removal_count(&host), 0);
    assert!(texts(&rt).iter().any(|t| t.starts_with("Uninstall 1 game")));
    rt.try_click("select-bar-uninstall").unwrap();
    host.receive(&mut rt);
    assert_eq!(removal_ids(&host), ["steam:730"]);
}

#[test]
fn an_acknowledged_move_survives_incomplete_properties_and_an_early_idle_snapshot() {
    let mut reads = 0;
    let host = crate::host_recorder::RecordingHost::responding(move |method, _| match method {
        exo_rpc::METHOD_GAME_PROPERTIES_SET => Some(Ok(serde_json::json!({
            "ok": true, "message": "Steam is moving the game.",
            "properties": {"ok": true, "store": "steam", "moveChecked": true}
        }))),
        exo_rpc::METHOD_GAME_PROPERTIES => {
            reads += 1;
            Some(Ok(serde_json::json!({
                "ok": true, "store": "steam", "moveChecked": reads >= 2,
                "folder": "1", "moving": null
            })))
        }
        _ => None,
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    let id = "steam:730";
    rt.update(|s, _| s.set_game_property_ex(id, "folder", "1", None, "folder"));
    host.receive(&mut rt);
    for _ in 0..2 {
        assert!(rt.state.game_page.move_poll_due.is_some());
        assert!(rt.state.removal_target(&rt.state.games[0]).unwrap().busy);
        rt.update(|s, _| {
            s.uninstall_game_page(id);
            s.repair_game_props(id);
            s.set_game_property_ex(id, "folder", "0", None, "folder");
            s.reload_game_properties();
        });
        host.receive(&mut rt);
    }
    assert!(rt.state.game_page.move_poll_due.is_none());
    assert!(!rt.state.removal_target(&rt.state.games[0]).unwrap().busy);
    let methods: Vec<_> = host
        .sent()
        .into_iter()
        .filter_map(|(method, _)| method.starts_with("game.").then_some(method))
        .collect();
    assert_eq!(
        methods,
        [
            exo_rpc::METHOD_GAME_PROPERTIES_SET,
            exo_rpc::METHOD_GAME_PROPERTIES,
            exo_rpc::METHOD_GAME_PROPERTIES,
        ]
    );
}

#[test]
fn disconnect_after_request_rechecks_the_move_before_allowing_removal() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == exo_rpc::METHOD_GAME_PROPERTIES_SET)
            .then(|| Ok(serde_json::json!({"ok": false, "message": "Old host."})))
    });
    let mut checks = 0;
    let fresh = crate::host_recorder::RecordingHost::responding(move |method, _| {
        if method != exo_rpc::METHOD_GAME_PROPERTIES {
            return None;
        }
        checks += 1;
        Some(Ok(match checks {
            1 => serde_json::json!({"ok": true, "store": "steam"}),
            _ => serde_json::json!({"ok": true, "store": "steam", "moveChecked": true}),
        }))
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    let id = "steam:730";
    rt.update(|s, _| {
        s.set_game_property_ex(id, "folder", "1", None, "folder");
        s.host_disconnected("closed".into());
        s.rpc_generation += 1;
        fresh.attach(s);
        s.selected_game_id = None;
        s.game_page.clear_for_game("", "");
        s.enter_select_mode();
        s.toggle_pick_game(id, false);
    });
    host.receive(&mut rt);
    for now in [10.0, 20.0] {
        rt.update(|s, tx| {
            assert!(s.removal_target(&s.games[0]).unwrap().busy);
            s.bulk_uninstall_picked(tx);
            assert!(!s.is_confirm_armed("select-bar-uninstall"));
            s.tick_game_page_timers(now, tx);
        });
        fresh.receive(&mut rt);
    }
    assert!(!rt.state.removal_target(&rt.state.games[0]).unwrap().busy);
    assert_eq!(removal_count(&fresh), 0);
}

#[test]
fn an_unconfirmed_move_retries_without_leaving_a_false_failure_after_completion() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
        exo_rpc::METHOD_GAME_PROPERTIES_SET => Some(Ok(serde_json::json!({
            "ok": false, "pending": true, "message": "Waiting for Steam to confirm the move."
        }))),
        exo_rpc::METHOD_GAME_PROPERTIES => Some(Ok(serde_json::json!({
            "ok": true, "store": "steam", "moveChecked": true, "folder": "1"
        }))),
        _ => None,
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, _| s.set_game_property_ex("steam:730", "folder", "1", None, "folder"));
    host.receive(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("gp-move-retry"));
    settle(&mut rt);
    assert!(rt.state.game_page.move_in_progress("steam:730"));
    assert!(texts(&rt).iter().any(|t| t == "Checking the move"));
    rt.try_click("gp-move-retry").unwrap();
    host.receive(&mut rt);
    assert!(!rt.state.game_page.move_in_progress("steam:730"));
    assert!(!rt.state.game_page.props_notes.contains_key("folder"));
    rt.update(|s, _| s.game_page.clear_for_game("steam:730", "steam"));
    assert!(!rt.state.game_page.props_notes.contains_key("folder"));
}

#[test]
fn disjoint_removals_keep_independent_feedback_when_the_first_finishes_last() {
    for retry in [false, true] {
        let host = crate::host_recorder::RecordingHost::responding(|method, params| {
            (method == exo_rpc::METHOD_GAME_UNINSTALL).then(|| {
                Ok(serde_json::json!({
                    "ok": params["id"] == "steam:730",
                    "message": "Other game needs attention."
                }))
            })
        });
        let mut rt = store_options("steam", (1920, 1080));
        host.attach(&mut rt.state);
        rt.update(|s, tx| {
            let mut second = s.games[0].clone();
            second.id = "steam:731".into();
            second.title = "Other game".into();
            s.games.push(second);
            s.bump_library_revision();
            s.enter_select_mode();
            s.toggle_pick_game("steam:730", false);
            s.bulk_uninstall_picked(tx);
            s.bulk_uninstall_picked(tx);
        });
        let first = host.take_replies();
        rt.update(|s, tx| {
            s.clear_picked();
            s.toggle_pick_game("steam:731", false);
            s.bulk_uninstall_picked(tx);
            s.bulk_uninstall_picked(tx);
            assert_eq!(s.game_page.pending_tasks.len(), 2);
        });
        let second = host.take_replies();
        assert_eq!(removal_ids(&host), ["steam:730", "steam:731"]);
        rt.update(|s, tx| {
            let reason = |s: &AppState| {
                s.removal_answer(&s.picked_visible_games().0)
                    .and_then(|answer| answer.reason())
                    .map(str::to_owned)
            };
            second(s);
            s.tick_ui(1.0, tx);
            assert_eq!(reason(s).as_deref(), Some("Other game needs attention."));
            first(s);
            s.tick_ui(4.0, tx);
            assert_eq!(reason(s).as_deref(), Some("Other game needs attention."));
            s.toggle_pick_game("steam:730", false);
            assert_eq!(reason(s).as_deref(), Some("Other game needs attention."));
            s.toggle_pick_game("steam:731", false);
            let picked = s.picked_visible_games().0;
            assert_eq!(s.removal_answer(&picked).unwrap().words(), "Uninstalled");
            if retry {
                s.bulk_uninstall_picked(tx);
                assert!(s.removal_answer(&s.picked_visible_games().0).is_none());
            }
            s.clear_picked();
            s.toggle_pick_game("steam:731", false);
            assert_eq!(reason(s).as_deref(), Some("Other game needs attention."));
            s.tick_ui(5.2, tx);
            assert!(s.removal_answer(&s.picked_visible_games().0).is_none());
            s.clear_picked();
            s.toggle_pick_game("steam:730", false);
            assert_eq!(
                s.removal_answer(&s.picked_visible_games().0).is_some(),
                !retry
            );
            s.tick_ui(6.0, tx);
            assert!(s.removal_answer(&s.picked_visible_games().0).is_none());
        });
    }
}

#[test]
fn the_first_visible_failure_explains_which_selected_copy_needs_attention() {
    let host = crate::host_recorder::RecordingHost::responding(|method, params| {
        (method == exo_rpc::METHOD_GAME_UNINSTALL)
            .then(|| Ok(serde_json::json!({"ok": false, "message": params["id"]})))
    });
    let mut rt = store_options("steam", (1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, tx| {
        s.sort = crate::state::LibrarySort::Title;
        s.games[0].title = "Amber".into();
        let mut other = s.games[0].clone();
        other.id = "steam:731".into();
        other.title = "Birch".into();
        s.games.push(other);
        s.bump_library_revision();
        s.enter_select_mode();
        s.toggle_pick_game("steam:730", false);
        s.toggle_pick_game("steam:731", false);
        s.bulk_uninstall_picked(tx);
        s.bulk_uninstall_picked(tx);
    });
    host.receive(&mut rt);
    rt.update(|s, _| {
        for (title, expected) in [("Amber", "steam:730"), ("Cedar", "steam:731")] {
            s.games[0].title = title.into();
            s.bump_library_revision();
            let picked = s.picked_visible_games().0;
            assert_eq!(picked[0].id, expected);
            assert_eq!(s.removal_answer(&picked).unwrap().reason(), Some(expected));
        }
    });
}

#[test]
fn steam_move_progress_stays_visible_without_a_destination_picker() {
    let mut rt = store_options("steam", (1920, 1080));
    rt.update(|s, _| {
        let mut props = demo_game_properties();
        props.store = "steam".into();
        props.folder = None;
        props.folder_choices.clear();
        props.moving = Some(exo_rpc::game_types::MovingProgress { done: 6, total: 12 });
        s.show_game_properties("steam:730", props);
    });
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|t| t == "Moving · 50%"));
    assert!(
        rt.elements()
            .iter()
            .all(|el| el.exiting || el.key.as_deref() != Some("gp-folder-select"))
    );
    assert!(rt.state.removal_target(&rt.state.games[0]).unwrap().busy);
}

#[test]
fn existing_move_and_rejected_move_keep_their_distinct_messages_and_guards() {
    for pending in [true, false] {
        let message = if pending {
            "Steam is already moving this game."
        } else {
            "Wait for repair, then try again."
        };
        let host = crate::host_recorder::RecordingHost::responding(move |method, _| match method {
            exo_rpc::METHOD_GAME_PROPERTIES_SET => Some(Ok(serde_json::json!({
                "ok": false, "pending": pending, "message": message,
            }))),
            exo_rpc::METHOD_GAME_PROPERTIES => Some(Ok(serde_json::json!({
                "ok": true, "store": "steam", "moveChecked": true,
            }))),
            _ => None,
        });
        let mut rt = store_options("steam", (1920, 1080));
        host.attach(&mut rt.state);
        rt.update(|s, _| s.set_game_property_ex("steam:730", "folder", "1", None, "folder"));
        host.receive(&mut rt);
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|t| t == message));
        let note = &rt.state.game_page.props_notes["folder"];
        assert_eq!(note.bad, !pending);
        assert_eq!(
            rt.state.removal_target(&rt.state.games[0]).unwrap().busy,
            pending
        );
        if pending {
            rt.update(|s, _| {
                s.uninstall_game_page("steam:730");
                s.repair_game_props("steam:730");
                s.reload_game_properties();
            });
            host.receive(&mut rt);
            assert!(!rt.state.removal_target(&rt.state.games[0]).unwrap().busy);
            assert!(!rt.state.game_page.props_notes.contains_key("folder"));
            assert!(host.sent().iter().all(|(method, _)| !matches!(
                method.as_str(),
                exo_rpc::METHOD_GAME_UNINSTALL | exo_rpc::METHOD_GAME_REPAIR
            )));
        }
    }
}

fn choose_move_drive(rt: &mut Runtime<AppState>, value: &str) {
    rt.update(|_, tx| tx.scroll_into_view("gp-folder-select"));
    settle(rt);
    rt.try_click("gp-folder-select").unwrap();
    settle(rt);
    rt.try_click(&format!("dd-game-folder-opt-{value}"))
        .unwrap();
    settle(rt);
}

fn move_picker(size: (u32, u32)) -> Runtime<AppState> {
    let mut rt = store_options("steam", size);
    rt.update(|s, _| {
        let props = s.game_props.as_mut().unwrap();
        props.folder = Some("A".repeat(64));
        props.folder_choices[0].value = "A".repeat(64);
        props.folder_choices[0].label = "C:".into();
        props.folder_choices[1].value = "B".repeat(64);
        props.folder_choices[1].label = "D: (2)".into();
        props.move_checked = true;
    });
    settle(&mut rt);
    rt
}

#[test]
fn move_confirmation_names_the_destination_and_cancel_sends_nothing() {
    let value = "B".repeat(64);
    for size in [(1280, 720), (1920, 1080)] {
        let mut rt = move_picker(size);
        let host = removal_host();
        host.attach(&mut rt.state);
        choose_move_drive(&mut rt, &value);
        assert_eq!(
            rt.state.game_page.pending_choice.as_ref().unwrap().value,
            value
        );
        let shown = texts(&rt);
        assert!(
            shown.iter().any(|t| t == "Move to D: (2)"),
            "{size:?}: {shown:?}"
        );
        assert!(shown.iter().any(|t| t == "Cancel"));
        assert!(!shown.iter().any(|t| t.contains(&value)));
        let confirm = rect(&rt, "gp-confirm-folder");
        let cancel = rect(&rt, "gp-folder-select");
        assert!(confirm[0] + confirm[2] <= cancel[0] + 0.5);
        assert!(cancel[0] + cancel[2] <= size.0 as f32 + 0.5);
        rt.try_click("gp-folder-select").unwrap();
        settle(&mut rt);
        assert!(rt.state.game_page.pending_choice.is_none());
        assert!(rt.state.open_dropdown.is_none());
        assert!(
            host.sent()
                .iter()
                .all(|(m, _)| m != exo_rpc::METHOD_GAME_PROPERTIES_SET)
        );
        choose_move_drive(&mut rt, &value);
        rt.try_click("gp-confirm-folder").unwrap();
        settle(&mut rt);
        let writes = host
            .sent()
            .into_iter()
            .filter(|(m, _)| m == exo_rpc::METHOD_GAME_PROPERTIES_SET)
            .map(|(_, params)| params)
            .collect::<Vec<_>>();
        assert_eq!(
            writes,
            [serde_json::json!({"id":"steam:730","key":"folder","value":value})]
        );
    }
}

#[test]
fn a_new_steam_folder_table_disarms_a_move_even_when_the_drive_label_is_unchanged() {
    let mut rt = move_picker((1920, 1080));
    let host = removal_host();
    host.attach(&mut rt.state);
    choose_move_drive(&mut rt, &"B".repeat(64));
    rt.update(|s, _| {
        let mut props = s.game_props.clone().unwrap();
        props.folder_choices[1].detail = Some("639 GB free".into());
        s.show_game_properties("steam:730", props.clone());
        assert!(s.game_page.pending_choice.is_some());
        props.folder_choices[1].value = "C".repeat(64);
        s.show_game_properties("steam:730", props);
        assert!(s.game_page.pending_choice.is_none());
    });
    settle(&mut rt);
    assert!(
        texts(&rt)
            .iter()
            .any(|t| t.contains("Choose a drive again"))
    );
    assert!(
        rt.elements()
            .iter()
            .all(|el| el.exiting || el.key.as_deref() != Some("gp-confirm-folder"))
    );
    rt.update(|_, tx| tx.scroll_into_view("gp-folder-select"));
    settle(&mut rt);
    rt.try_click("gp-folder-select").unwrap();
    settle(&mut rt);
    assert_eq!(
        rt.state.open_dropdown,
        Some(crate::state::OpenDropdown::GameFolder)
    );
    rt.update(|s, _| {
        let mut props = s.game_props.clone().unwrap();
        props.folder_choices.clear();
        props.folder = None;
        s.show_game_properties("steam:730", props);
    });
    settle(&mut rt);
    assert!(rt.state.open_dropdown.is_none());
    assert!(
        host.sent()
            .iter()
            .all(|(m, _)| m != exo_rpc::METHOD_GAME_PROPERTIES_SET)
    );
}

#[test]
fn a_refused_move_refreshes_its_choices_and_keeps_a_visible_retry_when_none_remain() {
    let mut reads = 0;
    let host = crate::host_recorder::RecordingHost::responding(move |method, _| match method {
        exo_rpc::METHOD_GAME_PROPERTIES_SET => Some(Ok(serde_json::json!({
            "ok": false, "message": "The drive is no longer available."
        }))),
        exo_rpc::METHOD_GAME_PROPERTIES => {
            reads += 1;
            Some(Ok(if reads == 1 {
                serde_json::json!({"ok":true, "store":"steam", "moveChecked":true})
            } else {
                serde_json::json!({"ok":true, "store":"steam", "moveChecked":true,
                "folder":"home", "folderChoices":[
                    {"label":"C:", "value":"home"}, {"label":"E:", "value":"second"}
                ]})
            }))
        }
        _ => None,
    });
    let mut rt = move_picker((1920, 1080));
    host.attach(&mut rt.state);
    rt.update(|s, _| {
        s.set_game_property_ex("steam:730", "folder", &"B".repeat(64), None, "folder")
    });
    host.receive(&mut rt);
    assert!(
        host.sent()
            .iter()
            .any(|(m, _)| m == exo_rpc::METHOD_GAME_PROPERTIES)
    );
    host.receive(&mut rt);
    rt.update(|_, tx| tx.scroll_into_view("gp-refresh-folders"));
    settle(&mut rt);
    assert!(
        texts(&rt)
            .iter()
            .any(|t| t == "The drive is no longer available.")
    );
    assert!(!rt.state.removal_target(&rt.state.games[0]).unwrap().busy);
    rt.try_click("gp-refresh-folders").unwrap();
    host.receive(&mut rt);
    settle(&mut rt);
    assert!(rt.presented("gp-folder-select").is_some());
    assert_eq!(
        rt.state.game_page.props_notes["folder"].text,
        "The drive is no longer available."
    );
    assert!(
        rt.elements()
            .iter()
            .all(|el| el.exiting || el.key.as_deref() != Some("gp-refresh-folders"))
    );
    assert!(
        host.sent()
            .iter()
            .all(|(m, _)| m != exo_rpc::METHOD_GAME_PROPERTIES_SET)
    );
}

#[test]
fn an_open_move_picker_recovers_when_steam_loses_the_drives() {
    let mut rt = move_picker((1920, 1080));
    let available = rt.state.game_props.clone().unwrap();
    rt.update(|_, tx| tx.scroll_into_view("gp-folder-select"));
    settle(&mut rt);
    rt.try_click("gp-folder-select").unwrap();
    settle(&mut rt);
    rt.update(|s, _| {
        assert!(s.game_page.pending_choice.is_none());
        assert!(!s.game_page.props_notes.contains_key("folder"));
        assert_eq!(
            s.open_dropdown,
            Some(crate::state::OpenDropdown::GameFolder)
        );
        let mut props = s.game_props.clone().unwrap();
        props.folder_choices.clear();
        props.folder = None;
        s.show_game_properties("steam:730", props);
    });
    settle(&mut rt);
    assert!(rt.state.open_dropdown.is_none());
    assert!(rt.presented("gp-refresh-folders").is_some());
    assert!(texts(&rt).iter().any(|t| t.contains("available drives")));
    rt.update(move |s, _| s.show_game_properties("steam:730", available.clone()));
    settle(&mut rt);
    assert!(rt.presented("gp-folder-select").is_some());
    assert!(!rt.state.game_page.props_notes.contains_key("folder"));
}

#[test]
fn a_running_or_transferring_game_cannot_start_a_prepared_move() {
    for change in ["running", "can_stop", "transfer"] {
        let mut rt = move_picker((1920, 1080));
        let host = removal_host();
        host.attach(&mut rt.state);
        choose_move_drive(&mut rt, &"B".repeat(64));
        rt.update(|s, _| {
            if change == "transfer" {
                s.install_progress = Some(active_transfer());
            } else {
                s.apply_game_run_state(exo_rpc::GameRunStateEvent {
                    id: "steam:730".into(),
                    is_running: change == "running",
                    can_stop: change == "can_stop",
                });
            }
            assert!(!s.game_props.as_ref().unwrap().running);
        });
        settle(&mut rt);
        let key = "gp-confirm-folder";
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.disabled),
            "{change}"
        );
        let _ = rt.try_click(key);
        settle(&mut rt);
        let trigger = "gp-folder-select";
        rt.update(|_, tx| tx.focus(trigger, true));
        settle(&mut rt);
        assert_eq!(rt.presented_focus_key(), Some(trigger), "{change}");
        rt.key(Key::Enter.into());
        settle(&mut rt);
        assert!(rt.state.game_page.pending_choice.is_none(), "{change}");
        assert_ne!(rt.presented_focus_key(), Some(trigger), "{change}");
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.key.as_deref() == Some(trigger) && e.disabled),
            "{change}"
        );
        assert!(
            host.sent()
                .iter()
                .all(|(m, _)| m != exo_rpc::METHOD_GAME_PROPERTIES_SET)
        );
    }
}

#[test]
fn the_move_menu_returns_focus_to_cancel_before_keyboard_or_controller_confirmation() {
    use crate::gamepad::GamepadAction;
    for keyboard in [true, false] {
        let mut rt = move_picker((1920, 1080));
        let host = removal_host();
        host.attach(&mut rt.state);
        let step = |rt: &mut Runtime<AppState>, action| {
            if keyboard {
                let key = match action {
                    GamepadAction::Confirm => Key::Enter,
                    GamepadAction::Left => Key::Left,
                    GamepadAction::Down => Key::Down,
                    _ => unreachable!(),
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
        let trigger = "gp-folder-select";
        rt.update(|_, tx| {
            tx.scroll_into_view(trigger);
            tx.focus(trigger, true);
        });
        settle(&mut rt);
        for cancel in [true, false] {
            assert_eq!(
                rt.presented_focus_key(),
                Some(trigger),
                "keyboard={keyboard}, cancel={cancel}, opening the picker"
            );
            step(&mut rt, GamepadAction::Confirm);
            let target = format!("dd-game-folder-opt-{}", "B".repeat(64));
            let selected = format!("dd-game-folder-opt-{}", "A".repeat(64));
            assert_eq!(
                rt.presented_focus_key(),
                Some(selected.as_str()),
                "keyboard={keyboard}, cancel={cancel}, initial focus"
            );
            step(&mut rt, GamepadAction::Down);
            assert_eq!(
                rt.presented_focus_key(),
                Some(target.as_str()),
                "keyboard={keyboard}, cancel={cancel}, after Down"
            );
            step(&mut rt, GamepadAction::Confirm);
            assert_eq!(rt.presented_focus_key(), Some(trigger));
            assert!(rt.state.game_page.pending_choice.is_some());
            if keyboard {
                rt.repeat_key(Key::Enter.into());
                settle(&mut rt);
                assert!(rt.state.game_page.pending_choice.is_some());
                assert_eq!(rt.presented_focus_key(), Some(trigger));
            }
            if !cancel {
                step(&mut rt, GamepadAction::Left);
                assert_eq!(rt.presented_focus_key(), Some("gp-confirm-folder"));
            }
            step(&mut rt, GamepadAction::Confirm);
            assert!(
                rt.state.game_page.pending_choice.is_none(),
                "keyboard={keyboard}, cancel={cancel}, focus={:?}, menu={:?}, eligible={}, busy={:?}",
                rt.presented_focus_key(),
                rt.state.open_dropdown,
                rt.state.can_move_files("steam:730"),
                rt.state.game_page.busy_property("steam:730")
            );
            let count = host
                .sent()
                .iter()
                .filter(|(m, _)| m == exo_rpc::METHOD_GAME_PROPERTIES_SET)
                .count();
            assert_eq!(count, usize::from(!cancel));
            if cancel {
                assert_eq!(
                    rt.presented_focus_key(),
                    Some(trigger),
                    "keyboard={keyboard}, cancelled the move"
                );
            }
        }
        assert!(texts(&rt).iter().any(|t| t == "Starting…"));
        assert!(
            rt.elements()
                .iter()
                .any(|el| !el.exiting && el.key.as_deref() == Some(trigger) && el.disabled)
        );
        assert_ne!(rt.presented_focus_key(), Some("gp-confirm-folder"));
    }
}

#[test]
fn removal_sizes_follow_the_chosen_copy_and_say_when_a_measurement_is_partial() {
    let mut s = AppState::default();
    let mut card = exo_rpc::Game {
        id: "steam:740".into(),
        title: "Two Copies".into(),
        store: "steam".into(),
        installed: true,
        size_bytes: Some(30 << 30),
        canonical_title_key: Some("two copies".into()),
        ..Default::default()
    };
    card.variants = vec![
        exo_rpc::GameVariant {
            id: "steam:740".into(),
            store: "steam".into(),
            installed: true,
            size_bytes: Some(30 << 30),
            ..Default::default()
        },
        exo_rpc::GameVariant {
            id: "epic:740".into(),
            store: "epic".into(),
            installed: true,
            size_bytes: Some(12 << 30),
            size_approximate: true,
            ..Default::default()
        },
    ];
    s.apply_library(exo_rpc::LibraryPayload {
        games: vec![card],
        ..Default::default()
    });
    s.settings
        .preferred_game_sources
        .insert("two copies".into(), "epic:740".into());
    let target = s.removal_target(&s.games[0]).unwrap();
    assert_eq!(target.id, "epic:740");
    assert_eq!((target.bytes, target.approximate), (Some(12 << 30), true));
    assert_eq!(
        crate::select_bar::removal_question(&[target], 1, false),
        "Uninstall 1 game and free at least 12 GB?"
    );
    assert_eq!(
        crate::game_actions::format_game_size(12 << 30, true),
        "12 GB+"
    );
    assert_eq!(
        crate::game_actions::format_game_size(3 << 29, false),
        "1.5 GB"
    );
}
