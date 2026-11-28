use rune::color::srgb_decode;
use rune::{Color, Spring, TextStyle};
use std::cell::Cell;
use std::sync::LazyLock;

static SRGB_LUT: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|i| srgb_decode(i as f32 / 255.0)));

pub const GEIST_FONT: &[u8] = include_bytes!("../assets/fonts/Geist-Variable.ttf");
pub const GEIST_ITALIC_FONT: &[u8] = include_bytes!("../assets/fonts/Geist-Italic-Variable.ttf");
pub const GEIST_MONO_FONT: &[u8] = include_bytes!("../assets/fonts/GeistMono-Variable.ttf");
pub const GEIST_MONO_ITALIC_FONT: &[u8] =
    include_bytes!("../assets/fonts/GeistMono-Italic-Variable.ttf");

pub const FONTS: &[&[u8]] = &[
    GEIST_FONT,
    GEIST_ITALIC_FONT,
    GEIST_MONO_FONT,
    GEIST_MONO_ITALIC_FONT,
];
pub const FONT_FAMILIES: (&str, &str) = ("Geist", "Geist Mono");

thread_local! {
    static TEXT_SCALE: Cell<f32> = const { Cell::new(1.0) };
}

pub fn set_text_scale(scale: f32) {
    let clamped = scale.clamp(0.75, 1.5);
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

pub const BG: Color = Color::BLACK;
pub const FG: Color = Color::WHITE;
pub const PRIMARY_FG: Color = Color::BLACK;
pub const TRANSPARENT: Color = Color::TRANSPARENT;

pub fn fg_muted() -> Color {
    hex(0xb4b4b4, 1.0)
}

pub fn fg_faint() -> Color {
    hex(0x9a9a9a, 1.0)
}

pub fn good() -> Color {
    hex(0x3dd68c, 1.0)
}

pub fn warn() -> Color {
    hex(0xffb340, 1.0)
}

pub fn bad() -> Color {
    hex(0xff5c5c, 1.0)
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
    hex(0x1f3344, 0.9)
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
    srgb(8, 8, 8, 0.94)
}

pub fn glass_still_panel_fill() -> Color {
    srgb(4, 4, 4, 0.97)
}

pub fn glass_rim_top() -> Color {
    Color::WHITE.alpha(0.11)
}

pub fn glass_rim_bottom() -> Color {
    Color::WHITE.alpha(0.03)
}

pub fn glass_rim() -> Color {
    Color::WHITE.alpha(0.075)
}

pub fn card_border() -> Color {
    Color::WHITE.alpha(0.08)
}

pub fn hairline() -> Color {
    Color::WHITE.alpha(0.065)
}

pub fn float_line() -> Color {
    Color::WHITE.alpha(0.055)
}

pub fn hover_fill() -> Color {
    Color::WHITE.alpha(0.07)
}

pub fn pressed_fill() -> Color {
    Color::WHITE.alpha(0.10)
}

pub fn selected_fill() -> Color {
    Color::WHITE.alpha(0.105)
}

pub fn track_fill() -> Color {
    Color::WHITE.alpha(0.15)
}

pub fn scrim_fill() -> Color {
    BG.alpha(0.60)
}

pub fn surface_card() -> Color {
    Color::WHITE.alpha(0.025)
}

pub fn surface_elevated() -> Color {
    BG
}

pub fn surface_elevated_hi() -> Color {
    srgb(10, 10, 10, 1.0)
}

pub fn surface_sidebar() -> Color {
    BG
}

pub fn art_surface_fill() -> Color {
    Color::WHITE.alpha(0.03)
}

pub fn subtle_fill() -> Color {
    Color::WHITE.alpha(0.04)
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
    FG.alpha(0.45)
}

pub const FOCUS_RING_WIDTH: f32 = 1.5;
pub const FOCUS_RING_OFFSET: f32 = 1.5;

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

pub const GLASS_CONTAINER_SPACING: f32 = 10.0;
pub const EXO_MAX_BACKDROP_BLURS: usize = 16;
pub const PRESS_SCALE: f32 = 0.97;
pub const DISABLED_ALPHA: f32 = 0.4;

pub const SLIDER_TRACK: f32 = 6.0;
pub const SLIDER_THUMB: f32 = 14.0;
pub const SLIDER_HIT: f32 = 24.0;
pub const SLIDER_THUMB_REST_SCALE: f32 = 0.6;

pub const SPRING_PRESS: Spring = Spring::new(0.09, 0.0);
pub const SPRING_QUICK: Spring = Spring::new(0.12, 0.0);
pub const SPRING_BASE: Spring = Spring::new(0.16, 0.0);
pub const SPRING_SNAPPY: Spring = Spring::new(0.18, 0.0);
pub const SPRING_POPOVER: Spring = Spring::new(0.19, 0.0);
pub const SPRING_MOVE: Spring = Spring::new(0.22, 0.0);
pub const SPRING_SMOOTH: Spring = Spring::new(0.26, 0.0);
pub const SPRING_FLIGHT: Spring = Spring::new(0.30, 0.0);
pub const SPRING_INTRO: Spring = Spring::new(0.32, 0.0);
pub const STAGGER_STEP: f32 = 0.04;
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

pub fn type_label() -> TextStyle {
    TextStyle::new(scaled(10.0), 500.0)
}

pub fn type_small() -> TextStyle {
    TextStyle::new(scaled(12.0), 400.0)
}

pub fn type_body() -> TextStyle {
    TextStyle::new(scaled(13.0), 400.0)
}

pub fn type_control() -> TextStyle {
    TextStyle::new(scaled(13.0), 500.0)
}

pub fn type_section() -> TextStyle {
    TextStyle::new(scaled(13.0), 600.0)
}

pub fn type_read() -> TextStyle {
    let size = scaled(15.0);
    TextStyle::new(size, 400.0).lh(size * 1.375)
}

pub fn type_title() -> TextStyle {
    TextStyle::new(scaled(20.0), 600.0)
}

pub fn type_page() -> TextStyle {
    TextStyle::new(scaled(28.0), 650.0)
}

pub fn type_first_run() -> TextStyle {
    TextStyle::new(scaled(32.0), 700.0)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_geist_fonts_resolve_regular_italic_weights_and_mono() {
        let _guard = rune::text::with_fonts(FONTS, FONT_FAMILIES);
        let (reg_adv, _, reg_mono) =
            rune::text::ascii_metrics(TextStyle::new(14.0, 400.0)).expect("Geist regular");
        assert!(!reg_mono);
        let narrow = reg_adv[(b'i' - 32) as usize];
        let wide = reg_adv[(b'W' - 32) as usize];
        assert!(
            (wide - narrow).abs() > 1.0,
            "regular font should be proportional: i={narrow}, W={wide}"
        );

        let (italic_adv, _, italic_mono) =
            rune::text::ascii_metrics(TextStyle::new(14.0, 400.0).italic()).expect("Geist Italic");
        assert!(!italic_mono);
        assert!(italic_adv[(b'a' - 32) as usize] > 0.0);

        let (mono_adv, _, is_mono) =
            rune::text::ascii_metrics(TextStyle::new(14.0, 400.0).mono()).expect("Geist Mono");
        assert!(is_mono);
        let mono_i = mono_adv[(b'i' - 32) as usize];
        let mono_w = mono_adv[(b'W' - 32) as usize];
        assert!(
            (mono_i - mono_w).abs() < 0.05,
            "mono font should be fixed-pitch: i={mono_i}, W={mono_w}"
        );

        let (mono_italic_adv, _, is_mono_italic) =
            rune::text::ascii_metrics(TextStyle::new(14.0, 400.0).mono().italic())
                .expect("Geist Mono Italic");
        assert!(is_mono_italic);
        assert!(mono_italic_adv[(b'a' - 32) as usize] > 0.0);

        let light = rune::text::primary_extents(TextStyle::new(14.0, 300.0)).expect("weight 300");
        let bold = rune::text::primary_extents(TextStyle::new(14.0, 700.0)).expect("weight 700");
        assert!(light.0 > 0.0 && bold.0 > 0.0);
        assert!(type_read() == TextStyle::new(scaled(15.0), 400.0).lh(scaled(15.0) * 1.375));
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
        assert_eq!(fg_muted(), hex(0xb4b4b4, 1.0));
        assert_eq!(good(), hex(0x3dd68c, 1.0));
        assert_eq!(bad(), hex(0xff5c5c, 1.0));
    }

    #[test]
    fn discord_markdown_status_and_avatar_tokens_match_expected_values() {
        assert_eq!(md_code_bg(), hex(0x1b1b20, 1.0));
        assert_eq!(md_code_block_bg(), hex(0x0c0c10, 1.0));
        assert_eq!(md_code_fg(), hex(0xe5e5ea, 1.0));
        assert_eq!(md_mention_bg(), hex(0x1f3344, 0.9));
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
}
