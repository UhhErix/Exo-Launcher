use super::dock::{dock_search_w, dock_span, tab_nav};
use super::home::top_picks;
use super::mini::{
    MINI_FULL_MIN_W, MINI_MEDIUM_MIN_W, MINI_SEEK_HIT, MINI_SEEK_TRACK, MINI_SMALL_MIN_W,
    MINI_TINY_MIN_W, MiniStep,
};
use super::*;
use crate::shell;
use rune::{Env, Mods, Runtime};

fn settled(state: AppState, size: (f32, f32), scale: f32) -> Runtime<AppState> {
    let mut rt = Runtime::new(state, shell::view, size, Env::new(true, scale));
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    rt
}

fn rect_of(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0
}

const ANY_RES: [(f32, f32); 9] = [
    (900.0, 720.0),
    (1280.0, 720.0),
    (1366.0, 768.0),
    (1600.0, 900.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3440.0, 1440.0),
    (3840.0, 2160.0),
    (900.0, 1400.0),
];

fn rects_intersect(a: [f32; 4], b: [f32; 4]) -> bool {
    let eps = 0.25;
    a[0] + a[2] > b[0] + eps
        && b[0] + b[2] > a[0] + eps
        && a[1] + a[3] > b[1] + eps
        && b[1] + b[3] > a[1] + eps
}

fn sample_playing_state() -> AppState {
    let mut s = AppState::with_demo_games();
    s.room = Room::Library;
    s.media.music_service = MusicService::Spotify;
    s.media.music_room_state = MusicRoomState::Running;
    s.media.music_volume = 0.78;
    s.media.music_muted = false;
    s.media.playback = Some(exo_rpc::MusicPlayback {
        status: "playing".into(),
        title: "Midnight City".into(),
        artist: "M83".into(),
        album: "Hurry Up, We’re Dreaming".into(),
        position_ms: Some(102_000),
        duration_ms: Some(243_000),
        can_play: true,
        can_pause: true,
        can_prev: true,
        can_next: true,
        can_seek: true,
        ..Default::default()
    });
    s
}

proptest::proptest! {
    #[test]
    fn prop_m01_music_09_dock_and_immersion_layout_finite_non_negative_e7310766(
        vw in proptest::num::f32::ANY,
        vh in proptest::num::f32::ANY,
        tabs_w in proptest::num::f32::ANY,
    ) {
        let l = immersion_dock_layout(vw, vh, tabs_w);
        for v in [
            l.capsule_w,
            l.pad_x,
            l.seek_w,
            l.control_gap,
            l.left_w,
            l.right_w,
            l.volume_w,
        ] {
            proptest::prop_assert!(v.is_finite() && v >= 0.0);
        }
        if vw.is_finite() && (320.0..=8192.0).contains(&vw) {
            let (left, width) = dock_span(vw);
            proptest::prop_assert!(left.is_finite() && width.is_finite() && width >= 0.0);
            let dock_gap = if width < DOCK_COMPACT_BELOW {
                CONTROL_GAP
            } else {
                DOCK_GAP
            };
            let search_w = dock_search_w(width, 200.0, dock_gap);
            proptest::prop_assert!(search_w.is_finite() && search_w >= 0.0);
            let gutter = room_gutter(vw);
            let f = Frame {
                vw,
                vh: if vh.is_finite() { vh.clamp(320.0, 4320.0) } else { 1080.0 },
                gutter,
                panel_w: 0.0,
                content_w: (vw - gutter * 2.0).max(320.0),
                scale: 1.0,
                ground: Ground::Void,
            };
            let (tc, tw) = tile_columns(f);
            let (pc, pw) = pick_columns(f);
            let lc = list_columns(f.content_w);
            proptest::prop_assert!(tc >= 1 && tw.is_finite() && tw > 0.0);
            proptest::prop_assert!(pc >= 1 && pw.is_finite() && pw > 0.0);
            proptest::prop_assert!(lc >= 1);
        }
    }

    #[test]
    fn prop_music_dock_clearance_and_nav_direction_invariants(
        vw in 900.0_f32..=3840.0_f32,
        vh in 600.0_f32..=2160.0_f32,
        top in 0.0_f32..=2400.0_f32,
        ops in proptest::collection::vec(0u8..5, 1..24),
    ) {
        let gutter = room_gutter(vw);
        proptest::prop_assert!((24.0..=64.0).contains(&gutter));
        let (dock_l, dock_w) = dock_span(vw);
        proptest::prop_assert!(dock_l >= 0.0 && dock_l + dock_w <= vw + 1.0);
        let fold_y = (vh - DOCK_RESERVE).max(0.0);
        if top < fold_y && top + CONTROL_H > fold_y - crate::music_look::FOLD_MARGIN {
            proptest::prop_assert!(header_under_dock(top, CONTROL_H, vh));
        }

        let mut s = AppState::default();
        for op in ops {
            match op {
                0 => {
                    let next = MusicNav::Collection {
                        uri: format!("spotify:album:a{}", s.media.music_history.len()),
                        kind: "album".into(),
                        title: "Album".into(),
                        edit: false,
                    };
                    let changed = s.media.music_nav != next;
                    s.music_open_nav(next);
                    if changed {
                        proptest::prop_assert_eq!(s.media.music_nav_dir, 1.0);
                    }
                }
                1 => {
                    let had = !s.media.music_history.is_empty();
                    s.music_go_back();
                    if had {
                        proptest::prop_assert_eq!(s.media.music_nav_dir, -1.0);
                    }
                }
                2 => {
                    s.music_reset_nav(MusicNav::Home);
                    proptest::prop_assert_eq!(s.media.music_nav_dir, 0.0);
                    proptest::prop_assert!(s.media.music_history.is_empty());
                }
                3 => {
                    let next = MusicNav::Library;
                    let changed = s.media.music_nav != next;
                    s.music_open_nav(next);
                    if changed {
                        proptest::prop_assert_eq!(s.media.music_nav_dir, 1.0);
                    }
                }
                _ => {
                    s.music_reset_nav(MusicNav::Songs);
                    proptest::prop_assert_eq!(s.media.music_nav_dir, 0.0);
                }
            }
        }
    }
}

#[test]
#[ignore = "measures worst animation frame time at 2560x1440 for Music v5 transitions"]
fn measure_music_v5_animations_1440() {
    let size = (2560_u32, 1440_u32);
    let gpu = rune::render::Gpu::headless();
    let mut renderer = exo_kit::proof::window_renderer(&gpu);
    let target =
        rune::render::Offscreen::with_format(&gpu.device, size.0, size.1, renderer.format());
    let mut run_anim = |name: &str,
                        init: AppState,
                        trigger: fn(&mut AppState, &mut Tx),
                        steps: usize|
     -> (f64, usize) {
        let text_sys = rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
        let mut rt = Runtime::with_text(
            init,
            shell::view,
            (size.0 as f32, size.1 as f32),
            Env::new(true, 1.0),
            text_sys,
        );
        exo_kit::proof::as_window(&mut rt);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        renderer.prepare(
            &gpu.device,
            &gpu.queue,
            &mut rt.text.atlas,
            &rt.instances,
            size,
        );
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        renderer.draw(&mut enc, &target.view, rt.clear_color());
        gpu.queue.submit([enc.finish()]);

        rt.update(trigger);
        let mut worst_ms = 0.0_f64;
        let mut worst_steady_ms = 0.0_f64;
        let mut first_ms = 0.0_f64;
        let mut worst_build = 0.0_f64;
        let mut worst_paint = 0.0_f64;
        let mut active = 0usize;
        for i in 0..steps {
            let t0 = std::time::Instant::now();
            if rt.frame(1.0 / 60.0) {
                active += 1;
            }
            let t1 = std::time::Instant::now();
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                size,
            );
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            gpu.queue.submit([enc.finish()]);
            let t2 = std::time::Instant::now();
            let b_ms = (t1 - t0).as_secs_f64() * 1000.0;
            let p_ms = (t2 - t1).as_secs_f64() * 1000.0;
            let dt_ms = b_ms + p_ms;
            if i == 0 {
                first_ms = dt_ms;
            } else {
                worst_steady_ms = worst_steady_ms.max(dt_ms);
                worst_build = worst_build.max(b_ms);
                worst_paint = worst_paint.max(p_ms);
            }
            worst_ms = worst_ms.max(dt_ms);
        }
        rt.settle_all();
        let mut rest_active = 0usize;
        for _ in 0..30 {
            if rt.frame(1.0 / 60.0) {
                rest_active += 1;
            }
        }
        eprintln!(
            "[anim-1440] {name}: first={first_ms:.3}ms steady_worst={worst_steady_ms:.3}ms (build={worst_build:.3}ms paint={worst_paint:.3}ms) all_worst={worst_ms:.3}ms active_frames={active} rest_active={rest_active}"
        );
        (worst_steady_ms, rest_active)
    };

    type AnimInit = fn() -> AppState;
    type AnimTrigger = fn(&mut AppState, &mut Tx);
    type AnimCase = (&'static str, AnimInit, AnimTrigger, usize);
    let cases: Vec<AnimCase> = vec![
        (
            "dock-tab-pill-slide",
            stage_proof::base,
            |s, _| {
                let f = s.media.music_library_filter.clone();
                s.music_show_library(Some(f));
            },
            18,
        ),
        (
            "home-to-album-push",
            stage_proof::base,
            |s, _| {
                s.music_open_nav(MusicNav::Collection {
                    uri: "spotify:album:under".into(),
                    kind: "album".into(),
                    title: "Underworld Sessions".into(),
                    edit: false,
                });
            },
            18,
        ),
        (
            "home-to-immersive-flight",
            stage_proof::base,
            |s, tx| open_music_immersion(s, tx, "music-bar-art"),
            22,
        ),
        (
            "immersive-to-home-return",
            || {
                let mut s = stage_proof::base();
                s.media.music_immersion = true;
                s
            },
            |s, tx| close_music_immersion(s, tx),
            22,
        ),
        (
            "side-panel-sound-open",
            stage_proof::base,
            |s, _| s.media.music_panel = Some(MusicPanel::Sound),
            20,
        ),
        (
            "loading-to-home-dock-enter",
            || {
                let mut s = stage_proof::base();
                s.media.music_room_state = MusicRoomState::Loading;
                s.media.music_home_sections.clear();
                s.media.music_recent.clear();
                s.media.music_library.clear();
                s.media.playback = None;
                s.media.music_track_uri.clear();
                s
            },
            |s, _| {
                let mut ready = stage_proof::base();
                s.media.music_room_state = MusicRoomState::Running;
                s.media.music_home_sections = std::mem::take(&mut ready.media.music_home_sections);
                s.media.music_recent = std::mem::take(&mut ready.media.music_recent);
                s.media.music_library = std::mem::take(&mut ready.media.music_library);
                s.media.playback = ready.media.playback.take();
                s.media.music_track_uri = std::mem::take(&mut ready.media.music_track_uri);
            },
            20,
        ),
    ];

    for (name, build, trigger, steps) in cases {
        let (worst_ms, rest_active) = run_anim(name, build(), trigger, steps);
        assert!(
            worst_ms <= 8.0,
            "{name}: worst frame {worst_ms:.3}ms exceeded 8ms at 2560x1440"
        );
        if name != "home-to-immersive-flight" {
            assert_eq!(
                rest_active, 0,
                "{name}: must have zero active frames at rest"
            );
        }
    }
}

#[test]
#[ignore]
fn render_v7_space_extra_proofs() {
    let dir = std::env::var("EXO_PROOF_DIR")
        .map(std::path::PathBuf::from)
        .expect("EXO_PROOF_DIR");
    std::fs::create_dir_all(&dir).expect("create proof dir");
    let mut proof = exo_kit::proof::Proof::new();
    let save =
        |proof: &mut exo_kit::proof::Proof, name: &str, state: AppState, size: (f32, f32)| {
            let mut rt = settled(state, size, 1.0);
            let path = dir.join(format!("{name}-{}x{}.png", size.0 as u32, size.1 as u32));
            proof.save(&mut rt, (size.0 as u32, size.1 as u32), &path);
        };
    for size in [(1280.0_f32, 720.0_f32), (3440.0, 1440.0)] {
        save(&mut proof, "album", stage_proof::album_state(0), size);
        save(&mut proof, "playlist", stage_proof::playlist_state(), size);
        save(&mut proof, "artist", stage_proof::artist_state(), size);
    }
}

fn fs_frame(rt: &mut Runtime<AppState>, t: &mut f64) {
    *t += 1.0 / 60.0;
    rt.frame(*t);
    rt.settle_all();
}

fn focused_key(rt: &Runtime<AppState>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

mod art;
mod controls;
mod fullscreen;
mod home;
mod immersion;
mod menus;
mod mini;
mod pages;
mod playback;
mod shelves;
