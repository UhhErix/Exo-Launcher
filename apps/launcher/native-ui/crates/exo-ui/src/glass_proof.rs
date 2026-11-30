use exo_kit::proof::{Proof, settle};
use exo_kit::{BG, Ground, Material, material};
use rune::{Color, Cx, El, el};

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
                        .fill(BG),
                )
                .child(
                    el().absolute(tile_w * 0.5, 0.0)
                        .size(1.0, tile_h)
                        .fill(Color::WHITE),
                )
                .child(
                    el().absolute(tile_w * 0.5 + 1.0, 0.0)
                        .size(2.0, tile_h)
                        .fill(BG),
                )
                .child(
                    el().absolute(tile_w * 0.14, tile_h * 0.70)
                        .size(tile_w * 0.72, 6.0)
                        .fill(BG),
                );
            root = root.child(tile);
        }
    }
    root
}

#[derive(Clone, Copy)]
struct MaterialScene {
    w: f32,
    h: f32,
    rect: [f32; 4],
    material: Material,
    ground: Ground,
    white: bool,
}

fn material_view(s: &MaterialScene, _: &mut Cx<MaterialScene>) -> El {
    let backdrop = if s.white {
        el().size(s.w, s.h).fill(Color::WHITE)
    } else {
        bright_album_backdrop(s.w, s.h)
    };
    let panel = el()
        .absolute(s.rect[0], s.rect[1])
        .size(s.rect[2], s.rect[3]);
    el().size(s.w, s.h)
        .fill(BG)
        .child(backdrop)
        .child(material(panel, s.material, s.ground))
}

#[derive(Debug, Clone, Copy)]
struct InteriorStats {
    exact_black: usize,
    isolated_black: usize,
    alpha_lt_255: usize,
    center_rgb: [u8; 3],
}

fn measure_interior(pixels: &[u8], img_w: u32, rect: [u32; 4], inset: u32) -> InteriorStats {
    let x0 = rect[0] + inset;
    let y0 = rect[1] + inset;
    let x1 = (rect[0] + rect[2]).saturating_sub(inset);
    let y1 = (rect[1] + rect[3]).saturating_sub(inset);
    let mut exact_black = 0usize;
    let mut isolated_black = 0usize;
    let mut alpha_lt_255 = 0usize;

    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * img_w + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let black = |p: [u8; 4]| p[0] == 0 && p[1] == 0 && p[2] == 0;

    for y in y0..y1 {
        for x in x0..x1 {
            let p = px(x, y);
            if p[3] < 255 {
                alpha_lt_255 += 1;
            }
            if !black(p) {
                continue;
            }
            exact_black += 1;
            if x > x0 && x + 1 < x1 && y > y0 && y + 1 < y1 {
                let nb_max = [px(x - 1, y), px(x + 1, y), px(x, y - 1), px(x, y + 1)]
                    .into_iter()
                    .flat_map(|n| [n[0], n[1], n[2]])
                    .max()
                    .unwrap_or(0);
                if nb_max >= 6 {
                    isolated_black += 1;
                }
            }
        }
    }
    let mid = px(rect[0] + rect[2] / 2, rect[1] + rect[3] / 2);
    InteriorStats {
        exact_black,
        isolated_black,
        alpha_lt_255,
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
fn materials_draw_clean_interiors_over_bright_art_and_keep_white_words_legible() {
    let mut proof = Proof::new();
    let cases = [
        (
            Material::Smoke,
            Ground::Void,
            [510.0, 290.0, 420.0, 320.0],
            24u32,
        ),
        (
            Material::Dialog,
            Ground::Void,
            [470.0, 300.0, 500.0, 260.0],
            24,
        ),
        (
            Material::Raised,
            Ground::Void,
            [420.0, 200.0, 600.0, 420.0],
            24,
        ),
        (
            Material::Bar,
            Ground::Void,
            [130.0, 428.0, 1180.0, 36.0],
            10,
        ),
        (
            Material::Control,
            Ground::Art,
            [560.0, 428.0, 320.0, 44.0],
            10,
        ),
        (Material::Bar, Ground::Art, [130.0, 500.0, 1180.0, 36.0], 10),
        (Material::Header, Ground::Art, [0.0, 0.0, 1440.0, 124.0], 10),
    ];
    for (m, g, rect, inset) in cases {
        let scene = MaterialScene {
            w: 1440.0,
            h: 900.0,
            rect,
            material: m,
            ground: g,
            white: false,
        };
        let mut rt = Proof::runtime(scene, material_view, (1440.0, 900.0), 1.0);
        settle(&mut rt);
        let px = proof.render(&mut rt, (1440, 900));
        let stats = measure_interior(&px, 1440, rect.map(|v| v as u32), inset);
        assert_eq!(stats.exact_black, 0, "{m:?} black interior: {stats:?}");
        assert_eq!(
            stats.alpha_lt_255, 0,
            "{m:?} transparent interior: {stats:?}"
        );
        assert_eq!(stats.isolated_black, 0, "{m:?} black specks: {stats:?}");
    }
    for m in [
        Material::Smoke,
        Material::Dialog,
        Material::Header,
        Material::Control,
        Material::Bar,
    ] {
        let scene = MaterialScene {
            w: 400.0,
            h: 240.0,
            rect: [40.0, 40.0, 320.0, 160.0],
            material: m,
            ground: Ground::Art,
            white: true,
        };
        let mut rt = Proof::runtime(scene, material_view, (400.0, 240.0), 1.0);
        settle(&mut rt);
        let px = proof.render(&mut rt, (400, 240));
        let stats = measure_interior(&px, 400, [40, 40, 320, 160], 24);
        let cr = white_text_contrast(stats.center_rgb);
        assert!(
            cr >= 4.5,
            "{m:?}: white words over a white backdrop read {cr:.2}:1 (bg {:?})",
            stats.center_rgb
        );
    }
}

#[test]
#[ignore = "writes material proof PNGs to EXO_PROOF_DIR"]
fn render_material_proof() {
    let dir = exo_kit::proof::out_dir("exo-proofs-stage");
    let mut proof = Proof::new();
    for (name, m, g) in [
        ("material-smoke", Material::Smoke, Ground::Void),
        ("material-control-on-art", Material::Control, Ground::Art),
        ("material-bar", Material::Bar, Ground::Void),
    ] {
        let scene = MaterialScene {
            w: 1440.0,
            h: 900.0,
            rect: [470.0, 300.0, 500.0, 260.0],
            material: m,
            ground: g,
            white: false,
        };
        let mut rt = Proof::runtime(scene, material_view, (1440.0, 900.0), 1.0);
        settle(&mut rt);
        proof.save(&mut rt, (1440, 900), &dir.join(format!("{name}.png")));
    }
}
