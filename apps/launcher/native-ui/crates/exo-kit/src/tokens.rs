use rune::color::srgb_decode;
use rune::{Color, Spring, TextStyle};
use std::cell::Cell;
use std::sync::LazyLock;

static SRGB_LUT: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|i| srgb_decode(i as f32 / 255.0)));

pub const KATAGAMI_SANS_FONT: &[u8] = include_bytes!("../assets/fonts/KatagamiSans-Variable.ttf");
pub const KATAGAMI_SANS_ITALIC_FONT: &[u8] =
    include_bytes!("../assets/fonts/KatagamiSans-Italic-Variable.ttf");
pub const KATAGAMI_MONO_FONT: &[u8] = include_bytes!("../assets/fonts/KatagamiMono-Variable.ttf");
pub const KATAGAMI_MONO_ITALIC_FONT: &[u8] =
    include_bytes!("../assets/fonts/KatagamiMono-Italic-Variable.ttf");

pub const FONTS: &[&[u8]] = &[
    KATAGAMI_SANS_FONT,
    KATAGAMI_SANS_ITALIC_FONT,
    KATAGAMI_MONO_FONT,
    KATAGAMI_MONO_ITALIC_FONT,
];
pub const FONT_FAMILIES: (&str, &str) = ("Katagami Sans", "Katagami Mono");

thread_local! {
    static TEXT_SCALE: Cell<f32> = const { Cell::new(1.0) };
}

pub fn set_text_scale(scale: f32) {
    let clamped = if scale.is_finite() {
        scale.clamp(0.75, 1.5)
    } else {
        1.0
    };
    TEXT_SCALE.with(|cell| cell.set(clamped));
}

pub fn text_scale() -> f32 {
    TEXT_SCALE.with(Cell::get)
}

pub fn scaled(px: f32) -> f32 {
    px * text_scale()
}

pub fn srgb(r: u8, g: u8, b: u8, a: f32) -> Color {
    let lut = &*SRGB_LUT;
    Color {
        r: lut[r as usize],
        g: lut[g as usize],
        b: lut[b as usize],
        a,
    }
}

pub fn hex(rgb: u32, a: f32) -> Color {
    srgb(
        ((rgb >> 16) & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        (rgb & 0xff) as u8,
        a,
    )
}

pub const BG: Color = Color {
    r: 0.0021246,
    g: 0.0021246,
    b: 0.0021246,
    a: 1.0,
};
pub const FG_PURE: Color = Color::WHITE;
pub const FG: Color = Color::WHITE;
pub const PRIMARY_FG: Color = Color::BLACK;
pub const TRANSPARENT: Color = Color::TRANSPARENT;

pub fn fg_secondary() -> Color {
    hex(0xd6d6d6, 1.0)
}

pub fn fg_muted() -> Color {
    hex(0xb4b4b4, 1.0)
}

pub fn fg_faint() -> Color {
    hex(0x9a9a9a, 1.0)
}

pub fn accent() -> Color {
    FG
}

pub fn accent_hover() -> Color {
    FG
}

pub fn accent_fill() -> Color {
    FG_PURE.alpha(0.10)
}

pub fn accent_border() -> Color {
    FG_PURE.alpha(0.22)
}

pub fn info() -> Color {
    hex(0x64d2ff, 1.0)
}

pub fn good() -> Color {
    hex(0x3dd68c, 1.0)
}

pub fn good_fill() -> Color {
    good().alpha(0.12)
}

pub fn good_border() -> Color {
    good().alpha(0.30)
}

pub fn voice_speaking() -> Color {
    good()
}

pub fn warn() -> Color {
    hex(0xffb340, 1.0)
}

pub fn warn_fill() -> Color {
    warn().alpha(0.12)
}

pub fn warn_border() -> Color {
    warn().alpha(0.30)
}

pub fn bad() -> Color {
    hex(0xff5c5c, 1.0)
}

pub fn recording() -> Color {
    bad()
}

pub fn recording_fill() -> Color {
    recording().alpha(0.12)
}

pub fn recording_border() -> Color {
    recording().alpha(0.30)
}

pub fn streaming() -> Color {
    hex(0xa78bfa, 1.0)
}

pub fn status_offline() -> Color {
    fg_faint()
}

pub fn md_code_bg() -> Color {
    hex(0x1b1b20, 1.0)
}

pub fn md_code_block_bg() -> Color {
    hex(0x0c0c10, 1.0)
}

pub fn md_code_fg() -> Color {
    hex(0xe5e5ea, 1.0)
}

pub fn md_mention_bg() -> Color {
    hex(0x1f3344, 0.90)
}

pub fn md_mention_fg() -> Color {
    hex(0x7dd3fc, 1.0)
}

pub fn md_link_fg() -> Color {
    hex(0x64d2ff, 1.0)
}

pub fn md_spoiler_hidden_bg() -> Color {
    hex(0x28282f, 1.0)
}

pub fn md_quote_bar() -> Color {
    fg_faint()
}

pub fn glass_control_fill() -> Color {
    BG.alpha(0.54)
}

pub fn glass_panel_fill() -> Color {
    BG.alpha(0.76)
}

pub fn glass_plate_fill() -> Color {
    BG.alpha(0.72)
}

pub fn glass_still_control_fill() -> Color {
    srgb(22, 22, 22, 0.94)
}

pub fn glass_still_panel_fill() -> Color {
    srgb(13, 13, 13, 0.97)
}

pub fn glass_rim_top() -> Color {
    FG_PURE.alpha(0.11)
}

pub fn glass_rim_bottom() -> Color {
    FG_PURE.alpha(0.03)
}

pub fn glass_rim() -> Color {
    FG_PURE.alpha(0.075)
}

pub fn card_border() -> Color {
    FG_PURE.alpha(0.08)
}

pub fn control_border() -> Color {
    FG_PURE.alpha(0.10)
}

pub fn border_elevated() -> Color {
    FG_PURE.alpha(0.12)
}

pub fn border_strong() -> Color {
    FG_PURE.alpha(0.16)
}

pub fn hairline() -> Color {
    FG_PURE.alpha(0.065)
}

pub fn float_line() -> Color {
    FG_PURE.alpha(0.055)
}

pub fn hover_fill() -> Color {
    FG_PURE.alpha(0.07)
}

pub fn pressed_fill() -> Color {
    FG_PURE.alpha(0.10)
}

pub fn selected_fill() -> Color {
    FG_PURE.alpha(0.12)
}

pub fn track_fill() -> Color {
    FG_PURE.alpha(0.15)
}

pub fn scrim_fill() -> Color {
    BG.alpha(0.60)
}

pub fn surface_recessed() -> Color {
    BG
}

pub fn surface_card() -> Color {
    FG_PURE.alpha(0.025)
}

pub fn surface_elevated() -> Color {
    BG
}

pub fn surface_elevated_hi() -> Color {
    srgb(10, 10, 10, 1.0)
}

pub fn surface_floating() -> Color {
    hex(0x121212, 1.0)
}

pub fn surface_control() -> Color {
    FG_PURE.alpha(0.06)
}

pub fn surface_sidebar() -> Color {
    BG
}

pub fn art_surface_fill() -> Color {
    FG_PURE.alpha(0.03)
}

pub fn subtle_fill() -> Color {
    FG_PURE.alpha(0.04)
}

pub fn scrollbar_thumb_fill() -> Color {
    FG_PURE.alpha(0.18)
}

pub fn scrollbar_thumb_hover_fill() -> Color {
    FG_PURE.alpha(0.34)
}

pub fn primary_hover_fill() -> Color {
    BG.alpha(0.10)
}

pub fn primary_press_fill() -> Color {
    BG.alpha(0.18)
}

pub fn danger_fill() -> Color {
    bad().alpha(0.14)
}

pub fn danger_hover_fill() -> Color {
    bad().alpha(0.24)
}

pub fn danger_press_fill() -> Color {
    bad().alpha(0.32)
}

pub fn danger_border() -> Color {
    bad().alpha(0.36)
}

pub fn danger_armed_hover_fill() -> Color {
    BG.alpha(0.10)
}

pub fn danger_armed_press_fill() -> Color {
    BG.alpha(0.18)
}

pub fn focus_ring_color() -> Color {
    FG
}

pub const FOCUS_RING_WIDTH: f32 = 2.0;
pub const FOCUS_RING_OFFSET: f32 = 2.0;

pub const BTN_H: f32 = 32.0;
pub const BTN_H_COMPACT: f32 = 28.0;
pub const BTN_PAD_X: f32 = 14.0;
pub const BTN_PAD_X_COMPACT: f32 = 12.0;
pub const BTN_GAP: f32 = 6.0;
pub const ICON_BTN_SIZE: f32 = 32.0;
pub const ICON_BTN_SIZE_COMPACT: f32 = 28.0;

pub const SEARCH_FIELD_H: f32 = 34.0;
pub const SWITCH_W: f32 = 40.0;
pub const SWITCH_H: f32 = 24.0;
pub const SWITCH_KNOB: f32 = 20.0;
pub const SWITCH_COMPACT_W: f32 = 38.0;
pub const SWITCH_COMPACT_H: f32 = 22.0;
pub const SWITCH_COMPACT_HIT_H: f32 = 24.0;
pub const SWITCH_COMPACT_KNOB: f32 = 18.0;
pub const PROGRESS_H: f32 = 4.0;
pub const PROGRESS_RADIUS: f32 = 2.0;
pub const MODAL_DEFAULT_MAX_W: f32 = 520.0;

pub const CHIP_H: f32 = 28.0;
pub const CHIP_PAD_X: f32 = 12.0;
pub const CHIP_GAP: f32 = 6.0;
pub const CHIP_MIN_W: f32 = 48.0;

pub const CARD_PAD_X: f32 = 20.0;
pub const CARD_PAD_Y: f32 = 16.0;
pub const CARD_GAP: f32 = 12.0;
pub const SECTION_HEAD_MIN_H: f32 = 32.0;
pub const SECTION_HEAD_GAP: f32 = 8.0;

pub const ROW_MIN_H: f32 = 56.0;
pub const ROW_INNER_MIN_H: f32 = 36.0;
pub const ROW_PAD_X: f32 = 18.0;
pub const ROW_PAD_Y: f32 = 10.0;
pub const ROW_GAP: f32 = 16.0;
pub const ROW_CONTROL_GAP: f32 = 8.0;
pub const ROW_PRESS_SCALE: f32 = 0.985;

pub const PAGE_TOP: f32 = TITLEBAR_HEIGHT + 12.0;
pub const PAGE_BOTTOM: f32 = PAGE_GUTTER;
pub const PAGE_GAP: f32 = 16.0;
pub const PAGE_TITLE_GAP: f32 = 12.0;
pub const PAGE_SCROLL_FADE_TOP: f32 = 16.0;
pub const PAGE_SCROLL_FADE_BOTTOM: f32 = 28.0;
pub const PANEL_GUTTER: f32 = 10.0;

pub const MENU_ROW_MIN_H: f32 = 34.0;
pub const MENU_ROW_PAD_X: f32 = 10.0;
pub const MENU_ROW_GAP: f32 = 10.0;
pub const MENU_SURFACE_PAD: f32 = 6.0;
pub const MENU_SURFACE_GAP: f32 = 2.0;

pub const RADIUS_SMALL: f32 = 8.0;
pub const RADIUS_CARD: f32 = 14.0;
pub const RADIUS_PANEL: f32 = 18.0;
pub const RADIUS_SHEET: f32 = 24.0;
pub const RADIUS_PILL: f32 = 999.0;
pub const GAP: f32 = 10.0;
pub const PAGE_GUTTER: f32 = 24.0;
pub const TITLEBAR_HEIGHT: f32 = 52.0;

pub const SETTINGS_SIDEBAR_W: f32 = 256.0;
pub const SETTINGS_ROW_MIN_H: f32 = 36.0;
pub const SETTINGS_ROW_PAD_X: f32 = 18.0;
pub const SETTINGS_ROW_PAD_Y: f32 = 10.0;
pub const SETTINGS_CONTENT_PAD_X: f32 = 28.0;
pub const SETTINGS_COLUMN_MAX_W: f32 = 780.0;
pub const SETTINGS_SHEET_W: f32 = 1120.0;
pub const SETTINGS_SHEET_H: f32 = 820.0;
pub const SETTINGS_SLIDER_W: f32 = 200.0;

pub const SCROLLBAR_W: f32 = 4.0;
pub const SCROLLBAR_HOVER_W: f32 = 6.0;
pub const SCROLLBAR_MIN_THUMB: f32 = 28.0;

pub const GLASS_CONTAINER_SPACING: f32 = 0.0;
pub const EXO_MAX_BACKDROP_BLURS: usize = 16;
pub const PRESS_SCALE: f32 = 0.97;
pub const DISABLED_ALPHA: f32 = 0.4;

pub const SLIDER_TRACK: f32 = 6.0;
pub const SLIDER_THUMB: f32 = 14.0;
pub const SLIDER_HIT: f32 = 24.0;
pub const SLIDER_THUMB_REST_SCALE: f32 = 0.6;

pub const SPRING_PRESS: Spring = Spring::new(0.075, 0.0);
pub const SPRING_QUICK: Spring = Spring::new(0.10, 0.0);
pub const SPRING_BASE: Spring = Spring::new(0.135, 0.0);
pub const SPRING_SNAPPY: Spring = Spring::new(0.145, 0.0);
pub const SPRING_POPOVER: Spring = Spring::new(0.15, 0.0);
pub const SPRING_MOVE: Spring = Spring::new(0.17, 0.0);
pub const SPRING_SMOOTH: Spring = Spring::new(0.195, 0.0);
pub const SPRING_FLIGHT: Spring = Spring::new(0.23, 0.0);
pub const SPRING_INTRO: Spring = Spring::new(0.25, 0.0);
pub const STAGGER_STEP: f32 = 0.03;
pub const ACTIVITY_PERIOD: f32 = 1.2;

pub fn art_ring() -> Color {
    Color::WHITE.alpha(0.55)
}

pub fn app_icon_top() -> Color {
    hex(0x222226, 1.0)
}

pub fn app_icon_mid() -> Color {
    hex(0x0c0c0e, 1.0)
}

pub fn app_icon_bottom() -> Color {
    hex(0x040405, 1.0)
}

pub const OT_UI: &str = "'calt' 1";
pub const OT_UI_NUM: &str = "'calt' 1, 'tnum' 1";
pub const OT_MONO: &str = "'tnum' 1, 'zero' 1";

pub fn type_tabular(style: TextStyle) -> TextStyle {
    style.features(OT_UI_NUM)
}

pub fn type_label() -> TextStyle {
    TextStyle::new(scaled(11.0), 500.0).features(OT_UI_NUM)
}

pub fn type_small() -> TextStyle {
    TextStyle::new(scaled(12.0), 400.0).features(OT_UI_NUM)
}

pub fn type_body() -> TextStyle {
    TextStyle::new(scaled(13.0), 400.0).features(OT_UI)
}

pub fn type_control() -> TextStyle {
    TextStyle::new(scaled(13.0), 500.0).features(OT_UI_NUM)
}

pub fn type_section() -> TextStyle {
    TextStyle::new(scaled(13.0), 600.0).features(OT_UI)
}

pub fn type_read() -> TextStyle {
    let size = scaled(15.0);
    TextStyle::new(size, 400.0).lh(size * 1.4).features(OT_UI)
}

pub fn type_title() -> TextStyle {
    TextStyle::new(scaled(18.0), 600.0).features(OT_UI)
}

pub fn type_page() -> TextStyle {
    TextStyle::new(scaled(26.0), 600.0).features(OT_UI)
}

pub fn type_first_run() -> TextStyle {
    TextStyle::new(scaled(32.0), 650.0).features(OT_UI)
}

pub fn type_mono() -> TextStyle {
    TextStyle::new(scaled(12.5), 400.0).mono().features(OT_MONO)
}

pub fn type_telemetry() -> TextStyle {
    TextStyle::new(scaled(12.0), 500.0).mono().features(OT_MONO)
}

pub fn type_stat_num() -> TextStyle {
    TextStyle::new(scaled(20.0), 600.0).features(OT_UI_NUM)
}

pub const FOLDER_COLOR_IDS: [&str; 8] = [
    "gray", "red", "orange", "yellow", "green", "teal", "blue", "pink",
];

pub fn normalize_folder_color(color: Option<&str>) -> &'static str {
    match color {
        Some("red") => "red",
        Some("orange") => "orange",
        Some("yellow") => "yellow",
        Some("green") => "green",
        Some("teal") => "teal",
        Some("blue") => "blue",
        Some("pink") => "pink",
        _ => "gray",
    }
}

pub fn folder_color_rgb(color: &str) -> (u8, u8, u8) {
    match color {
        "red" => (255, 69, 58),
        "orange" => (255, 159, 10),
        "yellow" => (255, 214, 10),
        "green" => (48, 209, 88),
        "teal" => (64, 200, 224),
        "blue" => (10, 132, 255),
        "pink" => (255, 55, 95),
        _ => (142, 142, 147),
    }
}

pub fn folder_color_swatch(color: &str, alpha: f32) -> Color {
    let (r, g, b) = folder_color_rgb(color);
    srgb(r, g, b, alpha)
}

pub fn folder_color_mix_black(color: &str, pct: f32) -> Color {
    let (r, g, b) = folder_color_rgb(color);
    let k = pct.clamp(0.0, 1.0);
    srgb(
        (r as f32 * k).round() as u8,
        (g as f32 * k).round() as u8,
        (b as f32 * k).round() as u8,
        1.0,
    )
}

pub fn folder_color_label(color: &str) -> &'static str {
    match color {
        "red" => "Red",
        "orange" => "Orange",
        "yellow" => "Yellow",
        "green" => "Green",
        "teal" => "Teal",
        "blue" => "Blue",
        "pink" => "Pink",
        _ => "Gray",
    }
}

pub const AVATAR_PALETTE_IDS: [&str; 6] = ["blue", "pink", "green", "orange", "red", "teal"];

pub fn avatar_palette_fill(seed: &str) -> Color {
    let mut h = 2166136261u32;
    for b in seed.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    folder_color_mix_black(
        AVATAR_PALETTE_IDS[(h as usize) % AVATAR_PALETTE_IDS.len()],
        0.22,
    )
}

pub const fn nested_radius(outer: f32, border: f32, pad: f32) -> f32 {
    let r = outer - border - pad;
    if r <= 2.0 {
        RADIUS_SMALL
    } else if r < 12.0 {
        let v = r + 2.0;
        if v < outer { v } else { outer }
    } else {
        r
    }
}

pub fn pill_pad_x(height: f32, base_pad: f32) -> f32 {
    let r = height / 2.0;
    base_pad + r * (1.0 - std::f32::consts::PI / 4.0)
}

pub fn pill_icon_pad(height: f32, icon: f32) -> f32 {
    let r = height / 2.0;
    (r - icon / 2.0).max(4.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_fonts_resolve_regular_italic_weights_and_mono() {
        let _guard = rune::text::with_fonts(FONTS, FONT_FAMILIES);
        let (reg_adv, _, reg_mono) =
            rune::text::ascii_metrics(TextStyle::new(14.0, 400.0)).expect("Katagami Sans regular");
        assert!(!reg_mono);
        let narrow = reg_adv[(b'i' - 32) as usize];
        let wide = reg_adv[(b'W' - 32) as usize];
        assert!(
            (wide - narrow).abs() > 1.0,
            "regular font should be proportional: i={narrow}, W={wide}"
        );

        let (italic_adv, _, italic_mono) =
            rune::text::ascii_metrics(TextStyle::new(14.0, 400.0).italic())
                .expect("Katagami Sans Italic");
        assert!(!italic_mono);
        assert!(italic_adv[(b'a' - 32) as usize] > 0.0);

        let (mono_adv, _, is_mono) =
            rune::text::ascii_metrics(TextStyle::new(14.0, 400.0).mono()).expect("Katagami Mono");
        assert!(is_mono);
        let mono_i = mono_adv[(b'i' - 32) as usize];
        let mono_w = mono_adv[(b'W' - 32) as usize];
        assert!(
            (mono_i - mono_w).abs() < 0.05,
            "mono font should be fixed-pitch: i={mono_i}, W={mono_w}"
        );

        let (mono_italic_adv, _, is_mono_italic) =
            rune::text::ascii_metrics(TextStyle::new(14.0, 400.0).mono().italic())
                .expect("Katagami Mono Italic");
        assert!(is_mono_italic);
        assert!(mono_italic_adv[(b'a' - 32) as usize] > 0.0);

        let light = rune::text::primary_extents(TextStyle::new(14.0, 300.0)).expect("weight 300");
        let bold = rune::text::primary_extents(TextStyle::new(14.0, 700.0)).expect("weight 700");
        assert!(light.0 > 0.0 && bold.0 > 0.0);
        assert_eq!(
            type_read(),
            TextStyle::new(scaled(15.0), 400.0)
                .lh(scaled(15.0) * 1.4)
                .features(OT_UI)
        );
    }

    #[test]
    fn srgb_lut_matches_srgb_decode_bit_for_bit() {
        for v in 0u8..=255 {
            let c = srgb(v, v, v, 0.5);
            let expected = srgb_decode(v as f32 / 255.0);
            assert_eq!(c.r.to_bits(), expected.to_bits(), "channel mismatch at {v}");
            assert_eq!(c.g.to_bits(), expected.to_bits());
            assert_eq!(c.b.to_bits(), expected.to_bits());
            assert_eq!(c.a.to_bits(), 0.5_f32.to_bits());
        }
        assert_eq!(fg_secondary(), hex(0xd6d6d6, 1.0));
        assert_eq!(fg_muted(), hex(0xb4b4b4, 1.0));
        assert_eq!(fg_faint(), hex(0x9a9a9a, 1.0));
        assert_eq!(accent(), FG);
        assert_eq!(good(), hex(0x3dd68c, 1.0));
        assert_eq!(voice_speaking(), good());
        assert_eq!(warn(), hex(0xffb340, 1.0));
        assert_eq!(bad(), hex(0xff5c5c, 1.0));
        assert_eq!(recording(), bad());
        assert_eq!(streaming(), hex(0xa78bfa, 1.0));
    }

    #[test]
    fn discord_markdown_status_and_avatar_tokens_match_expected_values() {
        assert_eq!(md_code_bg(), hex(0x1b1b20, 1.0));
        assert_eq!(md_code_block_bg(), hex(0x0c0c10, 1.0));
        assert_eq!(md_code_fg(), hex(0xe5e5ea, 1.0));
        assert_eq!(md_mention_bg(), hex(0x1f3344, 0.90));
        assert_eq!(md_mention_fg(), hex(0x7dd3fc, 1.0));
        assert_eq!(md_link_fg(), hex(0x64d2ff, 1.0));
        assert_eq!(md_spoiler_hidden_bg(), hex(0x28282f, 1.0));
        assert_eq!(md_quote_bar(), fg_faint());
        assert_eq!(status_offline(), fg_faint());
        assert_eq!(
            AVATAR_PALETTE_IDS,
            ["blue", "pink", "green", "orange", "red", "teal"]
        );
        let fill = avatar_palette_fill("Ada");
        assert!(
            AVATAR_PALETTE_IDS
                .iter()
                .any(|id| folder_color_mix_black(id, 0.22) == fill)
        );
        assert_eq!(fill, avatar_palette_fill("Ada"));
    }

    #[test]
    fn primary_hover_and_press_tokens_visibly_darken_solid_white() {
        let h = primary_hover_fill();
        let p = primary_press_fill();
        let hover_lum = FG.r * (1.0 - h.a) + h.r * h.a;
        let press_lum = FG.r * (1.0 - p.a) + p.r * p.a;
        assert!(
            h.a > 0.05 && hover_lum < 0.95,
            "hover must darken FG: {h:?}"
        );
        assert!(
            p.a > h.a && press_lum < hover_lum,
            "press must darken further than hover: hover={h:?} press={p:?}"
        );
        assert!(
            press_lum > 0.70,
            "darkened primary fill must keep strong contrast with black ink: {press_lum}"
        );
    }

    #[test]
    fn background_is_void_srgb_7() {
        assert!((BG.r - srgb_decode(7.0 / 255.0)).abs() < 1e-6);
        assert!((BG.g - srgb_decode(7.0 / 255.0)).abs() < 1e-6);
        assert!((BG.b - srgb_decode(7.0 / 255.0)).abs() < 1e-6);
        assert_eq!(BG.a, 1.0);
        assert_eq!(PRIMARY_FG, Color::BLACK);
    }

    fn over(c: Color, under: Color) -> Color {
        let mix = |f: f32, b: f32| {
            srgb_decode(
                c.a * rune::color::srgb_encode(f) + (1.0 - c.a) * rune::color::srgb_encode(b),
            )
        };
        Color {
            r: mix(c.r, under.r),
            g: mix(c.g, under.g),
            b: mix(c.b, under.b),
            a: 1.0,
        }
    }

    fn over_void(c: Color) -> Color {
        over(c, BG)
    }

    fn luma(c: Color) -> f32 {
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (hi, lo) = (luma(a).max(luma(b)), luma(a).min(luma(b)));
        (hi + 0.05) / (lo + 0.05)
    }

    fn text_surfaces() -> Vec<(&'static str, Color)> {
        vec![
            ("BG", BG),
            ("surface_recessed", surface_recessed()),
            ("surface_card", surface_card()),
            ("surface_elevated", surface_elevated()),
            ("surface_elevated_hi", surface_elevated_hi()),
            ("surface_floating", surface_floating()),
            ("surface_control", surface_control()),
            ("surface_sidebar", surface_sidebar()),
            ("glass_still_control_fill", glass_still_control_fill()),
            ("glass_still_panel_fill", glass_still_panel_fill()),
            ("art_surface_fill", art_surface_fill()),
            ("subtle_fill", subtle_fill()),
            ("hover_fill", hover_fill()),
            ("pressed_fill", pressed_fill()),
            ("selected_fill", selected_fill()),
        ]
    }

    #[test]
    fn surfaces_borders_and_contrast() {
        for surface in [
            BG,
            surface_recessed(),
            surface_elevated(),
            surface_sidebar(),
        ] {
            assert_eq!(
                surface, BG,
                "every resting surface must match the Void #070707 background: {surface:?}"
            );
        }

        let borders = [
            float_line(),
            hairline(),
            card_border(),
            control_border(),
            border_elevated(),
            border_strong(),
        ];
        for pair in borders.windows(2) {
            assert!(
                pair[0].a < pair[1].a,
                "architectural border ladder must increase monotonically: {:?} -> {:?}",
                pair[0],
                pair[1]
            );
        }
        for border in borders {
            assert!(
                luma(over_void(border)) > luma(BG),
                "every border must read above Void: {border:?}"
            );
        }
        assert!(hover_fill().a < pressed_fill().a);
        assert!(pressed_fill().a < selected_fill().a);
        assert!(contrast(FG, BG) >= 18.0, "FG on BG must remain AAA");
        assert_eq!(GLASS_CONTAINER_SPACING, 0.0);
    }

    #[test]
    fn surface_ladder_rises_from_void_and_filled_controls_match_surface_control() {
        let void = luma(BG);
        let panel = luma(over_void(glass_still_panel_fill()));
        let card = luma(over_void(surface_card()));
        let floating = luma(over_void(surface_floating()));
        let control = luma(over_void(surface_control()));
        let still_control = luma(over_void(glass_still_control_fill()));
        assert!(void < panel, "panel fill must not sink below Void");
        assert!(void < card, "cards must sit above Void");
        assert!(panel < floating, "floating layers must sit above panels");
        assert!(
            floating < control,
            "filled controls must sit above floating layers"
        );
        let enc = |l: f32| rune::color::srgb_encode(l) * 255.0;
        let (a, b) = (
            over_void(glass_still_control_fill()),
            over_void(surface_control()),
        );
        for (x, y) in [(a.r, b.r), (a.g, b.g), (a.b, b.b)] {
            assert!(
                (enc(x) - enc(y)).abs() <= 1.0,
                "still control fill must match surface_control over Void: {a:?} vs {b:?}"
            );
        }
        assert!(still_control > floating);
        assert!(glass_still_panel_fill().a >= 0.95);
        assert!(glass_still_control_fill().a >= 0.9);
    }

    #[test]
    fn every_text_token_meets_wcag_on_every_surface() {
        let tiers: [(&str, Color, f32); 15] = [
            ("FG", FG, 15.0),
            ("fg_secondary", fg_secondary(), 10.0),
            ("fg_muted", fg_muted(), 7.0),
            ("fg_faint", fg_faint(), 4.5),
            ("status_offline", status_offline(), 4.5),
            ("accent", accent(), 15.0),
            ("accent_hover", accent_hover(), 15.0),
            ("info", info(), 7.0),
            ("good", good(), 7.0),
            ("voice_speaking", voice_speaking(), 7.0),
            ("warn", warn(), 7.0),
            ("bad", bad(), 4.5),
            ("recording", recording(), 4.5),
            ("streaming", streaming(), 4.5),
            ("md_link_fg", md_link_fg(), 7.0),
        ];
        for (surface_name, surface) in text_surfaces() {
            let s = over_void(surface);
            for (name, fg, min) in tiers {
                let c = contrast(fg, s);
                assert!(
                    c >= min,
                    "{name} on {surface_name} is {c:.2}:1, needs {min}:1"
                );
            }
            let ladder = [FG, fg_secondary(), fg_muted(), fg_faint()];
            for pair in ladder.windows(2) {
                assert!(
                    contrast(pair[0], s) > contrast(pair[1], s),
                    "text hierarchy must step down on {surface_name}"
                );
            }
        }
        assert!(contrast(md_code_fg(), over_void(md_code_bg())) >= 7.0);
        assert!(contrast(md_code_fg(), over_void(md_code_block_bg())) >= 7.0);
        assert!(contrast(md_mention_fg(), over_void(md_mention_bg())) >= 4.5);
        assert!(contrast(PRIMARY_FG, FG) >= 18.0);
        assert!(contrast(PRIMARY_FG, over(primary_hover_fill(), FG)) >= 12.0);
        assert!(contrast(PRIMARY_FG, over(primary_press_fill(), FG)) >= 10.0);
    }

    #[test]
    fn nested_radius_is_concentric_with_optical_bump_at_small_radii() {
        assert_eq!(nested_radius(24.0, 1.0, 10.0), 13.0);
        assert_eq!(nested_radius(13.0, 1.0, 12.0), RADIUS_SMALL);
        assert_eq!(nested_radius(18.0, 1.0, 6.0), 13.0);
        assert_eq!(nested_radius(14.0, 1.0, 6.0), 9.0);
    }

    #[test]
    fn pill_pad_x_adds_quarter_turn_credit_for_round_ends() {
        let r = 32.0 / 2.0;
        let extra = r * (1.0 - std::f32::consts::PI / 4.0);
        assert!((pill_pad_x(32.0, 14.0) - (14.0 + extra)).abs() < 1e-4);
        assert!(
            (pill_pad_x(28.0, 12.0) - (12.0 + (28.0 / 2.0) * (1.0 - std::f32::consts::PI / 4.0)))
                .abs()
                < 1e-4
        );
    }

    #[test]
    fn pill_icon_pad_centers_icon_on_end_cap_clamped_to_four() {
        assert_eq!(pill_icon_pad(32.0, 14.0), 9.0);
        assert_eq!(pill_icon_pad(28.0, 14.0), 7.0);
        assert_eq!(pill_icon_pad(24.0, 14.0), 5.0);
        assert_eq!(pill_icon_pad(20.0, 16.0), 4.0);
        assert_eq!(pill_icon_pad(32.0, 40.0), 4.0);
    }
}
