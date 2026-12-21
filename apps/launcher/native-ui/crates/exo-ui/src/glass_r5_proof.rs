//! Round 5 "calm body" tests and proof renders: fixed-width rim lens, calm body, identity query.

use exo_kit::glass::{self, Look};
use exo_kit::proof::luminance;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig, RgbaFrame};
use rune::{App, AppSpec, Cx, El, SurfaceFit, el, row};

const W: u32 = 720;
const H: u32 = 360;
const PILL_X: f32 = 120.0;
const PILL_Y: f32 = 148.0;
const PILL_W: f32 = 480.0;
const PILL_H: f32 = 56.0;

struct PillState {
    size: (f32, f32),
    art: rune::Pixels,
    pill: Option<[f32; 4]>,
}

impl Default for PillState {
    fn default() -> Self {
        Self {
            size: (W as f32, H as f32),
            art: rune::Pixels::new(),
            pill: None,
        }
    }
}

fn pill_view(s: &PillState, _: &mut Cx<PillState>) -> El {
    glass::begin_frame();
    let (w, h) = s.size;
    let mut root = el()
        .size(w, h)
        .fill(exo_kit::BG)
        .child(el().size(w, h).pixels_fit(&s.art, SurfaceFit::Fill));
    if let Some([x, y, pw, ph]) = s.pill {
        root = root.child(glass::frame_capture());
        let pill_row = row()
            .size(pw, ph)
            .radius(exo_kit::RADIUS_PILL)
            .justify_center()
            .center_y();
        let pill = exo_kit::material(pill_row, exo_kit::Material::Bar, exo_kit::Ground::Glass);
        root = root.child(pill.absolute(x, y));
    }
    root
}

struct PillHarness {
    stepper: HeadlessStepper<PillState>,
    size: (f32, f32),
}

impl PillHarness {
    fn new(size: (f32, f32), scale: f32) -> Self {
        let mut spec = AppSpec::new("Glass r5 test", size, PillState::default, pill_view);
        spec.fonts = exo_kit::FONTS;
        spec.families = exo_kit::FONT_FAMILIES;
        let app = App::new(spec).effect_compositor(glass::compositor());
        let stepper = app
            .headless_stepper(HeadlessStepperConfig {
                size: Some(size),
                scale,
                gpu_timestamps: false,
                ..HeadlessStepperConfig::default()
            })
            .expect("stepper");
        Self { stepper, size }
    }

    fn render(&mut self, mut state: PillState) -> RgbaFrame {
        state.size = self.size;
        *self.stepper.state_mut() = state;
        for _ in 0..3 {
            self.stepper.runtime_mut().invalidate();
            self.stepper.step_frame().expect("step");
        }
        self.stepper.read_rgba_buffer().expect("read back")
    }
}

struct R5Reset;
impl Drop for R5Reset {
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

fn pixels_field(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> rune::Pixels {
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let [r, g, b] = f(x, y);
            data.extend_from_slice(&[r, g, b, 255]);
        }
    }
    let pixels = rune::Pixels::new();
    pixels.set(w, h, data);
    pixels
}

fn circles_field(w: u32, h: u32, origin: (f32, f32), grid: f32, radius: f32) -> rune::Pixels {
    pixels_field(w, h, |x, y| {
        let mut cover = 0u32;
        for sy in 0..4 {
            for sx in 0..4 {
                let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                let cx = origin.0 + ((px - origin.0) / grid).round() * grid;
                let cy = origin.1 + ((py - origin.1) / grid).round() * grid;
                if (px - cx).powi(2) + (py - cy).powi(2) <= radius * radius {
                    cover += 1;
                }
            }
        }
        let v = ((80 * cover + 8) / 16) as u8;
        [v, v, v]
    })
}

fn slanted_field(w: u32, h: u32) -> rune::Pixels {
    let y_mid = PILL_Y + PILL_H * 0.5;
    pixels_field(w, h, |x, y| {
        let edge = PILL_X + PILL_W * 0.5 + 0.4 * (y as f32 + 0.5 - y_mid);
        if x as f32 + 0.5 >= edge {
            [255, 245, 220]
        } else {
            [0, 0, 0]
        }
    })
}

fn pattern_rows_field(w: u32, h: u32, period: f32) -> rune::Pixels {
    pixels_field(w, h, |_, y| {
        let phase = 2.0 * std::f32::consts::PI * y as f32 / period;
        let ch = |offset: f32| -> u8 { (50.0 + 20.0 * (phase + offset).sin()).round() as u8 };
        [
            ch(0.0),
            ch(2.0 * std::f32::consts::PI / 3.0),
            ch(4.0 * std::f32::consts::PI / 3.0),
        ]
    })
}

fn px(frame: &RgbaFrame, x: u32, y: u32) -> [u8; 3] {
    let p = exo_kit::proof::pixel(&frame.bytes, frame.width, x, y);
    [p[0], p[1], p[2]]
}

fn lum(frame: &RgbaFrame, x: u32, y: u32) -> f32 {
    luminance(px(frame, x, y))
}

fn circle_bbox(
    frame: &RgbaFrame,
    x0: u32,
    y0: u32,
    w: u32,
    h: u32,
) -> Option<(f32, f32, f32, f32)> {
    let mut minx = u32::MAX;
    let mut maxx = 0;
    let mut miny = u32::MAX;
    let mut maxy = 0;
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            if lum(frame, x, y) > 0.05 {
                minx = minx.min(x);
                maxx = maxx.max(x);
                miny = miny.min(y);
                maxy = maxy.max(y);
            }
        }
    }
    if minx == u32::MAX {
        return None;
    }
    Some((
        (minx as f32 + maxx as f32) * 0.5,
        (miny as f32 + maxy as f32) * 0.5,
        (maxx - minx + 1) as f32,
        (maxy - miny + 1) as f32,
    ))
}

fn top_band_shift(base: &RgbaFrame, glass_frame: &RgbaFrame) -> f32 {
    let lin = |v: u8| -> f32 {
        let s = f32::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let white = lin(80);
    let base_val = |x: u32, y: i32| -> f32 {
        if y < 0 || y as u32 >= base.height {
            0.0
        } else {
            lin(px(base, x, y as u32)[0]) / white
        }
    };
    let glass_val = |x: u32, y: u32| -> f32 { lin(px(glass_frame, x, y)[0]) / white };
    let x0 = 350u32;
    let x1 = 371u32;
    let top = PILL_Y as u32;
    let bottom = top + 11;
    let mut sum_w = 0.0_f32;
    let mut sum_shift = 0.0_f32;
    for y in top..bottom {
        let mut best = (f32::MAX, 0.0_f32);
        let mut d = 0.0_f32;
        while d <= 12.0 {
            let pos = y as f32 - d;
            let row0 = pos.floor();
            let frac = pos - row0;
            let mut err = 0.0_f32;
            for x in x0..x1 {
                let gv = glass_val(x, y);
                let bv =
                    base_val(x, row0 as i32) * (1.0 - frac) + base_val(x, row0 as i32 + 1) * frac;
                err += (gv - bv).abs();
            }
            if err < best.0 {
                best = (err, d);
            }
            d += 0.05;
        }
        let weight: f32 = (x0..x1).map(|x| glass_val(x, y)).sum();
        if weight > 0.5 {
            sum_w += weight;
            sum_shift += weight * best.1;
        }
    }
    if sum_w > 0.0 { sum_shift / sum_w } else { 0.0 }
}
fn to_linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_channels(c: [u8; 3]) -> [f32; 3] {
    [to_linear(c[0]), to_linear(c[1]), to_linear(c[2])]
}

fn base_row_linear(frame: &RgbaFrame, x: u32, pos: f32) -> [f32; 3] {
    let h = frame.height as i32;
    let y0 = pos.floor() as i32;
    let frac = pos - y0 as f32;
    let a = linear_channels(px(frame, x, y0.clamp(0, h - 1) as u32));
    let b = linear_channels(px(frame, x, (y0 + 1).clamp(0, h - 1) as u32));
    [
        a[0] + (b[0] - a[0]) * frac,
        a[1] + (b[1] - a[1]) * frac,
        a[2] + (b[2] - a[2]) * frac,
    ]
}

fn recovered_source(glass_frame: &RgbaFrame, x: u32, y: u32, saturation: f32) -> [f32; 3] {
    let out = linear_channels(px(glass_frame, x, y));
    let grey = 0.2126 * out[0] + 0.7152 * out[1] + 0.0722 * out[2];
    [
        ((out[0] - (1.0 - saturation) * grey) / saturation).max(0.0),
        ((out[1] - (1.0 - saturation) * grey) / saturation).max(0.0),
        ((out[2] - (1.0 - saturation) * grey) / saturation).max(0.0),
    ]
}

fn row_displacement(
    base: &RgbaFrame,
    glass_frame: &RgbaFrame,
    x: u32,
    y: u32,
    reach: f32,
    saturation: f32,
) -> f32 {
    let target = recovered_source(glass_frame, x, y, saturation);
    let mut best = (f32::MAX, 0.0_f32);
    let mut delta = 0.0_f32;
    while delta <= reach {
        let expected = base_row_linear(base, x, y as f32 - delta);
        let err = (expected[0] - target[0]).abs()
            + (expected[1] - target[1]).abs()
            + (expected[2] - target[2]).abs();
        if err < best.0 {
            best = (err, delta);
        }
        delta += 0.02;
    }
    best.1
}

fn measured_band_width(look: Look, height: f32, scale: f32) -> u32 {
    glass::set_look(look);
    let size = (W as f32, H as f32);
    let dev_w = (W as f32 * scale) as u32;
    let dev_h = (H as f32 * scale) as u32;
    let period = if scale <= 1.25 { 32.0 } else { 56.0 };
    let art = pattern_rows_field(dev_w, dev_h, period);
    let mut harness = PillHarness::new(size, scale);
    let base = harness.render(PillState {
        art: art.clone(),
        ..Default::default()
    });
    let frame = harness.render(PillState {
        art,
        pill: Some([PILL_X, 120.0, PILL_W, height]),
        ..Default::default()
    });
    let x = ((PILL_X + PILL_W * 0.5) * scale) as u32;
    let top = (120.0 * scale) as u32;
    let total = (height * scale) as u32;
    let bezel = look.bezel(PILL_W, height, height * 0.5, scale);
    let reach = bezel * 0.65 + 0.5;
    let saturation = look.saturation();
    let mut rows = 0u32;
    for r in 0..total.min((height * scale * 0.5) as u32) {
        let delta = row_displacement(&base, &frame, x, top + r, reach, saturation).abs();
        if delta > 0.25 {
            rows += 1;
        } else if r > 1 {
            break;
        }
    }
    rows
}

fn edge_x(frame: &RgbaFrame, y: u32, x_lo: u32, x_hi: u32) -> Option<f32> {
    let threshold = 0.1;
    let mut previous = lum(frame, x_lo, y);
    for x in x_lo + 1..x_hi {
        let here = lum(frame, x, y);
        if previous < threshold && here >= threshold && here > previous {
            return Some(x as f32 - 1.0 + (threshold - previous) / (here - previous));
        }
        previous = here;
    }
    None
}

#[test]
fn glass_r5_calm_body_keeps_center_and_bends_only_the_rim() {
    let _reset = R5Reset;
    glass::follow_system(false);
    let _compositor = glass::compositor();
    glass::set_diffusion_override(Some(0.0));
    let size = (W as f32, H as f32);
    let pill = [PILL_X, PILL_Y, PILL_W, PILL_H];
    let center = (PILL_X + PILL_W * 0.5, PILL_Y + PILL_H * 0.5);
    let art = circles_field(W, H, center, 24.0, 6.0);
    let mut harness = PillHarness::new(size, 1.0);
    let base = harness.render(PillState {
        art: art.clone(),
        ..Default::default()
    });
    let (bcx, bcy, bw, bh) = circle_bbox(&base, 344, 160, 32, 32).expect("base centre circle");
    assert_eq!(bw, bh, "fixture circle is round");
    for look in [Look::Calm, Look::CalmSoft, Look::CalmClear, Look::Bold] {
        glass::set_look(look);
        let frame = harness.render(PillState {
            art: art.clone(),
            pill: Some(pill),
            ..Default::default()
        });
        let clear = (PILL_H * 0.5 - look.band().unwrap_or(PILL_H * 0.5)).clamp(8.0, 16.0) as u32;
        let (gcx, gcy, gw, gh) =
            circle_bbox(&frame, 360 - clear, 176 - clear, clear * 2, clear * 2)
                .unwrap_or_else(|| panic!("{look:?}: centre circle disappeared"));
        assert!(
            (gcx - bcx).abs() <= 0.5 && (gcy - bcy).abs() <= 0.5,
            "{look:?}: centre circle moved by ({:.2}, {:.2}) from ({bcx}, {bcy}) to ({gcx}, {gcy})",
            gcx - bcx,
            gcy - bcy
        );
        let ratio = (gw - gh).abs() / gw.max(gh).max(1.0);
        assert!(
            ratio <= 0.05,
            "{look:?}: centre circle size {gw}x{gh} not round within 5%"
        );
        let shift = top_band_shift(&base, &frame);
        assert!(
            shift >= 2.0,
            "{look:?}: top band circle shift {shift:.2} px is not toward the pill centre"
        );
        eprintln!(
            "R5 calm body {look:?}: centre dx={:.2} dy={:.2} size={}x{} top_shift={:.2}px",
            gcx - bcx,
            gcy - bcy,
            gw,
            gh,
            shift
        );
    }
}

#[test]
fn glass_rim_refracts_backdrop_detail_while_the_body_stays_diffuse() {
    let _reset = R5Reset;
    glass::follow_system(false);
    glass::set_look(Look::Bold);
    for scale in [1.0, 1.25, 2.0] {
        let size = (W as f32, H as f32);
        let mut harness = PillHarness::new(size, scale);
        let w = (size.0 * scale) as u32;
        let h = (size.1 * scale) as u32;
        let top = (PILL_Y * scale) as u32;
        let bottom = ((PILL_Y + PILL_H) * scale) as u32;
        // The pattern reverses at the boundary. Sharpening the unbent backdrop
        // would give the opposite sign to the refracted detail.
        let art = pixels_field(w, h, |x, y| {
            let sign = if (top..bottom).contains(&y) {
                -1.0
            } else {
                1.0
            };
            let phase = std::f32::consts::TAU * (x as f32 + 0.5) / 24.0;
            let value = (64.0 + sign * 48.0 * phase.sin()).round() as u8;
            [value; 3]
        });
        let frame = harness.render(PillState {
            art,
            pill: Some([PILL_X, PILL_Y, PILL_W, PILL_H]),
            ..Default::default()
        });
        assert_eq!(glass::backdrop_captures_last_frame(), 1);
        assert_eq!(glass::blur_passes_last_frame(), 4);
        assert_eq!(glass::fallback_draws_last_frame(), 0);
        let inset = (2.0 * scale) as u32;
        let delta = |y| {
            let x = w / 2 / 24 * 24;
            i16::from(px(&frame, x + 5, y)[0]) - i16::from(px(&frame, x + 17, y)[0])
        };
        let edges = [delta(top + inset), delta(bottom - 1 - inset)];
        let body = delta((top + bottom) / 2);
        eprintln!("glass {scale}x: edge deltas {edges:?}, body {body}");
        assert!(edges.iter().all(|v| *v >= 14), "{scale}x: {edges:?}");
        assert!(body.abs() <= 5, "{scale}x: {body}");
    }
}

#[test]
fn glass_r5_no_kink_at_the_band_end() {
    let _reset = R5Reset;
    glass::follow_system(false);
    let _compositor = glass::compositor();
    glass::set_diffusion_override(Some(0.0));
    let size = (W as f32, H as f32);
    let art = slanted_field(W, H);
    let mut harness = PillHarness::new(size, 1.0);
    let base = harness.render(PillState {
        art: art.clone(),
        ..Default::default()
    });
    let top = PILL_Y as u32;
    let bottom = (PILL_Y + PILL_H) as u32;
    for look in Look::ALL {
        glass::set_look(look);
        let frame = harness.render(PillState {
            art: art.clone(),
            pill: Some([PILL_X, PILL_Y, PILL_W, PILL_H]),
            ..Default::default()
        });
        let mut previous_glass: Option<f32> = None;
        let mut max_jump = 0.0_f32;
        let mut body_max = 0.0_f32;
        for y in top..bottom {
            let gx = edge_x(&frame, y, 200, 500)
                .unwrap_or_else(|| panic!("{look:?}: no glass edge at row {y}"));
            let bx = edge_x(&base, y, 200, 500)
                .unwrap_or_else(|| panic!("{look:?}: no base edge at row {y}"));
            if let Some(previous) = previous_glass {
                max_jump = max_jump.max((gx - previous).abs());
            }
            previous_glass = Some(gx);
            if let Some(band) = look.band() {
                let d = (y as f32 + 0.5 - PILL_Y).min(PILL_Y + PILL_H - (y as f32 + 0.5));
                if d > band + 1.0 {
                    body_max = body_max.max((gx - bx).abs());
                }
            }
        }
        assert!(
            max_jump <= 1.0,
            "{look:?}: slanted edge jumps {max_jump:.3} px between rows"
        );
        if look.band().is_some() {
            assert!(
                body_max <= 0.75,
                "{look:?}: body edge moved {body_max:.3} px from the unglassed edge"
            );
        }
        eprintln!(
            "R5 no kink {look:?}: max adjacent row jump={max_jump:.3}px body shift={body_max:.3}px"
        );
    }
}

#[test]
fn glass_r5_band_width_is_constant_and_scales_with_device_scale() {
    let _reset = R5Reset;
    glass::follow_system(false);
    let _compositor = glass::compositor();
    glass::set_diffusion_override(Some(0.0));
    for look in [Look::Calm, Look::CalmSoft, Look::CalmClear, Look::Bold] {
        let w40 = measured_band_width(look, 40.0, 1.0);
        let w56 = measured_band_width(look, 56.0, 1.0);
        let w96 = measured_band_width(look, 96.0, 1.0);
        let lo = w40.min(w56).min(w96);
        let hi = w40.max(w56).max(w96);
        assert!(
            hi - lo <= 1,
            "{look:?}: band width changed with control height: 40->{w40} 56->{w56} 96->{w96}"
        );
        let w15 = measured_band_width(look, 56.0, 1.5);
        let expected = w56 as f32 * 1.5;
        assert!(
            (w15 as f32 - expected).abs() <= 1.5,
            "{look:?}: band width at scale 1.5 is {w15}, expected about {expected:.1} (scale 1: {w56})"
        );
        eprintln!(
            "R5 band {look:?}: h40={w40} h56={w56} h96={w96} scale1.5={w15} (expected~{expected:.1})"
        );
    }
}

#[test]
fn page_glass_without_a_floating_card_needs_only_one_blur_chain() {
    let _reset = R5Reset;
    glass::follow_system(false);
    glass::set_look(Look::Bold);
    let mut harness = PillHarness::new((W as f32, H as f32), 1.);
    glass::reset_blur_texture_allocations();
    let art = slanted_field(W, H);
    for x in [PILL_X, PILL_X + 10., PILL_X] {
        harness.render(PillState {
            art: art.clone(),
            pill: Some([x, PILL_Y, PILL_W, PILL_H]),
            ..Default::default()
        });
        assert_eq!(glass::blur_passes_last_frame(), 4);
        assert_eq!(glass::backdrop_captures_last_frame(), 1);
        assert_eq!(glass::blur_texture_allocations(), 3, "one diffusion chain");
    }
}

#[test]
fn glass_r5_identical_to_last_frame_tracks_surface_uniform_and_source_changes() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = R5Reset;
    let _synthetic = SyntheticGuard::on();
    let _frost = crate::liquid_glass_proof::Frost;
    let _compositor = glass::compositor();
    glass::follow_system(false);
    glass::set_look(Look::Calm);
    let mut state = crate::liquid_glass_proof::scene("music-library");
    state.chrome.top_bar_width = 1280.0;
    state.chrome.window_height = 720.0;
    let size = (1280.0, 720.0);
    let mut spec = AppSpec::new(
        "Glass r5 identity",
        size,
        crate::AppState::default,
        crate::shell::view,
    );
    spec.fonts = exo_kit::FONTS;
    spec.families = exo_kit::FONT_FAMILIES;
    let app = App::new(spec).effect_compositor(glass::compositor().track_frame_identity());
    let mut stepper = app
        .headless_stepper(HeadlessStepperConfig {
            size: Some(size),
            scale: 1.0,
            gpu_timestamps: false,
            ..HeadlessStepperConfig::default()
        })
        .expect("headless stepper");
    *stepper.state_mut() = state;
    let step = |stepper: &mut HeadlessStepper<crate::AppState>| {
        stepper.runtime_mut().invalidate();
        stepper.step_frame().expect("step");
        stepper.runtime_mut().settle_all();
        stepper
            .runtime_mut()
            .state
            .images
            .borrow_mut()
            .wait_pending();
    };
    for _ in 0..6 {
        step(&mut stepper);
    }
    step(&mut stepper);
    step(&mut stepper);
    assert!(
        glass::identical_to_last_frame(),
        "unchanged frame was not identical to the last frame"
    );
    let card = stepper
        .runtime()
        .presented("music-lib-1")
        .expect("music card")
        .0;
    stepper
        .runtime_mut()
        .pointer_move(card[0] + card[2] * 0.5, card[1] + card[3] * 0.5);
    let mut hover_changed = false;
    for _ in 0..4 {
        step(&mut stepper);
        if !glass::identical_to_last_frame() {
            hover_changed = true;
            break;
        }
    }
    assert!(hover_changed, "hover did not change the frame identity");
    stepper
        .runtime_mut()
        .update(|_, tx| tx.scroll_to_instant("music-main-scroll", 0.0, 120.0));
    step(&mut stepper);
    assert!(
        !glass::identical_to_last_frame(),
        "scroll did not change the frame identity"
    );
    stepper.resize((1200.0, 700.0), 1.0).expect("resize");
    step(&mut stepper);
    assert!(
        !glass::identical_to_last_frame(),
        "resize did not change the frame identity"
    );
    glass::set_look(Look::CalmSoft);
    step(&mut stepper);
    assert!(
        !glass::identical_to_last_frame(),
        "look change did not change the frame identity"
    );
    step(&mut stepper);
    assert!(
        glass::identical_to_last_frame(),
        "second frame after the change was not identical to the last frame"
    );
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
    let (w, raw) = crop(frame, left, top, width, height);
    let (out_w, out_h) = (w * zoom, height * zoom);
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

fn composite_h(images: &[(u32, u32, Vec<u8>)]) -> (u32, u32, Vec<u8>) {
    let width: u32 = images.iter().map(|(w, _, _)| *w).sum();
    let height = images.iter().map(|(_, h, _)| *h).max().unwrap_or(0);
    let mut out = vec![0u8; (width * height * 4) as usize];
    let mut x_off = 0u32;
    for (w, h, bytes) in images {
        for y in 0..*h {
            let dst = ((y * width + x_off) * 4) as usize;
            let src = (y * *w * 4) as usize;
            let len = (*w * 4) as usize;
            out[dst..dst + len].copy_from_slice(&bytes[src..src + len]);
        }
        x_off += *w;
    }
    (width, height, out)
}

#[ignore = "renders the r5 proof sheets, full windows, dock strips and scroll strips through the GPU"]
#[test]
fn render_glass_r5_proofs() {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(render_glass_r5_proofs_inner)
        .expect("spawn")
        .join()
        .expect("render");
}

fn render_glass_r5_proofs_inner() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = R5Reset;
    let _frost = crate::liquid_glass_proof::Frost;
    glass::follow_system(false);
    let dir = exo_kit::proof::out_dir("exo-liquid-glass");
    std::fs::create_dir_all(&dir).expect("proof dir");
    let scenes = [
        "music-home-scrolled",
        "music-dock-white",
        "music-library",
        "all-games-select",
        "typecast-bright",
    ];
    for scene in scenes {
        for size in [(1920u32, 1080u32), (2560u32, 1440u32)] {
            let mut rows = Vec::new();
            for look in Look::ALL {
                glass::set_look(look);
                let shot = crate::liquid_glass_proof::shoot(scene, size, true);
                assert_eq!(shot.captures, 1, "{scene} {size:?} {look:?}: captures");
                assert_eq!(shot.fallback, 0, "{scene} {size:?} {look:?}: fallbacks");
                assert!(shot.blur_passes > 0);
                let rect = shot
                    .comparison
                    .unwrap_or_else(|| panic!("{scene}: no comparison control"));
                rows.push((shot.frame, rect));
            }
            make_sheet(
                &rows,
                &dir.join(format!("{scene}-{}x{}-sheet.png", size.0, size.1)),
            );
        }
    }
    for size in [(2560u32, 1440u32), (1920u32, 1080u32)] {
        for look in Look::ALL {
            glass::set_look(look);
            let shot = crate::liquid_glass_proof::shoot("music-home-scrolled", size, true);
            assert_eq!(shot.captures, 1);
            assert_eq!(shot.fallback, 0);
            let frame = &shot.frame;
            rune::render::write_png(
                &dir.join(format!(
                    "music-home-scrolled-{}-{}x{}.png",
                    look.name(),
                    size.0,
                    size.1
                )),
                frame.width,
                frame.height,
                &frame.bytes,
            )
            .expect("full window png");
            let strip_h = 260.min(frame.height);
            let top = frame.height - strip_h;
            let mut strip = Vec::with_capacity((frame.width * strip_h * 4) as usize);
            for y in top..frame.height {
                let start = ((y * frame.width) * 4) as usize;
                strip.extend_from_slice(&frame.bytes[start..start + (frame.width * 4) as usize]);
            }
            rune::render::write_png(
                &dir.join(format!(
                    "music-home-scrolled-{}-{}x{}-dock-strip.png",
                    look.name(),
                    size.0,
                    size.1
                )),
                frame.width,
                strip_h,
                &strip,
            )
            .expect("dock strip png");
        }
    }
    for look in [Look::Calm, Look::CalmClear] {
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
    glass::set_look(Look::Calm);
}
