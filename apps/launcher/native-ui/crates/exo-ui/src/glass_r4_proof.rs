//! Round 4 "one material" tests and proof renders: pixel checks on the real compositor.

use exo_kit::glass::{self, Look};
use exo_kit::proof::luminance;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig, RgbaFrame};
use rune::{App, AppSpec, Cx, El, SurfaceFit, el, row, text};

const W: u32 = 720;
const H: u32 = 360;
const PX: f32 = 120.0;
const PY: f32 = 148.0;
const PW: f32 = 480.0;
const PH: f32 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Flat,
    Stripes,
    Gradient,
    White,
    Black,
    Bar,
    SlantedEdge,
}

fn field_pixels(field: Field) -> rune::Pixels {
    let mut data = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let (r, g, b) = match field {
                Field::Flat => (150, 160, 170),
                Field::Stripes => {
                    let v = if (x / 2) % 2 == 0 { 255 } else { 0 };
                    (v, v, v)
                }
                Field::Gradient => {
                    let fx = x as f32 / W as f32;
                    let fy = y as f32 / H as f32;
                    (
                        (220.0 + 35.0 * fx).min(255.0) as u8,
                        (110.0 + 130.0 * fy).min(255.0) as u8,
                        (200.0 - 60.0 * fx + 80.0 * fy).clamp(0.0, 255.0) as u8,
                    )
                }
                Field::White => (255, 255, 255),
                Field::Black => (0, 0, 0),
                Field::Bar => {
                    if (W / 2 - 100..W / 2 + 100).contains(&x) {
                        (255, 255, 255)
                    } else {
                        (0, 0, 0)
                    }
                }
                Field::SlantedEdge => {
                    let edge = PY + 4.0 + (x as f32 - W as f32 * 0.5) * 0.25;
                    if y as f32 >= edge {
                        (255, 245, 220)
                    } else {
                        (0, 0, 0)
                    }
                }
            };
            data.extend_from_slice(&[r, g, b, 255]);
        }
    }
    let pixels = rune::Pixels::new();
    pixels.set(W, H, data);
    pixels
}

struct PillState {
    art: rune::Pixels,
    label: Option<String>,
    ink: Option<rune::Color>,
    pill: bool,
    extra: usize,
}

impl Default for PillState {
    fn default() -> Self {
        Self {
            art: rune::Pixels::new(),
            label: None,
            ink: None,
            pill: true,
            extra: 0,
        }
    }
}

fn pill_view(s: &PillState, _: &mut Cx<PillState>) -> El {
    glass::begin_frame();
    let mut root = el().size(W as f32, H as f32).fill(exo_kit::BG);
    if !s.pill && s.extra == 0 {
        return root.child(
            el().size(W as f32, H as f32)
                .pixels_fit(&s.art, SurfaceFit::Fill),
        );
    }
    root = root.child(
        el().size(W as f32, H as f32)
            .pixels_fit(&s.art, SurfaceFit::Fill),
    );
    root = root.child(glass::frame_capture());
    if s.pill {
        let mut pill_row = row()
            .size(PW, PH)
            .radius(exo_kit::RADIUS_PILL)
            .justify_center()
            .center_y();
        if let Some(label) = &s.label {
            let style = exo_kit::glass_label_style(exo_kit::type_control());
            pill_row = pill_row.child(
                text(label.clone())
                    .font(style)
                    .color(s.ink.unwrap_or(exo_kit::FG)),
            );
        }
        let pill = exo_kit::material(pill_row, exo_kit::Material::Bar, exo_kit::Ground::Glass);
        root = root.child(pill.absolute(PX, PY));
    }
    for i in 0..s.extra {
        let col = (i % 8) as f32;
        let line = (i / 8) as f32;
        let cell = row()
            .size(64.0, 28.0)
            .radius(exo_kit::RADIUS_PILL)
            .justify_center()
            .center_y()
            .child(
                text(format!("P{i}"))
                    .font(exo_kit::type_control())
                    .color(exo_kit::FG),
            );
        let cell = exo_kit::material(cell, exo_kit::Material::Bar, exo_kit::Ground::Glass);
        root = root.child(cell.absolute(24.0 + col * 84.0, 24.0 + line * 40.0));
    }
    root
}

struct PillHarness {
    stepper: HeadlessStepper<PillState>,
}

impl PillHarness {
    fn new() -> Self {
        let size = (W as f32, H as f32);
        let mut spec = AppSpec::new("Glass r4 test", size, PillState::default, pill_view);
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

    fn render(&mut self, state: PillState) -> RgbaFrame {
        *self.stepper.state_mut() = state;
        for _ in 0..3 {
            self.stepper.runtime_mut().invalidate();
            self.stepper.step_frame().expect("step");
        }
        self.stepper.read_rgba_buffer().expect("read back")
    }

    fn step_only(&mut self) -> RgbaFrame {
        self.stepper.runtime_mut().invalidate();
        self.stepper.step_frame().expect("step");
        self.stepper.read_rgba_buffer().expect("read back")
    }
}

struct R4Reset;
impl Drop for R4Reset {
    fn drop(&mut self) {
        glass::follow_system(false);
        glass::uninstall();
        glass::set_look(Look::default());
        glass::set_diffusion_override(None);
        glass::set_adaptive_override(None);
        exo_kit::set_motion_reduced(false);
    }
}

fn px(frame: &RgbaFrame, x: u32, y: u32) -> [u8; 3] {
    let p = exo_kit::proof::pixel(&frame.bytes, frame.width, x, y);
    [p[0], p[1], p[2]]
}

fn lum(frame: &RgbaFrame, x: u32, y: u32) -> f32 {
    luminance(px(frame, x, y))
}

fn body_max_diff(a: &RgbaFrame, b: &RgbaFrame) -> u8 {
    let mut worst = 0u8;
    for y in PY as u32..(PY + PH) as u32 {
        for x in PX as u32..(PX + PW) as u32 {
            let pa = px(a, x, y);
            let pb = px(b, x, y);
            for c in 0..3 {
                worst = worst.max(pa[c].abs_diff(pb[c]));
            }
        }
    }
    worst
}

fn diff_mask(a: &RgbaFrame, b: &RgbaFrame) -> Vec<bool> {
    let mut mask = vec![false; (W * H) as usize];
    for y in 0..H {
        for x in 0..W {
            let pa = px(a, x, y);
            let pb = px(b, x, y);
            if (0..3).any(|c| pa[c].abs_diff(pb[c]) > 2) {
                mask[(y * W + x) as usize] = true;
            }
        }
    }
    mask
}

fn dilate(mask: &[bool], radius: i32) -> Vec<bool> {
    let mut out = vec![false; mask.len()];
    for y in 0..H as i32 {
        for x in 0..W as i32 {
            if !mask[(y * W as i32 + x) as usize] {
                continue;
            }
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx >= 0 && ny >= 0 && nx < W as i32 && ny < H as i32 {
                        out[(ny * W as i32 + nx) as usize] = true;
                    }
                }
            }
        }
    }
    out
}

fn edge_y(frame: &RgbaFrame, x: u32) -> Option<f32> {
    let mut previous = lum(frame, x, 0);
    for y in 1..H {
        let here = lum(frame, x, y);
        if (previous - 0.1).signum() != (here - 0.1).signum() {
            return Some(y as f32 - 1.0 + (0.1 - previous) / (here - previous));
        }
        previous = here;
    }
    None
}

#[test]
fn glass_r4_material_one_shape_no_reading_box() {
    let _reset = R4Reset;
    glass::follow_system(false);
    let mut harness = PillHarness::new();
    for look in Look::ALL {
        glass::set_look(look);
        for field in [Field::Flat, Field::Stripes, Field::Gradient] {
            let art = field_pixels(field);
            let plain = harness.render(PillState {
                art: art.clone(),
                pill: true,
                ..Default::default()
            });
            let labelled = harness.render(PillState {
                art: art.clone(),
                label: Some("Play all games".into()),
                ..Default::default()
            });
            let mask = dilate(&diff_mask(&labelled, &plain), 2);
            let mut worst = 0u8;
            for y in PY as u32..(PY + PH) as u32 {
                for x in PX as u32..(PX + PW) as u32 {
                    if mask[(y * W + x) as usize] {
                        continue;
                    }
                    let a = px(&labelled, x, y);
                    let b = px(&plain, x, y);
                    for c in 0..3 {
                        worst = worst.max(a[c].abs_diff(b[c]));
                    }
                }
            }
            assert!(
                worst <= 1,
                "{look:?} {field:?}: ink-adjacent body differs by {worst}/255 from the no-label render"
            );
            if field == Field::Flat {
                let look_bezel = look.bezel(PW, PH, PH * 0.5, 1.0);
                let mut range = [0u8; 3];
                let mut low = [255u8; 3];
                let mut count = 0;
                let y = (PY + PH * 0.5) as u32;
                for x in (PX + look_bezel) as u32..(PX + PW - look_bezel) as u32 {
                    let c = px(&plain, x, y);
                    for i in 0..3 {
                        range[i] = range[i].max(c[i]);
                        low[i] = low[i].min(c[i]);
                    }
                    count += 1;
                }
                assert!(count > 100);
                assert!(
                    (0..3).all(|i| range[i].abs_diff(low[i]) <= 1),
                    "{look:?}: flat field body is not one colour: low={low:?} high={range:?}"
                );
            }
        }
    }
    assert!(
        body_max_diff(
            &{
                glass::set_look(Look::Deep);
                harness.render(PillState {
                    art: field_pixels(Field::Flat),
                    ..Default::default()
                })
            },
            &harness.render(PillState {
                art: field_pixels(Field::Flat),
                ..Default::default()
            })
        ) == 0
    );
}

#[test]
fn glass_r4_diffusion_smooths_stripes_and_keeps_a_bright_bar() {
    let _reset = R4Reset;
    glass::follow_system(false);
    let mut harness = PillHarness::new();
    for look in Look::ALL {
        glass::set_look(look);
        let stripes = harness.render(PillState {
            art: field_pixels(Field::Stripes),
            ..Default::default()
        });
        let (mut lo, mut hi) = (f32::MAX, 0.0_f32);
        for y in (PY + 4.0) as u32..(PY + PH - 4.0) as u32 {
            for x in (PX + 34.0) as u32..(PX + PW - 34.0) as u32 {
                let l = lum(&stripes, x, y);
                lo = lo.min(l);
                hi = hi.max(l);
            }
        }
        assert!(
            hi - lo < 0.02,
            "{look:?}: 2px stripes survive diffusion: contrast {:.4} lo={lo:.4} hi={hi:.4}",
            hi - lo
        );
        let bar = harness.render(PillState {
            art: field_pixels(Field::Bar),
            ..Default::default()
        });
        let centre = lum(&bar, W / 2, (PY + PH * 0.5) as u32);
        let away = lum(&bar, W / 2 - 150, (PY + PH * 0.5) as u32);
        assert!(
            centre > 0.02 && centre >= 4.0 * away + 0.001,
            "{look:?}: 200px bright bar lost: centre {centre:.4} away {away:.4}"
        );
    }
}

#[test]
fn glass_r4_black_stays_exactly_black_in_every_look() {
    let _reset = R4Reset;
    glass::follow_system(false);
    let mut harness = PillHarness::new();
    for look in Look::ALL {
        glass::set_look(look);
        let frame = harness.render(PillState {
            art: field_pixels(Field::Black),
            ..Default::default()
        });
        for y in PY as u32..(PY + PH) as u32 {
            for x in PX as u32..(PX + PW) as u32 {
                assert_eq!(px(&frame, x, y), [0, 0, 0], "{look:?} at {x},{y}");
            }
        }
    }
}

#[test]
fn glass_r4_contrast_holds_on_white_and_paints_white_and_inactive_ink() {
    let _reset = R4Reset;
    glass::follow_system(false);
    let mut harness = PillHarness::new();
    for look in Look::ALL {
        glass::set_look(look);
        let art = field_pixels(Field::White);
        let plain = harness.render(PillState {
            art: art.clone(),
            ..Default::default()
        });
        let mut brightest = 0.0_f32;
        for y in (PY + 2.0) as u32..(PY + PH - 2.0) as u32 {
            for x in (PX + 34.0) as u32..(PX + PW - 34.0) as u32 {
                brightest = brightest.max(lum(&plain, x, y));
            }
        }
        let white = 1.05 / (brightest + 0.05);
        assert!(
            white >= 4.5,
            "{look:?}: white ink on white body is {white:.2}:1 (body {brightest:.4})"
        );
        let inactive = glass::inactive_ink_on_glass_for(look.knee());
        let inactive_ratio = (inactive.r + 0.05) / (brightest + 0.05);
        assert!(
            inactive_ratio >= 3.0 - 1e-4,
            "{look:?}: inactive ink on white body is {inactive_ratio:.2}:1"
        );
        let labelled = harness.render(PillState {
            art: art.clone(),
            label: Some("Play all games".into()),
            ink: Some(inactive),
            ..Default::default()
        });
        let mask = diff_mask(&labelled, &plain);
        let mut max_ink = 0u8;
        for (i, on) in mask.iter().enumerate() {
            if *on {
                let x = (i as u32) % W;
                let y = (i as u32) / W;
                max_ink = max_ink.max(px(&labelled, x, y).into_iter().max().unwrap());
            }
        }
        let expected = (rune::color::srgb_encode(inactive.r) * 255.0).round() as u8;
        assert!(
            max_ink >= expected.saturating_sub(16) && max_ink <= expected + 2,
            "{look:?}: inactive ink painted {max_ink}, expected about {expected}"
        );
    }
    // Active ink is pure white.
    let art = field_pixels(Field::Flat);
    let plain = harness.render(PillState {
        art: art.clone(),
        ..Default::default()
    });
    let active = harness.render(PillState {
        art,
        label: Some("Play all games".into()),
        ..Default::default()
    });
    let mask = diff_mask(&active, &plain);
    let mut max_ink = [0u8; 3];
    for (i, on) in mask.iter().enumerate() {
        if *on {
            let x = (i as u32) % W;
            let y = (i as u32) / W;
            let c = px(&active, x, y);
            for k in 0..3 {
                max_ink[k] = max_ink[k].max(c[k]);
            }
        }
    }
    assert!(
        max_ink.iter().all(|c| *c >= 245),
        "active ink is not white: {max_ink:?}"
    );
}

#[test]
fn glass_r4_ignores_the_transparency_effects_switch() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = R4Reset;
    let _frost = crate::liquid_glass_proof::Frost;
    let _compositor = glass::compositor();
    glass::follow_system(false);
    glass::set_adaptive_override(Some(false));
    let mut frames = Vec::new();
    for reduced in [false, true] {
        let mut state = crate::liquid_glass_proof::scene("music-home");
        state.chrome.top_bar_width = 1280.0;
        state.chrome.window_height = 720.0;
        let mut spec = AppSpec::new(
            "Exo Launcher",
            (1280.0, 720.0),
            crate::AppState::default,
            crate::shell::view,
        );
        spec.fonts = exo_kit::FONTS;
        spec.families = exo_kit::FONT_FAMILIES;
        let app = App::new(spec).effect_compositor(glass::compositor());
        let mut stepper = app
            .headless_stepper(HeadlessStepperConfig {
                size: Some((1280.0, 720.0)),
                scale: 1.0,
                gpu_timestamps: false,
                ..HeadlessStepperConfig::default()
            })
            .expect("headless stepper");
        *stepper.state_mut() = state;
        stepper
            .runtime_mut()
            .set_system_reduced_transparency(reduced);
        for _ in 0..4 {
            stepper.runtime_mut().invalidate();
            stepper.step_frame().expect("step");
            stepper.runtime_mut().settle_all();
        }
        stepper.runtime_mut().invalidate();
        stepper.step_frame().expect("final step");
        assert_eq!(glass::backdrop_captures_last_frame(), 1);
        assert_eq!(glass::fallback_draws_last_frame(), 0);
        assert!(!glass::drawn_last_frame().is_empty());
        frames.push(stepper.read_rgba_buffer().expect("frame"));
    }
    assert_eq!(frames[0].width, frames[1].width);
    assert_eq!(frames[0].height, frames[1].height);
    assert_eq!(
        frames[0].bytes, frames[1].bytes,
        "glass changed with Windows' Transparency effects switch"
    );
}

#[test]
fn glass_r4_lens_displaces_a_slanted_edge_inside_the_rim() {
    let _reset = R4Reset;
    glass::follow_system(false);
    let mut harness = PillHarness::new();
    let art = field_pixels(Field::SlantedEdge);
    let base = harness.render(PillState {
        art: art.clone(),
        pill: false,
        ..Default::default()
    });
    for look in Look::ALL {
        glass::set_look(look);
        let frame = harness.render(PillState {
            art: art.clone(),
            ..Default::default()
        });
        let mut best = (0.0_f32, W / 2, 0.0_f32, 0.0_f32);
        for x in (PX as u32 + 8)..((PX + PW) as u32 - 8) {
            let Some(outside) = edge_y(&base, x) else {
                continue;
            };
            let Some(inside) = edge_y(&frame, x) else {
                continue;
            };
            let shift = (inside - outside).abs();
            if shift > best.0 {
                best = (shift, x, outside, inside);
            }
        }
        assert!(
            best.0 >= 2.0,
            "{look:?}: slanted edge max displacement {:.2}px at x={} outside y={:.2} inside y={:.2}",
            best.0,
            best.1,
            best.2,
            best.3
        );
    }
}

#[test]
fn glass_r4_capture_chain_and_uniforms_cost_nothing_when_unchanged() {
    let _reset = R4Reset;
    glass::follow_system(false);
    let mut harness = PillHarness::new();
    let art = field_pixels(Field::Gradient);
    let state = PillState {
        art: art.clone(),
        label: Some("Play all games".into()),
        ..Default::default()
    };
    let frame = harness.render(state);
    assert_eq!(glass::backdrop_captures_last_frame(), 1);
    assert_eq!(glass::fallback_draws_last_frame(), 0);
    assert!(glass::blur_passes_last_frame() >= 3);
    assert_eq!(body_max_diff(&frame, &frame), 0);
    // A frame with no glass captures and blurs nothing.
    harness.render(PillState {
        art: art.clone(),
        pill: false,
        ..Default::default()
    });
    assert_eq!(glass::backdrop_captures_last_frame(), 0);
    assert_eq!(glass::blur_passes_last_frame(), 0);
    // Fixed size: chain textures are kept and the same uniforms are not re-uploaded.
    let state = PillState {
        art: art.clone(),
        label: Some("Play all games".into()),
        ..Default::default()
    };
    *harness.stepper.state_mut() = state;
    for _ in 0..4 {
        harness.step_only();
    }
    glass::reset_frame_stats();
    for _ in 0..100 {
        harness.step_only();
    }
    assert_eq!(
        glass::blur_texture_allocations(),
        0,
        "blur chain textures were reallocated across 100 unchanged frames"
    );
    assert_eq!(
        glass::uniform_uploads(),
        0,
        "unchanged per-surface uniforms were rewritten"
    );
    // Reserve growth past the initial 8-page table still draws real glass.
    let wide = harness.render(PillState {
        art,
        pill: false,
        extra: 40,
        ..Default::default()
    });
    for i in 0..40u32 {
        let col = i % 8;
        let line = i / 8;
        let x = 24 + col * 84 + 10;
        let y = 24 + line * 40 + 14;
        let c = px(&wide, x, y);
        assert!(c != [0, 0, 0], "pill {i} drew fallback black: {c:?}");
    }
}

#[test]
fn glass_r4_increase_contrast_is_solid_and_has_no_blur_or_edge() {
    let _reset = R4Reset;
    let _compositor = glass::compositor();
    glass::follow_system(true);
    let art = field_pixels(Field::Gradient);
    let spec_size = (W as f32, H as f32);
    let mut spec = AppSpec::new("Glass contrast", spec_size, PillState::default, pill_view);
    spec.fonts = exo_kit::FONTS;
    spec.families = exo_kit::FONT_FAMILIES;
    let app = App::new(spec).effect_compositor(glass::compositor());
    let mut stepper = app
        .headless_stepper(HeadlessStepperConfig {
            size: Some(spec_size),
            scale: 1.0,
            gpu_timestamps: false,
            ..Default::default()
        })
        .expect("stepper");
    *stepper.state_mut() = PillState {
        art,
        ..Default::default()
    };
    for _ in 0..3 {
        stepper.runtime_mut().invalidate();
        stepper.step_frame().expect("step");
    }
    let rt = stepper.runtime();
    assert!(
        rt.instances()
            .iter()
            .all(|i| i.params[1] != rune::render::KIND_BACKDROP_BLUR),
        "Increase contrast still runs a backdrop blur"
    );
    assert!(
        rt.effect_slots().next().is_none(),
        "Increase contrast still emits a glass effect slot"
    );
    let frame = stepper.read_rgba_buffer().expect("frame");
    let body = px(&frame, (PX + PW * 0.5) as u32, (PY + PH * 0.5) as u32);
    let still = exo_kit::bar_still();
    let expected = [
        (rune::color::srgb_encode(still.r) * 255.0).round() as u8,
        (rune::color::srgb_encode(still.g) * 255.0).round() as u8,
        (rune::color::srgb_encode(still.b) * 255.0).round() as u8,
    ];
    assert_eq!(
        body, expected,
        "Increase contrast glass is not solid bar_still"
    );
    // No hairline ring: the row just inside the top edge is also bar_still.
    let edge = px(&frame, (PX + PW * 0.5) as u32, PY as u32);
    assert_eq!(edge, expected);
}

#[test]
fn glass_r4_edge_row_is_not_a_line_and_nothing_paints_outside() {
    let _reset = R4Reset;
    glass::follow_system(false);
    let mut harness = PillHarness::new();
    for look in Look::ALL {
        glass::set_look(look);
        for field in [Field::Flat, Field::Gradient] {
            let art = field_pixels(field);
            let base = harness.render(PillState {
                art: art.clone(),
                pill: false,
                ..Default::default()
            });
            let glass_frame = harness.render(PillState {
                art,
                ..Default::default()
            });
            for x in (PX + 40.0) as u32..(PX + PW - 40.0) as u32 {
                let top_in = px(&glass_frame, x, PY as u32);
                let top_next = px(&glass_frame, x, PY as u32 + 2);
                let bot_in = px(&glass_frame, x, (PY + PH) as u32 - 1);
                let bot_next = px(&glass_frame, x, (PY + PH) as u32 - 3);
                for c in 0..3 {
                    assert!(
                        top_in[c].abs_diff(top_next[c]) <= 2,
                        "{look:?} {field:?} x={x}: top edge row jump {} vs {}",
                        top_in[c],
                        top_next[c]
                    );
                    assert!(
                        bot_in[c].abs_diff(bot_next[c]) <= 2,
                        "{look:?} {field:?} x={x}: bottom edge row jump {} vs {}",
                        bot_in[c],
                        bot_next[c]
                    );
                }
                for dy in 1..=3u32 {
                    let out_top = px(&glass_frame, x, PY as u32 - dy);
                    let base_top = px(&base, x, PY as u32 - dy);
                    let out_bot = px(&glass_frame, x, (PY + PH) as u32 - 1 + dy);
                    let base_bot = px(&base, x, (PY + PH) as u32 - 1 + dy);
                    assert_eq!(out_top, base_top, "{look:?} {field:?}: paint above outline");
                    assert_eq!(out_bot, base_bot, "{look:?} {field:?}: paint below outline");
                }
            }
        }
    }
}

fn crop(frame: &RgbaFrame, left: i32, top: i32, width: u32, height: u32) -> (u32, Vec<u8>) {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for dy in 0..height {
        for dx in 0..width {
            let x = (left + dx as i32).clamp(0, frame.width as i32 - 1) as u32;
            let y = (top + dy as i32).clamp(0, frame.height as i32 - 1) as u32;
            let p = exo_kit::proof::pixel(&frame.bytes, frame.width, x, y);
            out.extend_from_slice(&p);
        }
    }
    (width, out)
}

fn zoom_crop(
    frame: &RgbaFrame,
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    zoom: u32,
) -> (u32, Vec<u8>) {
    let (_, raw) = crop(frame, left, top, width, height);
    let out_w = width * zoom;
    let out_h = height * zoom;
    let mut out = Vec::with_capacity((out_w * out_h * 4) as usize);
    for oy in 0..out_h {
        let row = (oy / zoom) * width * 4;
        for ox in 0..out_w {
            let col = (ox / zoom) * 4;
            out.extend_from_slice(&raw[(row + col) as usize..(row + col + 4) as usize]);
        }
    }
    (out_w, out)
}

fn make_sheet(rows: &[(RgbaFrame, [f32; 4])], path: &std::path::Path) {
    let first = rows[0].1;
    let margin = 80.0_f32;
    let crop_w = (first[2] + 2.0 * margin).ceil() as u32;
    let crop_h = (first[3] + 2.0 * margin).ceil() as u32;
    let zoom_w = first[2].ceil() as u32;
    let zoom_h = first[3].ceil() as u32;
    let zoom = 3u32;
    let sheet_w = crop_w + zoom_w * zoom;
    let mut rows_img = Vec::new();
    let mut sheet_h = 0u32;
    for (frame, rect) in rows {
        let left = (rect[0] - margin) as i32;
        let top = (rect[1] - margin) as i32;
        let (w1, p1) = crop(frame, left, top, crop_w, crop_h);
        let (w3, p3) = zoom_crop(
            frame,
            rect[0] as i32,
            rect[1] as i32,
            zoom_w.max(1),
            zoom_h.max(1),
            zoom,
        );
        let row_h = crop_h.max(zoom_h * zoom);
        let mut row = vec![0u8; (sheet_w * row_h * 4) as usize];
        for y in 0..crop_h.min(row_h) {
            let dst = ((y * sheet_w) * 4) as usize;
            let src = (y * w1 * 4) as usize;
            row[dst..dst + (w1 * 4) as usize].copy_from_slice(&p1[src..src + (w1 * 4) as usize]);
        }
        for y in 0..zoom_h * zoom {
            let dst = ((y * sheet_w + crop_w) * 4) as usize;
            let src = (y * w3 * 4) as usize;
            row[dst..dst + (w3 * 4) as usize].copy_from_slice(&p3[src..src + (w3 * 4) as usize]);
        }
        rows_img.push(row);
        sheet_h += row_h;
    }
    let mut sheet = Vec::with_capacity((sheet_w * sheet_h * 4) as usize);
    for row in &rows_img {
        sheet.extend_from_slice(row);
    }
    rune::render::write_png(path, sheet_w, sheet_h, &sheet).expect("sheet png");
}

fn shot_body_not_black(shot: &crate::liquid_glass_proof::Shot, rect: [f32; 4]) -> bool {
    let x0 = rect[0].max(0.0) as u32;
    let y0 = rect[1].max(0.0) as u32;
    let x1 = (rect[0] + rect[2]).min(shot.frame.width as f32) as u32;
    let y1 = (rect[1] + rect[3]).min(shot.frame.height as f32) as u32;
    let mut brightest = 0.0_f32;
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let p = exo_kit::proof::pixel(&shot.frame.bytes, shot.frame.width, x, y);
            brightest = brightest.max(luminance([p[0], p[1], p[2]]));
            x += 2;
        }
        y += 2;
    }
    brightest > 0.015
}

fn shot_body_holds_knee(shot: &crate::liquid_glass_proof::Shot, rect: [f32; 4], knee: f32) -> bool {
    let limit = exo_kit::glass::worst_backdrop_luminance(knee) + 0.012;
    let cx = rect[0] + rect[2] * 0.5;
    let cy = rect[1] + rect[3] * 0.5;
    let x0 = (cx - rect[2] * 0.25).floor().max(0.0) as u32;
    let y0 = (cy - rect[3] * 0.25).floor().max(0.0) as u32;
    let x1 = (cx + rect[2] * 0.25).ceil().min(shot.frame.width as f32) as u32;
    let y1 = (cy + rect[3] * 0.25).ceil().min(shot.frame.height as f32) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            if shot
                .ink_rects
                .iter()
                .any(|[l, t, w, h]| fx >= *l && fx <= l + w && fy >= *t && fy <= t + h)
            {
                continue;
            }
            let p = exo_kit::proof::pixel(&shot.frame.bytes, shot.frame.width, x, y);
            if luminance([p[0], p[1], p[2]]) > limit {
                return false;
            }
        }
    }
    true
}

fn key_rect_in_scene(scene: &str, key: &str) -> Option<[f32; 4]> {
    let state = crate::liquid_glass_proof::scene(scene);
    let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1920., 1080.), 1.);
    exo_kit::proof::settle(&mut rt);
    if scene == "music-library"
        && let Some((card, _)) = rt.presented("music-lib-1")
    {
        rt.pointer_move(card[0] + card[2] * 0.5, card[1] + card[3] * 0.5);
        exo_kit::proof::settle(&mut rt);
    }
    rt.presented(key)
        .map(|(r, _)| exo_kit::proof::to_device(&rt, r))
}

#[test]
fn glass_r4_rendered_controls_are_real_glass_not_fallback() {
    let _reset = R4Reset;
    let _frost = crate::liquid_glass_proof::Frost;
    let _compositor = glass::compositor();
    glass::set_adaptive_override(Some(false));
    let checks: [(&str, &[(&str, bool)]); 10] = [
        (
            "music-home-scrolled",
            &[
                ("music-dock-tabs", true),
                ("music-transport-bar", true),
                ("music-search-box", true),
            ],
        ),
        ("all-games-select", &[("library-select-bar", true)]),
        ("all-games-scrolled", &[("nav-capsule", true)]),
        (
            "game-page",
            &[("gp2-action-icons", true), ("gp2-details-card", true)],
        ),
        (
            "typecast-bright",
            &[("typecast-prev", true), ("typecast-next", true)],
        ),
        (
            "music-album-real-playing",
            &[
                ("music-page-play", true),
                ("music-page-shuffle-btn", true),
                ("music-page-save", true),
                ("music-page-more-btn", true),
            ],
        ),
        (
            "music-library",
            &[("music-lib-play-1", true), ("music-lib-1-more", true)],
        ),
        ("music-dock-dark", &[("music-dock-tabs", false)]),
        ("captures", &[("captures-hero-play", true)]),
        ("welcome-note", &[("welcome-note", true)]),
    ];
    for (scene, keys) in checks {
        for look in Look::ALL {
            glass::set_look(look);
            let shot = crate::liquid_glass_proof::shoot(scene, (1920, 1080), true);
            assert_eq!(shot.captures, 1, "{scene} {look:?}: captures");
            assert_eq!(
                shot.fallback, 0,
                "{scene} {look:?}: drew fallback black {} times",
                shot.fallback
            );
            assert!(shot.blur_passes > 0);
            for (key, bright) in keys {
                if *bright && let Some(rect) = key_rect_in_scene(scene, key) {
                    assert!(
                        shot_body_not_black(&shot, rect),
                        "{scene} {look:?} {key}: control body is black"
                    );
                }
            }
        }
    }
    // A flat translucent black fill over the pure white scene stays far brighter than the knee.
    glass::set_look(Look::Calm);
    let shot = crate::liquid_glass_proof::shoot("music-dock-white", (1920, 1080), true);
    assert_eq!(shot.captures, 1, "music-dock-white: captures");
    assert_eq!(shot.fallback, 0, "music-dock-white: fallback");
    let rect = key_rect_in_scene("music-dock-white", "music-transport-bar")
        .expect("music-dock-white transport bar");
    assert!(
        shot_body_holds_knee(&shot, rect, Look::Calm.knee()),
        "music-dock-white: glass body escaped the soft knee"
    );
}

#[test]
fn glass_r4_glass_bars_hit_absorb_clicks_on_padding_and_labels() {
    let _reset = R4Reset;
    let _frost = crate::liquid_glass_proof::Frost;
    let _compositor = glass::compositor();
    let mut state = crate::liquid_glass_proof::scene("music-home");
    state.chrome.top_bar_width = 1280.0;
    state.chrome.window_height = 720.0;
    let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1280., 720.), 1.);
    exo_kit::proof::settle(&mut rt);
    let dock = rt.presented("music-transport").expect("dock").0;
    let tabs = rt.presented("music-dock-tabs").expect("tabs").0;
    let player = rt.presented("music-transport-bar").expect("player").0;
    let gap_x = if tabs[0] + tabs[2] < player[0] {
        (tabs[0] + tabs[2] + player[0]) * 0.5
    } else {
        dock[0] + dock[2] * 0.5
    };
    let gap_y = dock[1] + 2.0;
    let before_room = rt.state.room;
    let before_play = rt.state.media.music_last_play_request.clone();
    rt.pointer_down(gap_x, gap_y);
    rt.pointer_up(gap_x, gap_y);
    exo_kit::proof::settle(&mut rt);
    assert_eq!(rt.state.room, before_room, "dock gap click fell through");
    assert_eq!(rt.state.media.music_last_play_request, before_play);

    let mut state = crate::liquid_glass_proof::scene("all-games-select");
    state.chrome.top_bar_width = 1280.0;
    state.chrome.window_height = 720.0;
    let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1280., 720.), 1.);
    exo_kit::proof::settle(&mut rt);
    let bar = rt.presented("library-select-bar").expect("select bar").0;
    let picked = rt.state.lib.picked.clone();
    let selecting = rt.state.lib.selecting;
    let under = |x: f32, y: f32| {
        rt.elements().iter().any(|e| {
            let [l, t, w, h] = e.rect;
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("grid-tile-"))
                && (l..l + w).contains(&x)
                && (t..t + h).contains(&y)
        })
    };
    let over_cover = (2..16)
        .map(|i| i as f32 * 8.0)
        .find(|dx| under(bar[0] + dx, bar[1] + bar[3] * 0.5))
        .expect("the click must land on the bar where a cover lies under it");
    for (dx, dy) in [(over_cover, bar[3] * 0.5), (bar[2] * 0.5, 3.0)] {
        rt.pointer_down(bar[0] + dx, bar[1] + dy);
        rt.pointer_up(bar[0] + dx, bar[1] + dy);
        exo_kit::proof::settle(&mut rt);
    }
    assert_eq!(rt.state.lib.picked, picked, "select bar click fell through");
    assert_eq!(rt.state.lib.selecting, selecting);

    let mut state = crate::AppState::default();
    state.media.captures_ui.open = true;
    state.choose_clips();
    state.chrome.top_bar_width = 1280.0;
    state.chrome.window_height = 720.0;
    let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1280., 720.), 1.);
    exo_kit::proof::settle(&mut rt);
    let bar = rt.presented("cap-clip-bar-row").expect("capture bar row").0;
    let picked = rt.state.media.captures_ui.clips.picked.clone();
    let open = rt.state.capture_viewer_open();
    for (dx, dy) in [(32.0, bar[3] * 0.5), (bar[2] * 0.5, 3.0)] {
        rt.pointer_down(bar[0] + dx, bar[1] + dy);
        rt.pointer_up(bar[0] + dx, bar[1] + dy);
        exo_kit::proof::settle(&mut rt);
    }
    assert_eq!(
        rt.state.media.captures_ui.clips.picked, picked,
        "capture bar click fell through"
    );
    assert_eq!(rt.state.capture_viewer_open(), open);

    let mut state = crate::liquid_glass_proof::scene("home");
    state.setup.welcome = true;
    state.chrome.top_bar_width = 1280.0;
    state.chrome.window_height = 720.0;
    let mut rt = exo_kit::proof::Proof::runtime(state, crate::shell::view, (1280., 720.), 1.);
    exo_kit::proof::settle(&mut rt);
    let bar = rt.presented("welcome-note").expect("welcome note").0;
    let selected = rt.state.selected_game_id.clone();
    for (dx, dy) in [(20.0, bar[3] * 0.5), (bar[2] * 0.5, 2.0)] {
        rt.pointer_down(bar[0] + dx, bar[1] + dy);
        rt.pointer_up(bar[0] + dx, bar[1] + dy);
        exo_kit::proof::settle(&mut rt);
    }
    assert_eq!(
        rt.state.selected_game_id, selected,
        "welcome note click fell through"
    );
    assert!(rt.state.setup.welcome);
}

#[test]
fn glass_r4_destructive_glass_button_presses_its_ink() {
    let _reset = R4Reset;
    glass::follow_system(false);
    let _compositor = glass::compositor();
    let mut rt = rune::Runtime::new(
        0u32,
        |_, _| {
            glass::begin_frame();
            let button = exo_kit::Btn::destructive("r4-destructive", "Uninstall")
                .on_art(true)
                .on_press(|_: &mut u32| {});
            el().size(240.0, 64.0)
                .child(glass::frame_capture())
                .child(button)
        },
        (240.0, 64.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let ink = |rt: &rune::Runtime<u32>| {
        rt.instances()
            .iter()
            .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
            .map(|i| i.fill)
            .next_back()
            .unwrap_or([0.0; 4])
    };
    let rest = ink(&rt);
    let (bx, by) = rt.find("r4-destructive").expect("destructive button");
    rt.pointer_move(bx, by);
    rt.pointer_down(bx, by);
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let pressed = ink(&rt);
    assert!(
        pressed != rest && pressed[3] < 0.99 && pressed[0] > pressed[1] * 2.5 && pressed[1] > 0.1,
        "destructive glass button ink did not change to its pressed colour: rest={rest:?} pressed={pressed:?}"
    );
    rt.pointer_up(bx, by);
}

fn composite_h(images: &[(u32, u32, Vec<u8>)]) -> (u32, u32, Vec<u8>) {
    let width: u32 = images.iter().map(|(w, _, _)| *w).sum();
    let height: u32 = images.iter().map(|(_, h, _)| *h).max().unwrap_or(0);
    let mut out = vec![0u8; (width * height * 4) as usize];
    let mut x0 = 0u32;
    for (w, h, bytes) in images {
        for y in 0..*h {
            let dst = ((y * width + x0) * 4) as usize;
            let src = (y * w * 4) as usize;
            out[dst..dst + (w * 4) as usize].copy_from_slice(&bytes[src..src + (w * 4) as usize]);
        }
        x0 += w;
    }
    (width, height, out)
}

#[test]
#[ignore = "renders the r4 proof sheets and scroll strips through the GPU; run with --ignored where proofs run"]
fn render_glass_r4_proofs() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(render_glass_r4_proofs_inner)
        .expect("spawn")
        .join()
        .expect("render");
}

fn render_glass_r4_proofs_inner() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = R4Reset;
    let _frost = crate::liquid_glass_proof::Frost;
    glass::follow_system(false);
    glass::set_adaptive_override(Some(false));
    let dir = exo_kit::proof::out_dir("exo-liquid-glass");
    std::fs::create_dir_all(&dir).expect("proof dir");
    let scenes = [
        "music-home-scrolled",
        "all-games-select",
        "all-games-scrolled",
        "game-page",
        "typecast-bright",
        "music-album",
        "music-library",
        "music-dock-white",
        "music-dock-dark",
    ];
    let looks = Look::ALL;
    for scene in scenes {
        let mut sizes = vec![(1920u32, 1080u32), (2560u32, 1440u32)];
        if matches!(scene, "music-home-scrolled" | "game-page") {
            sizes.push((1280, 720));
            sizes.push((3440, 1440));
        }
        for size in sizes {
            let mut rows: Vec<(RgbaFrame, [f32; 4])> = Vec::new();
            for look in looks {
                glass::set_look(look);
                let shot = crate::liquid_glass_proof::shoot(scene, size, true);
                assert_eq!(
                    shot.captures, 1,
                    "{scene} {}x{} {look:?}: {} captures",
                    size.0, size.1, shot.captures
                );
                assert_eq!(
                    shot.fallback, 0,
                    "{scene} {}x{} {look:?}: {} fallback draws",
                    size.0, size.1, shot.fallback
                );
                assert!(shot.blur_passes > 0);
                let rect = shot
                    .comparison
                    .unwrap_or_else(|| panic!("{scene}: no comparison control"));
                if scene != "music-dock-dark" && scene != "music-album" {
                    assert!(
                        shot_body_not_black(&shot, rect),
                        "{scene} {}x{} {look:?}: control body is black",
                        size.0,
                        size.1
                    );
                }
                rows.push((shot.frame, rect));
            }
            make_sheet(
                &rows,
                &dir.join(format!("{scene}-{}x{}-sheet.png", size.0, size.1)),
            );
        }
    }
    // Scroll shimmer: 0, 1, 2, 3 px of scroll under the dock, 3x crops side by side.
    for look in looks {
        glass::set_look(look);
        let mut strips = Vec::new();
        for delta in 0..4u32 {
            let shot = crate::liquid_glass_proof::shoot_with_scroll(
                "music-home-scrolled",
                (2560, 1440),
                true,
                delta as f32,
            );
            assert_eq!(shot.captures, 1);
            assert_eq!(shot.fallback, 0);
            let rect = shot.comparison.expect("dock comparison");
            let (w, bytes) = zoom_crop(
                &shot.frame,
                (rect[0] + rect[2] * 0.5 - 200.0) as i32,
                (rect[1] + rect[3] * 0.5 - 80.0) as i32,
                400,
                160,
                3,
            );
            strips.push((w, 480, bytes));
        }
        let (w, h, bytes) = composite_h(&strips);
        rune::render::write_png(
            &dir.join(format!("scroll-steps-{}.png", look.name())),
            w,
            h,
            &bytes,
        )
        .expect("scroll strip");
    }
    // Old round-3 deep beside the new deep, same synthetic art, 3x on the dock label.
    let r3 = dir.parent().map(|parent| {
        parent
            .join("r3")
            .join("music-home-scrolled-deep-2560x1440-3x.png")
    });
    if let Some(old_path) = r3.filter(|path| path.exists()) {
        let old = image::open(&old_path).expect("r3 deep crop").to_rgba8();
        crate::liquid_glass_proof::force_synthetic(true);
        glass::set_look(Look::Deep);
        let shot = crate::liquid_glass_proof::shoot("music-home-scrolled", (2560, 1440), true);
        crate::liquid_glass_proof::force_synthetic(false);
        assert_eq!(shot.captures, 1);
        assert_eq!(shot.fallback, 0);
        let rect = shot.comparison.expect("dock comparison");
        let (nw, new_bytes) = zoom_crop(
            &shot.frame,
            (rect[0] + rect[2] * 0.5 - 200.0) as i32,
            (rect[1] + rect[3] * 0.5 - 80.0) as i32,
            400,
            160,
            3,
        );
        let (old_w, old_h) = (old.width(), old.height());
        let (ow, oh, ob) = (old_w, old_h, old.into_raw());
        let (w, h, bytes) = composite_h(&[(ow, oh, ob), (nw, 480, new_bytes)]);
        rune::render::write_png(
            &dir.join("old-vs-new-music-dock-2560x1440.png"),
            w,
            h,
            &bytes,
        )
        .expect("old vs new sheet");
    } else {
        eprintln!("r3 deep crop not found; old-vs-new sheet skipped");
    }
    glass::set_look(Look::Deep);
}
