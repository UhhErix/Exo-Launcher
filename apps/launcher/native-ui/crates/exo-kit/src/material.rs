use crate::tokens::{
    BG, FG, MOTION_ART_FADE, MOTION_OUT, RADIUS_FLOAT, RADIUS_PILL, RADIUS_RAISED, RADIUS_TOOLTIP,
    TOOLTIP_H, bar_fill, bar_still, control_fill, control_fill_raised, control_hover,
    control_pressed, fg_tertiary, hairline, header_glass_tint, header_still, on_art_fill,
    on_art_hover, on_art_pressed, on_art_still, quiet_on_glass, raised, shadow_contact,
    shadow_deep, smoke_still, smoke_tint, tooltip_fill, top_highlight, type_tooltip,
};
use rune::{
    Color, El, GlassPolicy, HelpLook, LiquidGlass, Pixels, Shadow, SpringPair, SurfaceFit,
    Transition, el,
};

pub const EXO_GLASS_POLICY: GlassPolicy = GlassPolicy::Glass;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Void,
    Raised,
    Art,
    Glass,
}

impl Ground {
    pub const fn from_media(over_art: bool) -> Self {
        if over_art { Self::Art } else { Self::Void }
    }

    pub const fn is_art(self) -> bool {
        matches!(self, Self::Art)
    }

    pub fn control_fill(self) -> Color {
        match self {
            Self::Void => control_fill(),
            Self::Raised => control_fill_raised(),
            Self::Art => on_art_fill(),
            Self::Glass => quiet_on_glass(),
        }
    }

    pub fn control_hover(self) -> Color {
        match self {
            Self::Art => on_art_hover(),
            Self::Glass => FG.alpha(0.05),
            _ => control_hover(),
        }
    }

    pub fn control_pressed(self) -> Color {
        match self {
            Self::Art => on_art_pressed(),
            Self::Glass => FG.alpha(0.09),
            _ => control_pressed(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Smoke,
    Tooltip,
    Dialog,
    Raised,
    Control,
    Bar,
    Header,
}

impl Material {
    pub const fn radius(self) -> f32 {
        match self {
            Self::Smoke => RADIUS_FLOAT,
            Self::Tooltip => RADIUS_TOOLTIP,
            Self::Dialog | Self::Raised => RADIUS_RAISED,
            Self::Control | Self::Bar => RADIUS_PILL,
            Self::Header => 0.0,
        }
    }

    pub const fn floats(self) -> bool {
        matches!(self, Self::Smoke | Self::Tooltip | Self::Dialog)
    }

    pub fn glass(self, ground: Ground) -> Option<LiquidGlass> {
        let (blur, saturation, tint, still) = match self {
            Self::Smoke | Self::Tooltip => (50.0, 1.7, smoke_tint(), smoke_still()),
            Self::Dialog if ground.is_art() => (50.0, 1.7, smoke_tint(), smoke_still()),
            Self::Bar if ground.is_art() => (30.0, 1.4, bar_fill(), bar_still()),
            Self::Header => (40.0, 1.5, header_glass_tint(), header_still()),
            Self::Control if ground.is_art() => (30.0, 1.0, on_art_fill(), on_art_still()),
            Self::Dialog | Self::Bar | Self::Control | Self::Raised => return None,
        };
        Some(
            LiquidGlass::control()
                .frost(blur)
                .brightness(1.0)
                .contrast(1.0)
                .saturation(saturation)
                .tint(tint)
                .rim(0.0, 0.0, 0.0)
                .inner_shadow(0.0, 0.0, 0.0, Color::TRANSPARENT)
                .sheen(0.0, 0.0)
                .refraction(0.0)
                .dispersion(0.0)
                .specular(0.0, 0.0)
                .cursor_light(false)
                .shadow(false)
                .still(still),
        )
    }
}

fn inset_highlight(color: Color) -> Shadow {
    Shadow {
        y: 1.0,
        color,
        inset: true,
        ..Shadow::default()
    }
}

pub fn material(node: El, m: Material, ground: Ground) -> El {
    let r = m.radius();
    let shaped = node.radius(r);
    match m {
        Material::Smoke | Material::Tooltip | Material::Dialog => {
            let shaped = match m.glass(ground) {
                Some(glass) => shaped.clip_rounded(r).liquid_glass(glass),
                None => shaped.clip_rounded(r).fill(smoke_still()),
            };
            shaped
                .shadow(24.0, 60.0, shadow_deep())
                .shadow(2.0, 8.0, shadow_contact())
                .box_shadow(inset_highlight(top_highlight()))
        }
        Material::Raised => shaped
            .clip_rounded(r)
            .fill(raised())
            .shadow(40.0, 120.0, Color::BLACK.alpha(0.7))
            .box_shadow(inset_highlight(FG.alpha(0.06))),
        Material::Control => match m.glass(ground) {
            Some(glass) => shaped.liquid_glass(glass),
            None => shaped.fill(ground.control_fill()),
        },
        Material::Bar => match m.glass(ground) {
            Some(glass) => shaped.liquid_glass(glass),
            None => shaped.fill(bar_still()),
        },
        Material::Header => {
            shaped.liquid_glass(m.glass(ground).unwrap_or_else(LiquidGlass::identity))
        }
    }
}

pub fn smoke(node: El) -> El {
    material(node, Material::Smoke, Ground::Void)
}

pub fn raised_sheet(node: El) -> El {
    material(node, Material::Raised, Ground::Void)
}

pub fn header_glass(node: El, scrolled: bool) -> El {
    if !scrolled {
        return node;
    }
    material(node, Material::Header, Ground::Art).child(
        el().pin(Some(0.0), None, Some(0.0), Some(0.0))
            .h(1.0)
            .fill(hairline())
            .a11y_hidden(),
    )
}

pub fn help_look() -> HelpLook {
    HelpLook::system(true)
        .fill(tooltip_fill())
        .ink(FG)
        .ring(0.0, Color::TRANSPARENT)
        .radius(RADIUS_TOOLTIP)
        .padding(11.0, (TOOLTIP_H - 16.0) * 0.5)
        .font(type_tooltip().lh(16.0))
        .gap(6.0)
        .delay(0.45)
        .skip_delay(0.4)
        .on_focus(true)
        .fade(0.16, 0.10, 0.97)
        .shadows([
            Shadow {
                y: 12.0,
                blur: 30.0,
                color: shadow_deep(),
                ..Shadow::default()
            },
            Shadow {
                y: 2.0,
                blur: 8.0,
                color: shadow_contact(),
                ..Shadow::default()
            },
        ])
        .keycaps(
            Color::TRANSPARENT,
            fg_tertiary(),
            rune::TextStyle {
                weight: 500.0,
                ..type_tooltip()
            },
            false,
        )
        .keycap_shape(16.0, 0.0, 0.0, 6.0, 12.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HeroHeight {
    Fraction(f32),
    Points(f32),
}

pub struct Ambient<'a> {
    key: String,
    art: Option<&'a Pixels>,
    hero: HeroHeight,
    focus: (f32, f32),
    fade_from: f32,
    left_shade: f32,
    bottom_shade: f32,
    dim: f32,
}

impl<'a> Ambient<'a> {
    pub fn new(key: impl Into<String>, art: Option<&'a Pixels>) -> Self {
        Self {
            key: key.into(),
            art,
            hero: HeroHeight::Fraction(0.86),
            focus: (0.5, 0.28),
            fade_from: 0.5,
            left_shade: 0.55,
            bottom_shade: 0.0,
            dim: 0.0,
        }
    }

    pub fn dim(mut self, alpha: f32) -> Self {
        self.dim = alpha.clamp(0.0, 1.0);
        self
    }

    pub fn hero(mut self, hero: HeroHeight) -> Self {
        self.hero = hero;
        self
    }

    pub fn focus(mut self, x: f32, y: f32) -> Self {
        self.focus = (x, y);
        self
    }

    pub fn fade_from(mut self, fraction: f32) -> Self {
        self.fade_from = fraction.clamp(0.0, 1.0);
        self
    }

    pub fn left_shade(mut self, alpha: f32) -> Self {
        self.left_shade = alpha.clamp(0.0, 1.0);
        self
    }

    pub fn bottom_shade(mut self, alpha: f32) -> Self {
        self.bottom_shade = alpha.clamp(0.0, 1.0);
        self
    }

    pub fn build(self, page_h: f32) -> El {
        let full = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
        let mut root = full()
            .key("ambient")
            .inert()
            .a11y_hidden()
            .fill(BG)
            .dissolve();
        let Some(art) = self.art else {
            return root;
        };
        let hero_h = match self.hero {
            HeroHeight::Fraction(f) => (page_h * f).max(1.0),
            HeroHeight::Points(p) => p,
        };
        let haze = full().clip_rounded(0.0).cache().child(
            el().pin(Some(-120.0), Some(-120.0), Some(-120.0), Some(-120.0))
                .pixels_fit(art, SurfaceFit::Fill)
                .saturate(1.35)
                .blur(70.0),
        );
        let darken = full().fill(Color::BLACK.alpha(0.64));
        let sharp = el()
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(hero_h)
            .clip_fade_linear(0.0, 0.0, 0.0, hero_h * (1.0 - self.fade_from))
            .child(
                el().w_full()
                    .h_full()
                    .pixels_fit(art, SurfaceFit::Fill)
                    .surface_anchor_fraction(self.focus.0, self.focus.1),
            );
        let shade_left = full().linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0.0, BG.alpha(self.left_shade)), (0.55, BG.alpha(0.0))],
        );
        let shade_top = el()
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h((page_h * 0.18).max(60.0))
            .gradient(BG.alpha(0.40), BG.alpha(0.0));
        let mut stack = full()
            .key(format!("ambient-{}", self.key))
            .transition(Transition::opacity().springs(SpringPair::new(MOTION_ART_FADE, MOTION_OUT)))
            .child(haze)
            .child(darken)
            .child(sharp)
            .child(shade_left)
            .child(shade_top);
        if self.dim > 0.0 {
            stack = stack.child(full().fill(BG.alpha(self.dim)));
        }
        if self.bottom_shade > 0.0 {
            stack = stack.child(
                el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .h(page_h * 0.45)
                    .gradient(BG.alpha(0.0), BG.alpha(self.bottom_shade)),
            );
        }
        root = root.child(stack);
        root
    }
}

pub fn ambient(key: impl Into<String>, art: Option<&Pixels>, page_h: f32) -> El {
    Ambient::new(key, art).build(page_h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::KIND_LIQUID_GLASS;
    use rune::{Cx, Env, GlassTier, Runtime, row};

    const FLAG_CURSOR_LIGHT: u32 = 8;

    fn probe(m: &(Material, Ground), _: &mut Cx<(Material, Ground)>) -> El {
        row().w_full().h_full().fill(BG).child(material(
            el().key("probe").size(200.0, 120.0).hit(),
            m.0,
            m.1,
        ))
    }

    #[test]
    fn no_material_carries_liquid_glass_optics() {
        for (m, g) in [
            (Material::Smoke, Ground::Void),
            (Material::Tooltip, Ground::Void),
            (Material::Dialog, Ground::Art),
            (Material::Control, Ground::Art),
            (Material::Bar, Ground::Art),
            (Material::Header, Ground::Art),
        ] {
            let glass = m.glass(g).expect("blurred material");
            assert!(!glass.is_interactive(), "{m:?}");
            let mut rt = Runtime::new((m, g), probe, (400.0, 200.0), Env::new(true, 1.0));
            rt.set_glass_policy(EXO_GLASS_POLICY);
            rt.frame(0.0);
            rt.pointer_move(60.0, 40.0);
            rt.frame(1.0 / 60.0);
            let frame = rt.liquid_glass_frame();
            assert_eq!(frame.shapes.len(), 1, "{m:?}");
            let sh = frame.shapes[0];
            assert_eq!(
                sh.bend[0..3],
                [sh.bend[0], 0.0, 0.0],
                "{m:?}: no refraction or dispersion"
            );
            assert_eq!(sh.rim[0..3], [0.0, 0.0, 0.0], "{m:?}: no rim");
            assert_eq!(sh.rim_c[3], 0.0, "{m:?}: no specular");
            assert_eq!(sh.inner[3], 0.0, "{m:?}: no sheen");
            assert_eq!(sh.extra[0], 0.0, "{m:?}: no glass drop shadow");
            assert_eq!((sh.light[1].round() as u32) & FLAG_CURSOR_LIGHT, 0, "{m:?}");
        }
    }

    #[test]
    fn smoke_is_the_floating_recipe() {
        let glass = Material::Smoke.glass(Ground::Void).expect("smoke");
        let mut rt = Runtime::new(
            (Material::Smoke, Ground::Void),
            probe,
            (400.0, 200.0),
            Env::new(true, 1.0),
        );
        rt.set_glass_policy(EXO_GLASS_POLICY);
        rt.frame(0.0);
        let sh = rt.liquid_glass_frame().shapes[0];
        assert_eq!(sh.tone[0], 1.0, "no darkening beyond the tint");
        assert!((sh.tone[2] - 1.7).abs() < 1e-6, "saturation 1.7");
        assert!((sh.tone[3] - 50.0).abs() < 1e-3, "blur 50");
        assert!((sh.tint[3] - 0.70).abs() < 1e-3, "tint alpha 0.70");
        assert_ne!(glass, LiquidGlass::identity());
        assert_eq!(Material::Smoke.radius(), 16.0);
        assert_eq!(Material::Tooltip.radius(), 10.0);
        assert_eq!(Material::Dialog.radius(), 22.0);
    }

    #[test]
    fn only_floating_layers_blur_over_plain_black() {
        for (m, g) in [
            (Material::Control, Ground::Void),
            (Material::Control, Ground::Raised),
            (Material::Raised, Ground::Void),
            (Material::Bar, Ground::Void),
            (Material::Dialog, Ground::Void),
        ] {
            let mut rt = Runtime::new((m, g), probe, (400.0, 200.0), Env::new(true, 1.0));
            rt.set_glass_policy(EXO_GLASS_POLICY);
            rt.frame(0.0);
            let draws = rt
                .instances
                .iter()
                .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
                .count();
            assert_eq!(draws, 0, "{m:?} on {g:?} must not blur");
        }
    }

    #[test]
    fn contrast_themes_fall_back_to_solid_fills() {
        let mut rt = Runtime::new(
            (Material::Smoke, Ground::Void),
            probe,
            (400.0, 200.0),
            Env::new(true, 1.0),
        );
        rt.set_glass_policy(EXO_GLASS_POLICY);
        rt.set_glass_tier_override(Some(GlassTier::Solid));
        rt.frame(0.0);
        assert!(rt.liquid_glass_frame().shapes.is_empty());
    }
}
