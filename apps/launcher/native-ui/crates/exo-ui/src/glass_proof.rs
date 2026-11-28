use exo_kit::{
    BG, EXO_GLASS_POLICY, EXO_MAX_BACKDROP_BLURS, ExoGlass, FG, RADIUS_CARD, RADIUS_PILL,
    RADIUS_SHEET, apply_glass, exo_glass, fg_muted, scrim_fill, type_body, type_control,
    type_small,
};
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Color, Cx, El, Env, LiquidGlass, Pixels, Runtime, col, el, row, text};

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

fn bright_album_backdrop(w: f32, h: f32) -> El {
    let palette = [
        Color::WHITE,
        exo_kit::hex(0xff2d55, 1.0),
        exo_kit::hex(0xffcc00, 1.0),
        exo_kit::hex(0x00ff88, 1.0),
        exo_kit::hex(0x00d4ff, 1.0),
        exo_kit::hex(0x3a6cff, 1.0),
        exo_kit::hex(0xc44dff, 1.0),
        exo_kit::hex(0xff6b00, 1.0),
        exo_kit::hex(0xff44cc, 1.0),
        exo_kit::hex(0x22eeff, 1.0),
        exo_kit::hex(0xffee33, 1.0),
        exo_kit::hex(0xff4444, 1.0),
        exo_kit::hex(0x44ee66, 1.0),
        exo_kit::hex(0x6688ff, 1.0),
        exo_kit::hex(0xff9966, 1.0),
        exo_kit::hex(0xf5f5f7, 1.0),
    ];
    let cols = 8usize;
    let rows_n = 5usize;
    let tile_w = w / cols as f32;
    let tile_h = h / rows_n as f32;
    let mut root = el().size(w, h).fill(exo_kit::hex(0xe8e8ed, 1.0));
    for r in 0..rows_n {
        for c in 0..cols {
            let idx = r * cols + c;
            let base = palette[idx % palette.len()];
            let accent = palette[(idx * 5 + 3) % palette.len()];
            let x = c as f32 * tile_w;
            let y = r as f32 * tile_h;
            let tile = el()
                .absolute(x, y)
                .size(tile_w, tile_h)
                .fill(base)
                .child(
                    el().absolute(12.0, 12.0)
                        .size(tile_w * 0.44, tile_h * 0.44)
                        .radius(24.0)
                        .fill(Color::WHITE),
                )
                .child(
                    el().absolute(tile_w * 0.42, tile_h * 0.36)
                        .size(tile_w * 0.46, tile_h * 0.46)
                        .radius(8.0)
                        .fill(accent),
                )
                .child(
                    el().absolute(0.0, tile_h * 0.25)
                        .size(tile_w, 2.0)
                        .fill(Color::WHITE),
                )
                .child(
                    el().absolute(0.0, tile_h * 0.25 + 2.0)
                        .size(tile_w, 2.0)
                        .fill(Color::BLACK),
                )
                .child(
                    el().absolute(tile_w * 0.5, 0.0)
                        .size(1.0, tile_h)
                        .fill(Color::WHITE),
                )
                .child(
                    el().absolute(tile_w * 0.5 + 1.0, 0.0)
                        .size(2.0, tile_h)
                        .fill(Color::BLACK),
                )
                .child(
                    el().absolute(tile_w * 0.14, tile_h * 0.70)
                        .size(tile_w * 0.72, 6.0)
                        .fill(Color::BLACK),
                );
            root = root.child(tile);
        }
    }
    root
}

#[derive(Clone)]
enum BackdropSource {
    BrightSynthetic,
    SolidWhite,
    Image(Pixels),
}

#[derive(Clone)]
struct SingleGlassScene {
    w: f32,
    h: f32,
    rect: [f32; 4],
    radius: f32,
    continuous: bool,
    scrim: bool,
    glass: LiquidGlass,
    backdrop: BackdropSource,
}

fn single_glass_view(s: &SingleGlassScene, _: &mut Cx<SingleGlassScene>) -> El {
    let mut panel = el()
        .absolute(s.rect[0], s.rect[1])
        .size(s.rect[2], s.rect[3])
        .radius(s.radius)
        .liquid_glass(s.glass);
    if s.continuous {
        panel = panel.continuous_corners().clip_rounded(s.radius);
    }
    let bg = match &s.backdrop {
        BackdropSource::BrightSynthetic => bright_album_backdrop(s.w, s.h),
        BackdropSource::SolidWhite => el().size(s.w, s.h).fill(Color::WHITE),
        BackdropSource::Image(px) => el().size(s.w, s.h).pixels(px),
    };
    let mut root = el().size(s.w, s.h).child(bg);
    if s.scrim {
        root = root.child(el().absolute(0.0, 0.0).size(s.w, s.h).fill(scrim_fill()));
    }
    root.child(panel)
}

fn tiers_scene_view(_: &(), _: &mut Cx<()>) -> El {
    el().size(1440.0, 900.0)
        .child(bright_album_backdrop(1440.0, 900.0))
        .child(apply_glass(
            el().absolute(130.0, 32.0)
                .size(1180.0, 44.0)
                .radius(RADIUS_PILL),
            ExoGlass::Bar,
        ))
        .child(apply_glass(
            el().absolute(60.0, 112.0)
                .size(340.0, 260.0)
                .radius(RADIUS_CARD)
                .continuous_corners()
                .clip_rounded(RADIUS_CARD),
            ExoGlass::Menu,
        ))
        .child(apply_glass(
            el().absolute(440.0, 112.0)
                .size(940.0, 720.0)
                .radius(RADIUS_SHEET)
                .continuous_corners()
                .clip_rounded(RADIUS_SHEET),
            ExoGlass::Sheet,
        ))
}

fn render_runtime_rgba<S: 'static>(
    gpu: &Gpu,
    renderer: &mut Renderer,
    rt: &mut Runtime<S>,
    w: u32,
    h: u32,
) -> Vec<u8> {
    rt.set_max_backdrop_blurs(EXO_MAX_BACKDROP_BLURS);
    rt.set_glass_policy(EXO_GLASS_POLICY);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(2.0 / 60.0);
    renderer.set_srgb_blend(rt.srgb_blend());
    renderer.set_fade_stops(rt.fade_stops());
    renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
    renderer.set_liquid_glass(rt.liquid_glass_frame());
    renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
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
    target.read(&gpu.device)
}

#[derive(Debug, Clone, Copy)]
struct InteriorStats {
    exact_black: usize,
    isolated_black: usize,
    alpha_lt_255: usize,
    rgb_13_11_12: usize,
    dark_outliers: usize,
    max_laplacian: u8,
    median_luma: u8,
    min_rgb: [u8; 3],
    center_rgb: [u8; 3],
}

fn measure_interior(pixels: &[u8], img_w: u32, rect: [u32; 4], inset: u32) -> InteriorStats {
    let x0 = rect[0] + inset;
    let y0 = rect[1] + inset;
    let x1 = (rect[0] + rect[2]).saturating_sub(inset);
    let y1 = (rect[1] + rect[3]).saturating_sub(inset);
    let mut lumas = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
    let mut exact_black = 0usize;
    let mut isolated_black = 0usize;
    let mut alpha_lt_255 = 0usize;
    let mut rgb_13_11_12 = 0usize;
    let mut min_rgb = [255u8; 3];
    let mut max_laplacian = 0u8;

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * img_w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    for y in y0..y1 {
        for x in x0..x1 {
            let p = px(x, y);
            let lum =
                (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32).round() as u8;
            lumas.push(lum);
            for ch in 0..3 {
                min_rgb[ch] = min_rgb[ch].min(p[ch]);
            }
            if p[3] < 255 {
                alpha_lt_255 += 1;
            }
            if p[0] == 13 && p[1] == 11 && p[2] == 12 {
                rgb_13_11_12 += 1;
            }
            if x > x0 && x + 1 < x1 && y > y0 && y + 1 < y1 {
                let n0 = px(x - 1, y);
                let n1 = px(x + 1, y);
                let n2 = px(x, y - 1);
                let n3 = px(x, y + 1);
                for ch in 0..3 {
                    let avg =
                        (n0[ch] as i32 + n1[ch] as i32 + n2[ch] as i32 + n3[ch] as i32 + 2) / 4;
                    let diff = (p[ch] as i32 - avg).unsigned_abs() as u8;
                    max_laplacian = max_laplacian.max(diff);
                }
                if p[0] == 0 && p[1] == 0 && p[2] == 0 {
                    let nb_max = [n0, n1, n2, n3]
                        .into_iter()
                        .flat_map(|n| [n[0], n[1], n[2]])
                        .max()
                        .unwrap_or(0);
                    if nb_max >= 6 {
                        isolated_black += 1;
                    }
                }
            }
            if p[0] == 0 && p[1] == 0 && p[2] == 0 {
                exact_black += 1;
            }
        }
    }
    lumas.sort_unstable();
    let median_luma = lumas.get(lumas.len() / 2).copied().unwrap_or(0);
    let low_thresh = (median_luma / 4).max(2);
    let dark_outliers = lumas.iter().filter(|&&l| l < low_thresh).count();
    let mid = px(rect[0] + rect[2] / 2, rect[1] + rect[3] / 2);
    InteriorStats {
        exact_black,
        isolated_black,
        alpha_lt_255,
        rgb_13_11_12,
        dark_outliers,
        max_laplacian,
        median_luma,
        min_rgb,
        center_rgb: [mid[0], mid[1], mid[2]],
    }
}

fn srgb_u8_to_linear(v: u8) -> f32 {
    let s = v as f32 / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn white_text_contrast(bg: [u8; 3]) -> f32 {
    let l = 0.2126 * srgb_u8_to_linear(bg[0])
        + 0.7152 * srgb_u8_to_linear(bg[1])
        + 0.0722 * srgb_u8_to_linear(bg[2]);
    1.05 / (l + 0.05)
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
    let pixels = render_runtime_rgba(&gpu, &mut renderer, &mut rt, w, h);
    image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
        .expect("save proof png");
}

#[test]
fn sheet_menu_bar_have_zero_pure_black_interior_pixels_over_bright_backdrop() {
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let (w, h) = (1440u32, 900u32);

    let tiers = [
        (
            "Sheet",
            ExoGlass::Sheet,
            [170.0, 100.0, 1100.0, 700.0],
            RADIUS_SHEET,
            24u32,
        ),
        (
            "Menu",
            ExoGlass::Menu,
            [510.0, 290.0, 420.0, 320.0],
            RADIUS_CARD,
            24u32,
        ),
        (
            "Bar",
            ExoGlass::Bar,
            [130.0, 428.0, 1180.0, 44.0],
            RADIUS_PILL,
            10u32,
        ),
    ];

    for (name, tier, rect, radius, inset) in tiers {
        let scene = SingleGlassScene {
            w: w as f32,
            h: h as f32,
            rect,
            radius,
            continuous: true,
            scrim: false,
            glass: exo_glass(tier),
            backdrop: BackdropSource::BrightSynthetic,
        };
        let mut rt = Runtime::new(
            scene,
            single_glass_view,
            (w as f32, h as f32),
            Env::new(true, 1.0),
        );
        let pixels = render_runtime_rgba(&gpu, &mut renderer, &mut rt, w, h);
        let r = rect.map(|v| v as u32);
        let stats = measure_interior(&pixels, w, r, inset);
        assert_eq!(
            stats.exact_black, 0,
            "{name} over bright backdrop produced pure-black interior pixels: {stats:?}"
        );
        assert_eq!(
            stats.alpha_lt_255, 0,
            "{name} over bright backdrop produced transparent interior pixels: {stats:?}"
        );
        assert_eq!(
            stats.isolated_black, 0,
            "{name} over bright backdrop produced isolated black specks: {stats:?}"
        );
    }

    for (name, tier) in [
        ("Bar", ExoGlass::Bar),
        ("Control", ExoGlass::Control),
        ("Menu", ExoGlass::Menu),
        ("Popover", ExoGlass::Popover),
        ("Panel", ExoGlass::Panel),
        ("Sheet", ExoGlass::Sheet),
        ("Notice", ExoGlass::Notice),
        ("ClearMedia", ExoGlass::ClearMedia),
    ] {
        let scene = SingleGlassScene {
            w: 400.0,
            h: 240.0,
            rect: [40.0, 40.0, 320.0, 160.0],
            radius: 20.0,
            continuous: false,
            scrim: false,
            glass: exo_glass(tier),
            backdrop: BackdropSource::SolidWhite,
        };
        let mut rt = Runtime::new(
            scene,
            single_glass_view,
            (400.0, 240.0),
            Env::new(true, 1.0),
        );
        let pixels = render_runtime_rgba(&gpu, &mut renderer, &mut rt, 400, 240);
        let stats = measure_interior(&pixels, 400, [40, 40, 320, 160], 24);
        let cr = white_text_contrast(stats.center_rgb);
        assert!(
            cr >= 4.5,
            "{name} white text over #FFFFFF contrast {cr:.2}:1 < 4.5:1 (bg={:?})",
            stats.center_rgb
        );
    }
}

#[test]
#[ignore = "bisects liquid glass parameters and writes proof PNGs to EXO_PROOF_DIR"]
fn render_glass_bisect_and_proofs() {
    let out_dir = std::path::PathBuf::from(
        std::env::var("EXO_PROOF_DIR")
            .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
    );
    std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
    let gpu = Gpu::headless();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

    let (w, h) = (1440u32, 900u32);
    let sheet_rect = [170.0f32, 100.0, 1100.0, 700.0];
    let sheet_rect_u = sheet_rect.map(|v| v as u32);

    eprintln!("=== ALL 9 TIERS OVER BRIGHT SYNTHETIC BACKDROP ===");
    for (name, tier, rect, radius, inset) in [
        (
            "Bar",
            ExoGlass::Bar,
            [130.0, 428.0, 1180.0, 44.0],
            RADIUS_PILL,
            10u32,
        ),
        (
            "Control",
            ExoGlass::Control,
            [560.0, 428.0, 320.0, 44.0],
            RADIUS_PILL,
            10u32,
        ),
        (
            "Menu",
            ExoGlass::Menu,
            [510.0, 290.0, 420.0, 320.0],
            RADIUS_CARD,
            24u32,
        ),
        (
            "Popover",
            ExoGlass::Popover,
            [510.0, 290.0, 420.0, 320.0],
            RADIUS_CARD,
            24u32,
        ),
        ("Panel", ExoGlass::Panel, sheet_rect, 18.0, 24u32),
        ("Sheet", ExoGlass::Sheet, sheet_rect, RADIUS_SHEET, 24u32),
        ("Notice", ExoGlass::Notice, sheet_rect, 18.0, 24u32),
        (
            "ClearMedia",
            ExoGlass::ClearMedia,
            [560.0, 428.0, 320.0, 44.0],
            RADIUS_PILL,
            10u32,
        ),
        (
            "Tinted",
            ExoGlass::Tinted(exo_kit::bad()),
            [560.0, 428.0, 320.0, 44.0],
            RADIUS_PILL,
            10u32,
        ),
    ] {
        let scene = SingleGlassScene {
            w: w as f32,
            h: h as f32,
            rect,
            radius,
            continuous: true,
            scrim: false,
            glass: exo_glass(tier),
            backdrop: BackdropSource::BrightSynthetic,
        };
        let mut rt = Runtime::new(
            scene,
            single_glass_view,
            (w as f32, h as f32),
            Env::new(true, 1.0),
        );
        let pixels = render_runtime_rgba(&gpu, &mut renderer, &mut rt, w, h);
        let st = measure_interior(&pixels, w, rect.map(|v| v as u32), inset);

        let white_scene = SingleGlassScene {
            w: 400.0,
            h: 240.0,
            rect: [40.0, 40.0, 320.0, 160.0],
            radius: 20.0,
            continuous: false,
            scrim: false,
            glass: exo_glass(tier),
            backdrop: BackdropSource::SolidWhite,
        };
        let mut rt_w = Runtime::new(
            white_scene,
            single_glass_view,
            (400.0, 240.0),
            Env::new(true, 1.0),
        );
        let px_w = render_runtime_rgba(&gpu, &mut renderer, &mut rt_w, 400, 240);
        let st_w = measure_interior(&px_w, 400, [40, 40, 320, 160], 24);
        let cr = white_text_contrast(st_w.center_rgb);
        eprintln!(
            "tier={name:10} exact_black={} isolated_black={} dark_outliers={} alpha<255={} max_lap={} rgb_13_11_12={} median_luma={} min_rgb={:?} white_contrast={cr:.2}:1",
            st.exact_black,
            st.isolated_black,
            st.dark_outliers,
            st.alpha_lt_255,
            st.max_laplacian,
            st.rgb_13_11_12,
            st.median_luma,
            st.min_rgb
        );
        if name == "Sheet" {
            image::save_buffer(
                out_dir.join("sheet-bright-synthetic.png"),
                &pixels,
                w,
                h,
                image::ColorType::Rgba8,
            )
            .expect("save sheet-bright-synthetic.png");
        }
    }

    let mut rt_tiers = Runtime::new(
        (),
        tiers_scene_view,
        (w as f32, h as f32),
        Env::new(true, 1.0),
    );
    let px_tiers = render_runtime_rgba(&gpu, &mut renderer, &mut rt_tiers, w, h);
    image::save_buffer(
        out_dir.join("tiers-bright-synthetic.png"),
        &px_tiers,
        w,
        h,
        image::ColorType::Rgba8,
    )
    .expect("save tiers-bright-synthetic.png");

    const LIGHT_ANGLE: f32 = -std::f32::consts::FRAC_PI_4 * 3.0;
    let base_sheet = exo_glass(ExoGlass::Sheet);
    let prev_sheet = LiquidGlass::clear()
        .frost(26.0)
        .saturation(1.85)
        .refraction(1.3)
        .bevel(12.0)
        .dispersion(0.030)
        .rim(0.36, 0.11, 0.09)
        .sheen(0.035, 0.30)
        .specular(1.28, LIGHT_ANGLE)
        .tint(BG.alpha(0.63))
        .still(ExoGlass::Sheet.still_fill())
        .cursor_light(false)
        .shadow(false);

    let configs: [(&str, LiquidGlass); 13] = [
        ("baseline-cur", base_sheet),
        ("prev-tuning", prev_sheet),
        ("sat-1.0", base_sheet.saturation(1.0)),
        ("disp-off", base_sheet.dispersion(0.0)),
        ("refract-0", base_sheet.refraction(0.0)),
        ("bevel-0", base_sheet.bevel(0.0)),
        (
            "rim-sheen-spec-off",
            base_sheet
                .rim(0.0, 0.0, 0.0)
                .sheen(0.0, 0.0)
                .specular(0.0, 0.0),
        ),
        ("cursor-light-on", base_sheet.cursor_light(true)),
        ("shadow-off", base_sheet.shadow(false)),
        ("frost-3", base_sheet.frost(3.0)),
        ("frost-8", base_sheet.frost(8.0)),
        ("frost-26", base_sheet.frost(26.0)),
        ("frost-40", base_sheet.frost(40.0)),
    ];

    eprintln!("=== PARAMETER BISECTION OVER BRIGHT SYNTHETIC (1100x700) ===");
    for (label, glass) in configs {
        let scene = SingleGlassScene {
            w: w as f32,
            h: h as f32,
            rect: sheet_rect,
            radius: RADIUS_SHEET,
            continuous: true,
            scrim: false,
            glass,
            backdrop: BackdropSource::BrightSynthetic,
        };
        let mut rt = Runtime::new(
            scene,
            single_glass_view,
            (w as f32, h as f32),
            Env::new(true, 1.0),
        );
        let pixels = render_runtime_rgba(&gpu, &mut renderer, &mut rt, w, h);
        let st = measure_interior(&pixels, w, sheet_rect_u, 24);
        eprintln!(
            "synth {label:18}: exact_black={} isolated={} dark_outliers={} alpha<255={} max_lap={} rgb_13_11_12={} med={} min={:?}",
            st.exact_black,
            st.isolated_black,
            st.dark_outliers,
            st.alpha_lt_255,
            st.max_laplacian,
            st.rgb_13_11_12,
            st.median_luma,
            st.min_rgb
        );
    }

    let real_backdrops = [
        (
            "hero",
            r"C:\Users\Erix\AppData\Local\Temp\exo-ui-crawl\game-page\01-nba2k26-top.png",
            "sheet-hero-gpu-clean.png",
        ),
        (
            "music",
            r"C:\Users\Erix\AppData\Local\Temp\exo-ui-crawl\music\01-home.png",
            "sheet-music-gpu-clean.png",
        ),
        (
            "mproof",
            r"C:\Users\Erix\AppData\Local\Temp\exo-ui-review\music-proof\music-home-1080p.png",
            "sheet-music-proof-gpu-clean.png",
        ),
    ];

    for (tag, path, save_name) in real_backdrops {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let Ok(px_bg) = Pixels::from_png(&bytes) else {
            continue;
        };
        let (rw, rh) = (1920u32, 1080u32);
        let rrect = [400.0f32, 130.0, 1120.0, 820.0];
        let rrect_u = rrect.map(|v| v as u32);
        eprintln!("=== PARAMETER BISECTION OVER REAL {tag} (1120x820 + scrim) ===");
        for (label, glass) in configs {
            let scene = SingleGlassScene {
                w: rw as f32,
                h: rh as f32,
                rect: rrect,
                radius: RADIUS_SHEET,
                continuous: true,
                scrim: true,
                glass,
                backdrop: BackdropSource::Image(px_bg.clone()),
            };
            let mut rt = Runtime::new(
                scene,
                single_glass_view,
                (rw as f32, rh as f32),
                Env::new(true, 1.0),
            );
            let pixels = render_runtime_rgba(&gpu, &mut renderer, &mut rt, rw, rh);
            let st = measure_interior(&pixels, rw, rrect_u, 24);
            eprintln!(
                "{tag:6} {label:18}: exact_black={} isolated={} dark_outliers={} alpha<255={} max_lap={} rgb_13_11_12={} med={} min={:?}",
                st.exact_black,
                st.isolated_black,
                st.dark_outliers,
                st.alpha_lt_255,
                st.max_laplacian,
                st.rgb_13_11_12,
                st.median_luma,
                st.min_rgb
            );
            if label == "baseline-cur" {
                image::save_buffer(
                    out_dir.join(save_name),
                    &pixels,
                    rw,
                    rh,
                    image::ColorType::Rgba8,
                )
                .expect("save real clean png");
            }
        }
    }
}
