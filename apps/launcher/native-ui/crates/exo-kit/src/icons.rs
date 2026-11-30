use crate::tokens::icon_stroke;
use rune::{Color, El, Icon, Shape, canvas};
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    static WEIGHTED: RefCell<HashMap<(&'static str, u32), &'static Icon>> = RefCell::new(HashMap::new());
}

pub fn weighted(glyph: &'static Icon, size: f32) -> &'static Icon {
    const KEY: &str = "stroke-width=\"";
    let Some(at) = glyph.body.find(KEY) else {
        return glyph;
    };
    let start = at + KEY.len();
    let Some(len) = glyph.body[start..].find('"') else {
        return glyph;
    };
    let hundredths = (icon_stroke(size) * glyph.view / size.max(1.0) * 100.0).round() as u32;
    let drawn = glyph.body[start..start + len].parse::<f32>();
    if drawn.is_ok_and(|w| (w * 100.0).round() as u32 == hundredths) {
        return glyph;
    }
    WEIGHTED.with(|cell| {
        *cell
            .borrow_mut()
            .entry((glyph.name, hundredths))
            .or_insert_with(|| {
                let old = &glyph.body[start..start + len];
                let w = hundredths as f32 / 100.0;
                let body = glyph
                    .body
                    .replace(&format!("{KEY}{old}\""), &format!("{KEY}{w}\""));
                Box::leak(Box::new(Icon {
                    name: Box::leak(format!("{}@{hundredths}", glyph.name).into_boxed_str()),
                    view: glyph.view,
                    body: Box::leak(body.into_boxed_str()),
                }))
            })
    })
}

pub fn exo_mark(size: f32, color: Color) -> El {
    let slant = 1.75;
    let bar = |x: f32, y: f32, w: f32, h: f32| -> Vec<[f32; 2]> {
        vec![
            [x + slant, y],
            [x + w + slant, y],
            [x + w, y + h],
            [x, y + h],
        ]
    };
    let shape = Shape::new()
        .view_box(64.0, 64.0)
        .fill(bar(16.8, 13.0, 36.0, 9.0), color)
        .fill(bar(14.0, 27.5, 24.0, 9.0), color)
        .fill(bar(11.2, 42.0, 36.0, 9.0), color);
    canvas(shape).size(size, size)
}

pub fn exo_app_icon(size: f32) -> El {
    rune::el()
        .size(size, size)
        .radius(size * 0.3)
        .continuous_corners()
        .fill(crate::tokens::app_icon_fill())
        .center()
        .child(exo_mark(size, Color::WHITE))
}

macro_rules! glyph {
    ($name:ident, $glyph:expr, $view:expr, $body:expr) => {
        const $name: Icon = Icon {
            name: $glyph,
            view: $view,
            body: $body,
        };
    };
}

macro_rules! icon_fn {
    ($name:ident, $small:ident, $large:ident) => {
        pub fn $name(size: f32, color: Color) -> El {
            let glyph = if size <= 16.0 { &$small } else { &$large };
            icon(weighted(glyph, size), size).color(color)
        }
    };
}

#[rustfmt::skip]
mod generated;
#[cfg(test)]
#[rustfmt::skip]
mod sources;

pub use generated::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn fnv(text: &str) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for c in text.chars().filter(|c| *c != '\r') {
            h ^= c as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    #[test]
    fn native_sizes_and_filled_glyphs_are_not_reweighted() {
        for (name, small, large) in generated::GLYPHS {
            assert!(std::ptr::eq(weighted(small, 16.0), *small), "{name} 16");
            assert!(std::ptr::eq(weighted(large, 20.0), *large), "{name} 20");
            if !small.body.contains("stroke-width=") {
                assert!(std::ptr::eq(weighted(small, 12.0), *small), "{name} 12");
            }
        }
    }

    #[test]
    fn every_svg_on_disk_is_part_of_the_generated_set() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        for folder in ["", "16/"] {
            for entry in std::fs::read_dir(root.join(folder)).unwrap() {
                let file = entry.unwrap().file_name().into_string().unwrap();
                if !file.ends_with(".svg") {
                    continue;
                }
                let name = format!("{folder}{file}");
                assert!(
                    sources::SOURCES.iter().any(|(known, _, _)| *known == name),
                    "{name} is not generated; run tools/gen-icons.mjs"
                );
            }
        }
    }

    #[test]
    fn generated_rust_matches_the_svg_sources() {
        assert_eq!(
            fnv(include_str!("icons/generated.rs")),
            sources::GENERATED_FNV,
            "generated.rs was edited without running tools/gen-icons.mjs"
        );
        for (name, text, hash) in sources::SOURCES {
            assert_eq!(
                fnv(text),
                *hash,
                "source {name} changed; regenerate the icons"
            );
        }
    }

    #[test]
    fn every_icon_rasterises_at_16_and_20() {
        for (name, small, large) in generated::GLYPHS {
            for (glyph, px) in [(*small, 16u32), (*large, 20u32)] {
                let cov = rune::text::icon_coverage(glyph, px);
                let lit = cov.iter().filter(|&&a| a > 0).count();
                assert!(lit > 0, "icon {name} rendered empty coverage at {px}px");
            }
        }
    }

    #[test]
    fn every_icon_rasterises_at_the_scaled_sizes() {
        for (name, small, large) in generated::GLYPHS {
            for px in [13u32, 14, 15, 24] {
                let base = if px <= 16 { *small } else { *large };
                let cov = rune::text::icon_coverage(weighted(base, px as f32), px);
                let lit = cov.iter().filter(|&&a| a > 0).count();
                assert!(lit > 0, "icon {name} rendered empty coverage at {px}px");
            }
        }
    }
}
