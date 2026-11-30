use crate::material::EXO_GLASS_POLICY;
use crate::tokens::{EXO_MAX_BACKDROP_BLURS, FONT_FAMILIES, FONTS};
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer, write_png};
use rune::{Cx, El, Env, Runtime};
use std::path::{Path, PathBuf};

pub struct Proof {
    pub gpu: Gpu,
    renderer: Renderer,
}

impl Default for Proof {
    fn default() -> Self {
        Self::new()
    }
}

impl Proof {
    pub fn new() -> Self {
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT.remove_srgb_suffix());
        renderer.set_srgb_blend(true);
        Self { gpu, renderer }
    }

    pub fn runtime<S: 'static>(
        state: S,
        view: fn(&S, &mut Cx<S>) -> El,
        size: (f32, f32),
        scale: f32,
    ) -> Runtime<S> {
        let text = rune::text::TextSystem::for_window(FONTS, FONT_FAMILIES);
        let mut rt = Runtime::with_text(state, view, size, Env::new(true, scale), text);
        as_window(&mut rt);
        rt
    }

    pub fn render<S: 'static>(&mut self, rt: &mut Runtime<S>, (w, h): (u32, u32)) -> Vec<u8> {
        assert!(
            rt.srgb_blend(),
            "a proof runtime must blend in sRGB like the window: call exo_kit::proof::as_window before its first frame"
        );
        let r = &mut self.renderer;
        r.set_srgb_blend(true);
        r.set_fade_stops(rt.fade_stops());
        r.set_max_backdrop_blurs(rt.max_backdrop_blurs());
        r.set_liquid_glass(rt.liquid_glass_frame());
        r.upload_images(&self.gpu.device, &self.gpu.queue, &mut rt.images);
        r.prepare_surfaces(&self.gpu.device, &self.gpu.queue, &rt.surfaces, (w, h));
        r.prepare(
            &self.gpu.device,
            &self.gpu.queue,
            &mut rt.text.atlas,
            &rt.instances,
            (w, h),
        );
        let target = Offscreen::with_format(&self.gpu.device, w, h, r.format());
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        r.draw(&mut enc, &target.view, rt.clear_color());
        target.copy(&mut enc);
        self.gpu.queue.submit([enc.finish()]);
        target.read(&self.gpu.device)
    }

    pub fn glass_stats(&self) -> rune::render::LiquidGlassStats {
        self.renderer.liquid_glass_stats()
    }

    pub fn save<S: 'static>(
        &mut self,
        rt: &mut Runtime<S>,
        size: (u32, u32),
        path: &Path,
    ) -> Vec<u8> {
        let pixels = self.render(rt, size);
        write_png(path, size.0, size.1, &pixels).expect("save proof png");
        pixels
    }
}

pub fn window_renderer(gpu: &Gpu) -> Renderer {
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT.remove_srgb_suffix());
    renderer.set_srgb_blend(true);
    renderer
}

pub fn as_window<S: 'static>(rt: &mut Runtime<S>) {
    rt.set_srgb_blend(true);
    rt.set_max_backdrop_blurs(EXO_MAX_BACKDROP_BLURS);
    rt.set_glass_policy(EXO_GLASS_POLICY);
}

pub fn settle<S: 'static>(rt: &mut Runtime<S>) {
    for i in 0..4 {
        rt.frame(f64::from(i) / 60.0);
        rt.settle_all();
    }
}

pub fn out_dir(fallback: &str) -> PathBuf {
    let dir = std::env::var_os("EXO_PROOF_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(fallback));
    std::fs::create_dir_all(&dir).expect("create proof dir");
    dir
}

pub fn pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

pub fn srgb_over(fg: [u8; 3], alpha: f32, bg: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|c| {
        (alpha * f32::from(fg[c]) + (1.0 - alpha) * f32::from(bg[c])).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::{BG, FG, hex};
    use rune::{Color, el, row};

    const VOID: [u8; 3] = [7, 7, 7];
    const PATCHES: [(Color, [u8; 3], f32, [u8; 3]); 6] = [
        (FG, [255, 255, 255], 0.07, VOID),
        (FG, [255, 255, 255], 0.025, VOID),
        (FG, [255, 255, 255], 0.10, VOID),
        (FG, [255, 255, 255], 0.12, VOID),
        (Color::BLACK, [0, 0, 0], 0.32, [128, 128, 128]),
        (Color::BLACK, [0, 0, 0], 0.60, [200, 80, 40]),
    ];

    fn patch_view(_: &(), _: &mut Cx<()>) -> El {
        row()
            .w_full()
            .h_full()
            .fill(BG)
            .children(PATCHES.iter().map(|&(fg, _, alpha, under)| {
                el().size(40.0, 40.0)
                    .fill(hex(
                        (u32::from(under[0]) << 16)
                            | (u32::from(under[1]) << 8)
                            | u32::from(under[2]),
                        1.0,
                    ))
                    .child(el().size(40.0, 40.0).fill(fg.alpha(alpha)))
            }))
    }

    fn smoke_view(_: &(), _: &mut Cx<()>) -> El {
        row()
            .w_full()
            .h_full()
            .fill(BG)
            .child(el().size(40.0, 40.0).fill(hex(0x1e1e1e, 0.70)))
            .child(el().size(40.0, 40.0).fill(FG.alpha(0.025)))
    }

    fn render_patches(proof: &mut Proof, linear: bool) -> Vec<u8> {
        let mut rt = Proof::runtime((), patch_view, (240.0, 40.0), 1.0);
        if linear {
            rt.set_srgb_blend(false);
        }
        settle(&mut rt);
        if linear {
            let mut r = Renderer::new(&proof.gpu.device, OFFSCREEN_FORMAT);
            r.set_srgb_blend(false);
            r.prepare(
                &proof.gpu.device,
                &proof.gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (240, 40),
            );
            let target = Offscreen::with_format(&proof.gpu.device, 240, 40, r.format());
            let mut enc = proof.gpu.device.create_command_encoder(&Default::default());
            r.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            proof.gpu.queue.submit([enc.finish()]);
            target.read(&proof.gpu.device)
        } else {
            proof.render(&mut rt, (240, 40))
        }
    }

    #[test]
    fn translucent_fills_come_out_at_the_srgb_blend_the_window_draws() {
        let mut proof = Proof::new();
        let pixels = render_patches(&mut proof, false);
        for (i, &(_, fg, alpha, under)) in PATCHES.iter().enumerate() {
            let got = pixel(&pixels, 240, i as u32 * 40 + 20, 20);
            let want = srgb_over(fg, alpha, under);
            for c in 0..3 {
                assert!(
                    got[c].abs_diff(want[c]) <= 1,
                    "patch {i}: {alpha} over {under:?} drew {got:?}, the window draws {want:?}"
                );
            }
            assert_eq!(got[3], 255);
        }
        let white_7 = pixel(&pixels, 240, 20, 20);
        assert!(
            (23..=25).contains(&white_7[0]),
            "white 7% over #070707 is 24.4 in sRGB, drew {white_7:?}"
        );
    }

    #[test]
    fn the_old_linear_path_would_fail_the_same_check() {
        let mut proof = Proof::new();
        let pixels = render_patches(&mut proof, true);
        let got = pixel(&pixels, 240, 20, 20);
        assert!(
            got[0] > 60,
            "linear-light proofs drew white 7% over Void at {got:?}; the check must tell the paths apart"
        );
    }

    #[test]
    fn proof_pixels_match_a_real_window_capture() {
        let fixture =
            rune::Pixels::from_png(include_bytes!("../tests/fixtures/window-void-and-card.png"))
                .expect("fixture decodes");
        let (fw, fh) = fixture.size();
        let real = fixture.rgba();
        let real_void = pixel(&real, fw, fw / 4, fh / 2);
        let real_card = pixel(&real, fw, fw * 3 / 4, fh / 2);
        assert_eq!(&real_void[..3], &VOID);

        let mut proof = Proof::new();
        let mut rt = Proof::runtime((), smoke_view, (80.0, 40.0), 1.0);
        settle(&mut rt);
        let pixels = proof.render(&mut rt, (80, 40));
        let card = pixel(&pixels, 80, 60, 20);
        for c in 0..3 {
            assert!(
                card[c].abs_diff(real_card[c]) <= 1,
                "white 2.5% over Void: proof {card:?}, real window {real_card:?}"
            );
        }
        let smoke = pixel(&pixels, 80, 20, 20);
        let want = srgb_over([30, 30, 30], 0.70, VOID);
        assert!(
            (0..3).all(|c| smoke[c].abs_diff(want[c]) <= 1),
            "Smoke tint over Void drew {smoke:?}, CSS draws {want:?}"
        );
    }
}
