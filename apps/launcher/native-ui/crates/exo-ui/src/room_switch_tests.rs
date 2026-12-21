use crate::host_recorder::RecordingHost;
use crate::music::stage_proof;
use crate::shell;
use crate::state::{AppState, Room};
use exo_kit::proof::Proof;
use rune::Runtime;
use serde_json::json;
use std::path::Path;
use std::time::Instant;

const FRAME: f64 = 1.0 / 60.0;

fn ready() -> serde_json::Value {
    json!({"enabled": true, "phase": "ready", "appFound": true, "running": true})
}

fn seeded_shell(host: &RecordingHost, size: (u32, u32)) -> Runtime<AppState> {
    let mut s = stage_proof::album_state(2);
    s.today = crate::today::TodayState::demo();
    s.today.weather_asked = Some(0.0);
    host.attach(&mut s);
    s.discord_host.apply_status(&ready());
    s.chrome.window_focused = true;
    s.window_visible = true;
    let mut rt = Proof::runtime(s, shell::view, (size.0 as f32, size.1 as f32), 1.0);
    rt.on_key = Some(crate::on_key);
    rt.frame(FRAME);
    rt.settle_all();
    rt.frame(FRAME);
    rt
}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing control: {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn active_rooms(rt: &Runtime<AppState>) -> Vec<(String, bool, f32)> {
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let key = e.key?;
            matches!(key.as_str(), "room-library" | "room-music" | "room-discord")
                .then_some((key, e.exiting, e.opacity))
        })
        .collect()
}

#[test]
fn music_keeps_consecutive_scroll_updates_from_the_top() {
    let mut s = crate::liquid_glass_proof::scene("music-home-scrolled");
    s.art_uploader = Some(false);
    s.chrome.top_bar_width = 1920.0;
    s.chrome.window_height = 1080.0;
    let mut rt = Proof::runtime(s, shell::view, (1920.0, 1080.0), 1.0);
    rt.frame(FRAME);
    rt.settle_all();
    rt.frame(FRAME);
    let key = "music-main-scroll";
    let initial = rt.presented("music-card-0-0").unwrap().0[1];
    assert!(rt.scroll_max_f64(key).unwrap().1 > 100.0);
    for y in [6.25_f32, 12.5, 18.75, 0.0, 30.0, 48.0] {
        rt.update(|_, tx| tx.scroll_to_instant(key, 0.0, y));
        rt.frame(FRAME);
        let viewport = rt.scroll_offset_f64(key).unwrap().1 as f32;
        let drawn = initial - rt.presented("music-card-0-0").unwrap().0[1];
        let remembered = rt.state.chrome.music_y.get();
        assert!(
            [viewport, drawn, remembered]
                .iter()
                .all(|v| (*v - y).abs() <= 0.5),
            "Music scroll requested {y}: viewport {viewport}, drawn {drawn}, saved {remembered}"
        );
    }
}

#[test]
fn a_loaded_album_survives_inactive_pruning_and_immediate_room_changes() {
    let host = RecordingHost::start();
    let mut rt = seeded_shell(&host, (1280, 720));
    rt.update(|_, tx| tx.scroll_to_instant("music-main-scroll", 0.0, 350.0));
    exo_kit::proof::settle(&mut rt);
    let saved_y = rt.state.chrome.music_y.get();
    assert!(saved_y > 100.0, "album must really scroll: {saved_y}");
    let nav = rt.state.media.music_nav.clone();
    let generation = rt.state.media.music_start_gen;
    let _ = host.sent();
    press(&mut rt, "nav-library");
    rt.frame(FRAME);
    assert_eq!(rt.state.room, Room::Library);
    rt.frame(45.0);
    assert!(rt.state.media.music_page_data.is_some());
    press(&mut rt, "nav-discord");
    rt.frame(FRAME);
    assert_eq!(rt.state.room, Room::Discord);
    press(&mut rt, "nav-music");
    rt.frame(FRAME);
    assert!(!rt.state.discord_host.visible);
    let scenes = active_rooms(&rt);
    assert_eq!(scenes, vec![("room-music".into(), false, 1.0)]);
    exo_kit::proof::settle(&mut rt);
    assert_eq!(rt.state.media.music_nav, nav);
    assert_eq!(rt.state.media.music_start_gen, generation);
    assert!(rt.state.media.music_page_data.is_some());
    assert!(
        (rt.state.chrome.music_y.get() - saved_y).abs() < 1.0,
        "restored {}",
        rt.state.chrome.music_y.get()
    );
    for (method, params) in host.sent() {
        assert!(
            !matches!(params["view"].as_str(), Some("album" | "home" | "library")),
            "refetched on resume: {method} {params}"
        );
    }
}

#[test]
fn leaving_music_bounds_art_without_waking_the_idle_library() {
    use crate::image_cache::CacheRoom;

    let host = RecordingHost::start();
    let mut s = stage_proof::base();
    host.attach(&mut s);
    s.media.playback = None;
    s.refreshing = false;
    s.library_all_games = true;
    s.games = AppState::with_demo_games().games;
    s.settings.onboarding_complete = Some(true);
    s.today = crate::today::TodayState::demo();
    s.today.weather_asked = Some(0.0);
    s.window_visible = true;
    s.chrome.window_focused = true;
    s.images.borrow_mut().clear();
    let cache = s.image_cache.as_ref().unwrap();
    for i in 0..33 {
        let image = cache.rgba(384, 384, vec![i; 384 * 384 * 4]);
        let _ = image.wait();
        let room = if i == 0 {
            CacheRoom::Library
        } else {
            CacheRoom::Music
        };
        s.images
            .borrow_mut()
            .insert(format!("cover-{i}"), Some(image), room, 384.0, 1.0);
    }
    let mut rt = Proof::runtime(s, shell::view, (1280.0, 720.0), 1.0);
    rt.poll = Some(crate::poll_state);
    exo_kit::proof::settle(&mut rt);
    assert!(rt.a11y_json().contains("Boss fights"));
    let before = rt.state.images.borrow().room_bytes(CacheRoom::Music);
    assert!(before > 16 << 20);
    press(&mut rt, "nav-library");
    exo_kit::proof::settle(&mut rt);
    assert_eq!(rt.state.room, Room::Library);
    assert!(rt.a11y_json().contains("All games"));
    rt.frame(1.0);
    let retained = rt.state.images.borrow().room_bytes(CacheRoom::Music);
    let commits = rt.stats.commits;
    let mut wakes = 0;
    let mut active = 0;
    for _ in 0..60 {
        if rt
            .wake_deadline()
            .is_some_and(|due| due <= rt.clock() + 0.5)
        {
            wakes += 1;
        }
        active += usize::from(rt.frame(0.5));
    }
    let redraws = rt.stats.commits - commits;
    eprintln!(
        "music bytes {before} -> {retained}; idle wakes={wakes} active={active} commits={redraws}"
    );
    assert_eq!((wakes, active, redraws), (0, 0, 0));
    assert!(retained > 0 && retained <= 16 << 20);
    assert_eq!(rt.state.images.borrow().room_count(CacheRoom::Library), 1);
    press(&mut rt, "nav-music");
    rt.frame(FRAME);
    assert!(rt.a11y_json().contains("Boss fights"));
    let visibility: Vec<_> = host
        .sent()
        .into_iter()
        .filter(|(method, _)| method == "music.warm")
        .filter_map(|(_, params)| params["roomVisible"].as_bool())
        .collect();
    assert_eq!(visibility, [false, true]);
}

#[tear_pbt::test(runs = 12)]
fn music_visibility_follows_accepted_room_changes() {
    use tear_pbt::prelude::*;

    let steps = r#gen::vec(r#gen::constant_from([false, true]), 1..=6);
    property(steps, |_cx, steps: Vec<bool>| {
        let host = RecordingHost::start();
        let mut rt = seeded_shell(&host, (1280, 720));
        let _ = host.sent();
        for music in steps.into_iter().chain([false, true]) {
            let changed = (rt.state.room == Room::Music) != music;
            press(&mut rt, if music { "nav-music" } else { "nav-library" });
            rt.frame(FRAME);
            assert_eq!(rt.presented("room-music").is_some(), music);
            let notices: Vec<_> = host
                .sent()
                .into_iter()
                .filter(|(method, _)| method == "music.warm")
                .filter_map(|(_, params)| params["roomVisible"].as_bool())
                .collect();
            assert_eq!(
                notices,
                changed.then_some(music).as_slice(),
                "music room visibility"
            );
        }
        assert!(rt.a11y_json().contains("Underworld Sessions"));
    })
    .check();
}

#[tear_pbt::test(runs = 8)]
fn paused_song_resumes_from_the_mini_player_or_dock_after_a_room_change() {
    use tear_pbt::prelude::*;

    property(
        r#gen::constant_from([46, 61, 300, 899]),
        |_cx, seconds: i32| {
            for dock in [false, true] {
                let host = RecordingHost::start();
                let mut rt = seeded_shell(&host, (1920, 1080));
                press(&mut rt, "music-toggle");
                rt.frame(FRAME);
                let song = rt.state.media.playback.as_ref().unwrap();
                assert_eq!(song.status, "paused", "dock paused the song");
                let position = song.position_ms;
                let title = song.title.clone();
                let _ = host.sent();
                press(&mut rt, "nav-library");
                rt.frame(FRAME);
                rt.frame(f64::from(seconds));
                assert!(rt.presented("music-mini-player").is_some(), "mini player");
                assert!(rt.a11y_json().contains("Play music"), "paused control");
                if dock {
                    press(&mut rt, "nav-music");
                    rt.frame(FRAME);
                    press(&mut rt, "music-toggle");
                } else {
                    let key = ["mini-toggle", "mini-toggle-medium", "mini-toggle-compact"]
                        .into_iter()
                        .find(|k| rt.find(k).is_some())
                        .expect("mini player toggle");
                    press(&mut rt, key);
                }
                rt.frame(FRAME);
                let song = rt.state.media.playback.as_ref().unwrap();
                assert_eq!(song.title, title, "same title");
                assert_eq!(song.position_ms, position, "same position");
                let calls = host.sent();
                assert!(
                    calls
                        .iter()
                        .any(|(m, p)| m == "music.warm" && p["roomVisible"] == false),
                    "sent room exit"
                );
                assert!(
                    calls
                        .iter()
                        .any(|(m, p)| m == "music.control" && p["action"] == "toggle"),
                    "resumed loaded song"
                );
            }
        },
    )
    .check();
}

#[test]
fn the_tour_leaving_music_tells_the_player_it_left() {
    let host = RecordingHost::start();
    let mut rt = seeded_shell(&host, (1920, 1080));
    rt.update(|s, _| s.start_tour());
    exo_kit::proof::settle(&mut rt);
    press(&mut rt, "exo-tour-dot-music");
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("room-music").is_some());
    let _ = host.sent();
    press(&mut rt, "exo-tour-dot-downloads");
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("room-library").is_some());
    assert!(
        host.sent()
            .iter()
            .any(|(method, params)| { method == "music.warm" && params["roomVisible"] == false })
    );
}

#[test]
fn a_late_captures_list_cannot_repopulate_the_room_after_leaving() {
    let host = RecordingHost::start();
    let mut rt = seeded_shell(&host, (1920, 1080));
    let open = |rt: &mut Runtime<AppState>| {
        press(rt, "top-capture-btn");
        exo_kit::proof::settle(rt);
        press(rt, "ctx-cap-all");
        exo_kit::proof::settle(rt);
        assert!(rt.state.media.captures_ui.open);
    };
    press(&mut rt, "nav-library");
    exo_kit::proof::settle(&mut rt);
    open(&mut rt);
    let generation = rt.state.media.captures_ui.list_gen;
    assert!(rt.state.media.captures_ui.loading);
    press(&mut rt, "nav-music");
    exo_kit::proof::settle(&mut rt);
    assert!(rt.presented("room-music").is_some());
    rt.update(|s, _| {
        s.captures_loaded_gen(
            generation,
            "all",
            Some(exo_rpc::CaptureListReply {
                ok: true,
                present: true,
                total: 1,
                items: vec![exo_rpc::CaptureItemDto {
                    id: "old".into(),
                    kind: "screenshot".into(),
                    name: "Previous visit".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
        );
    });
    press(&mut rt, "nav-library");
    exo_kit::proof::settle(&mut rt);
    open(&mut rt);
    assert!(rt.state.media.captures_ui.list.is_none());
    assert!(!rt.a11y_json().contains("Previous visit"));
    assert!(rt.state.media.captures_ui.loading);
}

fn proof_png(
    proof: &mut Proof,
    rt: &mut Runtime<AppState>,
    size: (u32, u32),
    dir: &Path,
    tag: &str,
) {
    let (w, h) = size;
    let rgba = proof.render(rt, size);
    let stem = format!("{w}x{h}-{tag}");
    let pixels = image::RgbaImage::from_raw(w, h, rgba).unwrap();
    pixels.save(dir.join(format!("{stem}.png"))).unwrap();
    let top = image::imageops::crop_imm(&pixels, w / 2 - 185, 0, 370, 72).to_image();
    image::imageops::resize(&top, 1480, 288, image::imageops::FilterType::Nearest)
        .save(dir.join(format!("{stem}-nav-4x.png")))
        .unwrap();
    let edge = image::imageops::crop_imm(&pixels, w - 76, 34, 76, 210).to_image();
    image::imageops::resize(&edge, 304, 840, image::imageops::FilterType::Nearest)
        .save(dir.join(format!("{stem}-edge-4x.png")))
        .unwrap();
}

#[test]
#[ignore = "renders GPU proofs on demand; set EXO_ROOM_SWITCH_PROOFS to an output directory"]
fn room_switch_frame_proofs() {
    let output = std::env::var_os("EXO_ROOM_SWITCH_PROOFS").expect("proof directory");
    let output = Path::new(&output);
    std::fs::create_dir_all(output).unwrap();
    let mut proof = Proof::new();

    for size in [(1280, 720), (1920, 1080), (2560, 1440)] {
        let host = RecordingHost::start();
        let mut rt = seeded_shell(&host, size);
        rt.wheel(650.0, 580.0, 530.0);
        rt.frame(FRAME);
        rt.settle_all();
        rt.frame(FRAME);
        proof_png(&mut proof, &mut rt, size, output, "music-scrolled");
        for (button, room, tag) in [
            ("nav-library", Room::Library, "library"),
            ("nav-discord", Room::Discord, "discord"),
            ("nav-music", Room::Music, "music-return"),
            ("nav-library", Room::Library, "library-return"),
            ("nav-settings", Room::Library, "settings"),
        ] {
            let start = Instant::now();
            press(&mut rt, button);
            rt.frame(FRAME);
            let cpu_ms = start.elapsed().as_secs_f64() * 1000.0;
            let scenes = active_rooms(&rt);
            let visibility = rt.state.discord_host.visible;
            assert_eq!(rt.state.room, room);
            let calls: Vec<_> = host
                .sent()
                .into_iter()
                .filter(|(method, _)| method.starts_with("discord.host."))
                .map(|(method, _)| method)
                .collect();
            eprintln!("{size:?} {tag}: cpu_ms={cpu_ms:.3} {scenes:?} guest={visibility} {calls:?}");
            proof_png(&mut proof, &mut rt, size, output, tag);
        }
    }
}
