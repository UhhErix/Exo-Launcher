use exo_kit::{
    ExoGlass, FG, RADIUS_CARD, RADIUS_PILL, apply_glass, fg_muted, type_body, type_control,
    type_small,
};
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Color, Cx, El, Env, Runtime, col, el, row, text};

fn backdrop() -> El {
    let stripe = |c: Color| el().grow(1.0).h_full().fill(c);
    row()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(stripe(Color::WHITE))
        .child(stripe(exo_kit::hex(0xffd23f, 1.0)))
        .child(stripe(exo_kit::hex(0xff5c5c, 1.0)))
        .child(stripe(exo_kit::hex(0x3d8bff, 1.0)))
        .child(stripe(exo_kit::hex(0x3dd68c, 1.0)))
        .child(stripe(exo_kit::hex(0x7a7a7a, 1.0)))
        .child(stripe(exo_kit::hex(0x202020, 1.0)))
        .child(stripe(Color::BLACK))
        .child(
            col()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .gap(18.0)
                .py(110.0)
                .children((0..14).map(|_| el().w_full().h(6.0).fill(Color::BLACK.alpha(0.55)))),
        )
}

fn sample(surface: ExoGlass, radius: f32, w: f32, h: f32, body: El) -> El {
    apply_glass(
        col()
            .size(w, h)
            .radius(radius)
            .padding(14.0)
            .gap(8.0)
            .child(body),
        surface,
    )
}

fn view(_: &(), _: &mut Cx<()>) -> El {
    let words = |a: &str, b: &str| {
        col()
            .gap(4.0)
            .child(text(a.to_string()).font(type_control()).color(FG))
            .child(text(b.to_string()).font(type_small()).color(fg_muted()))
    };
    let rows = || {
        col().w_full().gap(0.0).children(
            ["Play", "Add to collection", "Hide game", "Properties"].map(|l| {
                row()
                    .w_full()
                    .h(34.0)
                    .center_y()
                    .child(text(l).font(type_body()).color(FG))
            }),
        )
    };
    el().w_full()
        .h_full()
        .fill(Color::BLACK)
        .child(backdrop())
        .child(
            col()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .padding(28.0)
                .gap(26.0)
                .child(sample(
                    ExoGlass::Bar,
                    RADIUS_PILL,
                    1180.0,
                    40.0,
                    row().gap(34.0).center_y().children(
                        [
                            "Library", "Store", "Discord", "Music", "Devices", "Exo AI", "Apps",
                        ]
                        .map(|l| text(l).font(type_control()).color(FG)),
                    ),
                ))
                .child(
                    row()
                        .gap(20.0)
                        .child(sample(
                            ExoGlass::Control,
                            RADIUS_PILL,
                            220.0,
                            40.0,
                            words("Control", ""),
                        ))
                        .child(sample(
                            ExoGlass::ClearMedia,
                            RADIUS_PILL,
                            220.0,
                            40.0,
                            words("Clear media", ""),
                        ))
                        .child(sample(
                            ExoGlass::Tinted(exo_kit::bad()),
                            RADIUS_PILL,
                            220.0,
                            40.0,
                            words("Tinted", ""),
                        )),
                )
                .child(
                    row()
                        .gap(20.0)
                        .child(sample(ExoGlass::Menu, RADIUS_CARD, 360.0, 190.0, rows()))
                        .child(sample(
                            ExoGlass::Panel,
                            18.0,
                            420.0,
                            190.0,
                            words("Panel", "Muted detail line on the panel glass"),
                        ))
                        .child(sample(
                            ExoGlass::Sheet,
                            24.0,
                            360.0,
                            190.0,
                            words("Sheet", "Muted detail line on the sheet glass"),
                        )),
                ),
        )
}

#[test]
#[ignore = "writes a real GPU proof PNG to EXO_PROOF_DIR when requested"]
fn render_glass_proof() {
    let out_dir = std::path::PathBuf::from(
        std::env::var("EXO_PROOF_DIR")
            .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
    );
    std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
    let name = std::env::var("EXO_PROOF_NAME").unwrap_or_else(|_| "proof-glass.png".into());
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let (w, h) = (1280u32, 560u32);
    let mut rt = Runtime::new((), view, (w as f32, h as f32), Env::new(true, 1.0));
    rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
    rt.set_glass_policy(rune::GlassPolicy::Glass);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(2.0 / 60.0);
    renderer.set_srgb_blend(rt.srgb_blend());
    renderer.set_fade_stops(rt.fade_stops());
    renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
    renderer.set_liquid_glass(rt.liquid_glass_frame());
    renderer.prepare(
        &gpu.device,
        &gpu.queue,
        &mut rt.text.atlas,
        &rt.instances,
        (w, h),
    );
    let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    renderer.draw(&mut enc, &target.view, rt.clear_color());
    target.copy(&mut enc);
    gpu.queue.submit([enc.finish()]);
    let pixels = target.read(&gpu.device);
    image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
        .expect("save proof png");
}
