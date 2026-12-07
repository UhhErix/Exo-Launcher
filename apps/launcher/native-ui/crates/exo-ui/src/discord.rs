use crate::discord_admin::{self, PAGE_BROWSE, PAGE_GUIDE, PAGE_MEMBERS};

fn normalize_roman_word(word: &str) -> &str {
    match word {
        "ii" => "2",
        "iii" => "3",
        "iv" => "4",
        "vi" => "6",
        "vii" => "7",
        "viii" => "8",
        "ix" => "9",
        _ => word,
    }
}

fn title_identity(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut word = String::new();
    let flush = |w: &mut String, dest: &mut String| {
        if !w.is_empty() {
            dest.push_str(normalize_roman_word(w));
            w.clear();
        }
    };
    for c in value.chars() {
        if c.is_alphanumeric() {
            for lc in c.to_lowercase() {
                word.push(lc);
            }
        } else {
            flush(&mut word, &mut out);
        }
    }
    flush(&mut word, &mut out);
    out
}
use crate::discord_chat;
use crate::discord_cosmetics as cosmetics;
pub(crate) use crate::discord_cosmetics::{clan_badge_url, decoration_url, nameplate_static_url};
use crate::discord_look;
use crate::discord_md;
use crate::discord_settings;
use crate::discord_state::{
    DiscordFriendsTab, DiscordPlace, DiscordServerHoverTarget, DiscordSettingsPage,
};
use crate::discord_threads::parse_hex_color;
use crate::discord_voice;
use crate::media_state::can_listen_along;
use crate::state::{AppState, ContextMenuTarget, RemoteImageStatus};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    ART_RING_GAP, ART_RING_WIDTH, Btn, COLUMN_GAP, CONTROL_GAP, CONTROL_H, CUTOUT_W, PAGE_BOTTOM,
    PAGE_X, PRESENCE_DOT, RADIUS_FIELD, RADIUS_TAG, SearchField, Tone, compact_scroll_fade,
    control_fill, control_hover, count_pill, cutout, fg_quiet, icon_sliders, live_tag,
    page_scroll_fade, status_dot, type_count, type_menu, type_panel_title, type_row_title,
    unread_dot, voice_speaking, window_glyph_ink,
};
use exo_kit::{
    BG, ExoScrollBar, FG, FOCUS_RING_OFFSET, Ground, IconBtn, MENU_PAD, MENU_ROW_H, MENU_ROW_PAD_X,
    MOTION_IN, MOTION_OUT, Material, PRESS_SCALE, RADIUS_COVER, RADIUS_PILL, RADIUS_RAISED,
    RADIUS_SMALL, ROW_PRESS_SCALE, TOP_BAR_H, TRANSPARENT, avatar_fill, bad, fg_secondary,
    fg_tertiary, good, hairline, hex, hover_fill, icon_bookmark, icon_chat, icon_check,
    icon_chevron_down, icon_chevron_right, icon_close, icon_folder, icon_gamepad, icon_grid,
    icon_hash, icon_headphones, icon_headphones_off, icon_home, icon_lock, icon_mic, icon_mic_off,
    icon_more_horiz, icon_music, icon_phone, icon_phone_off, icon_plus, icon_refresh, icon_search,
    icon_sparkles, icon_trophy, icon_user_plus, icon_users, icon_video, icon_volume, material,
    placeholder_fill, popover_transition_for, pressed_fill, primary_button, qr_code_view,
    quiet_button, status_offline, type_body, type_body_on_art, type_control, type_detail,
    type_label, type_page_title, type_section, type_title, warn,
};
use exo_rpc::discord_types::{DiscordLook, DiscordRestricted};
use exo_rpc::{
    DiscordChannel, DiscordDm, DiscordFriend, DiscordGuild, DiscordMemberItem, DiscordRailItem,
    DiscordRich,
};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Shape, SpringPair, SurfaceFit,
    TextStyle, Transition, Tx, canvas, col, edit_access, el, row, text, text_input,
};
use serde_json::json;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

pub(crate) const RAIL_W: f32 = 72.0;
pub(crate) const RAIL_FACE: f32 = 40.0;
pub(crate) const RAIL_PAD_X: f32 = 16.0;
const RAIL_GAP: f32 = 8.0;
const RAIL_SELECTED_SCALE: f32 = 1.0;
const RAIL_RING_ROOM: f32 = 0.0;
const RAIL_RULE_W: f32 = 24.0;
const RAIL_FOLDER_HEAD: f32 = 28.0;
const RAIL_FOLDER_PAD: f32 = 6.0;
const RAIL_LIST_KEY: &str = "dc-rail-list";
const RAIL_BOTTOM_ROOM: f32 = 66.0;
pub(crate) const CHAT_MIN_W: f32 = 560.0;
pub(crate) const LIST_W: f32 = 302.0;
const SIDE_W: f32 = LIST_W + 1.0;
pub(crate) const COLUMN_TOP: f32 = 0.0;
pub(crate) const MAIN_GAP: f32 = 0.0;
pub(crate) const MEMBERS_W: f32 = discord_look::MEMBERS_W;
const ME_PAD_TOP: f32 = 8.0;
const ME_ROW_H: f32 = 42.0;
const ME_PANEL_H: f32 = 58.0;
const ME_ROW_W: f32 = 184.0;
const HEADER_H: f32 = 49.0;
const NAV_FIRST_H: f32 = 48.0;
const LIST_LABEL_H: f32 = 24.0;
const LIST_LABEL_TOP: f32 = 25.0;
const USER_PANEL_W: f32 = 359.0;
const USER_PANEL_INSET: f32 = 8.0;
const ME_CONTROLS_PAD: f32 = 13.0;
const ME_CONTROL_PITCH: f32 = 57.0;
pub(crate) const LIST_ROW_PAD: f32 = 8.0;
const DM_ROW_H: f32 = 44.0;
const DM_AVATAR: f32 = 32.0;
const DM_TIME_TOP: f32 = 9.0;
const NAV_ROW_H: f32 = 40.0;
pub(crate) const MUTED_ALPHA: f32 = 0.5;
pub(crate) const OFFLINE_ALPHA: f32 = 0.55;
#[allow(dead_code)]
pub(crate) const PAGE_HEAD_H: f32 = 38.0;
const FRIEND_ROW_H: f32 = 61.0;
const FRIEND_ROW_PAD: f32 = 10.0;
const FRIEND_AVATAR: f32 = 32.0;
const FRIENDS_PAD: f32 = 24.0;
const FRIENDS_HEAD_H: f32 = discord_look::HEADER_H;
const FRIENDS_TAB_H: f32 = 32.0;
const FRIENDS_TAB_PAD: f32 = 10.0;
const FRIENDS_TAB_GAP: f32 = 16.0;
const FRIENDS_SEARCH_TOP: f32 = 13.0;
const FRIENDS_SEARCH_H: f32 = 38.0;
const FRIEND_ACTION: f32 = discord_look::FRIEND_ACTION;
const FRIEND_ACTION_GAP: f32 = 10.0;
const ACTIVE_NOW_W: f32 = discord_look::ACTIVE_NOW_W;
const ACTIVE_CARD_H: f32 = 134.0;
const ACTIVE_BOTTOM_TOP: f32 = 74.0;
const ACTIVE_ART: f32 = 48.0;
const ACTIVE_CARD_PAD: f32 = 16.0;
const ACTIVE_STACK_GAP: f32 = 6.0;
const CHANNEL_ROW_H: f32 = 32.0;
const CHANNEL_ROW_GAP: f32 = 2.0;
const CHANNEL_ICON: f32 = 20.0;
const CHANNEL_UNREAD_DOT: f32 = 7.0;
const HUB_TOP: f32 = 13.0;
const CATEGORY_H: f32 = 40.0;
const CATEGORY_LABEL_H: f32 = 24.0;
const VOICE_MEMBER_H: f32 = 32.0;
const VOICE_MEMBER_INDENT: f32 = 36.0;
const VOICE_AVATAR: f32 = 24.0;
const SERVER_BANNER_H: f32 = 104.0;
const SPEAKING_RING_GAP: f32 = 2.0;
const STAGE_TITLE_MAX_W: f32 = 360.0;
const PROFILE_BANNER_H: f32 = 104.0;
pub(crate) const NARROW_HEAD_W: f32 = 760.0;
const MEMBER_ROW_H: f32 = discord_look::MEMBER_ROW_H;
const MEMBER_HEAD_H: f32 = discord_look::MEMBER_HEAD_H;
const MEMBER_PAD: f32 = 8.0;
const MEMBER_AVATAR: f32 = discord_look::MEMBER_AVATAR;
const MEMBER_NAME_GAP: f32 = 12.0;
const DM_HEAD_AVATAR: f32 = 24.0;
const DM_PROFILE_W: f32 = discord_look::DM_PROFILE_W;

pub(crate) trait DcFocus {
    fn dc_focus(self, radius: f32) -> El;
    fn dc_focus_at(self, radius: f32, offset: f32) -> El;
}

impl DcFocus for El {
    fn dc_focus(self, radius: f32) -> El {
        exo_kit::focus_rings(self, radius)
    }

    fn dc_focus_at(self, radius: f32, offset: f32) -> El {
        exo_kit::focus_rings_at(self, radius, offset)
    }
}

pub(crate) fn menu_open_on(s: &AppState, key: &str) -> bool {
    s.context_menu
        .as_ref()
        .is_some_and(|c| c.anchor_key.as_deref() == Some(key))
}

pub(crate) fn menu_open_on_message(s: &AppState, message_id: &str) -> bool {
    const PREFIX: &str = "dc-msg-more-";
    s.context_menu.as_ref().is_some_and(|c| {
        c.anchor_key
            .as_deref()
            .and_then(|k| k.strip_prefix(PREFIX))
            .is_some_and(|rest| rest == message_id)
    })
}

pub(crate) fn member_role_hex<'a>(s: &'a AppState, gid: &str, uid: &str) -> Option<&'a str> {
    s.discord
        .chat
        .links
        .guild_colors
        .get(gid)
        .and_then(|m| m.get(uid))
        .map(String::as_str)
        .or_else(|| s.discord.settings_ext.guild_member_color(gid, uid))
        .or_else(|| {
            s.discord.members_by_guild.get(gid).and_then(|l| {
                l.items.iter().flatten().find_map(|it| match it {
                    DiscordMemberItem::Member(m) if m.id == uid => m.color.as_deref(),
                    _ => None,
                })
            })
        })
}

pub(crate) fn role_ink(hex: Option<&str>) -> Option<Color> {
    hex.and_then(parse_hex_color)
        .map(discord_md::lift_accent_color)
}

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

pub(crate) fn apply_sidebar_row(node: El, active: bool) -> El {
    let mut out = node
        .radius(RADIUS_SMALL)
        .fill(if active {
            crate::discord_look::row_selected()
        } else {
            TRANSPARENT
        })
        .hover(if active {
            crate::discord_look::row_selected()
        } else {
            crate::discord_look::row_hover()
        })
        .press(crate::discord_look::row_hover())
        .press_scale(ROW_PRESS_SCALE)
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .dc_focus(RADIUS_SMALL)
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
        fg_tertiary(),
    );
    canvas(shape).size(14.0, 18.0)
}

fn panel_frame(node: El) -> El {
    node.radius(RADIUS_RAISED)
        .continuous_corners()
        .clip_rounded(RADIUS_RAISED)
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

fn monogram(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let mut out: String = if words.len() >= 2 {
        words
            .iter()
            .take(2)
            .filter_map(|w| w.chars().next())
            .collect()
    } else {
        name.chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect()
    };
    if out.is_empty() {
        out.push('?');
    }
    out.to_uppercase()
}

fn monogram_fill(seed: &str) -> Color {
    avatar_fill(seed)
}

fn icon_strokes(size: f32, lines: &[&[[f32; 2]]], color: Color) -> El {
    let width = 1.6;
    let mut shape = Shape::new().view_box(24.0, 24.0);
    for pts in lines {
        shape = shape.stroke(pts.to_vec(), width, color);
    }
    canvas(shape).size(size, size)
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
    status_label(&friend.status).into()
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
        let style = if size >= 34.0 {
            type_control()
        } else if size >= 28.0 {
            exo_kit::type_tag()
        } else {
            type_count()
        };
        let mark = if size >= 28.0 {
            monogram(name)
        } else {
            monogram(name).chars().take(1).collect()
        };
        inner = inner.child(text(mark).font(style).color(fg_quiet()));
    }
    if speaking {
        inner = inner.outline(ART_RING_WIDTH, SPEAKING_RING_GAP, voice_speaking());
    }
    let mut wrap = el().size(size, size).child(inner);
    let dec_img = if allow_anim {
        cosmetics::decoration_url_for_motion(look, true)
            .and_then(|u| s.discord_remote_image_sized(&u, avatar_dim, scale))
            .or_else(|| {
                cosmetics::decoration_url_for_motion(look, false)
                    .and_then(|u| s.discord_remote_image_sized(&u, avatar_dim, scale))
            })
    } else {
        cosmetics::decoration_url_for_motion(look, false)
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
        let (dot_sz, cut) = if size >= 32.0 {
            (PRESENCE_DOT, CUTOUT_W)
        } else {
            ((size * 0.36).clamp(8.0, 10.0), 2.0)
        };
        wrap = wrap.child(
            el().pin(None, None, Some(-2.0), Some(-2.0))
                .size(dot_sz, dot_sz)
                .radius(RADIUS_PILL)
                .fill(status_color(st))
                .outline(cut, 0.0, ring_bg)
                .inert(),
        );
    }
    wrap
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
            .radius(RADIUS_COVER)
            .fill(BG)
            .center()
            .child(icon_chat(20.0, FG)),
    )
    .child(text("Discord in Exo").font(type_page_title()).color(FG))
    .child(
        text("Friends, voice rooms, direct messages and servers, right inside Exo.")
            .font(type_body())
            .color(fg_secondary())
            .align(rune::Align::Center)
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
                        .color(fg_secondary()),
                    );
                }
                card = card.child(
                    quiet_button("dc-signin-cancel", "Cancel", None, false)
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
                            .radius(RADIUS_COVER)
                            .fill(exo_kit::track_fill())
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
                        quiet_button("dc-signin-cancel", "Cancel", None, false)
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
                    .center_y()
                    .child(el().size(8.0, 8.0).radius(4.0).fill(warn()))
                    .child(
                        text("Connecting to Discord…")
                            .font(type_control())
                            .color(FG),
                    ),
            )
            .child(
                quiet_button(
                    "dc-reconnect",
                    "Refresh status",
                    Some(icon_refresh(16.0, FG)),
                    false,
                )
                .on_press(|s: &mut AppState| s.load_discord_room()),
            );
    } else {
        if let Some(ref err) = s.discord.status.message {
            card = card.child(
                text(err.clone())
                    .font(type_detail())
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
                quiet_button(
                    "dc-connect-btn",
                    "Reconnect",
                    Some(icon_refresh(16.0, FG)),
                    false,
                )
                .on_press(|s: &mut AppState| s.load_discord_room()),
            );
        }
        card = card.child(actions);

        if !s.discord.accounts.is_empty() {
            let mut acc_list = col().w_full().gap(6.0).pt(6.0).child(
                text("Saved accounts")
                    .font(type_detail())
                    .color(fg_secondary()),
            );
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
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .motion(MOTION_OUT)
                        .dc_focus(RADIUS_SMALL)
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
                        .child(text("Switch").font(type_detail()).color(fg_secondary())),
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
        let (font, mark) = if face_sz >= 28.0 {
            (type_control(), initials(&guild.name))
        } else {
            (
                type_count(),
                initials(&guild.name).chars().take(1).collect(),
            )
        };
        face = face.child(text(mark).font(font).color(fg_quiet()));
    }
    el().size(face_sz, face_sz)
        .radius(radius)
        .clip_rounded(radius)
        .fill(discord_look::page())
        .child(face)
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
            s.hover_discord_server_icon(target_hc.clone(), anchor_hc.clone(), inside, tx);
        });
    if card_open && !is_active {
        out = out.on_hover(move |s: &mut AppState| {
            s.switch_discord_server_hover_if_open(target.clone(), anchor_key.clone());
        });
    }
    out
}

fn rail_veil() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(RADIUS_PILL)
        .fill(hover_fill())
        .group_opacity(0.0, 1.0)
        .inert()
}

fn rail_button(key: impl Into<String>, label: impl Into<String>, active: bool, sc: f32) -> El {
    let size = RAIL_FACE * sc;
    let node = el()
        .key(key)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .help_side(rune::Side::Right)
        .hover_group()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(size, size)
        .radius(RADIUS_PILL)
        .center()
        .dc_focus_at(
            RADIUS_PILL,
            ART_RING_GAP + ART_RING_WIDTH + FOCUS_RING_OFFSET,
        )
        .origin(0.5, 0.5)
        .scale(if active { RAIL_SELECTED_SCALE } else { 1.0 })
        .motion(MOTION_IN);
    if active {
        node.description("Selected")
    } else {
        node
    }
}

fn rail_slot(key: String, selected: bool, unread: bool, sc: f32, tile: El) -> El {
    let h = if selected {
        discord_look::RAIL_INDICATOR_SELECTED_H
    } else if unread {
        discord_look::RAIL_INDICATOR_UNREAD_H
    } else {
        0.0
    };
    let slot = el().w(RAIL_PAD_X * sc).h(RAIL_FACE * sc);
    let slot = if h > 0.0 {
        slot.child(
            el().key("rail-indicator")
                .absolute(0.0, (RAIL_FACE - h) * 0.5 * sc)
                .w(discord_look::RAIL_PILL_W)
                .h(h * sc)
                .radius(RADIUS_PILL)
                .fill(FG),
        )
    } else {
        slot
    };
    row()
        .key(key)
        .w_full()
        .h(RAIL_FACE * sc)
        .child(slot)
        .child(tile)
}

fn rail_badges(node: El, mentions: i32, in_voice: bool) -> El {
    let mut out = node;
    if mentions > 0 {
        out = out.child(
            el().key("rail-badge-count")
                .pin(None, None, Some(-4.0), Some(-4.0))
                .inert()
                .child(count_pill(i64::from(mentions))),
        );
    }
    if in_voice {
        out = out.child(
            el().key("rail-badge-voice")
                .pin(Some(-4.0 - CUTOUT_W), Some(-4.0 - CUTOUT_W), None, None)
                .inert()
                .child(cutout(
                    el().size(18.0, 18.0)
                        .radius(RADIUS_PILL)
                        .fill(control_fill())
                        .center()
                        .child(icon_volume(12.0, good())),
                    BG,
                )),
        );
    }
    out
}

fn rail_guild_tile(s: &AppState, guild: &DiscordGuild, sc: f32, scale: f32) -> El {
    let face_sz = RAIL_FACE * sc;
    let active = s.discord.place == DiscordPlace::Servers
        && s.discord.active_guild_id.as_deref() == Some(guild.id.as_str());
    let gid = guild.id.clone();
    let gid_ctx = guild.id.clone();
    let tile_key = format!("dc-guild-tile-{}", guild.id);
    let btn = rail_button(
        tile_key.clone(),
        guild_accessible_label(s, guild),
        active,
        sc,
    )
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
        el().key(format!("{tile_key}-face"))
            .opacity(if guild.muted && !active {
                MUTED_ALPHA
            } else {
                1.0
            })
            .child(guild_face(s, guild, face_sz, face_sz * 0.5, scale)),
    )
    .child(rail_veil());
    let btn = rail_badges(btn, guild.mentions, guild_voice_count(s, guild) > 0);
    rail_slot(
        format!("{tile_key}-slot"),
        active,
        guild.unread && !guild.muted,
        sc,
        attach_server_hover(
            s,
            btn,
            DiscordServerHoverTarget::Guild(guild.id.clone()),
            tile_key,
        ),
    )
}

fn rail_folder(
    s: &AppState,
    item: &DiscordRailItem,
    guilds: &[&DiscordGuild],
    idx: usize,
    sc: f32,
    scale: f32,
) -> El {
    let face_sz = RAIL_FACE * sc;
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
        let toggle = attach_server_hover(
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
                .size(face_sz, RAIL_FOLDER_HEAD)
                .radius(RADIUS_PILL)
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .dc_focus(RADIUS_PILL)
                .center()
                .on_press(move |s: &mut AppState| s.toggle_discord_folder(&fk))
                .child(icon_folder(16.0, fg_secondary())),
            DiscordServerHoverTarget::Folder(folder_key.clone()),
            toggle_key,
        );
        let mut group = col()
            .key(format!("dc-folder-open-{folder_key}"))
            .w(face_sz + 2.0 * RAIL_FOLDER_PAD)
            .ml(RAIL_PAD_X - RAIL_FOLDER_PAD)
            .pt(RAIL_FOLDER_PAD)
            .pb(RAIL_GAP)
            .gap(RAIL_GAP)
            .items_center()
            .radius(RADIUS_PILL)
            .fill(control_fill())
            .child(toggle);
        for g in guilds {
            group = group.child(rail_guild_tile(s, g, sc, scale));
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
        mini_grid = mini_grid.child(guild_face(s, g, mini_sz, mini_sz * 0.5, scale));
    }
    let fk = folder_key.clone();
    let tile_key = format!("dc-folder-{folder_key}");
    let btn = rail_button(tile_key.clone(), accessible, false, sc)
        .expanded(false)
        .fill(control_fill())
        .on_press(move |s: &mut AppState| s.toggle_discord_folder(&fk))
        .child(
            el().key(format!("{tile_key}-face"))
                .opacity(if all_muted { MUTED_ALPHA } else { 1.0 })
                .child(mini_grid),
        )
        .child(rail_veil());
    rail_slot(
        format!("{tile_key}-slot"),
        false,
        unread,
        sc,
        attach_server_hover(
            s,
            rail_badges(btn, mentions, in_voice),
            DiscordServerHoverTarget::Folder(folder_key),
            tile_key,
        ),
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

fn rail_entry_key(s: &AppState, entry: &ServerStripEntry) -> String {
    match entry {
        ServerStripEntry::Folder(idx) => {
            let item = s.discord.home.rail.get(*idx);
            let fk = item
                .and_then(|it| it.id.clone())
                .unwrap_or_else(|| format!("folder-{idx}"));
            let contains_active = s.discord.place == DiscordPlace::Servers
                && s.discord.active_guild_id.as_deref().is_some_and(|aid| {
                    item.is_some_and(|it| it.guild_ids.iter().any(|g| g == aid))
                });
            if contains_active || s.discord.expanded_folders.contains(&fk) {
                format!("dc-folder-open-{fk}")
            } else {
                format!("dc-folder-{fk}")
            }
        }
        ServerStripEntry::Guild(gid) => format!("dc-guild-tile-{gid}"),
        ServerStripEntry::Add => "dc-band-add-server".into(),
    }
}

fn collect_rail_focus_targets(s: &AppState) -> Vec<(String, String)> {
    let mut out = vec![("dc-place-home".to_string(), String::new())];
    for entry in collect_server_strip_entries(s) {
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

fn focus_rail_target(s: &mut AppState, tx: &mut Tx, focus_key: &str, scroll_path: &str) {
    if !scroll_path.is_empty() {
        tx.scroll_into_view_in(RAIL_LIST_KEY, scroll_path.to_string());
    }
    tx.focus_when_shown(focus_key.to_string(), true);
    if let Some(target) = server_hover_target_for_focus_key(focus_key) {
        s.focus_discord_server_hover(target, focus_key.to_string());
    } else if !s.close_discord_server_hover() {
        tx.live_only();
    }
}

fn handle_rail_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape && s.close_discord_server_hover() {
        return true;
    }
    if ev.mods.ctrl || ev.mods.alt || ev.mods.cmd {
        return false;
    }
    let targets = collect_rail_focus_targets(s);
    let focused = tx.focused();
    let current = focused.and_then(|k| targets.iter().position(|(fk, _)| fk == k));
    let Some(cur) = current else {
        return false;
    };
    if ev.key == Key::Right && !ev.mods.shift {
        if let Some(first_vc) = hover_card_channel_keys(s).into_iter().next() {
            tx.focus_when_shown(first_vc, true);
            tx.live_only();
            return true;
        }
        return false;
    }
    let next = match ev.key {
        Key::Tab if ev.mods.shift && cur > 0 => Some(cur - 1),
        Key::Tab if !ev.mods.shift && cur + 1 < targets.len() => Some(cur + 1),
        Key::Tab => {
            if !s.close_discord_server_hover() {
                tx.live_only();
            }
            return false;
        }
        _ if ev.mods.shift => None,
        Key::Up => Some(cur.saturating_sub(1)),
        Key::Down => Some((cur + 1).min(targets.len() - 1)),
        Key::Home => Some(0),
        Key::End => Some(targets.len() - 1),
        _ => None,
    };
    let Some(idx) = next else {
        return false;
    };
    let (focus_key, scroll_path) = targets[idx].clone();
    focus_rail_target(s, tx, &focus_key, &scroll_path);
    true
}

fn server_rail(s: &AppState, sc: f32, scale: f32) -> El {
    let home_active = s.discord.place != DiscordPlace::Servers;
    let dm_mentions = s.discord.total_dm_mentions();
    let dm_unread = s.discord.unread_dm_count() > 0;
    let glyph = |on: bool| if on { FG } else { window_glyph_ink() };

    let home = rail_badges(
        rail_button("dc-place-home", "Home", home_active, sc)
            .fill(crate::discord_look::row_hover())
            .help("Home")
            .on_press(|s: &mut AppState| s.open_discord_place(DiscordPlace::Home))
            .child(icon_home(20.0, glyph(home_active)))
            .child(rail_veil()),
        dm_mentions,
        false,
    );

    let entries = Rc::new(collect_server_strip_entries(s));
    let count = entries.len();
    let entries_k = Rc::clone(&entries);
    let entries_b = Rc::clone(&entries);

    let list = col()
        .key(RAIL_LIST_KEY)
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(compact_scroll_fade())
        .on_wheel(|s: &mut AppState, _, tx| {
            if !s.close_discord_server_hover() {
                tx.live_only();
            }
            false
        })
        .on_visible(|s: &mut AppState, visible, tx| {
            if !visible {
                s.discord.band_revealed_guild = None;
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
            col()
                .w_full()
                .pl(0.0)
                .py(RAIL_RING_ROOM)
                .gap(RAIL_GAP)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    RAIL_FACE * sc + RAIL_GAP,
                    move |s: &AppState, i| match entries_k.get(i) {
                        Some(e) => Cow::Owned(rail_entry_key(s, e)),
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
                                rail_folder(s, item, &members, *idx, sc, scale)
                            }
                        }
                        Some(ServerStripEntry::Guild(gid)) => s
                            .discord
                            .home
                            .guilds
                            .iter()
                            .find(|g| g.id == *gid)
                            .map(|g| rail_guild_tile(s, g, sc, scale))
                            .unwrap_or_else(el),
                        Some(ServerStripEntry::Add) => rail_slot(
                            "dc-rail-slot-add".to_string(),
                            false,
                            false,
                            sc,
                            rail_button("dc-band-add-server", "Add a server", false, sc)
                                .fill(crate::discord_look::row_hover())
                                .help("Add a server")
                                .on_press(|s: &mut AppState| {
                                    s.notice = Some("Join or create a server in Discord.".into());
                                })
                                .child(icon_plus(20.0, window_glyph_ink()))
                                .child(rail_veil()),
                        ),
                        None => el(),
                    },
                ),
        );

    let mut rail = col()
        .key("dc-rail")
        .role("navigation")
        .label("Servers")
        .w(RAIL_W)
        .h_full()
        .pt(COLUMN_TOP)
        .pb(RAIL_BOTTOM_ROOM + USER_PANEL_INSET)
        .gap(RAIL_GAP)
        .on_key(|s: &mut AppState, ev, tx| handle_rail_key(s, ev, tx))
        .child(rail_slot(
            "dc-rail-slot-home".to_string(),
            home_active,
            dm_unread,
            sc,
            home,
        ))
        .child(
            el().ml(RAIL_PAD_X + (RAIL_FACE * sc - RAIL_RULE_W) * 0.5)
                .w(RAIL_RULE_W)
                .h(1.0)
                .fill(crate::discord_look::divider())
                .a11y_hidden(),
        )
        .child(list);

    if s.discord.place == DiscordPlace::Servers
        && let Some(gid) = s.discord.active_guild_id.clone()
        && s.discord.band_revealed_guild.as_deref() != Some(gid.as_str())
    {
        rail = rail.child(
            el().key(format!("dc-rail-reveal-{gid}"))
                .pin(Some(0.0), Some(0.0), None, None)
                .size(0.0, 0.0)
                .inert()
                .transition(Transition::none())
                .on_layout_tx(move |s: &mut AppState, _, tx| {
                    s.reveal_discord_band_guild(&gid, tx);
                }),
        );
    }
    rail
}

struct MePill {
    key: &'static str,
    label: &'static str,
    on: Option<bool>,
    hint: Option<&'static str>,
}

fn pill_toggle(pill: MePill, icon: El, twin: Option<El>) -> El {
    let help = match pill.hint {
        Some(hint) => format!("{}. {hint}", pill.label),
        None => pill.label.to_string(),
    };
    let mut btn = IconBtn::quiet(pill.key, pill.label, icon)
        .size_px(discord_look::ICON_BTN)
        .tooltip(false);
    if let Some(twin) = twin {
        btn = btn.checked_icon(twin);
    }
    if let Some(on) = pill.on {
        btn = btn.checked(on);
    }
    btn.build().help(help)
}

fn me_panel(s: &AppState, sc: f32, scale: f32) -> El {
    let me = s.discord.home.me.as_ref();
    let name = me.map(|m| m.name.as_str()).unwrap_or("Discord");
    let st = me.and_then(|m| m.status.as_deref()).unwrap_or("online");
    let look = me.and_then(|m| m.look.as_ref());
    let muted = s.discord.voice.muted;
    let deaf = s.discord.voice.deafened;
    let subtitle = s
        .discord
        .custom_status
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| status_label(st).to_string());

    let stack = col().key("dc-me-panel").w(USER_PANEL_W).gap(ME_PAD_TOP);

    let mut identity = row()
        .key("dc-me-trigger")
        .role("button")
        .label(format!("{name}, {subtitle}, account status"))
        .expanded(s.discord.status_menu_open)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .w(ME_ROW_W)
        .min_w(0.0)
        .h(ME_ROW_H * sc)
        .px(0.0)
        .gap(12.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .clip_rounded(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .press_scale(ROW_PRESS_SCALE)
        .hover_motion(MOTION_IN, MOTION_OUT)
        .dc_focus(RADIUS_SMALL)
        .hit()
        .press_on_down()
        .on_press(|s: &mut AppState| s.open_discord_status_menu())
        .on_secondary_press(|s: &mut AppState, _x, _y| s.open_discord_status_menu());
    if let Some(plate) = cosmetics::backdrop(s, look, scale) {
        identity = identity.child(plate);
    }
    let identity = identity
        .child(avatar_with_look_motion(
            s,
            me.and_then(|m| m.avatar.as_deref()),
            look,
            name,
            32.0,
            16.0,
            Some(st),
            me.is_some_and(|m| s.discord.speaking.contains(&m.id)),
            BG,
            false,
            scale,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(cosmetics::name(
                    text(name.to_string()).font(type_row_title()).truncate(),
                    look,
                    FG,
                ))
                .child(
                    text(subtitle)
                        .font(type_label())
                        .color(fg_secondary())
                        .truncate(),
                ),
        );

    let mute = pill_toggle(
        MePill {
            key: "dc-me-mute",
            label: if muted { "Unmute" } else { "Mute" },
            on: Some(muted),
            hint: None,
        },
        icon_mic(16.0, FG),
        Some(icon_mic_off(16.0, FG)),
    )
    .on_press(|s: &mut AppState| s.toggle_discord_mute());
    let deafen = pill_toggle(
        MePill {
            key: "dc-me-deafen",
            label: if deaf { "Undeafen" } else { "Deafen" },
            on: Some(deaf),
            hint: None,
        },
        icon_headphones(16.0, FG),
        Some(icon_headphones_off(16.0, FG)),
    )
    .on_press(|s: &mut AppState| s.toggle_discord_deafen());
    let settings = pill_toggle(
        MePill {
            key: "dc-me-settings",
            label: "Settings",
            on: None,
            hint: None,
        },
        icon_sliders(16.0, FG),
        None,
    )
    .on_press(|s: &mut AppState| s.open_discord_settings(DiscordSettingsPage::Account));

    stack.child(material(
        row()
            .key("dc-me-surface")
            .w(USER_PANEL_W)
            .h(ME_PANEL_H)
            .pl(USER_PANEL_INSET)
            .pr(ME_CONTROLS_PAD)
            .gap(0.0)
            .center_y()
            .child(identity)
            .child(el().grow(1.0))
            .child(
                row()
                    .key("dc-me-controls")
                    .gap(ME_CONTROL_PITCH - discord_look::ICON_BTN)
                    .center_y()
                    .child(mute)
                    .child(deafen)
                    .child(settings),
            ),
        Material::Raised.shaped(exo_kit::Shape::Radius(RADIUS_RAISED)),
        Ground::Void,
    ))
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

fn dm_activity_line(dm: &DiscordDm) -> Option<String> {
    if dm.group {
        let count = dm.members.as_ref().map(|m| m.len() + 1).unwrap_or(2);
        return Some(format!("{count} Members"));
    }
    let words = dm.subtitle.as_deref().filter(|w| !w.is_empty())?;
    Some(match dm.activity_type {
        Some(0) => format!("Playing {words}"),
        Some(1) => format!("Streaming {words}"),
        Some(2) => format!("Listening to {words}"),
        Some(3) => format!("Watching {words}"),
        Some(5) => format!("Competing in {words}"),
        _ => words.to_string(),
    })
}

fn group_avatar(s: &AppState, dm: &DiscordDm, scale: f32) -> El {
    let members = dm.members.as_deref().unwrap_or(&[]);
    if dm.avatar.is_some() || members.len() < 2 {
        return avatar_with_look(
            s,
            dm.avatar.as_deref(),
            dm.look.as_ref(),
            &dm.name,
            DM_AVATAR,
            DM_AVATAR * 0.5,
            None,
            false,
            BG,
            scale,
        );
    }
    let small = (DM_AVATAR * 0.72).round();
    el().size(DM_AVATAR, DM_AVATAR)
        .child(
            el().pin(Some(-2.0), Some(-2.0), None, None)
                .child(avatar_box(
                    s,
                    members[0].avatar.as_deref(),
                    &members[0].name,
                    small,
                    small * 0.5,
                    None,
                    false,
                    scale,
                )),
        )
        .child(
            el().pin(None, None, Some(-3.0 - CUTOUT_W), Some(-3.0 - CUTOUT_W))
                .child(cutout(
                    avatar_box(
                        s,
                        members[1].avatar.as_deref(),
                        &members[1].name,
                        small,
                        small * 0.5,
                        None,
                        false,
                        scale,
                    )
                    .radius(RADIUS_PILL),
                    BG,
                )),
        )
}

fn dm_row(s: &AppState, dm: &DiscordDm, active: bool, sc: f32, scale: f32) -> El {
    let dm_id = dm.id.clone();
    let dm_id_ctx = dm.id.clone();
    let is_unread = dm.unread && !dm.muted;
    let offline = !dm.group && dm.status.as_deref() == Some("offline");
    let name_color = if dm.muted && !active {
        fg_tertiary()
    } else if active || is_unread {
        FG
    } else {
        fg_secondary()
    };
    let sub_color = if active || is_unread {
        fg_quiet()
    } else {
        fg_tertiary()
    };

    let look = dm.look.as_ref();
    let name_look = if offline || (dm.muted && !active) {
        None
    } else {
        look
    };
    let styled = name_look
        .and_then(|l| l.name_style.as_ref())
        .is_some_and(|ns| !ns.colors.is_empty());
    let mut name_text = cosmetics::name(
        text(dm.name.clone()).font(type_body_on_art()).truncate(),
        name_look,
        name_color,
    );
    if !styled && !active {
        name_text = name_text.group_color(FG);
    }
    let mut name_row = row().min_w(0.0).gap(6.0).center_y().child(name_text);
    if let Some(chip) = cosmetics::tag_chip(s, look, scale) {
        name_row = name_row.child(chip.key(format!("dc-dm-tag-{}", dm.id)));
    }

    let mut body = col()
        .key(format!("dc-dm-body-{}", dm.id))
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(name_row);
    if let Some(line) = dm_activity_line(dm) {
        body = body.child(
            text(line)
                .key(format!("dc-dm-sub-{}", dm.id))
                .font(type_detail())
                .color(sub_color)
                .truncate(),
        );
    }

    let mut meta = row()
        .key(format!("dc-dm-meta-{}", dm.id))
        .items_center()
        .gap(6.0)
        .self_start()
        .pt(DM_TIME_TOP);
    if dm.mentions > 0 {
        meta = meta.child(count_pill(i64::from(dm.mentions)));
    }

    let avatar = if dm.group {
        group_avatar(s, dm, scale)
    } else {
        avatar_with_look(
            s,
            dm.avatar.as_deref(),
            dm.look.as_ref(),
            &dm.name,
            DM_AVATAR,
            DM_AVATAR * 0.5,
            dm.status.as_deref(),
            false,
            BG,
            scale,
        )
    };

    let label = match (is_unread, dm.mentions) {
        (_, m) if m > 0 => format!("{}, {m} mentions", dm.name),
        (true, _) => format!("{}, unread", dm.name),
        _ => dm.name.clone(),
    };

    let mut r = apply_sidebar_row(
        row()
            .key(format!("dc-dm-{}", dm.id))
            .role("button")
            .label(label)
            .w_full()
            .h(DM_ROW_H * sc)
            .px(LIST_ROW_PAD)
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
    .hover_group()
    .children(cosmetics::backdrop(s, look, scale).map(|plate| {
        let plate = plate.key(format!("dc-dm-plate-{}", dm.id));
        if active {
            plate
        } else {
            plate.group_opacity(0.0, cosmetics::NAMEPLATE_ALPHA)
        }
    }))
    .child(
        el().opacity(if offline { OFFLINE_ALPHA } else { 1.0 })
            .child(avatar),
    )
    .child(body);

    if dm.mentions > 0 {
        r = r.child(meta);
    }
    r
}

fn list_label(key: &'static str, title: impl Into<String>, action: Option<El>) -> El {
    row()
        .key(key)
        .w_full()
        .h(LIST_LABEL_TOP + LIST_LABEL_H)
        .pl(LIST_ROW_PAD)
        .pr(12.0)
        .items_end()
        .justify_between()
        .child(
            row().h(LIST_LABEL_H).min_w(0.0).center_y().child(
                text(title.into())
                    .font(type_section())
                    .color(fg_secondary())
                    .truncate(),
            ),
        )
        .children(action.map(|a| row().h(LIST_LABEL_H).items_end().child(a)))
}

fn nav_row(key: &'static str, label: &'static str, icon: El, active: bool, count: i64) -> El {
    let mut r = apply_sidebar_row(
        row()
            .key(key)
            .role("button")
            .label(if count > 0 {
                format!("{label}, {count}")
            } else {
                label.to_string()
            })
            .w_full()
            .h(NAV_ROW_H)
            .px(LIST_ROW_PAD)
            .gap(12.0)
            .center_y(),
        active,
    )
    .child(el().size(20.0, 20.0).center().child(icon))
    .child(
        text(label)
            .font(type_row_title())
            .color(if active { FG } else { fg_quiet() })
            .grow(1.0)
            .truncate(),
    );
    if count > 0 {
        r = r.child(count_pill(count));
    }
    r
}

fn dm_find(s: &AppState) -> El {
    if s.discord.dm_search_open || !s.discord.dm_search_query.text.trim().is_empty() {
        return SearchField::new(
            "dc-dm-find-input",
            &s.discord.dm_search_query,
            "Find or start a chat",
        )
        .clear_key("dc-dm-find-close")
        .clear_label("Close search")
        .on_edit_with_key(
            |s: &mut AppState| &mut s.discord.dm_search_query,
            |s: &mut AppState, ev, tx| {
                if ev.key == Key::Escape {
                    s.discord.dm_search_open = false;
                    s.discord.dm_search_query = rune::TextEdit::default();
                    tx.focus_when_shown("dc-dm-find-btn", true);
                    return true;
                }
                false
            },
        );
    }
    material(
        row()
            .key("dc-dm-find-btn")
            .role("button")
            .label("Find or start a chat")
            .w_full()
            .h(32.0)
            .px(14.0)
            .center()
            .fill(exo_kit::tokens::hex(0x262628, 1.0))
            .cursor(Cursor::Text)
            .focusable(true)
            .hit()
            .press_on_down()
            .hover(control_hover())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .dc_focus(RADIUS_PILL)
            .on_press_tx(|s: &mut AppState, tx| {
                s.discord.dm_search_open = true;
                tx.focus_when_shown("dc-dm-find-input", false);
            }),
        Material::Control,
        Ground::Void,
    )
    .child(
        text("Find or start a chat")
            .font(TextStyle {
                weight: 500.0,
                ..type_control()
            })
            .color(fg_tertiary())
            .truncate(),
    )
}

fn voice_dock(s: &AppState) -> Option<El> {
    if s.discord.voice.state == "off" {
        return None;
    }
    let connected = s.discord.voice.state == "connected";
    let tone = if connected { good() } else { warn() };
    Some(material(
        row()
            .key("dc-voice-panel")
            .w_full()
            .h(discord_look::VOICE_DOCK_H)
            .px(USER_PANEL_INSET)
            .gap(8.0)
            .center_y()
            .child(icon_volume(16.0, tone))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        text(if connected {
                            "Voice Connected"
                        } else {
                            "Connecting"
                        })
                        .font(type_control())
                        .color(tone)
                        .truncate(),
                    )
                    .child(
                        text(s.discord.voice_channel_label())
                            .font(type_detail())
                            .color(fg_tertiary())
                            .truncate(),
                    ),
            )
            .child(
                IconBtn::quiet(
                    "dc-voice-panel-leave",
                    "Disconnect",
                    icon_phone_off(16.0, bad()),
                )
                .on_press(|s: &mut AppState| s.leave_discord_voice()),
            ),
        Material::Raised.shaped(exo_kit::Shape::Radius(RADIUS_RAISED)),
        Ground::Void,
    ))
}

fn list_bottom_push(s: &AppState) -> f32 {
    if s.discord.voice.state == "off" {
        RAIL_BOTTOM_ROOM
    } else {
        RAIL_BOTTOM_ROOM + discord_look::VOICE_DOCK_H + USER_PANEL_INSET
    }
}

fn list_column(top: El, body: El, s: &AppState, sc: f32, scale: f32, key: &'static str) -> El {
    row()
        .key("dc-list")
        .w(SIDE_W)
        .h_full()
        .pt(COLUMN_TOP)
        .child(
            el().key("dc-side-rule")
                .w(1.0)
                .h_full()
                .fill(discord_look::divider())
                .a11y_hidden(),
        )
        .child(
            col()
                .key(key)
                .w(LIST_W)
                .h_full()
                .min_h(0.0)
                .child(top)
                .child(body.mb(list_bottom_push(s)))
                .children(voice_dock(s).map(|dock| {
                    el().key("dc-voice-dock")
                        .pin(
                            Some(USER_PANEL_INSET),
                            None,
                            Some(USER_PANEL_INSET),
                            Some(USER_PANEL_INSET + ME_PANEL_H + ME_PAD_TOP),
                        )
                        .child(dock)
                })),
        )
        .child(
            el().key("dc-me-dock")
                .w(USER_PANEL_W)
                .pin(
                    Some(USER_PANEL_INSET - RAIL_W),
                    None,
                    None,
                    Some(USER_PANEL_INSET),
                )
                .child(me_panel(s, sc, scale)),
        )
}

fn dm_sidebar(s: &AppState, sc: f32, scale: f32) -> El {
    let q = s.discord.dm_search_query.text.trim().to_lowercase();
    let requests = s
        .discord
        .home
        .dms
        .iter()
        .filter(|d| d.request || d.spam)
        .count() as i64;
    let show_requests = s.discord.requests_open && requests > 0;
    let visible_dms: Vec<&DiscordDm> = s
        .discord
        .home
        .dms
        .iter()
        .filter(|d| (d.request || d.spam) == show_requests)
        .filter(|d| q.is_empty() || d.name.to_lowercase().contains(&q))
        .collect();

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

    let on_home = s.discord.place == DiscordPlace::Home;
    let friends_on = on_home && !show_requests;
    let mut nav = col().w_full().px(LIST_ROW_PAD).pt(0.0).gap(0.0).child(
        nav_row(
            "dc-nav-friends",
            "Friends",
            icon_users(20.0, if friends_on { FG } else { fg_quiet() }),
            friends_on,
            0,
        )
        .h(NAV_FIRST_H)
        .on_press(|s: &mut AppState| {
            s.discord.requests_open = false;
            s.open_discord_place(DiscordPlace::Home);
        }),
    );
    if requests > 0 {
        nav = nav.child(
            nav_row(
                "dc-nav-requests",
                "Message requests",
                icon_inbox(20.0, if show_requests { FG } else { fg_quiet() }),
                show_requests,
                requests,
            )
            .on_press(|s: &mut AppState| {
                s.discord.requests_open = !s.discord.requests_open;
            }),
        );
    }

    let new_dm = IconBtn::plain(
        "dc-dm-new-btn",
        "New direct message",
        icon_plus(16.0, fg_secondary()),
    )
    .compact()
    .on_press(|s: &mut AppState| s.open_create_dm_dialog());

    let active_dm_id = if s.discord.place == DiscordPlace::Messages {
        s.discord.active_dm_id.as_deref()
    } else {
        None
    };

    let mut list = col().w_full().px(LIST_ROW_PAD).pb(LIST_ROW_PAD).gap(0.0);
    let split = !pinned.is_empty() && !show_requests;
    let mut new_dm = Some(new_dm);
    if !pinned.is_empty() {
        for dm in &pinned {
            let active = active_dm_id == Some(dm.id.as_str());
            list = list.child(dm_row(s, dm, active, sc, scale));
        }
        if !unpinned.is_empty() {
            list = list.child(list_label(
                "dc-dm-label-rest",
                "Direct Messages",
                if split { new_dm.take() } else { None },
            ));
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
                .gap(0.0)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    DM_ROW_H * sc,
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
            text(if q.is_empty() {
                "No direct messages yet. Start one from Friends."
            } else {
                "No conversation by that name."
            })
            .font(type_body())
            .color(fg_secondary())
            .w_full()
            .wrap()
            .px(LIST_ROW_PAD)
            .py(12.0),
        );
    }

    let top = col()
        .w_full()
        .child(
            el().w_full()
                .h(HEADER_H)
                .px(LIST_ROW_PAD)
                .pt(ME_PAD_TOP)
                .child(dm_find(s)),
        )
        .child(nav)
        .child(el().w_full().pl(LIST_ROW_PAD).child(list_label(
            "dc-dm-label",
            if show_requests {
                "Message requests"
            } else if split {
                "Pinned"
            } else {
                "Direct Messages"
            },
            new_dm,
        )));
    let body = col()
        .key("dc-dm-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(page_scroll_fade())
        .child(list)
        .exo_scroll_bar();
    list_column(top, body, s, sc, scale, "dc-dm-sidebar")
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
    let strong = active || is_unread || in_this_voice;

    let name_color = if strong {
        FG
    } else if ch.muted {
        fg_tertiary()
    } else {
        fg_secondary()
    };
    let icon_color = if active {
        FG
    } else if strong {
        fg_quiet()
    } else {
        fg_tertiary()
    };
    let icon = if is_voice {
        if ch.locked {
            icon_lock(16.0, icon_color)
        } else {
            icon_volume(16.0, icon_color)
        }
    } else if ch.rules {
        icon_bookmark(16.0, icon_color)
    } else if ch.kind == "forum" {
        icon_chat(16.0, icon_color)
    } else if ch.channel_type == 5 {
        exo_kit::icon_megaphone(16.0, icon_color)
    } else if ch.locked {
        icon_lock(16.0, icon_color)
    } else {
        icon_hash(16.0, icon_color)
    };

    let mut label = ch.name.clone();
    if ch.mentions > 0 {
        label = format!("{label}, {} mentions", ch.mentions);
    } else if is_unread {
        label = format!("{label}, unread");
    }
    let mut head = apply_sidebar_row(
        row()
            .key(format!("dc-ch-{}", ch.id))
            .role("button")
            .label(label)
            .w_full()
            .h(CHANNEL_ROW_H * sc)
            .px(LIST_ROW_PAD)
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
    .child(
        el().size(CHANNEL_ICON, CHANNEL_ICON)
            .center()
            .opacity(if ch.muted && !active {
                MUTED_ALPHA
            } else {
                1.0
            })
            .child(icon),
    )
    .child(
        text(ch.name.clone())
            .font(if strong {
                type_row_title()
            } else {
                TextStyle {
                    weight: 500.0,
                    ..type_body()
                }
            })
            .color(name_color)
            .grow(1.0)
            .truncate(),
    );

    if is_voice {
        let count = ch.members.as_ref().map(|m| m.len()).unwrap_or(0);
        let words = match ch.user_limit {
            Some(lim) if lim > 0 => Some(format!("{count}/{lim}")),
            _ => None,
        };
        if let Some(w) = words {
            head = head.child(
                text(w)
                    .font(tnum(TextStyle {
                        weight: 500.0,
                        ..type_detail()
                    }))
                    .color(fg_tertiary()),
            );
        }
    } else if ch.mentions > 0 {
        head = head.child(count_pill(i64::from(ch.mentions)));
    } else if is_unread && !active {
        head = head.child(unread_dot(CHANNEL_UNREAD_DOT));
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
    let live = m.stream
        || (s.discord.home.me.as_ref().is_some_and(|me| me.id == m.id)
            && s.discord.voice.channel_id.as_deref() == Some(ch_id)
            && s.discord.voice_ui.golive_state == "live");
    let mem_key = format!("dc-vc-mem-{ch_id}-{}", m.id);
    let mem_key_press = mem_key.clone();
    let gid_p = guild_id.to_string();
    let uid_p = m.id.clone();
    let name_p = m.name.clone();
    let gid_ctx = guild_id.to_string();
    let uid_ctx = m.id.clone();
    let name_ctx = m.name.clone();
    let mut state_words = Vec::new();
    if speaking {
        state_words.push("speaking");
    }
    if live {
        state_words.push("live");
    }
    if m.deaf || m.server_deaf {
        state_words.push("deafened");
    } else if m.mute || m.server_mute {
        state_words.push("muted");
    }
    let label = if state_words.is_empty() {
        format!("{}, voice member actions", m.name)
    } else {
        format!(
            "{}, {}, voice member actions",
            m.name,
            state_words.join(", ")
        )
    };
    let mut mrow = apply_sidebar_row(
        row()
            .key(mem_key)
            .role("button")
            .label(label)
            .expanded(menu_open_on(s, &mem_key_press))
            .w_full()
            .h(VOICE_MEMBER_H * sc)
            .pl(VOICE_MEMBER_INDENT)
            .pr(LIST_ROW_PAD)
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
        VOICE_AVATAR,
        VOICE_AVATAR * 0.5,
        None,
        speaking,
        scale,
    ))
    .child(
        text(m.name.clone())
            .font(type_menu())
            .color(fg_quiet())
            .grow(1.0)
            .truncate(),
    );
    if live {
        mrow = mrow.child(live_tag());
    }
    if m.deaf || m.server_deaf {
        mrow = mrow.child(icon_headphones_off(16.0, fg_tertiary()));
    } else if m.mute || m.server_mute {
        mrow = mrow.child(icon_mic_off(16.0, fg_tertiary()));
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
            .h(CHANNEL_ROW_H * sc)
            .px(LIST_ROW_PAD)
            .gap(8.0)
            .center_y(),
        active,
    )
    .child(el().size(CHANNEL_ICON, CHANNEL_ICON).center().child(icon))
    .child(
        text(label)
            .font(if active {
                type_row_title()
            } else {
                TextStyle {
                    weight: 500.0,
                    ..type_body()
                }
            })
            .color(if active { FG } else { fg_secondary() })
            .grow(1.0)
            .truncate(),
    )
}

#[derive(Clone)]
enum ChannelRailRow {
    NavGuide,
    NavEvents,
    NavBrowse,
    NavMembers,
    Category(usize),
    Channel(usize),
    VoiceMember { ch_idx: usize, mem_idx: usize },
    Thread(usize),
}

fn server_left_rail(s: &AppState, guild: &DiscordGuild, sc: f32, scale: f32) -> El {
    let gid_str = guild.id.clone();

    let tree_body = if let Some(chans) = s.discord.channels_by_guild.get(&guild.id) {
        let mut flat: Vec<ChannelRailRow> = Vec::new();
        if let Some(ref rows) = chans.rows {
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
            .px(LIST_ROW_PAD)
            .pt(HUB_TOP)
            .pb(LIST_ROW_PAD)
            .gap(CHANNEL_ROW_GAP)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                CHANNEL_ROW_H * sc + CHANNEL_ROW_GAP,
                move |s: &AppState, i| match flat_k.get(i) {
                    Some(ChannelRailRow::NavGuide) => Cow::Borrowed("dc-guild-guide"),
                    Some(ChannelRailRow::NavEvents) => Cow::Borrowed("dc-guild-events"),
                    Some(ChannelRailRow::NavBrowse) => Cow::Borrowed("dc-guild-browse"),
                    Some(ChannelRailRow::NavMembers) => Cow::Borrowed("dc-guild-members"),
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
                        Some(ChannelRailRow::NavGuide) => {
                            let active = !s.discord.admin.events_open
                                && s.discord.admin.active_server_page.as_deref()
                                    == Some(PAGE_GUIDE);
                            guild_nav_row(
                                "dc-guild-guide",
                                "Server Guide",
                                icon_bookmark(16.0, if active { FG } else { fg_secondary() }),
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
                                icon_sparkles(16.0, if active { FG } else { fg_secondary() }),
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
                                icon_grid(16.0, if active { FG } else { fg_secondary() }),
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
                                icon_users(16.0, if active { FG } else { fg_secondary() }),
                                active,
                                sc,
                            )
                            .on_press(|s: &mut AppState| s.open_discord_server_page(PAGE_MEMBERS))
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
                                .h(CATEGORY_H * sc)
                                .pl(LIST_ROW_PAD)
                                .pr(5.0)
                                .gap(4.0)
                                .items_end()
                                .radius(RADIUS_SMALL)
                                .hover(crate::discord_look::row_hover())
                                .press(pressed_fill())
                                .press_scale(ROW_PRESS_SCALE)
                                .hover_motion(MOTION_IN, MOTION_OUT)
                                .motion(MOTION_OUT)
                                .dc_focus(RADIUS_SMALL)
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
                                .child(
                                    text(ch.name.clone())
                                        .font(type_section())
                                        .color(fg_secondary())
                                        .h(CATEGORY_LABEL_H)
                                        .truncate(),
                                )
                                .child(row().h(CATEGORY_LABEL_H).center_y().child(if collapsed {
                                    icon_chevron_right(12.0, fg_tertiary())
                                } else {
                                    icon_chevron_down(12.0, fg_tertiary())
                                }))
                                .child(el().grow(1.0))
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
                                        .hover_motion(MOTION_IN, MOTION_OUT)
                                        .motion(MOTION_OUT)
                                        .dc_focus(RADIUS_SMALL)
                                        .center()
                                        .on_press(move |s: &mut AppState| {
                                            s.open_create_channel_dialog(
                                                &gid_add,
                                                Some(cid_add.clone()),
                                                false,
                                            );
                                        })
                                        .child(icon_plus(16.0, fg_tertiary()))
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
                                        type_detail()
                                    })
                                    .color(if t_active || th.unread {
                                        FG
                                    } else {
                                        fg_secondary()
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
        col()
            .w_full()
            .pt(HUB_TOP)
            .px(LIST_ROW_PAD)
            .pb(RAIL_BOTTOM_ROOM)
            .child(
                text("Loading channels…")
                    .font(type_detail())
                    .color(fg_secondary())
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
    let banner = guild
        .banner
        .as_deref()
        .and_then(|u| s.discord_remote_image_sized(u, 640.0, scale));
    let on_art = banner.is_some();

    let in_voice = guild_voice_count(s, guild);
    let online = s.discord.members_by_guild.get(&guild.id).map(|ml| {
        ml.items
            .iter()
            .flatten()
            .filter_map(|it| match it {
                DiscordMemberItem::Group { group, count }
                    if !group.eq_ignore_ascii_case("offline") =>
                {
                    Some((*count).max(0) as usize)
                }
                _ => None,
            })
            .sum::<usize>()
    });
    let mut meta_parts = Vec::new();
    if in_voice > 0 {
        meta_parts.push(format!("{in_voice} in voice"));
    }
    if let Some(n) = online.filter(|n| *n > 0) {
        meta_parts.push(format!("{n} online"));
    }
    let meta = meta_parts.join(" · ");

    let name_w = rune::text::measure(&guild.name, &[], type_panel_title(), None)
        .0
        .min(200.0);
    let name_btn = row()
        .key("dc-server-head")
        .role("button")
        .label(if meta.is_empty() {
            format!("{}, server menu", guild.name)
        } else {
            format!("{}, {meta}, server menu", guild.name)
        })
        .expanded(menu_open_on(s, "dc-server-head"))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .min_w(0.0)
        .h(32.0)
        .gap(6.0)
        .center_y()
        .radius(RADIUS_TAG)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .dc_focus(RADIUS_TAG)
        .hit()
        .press_on_down()
        .on_press(move |s: &mut AppState| {
            s.open_context_menu_at_element(srv_ctx_btn.clone(), "dc-server-head");
        })
        .on_secondary_press(move |s: &mut AppState, p, _| {
            s.open_context_menu(srv_ctx.clone(), p.x, p.y);
        })
        .child(guild_face(s, guild, 18.0, 4.5, scale))
        .child(
            row()
                .gap(4.0)
                .h(20.0)
                .min_w(0.0)
                .center_y()
                .child(
                    text(guild.name.clone())
                        .font(type_panel_title())
                        .color(FG)
                        .w(name_w)
                        .truncate(),
                )
                .child(
                    el().h(20.0)
                        .center_y()
                        .child(icon_chevron_down(14.0, fg_secondary())),
                ),
        );

    let invite = IconBtn::quiet(
        "dc-server-invite",
        format!("Invite people to {}", guild.name),
        icon_user_plus(16.0, FG),
    )
    .size_px(discord_look::ICON_BTN)
    .ground(Ground::from_media(on_art))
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
    });

    let head_row = row()
        .w_full()
        .h(32.0)
        .gap(CONTROL_GAP)
        .items_end()
        .child(name_btn)
        .child(el().grow(1.0))
        .child(invite);
    let head = match banner {
        Some(img) => el()
            .key("dc-server-banner")
            .w_full()
            .h(SERVER_BANNER_H * sc)
            .radius(RADIUS_COVER)
            .clip_rounded(RADIUS_COVER)
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(img.pixels(), SurfaceFit::Fill)
                    .surface_anchor_fraction(0.5, 0.35)
                    .inert(),
            )
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .linear_gradient(
                        std::f32::consts::PI,
                        [(0.2, BG.alpha(0.05)), (1.0, BG.alpha(0.70))],
                    )
                    .inert(),
            )
            .child(
                el().pin(Some(14.0), None, Some(12.0), Some(11.0))
                    .child(head_row),
            ),
        None => el()
            .w_full()
            .h(HEADER_H)
            .px(LIST_ROW_PAD)
            .pb(HEADER_H - 32.0 - LIST_ROW_PAD)
            .items_end()
            .child(head_row),
    };

    let body = col()
        .key("dc-server-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(page_scroll_fade())
        .child(tree_body)
        .exo_scroll_bar();
    list_column(head, body, s, sc, scale, "dc-server-rail")
}

pub(crate) fn real_activity(friend: &DiscordFriend) -> Option<&DiscordRich> {
    friend
        .rich
        .as_ref()
        .filter(|r| matches!(r.activity_type, 0..=2) && !r.name.trim().is_empty())
}

fn friend_game<'a>(s: &'a AppState, friend: &DiscordFriend) -> Option<&'a exo_rpc::Game> {
    let name = real_activity(friend)
        .filter(|r| r.activity_type != 2)
        .map(|r| r.name.as_str())?;
    let key = title_identity(name);
    if key.is_empty() {
        return None;
    }
    s.games.iter().find(|g| {
        title_identity(&g.title) == key
            || g.includes
                .iter()
                .any(|p| p.title.as_deref().is_some_and(|t| title_identity(t) == key))
    })
}

fn friend_art(s: &AppState, friend: &DiscordFriend, wide: bool, scale: f32) -> RemoteImageStatus {
    let extra = real_activity(friend).and_then(|r| r.image.as_deref());
    s.game_art_in(
        friend_game(s, friend),
        extra,
        wide,
        if wide { 640.0 } else { 64.0 },
        scale,
        s.current_cache_room(),
    )
}

fn friend_detail(friend: &DiscordFriend) -> String {
    if let Some(ref rich) = friend.rich {
        let parts: Vec<&str> = [rich.details.as_deref(), rich.state.as_deref()]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if !parts.is_empty() {
            return parts.join(" · ");
        }
    }
    activity_words(friend)
}

fn friend_line(friend: &DiscordFriend) -> String {
    if friend.kind == "incoming" {
        return "Incoming friend request".into();
    }
    if friend.kind == "outgoing" {
        return "Outgoing friend request".into();
    }
    if friend.status == "offline" {
        return status_label(&friend.status).into();
    }
    let words = activity_words(friend);
    match friend
        .activity_type
        .or(friend.rich.as_ref().map(|r| r.activity_type))
    {
        Some(0) if friend.activity.is_some() => format!("Playing {words}"),
        Some(2) if friend.activity.is_some() => format!("Listening to {words}"),
        Some(3) if friend.activity.is_some() => format!("Watching {words}"),
        Some(1) if friend.activity.is_some() => format!("Streaming {words}"),
        Some(5) if friend.activity.is_some() => format!("Competing in {words}"),
        _ => words,
    }
}

fn on_hover_bed(child: El) -> El {
    row().gap(FRIEND_ACTION_GAP).center_y().child(child)
}

fn friend_row(s: &AppState, friend: &DiscordFriend, sc: f32, scale: f32) -> El {
    let uid = friend.id.clone();
    let look = friend.look.as_ref();
    let is_friend = friend.kind == "friend";
    let offline = friend.status == "offline";

    let mut name_row = row().min_w(0.0).gap(6.0).center_y().child(cosmetics::name(
        text(friend.name.clone()).font(type_row_title()).truncate(),
        if offline { None } else { look },
        FG,
    ));
    if let Some(chip) = cosmetics::tag_chip(s, look, scale) {
        name_row = name_row.child(chip);
    }

    let mut sub = row().w_full().min_w(0.0).gap(6.0).center_y();
    if is_friend && !offline && friend.activity.is_some() {
        if let RemoteImageStatus::Loaded(img) = friend_art(s, friend, false, scale) {
            sub = sub.child(
                el().size(16.0, 16.0)
                    .radius(RADIUS_TAG * 0.67)
                    .clip_rounded(RADIUS_TAG * 0.67)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill),
            );
        } else if let Some(ic) = activity_icon(friend.activity_type, 16.0, fg_tertiary()) {
            sub = sub.child(ic);
        }
    }
    sub = sub.child(
        text(friend_line(friend))
            .font(type_detail())
            .color(fg_tertiary())
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
    );

    let row_label = format!("{}, {}", friend.name, friend_line(friend));
    let mut card = row()
        .key(format!("dc-friend-{}", friend.id))
        .role("group")
        .label(row_label.clone())
        .hit()
        .hover_group()
        .w_full()
        .min_w(0.0)
        .h(FRIEND_ROW_H * sc)
        .px(FRIEND_ROW_PAD)
        .gap(MEMBER_NAME_GAP)
        .center_y()
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .hover_motion(MOTION_IN, MOTION_OUT);

    if is_friend {
        let uid_open = uid.clone();
        let f_id_ctx = friend.id.clone();
        card = card.child(
            el().key(format!("dc-friend-open-{}", friend.id))
                .role("button")
                .label(row_label)
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(RADIUS_FIELD)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .hit()
                .press_on_down()
                .press(pressed_fill())
                .motion(MOTION_OUT)
                .dc_focus(RADIUS_FIELD)
                .on_press(move |s: &mut AppState| s.open_dm_with_friend(&uid_open))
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
                }),
        );
    }
    if !offline && let Some(plate) = cosmetics::backdrop(s, look, scale) {
        card = card.child(plate);
    }

    card = card
        .child(
            el().opacity(if offline { OFFLINE_ALPHA } else { 1.0 })
                .child(avatar_with_look(
                    s,
                    friend.avatar.as_deref(),
                    look,
                    &friend.name,
                    FRIEND_AVATAR,
                    FRIEND_AVATAR * 0.5,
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
                .opacity(if offline { OFFLINE_ALPHA } else { 1.0 })
                .child(name_row)
                .child(sub),
        );

    let pill = |key: String, label: &str, aria: String, icon: El| {
        Btn::quiet(key, label.to_string())
            .compact()
            .aria_label(aria)
            .icon(icon)
            .build()
            .hover_alone()
    };

    if is_friend {
        let uid_dm = uid.clone();
        let mut acts = row().gap(FRIEND_ACTION_GAP).center_y().child(
            IconBtn::quiet(
                format!("dc-fr-msg-{}", friend.id),
                format!("Message {}", friend.name),
                icon_chat(16.0, FG),
            )
            .size_px(FRIEND_ACTION)
            .on_press(move |s: &mut AppState| s.open_dm_with_friend(&uid_dm)),
        );
        let uid_more = friend.id.clone();
        let more_key = format!("dc-fr-more-{}", friend.id);
        acts = acts.child(
            IconBtn::quiet(
                more_key.clone(),
                format!("More for {}", friend.name),
                icon_more_horiz(16.0, FG),
            )
            .expanded(menu_open_on(s, &more_key))
            .size_px(FRIEND_ACTION)
            .build()
            .on_press(move |s: &mut AppState| {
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
            }),
        );
        card = card.child(on_hover_bed(acts));
    } else if friend.kind == "incoming" {
        let uid_acc = uid.clone();
        let uid_dec = uid.clone();
        card = card.child(
            row()
                .gap(CONTROL_GAP)
                .center_y()
                .child(
                    pill(
                        format!("dc-fr-acc-{}", friend.id),
                        "Accept",
                        format!("Accept friend request from {}", friend.name),
                        icon_check(16.0, FG),
                    )
                    .on_press(move |s: &mut AppState| s.accept_discord_friend(&uid_acc)),
                )
                .child(
                    pill(
                        format!("dc-fr-dec-{}", friend.id),
                        "Decline",
                        format!("Decline friend request from {}", friend.name),
                        icon_close(16.0, FG),
                    )
                    .on_press(move |s: &mut AppState| s.remove_discord_friend(&uid_dec)),
                ),
        );
    } else {
        let uid_can = uid.clone();
        card = card.child(
            pill(
                format!("dc-fr-can-{}", friend.id),
                "Cancel",
                format!("Cancel friend request to {}", friend.name),
                icon_close(16.0, FG),
            )
            .on_press(move |s: &mut AppState| s.remove_discord_friend(&uid_can)),
        );
    }

    col().w_full().min_w(0.0).child(card).child(
        el().w_full()
            .px(16.0)
            .a11y_hidden()
            .child(el().w_full().h(1.0).fill(discord_look::divider())),
    )
}

fn blocked_row(s: &AppState, person: &DiscordRestricted, sc: f32, scale: f32) -> El {
    let uid = person.id.clone();
    let handle = person
        .username
        .as_deref()
        .map(|u| format!("@{u}"))
        .unwrap_or_else(|| "Blocked".into());
    col()
        .w_full()
        .min_w(0.0)
        .child(
            row()
                .key(format!("dc-blocked-{}", person.id))
                .w_full()
                .min_w(0.0)
                .h(FRIEND_ROW_H * sc)
                .px(FRIEND_ROW_PAD)
                .gap(MEMBER_NAME_GAP)
                .center_y()
                .radius(RADIUS_SMALL)
                .hover(hover_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .child(avatar_box(
                    s,
                    person.avatar.as_deref(),
                    &person.name,
                    FRIEND_AVATAR,
                    FRIEND_AVATAR * 0.5,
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
                                .font(type_row_title())
                                .color(FG)
                                .truncate(),
                        )
                        .child(
                            text(handle)
                                .font(type_detail())
                                .color(fg_tertiary())
                                .truncate(),
                        ),
                )
                .child(
                    Btn::quiet(format!("dc-unblock-{}", person.id), "Unblock")
                        .compact()
                        .aria_label(format!("Unblock {}", person.name))
                        .on_press(move |s: &mut AppState| s.remove_discord_friend(&uid)),
                ),
        )
        .child(
            el().w_full()
                .px(16.0)
                .a11y_hidden()
                .child(el().w_full().h(1.0).fill(discord_look::divider())),
        )
}

fn friend_columns(_s: &AppState, _sc: f32) -> usize {
    1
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
        .growth(GrowthSpec::default())
        .virtual_rows(
            row_count,
            FRIEND_ROW_H * sc + 1.0,
            move |_s: &AppState, r| {
                let first = ids_k.get(r * cols).map(String::as_str).unwrap_or("empty");
                Cow::Owned(format!("{grid_key}-r{r}-{first}"))
            },
            move |s: &AppState, r| {
                let start = r * cols;
                let end = (start + cols).min(ids_b.len());
                let mut row_grid = el().w_full().equal_columns(cols).gaps(0.0, COLUMN_GAP);
                for id in &ids_b[start..end] {
                    if let Some(f) = s.discord.friends.iter().find(|f| f.id == *id) {
                        row_grid = row_grid.child(friend_row(s, f, sc, scale));
                    } else if let Some(p) = s.discord.blocked.iter().find(|b| b.id == *id) {
                        row_grid = row_grid.child(blocked_row(s, p, sc, scale));
                    }
                }
                row_grid
            },
        )
}

fn active_who(group: &[&DiscordFriend]) -> String {
    let friend = group[0];
    match group.len() - 1 {
        0 => friend.name.clone(),
        1 => format!("{} and {}", friend.name, group[1].name),
        n => format!("{} and {n} more", friend.name),
    }
}

#[allow(dead_code)]
fn active_action(friend: &DiscordFriend, ground: Ground) -> El {
    if can_listen_along(friend.rich.as_ref()) {
        let rich = friend.rich.clone();
        let who = crate::media_state::ListenAlongFriend {
            id: friend.id.clone(),
            name: friend.name.clone(),
            avatar: friend.avatar.clone(),
        };
        Btn::quiet(format!("dc-active-listen-{}", friend.id), "Listen along")
            .compact()
            .ground(ground)
            .aria_label(format!("Listen along with {}", friend.name))
            .build()
            .hover_alone()
            .on_press(move |s: &mut AppState| {
                if let Some(ref r) = rich {
                    s.start_listen_along(who.clone(), r.clone());
                }
            })
    } else {
        let uid_msg = friend.id.clone();
        Btn::quiet(format!("dc-active-msg-{}", friend.id), "Message")
            .compact()
            .ground(ground)
            .aria_label(format!("Message {}", friend.name))
            .build()
            .hover_alone()
            .on_press(move |s: &mut AppState| s.open_dm_with_friend(&uid_msg))
    }
}

fn active_faces(s: &AppState, group: &[&DiscordFriend], scale: f32) -> El {
    let mut faces = row().center_y();
    for (i, f) in group.iter().take(3).enumerate() {
        let face = avatar_with_look(
            s,
            f.avatar.as_deref(),
            None,
            &f.name,
            DM_AVATAR,
            DM_AVATAR * 0.5,
            (i == 0).then_some(f.status.as_str()),
            false,
            BG,
            scale,
        );
        faces = faces.child(if i == 0 {
            face
        } else {
            el().ml(ACTIVE_STACK_GAP).child(face)
        });
    }
    faces
}

fn active_press(friend: &DiscordFriend, label: String, radius: f32) -> El {
    let uid = friend.id.clone();
    el().key(format!("dc-active-{}", friend.id))
        .role("button")
        .label(label)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .dc_focus(radius)
        .on_press(move |s: &mut AppState| s.open_dm_with_friend(&uid))
}

fn active_tile(
    s: &AppState,
    group: &[&DiscordFriend],
    art: Option<rune::Image>,
    h: f32,
    scale: f32,
) -> El {
    let friend = group[0];
    let who = active_who(group);
    let title = real_activity(friend)
        .map(|r| r.name.clone())
        .unwrap_or_default();
    let detail = friend_detail(friend);
    let detail = (!detail.is_empty() && detail != title).then_some(detail);
    let faces = row()
        .pin(
            Some(ACTIVE_CARD_PAD),
            Some(14.0),
            Some(ACTIVE_CARD_PAD),
            None,
        )
        .gap(11.0)
        .center_y()
        .inert()
        .child(active_faces(s, group, scale))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(who.clone())
                        .font(type_row_title())
                        .color(FG)
                        .truncate(),
                )
                .child(
                    text(friend_line(friend))
                        .font(type_detail())
                        .color(fg_secondary())
                        .truncate(),
                ),
        );
    let mut bottom = row()
        .pin(
            Some(ACTIVE_CARD_PAD),
            Some(ACTIVE_BOTTOM_TOP),
            Some(ACTIVE_CARD_PAD),
            Some(12.0),
        )
        .gap(11.0)
        .center_y()
        .inert();
    if let Some(img) = art {
        bottom = bottom.child(
            el().key(format!("dc-active-art-{}", friend.id))
                .size(ACTIVE_ART, ACTIVE_ART)
                .radius(RADIUS_TAG)
                .clip_rounded(RADIUS_TAG)
                .pixels_fit(img.pixels(), SurfaceFit::Fill)
                .inert(),
        );
    }
    bottom = bottom.child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(title)
                    .key(format!("dc-active-title-{}", friend.id))
                    .font(type_row_title())
                    .color(FG)
                    .truncate(),
            )
            .children(detail.map(|line| {
                text(line)
                    .key(format!("dc-active-detail-{}", friend.id))
                    .font(type_detail())
                    .color(fg_tertiary())
                    .truncate()
            })),
    );
    el().key(format!("dc-active-{}-tile", friend.id))
        .role("group")
        .label(who.clone())
        .w_full()
        .min_w(0.0)
        .h(h)
        .radius(RADIUS_SMALL)
        .clip_rounded(RADIUS_SMALL)
        .fill(discord_look::popout())
        .hit()
        .hover_group()
        .hover(hover_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .child(active_press(
            friend,
            format!("{who}, {}", friend_line(friend)),
            RADIUS_SMALL,
        ))
        .child(faces)
        .child(bottom)
}

fn compact_active_tile(_s: &AppState, group: &[&DiscordFriend], _sc: f32, scale: f32) -> El {
    let friend = group[0];
    let who = active_who(group);
    let title = real_activity(friend)
        .map(|r| r.name.clone())
        .unwrap_or_default();
    let detail = friend_detail(friend);
    let detail = (!detail.is_empty() && detail != title).then_some(detail);
    el().key(format!("dc-active-{}-tile", friend.id))
        .role("group")
        .label(who.clone())
        .w_full()
        .min_w(0.0)
        .h(ACTIVE_CARD_H)
        .radius(RADIUS_SMALL)
        .fill(discord_look::popout())
        .hit()
        .hover_group()
        .hover(hover_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .child(active_press(
            friend,
            format!("{who}, {}", friend_line(friend)),
            RADIUS_SMALL,
        ))
        .child(
            row()
                .pin(
                    Some(ACTIVE_CARD_PAD),
                    Some(14.0),
                    Some(ACTIVE_CARD_PAD),
                    None,
                )
                .gap(11.0)
                .center_y()
                .inert()
                .child(active_faces(_s, group, scale))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(who).font(type_row_title()).color(FG).truncate())
                        .child(
                            text(friend_line(friend))
                                .font(type_detail())
                                .color(fg_secondary())
                                .truncate(),
                        ),
                ),
        )
        .children((!title.is_empty()).then(|| {
            col()
                .pin(
                    Some(ACTIVE_CARD_PAD),
                    Some(ACTIVE_BOTTOM_TOP),
                    Some(ACTIVE_CARD_PAD),
                    Some(12.0),
                )
                .gap(2.0)
                .inert()
                .child(
                    text(title)
                        .key(format!("dc-active-title-{}", friend.id))
                        .font(type_row_title())
                        .color(FG)
                        .truncate(),
                )
                .children(detail.map(|line| {
                    text(line)
                        .key(format!("dc-active-detail-{}", friend.id))
                        .font(type_detail())
                        .color(fg_tertiary())
                        .truncate()
                }))
        }))
}

fn active_now_column(s: &AppState, scale: f32) -> El {
    let q = s.discord.search_query.text.trim().to_lowercase();
    let active: Vec<&DiscordFriend> = s
        .discord
        .friends
        .iter()
        .filter(|f| f.kind == "friend" && f.status != "offline")
        .filter(|f| real_activity(f).is_some())
        .filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q))
        .collect();
    let activity_key =
        |f: &DiscordFriend| title_identity(real_activity(f).map(|r| r.name.as_str()).unwrap_or(""));
    let mut groups: Vec<Vec<&DiscordFriend>> = Vec::new();
    for f in &active {
        let key = activity_key(f);
        match groups.iter_mut().find(|g| activity_key(g[0]) == key) {
            Some(g) if !key.is_empty() => g.push(f),
            _ => groups.push(vec![f]),
        }
    }
    let mut cards: Vec<El> = Vec::new();
    for g in &groups {
        match friend_art(s, g[0], true, scale) {
            RemoteImageStatus::Loaded(img) => {
                cards.push(active_tile(s, g, Some(img), ACTIVE_CARD_H, scale))
            }
            _ => cards.push(compact_active_tile(s, g, 1.0, scale)),
        }
    }
    let mut body = col().w_full().gap(8.0);
    if cards.is_empty() {
        body = body.child(
            text("It's quiet for now...")
                .font(type_body())
                .color(fg_tertiary())
                .py(12.0),
        );
    } else {
        for c in cards {
            body = body.child(c);
        }
    }
    col()
        .key("dc-active-now")
        .role("complementary")
        .label("Active now")
        .w(ACTIVE_NOW_W)
        .h_full()
        .child(
            row().w_full().pl(17.0).pr(16.0).pt(14.0).pb(12.0).child(
                text("Active now")
                    .key("dc-active-now-title")
                    .role("heading")
                    .font(type_title().lh(22.0))
                    .color(FG)
                    .grow(1.0)
                    .min_w(0.0),
            ),
        )
        .child(
            col()
                .key("dc-active-now-scroll")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(body.px(16.0).pb(PAGE_BOTTOM)),
        )
}

fn friends_section(key: &'static str, title: String, aside: Option<String>) -> El {
    row()
        .key(format!("{key}-row"))
        .w_full()
        .pt(25.0)
        .pb(17.0)
        .px(10.0)
        .justify_between()
        .center_y()
        .child(
            text(title)
                .key(key)
                .font(TextStyle {
                    weight: 600.0,
                    line_height: 17.0,
                    ..type_detail()
                })
                .color(fg_secondary()),
        )
        .children(aside.map(|a| {
            text(a)
                .font(TextStyle {
                    weight: 500.0,
                    ..type_section()
                })
                .color(fg_tertiary())
        }))
}

const ADD_FRIEND_PAD: f32 = 30.0;
const ADD_FRIEND_FIELD_H: f32 = 56.0;

fn add_friend_view(s: &AppState) -> El {
    col()
        .key("dc-add-friend-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(page_scroll_fade())
        .child(
            col()
                .w_full()
                .px(ADD_FRIEND_PAD)
                .pt(28.0)
                .pb(PAGE_BOTTOM)
                .gap(10.0)
                .child(text("Add Friend").font(type_title()).color(FG))
                .child(
                    text("You can add friends with their Discord username.")
                        .font(type_body())
                        .color(fg_secondary()),
                )
                .child(
                    row()
                        .w_full()
                        .h(ADD_FRIEND_FIELD_H)
                        .pl(16.0)
                        .pr(10.0)
                        .gap(10.0)
                        .center_y()
                        .radius(RADIUS_SMALL)
                        .fill(discord_look::field())
                        .child(
                            text_input(&s.discord.add_friend_input, type_body())
                                .key("dc-add-friend-input")
                                .label("Enter a username")
                                .grow(1.0)
                                .min_w(0.0)
                                .single_line()
                                .color(FG)
                                .placeholder_when_idle(
                                    &s.discord.add_friend_input,
                                    "Enter a username",
                                    fg_tertiary(),
                                )
                                .on_edit(edit_access(|s: &mut AppState| {
                                    &mut s.discord.add_friend_input
                                }))
                                .on_input_key(|s: &mut AppState, ev, tx| {
                                    if ev.key == Key::Escape {
                                        s.discord.friends_tab = DiscordFriendsTab::Online;
                                        tx.focus_when_shown("dc-add-friend-toggle", true);
                                        return true;
                                    }
                                    false
                                })
                                .on_submit(|s: &mut AppState, _| s.submit_add_discord_friend()),
                        )
                        .child(
                            primary_button("dc-add-friend-submit", "Send Friend Request", None)
                                .on_press(|s: &mut AppState| s.submit_add_discord_friend()),
                        ),
                ),
        )
        .exo_page_scroll_bar()
}

fn friends_panel(s: &AppState, sc: f32, scale: f32) -> (El, El) {
    let tab = s.discord.friends_tab;
    let q = s.discord.search_query.text.trim().to_lowercase();
    let matches_name = |name: &str, username: Option<&str>| {
        q.is_empty()
            || name.to_lowercase().contains(&q)
            || username.is_some_and(|u| u.to_lowercase().contains(&q))
    };
    let friends: Vec<&DiscordFriend> = s
        .discord
        .friends
        .iter()
        .filter(|f| f.kind == "friend")
        .collect();
    let online_n = friends.iter().filter(|f| f.status != "offline").count();
    let pending_n = s
        .discord
        .friends
        .iter()
        .filter(|f| f.kind != "friend")
        .count();
    let blocked_n = s.discord.blocked.len();

    let tab_pill = |key: &'static str, words: &'static str, on: bool, target: DiscordFriendsTab| {
        row()
            .key(key)
            .role("tab")
            .label(words)
            .checked(on)
            .h(FRIENDS_TAB_H)
            .px(FRIENDS_TAB_PAD)
            .center_y()
            .radius(RADIUS_SMALL)
            .fill(if on {
                discord_look::row_selected()
            } else {
                TRANSPARENT
            })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .dc_focus(RADIUS_SMALL)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .hit()
            .press_on_down()
            .child(
                text(words)
                    .font(TextStyle {
                        weight: 500.0,
                        ..type_control()
                    })
                    .color(if on { FG } else { fg_secondary() }),
            )
            .on_press(move |s: &mut AppState| s.discord.friends_tab = target)
    };

    let mut tabs = row()
        .key("dc-friends-tabs")
        .gap(FRIENDS_TAB_GAP)
        .center_y()
        .child(tab_pill(
            "dc-friends-tab-online",
            "Online",
            tab == DiscordFriendsTab::Online,
            DiscordFriendsTab::Online,
        ))
        .child(tab_pill(
            "dc-friends-tab-all",
            "All",
            tab == DiscordFriendsTab::All,
            DiscordFriendsTab::All,
        ));
    if pending_n > 0 || tab == DiscordFriendsTab::Pending {
        tabs = tabs.child(tab_pill(
            "dc-friends-tab-pending",
            "Pending",
            tab == DiscordFriendsTab::Pending,
            DiscordFriendsTab::Pending,
        ));
    }
    if blocked_n > 0 || tab == DiscordFriendsTab::Blocked {
        tabs = tabs.child(tab_pill(
            "dc-friends-tab-blocked",
            "Blocked",
            tab == DiscordFriendsTab::Blocked,
            DiscordFriendsTab::Blocked,
        ));
    }
    let on_add = tab == DiscordFriendsTab::AddFriend;
    tabs = tabs.child(
        row()
            .key("dc-add-friend-toggle")
            .role("tab")
            .label("Add Friend")
            .checked(on_add)
            .h(FRIENDS_TAB_H)
            .px(FRIENDS_TAB_PAD)
            .center_y()
            .radius(RADIUS_SMALL)
            .fill(if on_add {
                discord_look::row_selected()
            } else {
                TRANSPARENT
            })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .dc_focus(RADIUS_SMALL)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .hit()
            .press_on_down()
            .child(
                text("Add Friend")
                    .font(TextStyle {
                        weight: 500.0,
                        ..type_control()
                    })
                    .color(FG),
            )
            .on_press_tx(|s: &mut AppState, tx| {
                s.discord.friends_tab = DiscordFriendsTab::AddFriend;
                tx.focus_when_shown("dc-add-friend-input", false);
            }),
    );

    let new_group = IconBtn::quiet(
        "dc-new-group-dm",
        "New Group DM",
        icon_users(20.0, fg_secondary()),
    )
    .size_px(discord_look::ICON_BTN)
    .build();

    let head_row = row()
        .key("dc-friends-head")
        .w_full()
        .h(FRIENDS_HEAD_H - 1.0)
        .pl(FRIENDS_PAD)
        .pr(8.0)
        .gap(24.0)
        .center_y()
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(icon_users(16.0, fg_secondary()))
                .child(
                    text("Friends")
                        .key("dc-friends-title")
                        .role("heading")
                        .font(type_panel_title().lh(18.0))
                        .color(FG),
                ),
        )
        .child(tabs)
        .child(el().grow(1.0))
        .child(new_group);
    let header = col().w_full().h(FRIENDS_HEAD_H).child(head_row).child(
        el().w_full()
            .h(1.0)
            .fill(discord_look::divider())
            .a11y_hidden(),
    );

    if tab == DiscordFriendsTab::AddFriend {
        return (
            header,
            col()
                .key("dc-friends-panel")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .on_layout_tx(|s: &mut AppState, r, tx| {
                    if (s.discord.main_width - r[2]).abs() > 0.5 {
                        s.discord.main_width = r[2];
                    } else {
                        tx.live_only();
                    }
                })
                .child(add_friend_view(s)),
        );
    }

    let has_query = !s.discord.search_query.text.trim().is_empty();
    let mut search = row()
        .key("dc-friends-search-field")
        .w_full()
        .h(FRIENDS_SEARCH_H)
        .pl(14.0)
        .pr(6.0)
        .gap(9.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .hit()
        .cursor(Cursor::Text)
        .child(icon_search(16.0, fg_tertiary()))
        .child(
            text_input(&s.discord.search_query, type_control())
                .key("dc-friends-search")
                .label("Search")
                .grow(1.0)
                .min_w(0.0)
                .single_line()
                .color(FG)
                .placeholder_when_idle(&s.discord.search_query, "Search", fg_tertiary())
                .on_edit(edit_access(|s: &mut AppState| &mut s.discord.search_query)),
        );
    if has_query {
        search = search.child(
            IconBtn::quiet(
                "dc-friends-search-clear",
                "Clear search",
                icon_close(16.0, fg_tertiary()),
            )
            .size_px(26.0)
            .on_press(|s: &mut AppState| {
                s.discord.search_query.text.clear();
                s.discord.search_query.sync_invariants();
            }),
        );
    }

    let listed: Vec<&DiscordFriend> = friends
        .iter()
        .copied()
        .filter(|f| matches_name(&f.name, f.username.as_deref()))
        .filter(|f| match tab {
            DiscordFriendsTab::All => true,
            _ => f.status != "offline",
        })
        .collect();
    let (key, label, ids): (&'static str, String, Vec<String>) = match tab {
        DiscordFriendsTab::Online => (
            "dc-friends-sec-rest",
            format!("Online — {online_n}"),
            listed.iter().map(|f| f.id.clone()).collect(),
        ),
        DiscordFriendsTab::All => (
            "dc-friends-sec-rest",
            format!("All friends — {}", friends.len()),
            listed.iter().map(|f| f.id.clone()).collect(),
        ),
        DiscordFriendsTab::Pending => {
            let ids: Vec<String> = s
                .discord
                .friends
                .iter()
                .filter(|f| f.kind != "friend" && matches_name(&f.name, f.username.as_deref()))
                .map(|f| f.id.clone())
                .collect();
            (
                "dc-friends-sec-rest",
                format!("Pending — {}", ids.len()),
                ids,
            )
        }
        DiscordFriendsTab::Blocked => {
            let ids: Vec<String> = s
                .discord
                .blocked
                .iter()
                .filter(|b| matches_name(&b.name, b.username.as_deref()))
                .map(|b| b.id.clone())
                .collect();
            (
                "dc-friends-sec-rest",
                format!("Blocked - {}", ids.len()),
                ids,
            )
        }
        DiscordFriendsTab::AddFriend => ("dc-friends-sec-rest", String::new(), Vec::new()),
    };

    let empty_words = if !q.is_empty() {
        "No match by that name."
    } else if tab == DiscordFriendsTab::Online {
        "Nobody is online right now."
    } else {
        "Nobody here yet."
    };
    let mut pane = col()
        .key(format!("dc-friends-pane-{}", tab.key()))
        .w_full()
        .min_w(0.0)
        .transition(
            Transition::offset(0.0, 8.0)
                .combined(Transition::opacity())
                .springs(SpringPair::new(MOTION_IN, MOTION_OUT)),
        )
        .child(friends_section(key, label, None));
    if ids.is_empty() {
        pane = pane.child(
            text(empty_words.to_string())
                .font(type_body())
                .color(fg_tertiary())
                .px(10.0)
                .py(8.0),
        );
    } else {
        pane = pane.child(virtual_friend_grid(
            "dc-friends-grid-rest",
            ids,
            friend_columns(s, sc),
            sc,
            scale,
        ));
    }

    let body = col()
        .key("dc-friends-panel")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .on_layout_tx(|s: &mut AppState, r, tx| {
            if (s.discord.main_width - r[2]).abs() > 0.5 {
                s.discord.main_width = r[2];
            } else {
                tx.live_only();
            }
        })
        .child(
            col()
                .w_full()
                .px(FRIENDS_PAD)
                .pt(FRIENDS_SEARCH_TOP)
                .child(search),
        )
        .child(
            col()
                .key("dc-friends-scroll")
                .grow(1.0)
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(page_scroll_fade())
                .child(
                    pane.pl(FRIENDS_PAD - FRIEND_ROW_PAD)
                        .pr(FRIENDS_PAD + 2.0)
                        .pb(PAGE_BOTTOM),
                )
                .exo_page_scroll_bar(),
        );
    (header, body)
}

fn main_width_tracker(node: El) -> El {
    node.on_layout_tx(|s: &mut AppState, r, tx| {
        if (s.discord.main_width - r[2]).abs() > 0.5 {
            s.discord.main_width = r[2];
        } else {
            tx.live_only();
        }
    })
}

fn stage_head(title: El, middle: El, tools: El) -> El {
    col()
        .key("dc-stage-head")
        .w_full()
        .h(discord_look::HEADER_H)
        .child(
            row()
                .w_full()
                .h(discord_look::HEADER_H - 1.0)
                .pl(discord_chat::CHAT_PAD_L)
                .pr(discord_chat::CHAT_PAD_R)
                .gap(14.0)
                .center_y()
                .child(title)
                .child(middle.min_w(0.0))
                .child(el().grow(1.0))
                .child(tools),
        )
        .child(
            el().w_full()
                .h(1.0)
                .fill(discord_look::divider())
                .a11y_hidden(),
        )
}

fn channel_topic_fits(s: &AppState, name: &str, topic: &str) -> bool {
    let main = s.discord.main_width;
    if main <= 1.0 {
        return true;
    }
    let measure = |t: &str, font: TextStyle| rune::text::measure(t, &[], font, None).0;
    let title_w = 30.0 + measure(name, type_page_title()).min(STAGE_TITLE_MAX_W);
    let pinned_w = exo_kit::CONTROL_H;
    let search_w = if main < NARROW_HEAD_W {
        exo_kit::CONTROL_H
    } else {
        discord_chat::HEADER_SEARCH_W
    };
    let room = main
        - discord_chat::CHAT_PAD_L
        - discord_chat::CHAT_PAD_R
        - title_w
        - pinned_w
        - search_w
        - CONTROL_GAP
        - 2.0 * 14.0
        - 8.0;
    let sample: String = topic.chars().take(12).collect();
    room >= measure(&sample, type_control())
}

fn dm_head_room(s: &AppState) -> bool {
    s.discord.main_width <= 1.0 || s.discord.main_width >= NARROW_HEAD_W
}

fn stage_empty(key: &'static str, words: &'static str) -> El {
    col()
        .key(key)
        .grow(1.0)
        .h_full()
        .center()
        .child(text(words).font(type_section()).color(fg_secondary()))
}

fn channel_or_dm_stage(s: &AppState, sc: f32, scale: f32) -> (El, El) {
    let _ = sc;
    match s.discord.place {
        DiscordPlace::Messages => {
            let Some(dm) = s.discord.active_dm() else {
                return (
                    el(),
                    stage_empty("dc-dm-stage-empty", "Select a conversation"),
                );
            };
            let dm_id = dm.id.clone();
            let in_call = s.discord.voice.channel_id.as_deref() == Some(dm.id.as_str())
                && s.discord.voice.state != "off";
            let subtitle = dm.group.then(|| {
                let count = dm.members.as_ref().map(|m| m.len() + 1).unwrap_or(2);
                format!("{count} {}", if count == 1 { "member" } else { "members" })
            });
            let title =
                row()
                    .gap(8.0)
                    .center_y()
                    .child(avatar_with_look(
                        s,
                        dm.avatar.as_deref(),
                        dm.look.as_ref(),
                        &dm.name,
                        DM_HEAD_AVATAR,
                        DM_HEAD_AVATAR * 0.5,
                        if dm.group { None } else { dm.status.as_deref() },
                        false,
                        BG,
                        scale,
                    ))
                    .child(
                        col()
                            .min_w(0.0)
                            .max_w(STAGE_TITLE_MAX_W)
                            .child(
                                text(dm.name.clone())
                                    .key("dc-dm-title")
                                    .role("heading")
                                    .font(type_panel_title())
                                    .color(FG)
                                    .truncate(),
                            )
                            .children(dm_head_room(s).then_some(subtitle).flatten().map(
                                |subtitle| {
                                    text(subtitle)
                                        .key("dc-dm-activity")
                                        .font(type_detail())
                                        .color(fg_secondary())
                                        .truncate()
                                },
                            )),
                    );
            let middle = el();
            let dm_id_vid = dm.id.clone();
            let call = if in_call {
                IconBtn::plain("dc-dm-leave", "Leave call", icon_phone_off(16.0, bad()))
                    .size_px(discord_look::ICON_BTN)
                    .on_press(|s: &mut AppState| s.leave_discord_voice())
            } else {
                IconBtn::plain("dc-dm-call", "Start voice call", icon_phone(16.0, FG))
                    .size_px(discord_look::ICON_BTN)
                    .on_press(move |s: &mut AppState| s.join_discord_voice(None, &dm_id))
            };
            let video = IconBtn::plain(
                "dc-dm-video",
                "Start video call",
                exo_kit::icon_video(16.0, FG),
            )
            .size_px(discord_look::ICON_BTN)
            .disabled(in_call)
            .on_press(move |s: &mut AppState| s.join_discord_voice(None, &dm_id_vid));
            let tools = row()
                .gap(CONTROL_GAP)
                .center_y()
                .child(call)
                .child(video)
                .child(discord_chat::header_tools(s, "Search"));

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

            (
                stage_head(title, middle, tools),
                main_width_tracker(col().key("dc-dm-stage").grow(1.0).min_w(0.0).h_full())
                    .child(chat_body),
            )
        }
        DiscordPlace::Servers => {
            if let Some(ref page_id) = s.discord.admin.active_server_page
                && let Some(ref gid) = s.discord.active_guild_id
            {
                let chans = s.discord.channels_by_guild.get(gid);
                return (
                    el(),
                    discord_admin::server_page_view(s, gid, chans, page_id, scale),
                );
            }
            let Some(ch) = s.discord.active_channel() else {
                return (
                    el(),
                    stage_empty("dc-channel-stage-empty", "Pick a channel"),
                );
            };
            let gid = s.discord.active_guild_id.clone();
            if ch.kind == "forum" || matches!(ch.channel_type, 15 | 16) {
                return (el(), discord_admin::forum_view(s, ch, scale));
            }
            let is_voice = matches!(ch.kind.as_str(), "voice" | "stage");
            if is_voice {
                return (
                    el(),
                    discord_voice::voice_stage_view(s, gid.as_deref(), ch, scale),
                );
            }

            let guild_name = s
                .discord
                .active_guild()
                .map(|g| g.name.clone())
                .unwrap_or_default();
            let raw_topic = ch
                .topic
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty() && channel_topic_fits(s, &ch.name, t));
            let raw_status = ch
                .status
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty() && channel_topic_fits(s, &ch.name, t));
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
                    .min_w(0.0)
                    .px(4.0)
                    .py(3.0)
                    .mt(6.0)
                    .radius(RADIUS_TAG)
                    .clip_rounded(RADIUS_TAG)
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .focusable(true)
                    .dc_focus(RADIUS_TAG)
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
                        text(single_line)
                            .font(TextStyle {
                                weight: 400.0,
                                ..type_control()
                            })
                            .color(fg_tertiary())
                            .w_full()
                            .min_w(0.0)
                            .truncate(),
                    )
            } else if let Some(st) = raw_status {
                let single_line = st.split_whitespace().collect::<Vec<_>>().join(" ");
                text(single_line)
                    .font(TextStyle {
                        weight: 400.0,
                        ..type_control()
                    })
                    .color(fg_tertiary())
                    .mt(6.0)
                    .truncate()
                    .help_when_truncated(st.to_string())
            } else {
                el()
            };
            let title = row()
                .pl(discord_look::HEADER_TITLE_INSET - discord_chat::CHAT_PAD_L)
                .gap(8.0)
                .center_y()
                .child(icon_hash(16.0, fg_tertiary()))
                .child(
                    text(ch.name.clone())
                        .key("dc-channel-title")
                        .role("heading")
                        .font(type_panel_title().lh(24.0))
                        .color(FG)
                        .max_w(STAGE_TITLE_MAX_W)
                        .truncate(),
                );
            let search_label = if guild_name.is_empty() {
                "Search".to_string()
            } else {
                format!("Search {guild_name}")
            };
            let mut header = col().key("dc-channel-header").w_full().child(stage_head(
                title,
                topic_el,
                discord_chat::header_tools(s, &search_label),
            ));
            if topic_expanded && let Some(full_topic) = raw_topic {
                header = header.child(
                    row()
                        .key("dc-channel-topic-expanded")
                        .w_full()
                        .pl(discord_chat::CHAT_PAD_L)
                        .pr(discord_chat::CHAT_PAD_R)
                        .pt(8.0)
                        .pb(10.0)
                        .gap(8.0)
                        .child(
                            text(full_topic.to_string())
                                .font(type_body())
                                .color(fg_secondary())
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap(),
                        )
                        .child(
                            IconBtn::plain(
                                "dc-channel-topic-close",
                                "Collapse channel topic",
                                icon_close(16.0, fg_secondary()),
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
            (
                header,
                main_width_tracker(col().key("dc-channel-stage").grow(1.0).min_w(0.0).h_full())
                    .child(stage_pane),
            )
        }
        DiscordPlace::Home => (el(), el()),
    }
}

fn member_skeleton_row(sc: f32) -> El {
    row()
        .w(MEMBERS_W - 2.0 * MEMBER_PAD)
        .self_center()
        .h(44.0 * sc)
        .px(8.0)
        .gap(10.0)
        .center_y()
        .child(el().size(32.0, 32.0).radius(16.0).fill(placeholder_fill()))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .child(
                    el().w(120.0)
                        .h(10.0)
                        .radius(RADIUS_SMALL)
                        .fill(placeholder_fill()),
                )
                .child(
                    el().w(76.0)
                        .h(8.0)
                        .radius(RADIUS_SMALL)
                        .fill(placeholder_fill()),
                ),
        )
}

fn game_art_by_name(s: &AppState, name: &str, wide: bool, scale: f32) -> Option<rune::Image> {
    let key = title_identity(name);
    if key.is_empty() {
        return None;
    }
    let game = s.games.iter().find(|g| {
        title_identity(&g.title) == key
            || g.includes
                .iter()
                .any(|p| p.title.as_deref().is_some_and(|t| title_identity(t) == key))
    })?;
    let mut urls: Vec<String> = Vec::new();
    if wide {
        urls.extend(game.hero_url.clone());
        urls.extend(game.steam_hero_url());
    }
    urls.extend(game.cover_url.clone());
    urls.extend(game.steam_portrait_url());
    let dim = if wide { 640.0 } else { 64.0 };
    urls.iter()
        .find_map(|u| s.remote_image_sized(u, dim, scale))
}

fn member_row(s: &AppState, gid: &str, m: &exo_rpc::DiscordMember, sc: f32, scale: f32) -> El {
    let offline = m.status == "offline";
    let uid = m.id.clone();
    let uid_ctx = m.id.clone();
    let gid_open = gid.to_string();
    let gid_ctx = gid.to_string();
    let role_hex = m
        .color
        .as_deref()
        .or_else(|| member_role_hex(s, gid, &m.id));
    let role_style = s.discord.settings_ext.role_style.as_str();
    let name_color = if offline {
        fg_secondary()
    } else if role_style == "username" {
        role_ink(role_hex).unwrap_or(FG)
    } else {
        FG
    };
    let mut name_row = row().gap(5.0).center_y().min_w(0.0);
    if role_style == "dot"
        && let Some(hx) = role_hex
    {
        name_row = name_row.child(
            el().size(8.0, 8.0)
                .radius(RADIUS_PILL)
                .fill(role_ink(Some(hx)).unwrap_or(FG)),
        );
    }
    name_row = name_row.child(cosmetics::name(
        text(m.name.clone()).font(type_row_title()).truncate(),
        (!offline).then_some(m.look.as_deref()).flatten(),
        name_color,
    ));
    if m.bot {
        name_row =
            name_row.child(cosmetics::app_tag(m.verified).key(format!("dc-mem-app-{}", m.id)));
    }
    if let Some(chip) = cosmetics::tag_chip(s, m.look.as_deref(), scale) {
        name_row = name_row.child(chip.key(format!("dc-mem-tag-{}", m.id)));
    }

    let mut sub = row().gap(6.0).center_y().min_w(0.0);
    let mut sub_words = None;
    if let Some(ref vc) = m.in_voice {
        let vc_name = s
            .discord
            .channels_by_guild
            .get(gid)
            .and_then(|c| c.channels.iter().find(|ch| ch.id == *vc))
            .map(|ch| ch.name.clone());
        sub = sub.child(icon_volume(16.0, fg_tertiary()));
        sub_words = Some(match vc_name {
            Some(n) => format!("In {n}"),
            None => "In voice".to_string(),
        });
    } else if let Some(ref act) = m.activity
        && !offline
    {
        if let Some(img) = game_art_by_name(s, act, false, scale) {
            sub = sub.child(
                el().size(14.0, 14.0)
                    .radius(4.0)
                    .clip_rounded(4.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fill),
            );
        }
        sub_words = Some(act.clone());
    }
    let label = match sub_words {
        Some(ref w) => format!("{}, {w}", m.name),
        None => m.name.clone(),
    };
    let has_sub = sub_words.is_some();
    if let Some(w) = sub_words {
        sub = sub.child(
            text(w)
                .font(type_detail())
                .color(fg_tertiary())
                .min_w(0.0)
                .truncate(),
        );
    }

    apply_sidebar_row(
        row()
            .key(format!("dc-mem-{}", m.id))
            .role("button")
            .label(label)
            .w(MEMBERS_W - 2.0 * MEMBER_PAD)
            .self_center()
            .h(MEMBER_ROW_H * sc)
            .px(MEMBER_PAD)
            .gap(MEMBER_NAME_GAP)
            .center_y(),
        false,
    )
    .on_press(move |s: &mut AppState| {
        let found = s.discord.members_by_guild.get(&gid_open).and_then(|l| {
            l.items.iter().flatten().find_map(|it| match it {
                DiscordMemberItem::Member(mm) if mm.id == uid => {
                    Some((mm.name.clone(), mm.avatar.clone()))
                }
                _ => None,
            })
        });
        if let Some((name, av)) = found {
            s.open_user_profile_dialog(crate::discord_chat_state::ProfileOpenRequest {
                user_id: &uid,
                guild_id: Some(&gid_open),
                fallback_name: &name,
                fallback_username: "",
                fallback_avatar: av.as_deref(),
                full: false,
                tab: crate::discord_chat_state::ProfileTab::About,
            });
        }
    })
    .on_secondary_press(move |s: &mut AppState, pos, _| {
        let found = s.discord.members_by_guild.get(&gid_ctx).and_then(|l| {
            l.items.iter().flatten().find_map(|it| match it {
                DiscordMemberItem::Member(mm) if mm.id == uid_ctx => {
                    Some((mm.name.clone(), mm.in_voice.is_some()))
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
    .children(
        cosmetics::backdrop(s, m.look.as_deref(), scale)
            .map(|plate| plate.key(format!("dc-mem-plate-{}", m.id))),
    )
    .child(
        row()
            .grow(1.0)
            .min_w(0.0)
            .gap(MEMBER_NAME_GAP)
            .center_y()
            .opacity(if offline { OFFLINE_ALPHA } else { 1.0 })
            .child(avatar_with_look(
                s,
                m.avatar.as_deref(),
                m.look.as_deref(),
                &m.name,
                MEMBER_AVATAR,
                MEMBER_AVATAR * 0.5,
                (!offline).then_some(m.status.as_str()),
                s.discord.speaking.contains(&m.id),
                BG,
                scale,
            ))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(name_row)
                    .children(has_sub.then_some(sub)),
            ),
    )
}

pub(crate) fn compact_window(s: &AppState, _sc: f32) -> bool {
    if s.chrome.top_bar_width > 1.0 {
        return s.chrome.top_bar_width < discord_look::COMPACT_W;
    }
    s.discord.main_width > 1.0 && s.discord.main_width < discord_look::COMPACT_MAIN_W
}

pub(crate) fn members_as_column(s: &AppState) -> bool {
    let win_w = if s.chrome.top_bar_width > 1.0 {
        s.chrome.top_bar_width
    } else {
        s.discord.main_width + RAIL_W + SIDE_W
    };
    win_w - RAIL_W - SIDE_W - (MEMBERS_W + 1.0) >= CHAT_MIN_W
}

fn right_members_panel(s: &AppState, sc: f32, scale: f32) -> Option<El> {
    if !s.discord.show_members || !members_as_column(s) {
        return None;
    }
    if s.discord.place == DiscordPlace::Messages && s.discord.chat.dm_profile_hidden {
        return None;
    }
    members_panel(s, sc, scale)
}

fn members_panel(s: &AppState, sc: f32, scale: f32) -> Option<El> {
    let people_w = DM_PROFILE_W;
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
                    .pb(PAGE_BOTTOM)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        total_rows,
                        MEMBER_ROW_H * sc,
                        move |s: &AppState, idx| match s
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
                                DiscordMemberItem::Group { group, count } => row()
                                    .w(MEMBERS_W - MEMBER_PAD)
                                    .self_start()
                                    .h(MEMBER_HEAD_H * sc)
                                    .pl(2.0 * MEMBER_PAD)
                                    .pr(MEMBER_PAD)
                                    .gap(4.0)
                                    .pb(6.0)
                                    .center_y()
                                    .role("heading")
                                    .label(format!("{group} — {count}"))
                                    .child(
                                        text(group.clone())
                                            .font(TextStyle {
                                                weight: 600.0,
                                                ..type_detail()
                                            })
                                            .color(fg_secondary()),
                                    )
                                    .child(
                                        text(format!("— {count}"))
                                            .font(tnum(TextStyle {
                                                weight: 600.0,
                                                ..type_detail()
                                            }))
                                            .color(fg_tertiary()),
                                    ),
                                DiscordMemberItem::Member(m) => member_row(s, &gid_b, m, sc, scale),
                            }
                        },
                    )
                    .on_visible_rows(move |s: &mut AppState, range| {
                        s.request_discord_members_page(&gid_p, range);
                        false
                    })
            } else {
                col().w_full().child(
                    text("Loading members…")
                        .font(type_detail())
                        .color(fg_secondary())
                        .px(LIST_ROW_PAD)
                        .py(10.0),
                )
            };

            Some(
                col()
                    .key("dc-members-panel")
                    .role("complementary")
                    .label("Members")
                    .w(MEMBERS_W)
                    .h_full()
                    .child(
                        col()
                            .key("dc-members-scroll")
                            .grow(1.0)
                            .w_full()
                            .min_h(0.0)
                            .scroll(ScrollSpec {
                                stick_bottom: false,
                            })
                            .scroll_fade(page_scroll_fade())
                            .child(body)
                            .exo_scroll_bar(),
                    ),
            )
        }
        DiscordPlace::Messages => {
            let dm = s.discord.active_dm()?;
            if dm.group {
                let mut panel = col()
                    .key("dc-dm-info")
                    .role("complementary")
                    .label("Members")
                    .w(MEMBERS_W)
                    .h_full()
                    .gap(4.0);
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
                                .color(if offline { fg_secondary() } else { FG })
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
                let banner_img = banner_url
                    .as_ref()
                    .and_then(|burl| s.discord_remote_image_sized(burl, 600.0, scale));
                let has_banner = banner_img.is_some() || accent_color.is_some();
                let banner_corner = RADIUS_COVER + 1.0;
                let banner_shape = [banner_corner, banner_corner, 0.0, 0.0];
                let banner_el = match banner_img {
                    Some(img) => el()
                        .w_full()
                        .h(PROFILE_BANNER_H)
                        .clip_corners(banner_shape)
                        .pixels_fit(img.pixels(), SurfaceFit::Fill),
                    None => match accent_color {
                        Some(c) => el()
                            .w_full()
                            .h(PROFILE_BANNER_H)
                            .clip_corners(banner_shape)
                            .fill(c),
                        None => el(),
                    },
                };

                let avatar_wrap = el().w_full().h(if has_banner { 46.0 } else { 90.0 }).child(
                    el().pin(
                        Some(16.0),
                        Some(if has_banner { -42.0 } else { 0.0 }),
                        None,
                        None,
                    )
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

                let mut body =
                    col().w_full().px(16.0).pb(18.0).gap(12.0).child(
                        col()
                            .gap(2.0)
                            .child(cosmetics::name(
                                text(dm.name.clone()).font(type_title()),
                                dm.look.as_ref(),
                                accent_color
                                    .map(discord_md::lift_accent_color)
                                    .unwrap_or(FG),
                            ))
                            .children((!sub_handle.is_empty()).then(|| {
                                text(sub_handle).font(type_detail()).color(fg_secondary())
                            }))
                            .children(custom_st.map(|ct| {
                                text(ct.to_string())
                                    .font(type_detail())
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
                                .child(
                                    text("Member since")
                                        .font(type_label())
                                        .color(fg_secondary()),
                                )
                                .child(text(since).font(type_detail()).color(FG)),
                        );
                    }

                    if !p.connected_accounts.is_empty() {
                        let mut conns = col()
                            .w_full()
                            .gap(6.0)
                            .child(text("Connections").font(type_label()).color(fg_secondary()));
                        for acc in &p.connected_accounts {
                            let mut crow = row()
                                .w_full()
                                .px(10.0)
                                .py(7.0)
                                .gap(8.0)
                                .center_y()
                                .radius(RADIUS_SMALL)
                                .fill(placeholder_fill())
                                .child(
                                    text(acc.name.clone())
                                        .font(type_detail())
                                        .color(FG)
                                        .grow(1.0)
                                        .truncate(),
                                );
                            if acc.verified {
                                crow = crow.child(icon_check(16.0, FG));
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
                            .child(text("Activity").font(type_label()).color(fg_secondary()))
                            .child(
                                text(sub.clone())
                                    .font(type_detail())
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
                            .child(text("Note").font(type_label()).color(fg_secondary()))
                            .child(
                                text_input(&s.discord.profile_note_input, type_detail())
                                    .key("dc-dm-profile-note")
                                    .label("Note")
                                    .placeholder_when_idle(
                                        &s.discord.profile_note_input,
                                        "Add a note",
                                        fg_tertiary(),
                                    )
                                    .w_full()
                                    .min_h(32.0)
                                    .px(8.0)
                                    .py(6.0)
                                    .radius(RADIUS_SMALL)
                                    .fill(placeholder_fill())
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
                            .color(fg_secondary()),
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
                                    text(g.name.clone())
                                        .font(type_detail())
                                        .color(FG)
                                        .truncate(),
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
                            .color(fg_secondary()),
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
                                                    .font(type_detail())
                                                    .color(FG)
                                                    .truncate(),
                                            )
                                            .children(show_handle.then(|| {
                                                text(f.username.clone())
                                                    .font(type_label())
                                                    .color(fg_secondary())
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
                    col()
                        .key("dc-dm-info")
                        .role("complementary")
                        .label(format!("Profile of {}", dm.name))
                        .w(people_w)
                        .h_full()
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

fn main_frame(header: Option<El>, main: El, side: Option<El>) -> El {
    let body = row()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .child(main.grow(1.0).min_w(0.0).h_full())
        .children(side);
    row()
        .key("dc-main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .ml(MAIN_GAP)
        .pt(COLUMN_TOP)
        .child(
            el().w(1.0)
                .h_full()
                .fill(discord_look::divider())
                .a11y_hidden(),
        )
        .child(match header {
            Some(header) => col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .child(header)
                .child(body),
            None => body,
        })
}

fn compact_members_overlay(s: &AppState, sc: f32, scale: f32) -> Option<El> {
    if members_as_column(s)
        || !s.discord.members_overlay
        || s.discord.inbox_open
        || s.discord.place == DiscordPlace::Home
        || crate::discord_chat::chat_drawer_panel(s, scale).is_some()
    {
        return None;
    }
    Some(
        el().key("dc-members-scrim")
            .pin(Some(RAIL_W + SIDE_W), Some(0.0), Some(0.0), Some(0.0))
            .fill(BG.alpha(0.55))
            .hit()
            .on_press(|s: &mut AppState| s.discord.members_overlay = false)
            .child(
                row()
                    .key("dc-members-overlay")
                    .pin(
                        None,
                        Some(HEADER_H),
                        Some(0.0),
                        Some(discord_chat::picker_bottom(s)),
                    )
                    .w(MEMBERS_W + 1.0)
                    .hit()
                    .fill(discord_look::page())
                    .child(
                        el().w(1.0)
                            .h_full()
                            .fill(discord_look::divider())
                            .a11y_hidden(),
                    )
                    .child(members_panel(s, sc, scale)?.h_full()),
            ),
    )
}

fn side_frame(panel: El, top: f32) -> El {
    row()
        .key("dc-side")
        .h_full()
        .pt(COLUMN_TOP + top)
        .child(
            el().w(1.0)
                .h_full()
                .fill(discord_look::divider())
                .a11y_hidden(),
        )
        .child(panel.h_full())
}

fn floating_side_frame(panel: El) -> El {
    col()
        .key("dc-side")
        .h_full()
        .min_w(0.0)
        .child(panel.h_full())
}

fn chat_side(s: &AppState, sc: f32, scale: f32) -> Option<(El, bool)> {
    if let Some(drawer) = discord_chat::chat_drawer_panel(s, scale) {
        return Some((drawer, false));
    }
    right_members_panel(s, sc, scale).map(|panel| (panel, true))
}

fn framed_side(side: Option<(El, bool)>, top: f32) -> Option<El> {
    side.map(|(panel, ruled)| {
        if ruled {
            side_frame(panel, top)
        } else {
            floating_side_frame(panel)
        }
    })
}

pub fn view(s: &AppState, scale: f32) -> El {
    if !can_show_room(s) {
        return signed_out_view(s);
    }

    let sc = ui_scale(s);
    let mut body = row()
        .key("dc-body")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .child(server_rail(s, sc, scale));

    let inbox_overlay = s
        .discord
        .inbox_open
        .then(|| crate::discord_search::inbox_panel(s, sc, scale));
    if s.discord.place == DiscordPlace::Servers
        && let Some(guild) = s.discord.active_guild()
    {
        let on_voice = s
            .discord
            .active_channel()
            .is_some_and(|c| matches!(c.kind.as_str(), "voice" | "stage"));
        let (header, pane) = channel_or_dm_stage(s, sc, scale);
        // A voice channel's pane already lists who is in it: no member column beside it.
        let side = if on_voice {
            discord_chat::chat_drawer_panel(s, scale).map(|panel| (panel, false))
        } else {
            chat_side(s, sc, scale)
        };
        body = body
            .child(server_left_rail(s, guild, sc, scale))
            .child(main_frame(Some(header), pane, framed_side(side, 0.0)));
        if !on_voice {
            body = body.children(compact_members_overlay(s, sc, scale));
        }
    } else if s.discord.place == DiscordPlace::Messages {
        let (header, pane) = channel_or_dm_stage(s, sc, scale);
        let side = chat_side(s, sc, scale);
        body = body
            .child(dm_sidebar(s, sc, scale))
            .child(main_frame(Some(header), pane, framed_side(side, 0.0)))
            .children(compact_members_overlay(s, sc, scale));
    } else {
        let side = (!compact_window(s, sc)).then(|| active_now_column(s, scale));
        let (head, pane) = friends_panel(s, sc, scale);
        body = body.child(dm_sidebar(s, sc, scale)).child(main_frame(
            Some(head),
            pane,
            framed_side(side.map(|panel| (panel, true)), 0.0),
        ));
    }

    let mut room_col = col()
        .key("discord-room")
        .w_full()
        .h_full()
        .pt(TOP_BAR_H)
        .fill(discord_look::page())
        .on_key(|s: &mut AppState, ev, _| {
            if ev.key != Key::Escape {
                return false;
            }
            if s.discord.members_overlay {
                s.discord.members_overlay = false;
                return true;
            }
            s.close_discord_server_hover()
        });
    if s.discord.settings_ext.streamer_mode {
        room_col = room_col.child(
            row()
                .key("dc-streamer-banner")
                .w_full()
                .px(PAGE_X)
                .pt(LIST_ROW_PAD)
                .child(
                    row()
                        .w_full()
                        .h(CONTROL_H)
                        .pl(16.0)
                        .pr(4.0)
                        .gap(9.0)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(control_fill())
                        .child(status_dot(Tone::Warn, 7.0, None))
                        .child(
                            text("Streamer mode is on: personal info, invite links, sounds and notifications are hidden.")
                                .font(type_detail())
                                .color(FG)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(
                            Btn::plain("dc-streamer-off", "Turn off")
                                .compact()
                                .on_press(|s: &mut AppState| s.set_discord_streamer_mode(false)),
                        ),
                ),
        );
    }
    room_col.child(
        col()
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .child(body)
            .children(inbox_overlay),
    )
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
        icon_lock(16.0, fg_secondary())
    } else {
        icon_volume(16.0, good())
    };
    let ch_row = row()
        .key(format!("dc-hover-vc-{}-{}", guild.id, ch.id))
        .role("button")
        .label(format!(
            "Open {} in {}, {} in voice",
            ch.name, guild.name, total_count
        ))
        .w_full()
        .min_h(MENU_ROW_H * sc)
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
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .dc_focus(RADIUS_SMALL)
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
        .child(
            text(count_text)
                .font(tnum(type_label()))
                .color(fg_tertiary()),
        );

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
                    .font(type_detail())
                    .color(if speaking { FG } else { fg_secondary() })
                    .grow(1.0)
                    .truncate(),
            );
        if m.stream {
            mrow = mrow.child(live_tag().key(format!("dc-hover-vc-live-{}-{}", ch.id, m.id)));
        }
        if m.video {
            mrow = mrow.child(icon_video(12.0, good()));
        }
        if m.deaf || m.server_deaf {
            mrow = mrow.child(icon_headphones_off(12.0, fg_tertiary()));
        } else if m.mute || m.server_mute {
            mrow = mrow.child(icon_mic_off(12.0, fg_tertiary()));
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
                        .color(fg_tertiary()),
                ),
        );
    }
    block
}

fn server_hover_card_overlay(s: &AppState) -> Option<El> {
    if s.context_menu.is_some()
        || s.discord.settings_open
        || s.discord.custom_status_open
        || (s.discord.place == DiscordPlace::Home
            && s.discord.friends_tab == DiscordFriendsTab::AddFriend)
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
                .fill(control_fill())
                .child(icon_volume(16.0, good()))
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
                            .color(fg_tertiary())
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
                        .min_h(MENU_ROW_H * sc)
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
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .dc_focus(RADIUS_SMALL)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .hit()
                        .press_on_down()
                        .on_press(move |s: &mut AppState| s.open_discord_guild(&gid_open))
                        .child(icon_volume(16.0, good()))
                        .child(
                            text(summary)
                                .font(type_detail())
                                .color(fg_secondary())
                                .grow(1.0)
                                .truncate(),
                        ),
                );
            }
        }
    }

    let (side, align) = (rune::Side::Right, rune::Align::Start);

    let transition = if s.discord_reduce_motion() {
        Transition::asymmetric(Transition::opacity(), Transition::opacity())
            .springs(SpringPair::new(MOTION_OUT, MOTION_OUT))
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
        .padding(MENU_PAD)
        .radius(RADIUS_COVER)
        .continuous_corners()
        .clip_rounded(RADIUS_COVER)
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
                    .exo_scroll_bar(),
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
                        FG
                    } else {
                        fg_secondary()
                    }))
                    .child(text(meta_text).font(type_detail()).color(if is_mention {
                        FG
                    } else {
                        fg_secondary()
                    })),
            );
        }
    }

    Some(material(body, Material::Smoke, Ground::Void).raise())
}

pub fn overlay_layers(s: &AppState, scale: f32) -> Vec<El> {
    let mut out = discord_voice::voice_overlay_layers(s);
    out.extend(discord_admin::overlay_layers(s));
    out.extend(discord_chat::chat_overlay_layers(s, scale));
    if let Some(card) = server_hover_card_overlay(s) {
        out.push(card);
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
    use crate::discord_chat_state::ChatDrawer;
    use crate::discord_state::{DiscordPlace, DiscordState};
    use crate::discord_voice_state::VoicePanel;
    use crate::shell;
    use crate::state::{AppState, Room};
    use exo_rpc::{DiscordFriend, DiscordRich};
    use rune::motion_gate::Run;
    use rune::render::KIND_LIQUID_GLASS;
    use rune::{Env, Runtime};

    #[test]
    fn friend_rows_stay_inside_their_column_and_the_page_padding() {
        for (w, h) in [(1280.0, 800.0), (1920.0, 1080.0)] {
            let mut rt = Runtime::new(
                demo_discord_state(true),
                shell::view,
                (w, h),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let (pane, _) = rt.presented("dc-friends-panel").expect("pane");
            let (left, right) = (pane[0], pane[0] + pane[2]);
            let mut rows: Vec<[f32; 4]> = rt
                .elements()
                .iter()
                .filter(|e| {
                    e.key.as_deref().is_some_and(|k| {
                        k.strip_prefix("dc-friend-")
                            .is_some_and(|id| id.bytes().all(|b| b.is_ascii_digit()))
                    })
                })
                .filter_map(|e| rt.presented(e.key.as_deref()?).map(|(r, _)| r))
                .collect();
            assert!(rows.len() >= 2, "{w}x{h}: friend rows render");
            for r in &rows {
                assert!(
                    r[0] >= left - 0.5 && r[0] + r[2] <= right + 0.5,
                    "{w}x{h}: a friend row {r:?} crosses the page padding ({left}..{right})"
                );
            }
            rows.sort_by(|a, b| (a[1], a[0]).partial_cmp(&(b[1], b[0])).unwrap());
            for pair in rows.windows(2) {
                let pitch = pair[1][1] - pair[0][1];
                assert!(
                    (pitch - super::FRIEND_ROW_H - 1.0).abs() <= 0.5,
                    "{w}x{h}: friend rows keep a 62 px pitch, got {pitch}: {pair:?}"
                );
                assert!(
                    (pair[0][0] - pair[1][0]).abs() <= 0.5,
                    "{w}x{h}: the friends list is a single column: {pair:?}"
                );
            }
        }
    }

    #[test]
    fn the_dm_header_names_a_person_on_one_line_and_a_group_by_its_members() {
        for (w, h) in [(1920.0, 1080.0), (1280.0, 800.0), (1000.0, 760.0)] {
            let mut s = demo_discord_state(true);
            s.open_discord_dm("dm-ada");
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            assert!(
                rt.presented("dc-dm-title").is_some(),
                "{w}x{h}: the conversation is named"
            );
            assert!(
                rt.presented("dc-dm-activity").is_none(),
                "{w}x{h}: a person's status lives in the sidebar, not under the name"
            );

            let mut group = demo_discord_state(true);
            group.open_discord_dm("dm-squad");
            let mut rt = Runtime::new(group, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            let (name, _) = rt.presented("dc-dm-title").expect("group dm name");
            match rt.presented("dc-dm-activity") {
                Some((activity, _)) => assert!(
                    activity[1] >= name[1] + name[3] - 0.5,
                    "{w}x{h}: the member count sits under the name"
                ),
                None => assert!(
                    rt.state.discord.main_width < super::NARROW_HEAD_W,
                    "{w}x{h}: a group DM counts its members whenever the header has room"
                ),
            }
            if w >= 1920.0 {
                assert!(
                    rt.presented("dc-dm-activity").is_some(),
                    "{w}x{h}: a group DM counts its members"
                );
            }
        }
    }

    #[test]
    fn every_message_menu_stays_inside_the_room_below_the_top_bar() {
        let bar_bottom = exo_kit::TOP_BAR_CAPSULE_Y + exo_kit::TOP_BAR_CAPSULE_H;
        for (w, h) in [(1280.0, 800.0), (1920.0, 1080.0)] {
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
            let ids: Vec<String> = s
                .discord
                .chat
                .messages_by_channel
                .get("ch-general")
                .map(|l| l.iter().map(|m| m.id.clone()).collect())
                .unwrap_or_default();
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
            let mut t = 0.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 4);
            let mut checked = 0;
            for mid in &ids {
                let Some((row, _)) = rt.presented(&format!("dc-msg-row-{mid}")) else {
                    continue;
                };
                let (head, _) = rt.presented("dc-channel-header").expect("header");
                if row[1] < head[1] + head[3] || row[1] + row[3] > h {
                    continue;
                }
                rt.pointer_move(row[0] + row[2] * 0.3, row[1] + row[3] * 0.5);
                settle_frames(&mut rt, &mut t, 20);
                let more = format!("dc-msg-more-{mid}");
                if rt.presented(&more).is_none() {
                    continue;
                }
                Run::tap(&mut rt, &more);
                settle_frames(&mut rt, &mut t, 20);
                let (menu, _) = rt.presented("exo-ctx-menu").expect("message menu");
                assert!(
                    menu[1] >= bar_bottom && menu[1] + menu[3] <= h,
                    "{w}x{h}: the menu for {mid} (row at {row:?}) sits at {menu:?}, above the bar bottom {bar_bottom} or past the window"
                );
                checked += 1;
                rt.update(|s, _| s.close_context_menu());
                settle_frames(&mut rt, &mut t, 20);
                let (row, _) = rt.presented(&format!("dc-msg-row-{mid}")).expect("row");
                let (mx, my) = (row[0] + row[2] * 0.4, row[1] + row[3] * 0.5);
                let mid2 = mid.clone();
                rt.update(move |s, _| {
                    let msg = s
                        .discord
                        .chat
                        .messages_by_channel
                        .get("ch-general")
                        .and_then(|l| l.iter().find(|m| m.id == mid2))
                        .cloned()
                        .expect("msg");
                    s.open_context_menu(
                        crate::state::ContextMenuTarget::DiscordMessage {
                            channel_id: "ch-general".into(),
                            guild_id: s.discord.active_guild_id.clone(),
                            message_id: msg.id.clone(),
                            author_id: msg.author.id.clone(),
                            author_name: msg.display_name().to_string(),
                            content: msg.content.clone(),
                            mine: false,
                            pinned: msg.pinned,
                        },
                        mx,
                        my,
                    );
                });
                settle_frames(&mut rt, &mut t, 20);
                let (menu, _) = rt.presented("exo-ctx-menu").expect("right-click menu");
                assert!(
                    menu[1] >= bar_bottom && menu[1] + menu[3] <= h,
                    "{w}x{h}: right-click at y {my} puts the menu at {menu:?}"
                );
                rt.update(|s, _| s.close_context_menu());
                settle_frames(&mut rt, &mut t, 20);
            }
            assert!(
                checked >= 3,
                "{w}x{h}: only {checked} message menus checked"
            );
            let mut y = bar_bottom + 4.0;
            while y < h - 8.0 {
                let at = y;
                let first = ids[0].clone();
                rt.update(move |s, _| {
                    let msg = s
                        .discord
                        .chat
                        .messages_by_channel
                        .get("ch-general")
                        .and_then(|l| l.iter().find(|m| m.id == first))
                        .cloned()
                        .expect("msg");
                    s.open_context_menu(
                        crate::state::ContextMenuTarget::DiscordMessage {
                            channel_id: "ch-general".into(),
                            guild_id: Some("g-exo".into()),
                            message_id: msg.id.clone(),
                            author_id: msg.author.id.clone(),
                            author_name: msg.display_name().to_string(),
                            content: msg.content.clone(),
                            mine: false,
                            pinned: msg.pinned,
                        },
                        200.0,
                        at,
                    );
                });
                settle_frames(&mut rt, &mut t, 12);
                let (menu, _) = rt.presented("exo-ctx-menu").expect("menu at a point");
                assert!(
                    menu[1] >= bar_bottom && menu[1] + menu[3] <= h,
                    "{w}x{h}: a menu opened at y {at} sits at {menu:?}"
                );
                rt.update(|s, _| s.close_context_menu());
                settle_frames(&mut rt, &mut t, 12);
                y += 37.0;
            }
        }
    }

    #[test]
    fn user_controls_and_rail_badges_fit_at_large_text_and_125_percent() {
        for (w, h) in [(1280.0, 800.0), (1040.0, 660.0)] {
            for (large, dpi) in [(false, 1.0), (true, 1.0), (true, 1.25), (false, 1.25)] {
                let mut s = demo_discord_state(true);
                if large {
                    s.settings.text_size = Some("large".into());
                }
                s.discord.voice.state = "connected".into();
                s.discord.voice.muted = true;
                s.discord.voice.deafened = true;
                let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, dpi));
                rt.frame(0.0);
                rt.settle_all();
                rt.frame(1.0 / 60.0);
                let tag = format!("{w}x{h} large={large} scale={dpi}");
                let (list, _) = rt.presented("dc-list").expect("list column");
                let mut pills = Vec::new();
                for key in ["dc-me-mute", "dc-me-deafen", "dc-me-settings"] {
                    let (r, _) = rt.presented(key).unwrap_or_else(|| panic!("{tag}: {key}"));
                    assert!(
                        r[0] >= list[0] - 0.5 && r[0] + r[2] <= list[0] + list[2] + 0.5,
                        "{tag}: {key} {r:?} leaves the list column {list:?}"
                    );
                    pills.push((key, r));
                }
                for pair in pills.windows(2) {
                    assert!(
                        pair[0].1[0] + pair[0].1[2] <= pair[1].1[0] + 0.5,
                        "{tag}: {} and {} overlap",
                        pair[0].0,
                        pair[1].0
                    );
                }
                let elements = rt.elements();
                let mut tiles_with_two_badges = 0;
                for (i, e) in elements.iter().enumerate() {
                    if e.role != "text" || e.exiting {
                        continue;
                    }
                    let mut up = e.parent;
                    let mut inside = None;
                    while let Some(p) = up {
                        if let Some(k) = elements[p].key.as_deref()
                            && pills.iter().any(|(pk, _)| *pk == k)
                        {
                            inside = Some(k);
                            break;
                        }
                        up = elements[p].parent;
                    }
                    if let Some(k) = inside {
                        let pill = pills.iter().find(|(pk, _)| *pk == k).expect("pill").1;
                        let words = elements[i].text.clone().unwrap_or_default();
                        let need =
                            rune::text::measure(&words, &[], exo_kit::type_control(), None).0;
                        assert!(
                            need <= e.rect[2] + 0.5
                                && e.rect[0] >= pill[0] - 0.5
                                && e.rect[0] + e.rect[2] <= pill[0] + pill[2] + 0.5,
                            "{tag}: the label {words:?} needs {need} but gets {:?} in {k} {pill:?}",
                            e.rect
                        );
                    }
                }
                for (i, tile) in elements.iter().enumerate() {
                    if !tile
                        .key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("dc-guild-tile-") || k == "dc-place-home")
                    {
                        continue;
                    }
                    let badges: Vec<[f32; 4]> = elements
                        .iter()
                        .filter(|b| {
                            b.parent == Some(i)
                                && b.key
                                    .as_deref()
                                    .is_some_and(|k| k.starts_with("rail-badge-"))
                        })
                        .map(|b| b.rect)
                        .collect();
                    if badges.len() >= 2 {
                        tiles_with_two_badges += 1;
                    }
                    for (a, b) in badges.iter().zip(badges.iter().skip(1)) {
                        let apart = a[0] + a[2] <= b[0]
                            || b[0] + b[2] <= a[0]
                            || a[1] + a[3] <= b[1]
                            || b[1] + b[3] <= a[1];
                        assert!(
                            apart,
                            "{tag}: rail badges on {:?} collide: {a:?} {b:?}",
                            tile.key
                        );
                    }
                }
                assert!(
                    tiles_with_two_badges >= 1,
                    "{tag}: a tile shows both a count and voice"
                );
                assert_eq!(
                    rt.presented("dc-me-mute")
                        .map(|(r, _)| r[2] <= exo_kit::CONTROL_H + 0.5),
                    Some(true),
                    "{tag}: the user controls are icon circles at every width"
                );
            }
        }
    }

    #[test]
    fn active_now_shows_only_real_activities_and_a_compact_tile_without_art() {
        let mut s = demo_discord_state(true);
        s.games = AppState::with_demo_games().games;
        let online: Vec<String> = s
            .discord
            .friends
            .iter()
            .filter(|f| f.kind == "friend" && f.status != "offline")
            .map(|f| f.id.clone())
            .collect();
        assert!(online.len() >= 3);
        let (custom, plain, spotify) = (online[0].clone(), online[1].clone(), online[2].clone());
        for f in s.discord.friends.iter_mut() {
            if f.id == custom {
                f.activity = Some("-_-".into());
                f.activity_type = Some(4);
                f.rich = None;
            } else if f.id == plain {
                f.activity = Some("Quiet Little Game".into());
                f.activity_type = Some(0);
                f.rich = Some(DiscordRich {
                    activity_type: 0,
                    name: "Quiet Little Game".into(),
                    ..Default::default()
                });
            } else if f.id == spotify {
                f.activity = Some("Spotify".into());
                f.activity_type = Some(2);
                f.rich = Some(DiscordRich {
                    activity_type: 2,
                    name: "Spotify".into(),
                    details: Some("Midnight City".into()),
                    state: Some("M83".into()),
                    image: Some("https://i.scdn.co/image/album-art".into()),
                    ..Default::default()
                });
            }
        }
        let sp = s
            .discord
            .friends
            .iter()
            .find(|f| f.id == spotify)
            .cloned()
            .expect("spotify friend");
        assert!(
            super::friend_game(&s, &sp).is_none(),
            "music is never matched to a game"
        );
        assert_eq!(
            AppState::game_art_urls(
                super::friend_game(&s, &sp),
                super::real_activity(&sp).and_then(|r| r.image.as_deref()),
                true
            ),
            vec!["https://i.scdn.co/image/album-art".to_string()],
            "Spotify's tile uses the track's album art"
        );
        let mut rt = Runtime::new(s, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented(&format!("dc-active-{custom}")).is_none()
                && rt.presented(&format!("dc-active-{custom}-tile")).is_none(),
            "a custom status is not an activity"
        );
        let (compact, _) = rt
            .presented(&format!("dc-active-{plain}-tile"))
            .expect("an activity without art gets a compact tile");
        assert!(
            (compact[3] - super::ACTIVE_CARD_H).abs() <= 0.5,
            "an activity without art still gets a full Active now card: {compact:?}"
        );
        assert!(rt.presented(&format!("dc-active-title-{plain}")).is_some());
    }

    #[test]
    fn a_nineteen_twenty_window_keeps_the_member_column_and_collapses_active_now() {
        for (size, members, active_now) in [
            ((2560.0, 1440.0), true, true),
            ((1920.0, 1080.0), true, false),
        ] {
            for place in [DiscordPlace::Servers, DiscordPlace::Home] {
                let mut s = demo_discord_state(true);
                if place == DiscordPlace::Servers {
                    s.open_discord_guild("g-exo");
                } else {
                    s.open_discord_place(DiscordPlace::Home);
                }
                let mut rt = Runtime::new(s, shell::view, size, Env::new(true, 1.0));
                for frame in 0..4 {
                    rt.frame(frame as f64 / 60.0);
                    rt.settle_all();
                }
                if place == DiscordPlace::Servers {
                    assert_eq!(
                        rt.presented("dc-members-panel").is_some(),
                        members,
                        "{size:?} server: the member list follows the window"
                    );
                } else {
                    assert_eq!(
                        rt.presented("dc-active-now").is_some(),
                        active_now,
                        "{size:?} friends: Active now follows the window"
                    );
                }
                let (rail, _) = rt.presented("dc-rail").expect("rail");
                let (side, _) = rt.presented("dc-list").expect("sidebar");
                assert!(
                    (rail[2] - 72.0).abs() <= 0.5 && (side[2] - 303.0).abs() <= 0.5,
                    "{size:?}: rail and sidebar stay fixed: {rail:?} {side:?}"
                );
            }
        }
    }

    #[test]
    fn a_narrow_window_opens_the_member_list_between_the_header_and_the_composer() {
        let mut s = demo_discord_state(true);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        let mut rt = Runtime::new(s, shell::view, (1100.0, 800.0), Env::new(true, 1.0));
        for frame in 0..4 {
            rt.frame(frame as f64 / 60.0);
            rt.settle_all();
        }
        assert!(
            rt.presented("dc-members-panel").is_none(),
            "a narrow window starts without the member list"
        );
        Run::tap(&mut rt, "dc-hdr-members");
        rt.frame(1.0);
        rt.settle_all();
        rt.frame(1.1);
        let (panel, _) = rt
            .presented("dc-members-panel")
            .expect("the header toggle shows the member list");
        let (overlay, _) = rt.presented("dc-members-overlay").expect("overlay");
        let (scrim, _) = rt.presented("dc-members-scrim").expect("the overlay scrim");
        let (header, _) = rt.presented("dc-channel-header").expect("channel header");
        let (composer, _) = rt.presented("dc-composer").expect("composer");
        assert!(
            (panel[2] - super::MEMBERS_W).abs() <= 0.5,
            "the overlay member list is {} wide",
            panel[2]
        );
        assert!(
            panel[0] + panel[2] >= 1100.0 - 8.0 && overlay[0] + overlay[2] >= 1100.0 - 8.0,
            "the overlay sits on the right edge: {panel:?} {overlay:?}"
        );
        assert!(
            (scrim[0] - (super::RAIL_W + super::SIDE_W)).abs() <= 0.5
                && scrim[1] <= header[1] + 0.5
                && scrim[1] + scrim[3] >= 800.0 - 0.5
                && scrim[0] + scrim[2] >= 1100.0 - 0.5,
            "the overlay scrim covers the chat area only: {scrim:?}"
        );
        assert!(
            overlay[1] >= header[1] + header[3] - 0.5,
            "the overlay starts below the channel header: {overlay:?} header {header:?}"
        );
        assert!(
            overlay[1] + overlay[3] <= composer[1] + 0.5,
            "the overlay stops above the composer: {overlay:?} composer {composer:?}"
        );
        let (x, y) = (scrim[0] + 120.0, scrim[1] + 120.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(1.15);
        rt.pointer_up(x, y);
        rt.frame(1.2);
        rt.settle_all();
        assert!(
            rt.presented("dc-members-panel").is_none(),
            "a press on the scrim closes the overlay"
        );

        Run::tap(&mut rt, "dc-hdr-members");
        rt.frame(1.3);
        rt.settle_all();
        rt.frame(1.4);
        assert!(
            rt.presented("dc-members-panel").is_some(),
            "the toggle reopens the overlay"
        );
        Run::tap(&mut rt, "dc-hdr-members");
        rt.frame(1.5);
        rt.settle_all();
        rt.frame(1.6);
        assert!(
            rt.presented("dc-members-panel").is_none(),
            "the toggle closes the overlay"
        );
    }

    #[test]
    fn the_member_list_is_a_column_that_moves_the_chat_box_and_the_header_stays_whole() {
        for (w, h) in [(2560.0, 1440.0), (1936.0, 1096.0), (1600.0, 900.0)] {
            let mut s = demo_discord_state(true);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
            s.discord.show_members = true;
            s.discord.members_overlay = false;
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
            for frame in 0..4 {
                rt.frame(frame as f64 / 60.0);
                rt.settle_all();
            }
            let tag = format!("{w}x{h}");
            let (members, _) = rt
                .presented("dc-members-panel")
                .unwrap_or_else(|| panic!("{tag}: the member list is a column"));
            let (stage, _) = rt.presented("dc-channel-stage").expect("chat column");
            let (header, _) = rt.presented("dc-channel-header").expect("header");
            let (composer, _) = rt.presented("dc-composer").expect("composer");
            let (chat_left, chat_right) = (stage[0], stage[0] + stage[2]);
            assert!(
                (members[0] - chat_right).abs() <= 1.5,
                "{tag}: the member column starts where the chat column ends: chat ends {chat_right}, members {members:?}"
            );
            assert!(
                composer[0] >= chat_left - 0.5 && composer[0] + composer[2] <= chat_right + 0.5,
                "{tag}: the composer leaves the chat column: {composer:?} in {chat_left}..{chat_right}"
            );
            assert!(
                header[0] <= chat_left + 0.5
                    && header[0] + header[2] >= members[0] + members[2] - 0.5,
                "{tag}: the channel header spans chat and member list like Phoenix's: {header:?}"
            );
            for key in [
                "dc-hdr-threads",
                "dc-hdr-notify",
                "dc-hdr-pins",
                "dc-hdr-members",
                "dc-hdr-search",
                "dc-hdr-inbox",
            ] {
                let (r, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{tag}: {key} is gone with the member list on"));
                assert!(
                    r[0] >= chat_left - 0.5 && r[0] + r[2] <= header[0] + header[2] - 4.0,
                    "{tag}: {key} leaves the header: {r:?} header {header:?}"
                );
            }
            for key in ["dc-composer-emoji", "dc-composer-send"] {
                let (r, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{tag}: {key} is gone with the member list on"));
                assert!(
                    r[0] + r[2] <= chat_right + 0.5,
                    "{tag}: {key} hides under the member column: {r:?} chat ends {chat_right}"
                );
            }
        }
    }

    #[test]
    fn the_user_panel_paints_an_opaque_surface_at_the_foot_of_the_rail() {
        for (w, h) in [(2560.0, 1440.0), (1936.0, 1096.0), (1280.0, 800.0)] {
            for voice in [false, true] {
                let mut s = demo_discord_state(true);
                s.open_discord_place(DiscordPlace::Home);
                if voice {
                    s.discord.voice.state = "connected".into();
                    s.discord.voice.channel_id = Some("dm-ada".into());
                }
                let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
                for frame in 0..4 {
                    rt.frame(frame as f64 / 60.0);
                    rt.settle_all();
                }
                let tag = format!("{w}x{h} voice={voice}");
                let (dock, _) = rt.presented("dc-me-surface").expect("user panel");
                let (list, _) = rt.presented("dc-dm-sidebar").expect("sidebar column");
                let ground = rt
                    .instances
                    .iter()
                    .filter(|inst| {
                        inst.params[1] == 0.0
                            && (inst.rect[0] - dock[0]).abs() < 1.0
                            && (inst.rect[1] - dock[1]).abs() < 1.0
                            && (inst.rect[2] - dock[2]).abs() < 1.0
                            && (inst.rect[3] - dock[3]).abs() < 1.0
                    })
                    .map(|inst| inst.fill)
                    .next_back()
                    .unwrap_or_else(|| panic!("{tag}: the user panel paints no ground: {dock:?}"));
                assert!(
                    (ground[3] - 1.0).abs() < 0.01,
                    "{tag}: the user panel ground is see-through: {ground:?}"
                );
                assert!(
                    (dock[0] - super::USER_PANEL_INSET).abs() <= 0.5
                        && (dock[2] - super::USER_PANEL_W).abs() <= 0.5,
                    "{tag}: the user panel keeps Phoenix's 8 px inset and 359 px width: {dock:?} sidebar {list:?}"
                );
                assert!(
                    (dock[1] + dock[3] - (h - super::USER_PANEL_INSET)).abs() <= 0.5,
                    "{tag}: the user panel sits one inset above the window foot: {dock:?}"
                );
                if voice {
                    let (vdock, _) = rt.presented("dc-voice-panel").expect("voice dock");
                    assert!(
                        vdock[1] + vdock[3] <= dock[1] + 0.5,
                        "{tag}: the voice dock stacks above the user panel: {vdock:?} panel {dock:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_rail_opens_its_tooltips_beside_the_rail() {
        let mut s = demo_discord_state(true);
        s.open_discord_place(DiscordPlace::Home);
        let mut rt = Runtime::new(s, shell::view, (1936.0, 1096.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (home, _) = rt.presented("dc-place-home").expect("home");
        rt.pointer_move(home[0] + home[2] * 0.5, home[1] + home[3] * 0.5);
        for frame in 0..40 {
            rt.frame(0.1 + f64::from(frame) * 0.05);
        }
        let (words, tip) = rt.help_tooltip().expect("the Home tooltip opens");
        assert_eq!(words, "Home", "the rail tooltip names its control");
        assert!(
            tip[0] >= home[0] + home[2] - 0.5,
            "the rail tooltip sits right of its control: {tip:?} control {home:?}"
        );
        let (next, _) = rt
            .presented("dc-guild-tile-g-exo")
            .expect("first server tile");
        assert!(
            tip[0] >= next[0] + next[2] || tip[3] <= next[1] || tip[1] >= next[1] + next[3],
            "the rail tooltip covers the next server icon: {tip:?} next {next:?}"
        );
    }

    #[test]
    fn the_user_panel_paints_solid_ground_over_the_page() {
        use exo_kit::proof::Proof;
        let (w, h) = (1280u32, 800u32);
        let mut s = demo_discord_state(true);
        s.open_discord_place(DiscordPlace::Home);
        let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
        exo_kit::proof::settle(&mut rt);
        let (dock, _) = rt.presented("dc-me-surface").expect("user panel");
        let mut proof = Proof::new();
        let px = proof.render(&mut rt, (w, h));
        for (x, y) in [
            (dock[0] + 20.0, dock[1] + 3.0),
            (dock[0] + dock[2] - 20.0, dock[1] + 3.0),
            (dock[0] + 20.0, dock[1] + dock[3] - 3.0),
        ] {
            let p = exo_kit::proof::pixel(&px, w, x as u32, y as u32);
            assert_eq!(
                p[3], 255,
                "the user panel ground is transparent at ({x}, {y})"
            );
            assert!(
                (p[0] as i32 - 0x13).abs() <= 2
                    && (p[1] as i32 - 0x13).abs() <= 2
                    && (p[2] as i32 - 0x13).abs() <= 2,
                "the page shows through the user panel at ({x}, {y}): {p:?}"
            );
        }
    }

    #[test]
    fn the_sidebar_voice_panel_is_one_line_of_channel_and_a_disconnect_button() {
        let mut s = demo_discord_state(true);
        s.open_discord_guild("g-exo");
        s.discord.voice.state = "connected".into();
        s.discord.voice.guild_id = Some("g-exo".into());
        s.discord.voice.channel_id = Some("vc-lounge".into());
        s.discord.voice_ui.camera_on = true;
        s.discord.voice_ui.golive_state = "live".into();
        s.discord.voice_ui.panel = VoicePanel::Soundboard;
        let mut rt = Runtime::new(s, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (dock, _) = rt.presented("dc-voice-dock").expect("voice dock");
        let (side, _) = rt.presented("dc-list").expect("sidebar");
        assert!(
            dock[0] >= side[0] && dock[0] + dock[2] <= side[0] + super::SIDE_W,
            "the voice panel lives inside the channel sidebar: {dock:?} sidebar {side:?}"
        );
        let (panel, _) = rt.presented("dc-voice-panel").expect("voice panel");
        let (me, _) = rt.presented("dc-me-panel").expect("user panel");
        assert!(
            (panel[1] + panel[3] + super::USER_PANEL_INSET - me[1]).abs() <= 1.0,
            "the voice panel sits directly above the user panel: {panel:?} {me:?}"
        );
        assert!(rt.presented("dc-voice-panel-leave").is_some());
        for key in [
            "dc-dock-cam",
            "dc-dock-share",
            "dc-dock-sb",
            "dc-dock-leave",
        ] {
            assert!(
                rt.presented(key).is_none(),
                "{key} belongs to the call bar, not the sidebar"
            );
        }
    }

    #[test]
    fn the_voice_stage_bar_fills_white_only_for_camera_and_share() {
        let mut s = demo_discord_state(true);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("vc-lounge");
        s.discord.voice.state = "connected".into();
        s.discord.voice.guild_id = Some("g-exo".into());
        s.discord.voice.channel_id = Some("vc-lounge".into());
        s.discord.voice_ui.camera_on = true;
        s.discord.voice_ui.golive_state = "live".into();
        s.discord.voice_ui.show_voice_chat = true;
        s.discord.voice_ui.panel = VoicePanel::Soundboard;
        let mut rt = Runtime::new(s, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let elements = rt.elements();
        let fill = |key: &str| {
            elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("{key}"))
                .fill
        };
        for key in ["dc-voice-cam", "dc-voice-share"] {
            assert_eq!(fill(key), exo_kit::FG, "{key} broadcasts, so it is white");
        }
        for key in ["dc-voice-sb", "dc-voice-chat-toggle"] {
            assert_eq!(
                fill(key),
                exo_kit::segment_selected(),
                "{key} is on, so it is grey"
            );
        }
        let white: Vec<_> = elements
            .iter()
            .filter(|e| e.role == "button" && e.fill == exo_kit::FG)
            .filter_map(|e| e.key.as_deref())
            .collect();
        assert_eq!(white, ["dc-voice-cam", "dc-voice-share"]);
    }

    #[test]
    fn the_voice_panel_leaves_when_the_call_ends() {
        let mut s = demo_discord_state(true);
        s.open_discord_guild("g-exo");
        s.discord.voice.state = "connected".into();
        s.discord.voice.guild_id = Some("g-exo".into());
        s.discord.voice.channel_id = Some("vc-lounge".into());
        let mut rt = Runtime::new(s, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("dc-voice-panel").is_some());
        Run::tap(&mut rt, "dc-voice-panel-leave");
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert!(
            rt.presented("dc-voice-panel").is_none(),
            "the panel is gone once the call ends"
        );
    }

    #[test]
    fn mic_and_headset_toggle_without_device_menus() {
        let mut rt = Runtime::new(
            demo_discord_state(true),
            shell::view,
            (2560.0, 1440.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        for key in ["dc-me-input-options", "dc-me-output-options"] {
            assert!(
                rt.presented(key).is_none(),
                "device choice lives in Discord settings, not the user panel"
            );
        }
        let muted = rt.state.discord.voice.muted;
        Run::tap(&mut rt, "dc-me-mute");
        rt.frame(2.0 / 60.0);
        assert_ne!(rt.state.discord.voice.muted, muted, "mic toggles mute");
        assert!(
            rt.state.context_menu.is_none(),
            "the mic opens no device menu"
        );
        let deaf = rt.state.discord.voice.deafened;
        Run::tap(&mut rt, "dc-me-deafen");
        rt.frame(3.0 / 60.0);
        assert_ne!(
            rt.state.discord.voice.deafened, deaf,
            "headset toggles deafen"
        );
        assert!(
            rt.state.context_menu.is_none(),
            "the headset opens no device menu"
        );
    }

    #[test]
    fn hovering_across_the_quick_bar_commits_nothing() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        let mid = s
            .discord
            .chat
            .messages_by_channel
            .get("ch-general")
            .and_then(|l| l.last())
            .map(|m| m.id.clone())
            .expect("message");
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.check_live_only(false);
        let mut t = 0.0;
        rt.frame(t);
        settle_frames(&mut rt, &mut t, 4);
        let (row, _) = rt
            .presented(&format!("dc-msg-row-{mid}"))
            .expect("message row");
        rt.pointer_move(row[0] + row[2] * 0.3, row[1] + row[3] * 0.6);
        settle_frames(&mut rt, &mut t, 30);
        let bar = format!("dc-msg-actions-{mid}");
        let actions: Vec<[f32; 4]> = rt
            .elements()
            .iter()
            .filter(|e| e.role == "button" && e.path.contains(&bar))
            .map(|e| e.rect)
            .collect();
        assert!(
            actions.len() >= 5,
            "the quick bar has its actions: {actions:?}"
        );
        let before = rune::commit_generation();
        for r in actions.iter().chain(actions.iter().rev()) {
            rt.pointer_move(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
            rt.frame(t);
        }
        assert_eq!(
            rune::commit_generation() - before,
            0,
            "hovering across the quick bar commits nothing, so no message row is rebuilt"
        );
        rt.update(|s, _| s.discord.dm_search_open = !s.discord.dm_search_open);
        rt.frame(t);
        assert!(
            rune::commit_generation() > before,
            "a real state change does commit"
        );
    }

    #[test]
    fn hovered_message_shows_the_quick_bar_and_more_opens_the_menu() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        let mid = s
            .discord
            .chat
            .messages_by_channel
            .get("ch-general")
            .and_then(|l| l.last())
            .map(|m| m.id.clone())
            .expect("message");
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        let mut t = 0.0;
        rt.frame(t);
        settle_frames(&mut rt, &mut t, 4);
        let (row, _) = rt
            .presented(&format!("dc-msg-row-{mid}"))
            .expect("message row");
        rt.pointer_move(row[0] + row[2] * 0.3, row[1] + row[3] * 0.6);
        settle_frames(&mut rt, &mut t, 20);
        let more = format!("dc-msg-more-{mid}");
        let (bar, opacity) = rt
            .presented(&format!("dc-msg-actions-{mid}"))
            .expect("quick bar");
        assert!(opacity > 0.99, "the quick bar shows on hover");
        assert!(
            bar[1] < row[1] && bar[1] + bar[3] > row[1],
            "the quick bar floats over the top edge of the message: {bar:?} {row:?}"
        );
        Run::tap(&mut rt, &more);
        settle_frames(&mut rt, &mut t, 4);
        assert!(
            rt.state.context_menu.is_some(),
            "More on the quick bar opens the message menu"
        );
    }

    type ScenePrep = (&'static str, fn(&mut AppState));

    #[test]
    fn every_discord_control_is_named_and_active_now_never_repeats_a_game() {
        let mut s = demo_discord_state(true);
        s.games = AppState::with_demo_games().games;
        let scenes: [ScenePrep; 3] = [
            ("home", |_| {}),
            ("channel", |s| s.open_discord_guild("g-exo")),
            ("dm", |s| s.open_discord_dm("dm-ada")),
        ];
        for (name, prep) in scenes {
            let mut st = demo_discord_state(true);
            st.games = s.games.clone();
            prep(&mut st);
            let mut rt = Runtime::new(st, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let unnamed: Vec<String> = rt
                .elements()
                .iter()
                .filter(|e| e.focusable && !e.inert && !e.exiting)
                .filter(|e| matches!(e.role, "button" | "tab" | "link" | "menuitem" | "checkbox"))
                .filter(|e| e.label.as_deref().is_none_or(|l| l.trim().is_empty()))
                .map(|e| e.path.clone())
                .collect();
            assert!(
                unnamed.is_empty(),
                "{name}: controls without a name: {unnamed:?}"
            );
        }
        let mut rt = Runtime::new(s, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let tiles: Vec<String> = rt
            .elements()
            .iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("dc-active-2"))
            })
            .filter_map(|e| e.label.clone())
            .collect();
        assert!(
            tiles.iter().any(|l| l.starts_with("Ada and Kai")),
            "two friends in the same game share one tile: {tiles:?}"
        );
        assert!(
            rt.presented("dc-active-200002").is_none(),
            "Kai's Counter-Strike 2 tile folds into Ada's"
        );
    }

    #[test]
    fn friends_online_tab_shows_empty_message_when_all_friends_are_offline() {
        let mut s = demo_discord_state(true);
        for f in &mut s.discord.friends {
            if f.kind == "friend" {
                f.status = "offline".into();
                f.activity = None;
                f.rich = None;
            }
        }
        s.discord.friends_tab = super::DiscordFriendsTab::Online;
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let has_empty = rt
            .elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Nobody is online right now."));
        assert!(
            has_empty,
            "online tab must show empty copy when all friends are offline"
        );
    }

    #[test]
    fn narrow_and_125_percent_windows_drop_people_panel_so_chat_and_composer_never_collide() {
        for (w, h) in [(960.0, 720.0), (1024.0, 640.0)] {
            let mut dm_state = demo_discord_state(true);
            dm_state.open_discord_dm("dm-ada");
            let mut rt = Runtime::new(dm_state, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            assert!(
                rt.presented("dc-dm-info").is_none(),
                "{w}x{h}: DM profile panel gives way under 1120px"
            );
            let (composer, _) = rt.presented("dc-composer").expect("composer");
            let (send, _) = rt.presented("dc-composer-send").expect("send");
            assert!(
                send[0] + send[2] <= composer[0] + composer[2] + 0.5,
                "{w}x{h}: send button {send:?} stays inside composer {composer:?}"
            );
            let (title, _) = rt.presented("dc-dm-title").expect("dm title");
            let (call, _) = rt.presented("dc-dm-call").expect("dm call");
            assert!(
                title[0] + title[2] <= call[0] + 0.5,
                "{w}x{h}: title {title:?} does not collide with Call {call:?}"
            );

            let mut srv_state = demo_discord_state(true);
            srv_state.open_discord_guild("g-exo");
            srv_state.open_discord_channel("ch-general");
            let mut rt = Runtime::new(srv_state, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            assert!(
                rt.presented("dc-members-panel").is_none(),
                "{w}x{h}: server members panel gives way under 1120px"
            );
        }
    }

    #[test]
    fn message_menu_reports_once_and_offers_both_report_flows() {
        let mut s = AppState::with_demo_games();
        s.switch_room(Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        let me = s.discord.home.me.as_ref().map(|m| m.id.clone());
        let msg = s
            .discord
            .chat
            .messages_by_channel
            .get("ch-general")
            .and_then(|l| l.iter().find(|m| Some(&m.author.id) != me.as_ref()))
            .cloned()
            .expect("someone else's message");
        s.open_context_menu(
            crate::state::ContextMenuTarget::DiscordMessage {
                channel_id: "ch-general".into(),
                guild_id: s.discord.active_guild_id.clone(),
                message_id: msg.id.clone(),
                author_id: msg.author.id.clone(),
                author_name: msg.display_name().to_string(),
                content: msg.content.clone(),
                mine: false,
                pinned: msg.pinned,
            },
            500.0,
            300.0,
        );
        let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        for i in 0..=30 {
            rt.frame(i as f64 / 60.0);
        }
        let keys: Vec<String> = rt
            .elements()
            .iter()
            .filter(|e| e.role == "menuitem" && !e.exiting)
            .filter_map(|e| e.key.clone())
            .collect();
        let mut seen = std::collections::HashSet::new();
        for k in &keys {
            assert!(
                seen.insert(k.clone()),
                "menu key {k} appears twice: {keys:?}"
            );
        }
        let reports = rt
            .elements()
            .iter()
            .filter(|e| e.role == "menuitem" && e.label.as_deref() == Some("Report message"))
            .count();
        assert_eq!(reports, 1, "Report message is listed once");
        Run::tap(&mut rt, "dc-msg-report");
        for i in 31..=50 {
            rt.frame(i as f64 / 60.0);
        }
        assert!(rt.presented("dc-msg-report-discord").is_some());
        assert!(rt.presented("dc-msg-report-quick").is_some());
        Run::tap(&mut rt, "dc-msg-report-quick");
        rt.frame(1.0);
        assert!(rt.state.discord.chat.report_dialog.is_some());
    }

    #[test]
    fn servers_live_in_a_left_rail_of_forty_px_circles() {
        let state = demo_discord_state(false);
        let mut rt = Runtime::new(state, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (rail, _) = rt.presented("dc-rail").expect("dc-rail");
        assert!(
            rail[0].abs() <= 0.5 && (rail[2] - super::RAIL_W).abs() <= 0.5,
            "server rail must sit at the left edge, {}pt wide: {rail:?}",
            super::RAIL_W
        );
        let (home, _) = rt.presented("dc-place-home").expect("home");
        assert!(
            ((home[0] + home[2] * 0.5) - (super::RAIL_PAD_X + super::RAIL_FACE * 0.5)).abs() <= 0.5
                && ((home[1] + home[3] * 0.5) - (exo_kit::TOP_BAR_H + super::RAIL_FACE * 0.5))
                    .abs()
                    <= 0.5,
            "home is the first circle at the page origin: {home:?}"
        );
        for key in ["dc-guild-tile-g-exo-face", "dc-guild-tile-g-hw-face"] {
            let (r, _) = rt.presented(key).unwrap_or_else(|| panic!("missing {key}"));
            assert!(
                (r[2] - super::RAIL_FACE).abs() <= 0.5 && (r[3] - super::RAIL_FACE).abs() <= 0.5,
                "{key} must be a {}pt circle: {r:?}",
                super::RAIL_FACE
            );
            assert!(
                ((r[0] + r[2] * 0.5) - (home[0] + home[2] * 0.5)).abs() <= 0.5 && r[1] > home[1],
                "{key} must stack under Home: {r:?} home {home:?}"
            );
        }
        let (add, _) = rt.presented("dc-band-add-server").expect("add server");
        let (hw, _) = rt
            .presented("dc-guild-tile-g-hw-face")
            .expect("last server");
        assert!(add[1] > hw[1], "Add a server follows the servers");
        let (list, _) = rt.presented("dc-dm-sidebar").expect("list column");
        assert!(
            (list[0] - (super::RAIL_W + 1.0)).abs() <= 0.5
                && (list[2] - super::LIST_W).abs() <= 0.5,
            "list column follows the rail divider: {list:?}"
        );
    }

    #[test]
    fn selected_server_shows_a_left_edge_pill_and_rail_slots_do_not_shift() {
        let state = demo_discord_state(true);
        let mut rt = Runtime::new(state, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let keys = [
            "dc-place-home",
            "dc-guild-tile-g-exo",
            "dc-folder-f-games",
            "dc-band-add-server",
        ];
        let centre = |rt: &Runtime<AppState>, k: &str| {
            let r = rt.presented(k).unwrap_or_else(|| panic!("missing {k}")).0;
            (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
        };
        let before: Vec<(f32, f32)> = keys.iter().map(|k| centre(&rt, k)).collect();

        Run::tap(&mut rt, "dc-guild-tile-g-exo");
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        assert_eq!(rt.state.discord.place, DiscordPlace::Servers);
        assert_eq!(rt.state.discord.active_guild_id.as_deref(), Some("g-exo"));

        for (i, k) in keys.iter().enumerate() {
            let after = centre(&rt, k);
            assert!(
                (before[i].0 - after.0).abs() <= 0.5 && (before[i].1 - after.1).abs() <= 0.5,
                "rail slot {k} moved from {:?} to {after:?}",
                before[i]
            );
        }
        let (rail, _) = rt.presented("dc-rail").expect("rail");
        let at_left = |w: f32, h: f32| {
            rt.instances
                .iter()
                .filter(|i| {
                    (i.rect[0] - rail[0]).abs() <= 0.5
                        && (i.rect[2] - w).abs() <= 0.5
                        && (i.rect[3] - h).abs() <= 0.5
                })
                .count()
        };
        assert_eq!(
            at_left(
                super::discord_look::RAIL_PILL_W,
                super::discord_look::RAIL_INDICATOR_SELECTED_H
            ),
            1,
            "the selected server paints one 4x40 white rect on the rail's edge"
        );
        assert!(
            at_left(
                super::discord_look::RAIL_PILL_W,
                super::discord_look::RAIL_INDICATOR_UNREAD_H
            ) >= 1,
            "an unread server paints its 8 px pill on the rail's edge"
        );
        let rings = rt
            .instances
            .iter()
            .filter(|i| {
                i.params[1] == rune::render::KIND_RECT
                    && i.border[0] > 0.9
                    && i.rect[2] > super::RAIL_FACE + 4.0
                    && i.rect[2] < super::RAIL_FACE + 16.0
            })
            .count();
        assert_eq!(rings, 0, "no white ring around the selected server");
    }

    #[test]
    fn dm_rows_show_the_presence_line_and_no_preview_or_date() {
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let mut s = demo_discord_state(true);
            s.open_discord_place(DiscordPlace::Messages);
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            for id in ["dm-ada", "dm-squad", "dm-mina"] {
                let (row, _) = rt
                    .presented(&format!("dc-dm-{id}"))
                    .unwrap_or_else(|| panic!("{w}x{h}: {id} is a row"));
                assert!(
                    (row[3] - super::DM_ROW_H).abs() <= 0.5,
                    "{w}x{h}: {id} is {} tall, Phoenix's rows are {}: {row:?}",
                    row[3],
                    super::DM_ROW_H
                );
                let (line, _) = rt
                    .presented(&format!("dc-dm-sub-{id}"))
                    .unwrap_or_else(|| panic!("{w}x{h}: {id} shows its presence line"));
                assert!(
                    line[1] >= row[1] && line[1] + line[3] <= row[1] + row[3] + 0.5,
                    "{w}x{h}: {id}'s presence line sits inside its row: {line:?} {row:?}"
                );
            }
            assert!(
                rt.presented("dc-dm-meta-dm-mina").is_none(),
                "{w}x{h}: a quiet conversation carries no date column"
            );
            assert!(
                rt.presented("dc-dm-meta-dm-ada").is_some(),
                "{w}x{h}: an unread conversation keeps its mentions badge"
            );
        }
    }

    #[test]
    fn dm_and_member_rows_draw_the_nameplate_style_and_server_tag() {
        let inside = |w: f32, h: f32, key: &str, row: [f32; 4], part: [f32; 4]| {
            assert!(
                part[0] >= row[0] - 0.5 && part[0] + part[2] <= row[0] + row[2] + 0.5,
                "{w}x{h}: {key} stays inside its row: {part:?} {row:?}"
            );
            assert!(
                part[1] >= row[1] - 0.5 && part[1] + part[3] <= row[1] + row[3] + 0.5,
                "{w}x{h}: {key} stays inside its row's height: {part:?} {row:?}"
            );
        };
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let mut dm_state = demo_discord_state(true);
            dm_state.open_discord_place(DiscordPlace::Messages);
            let mut rt = Runtime::new(dm_state, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let (row, _) = rt.presented("dc-dm-dm-ada").expect("Ada's conversation");
            for key in ["dc-dm-plate-dm-ada", "dc-dm-tag-dm-ada"] {
                let (part, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{w}x{h}: {key} is drawn"));
                inside(w, h, key, row, part);
            }
            let (line, _) = rt.presented("dc-dm-sub-dm-ada").expect("presence line");
            let (tag, _) = rt.presented("dc-dm-tag-dm-ada").expect("tag");
            assert!(
                tag[1] + tag[3] <= line[1] + 0.5,
                "{w}x{h}: the server tag rides on the name line, above the presence line: {tag:?} {line:?}"
            );

            let mut server_state = demo_discord_state(true);
            server_state.open_discord_guild("g-exo");
            server_state.open_discord_channel("ch-general");
            server_state.discord.show_members = true;
            let mut rt = Runtime::new(server_state, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let (row, _) = rt.presented("dc-mem-200001").expect("Ada's member row");
            for key in ["dc-mem-plate-200001", "dc-mem-tag-200001"] {
                let (part, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{w}x{h}: {key} is drawn"));
                inside(w, h, key, row, part);
            }
        }
    }

    #[test]
    fn member_rows_pill_bots_as_apps_and_check_only_the_verified_ones() {
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let mut s = demo_discord_state(true);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
            s.discord.show_members = true;
            let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let pill = |key: &str| {
                let (rect, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{w}x{h}: {key} is drawn"));
                let fill = rt
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key))
                    .map(|e| e.fill);
                (rect, fill)
            };
            let (checked, checked_fill) = pill("dc-mem-app-200006");
            let (plain, plain_fill) = pill("dc-mem-app-200008");
            let accent = exo_kit::hex(0x0058_65f2, 1.0);
            for (rect, fill) in [(checked, checked_fill), (plain, plain_fill)] {
                assert!(
                    (rect[3] - 16.0).abs() <= 0.5,
                    "{w}x{h}: Phoenix's APP tag is 16 px tall: {rect:?}"
                );
                assert_eq!(fill, Some(accent), "{w}x{h}: the APP tag is Discord's blue");
            }
            assert!(
                checked[2] > plain[2] + 8.0,
                "{w}x{h}: the verified tag carries the check, so it is wider: {checked:?} {plain:?}"
            );
            let (row, _) = rt.presented("dc-mem-200008").expect("bot row");
            assert!(
                plain[0] >= row[0] && plain[0] + plain[2] <= row[0] + row[2] + 0.5,
                "{w}x{h}: the APP tag sits inside the member row: {plain:?} {row:?}"
            );
            assert!(
                rt.presented("dc-mem-check-200006").is_none(),
                "{w}x{h}: a bot's check lives inside the APP tag, not beside the name"
            );
        }
    }

    #[test]
    #[ignore = "writes real GPU proof PNGs of the Discord lists to EXO_PROOF_DIR"]
    fn render_discord_lists_proof() {
        use exo_kit::proof::Proof;
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let mut proof = Proof::new();
        for (tag, (w, h)) in [
            ("1920x1080", (1920u32, 1080u32)),
            ("2560x1440", (2560u32, 1440u32)),
        ] {
            let mut s = demo_discord_state(true);
            s.open_discord_place(DiscordPlace::Messages);
            let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
            exo_kit::proof::settle(&mut rt);
            proof.save(
                &mut rt,
                (w, h),
                &out_dir.join(format!("discord-dm-list-{tag}.png")),
            );

            let mut s = demo_discord_state(true);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
            s.discord.show_members = true;
            let mut rt = Proof::runtime(s, shell::view, (w as f32, h as f32), 1.0);
            exo_kit::proof::settle(&mut rt);
            proof.save(
                &mut rt,
                (w, h),
                &out_dir.join(format!("discord-member-apps-{tag}.png")),
            );
        }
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
                }),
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
            dm_id: None,
        });
        state.discord = dc;
        state.switch_room(Room::Discord);
        state
    }

    #[test]
    fn back_and_forward_walk_the_discord_history() {
        let mut s = demo_discord_state(false);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        s.open_discord_channel("ch-builds");
        s.open_discord_dm("dm-ada");
        assert_eq!(s.discord.active_dm_id.as_deref(), Some("dm-ada"));

        assert!(s.discord_nav_back());
        assert_eq!(s.discord.place, DiscordPlace::Servers);
        assert_eq!(s.discord.active_guild_id.as_deref(), Some("g-exo"));
        assert_eq!(s.discord.active_channel_id.as_deref(), Some("ch-builds"));
        assert!(s.discord_nav_back());
        assert_eq!(s.discord.active_channel_id.as_deref(), Some("ch-general"));
        assert!(!s.discord_nav_back(), "history stops at its oldest entry");

        assert!(s.discord_nav_forward());
        assert_eq!(s.discord.active_channel_id.as_deref(), Some("ch-builds"));
        assert!(s.discord_nav_forward());
        assert_eq!(s.discord.active_dm_id.as_deref(), Some("dm-ada"));
        assert!(
            !s.discord_nav_forward(),
            "history stops at its newest entry"
        );

        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-clips");
        s.open_discord_channel("ch-general");
        assert!(s.discord_nav_back());
        assert_eq!(s.discord.active_channel_id.as_deref(), Some("ch-clips"));
    }

    #[test]
    fn alt_left_and_right_walk_the_discord_history() {
        let state = demo_discord_state(false);
        let mut rt = Runtime::new(state, shell::view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.update(|s, _| {
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
            s.open_discord_channel("ch-builds");
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let alt = |key| rune::KeyEvent {
            key,
            mods: rune::Mods {
                alt: true,
                ..rune::Mods::default()
            },
        };
        rt.on_key = Some(crate::on_key);
        rt.key(alt(rune::Key::Left));
        rt.frame(2.0 / 60.0);
        assert_eq!(
            rt.state.discord.active_channel_id.as_deref(),
            Some("ch-general")
        );
        rt.key(alt(rune::Key::Right));
        rt.frame(3.0 / 60.0);
        assert_eq!(
            rt.state.discord.active_channel_id.as_deref(),
            Some("ch-builds")
        );
    }

    #[test]
    fn discord_header_tools_all_act_and_dead_controls_are_gone() {
        let state = demo_discord_state(false);
        let mut rt = Runtime::new(state, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
        rt.update(|s, _| {
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let keys: Vec<String> = rt.elements().iter().filter_map(|e| e.key.clone()).collect();
        for gone in ["dc-band-inbox", "dc-hdr-hide-profile", "dc-composer-gift"] {
            assert!(
                !keys.iter().any(|k| k == gone),
                "{gone} has no feature behind it and must not be drawn"
            );
        }

        Run::tap(&mut rt, "dc-hdr-notify");
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        assert!(
            rt.state.context_menu.as_ref().is_some_and(|c| matches!(
                c.target,
                crate::state::ContextMenuTarget::DiscordChannel { .. }
            )),
            "the bell opens the channel notification menu"
        );
        rt.update(|s, _| s.close_context_menu());
        rt.frame(3.0 / 60.0);

        let before = rt.state.discord.show_members;
        Run::tap(&mut rt, "dc-hdr-members");
        rt.frame(4.0 / 60.0);
        assert_ne!(rt.state.discord.show_members, before);

        Run::tap(&mut rt, "dc-hdr-inbox");
        rt.frame(5.0 / 60.0);
        rt.settle_all();
        assert!(rt.state.discord.inbox_open, "the inbox button opens it");

        rt.update(|s, _| s.discord.inbox_open = false);
        for step in 0..8 {
            rt.frame(5.0 + f64::from(step) / 60.0);
            rt.settle_all();
        }
        Run::tap(&mut rt, "dc-hdr-threads");
        rt.frame(6.0 / 60.0);
        rt.settle_all();
        assert!(
            rt.state.discord.threads_open,
            "the Threads button opens the threads popover"
        );
        assert!(
            rt.presented("dc-threads-popover").is_some(),
            "the threads popover presents under its button"
        );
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
        let mut rt = Runtime::new(state, shell::view, (2560.0, 1440.0), Env::new(true, 1.0));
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
        assert!((c0[0] - c1[0]).abs() <= 1.0, "friend rows share one column");
        assert!((c0[0] - c2[0]).abs() <= 1.0, "friend rows share one column");
        assert!(
            (c1[1] - c0[1] - super::FRIEND_ROW_H - 1.0).abs() <= 1.0,
            "friend rows keep the 62 px Phoenix pitch"
        );

        let (title, _) = rt.presented("dc-friends-title").expect("dc-friends-title");
        let (search, _) = rt
            .presented("dc-friends-search-field")
            .expect("dc-friends-search-field");
        assert!(
            (title[0] - search[0] - 24.0).abs() <= 1.0,
            "title x={} sits one 16 px icon and 8 px gap right of search x={}",
            title[0],
            search[0]
        );
        assert!(
            (title[1] + title[3]) <= search[1] + 0.5,
            "the search field sits under the 49 px header"
        );

        let (add_btn, _) = rt
            .presented("dc-add-friend-toggle")
            .expect("dc-add-friend-toggle");
        let (head, _) = rt.presented("dc-friends-head").expect("dc-friends-head");
        assert!((head[3] - 49.0).abs() <= 1.0, "header is 49 tall: {head:?}");
        assert!(
            add_btn[1] + add_btn[3] <= head[1] + head[3] + 0.5,
            "Add Friend sits in the header: {add_btn:?}"
        );

        let (active, _) = rt.presented("dc-active-now").expect("dc-active-now");
        let (body, _) = rt.presented("dc-body").expect("dc-body");
        assert!(
            (active[2] - super::ACTIVE_NOW_W).abs() <= 1.0,
            "the Active now column is 420 wide, got {}",
            active[2]
        );
        assert!(
            (body[0] + body[2] - active[0] - active[2]).abs() <= 1.0,
            "the column is flush with the page's right edge: body {body:?} active {active:?}"
        );
        let (card, _) = rt
            .presented("dc-active-200001-tile")
            .expect("an Active now card");
        assert!(
            (card[3] - super::ACTIVE_CARD_H).abs() <= 1.0,
            "active cards are 134 tall: {card:?}"
        );

        let (me_trigger, _) = rt.presented("dc-me-trigger").expect("dc-me-trigger");
        let (dm_first, _) = rt.presented("dc-dm-dm-ada").expect("dc-dm-dm-ada");
        assert!(
            (me_trigger[0] - 2.0 * super::USER_PANEL_INSET).abs() <= 1.0,
            "me-trigger x={} must sit 8px inside the floating user panel",
            me_trigger[0]
        );
        assert!(
            (dm_first[0] - (super::RAIL_W + 1.0 + super::LIST_ROW_PAD)).abs() <= 1.0,
            "first DM x={} must inset {} from the sidebar edge",
            dm_first[0],
            super::LIST_ROW_PAD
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
                Run::tap(rt, "dc-friends-tab-online")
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
            run.act("type a message", |rt| {
                rt.update(|s, _| s.discord.chat.composer.text = "Ready for queue".into());
            });
            run.step();
            run.act("send message", |rt| Run::tap(rt, "dc-composer-send"));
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
        assert_eq!(
            rt.state.discord.friends_tab,
            crate::discord_state::DiscordFriendsTab::AddFriend
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("dc-add-friend-input") && e.focused),
            "the inline Add Friend view should focus its field when selected"
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(7.0 / 60.0);
        assert_eq!(
            rt.state.discord.friends_tab,
            crate::discord_state::DiscordFriendsTab::Online
        );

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

    fn proof_art(s: &mut AppState) {
        use crate::image_cache::{CacheRoom, bucket_dim};
        let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 512 << 20);
        let dir = std::env::var("EXO_PROOF_ART")
            .ok()
            .map(std::path::PathBuf::from);
        let load = |name: &str, max_w: u32| -> Option<rune::Image> {
            let img = image::open(dir.as_ref()?.join(name)).ok()?.to_rgba8();
            let img = if img.width() > max_w {
                let h = max_w * img.height() / img.width();
                image::imageops::resize(&img, max_w, h, image::imageops::FilterType::Triangle)
            } else {
                img
            };
            let out = cache.rgba(img.width(), img.height(), img.into_raw());
            let _ = out.wait();
            Some(out)
        };
        let put = |s: &AppState, url: &str, img: &rune::Image, reqs: &[f32]| {
            for req in reqs {
                let dim = bucket_dim(*req);
                let key = format!(
                    "rem:{}@{dim:.0}",
                    exo_rpc::remote_art::canonical_cache_key(url)
                );
                s.images
                    .borrow_mut()
                    .insert(key, Some(img.clone()), CacheRoom::Discord, dim, 1.0);
            }
        };
        let art_url =
            |name: &str, kind: &str| format!("https://cdn.discordapp.com/proof/{name}/{kind}.jpg");
        let games = [
            ("demo:cs2", "cs2", "730"),
            ("demo:cyberpunk", "cyberpunk", "1091500"),
            ("demo:elden", "elden", "1245620"),
            ("demo:apex", "apex", "1172470"),
            ("demo:hollow", "hollow", "367520"),
            ("demo:bg3", "bg3", "1086940"),
            ("demo:hades2", "hades2", "1145350"),
        ];
        for (id, name, app) in games {
            if let Some(g) = s.games.iter_mut().find(|g| g.id == id)
                && g.steam_logo_url().is_none()
            {
                g.launch_target = Some(format!("steam://rungameid/{app}"));
            }
            if let Some(url) = s
                .games
                .iter()
                .find(|g| g.id == id)
                .and_then(|g| g.steam_logo_url())
                && let Some(img) = load(&format!("{name}-logo.png"), 640)
            {
                put(s, &url, &img, &[640.0]);
            }
            let hero = load(&format!("{name}-library_hero.jpg"), 1280);
            let cover = load(&format!("{name}-library_600x900.jpg"), 128);
            let hero_url = art_url(name, "hero");
            let cover_url = art_url(name, "cover");
            if let Some(ref img) = hero {
                put(s, &hero_url, img, &[640.0]);
            }
            if let Some(ref img) = cover {
                put(s, &cover_url, img, &[64.0]);
            }
            if let Some(g) = s.games.iter_mut().find(|g| g.id == id) {
                g.hero_url = hero.is_some().then(|| hero_url.clone());
                g.cover_url = cover.is_some().then(|| cover_url.clone());
            }
        }
        {
            let (w, h) = (300u32, 300u32);
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let t = (x + y) as f32 / (w + h) as f32;
                    rgba.extend_from_slice(&[
                        (40.0 + 180.0 * t) as u8,
                        (30.0 + 40.0 * (1.0 - t)) as u8,
                        (120.0 + 100.0 * (1.0 - t)) as u8,
                        255,
                    ]);
                }
            }
            let album = cache.rgba(w, h, rgba);
            let _ = album.wait();
            let url = "https://i.scdn.co/image/proof-album";
            put(s, url, &album, &[640.0, 64.0]);
            if let Some(f) = s.discord.friends.iter_mut().find(|f| f.id == "200004")
                && let Some(ref mut rich) = f.rich
            {
                rich.image = Some(url.into());
            }
        }
        let extra = [("balatro", "200011")];
        for (name, friend) in extra {
            if let Some(img) = load(&format!("{name}-library_hero.jpg"), 1280) {
                let url = art_url(name, "hero");
                put(s, &url, &img, &[640.0, 64.0]);
                if let Some(f) = s.discord.friends.iter_mut().find(|f| f.id == friend)
                    && let Some(ref mut rich) = f.rich
                {
                    rich.image = Some(url);
                }
            }
        }
        let icons = [("g-fps", "cs2"), ("g-indie", "hollow"), ("g-hw", "sekiro")];
        for (gid, name) in icons {
            if let Some(img) = load(&format!("{name}-library_600x900.jpg"), 128) {
                let url = art_url(name, "icon");
                put(s, &url, &img, &[64.0]);
                if let Some(g) = s.discord.home.guilds.iter_mut().find(|g| g.id == gid) {
                    g.icon = Some(url);
                }
            }
        }
        if let Some(img) = load("witcher-library_hero.jpg", 1280) {
            let url = art_url("witcher", "banner");
            put(s, &url, &img, &[640.0]);
            if let Some(g) = s.discord.home.guilds.iter_mut().find(|g| g.id == "g-exo") {
                g.banner = Some(url);
            }
        }
        s.image_cache = Some(cache);
    }

    fn proof_state() -> AppState {
        let mut s = demo_discord_state(true);
        s.games = AppState::with_demo_games().games;
        if let Some(sol) = s.discord.friends.iter_mut().find(|f| f.id == "200004") {
            sol.rich = Some(DiscordRich {
                activity_type: 2,
                name: "Spotify".into(),
                details: Some("Midnight City".into()),
                state: Some("M83".into()),
                start: Some(1_764_500_000_000),
                end: None,
                sync_id: None,
                uri: None,
                image: None,
            });
        }
        proof_art(&mut s);
        s
    }

    fn render_discord_proof_inner() {
        use rune::render::{Gpu, Offscreen};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);
        let dpi = std::cell::Cell::new(1.0_f32);
        let mut capture_with =
            |name: &str, (w, h): (u32, u32), s: AppState, prep: &dyn Fn(&mut Runtime<AppState>)| {
                let text_sys =
                    rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
                let d = dpi.get();
                let mut rt = Runtime::with_text(
                    s,
                    shell::view,
                    (w as f32 / d, h as f32 / d),
                    Env::new(true, d),
                    text_sys,
                );
                exo_kit::proof::as_window(&mut rt);
                rt.frame(0.0);
                rt.frame(1.0 / 60.0);
                rt.settle_all();
                for i in 2..=6 {
                    rt.frame(i as f64 / 60.0);
                    rt.settle_all();
                }
                prep(&mut rt);
                for i in 7..=90 {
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
            let mut s = proof_state();
            s.discord.voice.state = "connected".into();
            s.discord.voice.guild_id = Some("g-exo".into());
            s.discord.voice.channel_id = Some("vc-lounge".into());
            s
        };
        let all_state = || {
            let mut s = proof_state();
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
                dm_id: None,
            });
            s
        };
        let channel_state = || {
            let mut s = proof_state();
            s.open_discord_guild("g-exo");
            s.discord.voice.state = "connected".into();
            s.discord.voice.guild_id = Some("g-exo".into());
            s.discord.voice.channel_id = Some("vc-lounge".into());
            let ids: Vec<String> = s
                .discord
                .chat
                .messages_by_channel
                .get("ch-general")
                .map(|l| l.iter().map(|m| m.id.clone()).collect())
                .unwrap_or_default();
            if ids.len() >= 2 {
                s.discord
                    .chat
                    .unread_marker
                    .insert("ch-general".into(), ids[ids.len() - 2].clone());
            }
            s.discord.chat.typing_by_channel.insert(
                "ch-general".into(),
                ("Kai".into(), std::time::Instant::now()),
            );
            s
        };
        let hover_last = |rt: &mut Runtime<AppState>| {
            let last = rt
                .state
                .discord
                .chat
                .messages_by_channel
                .get("ch-general")
                .and_then(|l| l.last())
                .map(|m| m.id.clone());
            if let Some(mid) = last
                && let Some((r, _)) = rt.presented(&format!("dc-msg-row-{mid}"))
            {
                rt.pointer_move(r[0] + r[2] * 0.3, r[1] + r[3] * 0.6);
                for i in 0..20 {
                    rt.frame(0.2 + i as f64 / 60.0);
                }
                if let Some((q, _)) = rt.presented(&format!("dc-msg-reply-{mid}")) {
                    rt.pointer_move(q[0] + q[2] * 0.5, q[1] + q[3] * 0.5);
                }
            }
        };
        let dm_state = || {
            let mut s = proof_state();
            s.open_discord_dm("dm-ada");
            s
        };
        let none = |_: &mut Runtime<AppState>| {};
        let mix_state = || {
            let mut s = home_state();
            for f in s.discord.friends.iter_mut() {
                match f.name.as_str() {
                    "Tess" => {
                        f.activity = Some("-_-".into());
                        f.activity_type = Some(4);
                        f.rich = None;
                    }
                    "Juno" => {
                        f.activity = Some("Quiet Little Game".into());
                        f.activity_type = Some(0);
                        f.rich = Some(DiscordRich {
                            activity_type: 0,
                            name: "Quiet Little Game".into(),
                            details: Some("Chapter 2".into()),
                            ..Default::default()
                        });
                    }
                    _ => {}
                }
            }
            s
        };
        let dock_state = || {
            let mut s = channel_state();
            s.discord.voice_ui.camera_on = true;
            s.discord.voice_ui.golive_state = "live".into();
            s
        };
        let large_state = || {
            let mut s = channel_state();
            s.settings.text_size = Some("large".into());
            s
        };
        let toggles_state = || {
            let mut s = dock_state();
            s.discord.voice.muted = true;
            s.discord.voice.deafened = true;
            s
        };
        let pins_state = || {
            let mut s = toggles_state();
            s.discord.chat.drawer = ChatDrawer::Pins;
            s
        };
        let soundboard_state = || {
            let mut s = toggles_state();
            s.discord.voice_ui.panel = VoicePanel::Soundboard;
            s
        };
        let stage_state = || {
            let mut s = toggles_state();
            s.open_discord_channel("vc-lounge");
            s.discord.voice.state = "connected".into();
            s.discord.voice.guild_id = Some("g-exo".into());
            s.discord.voice.channel_id = Some("vc-lounge".into());
            s.discord.voice_ui.show_voice_chat = true;
            s
        };
        let stage_soundboard_state = || {
            let mut s = stage_state();
            s.discord.voice_ui.panel = VoicePanel::Soundboard;
            s
        };
        let picker_state = || {
            let mut s = channel_state();
            s.discord.chat.picker.open_for_composer = true;
            s
        };

        for (tag, dims) in [
            ("1920x1080", (1920, 1080)),
            ("1280x800", (1280, 800)),
            ("2560x1440", (2560, 1440)),
        ] {
            capture_with(
                &format!("discord-friends-mix-{tag}.png"),
                dims,
                mix_state(),
                &none,
            );
            capture_with(
                &format!("discord-dock-live-{tag}.png"),
                dims,
                dock_state(),
                &none,
            );
            capture_with(
                &format!("discord-members-{tag}.png"),
                dims,
                {
                    let mut s = channel_state();
                    s.discord.show_members = true;
                    s.discord.members_overlay = false;
                    s
                },
                &none,
            );
            for (name, state) in [
                ("toggles", toggles_state()),
                ("toggles-pins", pins_state()),
                ("toggles-soundboard", soundboard_state()),
                ("toggles-stage", stage_state()),
                ("toggles-stage-soundboard", stage_soundboard_state()),
            ] {
                capture_with(&format!("discord-{name}-{tag}.png"), dims, state, &none);
            }
            dpi.set(1.25);
            capture_with(
                &format!("discord-large-125-{tag}.png"),
                dims,
                large_state(),
                &none,
            );
            dpi.set(1.0);
            capture_with(
                &format!("discord-emoji-picker-{tag}.png"),
                dims,
                picker_state(),
                &none,
            );
            let (fw, fh) = (dims.0 as f32, dims.1 as f32);
            for (corner, x, y) in [
                ("tl", 6.0, 12.0),
                ("tr", fw - 6.0, 60.0),
                ("bl", 6.0, fh - 6.0),
                ("br", fw - 6.0, fh - 6.0),
            ] {
                capture_with(
                    &format!("discord-menu-edge-{corner}-{tag}.png"),
                    dims,
                    channel_state(),
                    &move |rt| {
                        rt.update(move |s, _| {
                            let Some(msg) = s
                                .discord
                                .chat
                                .messages_by_channel
                                .get("ch-general")
                                .and_then(|l| l.first())
                                .cloned()
                            else {
                                return;
                            };
                            s.open_context_menu(
                                crate::state::ContextMenuTarget::DiscordMessage {
                                    channel_id: "ch-general".into(),
                                    guild_id: Some("g-exo".into()),
                                    message_id: msg.id.clone(),
                                    author_id: msg.author.id.clone(),
                                    author_name: msg.display_name().to_string(),
                                    content: msg.content.clone(),
                                    mine: false,
                                    pinned: msg.pinned,
                                },
                                x,
                                y,
                            );
                        });
                    },
                );
            }
            capture_with(
                &format!("discord-home-{tag}.png"),
                dims,
                home_state(),
                &none,
            );
            capture_with(
                &format!("discord-home-hover-{tag}.png"),
                dims,
                home_state(),
                &|rt| {
                    if let Some((r, _)) = rt.presented("dc-friend-200002") {
                        rt.pointer_move(r[0] + 40.0, r[1] + r[3] * 0.5);
                    }
                },
            );
            capture_with(
                &format!("discord-home-all-{tag}.png"),
                dims,
                all_state(),
                &none,
            );
            capture_with(
                &format!("discord-channel-{tag}.png"),
                dims,
                channel_state(),
                &hover_last,
            );
            capture_with(&format!("discord-dm-{tag}.png"), dims, dm_state(), &none);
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
                        if let Some((r, _)) = rt.presented(&format!("dc-msg-row-{mid}")) {
                            rt.pointer_move(r[0] + r[2] * 0.3, r[1] + r[3] * 0.6);
                        }
                        for i in 0..20 {
                            rt.frame(0.2 + i as f64 / 60.0);
                        }
                        Run::tap(rt, &format!("dc-msg-more-{mid}"));
                    }
                },
            );
            capture_with(
                &format!("discord-menu-top-{tag}.png"),
                dims,
                channel_state(),
                &|rt| {
                    let head = rt
                        .presented("dc-channel-header")
                        .map(|(r, _)| r[1] + r[3])
                        .unwrap_or(0.0);
                    let ids: Vec<String> = rt
                        .state
                        .discord
                        .chat
                        .messages_by_channel
                        .get("ch-general")
                        .map(|l| l.iter().map(|m| m.id.clone()).collect())
                        .unwrap_or_default();
                    let top = ids
                        .iter()
                        .filter_map(|id| {
                            let (r, _) = rt.presented(&format!("dc-msg-row-{id}"))?;
                            (r[1] >= head).then(|| (r, id.clone()))
                        })
                        .min_by(|a, b| a.0[1].total_cmp(&b.0[1]));
                    if let Some((r, mid)) = top {
                        rt.pointer_move(r[0] + r[2] * 0.3, r[1] + r[3] * 0.5);
                        for i in 0..20 {
                            rt.frame(0.2 + i as f64 / 60.0);
                        }
                        Run::tap(rt, &format!("dc-msg-more-{mid}"));
                    }
                },
            );
            capture_with(
                &format!("discord-signed-out-{tag}.png"),
                dims,
                {
                    let mut s = proof_state();
                    s.discord.status.state = "signedOut".into();
                    s.discord.status.signed_in = false;
                    s.discord.home.me = None;
                    s
                },
                &none,
            );
            capture_with(
                &format!("discord-connecting-{tag}.png"),
                dims,
                {
                    let mut s = proof_state();
                    s.discord.status.state = "connecting".into();
                    s.discord.home.me = None;
                    s.discord.status.signed_in = true;
                    s
                },
                &none,
            );
            capture_with(
                &format!("discord-loading-channels-{tag}.png"),
                dims,
                {
                    let mut s = proof_state();
                    s.open_discord_guild("g-hw");
                    s.discord.channels_by_guild.remove("g-hw");
                    s
                },
                &none,
            );
            capture_with(
                &format!("discord-friends-empty-{tag}.png"),
                dims,
                {
                    let mut s = proof_state();
                    s.discord.friends.clear();
                    s
                },
                &none,
            );
            capture_with(
                &format!("discord-text-125-{tag}.png"),
                dims,
                {
                    let mut s = channel_state();
                    s.settings.text_size = Some("large".into());
                    exo_kit::set_text_scale(1.25);
                    s
                },
                &none,
            );
            exo_kit::set_text_scale(1.0);
            capture_with(
                &format!("discord-menu-status-{tag}.png"),
                dims,
                home_state(),
                &|rt| {
                    Run::tap(rt, "dc-me-trigger");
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
    fn server_rail_scrolls_reveals_selected_and_keys_walk_it() {
        let mut state = demo_discord_state_many_servers(true, 45);
        state.discord.place = DiscordPlace::Servers;
        state.discord.active_guild_id = Some("g-extra-35".into());
        let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
        let mut t = 0.0;
        rt.frame(t);
        settle_frames(&mut rt, &mut t, 6);

        let inside = |rt: &Runtime<AppState>, key: &str| {
            let (list, _) = rt.presented("dc-rail-list").expect("dc-rail-list");
            rt.presented(key).is_some_and(|(r, _)| {
                r[1] >= list[1] - 1.0 && r[1] + r[3] <= list[1] + list[3] + 1.0
            })
        };
        assert!(
            inside(&rt, "dc-guild-tile-g-extra-35"),
            "the selected server must be scrolled into the rail on open"
        );

        rt.update(|s, _| s.open_discord_guild("g-exo"));
        settle_frames(&mut rt, &mut t, 6);
        assert!(
            inside(&rt, "dc-guild-tile-g-exo"),
            "switching servers reveals the new selection"
        );

        let (list, _) = rt.presented("dc-rail-list").expect("dc-rail-list");
        let (wx, wy) = (list[0] + list[2] * 0.5, list[1] + list[3] * 0.5);
        let y0 = rt.presented("dc-guild-tile-g-exo").map(|(r, _)| r[1]);
        rt.wheel_xy(wx, wy, 0.0, -360.0);
        settle_frames(&mut rt, &mut t, 6);
        let y1 = rt.presented("dc-guild-tile-g-exo").map(|(r, _)| r[1]);
        assert!(
            match (y0, y1) {
                (Some(a), Some(b)) => b < a - 100.0,
                (Some(_), None) => true,
                _ => false,
            },
            "the wheel must scroll an overflowing rail: before {y0:?} after {y1:?}"
        );

        rt.update(|_, tx| tx.focus("dc-place-home", true));
        settle_frames(&mut rt, &mut t, 2);
        let key = |rt: &mut Runtime<AppState>, k: rune::Key| {
            rt.key(rune::KeyEvent {
                key: k,
                mods: rune::Mods::default(),
            })
        };
        let focused = |rt: &Runtime<AppState>, k: &str| {
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(k) && e.focused)
        };
        key(&mut rt, rune::Key::End);
        settle_frames(&mut rt, &mut t, 5);
        assert!(
            focused(&rt, "dc-band-add-server"),
            "End focuses the last rail item"
        );
        assert!(
            inside(&rt, "dc-band-add-server"),
            "Add a server scrolls into view"
        );
        key(&mut rt, rune::Key::Up);
        settle_frames(&mut rt, &mut t, 5);
        assert!(
            focused(&rt, "dc-guild-tile-g-extra-44"),
            "Up from Add focuses the last server"
        );
        key(&mut rt, rune::Key::Home);
        settle_frames(&mut rt, &mut t, 5);
        assert!(focused(&rt, "dc-place-home"), "Home focuses Home");
        key(&mut rt, rune::Key::Down);
        settle_frames(&mut rt, &mut t, 5);
        assert!(
            focused(&rt, "dc-guild-tile-g-exo"),
            "Down from Home focuses the first server"
        );
        assert!(inside(&rt, "dc-guild-tile-g-exo"));

        Run::tap(&mut rt, "dc-folder-f-games");
        settle_frames(&mut rt, &mut t, 4);
        assert!(rt.presented("dc-folder-open-f-games").is_some());
        assert!(rt.presented("dc-guild-tile-g-fps").is_some());
        Run::tap(&mut rt, "dc-folder-toggle-f-games");
        settle_frames(&mut rt, &mut t, 4);
        assert!(rt.presented("dc-folder-f-games").is_some());
        assert!(rt.presented("dc-guild-tile-g-fps").is_none());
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
        use rune::render::{Gpu, Offscreen};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);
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
                exo_kit::proof::as_window(&mut rt);
                let mut t = 0.0;
                rt.frame(t);
                settle_frames(&mut rt, &mut t, 5);
                prep(&mut rt, &mut t);
                settle_frames(&mut rt, &mut t, 5);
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

        for (tag, dims) in [
            ("1280x800", (1280, 800)),
            ("1920x1080", (1920, 1080)),
            ("2560x1440", (2560, 1440)),
        ] {
            capture(&format!("rail-start-{tag}.png"), dims, &|_, _| {});
            capture(&format!("rail-end-{tag}.png"), dims, &|rt, t| {
                rt.update(|_, tx| tx.focus("dc-place-home", true));
                settle_frames(rt, t, 2);
                rt.key(rune::KeyEvent {
                    key: rune::Key::End,
                    mods: rune::Mods::default(),
                });
                settle_frames(rt, t, 5);
            });
        }
    }

    fn demo_discord_state_hover_voice(reduce_motion: bool) -> AppState {
        let mut state = demo_discord_state(reduce_motion);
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
        {
            let state = demo_discord_state_hover_voice(true);
            let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            let mut t = 0.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 4);

            let folder_key = "dc-folder-f-games";
            assert!(
                rt.elements().iter().any(|e| {
                    e.key.as_deref() == Some("dc-guild-tile-g-exo")
                        && e.label.as_deref() == Some("Exo HQ, 3 in voice")
                }),
                "server icon label must include voice summary"
            );
            assert!(
                rt.elements().iter().any(|e| {
                    e.key.as_deref() == Some("dc-guild-tile-g-hw")
                        && e.label.as_deref() == Some("Hardware & Tuning")
                }),
                "quiet server icon label must stay plain name"
            );
            assert!(
                rt.elements().iter().any(|e| {
                    e.key.as_deref() == Some(folder_key)
                        && e.label.as_deref() == Some("Gaming, 11 in voice")
                }),
                "folder tile label must include combined voice summary"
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
                "card must not appear before dwell"
            );
            rt.pointer_move(900.0, 500.0);
            t += 0.40;
            rt.frame(t);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "quick pass must never open card"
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
                "card rect {card_rect:?} must stay inside 1280x800 window"
            );
            assert!(rt.presented("dc-hover-vc-g-exo-vc-lounge").is_some());
            assert!(rt.presented("dc-hover-vc-mem-vc-lounge-200001").is_some());
            assert!(rt.presented("dc-hover-vc-mem-vc-lounge-200002").is_some());
            assert!(rt.presented("dc-hover-vc-mem-vc-lounge-200004").is_some());
            assert!(
                rt.presented("dc-hover-vc-live-vc-lounge-200002").is_some(),
                "streaming member must show Live badge"
            );

            rt.pointer_move(folder_x, folder_y);
            t += 1.0 / 60.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-hover-vc-g-fps-vc-fps-squad").is_some(),
                "moving to another icon while open must switch immediately"
            );
            assert!(
                rt.presented("dc-hover-vc-more-vc-fps-squad").is_some(),
                "channel with 6 members must show +1 overflow"
            );
            assert!(
                rt.presented("dc-hover-vc-mem-vc-fps-squad-300006")
                    .is_none(),
                "6th member must be truncated behind +1"
            );
            assert!(
                rt.presented("dc-hover-vc-summary-g-indie").is_some(),
                "unopened guild in folder must show count summary"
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
                "moving pointer onto card must keep it open"
            );

            rt.pointer_move(960.0, 620.0);
            t += 0.30;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "leaving card must close after grace"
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
                "Escape must close hover card even when unfocused"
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
                "opening a context menu must hide the hover card"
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
        {
            let state = demo_discord_state_hover_voice(true);
            let mut rt = Runtime::new(state, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            let mut t = 0.0;
            rt.frame(t);
            settle_frames(&mut rt, &mut t, 3);

            rt.update(|_, tx| tx.focus("dc-place-home", true));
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
                "Tab from Home should focus first server"
            );
            assert!(
                rt.presented("dc-server-hover-card").is_some(),
                "focusing server with keyboard should open hover card"
            );

            let enter_card_key = rune::Key::Right;
            rt.key(rune::KeyEvent {
                key: enter_card_key,
                mods: rune::Mods::default(),
            });
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.elements().iter().any(|e| {
                    e.key.as_deref() == Some("dc-hover-vc-g-exo-vc-lounge") && e.focused
                }),
                "arrow into card should focus voice channel row"
            );

            rt.key(rune::KeyEvent {
                key: rune::Key::Escape,
                mods: rune::Mods::default(),
            });
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "Escape from card should close it"
            );
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some("dc-guild-tile-g-exo") && e.focused),
                "Escape from card should return focus to anchor icon"
            );

            let next_key = rune::Key::Down;
            rt.key(rune::KeyEvent {
                key: next_key.clone(),
                mods: rune::Mods::default(),
            });
            settle_frames(&mut rt, &mut t, 2);
            assert!(rt.presented("dc-hover-vc-g-fps-vc-fps-squad").is_some());

            let scroll_target = "dc-rail-list";
            let (srect, _) = rt.presented(scroll_target).expect("scroll target");
            let (sx, sy) = rect_center(srect);
            rt.wheel_xy(sx, sy, 0.0, -120.0);
            settle_frames(&mut rt, &mut t, 2);
            assert!(
                rt.presented("dc-server-hover-card").is_none(),
                "wheel scroll over strip/rail must close hover card"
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
                "Tab must leave strip/rail without trapping focus in card"
            );
        }
    }

    #[test]
    fn server_hover_card_unopened_guild_shows_cached_voice_summary_and_updates_on_changed() {
        let mut state = demo_discord_state_hover_voice(true);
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
    fn server_rail_real_wheel_event_scrolls_over_server_icon() {
        for guild_count in [19usize, 32usize] {
            let mut s = AppState::with_demo_games();
            s.settings.reduce_motion = false;
            s.chrome.window_focused = true;
            s.switch_room(Room::Discord);
            s.discord.place = DiscordPlace::Home;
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
            let (ix, iy) = rt
                .find("dc-guild-tile-gw-2")
                .expect("mounted server icon in rail");
            let y0 = rt.presented("dc-guild-tile-gw-2").expect("icon").0[1];

            rt.wheel_event(rune::WheelEvent::new(0.0, -120.0).at(ix, iy).notch(true));
            for _ in 0..25 {
                rt.frame(1.0 / 60.0);
            }
            let y1 = rt.presented("dc-guild-tile-gw-2").map(|(r, _)| r[1]);
            assert!(
                y1.is_none_or(|y| y < y0 - 15.0),
                "real wheel down over a server icon must scroll the rail (count={guild_count}, before={y0}, after={y1:?})"
            );

            rt.wheel_event(rune::WheelEvent::new(0.0, 120.0).at(ix, iy).notch(true));
            for _ in 0..25 {
                rt.frame(1.0 / 60.0);
            }
            let y2 = rt.presented("dc-guild-tile-gw-2").expect("icon back").0[1];
            assert!(
                (y2 - y0).abs() <= 1.0,
                "real wheel up must scroll the rail back (count={guild_count}, start={y0}, after={y2})"
            );
        }
    }

    #[test]
    fn rail_and_dm_list_reuse_cached_avatars_without_falling_back_to_letters() {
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
        assert!(
            rt.state.images.borrow().len() >= 10,
            "expected guild and DM avatars cached"
        );
        rt.update(|st, _| st.open_discord_guild("g19-0"));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
        for u in &guild_urls {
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
                "the rail must reuse the @64 guild icon instead of duplicating @128"
            );
        }
        for u in guild_urls.iter().take(6) {
            assert!(
                rt.state.discord_remote_image_sized(u, 64.0, 1.0).is_some(),
                "guild icon must stay loaded after opening a server: {u}"
            );
        }
        rt.update(|st, _| st.open_discord_place(DiscordPlace::Home));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
        for u in dm_urls.iter().take(6) {
            assert!(
                rt.state.discord_remote_image_sized(u, 64.0, 1.0).is_some(),
                "dm avatar must remain loaded after coming back home: {u}"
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
        use rune::render::{Gpu, Offscreen};
        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);
        let mut capture =
            |name: &str, (w, h): (u32, u32), prep: &dyn Fn(&mut Runtime<AppState>, &mut f64)| {
                let text_sys =
                    rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
                let mut state = demo_discord_state_hover_voice(true);
                state.open_discord_guild("g-exo");
                state.discord.expanded_folders.insert("f-games".into());
                let mut rt = Runtime::with_text(
                    state,
                    shell::view,
                    (w as f32, h as f32),
                    Env::new(true, 1.0),
                    text_sys,
                );
                exo_kit::proof::as_window(&mut rt);
                let mut t = 0.0;
                rt.frame(t);
                settle_frames(&mut rt, &mut t, 4);
                prep(&mut rt, &mut t);
                settle_frames(&mut rt, &mut t, 4);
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

        let cases: [(&str, DiscordServerHoverTarget, &str); 4] = [
            (
                "one-channel-streamer",
                DiscordServerHoverTarget::Guild("g-exo".into()),
                "dc-guild-tile-g-exo",
            ),
            (
                "several-channels",
                DiscordServerHoverTarget::Guild("g-fps".into()),
                "dc-guild-tile-g-fps",
            ),
            (
                "nobody-in-voice",
                DiscordServerHoverTarget::Guild("g-hw".into()),
                "dc-guild-tile-g-hw",
            ),
            (
                "folder",
                DiscordServerHoverTarget::Folder("f-games".into()),
                "dc-folder-f-games",
            ),
        ];
        for (size_tag, dims) in [
            ("1280x800", (1280, 800)),
            ("1920x1080", (1920, 1080)),
            ("2560x1440", (2560, 1440)),
        ] {
            for (tag, target, anchor) in &cases {
                capture(&format!("hover-{tag}-{size_tag}.png"), dims, &|rt, t| {
                    if matches!(target, DiscordServerHoverTarget::Folder(_)) {
                        rt.update(|s, _| {
                            s.discord.expanded_folders.remove("f-games");
                        });
                        settle_frames(rt, t, 3);
                    }
                    let target = target.clone();
                    let anchor = anchor.to_string();
                    rt.update(move |s, _| {
                        s.focus_discord_server_hover(target.clone(), anchor.clone());
                    });
                });
            }
        }
    }
    #[test]
    fn discord_nav_buttons_expose_invoke_pattern_and_readable_selected_state() {
        {
            let layout = "rail";
            let mut s = AppState::with_demo_games();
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
                    .filter(|(_, n)| n.author_id() == Some(key))
                    .map(|(_, n)| n)
                    .find(|n| n.role() == rune::accesskit::Role::Button)
                    .or_else(|| {
                        tree.nodes
                            .iter()
                            .find(|(_, n)| n.author_id() == Some(key))
                            .map(|(_, n)| n)
                    })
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
                find_by_key("dc-guild-tile-g-hw").supports_action(rune::accesskit::Action::Click),
                "[{layout}] the server tile must be invocable"
            );
            let (sx, sy) = rt.find("dc-guild-tile-g-hw").expect("server tile");
            rt.pointer_down(sx, sy);
            rt.pointer_up(sx, sy);
            rt.frame(3.0 / 60.0);
            assert_eq!(
                rt.state.discord.active_guild_id.as_deref(),
                Some("g-hw"),
                "[{layout}] invoking server tile must switch active guild"
            );

            assert!(
                rt.accessibility_action("dc-place-home", rune::accesskit::Action::Click, None),
                "[{layout}] invoking Home must succeed"
            );
            rt.frame(4.0 / 60.0);
            rt.settle_all();
            rt.frame(5.0 / 60.0);
            let _tree = rt.accessibility_tree();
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

    fn cache_activity_art(s: &mut AppState, friend_id: &str, url: &str) {
        let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 64 << 20);
        let img = cache.rgba(64, 64, vec![236u8; 64 * 64 * 4]);
        let _ = img.wait();
        let dim = crate::image_cache::bucket_dim(640.0);
        let key = format!(
            "rem:{}@{dim:.0}",
            exo_rpc::remote_art::canonical_cache_key(url)
        );
        s.images.borrow_mut().insert(
            key,
            Some(img),
            crate::image_cache::CacheRoom::Discord,
            dim,
            1.0,
        );
        s.image_cache = Some(cache);
        if let Some(f) = s.discord.friends.iter_mut().find(|f| f.id == friend_id)
            && let Some(ref mut rich) = f.rich
        {
            rich.image = Some(url.into());
        }
    }

    fn settled_room(mut s: AppState, (w, h): (f32, f32)) -> Runtime<AppState> {
        s.chrome.top_bar_width = w;
        s.chrome.window_height = h;
        let mut rt = Runtime::new(s, shell::view, (w, h), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        rt
    }

    #[test]
    fn a_wide_friends_home_keeps_the_active_now_text_off_its_art() {
        let url = "https://cdn.discordapp.com/proof/active-card/hero.jpg";
        let mut s = demo_discord_state(true);
        s.games = AppState::with_demo_games().games;
        s.switch_room(Room::Discord);
        cache_activity_art(&mut s, "200003", url);
        s.discord.friends.push(DiscordFriend {
            id: "200042".into(),
            name: "Nadia".into(),
            username: Some("nadia".into()),
            avatar: None,
            look: None,
            kind: "friend".into(),
            status: "online".into(),
            activity: Some("Dota 2".into()),
            activity_type: Some(0),
            rich: Some(DiscordRich {
                activity_type: 0,
                name: "Dota 2".into(),
                ..Default::default()
            }),
            dm_id: None,
        });
        let rt = settled_room(s, (2560.0, 1440.0));
        let (art, _) = rt
            .presented("dc-active-art-200003")
            .expect("the active card keeps art at 2560 wide");
        let (title, _) = rt
            .presented("dc-active-title-200003")
            .expect("the game title");
        assert!(
            title[0] >= art[0] + art[2] - 0.5 || title[1] >= art[1] + art[3] - 0.5,
            "the game title must sit beside or below its art, not on it: art={art:?} title={title:?}"
        );
        let (detail, _) = rt
            .presented("dc-active-detail-200003")
            .expect("the activity detail line");
        assert!(
            detail[0] >= art[0] + art[2] - 0.5 || detail[1] >= art[1] + art[3] - 0.5,
            "the activity detail must clear the art too: art={art:?} detail={detail:?}"
        );
        let (card, _) = rt.presented("dc-active-200003-tile").expect("the card");
        assert!(
            art[1] + art[3] <= card[1] + card[3] - 4.0,
            "the art stays inside the card: art={art:?} card={card:?}"
        );
        rt.presented("dc-active-title-200042")
            .expect("a game with no second line still names itself");
        assert!(
            rt.presented("dc-active-detail-200042").is_none(),
            "a detail line identical to the game title must not print"
        );
    }

    #[test]
    fn side_lists_and_the_rail_end_above_the_user_panel() {
        let mut dm = demo_discord_state(true);
        dm.discord.voice.state = "connected".into();
        dm.discord.voice.guild_id = Some("g-exo".into());
        dm.discord.voice.channel_id = Some("vc-lounge".into());
        dm.open_discord_dm("dm-ada");
        let rt = settled_room(dm, (2560.0, 1440.0));
        let (panel, _) = rt.presented("dc-me-surface").expect("the user panel");
        for key in ["dc-dm-scroll", "dc-rail-list"] {
            let (r, _) = rt
                .presented(key)
                .unwrap_or_else(|| panic!("{key} presents"));
            assert!(
                r[1] + r[3] <= panel[1] + 0.5,
                "{key} must end above the user panel: {r:?} panel {panel:?}"
            );
        }
        for (key, _) in rt.presented("dc-dm-scroll").into_iter() {
            assert!(
                key[1] + key[3] <= panel[1] + 0.5,
                "the DM list must not reach the panel: {key:?} panel {panel:?}"
            );
        }
        let mut srv = demo_discord_state(true);
        srv.discord.voice.state = "connected".into();
        srv.discord.voice.guild_id = Some("g-exo".into());
        srv.discord.voice.channel_id = Some("vc-lounge".into());
        srv.open_discord_guild("g-exo");
        let rt = settled_room(srv, (2560.0, 1440.0));
        let (panel, _) = rt.presented("dc-me-surface").expect("the user panel");
        let (list, _) = rt
            .presented("dc-server-scroll")
            .expect("the channel list scroll");
        assert!(
            list[1] + list[3] <= panel[1] + 0.5,
            "the channel list must end above the user panel: {list:?} panel {panel:?}"
        );
    }

    #[test]
    fn the_dm_sidebar_banner_image_stays_inside_the_panel_and_square() {
        let mut problems: Vec<String> = Vec::new();
        for size in [(1280u32, 800u32), (1920, 1080), (2560, 1440)] {
            let mut s = demo_discord_state(true);
            s.open_discord_dm("dm-ada");
            let url = "https://cdn.discordapp.com/banners/200001/ban1.png?size=600";
            s.discord.profiles_by_user.insert(
                "200001".into(),
                exo_rpc::DiscordProfileReply {
                    ok: true,
                    profile: Some(exo_rpc::DiscordProfile {
                        user: exo_rpc::DiscordProfileUser {
                            id: "200001".into(),
                            username: "ada".into(),
                            global_name: Some("Ada".into()),
                            banner: Some("ban1".into()),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            );
            let cache = rune::ImageCache::with_budget(std::sync::Arc::new(|| {}), 64 << 20);
            let (bw, bh) = (600u32, 338u32);
            let mut art = vec![0u8; (bw * bh * 4) as usize];
            for px in art.as_chunks_mut::<4>().0.iter_mut() {
                px[0] = 255;
                px[2] = 255;
                px[3] = 255;
            }
            let img = cache.rgba(bw, bh, art);
            let _ = img.wait();
            for dim in [600.0f32, 720.0, 1080.0, 1440.0].map(crate::image_cache::bucket_dim) {
                s.images.borrow_mut().insert(
                    format!(
                        "rem:{}@{dim:.0}",
                        exo_rpc::remote_art::canonical_cache_key(url)
                    ),
                    Some(img.clone()),
                    crate::image_cache::CacheRoom::Discord,
                    dim,
                    1.0,
                );
            }
            s.image_cache = Some(cache);
            let mut rt = rune::Runtime::new(
                s,
                crate::shell::view,
                (size.0 as f32, size.1 as f32),
                rune::Env::new(true, 1.0),
            );
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            let (panel, _) = rt.presented("dc-dm-info").expect("the DM profile panel");
            let mut proof = exo_kit::proof::Proof::new();
            let px = proof.render(&mut rt, size);
            let at = |x: u32, y: u32| exo_kit::proof::pixel(&px, size.0, x, y);
            let magenta = |c: [u8; 4]| c[0] > 180 && c[2] > 180 && c[1] < 80;
            let r = (super::RADIUS_COVER).min(panel[2].min(panel[3]) * 0.5);
            let inside = |x: f32, y: f32| {
                let (l, t) = (panel[0], panel[1]);
                let (right, b) = (panel[0] + panel[2], panel[1] + panel[3]);
                if x < l || x > right || y < t || y > b {
                    return false;
                }
                let qx = x - x.clamp(l + r, right - r);
                let qy = y - y.clamp(t + r, b - r);
                qx * qx + qy * qy <= r * r + 0.001
            };
            let mut bleed = Vec::new();
            let mut outside = 0;
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (u32::MAX, 0, u32::MAX, 0);
            let mut y = (panel[1] - 4.0).max(0.0) as u32;
            while y <= (panel[1] + 140.0) as u32 && y < size.1 {
                let mut x = (panel[0] - 4.0).max(0.0) as u32;
                while x <= (panel[0] + panel[2] + 4.0) as u32 && x < size.0 {
                    let c = at(x, y);
                    if magenta(c) {
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                        if !inside(x as f32 + 0.5, y as f32 + 0.5) {
                            outside += 1;
                            if bleed.len() < 6 {
                                bleed.push((x, y));
                            }
                        }
                    }
                    x += 1;
                }
                y += 1;
            }
            if min_x == u32::MAX {
                problems.push(format!(
                    "{size:?}: the DM sidebar drew no banner image at all"
                ));
                continue;
            }
            if outside > 0 {
                problems.push(format!(
                    "{size:?}: banner art outside the panel: {bleed:?} panel={panel:?}"
                ));
            }
            if min_x > panel[0] as u32 + 2 || (max_x as f32) < panel[0] + panel[2] - 3.0 {
                problems.push(format!(
                    "{size:?}: the banner does not span the panel: x {min_x}..{max_x} panel {panel:?}"
                ));
            }
            if (min_y as f32 - panel[1]).abs() > 2.0 {
                problems.push(format!(
                    "{size:?}: the banner is not flush with the panel top: y {min_y} panel {panel:?}"
                ));
            }
            for x in [
                panel[0] + 3.0,
                panel[0] + panel[2] * 0.5,
                panel[0] + panel[2] - 3.0,
            ] {
                if !magenta(at(x as u32, max_y.saturating_sub(3u32))) {
                    problems.push(format!(
                        "{size:?}: the banner bottom corner at x={x} is rounded, not square"
                    ));
                }
            }
            if magenta(at(
                (panel[0] + panel[2] * 0.5) as u32,
                (max_y + 4).min(size.1 - 1),
            )) {
                problems.push(format!(
                    "{size:?}: banner art paints below its bottom edge over the panel body"
                ));
            }
            let _ = at;
        }
        assert!(
            problems.is_empty(),
            "the DM sidebar banner must stay inside its panel: {problems:#?}"
        );
    }

    #[test]
    fn the_channel_topic_hover_hugs_its_words() {
        let mut s = demo_discord_state(true);
        s.games = AppState::with_demo_games().games;
        s.open_discord_guild("g-exo");
        let words = "Rules and events, all in one place";
        let Some(ch) = s
            .discord
            .channels_by_guild
            .get_mut("g-exo")
            .and_then(|c| c.channels.iter_mut().find(|c| c.id == "ch-general"))
        else {
            panic!("the demo guild has #general");
        };
        ch.topic = Some(words.into());
        let mut rt = settled_room(s, (2560.0, 1440.0));
        let (topic, _) = rt.presented("dc-channel-topic").expect("the topic");
        let measured = rune::text::measure(
            words,
            &[],
            super::TextStyle {
                weight: 400.0,
                ..super::type_control()
            },
            None,
        )
        .0;
        assert!(
            (topic[2] - measured - 8.0).abs() <= 3.0,
            "the topic target must hug its words: {} wide for {measured} of text",
            topic[2]
        );
        rt.pointer_move(topic[0] + topic[2] * 0.5, topic[1] + topic[3] * 0.5);
        for i in 0..20 {
            rt.frame(4.0 + i as f64 / 60.0);
            rt.settle_all();
        }
        let (hovered, _) = rt.presented("dc-channel-topic").expect("the topic");
        assert!(
            (hovered[2] - topic[2]).abs() <= 1.0,
            "the hover fill must not widen the topic: rest={topic:?} hover={hovered:?}"
        );
        let (tools, _) = rt
            .presented("dc-hdr-search")
            .expect("the header search tool presents");
        assert!(
            tools[0] >= hovered[0] + hovered[2],
            "the hover band must not reach the header tools: topic={hovered:?} tools={tools:?}"
        );
    }
}
