use crate::settings_shell::tests::{app_settings, settled};
use crate::settings_state::SettingsSection;
use crate::state::{AppState, HostStatus};
use exo_kit::{ANSWER_DONE_SECS, ANSWER_FAILED_SECS, Answer, Answers, Btn};
use exo_rpc::{CaptureFailedEvent, CaptureSavedEvent, HostEvent};
use rune::{LiveRegion, Runtime};
use tear_pbt::prelude::*;

const SIZE: (f32, f32) = (1600.0, 900.0);

pub(crate) fn inspect(rt: &mut Runtime<AppState>, now: f64, expected: Option<(&str, LiveRegion)>) {
    rt.update_if(|s, tx| {
        let changed = s.answers.tick(now, tx);
        assert_eq!(
            tx.requested().announcements().collect::<Vec<_>>(),
            expected.into_iter().collect::<Vec<_>>()
        );
        changed
    });
    rt.frame(now);
    rt.settle_all();
    rt.frame(now + 0.01);
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("notice-")))
    );
}

pub(crate) fn verify(
    rt: &mut Runtime<AppState>,
    key: &str,
    words: &str,
    glyph: &str,
    now: f64,
    failed: bool,
) {
    let priority = if failed {
        LiveRegion::Assertive
    } else {
        LiveRegion::Polite
    };
    inspect(rt, now, Some((words, priority)));
    let child = format!("{key}-{glyph}");
    assert!(
        rt.elements().iter().any(|e| !e.exiting
            && e.key.as_deref() == Some(key)
            && e.label.as_deref() == Some(words)),
        "{key} should say {words}"
    );
    assert!(rt.presented(&child).is_some(), "{child}");
    inspect(rt, now + 0.1, None);
    let end = now
        + if failed {
            ANSWER_FAILED_SECS
        } else {
            ANSWER_DONE_SECS
        };
    inspect(rt, end + 0.1, None);
    assert!(rt.presented(&child).is_none(), "{child} did not expire");
}

#[test]
fn answer_update_check_can_be_pressed_again_and_expires() {
    let mut s = app_settings(SettingsSection::About);
    s.settings.app_version = Some("0.1.0".into());
    let mut rt = settled(s, SIZE);
    rt.try_click("set-check-upd").unwrap();
    inspect(&mut rt, 1.0, Some(("Up to date", LiveRegion::Polite)));
    rt.try_click("set-check-upd").unwrap();
    verify(&mut rt, "set-check-upd", "Up to date", "check", 2.0, false);
    rt.update(|s, _| {
        s.apply_host_event(HostEvent::AppUpdateState(exo_rpc::AppUpdateStateEvent {
            state: "ready".into(),
        }));
    });
    inspect(&mut rt, 5.0, None);
    assert!(rt.presented("settings-version-update").is_some());
    rt.update(|s, _| s.close_settings());
    inspect(&mut rt, 6.0, None);
    assert!(rt.presented("nav-settings-dot").is_some());
}

#[cfg(windows)]
#[test]
fn answer_failed_check_stays_on_check_and_allows_retry() {
    let mut offline = true;
    let host = crate::host_recorder::RecordingHost::responding(move |method, _| {
        (method == exo_rpc::METHOD_APP_CHECK_UPDATE).then(|| {
            let fail = std::mem::take(&mut offline);
            Ok(serde_json::json!({
                "ok": !fail, "alreadyLatest": !fail, "state": if fail {"failed"} else {"idle"},
                "current":"0.1.0","message":"Check your connection."
            }))
        })
    });
    let mut rt = settled(app_settings(SettingsSection::About), SIZE);
    host.attach(&mut rt.state);
    rt.try_click("set-check-upd").unwrap();
    host.receive(&mut rt);
    inspect(
        &mut rt,
        1.0,
        Some(("Couldn't check", LiveRegion::Assertive)),
    );
    assert!(rt.presented("set-check-upd-warning").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("set-check-upd")
                && e.help.as_deref() == Some("Check your connection."))
    );
    rt.try_click("set-check-upd").unwrap();
    host.receive(&mut rt);
    verify(&mut rt, "set-check-upd", "Up to date", "check", 2.0, false);
}

#[test]
fn answer_capture_save_and_failed_event_clear_at_different_times() {
    let mut rt = settled(AppState::with_demo_games(), SIZE);
    rt.update(|s, _| {
        s.apply_host_event(HostEvent::CaptureSaved(Box::new(CaptureSavedEvent {
            name: "clip.mp4".into(),
            kind: "clip".into(),
            ..Default::default()
        })));
    });
    verify(&mut rt, "top-capture-btn", "Saved", "check", 1.0, false);
    rt.update(|s, _| {
        s.apply_host_event(HostEvent::CaptureFailed(CaptureFailedEvent {
            message: "Disk full".into(),
        }));
    });
    verify(
        &mut rt,
        "top-capture-btn",
        "Couldn't capture",
        "failed",
        4.0,
        true,
    );
    assert!(rt.presented("top-capture-btn-dot").is_some());
    rt.update(|s, _| s.open_captures());
    inspect(&mut rt, 9.0, None);
    assert!(rt.presented("top-capture-btn-dot").is_none());
}

#[test]
fn answer_library_empty_add_reports_the_unavailable_picker() {
    let mut s = AppState::with_demo_games();
    s.games.clear();
    s.library_all_games = true;
    s.bump_library_revision();
    let mut rt = settled(s, SIZE);
    rt.try_click("empty-add-game").unwrap();
    verify(
        &mut rt,
        "empty-add-game",
        "Couldn't open picker",
        "warning",
        1.0,
        true,
    );
}

#[cfg(windows)]
#[test]
fn answer_settings_write_reverts_on_the_real_switch() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == exo_rpc::METHOD_SETTINGS_SET).then(|| Err("disk full".into()))
    });
    let mut rt = settled(app_settings(SettingsSection::General), SIZE);
    host.attach(&mut rt.state);
    let before = rt.state.settings.start_with_windows;
    rt.try_click("set-start-win").unwrap();
    assert_ne!(before, rt.state.settings.start_with_windows);
    host.receive(&mut rt);
    assert_eq!(before, rt.state.settings.start_with_windows);
    verify(
        &mut rt,
        "set-start-win",
        "Couldn't save",
        "warning",
        1.0,
        true,
    );
}

#[test]
fn answer_health_lives_in_settings() {
    let mut rt = settled(AppState::with_demo_games(), SIZE);
    rt.update(|s, _| {
        s.apply_host_event(HostEvent::Raw {
            event: "components.failed".into(),
            data: serde_json::json!({"feature":"Steam"}),
        });
    });
    inspect(&mut rt, 1.0, None);
    assert!(rt.presented("nav-settings-dot").is_some());
    rt.try_click("nav-settings").unwrap();
    rt.update(|s, _| s.pc.settings_section = SettingsSection::Library);
    inspect(&mut rt, 7.0, None);
    assert!(rt.presented("settings-components-retry").is_some());
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|w| w.contains("Steam couldn’t be set up"))
    }));
}

#[cfg(windows)]
#[test]
fn answer_boot_logs_copy_via_host() {
    let host = crate::host_recorder::RecordingHost::responding(|method, _| {
        (method == "app.logsFor").then(|| Ok(serde_json::json!({"ok":true})))
    });
    let mut s = AppState::with_demo_games();
    host.attach(&mut s);
    s.status = HostStatus::Error("Fixture error".into());
    let mut rt = settled(s, SIZE);
    rt.try_click("boot-copy-logs").unwrap();
    host.receive(&mut rt);
    verify(&mut rt, "boot-copy-logs", "Copied", "check", 1.0, false);
}

#[tear_pbt::test(runs = 100)]
fn answer_deadlines_and_idle_frames() {
    let op = r#gen::constant_from([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    property(r#gen::vec(op, 1..=16), |_cx, steps: Vec<i32>| {
        let mut rt = Runtime::new(
            Answers::default(),
            |a: &Answers, _| Btn::plain("a", "Copy").answer(a.get("a")).build(),
            (300.0, 150.0),
            rune::Env::new(true, 1.0),
        );
        let keys = ["a", "b", "c"];
        let mut due = [None; 3];
        let mut now = 0.0;
        rt.frame(0.0);
        for op in steps.into_iter().chain([11, 11, 11]) {
            let i = op as usize % 3;
            let mut step = 0.0;
            match op {
                0..=5 => {
                    let failed = op >= 3;
                    due[i] = Some(now + if failed { 4.0 } else { 1.6 });
                    rt.update(|a, tx| {
                        a.set(
                            keys[i],
                            if failed {
                                Answer::failed("Couldn't save", "disk full")
                            } else {
                                Answer::done("Saved")
                            },
                            now,
                            tx,
                        )
                    });
                }
                6..=8 => {
                    due[i] = None;
                    rt.update(|a, tx| {
                        a.clear(keys[i]);
                        a.tick(now, tx);
                    });
                }
                _ => {
                    step = if op == 9 {
                        0.25
                    } else if op == 10 {
                        1.6
                    } else {
                        4.0
                    };
                    now += step;
                }
            }
            rt.update_if(|a, tx| a.tick(now, tx));
            rt.frame(step);
            for (index, key) in keys.iter().enumerate() {
                if due[index].is_some_and(|end| end <= now) {
                    due[index] = None;
                }
                assert_eq!(
                    rt.state.get(key).is_some(),
                    due[index].is_some(),
                    "deadline for {key}"
                );
            }
            let first = due.into_iter().flatten().min_by(f64::total_cmp);
            assert_eq!(rt.wake_deadline(), first, "earliest answer deadline");
        }
        rt.settle_all();
        rt.frame(0.0);
        let before = rune::commit_generation();
        assert!(!rt.update_if(|a, tx| a.tick(now + 1.0, tx)));
        rt.frame(1.0);
        assert_eq!(before, rune::commit_generation(), "idle frame committed");
    })
    .check();
}

#[test]
fn answer_grid_tracks_the_right_install_and_then_goes_quiet() {
    let mut state = AppState::with_demo_games();
    state.games.truncate(1);
    state.games[0].installed = false;
    state.games[0].update_available = false;
    state.library_all_games = true;
    state.bump_library_revision();
    let id = state.games[0].id.clone();
    let mut rt = settled(state, SIZE);
    let action = format!("grid-action-{id}");
    let transfer = |phase: &str| {
        HostEvent::InstallProgress(exo_rpc::InstallProgress {
            game_id: Some(id.clone()),
            phase: phase.into(),
            percent: 42.0,
            status: Some("Disk full".into()),
            is_active: phase == "downloading",
            ..Default::default()
        })
    };
    assert!(
        rt.presented(&action).is_none(),
        "a card at rest has no button"
    );
    rt.update(|s, _| crate::library::launch_or_install(s, &id));
    assert_eq!(
        rt.state.feedback.invoked,
        Some(format!("{}:{id}", exo_rpc::METHOD_GAME_INSTALL))
    );
    rt.update(|s, _| {
        s.apply_host_event(transfer("downloading"));
    });
    inspect(&mut rt, 1.0, None);
    assert!(rt.presented("top-downloads-ring").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&action)
                && e.label.as_deref().is_some_and(|l| l.contains("42%")))
    );
    rt.update(|s, _| {
        s.apply_host_event(transfer("failed"));
    });
    verify(&mut rt, &action, "Couldn't install", "warning", 2.0, true);
    assert!(
        rt.presented(&action).is_none(),
        "the answer over, the card is quiet"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("Not installed"))
    );
}

#[test]
fn answer_backup_status_lives_by_the_backup_action() {
    let mut rt = settled(app_settings(SettingsSection::General), SIZE);
    rt.update(|s, _| {
        s.apply_host_event(HostEvent::BackupStopped(exo_rpc::BackupStoppedEvent {
            sentence: "Backup drive full.".into(),
            since: "2026-12-12".into(),
        }));
    });
    inspect(&mut rt, 1.0, None);
    assert!(rt.presented("set-backup-now").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Backup drive full."))
    );
    inspect(&mut rt, 8.0, None);
    assert!(rt.presented("nav-settings-dot").is_some());
}
