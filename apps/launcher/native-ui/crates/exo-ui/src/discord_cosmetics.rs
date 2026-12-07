use crate::state::AppState;
use exo_kit::{BG, FG, hex, icon_check, placeholder_fill, srgb, type_count, type_label};
use exo_rpc::discord_types::{DiscordGuildTag, DiscordLook, DiscordNameplate};
use rune::{Color, El, el, row, text};
use std::f32::consts::FRAC_PI_2;

pub(crate) const NAMEPLATE_ALPHA: f32 = 0.6;
const TAG_H: f32 = 18.0;
const APP_TAG_H: f32 = 16.0;
const APP_TAG_CHECK: f32 = 12.0;
const APP_TAG_FILL_RGB: u32 = 0x0058_65f2;

pub(crate) fn name(node: El, look: Option<&DiscordLook>, ink: Color) -> El {
    let Some(ns) = look.and_then(|l| l.name_style.as_ref()) else {
        return node.color(ink);
    };
    if ns.colors.is_empty() {
        return node.color(ink);
    }
    let lifted: Vec<Color> = ns.colors.iter().take(15).map(|&c| lift_rgb(c)).collect();
    let main = lifted[0];
    match ns.effect {
        2 | 6 if lifted.len() >= 2 => {
            let denom = (lifted.len() - 1) as f32;
            let stops: Vec<(f32, Color)> = lifted
                .iter()
                .enumerate()
                .map(|(i, &c)| (0.10 + 0.80 * (i as f32) / denom, c))
                .collect();
            node.color(main)
                .text_gradient(3.0 * std::f32::consts::FRAC_PI_4, stops)
        }
        7 if lifted.len() >= 2 => {
            let n = lifted.len();
            let stops: Vec<(f32, Color)> = (0..=n)
                .map(|i| (i as f32 / n as f32, lifted[i % n]))
                .collect();
            node.color(main)
                .text_gradient(std::f32::consts::FRAC_PI_2, stops)
        }
        4 => {
            let base = lift_rgb_f32(ns.colors[0]);
            let light1 = tint_toward_white(base, 0.25);
            let light2 = tint_toward_white(base, 0.60);
            node.color(main).text_gradient(
                std::f32::consts::PI,
                [(0.0, FG), (0.32, light2), (0.60, light1), (1.0, main)],
            )
        }
        5 => {
            let base = lift_rgb_f32(ns.colors[0]);
            let light1 = tint_toward_white(base, 0.25);
            node.color(main).text_gradient(
                5.0 * std::f32::consts::FRAC_PI_4,
                [(0.0, light1), (0.12, light1), (0.40, main), (1.0, main)],
            )
        }
        _ => node.color(main),
    }
}

pub(crate) fn tag_chip(s: &AppState, look: Option<&DiscordLook>, scale: f32) -> Option<El> {
    let tag = look
        .and_then(|l| l.tag.as_ref())
        .filter(|t| !t.tag.is_empty())?;
    let mut chip = row()
        .h(TAG_H)
        .px(5.0)
        .gap(3.0)
        .center_y()
        .radius(4.0)
        .fill(placeholder_fill());
    if let Some(url) = clan_badge_url(tag)
        && let Some(img) = s.discord_remote_image_sized(&url, 64.0, scale)
    {
        chip = chip.child(
            el().size(12.0, 12.0)
                .pixels_fit(img.pixels(), rune::SurfaceFit::Fit),
        );
    }
    Some(chip.child(text(tag.tag.clone()).font(type_label()).color(FG)))
}

pub(crate) fn app_tag(verified: bool) -> El {
    let mut pill = row()
        .h(APP_TAG_H)
        .px(5.0)
        .gap(2.0)
        .center_y()
        .radius(4.0)
        .fill(hex(APP_TAG_FILL_RGB, 1.0));
    if verified {
        pill = pill.child(
            el().size(APP_TAG_CHECK, APP_TAG_CHECK)
                .center()
                .child(icon_check(APP_TAG_CHECK, FG)),
        );
    }
    pill.child(text("APP").font(type_count()).color(FG))
}

pub(crate) fn backdrop(s: &AppState, look: Option<&DiscordLook>, scale: f32) -> Option<El> {
    let plate = look.and_then(|l| l.nameplate.as_ref())?;
    let palette = plate.palette.as_deref().and_then(nameplate_palette_rgb);
    let art = nameplate_static_url(plate);
    if palette.is_none() && art.is_none() {
        return None;
    }
    let mut layer = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .opacity(NAMEPLATE_ALPHA);
    if let Some(rgb) = palette {
        let base = rgb_color(rgb);
        layer = layer.linear_gradient(
            FRAC_PI_2,
            [
                (0.0, FG.alpha(0.0)),
                (0.20, base.alpha(0.051)),
                (0.50, base.alpha(0.051)),
                (1.0, base.alpha(0.102)),
            ],
        );
    }
    if let Some(url) = art
        && let Some(img) = s.discord_remote_image(&url, scale)
    {
        layer = layer
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .opacity(0.30)
                    .clip_fade_linear(160.0, 0.0, 0.0, 0.0)
                    .pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .linear_gradient(
                        FRAC_PI_2,
                        [
                            (0.0, BG.alpha(0.64)),
                            (0.65, BG.alpha(0.32)),
                            (1.0, BG.alpha(0.12)),
                        ],
                    ),
            );
    }
    Some(layer)
}

pub(crate) fn decoration_url(look: Option<&DiscordLook>) -> Option<String> {
    decoration_url_for_motion(look, false)
}

pub(crate) fn decoration_url_for_motion(
    look: Option<&DiscordLook>,
    animated: bool,
) -> Option<String> {
    let dec = look?.decoration.as_ref()?;
    if let Some(ref sku) = dec.sku_id
        && !sku.is_empty()
    {
        let fmt = if animated { "animated" } else { "static" };
        return Some(format!(
            "https://cdn.discordapp.com/media/v1/collectibles-shop/{sku}/{fmt}"
        ));
    }
    if dec.asset.is_empty() {
        return None;
    }
    Some(format!(
        "https://cdn.discordapp.com/avatar-decoration-presets/{}.png?size=64&passthrough={}",
        dec.asset, animated
    ))
}

pub(crate) fn nameplate_static_url(plate: &DiscordNameplate) -> Option<String> {
    if plate.sku_id.is_empty() {
        return None;
    }
    Some(format!(
        "https://cdn.discordapp.com/media/v1/collectibles-shop/{}/static",
        plate.sku_id
    ))
}

pub(crate) fn clan_badge_url(tag: &DiscordGuildTag) -> Option<String> {
    let badge = tag.badge.as_deref()?;
    if tag.guild_id.is_empty() || badge.is_empty() {
        return None;
    }
    Some(format!(
        "https://cdn.discordapp.com/clan-badges/{}/{badge}.png?size=16",
        tag.guild_id
    ))
}

fn nameplate_palette_rgb(palette: &str) -> Option<u32> {
    match palette {
        "crimson" => Some(0x900007),
        "berry" => Some(0x893A99),
        "sky" => Some(0x0080B7),
        "teal" => Some(0x086460),
        "forest" => Some(0x2D5401),
        "bubble_gum" => Some(0xDC3E97),
        "violet" => Some(0x730BC8),
        "cobalt" => Some(0x0131C2),
        "clover" => Some(0x047B20),
        "lemon" => Some(0xF6CD12),
        "white" => Some(0xFFFFFF),
        "black" => Some(0x000000),
        _ => None,
    }
}

fn rgb_color(rgb: u32) -> Color {
    srgb(
        ((rgb >> 16) & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        (rgb & 0xff) as u8,
        1.0,
    )
}

fn lift_rgb_f32(v: u32) -> [f32; 3] {
    let c = crate::discord_md::lift_accent_color(rgb_color(v));
    let enc = |x: f32| {
        if x <= 0.003_130_8 {
            x * 12.92
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        }
    };
    [enc(c.r), enc(c.g), enc(c.b)]
}

fn rgb_to_color([r, g, b]: [f32; 3]) -> Color {
    srgb(
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
        1.0,
    )
}

fn lift_rgb(v: u32) -> Color {
    rgb_to_color(lift_rgb_f32(v))
}

fn tint_toward_white([r, g, b]: [f32; 3], amount: f32) -> Color {
    rgb_to_color([
        r + (1.0 - r) * amount,
        g + (1.0 - g) * amount,
        b + (1.0 - b) * amount,
    ])
}
