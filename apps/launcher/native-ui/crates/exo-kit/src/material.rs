use crate::art::{art_tone, shade_for};
use crate::tokens::{
    AMBIENT_FADE_AT_MOST, AMBIENT_FLOOR_AT, AMBIENT_GROUND_CAP, BG, FG, HEADER_BACKDROP,
    MOTION_ART_FADE, MOTION_FLIGHT, MOTION_OUT, ON_ART_BACKDROP, RADIUS_FLOAT, RADIUS_PILL,
    RADIUS_RAISED, RADIUS_TOOLTIP, SMOKE_BACKDROP, TOOLTIP_H, bar_fill, bar_still, control_fill,
    control_fill_raised, control_hover, control_pressed, fg_quiet, fg_secondary, fg_tertiary,
    header_glass_tint, header_still, on_art_fill, on_art_hover, on_art_pressed, on_art_still,
    on_art_veil, panel_highlight, panel_still, panel_tint, quiet_on_glass, raised,
    raised_highlight, shadow_contact, shadow_deep, shadow_raised, smoke_still, smoke_tint,
    top_highlight, type_tooltip,
};
use rune::color::srgb_encode;
use rune::{
    Color, El, GlassPolicy, HelpLook, LiquidGlass, Pixels, Shadow, SpringPair, SurfaceFit,
    Transition, el,
};

pub const EXO_GLASS_POLICY: GlassPolicy = GlassPolicy::Glass;

thread_local! {
    static GROUND: std::cell::Cell<Ground> = const { std::cell::Cell::new(Ground::Void) };
}

#[must_use = "the ground holds only while the scope is alive"]
pub struct GroundScope {
    previous: Ground,
}

impl GroundScope {
    pub fn enter(ground: Ground) -> Self {
        Self {
            previous: GROUND.with(|g| g.replace(ground)),
        }
    }
}

impl Drop for GroundScope {
    fn drop(&mut self) {
        GROUND.with(|g| g.set(self.previous));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Void,
    Raised,
    Art,
    Glass,
}

impl Ground {
    pub fn current() -> Self {
        GROUND.with(std::cell::Cell::get)
    }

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

    pub fn muted_ink(self) -> Color {
        match self {
            Self::Art => FG,
            Self::Glass => fg_quiet(),
            Self::Void | Self::Raised => fg_secondary(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Radius(f32),
    Pill,
    Square,
}

impl Shape {
    pub const fn radius(self) -> f32 {
        match self {
            Self::Radius(r) => r,
            Self::Pill => RADIUS_PILL,
            Self::Square => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shaped {
    pub material: Material,
    pub shape: Shape,
    pub clip: bool,
}

impl Shaped {
    pub const fn clipped(mut self) -> Self {
        self.clip = true;
        self
    }

    pub const fn clips(self) -> bool {
        self.clip
            || matches!(
                self.material,
                Material::Smoke | Material::Dialog | Material::Raised | Material::Panel
            )
    }
}

impl From<Material> for Shaped {
    fn from(material: Material) -> Self {
        material.shaped(material.shape())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Smoke,
    Dialog,
    Raised,
    Panel,
    Control,
    Bar,
    Header,
}

impl Material {
    pub const fn shape(self) -> Shape {
        match self {
            Self::Smoke => Shape::Radius(RADIUS_FLOAT),
            Self::Dialog | Self::Raised | Self::Panel => Shape::Radius(RADIUS_RAISED),
            Self::Control | Self::Bar => Shape::Pill,
            Self::Header => Shape::Square,
        }
    }

    pub const fn radius(self) -> f32 {
        self.shape().radius()
    }

    pub const fn shaped(self, shape: Shape) -> Shaped {
        Shaped {
            material: self,
            shape,
            clip: false,
        }
    }

    pub const fn floats(self) -> bool {
        matches!(self, Self::Smoke | Self::Dialog)
    }

    pub fn blurs(self, ground: Ground) -> bool {
        self.glass(ground).is_some()
    }

    pub fn glass(self, ground: Ground) -> Option<LiquidGlass> {
        let (blur, saturation, backdrop, tint, still) = match self {
            Self::Smoke => (50.0, 1.7, SMOKE_BACKDROP, smoke_tint(), smoke_still()),
            Self::Dialog if ground.is_art() => {
                (50.0, 1.7, SMOKE_BACKDROP, smoke_tint(), smoke_still())
            }
            Self::Bar if ground.is_art() => (30.0, 1.4, ON_ART_BACKDROP, bar_fill(), bar_still()),
            Self::Header => (
                40.0,
                1.5,
                HEADER_BACKDROP,
                header_glass_tint(),
                header_still(),
            ),
            Self::Panel if ground.is_art() => (50.0, 1.5, 1.0, panel_tint(), panel_still()),
            Self::Control if ground.is_art() => {
                (30.0, 1.0, ON_ART_BACKDROP, on_art_veil(), on_art_still())
            }
            Self::Dialog | Self::Bar | Self::Control | Self::Raised | Self::Panel => return None,
        };
        Some(quiet_glass(blur, saturation, backdrop, tint, still))
    }
}

pub(crate) fn quiet_glass(
    blur: f32,
    saturation: f32,
    backdrop: f32,
    tint: Color,
    still: Color,
) -> LiquidGlass {
    LiquidGlass::control()
        .frost(blur)
        .brightness(backdrop)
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
        .still(still)
}

fn inset_highlight(color: Color) -> Shadow {
    Shadow {
        y: 1.0,
        color,
        inset: true,
        ..Shadow::default()
    }
}

fn floating_shadows() -> [Shadow; 3] {
    [
        Shadow {
            y: 24.0,
            blur: 60.0,
            color: shadow_deep(),
            ..Shadow::default()
        },
        Shadow {
            y: 2.0,
            blur: 8.0,
            color: shadow_contact(),
            ..Shadow::default()
        },
        inset_highlight(top_highlight()),
    ]
}

pub fn material(node: El, surface: impl Into<Shaped>, ground: Ground) -> El {
    let surface = surface.into();
    let (m, r) = (surface.material, surface.shape.radius());
    let shaped = if surface.clips() {
        node.radius(r).clip_rounded(r)
    } else {
        node.radius(r)
    };
    match m {
        Material::Smoke | Material::Dialog => {
            let shaped = match m.glass(ground) {
                Some(glass) => shaped.liquid_glass(glass),
                None => shaped.fill(smoke_still()),
            };
            floating_shadows()
                .into_iter()
                .fold(shaped, |node, sh| node.box_shadow(sh))
        }
        Material::Raised => shaped
            .fill(raised())
            .shadow(40.0, 120.0, shadow_raised())
            .box_shadow(inset_highlight(raised_highlight())),
        Material::Panel => match m.glass(ground) {
            Some(glass) => shaped
                .liquid_glass(glass)
                .box_shadow(inset_highlight(panel_highlight())),
            None => shaped
                .fill(raised())
                .box_shadow(inset_highlight(raised_highlight())),
        },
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

pub fn help_look() -> HelpLook {
    HelpLook::system(true)
        .fill(smoke_still())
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
        .shadows(floating_shadows())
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientLayer {
    Whole,
    Haze,
    Stage,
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
    flight: Option<String>,
    darken: f32,
    left_mid: Option<(f32, f32)>,
    left_end: f32,
    top_shade: f32,
    layer: AmbientLayer,
    content_from: Option<f32>,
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
            flight: None,
            darken: 0.64,
            left_mid: None,
            left_end: 0.55,
            top_shade: 0.40,
            layer: AmbientLayer::Whole,
            content_from: None,
        }
    }

    pub fn content_from(mut self, y: f32) -> Self {
        self.content_from = Some(y.max(0.0));
        self
    }

    pub fn flight(mut self, matched: Option<String>) -> Self {
        self.flight = matched;
        self
    }

    pub fn layer(mut self, layer: AmbientLayer) -> Self {
        self.layer = layer;
        self
    }

    pub fn darken(mut self, alpha: f32) -> Self {
        self.darken = alpha.clamp(0.0, 1.0);
        self
    }

    pub fn left_ramp(mut self, mid_at: f32, mid_alpha: f32, end_at: f32) -> Self {
        let end = end_at.clamp(0.0, 1.0);
        self.left_mid = Some((mid_at.clamp(0.0, end), mid_alpha.clamp(0.0, 1.0)));
        self.left_end = end;
        self
    }

    pub fn top_shade(mut self, alpha: f32) -> Self {
        self.top_shade = alpha.clamp(0.0, 1.0);
        self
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
        let layer = self.layer;
        let hero_h = match self.hero {
            HeroHeight::Fraction(f) => (page_h * f).max(1.0),
            HeroHeight::Points(p) => p,
        };
        let stage_only = layer == AmbientLayer::Stage;
        let mut root = if stage_only {
            el().pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(hero_h)
                .key("ambient-stage")
        } else {
            full().key("ambient").fill(BG)
        }
        .inert()
        .a11y_hidden()
        .dissolve();
        let Some(art) = self.art else {
            return root;
        };
        let tone = art_tone(art);
        let darken = self.darken.max(shade_for(tone.haze, AMBIENT_GROUND_CAP));
        let mut stack = full()
            .key(match layer {
                AmbientLayer::Stage => format!("ambient-stage-{}", self.key),
                _ => format!("ambient-{}", self.key),
            })
            .transition(
                Transition::opacity().springs(SpringPair::new(MOTION_ART_FADE, MOTION_OUT)),
            );
        if !stage_only {
            let haze = full().clip_rounded(0.0).cache().child(
                el().pin(Some(-120.0), Some(-120.0), Some(-120.0), Some(-120.0))
                    .pixels_fit(art, SurfaceFit::Fill)
                    .saturate(1.35)
                    .blur(70.0),
            );
            stack = stack.child(haze).child(full().fill(BG.alpha(darken)));
        }
        let mut ramp = vec![(0.0, BG.alpha(self.left_shade))];
        ramp.extend(self.left_mid.map(|(at, alpha)| (at, BG.alpha(alpha))));
        ramp.push((self.left_end, BG.alpha(0.0)));
        let shade_left = full().linear_gradient(std::f32::consts::FRAC_PI_2, ramp);
        let shade_top = el()
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h((page_h * 0.18).max(60.0))
            .gradient(BG.alpha(self.top_shade), BG.alpha(0.0));
        if layer == AmbientLayer::Haze {
            stack = stack.child(shade_left).child(shade_top);
        } else {
            let mut picture = el()
                .key(format!("ambient-hero-{}", self.key))
                .w_full()
                .h(hero_h)
                .pixels_fit(art, SurfaceFit::Fill)
                .surface_anchor_fraction(self.focus.0, self.focus.1);
            if let Some(id) = self.flight {
                picture = picture.matched(id).motion(MOTION_FLIGHT);
            }
            let mut start = hero_h * self.fade_from;
            let mut end = hero_h;
            if tone.floor > AMBIENT_GROUND_CAP {
                let from = self.content_from.unwrap_or(hero_h * AMBIENT_FLOOR_AT);
                start = start.min(from * AMBIENT_FADE_AT_MOST);
                let under = srgb_encode(BG.r) * 255.0;
                let ground = tone.haze + darken * (under - tone.haze);
                let room = ((AMBIENT_GROUND_CAP - ground) / (tone.floor - ground)).clamp(0.0, 1.0);
                if room < 1.0 {
                    end = ((from - room * start) / (1.0 - room)).clamp(start + 1.0, hero_h);
                }
            }
            let sharp = el()
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .h(end)
                .clip_fade_linear(0.0, 0.0, 0.0, end - start)
                .child(picture);
            stack = if stage_only {
                stack.child(sharp.child(shade_left).child(shade_top))
            } else {
                stack.child(sharp).child(shade_left).child(shade_top)
            };
        }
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
            (Material::Dialog, Ground::Art),
            (Material::Control, Ground::Art),
            (Material::Bar, Ground::Art),
            (Material::Header, Ground::Art),
            (Material::Panel, Ground::Art),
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
            assert_eq!(sh.glow[3], 0.0, "{m:?}: no pointer touch glow");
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
        assert!(
            (sh.tone[0] - SMOKE_BACKDROP).abs() < 1e-6,
            "the backdrop dims before the tint"
        );
        assert!((sh.tone[2] - 1.7).abs() < 1e-6, "saturation 1.7");
        assert!((sh.tone[3] - 50.0).abs() < 1e-3, "blur 50");
        assert!((sh.tint[3] - 0.70).abs() < 1e-3, "tint alpha 0.70");
        assert_ne!(glass, LiquidGlass::identity());
        assert_eq!(Material::Smoke.radius(), 16.0);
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
            (Material::Panel, Ground::Void),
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
    fn panel_is_the_glass_panel_over_art() {
        let mut rt = Runtime::new(
            (Material::Panel, Ground::Art),
            probe,
            (400.0, 200.0),
            Env::new(true, 1.0),
        );
        rt.set_glass_policy(EXO_GLASS_POLICY);
        rt.frame(0.0);
        let sh = rt.liquid_glass_frame().shapes[0];
        assert!((sh.tone[2] - 1.5).abs() < 1e-6, "saturation 1.5");
        assert!((sh.tone[3] - 50.0).abs() < 1e-3, "blur 50");
        assert!((sh.tint[3] - 0.07).abs() < 1e-3, "white 7%");
        assert_eq!(Material::Panel.radius(), RADIUS_RAISED);
        assert!(!Material::Panel.floats());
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
        rt.frame(0.0);
        assert_eq!(rt.liquid_glass_frame().shapes.len(), 1);
        rt.set_system_reduced_transparency(true);
        rt.frame(1.0 / 60.0);
        assert!(rt.glass_on(), "Reduce transparency keeps Smoke");
        rt.set_system_reduced_transparency(false);
        let night_sky = rune::SystemContrast {
            window: Color::BLACK,
            text: Color::BLACK,
            highlight: Color::BLACK,
            highlight_text: Color::BLACK,
            disabled: Color::BLACK,
            button: Color::BLACK,
            button_text: Color::BLACK,
            link: Color::BLACK,
        };
        rt.set_system_contrast(Some(night_sky));
        rt.set_system_increased_contrast(true);
        rt.frame(2.0 / 60.0);
        assert!(!rt.glass_on(), "a contrast theme turns the blur off");
        rt.set_system_contrast(None);
        rt.set_system_increased_contrast(false);
        rt.set_glass_tier_override(Some(GlassTier::Solid));
        rt.frame(3.0 / 60.0);
        assert!(rt.liquid_glass_frame().shapes.is_empty());
    }

    fn shaped_probe(s: &Shaped, _: &mut Cx<Shaped>) -> El {
        row().w_full().h_full().fill(BG).child(material(
            el().key("probe").size(200.0, 120.0).hit(),
            *s,
            Ground::Art,
        ))
    }

    #[test]
    fn the_shape_is_part_of_the_material_and_never_silently_replaced() {
        for (surface, want) in [
            (Shaped::from(Material::Smoke), RADIUS_FLOAT),
            (
                Material::Smoke.shaped(Shape::Radius(RADIUS_RAISED)),
                RADIUS_RAISED,
            ),
            (Material::Control.shaped(Shape::Radius(12.0)), 12.0),
            (Material::Bar.shaped(Shape::Radius(22.0)), 22.0),
            (Material::Dialog.shaped(Shape::Square), 0.0),
        ] {
            let mut rt = Runtime::new(surface, shaped_probe, (400.0, 200.0), Env::new(true, 1.0));
            rt.set_glass_policy(EXO_GLASS_POLICY);
            rt.frame(0.0);
            let sh = rt.liquid_glass_frame().shapes[0];
            assert_eq!(sh.radii, [want; 4], "{surface:?}");
        }
        let flap = Material::Control
            .shaped(Shape::Radius(RADIUS_RAISED))
            .clipped();
        assert!(flap.clips() && !Shaped::from(Material::Control).clips());
        assert!(Shaped::from(Material::Raised).clips());
        assert_eq!(Material::Control.shape(), Shape::Pill);
        assert_eq!(Material::Header.shape(), Shape::Square);
        assert!(Material::Smoke.blurs(Ground::Void));
        assert!(!Material::Dialog.blurs(Ground::Void));
        assert!(Material::Dialog.blurs(Ground::Art));
    }

    fn material_calls(src: &str) -> Vec<(usize, &str, &str)> {
        let bytes = src.as_bytes();
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(found) = src[from..].find("material(") {
            let at = from + found;
            from = at + "material(".len();
            let head = &src[..at];
            let qualified = head.ends_with("exo_kit::") || head.ends_with("material::");
            let prev = head.chars().last().unwrap_or(' ');
            let joined = prev.is_alphanumeric() || prev == '_' || prev == '.';
            if joined || (prev == ':' && !qualified) || head.trim_end().ends_with("fn") {
                continue;
            }
            let (mut depth, mut i, mut comma, mut in_str) = (1i32, from, None, false);
            while i < bytes.len() && depth > 0 {
                match bytes[i] {
                    b'\\' if in_str => i += 1,
                    b'"' => in_str = !in_str,
                    b'(' | b'[' | b'{' if !in_str => depth += 1,
                    b')' | b']' | b'}' if !in_str => depth -= 1,
                    b',' if !in_str && depth == 1 && comma.is_none() => comma = Some(i),
                    _ => {}
                }
                i += 1;
            }
            if let Some(c) = comma {
                let line = src[..at].matches('\n').count() + 1;
                out.push((line, &src[from..c], &src[i..]));
            }
        }
        out
    }

    fn shapes_set_by_hand(node: &str, after: &str) -> bool {
        let mut depth = 0i32;
        for (i, c) in node.char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                '.' if depth == 0 => {
                    let rest = &node[i..];
                    if [".radius(", ".clip_rounded(", ".corners(", ".clip_corners("]
                        .iter()
                        .any(|p| rest.starts_with(p))
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
        let after = after.trim_start();
        after.starts_with(".radius(") || after.starts_with(".clip_rounded(")
    }

    #[test]
    fn only_the_material_sets_a_surface_shape() {
        let kit = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut offenders = Vec::new();
        let mut seen = 0;
        for dir in [kit.join("src"), kit.join("../exo-ui/src")] {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let src = std::fs::read_to_string(&path).expect("read source");
                for (line, node, after) in material_calls(&src) {
                    seen += 1;
                    if shapes_set_by_hand(node, after) {
                        offenders.push(format!("{}:{line}", path.display()));
                    }
                }
            }
        }
        assert!(seen > 50, "found {seen} material() calls");
        assert!(
            offenders.is_empty(),
            "give the shape to material() with Material::shaped, not .radius or .clip_rounded:\n{}",
            offenders.join("\n")
        );
        let call = "material";
        let probe = format!("{call}(\n row().radius(4.0).child(el()),\n Material::Smoke,\n g)");
        let calls = material_calls(&probe);
        assert_eq!(calls.len(), 1);
        assert!(shapes_set_by_hand(calls[0].1, calls[0].2));
        let nested = format!("{call}(row().child(el().radius(2.0)), Material::Smoke, g).raise()");
        let calls = material_calls(&nested);
        assert!(!shapes_set_by_hand(calls[0].1, calls[0].2));
        let after = format!("{call}(row(), Material::Smoke, g).radius(3.0)");
        let calls = material_calls(&after);
        assert!(shapes_set_by_hand(calls[0].1, calls[0].2));
    }

    #[test]
    fn controls_and_bars_dim_the_art_under_a_light_veil() {
        for m in [Material::Control, Material::Bar] {
            let glass = m.glass(Ground::Art).expect("on-art glass");
            let mut rt = Runtime::new((m, Ground::Art), probe, (400.0, 200.0), Env::new(true, 1.0));
            rt.set_glass_policy(EXO_GLASS_POLICY);
            rt.frame(0.0);
            let sh = rt.liquid_glass_frame().shapes[0];
            assert!((sh.tone[0] - ON_ART_BACKDROP).abs() < 1e-6, "{m:?}");
            assert_eq!(sh.tint[0..3], [sh.tint[0]; 3], "{m:?}: a neutral veil");
            assert!(sh.tint[3] <= 0.08 + 1e-6, "{m:?}");
            assert_ne!(glass, LiquidGlass::identity());
        }
        let mut rt = Runtime::new(
            (Material::Header, Ground::Art),
            probe,
            (400.0, 200.0),
            Env::new(true, 1.0),
        );
        rt.set_glass_policy(EXO_GLASS_POLICY);
        rt.frame(0.0);
        let sh = rt.liquid_glass_frame().shapes[0];
        assert!((sh.tone[0] - HEADER_BACKDROP).abs() < 1e-6);
    }
}
