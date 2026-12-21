use crate::state::AppState;
#[allow(unused_imports)]
use exo_kit::PixelsExt;
use exo_kit::intro::{self, INTRO_LAND, INTRO_TILE, IntroPhase, baked, placed};
use rune::{Beat, El, Pixels, SurfaceFit};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;

const PLATE_PNG: &[u8] = include_bytes!("../assets/intro/plate.png");
const BAR_PNGS: [&[u8]; 3] = [
    include_bytes!("../assets/intro/bar-0.png"),
    include_bytes!("../assets/intro/bar-1.png"),
    include_bytes!("../assets/intro/bar-2.png"),
];
const SLANT: f32 = 11.0 * std::f32::consts::PI / 180.0;

struct Art {
    plate: Pixels,
    bars: [Pixels; 3],
}

thread_local! {
    static ART: RefCell<Option<Rc<Art>>> = const { RefCell::new(None) };
}

fn decode() -> Option<Art> {
    Some(Art {
        plate: Pixels::from_png(PLATE_PNG).ok()?,
        bars: [
            Pixels::from_png(BAR_PNGS[0]).ok()?,
            Pixels::from_png(BAR_PNGS[1]).ok()?,
            Pixels::from_png(BAR_PNGS[2]).ok()?,
        ],
    })
}

fn art() -> Option<Rc<Art>> {
    ART.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = decode().map(Rc::new);
        }
        slot.clone()
    })
}

/// Decodes the intro's layers ahead of its first frame.
pub fn warm() -> bool {
    art().is_some()
}

/// Lets the intro's layers go once it has handed over.
pub fn release() {
    ART.with_borrow_mut(|slot| *slot = None);
}

fn bar_track(i: usize) -> rune::Sequence {
    static SEQ: [OnceLock<Box<[Beat]>>; 3] = [const { OnceLock::new() }; 3];
    let from = [-76.0, -90.0, -104.0][i];
    rune::Sequence::new(
        SEQ[i].get_or_init(|| intro::bake(INTRO_LAND, |t| intro::slide_pose(i, t, from))),
    )
}

fn bar(i: usize, art: &Art, pushing: bool) -> El {
    placed(0.0, 0.0, INTRO_TILE, INTRO_TILE)
        .key(format!("intro-bar-{i}"))
        .sequence(if pushing {
            intro::glyph_push()
        } else {
            bar_track(i)
        })
        .child(
            placed(0.0, 0.0, INTRO_TILE, INTRO_TILE)
                .key(format!("intro-bar-{i}-art"))
                .pixels_fit(&art.bars[i], SurfaceFit::Fill),
        )
}

fn plate(art: &Art, pushing: bool) -> El {
    static SEQ: OnceLock<Box<[Beat]>> = OnceLock::new();
    let seq = if pushing {
        intro::plate_push()
    } else {
        baked(&SEQ, INTRO_LAND, |t| intro::plate_pose(t, (-8.0, 0.0)))
    };
    intro::plate(&art.plate, seq)
}

/// The intro over the window from its first black frame until it has handed over to the library.
pub fn overlay(s: &AppState, window: (f32, f32)) -> Option<El> {
    let phase = s.boot.intro;
    if !phase.covers() {
        return None;
    }
    let root = intro::intro_root("boot-intro", "Starting Exo Launcher", phase);
    let root = if phase.holds_input() {
        root.hit()
            .on_press(|s: &mut AppState| s.boot.intro_skip = true)
    } else {
        root
    };
    let Some(art) = art().filter(|_| phase.plays()) else {
        return Some(root.child(intro::intro_cover(phase, 1.0, false, None)));
    };
    let pushing = matches!(phase, IntroPhase::Pushing { .. });
    let holding = matches!(phase, IntroPhase::Holding { .. });
    let breathing = holding || (pushing && s.boot.intro_held);
    let scale = intro::intro_scale(window);
    let mut parts = vec![
        plate(&art, pushing),
        bar(0, &art, pushing),
        bar(1, &art, pushing),
        bar(2, &art, pushing),
    ];
    if holding {
        parts.push(intro::face_scan(0.0, SLANT));
    }
    let tile = intro::intro_tile(phase, parts);
    Some(
        root.child(intro::intro_cover(
            phase,
            scale,
            breathing,
            Some(&art.plate),
        ))
        .child(intro::intro_stage("intro-stage", scale, [tile])),
    )
}

#[cfg(test)]
mod frames {
    use crate::state::{AppState, HostStatus};
    use exo_kit::intro::{INTRO_LAND, INTRO_PUSH, INTRO_SETTLE, IntroPhase};
    use exo_kit::proof::Proof;

    /// Seconds the library stays unready past the landing, to review the hold (EXO_INTRO_HOLD).
    fn hold() -> f64 {
        std::env::var("EXO_INTRO_HOLD")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0)
    }

    #[test]
    #[ignore = "writes the startup intro's frames to EXO_PROOF_DIR"]
    fn render_intro_frames() {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(render_intro_frames_inner)
            .expect("spawn")
            .join()
            .expect("render");
    }

    fn render_intro_frames_inner() {
        let dir = exo_kit::proof::out_dir("exo-intro-frames");
        let fps: f64 = std::env::var("EXO_INTRO_FPS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30.0);
        let sizes: Vec<(u32, u32)> = match std::env::var("EXO_INTRO_SIZES").ok().as_deref() {
            Some("all") => vec![(1280, 720), (1920, 1080), (2560, 1440), (3440, 1440)],
            Some("big") => vec![(2560, 1440)],
            _ => vec![(1280, 720)],
        };
        let mut proof = Proof::new();
        for (w, h) in sizes {
            let mut s: AppState = crate::library::tests::proof_state();
            s.status = HostStatus::Connected;
            s.whats_new.boot_hold_active = false;
            s.boot.bootstrapped_frames = (hold() <= 0.0).then_some(0);
            s.boot.intro = IntroPhase::Waiting(0);
            let mut rt = Proof::runtime(s, crate::shell::view, (w as f32, h as f32), 1.0);
            rt.poll = Some(|s: &mut AppState, now, tx| {
                let start = match s.boot.intro {
                    IntroPhase::Playing { start } | IntroPhase::Holding { start } => Some(start),
                    _ => None,
                };
                if start.is_some_and(|start| now >= start + INTRO_LAND + hold()) {
                    s.boot.bootstrapped_frames.get_or_insert(0);
                }
                s.tick_boot_intro(now, tx)
            });
            let mut waited = 0.0;
            while !matches!(rt.state.boot.intro, IntroPhase::Playing { .. }) {
                rt.frame(1.0 / 60.0);
                waited += 1.0 / 60.0;
                assert!(waited < 1.0, "the intro never started");
            }
            let held = if hold() > 0.0 {
                hold() + INTRO_SETTLE
            } else {
                0.0
            };
            let frames = ((INTRO_LAND + held + INTRO_PUSH + 0.2) * fps).ceil() as usize;
            for k in 0..=frames {
                rt.frame(if k == 0 { 0.0 } else { 1.0 / fps });
                let ms = (k as f64 / fps * 1000.0).round() as u32;
                proof.save(&mut rt, (w, h), &dir.join(format!("{w}x{h}-{ms:04}.png")));
            }
        }
    }
}
