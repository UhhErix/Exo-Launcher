use super::*;
use rune::{EffectCompositor, PaintFrame};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

struct Measure {
    scene: &'static str,
    compositor: glass::GlassCompositor,
    sample: Rc<Cell<bool>>,
}

impl EffectCompositor for Measure {
    fn render(&mut self, f: &mut PaintFrame<'_>) {
        if self.sample.replace(false) {
            let mut times = [0u64; 1_000];
            for _ in 0..32 {
                self.compositor.classify_for_proof(f);
            }
            for ns in &mut times {
                let start = Instant::now();
                self.compositor.classify_for_proof(f);
                *ns = start.elapsed().as_nanos() as u64;
            }
            let (_, calls, bytes) = crate::bench_harness::measure_thread_allocs(|| {
                for _ in 0..100 {
                    self.compositor.classify_for_proof(f);
                }
            });
            times.sort_unstable();
            let median_ns = (times[499] + times[500]) / 2;
            let total = glass::surfaces_total_last_frame();
            let active = glass::surfaces_active_last_frame();
            eprintln!(
                "glass plan {} at {}x: instances={} active={active}/{total} median_ns={median_ns} n={} thread_allocations={calls} bytes={bytes} over 100 plans",
                self.scene,
                f.scale(),
                f.instances().len(),
                times.len()
            );
            assert!(total > 0);
            assert_eq!(active == 0, self.scene == "empty" && f.scale() == 2.);
            assert_eq!(calls, 0, "steady-state frame planning should reuse storage");
        }
        self.compositor.render(f);
    }
}

#[test]
#[ignore = "isolated timing; run alone with --test-threads=1"]
fn populated_and_dark_frame_planning() {
    let _clock = crate::state::ProofClockGuard::fixed(crate::state::PROOF_CLOCK_UNIX_SECS);
    let _reset = AdaptiveReset;
    let _synthetic = SyntheticGuard::on();
    glass::follow_system(false);
    glass::set_look(Look::Bold);
    glass::set_adaptive_override(Some(true));
    for (scene, size, scale) in [
        ("music-home-top", (1920., 1080.), 1.),
        ("empty", (1920., 1080.), 1.),
        ("empty", (1280., 720.), 2.),
    ] {
        let mut state = crate::liquid_glass_proof::scene(scene);
        state.art_uploader = Some(false);
        state.chrome.top_bar_width = size.0;
        state.chrome.window_height = size.1;
        let mut spec = AppSpec::new(
            "Glass planning",
            size,
            crate::AppState::default,
            crate::shell::view,
        );
        spec.fonts = exo_kit::FONTS;
        spec.families = exo_kit::FONT_FAMILIES;
        let sample = Rc::new(Cell::new(false));
        let compositor = Measure {
            scene,
            compositor: glass::compositor(),
            sample: sample.clone(),
        };
        let mut step = App::new(spec)
            .effect_compositor(compositor)
            .headless_stepper(HeadlessStepperConfig {
                size: Some(size),
                scale,
                gpu_timestamps: false,
                ..Default::default()
            })
            .unwrap();
        *step.state_mut() = state;
        for _ in 0..8 {
            step.step_frame().unwrap();
            let rt = step.runtime_mut();
            rt.state.images.borrow_mut().wait_pending();
            rt.settle_all();
            rt.invalidate();
        }
        if scene == "music-home-top" {
            assert!(step.runtime().presented("music-transport").is_some());
            assert!(step.runtime().elements().iter().any(|item| {
                item.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("music-card-"))
            }));
        }
        sample.set(true);
        step.step_frame().unwrap();
        assert!(!sample.get(), "expected a fresh composition");
    }
}
