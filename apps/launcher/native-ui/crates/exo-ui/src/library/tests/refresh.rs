use super::*;

#[test]
fn a_prioritized_reply_cannot_be_reversed_by_an_older_event() {
    let mut s = AppState::for_host_pipe();
    let library = |sequence, id| {
        serde_json::from_value::<exo_rpc::LibraryPayload>(serde_json::json!({
            "sequence": sequence, "games": [{"id":id, "title":id, "store":"steam"}],
            "recent": [id], "queuedGameIds":[id], "stores":[{"store":id}]
        }))
        .unwrap()
    };
    s.apply_library(library(12, "new"));
    let revision = s.library_revision;
    for sequence in [11, 12, 0] {
        assert!(!s.apply_host_event(exo_rpc::HostEvent::LibraryUpdated(library(sequence, "old"))));
        assert_eq!(s.games[0].id, "new");
        assert_eq!(s.recent_ids, ["new"]);
        assert_eq!(s.lib.store_status[0].store, "new");
        assert_eq!(s.install_queue.as_ref().unwrap().queued_game_ids, ["new"]);
        assert_eq!(s.library_revision, revision);
    }
    assert!(s.apply_host_event(exo_rpc::HostEvent::LibraryUpdated(library(13, "next"))));
    assert_eq!(s.games[0].id, "next");
}

#[cfg(windows)]
#[test]
fn a_late_refresh_cannot_modify_a_new_host_or_clear_a_newer_failure() {
    use crate::host_recorder::RecordingHost;
    use serde_json::json;
    for error in [true, false] {
        let host = RecordingHost::responding(move |method, _| {
            (method == "library.refresh").then(|| {
                if error {
                    Err("Lost first host".into())
                } else {
                    Ok(json!({"sequence":42, "games":[{"id":"steam:1","title":"Old"}]}))
                }
            })
        });
        let mut s = AppState::for_host_pipe();
        host.attach(&mut s);
        s.rpc_generation = 1;
        s.apply_library(serde_json::from_value(json!({"sequence":40})).unwrap());
        s.refresh_library();
        let late = host.take_replies();
        s.host_disconnected("lost pipe".into());
        let next = RecordingHost::start();
        next.attach(&mut s);
        let client = s.rpc.clone().unwrap();
        let boot = serde_json::from_value::<exo_rpc::ShellBootstrap>(json!({
            "ok":true, "settings":{"onboardingComplete":true},
            "library":{"sequence":1, "games":[{"id":"steam:2","title":"New"}]}
        }))
        .unwrap();
        s.adopt_connected_state(client, boot, 2);
        s.refreshing = true;
        s.lib.refresh_error = Some("Current warning".into());
        late(&mut s);
        assert_eq!(s.games[0].id, "steam:2");
        assert!(s.refreshing);
        assert_eq!(s.lib.refresh_error.as_deref(), Some("Current warning"));
    }
}

#[cfg(windows)]
#[test]
fn an_overlapping_refresh_keeps_new_data_and_the_successor_failure() {
    use serde_json::json;
    for fail_first in [false, true] {
        let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
            "library.refresh" => Some(Ok(
                json!({"sequence":11, "games":[{"id":"steam:7","title":"New"}],
                "stores":[{"store":"steam","checkCode":"checked"}]}),
            )),
            "library.refreshAll" => Some(Err("Successor failed".into())),
            _ => None,
        });
        let mut s = AppState::with_demo_games();
        host.attach(&mut s);
        s.refresh_library();
        let original = host.take_replies();
        s.refresh_library_all();
        let fail = host.take_replies();
        if fail_first {
            fail(&mut s);
            original(&mut s);
        } else {
            original(&mut s);
            assert!(s.lib.refresh_all_active && s.refreshing);
            fail(&mut s);
        }
        assert!(
            s.lib
                .refresh_error
                .as_deref()
                .unwrap()
                .contains("Successor failed")
        );
        assert_eq!(s.games[0].id, "steam:7");
        assert!(!s.refreshing && !s.lib.refresh_all_active);
        assert!(s.answers.get("library-refresh").is_some());
    }
}

#[cfg(windows)]
#[test]
fn game_rows_and_store_check_times_advance_independently() {
    use serde_json::json;
    for failure in [true, false] {
        let host = crate::host_recorder::RecordingHost::responding(move |method, _| {
            Some(Ok(match method {
                "library.refreshAll" => json!({"ok":true, "stores":[{
                    "store":"epic", "displayName":"Epic Games",
                    "checkCode":if failure {"scan_failed"} else {"checked"},
                    "checkedAtUtc":"2026-01-01T00:03:00.1234567+00:00"
                }]}),
                "library.get" => {
                    json!({"sequence": 4, "games":[{"id":"steam:7","title":"Latest"}]})
                }
                _ => return None,
            }))
        });
        let mut s = AppState::with_demo_games();
        host.attach(&mut s);
        s.refresh_library_all();
        host.take_replies()(&mut s);
        let finish = host.take_replies();
        let delayed = |seq| {
            let payload = json!({
                "sequence":seq, "games":[{"id":"steam:7","title":"Changed art","artRevision":seq}],
                "stores":[{"store":"epic","displayName":"Epic Games",
                    "checkedAtUtc":"2026-01-01T00:03:00.1231234+00:00",
                    "checkCode":if failure {"checked"} else {"scan_failed"}}]
            });
            exo_rpc::HostEvent::LibraryUpdated(serde_json::from_value(payload).unwrap())
        };
        s.apply_host_event(delayed(3));
        assert_eq!(s.games[0].art_revision, Some(3));
        finish(&mut s);
        assert_eq!(s.games[0].title, "Latest");
        assert_eq!(s.lib.store_warning.is_some(), failure);
        s.apply_host_event(delayed(5));
        assert_eq!(s.games[0].art_revision, Some(5));
        assert_eq!(s.answers.get("library-refresh").is_some(), failure);
        assert_eq!(s.lib.store_warning.is_some(), failure);
    }
}

#[cfg(windows)]
#[test]
fn a_success_without_store_data_reports_the_last_check_received_during_the_scan() {
    use serde_json::json;
    for (full, after_reply) in [(false, false), (true, false), (true, true)] {
        let host = crate::host_recorder::RecordingHost::responding(|method, _| {
            Some(Ok(match method {
                "library.refreshAll" => json!({"ok":true, "stores":[{
                    "store":"epic", "displayName":"Epic Games", "checkCode":"scan_failed",
                    "checkedAtUtc":"2026-01-01T00:02:00Z"
                }]}),
                "library.refresh" | "library.get" => json!({
                    "sequence": 3, "games":[{"id":"steam:7","title":"Newest"}], "stores":[]
                }),
                _ => return None,
            }))
        });
        let mut s = AppState::with_demo_games();
        host.attach(&mut s);
        let check = |seq, code, at| {
            let payload = json!({
                "sequence":seq, "games":[{"id":"steam:7","title":"Old"}],
                "stores":[{"store":"epic","displayName":"Epic Games","checkCode":code,"checkedAtUtc":at}]
            });
            exo_rpc::HostEvent::LibraryUpdated(serde_json::from_value(payload).unwrap())
        };
        s.refreshing = false;
        s.apply_host_event(check(1, "scan_failed", "2026-01-01T00:01:00Z"));
        assert!(s.lib.store_warning.is_some());
        if full {
            s.refresh_library_all();
        } else {
            s.refresh_library();
        }
        let reply = host.take_replies();
        let recovery = check(2, "checked", "2026-01-01T00:03:00Z");
        if full && after_reply {
            reply(&mut s);
            s.apply_host_event(recovery);
        } else {
            s.apply_host_event(recovery);
            assert!(s.refreshing);
            reply(&mut s);
        }
        if full {
            host.take_replies()(&mut s);
        }
        assert_eq!(s.games[0].title, "Newest");
        assert_eq!(s.lib.store_status[0].check_code.as_deref(), Some("checked"));
        assert!(s.lib.store_warning.is_none());
        assert!(s.answers.get("library-refresh").is_none());
        assert!(crate::library::library_refresh_status(&s).is_none());
    }
}

#[cfg(windows)]
#[test]
fn a_slow_check_does_not_reuse_the_previous_scan_warning_or_erase_a_current_one() {
    use serde_json::json;
    for early in [false, true] {
        let host = crate::host_recorder::RecordingHost::responding(|method, _| {
            Some(Ok(match method {
                "library.refreshAll" => json!({"ok":true, "storeChecksAfter":6, "stores":[]}),
                "library.get" => json!({"sequence":4, "games":[], "stores":[]}),
                _ => return None,
            }))
        });
        let mut s = AppState::with_demo_games();
        host.attach(&mut s);
        s.refreshing = false;
        let check =
            |seq, generation, code| {
                exo_rpc::HostEvent::LibraryUpdated(serde_json::from_value(json!({
                "sequence":seq, "games":[], "stores":[{"store":"steam","displayName":"Steam",
                    "checkSequence":generation,"checkCode":code}]
            })).unwrap())
            };
        s.apply_host_event(check(1, 4, "scan_failed"));
        assert!(s.lib.store_warning.is_some());
        s.refresh_library_all();
        let refreshed = host.take_replies();
        s.apply_host_event(check(2, 5, "scan_failed"));
        if early {
            s.apply_host_event(check(3, 7, "scan_failed"));
        }
        refreshed(&mut s);
        host.take_replies()(&mut s);
        assert!(!s.refreshing);
        assert_eq!(s.lib.store_warning.is_some(), early);
        assert_eq!(s.answers.get("library-refresh").is_some(), early);
        s.apply_host_event(check(5, 5, "scan_failed"));
        assert_eq!(s.lib.store_warning.is_some(), early);
        s.apply_host_event(check(6, 7, "scan_failed"));
        assert!(s.lib.store_warning.is_some());
        s.apply_host_event(check(7, 8, "checked"));
        assert!(s.lib.store_warning.is_none());
    }
}

#[test]
fn a_clock_correction_cannot_stick_or_resurrect_a_store_warning() {
    use serde_json::json;
    let matrix = |seq, check, code, at| {
        let payload = json!({
            "sequence":seq, "games":[{"id":"steam:7","title":"New","artRevision":seq}],
            "stores":[{"store":"epic","displayName":"Epic Games","checkSequence":check,
                "checkedAtUtc":at,"checkCode":code}]
        });
        exo_rpc::HostEvent::LibraryUpdated(serde_json::from_value(payload).unwrap())
    };
    let mut s = AppState::with_demo_games();
    s.refreshing = false;
    let before = "2026-01-01T14:00:00.0000000+00:00";
    let corrected = "2026-01-01T13:00:00.0000000+00:00";
    s.apply_host_event(matrix(1, 4, "scan_failed", before));
    assert!(s.lib.store_warning.is_some());
    s.apply_host_event(matrix(2, 5, "checked", corrected));
    assert!(s.lib.store_warning.is_none());
    s.apply_host_event(matrix(3, 4, "scan_failed", before));
    s.apply_host_event(matrix(4, 0, "scan_failed", before));
    assert_eq!(s.games[0].art_revision, Some(4));
    assert!(s.lib.store_warning.is_none());
    assert!(s.answers.get("library-refresh").is_none());
}

#[test]
fn background_store_checks_replace_and_clear_only_the_store_warning() {
    use serde_json::json;
    let mut s = AppState::with_demo_games();
    let update =
        |sequence, epic, steam, at| {
            exo_rpc::HostEvent::LibraryUpdated(serde_json::from_value(json!({
        "sequence":sequence,"games":[{"id":"steam:7","title":"New","artRevision":sequence}],
        "stores":[
            {"store":"epic","displayName":"Epic Games","checkedAtUtc":at,"checkCode":epic},
            {"store":"steam","displayName":"Steam","checkedAtUtc":at,"checkCode":steam}
        ]
    })).unwrap())
        };
    let first = "2026-01-01T00:01:00Z";
    s.refreshing = false;
    s.apply_host_event(update(1, "scan_failed", "checked", first));
    s.apply_host_event(update(2, "scan_failed", "checked", first));
    assert!(
        s.answers
            .get("library-refresh")
            .unwrap()
            .reason()
            .unwrap()
            .contains("Epic Games")
    );
    s.apply_host_event(update(3, "checked", "probe_failed", "2026-01-01T00:02:00Z"));
    let reason = s.answers.get("library-refresh").unwrap().reason().unwrap();
    assert!(reason.contains("Steam") && !reason.contains("Epic Games"));
    s.apply_host_event(update(4, "checked", "checked", "2026-01-01T00:03:00Z"));
    assert!(s.answers.get("library-refresh").is_none());
    assert!(crate::library::library_refresh_status(&s).is_none());
}

#[cfg(windows)]
#[test]
fn a_cover_broadcast_cannot_finish_the_current_scan_or_hide_its_retry() {
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "library.refresh").then(|| Err("Scan canceled".into()))
    });
    let update =
        |sequence| {
            exo_rpc::HostEvent::LibraryUpdated(serde_json::from_value(json!({
        "sequence":sequence,"games":[{"id":"steam:7","title":"New","artRevision":sequence}],
        "stores":[{"store":"steam","checkCode":"checked"}]
    })).unwrap())
        };
    let mut s = AppState::for_host_pipe();
    host.attach(&mut s);
    s.apply_host_event(update(8));
    s.refresh_library();
    let cancel = host.take_replies();
    s.apply_host_event(update(9));
    assert!(s.refreshing);
    cancel(&mut s);
    assert!(!s.refreshing);
    s.apply_host_event(update(10));
    assert_eq!(s.games[0].art_revision, Some(10));
    assert!(
        s.lib
            .refresh_error
            .as_deref()
            .unwrap()
            .contains("Scan canceled")
    );
    assert!(s.answers.get("library-refresh").is_some());
}

#[cfg(windows)]
#[test]
fn a_timed_out_read_can_deliver_newer_data_without_acknowledging_a_retry() {
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| match method {
        "library.refreshAll" => Some(Ok(json!({"ok":true}))),
        "library.get" => Some(Ok(
            json!({"sequence":9,"games":[{"id":"steam:9","title":"Newest"}]}),
        )),
        _ => None,
    });
    let mut s = AppState::with_demo_games();
    host.attach(&mut s);
    s.refresh_library_all();
    host.take_replies()(&mut s);
    let read = host.take_replies();
    s.tick_library_with_tx(s.lib.refresh_all_deadline, None);
    assert!(s.lib.refresh_error.is_some());
    s.refresh_library_all();
    read(&mut s);
    assert!(s.lib.refresh_all_active && s.refreshing);
    assert_eq!(s.games[0].id, "steam:9");
}

#[cfg(windows)]
#[test]
fn a_delayed_full_refresh_finishes_without_undoing_a_newer_update() {
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        Some(Ok(match method {
            "library.refreshAll" => json!({"ok":true, "stores":[{"store":"old"}]}),
            "library.get" => json!({"sequence":7, "games":[{"id":"steam:1","title":"Old"}]}),
            _ => return None,
        }))
    });
    let mut s = AppState::for_host_pipe();
    host.attach(&mut s);
    s.refresh_library_all();
    host.take_replies()(&mut s);
    let late = host.take_replies();
    s.apply_host_event(exo_rpc::HostEvent::LibraryUpdated(
        serde_json::from_value(json!({
            "sequence":8, "games":[{"id":"steam:2","title":"Current"}], "stores":[{"store":"new"}]
        }))
        .unwrap(),
    ));
    assert!(s.lib.refresh_all_active);
    late(&mut s);
    assert!(!s.lib.refresh_all_active && !s.refreshing);
    assert_eq!(s.games[0].id, "steam:2");
    assert_eq!(s.lib.store_status[0].store, "new");
}

#[test]
fn full_steam_bootstrap_opens_the_selected_grid_game() {
    let mut s = AppState::for_host_pipe();
    s.apply_bootstrap(exo_rpc::ShellBootstrap {
        ok: true,
        settings: exo_rpc::LauncherSettings {
            sort_mode: Some("name".into()),
            onboarding_complete: Some(true),
            reduce_motion: true,
            ..Default::default()
        },
        library: exo_rpc::LibraryPayload {
            games: (1..=219)
                .map(|i| Game {
                    id: format!("steam:{}", 9100000 + i),
                    title: format!("The Long Voyage: Chapter {i}"),
                    store: "steam".into(),
                    installed: true,
                    owned: true,
                    launch_target: Some((9100000 + i).to_string()),
                    primary_action: Some("play".into()),
                    ..Default::default()
                })
                .collect(),
            count: 219,
            ..Default::default()
        },
        ..Default::default()
    });
    s.whats_new = Default::default();
    s.boot.intro = crate::boot::BootIntro::Done;
    let mut rt = runtime(s, (1920.0, 1080.0));
    rt.try_click("home-all-games").unwrap();
    settle(&mut rt);
    assert!(rt.a11y_json().contains("219"));
    rt.try_click("grid-tile-steam:9100010").unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.selected_game_id.as_deref(), Some("steam:9100010"));
    assert!(rt.presented("library-all-games-grid").is_none());
    assert!(rt.a11y_json().contains("The Long Voyage: Chapter 10"));
}

#[cfg(windows)]
#[test]
fn chosen_playtime_sort_orders_the_first_library_frame_after_bootstrap() {
    let boot = |mode: &str| {
        let mut s = AppState::for_host_pipe();
        s.status = crate::state::HostStatus::Connected;
        s.apply_bootstrap(exo_rpc::ShellBootstrap {
            ok: true,
            settings: exo_rpc::LauncherSettings {
                sort_mode: Some(mode.into()),
                onboarding_complete: Some(true),
                reduce_motion: true,
                ..Default::default()
            },
            library: exo_rpc::LibraryPayload {
                games: [("a", "Alpha", 1), ("z", "Zulu", 100)]
                    .into_iter()
                    .map(|(id, title, minutes)| exo_rpc::Game {
                        id: id.into(),
                        title: title.into(),
                        installed: true,
                        owned: true,
                        store: "local".into(),
                        playtime_minutes: minutes,
                        ..Default::default()
                    })
                    .collect(),
                count: 2,
                ..Default::default()
            },
            ..Default::default()
        });
        s.whats_new = Default::default();
        s.boot.intro = crate::boot::BootIntro::Done;
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s
    };
    let host = crate::host_recorder::RecordingHost::responding(|method, p| {
        (method == "settings.set").then(|| Ok(p.clone()))
    });
    let mut rt = runtime(boot("name"), (1280.0, 800.0));
    host.attach(&mut rt.state);
    let mut at = 1.0;
    assert!(rect(&rt, "typecast-card-a")[0] < rect(&rt, "typecast-card-z")[0]);
    for key in ["home-all-games", "home-sort", "dd-library-sort-opt-played"] {
        crate::settings_host_tests::press(&mut rt, key, &mut at);
    }
    host.receive(&mut rt);
    let sent = host.sent();
    let saved = sent
        .iter()
        .find(|(method, _)| method == "settings.set")
        .unwrap()
        .1["sortMode"]
        .as_str()
        .unwrap();
    assert_eq!(saved, "played");
    assert_eq!(rt.state.sort, crate::state::LibrarySort::Playtime);
    let mut first = rune::Runtime::new(
        boot(saved),
        crate::shell::view,
        (1280.0, 800.0),
        rune::Env::new(true, 1.0),
    );
    first.frame(0.0);
    assert_eq!(first.state.sort, crate::state::LibrarySort::Playtime);
    assert!(
        rect(&first, "typecast-card-a")[0] < rect(&first, "typecast-card-z")[0],
        "the landing stays most recently played first; the chosen sort orders All games"
    );
    crate::settings_host_tests::press(&mut first, "home-all-games", &mut at);
    assert!(
        first
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("home-sort")
                && e.label.as_deref() == Some("Sort and filter, sorted by Time played"))
    );
    let (z, a) = (rect(&first, "grid-tile-z"), rect(&first, "grid-tile-a"));
    assert!(
        (z[1], z[0]) < (a[1], a[0]),
        "All games reads in the chosen order: {z:?} before {a:?}"
    );
}

#[cfg(windows)]
#[test]
fn populated_library_refresh_names_the_failed_store_and_retries_in_place() {
    use serde_json::json;
    let host = crate::host_recorder::RecordingHost::responding(|m, _| {
        Some(Ok(match m {
            "library.refreshAll" => {
                json!({"ok":true,"stores":[{"store":"steam","displayName":"Steam","checkCode":"checked"},{"store":"epic","displayName":"Epic Games","checkCode":"scan_failed"}]})
            }
            "library.get" | "library.refresh" => {
                json!({"games":[{"id":"steam:1","store":"steam","title":"Kept","installed":true}],"stores":[{"store":"steam","displayName":"Steam","checkCode":"checked"},{"store":"epic","displayName":"Epic Games","checkCode":"scan_failed"}]})
            }
            _ => return None,
        }))
    });
    let mut s = AppState::with_demo_games();
    s.library_all_games = true;
    let mut rt = runtime(s, (1280.0, 800.0));
    host.attach(&mut rt.state);
    let mut at = 1.0;
    crate::settings_host_tests::press(&mut rt, "library-refresh", &mut at);
    assert!(rt.presented("library-refresh-spinner").is_some());
    assert_eq!(
        host.sent()
            .iter()
            .filter(|(m, _)| m == "library.refreshAll")
            .count(),
        1
    );
    host.receive(&mut rt);
    host.receive(&mut rt);
    crate::settings_host_tests::step(&mut rt, &mut at);
    assert!(rt.presented("library-refresh-spinner").is_none());
    assert!(rt.presented("grid-tile-steam:1").is_some());
    assert!(rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|t| t.contains("Epic Games") && !t.contains("Steam"))
    }));
    assert!(
        rt.state
            .answers
            .get("library-refresh")
            .unwrap()
            .reason()
            .unwrap()
            .contains("Epic Games")
    );
    crate::settings_host_tests::press(&mut rt, "library-retry-refresh", &mut at);
    assert!(rt.presented("library-refresh-spinner").is_some());
    assert_eq!(
        host.sent()
            .iter()
            .filter(|(m, _)| m == "library.refreshAll")
            .count(),
        1
    );
}

#[test]
fn the_home_shows_library_refresh_beside_a_game_only_with_news() {
    let mut s = AppState::with_demo_games();
    crate::typecast::home(&mut s);
    let mut rt = runtime(s, (1600.0, 900.0));
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("typecast-actions").is_some());
    assert!(rt.presented("library-refresh").is_none());
    rt.update(|s, _| s.lib.refresh_error = Some("Epic Games couldn't be checked".into()));
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("library-retry-refresh").is_some());
}

#[cfg(windows)]
#[test]
fn search_and_navigation_refresh_commands_run_a_full_scan() {
    use crate::state::{ContextMenuTarget, Room};
    for key in [
        "ctx-search-refresh",
        "ctx-nav-refresh-lib",
        "command-palette-pal-action-refresh",
    ] {
        let host = crate::host_recorder::RecordingHost::start();
        let mut s = AppState::with_demo_games();
        crate::typecast::home(&mut s);
        let mut rt = runtime(s, (1600.0, 900.0));
        host.attach(&mut rt.state);
        rt.update(|s, tx| match key {
            "ctx-search-refresh" => {
                s.open_context_menu(ContextMenuTarget::SearchCapsule, 400.0, 150.0)
            }
            "ctx-nav-refresh-lib" => {
                s.open_context_menu(ContextMenuTarget::NavTab(Room::Library), 400.0, 150.0)
            }
            _ => {
                s.open_palette(tx);
                s.palette_query.text = "Refresh library".into();
            }
        });
        let mut at = 1.0;
        crate::settings_host_tests::press(&mut rt, key, &mut at);
        let calls = host.sent();
        assert_eq!(
            calls
                .iter()
                .filter(|(m, _)| m == "library.refreshAll")
                .count(),
            1,
            "{key}: {calls:?}"
        );
        assert!(rt.presented("library-refresh-spinner").is_some(), "{key}");
    }
}

#[cfg(windows)]
#[test]
fn refresh_shows_activity_then_an_inline_retry_after_timeout() {
    let host = crate::host_recorder::RecordingHost::start();
    let mut s = AppState::with_demo_games();
    s.library_all_games = true;
    let mut rt = runtime(s, (1280.0, 800.0));
    host.attach(&mut rt.state);
    let mut at = 1.0;
    for key in ["home-sort", "dd-library-refresh"] {
        crate::settings_host_tests::press(&mut rt, key, &mut at);
    }
    assert!(
        host.sent()
            .iter()
            .any(|(m, _)| m == exo_rpc::METHOD_LIBRARY_REFRESH_ALL)
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.label.as_deref() == Some("Refreshing library")
                || e.text.as_deref() == Some("Refreshing library…"))
    );
    rt.update(|s, tx| {
        s.tick_library_with_tx(s.lib.refresh_all_deadline, Some(tx));
    });
    crate::settings_host_tests::step(&mut rt, &mut at);
    assert!(rt.find("library-retry-refresh").is_some());
    crate::settings_host_tests::press(&mut rt, "library-retry-refresh", &mut at);
    assert!(
        host.sent()
            .iter()
            .any(|(m, _)| m == exo_rpc::METHOD_LIBRARY_REFRESH_ALL)
    );
}

#[test]
fn grid_refreshes_the_transfer_verb_when_only_a_store_copy_changes() {
    let mut s = AppState::with_demo_games();
    s.library_all_games = true;
    s.games = vec![Game {
        id: "steam:12".into(),
        title: "Two stores".into(),
        store: "steam".into(),
        installed: true,
        owned: true,
        variants: vec![exo_rpc::GameVariant {
            id: "gog:34".into(),
            store: "gog".into(),
            installed: true,
            ..Default::default()
        }],
        ..Default::default()
    }];
    s.install_progress = Some(InstallProgress {
        game_id: Some("gog:34".into()),
        phase: "downloading".into(),
        is_active: true,
        percent: 42.0,
        ..Default::default()
    });
    s.bump_library_revision();
    let mut rt = runtime(s, (1600., 900.));
    for (update, selected, expected) in [
        (false, false, "Downloading 42%"),
        (true, false, "Updating 42%"),
        (true, true, "Downloading 42%"),
        (true, false, "Updating 42%"),
        (false, false, "Downloading 42%"),
    ] {
        rt.update(|s, _| {
            let g = &mut s.games[0];
            g.variants[0].update_available = update;
            g.selected_variant_id = selected.then(|| g.id.clone());
            s.bump_library_revision();
        });
        settle(&mut rt);
        assert!(rt.presented("grid-action-steam:12").is_some());
        let elements = rt.elements();
        let labels: Vec<_> = elements
            .iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text.as_deref())
            .filter(|text| text.ends_with(" 42%"))
            .collect();
        assert_eq!(labels, [expected], "update={update} selected={selected}");
    }
}
