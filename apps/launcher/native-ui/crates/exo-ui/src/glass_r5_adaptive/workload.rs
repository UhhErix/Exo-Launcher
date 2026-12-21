use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};

const FRAMES: u32 = 120;

pub(super) fn music_stepper(
    size: (f32, f32),
    gpu_timestamps: bool,
) -> HeadlessStepper<crate::AppState> {
    let mut state = crate::liquid_glass_proof::scene("music-home-scrolled");
    state.art_uploader = Some(false);
    state.chrome.top_bar_width = size.0;
    state.chrome.window_height = size.1;
    let mut spec = AppSpec::new(
        "Glass scroll",
        size,
        crate::AppState::default,
        crate::shell::view,
    );
    spec.fonts = exo_kit::FONTS;
    spec.families = exo_kit::FONT_FAMILIES;
    let mut step = App::new(spec)
        .effect_compositor(glass::compositor())
        .headless_stepper(HeadlessStepperConfig {
            size: Some(size),
            scale: 1.,
            gpu_timestamps,
            ..Default::default()
        })
        .unwrap();
    *step.state_mut() = state;
    step
}

fn drain(step: &HeadlessStepper<crate::AppState>) {
    step.gpu()
        .device
        .poll(rune::wgpu::PollType::wait_indefinitely())
        .unwrap();
}

#[derive(Clone, Copy)]
enum Run {
    Full,
    Adaptive,
    Compare,
    Timestamps,
}

#[derive(Default)]
struct DeviceTimes {
    samples: u32,
    millis: f64,
    draws: u32,
}

impl DeviceTimes {
    fn record(&mut self, millis: Option<f64>) {
        self.draws += glass::blur_draws_last_frame();
        if let Some(ms) = millis {
            self.millis += ms;
            self.samples += 1;
        }
    }

    fn report(&self, label: &str) {
        let mean = (self.samples == FRAMES).then(|| self.millis / f64::from(FRAMES));
        eprintln!(
            "Music GPU timestamps {label}: samples={}/{FRAMES} mean_ms={mean:?} blur_draws={}",
            self.samples, self.draws
        );
    }
}

fn scroll(run: Run) {
    let compare = matches!(run, Run::Compare | Run::Timestamps);
    let adaptive = !matches!(run, Run::Full);
    let timestamps = matches!(run, Run::Timestamps);
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = AdaptiveReset;
    let _synthetic = SyntheticGuard::on();
    glass::follow_system(false);
    glass::set_look(Look::Bold);
    let make = |mode| {
        glass::set_adaptive_override(Some(mode));
        let mut step = music_stepper((1920., 1080.), timestamps);
        for _ in 0..8 {
            step.step_frame().unwrap();
            let rt = step.runtime_mut();
            rt.state.images.borrow_mut().wait_pending();
            rt.settle_all();
            rt.invalidate();
        }
        drain(&step);
        assert!(step.runtime().presented("music-transport").is_some());
        assert!(step.runtime().presented("music-card-0-0").is_some());
        step
    };
    let mut step = make(adaptive);
    let mut full = compare.then(|| make(false));
    let mut digest = DefaultHasher::new();
    let mut area = 0.;
    let mut active = 0;
    let mut surfaces = 0;
    let mut captures = 0;
    let mut reference_area = 0.;
    let mut textures = 0;
    let mut observed = DeviceTimes::default();
    let mut reference = DeviceTimes::default();
    glass::reset_frame_stats();
    let start = std::time::Instant::now();
    for frame in 1..=FRAMES {
        let y = frame as f32 * 6.25;
        let draw = |step: &mut HeadlessStepper<crate::AppState>, mode| {
            glass::set_adaptive_override(Some(mode));
            let rt = step.runtime_mut();
            rt.update(|_, tx| tx.scroll_to_instant("music-main-scroll", 0., y));
            rt.invalidate();
            let gpu_ms = step.step_frame().unwrap().gpu_ms;
            let actual = step.runtime().state.chrome.music_y.get();
            assert!((actual - y).abs() <= 0.5, "frame {frame}: {actual} vs {y}");
            let total = glass::surfaces_total_last_frame();
            assert!(total > 0);
            assert_eq!(glass::fallback_draws_last_frame(), 0);
            if !mode {
                assert_eq!(glass::surfaces_active_last_frame(), total);
                assert_eq!(glass::backdrop_captures_last_frame(), 1);
            }
            (total, gpu_ms)
        };
        let before = glass::blur_texture_allocations();
        let (total, gpu_ms) = draw(&mut step, adaptive);
        textures += glass::blur_texture_allocations() - before;
        area += glass::blurred_area_pixels_last_frame();
        active += glass::surfaces_active_last_frame();
        surfaces += total;
        captures += glass::backdrop_captures_last_frame();
        if let Some(full) = &mut full {
            observed.record(gpu_ms);
            let actual = step.read_rgba_buffer().unwrap();
            let (expected_total, expected_ms) = draw(full, false);
            assert_eq!(expected_total, total);
            reference.record(expected_ms);
            reference_area += glass::blurred_area_pixels_last_frame();
            let expected = full.read_rgba_buffer().unwrap();
            assert!(actual.bytes == expected.bytes, "Music Home at y={y}");
        }
    }
    drain(&step);
    let elapsed = start.elapsed();
    let last = step.read_rgba_buffer().unwrap();
    assert_eq!((last.width, last.height), (1920, 1080));
    last.bytes.hash(&mut digest);
    assert_eq!(glass::renders(), if compare { 2 * FRAMES } else { FRAMES });
    assert!(active > 0 && captures > 0);
    eprintln!(
        "Music scroll adaptive={adaptive} compare={compare} frames={FRAMES} active={active}/{surfaces} captures={captures} area={area:.0} textures={textures} final_digest={:016x}",
        digest.finish()
    );
    if compare {
        eprintln!("Music scroll reference area={reference_area:.0}");
        if timestamps {
            observed.report("adaptive");
            reference.report("full");
        }
        assert!(active < surfaces && area < reference_area);
    } else {
        println!(
            "\nstrobe:metric scroll_ms={:.3}",
            elapsed.as_secs_f64() * 1000.
        );
    }
}

#[test]
#[ignore = "check every frame before comparing the two Music Home workloads"]
fn check_music_scroll_parity() {
    scroll(Run::Compare);
}

#[test]
#[ignore = "Strobe full compositor workload"]
fn full_music_scroll() {
    scroll(Run::Full);
}

#[test]
#[ignore = "Strobe adaptive compositor workload"]
fn adaptive_music_scroll() {
    scroll(Run::Adaptive);
}

#[test]
#[ignore = "measure per-frame compositor timestamps separately from wall-clock comparisons"]
fn music_scroll_gpu_timestamps() {
    scroll(Run::Timestamps);
}
