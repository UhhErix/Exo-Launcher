use crate::focus::focus_rings_at;
use crate::tokens::{
    ART_RING_GAP, ART_RING_WIDTH, CONTROL_GAP, COVER_LIFT, COVER_LIFT_SCALE, COVER_RATIO, FG,
    FOCUS_RING_OFFSET, MOTION_IN, MOTION_OUT, PAGE_X, RADIUS_COVER, SHELF_GAP, TRANSPARENT,
    art_ring, cover_veil, fg_on_art, fg_on_art_faint, placeholder_fill, shadow_contact,
    shadow_cover_lifted, type_body, type_detail, type_display, type_row_title,
};
use rune::{Cursor, El, Pixels, Shadow, SurfaceFit, Tx, col, el, row, text};

pub fn art_selection(node: El, selected: bool) -> El {
    if selected {
        node.outline(ART_RING_WIDTH, ART_RING_GAP, art_ring())
    } else {
        node
    }
}

pub fn art_image(art: Option<&Pixels>, radius: f32) -> El {
    let base = el().w_full().h_full().radius(radius).clip_rounded(radius);
    match art {
        Some(px) => base.pixels_fit(px, SurfaceFit::Fill),
        None => base.fill(placeholder_fill()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lift {
    Deck,
    Grid,
}

pub struct CoverTile {
    key: String,
    title: String,
    art: El,
    width: f32,
    ratio: f32,
    selected: bool,
    lift: Lift,
    veil: bool,
    meta: Option<String>,
    play: Option<El>,
}

impl CoverTile {
    pub fn new(key: impl Into<String>, title: impl Into<String>, art: El) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            art,
            width: 150.0,
            ratio: COVER_RATIO,
            selected: false,
            lift: Lift::Grid,
            veil: true,
            meta: None,
            play: None,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn ratio(mut self, ratio: f32) -> Self {
        self.ratio = ratio;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn lift(mut self, lift: Lift) -> Self {
        self.lift = lift;
        self
    }

    pub fn veil(mut self, veil: bool) -> Self {
        self.veil = veil;
        self
    }

    pub fn meta(mut self, meta: impl Into<String>) -> Self {
        self.meta = Some(meta.into());
        self
    }

    pub fn play(mut self, play: El) -> Self {
        self.play = Some(play);
        self
    }

    pub fn build(self) -> El {
        self.assemble(|surface| surface)
    }

    pub fn on_press<S: 'static>(self, f: impl Fn(&mut S) + 'static) -> El {
        self.assemble(|surface| surface.on_press(f))
    }

    pub fn on_press_tx<S: 'static>(self, f: impl Fn(&mut S, &mut Tx) + 'static) -> El {
        self.assemble(|surface| surface.on_press_tx(f))
    }

    fn assemble(self, wire: impl FnOnce(El) -> El) -> El {
        let h = self.width * self.ratio;
        let (scale, dy, origin) = match (self.selected, self.lift) {
            (false, _) => (1.0, 0.0, (0.5, 0.5)),
            (true, Lift::Deck) => (COVER_LIFT_SCALE, -COVER_LIFT, (0.0, 1.0)),
            (true, Lift::Grid) => (1.045, 0.0, (0.5, 0.5)),
        };
        let shadow = if self.selected {
            Shadow {
                y: 18.0,
                blur: 40.0,
                color: shadow_cover_lifted(),
                ..Shadow::default()
            }
        } else {
            Shadow {
                y: 10.0,
                blur: 30.0,
                color: shadow_contact(),
                ..Shadow::default()
            }
        };
        let mut veil_layer = None;
        if self.veil {
            let caption = col()
                .pin(Some(14.0), None, Some(14.0), Some(14.0))
                .child(
                    text(self.title.clone())
                        .font(type_row_title())
                        .color(FG)
                        .w_full()
                        .wrap(),
                )
                .children(self.meta.clone().map(|m| {
                    text(m)
                        .font(type_detail())
                        .color(fg_on_art())
                        .mt(4.0)
                        .truncate()
                }))
                .children(self.play.map(|p| el().w_full().mt(12.0).child(p)));
            veil_layer = Some(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(RADIUS_COVER)
                    .clip_rounded(RADIUS_COVER)
                    .linear_gradient(
                        std::f32::consts::PI,
                        [
                            (0.0, TRANSPARENT),
                            (0.38, TRANSPARENT),
                            (0.92, cover_veil()),
                        ],
                    )
                    .group_opacity(
                        if self.selected && self.lift == Lift::Grid {
                            1.0
                        } else {
                            0.0
                        },
                        1.0,
                    )
                    .child(caption),
            );
        }
        let ring_at = if self.selected {
            ART_RING_GAP + ART_RING_WIDTH + FOCUS_RING_OFFSET
        } else {
            ART_RING_GAP
        };
        let surface = el()
            .key(self.key.clone())
            .role("button")
            .label(self.title.clone())
            .w_full()
            .h_full()
            .radius(RADIUS_COVER)
            .hit()
            .focusable(true)
            .checked(self.selected)
            .cursor(Cursor::Pointer)
            .child(self.art.w_full().h_full());
        let surface = focus_rings_at(wire(surface), RADIUS_COVER, ring_at);
        let tile = el()
            .key(format!("{}-tile", self.key))
            .role("group")
            .label(self.title)
            .size(self.width, h)
            .radius(RADIUS_COVER)
            .hover_group()
            .hover_motion(MOTION_IN, MOTION_OUT)
            .box_shadow(shadow)
            .origin(origin.0, origin.1)
            .scale(scale)
            .offset(0.0, dy)
            .motion(MOTION_IN)
            .child(surface)
            .children(veil_layer);
        art_selection(tile, self.selected)
    }
}

pub fn shelf(key: impl Into<String>, items: Vec<El>) -> El {
    row()
        .key(key)
        .w_full()
        .gap(SHELF_GAP)
        .items_end()
        .pt(14.0)
        .pr(PAGE_X)
        .children(items)
}

pub fn meta_line(parts: &[(&str, bool)]) -> El {
    let mut r = row().gap(0.0).center_y().flex_wrap();
    let mut first = true;
    for (part, strong) in parts {
        if !first {
            r = r.child(text("·").font(type_body()).color(fg_on_art_faint()).mx(9.0));
        }
        first = false;
        r = r.child(
            text(part.to_string())
                .font(if *strong {
                    rune::TextStyle {
                        weight: 600.0,
                        ..type_body()
                    }
                } else {
                    type_body()
                })
                .color(if *strong { FG } else { fg_on_art() }),
        );
    }
    r
}

pub struct AmbientHero {
    key: String,
    title: String,
    logo: Option<El>,
    meta: Option<El>,
    actions: Vec<El>,
}

impl AmbientHero {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            logo: None,
            meta: None,
            actions: Vec::new(),
        }
    }

    pub fn logo(mut self, logo: El) -> Self {
        self.logo = Some(logo);
        self
    }

    pub fn logo_pixels(self, logo: &Pixels, max_w: f32, max_h: f32) -> Self {
        let el = el()
            .w(max_w)
            .h(max_h)
            .pixels_fit(logo, SurfaceFit::Fit)
            .surface_anchor(rune::Align::Start, rune::Align::End);
        self.logo(el)
    }

    pub fn meta(mut self, meta: El) -> Self {
        self.meta = Some(meta);
        self
    }

    pub fn action(mut self, action: El) -> Self {
        self.actions.push(action);
        self
    }

    pub fn build(self) -> El {
        let head = match self.logo {
            Some(logo) => logo.label(self.title).role("heading"),
            None => text(self.title)
                .font(type_display())
                .color(FG)
                .role("heading")
                .max_w(760.0)
                .wrap(),
        };
        col()
            .key(self.key)
            .child(head)
            .children(self.meta.map(|m| el().mt(20.0).child(m)))
            .children((!self.actions.is_empty()).then(|| {
                row()
                    .mt(22.0)
                    .gap(CONTROL_GAP)
                    .center_y()
                    .children(self.actions)
            }))
    }
}

pub fn art_placeholder() -> El {
    el().w_full().h_full().fill(placeholder_fill())
}
