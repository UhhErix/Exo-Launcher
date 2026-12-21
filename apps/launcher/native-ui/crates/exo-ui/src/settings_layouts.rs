use crate::layouts::LibraryLayout;
use crate::settings_shell::Group;
use crate::state::AppState;
use exo_kit::{
    BG, FG, SPACE_4, SPACE_8, SPACE_12, SPACE_16, TRANSPARENT, fg_secondary, hairline_strong,
    placeholder_fill, type_detail, type_label, type_row_title,
};
use rune::{Cursor, El, Image, Shadow, SurfaceFit, col, el, row, text};

const TILE_W: f32 = 256.0;
const TILE_H: f32 = 144.0;
const TILE_RADIUS: f32 = 14.0;

fn bar(x: f32, y: f32, w: f32, h: f32, alpha: f32) -> El {
    el().absolute(x, y)
        .size(w, h)
        .radius(h * 0.5)
        .fill(FG.alpha(alpha))
}

fn picture(image: Option<&Image>, w: f32, h: f32) -> El {
    match image {
        Some(img) => el().size(w, h).pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => el().size(w, h).fill(FG.alpha(0.1)),
    }
}

fn stage_sketch(hero: Option<&Image>) -> El {
    let dock = el()
        .absolute(52.0, 108.0)
        .size(152.0, 26.0)
        .radius(8.0)
        .fill(BG.alpha(0.6))
        .children((0..8).map(|i| {
            el().absolute(10.0 + i as f32 * 17.0, 5.0)
                .size(11.0, 16.0)
                .radius(2.0)
                .fill(FG.alpha(if i == 1 { 0.95 } else { 0.4 }))
        }));
    el().size(TILE_W, TILE_H)
        .fill(BG)
        .child(picture(hero, TILE_W, TILE_H).absolute(0.0, 0.0))
        .child(
            el().absolute(0.0, 0.0)
                .size(TILE_W, TILE_H)
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [(0.0, BG.alpha(0.8)), (0.6, TRANSPARENT)],
                ),
        )
        .child(bar(16.0, 62.0, 96.0, 9.0, 0.95))
        .child(bar(16.0, 80.0, 42.0, 13.0, 1.0))
        .child(dock)
}

fn album_sketch(cover: Option<&Image>) -> El {
    el().size(TILE_W, TILE_H)
        .fill(placeholder_fill())
        .box_shadow(Shadow {
            spread: 1.0,
            color: hairline_strong(),
            inset: true,
            ..Shadow::default()
        })
        .child(
            picture(cover, 76.0, 114.0)
                .absolute(20.0, 15.0)
                .radius(6.0)
                .clip_rounded(6.0),
        )
        .child(bar(114.0, 20.0, 92.0, 9.0, 0.95))
        .child(bar(114.0, 38.0, 42.0, 13.0, 1.0))
        .children((0..5).map(|i| {
            bar(
                114.0,
                66.0 + i as f32 * 13.0,
                122.0,
                6.0,
                if i == 1 { 0.5 } else { 0.16 },
            )
        }))
}

fn tile(
    key: String,
    name: &str,
    note: &str,
    chosen: bool,
    sketch: El,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let frame = el()
        .size(TILE_W, TILE_H)
        .radius(TILE_RADIUS)
        .clip_rounded(TILE_RADIUS)
        .child(sketch.inert().a11y_hidden());
    let tile = col()
        .key(key)
        .role("button")
        .label(if chosen {
            format!("{name}, selected. {note}")
        } else {
            format!("{name}. {note}")
        })
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w(TILE_W)
        .radius(TILE_RADIUS)
        .gap(SPACE_4)
        .child(exo_kit::art_selection(frame, chosen).mb(SPACE_4))
        .child(
            row()
                .gap(SPACE_8)
                .center_y()
                .child(
                    text(name.to_owned())
                        .font(type_row_title())
                        .color(if chosen { FG } else { fg_secondary() }),
                )
                .children(chosen.then(|| exo_kit::icon_check(14.0, FG))),
        )
        .child(
            text(note.to_owned())
                .font(type_detail())
                .color(fg_secondary())
                .w(TILE_W)
                .wrap(),
        )
        .on_press(on_press)
        .press_on_return();
    exo_kit::focus_rings_at(tile, TILE_RADIUS, 2.0)
}

fn screen(name: &str, per_row: usize, tiles: Vec<El>) -> El {
    let mut rows = Vec::new();
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        rows.push(
            row()
                .w_full()
                .gap(SPACE_16)
                .items_start()
                .children(tiles.by_ref().take(per_row)),
        );
    }
    col()
        .w_full()
        .gap(SPACE_12)
        .child(
            text(name.to_owned())
                .font(type_label())
                .color(fg_secondary()),
        )
        .child(col().w_full().gap(SPACE_16).children(rows))
}

pub(crate) fn section(s: &AppState) -> Group {
    let snap = s.library_snapshot();
    let game = crate::typecast::featured(s, &snap);
    let ready = |img: &Image| img.is_ready() && img.error().is_none();
    let hero = game
        .and_then(|g| s.hero_image_sized(g, 192.0, 1.0))
        .filter(ready);
    let cover = game
        .and_then(|g| s.cover_image_sized(g, 192.0, 1.0))
        .filter(ready);
    let (window_w, _) = crate::library::viewport(s);
    let per_row = if window_w >= 1260.0 { 2 } else { 1 };
    let current = s.library_layout();
    let library = LibraryLayout::ALL
        .into_iter()
        .map(|layout| {
            let sketch = match layout {
                LibraryLayout::Stage => stage_sketch(hero.as_ref().or(cover.as_ref())),
                LibraryLayout::Album => album_sketch(cover.as_ref()),
            };
            tile(
                format!("set-layout-library-{}", layout.id()),
                layout.label(),
                layout.note(),
                layout == current,
                sketch,
                move |s: &mut AppState| s.set_library_layout(layout),
            )
        })
        .collect();
    Group::card(
        "Layout",
        None,
        col()
            .w_full()
            .py(SPACE_8)
            .gap(SPACE_16)
            .child(screen("Home", per_row, library)),
    )
}
