use crate::{
    shell,
    state::AppState,
    today::{Note, NoteKind, TODAY_KEY},
};
use exo_kit::proof::{Proof, out_dir, settle};
use rune::{Key, Runtime};
#[path = "motion_gate_tests.rs"]
mod gate;

const DT: f64 = 1.0 / 60.0;

fn screen(size: (u32, u32), reduced: bool) -> Runtime<AppState> {
    let mut state = AppState::with_demo_games();
    state.settings.reduce_motion = reduced;
    let mut rt = Proof::runtime(state, shell::view, (size.0 as f32, size.1 as f32), 1.0);
    rt.set_system_reduced_motion(false);
    settle(&mut rt);
    rt
}

const BELL: &str = crate::today::BELL_KEY;

fn notifications(rt: &Runtime<AppState>) -> &'static str {
    if rt.presented(BELL).is_some() {
        BELL
    } else {
        "today-banner-open"
    }
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing button {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(DT);
}

fn post(rt: &mut Runtime<AppState>, id: &str) {
    rt.update(|s, _| {
        assert!(s.today_post(Note {
            id: id.into(),
            kind: NoteKind::Achievement,
            unread: false,
            title: id.into(),
            body: "Night Shift".into(),
            icon: String::new(),
            channel: String::new(),
            at_ms: crate::state::now_unix_ms(),
        }));
    });
    rt.frame(DT);
}

fn transfer(rt: &mut Runtime<AppState>, pct: f64) {
    rt.update(|s, _| {
        s.install_progress = Some(
            serde_json::from_value(serde_json::json!({
                "gameId":"steam:730", "title":"Example", "percent":pct, "isActive":true,
                "phase":"downloading"
            }))
            .unwrap(),
        );
    });
    rt.frame(DT);
}

fn quiet(rt: &mut Runtime<AppState>, action: &str) {
    for _ in 0..12 {
        rt.frame(DT);
    }
    assert!(!rt.animating(), "{action}: motion still active");
    assert!(
        rt.next_wake().is_none_or(|t| t.as_secs_f64() > DT),
        "{action}: imminent wake {:?}; still looping: {:?}",
        rt.next_wake(),
        rt.elements()
            .iter()
            .filter(|e| e.loop_phase.is_some())
            .map(|e| e.key.clone().unwrap_or_default())
            .collect::<Vec<_>>()
    );
    assert!(
        !rt.elements().iter().any(|e| e.exiting),
        "{action}: retained exit"
    );
}

fn at_rest(rt: &Runtime<AppState>, key: &str) {
    let items = rt.elements();
    let item = items
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"));
    assert!(!item.flying && item.scale == 1.0, "{key} flying or scaled");
    assert!(
        item.rect
            .iter()
            .zip(item.target)
            .all(|(a, b)| (a - b).abs() < 0.51),
        "{key} moved: {:?} vs {:?}",
        item.rect,
        item.target
    );
}

#[test]
fn reduced_motion_settles_after_each_shell_interaction() {
    for system in [false, true] {
        let mut rt = screen((1920, 1080), !system);
        rt.set_system_reduced_motion(system);
        rt.frame(DT);
        assert!(rt.state.effective_reduce_motion());
        for (key, shown) in [
            ("nav-music", "room-music"),
            ("nav-library", "room-library"),
            ("gp2-back", "typecast-strip"),
            ("home-all-games", "library-all-games-grid"),
        ] {
            click(&mut rt, key);
            at_rest(&rt, shown);
            at_rest(&rt, "nav-active-pill");
            quiet(&mut rt, key);
            assert!(rt.presented(shown).is_some(), "{key}: missing {shown}");
        }
        let (x, y) = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .find_map(|key| {
                key.starts_with("grid-tile-")
                    .then(|| rt.find(&key))
                    .flatten()
            })
            .expect("visible grid tile");
        rt.pointer_move(x, y);
        rt.frame(DT);
        rt.pointer_move(1.0, 1.0);
        quiet(&mut rt, "grid hover");
        post(&mut rt, "Explorer");
        quiet(&mut rt, "banner");
        assert!(rt.presented("today-banner").is_some());
        for (key, panel) in [
            (TODAY_KEY, "today-panel"),
            ("top-capture-btn", "exo-ctx-menu"),
            ("nav-settings", "settings-modal"),
        ] {
            click(&mut rt, key);
            at_rest(&rt, panel);
            quiet(&mut rt, key);
            assert!(rt.presented(panel).is_some(), "{key}: missing {panel}");
            rt.key(Key::Escape.into());
            quiet(&mut rt, "escape");
            assert!(rt.presented(panel).is_none(), "stuck {panel}");
        }
        transfer(&mut rt, 0.0);
        quiet(&mut rt, "indeterminate transfer");
        assert!(rt.presented("top-downloads-activity").is_some());
        assert!(
            !rt.elements().iter().any(|e| e.loop_phase.is_some()),
            "reduced activity registered a loop"
        );
    }
}

fn active(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[tear_pbt::test(runs = 12)]
fn interrupted_shell_transitions() {
    use tear_pbt::prelude::*;
    property(r#gen::vec(r#gen::u8_range(0..=5), 2..=7), |_, steps| {
        let mut rt = screen((1920, 1080), false);
        let mut music = false;
        for (i, step) in steps.into_iter().enumerate() {
            match step {
                0..=2 => {
                    let (button, panel) = [
                        (TODAY_KEY, "today-panel"),
                        ("top-capture-btn", "exo-ctx-menu"),
                        ("nav-settings", "settings-modal"),
                    ][step as usize];
                    click(&mut rt, button);
                    assert!(active(&rt, panel), "opened {panel}");
                    rt.key(Key::Escape.into());
                    rt.frame(DT);
                    assert!(!active(&rt, panel), "dismissed {panel}");
                }
                3 => {
                    music = !music;
                    click(&mut rt, if music { "nav-music" } else { "nav-library" });
                }
                4 => {
                    let (x, y) = rt.find("nav-music").unwrap();
                    rt.pointer_move(x, y);
                    rt.frame(DT);
                    rt.pointer_move(1.0, 1.0);
                    rt.frame(DT);
                }
                _ => {
                    let title = format!("Award {i}");
                    post(&mut rt, &title);
                    let elements = rt.elements();
                    let titles: Vec<_> = elements
                        .iter()
                        .filter(|e| e.key.as_deref() == Some("today-banner-title"))
                        .filter_map(|e| e.text.as_deref())
                        .collect();
                    assert_eq!(titles, [title.as_str()], "only current banner");
                }
            }
            let elements = rt.elements();
            let rooms: Vec<_> = elements
                .iter()
                .filter(|e| matches!(e.key.as_deref(), Some("room-music" | "room-library")))
                .collect();
            assert_eq!(rooms.len(), 1, "one room on screen");
            assert_eq!(
                rooms[0].key.as_deref(),
                Some(if music { "room-music" } else { "room-library" }),
                "current room"
            );
            assert_eq!(rooms[0].opacity, 1.0, "no room bleed");
            for key in [
                "nav-active-pill",
                "today-panel",
                "exo-ctx-menu",
                "settings-modal",
                "today-banner",
            ] {
                assert!(
                    elements
                        .iter()
                        .filter(|e| e.key.as_deref() == Some(key))
                        .count()
                        <= 1,
                    "duplicate {key}"
                );
            }
        }
        for _ in 0..40 {
            rt.frame(DT);
        }
        quiet(&mut rt, "interruption");
        for panel in ["today-panel", "exo-ctx-menu", "settings-modal"] {
            assert!(rt.presented(panel).is_none(), "stuck {panel}");
        }
        let selected = if music { "nav-music" } else { "nav-library" };
        assert_eq!(
            rt.presented("nav-active-pill").unwrap().0,
            rt.presented(selected).unwrap().0,
            "pill landed"
        );
    })
    .example(vec![3, 5, 3, 0, 0, 1, 1, 2, 2, 4])
    .check();
}

#[test]
fn reduced_motion_stops_active_download_loops_in_place() {
    let mut rt = screen((1920, 1080), false);
    transfer(&mut rt, 0.0);
    click(&mut rt, "top-downloads-btn");
    // Off the button: its tooltip (half a second after the pointer rests, then a short fade) is
    // a wake of its own, and this test counts only what the transfer's loops leave behind.
    rt.pointer_move(1.0, 1.0);
    settle(&mut rt);
    let count = |rt: &Runtime<AppState>| {
        rt.elements()
            .iter()
            .filter(|e| e.loop_phase.is_some())
            .count()
    };
    assert!(count(&rt) >= 2);
    rt.update(|s, _| s.settings.reduce_motion = true);
    quiet(&mut rt, "downloads preference");
    for key in ["top-downloads-activity", "dl-activity-steam:730"] {
        assert!(rt.presented(key).is_some(), "lost {key}");
    }
    assert_eq!(count(&rt), 0);
    rt.update(|s, _| s.settings.reduce_motion = false);
    rt.frame(DT);
    assert!(count(&rt) >= 2);
    rt.set_system_reduced_motion(true);
    quiet(&mut rt, "system preference during transfer");
    assert_eq!(count(&rt), 0);
    rt.set_system_reduced_motion(false);
    rt.frame(DT);
    assert!(count(&rt) >= 2);
    transfer(&mut rt, 54.0);
    settle(&mut rt);
    quiet(&mut rt, "determinate transfer");
    assert_eq!(count(&rt), 0);
}

#[test]
fn a_banner_interrupting_a_room_switch_never_paints_over_the_clock() {
    let mut rt = screen((1280, 720), false);
    transfer(&mut rt, 54.0);
    settle(&mut rt);
    assert!(rt.presented("top-today-weather").is_some());
    click(&mut rt, "nav-music");
    post(&mut rt, "Explorer");
    for i in 0..18 {
        rt.frame(DT);
        let (banner, _) = rt.presented("today-banner").unwrap();
        let (clock, _) = rt.presented("titlebar-today").unwrap();
        assert!(
            banner[0] + banner[2] <= clock[0] + 0.5,
            "frame {i}: banner {banner:?} obscures clock {clock:?}"
        );
        assert!(
            !rt.elements().iter().any(|e| matches!(
                e.key.as_deref(),
                Some("top-today-weather" | "top-today-temp")
            )),
            "frame {i}: outgoing temperature over the time"
        );
        assert!(rt.presented("top-today-time").is_some());
    }
    click(&mut rt, TODAY_KEY);
    rt.frame(DT);
    assert!(rt.presented("top-today-weather").is_some());
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("today-banner-body")),
        "old banner over restored weather"
    );
    assert!(rt.presented("today-note-Explorer").is_none());
}

#[tear_pbt::test(runs = 6)]
fn a_full_open_history_keeps_every_arrival_reachable() {
    use tear_pbt::prelude::*;
    property(r#gen::u8_range(1..=4), |_, count| {
        let mut rt = screen((1280, 720), true);
        for i in 0..30 {
            post(&mut rt, &format!("old-{i}"));
        }
        settle(&mut rt);
        assert!(rt.presented("top-today-dot").is_none());
        assert!(!rt.a11y_json().contains("new notification"));
        assert_eq!(rt.state.today.unseen(), 30);
        let opener = notifications(&rt);
        click(&mut rt, opener);
        settle(&mut rt);
        let bottom = |rt: &mut Runtime<AppState>| {
            let y = rt.scroll_max_f64("message-scroll").unwrap().1;
            rt.update(|_, tx| tx.scroll_to_instant("message-scroll", 0.0, y as f32));
            settle(rt);
        };
        bottom(&mut rt);
        let target = "message-row-old-0";
        let point = rt.find(target).expect("oldest visible row");
        rt.pointer_move(point.0, point.1);
        for i in 0..count {
            post(&mut rt, &format!("new-{i}"));
            assert_eq!(rt.find(target), Some(point), "pointer target moved");
        }
        settle(&mut rt);
        assert_eq!(
            rt.find(target),
            Some(point),
            "pointer target after settling"
        );
        assert_eq!(
            rt.state.today.unseen(),
            30 + usize::from(count),
            "kept while open"
        );
        assert!(rt.presented("top-today-dot").is_none(), "no stale dot");
        assert!(
            !rt.a11y_json().contains("new notification"),
            "no stale count"
        );
        bottom(&mut rt);
        let panel = rt.presented("message-scroll").unwrap().0;
        for i in 0..count {
            let key = format!("message-row-new-{i}");
            let (_, y) = rt.find(&key).expect("arrival in open panel");
            assert!(
                (panel[1]..panel[1] + panel[3]).contains(&y),
                "arrival in viewport"
            );
        }
        rt.key(Key::Escape.into());
        settle(&mut rt);
        let opener = notifications(&rt);
        click(&mut rt, opener);
        settle(&mut rt);
        let newest = format!("message-row-new-{}", count - 1);
        assert!(
            rt.presented(&newest).unwrap().0[1] < rt.presented("message-row-old-29").unwrap().0[1],
            "newest first"
        );
    })
    .check();
}

#[test]
fn resizing_during_a_room_switch_preserves_the_banner() {
    let mut rt = screen((1280, 720), false);
    rt.poll = Some(|s, now, tx| s.tick_ui(now, tx) | s.tick_today(now, tx));
    click(&mut rt, "nav-music");
    post(&mut rt, "Explorer");
    assert!(rt.presented("today-banner").is_some());
    rt.set_viewport((640.0, 720.0), 1.0);
    rt.frame(DT);
    rt.frame(DT);
    assert!(rt.presented("today-banner").is_some());
    rt.set_viewport((1280.0, 720.0), 1.0);
    for _ in 0..24 {
        rt.frame(DT);
        assert!(
            rt.presented("today-banner").is_some(),
            "banner lost on resize"
        );
    }
    click(&mut rt, "nav-library");
    settle(&mut rt);
    assert!(rt.presented("today-banner").is_some());
    assert_eq!(rt.state.today.unseen(), 1);
    assert!(rt.presented("top-today-dot").is_none());
    assert!(!rt.a11y_json().contains("new notification"));
    click(&mut rt, "today-banner-open");
    settle(&mut rt);
    assert!(rt.presented("message-row-Explorer").is_some());
    assert_eq!(rt.state.today.unseen(), 1);
    assert!(rt.presented("top-today-dot").is_none());
}

#[test]
fn resizing_away_a_hovered_banner_releases_its_hold() {
    let mut rt = screen((1920, 1080), false);
    rt.poll = Some(|s, now, tx| s.tick_ui(now, tx) | s.tick_today(now, tx));
    post(&mut rt, "Explorer");
    settle(&mut rt);
    let (x, y) = rt.find("today-banner-open").unwrap();
    rt.pointer_move(x, y);
    rt.frame(DT);
    assert!(rt.state.today.banner_hover);
    assert!(
        rt.next_wake().is_none_or(|t| t.as_secs_f64() < 1.0),
        "banner wake while hovered: {:?}",
        rt.next_wake()
    );
    rt.set_viewport((640.0, 720.0), 1.0);
    rt.frame(DT);
    rt.frame(DT);
    assert!(
        !rt.state.today.banner_hover,
        "relocated {:?} bar {} {:?}",
        rt.presented("today-banner"),
        rt.state.chrome.top_bar_width,
        rt.state.today
    );
    let before = rt.clock();
    rt.frame(15.5);
    assert!(
        rt.state.today.banner.is_none(),
        "before={before}, after={}, state={:?}",
        rt.clock(),
        rt.state.today
    );
    rt.set_viewport((1920.0, 1080.0), 1.0);
    for _ in 0..40 {
        rt.frame(DT);
    }
    quiet(&mut rt, "reveal");
    assert!(
        rt.presented("today-banner-body").is_none(),
        "old banner flashed after resize"
    );
    assert_eq!(rt.state.today.unseen(), 1);
}

#[test]
fn opening_today_retires_the_banner_deadline() {
    let mut rt = screen((1920, 1080), true);
    rt.poll = Some(|s, now, tx| s.tick_ui(now, tx) | s.tick_today(now, tx));
    post(&mut rt, "Explorer");
    rt.frame(DT);
    assert!(rt.presented("today-banner").is_some());
    assert!(rt.next_wake().is_some());
    click(&mut rt, TODAY_KEY);
    quiet(&mut rt, "read banner");
    assert!(rt.presented("today-note-Explorer").is_none());
    assert!(rt.presented("message-count").is_some());
    assert!(
        rt.next_wake().is_none(),
        "stale banner wake: {:?}",
        rt.next_wake()
    );
}

#[test]
fn glass_hover_releases_promptly_and_stays_still_after_reduce_motion() {
    let _glass = exo_kit::glass::compositor();
    let mut rt = screen((1920, 1080), false);
    click(&mut rt, "nav-library");
    settle(&mut rt);
    let (x, y) = rt.find("typecast-details").unwrap();
    let scale = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("typecast-details"))
            .unwrap()
            .scale
    };
    let rest = scale(&rt);
    rt.pointer_move(x, y);
    for _ in 0..18 {
        rt.frame(DT);
    }
    assert!(scale(&rt) > rest, "glass responds to hover");
    rt.pointer_move(1.0, 1.0);
    for _ in 0..13 {
        rt.frame(DT);
        assert!(scale(&rt) >= rest, "release dipped below resting size");
    }
    assert!(
        (scale(&rt) - rest).abs() < 0.0001,
        "no long tail on release"
    );
    rt.pointer_move(x, y);
    rt.frame(DT);
    rt.update(|s, _| s.settings.reduce_motion = true);
    quiet(&mut rt, "glass preference changed");
    assert_eq!(scale(&rt), rest);
    exo_kit::glass::uninstall();
}

#[test]
fn running_motion_does_not_allocate_or_resubmit_wakes_on_each_poll() {
    thread_local! {
        static SAMPLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let mut rt = screen((1920, 1080), false);
    rt.poll = Some(|s, now, tx| {
        let (changed, ops, bytes) = crate::bench_harness::measure_thread_allocs(|| {
            s.tick_boot_intro(now, tx) | s.tick_today(now, tx)
        });
        if now > 0.25 && now < 0.55 {
            SAMPLED.set(true);
            assert!(tx.requested().keyed_wakes().next().is_none());
            assert!(tx.requested().wakes().next().is_none());
            assert_eq!(
                ops, 0,
                "motion poll at {now}: {ops} allocations ({bytes} bytes)"
            );
        }
        changed
    });
    post(&mut rt, "Explorer");
    rt.update(|s, _| {
        s.status = crate::state::HostStatus::Connected;
        s.boot.bootstrapped_frames = Some(0);
        s.whats_new.boot_hold_active = false;
        s.boot.intro = crate::boot::BootIntro::Playing { start: 0.0 };
    });
    while rt.clock() < 0.55 {
        rt.frame(DT);
    }
    assert!(
        SAMPLED.replace(false),
        "no motion poll in the measurement window"
    );
    assert!(rt.presented("intro-bar-0").is_some());
    assert!(rt.animating());
    click(&mut rt, "boot-intro");
    assert_eq!(rt.state.boot.intro, crate::boot::BootIntro::Done);
}

#[test]
fn transfer_digits_hold_the_buttons_in_place() {
    let mut rt = screen((1280, 720), true);
    click(&mut rt, "gp2-back");
    settle(&mut rt);
    click(&mut rt, "home-all-games");
    transfer(&mut rt, 9.0);
    settle(&mut rt);
    let bounds = |rt: &Runtime<AppState>| {
        ["top-downloads-btn", "top-today", "nav-settings"].map(|key| rt.presented(key).unwrap().0)
    };
    let start = bounds(&rt);
    for pct in [10.0, 99.0, 100.0] {
        transfer(&mut rt, pct);
        settle(&mut rt);
        assert!(rt.a11y_json().contains(&format!("{pct}%")));
        assert_eq!(bounds(&rt), start);
    }
}

fn open_history(rt: &mut Runtime<AppState>) {
    post(rt, "Explorer");
    rt.update(|s, tx| {
        s.tick_today(crate::today::BANNER_SECS + 0.1, tx);
    });
    settle(rt);
    click(rt, BELL);
    settle(rt);
    let (x, y) = rt.find("message-row-Explorer").expect("notification");
    rt.pointer_move(x, y);
    rt.frame(DT);
}

#[test]
fn incoming_notes_do_not_replace_the_target_under_the_pointer() {
    let mut rt = screen((1920, 1080), false);
    open_history(&mut rt);
    let at = |rt: &Runtime<AppState>, key| rt.presented(key).unwrap().0[1];
    let first = at(&rt, "message-row-Explorer");
    post(&mut rt, "Summit");
    post(&mut rt, "North Star");
    settle(&mut rt);
    assert_eq!(at(&rt, "message-row-Explorer"), first);
    assert!(at(&rt, "message-row-Summit") < at(&rt, "message-row-North Star"));
    rt.key(Key::Escape.into());
    settle(&mut rt);
    click(&mut rt, BELL);
    settle(&mut rt);
    assert_eq!(at(&rt, "message-row-North Star"), first);
    let original = at(&rt, "message-row-Explorer");
    post(&mut rt, "Burst 0");
    settle(&mut rt);
    let early = at(&rt, "message-row-Burst 0");
    let (x, y) = rt.find("message-row-Burst 0").unwrap();
    rt.pointer_move(x, y);
    for i in 1..64 {
        post(&mut rt, &format!("Burst {i}"));
    }
    settle(&mut rt);
    assert_eq!(at(&rt, "message-row-Explorer"), original);
    assert_eq!(at(&rt, "message-row-Burst 0"), early);
    for i in 0..64 {
        assert!(rt.presented(&format!("message-row-Burst {i}")).is_some());
    }
    rt.key(Key::Escape.into());
    settle(&mut rt);
    assert_eq!(rt.state.today.notes.len(), 30);
    click(&mut rt, BELL);
    settle(&mut rt);
    assert_eq!(at(&rt, "message-row-Burst 63"), first);
}

#[test]
#[ignore = "writes reduced motion proof PNGs"]
fn render_motion_reduced() {
    let dir = out_dir("exo-motion-proofs");
    let mut proof = Proof::new();
    for size in [(1280, 720), (1920, 1080), (2560, 1440)] {
        let mut rt = screen(size, true);
        transfer(&mut rt, 0.0);
        click(&mut rt, "top-downloads-btn");
        settle(&mut rt);
        proof.save(
            &mut rt,
            size,
            &dir.join(format!("downloads-{}x{}.png", size.0, size.1)),
        );
    }
}

#[test]
#[ignore = "writes in-flight motion proof PNGs"]
fn render_motion_timing() {
    let dir = out_dir("exo-motion-proofs");
    let mut proof = Proof::new();
    for size in [(1280, 720), (1920, 1080), (2560, 1440)] {
        let mut rt = screen(size, false);
        click(&mut rt, "nav-music");
        post(&mut rt, "Explorer");
        rt.frame(DT);
        proof.save(
            &mut rt,
            size,
            &dir.join(format!("pill-banner-{}x{}.png", size.0, size.1)),
        );
        click(&mut rt, "top-capture-btn");
        rt.frame(DT);
        rt.frame(DT);
        proof.save(
            &mut rt,
            size,
            &dir.join(format!("menu-{}x{}.png", size.0, size.1)),
        );
    }
}

#[test]
#[ignore = "writes targeted motion proof PNGs"]
fn render_motion_interactions() {
    let dir = out_dir("exo-motion-proofs");
    let mut proof = Proof::new();
    for size in [(1280, 720), (1920, 1080), (2560, 1440)] {
        let mut rt = screen(size, false);
        click(&mut rt, "home-all-games");
        transfer(&mut rt, 9.0);
        settle(&mut rt);
        open_history(&mut rt);
        post(&mut rt, "Summit");
        settle(&mut rt);
        proof.save(
            &mut rt,
            size,
            &dir.join(format!("history-{}x{}.png", size.0, size.1)),
        );
    }
}

#[test]
fn reduced_motion_lands_live_capsules_after_each_change() {
    let mut rt = screen((1920, 1080), true);
    rt.frame(DT);
    transfer(&mut rt, 42.0);
    at_rest(&rt, "titlebar-tools");
    quiet(&mut rt, "download appears");
    rt.update(|s, tx| {
        s.install_progress = None;
        s.today_discord_note(&serde_json::json!({"id":"1","title":"Mika","body":"Ready?"}));
        tx.animated();
    });
    rt.frame(DT);
    at_rest(&rt, "titlebar-tools");
    at_rest(&rt, "today-banner");
    quiet(&mut rt, "preview");
    rt.update(|s, tx| {
        s.tick_today(s.clock_secs() + 6.1, tx);
    });
    rt.frame(DT);
    at_rest(&rt, BELL);
    at_rest(&rt, "titlebar-today");
    assert!(rt.presented("today-banner-body").is_none());
    quiet(&mut rt, "waiting");
    click(&mut rt, BELL);
    at_rest(&rt, "message-card");
    quiet(&mut rt, "open");
    rt.key(Key::Escape.into());
    rt.frame(DT);
    at_rest(&rt, BELL);
    quiet(&mut rt, "dismiss");
    click(&mut rt, BELL);
    click(&mut rt, "message-read");
    quiet(&mut rt, "read");
    assert!(rt.presented("today-banner").is_none() && rt.presented(BELL).is_none());

    rt.update(|s, tx| {
        s.discord_host.apply_status(&serde_json::json!({
            "enabled":true, "phase":"ready","appFound":true, "running":true,
            "callRevision":1, "callStartedMs":crate::state::now_unix_ms()-65000
        }));
        s.apply_discord_voice(
            &serde_json::json!({"link":"ready","inCall":true,"mute":false,"deaf":false}),
        );
        s.today_discord_note(&serde_json::json!({"id":"2","title":"Rowan","body":"In the lobby"}));
        tx.animated();
    });
    rt.frame(DT);
    at_rest(&rt, "discord-call");
    quiet(&mut rt, "in-call preview");
    rt.update(|s, tx| {
        s.tick_today(s.clock_secs() + 6.1, tx);
    });
    rt.frame(DT);
    at_rest(&rt, "message-count");
    quiet(&mut rt, "in-call waiting");
    click(&mut rt, "today-banner-open");
    at_rest(&rt, "message-card");
    quiet(&mut rt, "in-call card");
}

#[test]
fn live_capsules_resize_in_place_without_moving_capture() {
    let mut rt = screen((1920, 1080), false);
    rt.frame(DT);
    let rect = |rt: &Runtime<AppState>, key: &str| {
        rt.presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0
    };
    let capture = rect(&rt, "top-capture-btn")[0];
    let idle = rect(&rt, "titlebar-tools")[2];
    rt.update(|s, tx| {
        s.apply_host_event_with_tx(
            exo_rpc::HostEvent::InstallProgress(exo_rpc::InstallProgress {
                game_id: Some("steam:730".into()),
                percent: 40.0,
                is_active: true,
                ..Default::default()
            }),
            Some(tx),
        );
    });
    rt.frame(DT);
    let joining = rect(&rt, "titlebar-tools")[2];
    for _ in 0..24 {
        rt.frame(DT);
        let x = rect(&rt, "top-capture-btn")[0];
        assert!((x - capture).abs() < 0.6, "Capture moved: {capture} to {x}");
    }
    settle(&mut rt);
    let busy = rect(&rt, "titlebar-tools")[2];
    assert!(
        joining >= idle - 0.5 && joining < busy - 1.0,
        "{idle} {joining} {busy}"
    );
    rt.update(|s, tx| {
        s.today_discord_note(&serde_json::json!({"id":"1","title":"Mika","body":"Ready?"}));
        tx.animated();
    });
    settle(&mut rt);
    rt.frame(DT);
    let preview = rect(&rt, "today-banner");
    let bell = rect(&rt, BELL);
    let beside_bell = rect(&rt, "top-capture-btn")[0];
    assert!(
        (capture - beside_bell - bell[2] - exo_kit::CAPTION_BUTTON_GAP).abs() < 0.6,
        "Capture gives the bell its width once: {capture} to {beside_bell} for {bell:?}"
    );
    rt.update(|s, tx| {
        s.tick_today(s.clock_secs() + 6.1, tx);
    });
    for _ in 0..24 {
        rt.frame(DT);
        let x = rect(&rt, "top-capture-btn")[0];
        assert!(
            (x - beside_bell).abs() < 0.6,
            "Capture moved when the preview ended: {beside_bell} to {x}"
        );
    }
    settle(&mut rt);
    assert!(rt.presented("today-banner").is_none(), "{preview:?}");
    assert_eq!(rect(&rt, BELL), bell, "the bell stays where it was");
    click(&mut rt, BELL);
    settle(&mut rt);
    let open = rect(&rt, "today-banner");
    let today = rect(&rt, "titlebar-today");
    assert!(
        open[1] >= today[1] + today[3] && (open[0] + open[2] - today[0] - today[2]).abs() < 1.0,
        "the card opens under the capsule: {today:?} {open:?}"
    );
    assert_eq!(rect(&rt, BELL), bell);
    assert!((rect(&rt, "top-capture-btn")[0] - beside_bell).abs() < 0.6);
}

#[test]
fn the_bell_joins_the_today_capsule_without_covering_capture() {
    let mut rt = screen((1920, 1080), false);
    rt.frame(DT);
    assert!(rt.presented(BELL).is_none());
    post(&mut rt, "Explorer");
    for i in 0..24 {
        let (tools, _) = rt.presented("titlebar-tools").unwrap();
        let (today, _) = rt.presented("titlebar-today").unwrap();
        let (bell, _) = rt.presented(BELL).unwrap();
        assert!(
            tools[0] + tools[2] <= today[0] + 0.5,
            "frame {i}: Capture {tools:?} under the capsule {today:?}"
        );
        assert!(
            bell[0] >= today[0] && bell[0] + bell[2] <= today[0] + today[2],
            "frame {i}: {bell:?} in {today:?}"
        );
        rt.frame(DT);
    }
}
