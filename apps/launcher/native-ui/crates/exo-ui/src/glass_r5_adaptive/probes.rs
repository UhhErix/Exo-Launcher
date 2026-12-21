use super::*;
use exo_kit::glass::{GlassExt, LiquidGlass};
use exo_kit::{BG, FG};

#[derive(Clone, Copy, Debug, Default)]
enum Paint {
    #[default]
    Black,
    Rect([f32; 4]),
    Overlay,
    Recapture,
    Shadow,
    SoftGradient,
    TurnedIcon,
    TurnedLayer,
}

#[derive(Clone, Copy, Debug)]
struct Scene {
    paint: Paint,
    transparent: bool,
    pressed: bool,
    pill: [f32; 4],
    partner: Option<[f32; 4]>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            paint: Paint::Black,
            transparent: false,
            pressed: false,
            pill: [80., 45.45, 160., 56.],
            partner: None,
        }
    }
}

fn view(scene: &Scene, cx: &mut Cx<Scene>) -> El {
    glass::begin_frame();
    let mut root = el().w_full().h_full().pixel_snap(false);
    if !scene.transparent {
        root = root.fill(BG);
    }
    let shape = || el().absolute(72., 168.).size(176., 80.);
    root = match scene.paint {
        Paint::Black | Paint::Overlay | Paint::Recapture => root,
        Paint::Rect([x, y, w, h]) => root.child(el().absolute(x, y).size(w, h).fill(FG)),
        Paint::Shadow => root.child(shape().shadow(0., 112., FG)),
        Paint::SoftGradient => root.child(shape().gradient(FG, BG).blur(44.)),
        Paint::TurnedIcon => root.child(
            exo_kit::exo_mark(128., FG)
                .absolute(96., 168.)
                .origin(0., 0.)
                .rotate(-std::f32::consts::FRAC_PI_2),
        ),
        Paint::TurnedLayer => root.child(
            shape()
                .rotate(std::f32::consts::FRAC_PI_2)
                .origin(0.5, 0.)
                .blur(4.)
                .child(el().size(176., 44.).fill(FG)),
        ),
    };
    root = root.child(glass::frame_capture());
    if matches!(scene.paint, Paint::Overlay) {
        root = root.child(el().absolute(126., 64.).size(68., 20.).fill(FG));
    }
    if matches!(scene.paint, Paint::Recapture) {
        root = root
            .child(el().absolute(88., 106.).size(140., 12.).fill(FG))
            .child(exo_kit::material(
                el().key("floating").absolute(265., 135.).size(46., 42.),
                exo_kit::Material::Dialog,
                exo_kit::Ground::Void,
            ));
    }
    let glass = LiquidGlass::new(cx);
    let pill = |[x, y, w, h]: [f32; 4]| {
        let mut node = el().absolute(x, y).size(w, h).radius(h.min(w) * 0.5);
        if scene.pressed {
            // Same signal as the live spring at full pressure, without advancing time.
            node = node.child(
                el().absolute(2., 2.)
                    .size(1., 1.)
                    .effect(0x474c_4104)
                    .effect_applies_opacity(true),
            );
        }
        node
    };
    if let Some(second) = scene.partner {
        root.children(glass.pair(pill(scene.pill), pill(second)))
    } else {
        root.child(pill(scene.pill).liquid_glass(glass))
    }
}

struct Probe {
    step: HeadlessStepper<Scene>,
    reference: HeadlessStepper<Scene>,
}

struct Frame {
    image: RgbaFrame,
    passes: u8,
    active: u32,
    textures: u32,
}

impl Probe {
    fn new(size: (f32, f32), scale: f32, transparent: bool) -> Self {
        glass::follow_system(false);
        let make = || {
            let spec = AppSpec::new("Glass coverage", size, Scene::default, view);
            App::new(spec)
                .effect_compositor(glass::compositor())
                .headless_stepper(HeadlessStepperConfig {
                    size: Some(size),
                    scale,
                    transparent,
                    gpu_timestamps: false,
                    ..Default::default()
                })
                .unwrap()
        };
        Self {
            step: make(),
            reference: make(),
        }
    }

    fn render(&mut self, scene: Scene, adaptive: bool) -> Frame {
        Self::step(&mut self.step, scene, adaptive)
    }

    fn step(step: &mut HeadlessStepper<Scene>, scene: Scene, adaptive: bool) -> Frame {
        glass::set_adaptive_override(Some(adaptive));
        *step.state_mut() = scene;
        step.runtime_mut().invalidate();
        step.renderer().reset_frame_draw_stats();
        let before = glass::blur_texture_allocations();
        step.step_frame().unwrap();
        let stats = step.renderer().take_frame_draw_stats();
        let image = step.read_rgba_buffer().unwrap();
        let expected = if matches!(scene.paint, Paint::Recapture) {
            2
        } else {
            1
        };
        assert_eq!(glass::surfaces_total_last_frame(), expected);
        assert_eq!(glass::fallback_draws_last_frame(), 0);
        Frame {
            image,
            passes: stats.render_passes,
            active: glass::surfaces_active_last_frame(),
            textures: glass::blur_texture_allocations() - before,
        }
    }

    fn compare(&mut self, scene: Scene) -> Frame {
        let adaptive = self.render(scene, true);
        let full = Self::step(&mut self.reference, scene, false);
        assert_eq!(
            (adaptive.image.width, adaptive.image.height),
            (full.image.width, full.image.height)
        );
        if adaptive.image.bytes != full.image.bytes
            && let Some(i) = adaptive
                .image
                .bytes
                .iter()
                .zip(&full.image.bytes)
                .position(|(a, b)| a != b)
        {
            let pixel = i / 4;
            let width = full.image.width as usize;
            panic!(
                "adaptive RGBA differs at {},{}: {:?} vs {:?}, {scene:?}",
                pixel % width,
                pixel / width,
                &adaptive.image.bytes[pixel * 4..][..4],
                &full.image.bytes[pixel * 4..][..4]
            );
        }
        assert_eq!(adaptive.image.bytes.len(), full.image.bytes.len());
        adaptive
    }
}

#[test]
fn repeated_dark_and_lit_frames_allocate_at_most_one_chain_per_activation() {
    let _reset = AdaptiveReset;
    glass::set_look(Look::Bold);
    let mut probe = Probe::new((640., 360.), 1., false);
    let dark = Scene::default();
    let lit = Scene {
        paint: Paint::Rect([130., 60., 40., 30.]),
        ..dark
    };
    probe.compare(dark);
    glass::reset_blur_texture_allocations();
    let cycles = 16;
    let mut allocated = 0;
    for _ in 0..cycles {
        let first = probe.compare(lit);
        assert_eq!(first.active, 1);
        assert!(first.textures <= 3, "one activated chain");
        allocated += first.textures;
        for (scene, expected) in [(lit, 1), (dark, 0), (dark, 0)] {
            let steady = probe.compare(scene);
            assert_eq!(steady.active, expected);
            assert_eq!(steady.textures, 0, "steady frames and exit");
        }
    }
    eprintln!(
        "Glass transitions: {cycles} dark-to-lit cycles, {allocated} adaptive blur textures created after warm-up"
    );
}

#[test]
fn a_dark_capture_does_not_split_runes_render_pass() {
    let _reset = AdaptiveReset;
    let mut probe = Probe::new((320., 208.), 1., false);
    let dark = Scene::default();
    let full = probe.render(dark, false);
    let adaptive = probe.render(dark, true);
    let restored = probe.render(dark, false);
    assert_eq!(
        restored.passes, 2,
        "same paint must restore its capture request"
    );
    assert!(restored.image.bytes == full.image.bytes);
    let lit = probe.render(
        Scene {
            paint: Paint::Rect([130., 60., 40., 30.]),
            ..dark
        },
        true,
    );
    eprintln!(
        "Renderer passes: full={} dark={} lit={}",
        full.passes, adaptive.passes, lit.passes
    );
    assert_eq!((full.active, adaptive.active, lit.active), (1, 0, 1));
    assert!(adaptive.image.bytes == full.image.bytes);
    assert!(lit.image.bytes != full.image.bytes);
    assert_eq!((full.passes, lit.passes), (2, 2));
    assert_eq!(
        adaptive.passes, 1,
        "all-dark frame still split for a backdrop copy"
    );
}

#[test]
fn a_later_floating_capture_cannot_replace_an_independent_diffusion_chain() {
    let _reset = AdaptiveReset;
    glass::set_look(Look::Calm);
    let mut probe = Probe::new((320., 208.), 1., false);
    let frame = probe.compare(Scene {
        paint: Paint::Recapture,
        pressed: true,
        ..Default::default()
    });
    assert_eq!(frame.active, 1, "only the card must draw");
    assert_eq!(frame.passes, 2, "only the card needs a capture");
    assert!((96..102).all(|y| {
        let [r, g, b] = px(&frame.image, 160, y);
        r <= g.saturating_add(4) && r <= b.saturating_add(4)
    }));
}

#[test]
fn direct_sampling_stays_active_across_an_intervening_capture() {
    let _reset = AdaptiveReset;
    glass::set_look(Look::Calm);
    glass::set_diffusion_override(Some(0.));
    let mut probe = Probe::new((320., 208.), 1., false);
    let frame = probe.compare(Scene {
        paint: Paint::Recapture,
        pressed: true,
        ..Default::default()
    });
    assert_eq!(
        frame.active, 2,
        "a later capture can replace the direct page source"
    );
    assert_eq!(frame.passes, 3);
    assert!((96..102).any(|y| px(&frame.image, 160, y)[0] > 10));
}

#[test]
fn glass_covers_paint_between_the_capture_and_the_draw() {
    let _reset = AdaptiveReset;
    let mut probe = Probe::new((320., 208.), 1., false);
    let frame = probe.compare(Scene {
        paint: Paint::Overlay,
        ..Default::default()
    });
    let p = px(&frame.image, 160, 74);
    assert!(
        p[0] <= 32 && p[1] <= 32 && p[2] <= 36,
        "smoked glass over dark backdrop: {p:?}"
    );
    assert_eq!(frame.active, 1);
}

#[test]
fn glass_changes_the_alpha_of_a_transparent_black_clear() {
    let _reset = AdaptiveReset;
    let mut probe = Probe::new((320., 208.), 1., true);
    let frame = probe.compare(Scene {
        transparent: true,
        ..Default::default()
    });
    let alpha = |x, y| exo_kit::proof::pixel(&frame.image.bytes, frame.image.width, x, y)[3];
    assert_eq!((alpha(0, 0), alpha(160, 74)), (0, 255));
    assert_eq!(frame.active, 1);
}

#[test]
fn a_pressed_calm_edge_reaches_the_next_bilinear_tap() {
    let _reset = AdaptiveReset;
    glass::set_look(Look::Calm);
    let mut probe = Probe::new((320., 208.), 1., false);
    let frame = probe.compare(Scene {
        paint: Paint::Rect([86., 142.5, 148., 2.]),
        pressed: true,
        ..Default::default()
    });
    let rt = probe.step.runtime();
    let [_, y, _, h] = rt
        .effect_slots()
        .find(|s| glass::is_glass_surface(*s))
        .unwrap()
        .rect;
    assert!((y + h - 101.45).abs() < 0.01, "edge at {}", y + h);
    assert!(
        rt.effect_slots()
            .any(|s| s.mark == 0x474c_4104 && s.opacity == 1.)
    );
    assert_eq!(frame.active, 1, "pressed edge omitted the strip at 142.5");
}

fn check_expanded_paint(paint: Paint) {
    let _reset = AdaptiveReset;
    glass::set_look(Look::Calm);
    let mut probe = Probe::new((320., 304.), 1., false);
    let frame = probe.compare(Scene {
        paint,
        ..Default::default()
    });
    assert_eq!(frame.active, 1, "expanded {paint:?} missed glass");
    assert!(
        (91..102).any(|y| (108..212).any(|x| px(&frame.image, x, y)[0] != 0)),
        "{paint:?} fixture did not reach the pill"
    );
}

#[test]
fn shadow_support_reaches_the_pill() {
    check_expanded_paint(Paint::Shadow);
}

#[test]
fn softened_gradient_reaches_the_pill() {
    check_expanded_paint(Paint::SoftGradient);
}

#[test]
fn rotated_icon_reaches_the_pill() {
    check_expanded_paint(Paint::TurnedIcon);
}

#[test]
fn turned_and_blurred_layer_reaches_the_pill() {
    check_expanded_paint(Paint::TurnedLayer);
}

pub(super) fn white_dot_boundary_per_look() {
    let _reset = AdaptiveReset;
    let mut probe = Probe::new((W as f32, H as f32), 1., false);
    for look in Look::ALL {
        glass::set_look(look);
        let pill = [PILL_X, PILL_Y, PILL_W, PILL_H];
        let bezel = look.bezel(PILL_W, PILL_H, PILL_H * 0.5, 1.);
        let grid = 2. * look.final_divisor();
        let top = ((PILL_Y - glass::reach_margin(look, 1., bezel)) / grid).floor() * grid;
        let clean = probe.compare(Scene {
            pill,
            ..Default::default()
        });
        let mut dot = |y| {
            probe.compare(Scene {
                pill,
                paint: Paint::Rect([359., y, 2., 2.]),
                ..Default::default()
            })
        };
        let outside = dot(top - 6.);
        let boundary = dot(top + 0.25);
        let visible = dot(PILL_Y - 5.);
        assert_eq!(
            (
                clean.active,
                outside.active,
                boundary.active,
                visible.active
            ),
            (0, 0, 1, 1),
            "{look:?} dot at {top}"
        );
        assert_eq!(rect_diff(&clean.image, &outside.image, pill), 0);
        assert!(
            rect_diff(&clean.image, &visible.image, pill) > 0,
            "{look:?}: a nearby dot must affect the lens"
        );
    }
}

#[derive(Clone, Copy, Debug)]
enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    fn strip(self, [x, y, w, h]: [f32; 4], distance: f32, thickness: f32) -> Paint {
        Paint::Rect(match self {
            Self::Top => [x, y - distance - thickness, w, thickness],
            Self::Bottom => [x, y + h + distance, w, thickness],
            Self::Left => [x - distance - thickness, y, thickness, h],
            Self::Right => [x + w + distance, y, thickness, h],
        })
    }
}

fn approach(probe: &mut Probe, edge: Edge, scale: f32, pressed: bool, pair: bool, stride: usize) {
    let pill = [128.25 / scale, 126.75 / scale, 68., 44.];
    let base = Scene {
        pressed,
        pill,
        ..Default::default()
    };
    let clean = probe.compare(base);
    assert_eq!(clean.active, 0);
    let mut first_active = None;
    let mut first_visible = None;
    for tick in (0..=224).step_by(stride) {
        let d = (110.375 - tick as f32 * 0.5) / scale;
        // Meet and separate repeatedly, including while the strip is in sampling range.
        let gap = (5. * ((tick % 32) as f32 - 16.).abs() - 14.) / scale;
        let partner = pair.then(|| [pill[0] + pill[2] + gap, pill[1], pill[2], pill[3]]);
        let mut bounds = pill;
        if pair {
            bounds[2] += pill[2] + gap;
        }
        let frame = probe.compare(Scene {
            paint: edge.strip(bounds, d, 2. / scale),
            partner,
            ..base
        });
        assert_eq!(frame.passes, 1 + frame.active as u8);
        if frame.active != 0 && first_active.is_none() {
            first_active = Some(tick);
        }
        if first_visible.is_none() && d * scale >= 2. {
            let reference = if partner.is_some() {
                probe.compare(Scene { partner, ..base }).image
            } else {
                clean.image.clone()
            };
            if rect_diff(&reference, &frame.image, bounds.map(|v| v * scale)) != 0 {
                first_visible = Some((tick, partner));
            }
        }
    }
    let active = first_active.expect("no activation");
    let (visible, partner) = first_visible.expect("no visible change");
    if partner.is_some() {
        let blank = probe.compare(Scene { partner, ..base });
        assert_eq!((blank.active, blank.passes), (0, 1));
    }
    assert!(
        active > 0 && active < visible,
        "{:?} {scale}x {edge:?} press={pressed} pair={pair}: activation {active}, first visible {visible}",
        glass::look()
    );
    if stride > 1 {
        eprintln!(
            "Adaptive {scale}x {edge:?} press={pressed} pair={pair}: activation {active}, first visible {visible}"
        );
    }
}

#[test]
fn moving_strips_activate_before_they_affect_a_fractional_edge() {
    let _reset = AdaptiveReset;
    glass::set_look(Look::Bold);
    let scale = 1.25;
    let mut probe = Probe::new((585. / scale, 333. / scale), scale, false);
    for edge in Edge::ALL {
        approach(&mut probe, edge, scale, false, false, 8);
        approach(&mut probe, edge, scale, true, true, 8);
    }
}

fn corners(probe: &mut Probe, scale: f32, pressed: bool) {
    let pill = [128.25 / scale, 126.75 / scale, 68., 44.];
    let base = Scene {
        pressed,
        pill,
        ..Default::default()
    };
    let [x, y, w, h] = pill.map(|v| v * scale);
    let radius = h * 0.5;
    for dx in [-1., 1.] {
        for dy in [-1., 1.] {
            let cx = x + 0.5 * w + dx * (0.5 * w - radius);
            let cy = y + radius;
            let along = |d: f32| (radius + d) * std::f32::consts::FRAC_1_SQRT_2;
            let sample = |f: &Frame| {
                let at = along(-1.5);
                px(&f.image, (cx + dx * at) as u32, (cy + dy * at) as u32)[0]
            };
            let mut dot = |distance| {
                let delta = along(distance);
                let rect = [cx + dx * delta - 2., cy + dy * delta - 2., 4., 4.];
                probe.compare(Scene {
                    paint: Paint::Rect(rect.map(|v| v / scale)),
                    ..base
                })
            };
            let far = dot(174.);
            let baseline = sample(&far);
            assert_eq!((far.active, far.passes), (0, 1));
            let mut active = false;
            let mut seen = false;
            for d in [
                142.125, 125.625, 108.125, 95.625, 81.125, 70.625, 58.625, 49.125, 42.125, 34.625,
                26.625, 19.125, 14.125, 8.625, 5.125,
            ] {
                let frame = dot(d);
                assert_eq!(frame.passes, 1 + frame.active as u8);
                if sample(&frame) > baseline {
                    assert!(active, "late activation at {dx},{dy}, distance {d}");
                    seen = true;
                }
                active |= frame.active != 0;
            }
            assert!(
                seen,
                "{:?} {scale}x corner {dx},{dy} never sampled the dot",
                glass::look()
            );
        }
    }
}

#[test]
fn rounded_corners_sample_beyond_their_diagonal_outline() {
    let _reset = AdaptiveReset;
    glass::set_look(Look::Bold);
    let mut probe = Probe::new((585. / 1.25, 333. / 1.25), 1.25, false);
    corners(&mut probe, 1.25, true);
}

fn sweep(scale: f32) {
    let _reset = AdaptiveReset;
    let mut probe = Probe::new((585. / scale, 333. / scale), scale, false);
    for look in Look::ALL {
        glass::set_look(look);
        for pressed in [false, true] {
            corners(&mut probe, scale, pressed);
            for pair in [false, true] {
                for edge in Edge::ALL {
                    approach(&mut probe, edge, scale, pressed, pair, 1);
                }
            }
        }
        eprintln!(
            "{look:?} {scale}x: both pressures, single and moving pair, 225 positions per edge and 4 corners"
        );
    }
}

#[test]
#[ignore = "exhaustive first-frame comparisons at 100%"]
fn every_edge_agrees_through_each_half_pixel_of_approach() {
    sweep(1.);
}

#[test]
#[ignore = "exhaustive first-frame comparisons at 125%"]
fn every_edge_at_125_percent() {
    sweep(1.25);
}

#[test]
#[ignore = "exhaustive first-frame comparisons at 150%"]
fn every_edge_at_150_percent() {
    sweep(1.5);
}

#[test]
#[ignore = "exhaustive first-frame comparisons at 200%"]
fn every_edge_at_200_percent() {
    sweep(2.);
}
