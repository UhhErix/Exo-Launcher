//! Round 5 adaptive glass: dark surfaces draw nothing, active blur is scissored to reach.

mod probes;
mod timing;
mod workload;

use exo_kit::glass::{self, Look};
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig, RgbaFrame};
use rune::{App, AppSpec, Cx, El, el, row};

const W: u32 = 720;
const H: u32 = 368;
const PILL_X: f32 = 120.0;
const PILL_Y: f32 = 148.0;
const PILL_W: f32 = 480.0;
const PILL_H: f32 = 56.0;

struct AdaptiveReset;
impl Drop for AdaptiveReset {
    fn drop(&mut self) {
        glass::follow_system(false);
        glass::uninstall();
        glass::set_look(Look::default());
        glass::set_diffusion_override(None);
        glass::set_adaptive_override(None);
        exo_kit::set_motion_reduced(false);
    }
}

struct SyntheticGuard;
impl SyntheticGuard {
    fn on() -> Self {
        crate::liquid_glass_proof::force_synthetic(true);
        Self
    }
}
impl Drop for SyntheticGuard {
    fn drop(&mut self) {
        crate::liquid_glass_proof::force_synthetic(false);
    }
}

struct DotState {
    size: (f32, f32),
    art: rune::Pixels,
}

fn dot_pixels(dot: Option<[f32; 4]>) -> rune::Pixels {
    let mut data = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let hit = dot.is_some_and(|[dx, dy, dw, dh]| {
                px >= dx && px < dx + dw && py >= dy && py < dy + dh
            });
            let v = if hit { 255 } else { 0 };
            data.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let pixels = rune::Pixels::new();
    pixels.set(W, H, data);
    pixels
}

impl Default for DotState {
    fn default() -> Self {
        Self {
            size: (W as f32, H as f32),
            art: dot_pixels(None),
        }
    }
}

fn dot_view(s: &DotState, _: &mut Cx<DotState>) -> El {
    glass::begin_frame();
    let (w, h) = s.size;
    let mut root = el()
        .size(w, h)
        .fill(exo_kit::BG)
        .child(el().size(w, h).pixels_fit(&s.art, rune::SurfaceFit::Fill));
    root = root.child(glass::frame_capture());
    let pill_row = row()
        .size(PILL_W, PILL_H)
        .radius(exo_kit::RADIUS_PILL)
        .justify_center()
        .center_y();
    let pill = exo_kit::material(pill_row, exo_kit::Material::Bar, exo_kit::Ground::Glass);
    root.child(pill.absolute(PILL_X, PILL_Y))
}

struct DotHarness {
    stepper: HeadlessStepper<DotState>,
}

impl DotHarness {
    fn new() -> Self {
        let size = (W as f32, H as f32);
        let mut spec = AppSpec::new("Glass r5 reach", size, DotState::default, dot_view);
        spec.fonts = exo_kit::FONTS;
        spec.families = exo_kit::FONT_FAMILIES;
        let app = App::new(spec).effect_compositor(glass::compositor());
        let stepper = app
            .headless_stepper(HeadlessStepperConfig {
                size: Some(size),
                scale: 1.0,
                gpu_timestamps: false,
                ..HeadlessStepperConfig::default()
            })
            .expect("stepper");
        Self { stepper }
    }

    fn render(&mut self, state: DotState) -> RgbaFrame {
        *self.stepper.state_mut() = state;
        for _ in 0..3 {
            self.stepper.runtime_mut().invalidate();
            self.stepper.step_frame().expect("step");
        }
        self.stepper.read_rgba_buffer().expect("read back")
    }
}

fn px(frame: &RgbaFrame, x: u32, y: u32) -> [u8; 3] {
    let p = exo_kit::proof::pixel(&frame.bytes, frame.width, x, y);
    [p[0], p[1], p[2]]
}

fn rect_diff(frame_a: &RgbaFrame, frame_b: &RgbaFrame, rect: [f32; 4]) -> u32 {
    let x0 = rect[0].floor().max(0.0) as u32;
    let y0 = rect[1].floor().max(0.0) as u32;
    let x1 = (rect[0] + rect[2]).ceil().min(frame_a.width as f32) as u32;
    let y1 = (rect[1] + rect[3]).ceil().min(frame_a.height as f32) as u32;
    let mut count = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            if px(frame_a, x, y) != px(frame_b, x, y) {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn glass_r5_adaptive_identity_matches_forced_full() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = AdaptiveReset;
    let _frost = crate::liquid_glass_proof::Frost;
    let _compositor = glass::compositor();
    glass::follow_system(false);
    let scenes = [
        "home",
        "all-games",
        "music-home-top",
        "music-albums",
        "music-album-real",
        "music-album-real-playing",
        "captures",
        "empty",
        "settings",
        "music-home-scrolled",
        "all-games-select",
        "music-library",
        "game-page",
        "typecast-bright",
    ];
    for look in [Look::Bold, Look::Calm] {
        glass::set_look(look);
        for size in [(1920u32, 1080u32), (2560u32, 1440u32)] {
            for scene in scenes {
                glass::set_adaptive_override(Some(true));
                glass::reset_frame_stats();
                let adaptive = crate::liquid_glass_proof::shoot(scene, size, true);
                let total = glass::surfaces_total_last_frame();
                let dark = glass::surfaces_dark_last_frame();
                let active = glass::surfaces_active_last_frame();
                let captures = glass::backdrop_captures_last_frame();
                let blur_passes = glass::blur_passes_last_frame();
                let blurred = glass::blurred_area_pixels_last_frame();
                let pct = blurred / (f64::from(size.0) * f64::from(size.1)) * 100.0;
                if scene.starts_with("music-album-real") {
                    // The album haze is a full-window art image painted under every glass surface,
                    // and the adaptive check reads paint instances, not pixels: every surface over
                    // it is active, so the blur may cover the whole viewport. (Under the old Rune
                    // fork the haze was not yet painted when this frame was taken, which is why a
                    // tighter bound held there.) What must hold is that the capture is shared and
                    // the frames match forced full, below.
                    assert!(
                        active > 0,
                        "{scene} {size:?}: the glass over the album art is drawn"
                    );
                    assert_eq!(captures, 1, "{scene} {size:?}: one shared capture");
                    // The full-window blur must come from the haze, so the haze must be there.
                    let mut rt = exo_kit::proof::Proof::runtime(
                        crate::liquid_glass_proof::scene(scene),
                        crate::shell::view,
                        (size.0 as f32, size.1 as f32),
                        1.0,
                    );
                    exo_kit::proof::settle(&mut rt);
                    assert!(
                        rt.presented("ambient-music-page").is_some(),
                        "{scene} {size:?}: the album haze is painted under the glass"
                    );
                }
                if scene == "empty" {
                    // At 1x the first Library glyph reaches the conservative top-bar margin.
                    assert!(dark > 0 && active > 0);
                    assert_eq!(total, active + dark);
                    assert_eq!(captures, 1);
                    assert!(blur_passes > 0 && pct > 0. && pct < 5.);
                    let drawn = glass::drawn_last_frame();
                    let nav = adaptive.comparison.expect("navigation");
                    assert!(drawn.iter().all(|r| r[0] + r[2] < nav[0]));
                    if size.0 == 1920 {
                        assert_eq!(drawn.len(), 2, "search and mini player");
                    }
                    assert_eq!(glass::glass_draws_last_frame(), active);
                    assert_eq!(adaptive.fallback, 0);
                }
                assert!(glass::reach_evaluations_last_frame() >= total);
                glass::set_adaptive_override(Some(false));
                let full = crate::liquid_glass_proof::shoot(scene, size, true);
                eprintln!(
                    "R5 adaptive {look:?} {scene} {}x{}: surfaces={total} dark={dark} active={active} captures={captures} blur_passes={blur_passes} blurred_area={pct:.2}% rune_passes={} full_passes={} full_captures={}",
                    size.0, size.1, adaptive.render_passes, full.render_passes, full.captures
                );
                assert!(u32::from(adaptive.render_passes) > captures);
                assert_eq!(
                    u32::from(adaptive.render_passes) + full.captures,
                    u32::from(full.render_passes) + captures,
                    "{scene}: every skipped copy removes a pass"
                );
                if scene == "empty" {
                    assert_eq!(full.captures, 1);
                    assert_eq!(adaptive.render_passes, full.render_passes);
                }
                assert_eq!(
                    glass::reach_evaluations_last_frame(),
                    0,
                    "{scene}: reach is adaptive-only work"
                );
                assert_eq!(adaptive.frame.width, full.frame.width);
                assert_eq!(adaptive.frame.height, full.frame.height);
                assert!(
                    adaptive.frame.bytes == full.frame.bytes,
                    "{scene} {}x{}: adaptive frame differs from forced full",
                    size.0,
                    size.1
                );
            }
        }
    }
    // Also check the remaining looks on the dock scene at 1920x1080.
    for look in Look::ALL
        .into_iter()
        .filter(|look| !matches!(look, Look::Bold | Look::Calm))
    {
        glass::set_look(look);
        glass::set_adaptive_override(Some(true));
        let adaptive = crate::liquid_glass_proof::shoot("music-home-scrolled", (1920, 1080), true);
        glass::set_adaptive_override(Some(false));
        let full = crate::liquid_glass_proof::shoot("music-home-scrolled", (1920, 1080), true);
        assert_eq!(
            adaptive.frame.bytes, full.frame.bytes,
            "music-home-scrolled {look:?}: adaptive frame differs from forced full"
        );
    }
    glass::set_look(Look::Calm);
}

#[test]
fn a_dark_library_at_double_scale_skips_the_copy_and_all_glass_draws() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = AdaptiveReset;
    let _frost = crate::liquid_glass_proof::Frost;
    glass::follow_system(false);
    for look in [Look::Bold, Look::Calm] {
        glass::set_look(look);
        let shoot = || crate::liquid_glass_proof::shoot_scaled("empty", (1280, 720), true, 0., 2.);
        glass::set_adaptive_override(Some(true));
        glass::reset_frame_stats();
        let adaptive = shoot();
        let total = glass::surfaces_total_last_frame();
        assert!(total > 0);
        assert_eq!(glass::surfaces_dark_last_frame(), total);
        assert_eq!(glass::surfaces_active_last_frame(), 0);
        assert_eq!((adaptive.frame.width, adaptive.frame.height), (2560, 1440));
        assert_eq!(
            (adaptive.captures, adaptive.blur_passes, adaptive.fallback),
            (0, 0, 0)
        );
        assert_eq!(glass::blurred_area_pixels_last_frame(), 0.);
        assert_eq!(glass::glass_draws_last_frame(), 0);
        assert_eq!(glass::blur_texture_allocations(), 0);
        glass::set_adaptive_override(Some(false));
        let full = shoot();
        eprintln!(
            "R5 dark Library {look:?} 2560x1440 2x: dark={total}/{total} passes={} full_passes={}",
            adaptive.render_passes, full.render_passes
        );
        assert_eq!(full.captures, 1);
        assert_eq!(adaptive.render_passes + 1, full.render_passes);
        assert!(adaptive.frame.bytes == full.frame.bytes);
    }
}

#[test]
fn a_frame_with_no_glass_goes_through_runes_own_pass_and_comes_back_whole() {
    let _reset = AdaptiveReset;
    let _frost = crate::liquid_glass_proof::Frost;
    glass::set_look(Look::Calm);
    glass::set_adaptive_override(Some(false));
    let dot = [PILL_X + 40.0, PILL_Y + 8.0, 40.0, 40.0];
    let state = || DotState {
        art: dot_pixels(Some(dot)),
        ..DotState::default()
    };
    let mut harness = DotHarness::new();
    glass::follow_system(false);
    let before = harness.render(state());
    assert!(glass::glass_draws_last_frame() > 0);
    assert!(!glass::default_pass_last_frame());

    glass::follow_system(true);
    let plain = harness.render(state());
    assert_eq!(glass::surfaces_total_last_frame(), 0);
    assert_eq!(glass::glass_draws_last_frame(), 0);
    assert_eq!(glass::backdrop_captures_last_frame(), 0);
    assert!(glass::default_pass_last_frame());

    glass::follow_system(false);
    let after = harness.render(state());
    assert!(glass::glass_draws_last_frame() > 0);
    assert!(
        before.bytes == after.bytes,
        "glass differs after a plain frame"
    );

    glass::follow_system(true);
    let size = (W as f32, H as f32);
    let mut spec = AppSpec::new("Glass r5 plain", size, DotState::default, dot_view);
    spec.fonts = exo_kit::FONTS;
    spec.families = exo_kit::FONT_FAMILIES;
    let _installed_but_not_attached = glass::compositor();
    assert!(glass::solid_fallback());
    let mut bare = App::new(spec)
        .headless_stepper(HeadlessStepperConfig {
            size: Some(size),
            scale: 1.0,
            gpu_timestamps: false,
            ..HeadlessStepperConfig::default()
        })
        .expect("stepper");
    *bare.state_mut() = state();
    for _ in 0..3 {
        bare.runtime_mut().invalidate();
        bare.step_frame().expect("step");
    }
    let reference = bare.read_rgba_buffer().expect("read back");
    assert!(
        plain.bytes == reference.bytes,
        "a frame with no glass differs from Rune's own"
    );
}
#[test]
fn glass_r5_adaptive_active_metrics_for_music_home() {
    let _reset = AdaptiveReset;
    let _synthetic = SyntheticGuard::on();
    let _frost = crate::liquid_glass_proof::Frost;
    let _compositor = glass::compositor();
    glass::follow_system(false);
    glass::set_look(Look::Calm);
    glass::set_adaptive_override(Some(true));
    glass::reset_frame_stats();
    let shot = crate::liquid_glass_proof::shoot("music-home-scrolled", (2560, 1440), true);
    assert_eq!(glass::backdrop_captures_last_frame(), 1);
    assert_eq!(glass::fallback_draws_last_frame(), 0);
    assert_eq!(shot.captures, 1);
    assert_eq!(shot.fallback, 0);
    let active = glass::surfaces_active_last_frame();
    let total = glass::surfaces_total_last_frame();
    assert_eq!(glass::glass_draws_last_frame(), active);
    assert!(active > 0);
    assert!(total >= active);
    assert_eq!(total, active + glass::surfaces_dark_last_frame());
    let area = glass::blurred_area_pixels_last_frame();
    assert!(area > 0.0);
    let window = 2560.0 * 1440.0;
    assert!(
        area < window / 4.,
        "the header and dock leave the middle clear"
    );
    assert_eq!(
        glass::blur_draws_last_frame(),
        2 * glass::blur_passes_last_frame()
    );
    let pct = area / window * 100.0;
    // The union reach (plus snapping margin) must cover the blurred area.
    let look = glass::look();
    let rects = glass::drawn_last_frame();
    let mut union: Option<[f32; 4]> = None;
    for [x, y, w, h] in rects {
        let bezel = look.bezel(w, h, w.min(h) * 0.5, 1.0);
        let margin = glass::reach_margin(look, 1.0, bezel);
        let r = [x - margin, y - margin, x + w + margin, y + h + margin];
        union = Some(match union {
            None => r,
            Some(u) => [
                u[0].min(r[0]),
                u[1].min(r[1]),
                u[2].max(r[2]),
                u[3].max(r[3]),
            ],
        });
    }
    let union = union.expect("active surfaces");
    let grid = if look.blur_levels() == 2 { 4.0 } else { 8.0 };
    let bound = (union[2] - union[0] + 2.0 * grid) * (union[3] - union[1] + 2.0 * grid);
    assert!(
        area <= f64::from(bound) + 1.0,
        "blurred area {area:.0} exceeds reach union + snap margin {bound:.0}"
    );
    eprintln!(
        "R5 adaptive active music-home-scrolled 2560x1440: surfaces={total} dark={} active={active} captures=1 blur_passes={} blur_draws={} blurred_area={pct:.2}% ({area:.0}px)",
        glass::surfaces_dark_last_frame(),
        glass::blur_passes_last_frame(),
        glass::blur_draws_last_frame()
    );
}

#[test]
fn glass_r5_adaptive_sweep_no_pop() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = AdaptiveReset;
    let _synthetic = SyntheticGuard::on();
    let _frost = crate::liquid_glass_proof::Frost;
    let _compositor = glass::compositor();
    glass::follow_system(false);
    glass::set_look(Look::Calm);
    let size = (1280.0_f32, 720.0_f32);
    let mut adaptive = workload::music_stepper(size, false);
    let mut full = workload::music_stepper(size, false);
    let step_one = |stepper: &mut HeadlessStepper<crate::AppState>, adaptive_on: bool| {
        glass::set_adaptive_override(Some(adaptive_on));
        stepper.runtime_mut().invalidate();
        stepper.step_frame().expect("step");
    };
    for _ in 0..6 {
        step_one(&mut adaptive, true);
        step_one(&mut full, false);
    }
    for (stepper, mode) in [(&mut adaptive, true), (&mut full, false)] {
        stepper
            .runtime_mut()
            .update(|_, tx| tx.scroll_to_instant("music-main-scroll", 0.0, 1_000_000.0));
        step_one(stepper, mode);
        step_one(stepper, mode);
    }
    let max_scroll = adaptive.runtime().state.chrome.music_y.get();
    assert!(
        max_scroll.is_finite() && max_scroll > 400.0,
        "unexpected max scroll {max_scroll}"
    );
    let dock_rects: Vec<[f32; 4]> = ["music-dock-tabs", "music-transport-bar", "music-search-box"]
        .iter()
        .filter_map(|key| {
            adaptive
                .runtime()
                .presented(key)
                .map(|(r, _)| exo_kit::proof::to_device(adaptive.runtime(), r))
        })
        .collect();
    assert!(!dock_rects.is_empty(), "no dock glass surfaces found");
    let dock_rect = dock_rects.iter().fold(dock_rects[0], |u, r| {
        [
            u[0].min(r[0]),
            u[1].min(r[1]),
            (u[0] + u[2]).max(r[0] + r[2]) - u[0].min(r[0]),
            (u[1] + u[3]).max(r[1] + r[3]) - u[1].min(r[1]),
        ]
    });
    let mut baseline_adaptive: Option<RgbaFrame> = None;
    let mut activation_step: Option<u32> = None;
    let mut activation_offset = 0.0_f32;
    let mut first_change_step: Option<u32> = None;
    let mut first_change_offset = 0.0_f32;
    for step in 0..=400u32 {
        let offset = max_scroll - step as f32;
        for stepper in [&mut adaptive, &mut full] {
            stepper
                .runtime_mut()
                .update(|_, tx| tx.scroll_to_instant("music-main-scroll", 0.0, offset));
        }
        step_one(&mut adaptive, true);
        let a_frame = adaptive.read_rgba_buffer().expect("adaptive frame");
        let adaptive_drawn = glass::drawn_last_frame();
        let adaptive_surfaces = (
            glass::surfaces_total_last_frame(),
            glass::surfaces_dark_last_frame(),
            glass::surfaces_active_last_frame(),
            glass::backdrop_captures_last_frame(),
            glass::blur_passes_last_frame(),
            glass::blurred_area_pixels_last_frame(),
        );
        let dock_active = adaptive_drawn.iter().any(|r| {
            dock_rects.iter().any(|d| {
                r[0] < d[0] + d[2] && r[0] + r[2] > d[0] && r[1] < d[1] + d[3] && r[1] + r[3] > d[1]
            })
        });
        if dock_active && activation_step.is_none() {
            activation_step = Some(step);
            activation_offset = offset;
        }
        if let Some(base_frame) = baseline_adaptive.as_ref() {
            if first_change_step.is_none() && rect_diff(&a_frame, base_frame, dock_rect) > 0 {
                first_change_step = Some(step);
                first_change_offset = offset;
            }
        } else {
            baseline_adaptive = Some(a_frame.clone());
        }
        step_one(&mut full, false);
        let f_frame = full.read_rgba_buffer().expect("full frame");
        if a_frame.bytes != f_frame.bytes {
            let mut count = 0u32;
            let mut bbox = (u32::MAX, u32::MAX, 0u32, 0u32);
            let mut sample = None;
            for y in 0..a_frame.height {
                for x in 0..a_frame.width {
                    let a = px(&a_frame, x, y);
                    let f = px(&f_frame, x, y);
                    if a != f {
                        count += 1;
                        bbox = (bbox.0.min(x), bbox.1.min(y), bbox.2.max(x), bbox.3.max(y));
                        if sample.is_none() {
                            sample = Some((x, y, a, f));
                        }
                    }
                }
            }
            panic!(
                "step {step} offset {offset}: adaptive differs from forced full: count={count} bbox={bbox:?} sample={sample:?} adaptive_drawn={adaptive_drawn:?} adaptive_surfaces={adaptive_surfaces:?} full_drawn={:?} full_surfaces=({},{},{},{},{}) adaptive_y={} full_y={}",
                glass::drawn_last_frame(),
                glass::surfaces_total_last_frame(),
                glass::surfaces_dark_last_frame(),
                glass::surfaces_active_last_frame(),
                glass::backdrop_captures_last_frame(),
                glass::blur_passes_last_frame(),
                adaptive.runtime().state.chrome.music_y.get(),
                full.runtime().state.chrome.music_y.get()
            );
        }
    }
    let activation_step = activation_step.expect("dock never became active in sweep");
    let first_change_step = first_change_step.expect("dock pixels never changed in sweep");
    assert!(
        activation_step < first_change_step,
        "dock activation {activation_step} must precede the first changed frame {first_change_step}"
    );
    eprintln!(
        "R5 adaptive sweep: max_scroll={max_scroll:.1}; dock active at scroll offset {activation_offset:.1} (moved {:.1}px from max) step {activation_step}; first dock pixel change at offset {first_change_offset:.1} step {first_change_step}",
        max_scroll - activation_offset
    );
}

#[test]
fn glass_r5_reach_white_dot_boundary_per_look() {
    probes::white_dot_boundary_per_look();
}

#[test]
fn glass_r5_device_recreation_reuploads_identical_uniforms() {
    use rune::EffectCompositor;
    use std::{cell::RefCell, rc::Rc};

    #[derive(Clone)]
    struct Shared(Rc<RefCell<glass::GlassCompositor>>);
    impl EffectCompositor for Shared {
        fn render(&mut self, f: &mut rune::PaintFrame<'_>) {
            self.0.borrow_mut().render(f);
        }
    }
    let _reset = AdaptiveReset;
    glass::follow_system(false);
    let shared = Shared(Rc::new(RefCell::new(
        glass::compositor().track_frame_identity(),
    )));
    let size = (W as f32, H as f32);
    let start = || {
        let spec = AppSpec::new(
            "GPU replacement",
            size,
            || true,
            |lit: &bool, _: &mut Cx<bool>| {
                glass::begin_frame();
                el().size(W as f32, H as f32)
                    .fill(exo_kit::BG)
                    .children(
                        lit.then(|| el().size(100., 100.).fill(exo_kit::FG).absolute(200., 120.)),
                    )
                    .child(glass::frame_capture())
                    .child(
                        exo_kit::material(
                            row().size(PILL_W, PILL_H),
                            exo_kit::Material::Bar,
                            exo_kit::Ground::Glass,
                        )
                        .absolute(PILL_X, PILL_Y),
                    )
            },
        );
        App::new(spec)
            .effect_compositor(shared.clone())
            .headless_stepper(HeadlessStepperConfig {
                size: Some(size),
                scale: 1.,
                gpu_timestamps: false,
                ..Default::default()
            })
            .expect("replacement device")
    };
    let frame = |s: &mut HeadlessStepper<bool>, lit| {
        *s.state_mut() = lit;
        s.runtime_mut().invalidate();
        s.step_frame().expect("step");
        s.read_rgba_buffer().expect("read back")
    };
    glass::set_adaptive_override(Some(false));
    let expected = frame(&mut start(), true);
    assert_eq!(glass::glass_draws_last_frame(), 1);
    for dark in [false, true] {
        shared.0.borrow_mut().release_gpu();
        glass::reset_frame_stats();
        glass::set_adaptive_override(Some(dark));
        let mut next = start();
        if dark {
            frame(&mut next, false);
            assert_eq!(glass::glass_draws_last_frame(), 0);
            assert_eq!(glass::uniform_uploads(), 0, "no surface needs uniforms");
        }
        let actual = frame(&mut next, true);
        assert_eq!(
            glass::uniform_uploads(),
            1,
            "first replacement upload, dark={dark}"
        );
        assert!(!glass::identical_to_last_frame());
        assert!(actual.bytes == expected.bytes, "new buffer, dark={dark}");
    }
}
