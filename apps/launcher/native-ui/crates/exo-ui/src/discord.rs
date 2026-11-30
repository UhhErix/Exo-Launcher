use crate::discord_admin::{self, PAGE_BROWSE, PAGE_GUIDE, PAGE_MEMBERS};
use crate::discord_chat;
use crate::discord_md;
use crate::discord_settings;
use crate::discord_state::{
    DiscordFriendsTab, DiscordPlace, DiscordServerHoverTarget, DiscordSettingsPage,
};
use crate::discord_threads::parse_hex_color;
use crate::discord_voice;
use crate::state::{AppState, ContextMenuTarget};
use exo_kit::{
    BG, ExoGlass, ExoScrollBar, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, GAP, GlassBackdrop,
    IconBtn, MENU_ROW_MIN_H, MENU_ROW_PAD_X, MENU_SURFACE_GAP, MENU_SURFACE_PAD, PRESS_SCALE,
    PRIMARY_FG, RADIUS_CARD, RADIUS_PANEL, RADIUS_PILL, RADIUS_SMALL, ROW_PRESS_SCALE, SPRING_BASE,
    SPRING_QUICK, TITLEBAR_HEIGHT, TRANSPARENT, apply_glass_over, avatar_palette_fill, bad,
    card_border, control_border, fg_faint, fg_muted, focus_ring_color, glass_button_opt, glass_rim,
    glass_rim_bottom, glass_rim_top, good, hairline, hex, hover_fill, icon_bookmark, icon_chat,
    icon_check, icon_chevron_down, icon_chevron_left, icon_chevron_right, icon_close, icon_folder,
    icon_gamepad, icon_grid, icon_hash, icon_headphones, icon_headphones_off, icon_home, icon_lock,
    icon_mic, icon_mic_off, icon_more_horiz, icon_music, icon_phone, icon_phone_off, icon_plus,
    icon_refresh, icon_screen_share, icon_search, icon_settings, icon_sparkles, icon_trophy,
    icon_user_plus, icon_users, icon_video, icon_volume, popover_transition_for,
    popover_transition_from, pressed_fill, primary_button, primary_hover_fill, primary_press_fill,
    qr_code_view, selected_fill, srgb, status_offline, subtle_fill, type_body, type_control,
    type_label, type_page, type_section, type_small, type_title, warn,
};
use exo_rpc::discord_types::{DiscordGuildTag, DiscordLook, DiscordNameplate, DiscordRestricted};
use exo_rpc::local_time::to_local_date;
use exo_rpc::{
    DiscordChannel, DiscordDm, DiscordFriend, DiscordGuild, DiscordMemberItem, DiscordRailItem,
};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Shape, SpringPair, SurfaceFit,
    TextStyle, Transition, Tx, canvas, col, edit_access, el, row, text, text_input,
};
use serde_json::json;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) fn ui_scale(s: &AppState) -> f32 {
    match s.settings.text_size.as_deref() {
        Some("small") => 0.9,
        Some("large") => 1.14,
        _ => 1.0,
    }
}

fn tnum(mut ts: TextStyle) -> TextStyle {
    ts.features = "'tnum' 1";
    ts
}

fn apply_sidebar_row(node: El, active: bool) -> El {
    let mut out = node
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .fill(if active { selected_fill() } else { TRANSPARENT })
        .hover(if active { subtle_fill() } else { hover_fill() })
        .press(pressed_fill())
        .press_scale(ROW_PRESS_SCALE)
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down();
    if active {
        out = out.description("Selected");
    }
    out
}

fn thread_elbow() -> El {
    let shape = Shape::new().view_box(14.0, 18.0).stroke(
        vec![
            [3.5, 0.0],
            [3.5, 8.0],
            [3.8, 9.5],
            [4.7, 10.8],
            [6.0, 11.7],
            [7.5, 12.0],
            [13.0, 12.0],
        ],
        1.5,
        fg_faint(),
    );
    canvas(shape).size(14.0, 18.0)
}

fn glassy_ring(node: El) -> El {
    node.border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
}

fn panel_frame(node: El) -> El {
    node.radius(RADIUS_PANEL)
        .continuous_corners()
        .clip_rounded(RADIUS_PANEL)
        .fill(exo_kit::surface_card())
        .border(1.0, exo_kit::card_border())
}

pub(crate) fn status_color(status: &str) -> Color {
    match status {
        "online" => good(),
        "idle" => warn(),
        "dnd" => bad(),
        _ => status_offline(),
    }
}

pub(crate) fn status_label(status: &str) -> &'static str {
    match status {
        "online" => "Online",
        "idle" => "Idle",
        "dnd" => "Do not disturb",
        "invisible" => "Invisible",
        _ => "Offline",
    }
}

fn initials(name: &str) -> String {
    let mut out = String::new();
    for word in name.split_whitespace().take(2) {
        if let Some(ch) = word.chars().next() {
            out.push(ch.to_ascii_uppercase());
        }
    }
    if out.is_empty() { "D".into() } else { out }
}

fn monogram_fill(seed: &str) -> Color {
    avatar_palette_fill(seed)
}

fn lift_rgb_f32(v: u32) -> [f32; 3] {
    let mut r = ((v >> 16) & 0xff) as f32 / 255.0;
    let mut g = ((v >> 8) & 0xff) as f32 / 255.0;
    let mut b = (v & 0xff) as f32 / 255.0;
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if lum < 0.38 {
        let boost = ((0.38 - lum) / (1.0 - lum).max(0.01)).clamp(0.0, 0.78);
        r += (1.0 - r) * boost;
        g += (1.0 - g) * boost;
        b += (1.0 - b) * boost;
    }
    [r, g, b]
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

fn lift_role_color(raw: Option<&str>, offline: bool) -> Color {
    if offline {
        return fg_faint();
    }
    let Some(h) = raw.and_then(|s| s.strip_prefix('#')) else {
        return FG;
    };
    if h.len() != 6 {
        return FG;
    }
    let Ok(v) = u32::from_str_radix(h, 16) else {
        return FG;
    };
    lift_rgb(v)
}

fn styled_name_text(node: El, look: Option<&DiscordLook>, fallback: Color) -> El {
    let Some(ns) = look.and_then(|l| l.name_style.as_ref()) else {
        return node.color(fallback);
    };
    if ns.colors.is_empty() {
        return node.color(fallback);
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

fn icon_strokes(size: f32, lines: &[&[[f32; 2]]], color: Color) -> El {
    let width = 1.6;
    let mut shape = Shape::new().view_box(24.0, 24.0);
    for pts in lines {
        shape = shape.stroke(pts.to_vec(), width, color);
    }
    canvas(shape).size(size, size)
}

fn icon_shop(size: f32, color: Color) -> El {
    icon_strokes(
        size,
        &[
            &[
                [6.0, 2.0],
                [3.0, 6.0],
                [3.0, 20.0],
                [3.6, 21.4],
                [5.0, 22.0],
                [19.0, 22.0],
                [20.4, 21.4],
                [21.0, 20.0],
                [21.0, 6.0],
                [18.0, 2.0],
                [6.0, 2.0],
            ],
            &[[3.0, 6.0], [21.0, 6.0]],
            &[
                [16.0, 10.0],
                [15.6, 12.0],
                [14.2, 13.4],
                [12.0, 14.0],
                [9.8, 13.4],
                [8.4, 12.0],
                [8.0, 10.0],
            ],
        ],
        color,
    )
}

fn icon_inbox(size: f32, color: Color) -> El {
    icon_strokes(
        size,
        &[
            &[
                [22.0, 12.0],
                [18.5, 5.1],
                [17.2, 4.0],
                [6.8, 4.0],
                [5.5, 5.1],
                [2.0, 12.0],
                [2.0, 18.0],
                [3.0, 19.5],
                [4.0, 20.0],
                [20.0, 20.0],
                [21.0, 19.5],
                [22.0, 18.0],
                [22.0, 12.0],
            ],
            &[
                [2.0, 12.0],
                [8.0, 12.0],
                [9.5, 15.0],
                [14.5, 15.0],
                [16.0, 12.0],
                [22.0, 12.0],
            ],
        ],
        color,
    )
}

fn icon_tv(size: f32, color: Color) -> El {
    icon_strokes(
        size,
        &[
            &[
                [2.0, 7.0],
                [22.0, 7.0],
                [22.0, 20.0],
                [2.0, 20.0],
                [2.0, 7.0],
            ],
            &[[17.0, 2.0], [12.0, 7.0], [7.0, 2.0]],
        ],
        color,
    )
}

fn activity_icon(kind: Option<i32>, size: f32, color: Color) -> Option<El> {
    match kind {
        Some(0) => Some(icon_gamepad(size, color)),
        Some(1) => Some(icon_video(size, color)),
        Some(2) => Some(icon_music(size, color)),
        Some(3) => Some(icon_tv(size, color)),
        Some(5) => Some(icon_trophy(size, color)),
        _ => None,
    }
}

fn activity_words(friend: &DiscordFriend) -> String {
    if friend.status == "offline" {
        return status_label(&friend.status).into();
    }
    if let Some(ref act) = friend.activity {
        if friend.activity_type == Some(2)
            && let Some(ref rich) = friend.rich
            && let Some(ref details) = rich.details
        {
            let first_artist = rich
                .state
                .as_deref()
                .and_then(|s| s.split(';').next())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let Some(artist) = first_artist {
                return format!("{details} · {artist}");
            }
            return details.clone();
        }
        return act.clone();
    }
    if let Some(ref prep) = friend.prep {
        return match prep.kind.as_str() {
            "installing" => match prep.percent {
                Some(pct) => format!("Installing {} {}%", prep.title, pct),
                None => format!("Installing {}", prep.title),
            },
            "compiling" => format!("Compiling shaders for {}", prep.title),
            _ => format!("Ready to play {}", prep.title),
        };
    }
    status_label(&friend.status).into()
}

fn format_row_time(at_ms: i64) -> String {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(at_ms / 1000);
    let now = to_local_date(now_secs);
    let then = to_local_date(at_ms / 1000);
    let days = now.day_index - then.day_index;
    if days <= 0 {
        let (h12, suffix) = match then.hour {
            0 => (12, "AM"),
            1..=11 => (then.hour, "AM"),
            12 => (12, "PM"),
            h => (h - 12, "PM"),
        };
        return format!("{h12}:{:02} {suffix}", then.min);
    }
    if days == 1 {
        return "Yesterday".into();
    }
    const WDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    if days < 7 {
        return WDAYS[(then.wday as usize) % 7].into();
    }
    let mon = MONTHS[((then.month.saturating_sub(1)) as usize) % 12];
    if then.year == now.year {
        format!("{mon} {}", then.day)
    } else {
        format!("{mon} {}, {}", then.day, then.year)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn avatar_box(
    s: &AppState,
    url: Option<&str>,
    name: &str,
    size: f32,
    radius: f32,
    status: Option<&str>,
    speaking: bool,
    scale: f32,
) -> El {
    avatar_with_look_motion(
        s, url, None, name, size, radius, status, speaking, BG, false, scale,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn avatar_box_animated(
    s: &AppState,
    url: Option<&str>,
    name: &str,
    size: f32,
    radius: f32,
    status: Option<&str>,
    speaking: bool,
    animate: bool,
    scale: f32,
) -> El {
    avatar_with_look_motion(
        s, url, None, name, size, radius, status, speaking, BG, animate, scale,
    )
}

#[allow(clippy::too_many_arguments)]
fn avatar_with_look(
    s: &AppState,
    url: Option<&str>,
    look: Option<&DiscordLook>,
    name: &str,
    size: f32,
    radius: f32,
    status: Option<&str>,
    speaking: bool,
    ring_bg: Color,
    scale: f32,
) -> El {
    avatar_with_look_motion(
        s, url, look, name, size, radius, status, speaking, ring_bg, false, scale,
    )
}

#[allow(clippy::too_many_arguments)]
fn avatar_with_look_motion(
    s: &AppState,
    url: Option<&str>,
    look: Option<&DiscordLook>,
    name: &str,
    size: f32,
    radius: f32,
    status: Option<&str>,
    speaking: bool,
    ring_bg: Color,
    animate: bool,
    scale: f32,
) -> El {
    let mut inner = el()
        .size(size, size)
        .radius(radius)
        .clip_rounded(radius)
        .fill(monogram_fill(name))
        .center();
    let avatar_dim = if size <= 56.0 { 64.0 } else { 128.0 };
    let allow_anim = animate && s.discord_avatar_should_animate(true);
    let loaded_img = url.and_then(|u| {
        if allow_anim && exo_rpc::remote_art::is_animated_discord_avatar_url(u) {
            let anim_u = exo_rpc::remote_art::discord_avatar_url_for_motion(u, true);
            let still_u = exo_rpc::remote_art::discord_avatar_url_for_motion(u, false);
            s.discord_remote_image_sized(&anim_u, avatar_dim, scale)
                .or_else(|| s.discord_remote_image_sized(&still_u, avatar_dim, scale))
        } else {
            s.discord_remote_image_sized(u, avatar_dim, scale)
        }
    });
    if let Some(img) = loaded_img {
        inner = inner.pixels_fit(img.pixels(), SurfaceFit::Fill);
    } else {
        let style = if size >= 40.0 {
            type_section()
        } else if size >= 28.0 {
            type_small()
        } else {
            type_label()
        };
        let first = name
            .chars()
            .next()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "?".into());
        inner = inner.child(text(first).font(style).color(FG));
    }
    if speaking {
        inner = inner.border(2.0, good());
    }
    let mut wrap = el().size(size, size).child(inner);
    let dec_img = if allow_anim {
        decoration_url_for_motion(look, true)
            .and_then(|u| s.discord_remote_image_sized(&u, avatar_dim, scale))
            .or_else(|| {
                decoration_url_for_motion(look, false)
                    .and_then(|u| s.discord_remote_image_sized(&u, avatar_dim, scale))
            })
    } else {
        decoration_url_for_motion(look, false)
            .and_then(|u| s.discord_remote_image_sized(&u, avatar_dim, scale))
    };
    if let Some(img) = dec_img {
        let dec_sz = (size * 1.2).round();
        let off = -((dec_sz - size) * 0.5);
        wrap = wrap.child(
            el().pin(Some(off), Some(off), None, None)
                .size(dec_sz, dec_sz)
                .pixels_fit(img.pixels(), SurfaceFit::Fit),
        );
    }
    if let Some(st) = status {
        let dot_sz = if size >= 32.0 {
            12.0
        } else {
            (size * 0.34).clamp(9.0, 12.0)
        };
        let border_w = if size >= 32.0 { 3.0 } else { 2.0 };
        wrap = wrap.child(
            el().pin(None, None, Some(-2.0), Some(-2.0))
                .size(dot_sz, dot_sz)
                .radius(dot_sz * 0.5)
                .fill(status_color(st))
                .border(border_w, ring_bg),
        );
    }
    wrap
}

fn mention_badge(count: i32, border_color: Option<Color>, _sc: f32) -> El {
    let label = if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    };
    let mut pill = el()
        .h(18.0)
        .min_w(18.0)
        .px(5.0)
        .radius(RADIUS_PILL)
        .fill(bad())
        .center()
        .child(text(label).font(tnum(type_label())).color(PRIMARY_FG));
    if let Some(bc) = border_color {
        pill = pill.border(2.0, bc);
    }
    pill
}

fn unread_dot_band(border_color: Color) -> El {
    el().size(12.0, 12.0)
        .radius(6.0)
        .fill(fg_muted())
        .border(2.0, border_color)
}

fn unread_dot_row(color: Color) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(color)
}

fn icon_btn(key: String, label: &'static str, active: bool, danger: bool, icon: El) -> El {
    let fill = if danger {
        bad().alpha(0.20)
    } else if active {
        selected_fill()
    } else {
        TRANSPARENT
    };
    let mut btn = el()
        .key(key)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(32.0, 32.0)
        .radius(RADIUS_PILL)
        .fill(fill)
        .hover(if danger {
            bad().alpha(0.32)
        } else {
            hover_fill()
        })
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .motion(SPRING_QUICK)
        .child(icon);
    if active {
        btn = btn.description("Active");
    }
    btn
}

fn card_surface() -> Color {
    exo_kit::surface_elevated_hi()
}

fn signed_out_view(s: &AppState) -> El {
    let state = s.discord.status.state.as_str();
    let mut card = panel_frame(
        col()
            .key("dc-signin-card")
            .w(440.0)
            .px(28.0)
            .py(28.0)
            .gap(16.0)
            .center(),
    )
    .child(
        el().size(48.0, 48.0)
            .radius(RADIUS_CARD)
            .fill(BG)
            .border(1.0, card_border())
            .center()
            .child(icon_chat(22.0, FG)),
    )
    .child(text("Discord in Exo").font(type_page()).color(FG))
    .child(
        text("Friends, voice rooms, direct messages, and servers right inside Exo.")
            .font(type_body())
            .color(fg_muted())
            .w_full()
            .wrap(),
    );

    if let Some(ref step) = s.discord.signin {
        match step.state.as_str() {
            "waiting" => {
                if let Some(ref url) = step.url {
                    card = card.child(qr_code_view(url, 208.0)).child(
                        text("Scan with the Discord app on your phone")
                            .font(type_control())
                            .color(FG),
                    );
                } else {
                    card = card.child(
                        text(
                            step.message
                                .clone()
                                .unwrap_or_else(|| "Generating sign-in code…".into()),
                        )
                        .font(type_body())
                        .color(fg_muted()),
                    );
                }
                card = card.child(
                    glass_button_opt("dc-signin-cancel", "Cancel", None, false)
                        .on_press(|s: &mut AppState| s.cancel_discord_signin()),
                );
            }
            "scanned" => {
                let who = step.user.as_deref().unwrap_or("your account");
                card = card
                    .child(
                        row()
                            .px(14.0)
                            .py(10.0)
                            .gap(8.0)
                            .radius(RADIUS_CARD)
                            .fill(good().alpha(0.14))
                            .border(1.0, good().alpha(0.35))
                            .center_y()
                            .child(el().size(8.0, 8.0).radius(4.0).fill(good()))
                            .child(
                                text(format!("Confirm sign-in on your phone for {who}"))
                                    .font(type_control())
                                    .color(FG)
                                    .wrap(),
                            ),
                    )
                    .child(
                        glass_button_opt("dc-signin-cancel", "Cancel", None, false)
                            .on_press(|s: &mut AppState| s.cancel_discord_signin()),
                    );
            }
            _ => {
                let msg = step
                    .message
                    .clone()
                    .unwrap_or_else(|| "Sign-in didn’t finish. Try again.".into());
                card = card
                    .child(text(msg).font(type_body()).color(bad()).w_full().wrap())
                    .child(
                        primary_button("dc-signin-retry", "Try again", None)
                            .on_press(|s: &mut AppState| s.start_discord_signin()),
                    );
            }
        }
    } else if state == "connecting" || (s.discord.status.signed_in && state != "error") {
        card = card
            .child(
                row()
                    .px(14.0)
                    .py(10.0)
                    .gap(8.0)
                    .radius(RADIUS_PILL)
                    .fill(BG)
                    .border(1.0, card_border())
                    .center_y()
                    .child(el().size(8.0, 8.0).radius(4.0).fill(warn()))
                    .child(
                        text("Connecting to Discord…")
                            .font(type_control())
                            .color(FG),
                    ),
            )
            .child(
                glass_button_opt(
                    "dc-reconnect",
                    "Refresh status",
                    Some(icon_refresh(14.0, FG)),
                    false,
                )
                .on_press(|s: &mut AppState| s.load_discord_room()),
            );
    } else {
        if let Some(ref err) = s.discord.status.message {
            card = card.child(
                text(err.clone())
                    .font(type_small())
                    .color(bad())
                    .w_full()
                    .wrap(),
            );
        }
        let mut actions = row().gap(10.0).center_y().child(
            primary_button("dc-signin-start", "Sign in with QR", None)
                .on_press(|s: &mut AppState| s.start_discord_signin()),
        );
        if state == "error" || state == "off" {
            actions = actions.child(
                glass_button_opt(
                    "dc-connect-btn",
                    "Reconnect",
                    Some(icon_refresh(14.0, FG)),
                    false,
                )
                .on_press(|s: &mut AppState| s.load_discord_room()),
            );
        }
        card = card.child(actions);

        if !s.discord.accounts.is_empty() {
            let mut acc_list = col()
                .w_full()
                .gap(6.0)
                .pt(6.0)
                .child(text("Saved accounts").font(type_small()).color(fg_muted()));
            for acc in &s.discord.accounts {
                let aid = acc.id.clone();
                acc_list = acc_list.child(
                    row()
                        .key(format!("dc-saved-acc-{}", acc.id))
                        .role("button")
                        .label(acc.name.clone())
                        .focusable(true)
                        .w_full()
                        .h(40.0)
                        .px(12.0)
                        .gap(10.0)
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .fill(BG)
                        .border(1.0, card_border())
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(SPRING_QUICK, SPRING_BASE)
                        .motion(SPRING_QUICK)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                        .hit()
                        .press_on_down()
                        .press_scale(ROW_PRESS_SCALE)
                        .on_press(move |s: &mut AppState| s.switch_discord_account(&aid))
                        .child(
                            text(acc.name.clone())
                                .font(type_control())
                                .color(FG)
                                .grow(1.0),
                        )
                        .child(text("Switch").font(type_small()).color(fg_muted())),
                );
            }
            card = card.child(acc_list);
        }
    }

    col()
        .key("dc-signed-out")
        .w_full()
        .h_full()
        .pt(64.0)
        .fill(BG)
        .center()
        .child(card)
}

fn guild_face(s: &AppState, guild: &DiscordGuild, face_sz: f32, radius: f32, scale: f32) -> El {
    let mut face = el()
        .size(face_sz, face_sz)
        .radius(radius)
        .continuous_corners()
        .clip_rounded(radius)
        .fill(monogram_fill(&guild.name))
        .center();
    if let Some(img) = guild
        .icon
        .as_deref()
        .and_then(|u| s.discord_remote_image_sized(u, 64.0, scale))
    {
        face = face.pixels_fit(img.pixels(), SurfaceFit::Fill);
    } else {
        face = glassy_ring(face.fill(BG))
            .child(text(initials(&guild.name)).font(type_section()).color(FG));
    }
    face
}

const SERVER_HOVER_ENTER_DELAY: Duration = Duration::from_millis(300);
const SERVER_HOVER_LEAVE_DELAY: Duration = Duration::from_millis(180);
const SERVER_HOVER_MAX_MEMBERS: usize = 5;

struct HoverVoiceChannel<'a> {
    id: &'a str,
    name: &'a str,
    locked: bool,
    user_limit: Option<i32>,
    member_count: usize,
    members: &'a [exo_rpc::DiscordVoiceMember],
}

fn guild_hover_voice_channels<'a>(
    s: &'a AppState,
    guild: &'a DiscordGuild,
) -> Vec<HoverVoiceChannel<'a>> {
    if let Some(chans) = s.discord.channels_by_guild.get(&guild.id) {
        return chans
            .channels
            .iter()
            .filter_map(|c| {
                if !matches!(c.kind.as_str(), "voice" | "stage") {
                    return None;
                }
                let members = c.members.as_deref()?;
                if members.is_empty() {
                    return None;
                }
                Some(HoverVoiceChannel {
                    id: c.id.as_str(),
                    name: c.name.as_str(),
                    locked: c.locked,
                    user_limit: c.user_limit,
                    member_count: members.len(),
                    members,
                })
            })
            .collect();
    }
    guild
        .voice_channels
        .iter()
        .filter_map(|c| {
            let member_count = (c.member_count.max(0) as usize).max(c.members.len());
            if member_count == 0 {
                return None;
            }
            Some(HoverVoiceChannel {
                id: c.id.as_str(),
                name: c.name.as_str(),
                locked: c.locked,
                user_limit: c.user_limit,
                member_count,
                members: c.members.as_slice(),
            })
        })
        .collect()
}

fn guild_voice_count(s: &AppState, guild: &DiscordGuild) -> usize {
    let from_channels: usize = guild_hover_voice_channels(s, guild)
        .iter()
        .map(|c| c.member_count)
        .sum();
    let my_voice_here = s.discord.voice.state != "off"
        && s.discord.voice.guild_id.as_deref() == Some(guild.id.as_str());
    (guild.in_voice.max(0) as usize)
        .max(from_channels)
        .max(usize::from(my_voice_here))
}

fn guild_accessible_label(s: &AppState, guild: &DiscordGuild) -> String {
    let count = guild_voice_count(s, guild);
    if count > 0 {
        format!("{}, {count} in voice", guild.name)
    } else {
        guild.name.clone()
    }
}

fn folder_display_name(item: &DiscordRailItem) -> String {
    item.name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "Folder".into())
}

fn folder_accessible_label(
    s: &AppState,
    item: &DiscordRailItem,
    guilds: &[&DiscordGuild],
) -> String {
    let name = folder_display_name(item);
    let count: usize = guilds.iter().map(|g| guild_voice_count(s, g)).sum();
    if count > 0 {
        format!("{name}, {count} in voice")
    } else {
        name
    }
}

fn server_hover_target_for_focus_key(key: &str) -> Option<DiscordServerHoverTarget> {
    if let Some(gid) = key.strip_prefix("dc-guild-tile-") {
        return Some(DiscordServerHoverTarget::Guild(gid.to_string()));
    }
    if let Some(fk) = key.strip_prefix("dc-folder-toggle-") {
        return Some(DiscordServerHoverTarget::Folder(fk.to_string()));
    }
    if let Some(fk) = key.strip_prefix("dc-folder-tile-") {
        return Some(DiscordServerHoverTarget::Folder(fk.to_string()));
    }
    if let Some(fk) = key.strip_prefix("dc-folder-") {
        return Some(DiscordServerHoverTarget::Folder(fk.to_string()));
    }
    None
}

fn attach_server_hover(
    s: &AppState,
    btn: El,
    target: DiscordServerHoverTarget,
    anchor_key: String,
    classic: bool,
) -> El {
    let card_open = s.discord.server_hover_card.is_some();
    let is_active = s
        .discord
        .server_hover_card
        .as_ref()
        .is_some_and(|c| c.target == target && c.anchor_key == anchor_key);
    let enter_delay = if card_open {
        Duration::ZERO
    } else {
        SERVER_HOVER_ENTER_DELAY
    };
    let target_hc = target.clone();
    let anchor_hc = anchor_key.clone();
    let mut out = btn
        .hover_delays(enter_delay, SERVER_HOVER_LEAVE_DELAY)
        .on_hover_change(move |s: &mut AppState, inside, tx| {
            s.hover_discord_server_icon(target_hc.clone(), anchor_hc.clone(), classic, inside, tx);
        });
    if card_open && !is_active {
        out = out.on_hover(move |s: &mut AppState| {
            s.switch_discord_server_hover_if_open(target.clone(), anchor_key.clone(), classic);
        });
    }
    out
}

fn band_active_indicator() -> El {
    row()
        .pin(Some(0.0), None, Some(0.0), Some(1.0))
        .justify_center()
        .inert()
        .child(el().w(20.0).h(3.0).radius(RADIUS_PILL).fill(FG))
}

fn band_guild_button(s: &AppState, guild: &DiscordGuild, sc: f32, scale: f32) -> El {
    let slot_sz = 52.0 * sc;
    let face_sz = 44.0 * sc;
    let active = s.discord.place == DiscordPlace::Servers
        && s.discord.active_guild_id.as_deref() == Some(guild.id.as_str());
    let gid = guild.id.clone();
    let gid_ctx = guild.id.clone();
    let tile_key = format!("dc-guild-tile-{}", guild.id);
    let face_r = if active { RADIUS_CARD } else { face_sz * 0.5 };
    let slot_r = if active { RADIUS_CARD } else { RADIUS_PILL };

    let mut btn = el()
        .key(tile_key.clone())
        .role("button")
        .label(guild_accessible_label(s, guild))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(slot_sz, slot_sz)
        .radius(slot_r)
        .continuous_corners()
        .fill(if active { selected_fill() } else { TRANSPARENT })
        .border(1.0, if active { FG.alpha(0.24) } else { TRANSPARENT })
        .hover(if active { subtle_fill() } else { hover_fill() })
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .on_press(move |s: &mut AppState| s.open_discord_guild(&gid))
        .on_secondary_press(move |s: &mut AppState, p, _| {
            s.close_discord_server_hover();
            if let Some(g) = s.discord.home.guilds.iter().find(|g| g.id == gid_ctx) {
                s.open_context_menu(
                    ContextMenuTarget::DiscordServer {
                        guild_id: g.id.clone(),
                        name: g.name.clone(),
                        muted: g.muted,
                        owner: g.owner,
                        icon: g.icon.clone(),
                    },
                    p.x,
                    p.y,
                );
            }
        })
        .child(
            el().opacity(if guild.muted && !active { 0.5 } else { 1.0 })
                .child(guild_face(s, guild, face_sz, face_r, scale)),
        );

    if active {
        btn = btn.description("Selected").child(band_active_indicator());
    }

    let badge_border = BG;
    if guild.mentions > 0 {
        btn = btn.child(
            el().pin(Some(4.0 + face_sz - 14.0), Some(1.0), None, None)
                .child(mention_badge(guild.mentions, Some(badge_border), sc)),
        );
    } else if guild.unread && !guild.muted {
        btn = btn.child(
            el().pin(Some(4.0 + face_sz - 12.0), Some(1.0), None, None)
                .child(unread_dot_band(badge_border)),
        );
    }

    if guild_voice_count(s, guild) > 0 {
        btn = btn.child(
            el().pin(Some(0.0), None, None, Some(0.0))
                .size(20.0, 20.0)
                .radius(10.0)
                .fill(good())
                .border(2.0, badge_border)
                .center()
                .child(icon_volume(11.0, PRIMARY_FG)),
        );
    }

    attach_server_hover(
        s,
        btn,
        DiscordServerHoverTarget::Guild(guild.id.clone()),
        tile_key,
        false,
    )
}

fn band_folder_tile(
    s: &AppState,
    item: &DiscordRailItem,
    guilds: &[&DiscordGuild],
    idx: usize,
    sc: f32,
    scale: f32,
) -> El {
    let slot_sz = 52.0 * sc;
    let face_sz = 44.0 * sc;
    let folder_key = item.id.clone().unwrap_or_else(|| format!("folder-{idx}"));
    let contains_active = s.discord.place == DiscordPlace::Servers
        && s.discord
            .active_guild_id
            .as_deref()
            .is_some_and(|aid| guilds.iter().any(|g| g.id == aid));
    let expanded = contains_active || s.discord.expanded_folders.contains(&folder_key);
    let accessible = folder_accessible_label(s, item, guilds);

    if expanded {
        let fk = folder_key.clone();
        let toggle_key = format!("dc-folder-toggle-{folder_key}");
        let toggle_btn = attach_server_hover(
            s,
            el().key(toggle_key.clone())
                .role("button")
                .label(accessible)
                .expanded(true)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .hit()
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .size(36.0, face_sz)
                .radius(RADIUS_SMALL)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .motion(SPRING_QUICK)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .center()
                .on_press(move |s: &mut AppState| s.toggle_discord_folder(&fk))
                .child(icon_folder(16.0, fg_muted())),
            DiscordServerHoverTarget::Folder(folder_key.clone()),
            toggle_key,
            false,
        );
        let mut group = row()
            .key(format!("dc-folder-open-{folder_key}"))
            .gap(4.0)
            .center_y()
            .pl(2.0)
            .pr(4.0)
            .radius(RADIUS_CARD)
            .fill(BG)
            .border(1.0, hairline())
            .child(toggle_btn);
        for g in guilds {
            group = group.child(band_guild_button(s, g, sc, scale));
        }
        return group;
    }

    let mentions: i32 = guilds.iter().map(|g| g.mentions).sum();
    let unread = guilds.iter().any(|g| g.unread && !g.muted);
    let in_voice = guilds.iter().any(|g| guild_voice_count(s, g) > 0);
    let all_muted = guilds.iter().all(|g| g.muted);
    let mini_sz = ((face_sz - 12.0) * 0.5).floor().max(12.0);
    let mut mini_grid = el().w(mini_sz * 2.0 + 2.0).equal_columns(2).gaps(2.0, 2.0);
    for g in guilds.iter().take(4) {
        let mut cell = el()
            .size(mini_sz, mini_sz)
            .radius(mini_sz * 0.5)
            .clip_rounded(mini_sz * 0.5)
            .fill(monogram_fill(&g.name))
            .center();
        if let Some(img) = g
            .icon
            .as_deref()
            .and_then(|u| s.discord_remote_image_sized(u, 64.0, scale))
        {
            cell = cell.pixels_fit(img.pixels(), SurfaceFit::Fill);
        } else {
            cell = cell.child(text(initials(&g.name)).font(type_label()).color(FG));
        }
        mini_grid = mini_grid.child(cell);
    }

    let fk = folder_key.clone();
    let tile_key = format!("dc-folder-{folder_key}");
    let face = glassy_ring(
        el().size(face_sz, face_sz)
            .radius(face_sz * 0.5)
            .clip_rounded(face_sz * 0.5)
            .fill(BG)
            .center()
            .child(mini_grid),
    );
    let mut btn = el()
        .key(tile_key.clone())
        .role("button")
        .label(accessible)
        .expanded(false)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(slot_sz, slot_sz)
        .radius(RADIUS_PILL)
        .fill(TRANSPARENT)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .on_press(move |s: &mut AppState| s.toggle_discord_folder(&fk))
        .child(el().opacity(if all_muted { 0.5 } else { 1.0 }).child(face));

    if mentions > 0 {
        btn = btn.child(
            el().pin(Some(4.0 + face_sz - 14.0), Some(1.0), None, None)
                .child(mention_badge(mentions, Some(BG), sc)),
        );
    } else if unread {
        btn = btn.child(
            el().pin(Some(4.0 + face_sz - 12.0), Some(1.0), None, None)
                .child(unread_dot_band(BG)),
        );
    }

    if in_voice {
        btn = btn.child(
            el().pin(Some(0.0), None, None, Some(0.0))
                .size(20.0, 20.0)
                .radius(10.0)
                .fill(good())
                .border(2.0, BG)
                .center()
                .child(icon_volume(11.0, PRIMARY_FG)),
        );
    }

    attach_server_hover(
        s,
        btn,
        DiscordServerHoverTarget::Folder(folder_key),
        tile_key,
        false,
    )
}

#[derive(Clone)]
enum ServerStripEntry {
    Folder(usize),
    Guild(String),
    Add,
}

fn collect_server_strip_entries(s: &AppState) -> Vec<ServerStripEntry> {
    let guild_ids: HashSet<&str> = s
        .discord
        .home
        .guilds
        .iter()
        .map(|g| g.id.as_str())
        .collect();
    let mut placed: HashSet<&str> = HashSet::new();
    let mut entries = Vec::new();
    for (idx, item) in s.discord.home.rail.iter().enumerate() {
        let members: Vec<&str> = item
            .guild_ids
            .iter()
            .filter_map(|id| guild_ids.contains(id.as_str()).then_some(id.as_str()))
            .collect();
        if members.is_empty() {
            continue;
        }
        for id in &members {
            placed.insert(*id);
        }
        if item.id.is_some() && members.len() > 1 {
            entries.push(ServerStripEntry::Folder(idx));
        } else {
            for id in members {
                entries.push(ServerStripEntry::Guild(id.to_string()));
            }
        }
    }
    for g in &s.discord.home.guilds {
        if !placed.contains(g.id.as_str()) {
            entries.push(ServerStripEntry::Guild(g.id.clone()));
        }
    }
    entries.push(ServerStripEntry::Add);
    entries
}

fn collect_server_strip_focus_targets(s: &AppState) -> Vec<(String, String)> {
    let entries = collect_server_strip_entries(s);
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            ServerStripEntry::Folder(idx) => {
                let Some(item) = s.discord.home.rail.get(idx) else {
                    continue;
                };
                let fk = item.id.clone().unwrap_or_else(|| format!("folder-{idx}"));
                let members: Vec<&str> = item
                    .guild_ids
                    .iter()
                    .filter(|id| s.discord.home.guilds.iter().any(|g| g.id == **id))
                    .map(String::as_str)
                    .collect();
                if members.is_empty() {
                    continue;
                }
                let contains_active = s.discord.place == DiscordPlace::Servers
                    && s.discord
                        .active_guild_id
                        .as_deref()
                        .is_some_and(|aid| members.contains(&aid));
                if contains_active || s.discord.expanded_folders.contains(&fk) {
                    let row_key = format!("dc-folder-open-{fk}");
                    let toggle_key = format!("dc-folder-toggle-{fk}");
                    out.push((toggle_key.clone(), format!("{row_key}/{toggle_key}")));
                    for gid in members {
                        let tile_key = format!("dc-guild-tile-{gid}");
                        out.push((tile_key.clone(), format!("{row_key}/{tile_key}")));
                    }
                } else {
                    let key = format!("dc-folder-{fk}");
                    out.push((key.clone(), key));
                }
            }
            ServerStripEntry::Guild(gid) => {
                let key = format!("dc-guild-tile-{gid}");
                out.push((key.clone(), key));
            }
            ServerStripEntry::Add => {
                out.push(("dc-band-add-server".into(), "dc-band-add-server".into()));
            }
        }
    }
    out
}

fn hover_card_channel_keys(s: &AppState) -> Vec<String> {
    let Some(card) = s.discord.server_hover_card.as_ref() else {
        return Vec::new();
    };
    let mut keys = Vec::new();
    match &card.target {
        DiscordServerHoverTarget::Guild(gid) => {
            if let Some(g) = s.discord.home.guilds.iter().find(|g| g.id == *gid) {
                for ch in guild_hover_voice_channels(s, g) {
                    keys.push(format!("dc-hover-vc-{gid}-{}", ch.id));
                }
            }
        }
        DiscordServerHoverTarget::Folder(fk) => {
            if let Some(item) = find_folder_item(s, fk) {
                for gid in &item.guild_ids {
                    if let Some(g) = s.discord.home.guilds.iter().find(|g| g.id == *gid) {
                        for ch in guild_hover_voice_channels(s, g) {
                            keys.push(format!("dc-hover-vc-{gid}-{}", ch.id));
                        }
                    }
                }
            }
        }
    }
    keys
}

fn find_folder_item<'a>(s: &'a AppState, folder_key: &str) -> Option<&'a DiscordRailItem> {
    s.discord
        .home
        .rail
        .iter()
        .enumerate()
        .find(|(idx, item)| {
            item.id.as_deref() == Some(folder_key) || format!("folder-{idx}") == folder_key
        })
        .map(|(_, item)| item)
}

fn handle_server_band_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape && s.close_discord_server_hover() {
        return true;
    }
    if ev.mods.ctrl || ev.mods.alt || ev.mods.cmd {
        return false;
    }
    let targets = collect_server_strip_focus_targets(s);
    if targets.is_empty() {
        return false;
    }
    let focused = tx.focused();
    let current = focused.and_then(|k| targets.iter().position(|(fk, _)| fk == k));
    if ev.key == Key::Down && !ev.mods.shift && current.is_some() {
        if let Some(first_vc) = hover_card_channel_keys(s).into_iter().next() {
            tx.focus_when_shown(first_vc, true);
            tx.live_only();
            return true;
        }
        return false;
    }
    if ev.key == Key::Tab {
        let next_idx = if ev.mods.shift {
            match current {
                Some(i) if i > 0 => Some(i - 1),
                Some(_) => {
                    if !s.close_discord_server_hover() {
                        tx.live_only();
                    }
                    return false;
                }
                None if matches!(focused, Some("dc-band-inbox" | "dc-band-scroll-right")) => {
                    Some(targets.len() - 1)
                }
                None => return false,
            }
        } else {
            match current {
                Some(i) if i + 1 < targets.len() => Some(i + 1),
                Some(_) => {
                    if !s.close_discord_server_hover() {
                        tx.live_only();
                    }
                    return false;
                }
                None if matches!(focused, Some("dc-band-shop" | "dc-band-scroll-left")) => Some(0),
                None => return false,
            }
        };
        let Some(idx) = next_idx else {
            return false;
        };
        let (focus_key, scroll_path) = &targets[idx];
        s.discord.band_scroll_target = None;
        tx.scroll_into_view_in("dc-band-strip", scroll_path.clone());
        tx.focus_when_shown(focus_key.clone(), true);
        if let Some(target) = server_hover_target_for_focus_key(focus_key) {
            s.focus_discord_server_hover(target, focus_key.clone(), false);
        } else if !s.close_discord_server_hover() {
            tx.live_only();
        }
        return true;
    }
    if ev.mods.shift {
        return false;
    }
    let next_idx = match ev.key {
        Key::Left => current.map(|i| i.saturating_sub(1)),
        Key::Right => current.map(|i| (i + 1).min(targets.len() - 1)),
        Key::Home if current.is_some() => Some(0),
        Key::End if current.is_some() => Some(targets.len() - 1),
        _ => None,
    };
    let Some(idx) = next_idx else {
        return false;
    };
    let (focus_key, scroll_path) = &targets[idx];
    s.discord.band_scroll_target = None;
    tx.scroll_into_view_in("dc-band-strip", scroll_path.clone());
    tx.focus_when_shown(focus_key.clone(), true);
    if let Some(target) = server_hover_target_for_focus_key(focus_key) {
        s.focus_discord_server_hover(target, focus_key.clone(), false);
    } else if !s.close_discord_server_hover() {
        tx.live_only();
    }
    true
}

fn collect_classic_rail_focus_targets(s: &AppState) -> Vec<(String, String)> {
    let entries = collect_server_strip_entries(s);
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            ServerStripEntry::Folder(idx) => {
                let Some(item) = s.discord.home.rail.get(idx) else {
                    continue;
                };
                let fk = item.id.clone().unwrap_or_else(|| format!("folder-{idx}"));
                let members: Vec<&str> = item
                    .guild_ids
                    .iter()
                    .filter(|id| s.discord.home.guilds.iter().any(|g| g.id == **id))
                    .map(String::as_str)
                    .collect();
                if members.is_empty() {
                    continue;
                }
                let contains_active = s.discord.place == DiscordPlace::Servers
                    && s.discord
                        .active_guild_id
                        .as_deref()
                        .is_some_and(|aid| members.contains(&aid));
                if contains_active || s.discord.expanded_folders.contains(&fk) {
                    let row_key = format!("dc-folder-open-{fk}");
                    let toggle_key = format!("dc-folder-toggle-{fk}");
                    out.push((toggle_key.clone(), format!("{row_key}/{toggle_key}")));
                    for gid in members {
                        let tile_key = format!("dc-guild-tile-{gid}");
                        out.push((tile_key.clone(), format!("{row_key}/{tile_key}")));
                    }
                } else {
                    let key = format!("dc-folder-tile-{fk}");
                    out.push((key.clone(), key));
                }
            }
            ServerStripEntry::Guild(gid) => {
                let key = format!("dc-guild-tile-{gid}");
                let path = format!("dc-classic-slot-guild-{gid}/{key}");
                out.push((key, path));
            }
            ServerStripEntry::Add => {}
        }
    }
    out
}

fn handle_classic_rail_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape && s.close_discord_server_hover() {
        return true;
    }
    if ev.mods.ctrl || ev.mods.alt || ev.mods.cmd {
        return false;
    }
    let targets = collect_classic_rail_focus_targets(s);
    if targets.is_empty() {
        return false;
    }
    let focused = tx.focused();
    let current = focused.and_then(|k| targets.iter().position(|(fk, _)| fk == k));
    if ev.key == Key::Right && !ev.mods.shift && current.is_some() {
        if let Some(first_vc) = hover_card_channel_keys(s).into_iter().next() {
            tx.focus_when_shown(first_vc, true);
            tx.live_only();
            return true;
        }
        return false;
    }
    if ev.key == Key::Tab {
        let next_idx = if ev.mods.shift {
            match current {
                Some(i) if i > 0 => Some(i - 1),
                Some(_) => {
                    if !s.close_discord_server_hover() {
                        tx.live_only();
                    }
                    return false;
                }
                None if focused == Some("dc-band-add-server") => Some(targets.len() - 1),
                None => return false,
            }
        } else {
            match current {
                Some(i) if i + 1 < targets.len() => Some(i + 1),
                Some(_) => {
                    if !s.close_discord_server_hover() {
                        tx.live_only();
                    }
                    return false;
                }
                None if focused == Some("dc-band-shop") => Some(0),
                None => return false,
            }
        };
        let Some(idx) = next_idx else {
            return false;
        };
        let (focus_key, scroll_path) = &targets[idx];
        tx.scroll_into_view_in("dc-classic-server-list", scroll_path.clone());
        tx.focus_when_shown(focus_key.clone(), true);
        if let Some(target) = server_hover_target_for_focus_key(focus_key) {
            s.focus_discord_server_hover(target, focus_key.clone(), true);
        } else if !s.close_discord_server_hover() {
            tx.live_only();
        }
        return true;
    }
    if ev.mods.shift {
        return false;
    }
    let next_idx = match ev.key {
        Key::Up => current.map(|i| i.saturating_sub(1)),
        Key::Down => current.map(|i| (i + 1).min(targets.len() - 1)),
        Key::Home if current.is_some() => Some(0),
        Key::End if current.is_some() => Some(targets.len() - 1),
        _ => None,
    };
    let Some(idx) = next_idx else {
        return false;
    };
    let (focus_key, scroll_path) = &targets[idx];
    tx.scroll_into_view_in("dc-classic-server-list", scroll_path.clone());
    tx.focus_when_shown(focus_key.clone(), true);
    if let Some(target) = server_hover_target_for_focus_key(focus_key) {
        s.focus_discord_server_hover(target, focus_key.clone(), true);
    } else if !s.close_discord_server_hover() {
        tx.live_only();
    }
    true
}

fn server_band(s: &AppState, sc: f32, scale: f32) -> El {
    let slot_sz = 52.0 * sc;
    let face_sz = 44.0 * sc;
    let home_active = s.discord.place != DiscordPlace::Servers && !s.discord.shop_open;
    let shop_active = s.discord.shop_open;

    let dm_mentions = s.discord.total_dm_mentions();
    let dm_unread = s.discord.unread_dm_count() > 0;

    let mut home_btn = el()
        .key("dc-place-home")
        .role("button")
        .label("Home")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(slot_sz, slot_sz)
        .radius(if home_active {
            RADIUS_CARD
        } else {
            RADIUS_PILL
        })
        .continuous_corners()
        .fill(if home_active {
            selected_fill()
        } else {
            TRANSPARENT
        })
        .border(
            1.0,
            if home_active {
                FG.alpha(0.24)
            } else {
                TRANSPARENT
            },
        )
        .hover(if home_active {
            subtle_fill()
        } else {
            hover_fill()
        })
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .on_press(|s: &mut AppState| s.open_discord_place(DiscordPlace::Home))
        .child(
            glassy_ring(
                el().size(face_sz, face_sz)
                    .radius(if home_active {
                        RADIUS_CARD
                    } else {
                        face_sz * 0.5
                    })
                    .continuous_corners()
                    .fill(BG)
                    .center(),
            )
            .child(icon_home(20.0, FG)),
        );
    if home_active {
        home_btn = home_btn
            .description("Selected")
            .child(band_active_indicator());
    }

    let home_badge_border = BG;
    if dm_mentions > 0 {
        home_btn = home_btn.child(
            el().pin(Some(4.0 + face_sz - 14.0), Some(1.0), None, None)
                .child(mention_badge(dm_mentions, Some(home_badge_border), sc)),
        );
    } else if dm_unread {
        home_btn = home_btn.child(
            el().pin(Some(4.0 + face_sz - 9.0), Some(3.0), None, None)
                .child(unread_dot_band(home_badge_border)),
        );
    }

    let mut shop_btn = el()
        .key("dc-band-shop")
        .role("button")
        .label("Shop")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(slot_sz, slot_sz)
        .radius(if shop_active {
            RADIUS_CARD
        } else {
            RADIUS_PILL
        })
        .continuous_corners()
        .fill(if shop_active {
            selected_fill()
        } else {
            TRANSPARENT
        })
        .border(
            1.0,
            if shop_active {
                FG.alpha(0.24)
            } else {
                TRANSPARENT
            },
        )
        .hover(if shop_active {
            subtle_fill()
        } else {
            hover_fill()
        })
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .on_press(|s: &mut AppState| {
            s.discord.shop_open = !s.discord.shop_open;
            if s.discord.shop_open {
                s.discord.place = DiscordPlace::Home;
                s.discord.active_guild_id = None;
                s.load_discord_shop(false);
            } else {
                s.discord.admin.pause_shop_animations();
            }
        })
        .child(
            glassy_ring(
                el().size(face_sz, face_sz)
                    .radius(if shop_active {
                        RADIUS_CARD
                    } else {
                        face_sz * 0.5
                    })
                    .continuous_corners()
                    .fill(BG)
                    .center(),
            )
            .child(icon_shop(20.0, if shop_active { FG } else { fg_muted() })),
        );
    if shop_active {
        shop_btn = shop_btn
            .description("Selected")
            .child(band_active_indicator());
    }

    let entries = Rc::new(collect_server_strip_entries(s));
    let count = entries.len();
    let entries_k = Rc::clone(&entries);
    let entries_b = Rc::clone(&entries);
    let band_scroll = s.discord.band_scroll.clone();
    let strip_h = slot_sz + 12.0;
    let tile_stride = slot_sz + 8.0;
    let arrow_fade = Transition::asymmetric(Transition::opacity(), Transition::opacity())
        .springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK));

    let strip = row()
        .key("dc-band-strip")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .hit()
        .scroll_x()
        .scroll_edge_fade(28.0)
        .scroll_margin(24.0)
        .py(6.0)
        .center_y()
        .on_wheel(|s: &mut AppState, ev, tx| s.wheel_discord_band(ev, tx))
        .on_scroll_offset(move |pos| band_scroll.set(pos))
        .on_layout_tx(|s: &mut AppState, _, tx| s.sync_discord_band_scroll(tx))
        .on_visible(|s: &mut AppState, visible, tx| {
            if !visible {
                s.discord.band_revealed_guild = None;
                s.discord.band_scroll_target = None;
                if !s.close_discord_server_hover() {
                    tx.live_only();
                }
            } else if s.discord.place == DiscordPlace::Servers
                && let Some(gid) = s.discord.active_guild_id.clone()
                && s.discord.band_revealed_guild.as_deref() != Some(gid.as_str())
            {
                s.reveal_discord_band_guild(&gid, tx);
            } else {
                tx.live_only();
            }
        })
        .child(
            row()
                .h(slot_sz)
                .gap(8.0)
                .center_y()
                .on_layout_tx(|s: &mut AppState, _, tx| s.sync_discord_band_scroll(tx))
                .virtual_cols(
                    count,
                    tile_stride,
                    move |s: &AppState, i| match entries_k.get(i) {
                        Some(ServerStripEntry::Folder(idx)) => {
                            let item = s.discord.home.rail.get(*idx);
                            let fk = item
                                .and_then(|it| it.id.clone())
                                .unwrap_or_else(|| format!("folder-{idx}"));
                            let contains_active = s.discord.place == DiscordPlace::Servers
                                && s.discord.active_guild_id.as_deref().is_some_and(|aid| {
                                    item.is_some_and(|it| it.guild_ids.iter().any(|g| g == aid))
                                });
                            if contains_active || s.discord.expanded_folders.contains(&fk) {
                                Cow::Owned(format!("dc-folder-open-{fk}"))
                            } else {
                                Cow::Owned(format!("dc-folder-{fk}"))
                            }
                        }
                        Some(ServerStripEntry::Guild(gid)) => {
                            Cow::Owned(format!("dc-guild-tile-{gid}"))
                        }
                        Some(ServerStripEntry::Add) => Cow::Borrowed("dc-band-add-server"),
                        None => Cow::Borrowed("missing"),
                    },
                    move |s: &AppState, i| match entries_b.get(i) {
                        Some(ServerStripEntry::Folder(idx)) => {
                            let Some(item) = s.discord.home.rail.get(*idx) else {
                                return el();
                            };
                            let members: Vec<&DiscordGuild> = item
                                .guild_ids
                                .iter()
                                .filter_map(|id| s.discord.home.guilds.iter().find(|g| g.id == *id))
                                .collect();
                            if members.is_empty() {
                                el()
                            } else {
                                band_folder_tile(s, item, &members, *idx, sc, scale)
                            }
                        }
                        Some(ServerStripEntry::Guild(gid)) => s
                            .discord
                            .home
                            .guilds
                            .iter()
                            .find(|g| g.id == *gid)
                            .map(|g| band_guild_button(s, g, sc, scale))
                            .unwrap_or_else(el),
                        Some(ServerStripEntry::Add) => el()
                            .key("dc-band-add-server")
                            .role("button")
                            .label("Add a server")
                            .cursor(Cursor::Pointer)
                            .focusable(true)
                            .hit()
                            .press_on_down()
                            .press_scale(PRESS_SCALE)
                            .size(slot_sz, slot_sz)
                            .radius(RADIUS_PILL)
                            .fill(TRANSPARENT)
                            .hover(hover_fill())
                            .press(pressed_fill())
                            .hover_motion(SPRING_QUICK, SPRING_BASE)
                            .motion(SPRING_QUICK)
                            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                            .center()
                            .on_press(|s: &mut AppState| {
                                s.notice = Some("Join or create a server in Discord.".into());
                            })
                            .child(
                                glassy_ring(
                                    el().size(face_sz, face_sz)
                                        .radius(face_sz * 0.5)
                                        .fill(BG)
                                        .center(),
                                )
                                .child(icon_plus(20.0, FG)),
                            ),
                        None => el(),
                    },
                ),
        );

    let mut strip_wrap = row()
        .key("dc-band-strip-wrap")
        .grow(1.0)
        .min_w(0.0)
        .h(strip_h)
        .gap(6.0)
        .center_y()
        .hit()
        .on_layout_tx(|s: &mut AppState, r, tx| {
            let w = r[2];
            if (s.discord.band_wrap_width - w).abs() > 0.5 {
                s.discord.band_wrap_width = w;
                s.sync_discord_band_scroll(tx);
            } else {
                tx.live_only();
            }
        })
        .on_wheel(|s: &mut AppState, ev, tx| s.wheel_discord_band(ev, tx));

    if s.discord.band_can_left {
        strip_wrap = strip_wrap.child(
            IconBtn::secondary(
                "dc-band-scroll-left",
                "Show earlier servers",
                icon_chevron_left(14.0, FG),
            )
            .compact()
            .on_press_tx(move |s: &mut AppState, tx| {
                s.page_discord_band(-1.0, tile_stride, tx);
            })
            .transition(arrow_fade)
            .focus_return("dc-band-scroll-right"),
        );
    }

    strip_wrap = strip_wrap.child(strip);

    if s.discord.band_can_right {
        strip_wrap = strip_wrap.child(
            IconBtn::secondary(
                "dc-band-scroll-right",
                "Show more servers",
                icon_chevron_right(14.0, FG),
            )
            .compact()
            .on_press_tx(move |s: &mut AppState, tx| {
                s.page_discord_band(1.0, tile_stride, tx);
            })
            .transition(arrow_fade)
            .focus_return("dc-band-scroll-left"),
        );
    }

    let inbox_btn = icon_btn(
        "dc-band-inbox".into(),
        "Open inbox",
        s.discord.inbox_open,
        false,
        icon_inbox(18.0, if s.discord.inbox_open { FG } else { fg_muted() }),
    )
    .on_press(|s: &mut AppState| {
        if s.discord.inbox_open {
            s.discord.inbox_open = false;
        } else {
            s.open_discord_inbox(crate::discord_chat_state::InboxTab::ForYou);
        }
    });

    let mut band = panel_frame(
        row()
            .key("dc-server-band")
            .w_full()
            .py(10.0)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .hit(),
    )
    .on_wheel(|s: &mut AppState, ev, tx| s.wheel_discord_band(ev, tx))
    .on_key(|s: &mut AppState, ev, tx| handle_server_band_key(s, ev, tx))
    .child(
        row()
            .gap(8.0)
            .center_y()
            .child(home_btn)
            .child(shop_btn)
            .child(el().w(1.0).h(28.0).mx(2.0).fill(hairline())),
    )
    .child(strip_wrap)
    .child(row().pl(4.0).gap(6.0).center_y().child(inbox_btn));

    if s.discord.place == DiscordPlace::Servers
        && let Some(gid) = s.discord.active_guild_id.clone()
        && s.discord.band_revealed_guild.as_deref() != Some(gid.as_str())
    {
        band = band.child(
            el().key(format!("dc-band-reveal-{gid}"))
                .pin(Some(0.0), Some(0.0), None, None)
                .size(0.0, 0.0)
                .inert()
                .transition(Transition::none())
                .on_layout_tx(move |s: &mut AppState, _, tx| {
                    s.reveal_discord_band_guild(&gid, tx);
                }),
        );
    }

    band
}

fn classic_rail_pill(active: bool, unread: bool) -> Option<El> {
    if active {
        Some(
            el().pin(Some(0.0), None, None, None)
                .size(3.5, 32.0)
                .radius(2.0)
                .fill(FG)
                .inert(),
        )
    } else if unread {
        Some(
            el().pin(Some(0.0), None, None, None)
                .size(3.5, 8.0)
                .radius(2.0)
                .fill(FG.alpha(0.75))
                .inert(),
        )
    } else {
        None
    }
}

fn classic_guild_button(s: &AppState, guild: &DiscordGuild, sc: f32, scale: f32) -> El {
    let face_sz = 44.0 * sc;
    let active = s.discord.place == DiscordPlace::Servers
        && s.discord.active_guild_id.as_deref() == Some(guild.id.as_str());
    let unread = guild.unread && !guild.muted;
    let gid = guild.id.clone();
    let gid_ctx = guild.id.clone();
    let tile_key = format!("dc-guild-tile-{}", guild.id);

    let radius = if active { RADIUS_CARD } else { face_sz * 0.5 };
    let mut face = el()
        .size(face_sz, face_sz)
        .radius(radius)
        .continuous_corners()
        .clip_rounded(radius)
        .fill(if active {
            selected_fill()
        } else {
            monogram_fill(&guild.name)
        })
        .border(
            1.0,
            if active {
                FG.alpha(0.28)
            } else {
                exo_kit::card_border()
            },
        )
        .center();
    if let Some(img) = guild
        .icon
        .as_deref()
        .and_then(|u| s.discord_remote_image_sized(u, 64.0, scale))
    {
        face = face.pixels_fit(img.pixels(), SurfaceFit::Fill);
    } else {
        face = face.child(text(initials(&guild.name)).font(type_section()).color(FG));
    }

    let mut btn = el()
        .key(tile_key.clone())
        .role("button")
        .label(guild_accessible_label(s, guild))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .hover_group()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(face_sz, face_sz)
        .radius(radius)
        .continuous_corners()
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .on_press(move |s: &mut AppState| s.open_discord_guild(&gid))
        .on_secondary_press(move |s: &mut AppState, p, _| {
            s.close_discord_server_hover();
            if let Some(g) = s.discord.home.guilds.iter().find(|g| g.id == gid_ctx) {
                s.open_context_menu(
                    ContextMenuTarget::DiscordServer {
                        guild_id: g.id.clone(),
                        name: g.name.clone(),
                        muted: g.muted,
                        owner: g.owner,
                        icon: g.icon.clone(),
                    },
                    p.x,
                    p.y,
                );
            }
        })
        .child(
            el().opacity(if guild.muted && !active { 0.55 } else { 1.0 })
                .child(face),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(radius)
                .continuous_corners()
                .fill(hover_fill())
                .border(1.0, FG.alpha(0.18))
                .group_opacity(0.0, 1.0)
                .inert(),
        );

    if active {
        btn = btn.description("Selected");
    }
    if guild.mentions > 0 {
        btn = btn.child(
            el().pin(None, Some(-2.0), Some(-2.0), None)
                .child(mention_badge(guild.mentions, Some(BG), sc)),
        );
    }
    if guild_voice_count(s, guild) > 0 {
        btn = btn.child(
            el().pin(None, None, Some(-2.0), Some(-2.0))
                .size(18.0, 18.0)
                .radius(9.0)
                .fill(good())
                .border(2.0, BG)
                .center()
                .child(icon_volume(10.0, PRIMARY_FG)),
        );
    }

    let btn = attach_server_hover(
        s,
        btn,
        DiscordServerHoverTarget::Guild(guild.id.clone()),
        tile_key,
        true,
    );

    row()
        .w_full()
        .h(face_sz + 4.0)
        .center()
        .children(classic_rail_pill(active, unread))
        .child(btn)
}

fn classic_folder_tile(
    s: &AppState,
    item: &DiscordRailItem,
    guilds: &[&DiscordGuild],
    idx: usize,
    sc: f32,
    scale: f32,
) -> El {
    let face_sz = 44.0 * sc;
    let folder_key = item.id.clone().unwrap_or_else(|| format!("folder-{idx}"));
    let contains_active = s.discord.place == DiscordPlace::Servers
        && s.discord
            .active_guild_id
            .as_deref()
            .is_some_and(|aid| guilds.iter().any(|g| g.id == aid));
    let expanded = contains_active || s.discord.expanded_folders.contains(&folder_key);
    let accessible = folder_accessible_label(s, item, guilds);

    if expanded {
        let fk = folder_key.clone();
        let toggle_key = format!("dc-folder-toggle-{folder_key}");
        let toggle_btn = attach_server_hover(
            s,
            el().key(toggle_key.clone())
                .role("button")
                .label(accessible)
                .expanded(true)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .hit()
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .size(40.0, 32.0)
                .radius(RADIUS_SMALL)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .motion(SPRING_QUICK)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .center()
                .on_press(move |s: &mut AppState| s.toggle_discord_folder(&fk))
                .child(icon_folder(16.0, fg_muted())),
            DiscordServerHoverTarget::Folder(folder_key.clone()),
            toggle_key,
            true,
        );
        let mut group = col()
            .key(format!("dc-folder-open-{folder_key}"))
            .w(54.0)
            .py(4.0)
            .gap(4.0)
            .items_center()
            .radius(RADIUS_PANEL)
            .fill(BG)
            .border(1.0, hairline())
            .child(toggle_btn);
        for g in guilds {
            group = group.child(classic_guild_button(s, g, sc, scale));
        }
        return group;
    }

    let mentions: i32 = guilds.iter().map(|g| g.mentions).sum();
    let unread = guilds.iter().any(|g| g.unread && !g.muted);
    let in_voice = guilds.iter().any(|g| guild_voice_count(s, g) > 0);
    let all_muted = guilds.iter().all(|g| g.muted);
    let mini_sz = ((face_sz - 12.0) * 0.5).floor().max(12.0);
    let mut mini_grid = el().w(mini_sz * 2.0 + 2.0).equal_columns(2).gaps(2.0, 2.0);
    for g in guilds.iter().take(4) {
        let mut cell = el()
            .size(mini_sz, mini_sz)
            .radius(mini_sz * 0.5)
            .clip_rounded(mini_sz * 0.5)
            .fill(monogram_fill(&g.name))
            .center();
        if let Some(img) = g
            .icon
            .as_deref()
            .and_then(|u| s.discord_remote_image_sized(u, 64.0, scale))
        {
            cell = cell.pixels_fit(img.pixels(), SurfaceFit::Fill);
        } else {
            cell = cell.child(text(initials(&g.name)).font(type_label()).color(FG));
        }
        mini_grid = mini_grid.child(cell);
    }

    let fk = folder_key.clone();
    let tile_key = format!("dc-folder-tile-{folder_key}");
    let mut btn = el()
        .key(tile_key.clone())
        .role("button")
        .label(accessible)
        .expanded(false)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(face_sz, face_sz)
        .radius(RADIUS_CARD)
        .fill(BG)
        .border(1.0, exo_kit::card_border())
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .on_press(move |s: &mut AppState| s.toggle_discord_folder(&fk))
        .child(
            el().opacity(if all_muted { 0.55 } else { 1.0 })
                .child(mini_grid),
        );

    if mentions > 0 {
        btn = btn.child(
            el().pin(None, Some(-2.0), Some(-2.0), None)
                .child(mention_badge(mentions, Some(BG), sc)),
        );
    }
    if in_voice {
        btn = btn.child(
            el().pin(None, None, Some(-2.0), Some(-2.0))
                .size(18.0, 18.0)
                .radius(9.0)
                .fill(good())
                .border(2.0, BG)
                .center()
                .child(icon_volume(10.0, PRIMARY_FG)),
        );
    }

    let btn = attach_server_hover(
        s,
        btn,
        DiscordServerHoverTarget::Folder(folder_key),
        tile_key,
        true,
    );

    row()
        .w_full()
        .h(face_sz + 4.0)
        .center()
        .children(classic_rail_pill(false, unread))
        .child(btn)
}

fn classic_server_rail(s: &AppState, sc: f32, scale: f32) -> El {
    let face_sz = 44.0 * sc;
    let home_active = s.discord.place != DiscordPlace::Servers && !s.discord.shop_open;
    let shop_active = s.discord.shop_open;
    let dm_mentions = s.discord.total_dm_mentions();
    let dm_unread = s.discord.unread_dm_count() > 0;

    let home_r = if home_active {
        RADIUS_CARD
    } else {
        face_sz * 0.5
    };
    let mut home_btn = el()
        .key("dc-place-home")
        .role("button")
        .label("Home")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(face_sz, face_sz)
        .radius(home_r)
        .continuous_corners()
        .fill(if home_active {
            selected_fill()
        } else {
            subtle_fill()
        })
        .border(
            1.0,
            if home_active {
                FG.alpha(0.28)
            } else {
                exo_kit::card_border()
            },
        )
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .motion(SPRING_QUICK)
        .on_press(|s: &mut AppState| s.open_discord_place(DiscordPlace::Home))
        .child(icon_home(20.0, FG));
    if home_active {
        home_btn = home_btn.description("Selected");
    }
    if dm_mentions > 0 {
        home_btn = home_btn.child(
            el().pin(None, Some(-2.0), Some(-2.0), None)
                .child(mention_badge(dm_mentions, Some(BG), sc)),
        );
    }
    let home_slot = row()
        .w_full()
        .h(face_sz + 4.0)
        .center()
        .children(classic_rail_pill(home_active, dm_unread))
        .child(home_btn);

    let shop_r = if shop_active {
        RADIUS_CARD
    } else {
        face_sz * 0.5
    };
    let mut classic_shop_btn = el()
        .key("dc-band-shop")
        .role("button")
        .label("Shop")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(face_sz, face_sz)
        .radius(shop_r)
        .continuous_corners()
        .fill(if shop_active {
            selected_fill()
        } else {
            TRANSPARENT
        })
        .border(
            1.0,
            if shop_active {
                FG.alpha(0.28)
            } else {
                exo_kit::card_border()
            },
        )
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .motion(SPRING_QUICK)
        .on_press(|s: &mut AppState| {
            s.discord.shop_open = !s.discord.shop_open;
            if s.discord.shop_open {
                s.discord.place = DiscordPlace::Home;
                s.discord.active_guild_id = None;
                s.load_discord_shop(false);
            } else {
                s.discord.admin.pause_shop_animations();
            }
        })
        .child(icon_shop(19.0, if shop_active { FG } else { fg_muted() }));
    if shop_active {
        classic_shop_btn = classic_shop_btn.description("Selected");
    }
    let shop_slot = row()
        .w_full()
        .h(face_sz + 4.0)
        .center()
        .children(classic_rail_pill(shop_active, false))
        .child(classic_shop_btn);

    let entries: Vec<ServerStripEntry> = collect_server_strip_entries(s)
        .into_iter()
        .filter(|e| !matches!(e, ServerStripEntry::Add))
        .collect();
    let count = entries.len();
    let entries_rc = Rc::new(entries);
    let entries_k = Rc::clone(&entries_rc);
    let entries_b = Rc::clone(&entries_rc);

    let list = col()
        .key("dc-classic-server-list")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .py(4.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_wheel(|s: &mut AppState, _, tx| {
            if !s.close_discord_server_hover() {
                tx.live_only();
            }
            false
        })
        .on_visible(|s: &mut AppState, visible, tx| {
            if !visible && s.close_discord_server_hover() {
                return;
            }
            tx.live_only();
        })
        .child(
            col()
                .w_full()
                .gap(6.0)
                .items_center()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    face_sz + 10.0,
                    move |s: &AppState, i| match entries_k.get(i) {
                        Some(ServerStripEntry::Folder(idx)) => {
                            let item = s.discord.home.rail.get(*idx);
                            let fk = item
                                .and_then(|it| it.id.clone())
                                .unwrap_or_else(|| format!("folder-{idx}"));
                            let contains_active = s.discord.place == DiscordPlace::Servers
                                && s.discord.active_guild_id.as_deref().is_some_and(|aid| {
                                    item.is_some_and(|it| it.guild_ids.iter().any(|g| g == aid))
                                });
                            if contains_active || s.discord.expanded_folders.contains(&fk) {
                                Cow::Owned(format!("dc-folder-open-{fk}"))
                            } else {
                                Cow::Owned(format!("dc-folder-tile-{fk}"))
                            }
                        }
                        Some(ServerStripEntry::Guild(gid)) => {
                            Cow::Owned(format!("dc-classic-slot-guild-{gid}"))
                        }
                        _ => Cow::Borrowed("missing"),
                    },
                    move |s: &AppState, i| match entries_b.get(i) {
                        Some(ServerStripEntry::Folder(idx)) => {
                            let Some(item) = s.discord.home.rail.get(*idx) else {
                                return el();
                            };
                            let members: Vec<&DiscordGuild> = item
                                .guild_ids
                                .iter()
                                .filter_map(|id| s.discord.home.guilds.iter().find(|g| g.id == *id))
                                .collect();
                            if members.is_empty() {
                                el()
                            } else {
                                classic_folder_tile(s, item, &members, *idx, sc, scale)
                            }
                        }
                        Some(ServerStripEntry::Guild(gid)) => s
                            .discord
                            .home
                            .guilds
                            .iter()
                            .find(|g| g.id == *gid)
                            .map(|g| classic_guild_button(s, g, sc, scale))
                            .unwrap_or_else(el),
                        _ => el(),
                    },
                ),
        );

    let add_btn = el()
        .key("dc-band-add-server")
        .role("button")
        .label("Add a server")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(40.0, 40.0)
        .radius(20.0)
        .fill(BG)
        .border(1.0, exo_kit::card_border())
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .motion(SPRING_QUICK)
        .on_press(|s: &mut AppState| {
            s.notice = Some("Join or create a server in Discord.".into());
        })
        .child(icon_plus(18.0, fg_muted()));

    let inbox_btn = icon_btn(
        "dc-band-inbox".into(),
        "Open inbox",
        s.discord.inbox_open,
        false,
        icon_inbox(18.0, if s.discord.inbox_open { FG } else { fg_muted() }),
    )
    .on_press(|s: &mut AppState| {
        if s.discord.inbox_open {
            s.discord.inbox_open = false;
        } else {
            s.open_discord_inbox(crate::discord_chat_state::InboxTab::ForYou);
        }
    });

    panel_frame(
        col()
            .key("dc-classic-rail")
            .w(68.0)
            .h_full()
            .py(10.0)
            .gap(6.0)
            .items_center(),
    )
    .on_key(|s: &mut AppState, ev, tx| handle_classic_rail_key(s, ev, tx))
    .child(home_slot)
    .child(shop_slot)
    .child(el().w(32.0).h(1.0).my(2.0).fill(hairline()))
    .child(list)
    .child(el().w(32.0).h(1.0).my(2.0).fill(hairline()))
    .child(add_btn)
    .child(inbox_btn)
}

fn me_panel(s: &AppState, sc: f32, scale: f32) -> El {
    let me = s.discord.home.me.as_ref();
    let name = me.map(|m| m.name.as_str()).unwrap_or("Discord");
    let st = me.and_then(|m| m.status.as_deref()).unwrap_or("online");
    let trying_on = discord_admin::shop_try_on_active(s);
    let effective_look = discord_admin::effective_me_look(s);
    let look = effective_look.as_ref();
    let muted = s.discord.voice.muted;
    let deaf = s.discord.voice.deafened;
    let subtitle = if trying_on {
        "Trying on preview".to_string()
    } else {
        s.discord
            .custom_status
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| status_label(st).to_string())
    };

    let mut stack = col()
        .w_full()
        .border_sides([1.0, 0.0, 0.0, 0.0], hairline());
    if let Some(dock) = discord_voice::call_dock(s) {
        stack = stack.child(dock);
    }

    let mut identity = row()
        .key("dc-me-trigger")
        .role("button")
        .label("Account status")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .h(48.0)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .radius(RADIUS_PILL)
        .clip_rounded(RADIUS_PILL)
        .fill(BG)
        .border(1.0, exo_kit::card_border())
        .hover(hover_fill())
        .press(pressed_fill())
        .press_scale(ROW_PRESS_SCALE)
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .press_on_down()
        .on_press(|s: &mut AppState| s.open_discord_status_menu())
        .on_secondary_press(|s: &mut AppState, _x, _y| s.open_discord_status_menu());
    if trying_on && let Some(plate) = look.and_then(|l| l.nameplate.as_ref()) {
        identity = identity.child(nameplate_backdrop(s, plate, scale));
    }
    let identity = identity
        .child(avatar_with_look_motion(
            s,
            me.and_then(|m| m.avatar.as_deref()),
            look,
            name,
            36.0,
            18.0,
            Some(st),
            me.is_some_and(|m| s.discord.speaking.contains(&m.id)),
            BG,
            trying_on,
            scale,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(styled_name_text(
                    text(name.to_string()).font(type_section()).truncate(),
                    look,
                    FG,
                ))
                .child(
                    text(subtitle)
                        .font(type_small())
                        .color(fg_muted())
                        .truncate(),
                ),
        );

    let mic_caret = el()
        .key("dc-me-mic-caret")
        .role("button")
        .label("Choose input device")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(24.0, 32.0)
        .radius(RADIUS_PILL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .on_press(|s: &mut AppState| {
            s.load_discord_audio();
            s.open_context_menu(
                ContextMenuTarget::DiscordAudioQuick { input: true },
                0.0,
                0.0,
            );
        })
        .child(icon_chevron_down(11.0, fg_muted()));

    let deaf_caret = el()
        .key("dc-me-deaf-caret")
        .role("button")
        .label("Choose output device")
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(24.0, 32.0)
        .radius(RADIUS_PILL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .on_press(|s: &mut AppState| {
            s.load_discord_audio();
            s.open_context_menu(
                ContextMenuTarget::DiscordAudioQuick { input: false },
                0.0,
                0.0,
            );
        })
        .child(icon_chevron_down(11.0, fg_muted()));

    let mute_btn = el()
        .key("dc-me-mute")
        .role("button")
        .label(if muted {
            "Unmute microphone"
        } else {
            "Mute microphone"
        })
        .checked(muted)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(28.0, 32.0)
        .radius(RADIUS_PILL)
        .fill(if muted {
            bad().alpha(0.18)
        } else {
            TRANSPARENT
        })
        .hover(if muted {
            bad().alpha(0.28)
        } else {
            hover_fill()
        })
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .motion(SPRING_QUICK)
        .on_press(|s: &mut AppState| s.toggle_discord_mute())
        .on_secondary_press(|s: &mut AppState, _x, _y| {
            s.load_discord_audio();
            s.open_context_menu(
                ContextMenuTarget::DiscordAudioQuick { input: true },
                0.0,
                0.0,
            );
        })
        .child(if muted {
            icon_mic_off(17.0, bad())
        } else {
            icon_mic(17.0, fg_muted())
        });

    let deaf_btn = el()
        .key("dc-me-deafen")
        .role("button")
        .label(if deaf {
            "Unmute all audio"
        } else {
            "Mute all audio"
        })
        .checked(deaf)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(28.0, 32.0)
        .radius(RADIUS_PILL)
        .fill(if deaf { bad().alpha(0.18) } else { TRANSPARENT })
        .hover(if deaf {
            bad().alpha(0.28)
        } else {
            hover_fill()
        })
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .center()
        .motion(SPRING_QUICK)
        .on_press(|s: &mut AppState| s.toggle_discord_deafen())
        .on_secondary_press(|s: &mut AppState, _x, _y| {
            s.load_discord_audio();
            s.open_context_menu(
                ContextMenuTarget::DiscordAudioQuick { input: false },
                0.0,
                0.0,
            );
        })
        .child(if deaf {
            icon_headphones_off(17.0, bad())
        } else {
            icon_headphones(17.0, fg_muted())
        });

    let settings_btn = icon_btn(
        "dc-me-settings".into(),
        "Open Discord settings",
        s.discord.settings_open,
        false,
        icon_settings(
            17.0,
            if s.discord.settings_open {
                FG
            } else {
                fg_muted()
            },
        ),
    )
    .on_press(|s: &mut AppState| s.open_discord_settings(DiscordSettingsPage::Account));

    let bar = row()
        .key("dc-me-panel")
        .w_full()
        .h(60.0 * sc)
        .px(8.0)
        .gap(2.0)
        .center_y()
        .child(identity)
        .child(row().center_y().child(mute_btn).child(mic_caret))
        .child(row().center_y().child(deaf_btn).child(deaf_caret))
        .child(settings_btn);

    stack.child(bar)
}

fn pinned_dm_ids(s: &AppState) -> Vec<String> {
    let mut ids: Vec<String> = s
        .settings
        .ui_prefs
        .get("discordPinnedDms")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .filter(|id| !s.discord.unpinned_dm_overrides.contains(id))
                .collect()
        })
        .unwrap_or_default();
    for id in &s.discord.pinned_dm_overrides {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    ids
}

fn dm_subtitle(s: &AppState, dm: &DiscordDm) -> Option<String> {
    if let Some(ref line) = dm.line
        && !line.is_empty()
    {
        return Some(line.clone());
    }
    if let Some(last) = s
        .discord
        .chat
        .messages_by_channel
        .get(&dm.id)
        .and_then(|v| v.last())
        && let Some(preview) = crate::discord_chat_state::dm_preview_from_message(last)
    {
        return Some(preview);
    }
    if let Some(ref sub) = dm.subtitle
        && !sub.is_empty()
    {
        return Some(sub.clone());
    }
    if dm.group {
        let count = dm.members.as_ref().map(|m| m.len() + 1).unwrap_or(2);
        return Some(format!(
            "{count} {}",
            if count == 1 { "member" } else { "members" }
        ));
    }
    None
}

fn dm_row(s: &AppState, dm: &DiscordDm, active: bool, sc: f32, scale: f32) -> El {
    let dm_id = dm.id.clone();
    let dm_id_ctx = dm.id.clone();
    let row_h = 52.0 * sc;
    let is_unread = dm.unread && !dm.muted;
    let offline = !dm.group && dm.status.as_deref() == Some("offline");
    let name_color = if active {
        FG
    } else if dm.muted {
        fg_muted()
    } else {
        FG
    };
    let sub_color = if active || is_unread { FG } else { fg_muted() };
    let time_color = if active { fg_muted() } else { fg_faint() };

    let mut body = col().grow(1.0).min_w(0.0).gap(1.0).child(
        text(dm.name.clone())
            .font(if active || is_unread {
                type_section()
            } else {
                type_control()
            })
            .color(name_color)
            .truncate(),
    );
    if let Some(sub) = dm_subtitle(s, dm) {
        body = body.child(text(sub).font(type_small()).color(sub_color).truncate());
    }

    let mut meta = col().items_end().gap(4.0);
    if let Some(ts) = dm.last_at {
        meta = meta.child(
            text(format_row_time(ts))
                .font(tnum(type_label()))
                .color(time_color),
        );
    }
    if dm.mentions > 0 {
        meta = meta.child(mention_badge(dm.mentions, None, sc));
    } else if is_unread {
        meta = meta.child(unread_dot_row(FG));
    }

    let mut r = apply_sidebar_row(
        row()
            .key(format!("dc-dm-{}", dm.id))
            .role("button")
            .label(dm.name.clone())
            .w_full()
            .h(row_h)
            .pl(8.0)
            .pr(14.0)
            .gap(12.0)
            .center_y(),
        active,
    )
    .on_press(move |s: &mut AppState| s.open_discord_dm(&dm_id))
    .on_secondary_press(move |s: &mut AppState, p, _| {
        if let Some(d) = s.discord.home.dms.iter().find(|d| d.id == dm_id_ctx) {
            s.open_context_menu(
                ContextMenuTarget::DiscordDm {
                    dm_id: d.id.clone(),
                    user_id: d.user_id.clone(),
                    name: d.name.clone(),
                    username: d.username.clone(),
                    unread: d.unread && !d.muted,
                    muted: d.muted,
                    group: d.group,
                },
                p.x,
                p.y,
            );
        }
    })
    .child(
        el().opacity(if offline { 0.55 } else { 1.0 })
            .child(avatar_with_look(
                s,
                dm.avatar.as_deref(),
                dm.look.as_ref(),
                &dm.name,
                36.0,
                18.0,
                if dm.group { None } else { dm.status.as_deref() },
                false,
                BG,
                scale,
            )),
    )
    .child(body);

    if dm.last_at.is_some() || dm.mentions > 0 || is_unread {
        r = r.child(meta);
    }

    el().w_full().pb(2.0).child(r)
}

fn dm_sidebar(s: &AppState, sc: f32, scale: f32) -> El {
    let pane_w = 400.0 * sc;
    let head_h = 48.0 * sc;
    let q = s.discord.dm_search_query.text.trim().to_lowercase();

    let visible_dms: Vec<&DiscordDm> = s
        .discord
        .home
        .dms
        .iter()
        .filter(|d| !d.request && !d.spam)
        .filter(|d| q.is_empty() || d.name.to_lowercase().contains(&q))
        .collect();

    let unread_count = s
        .discord
        .home
        .dms
        .iter()
        .filter(|d| d.unread && !d.muted && !d.request && !d.spam)
        .count();

    let pinned_order = pinned_dm_ids(s);
    let pinned_set: HashSet<&str> = pinned_order.iter().map(String::as_str).collect();
    let dm_by_id: HashMap<&str, &DiscordDm> =
        visible_dms.iter().map(|d| (d.id.as_str(), *d)).collect();
    let pinned: Vec<&DiscordDm> = pinned_order
        .iter()
        .filter_map(|id| dm_by_id.get(id.as_str()).copied())
        .collect();
    let unpinned: Vec<&DiscordDm> = visible_dms
        .into_iter()
        .filter(|d| !pinned_set.contains(d.id.as_str()))
        .collect();

    let head = if s.discord.dm_search_open || !q.is_empty() {
        row()
            .w_full()
            .h(head_h)
            .pl(12.0)
            .pr(8.0)
            .gap(6.0)
            .center_y()
            .child(
                text_input(&s.discord.dm_search_query, type_body())
                    .key("dc-dm-find-input")
                    .label("Find a conversation")
                    .cursor(Cursor::Text)
                    .grow(1.0)
                    .single_line()
                    .color(FG)
                    .placeholder("Find a conversation", fg_muted())
                    .on_edit(edit_access(|s: &mut AppState| {
                        &mut s.discord.dm_search_query
                    }))
                    .on_input_key(|s: &mut AppState, ev, tx| {
                        if ev.key == rune::Key::Escape {
                            s.discord.dm_search_open = false;
                            s.discord.dm_search_query = rune::TextEdit::default();
                            tx.focus_when_shown("dc-dm-find-btn", true);
                            return true;
                        }
                        false
                    }),
            )
            .child(
                icon_btn(
                    "dc-dm-find-close".into(),
                    "Close search",
                    false,
                    false,
                    icon_close(14.0, fg_muted()),
                )
                .on_press_tx(|s: &mut AppState, tx| {
                    s.discord.dm_search_open = false;
                    s.discord.dm_search_query = rune::TextEdit::default();
                    tx.focus_when_shown("dc-dm-find-btn", true);
                }),
            )
    } else {
        let mut h = row()
            .w_full()
            .h(head_h)
            .pl(16.0)
            .pr(8.0)
            .gap(4.0)
            .center_y()
            .child(
                text("Direct messages")
                    .font(type_section())
                    .color(FG)
                    .grow(1.0),
            );
        if unread_count > 0 {
            h = h.child(
                text(format!("{unread_count} unread"))
                    .font(type_small())
                    .color(fg_muted())
                    .pr(4.0),
            );
        }
        h.child(
            icon_btn(
                "dc-dm-find-btn".into(),
                "Find a conversation",
                false,
                false,
                icon_search(16.0, fg_muted()),
            )
            .on_press_tx(|s: &mut AppState, tx| {
                s.discord.dm_search_open = true;
                tx.focus_when_shown("dc-dm-find-input", false);
            }),
        )
        .child(
            icon_btn(
                "dc-dm-new-btn".into(),
                "Start a conversation",
                false,
                false,
                icon_plus(16.0, fg_muted()),
            )
            .on_press(|s: &mut AppState| s.open_create_dm_dialog()),
        )
    };

    let active_dm_id = if s.discord.place == DiscordPlace::Messages {
        s.discord.active_dm_id.as_deref()
    } else {
        None
    };

    let mut list = col().w_full().pt(4.0).px(8.0).pb(8.0).gap(2.0);
    if !pinned.is_empty() {
        list = list.child(
            row()
                .w_full()
                .h(16.0)
                .center_y()
                .mt(6.0)
                .mb(2.0)
                .px(8.0)
                .child(text("Pinned").font(type_section()).color(fg_muted())),
        );
        for dm in &pinned {
            let active = active_dm_id == Some(dm.id.as_str());
            list = list.child(dm_row(s, dm, active, sc, scale));
        }
        if !unpinned.is_empty() {
            list = list.child(
                row()
                    .w_full()
                    .h(16.0)
                    .center_y()
                    .mt(6.0)
                    .mb(2.0)
                    .px(8.0)
                    .child(
                        text("Direct messages")
                            .font(type_section())
                            .color(fg_muted()),
                    ),
            );
        }
    }
    let unpinned_ids: Vec<String> = unpinned.iter().map(|d| d.id.clone()).collect();
    if !unpinned_ids.is_empty() {
        let count = unpinned_ids.len();
        let ids_key = Rc::new(unpinned_ids);
        let ids_build = Rc::clone(&ids_key);
        list = list.child(
            col()
                .w_full()
                .gap(2.0)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    52.0 * sc,
                    move |_s: &AppState, i| Cow::Owned(format!("dc-dm-{}", ids_key[i])),
                    move |s: &AppState, i| {
                        let Some(id) = ids_build.get(i) else {
                            return col();
                        };
                        let Some(dm) = s.discord.home.dms.iter().find(|d| d.id == *id) else {
                            return col();
                        };
                        let active = s.discord.place == DiscordPlace::Messages
                            && s.discord.active_dm_id.as_deref() == Some(dm.id.as_str());
                        dm_row(s, dm, active, sc, scale)
                    },
                ),
        );
    }
    if pinned.is_empty() && unpinned.is_empty() {
        list = list.child(
            text("No direct messages yet. Start one from Friends.")
                .font(type_body())
                .color(fg_muted())
                .px(8.0)
                .py(12.0),
        );
    }

    panel_frame(col().key("dc-dm-sidebar").w(pane_w).h_full())
        .child(head)
        .child(
            col()
                .key("dc-dm-scroll")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list)
                .amoled_scroll_bar(),
        )
        .child(me_panel(s, sc, scale))
}

fn guild_channel_head_row(
    s: &AppState,
    guild_id: &str,
    ch: &DiscordChannel,
    active: bool,
    can_manage: bool,
    sc: f32,
) -> El {
    let cid = ch.id.clone();
    let cid_ctx = ch.id.clone();
    let gid = guild_id.to_string();
    let gid_ctx = guild_id.to_string();
    let is_voice = matches!(ch.kind.as_str(), "voice" | "stage");
    let in_this_voice = is_voice
        && s.discord.voice.channel_id.as_deref() == Some(ch.id.as_str())
        && s.discord.voice.state != "off";
    let is_unread = ch.unread && !ch.muted;

    let name_color = if active {
        FG
    } else if in_this_voice {
        good()
    } else if ch.muted {
        fg_muted()
    } else if is_unread {
        FG
    } else {
        fg_muted()
    };

    let icon_color = if active {
        FG
    } else if in_this_voice {
        good()
    } else if is_unread {
        FG
    } else {
        fg_faint()
    };
    let icon = if is_voice {
        if ch.locked {
            icon_lock(14.0, icon_color)
        } else {
            icon_volume(
                15.0,
                if in_this_voice {
                    good()
                } else if active {
                    FG
                } else {
                    fg_muted()
                },
            )
        }
    } else if ch.rules {
        icon_bookmark(14.0, icon_color)
    } else if ch.kind == "forum" {
        icon_chat(14.0, icon_color)
    } else if ch.channel_type == 5 {
        exo_kit::icon_megaphone(15.0, icon_color)
    } else if ch.locked {
        icon_lock(14.0, if active { FG } else { fg_muted() })
    } else {
        icon_hash(15.0, icon_color)
    };

    let mut head = apply_sidebar_row(
        row()
            .key(format!("dc-ch-{}", ch.id))
            .role("button")
            .label(ch.name.clone())
            .w_full()
            .h(34.0 * sc)
            .px(10.0)
            .gap(8.0)
            .center_y(),
        active,
    )
    .on_press(move |s: &mut AppState| {
        s.open_discord_channel(&cid);
        if is_voice && !in_this_voice {
            s.join_discord_voice(Some(&gid), &cid);
        }
    })
    .on_secondary_press(move |s: &mut AppState, p, _| {
        if let Some(c) = s
            .discord
            .channels_by_guild
            .get(&gid_ctx)
            .and_then(|g| g.channels.iter().find(|c| c.id == cid_ctx))
        {
            s.open_context_menu(
                ContextMenuTarget::DiscordChannel {
                    guild_id: gid_ctx.clone(),
                    channel_id: c.id.clone(),
                    name: c.name.clone(),
                    kind: c.kind.clone(),
                    unread: c.unread || c.mentions > 0,
                    muted: c.muted,
                    can_edit: c.can_edit,
                    can_manage,
                },
                p.x,
                p.y,
            );
        }
    })
    .child(el().size(16.0, 16.0).center().child(icon))
    .child(
        text(ch.name.clone())
            .font(if active || is_unread {
                type_section()
            } else {
                type_control()
            })
            .color(name_color)
            .grow(1.0)
            .truncate(),
    );

    if is_voice {
        let count = ch.members.as_ref().map(|m| m.len()).unwrap_or(0);
        if let Some(lim) = ch.user_limit
            && lim > 0
        {
            head = head.child(
                text(format!("{count}/{lim}"))
                    .font(tnum(type_label()))
                    .color(if active { fg_muted() } else { fg_faint() }),
            );
        } else if count > 0 {
            head = head.child(
                text(count.to_string())
                    .font(tnum(type_label()))
                    .color(good()),
            );
        }
    } else if ch.mentions > 0 {
        head = head.child(mention_badge(ch.mentions, None, sc));
    } else if is_unread && !active {
        head = head.child(unread_dot_row(FG));
    }

    head
}

fn guild_voice_member_row(
    s: &AppState,
    guild_id: &str,
    ch_id: &str,
    m: &exo_rpc::DiscordVoiceMember,
    sc: f32,
    scale: f32,
) -> El {
    let speaking = s.discord.speaking.contains(&m.id);
    let mem_key = format!("dc-vc-mem-{ch_id}-{}", m.id);
    let mem_key_press = mem_key.clone();
    let gid_p = guild_id.to_string();
    let uid_p = m.id.clone();
    let name_p = m.name.clone();
    let gid_ctx = guild_id.to_string();
    let uid_ctx = m.id.clone();
    let name_ctx = m.name.clone();
    let mut mrow = apply_sidebar_row(
        row()
            .key(mem_key)
            .role("button")
            .label(format!("{}, voice member actions", m.name))
            .w_full()
            .h(28.0 * sc)
            .pl(28.0)
            .pr(8.0)
            .gap(8.0)
            .center_y(),
        false,
    )
    .on_press(move |s: &mut AppState| {
        s.open_context_menu_at_element(
            ContextMenuTarget::DiscordMember {
                guild_id: Some(gid_p.clone()),
                user_id: uid_p.clone(),
                name: name_p.clone(),
                username: None,
                in_voice: true,
            },
            &mem_key_press,
        );
    })
    .on_secondary_press(move |s: &mut AppState, p, _| {
        s.open_context_menu(
            ContextMenuTarget::DiscordMember {
                guild_id: Some(gid_ctx.clone()),
                user_id: uid_ctx.clone(),
                name: name_ctx.clone(),
                username: None,
                in_voice: true,
            },
            p.x,
            p.y,
        );
    })
    .child(avatar_box(
        s,
        m.avatar.as_deref(),
        &m.name,
        20.0,
        10.0,
        None,
        speaking,
        scale,
    ))
    .child(
        text(m.name.clone())
            .font(type_small())
            .color(if speaking { FG } else { fg_muted() })
            .grow(1.0)
            .truncate(),
    );
    if m.stream {
        mrow = mrow.child(
            el().px(5.0)
                .py(1.0)
                .radius(4.0)
                .fill(bad().alpha(0.22))
                .child(text("Live").font(type_label()).color(bad())),
        );
    }
    if m.deaf || m.server_deaf {
        mrow = mrow.child(icon_headphones_off(11.0, fg_faint()));
    } else if m.mute || m.server_mute {
        mrow = mrow.child(icon_mic_off(11.0, fg_faint()));
    }
    mrow
}

fn guild_nav_row(
    key: &'static str,
    label: impl Into<String>,
    icon: El,
    active: bool,
    sc: f32,
) -> El {
    let label = label.into();
    apply_sidebar_row(
        row()
            .key(key)
            .role("button")
            .label(label.clone())
            .w_full()
            .h(34.0 * sc)
            .px(10.0)
            .gap(8.0)
            .center_y(),
        active,
    )
    .child(el().size(16.0, 16.0).center().child(icon))
    .child(
        text(label)
            .font(if active {
                type_section()
            } else {
                type_control()
            })
            .color(if active { FG } else { fg_muted() })
            .grow(1.0)
            .truncate(),
    )
}

#[derive(Clone)]
enum ChannelRailRow {
    Banner,
    NavGuide,
    NavEvents,
    NavBrowse,
    NavMembers,
    NavDivider,
    Category(usize),
    Channel(usize),
    VoiceMember { ch_idx: usize, mem_idx: usize },
    Thread(usize),
}

fn server_left_rail(s: &AppState, guild: &DiscordGuild, sc: f32, scale: f32) -> El {
    let pane_w = 300.0 * sc;
    let head_h = 48.0 * sc;
    let gid_str = guild.id.clone();

    let tree_body = if let Some(chans) = s.discord.channels_by_guild.get(&guild.id) {
        let mut flat: Vec<ChannelRailRow> = Vec::new();
        if let Some(ref banner_url) = guild.banner
            && s.discord_remote_image_sized(banner_url, 640.0, scale)
                .is_some()
        {
            flat.push(ChannelRailRow::Banner);
        }
        if let Some(ref rows) = chans.rows {
            let any_row = rows.guide || rows.events || rows.browse || rows.members;
            if rows.guide {
                flat.push(ChannelRailRow::NavGuide);
            }
            if rows.events {
                flat.push(ChannelRailRow::NavEvents);
            }
            if rows.browse {
                flat.push(ChannelRailRow::NavBrowse);
            }
            if rows.members {
                flat.push(ChannelRailRow::NavMembers);
            }
            if any_row {
                flat.push(ChannelRailRow::NavDivider);
            }
        }

        let mut threads_by_parent: HashMap<&str, Vec<usize>> = HashMap::new();
        for (ti, th) in chans.threads.iter().enumerate() {
            if th.joined && !th.archived {
                threads_by_parent
                    .entry(th.parent_id.as_str())
                    .or_default()
                    .push(ti);
            }
        }

        let hide_muted = s.discord.hide_muted_guilds.contains(&guild.id);
        let mut current_cat_collapsed = false;
        for (ci, ch) in chans.channels.iter().enumerate() {
            if ch.resource {
                continue;
            }
            if ch.kind == "category" {
                current_cat_collapsed = s.discord.collapsed_categories.contains(&ch.id);
                flat.push(ChannelRailRow::Category(ci));
                continue;
            }
            let active = s.discord.active_channel_id.as_deref() == Some(ch.id.as_str());
            if hide_muted && ch.muted && !active {
                continue;
            }
            let keep_visible = active
                || ch.unread
                || ch.mentions > 0
                || ch.members.as_ref().is_some_and(|m| !m.is_empty());
            if current_cat_collapsed && !keep_visible {
                continue;
            }
            flat.push(ChannelRailRow::Channel(ci));
            if matches!(ch.kind.as_str(), "voice" | "stage")
                && let Some(ref members) = ch.members
            {
                for mi in 0..members.len() {
                    flat.push(ChannelRailRow::VoiceMember {
                        ch_idx: ci,
                        mem_idx: mi,
                    });
                }
            }
            if let Some(t_indices) = threads_by_parent.get(ch.id.as_str()) {
                for &ti in t_indices {
                    flat.push(ChannelRailRow::Thread(ti));
                }
            }
        }

        let count = flat.len();
        let flat_rc = Rc::new(flat);
        let flat_k = Rc::clone(&flat_rc);
        let flat_b = Rc::clone(&flat_rc);
        let gid_k = gid_str.clone();
        let gid_b = gid_str.clone();

        col()
            .w_full()
            .pt(4.0)
            .px(8.0)
            .pb(8.0)
            .gap(2.0)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                34.0 * sc,
                move |s: &AppState, i| match flat_k.get(i) {
                    Some(ChannelRailRow::Banner) => Cow::Borrowed("dc-rail-banner"),
                    Some(ChannelRailRow::NavGuide) => Cow::Borrowed("dc-guild-guide"),
                    Some(ChannelRailRow::NavEvents) => Cow::Borrowed("dc-guild-events"),
                    Some(ChannelRailRow::NavBrowse) => Cow::Borrowed("dc-guild-browse"),
                    Some(ChannelRailRow::NavMembers) => Cow::Borrowed("dc-guild-members"),
                    Some(ChannelRailRow::NavDivider) => Cow::Borrowed("dc-guild-nav-div"),
                    Some(ChannelRailRow::Category(ci)) => s
                        .discord
                        .channels_by_guild
                        .get(&gid_k)
                        .and_then(|c| c.channels.get(*ci))
                        .map(|ch| Cow::Owned(format!("dc-cat-{}", ch.id)))
                        .unwrap_or(Cow::Borrowed("missing")),
                    Some(ChannelRailRow::Channel(ci)) => s
                        .discord
                        .channels_by_guild
                        .get(&gid_k)
                        .and_then(|c| c.channels.get(*ci))
                        .map(|ch| Cow::Owned(format!("dc-ch-{}", ch.id)))
                        .unwrap_or(Cow::Borrowed("missing")),
                    Some(ChannelRailRow::VoiceMember { ch_idx, mem_idx }) => s
                        .discord
                        .channels_by_guild
                        .get(&gid_k)
                        .and_then(|c| c.channels.get(*ch_idx))
                        .and_then(|ch| {
                            ch.members
                                .as_ref()
                                .and_then(|ms| ms.get(*mem_idx))
                                .map(|m| Cow::Owned(format!("dc-vc-mem-{}-{}", ch.id, m.id)))
                        })
                        .unwrap_or(Cow::Borrowed("missing")),
                    Some(ChannelRailRow::Thread(ti)) => s
                        .discord
                        .channels_by_guild
                        .get(&gid_k)
                        .and_then(|c| c.threads.get(*ti))
                        .map(|th| Cow::Owned(format!("dc-thr-{}", th.id)))
                        .unwrap_or(Cow::Borrowed("missing")),
                    None => Cow::Borrowed("missing"),
                },
                move |s: &AppState, i| {
                    let Some(chans) = s.discord.channels_by_guild.get(&gid_b) else {
                        return el();
                    };
                    let on_server_page =
                        s.discord.admin.active_server_page.is_some() || s.discord.admin.events_open;
                    match flat_b.get(i) {
                        Some(ChannelRailRow::Banner) => {
                            let banner_url = s
                                .discord
                                .home
                                .guilds
                                .iter()
                                .find(|g| g.id == gid_b)
                                .and_then(|g| g.banner.as_deref());
                            if let Some(url) = banner_url
                                && let Some(img) = s.discord_remote_image_sized(url, 640.0, scale)
                            {
                                let banner_h = ((pane_w - 16.0) * 7.0 / 16.0).round();
                                el().w_full()
                                    .h(banner_h)
                                    .mb(6.0)
                                    .radius(RADIUS_CARD)
                                    .clip_rounded(RADIUS_CARD)
                                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
                            } else {
                                el()
                            }
                        }
                        Some(ChannelRailRow::NavGuide) => {
                            let active = !s.discord.admin.events_open
                                && s.discord.admin.active_server_page.as_deref()
                                    == Some(PAGE_GUIDE);
                            guild_nav_row(
                                "dc-guild-guide",
                                "Server Guide",
                                icon_bookmark(15.0, if active { FG } else { fg_muted() }),
                                active,
                                sc,
                            )
                            .on_press(|s: &mut AppState| s.open_discord_server_page(PAGE_GUIDE))
                        }
                        Some(ChannelRailRow::NavEvents) => {
                            let active = s.discord.admin.events_open;
                            let gid_ev = gid_b.clone();
                            let ev_label = if chans.events > 0 {
                                format!(
                                    "{} {}",
                                    chans.events,
                                    if chans.events == 1 { "event" } else { "events" }
                                )
                            } else {
                                "Events".into()
                            };
                            guild_nav_row(
                                "dc-guild-events",
                                &ev_label,
                                icon_sparkles(15.0, if active { FG } else { fg_muted() }),
                                active,
                                sc,
                            )
                            .on_press(move |s: &mut AppState| s.open_discord_events(&gid_ev, false))
                        }
                        Some(ChannelRailRow::NavBrowse) => {
                            let active = !s.discord.admin.events_open
                                && s.discord.admin.active_server_page.as_deref()
                                    == Some(PAGE_BROWSE);
                            guild_nav_row(
                                "dc-guild-browse",
                                "Browse channels",
                                icon_grid(15.0, if active { FG } else { fg_muted() }),
                                active,
                                sc,
                            )
                            .on_press(|s: &mut AppState| s.open_discord_server_page(PAGE_BROWSE))
                        }
                        Some(ChannelRailRow::NavMembers) => {
                            let active = !s.discord.admin.events_open
                                && s.discord.admin.active_server_page.as_deref()
                                    == Some(PAGE_MEMBERS);
                            guild_nav_row(
                                "dc-guild-members",
                                "Members",
                                icon_users(15.0, if active { FG } else { fg_muted() }),
                                active,
                                sc,
                            )
                            .on_press(|s: &mut AppState| s.open_discord_server_page(PAGE_MEMBERS))
                        }
                        Some(ChannelRailRow::NavDivider) => {
                            el().w_full().h(1.0).my(10.0).fill(hairline())
                        }
                        Some(ChannelRailRow::Category(ci)) => {
                            let Some(ch) = chans.channels.get(*ci) else {
                                return el();
                            };
                            let cid = ch.id.clone();
                            let cid_ctx = ch.id.clone();
                            let gid_ctx = gid_b.clone();
                            let collapsed = s.discord.collapsed_categories.contains(&ch.id);
                            let gid_add = gid_b.clone();
                            let cid_add = ch.id.clone();
                            row()
                                .key(format!("dc-cat-{}", ch.id))
                                .role("button")
                                .label(ch.name.clone())
                                .expanded(!collapsed)
                                .focusable(true)
                                .cursor(Cursor::Pointer)
                                .w_full()
                                .h(34.0)
                                .mt(10.0)
                                .pt(2.0)
                                .px(8.0)
                                .gap(4.0)
                                .center_y()
                                .radius(RADIUS_SMALL)
                                .hover(hover_fill())
                                .press(pressed_fill())
                                .press_scale(ROW_PRESS_SCALE)
                                .hover_motion(SPRING_QUICK, SPRING_BASE)
                                .motion(SPRING_QUICK)
                                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                                .hit()
                                .press_on_down()
                                .on_press(move |s: &mut AppState| s.toggle_discord_category(&cid))
                                .on_secondary_press(move |s: &mut AppState, p, _| {
                                    if let Some(c) =
                                        s.discord.channels_by_guild.get(&gid_ctx).and_then(|g| {
                                            g.channels.iter().find(|c| c.id == cid_ctx)
                                        })
                                    {
                                        s.open_context_menu(
                                            ContextMenuTarget::DiscordCategory {
                                                guild_id: gid_ctx.clone(),
                                                category_id: c.id.clone(),
                                                name: c.name.clone(),
                                            },
                                            p.x,
                                            p.y,
                                        );
                                    }
                                })
                                .child(if collapsed {
                                    icon_chevron_right(11.0, fg_faint())
                                } else {
                                    icon_chevron_down(11.0, fg_faint())
                                })
                                .child(
                                    text(ch.name.clone())
                                        .font(type_label())
                                        .color(fg_faint())
                                        .grow(1.0)
                                        .truncate(),
                                )
                                .children(chans.can_manage.then(|| {
                                    el().key(format!("dc-cat-add-{}", ch.id))
                                        .role("button")
                                        .label("Create channel")
                                        .focusable(true)
                                        .cursor(Cursor::Pointer)
                                        .hit()
                                        .press_on_down()
                                        .press_scale(PRESS_SCALE)
                                        .size(24.0, 24.0)
                                        .radius(RADIUS_SMALL)
                                        .hover(hover_fill())
                                        .press(pressed_fill())
                                        .hover_motion(SPRING_QUICK, SPRING_BASE)
                                        .motion(SPRING_QUICK)
                                        .focus_ring(
                                            FOCUS_RING_WIDTH,
                                            FOCUS_RING_OFFSET,
                                            focus_ring_color(),
                                        )
                                        .center()
                                        .on_press(move |s: &mut AppState| {
                                            s.open_create_channel_dialog(
                                                &gid_add,
                                                Some(cid_add.clone()),
                                                false,
                                            );
                                        })
                                        .child(icon_plus(13.0, fg_faint()))
                                }))
                        }
                        Some(ChannelRailRow::Channel(ci)) => {
                            let Some(ch) = chans.channels.get(*ci) else {
                                return el();
                            };
                            let active = !on_server_page
                                && s.discord.active_channel_id.as_deref() == Some(ch.id.as_str());
                            guild_channel_head_row(s, &gid_b, ch, active, chans.can_manage, sc)
                        }
                        Some(ChannelRailRow::VoiceMember { ch_idx, mem_idx }) => {
                            let Some(ch) = chans.channels.get(*ch_idx) else {
                                return el();
                            };
                            let Some(m) = ch.members.as_ref().and_then(|ms| ms.get(*mem_idx))
                            else {
                                return el();
                            };
                            guild_voice_member_row(s, &gid_b, &ch.id, m, sc, scale)
                        }
                        Some(ChannelRailRow::Thread(ti)) => {
                            let Some(th) = chans.threads.get(*ti) else {
                                return el();
                            };
                            let t_active = !on_server_page
                                && s.discord.active_channel_id.as_deref() == Some(th.id.as_str());
                            let tid = th.id.clone();
                            let tname = th.name.clone();
                            let tlocked = th.locked;
                            apply_sidebar_row(
                                row()
                                    .key(format!("dc-thr-{}", th.id))
                                    .role("button")
                                    .label(th.name.clone())
                                    .w_full()
                                    .h(30.0 * sc)
                                    .pl(24.0)
                                    .pr(8.0)
                                    .gap(6.0)
                                    .center_y(),
                                t_active,
                            )
                            .on_press(move |s: &mut AppState| {
                                s.open_discord_thread(&tid, &tname, tlocked)
                            })
                            .child(thread_elbow())
                            .child(
                                text(th.name.clone())
                                    .font(if t_active || th.unread {
                                        type_control()
                                    } else {
                                        type_small()
                                    })
                                    .color(if t_active || th.unread {
                                        FG
                                    } else {
                                        fg_muted()
                                    })
                                    .grow(1.0)
                                    .truncate(),
                            )
                        }
                        None => el(),
                    }
                },
            )
    } else {
        col().w_full().pt(4.0).px(8.0).pb(8.0).child(
            text("Loading channels…")
                .font(type_small())
                .color(fg_muted())
                .px(12.0)
                .py(12.0),
        )
    };

    let srv_ctx = ContextMenuTarget::DiscordServer {
        guild_id: guild.id.clone(),
        name: guild.name.clone(),
        muted: guild.muted,
        owner: guild.owner,
        icon: guild.icon.clone(),
    };
    let srv_ctx_btn = srv_ctx.clone();
    let gid_inv = guild.id.clone();
    let gname_inv = guild.name.clone();

    let srv_mark = avatar_box(
        s,
        guild.icon.as_deref(),
        &guild.name,
        24.0,
        6.0,
        None,
        false,
        scale,
    );

    let head = row()
        .key("dc-server-head")
        .role("button")
        .label(guild.name.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .h(head_h)
        .pl(12.0)
        .pr(8.0)
        .gap(8.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .hit()
        .press_on_down()
        .on_press(move |s: &mut AppState| {
            s.open_context_menu_at_element(srv_ctx_btn.clone(), "dc-server-head");
        })
        .on_secondary_press(move |s: &mut AppState, p, _| {
            s.open_context_menu(srv_ctx.clone(), p.x, p.y);
        })
        .child(srv_mark)
        .child(
            text(guild.name.clone())
                .font(type_section())
                .color(FG)
                .grow(1.0)
                .truncate(),
        )
        .child(icon_chevron_down(13.0, fg_muted()))
        .child(
            icon_btn(
                "dc-server-invite".into(),
                "Invite people",
                false,
                false,
                icon_user_plus(15.0, fg_muted()),
            )
            .on_press(move |s: &mut AppState| {
                if let Some(ch) = s
                    .discord
                    .channels_by_guild
                    .get(&gid_inv)
                    .and_then(|c| {
                        c.channels
                            .iter()
                            .find(|x| {
                                s.discord.active_channel_id.as_deref() == Some(x.id.as_str())
                                    && x.kind != "category"
                            })
                            .or_else(|| c.channels.iter().find(|x| x.kind == "text"))
                    })
                    .cloned()
                {
                    s.open_discord_invite_dialog(&gname_inv, &ch.id, &ch.name);
                } else {
                    s.discord_server_action("invite", json!({ "guildId": gid_inv }));
                }
            }),
        );

    panel_frame(col().key("dc-server-rail").w(pane_w).h_full())
        .child(head)
        .child(
            col()
                .key("dc-server-scroll")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(tree_body)
                .amoled_scroll_bar(),
        )
        .child(me_panel(s, sc, scale))
}

fn clan_tag_chip(s: &AppState, tag: &DiscordGuildTag, _sc: f32, scale: f32) -> El {
    let mut chip = row()
        .h(18.0)
        .px(5.0)
        .gap(3.0)
        .center_y()
        .radius(4.0)
        .fill(subtle_fill())
        .border(1.0, glass_rim());
    if let Some(url) = clan_badge_url(tag)
        && let Some(img) = s.discord_remote_image_sized(&url, 64.0, scale)
    {
        chip = chip.child(
            el().size(12.0, 12.0)
                .pixels_fit(img.pixels(), SurfaceFit::Fit),
        );
    }
    chip.child(text(tag.tag.clone()).font(type_label()).color(FG))
}

fn nameplate_backdrop(s: &AppState, plate: &DiscordNameplate, scale: f32) -> El {
    let mut layer = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert();
    if let Some(rgb) = plate.palette.as_deref().and_then(nameplate_palette_rgb) {
        let base = hex(rgb, 1.0);
        layer = layer.linear_gradient(
            FRAC_PI_2,
            [
                (0.0, TRANSPARENT),
                (0.20, base.alpha(0.051)),
                (0.50, base.alpha(0.051)),
                (1.0, base.alpha(0.102)),
            ],
        );
    }
    if let Some(url) = nameplate_static_url(plate)
        && let Some(img) = s.discord_remote_image(&url, scale)
    {
        layer = layer
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .opacity(0.30)
                    .clip_fade_linear(160.0, 0.0, 0.0, 0.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill),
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
    layer
}

fn friend_card(s: &AppState, friend: &DiscordFriend, sc: f32, scale: f32) -> El {
    let uid = friend.id.clone();
    let look = friend.look.as_ref();
    let is_friend = friend.kind == "friend";
    let offline = friend.status == "offline";

    let mut top_row = row()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .child(styled_name_text(
            text(friend.name.clone()).font(type_section()).truncate(),
            if offline { None } else { look },
            if offline { fg_muted() } else { FG },
        ));
    if let Some(tag) = look.and_then(|l| l.tag.as_ref())
        && !tag.tag.is_empty()
    {
        top_row = top_row.child(clan_tag_chip(s, tag, sc, scale));
    }

    let mut sub_row = row().w_full().min_w(0.0).gap(4.0).center_y();
    let sub_text = if friend.kind == "incoming" {
        "Incoming friend request".into()
    } else if friend.kind == "outgoing" {
        "Outgoing friend request".into()
    } else {
        if !offline
            && friend.activity.is_some()
            && let Some(ic) = activity_icon(friend.activity_type, 13.0, fg_muted())
        {
            sub_row = sub_row.child(ic);
        }
        activity_words(friend)
    };
    sub_row = sub_row.child(
        text(sub_text)
            .font(type_small())
            .color(fg_muted())
            .grow(1.0)
            .truncate(),
    );

    let f_id_ctx = friend.id.clone();
    let mut card = glassy_ring(
        row()
            .key(format!("dc-friend-{}", friend.id))
            .role("button")
            .label(friend.name.clone())
            .cursor(Cursor::Pointer)
            .focusable(true)
            .hit()
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .on_secondary_press(move |s: &mut AppState, pos, _| {
                if let Some(f) = s.discord.friends.iter().find(|f| f.id == f_id_ctx) {
                    s.open_context_menu(
                        ContextMenuTarget::DiscordMember {
                            guild_id: None,
                            user_id: f.id.clone(),
                            name: f.name.clone(),
                            username: f.username.clone(),
                            in_voice: false,
                        },
                        pos.x,
                        pos.y,
                    );
                }
            })
            .w_full()
            .min_w(0.0)
            .h(60.0)
            .pl(12.0)
            .pr(10.0)
            .py(8.0)
            .gap(12.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .continuous_corners()
            .clip_rounded(RADIUS_SMALL)
            .fill(card_surface())
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .hover_group(),
    );

    if is_friend {
        let uid_open = uid.clone();
        card = card.on_press(move |s: &mut AppState| s.open_dm_with_friend(&uid_open));
    }

    if let Some(plate) = look.and_then(|l| l.nameplate.as_ref()) {
        card = card.child(nameplate_backdrop(s, plate, scale));
    }

    card = card
        .child(
            el().opacity(if offline { 0.55 } else { 1.0 })
                .child(avatar_with_look(
                    s,
                    friend.avatar.as_deref(),
                    look,
                    &friend.name,
                    40.0,
                    20.0,
                    Some(&friend.status),
                    false,
                    BG,
                    scale,
                )),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(top_row)
                .child(sub_row),
        );

    if is_friend {
        let uid_dm = uid.clone();
        let uid_more = friend.id.clone();
        card = card.child(
            row()
                .pin(None, Some(12.0), Some(10.0), None)
                .px(4.0)
                .py(2.0)
                .gap(4.0)
                .center_y()
                .radius(RADIUS_PILL)
                .fill(exo_kit::surface_elevated_hi().alpha(0.95))
                .border_gradient(1.0, glass_rim_top(), glass_rim_bottom())
                .group_opacity(0.0, 1.0)
                .child(
                    icon_btn(
                        format!("dc-fr-msg-{}", friend.id),
                        "Message friend",
                        false,
                        false,
                        icon_chat(16.0, FG),
                    )
                    .on_press(move |s: &mut AppState| s.open_dm_with_friend(&uid_dm)),
                )
                .child(
                    icon_btn(
                        format!("dc-fr-more-{}", friend.id),
                        "Open friend options",
                        false,
                        false,
                        icon_more_horiz(16.0, FG),
                    )
                    .on_press({
                        let more_key = format!("dc-fr-more-{}", friend.id);
                        move |s: &mut AppState| {
                            if let Some(f) = s.discord.friends.iter().find(|f| f.id == uid_more) {
                                s.open_context_menu_at_element(
                                    ContextMenuTarget::DiscordMember {
                                        guild_id: None,
                                        user_id: f.id.clone(),
                                        name: f.name.clone(),
                                        username: f.username.clone(),
                                        in_voice: false,
                                    },
                                    &more_key,
                                );
                            }
                        }
                    }),
                ),
        );
    } else if friend.kind == "incoming" {
        let uid_acc = uid.clone();
        let uid_dec = uid.clone();
        card = card.child(
            row()
                .gap(4.0)
                .center_y()
                .child(
                    icon_btn(
                        format!("dc-fr-acc-{}", friend.id),
                        "Accept friend request",
                        false,
                        false,
                        icon_check(15.0, good()),
                    )
                    .on_press(move |s: &mut AppState| s.accept_discord_friend(&uid_acc)),
                )
                .child(
                    icon_btn(
                        format!("dc-fr-dec-{}", friend.id),
                        "Decline friend request",
                        false,
                        true,
                        icon_close(15.0, bad()),
                    )
                    .on_press(move |s: &mut AppState| s.remove_discord_friend(&uid_dec)),
                ),
        );
    } else {
        let uid_can = uid.clone();
        card = card.child(
            icon_btn(
                format!("dc-fr-can-{}", friend.id),
                "Cancel friend request",
                false,
                true,
                icon_close(15.0, bad()),
            )
            .on_press(move |s: &mut AppState| s.remove_discord_friend(&uid_can)),
        );
    }

    card
}

fn blocked_card(s: &AppState, person: &DiscordRestricted, _sc: f32, scale: f32) -> El {
    let uid = person.id.clone();
    glassy_ring(
        row()
            .key(format!("dc-blocked-{}", person.id))
            .w_full()
            .min_w(0.0)
            .h(60.0)
            .pl(12.0)
            .pr(10.0)
            .py(8.0)
            .gap(12.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .continuous_corners()
            .clip_rounded(RADIUS_SMALL)
            .fill(card_surface()),
    )
    .child(avatar_box(
        s,
        person.avatar.as_deref(),
        &person.name,
        40.0,
        20.0,
        None,
        false,
        scale,
    ))
    .child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(person.name.clone())
                    .font(type_section())
                    .color(FG)
                    .truncate(),
            )
            .child(
                text(
                    person
                        .username
                        .as_deref()
                        .map(|u| format!("@{u}"))
                        .unwrap_or_else(|| "Blocked".into()),
                )
                .font(type_small())
                .color(fg_muted())
                .truncate(),
            ),
    )
    .child(
        glassy_ring(
            row()
                .key(format!("dc-unblock-{}", person.id))
                .role("button")
                .label("Unblock")
                .cursor(Cursor::Pointer)
                .focusable(true)
                .hit()
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .h(30.0)
                .px(12.0)
                .center_y()
                .radius(RADIUS_PILL)
                .fill(TRANSPARENT)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .motion(SPRING_QUICK)
                .on_press(move |s: &mut AppState| s.remove_discord_friend(&uid)),
        )
        .child(text("Unblock").font(type_control()).color(FG)),
    )
}

fn virtual_friend_grid(
    grid_key: &'static str,
    ids: Vec<String>,
    cols: usize,
    sc: f32,
    scale: f32,
) -> El {
    let row_count = ids.len().div_ceil(cols);
    let ids_rc = Rc::new(ids);
    let ids_k = Rc::clone(&ids_rc);
    let ids_b = Rc::clone(&ids_rc);
    col()
        .key(grid_key)
        .w_full()
        .gap(10.0)
        .growth(GrowthSpec::default())
        .virtual_rows(
            row_count,
            60.0,
            move |_s: &AppState, r| {
                let first = ids_k.get(r * cols).map(String::as_str).unwrap_or("empty");
                Cow::Owned(format!("{grid_key}-r{r}-{first}"))
            },
            move |s: &AppState, r| {
                let start = r * cols;
                let end = (start + cols).min(ids_b.len());
                let mut row_grid = el().w_full().equal_columns(cols).gaps(8.0, 10.0);
                for id in &ids_b[start..end] {
                    if let Some(f) = s.discord.friends.iter().find(|f| f.id == *id) {
                        row_grid = row_grid.child(friend_card(s, f, sc, scale));
                    }
                }
                row_grid
            },
        )
}

fn virtual_blocked_grid(
    grid_key: &'static str,
    ids: Vec<String>,
    cols: usize,
    sc: f32,
    scale: f32,
) -> El {
    let row_count = ids.len().div_ceil(cols);
    let ids_rc = Rc::new(ids);
    let ids_k = Rc::clone(&ids_rc);
    let ids_b = Rc::clone(&ids_rc);
    col()
        .key(grid_key)
        .w_full()
        .gap(10.0)
        .growth(GrowthSpec::default())
        .virtual_rows(
            row_count,
            60.0,
            move |_s: &AppState, r| {
                let first = ids_k.get(r * cols).map(String::as_str).unwrap_or("empty");
                Cow::Owned(format!("{grid_key}-r{r}-{first}"))
            },
            move |s: &AppState, r| {
                let start = r * cols;
                let end = (start + cols).min(ids_b.len());
                let mut row_grid = el().w_full().equal_columns(cols).gaps(8.0, 10.0);
                for id in &ids_b[start..end] {
                    if let Some(p) = s.discord.blocked.iter().find(|b| b.id == *id) {
                        row_grid = row_grid.child(blocked_card(s, p, sc, scale));
                    }
                }
                row_grid
            },
        )
}

fn friends_panel(s: &AppState, sc: f32, scale: f32) -> El {
    let head_h = 48.0 * sc;
    let tab = s.discord.friends_tab;
    let q = s.discord.search_query.text.trim().to_lowercase();
    let incoming = s
        .discord
        .friends
        .iter()
        .filter(|f| f.kind == "incoming")
        .count() as i32;

    let mut tabs_row = row().role("tablist").gap(2.0).center_y();
    for t in DiscordFriendsTab::ALL {
        let active = tab == t;
        let mut pill = row()
            .key(t.key())
            .role("tab")
            .label(t.label())
            .checked(active)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .hit()
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .h(32.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(if active { FG } else { TRANSPARENT })
            .hover(if active {
                primary_hover_fill()
            } else {
                hover_fill()
            })
            .press(if active {
                primary_press_fill()
            } else {
                pressed_fill()
            })
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .motion(SPRING_QUICK)
            .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
                if tx.by_keys() {
                    tx.instant();
                }
                s.discord.friends_tab = t;
            })
            .child(text(t.label()).font(type_control()).color(if active {
                PRIMARY_FG
            } else {
                fg_muted()
            }));
        if t == DiscordFriendsTab::Pending && incoming > 0 {
            pill = pill.child(mention_badge(incoming, None, sc));
        }
        tabs_row = tabs_row.child(pill);
    }

    let search_box = glassy_ring(
        row()
            .w(234.0)
            .h(32.0)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(TRANSPARENT),
    )
    .child(icon_search(15.0, fg_muted()))
    .child(
        text_input(&s.discord.search_query, type_body())
            .key("dc-friends-search")
            .label("Search friends")
            .cursor(Cursor::Text)
            .grow(1.0)
            .single_line()
            .color(FG)
            .placeholder("Search friends", fg_muted())
            .on_edit(edit_access(|s: &mut AppState| &mut s.discord.search_query)),
    );

    let add_btn =
        glassy_ring(
            row()
                .key("dc-add-friend-toggle")
                .role("button")
                .label("Add friend")
                .checked(s.discord.add_friend_open)
                .expanded(s.discord.add_friend_open)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .hit()
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .h(32.0)
                .px(12.0)
                .center_y()
                .radius(RADIUS_PILL)
                .fill(if s.discord.add_friend_open {
                    FG
                } else {
                    TRANSPARENT
                })
                .hover(if s.discord.add_friend_open {
                    primary_hover_fill()
                } else {
                    hover_fill()
                })
                .press(if s.discord.add_friend_open {
                    primary_press_fill()
                } else {
                    pressed_fill()
                })
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .motion(SPRING_QUICK)
                .on_press_tx(|s: &mut AppState, tx| {
                    let open = !s.discord.add_friend_open;
                    s.discord.add_friend_open = open;
                    if open {
                        tx.focus_when_shown("dc-add-friend-input", false);
                    }
                }),
        )
        .child(text("Add friend").font(type_control()).color(
            if s.discord.add_friend_open {
                PRIMARY_FG
            } else {
                FG
            },
        ));

    let header = row()
        .w_full()
        .h(head_h)
        .pl(8.0)
        .gap(12.0)
        .center_y()
        .child(
            text("Friends")
                .key("dc-friends-title")
                .font(type_section())
                .color(FG),
        )
        .child(tabs_row)
        .child(
            row()
                .grow(1.0)
                .justify_end()
                .gap(8.0)
                .center_y()
                .child(search_box)
                .child(add_btn),
        );

    let matches_name = |name: &str, username: Option<&str>| {
        q.is_empty()
            || name.to_lowercase().contains(&q)
            || username.is_some_and(|u| u.to_lowercase().contains(&q))
    };

    let cols = if sc > 1.15 { 2 } else { 3 };

    let mut pane = col()
        .key(format!("dc-friends-pane-{}", tab.key()))
        .w_full()
        .pt(4.0)
        .transition(
            Transition::offset(0.0, 8.0)
                .combined(Transition::opacity())
                .springs(SpringPair::new(SPRING_BASE, SPRING_QUICK)),
        );

    if tab == DiscordFriendsTab::Blocked {
        let blocked_ids: Vec<String> = s
            .discord
            .blocked
            .iter()
            .filter(|b| matches_name(&b.name, b.username.as_deref()))
            .map(|b| b.id.clone())
            .collect();
        if !blocked_ids.is_empty() {
            pane = pane
                .child(
                    row()
                        .key("dc-friends-sec-blocked-row")
                        .w_full()
                        .h(16.0)
                        .center_y()
                        .mt(10.0)
                        .mb(4.0)
                        .mx(8.0)
                        .child(
                            text(format!("Blocked · {}", blocked_ids.len()))
                                .font(type_section())
                                .color(fg_muted()),
                        ),
                )
                .child(virtual_blocked_grid(
                    "dc-friends-grid-blocked",
                    blocked_ids,
                    cols,
                    sc,
                    scale,
                ));
        } else {
            let empty_msg = if q.is_empty() {
                "No blocked users."
            } else {
                "No match by that name."
            };
            pane = pane.child(
                text(empty_msg)
                    .font(type_body())
                    .color(fg_muted())
                    .px(8.0)
                    .py(12.0),
            );
        }
    } else {
        let listed: Vec<&DiscordFriend> = match tab {
            DiscordFriendsTab::Pending => s
                .discord
                .friends
                .iter()
                .filter(|f| f.kind != "friend" && matches_name(&f.name, f.username.as_deref()))
                .collect(),
            DiscordFriendsTab::All => s
                .discord
                .friends
                .iter()
                .filter(|f| f.kind == "friend" && matches_name(&f.name, f.username.as_deref()))
                .collect(),
            DiscordFriendsTab::Online => s
                .discord
                .friends
                .iter()
                .filter(|f| {
                    f.kind == "friend"
                        && f.status != "offline"
                        && matches_name(&f.name, f.username.as_deref())
                })
                .collect(),
            DiscordFriendsTab::Blocked => Vec::new(),
        };

        let (active_ids, rest_ids): (Vec<String>, Vec<String>) = if tab == DiscordFriendsTab::Online
        {
            let (a, r): (Vec<_>, Vec<_>) = listed.into_iter().partition(|f| f.activity.is_some());
            (
                a.into_iter().map(|f| f.id.clone()).collect(),
                r.into_iter().map(|f| f.id.clone()).collect(),
            )
        } else {
            (
                Vec::new(),
                listed.into_iter().map(|f| f.id.clone()).collect(),
            )
        };

        if !active_ids.is_empty() {
            pane = pane
                .child(
                    row()
                        .key("dc-friends-sec-active-row")
                        .w_full()
                        .h(16.0)
                        .center_y()
                        .mt(10.0)
                        .mb(4.0)
                        .mx(8.0)
                        .child(
                            text("Active now")
                                .key("dc-friends-sec-active")
                                .font(type_section())
                                .color(fg_muted()),
                        ),
                )
                .child(virtual_friend_grid(
                    "dc-friends-grid-active",
                    active_ids,
                    cols,
                    sc,
                    scale,
                ));
        }

        if !rest_ids.is_empty() {
            pane = pane
                .child(
                    row()
                        .key("dc-friends-sec-rest-row")
                        .w_full()
                        .h(16.0)
                        .center_y()
                        .mt(10.0)
                        .mb(4.0)
                        .mx(8.0)
                        .child(
                            text(tab.section_label())
                                .key("dc-friends-sec-rest")
                                .font(type_section())
                                .color(fg_muted()),
                        ),
                )
                .child(virtual_friend_grid(
                    "dc-friends-grid-rest",
                    rest_ids,
                    cols,
                    sc,
                    scale,
                ));
        }

        if s.discord.friends.is_empty()
            || (tab == DiscordFriendsTab::Pending
                && !s
                    .discord
                    .friends
                    .iter()
                    .any(|f| f.kind != "friend" && matches_name(&f.name, f.username.as_deref())))
            || (tab == DiscordFriendsTab::Online
                && !s.discord.friends.iter().any(|f| {
                    f.kind == "friend"
                        && f.status != "offline"
                        && matches_name(&f.name, f.username.as_deref())
                }))
            || (tab == DiscordFriendsTab::All
                && !s
                    .discord
                    .friends
                    .iter()
                    .any(|f| f.kind == "friend" && matches_name(&f.name, f.username.as_deref())))
        {
            let empty_msg = if !q.is_empty() {
                "No match by that name."
            } else if tab == DiscordFriendsTab::Pending {
                "No pending requests."
            } else {
                "No friends here yet."
            };
            pane = pane.child(
                text(empty_msg)
                    .font(type_body())
                    .color(fg_muted())
                    .px(8.0)
                    .py(12.0),
            );
        }
    }

    panel_frame(
        col()
            .key("dc-friends-panel")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .px(8.0)
            .pb(8.0),
    )
    .child(header)
    .child(
        col()
            .key("dc-friends-scroll")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(pane)
            .amoled_scroll_bar(),
    )
}

fn channel_or_dm_stage(s: &AppState, sc: f32, scale: f32) -> El {
    let head_h = 48.0 * sc;
    match s.discord.place {
        DiscordPlace::Messages => {
            let Some(dm) = s.discord.active_dm() else {
                return panel_frame(
                    col().grow(1.0).h_full().center().child(
                        text("Select a conversation")
                            .font(type_section())
                            .color(fg_muted()),
                    ),
                );
            };
            let dm_id = dm.id.clone();
            let in_call = s.discord.voice.channel_id.as_deref() == Some(dm.id.as_str())
                && s.discord.voice.state != "off";

            let header = row()
                .w_full()
                .h(head_h)
                .px(16.0)
                .gap(10.0)
                .justify_between()
                .center_y()
                .clip_rounded(0.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(10.0)
                        .center_y()
                        .child(avatar_with_look(
                            s,
                            dm.avatar.as_deref(),
                            dm.look.as_ref(),
                            &dm.name,
                            28.0,
                            14.0,
                            if dm.group { None } else { dm.status.as_deref() },
                            false,
                            BG,
                            scale,
                        ))
                        .child(
                            row()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(8.0)
                                .center_y()
                                .child(
                                    text(dm.name.clone())
                                        .font(type_section())
                                        .color(FG)
                                        .truncate(),
                                )
                                .child(
                                    text(if dm.group {
                                        let count =
                                            dm.members.as_ref().map(|m| m.len() + 1).unwrap_or(2);
                                        format!(
                                            "{count} {}",
                                            if count == 1 { "member" } else { "members" }
                                        )
                                    } else {
                                        dm.subtitle
                                            .as_deref()
                                            .map(|sub| {
                                                sub.split_whitespace().collect::<Vec<_>>().join(" ")
                                            })
                                            .filter(|sub| !sub.is_empty())
                                            .unwrap_or_else(|| {
                                                status_label(
                                                    dm.status.as_deref().unwrap_or("offline"),
                                                )
                                                .into()
                                            })
                                    })
                                    .font(type_small())
                                    .color(fg_muted())
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .truncate(),
                                ),
                        ),
                )
                .child({
                    let dm_id_vid = dm.id.clone();
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(
                            icon_btn(
                                if in_call {
                                    "dc-dm-leave".into()
                                } else {
                                    "dc-dm-call".into()
                                },
                                if in_call {
                                    "Leave call"
                                } else {
                                    "Start a voice call"
                                },
                                in_call,
                                in_call,
                                if in_call {
                                    icon_phone_off(16.0, bad())
                                } else {
                                    icon_phone(16.0, fg_muted())
                                },
                            )
                            .on_press(move |s: &mut AppState| {
                                if in_call {
                                    s.leave_discord_voice();
                                } else {
                                    s.join_discord_voice(None, &dm_id);
                                }
                            }),
                        )
                        .child(
                            icon_btn(
                                "dc-dm-video".into(),
                                "Start a video call",
                                false,
                                false,
                                exo_kit::icon_camera(16.0, fg_muted()),
                            )
                            .on_press(move |s: &mut AppState| {
                                if !in_call {
                                    s.join_discord_voice(None, &dm_id_vid);
                                }
                            }),
                        )
                        .child(discord_chat::header_tools(s))
                });

            let chat_body = discord_chat::timeline_and_composer(
                s,
                &dm.id,
                if dm.group {
                    format!("Message {}", dm.name)
                } else {
                    format!("Message @{}", dm.name)
                },
                dm.name.clone(),
                dm.subtitle.clone().unwrap_or_else(|| {
                    "No messages yet. Send one to start the conversation.".into()
                }),
                true,
                scale,
            );

            panel_frame(col().key("dc-dm-stage").grow(1.0).min_w(0.0).h_full())
                .child(header)
                .child(chat_body)
        }
        DiscordPlace::Servers => {
            if let Some(ref page_id) = s.discord.admin.active_server_page
                && let Some(ref gid) = s.discord.active_guild_id
            {
                let chans = s.discord.channels_by_guild.get(gid);
                return discord_admin::server_page_view(s, gid, chans, page_id, scale);
            }
            let Some(ch) = s.discord.active_channel() else {
                return panel_frame(
                    col().grow(1.0).h_full().center().child(
                        text("Pick a channel")
                            .font(type_section())
                            .color(fg_muted()),
                    ),
                );
            };
            let gid = s.discord.active_guild_id.clone();
            if ch.kind == "forum" || matches!(ch.channel_type, 15 | 16) {
                return discord_admin::forum_view(s, ch, scale);
            }
            let is_voice = matches!(ch.kind.as_str(), "voice" | "stage");
            if is_voice {
                return discord_voice::voice_stage_view(s, gid.as_deref(), ch, scale);
            }

            let guild_prefix = s
                .discord
                .active_guild()
                .map(|g| format!("{} · ", g.name))
                .unwrap_or_else(|| "· ".into());
            let raw_topic = ch.topic.as_deref().map(str::trim).filter(|t| !t.is_empty());
            let raw_status = ch
                .status
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty());
            let topic_expanded = raw_topic.is_some()
                && s.discord.topic_expanded_channel.as_deref() == Some(ch.id.as_str());
            let topic_el = if let Some(full_topic) = raw_topic {
                let single_line = full_topic.split_whitespace().collect::<Vec<_>>().join(" ");
                let ch_toggle = ch.id.clone();
                el().key("dc-channel-topic")
                    .role("button")
                    .label(format!("Channel topic: {single_line}"))
                    .checked(topic_expanded)
                    .help(full_topic.to_string())
                    .grow(1.0)
                    .min_w(0.0)
                    .px(4.0)
                    .py(3.0)
                    .radius(RADIUS_SMALL)
                    .clip_rounded(RADIUS_SMALL)
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(SPRING_QUICK, SPRING_BASE)
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                    .cursor(Cursor::Pointer)
                    .hit()
                    .press_on_down()
                    .on_press(move |s: &mut AppState| {
                        if s.discord.topic_expanded_channel.as_deref() == Some(ch_toggle.as_str()) {
                            s.discord.topic_expanded_channel = None;
                        } else {
                            s.discord.topic_expanded_channel = Some(ch_toggle.clone());
                        }
                    })
                    .child(
                        text(format!("{guild_prefix}{single_line}"))
                            .font(type_small())
                            .color(fg_muted())
                            .w_full()
                            .min_w(0.0)
                            .truncate(),
                    )
            } else if let Some(st) = raw_status {
                let single_line = st.split_whitespace().collect::<Vec<_>>().join(" ");
                text(format!("{guild_prefix}{single_line}"))
                    .font(type_small())
                    .color(fg_muted())
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate()
                    .help_when_truncated(st.to_string())
            } else {
                el()
            };
            let mut header = col()
                .key("dc-channel-header")
                .w_full()
                .clip_rounded(0.0)
                .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
                .child(
                    row()
                        .w_full()
                        .h(head_h)
                        .px(16.0)
                        .gap(10.0)
                        .justify_between()
                        .center_y()
                        .clip_rounded(0.0)
                        .child(
                            row()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(8.0)
                                .center_y()
                                .child(icon_hash(16.0, fg_muted()))
                                .child(text(ch.name.clone()).font(type_section()).color(FG))
                                .child(topic_el),
                        )
                        .child(discord_chat::header_tools(s)),
                );
            if topic_expanded && let Some(full_topic) = raw_topic {
                header = header.child(
                    row()
                        .key("dc-channel-topic-expanded")
                        .w_full()
                        .px(16.0)
                        .pb(10.0)
                        .gap(8.0)
                        .child(
                            text(full_topic.to_string())
                                .font(type_small())
                                .color(fg_muted())
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap(),
                        )
                        .child(
                            IconBtn::quiet(
                                "dc-channel-topic-close",
                                "Collapse channel topic",
                                icon_close(12.0, fg_muted()),
                            )
                            .compact()
                            .on_press(|s: &mut AppState| {
                                s.discord.topic_expanded_channel = None;
                            }),
                        ),
                );
            }

            let stage_pane = discord_chat::timeline_and_composer(
                s,
                &ch.id,
                format!("Message #{}", ch.name),
                format!("Welcome to #{}", ch.name),
                ch.topic
                    .clone()
                    .unwrap_or_else(|| format!("This is the start of the #{} channel.", ch.name)),
                ch.can_send != Some(false),
                scale,
            );

            panel_frame(col().key("dc-channel-stage").grow(1.0).min_w(0.0).h_full())
                .child(header)
                .child(stage_pane)
        }
        DiscordPlace::Home => el(),
    }
}

fn member_skeleton_row(sc: f32) -> El {
    row()
        .w_full()
        .h(44.0 * sc)
        .px(8.0)
        .gap(10.0)
        .center_y()
        .child(el().size(32.0, 32.0).radius(16.0).fill(subtle_fill()))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(
                    el().w(120.0)
                        .h(10.0)
                        .radius(RADIUS_SMALL)
                        .fill(subtle_fill()),
                )
                .child(el().w(76.0).h(8.0).radius(RADIUS_SMALL).fill(subtle_fill())),
        )
}

fn right_members_panel(s: &AppState, sc: f32, scale: f32) -> Option<El> {
    if !s.discord.show_members {
        return None;
    }
    let people_w = 300.0 * sc;
    let head_h = 48.0 * sc;
    match s.discord.place {
        DiscordPlace::Servers => {
            let gid = s.discord.active_guild_id.as_deref()?;
            let body = if let Some(ml) = s.discord.members_by_guild.get(gid) {
                let total_rows = ml
                    .rows
                    .unwrap_or(ml.items.len() as i32)
                    .max(ml.items.len() as i32)
                    .max(0) as usize;
                let gid_k = gid.to_string();
                let gid_b = gid.to_string();
                let gid_p = gid.to_string();
                col()
                    .key(format!("dc-members-vrows-{gid}"))
                    .w_full()
                    .pt(4.0)
                    .px(8.0)
                    .pb(76.0)
                    .gap(2.0)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        total_rows,
                        44.0 * sc,
                        move |s: &AppState, idx| {
                            match s
                                .discord
                                .members_by_guild
                                .get(&gid_k)
                                .and_then(|l| l.items.get(idx))
                                .and_then(|it| it.as_ref())
                            {
                                Some(DiscordMemberItem::Group { group, .. }) => {
                                    Cow::Owned(format!("dc-mem-grp-{idx}-{group}"))
                                }
                                Some(DiscordMemberItem::Member(m)) => {
                                    Cow::Owned(format!("dc-mem-{}", m.id))
                                }
                                None => Cow::Owned(format!("dc-mem-skel-{idx}")),
                            }
                        },
                        move |s: &AppState, idx| {
                            let Some(item) = s
                                .discord
                                .members_by_guild
                                .get(&gid_b)
                                .and_then(|l| l.items.get(idx))
                                .and_then(|it| it.as_ref())
                            else {
                                return member_skeleton_row(sc);
                            };
                            match item {
                                DiscordMemberItem::Group { group, count } => text(format!(
                                    "{group} ({count})"
                                ))
                                .font(type_section())
                                .color(fg_muted())
                                .pt(if idx == 0 { 6.0 } else { 12.0 })
                                .px(8.0)
                                .pb(4.0),
                                DiscordMemberItem::Member(m) => {
                                    let offline = m.status == "offline";
                                    let uid = m.id.clone();
                                    let uid_ctx = m.id.clone();
                                    let gid_open = gid_b.clone();
                                    let gid_ctx = gid_b.clone();
                                    let role_hex = m.color.as_deref().or_else(|| {
                                        s.discord.settings_ext.guild_member_color(&gid_b, &m.id)
                                    });
                                    let role_style = s.discord.settings_ext.role_style.as_str();
                                    let name_color = if offline {
                                        fg_muted()
                                    } else if role_style == "username" {
                                        lift_role_color(role_hex, false)
                                    } else {
                                        FG
                                    };
                                    let mut name_row = row().gap(5.0).center_y();
                                    if role_style == "dot"
                                        && let Some(hx) = role_hex
                                    {
                                        name_row = name_row.child(
                                            el().size(8.0, 8.0)
                                                .radius(4.0)
                                                .fill(lift_role_color(Some(hx), offline)),
                                        );
                                    }
                                    name_row = name_row.child(styled_name_text(
                                        text(m.name.clone()).font(type_control()).truncate(),
                                        (!offline).then_some(m.look.as_deref()).flatten(),
                                        name_color,
                                    ));
                                    if m.bot {
                                        name_row = name_row.child(icon_check(12.0, fg_muted()));
                                    }
                                    if let Some(tag) =
                                        m.look.as_deref().and_then(|l| l.tag.as_ref())
                                        && !tag.tag.is_empty()
                                    {
                                        name_row = name_row.child(clan_tag_chip(s, tag, sc, scale));
                                    }
                                    let sub = if m.in_voice.is_some() {
                                        Some("In voice".to_string())
                                    } else {
                                        m.activity.clone()
                                    };
                                    apply_sidebar_row(
                                        row()
                                            .key(format!("dc-mem-{}", m.id))
                                            .role("button")
                                            .label(m.name.clone())
                                            .w_full()
                                            .h(44.0 * sc)
                                            .px(8.0)
                                            .gap(10.0)
                                            .center_y(),
                                        false,
                                    )
                                    .on_press(move |s: &mut AppState| {
                                        let found = s
                                            .discord
                                            .members_by_guild
                                            .get(&gid_open)
                                            .and_then(|l| {
                                                l.items.iter().flatten().find_map(|it| match it {
                                                    DiscordMemberItem::Member(mm)
                                                        if mm.id == uid =>
                                                    {
                                                        Some((mm.name.clone(), mm.avatar.clone()))
                                                    }
                                                    _ => None,
                                                })
                                            });
                                        if let Some((name, av)) = found {
                                            s.open_user_profile_dialog(
                                                crate::discord_chat_state::ProfileOpenRequest {
                                                    user_id: &uid,
                                                    guild_id: Some(&gid_open),
                                                    fallback_name: &name,
                                                    fallback_username: "",
                                                    fallback_avatar: av.as_deref(),
                                                    full: false,
                                                    tab: crate::discord_chat_state::ProfileTab::About,
                                                },
                                            );
                                        }
                                    })
                                    .on_secondary_press(move |s: &mut AppState, pos, _| {
                                        let found = s
                                            .discord
                                            .members_by_guild
                                            .get(&gid_ctx)
                                            .and_then(|l| {
                                                l.items.iter().flatten().find_map(|it| match it {
                                                    DiscordMemberItem::Member(mm)
                                                        if mm.id == uid_ctx =>
                                                    {
                                                        Some((
                                                            mm.name.clone(),
                                                            mm.in_voice.is_some(),
                                                        ))
                                                    }
                                                    _ => None,
                                                })
                                            });
                                        if let Some((name, in_voice)) = found {
                                            s.open_context_menu(
                                                ContextMenuTarget::DiscordMember {
                                                    guild_id: Some(gid_ctx.clone()),
                                                    user_id: uid_ctx.clone(),
                                                    name,
                                                    username: None,
                                                    in_voice,
                                                },
                                                pos.x,
                                                pos.y,
                                            );
                                        }
                                    })
                                    .child(
                                        el().opacity(if offline { 0.55 } else { 1.0 }).child(
                                            avatar_with_look(
                                                s,
                                                m.avatar.as_deref(),
                                                m.look.as_deref(),
                                                &m.name,
                                                32.0,
                                                16.0,
                                                Some(&m.status),
                                                s.discord.speaking.contains(&m.id),
                                                BG,
                                                scale,
                                            ),
                                        ),
                                    )
                                    .child(
                                        col().grow(1.0).min_w(0.0).gap(1.0).child(name_row).child(
                                            if let Some(sub_txt) = sub {
                                                text(sub_txt)
                                                    .font(type_label())
                                                    .color(if m.in_voice.is_some() {
                                                        good()
                                                    } else {
                                                        fg_faint()
                                                    })
                                                    .truncate()
                                            } else {
                                                el()
                                            },
                                        ),
                                    )
                                }
                            }
                        },
                    )
                    .on_visible_rows(move |s: &mut AppState, range| {
                        s.request_discord_members_page(&gid_p, range);
                        false
                    })
            } else {
                col().w_full().pt(4.0).px(8.0).child(
                    text("Loading members…")
                        .font(type_small())
                        .color(fg_muted())
                        .px(10.0)
                        .py(10.0),
                )
            };

            Some(
                panel_frame(col().key("dc-members-panel").w(people_w).h_full())
                    .child(
                        row()
                            .w_full()
                            .h(head_h)
                            .px(16.0)
                            .center_y()
                            .child(text("Members").font(type_section()).color(FG)),
                    )
                    .child(
                        col()
                            .key("dc-members-scroll")
                            .grow(1.0)
                            .w_full()
                            .min_h(0.0)
                            .scroll(ScrollSpec {
                                stick_bottom: false,
                            })
                            .child(body)
                            .amoled_scroll_bar(),
                    ),
            )
        }
        DiscordPlace::Messages => {
            let dm = s.discord.active_dm()?;
            if dm.group {
                let mut panel = panel_frame(
                    col()
                        .key("dc-dm-info")
                        .w(people_w)
                        .h_full()
                        .px(16.0)
                        .py(16.0)
                        .gap(12.0),
                );
                let members = dm.members.as_deref().unwrap_or(&[]);
                let total = members.len() + 1;
                panel = panel.child(
                    text(format!(
                        "{} · {total}",
                        if total == 1 { "Member" } else { "Members" }
                    ))
                    .font(type_section())
                    .color(FG),
                );
                let mut list = col().w_full().gap(4.0);
                for m in members {
                    let offline = m.status == "offline";
                    let uid = m.id.clone();
                    let uid_ctx = m.id.clone();
                    let name_ctx = m.name.clone();
                    let user_ctx = m.username.clone();
                    list = list.child(
                        apply_sidebar_row(
                            row()
                                .key(format!("dc-grp-mem-{}", m.id))
                                .role("button")
                                .label(m.name.clone())
                                .w_full()
                                .h(40.0 * sc)
                                .px(8.0)
                                .gap(10.0)
                                .center_y(),
                            false,
                        )
                        .on_press(move |s: &mut AppState| s.open_dm_with_friend(&uid))
                        .on_secondary_press(move |s: &mut AppState, pos, _| {
                            s.open_context_menu(
                                ContextMenuTarget::DiscordMember {
                                    guild_id: None,
                                    user_id: uid_ctx.clone(),
                                    name: name_ctx.clone(),
                                    username: user_ctx.clone(),
                                    in_voice: false,
                                },
                                pos.x,
                                pos.y,
                            );
                        })
                        .child(
                            el().opacity(if offline { 0.55 } else { 1.0 })
                                .child(avatar_box(
                                    s,
                                    m.avatar.as_deref(),
                                    &m.name,
                                    30.0,
                                    15.0,
                                    Some(&m.status),
                                    false,
                                    scale,
                                )),
                        )
                        .child(
                            text(m.name.clone())
                                .font(type_control())
                                .color(if offline { fg_muted() } else { FG })
                                .truncate(),
                        ),
                    );
                }
                panel = panel.child(list);
                Some(panel)
            } else {
                let uid_opt = dm.user_id.as_deref();
                let loaded = uid_opt.and_then(|u| s.discord.profiles_by_user.get(u));
                let prof = loaded.and_then(|r| r.profile.as_ref());
                let banner_url = prof.and_then(|p| {
                    p.user_profile
                        .as_ref()
                        .and_then(|up| up.banner.as_deref())
                        .or(p.user.banner.as_deref())
                        .filter(|b| !b.is_empty())
                        .map(|hash| {
                            if hash.starts_with("http") {
                                hash.to_string()
                            } else {
                                format!(
                                    "https://cdn.discordapp.com/banners/{}/{hash}.png?size=600",
                                    p.user.id
                                )
                            }
                        })
                });
                let accent_color = prof
                    .and_then(|p| {
                        p.user_profile
                            .as_ref()
                            .and_then(|up| up.accent_color)
                            .or(p.user.accent_color)
                            .or_else(|| {
                                p.user_profile
                                    .as_ref()
                                    .and_then(|up| up.theme_colors.as_ref())
                                    .and_then(|tc| tc.first().copied())
                            })
                    })
                    .filter(|&c| c != 0)
                    .map(|c| hex(c, 1.0))
                    .or_else(|| {
                        prof.and_then(|p| p.user.banner_color.as_deref())
                            .and_then(parse_hex_color)
                    });
                let banner_el = if let Some(ref burl) = banner_url
                    && let Some(img) = s.discord_remote_image_sized(burl, 600.0, scale)
                {
                    el().w_full()
                        .h(105.0)
                        .clip_rounded(0.0)
                        .pixels_fit(img.pixels(), SurfaceFit::Fill)
                } else {
                    el().w_full()
                        .h(105.0)
                        .fill(accent_color.unwrap_or_else(subtle_fill))
                };

                let avatar_wrap = el().w_full().h(46.0).child(
                    el().pin(Some(16.0), Some(-42.0), None, None)
                        .size(86.0, 86.0)
                        .radius(43.0)
                        .fill(BG)
                        .center()
                        .child(avatar_with_look(
                            s,
                            dm.avatar.as_deref(),
                            dm.look.as_ref(),
                            &dm.name,
                            78.0,
                            39.0,
                            dm.status.as_deref(),
                            false,
                            BG,
                            scale,
                        )),
                );

                let pronouns = prof
                    .and_then(|p| p.user_profile.as_ref())
                    .and_then(|up| up.pronouns.as_deref())
                    .filter(|s| !s.is_empty());
                let handle_str = dm
                    .username
                    .as_deref()
                    .or_else(|| prof.map(|p| p.user.username.as_str()))
                    .unwrap_or("");
                let sub_handle = match (handle_str.is_empty(), pronouns) {
                    (false, Some(pr)) => format!("{handle_str} · {pr}"),
                    (false, None) => handle_str.to_string(),
                    (true, Some(pr)) => pr.to_string(),
                    (true, None) => String::new(),
                };
                let custom_st = loaded
                    .and_then(|r| r.extras.as_ref())
                    .and_then(|e| e.presence.as_ref())
                    .filter(|pr| pr.activity_type == Some(4))
                    .and_then(|pr| pr.activity.as_deref())
                    .filter(|t| !t.is_empty());

                let mut body = col().w_full().px(16.0).pb(18.0).gap(12.0).child(
                    col()
                        .gap(2.0)
                        .child(styled_name_text(
                            text(dm.name.clone()).font(type_title()),
                            dm.look.as_ref(),
                            accent_color
                                .map(discord_md::lift_accent_color)
                                .unwrap_or(FG),
                        ))
                        .children(
                            (!sub_handle.is_empty())
                                .then(|| text(sub_handle).font(type_small()).color(fg_muted())),
                        )
                        .children(custom_st.map(|ct| {
                            text(ct.to_string())
                                .font(type_small())
                                .color(FG)
                                .pt(4.0)
                                .w_full()
                                .wrap()
                        })),
                );

                if let Some(p) = prof {
                    if !p.badges.is_empty() {
                        let mut badge_row = row().gap(6.0).wrap().center_y();
                        for b in &p.badges {
                            let url = if b.icon.starts_with("http") {
                                b.icon.clone()
                            } else {
                                format!("https://cdn.discordapp.com/badge-icons/{}.png", b.icon)
                            };
                            if let Some(img) = s.discord_remote_image_sized(&url, 48.0, scale) {
                                badge_row = badge_row.child(
                                    el().size(22.0, 22.0)
                                        .label(b.description.clone())
                                        .pixels_fit(img.pixels(), SurfaceFit::Fit),
                                );
                            }
                        }
                        body = body.child(badge_row);
                    }

                    let bio = p
                        .user_profile
                        .as_ref()
                        .and_then(|up| up.bio.as_deref())
                        .filter(|t| !t.trim().is_empty())
                        .or_else(|| p.user.bio.as_deref().filter(|t| !t.trim().is_empty()));
                    if let Some(bio_txt) = bio {
                        let no_ch = |_: &str| None;
                        let no_role = |_: &str| None;
                        let sc_lookup = |name: &str| {
                            crate::discord_pickers::lookup_guild_emoji_by_name(s, name)
                        };
                        let em_res = |eid: &str, animated: bool, px: f32| {
                            crate::discord_pickers::emoji_inline_pixels(
                                s, eid, animated, false, px, scale,
                            )
                        };
                        body = body.child(discord_md::render_markdown_full(
                            bio_txt,
                            &[],
                            &no_ch,
                            &no_role,
                            &sc_lookup,
                            &em_res,
                            &p.user.id,
                            true,
                        ));
                    }

                    if let Some(since) = format_snowflake_date(&p.user.id) {
                        body = body.child(el().w_full().h(1.0).fill(hairline())).child(
                            col()
                                .gap(4.0)
                                .child(text("Member since").font(type_label()).color(fg_muted()))
                                .child(text(since).font(type_small()).color(FG)),
                        );
                    }

                    if !p.connected_accounts.is_empty() {
                        let mut conns = col()
                            .w_full()
                            .gap(6.0)
                            .child(text("Connections").font(type_label()).color(fg_muted()));
                        for acc in &p.connected_accounts {
                            let mut crow = row()
                                .w_full()
                                .px(10.0)
                                .py(7.0)
                                .gap(8.0)
                                .center_y()
                                .radius(RADIUS_SMALL)
                                .fill(subtle_fill())
                                .border(1.0, hairline())
                                .child(
                                    text(acc.name.clone())
                                        .font(type_small())
                                        .color(FG)
                                        .grow(1.0)
                                        .truncate(),
                                );
                            if acc.verified {
                                crow = crow.child(icon_check(13.0, good()));
                            }
                            conns = conns.child(crow);
                        }
                        body = body
                            .child(el().w_full().h(1.0).fill(hairline()))
                            .child(conns);
                    }
                } else if let Some(ref sub) = dm.subtitle {
                    body = body.child(
                        col()
                            .gap(4.0)
                            .child(text("Activity").font(type_label()).color(fg_muted()))
                            .child(
                                text(sub.clone())
                                    .font(type_small())
                                    .color(FG)
                                    .w_full()
                                    .wrap(),
                            ),
                    );
                }

                if let Some(uid_s) = uid_opt.map(str::to_string) {
                    let uid_save = uid_s.clone();
                    body = body.child(el().w_full().h(1.0).fill(hairline())).child(
                        col()
                            .w_full()
                            .gap(4.0)
                            .child(text("Note").font(type_label()).color(fg_muted()))
                            .child(
                                text_input(&s.discord.profile_note_input, type_small())
                                    .key("dc-dm-profile-note")
                                    .label("Note")
                                    .placeholder("Add a note", fg_faint())
                                    .w_full()
                                    .min_h(32.0)
                                    .px(8.0)
                                    .py(6.0)
                                    .radius(RADIUS_SMALL)
                                    .fill(subtle_fill())
                                    .color(FG)
                                    .single_line()
                                    .on_edit(edit_access(|s: &mut AppState| {
                                        &mut s.discord.profile_note_input
                                    }))
                                    .on_submit(move |s: &mut AppState, _| {
                                        s.save_discord_profile_note(&uid_save);
                                    }),
                            ),
                    );
                }

                if let Some(p) = prof {
                    let mutual_g: Vec<&DiscordGuild> = p
                        .mutual_guilds
                        .iter()
                        .filter_map(|mg| s.discord.home.guilds.iter().find(|g| g.id == mg.id))
                        .collect();
                    if !mutual_g.is_empty() {
                        let mg_count = mutual_g.len();
                        let mut mlist = col().w_full().gap(4.0).child(
                            text(format!(
                                "{} · {mg_count}",
                                if mg_count == 1 {
                                    "Mutual server"
                                } else {
                                    "Mutual servers"
                                }
                            ))
                            .font(type_label())
                            .color(fg_muted()),
                        );
                        for g in mutual_g.into_iter().take(6) {
                            let gid_open = g.id.clone();
                            mlist = mlist.child(
                                apply_sidebar_row(
                                    row()
                                        .key(format!("dc-pf-mg-{}", g.id))
                                        .role("button")
                                        .label(g.name.clone())
                                        .w_full()
                                        .h(34.0)
                                        .px(6.0)
                                        .gap(8.0)
                                        .center_y(),
                                    false,
                                )
                                .on_press(move |s: &mut AppState| {
                                    s.open_discord_guild(&gid_open);
                                })
                                .child(avatar_box(
                                    s,
                                    g.icon.as_deref(),
                                    &g.name,
                                    24.0,
                                    6.0,
                                    None,
                                    false,
                                    scale,
                                ))
                                .child(
                                    text(g.name.clone()).font(type_small()).color(FG).truncate(),
                                ),
                            );
                        }
                        body = body
                            .child(el().w_full().h(1.0).fill(hairline()))
                            .child(mlist);
                    }

                    let mf_list = uid_opt.and_then(|u| s.discord.mutual_friends_by_user.get(u));
                    let mf_count = p
                        .mutual_friends_count
                        .unwrap_or_else(|| mf_list.map(|v| v.len() as u32).unwrap_or(0));
                    if mf_count > 0 || mf_list.is_some_and(|v| !v.is_empty()) {
                        let mut flist = col().w_full().gap(4.0).child(
                            text(format!(
                                "{} · {mf_count}",
                                if mf_count == 1 {
                                    "Mutual friend"
                                } else {
                                    "Mutual friends"
                                }
                            ))
                            .font(type_label())
                            .color(fg_muted()),
                        );
                        if let Some(friends) = mf_list {
                            for f in friends.iter().take(6) {
                                let fname = f
                                    .global_name
                                    .as_deref()
                                    .filter(|n| !n.is_empty())
                                    .unwrap_or(&f.username);
                                let fav = f.avatar_url();
                                let fid = f.id.clone();
                                let show_handle = !f.username.is_empty() && f.username != fname;
                                flist = flist.child(
                                    apply_sidebar_row(
                                        row()
                                            .key(format!("dc-pf-mf-{}", f.id))
                                            .role("button")
                                            .label(fname.to_string())
                                            .w_full()
                                            .h(if show_handle { 40.0 } else { 34.0 })
                                            .px(6.0)
                                            .gap(8.0)
                                            .center_y(),
                                        false,
                                    )
                                    .on_press(move |s: &mut AppState| {
                                        s.open_dm_with_friend(&fid);
                                    })
                                    .child(avatar_box(
                                        s,
                                        fav.as_deref(),
                                        fname,
                                        26.0,
                                        13.0,
                                        None,
                                        false,
                                        scale,
                                    ))
                                    .child(
                                        col()
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .child(
                                                text(fname.to_string())
                                                    .font(type_small())
                                                    .color(FG)
                                                    .truncate(),
                                            )
                                            .children(show_handle.then(|| {
                                                text(f.username.clone())
                                                    .font(type_label())
                                                    .color(fg_muted())
                                                    .truncate()
                                            })),
                                    ),
                                );
                            }
                        }
                        body = body
                            .child(el().w_full().h(1.0).fill(hairline()))
                            .child(flist);
                    }
                }

                Some(
                    panel_frame(
                        col()
                            .key("dc-dm-info")
                            .w(people_w)
                            .h_full()
                            .clip_rounded(RADIUS_PANEL),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .w_full()
                            .min_h(0.0)
                            .scroll(ScrollSpec {
                                stick_bottom: false,
                            })
                            .child(banner_el)
                            .child(avatar_wrap)
                            .child(body),
                    ),
                )
            }
        }
        DiscordPlace::Home => None,
    }
}

pub(crate) fn format_snowflake_date(id: &str) -> Option<String> {
    let raw: u64 = id.parse().ok()?;
    let ms = (raw >> 22) + 1_420_070_400_000;
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let mon = match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "Jan",
    };
    Some(format!("{mon} {d}, {year}"))
}

pub fn can_show_room(s: &AppState) -> bool {
    s.discord.home.me.is_some()
        && s.discord.status.state != "signedOut"
        && s.discord.status.state != "error"
        && (s.discord.status.state == "ready"
            || s.discord.status.state == "connecting"
            || s.discord.status.signed_in
            || s.discord.from_snapshot)
}

pub fn view(s: &AppState, scale: f32) -> El {
    if !can_show_room(s) {
        return signed_out_view(s);
    }

    let sc = ui_scale(s);
    let classic_layout = s.settings.discord_layout.as_deref() == Some("classic");

    let mut body = row().key("dc-body").grow(1.0).w_full().min_h(0.0).gap(GAP);
    if classic_layout {
        body = body.child(classic_server_rail(s, sc, scale));
    }

    if s.discord.place == DiscordPlace::Servers
        && let Some(guild) = s.discord.active_guild()
    {
        let on_voice = s
            .discord
            .active_channel()
            .is_some_and(|c| matches!(c.kind.as_str(), "voice" | "stage"));
        body = body
            .child(server_left_rail(s, guild, sc, scale))
            .child(channel_or_dm_stage(s, sc, scale));
        if s.discord.inbox_open {
            body = body.child(crate::discord_search::inbox_panel(s, sc, scale));
        } else if !on_voice || !s.discord.voice_ui.show_voice_chat {
            if let Some(drawer) = discord_chat::chat_drawer_panel(s, scale) {
                body = body.child(drawer);
            } else if let Some(panel) = right_members_panel(s, sc, scale) {
                body = body.child(panel);
            }
        }
    } else if s.discord.place == DiscordPlace::Messages {
        body = body
            .child(dm_sidebar(s, sc, scale))
            .child(channel_or_dm_stage(s, sc, scale));
        if s.discord.inbox_open {
            body = body.child(crate::discord_search::inbox_panel(s, sc, scale));
        } else if let Some(drawer) = discord_chat::chat_drawer_panel(s, scale) {
            body = body.child(drawer);
        } else if let Some(panel) = right_members_panel(s, sc, scale) {
            body = body.child(panel);
        }
    } else {
        body = body
            .child(dm_sidebar(s, sc, scale))
            .child(if s.discord.shop_open {
                discord_admin::shop_view(s, scale)
            } else {
                friends_panel(s, sc, scale)
            });
        if s.discord.inbox_open {
            body = body.child(crate::discord_search::inbox_panel(s, sc, scale));
        }
    }

    let mut room_col = col()
        .key("discord-room")
        .w_full()
        .h_full()
        .pt(52.0)
        .px(GAP)
        .pb(GAP)
        .gap(GAP)
        .fill(BG)
        .on_key(|s: &mut AppState, ev, _| ev.key == Key::Escape && s.close_discord_server_hover());
    if s.discord.settings_ext.streamer_mode {
        room_col = room_col.child(
            row()
                .key("dc-streamer-banner")
                .w_full()
                .h(34.0)
                .px(14.0)
                .justify_between()
                .center_y()
                .radius(RADIUS_CARD)
                .fill(warn().alpha(0.14))
                .border(1.0, warn().alpha(0.40))
                .child(
                    text("Streamer Mode is enabled — personal info, invite links, sounds, and notifications are hidden.")
                        .font(type_small())
                        .color(FG)
                        .truncate(),
                )
                .child(
                    glass_button_opt("dc-streamer-off", "Disable", None, false)
                        .on_press(|s: &mut AppState| s.set_discord_streamer_mode(false)),
                ),
        );
    }
    if classic_layout {
        room_col.child(body)
    } else {
        room_col.child(server_band(s, sc, scale)).child(body)
    }
}

fn server_hover_voice_channel_block(
    s: &AppState,
    guild: &DiscordGuild,
    ch: &HoverVoiceChannel<'_>,
    sc: f32,
    scale: f32,
) -> El {
    let members = ch.members;
    let total_count = ch.member_count.max(members.len());
    let gid = guild.id.clone();
    let cid = ch.id.to_string();
    let count_text = if let Some(lim) = ch.user_limit
        && lim > 0
    {
        format!("{total_count}/{lim}")
    } else {
        total_count.to_string()
    };
    let icon = if ch.locked {
        icon_lock(13.0, fg_muted())
    } else {
        icon_volume(14.0, good())
    };
    let ch_row = row()
        .key(format!("dc-hover-vc-{}-{}", guild.id, ch.id))
        .role("button")
        .label(format!(
            "Open {} in {}, {} in voice",
            ch.name, guild.name, total_count
        ))
        .w_full()
        .min_h(MENU_ROW_MIN_H * sc)
        .px(MENU_ROW_PAD_X)
        .py(4.0)
        .gap(8.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .fill(TRANSPARENT)
        .hover(hover_fill())
        .press(pressed_fill())
        .press_scale(ROW_PRESS_SCALE)
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .on_press(move |s: &mut AppState| {
            s.open_discord_guild_channel_preview(&gid, &cid);
        })
        .child(el().size(15.0, 15.0).center().child(icon))
        .child(
            text(ch.name.to_string())
                .font(type_control())
                .color(FG)
                .grow(1.0)
                .truncate(),
        )
        .child(text(count_text).font(tnum(type_label())).color(fg_faint()));

    let mut block = col().w_full().gap(2.0).child(ch_row);
    let shown = members.len().min(SERVER_HOVER_MAX_MEMBERS);
    for m in members.iter().take(shown) {
        let speaking = s.discord.speaking.contains(&m.id);
        let mut mrow = row()
            .key(format!("dc-hover-vc-mem-{}-{}", ch.id, m.id))
            .w_full()
            .h(24.0 * sc)
            .pl(MENU_ROW_PAD_X + 14.0)
            .pr(MENU_ROW_PAD_X)
            .gap(8.0)
            .center_y()
            .child(avatar_box(
                s,
                m.avatar.as_deref(),
                &m.name,
                18.0,
                9.0,
                None,
                speaking,
                scale,
            ))
            .child(
                text(m.name.clone())
                    .font(type_small())
                    .color(if speaking { FG } else { fg_muted() })
                    .grow(1.0)
                    .truncate(),
            );
        if m.stream {
            mrow = mrow.child(
                row()
                    .key(format!("dc-hover-vc-live-{}-{}", ch.id, m.id))
                    .px(5.0)
                    .py(1.0)
                    .gap(3.0)
                    .center_y()
                    .radius(4.0)
                    .fill(bad().alpha(0.22))
                    .child(icon_screen_share(10.0, bad()))
                    .child(text("Live").font(type_label()).color(bad())),
            );
        }
        if m.video {
            mrow = mrow.child(icon_video(11.0, good()));
        }
        if m.deaf || m.server_deaf {
            mrow = mrow.child(icon_headphones_off(11.0, fg_faint()));
        } else if m.mute || m.server_mute {
            mrow = mrow.child(icon_mic_off(11.0, fg_faint()));
        }
        block = block.child(mrow);
    }
    let extra = total_count.saturating_sub(shown);
    if extra > 0 {
        block = block.child(
            row()
                .key(format!("dc-hover-vc-more-{}", ch.id))
                .w_full()
                .pl(MENU_ROW_PAD_X + 40.0)
                .pr(MENU_ROW_PAD_X)
                .py(2.0)
                .child(
                    text(format!("+{extra}"))
                        .font(tnum(type_label()))
                        .color(fg_faint()),
                ),
        );
    }
    block
}

fn server_hover_card_overlay(s: &AppState) -> Option<El> {
    if s.context_menu.is_some()
        || s.discord.settings_open
        || s.discord.custom_status_open
        || s.discord.add_friend_open
        || s.discord.dm_search_open
    {
        return None;
    }
    let card = s.discord.server_hover_card.as_ref()?;
    let sc = ui_scale(s);
    let scale = 1.0;

    let (title, guilds): (String, Vec<&DiscordGuild>) = match &card.target {
        DiscordServerHoverTarget::Guild(gid) => {
            let g = s.discord.home.guilds.iter().find(|g| g.id == *gid)?;
            (g.name.clone(), vec![g])
        }
        DiscordServerHoverTarget::Folder(fk) => {
            let item = find_folder_item(s, fk)?;
            let members: Vec<&DiscordGuild> = item
                .guild_ids
                .iter()
                .filter_map(|id| s.discord.home.guilds.iter().find(|g| g.id == *id))
                .collect();
            if members.is_empty() {
                return None;
            }
            (folder_display_name(item), members)
        }
    };

    let is_folder = matches!(card.target, DiscordServerHoverTarget::Folder(_));
    let total_in_voice: usize = guilds.iter().map(|g| guild_voice_count(s, g)).sum();
    let mentions: i32 = guilds.iter().map(|g| g.mentions).sum();
    let unread = guilds.iter().any(|g| g.unread && !g.muted);

    let mut header = row()
        .w_full()
        .px(MENU_ROW_PAD_X)
        .py(6.0)
        .gap(8.0)
        .center_y()
        .child(
            text(title.clone())
                .key("dc-server-hover-title")
                .font(type_section())
                .color(FG)
                .grow(1.0)
                .truncate(),
        );
    if total_in_voice > 0 {
        header = header.child(
            row()
                .px(6.0)
                .py(2.0)
                .gap(4.0)
                .center_y()
                .radius(RADIUS_PILL)
                .fill(good().alpha(0.16))
                .child(icon_volume(11.0, good()))
                .child(
                    text(total_in_voice.to_string())
                        .font(tnum(type_label()))
                        .color(good()),
                ),
        );
    }

    let mut voice_sections: Vec<El> = Vec::new();
    let mut channel_count = 0usize;
    if total_in_voice > 0 {
        for g in &guilds {
            let g_voice = guild_voice_count(s, g);
            if g_voice == 0 {
                continue;
            }
            let active_chans = guild_hover_voice_channels(s, g);
            if is_folder {
                voice_sections.push(
                    row().w_full().px(MENU_ROW_PAD_X).pt(4.0).pb(2.0).child(
                        text(g.name.clone())
                            .font(type_label())
                            .color(fg_faint())
                            .truncate(),
                    ),
                );
            }
            if !active_chans.is_empty() {
                for ch in &active_chans {
                    channel_count += 1;
                    voice_sections.push(server_hover_voice_channel_block(s, g, ch, sc, scale));
                }
            } else {
                let summary = if g_voice == 1 {
                    "1 person in voice".to_string()
                } else {
                    format!("{g_voice} people in voice")
                };
                let gid_open = g.id.clone();
                voice_sections.push(
                    row()
                        .key(format!("dc-hover-vc-summary-{}", g.id))
                        .role("button")
                        .label(format!("Open {}, {summary}", g.name))
                        .w_full()
                        .min_h(MENU_ROW_MIN_H * sc)
                        .px(MENU_ROW_PAD_X)
                        .py(4.0)
                        .gap(8.0)
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .continuous_corners()
                        .fill(TRANSPARENT)
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .press_scale(ROW_PRESS_SCALE)
                        .hover_motion(SPRING_QUICK, SPRING_BASE)
                        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .hit()
                        .press_on_down()
                        .on_press(move |s: &mut AppState| s.open_discord_guild(&gid_open))
                        .child(icon_volume(14.0, good()))
                        .child(
                            text(summary)
                                .font(type_small())
                                .color(fg_muted())
                                .grow(1.0)
                                .truncate(),
                        ),
                );
            }
        }
    }

    let (side, align) = if card.classic {
        (rune::Side::Right, rune::Align::Start)
    } else {
        (rune::Side::Bottom, rune::Align::Center)
    };
    let transition = if s.discord_reduce_motion() {
        Transition::asymmetric(Transition::opacity(), Transition::opacity())
            .springs(SpringPair::new(SPRING_QUICK, SPRING_QUICK))
    } else {
        popover_transition_for(side, align)
    };

    let anchor_esc = card.anchor_key.clone();
    let mut body = col()
        .key("dc-server-hover-card")
        .role("region")
        .label(if total_in_voice > 0 {
            format!("{title}, {total_in_voice} in voice")
        } else {
            title
        })
        .anchored_fit(card.anchor_key.clone(), side, align, 8.0)
        .anchored_round()
        .padding(MENU_SURFACE_PAD)
        .gap(MENU_SURFACE_GAP)
        .radius(RADIUS_CARD)
        .continuous_corners()
        .clip_rounded(RADIUS_CARD)
        .hit()
        .cursor(Cursor::Default)
        .transition(transition)
        .hover_delays(Duration::ZERO, SERVER_HOVER_LEAVE_DELAY)
        .on_hover_change(|s: &mut AppState, inside, tx| s.hover_discord_server_card(inside, tx))
        .on_key(move |s: &mut AppState, ev, tx| {
            if ev.key == Key::Escape {
                if s.close_discord_server_hover() {
                    tx.focus_when_shown(anchor_esc.clone(), true);
                    return true;
                }
                return false;
            }
            if ev.mods.ctrl || ev.mods.alt || ev.mods.cmd || ev.mods.shift {
                return false;
            }
            if matches!(ev.key, Key::Up | Key::Down) {
                let rows = hover_card_channel_keys(s);
                if rows.is_empty() {
                    return false;
                }
                let cur = tx.focused().and_then(|k| rows.iter().position(|r| r == k));
                match (&ev.key, cur) {
                    (Key::Up, Some(0)) => {
                        tx.focus_when_shown(anchor_esc.clone(), true);
                        tx.live_only();
                        return true;
                    }
                    (Key::Up, Some(i)) => {
                        tx.focus_when_shown(rows[i - 1].clone(), true);
                        tx.live_only();
                        return true;
                    }
                    (Key::Down, Some(i)) if i + 1 < rows.len() => {
                        tx.focus_when_shown(rows[i + 1].clone(), true);
                        tx.live_only();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        })
        .on_key_up(|s: &mut AppState, ev, _| {
            ev.key == Key::Escape && s.close_discord_server_hover()
        })
        .child(header);

    if total_in_voice > 0 {
        body = body
            .w(264.0)
            .child(el().w_full().h(1.0).my(2.0).fill(hairline()));
        let mut list = col().w_full().pb(4.0).gap(4.0);
        for sec in voice_sections {
            list = list.child(sec);
        }
        if channel_count > 3 || is_folder {
            body = body.child(
                col()
                    .w_full()
                    .min_h(0.0)
                    .shrink()
                    .max_h(480.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .scroll_edge_fade(16.0)
                    .child(list)
                    .amoled_scroll_bar(),
            );
        } else {
            body = body.child(list);
        }
    } else {
        body = body.min_w(168.0).max_w(256.0);
        let meta = if mentions > 0 {
            let word = if mentions == 1 { "mention" } else { "mentions" };
            Some((format!("{mentions} {word}"), true))
        } else if unread {
            Some(("Unread messages".to_string(), false))
        } else {
            None
        };
        if let Some((meta_text, is_mention)) = meta {
            body = body.child(
                row()
                    .key("dc-server-hover-meta")
                    .w_full()
                    .px(MENU_ROW_PAD_X)
                    .pb(6.0)
                    .gap(6.0)
                    .center_y()
                    .child(el().size(6.0, 6.0).radius(3.0).fill(if is_mention {
                        bad()
                    } else {
                        fg_muted()
                    }))
                    .child(text(meta_text).font(type_small()).color(if is_mention {
                        FG
                    } else {
                        fg_muted()
                    })),
            );
        }
    }

    Some(apply_glass_over(body, ExoGlass::Popover, GlassBackdrop::Black).raise())
}

pub fn overlay_layers(s: &AppState, scale: f32) -> Vec<El> {
    let mut out = discord_voice::voice_overlay_layers(s);
    out.extend(discord_admin::overlay_layers(s));
    out.extend(discord_chat::chat_overlay_layers(s, scale));
    if let Some(card) = server_hover_card_overlay(s) {
        out.push(card);
    }
    if s.discord.add_friend_open && s.discord.place == DiscordPlace::Home && !s.discord.shop_open {
        let bar = apply_glass_over(
            row()
                .key("dc-add-friend-bar")
                .role("dialog")
                .label_static("Add friend")
                .anchored_fit(
                    "dc-add-friend-toggle".to_string(),
                    rune::Side::Bottom,
                    rune::Align::End,
                    6.0,
                )
                .w(380.0)
                .px(12.0)
                .py(10.0)
                .gap(8.0)
                .center_y()
                .radius(RADIUS_CARD)
                .continuous_corners()
                .clip_rounded(RADIUS_CARD)
                .hit()
                .transition(popover_transition_from(rune::Vec2::new(1.0, 0.0))),
            ExoGlass::Menu,
            GlassBackdrop::Black,
        )
        .raise()
        .child(
            row()
                .grow(1.0)
                .h(34.0)
                .px(10.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(BG)
                .border(1.0, control_border())
                .child(
                    text_input(&s.discord.add_friend_input, type_body())
                        .key("dc-add-friend-input")
                        .label("Enter a Discord username")
                        .cursor(Cursor::Text)
                        .grow(1.0)
                        .single_line()
                        .color(FG)
                        .placeholder("Enter a Discord username", fg_muted())
                        .on_edit(edit_access(|s: &mut AppState| {
                            &mut s.discord.add_friend_input
                        }))
                        .on_input_key(|s: &mut AppState, ev, tx| {
                            if ev.key == rune::Key::Escape {
                                s.discord.add_friend_open = false;
                                tx.focus_when_shown("dc-add-friend-toggle", true);
                                return true;
                            }
                            false
                        })
                        .on_submit(|s: &mut AppState, _| s.submit_add_discord_friend()),
                ),
        )
        .child(
            primary_button("dc-add-friend-submit", "Send request", None)
                .on_press(|s: &mut AppState| s.submit_add_discord_friend()),
        );
        out.push(
            el().key("dc-add-friend-modal")
                .pin(Some(0.0), Some(TITLEBAR_HEIGHT), Some(0.0), Some(0.0))
                .modal(true, |s: &mut AppState| s.discord.add_friend_open = false)
                .modal_live(["top-bar", "dc-add-friend-toggle"])
                .focus_return("dc-add-friend-toggle")
                .child(bar),
        );
    }
    if s.discord.settings_open {
        out.extend(discord_settings::settings_layers(s));
    }
    if s.discord.custom_status_open {
        out.push(discord_settings::custom_status_modal(s));
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::discord_state::{DiscordPlace, DiscordState};
    use crate::discord_voice_state::VoicePanel;
    use crate::shell;
    use crate::state::{AppState, Room};
    use exo_rpc::{DiscordFriend, DiscordRich};
    use rune::motion_gate::Run;
    use rune::render::KIND_LIQUID_GLASS;
    use rune::{Env, Runtime};

    #[test]
    fn discord_classic_layout_switches_to_vertical_left_rail() {
        let mut state = demo_discord_state(false);
        state.settings.discord_layout = Some("classic".into());
        state.switch_room(Room::Discord);
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (rail_rect, _) = rt.presented("dc-classic-rail").expect("dc-classic-rail");
        assert!(
            (rail_rect[0] - 10.0).abs() <= 1.0 && (rail_rect[2] - 68.0).abs() <= 1.0,
            "expected 68px vertical classic server rail at x=10, got {:?}",
            rail_rect
        );
        assert!(
            rt.presented("dc-server-band").is_none(),
            "classic layout must hide the top horizontal server band"
        );
    }

    fn demo_discord_state(reduce_motion: bool) -> AppState {
        let mut state = AppState::default();
        state.settings.reduce_motion = reduce_motion;
        let mut dc = DiscordState::demo();
        for (idx, (name, game)) in [
            ("Vex", "Valorant"),
            ("Nori", "Balatro"),
            ("Juno", "Apex Legends"),
        ]
        .into_iter()
        .enumerate()
        {
            dc.friends.push(DiscordFriend {
                id: format!("20001{idx}"),
                name: name.into(),
                username: Some(name.to_lowercase()),
                avatar: None,
                look: None,
                kind: "friend".into(),
                status: "online".into(),
                activity: Some(game.into()),
                activity_type: Some(0),
                rich: Some(DiscordRich {
                    activity_type: 0,
                    name: game.into(),
                    details: None,
                    state: None,
                    start: None,
                    end: None,
                    sync_id: None,
                    uri: None,
                    image: None,
                    through_exo: false,
                }),
                prep: None,
                dm_id: None,
            });
        }
        dc.friends.push(DiscordFriend {
            id: "200019".into(),
            name: "Tess".into(),
            username: Some("tess".into()),
            avatar: None,
            look: None,
            kind: "friend".into(),
            status: "online".into(),
            activity: None,
            activity_type: None,
            rich: None,
            prep: None,
            dm_id: None,
        });
        state.discord = dc;
        state.switch_room(Room::Discord);
        state
    }

    fn glass_draws(rt: &Runtime<AppState>) -> usize {
        rt.instances
            .iter()
            .filter(|i| i.params[1] == KIND_LIQUID_GLASS)
            .count()
    }

    #[test]
    fn discord_friends_gridlines_five_cols_and_glass_bound() {
        let state = demo_discord_state(false);
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let glass = glass_draws(&rt);
        assert!(
            glass <= 3,
            "Discord friends: {glass} Liquid Glass draws, bound 3"
        );

        let (c0, _) = rt.presented("dc-friend-200001").expect("card 0");
        let (c1, _) = rt.presented("dc-friend-200002").expect("card 1");
        let (c2, _) = rt.presented("dc-friend-200003").expect("card 2");
        let (c3, _) = rt.presented("dc-friend-200004").expect("card 3");
        let (c4, _) = rt.presented("dc-friend-200010").expect("card 4");

        assert!((c0[1] - c1[1]).abs() <= 1.0, "card 1 not on row 0");
        assert!((c0[1] - c2[1]).abs() <= 1.0, "card 2 not on row 0");
        assert!(
            c3[1] > c0[1] + 40.0,
            "card 3 should wrap cleanly onto row 1"
        );
        assert!((c3[1] - c4[1]).abs() <= 1.0, "card 4 not on row 1");
        assert!(
            c0[2] >= 360.0,
            "expected spacious 3-column card width >= 360px, got {}",
            c0[2]
        );

        let (title, _) = rt.presented("dc-friends-title").expect("dc-friends-title");
        let (sec_active, _) = rt
            .presented("dc-friends-sec-active")
            .expect("dc-friends-sec-active");
        let (sec_rest, _) = rt
            .presented("dc-friends-sec-rest")
            .expect("dc-friends-sec-rest");
        assert!(
            (title[0] - sec_active[0]).abs() <= 1.0,
            "title x={} missed Active now x={}",
            title[0],
            sec_active[0]
        );
        assert!(
            (title[0] - sec_rest[0]).abs() <= 1.0,
            "title x={} missed Online x={}",
            title[0],
            sec_rest[0]
        );

        let (add_btn, _) = rt
            .presented("dc-add-friend-toggle")
            .expect("dc-add-friend-toggle");
        let (grid, _) = rt
            .presented("dc-friends-grid-active")
            .expect("dc-friends-grid-active");
        assert!(
            ((add_btn[0] + add_btn[2]) - (grid[0] + grid[2])).abs() <= 1.0,
            "Add friend right={} missed grid right={}",
            add_btn[0] + add_btn[2],
            grid[0] + grid[2]
        );

        let (me_trigger, _) = rt.presented("dc-me-trigger").expect("dc-me-trigger");
        let (dm_first, _) = rt.presented("dc-dm-dm-ada").expect("dc-dm-dm-ada");
        assert!(
            (me_trigger[0] - dm_first[0]).abs() <= 1.0,
            "me-trigger x={} missed first DM x={}",
            me_trigger[0],
            dm_first[0]
        );
    }

    #[test]
    fn discord_friends_tabs_and_add_bar_motion_gate() {
        for reduce_motion in [false, true] {
            let state = demo_discord_state(reduce_motion);
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            let mut run = Run::new(rt, 120.0);
            run.idle(0.5);
            run.step();
            run.act("switch to All", |rt| Run::tap(rt, "dc-friends-tab-all"));
            run.play(0.5);
            run.act("switch to Online", |rt| {
                Run::tap(rt, "dc-friends-tab-online")
            });
            run.play(0.5);
            run.act("open Add friend", |rt| Run::tap(rt, "dc-add-friend-toggle"));
            run.play(0.5);
            run.act("close Add friend", |rt| {
                Run::tap(rt, "dc-add-friend-toggle")
            });
            run.play(0.5);
            let findings = run.finish();
            assert!(
                findings.is_empty(),
                "friends motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
            );
        }
    }

    #[test]
    fn discord_chat_message_launch_motion_gate() {
        for reduce_motion in [false, true] {
            let mut state = demo_discord_state(reduce_motion);
            state.discord.place = DiscordPlace::Messages;
            state.discord.active_dm_id = Some("dm-ada".into());
            let initial_count = state
                .discord
                .chat
                .messages_by_channel
                .get("dm-ada")
                .map_or(0, Vec::len);
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let glass = glass_draws(&rt);
            assert!(
                glass <= 3,
                "Discord chat: {glass} Liquid Glass draws, bound 3"
            );

            let mut run = Run::new(rt, 120.0);
            run.idle(0.5);
            run.step();
            run.act("send message", |rt| {
                rt.update(|s, _| s.discord.chat.composer.text = "Ready for queue".into());
                Run::tap(rt, "dc-composer-send");
            });
            run.play(0.5);
            run.act("open emoji bar", |rt| Run::tap(rt, "dc-composer-emoji"));
            run.play(0.5);
            run.act("close emoji bar", |rt| Run::tap(rt, "dc-composer-emoji"));
            run.play(0.5);
            assert_eq!(
                run.rt
                    .state
                    .discord
                    .chat
                    .messages_by_channel
                    .get("dm-ada")
                    .map_or(0, Vec::len),
                initial_count + 1
            );
            assert!(run.rt.state.discord.chat.composer.text.is_empty());
            let findings = run.finish();
            assert!(
                findings.is_empty(),
                "chat motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
            );
        }
    }

    #[test]
    fn discord_status_menu_and_voice_panels_motion_gate() {
        for reduce_motion in [false, true] {
            let state = demo_discord_state(reduce_motion);
            let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduce_motion);
            let mut run = Run::new(rt, 120.0);
            run.idle(0.5);
            run.step();
            run.act("open status menu", |rt| Run::tap(rt, "dc-me-trigger"));
            run.play(0.5);
            run.act("close status menu", |rt| Run::tap(rt, "dc-me-trigger"));
            run.play(0.5);
            let findings = run.finish();
            assert!(
                findings.is_empty(),
                "status menu motion_gate findings (reduce_motion={reduce_motion}): {findings:?}"
            );

            let mut voice_state = demo_discord_state(reduce_motion);
            voice_state.discord.place = DiscordPlace::Servers;
            voice_state.discord.active_guild_id = voice_state
                .discord
                .home
                .guilds
                .first()
                .map(|g| g.id.clone());
            let mut vrt = Runtime::new(
                voice_state,
                shell::view,
                (1920.0, 1080.0),
                Env::new(true, 1.0),
            );
            vrt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            vrt.set_system_reduced_motion(reduce_motion);
            let mut vrun = Run::new(vrt, 120.0);
            vrun.idle(0.5);
            vrun.step();
            vrun.act("open audio panel", |rt| {
                rt.update(|s, _| s.discord.voice_ui.panel = VoicePanel::Audio);
            });
            vrun.play(0.5);
            let glass = glass_draws(&vrun.rt);
            assert!(
                glass <= 4,
                "Discord voice audio panel: {glass} Liquid Glass draws, bound 4"
            );
            vrun.act("switch to GoLive panel", |rt| {
                rt.update(|s, _| s.discord.voice_ui.panel = VoicePanel::GoLive);
            });
            vrun.play(0.5);
            vrun.act("switch to Soundboard panel", |rt| {
                rt.update(|s, _| s.discord.voice_ui.panel = VoicePanel::Soundboard);
            });
            vrun.play(0.5);
            vrun.act("close voice panel", |rt| {
                rt.update(|s, _| s.discord.voice_ui.panel = VoicePanel::None);
            });
            vrun.play(0.5);
            let vfindings = vrun.finish();
            assert!(
                vfindings.is_empty(),
                "voice panels motion_gate findings (reduce_motion={reduce_motion}): {vfindings:?}"
            );
        }
    }

    #[test]
    fn server_strip_slots_do_not_shift_when_switching_active_server() {
        let state = demo_discord_state(true);
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let keys = [
            "dc-place-home",
            "dc-band-shop",
            "dc-guild-tile-g-exo",
            "dc-folder-f-games",
        ];
        let home_rects: Vec<[f32; 4]> = keys
            .iter()
            .map(|k| rt.presented(k).unwrap_or_else(|| panic!("missing {k}")).0)
            .collect();

        Run::tap(&mut rt, "dc-guild-tile-g-exo");
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert_eq!(rt.state.discord.place, DiscordPlace::Servers);
        assert_eq!(rt.state.discord.active_guild_id.as_deref(), Some("g-exo"));

        let guild_rects: Vec<[f32; 4]> = keys
            .iter()
            .map(|k| rt.presented(k).unwrap_or_else(|| panic!("missing {k}")).0)
            .collect();

        for (i, k) in keys.iter().enumerate() {
            assert!(
                (home_rects[i][0] - guild_rects[i][0]).abs() <= 0.5
                    && (home_rects[i][2] - guild_rects[i][2]).abs() <= 0.5,
                "server strip slot {k} shifted from {:?} to {:?}",
                home_rects[i],
                guild_rects[i]
            );
        }
    }

    #[test]
    fn dm_search_add_friend_focus_and_escape_and_voice_member_keyboard_menu() {
        let state = demo_discord_state(true);
        let mut rt = Runtime::new(state, shell::view, (1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        Run::tap(&mut rt, "dc-dm-find-btn");
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(rt.state.discord.dm_search_open);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("dc-dm-find-input") && e.focused),
            "DM search should focus its input when opened"
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(4.0 / 60.0);
        assert!(!rt.state.discord.dm_search_open);

        Run::tap(&mut rt, "dc-add-friend-toggle");
        rt.frame(5.0 / 60.0);
        rt.settle_all();
        rt.frame(6.0 / 60.0);
        assert!(rt.state.discord.add_friend_open);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("dc-add-friend-input") && e.focused),
            "Add friend popover should focus its input when opened"
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(7.0 / 60.0);
        assert!(!rt.state.discord.add_friend_open);

        Run::tap(&mut rt, "dc-guild-tile-g-exo");
        rt.frame(8.0 / 60.0);
        rt.settle_all();
        rt.frame(9.0 / 60.0);
        Run::tap(&mut rt, "dc-vc-mem-vc-lounge-200001");
        rt.frame(10.0 / 60.0);
        assert!(
            rt.state.context_menu.is_some(),
            "activating a voice member row should open its context menu"
        );
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_discord_proof() {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(render_discord_proof_inner)
            .expect("proof thread")
            .join()
            .expect("proof render");
    }

    fn render_discord_proof_inner() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let mut capture_with =
            |name: &str, (w, h): (u32, u32), s: AppState, prep: &dyn Fn(&mut Runtime<AppState>)| {
                let text_sys =
                    rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
                let mut rt = Runtime::with_text(
                    s,
                    shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                    text_sys,
                );
                rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
                rt.set_glass_policy(rune::GlassPolicy::Glass);
                rt.frame(0.0);
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                prep(&mut rt);
                for i in 2..=90 {
                    rt.frame(i as f64 / 60.0);
                    rt.settle_all();
                }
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
                let pixels = target.read(&gpu.device);
                image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                    .expect("save proof png");
            };

        let home_state = || {
            let mut s = demo_discord_state(true);
            s.discord.friends_tab = crate::discord_state::DiscordFriendsTab::All;
            s.discord.friends.push(exo_rpc::DiscordFriend {
                id: "200009".into(),
                name: "Kira".into(),
                username: Some("kira".into()),
                avatar: None,
                look: None,
                kind: "friend".into(),
                status: "offline".into(),
                activity: None,
                activity_type: None,
                rich: None,
                prep: None,
                dm_id: None,
            });
            s
        };
        let channel_state = || {
            let mut s = demo_discord_state(true);
            s.open_discord_guild("g-exo");
            s
        };
        let select_state = || {
            let mut s = channel_state();
            if let Some(list) = s.discord.chat.messages_by_channel.get_mut("ch-general") {
                list.push(exo_rpc::DiscordMessage {
                    id: "msg-proof-comp".into(),
                    channel_id: "ch-general".into(),
                    author: exo_rpc::DiscordUser {
                        id: "u-bot".into(),
                        username: "lobbybot".into(),
                        global_name: Some("Match Bot".into()),
                        ..Default::default()
                    },
                    content: "Vote for next map:".into(),
                    timestamp: "2026-11-25T16:10:00.000Z".into(),
                    components: vec![
                        exo_rpc::DiscordAppComponent {
                            kind: 1,
                            components: vec![exo_rpc::DiscordAppComponent {
                                kind: 3,
                                custom_id: Some("map-pick".into()),
                                placeholder: Some("Choose a map".into()),
                                options: vec![
                                    exo_rpc::DiscordAppSelectOption {
                                        label: "Mirage".into(),
                                        value: "mirage".into(),
                                        description: Some("Classic 5v5".into()),
                                        ..Default::default()
                                    },
                                    exo_rpc::DiscordAppSelectOption {
                                        label: "Inferno".into(),
                                        value: "inferno".into(),
                                        description: Some("Tight mid control".into()),
                                        ..Default::default()
                                    },
                                    exo_rpc::DiscordAppSelectOption {
                                        label: "Ancient".into(),
                                        value: "ancient".into(),
                                        ..Default::default()
                                    },
                                ],
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                        exo_rpc::DiscordAppComponent {
                            kind: 1,
                            components: vec![
                                exo_rpc::DiscordAppComponent {
                                    kind: 2,
                                    style: Some(5),
                                    label: Some("Match rules".into()),
                                    url: Some("https://example.com/rules".into()),
                                    disabled: true,
                                    ..Default::default()
                                },
                                exo_rpc::DiscordAppComponent {
                                    kind: 2,
                                    style: Some(2),
                                    custom_id: Some("ready-fire".into()),
                                    emoji: Some(exo_rpc::DiscordReactionEmoji {
                                        id: None,
                                        name: Some("🔥".into()),
                                        animated: false,
                                    }),
                                    ..Default::default()
                                },
                            ],
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                });
            }
            s
        };
        let none = |_: &mut Runtime<AppState>| {};

        for (tag, dims) in [("1920x1080", (1920, 1080)), ("1280x800", (1280, 800))] {
            capture_with(
                &format!("discord-home-{tag}.png"),
                dims,
                home_state(),
                &none,
            );
            capture_with(
                &format!("discord-channel-{tag}.png"),
                dims,
                channel_state(),
                &none,
            );
            capture_with(
                &format!("discord-add-friend-{tag}.png"),
                dims,
                home_state(),
                &|rt| {
                    Run::tap(rt, "dc-add-friend-toggle");
                },
            );
            capture_with(
                &format!("discord-menu-plus-{tag}.png"),
                dims,
                channel_state(),
                &|rt| {
                    Run::tap(rt, "dc-composer-plus");
                },
            );
            capture_with(
                &format!("discord-menu-image-{tag}.png"),
                dims,
                channel_state(),
                &|rt| {
                    let (w, h) = (dims.0 as f32, dims.1 as f32);
                    rt.update(|s, tx| {
                        s.discord.chat.links.image_menu =
                            Some(crate::discord_chat_state::ImageMenuState {
                                original_url: "https://example.com/clip.png".into(),
                                x: w * 0.45,
                                y: h * 0.45,
                            });
                        tx.focus_when_shown("dc-image-menu-copy", true);
                    });
                },
            );
            capture_with(
                &format!("discord-menu-select-{tag}.png"),
                dims,
                select_state(),
                &|rt| {
                    Run::tap(rt, "dc-comp-sel-msg-proof-comp:0");
                },
            );
            capture_with(
                &format!("discord-menu-emoji-{tag}.png"),
                dims,
                channel_state(),
                &|rt| {
                    rt.update(|s, tx| {
                        let first_id = s
                            .discord
                            .chat
                            .messages_by_channel
                            .get("ch-general")
                            .and_then(|l| l.last())
                            .map(|m| m.id.clone());
                        if let Some(mid) = first_id {
                            s.discord.chat.emoji_picker_for = Some(mid.clone());
                            tx.focus_when_shown(format!("dc-qrx-{mid}-👍"), true);
                        }
                    });
                },
            );
            capture_with(
                &format!("discord-menu-context-{tag}.png"),
                dims,
                channel_state(),
                &|rt| {
                    let last_id = rt
                        .state
                        .discord
                        .chat
                        .messages_by_channel
                        .get("ch-general")
                        .and_then(|l| l.last())
                        .map(|m| m.id.clone());
                    if let Some(mid) = last_id {
                        Run::tap(rt, &format!("dc-msg-more-{mid}"));
                    }
                },
            );
        }
    }

    fn demo_discord_state_many_servers(reduce_motion: bool, extra_count: usize) -> AppState {
        let mut state = demo_discord_state(reduce_motion);
        let names = [
            "Rustaceans",
            "Vulkan Devs",
            "Frame Pacing",
            "Shader Lab",
            "Audio Craft",
            "Mech Keys",
            "Sim Racing",
            "Track Day",
            "Fight Night",
            "Arena Club",
            "Mod Makers",
            "Speedrun Hub",
            "Retro Arcade",
            "Pixel Art",
            "Synth Wave",
            "Lo-Fi Desk",
            "Build Logs",
            "Linux Gaming",
            "Benchmarks",
            "VR Space",
        ];
        for i in 0..extra_count {
            let gid = format!("g-extra-{i:02}");
            let base = names[i % names.len()];
            let name = if i < names.len() {
                base.to_string()
            } else {
                format!("{base} {}", (i / names.len()) + 1)
            };
            state.discord.home.guilds.push(exo_rpc::DiscordGuild {
                id: gid.clone(),
                name,
                icon: None,
                muted: i % 7 == 0,
                unread: i % 3 == 0,
                mentions: if i % 9 == 1 { 2 } else { 0 },
                banner: None,
                in_voice: if i % 11 == 2 { 2 } else { 0 },
                owner: false,
                ..Default::default()
            });
            state.discord.home.rail.push(exo_rpc::DiscordRailItem {
                id: None,
                name: None,
                color: None,
                guild_ids: vec![gid],
            });
        }
        state
    }

    fn settle_frames(rt: &mut Runtime<AppState>, t: &mut f64, count: usize) {
        for _ in 0..count {
            *t += 1.0 / 60.0;
            rt.frame(*t);
            rt.settle_all();
        }
        *t += 1.0 / 60.0;
        rt.frame(*t);
    }

    #[test]
    fn server_strip_arrows_page_clamp_and_hide_when_not_needed() {
        let state = demo_discord_state(true);
        let mut rt_fit = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        let mut t = 0.0;
        rt_fit.frame(t);
        settle_frames(&mut rt_fit, &mut t, 4);
        assert!(
            rt_fit.presented("dc-band-scroll-left").is_none(),
            "non-overflowing strip should hide left arrow"
        );
        assert!(
            rt_fit.presented("dc-band-scroll-right").is_none(),
            "non-overflowing strip should hide right arrow"
        );

        let state = demo_discord_state_many_servers(true, 45);
        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        let mut t = 0.0;
        rt.frame(t);
        settle_frames(&mut rt, &mut t, 4);

        let pos0 = rt.state.discord.band_scroll.get();
        assert!(pos0.max[0] > 400.0, "expected overflow at 1280w: {pos0:?}");
        assert!(
            pos0.offset[0] <= 1.0,
            "expected offset 0 initially: {pos0:?}"
        );
        assert!(
            rt.presented("dc-band-scroll-left").is_none(),
            "at offset 0 left arrow must be absent"
        );
        assert!(
            rt.presented("dc-band-scroll-right").is_some(),
            "at offset 0 right arrow must be presented"
        );

        Run::tap(&mut rt, "dc-band-scroll-right");
        settle_frames(&mut rt, &mut t, 4);
        let pos1 = rt.state.discord.band_scroll.get();
        assert!(
            pos1.offset[0] > 100.0 && pos1.offset[0] + 10.0 < pos1.max[0],
            "expected middle offset after one right press: {pos1:?}"
        );
        assert!(
            rt.presented("dc-band-scroll-left").is_some(),
            "middle offset must present left arrow"
        );
        assert!(
            rt.presented("dc-band-scroll-right").is_some(),
            "middle offset must present right arrow"
        );

        Run::tap(&mut rt, "dc-band-scroll-left");
        settle_frames(&mut rt, &mut t, 4);
        let pos_back = rt.state.discord.band_scroll.get();
        assert!(
            pos_back.offset[0] <= 1.0,
            "pressing left should return to offset 0: {pos_back:?}"
        );
        assert!(
            rt.presented("dc-band-scroll-left").is_none(),
            "left arrow must go away at offset 0"
        );
        assert!(
            rt.presented("dc-band-scroll-right").is_some(),
            "right arrow must remain at offset 0"
        );

        for _ in 0..10 {
            if rt.presented("dc-band-scroll-right").is_none() {
                break;
            }
            Run::tap(&mut rt, "dc-band-scroll-right");
            settle_frames(&mut rt, &mut t, 4);
        }
        let pos_end = rt.state.discord.band_scroll.get();
        assert!(
            (pos_end.max[0] - pos_end.offset[0]).abs() <= 1.5,
            "expected far end offset: {pos_end:?}"
        );
        assert!(
            rt.presented("dc-band-scroll-left").is_some(),
            "at far end left arrow must be presented"
        );
        assert!(
            rt.presented("dc-band-scroll-right").is_none(),
            "at far end right arrow must be absent"
        );
    }

    #[test]
    fn server_strip_wheel_keyboard_folder_and_selected_reveal() {
        let mut state = demo_discord_state_many_servers(true, 45);
        state.discord.place = DiscordPlace::Servers;
        state.discord.active_guild_id = Some("g-extra-35".into());
        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        let mut t = 0.0;
        rt.frame(t);
        settle_frames(&mut rt, &mut t, 6);

        let (strip_rect, _) = rt.presented("dc-band-strip").expect("dc-band-strip");
        let (sel_rect, _) = rt
            .presented("dc-guild-tile-g-extra-35")
            .expect("selected server tile should be mounted and visible on open");
        assert!(
            sel_rect[0] >= strip_rect[0] - 1.0
                && sel_rect[0] + sel_rect[2] <= strip_rect[0] + strip_rect[2] + 1.0,
            "selected server {sel_rect:?} not inside strip {strip_rect:?}"
        );

        rt.update(|s, _| s.open_discord_guild("g-exo"));
        settle_frames(&mut rt, &mut t, 6);
        let (strip_rect, _) = rt.presented("dc-band-strip").expect("dc-band-strip");
        let (first_rect, _) = rt
            .presented("dc-guild-tile-g-exo")
            .expect("first server tile should be visible after switching selection");
        assert!(
            first_rect[0] >= strip_rect[0] - 1.0
                && first_rect[0] + first_rect[2] <= strip_rect[0] + strip_rect[2] + 1.0,
            "switched server {first_rect:?} not inside strip {strip_rect:?}"
        );

        let before_wheel = rt.state.discord.band_scroll.get().offset[0];
        let wx = strip_rect[0] + strip_rect[2] * 0.5;
        let wy = strip_rect[1] + strip_rect[3] * 0.5;
        rt.wheel_xy(wx, wy, 0.0, -240.0);
        settle_frames(&mut rt, &mut t, 4);
        let after_wheel = rt.state.discord.band_scroll.get().offset[0];
        assert!(
            after_wheel > before_wheel + 100.0,
            "vertical wheel over strip must scroll right: before={before_wheel}, after={after_wheel}"
        );

        rt.wheel_xy(wx, wy, -120.0, 0.0);
        settle_frames(&mut rt, &mut t, 4);
        let after_hwheel = rt.state.discord.band_scroll.get().offset[0];
        assert!(
            after_hwheel > after_wheel + 80.0,
            "horizontal trackpad/wheel over strip must scroll right: before={after_wheel}, after={after_hwheel}"
        );

        rt.wheel_xy(wx, wy, 0.0, 400.0);
        settle_frames(&mut rt, &mut t, 4);
        assert!(
            rt.state.discord.band_scroll.get().offset[0] <= 1.0,
            "upward wheel should scroll back to start"
        );

        rt.update(|_, tx| tx.focus("dc-guild-tile-g-exo", true));
        settle_frames(&mut rt, &mut t, 2);
        rt.key(rune::KeyEvent {
            key: rune::Key::End,
            mods: rune::Mods::default(),
        });
        settle_frames(&mut rt, &mut t, 5);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("dc-band-add-server") && e.focused),
            "End key should focus last strip item"
        );
        let (strip_end_rect, _) = rt.presented("dc-band-strip").expect("dc-band-strip");
        let (add_rect, _) = rt
            .presented("dc-band-add-server")
            .expect("last strip item must be visible after End");
        assert!(
            add_rect[0] >= strip_end_rect[0] - 1.0
                && add_rect[0] + add_rect[2] <= strip_end_rect[0] + strip_end_rect[2] + 1.0,
            "last strip item {add_rect:?} not inside strip {strip_end_rect:?}"
        );

        rt.key(rune::KeyEvent {
            key: rune::Key::Left,
            mods: rune::Mods::default(),
        });
        settle_frames(&mut rt, &mut t, 4);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("dc-guild-tile-g-extra-44") && e.focused),
            "Left key from Add should focus previous server"
        );

        rt.key(rune::KeyEvent {
            key: rune::Key::Home,
            mods: rune::Mods::default(),
        });
        settle_frames(&mut rt, &mut t, 5);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("dc-guild-tile-g-exo") && e.focused),
            "Home key should focus first server"
        );
        assert!(
            rt.state.discord.band_scroll.get().offset[0] <= 1.0,
            "Home key should scroll back to start"
        );

        let max_before_folder = rt.state.discord.band_scroll.get().max[0];
        Run::tap(&mut rt, "dc-folder-f-games");
        settle_frames(&mut rt, &mut t, 4);
        let max_after_folder = rt.state.discord.band_scroll.get().max[0];
        assert!(
            max_after_folder > max_before_folder + 40.0,
            "expanding folder must increase scroll range: before={max_before_folder}, after={max_after_folder}"
        );
        Run::tap(&mut rt, "dc-folder-toggle-f-games");
        settle_frames(&mut rt, &mut t, 4);
        let max_collapsed = rt.state.discord.band_scroll.get().max[0];
        assert!(
            (max_collapsed - max_before_folder).abs() <= 2.0,
            "collapsing folder must restore scroll range: before={max_before_folder}, collapsed={max_collapsed}"
        );
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs of the Discord server strip to EXO_PROOF_DIR"]
    fn render_discord_strip_proof() {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(render_discord_strip_proof_inner)
            .expect("proof thread")
            .join()
            .expect("proof render");
    }

    fn render_discord_strip_proof_inner() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let mut capture =
            |name: &str, (w, h): (u32, u32), prep: &dyn Fn(&mut Runtime<AppState>, &mut f64)| {
                let text_sys =
                    rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
                let mut state = demo_discord_state_many_servers(true, 65);
                state.open_discord_guild("g-exo");
                let mut rt = Runtime::with_text(
                    state,
                    shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                    text_sys,
                );
                rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
                rt.set_glass_policy(rune::GlassPolicy::Glass);
                let mut t = 0.0;
                rt.frame(t);
                settle_frames(&mut rt, &mut t, 5);
                prep(&mut rt, &mut t);
                settle_frames(&mut rt, &mut t, 5);
                renderer.set_srgb_blend(rt.srgb_blend());
                renderer.set_fade_stops(rt.fade_stops());
                renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
                renderer.set_liquid_glass(rt.liquid_glass_frame());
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
                let pixels = target.read(&gpu.device);
                image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                    .expect("save proof png");
            };

        for (tag, dims) in [("1280x800", (1280, 800)), ("1920x1080", (1920, 1080))] {
            capture(&format!("strip-start-{tag}.png"), dims, &|_, _| {});
            capture(&format!("strip-middle-{tag}.png"), dims, &|rt, t| {
                Run::tap(rt, "dc-band-scroll-right");
                settle_frames(rt, t, 5);
            });
            capture(&format!("strip-end-{tag}.png"), dims, &|rt, t| {
                for _ in 0..10 {
                    if rt.presented("dc-band-scroll-right").is_none() {
                        break;
                    }
                    Run::tap(rt, "dc-band-scroll-right");
                    settle_frames(rt, t, 5);
                }
            });
        }
    }

    fn demo_discord_state_hover_voice(reduce_motion: bool, classic: bool) -> AppState {
        let mut state = demo_discord_state(reduce_motion);
        if classic {
            state.settings.discord_layout = Some("classic".into());
        }
        state.discord.speaking.insert("200001".into());
        state.discord.speaking.insert("300001".into());
        if let Some(g) = state
            .discord
            .home
            .guilds
            .iter_mut()
            .find(|g| g.id == "g-fps")
        {
            g.in_voice = 9;
        }
        if let Some(g) = state
            .discord
            .home
            .guilds
            .iter_mut()
            .find(|g| g.id == "g-hw")
        {
            g.in_voice = 0;
            g.unread = true;
            g.mentions = 2;
        }
        if let Some(g) = state
            .discord
            .home
            .guilds
            .iter_mut()
            .find(|g| g.id == "g-indie")
        {
            g.in_voice = 2;
        }
        state.discord.channels_by_guild.insert(
            "g-fps".into(),
            exo_rpc::DiscordChannels {
                name: Some("Aim Lab & CS2".into()),
                channels: vec![
                    exo_rpc::DiscordChannel {
                        id: "vc-fps-squad".into(),
                        name: "Ranked 5-Stack".into(),
                        channel_type: 2,
                        kind: "voice".into(),
                        user_limit: Some(8),
                        can_connect: Some(true),
                        members: Some(vec![
                            exo_rpc::DiscordVoiceMember {
                                id: "300001".into(),
                                name: "Vex".into(),
                                stream: true,
                                video: true,
                                ..Default::default()
                            },
                            exo_rpc::DiscordVoiceMember {
                                id: "300002".into(),
                                name: "Nori".into(),
                                deaf: true,
                                ..Default::default()
                            },
                            exo_rpc::DiscordVoiceMember {
                                id: "300003".into(),
                                name: "Juno".into(),
                                mute: true,
                                ..Default::default()
                            },
                            exo_rpc::DiscordVoiceMember {
                                id: "300004".into(),
                                name: "Tess".into(),
                                ..Default::default()
                            },
                            exo_rpc::DiscordVoiceMember {
                                id: "300005".into(),
                                name: "Mako".into(),
                                ..Default::default()
                            },
                            exo_rpc::DiscordVoiceMember {
                                id: "300006".into(),
                                name: "Ren".into(),
                                ..Default::default()
                            },
                        ]),
                        ..Default::default()
                    },
                    exo_rpc::DiscordChannel {
                        id: "vc-fps-warmup".into(),
                        name: "Aim Warmup".into(),
                        channel_type: 2,
                        kind: "voice".into(),
                        can_connect: Some(true),
                        members: Some(vec![
                            exo_rpc::DiscordVoiceMember {
                                id: "300007".into(),
                                name: "Rhea".into(),
                                video: true,
                                ..Default::default()
                            },
                            exo_rpc::DiscordVoiceMember {
                                id: "300008".into(),
                                name: "Soren".into(),
                                ..Default::default()
                            },
                        ]),
                        ..Default::default()
                    },
                    exo_rpc::DiscordChannel {
                        id: "vc-fps-vod".into(),
                        name: "VOD Review".into(),
                        channel_type: 2,
                        kind: "voice".into(),
                        can_connect: Some(true),
                        members: Some(vec![exo_rpc::DiscordVoiceMember {
                            id: "300009".into(),
                            name: "Kael".into(),
                            stream: true,
                            ..Default::default()
                        }]),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        );
        state
    }

    fn rect_center(r: [f32; 4]) -> (f32, f32) {
        (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
    }

    #[test]
    fn server_hover_card_dwell_pass_stay_leave_escape_and_channel_select() {
        for classic in [false, true] {
            let state = demo_discord_state_hover_voice(true, classic);
            let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            let mut t = 0.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 4);

            let folder_key = if classic {
                "dc-folder-tile-f-games"
            } else {
                "dc-folder-f-games"
            };
            assert!(
                rt.elements().iter().any(|e| {
                    e.key.as_deref() == Some("dc-guild-tile-g-exo")
                        && e.label.as_deref() == Some("Exo HQ, 3 in voice")
                }),
                "classic={classic}: server icon label must include voice summary"
            );
            assert!(
                rt.elements().iter().any(|e| {
                    e.key.as_deref() == Some("dc-guild-tile-g-hw")
                        && e.label.as_deref() == Some("Hardware & Tuning")
                }),
                "classic={classic}: quiet server icon label must stay plain name"
            );
            assert!(
                rt.elements().iter().any(|e| {
                    e.key.as_deref() == Some(folder_key)
                        && e.label.as_deref() == Some("Gaming, 11 in voice")
                }),
                "classic={classic}: folder tile label must include combined voice summary"
            );

            let (exo_rect, _) = rt
                .presented("dc-guild-tile-g-exo")
                .expect("dc-guild-tile-g-exo");
            let (exo_x, exo_y) = rect_center(exo_rect);
            let (folder_rect, _) = rt.presented(folder_key).expect("folder tile");
            let (folder_x, folder_y) = rect_center(folder_rect);

            rt.pointer_move(exo_x, exo_y);
            t += 0.15;
            rt.frame(t);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "classic={classic}: card must not appear before dwell"
            );
            rt.pointer_move(900.0, 500.0);
            t += 0.40;
            rt.frame(t);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "classic={classic}: quick pass must never open card"
            );

            rt.pointer_move(exo_x, exo_y);
            t += 0.35;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 2);
            let (card_rect, _) = rt
                .presented("dc-server-hover-card")
                .expect("card should appear after dwell");
            assert!(
                card_rect[0] >= 0.0
                    && card_rect[1] >= 0.0
                    && card_rect[0] + card_rect[2] <= 1280.0
                    && card_rect[1] + card_rect[3] <= 800.0,
                "classic={classic}: card rect {card_rect:?} must stay inside 1280x800 window"
            );
            assert!(rt.presented("dc-hover-vc-g-exo-vc-lounge").is_some());
            assert!(rt.presented("dc-hover-vc-mem-vc-lounge-200001").is_some());
            assert!(rt.presented("dc-hover-vc-mem-vc-lounge-200002").is_some());
            assert!(rt.presented("dc-hover-vc-mem-vc-lounge-200004").is_some());
            assert!(
                rt.presented("dc-hover-vc-live-vc-lounge-200002").is_some(),
                "classic={classic}: streaming member must show Live badge"
            );

            rt.pointer_move(folder_x, folder_y);
            t += 1.0 / 60.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-hover-vc-g-fps-vc-fps-squad").is_some(),
                "classic={classic}: moving to another icon while open must switch immediately"
            );
            assert!(
                rt.presented("dc-hover-vc-more-vc-fps-squad").is_some(),
                "classic={classic}: channel with 6 members must show +1 overflow"
            );
            assert!(
                rt.presented("dc-hover-vc-mem-vc-fps-squad-300006")
                    .is_none(),
                "classic={classic}: 6th member must be truncated behind +1"
            );
            assert!(
                rt.presented("dc-hover-vc-summary-g-indie").is_some(),
                "classic={classic}: unopened guild in folder must show count summary"
            );

            let (folder_card_rect, _) = rt
                .presented("dc-server-hover-card")
                .expect("folder card rect");
            let (card_x, card_y) = rect_center(folder_card_rect);
            rt.pointer_move(card_x, card_y);
            t += 0.45;
            rt.frame(t);
            assert!(
                rt.presented("dc-server-hover-card").is_some(),
                "classic={classic}: moving pointer onto card must keep it open"
            );

            rt.pointer_move(960.0, 620.0);
            t += 0.30;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "classic={classic}: leaving card must close after grace"
            );

            rt.pointer_move(exo_x, exo_y);
            t += 0.35;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 2);
            assert!(rt.presented("dc-server-hover-card").is_some());
            rt.key_up(rune::KeyEvent {
                key: rune::Key::Escape,
                mods: rune::Mods::default(),
            });
            t += 1.0 / 60.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "classic={classic}: Escape must close hover card even when unfocused"
            );

            rt.pointer_move(900.0, 500.0);
            t += 0.05;
            rt.frame(t);
            rt.pointer_move(exo_x, exo_y);
            t += 0.35;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 2);
            assert!(rt.presented("dc-server-hover-card").is_some());

            rt.update(|s, _| {
                s.open_context_menu(
                    crate::state::ContextMenuTarget::DiscordStatusMenu,
                    100.0,
                    100.0,
                );
            });
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "classic={classic}: opening a context menu must hide the hover card"
            );
            rt.update(|s, _| s.close_context_menu());
            settle_frames(&mut rt, &mut t, 2);

            rt.update(|s, _| {
                s.discord.voice.state = "connected".into();
                s.discord.voice.guild_id = Some("g-other".into());
                s.discord.voice.channel_id = Some("vc-other".into());
            });
            rt.pointer_move(900.0, 500.0);
            t += 0.25;
            rt.frame(t);
            rt.pointer_move(exo_x, exo_y);
            t += 0.35;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 2);
            Run::tap(&mut rt, "dc-hover-vc-g-exo-vc-lounge");
            settle_frames(&mut rt, &mut t, 3);
            assert_eq!(rt.state.discord.place, DiscordPlace::Servers);
            assert_eq!(rt.state.discord.active_guild_id.as_deref(), Some("g-exo"));
            assert_eq!(
                rt.state.discord.active_channel_id.as_deref(),
                Some("vc-lounge")
            );
            assert_eq!(rt.state.discord.voice.state, "connected");
            assert_eq!(rt.state.discord.voice.guild_id.as_deref(), Some("g-other"));
            assert_eq!(
                rt.state.discord.voice.channel_id.as_deref(),
                Some("vc-other")
            );
            assert!(rt.presented("dc-server-hover-card").is_none());
        }
    }

    #[test]
    fn server_hover_card_keyboard_focus_no_trap_and_scroll_close() {
        for classic in [false, true] {
            let state = demo_discord_state_hover_voice(true, classic);
            let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            let mut t = 0.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 3);

            rt.update(|_, tx| tx.focus("dc-band-shop", true));
            settle_frames(&mut rt, &mut t, 2);
            rt.key(rune::KeyEvent {
                key: rune::Key::Tab,
                mods: rune::Mods::default(),
            });
            settle_frames(&mut rt, &mut t, 3);
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some("dc-guild-tile-g-exo") && e.focused),
                "classic={classic}: Tab from Shop should focus first server"
            );
            assert!(
                rt.presented("dc-server-hover-card").is_some(),
                "classic={classic}: focusing server with keyboard should open hover card"
            );

            let enter_card_key = if classic {
                rune::Key::Right
            } else {
                rune::Key::Down
            };
            rt.key(rune::KeyEvent {
                key: enter_card_key,
                mods: rune::Mods::default(),
            });
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.elements().iter().any(|e| {
                    e.key.as_deref() == Some("dc-hover-vc-g-exo-vc-lounge") && e.focused
                }),
                "classic={classic}: arrow into card should focus voice channel row"
            );

            rt.key(rune::KeyEvent {
                key: rune::Key::Escape,
                mods: rune::Mods::default(),
            });
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "classic={classic}: Escape from card should close it"
            );
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some("dc-guild-tile-g-exo") && e.focused),
                "classic={classic}: Escape from card should return focus to anchor icon"
            );

            let next_key = if classic {
                rune::Key::Down
            } else {
                rune::Key::Right
            };
            rt.key(rune::KeyEvent {
                key: next_key.clone(),
                mods: rune::Mods::default(),
            });
            settle_frames(&mut rt, &mut t, 2);
            assert!(rt.presented("dc-hover-vc-g-fps-vc-fps-squad").is_some());

            let scroll_target = if classic {
                "dc-classic-server-list"
            } else {
                "dc-band-strip"
            };
            let (srect, _) = rt.presented(scroll_target).expect("scroll target");
            let (sx, sy) = rect_center(srect);
            rt.wheel_xy(sx, sy, 0.0, -120.0);
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "classic={classic}: wheel scroll over strip/rail must close hover card"
            );

            rt.key(rune::KeyEvent {
                key: next_key,
                mods: rune::Mods::default(),
            });
            settle_frames(&mut rt, &mut t, 2);
            assert!(rt.presented("dc-server-hover-card").is_some());
            for _ in 0..8 {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Tab,
                    mods: rune::Mods::default(),
                });
                settle_frames(&mut rt, &mut t, 2);
                if rt.presented("dc-server-hover-card").is_none() {
                    break;
                }
            }
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "classic={classic}: Tab must leave strip/rail without trapping focus in card"
            );
        }
    }

    #[test]
    fn server_hover_card_unopened_guild_shows_cached_voice_summary_and_updates_on_changed() {
        let mut state = demo_discord_state_hover_voice(true, false);
        assert!(!state.discord.channels_by_guild.contains_key("g-indie"));
        state.discord.expanded_folders.insert("f-games".into());
        if let Some(g) = state
            .discord
            .home
            .guilds
            .iter_mut()
            .find(|g| g.id == "g-indie")
        {
            g.in_voice = 3;
            g.voice_channels = vec![exo_rpc::DiscordVoiceChannelSummary {
                id: "vc-coop".into(),
                name: "Co-op Lobby".into(),
                kind: "voice".into(),
                locked: false,
                user_limit: Some(4),
                member_count: 3,
                members: vec![exo_rpc::DiscordVoiceMember {
                    id: "200003".into(),
                    name: "Mina".into(),
                    stream: true,
                    ..Default::default()
                }],
            }];
        }

        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        let mut t = 0.0;
        rt.frame(t);
        settle_frames(&mut rt, &mut t, 3);

        let (indie_rect, _) = rt
            .presented("dc-guild-tile-g-indie")
            .expect("dc-guild-tile-g-indie");
        let (ix, iy) = rect_center(indie_rect);
        rt.pointer_move(ix, iy);
        t += 0.35;
        rt.frame(t);
        settle_frames(&mut rt, &mut t, 2);

        assert!(rt.presented("dc-hover-vc-g-indie-vc-coop").is_some());
        assert!(rt.presented("dc-hover-vc-mem-vc-coop-200003").is_some());
        assert!(rt.presented("dc-hover-vc-live-vc-coop-200003").is_some());
        assert!(rt.presented("dc-hover-vc-more-vc-coop").is_some());

        rt.update(|s, _| {
            let ev: exo_rpc::DiscordChangedEvent = serde_json::from_value(serde_json::json!({
                "guildId": "g-indie",
                "voice": true,
                "inVoice": 2,
                "voiceChannels": [{
                    "id": "vc-coop",
                    "name": "Co-op Lobby",
                    "kind": "voice",
                    "locked": false,
                    "userLimit": 4,
                    "memberCount": 2,
                    "members": [
                        { "id": "200003", "name": "Mina", "stream": false },
                        { "id": "200005", "name": "Devon", "mute": true }
                    ]
                }]
            }))
            .expect("changed event json");
            assert!(s.handle_discord_changed(ev));
        });
        settle_frames(&mut rt, &mut t, 2);

        assert!(rt.presented("dc-hover-vc-mem-vc-coop-200003").is_some());
        assert!(rt.presented("dc-hover-vc-mem-vc-coop-200005").is_some());
        assert!(rt.presented("dc-hover-vc-live-vc-coop-200003").is_none());
        assert!(rt.presented("dc-hover-vc-more-vc-coop").is_none());
    }

    #[test]
    fn server_strip_real_wheel_event_scrolls_over_server_icon() {
        for guild_count in [19usize, 32usize] {
            let mut s = AppState::with_demo_games();
            s.settings.reduce_motion = false;
            s.settings.discord_layout = Some("exo".into());
            s.chrome.window_focused = true;
            s.switch_room(Room::Discord);
            s.discord.place = DiscordPlace::Home;
            s.discord.shop_open = false;
            s.discord.home.rail.clear();
            s.discord.home.guilds = (0..guild_count)
                .map(|i| exo_rpc::DiscordGuild {
                    id: format!("gw-{i}"),
                    name: format!("Server {i}"),
                    ..Default::default()
                })
                .collect();

            let mut rt = Runtime::new(s, shell::view, (1296.0, 808.0), Env::new(true, 1.0));
            for _ in 0..8 {
                rt.frame(1.0 / 60.0);
            }

            let max_x = rt.state.discord.band_scroll.get().max[0];
            assert!(
                max_x > 10.0,
                "expected horizontal overflow for {guild_count} servers, got max_x={max_x}"
            );
            let (ix, iy) = rt
                .find("dc-guild-tile-gw-2")
                .expect("mounted server icon in strip");

            rt.wheel_event(rune::WheelEvent::new(0.0, -120.0).at(ix, iy).notch(true));
            for _ in 0..25 {
                rt.frame(1.0 / 60.0);
            }
            let scrolled_x = rt.state.discord.band_scroll.get().offset[0];
            assert!(
                scrolled_x > 15.0,
                "real wheel down over server icon must scroll strip horizontally (count={guild_count}, max_x={max_x}, offset={scrolled_x})"
            );

            rt.wheel_event(rune::WheelEvent::new(0.0, 120.0).at(ix, iy).notch(true));
            for _ in 0..25 {
                rt.frame(1.0 / 60.0);
            }
            let returned_x = rt.state.discord.band_scroll.get().offset[0];
            assert!(
                returned_x < scrolled_x - 10.0,
                "real wheel up over server icon must scroll strip back left (count={guild_count}, before={scrolled_x}, after={returned_x})"
            );
        }
    }

    #[test]
    fn layout_switch_keeps_cached_avatars_without_falling_back_to_letters() {
        let dir = std::env::temp_dir().join(format!("exo-dc-n19-avatars-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp cache dir");

        let mut png_bytes = Vec::new();
        {
            let img = image::RgbaImage::from_pixel(32, 32, image::Rgba([90, 170, 240, 255]));
            let mut cur = std::io::Cursor::new(&mut png_bytes);
            img.write_to(&mut cur, image::ImageFormat::Png)
                .expect("encode png");
        }

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.settings.discord_layout = Some("exo".into());
        s.remote_cache_dir = Some(dir.clone());
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.switch_room(Room::Discord);
        s.discord.place = DiscordPlace::Home;
        s.discord.home.rail.clear();

        let mut guild_urls = Vec::new();
        s.discord.home.guilds = (0..18usize)
            .map(|i| {
                let u = format!("https://cdn.discordapp.com/icons/900{i}/icon{i}.webp?size=64");
                let p = exo_rpc::remote_art::cache_path_for(&dir, &u);
                std::fs::write(&p, &png_bytes).expect("write cached guild icon");
                s.discord.warmed_image_urls.insert(u.clone());
                guild_urls.push(u.clone());
                exo_rpc::DiscordGuild {
                    id: format!("g19-{i}"),
                    name: format!("Guild {i}"),
                    icon: Some(u),
                    ..Default::default()
                }
            })
            .collect();

        let mut dm_urls = Vec::new();
        s.discord.home.dms = (0..20usize)
            .map(|i| {
                let u = format!("https://cdn.discordapp.com/avatars/800{i}/av{i}.webp?size=64");
                let p = exo_rpc::remote_art::cache_path_for(&dir, &u);
                std::fs::write(&p, &png_bytes).expect("write cached dm avatar");
                s.discord.warmed_image_urls.insert(u.clone());
                dm_urls.push(u.clone());
                exo_rpc::DiscordDm {
                    id: format!("dm19-{i}"),
                    name: format!("User {i}"),
                    avatar: Some(u),
                    ..Default::default()
                }
            })
            .collect();

        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }

        let cache_count_exo = rt.state.images.borrow().len();
        assert!(
            cache_count_exo >= 10,
            "expected guild & dm avatars cached in exo"
        );

        rt.update(|st, _| st.set_discord_layout("classic"));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }

        for u in &guild_urls {
            assert!(
                rt.state.discord_remote_image_sized(u, 64.0, 1.0).is_some(),
                "guild icon must remain loaded after switching to classic: {u}"
            );
            let canonical = exo_rpc::remote_art::canonical_cache_key(u);
            let dup_key = format!("rem:{canonical}@128");
            let has_dup = rt
                .state
                .images
                .borrow_mut()
                .get(&dup_key, rt.state.image_cache.as_ref())
                .is_some();
            assert!(
                !has_dup,
                "classic layout must reuse @64 guild icon key instead of duplicating @128"
            );
        }
        for u in &dm_urls {
            assert!(
                rt.state.discord_remote_image_sized(u, 64.0, 1.0).is_some(),
                "dm avatar must remain loaded after switching to classic: {u}"
            );
        }

        rt.update(|st, _| st.set_discord_layout("exo"));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
        for u in &dm_urls {
            assert!(
                rt.state.discord_remote_image_sized(u, 64.0, 1.0).is_some(),
                "dm avatar must remain loaded after switching back to exo: {u}"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs of the Discord server hover card to EXO_PROOF_DIR"]
    fn render_discord_hover_card_proof() {
        std::thread::Builder::new()
            .stack_size(256 * 1024 * 1024)
            .spawn(render_discord_hover_card_proof_inner)
            .expect("proof thread")
            .join()
            .expect("proof render");
    }

    fn render_discord_hover_card_proof_inner() {
        use crate::discord_state::DiscordServerHoverTarget;
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let mut capture =
            |name: &str,
             (w, h): (u32, u32),
             classic: bool,
             prep: &dyn Fn(&mut Runtime<AppState>, &mut f64)| {
                let text_sys =
                    rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
                let mut state = demo_discord_state_hover_voice(true, classic);
                state.open_discord_guild("g-exo");
                state.discord.expanded_folders.insert("f-games".into());
                let mut rt = Runtime::with_text(
                    state,
                    shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                    text_sys,
                );
                rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
                rt.set_glass_policy(rune::GlassPolicy::Glass);
                let mut t = 0.0;
                rt.frame(t);
                settle_frames(&mut rt, &mut t, 4);
                prep(&mut rt, &mut t);
                settle_frames(&mut rt, &mut t, 4);
                renderer.set_srgb_blend(rt.srgb_blend());
                renderer.set_fade_stops(rt.fade_stops());
                renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
                renderer.set_liquid_glass(rt.liquid_glass_frame());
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
                let pixels = target.read(&gpu.device);
                image::save_buffer(out_dir.join(name), &pixels, w, h, image::ColorType::Rgba8)
                    .expect("save proof png");
            };

        for (layout_tag, classic) in [("exo", false), ("classic", true)] {
            for (size_tag, dims) in [("1280x800", (1280, 800)), ("1920x1080", (1920, 1080))] {
                capture(
                    &format!("hover-{layout_tag}-one-channel-streamer-{size_tag}.png"),
                    dims,
                    classic,
                    &|rt, _| {
                        rt.update(|s, _| {
                            s.focus_discord_server_hover(
                                DiscordServerHoverTarget::Guild("g-exo".into()),
                                "dc-guild-tile-g-exo".into(),
                                classic,
                            );
                        });
                    },
                );
                capture(
                    &format!("hover-{layout_tag}-several-channels-{size_tag}.png"),
                    dims,
                    classic,
                    &|rt, _| {
                        rt.update(|s, _| {
                            s.focus_discord_server_hover(
                                DiscordServerHoverTarget::Guild("g-fps".into()),
                                "dc-guild-tile-g-fps".into(),
                                classic,
                            );
                        });
                    },
                );
                capture(
                    &format!("hover-{layout_tag}-nobody-in-voice-{size_tag}.png"),
                    dims,
                    classic,
                    &|rt, _| {
                        rt.update(|s, _| {
                            s.focus_discord_server_hover(
                                DiscordServerHoverTarget::Guild("g-hw".into()),
                                "dc-guild-tile-g-hw".into(),
                                classic,
                            );
                        });
                    },
                );
                capture(
                    &format!("hover-{layout_tag}-folder-{size_tag}.png"),
                    dims,
                    classic,
                    &|rt, t| {
                        rt.update(|s, _| {
                            s.discord.expanded_folders.remove("f-games");
                        });
                        settle_frames(rt, t, 3);
                        let fk = if classic {
                            "dc-folder-tile-f-games"
                        } else {
                            "dc-folder-f-games"
                        };
                        rt.update(|s, _| {
                            s.focus_discord_server_hover(
                                DiscordServerHoverTarget::Folder("f-games".into()),
                                fk.into(),
                                classic,
                            );
                        });
                    },
                );
            }
        }
    }

    #[test]
    fn discord_nav_buttons_expose_invoke_pattern_and_readable_selected_state() {
        for layout in ["exo", "classic"] {
            let mut s = AppState::with_demo_games();
            s.settings.discord_layout = Some(layout.into());
            s.discord.status.state = "ready".into();
            s.switch_room(crate::state::Room::Discord);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");

            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (1296.0, 808.0),
                rune::Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let tree = rt.accessibility_tree();
            let find_by_key = |key: &str| {
                tree.nodes
                    .iter()
                    .find(|(_, n)| n.author_id() == Some(key))
                    .map(|(_, n)| n)
                    .unwrap_or_else(|| panic!("[{layout}] missing a11y node for {key}"))
            };

            let assert_invocable_button = |key: &str, expect_selected: bool| {
                let node = find_by_key(key);
                assert_eq!(
                    node.role(),
                    rune::accesskit::Role::Button,
                    "[{layout}] {key} must have Button role"
                );
                assert!(
                    node.supports_action(rune::accesskit::Action::Click),
                    "[{layout}] {key} must support Click/Invoke"
                );
                assert!(
                    node.toggled().is_none(),
                    "[{layout}] {key} must not set toggled state that drops UIA InvokePattern"
                );
                assert!(
                    node.is_expanded().is_none(),
                    "[{layout}] {key} must not set expanded state that drops UIA InvokePattern"
                );
                assert!(
                    node.is_selected().is_none(),
                    "[{layout}] {key} must not set selected state that drops UIA InvokePattern"
                );
                if expect_selected {
                    assert_eq!(
                        node.description(),
                        Some("Selected"),
                        "[{layout}] active {key} must keep selected state readable"
                    );
                } else {
                    assert_ne!(
                        node.description(),
                        Some("Selected"),
                        "[{layout}] inactive {key} must not claim Selected"
                    );
                }
            };

            assert_invocable_button("dc-ch-ch-general", true);
            assert_invocable_button("dc-ch-ch-builds", false);
            assert_invocable_button("dc-band-shop", false);
            assert_invocable_button("dc-place-home", false);
            assert_invocable_button("dc-guild-tile-g-exo", true);
            assert_invocable_button("dc-guild-tile-g-hw", false);
            assert_invocable_button("dc-me-settings", false);
            assert_invocable_button("dc-server-invite", false);

            assert!(
                rt.accessibility_action("dc-ch-ch-builds", rune::accesskit::Action::Click, None),
                "[{layout}] invoking channel button must succeed"
            );
            rt.frame(2.0 / 60.0);
            assert_eq!(
                rt.state.discord.active_channel_id.as_deref(),
                Some("ch-builds"),
                "[{layout}] invoking channel must switch active channel"
            );

            assert!(
                rt.accessibility_action("dc-guild-tile-g-hw", rune::accesskit::Action::Click, None),
                "[{layout}] invoking server tile must succeed"
            );
            rt.frame(3.0 / 60.0);
            assert_eq!(
                rt.state.discord.active_guild_id.as_deref(),
                Some("g-hw"),
                "[{layout}] invoking server tile must switch active guild"
            );

            assert!(
                rt.accessibility_action("dc-band-shop", rune::accesskit::Action::Click, None),
                "[{layout}] invoking Shop button must succeed"
            );
            rt.frame(4.0 / 60.0);
            assert!(
                rt.state.discord.shop_open,
                "[{layout}] invoking Shop button must open Shop"
            );
        }
    }

    #[test]
    fn discord_channel_list_attaches_directly_to_clipping_scroll_view() {
        let mut s = AppState::with_demo_games();
        s.discord.status.state = "ready".into();
        let channels: Vec<exo_rpc::DiscordChannel> = (0..40)
            .map(|i| exo_rpc::DiscordChannel {
                id: format!("ch-many-{i}"),
                name: format!("channel-{i}"),
                kind: "text".into(),
                ..Default::default()
            })
            .collect();
        s.discord.channels_by_guild.insert(
            "g-exo".into(),
            exo_rpc::DiscordChannels {
                name: Some("Exo".into()),
                channels,
                ..Default::default()
            },
        );
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-many-0");

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1296.0, 808.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let tree = rt.accessibility_tree();
        let (_, scroll_node) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some("dc-server-scroll"))
            .expect("dc-server-scroll must exist in accessibility tree");
        assert!(
            scroll_node.clips_children(),
            "dc-server-scroll must expose clips_children in AccessKit"
        );
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| n.author_id() == Some("dc-server-tree-g-exo")),
            "intermediate dc-server-tree wrapper must be omitted so channels attach directly under dc-server-scroll"
        );
        let (first_ch_id, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some("dc-ch-ch-many-0"))
            .expect("first channel must exist in accessibility tree");
        assert!(
            scroll_node.children().contains(first_ch_id),
            "dc-ch-* buttons must be direct children of clipping dc-server-scroll"
        );
    }
}
