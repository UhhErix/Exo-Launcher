use super::*;

#[cfg(windows)]
#[test]
fn page_primary_waits_for_the_reply_before_another_action() {
    for (case, key, method, label) in [
        (Case::Everything, "gp-play", "game.launch", "Starting game…"),
        (
            Case::NotInstalled,
            "gp-install",
            "game.install",
            "Starting install…",
        ),
        (
            Case::Updating,
            "gp-update",
            "game.update",
            "Starting update…",
        ),
    ] {
        let host = crate::host_recorder::RecordingHost::responding(move |m, _| {
            (m == method).then(|| Ok(serde_json::json!({"ok":false,"message":"Try again"})))
        });
        let mut rt = primary_fixture(case);
        host.attach(&mut rt.state);
        rt.try_click(key).unwrap();
        settle(&mut rt);
        assert!(texts(&rt).iter().any(|s| s == label), "{method}");
        assert!(rt.presented(&format!("{key}-spinner")).is_some());
        let _ = rt.try_click(key);
        rt.update(|s, _| {
            s.update_game("steam:730");
            s.launch_game("steam:730");
            s.install_game("steam:730");
        });
        let sent = host.sent();
        assert_eq!(
            sent.iter()
                .filter(|(m, _)| matches!(
                    m.as_str(),
                    "game.launch" | "game.install" | "game.update"
                ))
                .count(),
            1,
            "{sent:?}"
        );
        host.receive(&mut rt);
        settle(&mut rt);
        assert!(rt.presented(&format!("{key}-spinner")).is_none());
        assert!(
            texts(&rt)
                .iter()
                .any(|s| s.contains("failed") || s == "Couldn't start")
        );
    }
}

#[tear_pbt::test(runs = 12)]
fn selected_copy_tracks_run_and_launch_events() {
    use tear_pbt::prelude::*;
    property(r#gen::vec(r#gen::u8_range(0..=3), 1..=6), |_, steps| {
        let mut rt = runtime(Case::Everything, (1600.0, 900.0), 1.0);
        let other = "epic:expedition";
        rt.update(|s, _| {
            s.games[0].variants = ["steam:730", other]
                .map(|id| exo_rpc::GameVariant {
                    id: id.into(),
                    store: id.split_once(':').unwrap().0.into(),
                    installed: true,
                    owned: true,
                    ..Default::default()
                })
                .into()
        });
        settle(&mut rt);
        open_settings(&mut rt);
        settle(&mut rt);
        click_key(&mut rt, &format!("gp-sources-{other}"));
        settle(&mut rt);
        assert_eq!(
            rt.state.game_page.selected_variant_id.as_deref(),
            Some(other)
        );
        for step in steps {
            let running = step % 2 == 0;
            rt.update(|s, _| {
                s.apply_host_event(if step < 2 {
                    exo_rpc::HostEvent::GameRunState(exo_rpc::GameRunStateEvent {
                        id: other.into(),
                        is_running: running,
                        can_stop: running,
                    })
                } else {
                    exo_rpc::HostEvent::LaunchStatus(exo_rpc::LaunchStatusEvent {
                        game_id: other.into(),
                        ok: true,
                        phase: if running { "running" } else { "stopped" }.into(),
                        ..Default::default()
                    })
                });
            });
            settle(&mut rt);
            let key = if running { "gp-stop" } else { "gp-play" };
            assert!(
                rt.presented(key).is_some(),
                "selected copy should show {key}"
            );
            assert!(!rt.state.games[0].variants[0].is_running);
            assert_eq!(rt.state.any_game_running, running);
        }
    })
    .example(vec![0, 3, 2, 1])
    .check();
}

#[cfg(windows)]
#[test]
fn answer_requirements_are_explicit_and_play_rechecks_setup() {
    use serde_json::json;
    for reply in [
        json!({"ok":true,"message":"Installed."}),
        json!({"ok":true,"restart":true,"message":"Restart Windows."}),
        json!({"ok":false,"message":"Setup was declined."}),
    ] {
        let outcome = reply.clone();
        let host = crate::host_recorder::RecordingHost::responding(move |method, _| {
            Some(Ok(match method {
                "game.launch" => {
                    json!({"ok":false, "needsDependencies":true, "missingDependencies":[
                        {"id":"vc14-x64","name":"Visual C++ 2015–2026 (x64)","canOfferInstall":true},
                        {"id":"directx","name":"DirectX","canOfferInstall":true}
                    ]})
                }
                "runtimes.install" => outcome.clone(),
                _ => return None,
            }))
        });
        let mut rt = runtime(Case::Everything, (1600.0, 900.0), 1.0);
        host.attach(&mut rt.state);
        rt.try_click("gp-play").unwrap();
        host.receive(&mut rt);
        crate::answer_tests::inspect(&mut rt, 1.0, None);
        assert!(rt.state.is_game_held("steam:730").is_none());
        assert!(texts(&rt).iter().any(|s| s == "Install requirements"));
        assert!(!host.sent().iter().any(|(m, _)| m == "runtimes.install"));
        rt.try_click("gp-play").unwrap();
        crate::answer_tests::inspect(&mut rt, 1.1, None);
        assert!(rt.presented("gp-play-spinner").is_some());
        assert!(texts(&rt).iter().any(|s| s == "Installing requirements"));
        rt.update(|s, _| s.launch_game_held("steam:730"));
        host.receive(&mut rt);
        let sent = host.sent();
        let calls: Vec<_> = sent
            .iter()
            .filter(|(m, _)| m == "runtimes.install")
            .collect();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            json!({"gameId":"steam:730","ids":["vc14-x64","directx"]})
        );
        assert!(!sent.iter().any(|(m, _)| m == "game.launch"));
        assert!(rt.state.feedback.installing.is_none());
        if reply["ok"] == false {
            crate::answer_tests::verify(
                &mut rt,
                "gp-play",
                "Couldn't install",
                "warning",
                2.0,
                true,
            );
            assert!(texts(&rt).iter().any(|s| s == "Install requirements"));
        } else {
            crate::answer_tests::inspect(&mut rt, 2.0, None);
            assert!(texts(&rt).iter().any(|s| s == "Play"));
            if reply["restart"] == true {
                assert!(texts(&rt).iter().any(|s| s == "Restart Windows."));
            } else {
                rt.try_click("gp-play").unwrap();
                assert!(
                    host.sent()
                        .contains(&("game.launch".into(), json!({"id":"steam:730"})))
                );
            }
        }
    }
}

#[test]
fn answer_install_and_downloads_follow_the_transfer_event() {
    let mut rt = runtime(Case::NotInstalled, (1600.0, 900.0), 1.0);
    assert!(rt.presented("gp-install").is_some());
    let event = |phase: &str| {
        exo_rpc::HostEvent::InstallProgress(InstallProgress {
            game_id: Some("steam:730".into()),
            phase: phase.into(),
            status: Some("Disk full".into()),
            ..Default::default()
        })
    };
    rt.update(|s, _| {
        s.apply_host_event(event("failed"));
    });
    crate::answer_tests::verify(
        &mut rt,
        "gp-install",
        "Couldn't install",
        "warning",
        1.0,
        true,
    );
    assert!(rt.presented("top-downloads-btn-dot").is_some());
    rt.try_click("top-downloads-btn").unwrap();
    crate::answer_tests::inspect(&mut rt, 6.0, None);
    assert!(rt.presented("top-downloads-btn-dot").is_none());
    rt.update(|s, _| {
        s.close_downloads();
        s.apply_host_event(event("completed"));
    });
    crate::answer_tests::verify(
        &mut rt,
        "top-downloads-btn",
        "Installed",
        "check",
        7.0,
        false,
    );
}

#[test]
fn answer_store_outage_replaces_play_until_service_recovers() {
    let mut rt = runtime(Case::Everything, (1600.0, 900.0), 1.0);
    let event = |status: &str| exo_rpc::HostEvent::Raw {
        event: "stores.outage".into(),
        data: serde_json::json!({"store":"steam","state":status,"title":"Steam","text":"Store offline","canPlayOffline":true}),
    };
    rt.update(|s, _| {
        s.apply_host_event(event("down"));
    });
    crate::answer_tests::inspect(&mut rt, 1.0, None);
    assert!(texts(&rt).iter().any(|s| s == "Play offline"));
    assert!(texts(&rt).iter().any(|s| s == "Store offline"));
    assert!(rt.presented("nav-settings-dot").is_some());
    rt.try_click("gp-play").unwrap();
    crate::answer_tests::inspect(&mut rt, 2.0, None);
    assert!(texts(&rt).iter().any(|s| s == "Restart Steam offline?"));
    rt.update(|s, _| {
        s.apply_host_event(event("back"));
    });
    crate::answer_tests::inspect(&mut rt, 7.0, None);
    assert!(rt.presented("nav-settings-dot").is_none());
    assert!(texts(&rt).iter().any(|s| s == "Play"));
}

#[test]
fn answer_launch_failure_and_anticheat_repair_replace_play() {
    let mut rt = runtime(Case::Everything, (1600.0, 900.0), 1.0);
    rt.update(|s, _| {
        s.apply_host_event(exo_rpc::HostEvent::LaunchStatus(
            exo_rpc::LaunchStatusEvent {
                game_id: "steam:730".into(),
                phase: "failed".into(),
                message: Some("Store unavailable".into()),
                ..Default::default()
            },
        ));
    });
    crate::answer_tests::verify(&mut rt, "gp-play", "Couldn't start", "warning", 1.0, true);
    rt.update(|s,_|{s.apply_host_event(exo_rpc::HostEvent::Raw{event:"anticheat.missing".into(),data:serde_json::json!({"gameId":"steam:730","title":"Expedition","name":"Service","removed":"Another game","dependencyId":"service"})});});
    crate::answer_tests::inspect(&mut rt, 6.0, None);
    assert!(texts(&rt).iter().any(|w| w == "Repair"));
    rt.try_click("gp-play").unwrap();
    crate::answer_tests::verify(&mut rt, "gp-play", "Couldn't install", "warning", 7.0, true);
}

#[test]
fn answer_achievement_event_pulses_only_the_game_count() {
    let mut rt = runtime(Case::Everything, (1600.0, 900.0), 1.0);
    rt.update(|s, _| {
        s.apply_host_event(exo_rpc::HostEvent::AchievementUnlocked(
            exo_rpc::AchievementUnlockedEvent {
                game: "The Last Expedition".into(),
                name: "Arrival".into(),
                ..Default::default()
            },
        ));
    });
    crate::answer_tests::inspect(&mut rt, 1.0, Some(("+1", rune::LiveRegion::Polite)));
    assert!(rt.presented("gp2-achievements-count").is_some());
    assert!(rt.presented("gp2-achievement-check").is_some());
    assert!(texts(&rt).iter().any(|w| w == "+1"));
    crate::answer_tests::inspect(&mut rt, 3.0, None);
    assert!(rt.presented("gp2-achievement-check").is_none());
}

#[test]
fn answer_legacy_stop_failure_targets_the_right_game() {
    let mut rt = runtime(Case::Everything, (1600.0, 900.0), 1.0);
    rt.update(|s, _| {
        s.apply_host_event(exo_rpc::HostEvent::LaunchStatus(
            exo_rpc::LaunchStatusEvent {
                game_id: "steam:730".into(),
                phase: "stopFailed".into(),
                message: Some("The game is still running.".into()),
                ..Default::default()
            },
        ));
    });
    crate::answer_tests::verify(&mut rt, "gp-play", "Couldn't stop", "warning", 1.0, true);
}
