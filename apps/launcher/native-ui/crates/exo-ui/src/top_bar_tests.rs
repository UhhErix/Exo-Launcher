//! Exercise the zoomed shell, including the first layout after a resize.
use crate::{
    music, shell,
    state::{AppState, Room},
};
use exo_kit::{
    TOP_BAR_CAPSULE_GAP as GAP, TOP_BAR_ROOM_INSET,
    proof::{Proof, out_dir, settle},
};
use rune::{Env, Runtime};
use serde_json::json;

const SIZES: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)];
const STATES: [(&str, bool, bool); 4] = [
    ("idle", false, false),
    ("playing", true, false),
    ("call", false, true),
    ("both", true, true),
];

fn library(track: bool, call: bool) -> AppState {
    let mut s = AppState::with_demo_games();
    s.room = Room::Library;
    s.settings.reduce_motion = true;
    s.library_all_games = true;
    s.media.music_volume = 0.64;
    s.media.music_volume_known = true;
    s.media.playback = track.then(|| exo_rpc::MusicPlayback {
        title: "Silver Path".into(),
        artist: "Ember Foundry".into(),
        status: "playing".into(),
        can_pause: true,
        can_prev: true,
        can_next: true,
        can_seek: true,
        duration_ms: Some(238_000),
        position_ms: Some(102_000),
        ..Default::default()
    });
    s.discord_host.apply_status(&json!({
        "enabled": true, "phase": if call { "ready" } else { "guestQuit" },
        "appFound": true, "running": call, "callRevision": 1,
        "callStartedMs": if call { crate::state::now_unix_ms() - 145_000 } else { 0 }
    }));
    if call {
        s.apply_discord_voice(&json!({
            "link":"ready", "inCall":true, "mute":false, "deaf":false
        }));
    }
    s
}

fn geometry(rt: &Runtime<AppState>, track: bool, call: bool) {
    let w = rt.viewport().0;
    let at = |k: &str| {
        rt.presented(k)
            .unwrap_or_else(|| panic!("missing {k} at {w}"))
            .0
    };
    let near = |a: f32, b: f32| assert!((a - b).abs() <= 1.0, "{w}: {a} != {b}");
    let right = |r: [f32; 4]| r[0] + r[2];
    let search = at("titlebar-left");
    let button = at("search-capsule");
    let settings = at("nav-settings");
    near(button[0], search[0] + exo_kit::CAPTION_CAPSULE_PAD);
    match rt.presented("search-name") {
        Some((name, _)) => assert!(
            button[2] > exo_kit::CAPTION_BUTTON_WIDTH
                && name[0] > button[0]
                && right(name) < right(button),
            "{w}: the name {name:?} sits inside Search {button:?}"
        ),
        None => near(button[2], exo_kit::CAPTION_BUTTON_WIDTH),
    }
    near(settings[0] - right(button), exo_kit::CAPTION_BUTTON_GAP);
    near(
        right(settings) + exo_kit::CAPTION_CAPSULE_PAD,
        right(search),
    );
    let nodes = rt.elements();
    let parent = |key| {
        nodes
            .iter()
            .find(|n| n.key.as_deref() == Some(key))
            .unwrap()
            .parent
    };
    assert_eq!(parent("search-capsule"), parent("nav-settings"));
    let nav = at("nav-capsule");
    let tools = at("titlebar-tools");
    let caption = at("titlebar-window");
    near(at("top-bar")[3], 48.0);
    near(search[0], 8.0);

    assert!(
        (nav[0] + nav[2] * 0.5 - w * 0.5).abs() <= 0.51,
        "{nav:?} at {w}"
    );
    near(right(caption), w - 8.0);
    let today = rt.presented("titlebar-today").map(|(r, _)| r);
    let mut row = vec![search, nav, tools, caption];
    near(caption[0] - right(today.unwrap_or(tools)), GAP);
    if let Some(today) = today {
        near(today[0] - right(tools), GAP);
        row.push(today);
    }
    let left_call = call && at("discord-call")[0] < nav[0];
    let mini = rt.presented("music-mini-player").map(|(r, _)| r);
    let left_note = rt
        .presented("today-banner")
        .map(|(r, _)| r)
        .filter(|r| r[0] < nav[0]);
    let beside_music = if left_call {
        Some(at("discord-call"))
    } else {
        left_note
    };
    let (before, after) = if left_call {
        (mini.unwrap_or(search), nav)
    } else {
        (nav, tools)
    };
    for (key, expected, left, next, cap) in [
        (
            "music-mini-player",
            track,
            search,
            beside_music.unwrap_or(nav),
            640.0,
        ),
        ("discord-call", call, before, after, 480.0),
    ] {
        assert_eq!(rt.presented(key).is_some(), expected, "{key} at {w}");
        if expected {
            let r = at(key);
            row.push(r);
            near(r[2], (next[0] - right(left) - 2.0 * GAP).min(cap));
            near(r[0] + r[2] * 0.5, (next[0] + right(left)) * 0.5);
            if r[2] < cap - 0.5 {
                near(r[0] - right(left), GAP);
                near(next[0] - right(r), GAP);
            }
        }
    }
    row.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let reading = rt
        .presented("message-preview")
        .and(rt.presented("discord-call"))
        .map(|(r, _)| r);
    for r in &row {
        near(r[1], 8.0);
        if reading == Some(*r) {
            assert!(r[3] >= 31.0, "{w}: {r:?}");
        } else {
            near(r[3], 32.0);
        }
    }
    for pair in row.windows(2) {
        assert!(right(pair[0]) + GAP <= pair[1][0] + 1.0, "{w}: {pair:?}");
    }
    for key in ["win-min", "win-max", "win-close"] {
        let r = at(key);
        near(r[2], 28.0);
        near(r[3], 24.0);
        near(r[1], 12.0);
        assert!(r[0] >= caption[0] && right(r) <= right(caption) + 0.5);
    }
    for room in Room::NAV_TABS {
        let tab = at(room.key());
        near(tab[1], 12.0);
        near(tab[3], 24.0);
    }
    if call {
        let pill = at("discord-call");

        let open = at("discord-open");
        assert!(right(at("discord-call-time")) <= right(open) + 0.5);
        let mut end = right(open);
        for key in [
            "discord-voice-mute",
            "discord-voice-deafen",
            "discord-voice-leave",
        ] {
            let button = at(key);
            near(
                button[0] - end,
                if key == "discord-voice-mute" && pill[2] < 210.0 {
                    2.0
                } else {
                    4.0
                },
            );
            near(button[1] - pill[1], 4.0);
            near(button[2], 24.0);
            near(button[3], 24.0);
            end = right(button);
        }
        near(right(pill) - end, 4.0);
    } else {
        assert!(rt.presented("discord-voice-controls").is_none());
    }
    if track {
        let mini = at("music-mini-player");
        let mut end = mini[0];
        for key in [
            "mini-open-music",
            "mini-text-seek",
            "mini-controls",
            "mini-seek",
            "mini-like",
            "mini-toggle-compact",
            "mini-volume",
        ] {
            if let Some((r, _)) = rt.presented(key) {
                if key == "mini-seek" && r[3] < 20.0 {
                    let rail = at("mini-seek/bar");
                    assert!(r[3] >= 16.0 && rail[0] >= mini[0] && right(rail) <= right(mini));
                    for other in [
                        "mini-open-music",
                        "mini-cover",
                        "mini-title",
                        "mini-artist",
                        "mini-prev",
                        "mini-toggle",
                        "mini-next",
                        "mini-volume",
                    ] {
                        if let Some((control, _)) = rt.presented(other) {
                            assert!(
                                control[1] + control[3] <= rail[1],
                                "{w}: {other} {control:?} overlaps {rail:?}"
                            );
                        }
                    }
                    continue;
                }
                assert!(
                    r[0] >= end - 0.5
                        && right(r) <= right(mini) + 0.5
                        && r[2] >= 24.0
                        && r[3] >= 24.0,
                    "{w}: {key} {r:?} after {end} inside {mini:?}"
                );
                end = right(r);
            }
        }
        for key in [
            "mini-prev",
            "mini-next",
            "mini-toggle",
            "mini-toggle-medium",
        ] {
            if let Some((r, _)) = rt.presented(key) {
                assert!(r[2] >= 24.0 && r[3] >= 24.0, "{w}: {key} {r:?}");
            }
        }
        if rt.presented("mini-art").is_some() {
            near(at("mini-cover")[2], 24.0);
            near(at("mini-cover")[3], 24.0);
        }
    }
    let first = at("all-games-close");
    assert!(
        first[1] >= TOP_BAR_ROOM_INSET - 0.5,
        "room header {first:?} at {w}"
    );
}

#[test]
fn top_bar_fills_each_zoomed_window_in_all_four_states() {
    for (w, h) in SIZES {
        for (_, track, call) in STATES {
            let mut s = library(track, call);
            if track {
                s.media.music_track_uri = "spotify:track:demo".into();
            }
            let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
            settle(&mut rt);
            geometry(&rt, track, call);
            if call {
                assert!(rt.presented("discord-voice-leave").is_some());
            }
            if track {
                assert!(rt.presented("mini-title").is_some());
                let seek = rt.presented("mini-seek").unwrap().0;
                let rail = rt.presented("mini-seek/bar").unwrap().0;
                let min = if w == 1280 { 140.0 } else { 200.0 };
                assert_eq!(rt.presented("mini-like").is_some(), w >= 1920, "{w}");
                assert!(
                    (min..=320.0).contains(&rail[2]) && seek[3] >= 24.0,
                    "{w}: {rail:?}"
                );
                for key in ["mini-elapsed", "mini-remaining"] {
                    assert_eq!(rt.presented(key).is_some(), w >= 1920, "{key} at {w}");
                }
                assert!(rt.presented("mini-volume-slider").is_none(), "{w}");
                assert!(rt.presented("mini-volume").is_some(), "{w}");
            }
        }
    }
}

#[test]
fn top_bar_compacts_in_order_through_live_resizes() {
    let mut rt = Runtime::new(
        library(true, true),
        shell::view,
        (3840.0, 900.0),
        Env::new(true, 1.0),
    );
    let mut seen = Vec::new();
    for w in (0..=36)
        .map(|n| 3840 - 80 * n)
        .chain([900, 860, 820, 780, 720, 640])
    {
        rt.set_viewport((w as f32, 900.0), 1.0);
        settle(&mut rt);
        let shown = |key| rt.presented(key).is_some();
        let mini = shown("music-mini-player");
        let call = shown("discord-call");
        geometry(&rt, mini, call);
        assert!(call, "the call keeps all its controls at {w}");
        let stage = if !mini {
            4
        } else if !shown("mini-seek") {
            3
        } else if !shown("top-today-time") {
            2
        } else if !shown("top-today-weather") {
            1
        } else {
            0
        };
        if seen.last() != Some(&stage) {
            seen.push(stage);
        }
    }
    assert_eq!(seen, [0, 1, 2, 3, 4]);
}

fn busy_top_bar() -> Runtime<AppState> {
    let mut s = library(true, true);
    s.install_progress = Some(
        serde_json::from_value(json!({
            "gameId":"steam:730", "title":"Example", "percent":9, "isActive":true,
            "phase":"downloading"
        }))
        .unwrap(),
    );
    Proof::runtime(s, shell::view, (1280.0, 720.0), 1.0)
}

#[test]
#[ignore = "writes a busy 720p top bar proof to EXO_PROOF_DIR"]
fn render_busy_top_bar() {
    let mut proof = Proof::new();
    let mut rt = busy_top_bar();
    rt.update(|s, _| s.install_progress.as_mut().unwrap().percent = 100.0);
    settle(&mut rt);
    proof.save(
        &mut rt,
        (1280, 720),
        &out_dir("exo-motion-proofs").join("busy-top-bar-1280x720.png"),
    );
    check_busy_top_bar(&rt);
}

fn check_busy_top_bar(rt: &Runtime<AppState>) {
    geometry(rt, true, true);
    let at = |key| rt.presented(key).unwrap().0;
    let right = |r: [f32; 4]| r[0] + r[2];
    let button = at("top-downloads-btn");
    let tools = at("titlebar-tools");
    let clock = at("top-today-time");
    assert!(right(tools) <= clock[0]);
    assert!(right(at("discord-call")) <= tools[0]);
    let ring = at("top-downloads-ring");
    let label = at("top-downloads-pct");
    let capture = at("top-capture-btn");
    let settings = at("nav-settings");
    assert!(tools[0] <= button[0] && button[0] <= ring[0]);
    assert!(right(ring) <= label[0] && right(label) <= right(button));
    assert!(right(button) <= capture[0] && right(capture) <= right(tools));
    assert!(right(settings) <= at("nav-capsule")[0]);
    let elements = rt.elements();
    let bar = elements
        .iter()
        .position(|e| e.key.as_deref() == Some("top-bar"))
        .unwrap();
    for el in &elements {
        if el.opacity == 0.0 || el.text.is_none() {
            continue;
        }
        if std::iter::successors(el.parent, |&i| elements[i].parent).any(|i| i == bar) {
            assert!(!el.text_cut, "cut {:?} in {:?}", el.text, el.rect);
            for i in [2, 3] {
                assert!(
                    el.visible[i] >= el.rect[i] - 0.5,
                    "clipped {:?}: {:?} in {:?}",
                    el.text,
                    el.rect,
                    el.visible
                );
            }
        }
    }
}

#[test]
fn busy_top_bar_fits_the_whole_percentage_at_720p() {
    let mut rt = busy_top_bar();
    settle(&mut rt);
    let start = rt.presented("top-downloads-btn").unwrap().0;
    for pct in [9, 10, 99, 100] {
        rt.update(|s, _| s.install_progress.as_mut().unwrap().percent = pct as f64);
        settle(&mut rt);
        assert_eq!(rt.presented("top-downloads-btn").unwrap().0, start);
        check_busy_top_bar(&rt);
        assert!(rt.a11y_json().contains(&format!("{pct}%")));
    }
    for (w, h) in SIZES {
        rt.set_viewport((w as f32, h as f32), 1.0);
        settle(&mut rt);
        assert!(rt.presented("top-today-time").is_some(), "clock at {w}x{h}");
        check_busy_top_bar(&rt);
    }
    rt.try_click("top-downloads-btn").unwrap();
    settle(&mut rt);
    assert!(rt.state.downloads.open);
}

#[test]
fn top_bar_keeps_recording_and_transfer_targets_clear_on_resize() {
    let mut s = library(true, true);
    s.media.capture_status = Some(
        serde_json::from_value(json!({
            "ok":true,"present":true,"state":{"present":true,"running":true,"recording":true}
        }))
        .unwrap(),
    );
    s.install_progress = Some(
        serde_json::from_value(json!({
            "gameId":"steam:730","title":"Example","percent":42.0,"isActive":true
        }))
        .unwrap(),
    );
    let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
    for width in [1920.0, 1280.0, 1100.0, 900.0, 780.0, 640.0, 1920.0] {
        rt.set_viewport((width, 720.0), 1.0);
        settle(&mut rt);
        let at = |k| rt.presented(k).unwrap().0;
        let nav = at("nav-capsule");
        let tools = at("titlebar-tools");
        let caption = at("titlebar-window");
        assert!(
            nav[0] + nav[2] + GAP <= tools[0] + 1.0,
            "{width}: {nav:?} {tools:?}"
        );
        assert!(tools[0] + tools[2] + GAP <= caption[0] + 1.0);
        assert!(caption[0] + caption[2] <= rt.viewport().0 - 7.0);
        for key in ["top-downloads-btn", "top-capture-rec", "nav-settings"] {
            let r = at(key);
            assert!(r[2] >= 24.0 && r[3] >= 24.0, "{width}: {key} {r:?}");
        }
        if width >= 1280.0 {
            assert!(rt.presented("top-downloads-pct").is_some());
            assert!(rt.presented("top-capture-rec-time").is_some());
            geometry(&rt, true, true);
        }
    }
}

#[test]
#[ignore = "renders the slim top bar and music player to EXO_PROOF_DIR"]
fn render_top_bar_1213() {
    let dir = out_dir("exo-top-bar-1213");
    let mut proof = Proof::new();
    for size @ (w, h) in SIZES {
        let viewport = (w as f32, h as f32);
        for (name, track, call) in STATES {
            let mut s = library(track, call);
            if track {
                music::stage_proof::with_art(&mut s);
                let url = music::stage_proof::art_url(0);
                s.media.music_player_image = Some(url.clone());
                s.media.playback.as_mut().unwrap().artwork_url = Some(url);
            }
            let mut rt = Proof::runtime(s, shell::view, viewport, 1.0);
            settle(&mut rt);
            geometry(&rt, track, call);
            let pixels = proof.render(&mut rt, size);
            let height = exo_kit::proof::to_device(&rt, [0.0, 0.0, 0.0, TOP_BAR_ROOM_INSET])[3]
                .ceil() as u32;
            rune::render::write_png(
                &dir.join(format!("bar-{w}-{name}.png")),
                w,
                height,
                &pixels[..(w * height * 4) as usize],
            )
            .unwrap();
        }
        if matches!(w, 1920 | 2560) {
            let mut rt = Proof::runtime(music::stage_proof::base(), shell::view, viewport, 1.0);
            settle(&mut rt);
            assert!(rt.presented("music-dock-volume-slider").is_some());
            proof.save(&mut rt, size, &dir.join(format!("dock-{w}.png")));
            if w == 2560 {
                rt.update(|s, tx| music::open_music_immersion(s, tx, "music-bar-art"));
                settle(&mut rt);
                proof.save(&mut rt, size, &dir.join("player-2560-windowed.png"));
                rt.update(|s, tx| {
                    music::enter_music_fullscreen(s, tx, "music-immersion-fullscreen")
                });
                rt.set_full_screen(true);
                settle(&mut rt);
                assert!(rt.presented("top-bar").is_none());
                proof.save(&mut rt, size, &dir.join("player-2560-fullscreen.png"));
            }
        }
    }
}

fn download(s: &mut AppState, phase: &str) {
    s.install_progress = Some(exo_rpc::InstallProgress {
        game_id: Some("steam:730".into()),
        percent: 42.0,
        is_active: true,
        phase: phase.to_owned(),
        ..Default::default()
    });
}

fn message(s: &mut AppState, title: &str, body: &str) {
    assert!(s.today_discord_note(&json!({
        "id": "bar", "title":title,"body":body,"at":crate::state::now_unix_ms()
    })));
}

#[test]
fn live_islands_fit_all_sizes_and_text_scales() {
    for (w, h) in SIZES.into_iter().chain([(640, 480)]) {
        for size in ["small", "default", "large"] {
            for call in [false, true] {
                let mut s = library(true, call);
                s.settings.text_size = Some(size.to_owned());
                s.media.music_track_uri = "spotify:track:demo".into();
                let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
                settle(&mut rt);
                if !call && w >= 1280 {
                    assert!(
                        rt.presented("top-today").unwrap().0[0]
                            > rt.presented("top-capture-btn").unwrap().0[0]
                    );
                }
                rt.update(|s, _| {
                    download(s, "patching");
                    message(s, &"W".repeat(200), &"X".repeat(1000));
                });
                for (after, preview) in [(0.0, true), (3.1, true), (15.1, false)] {
                    if after > 0.0 {
                        rt.update(|s, tx| {
                            s.tick_today(s.clock_secs() + after, tx);
                        });
                    }
                    settle(&mut rt);
                    geometry(&rt, rt.presented("music-mini-player").is_some(), call);
                    let key = if call { "discord-call" } else { "today-banner" };
                    let Some((pill, _)) = rt.presented(key) else {
                        assert!(
                            !call && !preview && rt.presented(BELL).is_some(),
                            "{w} {size} after {after}: a waiting count sits in the Today capsule"
                        );
                        continue;
                    };
                    for other in [
                        "titlebar-left",
                        "music-mini-player",
                        "nav-capsule",
                        "titlebar-tools",
                        "titlebar-today",
                        "titlebar-window",
                    ] {
                        if let Some((r, _)) = rt.presented(other) {
                            assert!(
                                r[0] + r[2] <= pill[0] + 0.5 || pill[0] + pill[2] <= r[0] + 0.5,
                                "{w} {size} {key} {pill:?} overlaps {other} {r:?}"
                            );
                        }
                    }
                    assert!(rt.presented("today-banner-open").is_some());
                    let below = rt.presented("message-preview-text").is_some();
                    assert_eq!(below, after == 0.0, "{w} {size} after {after}");
                    assert_eq!(
                        rt.presented("today-banner-body").is_some(),
                        preview
                            && !below
                            && (!call
                                || rt.presented("today-banner-open").unwrap().0[2]
                                    >= crate::today::BANNER_MIN_W),
                        "{w} {size} after {after}: the message is written once"
                    );
                }
            }
        }
    }
}

#[test]
fn downloads_presence_focus_and_palette_entry() {
    let mut rt = Proof::runtime(library(false, false), shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    let capture_x = rt.presented("top-capture-btn").unwrap().0[0];
    for phase in [
        "idle",
        "downloading",
        "queued",
        "paused",
        "verifying",
        "patching",
        "failed",
        "drawer",
        "tour",
        "idle",
        "answer",
    ] {
        rt.update(|s, _| {
            s.install_progress = None;
            s.install_queue = None;
            s.feedback.download_failed = phase == "failed";
            s.downloads.open = phase == "drawer";
            s.setup.beat = None;
            match phase {
                "tour" => s.tour_go(
                    crate::setup::TOUR_STEPS
                        .iter()
                        .position(|step| step.id == "downloads")
                        .unwrap(),
                ),
                "queued" => {
                    s.install_queue = Some(exo_rpc::InstallQueueEvent {
                        queued_game_ids: vec!["game".into()],
                        ..Default::default()
                    })
                }
                "paused" => {
                    s.install_queue = Some(
                        serde_json::from_value(json!({"pausedDownloads":[{"gameId":"game"}]}))
                            .unwrap(),
                    )
                }
                "answer" => s
                    .answers
                    .stage("top-downloads-btn", exo_kit::Answer::done("Installed")),
                "downloading" | "verifying" | "patching" => download(s, phase),
                _ => {}
            }
        });
        settle(&mut rt);
        assert_eq!(
            rt.presented("top-downloads-btn").is_some(),
            phase != "idle",
            "{phase}"
        );
        assert_eq!(
            rt.presented("top-capture-btn").unwrap().0[0],
            capture_x,
            "{phase}"
        );
        if let Some((r, _)) = rt.presented("top-downloads-btn") {
            assert!(r[0] + r[2] <= capture_x);
        }
    }
    rt.update(|_, tx| tx.focus("top-downloads-btn", true));
    settle(&mut rt);
    assert!(
        rt.elements()
            .iter()
            .any(|n| n.focused && n.key.as_deref() == Some("top-downloads-btn"))
    );
    rt.update(|s, _| s.answers.clear("top-downloads-btn"));
    settle(&mut rt);
    assert!(rt.presented("top-downloads-btn").is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|n| n.focused && n.key.as_deref() == Some("top-capture-btn"))
    );
    rt.try_click("search-capsule").unwrap();
    settle(&mut rt);
    rt.try_click("command-palette-pal-place-downloads").unwrap();
    settle(&mut rt);
    assert!(rt.presented("downloads-sheet").is_some());
    assert!(rt.presented("top-downloads-btn").is_some());
}

#[cfg(windows)]
#[test]
fn mini_seek_rail_sends_click_drag_and_keyboard_positions() {
    let host = crate::host_recorder::RecordingHost::start();
    let mut s = library(true, false);
    s.media.music_track_uri = "spotify:track:demo".into();
    s.media.playback.as_mut().unwrap().status = "paused".into();
    host.attach(&mut s);
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    let hit = rt.presented("mini-seek").unwrap().0;
    let rail = rt.presented("mini-seek/bar").unwrap().0;
    assert!(rail[2] >= 200.0 && hit[3] >= 24.0, "{rail:?}");
    let x = |p: f32| rail[0] + p * rail[2];
    let y = hit[1] + hit[3] / 2.0;
    let positions = || {
        host.sent()
            .into_iter()
            .filter(|(method, data)| method == "music.control" && data["action"] == "seek")
            .map(|(_, data)| data["positionMs"].as_i64().unwrap())
            .collect::<Vec<_>>()
    };
    let controls = |rt: &Runtime<AppState>| {
        [
            "mini-open-music",
            "mini-title",
            "mini-prev",
            "mini-toggle",
            "mini-next",
            "mini-like",
        ]
        .map(|k| rt.presented(k).unwrap().0)
    };
    let before = controls(&rt);
    rt.pointer_move(x(0.5), y);
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(controls(&rt), before);
    for key in ["mini-elapsed", "mini-remaining", "mini-seek/thumb"] {
        assert!(
            rt.presented(key).unwrap().1 > 0.99,
            "{key}: {:?} at {hit:?}",
            rt.presented(key)
        );
    }
    rt.pointer_down(x(0.5), y);
    rt.pointer_up(x(0.5), y);
    settle(&mut rt);
    let seeks = positions();
    assert_eq!(seeks.len(), 1);
    assert!((seeks[0] - 119000).abs() <= 1000, "{seeks:?}");
    rt.pointer_down(x(0.5), y);
    rt.pointer_move(x(0.75), y);
    settle(&mut rt);
    assert!(rt.state.chrome.mini_dragging_seek);
    assert!(rt.presented("mini-seek/thumb").unwrap().0[0] > x(0.65));
    rt.pointer_up(x(0.75), y);
    rt.pointer_move(1.0, 1.0);
    settle(&mut rt);
    let seeks = positions();
    assert_eq!(seeks.len(), 1);
    assert!((seeks[0] - 178500).abs() <= 1000, "{seeks:?}");
    rt.update(|_, tx| tx.focus("mini-seek", true));
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("mini-seek"))
    );
    assert!(rt.presented("mini-remaining").unwrap().1 > 0.99);
    for (key, want) in [
        (rune::Key::Left, seeks[0] - 5000),
        (rune::Key::Right, seeks[0]),
    ] {
        rt.key(key.into());
        settle(&mut rt);
        assert_eq!(positions(), [want]);
    }
    use crate::gamepad::GamepadAction;
    for (action, want) in [
        (GamepadAction::Left, seeks[0] - 5000),
        (GamepadAction::Right, seeks[0]),
    ] {
        rt.update(|s, tx| s.apply_gamepad_action(action, tx));
        settle(&mut rt);
        assert_eq!(positions(), [want]);
    }
    rt.set_viewport((1280.0, 720.0), 1.0);
    settle(&mut rt);
    let hit = rt.presented("mini-seek").unwrap().0;
    assert!(
        rt.presented("mini-seek/bar").unwrap().0[2] >= 140.0 && hit[3] >= 24.0,
        "{hit:?}"
    );
    assert!(rt.presented("mini-volume-slider").is_none());
    let rail = rt.presented("mini-seek/bar").unwrap().0;
    let x = rail[0] + rail[2] * 0.5;
    let y = rail[1] + rail[3] * 0.5;
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    let seeks = positions();
    assert_eq!(seeks.len(), 1);
    assert!((seeks[0] - 119000).abs() <= 1000);
    rt.set_viewport((1100.0, 720.0), 1.0);
    settle(&mut rt);
    assert!(rt.presented("mini-seek").unwrap().0[3] >= 16.0);
}

#[test]
#[ignore = "writes the live bar review PNGs to EXO_PROOF_DIR"]
fn render_bar_live_1214() {
    let listed = std::env::var("EXO_PROOF_SIZES").unwrap_or_default();
    let sizes: Vec<(u32, u32)> = if listed.trim().is_empty() {
        SIZES.to_vec()
    } else {
        listed
            .split(',')
            .map(|part| {
                let (w, h) = part.trim().split_once('x').unwrap();
                (w.trim().parse().unwrap(), h.trim().parse().unwrap())
            })
            .collect()
    };
    let mut proof = Proof::new();
    let dir = out_dir("exo-bar-live-1214");
    for size @ (w, h) in sizes {
        for scene in [
            "idle",
            "music",
            "music-scrub-hover",
            "message-preview",
            "message-waiting",
            "message-open",
            "call-message",
            "downloads",
            "narrow",
        ] {
            let track = scene.starts_with("music") || scene == "narrow";
            let mut s = library(track, scene == "call-message" || scene == "narrow");
            if track {
                music::stage_proof::with_art(&mut s);
                let url = music::stage_proof::art_url(0);
                s.media.music_player_image = Some(url.clone());
                s.media.playback.as_mut().unwrap().artwork_url = Some(url);
                s.media.music_track_uri = "spotify:track:demo".into();
            }
            if scene.contains("message") || scene == "narrow" {
                message(
                    &mut s,
                    "Mika",
                    "The lobby is open! We have one more spot if you want to join us for a few rounds.",
                );
            }
            if scene == "downloads" || scene == "narrow" {
                download(&mut s, "downloading");
            }
            if scene == "narrow" {
                s.settings.text_size = Some("large".into());
            }
            let scale = if scene == "narrow" {
                (w as f32 / 640.0).max(1.0)
            } else {
                1.0
            };
            let mut rt =
                Proof::runtime(s, shell::view, (w as f32 / scale, h as f32 / scale), scale);
            settle(&mut rt);
            match scene {
                "message-waiting" => rt.update(|s, tx| {
                    s.tick_today(s.clock_secs() + 6.1, tx);
                }),
                "message-open" => rt.try_click("today-banner-open").unwrap(),
                "music-scrub-hover" => {
                    if let Some((x, y)) = rt.find("mini-seek") {
                        rt.pointer_move(x, y);
                        for _ in 0..24 {
                            rt.frame(1.0 / 60.0);
                        }
                    }
                }
                _ => {}
            }
            settle(&mut rt);
            proof.save(&mut rt, size, &dir.join(format!("bar-{scene}-{w}x{h}.png")));
        }
    }
}

#[test]
fn narrow_message_opens_a_scrollable_card_clear_of_the_caption() {
    for call in [false, true] {
        let mut s = library(true, call);
        download(&mut s, "patching");
        message(&mut s, "Mika", &"W".repeat(1200));
        let mut rt = Proof::runtime(s, shell::view, (640.0, 480.0), 1.0);
        settle(&mut rt);
        rt.try_click("today-banner-open").unwrap();
        settle(&mut rt);
        let card = rt
            .presented(if call { "discord-call" } else { "today-banner" })
            .unwrap()
            .0;
        assert!(
            (card[2] - 360.0).abs() < 1.0
                && card[3] <= 320.5
                && card[0] >= 0.0
                && card[0] + card[2] <= 640.0
        );
        assert!(card[1] >= rt.presented("top-bar").unwrap().0[3]);
        assert!(rt.scroll_max_f64("message-scroll").unwrap().1 > 0.0);
        rt.try_click("message-read").unwrap();
        settle(&mut rt);
        assert!(rt.presented("message-card").is_none());
        assert_eq!(rt.presented("discord-voice-mute").is_some(), call);
    }
}

#[test]
fn tab_reaches_each_live_control_in_visual_order() {
    let mut s = library(true, false);
    s.media.music_track_uri = "spotify:track:demo".into();
    download(&mut s, "downloading");
    message(&mut s, "Mika", "Come join us");
    let mut rt = Proof::runtime(s, shell::view, (2560.0, 1440.0), 1.0);
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("search-capsule", true));
    settle(&mut rt);
    for expected in [
        "nav-settings",
        "mini-open-music",
        "mini-prev",
        "mini-toggle",
        "mini-next",
        "mini-seek",
        "mini-like",
        "mini-volume",
        "nav-library",
        "today-banner-open",
        "top-downloads-btn",
        "top-capture-btn",
        BELL,
        "top-today",
    ] {
        rt.key(rune::Key::Tab.into());
        settle(&mut rt);
        let focus = rt
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key);
        assert_eq!(focus.as_deref(), Some(expected));
    }
}

fn hour_long_call_at(size: (f32, f32)) {
    let mut s = library(true, true);
    s.settings.text_size = Some("large".into());
    s.discord_host.apply_call(
        &json!({"callRevision":2, "callStartedMs":crate::state::now_unix_ms()-3_601_000}),
    );
    for id in ["a", "b", "c"] {
        assert!(
            s.today_discord_note(&json!({"id":id,"title":"Mika","body":"lobby's open","at":5}))
        );
    }
    let mut rt = Proof::runtime(s, shell::view, size, 1.0);
    settle(&mut rt);
    for waiting in [false, true] {
        if waiting {
            rt.update(|s, tx| {
                s.tick_today(s.clock_secs() + 6.1, tx);
            });
            settle(&mut rt);
        }
        let nodes = rt.elements();
        let visible = |key: &str| {
            let n = nodes
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap();
            assert!(
                n.opacity > 0.99 && !n.text_cut && n.visible[2] > 0.0 && n.visible[3] > 0.0,
                "{key} at {size:?}"
            );
            for i in 0..4 {
                assert!(
                    (n.rect[i] - n.visible[i]).abs() < 0.5,
                    "{key} {:?} {:?}",
                    n.rect,
                    n.visible
                );
            }
            n.visible
        };
        let unread = visible("today-banner-open");
        let count_node = nodes
            .iter()
            .find(|n| !n.exiting && n.key.as_deref() == Some("message-count"));
        if let Some(node) = count_node {
            assert_eq!(node.text.as_deref(), Some("3"));
            let count = visible("message-count");
            let avatar = visible("message-avatar");
            assert!((avatar[2] - 20.0).abs() < 0.5 && (avatar[3] - 20.0).abs() < 0.5);
            assert!(count[0] >= avatar[0] && count[0] + count[2] <= avatar[0] + avatar[2] + 0.5);
            assert!(count[0] >= unread[0] + 2.0);
            assert!(count[0] + count[2] <= unread[0] + unread[2] - 1.99);
        } else {
            assert!(!waiting, "waiting shows the count at {size:?}");
            visible("today-banner-title");
            visible("today-banner-body");
        }
        let open = visible("discord-open");
        let timer = visible("discord-call-time");
        assert!(open[0] >= unread[0] + unread[2] - 0.5);
        assert!(
            timer[0] >= open[0] - 0.5 && timer[0] + timer[2] <= open[0] + open[2] + 0.5,
            "timer {timer:?} in open {open:?}"
        );
        let mut end = open[0] + open[2];
        for key in [
            "discord-voice-mute",
            "discord-voice-deafen",
            "discord-voice-leave",
        ] {
            let button = visible(key);
            assert!(button[0] >= end - 0.5 && button[2] >= 24.0 && button[3] >= 24.0);
            end = button[0] + button[2];
        }
        let call = visible("discord-call");
        let nav = visible("nav-capsule");
        assert!(end <= call[0] + call[2] + 0.5);
        assert!(
            call[0] + call[2] <= nav[0] + 0.5 || nav[0] + nav[2] <= call[0] + 0.5,
            "call {call:?} overlaps nav {nav:?} at {size:?}"
        );
    }
    rt.try_click("discord-open").unwrap();
    settle(&mut rt);
    assert_eq!(rt.state.room, Room::Discord);
    for key in [
        "discord-voice-mute",
        "discord-voice-deafen",
        "discord-voice-leave",
    ] {
        assert!(rt.presented(key).is_some(), "{key}");
    }
}

#[test]
fn hour_long_call_keeps_unread_and_voice_buttons_visible_at_640() {
    hour_long_call_at((640.0, 480.0));
}

#[test]
fn hour_long_call_keeps_unread_and_voice_buttons_visible_at_1280() {
    hour_long_call_at((1280.0, 720.0));
}

#[test]
fn call_unread_count_circle_stays_clear_of_the_hour_timer_at_640() {
    for (total, label) in [(1, "1"), (3, "3"), (12, "9+")] {
        for waiting in [false, true] {
            let mut s = library(true, true);
            s.settings.text_size = Some("large".into());
            s.discord_host.apply_call(
                &json!({"callRevision":2, "callStartedMs":crate::state::now_unix_ms()-3_601_000}),
            );
            for i in 0..total {
                assert!(s.today_discord_note(&json!({
                    "id": format!("m{i}"), "title": "Mika", "body": "lobby's open", "at": 5
                })));
            }
            let mut rt = Proof::runtime(s, shell::view, (640.0, 480.0), 1.0);
            settle(&mut rt);
            if waiting {
                rt.update(|s, tx| {
                    s.tick_today(s.clock_secs() + 6.1, tx);
                });
                settle(&mut rt);
            }
            let button = rt.presented("today-banner-open").unwrap().0;
            assert!(
                button[2] >= 24.0 && button[3] >= 24.0,
                "{total} {waiting}: {button:?}"
            );
            let circle = rt.presented("message-avatar").unwrap().0;
            assert!(
                (circle[2] - 20.0).abs() < 0.5 && (circle[3] - 20.0).abs() < 0.5,
                "{total} {waiting}: {circle:?}"
            );
            let node = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("message-count"))
                .unwrap();
            assert_eq!(node.text.as_deref(), Some(label), "{total} {waiting}");
            let timer = rt.presented("discord-call-time").unwrap().0;
            assert!(
                timer[0] - (circle[0] + circle[2]) >= 8.0,
                "{total} {waiting}: circle {circle:?} timer {timer:?}"
            );
            assert!(
                timer[0] - (button[0] + button[2]) >= 8.0,
                "{total} {waiting}: button {button:?} timer {timer:?}"
            );
            let open = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("today-banner-open"))
                .unwrap();
            let name = open.label.unwrap_or_default();
            assert!(name.contains(&format!("{total} unread messages")), "{name}");
            rt.try_click("today-banner-open").unwrap();
            settle(&mut rt);
            assert!(rt.presented("message-card").is_some(), "{total} {waiting}");
        }
    }
}

#[test]
fn an_open_card_survives_either_order_of_call_and_host_status() {
    for call_first in [true, false] {
        let mut s = library(false, false);
        message(&mut s, "Mika", "hello");
        let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
        settle(&mut rt);
        rt.try_click("today-banner-open").unwrap();
        settle(&mut rt);
        for (i, call) in [call_first, !call_first].into_iter().enumerate() {
            rt.update(|s,_| {
                if call {
                    assert!(s.apply_host_event(exo_rpc::HostEvent::Raw {
                        event:"discord.host.call".into(),
                        data:json!({"callRevision":2,"callStartedMs":crate::state::now_unix_ms()-1000})
                    }));
                } else {
                    s.discord_host.apply_status(&json!({"enabled":true,"phase":"ready","running":true,"callRevision":1,"callStartedMs":0}));
                }
            });
            settle(&mut rt);
            assert!(rt.state.today.messages_open && rt.presented("message-card").is_some());
            assert_eq!(rt.presented("discord-call").is_some(), i == 1);
            assert_eq!(rt.presented("today-banner").is_some(), i == 0);
        }
        rt.update(|s, _| s.today.notes.clear());
        settle(&mut rt);
        assert!(!rt.state.today.messages_open && rt.presented("message-card").is_none());
    }
}

const BELL: &str = crate::today::BELL_KEY;

const CARD_NEIGHBOR_KEYS: [&str; 23] = [
    "today-banner",
    "today-banner-open",
    BELL,
    "titlebar-left",
    "search-capsule",
    "nav-settings",
    "nav-capsule",
    "nav-library",
    "nav-discord",
    "nav-music",
    "music-mini-player",
    "titlebar-tools",
    "top-capture-btn",
    "top-downloads-btn",
    "titlebar-today",
    "top-today",
    "top-today-weather",
    "top-today-temp",
    "top-today-time",
    "titlebar-window",
    "win-min",
    "win-max",
    "win-close",
];

fn card_neighbors(rt: &Runtime<AppState>) -> Vec<(&'static str, Option<[f32; 4]>)> {
    CARD_NEIGHBOR_KEYS
        .iter()
        .map(|key| (*key, rt.presented(key).map(|(rect, _)| rect)))
        .collect()
}

fn card_keeps_bar_around(size: (f32, f32)) {
    for music in [false, true] {
        for transfer in [false, true] {
            let mut s = library(music, false);
            if music {
                s.media.music_track_uri = "spotify:track:demo".into();
            }
            if transfer {
                download(&mut s, "downloading");
            }
            let mut rt = Proof::runtime(s, shell::view, size, 1.0);
            settle(&mut rt);
            let no_message = card_neighbors(&rt);
            let at = |rects: &[(&str, Option<[f32; 4]>)], key: &str| {
                rects.iter().find(|(k, _)| *k == key).and_then(|(_, r)| *r)
            };
            assert!(
                at(&no_message, "top-today-weather").is_some()
                    && at(&no_message, "top-today-time").is_some(),
                "weather/clock missing before the message at {size:?} music={music} transfer={transfer}"
            );
            rt.update(|s, _| message(s, "Mika", "hello"));
            settle(&mut rt);
            let preview = card_neighbors(&rt);
            assert!(at(&preview, "today-banner").is_some());
            rt.update(|s, tx| {
                s.tick_today(s.clock_secs() + 6.1, tx);
            });
            settle(&mut rt);
            let waiting = card_neighbors(&rt);
            assert!(at(&waiting, "today-banner").is_none());
            let bell = at(&waiting, BELL).expect("the bell in the Today capsule");
            let grown = bell[2] + exo_kit::CAPTION_BUTTON_GAP;
            for (i, (key, rect)) in waiting.iter().enumerate() {
                if *key == BELL {
                    continue;
                }
                let expected = no_message[i].1.map(|mut r| {
                    match *key {
                        "titlebar-tools" | "top-capture-btn" | "top-downloads-btn" => {
                            r[0] -= grown;
                        }
                        "titlebar-today" => {
                            r[0] -= grown;
                            r[2] += grown;
                        }
                        _ => {}
                    }
                    r
                });
                assert_eq!(
                    expected, *rect,
                    "{key}: only the bell's room is taken after the preview at {size:?} music={music} transfer={transfer}"
                );
            }
            let today = at(&waiting, "titlebar-today").expect("Today capsule");
            assert!(
                bell[0] >= today[0] && bell[0] + bell[2] <= today[0] + today[2],
                "{bell:?} in {today:?}"
            );
            assert_eq!(
                at(&waiting, "top-downloads-btn").is_some(),
                transfer,
                "downloads at {size:?}"
            );
            assert!(at(&waiting, "titlebar-today").is_some());
            let open_once = |rt: &mut Runtime<AppState>| {
                rt.try_click(BELL).unwrap();
                settle(rt);
                assert!(rt.presented("message-card").is_some());
                let opened = card_neighbors(rt);
                for (i, (key, rect)) in waiting.iter().enumerate() {
                    if *key == "today-banner" {
                        continue;
                    }
                    assert_eq!(
                        opened[i].1, *rect,
                        "{key} moved at {size:?} music={music} transfer={transfer}"
                    );
                }
                let card = at(&opened, "today-banner").expect("open card");
                assert!((card[2] - 360.0).abs() < 1.0, "{card:?}");
                assert!(
                    (card[0] + card[2] - (today[0] + today[2])).abs() <= 1.0,
                    "card {card:?} does not open from the capsule's edge {today:?}"
                );
                assert!(card[1] >= today[1] + today[3], "{card:?} under {today:?}");
            };
            open_once(&mut rt);
            rt.key(rune::Key::Escape.into());
            settle(&mut rt);
            assert_eq!(card_neighbors(&rt), waiting, "escape at {size:?}");
            open_once(&mut rt);
            rt.pointer_down(20.0, 300.0);
            rt.pointer_up(20.0, 300.0);
            settle(&mut rt);
            assert_eq!(card_neighbors(&rt), waiting, "outside at {size:?}");
            open_once(&mut rt);
            rt.try_click("message-read").unwrap();
            settle(&mut rt);
            assert_eq!(
                card_neighbors(&rt),
                no_message,
                "read did not restore the no-message bar at {size:?} music={music} transfer={transfer}"
            );
            rt.update(|s, _| {
                assert!(s.today_discord_note(&json!({
                    "id": "bar2", "title": "Mika", "body": "hello",
                    "at": crate::state::now_unix_ms()
                })));
            });
            settle(&mut rt);
            rt.update(|s, tx| {
                s.tick_today(s.clock_secs() + 6.1, tx);
            });
            settle(&mut rt);
            rt.try_click(BELL).unwrap();
            settle(&mut rt);
            rt.try_click("message-row-discord-bar2").unwrap();
            settle(&mut rt);
            assert_eq!(rt.state.room, Room::Discord);
            assert_eq!(
                card_neighbors(&rt),
                no_message,
                "opening the conversation did not restore the no-message bar at {size:?} music={music} transfer={transfer}"
            );
        }
    }
}

#[test]
fn below_bar_card_does_not_move_720p_neighbors() {
    card_keeps_bar_around((1280.0, 720.0));
}

#[test]
fn card_does_not_move_neighbors_at_1920_2560_and_3440() {
    for size in [(1920.0, 1080.0), (2560.0, 1440.0), (3440.0, 1440.0)] {
        card_keeps_bar_around(size);
    }
}

#[test]
fn bumper_to_library_then_down_enters_the_selected_game_page() {
    use crate::gamepad::GamepadAction;
    let mut s = library(false, false);
    s.room = Room::Discord;
    s.library_all_games = false;
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::PrevRoom, tx));
    settle(&mut rt);
    assert_eq!(rt.state.room, Room::Library);
    let focused = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|n| n.focused)
            .and_then(|n| n.key)
    };
    assert_eq!(focused(&rt).as_deref(), Some("nav-library"));
    rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::Down, tx));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("gp2-back"));
    for key in ["search-capsule", "top-capture-btn"] {
        rt.update(|_, tx| tx.focus(key, true));
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some(key));
        rt.update(|s, tx| s.apply_gamepad_action(GamepadAction::Down, tx));
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("gp2-back"));
    }
}

#[test]
fn snips_cannot_open_over_a_message_card() {
    let mut s = library(false, false);
    message(&mut s, "Mika", "hello");
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    settle(&mut rt);
    assert!(!rt.state.has_blocking_modal_for_snip());
    rt.try_click("today-banner-open").unwrap();
    settle(&mut rt);
    assert!(rt.state.has_blocking_modal_for_snip());
    rt.update(|s, _| {
        s.apply_capture_saved(exo_rpc::CaptureSavedEvent {
            name: "from-game".into(),
            kind: "snip".into(),
            ..Default::default()
        })
    });
    settle(&mut rt);
    assert!(!rt.state.snip_editor_open());
    assert!(rt.presented("message-card").is_some());
}

#[cfg(windows)]
#[test]
fn compact_transport_wins_over_seek_and_the_free_rail_seeks() {
    let host = crate::host_recorder::RecordingHost::start();
    let mut s = library(true, false);
    host.attach(&mut s);
    let mut rt = Proof::runtime(s, shell::view, (1100.0, 720.0), 1.0);
    settle(&mut rt);
    let hit = rt.presented("mini-seek").unwrap().0;
    assert_eq!(hit[3], 16.0);
    for (key, action) in [
        ("mini-prev", "previous"),
        ("mini-toggle", "toggle"),
        ("mini-next", "next"),
    ] {
        let r = rt.presented(key).unwrap().0;
        let x = r[0] + r[2] / 2.0;
        let y = r[1] + r[3] * 0.8;
        assert!(y > hit[1] && y < hit[1] + hit[3]);
        rt.pointer_down(x, y);
        assert!(!rt.state.chrome.mini_dragging_seek);
        rt.pointer_up(x, y);
        settle(&mut rt);
        let sent = host.sent();
        assert!(
            sent.iter()
                .any(|(m, p)| m == "music.control" && p["action"] == action),
            "{key}: {sent:?}"
        );
        assert!(
            !sent
                .iter()
                .any(|(m, p)| m == "music.control" && p["action"] == "seek")
        );
    }
    let rail = rt.presented("mini-seek/bar").unwrap().0;
    let x = rail[0] + rail[2] * 0.25;
    let y = rail[1] + rail[3] * 0.5;
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    let positions = host
        .sent()
        .into_iter()
        .filter(|(m, p)| m == "music.control" && p["action"] == "seek")
        .map(|(_, p)| p["positionMs"].as_i64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(positions.len(), 1);
    assert!((positions[0] - 59_500).abs() <= 1000, "{positions:?}");
}
#[test]
fn music_drops_heart_times_then_wide_seek_before_transport() {
    let mut s = library(true, false);
    s.media.music_track_uri = "spotify:track:demo".into();
    let mut rt = Runtime::new(
        s,
        |s, cx| rune::row().children(music::mini_player(s, 1.0, cx.window_size().0)),
        (640.0, 100.0),
        Env::new(true, 1.0),
    );
    for (stage, w) in [640.0, 570.0, 540.0, 420.0, 360.0, 210.0, 150.0, 100.0, 50.0]
        .into_iter()
        .enumerate()
    {
        rt.set_viewport((w, 100.0), 1.0);
        settle(&mut rt);
        let shown = |key| rt.presented(key).is_some();
        for (key, last) in [
            ("mini-like", 1),
            ("mini-remaining", 2),
            ("mini-elapsed", 2),
            ("mini-title", 4),
            ("mini-seek", 4),
            ("mini-prev", 5),
            ("mini-next", 5),
            ("mini-open-music", 6),
            ("music-mini-player", 7),
        ] {
            assert_eq!(shown(key), stage <= last, "{key} at {w}");
        }
        assert!(!shown("mini-volume-slider"));
        assert_eq!(shown("mini-volume"), stage <= 7);
        assert_eq!(shown("mini-toggle"), stage <= 4);
        assert_eq!(shown("mini-toggle-medium"), stage == 5);
        assert_eq!(shown("mini-toggle-compact"), matches!(stage, 6 | 7));
        if let Some((r, _)) = rt.presented("mini-seek") {
            let rail = rt.presented("mini-seek/bar").unwrap().0;
            match stage {
                0..=2 => assert!(
                    (200.0..=320.0).contains(&rail[2]) && r[3] >= 24.0,
                    "{w}: {rail:?}"
                ),
                3 => assert!((140.0..200.0).contains(&rail[2]) && r[3] >= 24.0),
                _ => assert_eq!(r[3], 16.0),
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn controller_adjusts_popup_volume_without_leaving_the_slider() {
    use crate::gamepad::GamepadAction;
    for size in [(1920.0, 1080.0), (1280.0, 720.0)] {
        let host = crate::host_recorder::RecordingHost::start();
        let mut s = library(true, false);
        host.attach(&mut s);
        let mut rt = Proof::runtime(s, shell::view, size, 1.0);
        settle(&mut rt);
        assert!(rt.presented("mini-volume-slider").is_none());
        assert!(rt.presented("mini-volume").is_some());
        rt.try_click("mini-volume").unwrap();
        settle(&mut rt);
        rt.update(|_, tx| tx.focus("mini-volume-slider", true));
        settle(&mut rt);
        for action in [GamepadAction::Left, GamepadAction::Right] {
            let before = rt.state.media.music_volume;
            rt.update(|s, tx| s.apply_gamepad_action(action, tx));
            settle(&mut rt);
            let delta = rt.state.media.music_volume - before;
            assert!(if action == GamepadAction::Left {
                delta < 0.0
            } else {
                delta > 0.0
            });
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.focused && e.key.as_deref() == Some("mini-volume-slider"))
            );
            assert_eq!(
                host.sent()
                    .iter()
                    .filter(|(m, _)| m == "music.volume")
                    .count(),
                1
            );
        }
    }
}

#[test]
fn search_is_named_when_the_bar_has_room() {
    for (w, named, hint) in [
        (2560.0, true, true),
        (1920.0, true, true),
        (1280.0, true, true),
        (960.0, true, false),
        (800.0, false, false),
    ] {
        let mut rt = Proof::runtime(library(false, false), shell::view, (w, 720.0), 1.0);
        settle(&mut rt);
        let name = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("search-name"))
            .and_then(|e| e.text);
        assert_eq!(name.as_deref(), named.then_some("Search"), "{w}");
        assert_eq!(rt.presented("search-shortcut").is_some(), hint, "{w}");
        geometry(&rt, false, false);
    }
    for (w, named) in [(2560.0, true), (1920.0, false)] {
        let mut playing = library(true, false);
        playing.media.music_track_uri = "spotify:track:demo".into();
        let mut rt = Proof::runtime(playing, shell::view, (w, 720.0), 1.0);
        settle(&mut rt);
        assert!(rt.presented("music-mini-player").is_some());
        assert_eq!(
            rt.presented("search-name").is_some(),
            named,
            "{w}: the name gives way before it crowds the player"
        );
    }
}
