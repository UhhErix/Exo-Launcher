//! The Discord tab hosting the user's own Discord client, driven as the page: the tab renders,
//! the rectangle it reports is the host's, and its buttons send the calls the host answers.

use crate::host_recorder::RecordingHost;
use crate::shell;
use crate::state::{AppState, Room};
use rune::{Env, Runtime};
use serde_json::json;

fn hosting(status: serde_json::Value) -> Runtime<AppState> {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    host.attach(&mut state);
    state.discord_host.apply_status(&status);
    state.discord_host.visible = false;
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update(|s, _| {
        s.switch_room(Room::Discord);
    });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.1);
    rt.settle_all();
    rt.frame(0.2);
    // The host the calls go to lives as long as this runtime; leak it into the test's thread
    // state by returning it with the runtime.
    std::mem::forget(host);
    rt
}

fn click(rt: &mut Runtime<AppState>, key: &str, now: f64) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is not shown"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(now);
}

fn ready() -> serde_json::Value {
    json!({
        "enabled": true, "mode": "overlay", "phase": "ready", "appFound": true,
        "running": true, "origin": "user", "shown": true, "busy": false, "throttled": false,
        "captionRows": 44, "pid": 4242, "hwnd": 99,
        "appPath": "C:/Users/me/AppData/Local/Discord/phoenix-2.0.101321/Discord.exe"
    })
}

#[test]
fn discord_discovery_recovers_after_late_attach_and_a_failed_status() {
    use tear_pbt::{PropCx, r#gen, property};

    property(
        r#gen::vec(r#gen::bool(), 1..=20),
        |_: &mut PropCx<'_>, delay: Vec<bool>| {
            for (fail_first, leave_tab) in [(false, false), (true, false), (true, true)] {
                let mut first = fail_first;
                let host = RecordingHost::responding(move |method, _| {
                    (method == "discord.host.status").then(|| {
                        if std::mem::take(&mut first) {
                            Err("status temporarily unavailable".into())
                        } else {
                            Ok(ready())
                        }
                    })
                });
                let mut rt = Runtime::new(
                    AppState::default(),
                    shell::view,
                    (1280.0, 800.0),
                    Env::new(true, 1.0),
                );
                rt.poll = Some(crate::poll_state);
                rt.set_system_reduced_motion(true);
                rt.frame(0.0);
                rt.frame(0.625);

                let mut now = 0.625 + delay.len() as f64 / 64.0;
                rt.update(|s, _| host.attach(s));
                click(&mut rt, "nav-discord", now - 0.625);
                assert!(
                    rt.find("discord-host-finding").is_some(),
                    "finding-before-status"
                );
                let status_requests = || {
                    host.sent()
                        .iter()
                        .filter(|(method, _)| method == "discord.host.status")
                        .count()
                };
                assert_eq!(status_requests(), 1, "late-attach-sends-status");

                rt.settle_all();
                host.receive(&mut rt);
                rt.frame(0.0);

                if fail_first {
                    assert!(
                        rt.find("discord-host-finding").is_some(),
                        "still-finding-after-error"
                    );
                    assert_eq!(status_requests(), 0, "no-immediate-retry");
                    let retry_at = now + 2.0;
                    if leave_tab {
                        click(&mut rt, "nav-library", 0.125);
                        now += 0.125;
                        rt.settle_all();
                    }
                    while let Some(due) = rt.wake_deadline().filter(|due| *due <= retry_at) {
                        assert!(due > now, "idle-wake-advances-clock");
                        rt.frame(due - now);
                        now = due;
                        let expected = usize::from(!leave_tab && due == retry_at);
                        assert_eq!(status_requests(), expected, "retry-obeys-wake-deadline");
                    }
                    if leave_tab {
                        assert!(now < retry_at, "retry-wake-cancelled-on-leave");
                        continue;
                    }
                    assert_eq!(now, retry_at, "idle-shell-requests-retry-wake");
                    host.receive(&mut rt);
                    rt.frame(0.0);
                }

                rt.settle_all();
                rt.frame(0.0);
                assert!(rt.find("discord-host-finding").is_none(), "finding-cleared");
                assert!(
                    rt.find("discord-host-stage").is_some(),
                    "guest-stage-visible"
                );
                assert!(
                    host.sent()
                        .iter()
                        .any(|(method, p)| method == "discord.host.bounds"
                            && p["w"].as_i64().unwrap_or(0) > 0
                            && p["h"].as_i64().unwrap_or(0) > 0),
                    "guest-bounds-sent"
                );
                assert!(
                    rt.wake_deadline().is_none_or(|due| due > now + 2.0),
                    "retry-wake-cancelled-on-success"
                );
            }
        },
    )
    .seed(0xD15C)
    .runs(8)
    .failure_dir("none")
    .check();
}

#[test]
fn discord_reuses_a_recent_status_request_and_retries_stale_discovery_on_return() {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    host.attach(&mut state);
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    let mut tick = |room, visible, now| {
        rt.update(|s, tx| {
            s.room = room;
            s.set_window_visible(visible);
            s.tick_discord_host(now, tx);
        });
        host.sent()
            .iter()
            .filter(|(method, _)| method == "discord.host.status")
            .count()
    };
    assert_eq!(tick(Room::Library, true, 1.0), 1);
    assert_eq!(tick(Room::Discord, true, 1.1), 0);
    assert_eq!(tick(Room::Discord, true, 3.0), 1);
    assert_eq!(tick(Room::Discord, true, 7.0), 1);
    assert_eq!(tick(Room::Discord, true, 15.0), 1);
    assert_eq!(tick(Room::Library, true, 16.0), 0);
    assert_eq!(tick(Room::Discord, true, 18.0), 1);
    assert_eq!(tick(Room::Discord, false, 22.0), 0);
    assert_eq!(tick(Room::Discord, true, 23.0), 1);
    assert_eq!(tick(Room::Discord, true, 23.0), 0);
    assert_eq!(tick(Room::Discord, true, 25.0), 1);
}

#[test]
fn a_call_after_failed_discovery_recovers_in_the_library_without_hidden_polls() {
    let mut fail = true;
    let host = RecordingHost::responding(move |method, _| {
        (method == "discord.host.status").then(|| {
            if std::mem::take(&mut fail) {
                Err("not ready".into())
            } else {
                Ok(ready())
            }
        })
    });
    let mut state = AppState::default();
    host.attach(&mut state);
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update(|s, tx| {
        s.room = Room::Library;
        s.tick_discord_host(1.0, tx);
    });
    host.receive(&mut rt);
    assert!(!rt.state.discord_host.asked);
    let _ = host.sent();
    rt.update(|s, tx| {
        s.set_window_visible(false);
        assert!(s.apply_host_event(exo_rpc::HostEvent::Raw {
            event: "discord.host.call".into(),
            data: json!({"callStartedMs": crate::state::now_unix_ms(), "callRevision": 1}),
        }));
        s.tick_discord_host(8.0, tx);
    });
    assert!(host.sent().iter().all(|(m, _)| m != "discord.host.status"));
    rt.update(|s, tx| {
        s.set_window_visible(true);
        s.tick_discord_host(9.0, tx);
    });
    host.receive(&mut rt);
    assert_eq!(rt.state.room, Room::Library);
    assert!(rt.state.discord_host.can_draw_call());
}

#[test]
fn a_new_host_gets_fresh_discovery_and_ignores_the_previous_reply() {
    let old = RecordingHost::responding(|method, _| {
        (method == "discord.host.status").then(|| Ok(ready()))
    });
    let new = RecordingHost::start();
    let mut state = AppState::default();
    old.attach(&mut state);
    state.room = Room::Discord;
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update(|s, tx| {
        for now in [1.0, 3.0, 7.0, 15.0, 31.0] {
            s.tick_discord_host(now, tx);
        }
    });
    let requests = |host: &RecordingHost| {
        host.sent()
            .iter()
            .filter(|(method, _)| method == "discord.host.status")
            .count()
    };
    assert_eq!(requests(&old), 5);
    rt.update(|s, tx| {
        new.attach(s);
        s.rpc_generation += 1;
        s.tick_discord_host(31.1, tx);
    });
    assert_eq!(requests(&new), 1);
    old.receive(&mut rt);
    assert!(!rt.state.discord_host.asked);
    rt.update(|s, tx| s.tick_discord_host(33.2, tx));
    assert_eq!(requests(&new), 1);
}

#[test]
fn opening_discord_resets_a_missing_calls_backoff_without_repeating_a_fresh_request() {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    host.attach(&mut state);
    state.room = Room::Library;
    state.discord_host.apply_call(&json!({
        "callStartedMs": crate::state::now_unix_ms(), "callRevision": 1
    }));
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    let mut tick = |room, now| {
        rt.update(|s, tx| {
            s.room = room;
            s.tick_discord_host(now, tx);
        });
        host.sent()
            .iter()
            .filter(|(method, _)| method == "discord.host.status")
            .count()
    };
    for now in [1.0, 3.0, 7.0, 15.0, 31.0] {
        assert_eq!(tick(Room::Library, now), 1);
    }
    assert_eq!(tick(Room::Discord, 34.0), 1);
    assert_eq!(tick(Room::Library, 34.1), 0);
    assert_eq!(tick(Room::Discord, 34.2), 0);
    assert_eq!(tick(Room::Discord, 36.0), 1);
}

#[test]
fn a_call_during_tab_backoff_resets_the_wait_but_shares_a_recent_request() {
    for (at, sent, next) in [(31.5, 0, 33.0), (34.0, 1, 36.0)] {
        let host = RecordingHost::start();
        let mut state = AppState::default();
        host.attach(&mut state);
        state.room = Room::Discord;
        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.poll = Some(|s, now, tx| {
            s.tick_discord_host(now, tx);
            false
        });
        for dt in [1.0, 2.0, 4.0, 8.0, 16.0] {
            rt.frame(dt);
        }
        assert_eq!(rt.wake_deadline(), Some(61.0));
        let _ = host.sent();
        rt.update(|s, _| {
            s.discord_host.apply_call(&json!({
                "callStartedMs": crate::state::now_unix_ms(), "callRevision": 1
            }));
        });
        rt.frame(at - 31.0);
        assert_eq!(
            host.sent()
                .iter()
                .filter(|(method, _)| method == "discord.host.status")
                .count(),
            sent
        );
        assert_eq!(rt.wake_deadline(), Some(next));
    }
}

#[test]
fn library_discovery_is_bounded_and_a_new_connection_refreshes_a_known_host() {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    host.attach(&mut state);
    state.room = Room::Library;
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    let requests = || {
        host.sent()
            .iter()
            .filter(|(method, _)| method == "discord.host.status")
            .count()
    };
    rt.poll = Some(|s, now, tx| {
        s.tick_discord_host(now, tx);
        false
    });
    for dt in [1.0, 2.0, 4.0, 8.0, 16.0, 89.0] {
        rt.frame(dt);
        assert!(rt.wake_deadline().is_none());
    }
    assert_eq!(requests(), 3);
    rt.update(|s, tx| {
        s.discord_host.apply_status(&ready());
        s.rpc_generation += 1;
        s.tick_discord_host(121.0, tx);
    });
    assert_eq!(requests(), 1);
    rt.update(|s, tx| {
        s.discord_host.apply_status(&ready());
        s.discord_host.phase = "starting".into();
        s.set_window_visible(false);
        s.tick_discord_host(125.0, tx);
    });
    assert_eq!(requests(), 0);
}

#[test]
fn the_shortcuts_sheet_has_no_empty_discord_heading() {
    let mut rt = Runtime::new(
        AppState::default(),
        shell::view,
        (1280.0, 800.0),
        Env::new(true, 1.0),
    );
    rt.set_system_reduced_motion(true);
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus("nav-library", true));
    rt.frame(0.05);
    let shortcut = || rune::KeyEvent {
        key: rune::Key::Text("?".into()),
        mods: rune::Mods::default(),
    };
    rt.key(shortcut());
    rt.frame(0.1);
    rt.settle_all();
    assert!(rt.presented("shortcuts-room-heading").is_some());
    rt.key(shortcut());
    rt.frame(0.2);
    click(&mut rt, "nav-discord", 0.3);
    rt.update(|_, tx| tx.focus("nav-discord", true));
    rt.frame(0.35);
    rt.key(shortcut());
    rt.frame(0.4);
    rt.settle_all();
    assert!(rt.presented("shortcuts-sheet").is_some());
    assert!(crate::settings_host_tests::words(&rt).contains("Open command palette"));
    assert!(rt.presented("shortcuts-room-heading").is_none());
}

#[test]
fn the_tab_shows_the_guest_stage_and_tells_the_host_where_it_is() {
    let rt = hosting(ready());
    assert!(
        rt.find("discord-host-stage").is_some(),
        "the tab must be the stage the guest's window goes over"
    );
    // The old drawn client is not what the tab shows any more.
    assert!(rt.find("dc-hdr-search-input").is_none());
    assert!(rt.find("discord-host-status").is_none());
    let (stage, _) = rt.presented("discord-host-stage").expect("guest stage");
    assert!(stage[1] >= exo_kit::TOP_BAR_H);
    assert!((stage[1] + stage[3] - 800.0).abs() < 0.5);

    let reported = rt
        .state
        .discord_host
        .reported
        .expect("the stage's rectangle");
    let scale = rt.state.window_scale();
    assert!(
        reported[2] as f32 >= 300.0 * scale,
        "the stage is not the tab: {reported:?}"
    );
    assert!(
        reported[3] as f32 >= 300.0 * scale,
        "the stage is not the tab: {reported:?}"
    );
}

#[test]
fn the_tab_offers_get_discord_when_it_is_missing() {
    let host_status = json!({
        "enabled": true, "mode": "overlay", "phase": "notInstalled", "appFound": false,
        "running": false, "origin": "user", "shown": false, "busy": false, "throttled": false,
        "captionRows": 0, "pid": 0, "hwnd": 0, "appPath": null, "message": null
    });
    let host = RecordingHost::start();
    let mut state = AppState::default();
    host.attach(&mut state);
    state.discord_host.apply_status(&host_status);
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update(|s, _| {
        s.switch_room(Room::Discord);
    });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.1);
    assert!(rt.find("discord-host-notInstalled").is_some());
    assert!(rt.find("discord-host-get").is_some());
    assert!(rt.find("discord-host-choose").is_none());

    let (x, y) = rt.find("discord-host-get").expect("Get Discord");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
    let calls = host.sent();
    assert!(
        calls.iter().any(|(m, p)| m == "shell.openUrl"
            && p["url"].as_str() == Some("https://discord.com/download")),
        "Get Discord must open Discord's download page: {calls:?}"
    );
    std::mem::forget(host);
}

#[test]
fn the_tab_offers_open_discord_after_the_user_quit_it() {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    host.attach(&mut state);
    state.discord_host.apply_status(&json!({
        "enabled": true, "mode": "overlay", "phase": "guestQuit", "appFound": true,
        "running": false, "origin": "user", "shown": false, "busy": false, "throttled": false,
        "captionRows": 0, "pid": 0, "hwnd": 0, "appPath": null, "message": null
    }));
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update(|s, _| {
        s.switch_room(Room::Discord);
    });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.1);
    assert!(rt.find("discord-host-guestQuit").is_some());
    assert!(!host.sent().iter().any(|(m, p)| {
        m == "discord.host.open" || (m == "discord.host.status" && p["rediscover"] == true)
    }));
    let (x, y) = rt.find("discord-host-open").expect("Open Discord");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
    let calls = host.sent();
    assert!(
        calls.iter().any(|(m, _)| m == "discord.host.open"),
        "Open Discord must ask the host to start it: {calls:?}"
    );
    std::mem::forget(host);
}

fn hosted_tab() -> (RecordingHost, Runtime<AppState>) {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    state.chrome.window_focused = true;
    host.attach(&mut state);
    state.discord_host.apply_status(&ready());
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(crate::on_key);
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    click(&mut rt, "nav-discord", 0.1);
    rt.settle_all();
    rt.frame(0.2);
    assert!(rt.state.discord_host.visible);
    assert!(rt.presented("discord-host-stage").is_some());
    assert!(host.sent().iter().any(|(m, _)| m == "discord.host.bounds"));
    (host, rt)
}

fn stage_calls(host: &RecordingHost) -> Vec<String> {
    host.sent()
        .into_iter()
        .map(|(method, _)| method)
        .filter(|m| m.starts_with("discord.host.") && m != "discord.host.status")
        .collect()
}

#[test]
fn answers_and_health_dots_never_interrupt_the_guest() {
    let mut interruptions = Vec::new();
    for health in [false, true] {
        let (host, mut rt) = hosted_tab();
        let bounds = rt.state.discord_host.reported;
        rt.update(|s, _| {
            if health {
                assert!(s.apply_host_event(exo_rpc::HostEvent::Raw {
                    event: "components.failed".into(),
                    data: json!({"feature":"Steam"}),
                }));
            } else {
                s.apply_capture_failed("Disk full");
            }
        });
        rt.frame(0.3);
        rt.settle_all();
        assert!(rt.presented("notice-stack").is_none());
        assert!(
            rt.presented(if health {
                "nav-settings-dot"
            } else {
                "top-capture-btn-failed"
            })
            .is_some()
        );
        let calls = stage_calls(&host);
        if !calls.is_empty()
            || !rt.state.discord_host.visible
            || rt.state.discord_host.reported != bounds
        {
            interruptions.push((if health { "settings" } else { "capture" }, calls));
        }
    }
    assert!(interruptions.is_empty(), "{interruptions:?}");
}

#[test]
fn tooltip_top_edge_and_focus_changes_leave_the_guest_in_place() {
    let (host, mut rt) = hosted_tab();
    let bounds = rt.state.discord_host.reported;
    let check = |rt: &Runtime<AppState>, trigger: &str| {
        assert!(rt.state.discord_host.visible, "{trigger}");
        assert_eq!(rt.state.discord_host.reported, bounds, "{trigger}");
        assert_eq!(stage_calls(&host), Vec::<String>::new(), "{trigger}");
    };
    let (x, y) = rt.find("search-capsule").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.3);
    rt.frame(1.5);
    assert_eq!(
        rt.help_tooltip().map(|(text, _)| text),
        Some("Search (Ctrl+K)")
    );
    check(&rt, "tooltip");
    rt.update(|s, _| s.chrome.top_bar_auto.hidden = true);
    rt.pointer_move(260., 2.);
    rt.frame(1.6);
    assert!(!rt.state.chrome.top_bar_auto.hidden);
    assert!(rt.presented("top-bar").is_some());
    check(&rt, "edge reveal");
    for (time, focused) in [(1.7, false), (1.8, true)] {
        rt.update(|s, _| s.set_window_focused(focused));
        rt.frame(time);
        assert_eq!(rt.state.chrome.window_focused, focused);
        check(&rt, "window focus");
    }
}

#[test]
fn covering_drawer_restores_the_same_stage_on_the_close_frame() {
    check_stage_restore("top-downloads-btn", "downloads-sheet");
}

#[test]
fn covering_menu_restores_the_same_stage_on_the_close_frame() {
    check_stage_restore("top-capture-btn", "exo-ctx-menu");
}

fn check_stage_restore(button: &str, panel: &str) {
    let (host, mut rt) = hosted_tab();
    if button == "top-downloads-btn" {
        rt.update(|s, _| s.feedback.download_failed = true);
        exo_kit::proof::settle(&mut rt);
    }
    let bounds = rt.state.discord_host.reported;
    click(&mut rt, button, 0.3);
    rt.settle_all();
    let (cover, _) = rt.presented(panel).expect(panel);
    let (stage, _) = rt.presented("discord-host-stage").unwrap();
    assert!(cover[1] + cover[3] > stage[1] && cover[1] < stage[1] + stage[3]);
    assert_eq!(stage_calls(&host), ["discord.host.hide"], "{panel}");
    assert!(!rt.state.discord_host.visible);
    rt.update(|s, _| {
        s.apply_capture_failed("Disk full");
    });
    rt.frame(0.4);
    assert!(stage_calls(&host).is_empty());
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    rt.frame(0.5);
    assert!(
        !rt.state.downloads.open && rt.state.context_menu.is_none(),
        "{panel}"
    );
    assert_eq!(stage_calls(&host), ["discord.host.bounds"], "{panel}");
    assert_eq!(rt.state.discord_host.reported, bounds);
    assert!(rt.state.discord_host.visible);
    rt.settle_all();
    rt.frame(0.6);
    assert!(stage_calls(&host).is_empty());
}

#[test]
fn leaving_the_tab_hides_the_guest() {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    host.attach(&mut state);
    state.discord_host.apply_status(&ready());
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update(|s, _| {
        s.switch_room(Room::Discord);
    });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.1);
    let _ = host.sent();
    rt.update(|s, _| {
        s.switch_room(Room::Library);
    });
    rt.frame(0.2);
    let calls = host.sent();
    assert!(
        calls.iter().any(|(m, _)| m == "discord.host.hide"),
        "the guest must be hidden when its tab is not the one on screen: {calls:?}"
    );
    std::mem::forget(host);
}

#[test]
fn a_sheet_over_the_tab_hides_the_guest_and_closing_it_shows_it_again() {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    state.settings.reduce_motion = true;
    state.switch_room(Room::Discord);
    host.attach(&mut state);
    state.discord_host.apply_status(&ready());
    let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.1);
    rt.update(|s, tx| s.tick_discord_host(0.2, tx));
    let _ = host.sent();

    // Settings over the Discord tab: the guest's window would cover the sheet.
    click(&mut rt, "nav-settings", 0.2);
    assert!(rt.state.settings_open);
    rt.update(|s, tx| s.tick_discord_host(0.3, tx));
    let calls = host.sent();
    assert!(
        calls.iter().any(|(m, _)| m == "discord.host.hide"),
        "opening Settings over the tab must hide the guest: {calls:?}"
    );

    // Closing the sheet: the tab is the top visible content again.
    click(&mut rt, "settings-back", 0.3);
    assert!(!rt.state.settings_open);
    rt.update(|s, tx| s.tick_discord_host(0.4, tx));
    let calls = host.sent();
    assert!(
        calls.iter().any(|(m, _)| m == "discord.host.bounds"),
        "closing the sheet must show the guest again: {calls:?}"
    );
    std::mem::forget(host);
}

#[test]
fn the_captures_viewer_over_the_tab_hides_the_guest() {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    host.attach(&mut state);
    state.discord_host.apply_status(&ready());
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update(|s, _| {
        s.switch_room(Room::Discord);
    });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.1);
    rt.update(|s, tx| s.tick_discord_host(0.2, tx));
    let _ = host.sent();

    rt.update(|s, tx| {
        s.media.captures_ui.open = true;
        s.tick_discord_host(0.3, tx);
    });
    rt.frame(0.2);
    let calls = host.sent();
    assert!(
        calls.iter().any(|(m, _)| m == "discord.host.hide"),
        "the captures viewer over the tab must hide the guest: {calls:?}"
    );
    std::mem::forget(host);
}

#[test]
fn closing_to_the_tray_hides_the_guest_and_opening_exo_shows_it_again() {
    let host = RecordingHost::start();
    let mut state = AppState::default();
    host.attach(&mut state);
    state.discord_host.apply_status(&ready());
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update(|s, _| {
        s.switch_room(Room::Discord);
    });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.1);
    let _ = host.sent();

    // Exo's window is hidden for the tray: the guest would float alone on the desktop.
    rt.update(|s, tx| crate::on_window_visibility(s, false, tx));
    rt.frame(0.2);
    let calls = host.sent();
    assert!(
        calls.iter().any(|(m, _)| m == "discord.host.hide"),
        "closing to the tray must hide the guest: {calls:?}"
    );

    rt.update(|s, tx| crate::on_window_visibility(s, true, tx));
    rt.frame(0.3);
    let calls = host.sent();
    assert!(
        calls.iter().any(|(m, _)| m == "discord.host.bounds"),
        "opening Exo again must show the guest: {calls:?}"
    );
    std::mem::forget(host);
}

#[test]
fn a_window_rebuilt_for_the_tray_takes_the_guest_with_it() {
    for visible_first in [false, true] {
        let host = RecordingHost::start();
        let mut state = AppState::default();
        host.attach(&mut state);
        state.discord_host.apply_status(&ready());
        state.pc.owner_hwnd = 0x1111;
        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.update(|s, _| {
            s.switch_room(Room::Discord);
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.1);
        let _ = host.sent();

        rt.update(|s, tx| crate::on_window_visibility(s, false, tx));
        rt.frame(0.2);
        let _ = host.sent();

        if visible_first {
            rt.update(|s, tx| crate::on_window_visibility(s, true, tx));
            rt.update(|s, _| s.set_owner_hwnd(0x2222));
        } else {
            rt.update(|s, _| s.set_owner_hwnd(0x2222));
            rt.update(|s, tx| crate::on_window_visibility(s, true, tx));
        }
        rt.frame(0.3);
        let calls = host.sent();
        let last = calls
            .iter()
            .rev()
            .find(|(m, _)| m == "discord.host.bounds")
            .map(|(_, p)| p["hwnd"].as_i64());
        assert_eq!(
            last,
            Some(Some(0x2222)),
            "the guest must follow the rebuilt window (visible first: {visible_first}): {calls:?}"
        );
        std::mem::forget(host);
    }
}

#[test]
fn configure_reply_updates_the_open_tab_before_the_next_poll() {
    let host = RecordingHost::responding(|method, _| {
        (method == "discord.host.configure").then(|| {
            Ok(json!({"ok":true,"status":{"phase":"ready","mode":"overlay","appFound":true}}))
        })
    });
    let mut state = AppState::default();
    host.attach(&mut state);
    state
        .discord_host
        .apply_status(&json!({"enabled":false,"phase":"off"}));
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    click(&mut rt, "nav-discord", 0.1);
    rt.settle_all();
    click(&mut rt, "discord-host-enable", 0.4);
    host.receive(&mut rt);
    rt.frame(0.5);
    rt.settle_all();
    assert!(rt.find("discord-host-off").is_none());
    assert!(rt.find("discord-host-stage").is_some());
    assert!(rt.state.discord_host.found);
}

#[test]
fn opening_discord_can_resume_an_old_hosting_opt_out() {
    let mut enabled = false;
    let host = RecordingHost::responding(move |method, params| match method {
        "discord.host.configure" => {
            enabled = params["enabled"] == true;
            Some(Ok(json!({ "ok": true })))
        }
        "discord.host.status" if enabled => Some(Ok(ready())),
        _ => None,
    });
    let mut state = AppState::default();
    host.attach(&mut state);
    let mut off = ready();
    off["enabled"] = json!(false);
    off["phase"] = json!("off");
    state.discord_host.apply_status(&off);
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    click(&mut rt, "nav-discord", 0.1);
    rt.settle_all();
    assert!(rt.find("discord-host-off").is_some());
    let _ = host.sent();
    click(&mut rt, "discord-host-enable", 0.4);
    let calls = host.sent();
    assert!(
        calls
            .iter()
            .any(|(m, p)| m == "discord.host.configure" && p["enabled"] == json!(true)),
        "Open Discord must enable the official host: {calls:?}"
    );
    host.receive(&mut rt);
    click(&mut rt, "nav-discord", 0.5);
    assert!(!rt.state.settings_open);
    rt.update(|s, tx| s.tick_discord_host(1.6, tx));
    host.receive(&mut rt);
    rt.frame(1.7);
    rt.settle_all();
    rt.frame(1.8);
    assert!(rt.find("discord-host-off").is_none());
    assert!(rt.find("discord-host-stage").is_some());
    assert!(host.sent().iter().any(|(m, _)| m == "discord.host.bounds"));
}

#[test]
fn the_guest_stays_visible_above_the_controller_hints_bar() {
    let rt = hosting(ready());
    let mut rt = rt;
    rt.update(|s, _| s.gamepad_connected = true);
    rt.frame(0.3);
    rt.settle_all();
    rt.frame(0.4);
    let (hints, _) = rt.presented("gamepad-bar").expect("controller hints");
    let (stage, _) = rt.presented("discord-host-stage").expect("guest stage");
    assert!(stage[1] >= exo_kit::TOP_BAR_H);
    assert!(stage[1] + stage[3] <= hints[1] + 0.5);
    assert!(rt.state.discord_host.visible);
    let [_, y, _, h] = rt.state.discord_host.reported.expect("host bounds");
    assert!((y + h) as f32 <= hints[1] * rt.state.window_scale() + 1.0);
}

#[test]
fn returning_to_missing_discord_rediscovers_it_only_when_the_tab_is_uncovered() {
    use tear_pbt::{PropCx, r#gen, property};

    property(
        (r#gen::bool(), r#gen::bool()),
        |_: &mut PropCx<'_>, (failed, covered): (bool, bool)| {
            let host = RecordingHost::start();
            let mut state = AppState::default();
            state.settings.reduce_motion = true;
            host.attach(&mut state);
            let phase = if failed { "failed" } else { "notInstalled" };
            state.discord_host.apply_status(&json!({
                "enabled": true, "phase": phase, "appFound": failed, "running": false,
            }));
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);
            rt.settle_all();
            let assert_entry = |expected| {
                let calls = host.sent();
                assert_eq!(
                    calls
                        .iter()
                        .filter(|(m, p)| { m == "discord.host.status" && p["rediscover"] == true })
                        .count(),
                    expected,
                    "rediscover-on-uncovered-entry (failed={failed}, covered={covered}): {calls:?}"
                );
                assert!(
                    !calls.iter().any(|(m, _)| m == "discord.host.bounds"
                        || m == "discord.host.configure"
                        || m == "discord.host.open"),
                    "entry does not show a guest or require explicit open/configure: {calls:?}"
                );
            };

            click(&mut rt, "nav-discord", 0.1);
            assert!(rt.find(&format!("discord-host-{phase}")).is_some());
            assert_entry(1);
            click(&mut rt, "nav-library", 0.2);
            if covered {
                rt.update(|s, _| {
                    s.switch_room(Room::Discord);
                    s.open_settings();
                });
                rt.frame(3.0);
                rt.settle_all();
                assert!(rt.find("settings-back").is_some());
                assert_entry(0);
                click(&mut rt, "settings-back", 3.1);
            } else {
                click(&mut rt, "nav-discord", 3.1);
            }
            assert_entry(1);
            rt.frame(3.2);
            assert_entry(0);

            rt.update(|s, _| s.discord_host.apply_status(&ready()));
            rt.frame(3.3);
            assert!(rt.find("discord-host-stage").is_some());
            assert!(rt.find(&format!("discord-host-{phase}")).is_none());
            assert!(host.sent().iter().any(|(m, _)| m == "discord.host.bounds"));
        },
    )
    .seed(0xD154)
    .runs(12)
    .failure_dir("none")
    .check();
}

#[test]
fn hosted_surface_follows_the_rendered_shell_layers() {
    use tear_pbt::{PropCx, r#gen, property};

    property(
        r#gen::vec(r#gen::u8_range(0..=2), 1..=8),
        |_: &mut PropCx<'_>, actions: Vec<u8>| {
            let host = RecordingHost::start();
            let mut state = AppState::default();
            state.settings.reduce_motion = true;
            host.attach(&mut state);
            state.discord_host.apply_status(&ready());
            let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(true);
            rt.update(|s, _| {
                s.switch_room(Room::Discord);
            });
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(0.01);
            let _ = host.sent();
            let mut expected = true;
            for (step, action) in actions.into_iter().enumerate() {
                let now = 0.1 + step as f64;
                match action {
                    0 => click(&mut rt, "nav-settings", now),
                    1 => {
                        rt.update(|s, _| s.gamepad_connected = !s.gamepad_connected);
                        rt.frame(now);
                    }
                    _ => {
                        rt.update(|s, tx| crate::on_window_visibility(s, !s.window_visible, tx));
                        rt.frame(now);
                    }
                }
                rt.settle_all();
                rt.frame(now + 0.1);
                let calls = host.sent();
                let should_show = !rt.state.settings_open && rt.state.window_visible;
                if should_show != expected {
                    let method = if should_show {
                        "discord.host.bounds"
                    } else {
                        "discord.host.hide"
                    };
                    assert!(
                        calls.iter().any(|(m, _)| m == method),
                        "visibility-rpc step={step} {method} {calls:?}"
                    );
                }
                assert_eq!(
                    rt.state.discord_host.visible, should_show,
                    "surface-visible step={step}"
                );
                if should_show && let Some((hints, _)) = rt.presented("gamepad-bar") {
                    let [_, y, _, h] = rt.state.discord_host.reported.expect("visible stage");
                    assert!(
                        (y + h) as f32 <= hints[1] * rt.state.window_scale() + 1.0,
                        "hints-uncovered step={step}"
                    );
                }
                expected = should_show;
            }
        },
    )
    .seed(0xD153)
    .runs(48)
    .failure_dir("none")
    .check();
}

#[test]
fn a_failed_status_that_arrives_after_entering_the_tab_rediscovers_once() {
    // `RecordingHost::sent` hands over the calls recorded since the last read.
    let rediscovers = |calls: &[(String, serde_json::Value)]| {
        calls
            .iter()
            .filter(|(m, p)| m == "discord.host.status" && p["rediscover"] == true)
            .count()
    };
    let host = RecordingHost::start();
    let mut state = AppState::default();
    state.settings.reduce_motion = true;
    host.attach(&mut state);
    // The UI still holds a stale "starting" status when the user enters the tab.
    state.discord_host.apply_status(&json!({
        "enabled": true, "phase": "starting", "appFound": true, "running": true,
    }));
    let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);
    rt.settle_all();
    click(&mut rt, "nav-discord", 0.1);
    rt.settle_all();
    let entry = host.sent();
    assert_eq!(
        rediscovers(&entry),
        0,
        "a starting guest is not rediscovered: {entry:?}"
    );

    // The next poll says the engine gave up, while the tab stays open.
    rt.update(|s, _| {
        s.discord_host.apply_status(&json!({
            "enabled": true, "phase": "failed", "appFound": true, "running": false,
        }))
    });
    rt.frame(0.2);
    rt.settle_all();
    rt.frame(0.3);
    rt.settle_all();
    let failed = host.sent();
    assert_eq!(
        rediscovers(&failed),
        1,
        "the failed status must trigger one rediscovery: {failed:?}"
    );
    assert!(
        !failed.iter().any(|(m, _)| m == "discord.host.bounds"),
        "no bounds before the guest is ready: {failed:?}"
    );

    // Rediscovery found the window: ready shows the stage without asking again.
    rt.update(|s, _| s.discord_host.apply_status(&ready()));
    rt.frame(0.4);
    rt.settle_all();
    rt.frame(0.5);
    assert!(rt.find("discord-host-stage").is_some());
    let shown = host.sent();
    assert_eq!(
        rediscovers(&shown),
        0,
        "no second rediscovery once ready: {shown:?}"
    );
    std::mem::forget(host);
}

#[test]
fn disabled_discord_never_falls_back_to_the_drawn_client() {
    use tear_pbt::{PropCx, r#gen, property};

    property(
        r#gen::vec(r#gen::bool(), 1..=6),
        |_: &mut PropCx<'_>, visits: Vec<bool>| {
            let host = RecordingHost::start();
            let mut state = AppState::default();
            host.attach(&mut state);
            state
                .discord_host
                .apply_status(&json!({ "enabled": false, "phase": "off" }));
            let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(true);
            rt.frame(0.0);

            for (index, visit_music) in visits.into_iter().enumerate() {
                let now = 0.2 + index as f64;
                click(
                    &mut rt,
                    if visit_music {
                        "nav-music"
                    } else {
                        "nav-library"
                    },
                    now,
                );
                click(&mut rt, "nav-discord", now + 0.1);
                rt.settle_all();
                assert!(
                    rt.find("discord-host-off").is_some(),
                    "the tab explains hosting is off"
                );
                let page = rt.a11y_json();
                assert!(
                    page.contains("Discord hosting is off"),
                    "disabled-hosting-title"
                );
                assert!(
                    page.contains("Open Discord") && rt.find("discord-host-enable").is_some(),
                    "disabled-hosting-next-step"
                );
                assert!(rt.find("dc-hdr-search-input").is_none(), "no-drawn-discord");
                assert!(rt.find("island-slot").is_none(), "no-call-island");
                assert!(!rt.state.discord_host.visible, "no-visible-discord-guest");
            }

            assert!(
                host.sent().iter().all(|(method, _)| {
                    !method.starts_with("discord.") || method.starts_with("discord.host.")
                }),
                "no-native-discord-rpc"
            );
        },
    )
    .seed(0xD15C)
    .runs(16)
    .failure_dir("none")
    .check();
}

#[test]
fn top_bar_volume_popover_covers_the_guest_at_every_width() {
    let (host, mut rt) = hosted_tab();
    rt.update(|s, _| {
        s.media.playback = Some(exo_rpc::MusicPlayback {
            title: "Silver Path".into(),
            status: "paused".into(),
            can_play: true,
            ..Default::default()
        });
    });
    rt.set_viewport((1280.0, 720.0), 1.0);
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("mini-volume").is_some());
    assert!(rt.presented("mini-volume-slider").is_none());
    let _ = host.sent();
    click(&mut rt, "mini-volume", 1.0);
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("music-volume-popover").is_some());
    assert!(rt.presented("mini-volume-slider").is_some());
    assert!(stage_calls(&host).iter().any(|m| m == "discord.host.hide"));
    rt.set_viewport((1920.0, 1080.0), 1.0);
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("music-volume-popover").is_some());
    assert!(rt.presented("mini-volume-slider").is_some());
    assert!(rt.state.chrome.volume_popup.is_some());
    rt.key(rune::Key::Escape.into());
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("music-volume-popover").is_none());
    assert!(rt.presented("mini-volume-slider").is_none());
    assert!(rt.presented("mini-volume").is_some());
    assert!(
        stage_calls(&host)
            .iter()
            .any(|m| m == "discord.host.bounds")
    );
}

#[test]
fn top_bar_discord_tracks_running_calls_ticks_and_room_navigation() {
    let mut state = AppState::with_demo_games();
    state.room = Room::Library;
    state.settings.reduce_motion = true;
    let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    let absent = |rt: &Runtime<AppState>| {
        assert!(rt.presented("discord-call").is_none());
        assert!(rt.presented("discord-open").is_none());
    };
    exo_kit::proof::settle(&mut rt);
    absent(&rt);
    for (enabled, running) in [(false, true), (true, false), (true, true)] {
        rt.update(|s, _| {
            s.discord_host.apply_status(&json!({
                "enabled":enabled, "phase":"ready", "appFound":true, "running":running
            }))
        });
        exo_kit::proof::settle(&mut rt);
        absent(&rt);
    }
    let start = crate::state::now_unix_ms() - 65_000;
    let call = |rev, ms| exo_rpc::HostEvent::Raw {
        event: "discord.host.call".into(),
        data: json!({"callStartedMs":ms,"callRevision":rev}),
    };
    rt.update(|s, _| assert!(s.apply_host_event(call(1, start))));
    for (second, expected) in [(65, "01:05"), (66, "01:06"), (3601, "1:00:01")] {
        rt.update(|s, tx| {
            s.discord_host
                .tick_call_at(second as f64, start + second * 1000, tx);
        });
        exo_kit::proof::settle(&mut rt);
        assert!(rt.presented("discord-call-live").is_some());
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("discord-call-time")
                    && e.text.as_deref() == Some(expected))
        );
    }
    click(&mut rt, "discord-call", 3.0);
    assert_eq!(rt.state.room, Room::Discord);
    rt.update(|s, _| assert!(s.apply_host_event(call(2, 0))));
    exo_kit::proof::settle(&mut rt);
    absent(&rt);
    rt.update(|s, _| {
        s.discord_host
            .apply_status(&json!({"enabled":true,"phase":"guestQuit","running":false}))
    });
    exo_kit::proof::settle(&mut rt);
    absent(&rt);
}

#[test]
fn top_bar_voice_actions_press_the_host_without_opening_discord() {
    for (key, method, args) in [
        (
            "discord-voice-mute",
            "discord.host.voice.set",
            json!({"mute":true}),
        ),
        (
            "discord-voice-deafen",
            "discord.host.voice.set",
            json!({"deaf":true}),
        ),
        ("discord-voice-leave", "discord.host.voice.leave", json!({})),
    ] {
        let host = RecordingHost::start();
        let mut s = AppState::with_demo_games();
        host.attach(&mut s);
        s.room = Room::Library;
        s.settings.reduce_motion = true;
        let mut status = ready();
        status["callStartedMs"] = json!(crate::state::now_unix_ms() - 65_000);
        status["callRevision"] = json!(1);
        s.discord_host.apply_status(&status);
        s.apply_discord_voice(&json!({
            "link":"ready", "inCall":true, "mute":false, "deaf":false
        }));
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        exo_kit::proof::settle(&mut rt);
        click(&mut rt, key, 1.0);
        assert_eq!(rt.state.room, Room::Library);
        let calls: Vec<_> = host
            .sent()
            .into_iter()
            .filter(|(name, _)| name.starts_with("discord.host.voice."))
            .collect();
        assert_eq!(calls, [(method.to_string(), args)]);
        click(&mut rt, "discord-open", 2.0);
        assert_eq!(rt.state.room, Room::Discord);
    }
}

#[test]
fn a_call_is_centered_in_free_space_and_a_late_status_cannot_revive_it() {
    for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
        let mut state = AppState::with_demo_games();
        state.chrome.top_bar_width = w;
        state.chrome.window_height = h;
        let mut status = ready();
        status["callStartedMs"] = json!(crate::state::now_unix_ms() - 65_000);
        status["callRevision"] = json!(1);
        state.discord_host.apply_status(&status);
        let mut rt = Runtime::new(state, shell::view, (w, h), Env::new(true, 1.0));
        exo_kit::proof::settle(&mut rt);
        let pos = |key| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("missing {key} at {w}"))
                .0
        };
        let nav = pos("nav-capsule");
        let next = pos("titlebar-tools");
        let pill = pos("discord-call");
        assert!((pill[0] + pill[2] * 0.5 - (nav[0] + nav[2] + next[0]) * 0.5).abs() <= 1.0);
        assert!(pill[0] >= nav[0] + nav[2] && pill[0] + pill[2] <= next[0]);
        assert!(rt.find("discord-call-time").is_some());
        click(&mut rt, "discord-call", 0.2);
        assert_eq!(rt.state.room, Room::Discord);
        rt.update(|s, _| {
            s.discord_host
                .apply_call(&json!({"callStartedMs":0,"callRevision":2}));
            s.discord_host.apply_status(&status);
        });
        exo_kit::proof::settle(&mut rt);
        assert!(rt.presented("discord-call").is_none());
    }
}

#[test]
fn settings_omit_automatic_discord_setup() {
    let mut rt = Runtime::new(
        AppState::default(),
        shell::view,
        (1280.0, 800.0),
        Env::new(true, 1.0),
    );
    rt.set_system_reduced_motion(true);
    rt.frame(0.0);

    click(&mut rt, "nav-settings", 0.1);
    rt.settle_all();
    for key in [
        "set-sec-discord",
        "set-discord-app-choose",
        "set-discord-host-enabled",
        "set-discord-mode-child",
    ] {
        assert!(rt.find(key).is_none(), "retired control {key}");
    }
    let settings = rt.a11y_json();
    for retired in [
        "Sign in to Discord",
        "Voice and Video",
        "Exo Voice",
        "Only My Voice",
    ] {
        assert!(!settings.contains(retired), "{retired} is still shown");
    }
}

#[test]
fn a_late_startup_response_cannot_undo_a_newer_discord_activation() {
    let host = RecordingHost::responding(|method, _| match method {
        "app.pendingOpen" => Some(Ok(json!({"room": "library"}))),
        "discord.host.status" => Some(Ok(ready())),
        _ => None,
    });
    let mut state = AppState::default();
    host.attach(&mut state);
    state.discord_host.apply_status(&ready());
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.update(|s, _| {
        s.request_pending_open();
        s.apply_app_open(&json!({"room": "discord"}));
    });
    host.receive(&mut rt);
    exo_kit::proof::settle(&mut rt);
    assert_eq!(rt.state.room, Room::Discord);
    assert!(rt.find("discord-host-stage").is_some());
}

#[test]
fn a_taskbar_discord_open_renders_the_tab_after_cold_start_and_while_running() {
    let host = RecordingHost::responding(|method, _| match method {
        "app.pendingOpen" => Some(Ok(json!({ "room": "discord" }))),
        "discord.host.status" => Some(Ok(ready())),
        _ => None,
    });
    let mut state = AppState::default();
    host.attach(&mut state);
    let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.frame(0.1);

    rt.update(|s, tx| {
        s.request_pending_open();
        s.tick_discord_host(0.6, tx);
    });
    // The recorder can deliver discovery and the startup destination together.
    host.receive(&mut rt);
    if !rt.state.discord_host.asked || rt.state.room != Room::Discord {
        host.receive(&mut rt);
    }
    assert_eq!(rt.state.room, Room::Discord);
    assert_eq!(rt.state.discord_host.phase, "ready");
    rt.frame(0.1);
    rt.settle_all();
    rt.frame(0.1);
    assert!(
        rt.find("discord-host-stage").is_some(),
        "cold taskbar activation rendered Discord"
    );

    click(&mut rt, "nav-library", 0.1);
    rt.settle_all();
    assert!(rt.find("discord-host-stage").is_none());
    rt.update(|s, tx| s.open_palette(tx));
    exo_kit::proof::settle(&mut rt);
    assert!(rt.state.palette_open);
    rt.update(|s, _| {
        s.apply_host_event(exo_rpc::HostEvent::Raw {
            event: "app.open".into(),
            data: json!({ "room": "discord" }),
        });
    });
    assert!(
        !rt.state.palette_open,
        "a taskbar activation must reveal the guest"
    );
    rt.frame(0.1);
    rt.settle_all();
    rt.frame(0.1);
    assert!(
        rt.find("discord-host-stage").is_some(),
        "forwarded taskbar activation rendered Discord"
    );
}

#[test]
#[ignore = "writes Exo-only Discord connection and call proofs to EXO_TOPBAR_PROOFS"]
fn render_hangout_proofs() {
    use exo_kit::proof::{Proof, settle};
    let path =
        std::path::PathBuf::from(std::env::var_os("EXO_TOPBAR_PROOFS").expect("proof directory"));
    std::fs::create_dir_all(&path).unwrap();
    let mut proof = Proof::new();
    for size in [
        (640, 480),
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3440, 1440),
    ] {
        for phase in ["starting", "guestQuit", "notInstalled", "failed", "ready"] {
            let mut state = AppState::with_demo_games();
            state.room = Room::Discord;
            state.chrome.window_focused = true;
            state.window_visible = true;
            state.discord_host.apply_status(
                &json!({"enabled":true,"phase":phase, "appFound":true, "running":phase=="ready"}),
            );
            if phase == "ready" {
                state.discord_host.apply_call(
                    &json!({"callStartedMs":crate::state::now_unix_ms()-78000,"callRevision":2}),
                );
            }
            let mut rt = Proof::runtime(state, shell::view, (size.0 as f32, size.1 as f32), 1.0);
            settle(&mut rt);
            let stage = rt.presented("discord-host-stage").unwrap().0;
            assert!(stage[1] >= exo_kit::TOP_BAR_H && stage[1] + stage[3] <= size.1 as f32 + 0.5);
            if phase == "ready" {
                if size.0 >= 1280 {
                    assert!(rt.presented("discord-call").is_some());
                }
            } else {
                let bounds = rt.presented(&format!("discord-host-{phase}")).unwrap().0;
                assert!(
                    bounds[1] >= stage[1] && bounds[1] + bounds[3] <= stage[1] + stage[3] + 0.5
                );
            }
            proof.save(
                &mut rt,
                size,
                &path.join(format!("discord-{phase}-{}x{}.png", size.0, size.1)),
            );
        }
    }
}
