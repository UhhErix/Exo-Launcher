use crate::discord::DcFocus;
use crate::discord::{avatar_box, avatar_box_animated};
use crate::discord_admin::{ImageAnimSlot, image_is_multiframe};
use crate::discord_chat_state::{
    ChatDrawer, ComponentPress, FileTextEntry, GiftCardEntry, ImageMenuState, InviteCardEntry,
    LightboxSlide, PendingAttachment, ProfileOpenRequest, ProfileTab, extract_gift_codes,
    extract_invite_codes, extract_spotify_jam_url, is_text_preview_filename,
};
use crate::discord_md;
use crate::discord_pickers;
use crate::discord_search;
use crate::discord_threads;
use crate::state::{AppState, ContextMenuTarget, RemoteImageStatus};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    BG, Btn, DISABLED_ALPHA, ExoScrollBar, FG, Ground, IconBtn, MENU_PAD, MENU_ROW_GAP, MENU_ROW_H,
    MENU_ROW_PAD_X, MOTION_FLIGHT, MOTION_IN, MOTION_OUT, Material, PRESS_SCALE, PRIMARY_FG,
    RADIUS_COVER, RADIUS_PILL, RADIUS_RAISED, RADIUS_SMALL, ROW_PRESS_SCALE, TOP_BAR_H, bad,
    fg_secondary, fg_tertiary, good, hairline, hover_fill, icon_arrow_up, icon_bell, icon_bell_off,
    icon_check, icon_chevron_down, icon_chevron_left, icon_chevron_right, icon_chevron_up,
    icon_close, icon_copy, icon_download, icon_edit, icon_external, icon_hash, icon_inbox,
    icon_more_horiz, icon_paperclip, icon_phone, icon_pin, icon_play, icon_plus, icon_reply,
    icon_search, icon_smile, icon_sparkles, icon_sticker, icon_thread, icon_thread_filled,
    icon_user_plus, icon_users, material, placeholder_fill, popover_transition_from, pressed_fill,
    primary_button, quiet_button, raised, scrim_fill, selected_fill, text_scale, type_body,
    type_control, type_detail, type_label, type_page_title, type_section,
};
use exo_kit::{
    BtnKind, CONTROL_H, RADIUS_TAG, TAG_H, control_fill, control_pressed, hairline_strong,
    icon_apps, icon_chat, icon_gif, md_quote_bar, quick_bar_divider, track_fill, type_count,
    type_row_title, window_glyph_ink,
};
use exo_rpc::local_time::{LocalDate, to_local_date};
use exo_rpc::{DiscordAppComponent, DiscordAttachment, DiscordEmbed, DiscordMessage};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, MagnifyEvent, PlayerState, ScrollSpec, Shape,
    SpringPair, SurfaceFit, Transition, Tx, WheelEvent, auto_grow, canvas, col, edit_access, el,
    row, text, text_input,
};
use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

const LINE_PAD_X: f32 = 16.0;
const LINE_PAD_Y: f32 = 8.0;
const MESSAGE_PAD_R: f32 = 24.0;
const MSG_AVATAR: f32 = 40.0;
const MSG_GAP: f32 = 16.0;
const REPLY_ROW_H: f32 = 22.0;
const REPLY_AVATAR: f32 = 20.0;
const REPLY_LINK_H: f32 = 15.0;
const REPLY_LINK_R: f32 = 9.0;
const REACTION_H: f32 = 28.0;
const QUICK_BAR_RISE: f32 = 20.0;
const HOVER_BAR_H: f32 = 34.0;
const HOVER_BAR_PAD: f32 = 2.0;
const HOVER_CELL: f32 = 28.0;
const HOVER_RADIUS: f32 = 8.0;
const MENTION_BAR_W: f32 = 2.0;
pub(crate) const CHAT_PAD_L: f32 = 16.0;
pub(crate) const CHAT_PAD_R: f32 = 16.0;
const CHAT_PAD_B: f32 = 9.0;
const COMPOSER_H: f32 = 56.0;
const COMPOSER_PAD: f32 = 8.0;
const COMPOSER_PAD_X: f32 = 4.0;
const COMPOSER_RADIUS: f32 = 16.0;
const COMPOSER_GAP: f32 = 8.0;
const HEADER_TOOL: f32 = 32.0;
const MENU_ITEM_H: f32 = 36.0;
const MENU_ITEM_PAD_X: f32 = 8.0;
const HEADER_TOOL_PITCH: f32 = 40.0;
const TYPING_H: f32 = 26.0;
pub(crate) const PICKER_BOTTOM: f32 = CHAT_PAD_B + COMPOSER_H + COMPOSER_GAP;

pub(crate) fn composer_foot_shown(s: &AppState, channel_id: &str) -> bool {
    let left = (s.discord.chat.char_limit as isize)
        - (s.discord.chat.composer.text.chars().count() as isize);
    s.discord.chat.apps.app_status.is_some()
        || s.discord.chat.typing_label(channel_id).is_some()
        || s.discord.chat.too_long_prompt
        || left < 0
        || left <= (s.discord.chat.char_limit / 10) as isize
}

pub(crate) fn picker_bottom(s: &AppState) -> f32 {
    let channel_id = s.discord.active_channel_id.clone().unwrap_or_default();
    let foot = if composer_foot_shown(s, &channel_id) {
        TYPING_H + COMPOSER_GAP
    } else {
        0.0
    };
    PICKER_BOTTOM + foot
}
pub(crate) const HEADER_SEARCH_W: f32 = 218.0;
const TIMELINE_FADE_TOP: f32 = 40.0;
const EMBED_W: f32 = 432.0;
const EMBED_PAD_TOP: f32 = 4.0;
const EMBED_BAR_W: f32 = 4.0;
const EMBED_PAD: f32 = 12.0;
const EMBED_BAR_GREY: u32 = 0x4f545c;
const EMBED_DESC_LINES: usize = 8;
const EMBED_THUMB_W: f32 = 80.0;
const NEWLINE: &str = "\n";

fn embed_bar_color(embed: &DiscordEmbed) -> Color {
    exo_kit::hex(embed.color.unwrap_or(EMBED_BAR_GREY) & 0x00ff_ffff, 1.0)
}

fn embed_description(embed: &DiscordEmbed) -> Option<String> {
    let desc = embed.description.as_deref().filter(|d| !d.is_empty())?;
    let mut lines = desc.lines();
    let kept: Vec<&str> = lines.by_ref().take(EMBED_DESC_LINES).collect();
    if lines.next().is_none() {
        return Some(kept.join(NEWLINE));
    }
    let mut out = kept.join(NEWLINE);
    out.push('\n');
    out.push('…');
    Some(out)
}

const QUICK_EMOJIS: &[(&str, &str)] = &[
    ("👍", "Thumbs up"),
    ("🔥", "Fire"),
    ("😂", "Face with tears of joy"),
    ("❤️", "Red heart"),
    ("👀", "Eyes"),
    ("🚀", "Rocket"),
];

fn readable_emoji_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Emoji".into();
    }
    let stripped: String = trimmed
        .chars()
        .filter(|&c| c != '\u{fe0f}' && !('\u{1f3fb}'..='\u{1f3ff}').contains(&c))
        .collect();
    for &(glyph, name) in QUICK_EMOJIS {
        let g_stripped: String = glyph
            .chars()
            .filter(|&c| c != '\u{fe0f}' && !('\u{1f3fb}'..='\u{1f3ff}').contains(&c))
            .collect();
        if glyph == trimmed || g_stripped == stripped {
            return name.into();
        }
    }
    if let Some(name) = discord_pickers::unicode_emoji_readable_name(trimmed) {
        return name;
    }
    let candidate = trimmed.split(':').next().unwrap_or(trimmed).trim();
    if !candidate.is_empty() && candidate.chars().any(|c| c.is_ascii_alphanumeric()) {
        return candidate.replace(['_', '-'], " ");
    }
    "Emoji".into()
}

fn format_message_time(at: LocalDate, hour_cycle: i32) -> String {
    if hour_cycle == 2 {
        at.clock_24h()
    } else {
        at.clock_12h()
    }
}

fn local_today() -> LocalDate {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    to_local_date(secs)
}

fn format_message_stamp(at: LocalDate, hour_cycle: i32, today: i64) -> String {
    let time = format_message_time(at, hour_cycle);
    if at.day_index == today {
        return time;
    }
    if hour_cycle == 2 {
        format!("{:02}/{:02}/{} {time}", at.day, at.month, at.year)
    } else {
        format!("{:02}/{:02}/{} {time}", at.month, at.day, at.year)
    }
}

fn full_local_datetime_label(at: LocalDate, hour_cycle: i32) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    format!(
        "{} {}, {} at {}",
        MONTHS[(at.month as usize + 11) % 12],
        at.day,
        at.year,
        format_message_time(at, hour_cycle),
    )
}

fn reply_name_line(display_name: &str) -> String {
    format!("@{display_name}")
}

fn custom_emoji_ahead(rest: impl Iterator<Item = char>) -> Option<(String, usize)> {
    let body: String = rest.take(96).take_while(|c| *c != '>').collect();
    let skip = body.chars().count() + 1;
    let inner = body.strip_prefix("a:").or_else(|| body.strip_prefix(':'))?;
    let (name, id) = inner.split_once(':')?;
    let named = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    let numbered = !id.is_empty() && id.chars().all(|c| c.is_ascii_digit());
    (named && numbered).then(|| (name.to_string(), skip))
}

pub(crate) fn reply_preview_line(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut chars = content.chars().peekable();
    let mut at_line_start = true;
    while let Some(c) = chars.next() {
        match c {
            '`' => {}
            '*' | '_' | '~' | '|' => {}
            '>' | '#' if at_line_start => {}
            '[' => {}
            ']' => {
                if chars.peek() == Some(&'(') {
                    for x in chars.by_ref() {
                        if x == ')' {
                            break;
                        }
                    }
                }
            }
            '\n' | '\r' | '\t' => out.push(' '),
            '<' => {
                if chars.peek() == Some(&'@') || chars.peek() == Some(&'#') {
                    let keep_hash = chars.peek() == Some(&'#');
                    chars.next();
                    if keep_hash {
                        out.push('#');
                    }
                    for x in chars.by_ref() {
                        if x == '>' {
                            break;
                        }
                    }
                } else if let Some((name, skip)) = custom_emoji_ahead(chars.clone()) {
                    out.push(':');
                    out.push_str(&name);
                    out.push(':');
                    for _ in 0..skip {
                        chars.next();
                    }
                } else {
                    out.push('<');
                }
            }
            _ => out.push(c),
        }
        at_line_start = c == '\n' || c == '\r';
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn spoilers_auto_revealed(s: &AppState, channel_id: &str) -> bool {
    match s.discord.settings_ext.user.render_spoilers.as_str() {
        "ALWAYS" => true,
        "IF_MODERATOR" => s.discord.active_guild_id.as_deref().is_some_and(|gid| {
            s.discord.channels_by_guild.get(gid).is_some_and(|chans| {
                chans.can_manage
                    || chans
                        .channels
                        .iter()
                        .any(|c| c.id == channel_id && c.can_manage_messages)
                    || chans.moderation.as_ref().is_some_and(|m| {
                        m.owner
                            || m.administrator.unwrap_or(false)
                            || m.manage_guild
                            || m.manage_channels
                            || m.kick
                            || m.ban
                            || m.timeout
                    })
            })
        }),
        _ => false,
    }
}

fn is_media_only_embed(embed: &DiscordEmbed) -> bool {
    exo_rpc::remote_art::classify_gif_embed(embed).is_some()
        || (embed.title.as_deref().is_none_or(str::is_empty)
            && embed.description.as_deref().is_none_or(str::is_empty)
            && embed.fields.is_empty()
            && embed
                .author
                .as_ref()
                .and_then(|a| a.name.as_deref())
                .is_none_or(str::is_empty)
            && embed
                .footer
                .as_ref()
                .and_then(|f| f.text.as_deref())
                .is_none_or(str::is_empty))
}

fn media_token(url: &str) -> &str {
    url.trim_start_matches('<')
        .trim_end_matches(['>', '.', ',', '!', '?', ';', ':', ')'])
}

fn content_only_renders_media(
    content: &str,
    embeds: &[DiscordEmbed],
    gifs: &[exo_rpc::remote_art::ClassifiedGif],
    inline_media: bool,
) -> bool {
    if !inline_media {
        return false;
    }
    let mut tokens = content.split_whitespace().peekable();
    if tokens.peek().is_none() {
        return false;
    }
    tokens.all(|token| {
        let token = media_token(token);
        gifs.iter().any(|g| media_token(&g.open_url) == token)
            || embeds
                .iter()
                .filter(|e| is_media_only_embed(e))
                .any(|e| e.url.as_deref().is_some_and(|u| media_token(u) == token))
    })
}

fn local_day_label(at: LocalDate) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    format!(
        "{} {}, {}",
        MONTHS[(at.month as usize + 11) % 12],
        at.day,
        at.year,
    )
}

fn reply_elbow() -> El {
    let shape = Shape::new().view_box(18.0, 12.0).stroke(
        vec![
            [3.0, 12.0],
            [3.0, 7.0],
            [3.3, 5.5],
            [4.2, 4.2],
            [5.5, 3.3],
            [7.0, 3.0],
            [17.0, 3.0],
        ],
        1.5,
        fg_tertiary(),
    );
    canvas(shape).size(18.0, 12.0)
}

fn reply_link(w: f32, h: f32) -> El {
    let r = REPLY_LINK_R;
    let mut pts = vec![[1.0, h]];
    for i in 0..=8 {
        let a = std::f32::consts::PI + std::f32::consts::FRAC_PI_2 * (i as f32 / 8.0);
        pts.push([1.0 + r + r * a.cos(), 1.0 + r + r * a.sin()]);
    }
    pts.push([w, 1.0]);
    canvas(Shape::new().view_box(w, h).stroke(pts, 2.0, md_quote_bar())).size(w, h)
}

fn menu_item_row(key: impl Into<String>, label: &'static str, icon: El) -> El {
    row()
        .key(key)
        .role("menuitem")
        .label_static(label)
        .focusable(true)
        .w_full()
        .min_h(MENU_ITEM_H)
        .px(MENU_ITEM_PAD_X)
        .gap(MENU_ROW_GAP)
        .center_y()
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .hover(hover_fill())
        .press(pressed_fill())
        .focus_fill(selected_fill())
        .press_scale(ROW_PRESS_SCALE)
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .dc_focus(RADIUS_SMALL)
        .cursor(Cursor::Pointer)
        .hit()
        .press_on_down()
        .child(icon)
        .child(text(label).font(type_control()).color(FG))
}

fn lookup_channel_name<'a>(s: &'a AppState, id: &str) -> Option<&'a str> {
    if let Some(gid) = s.discord.active_guild_id.as_deref()
        && let Some(chans) = s.discord.channels_by_guild.get(gid)
        && let Some(ch) = chans.channels.iter().find(|c| c.id == id)
    {
        return Some(ch.name.as_str());
    }
    s.discord.channels_by_guild.values().find_map(|chans| {
        chans
            .channels
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.as_str())
    })
}

fn lookup_role<'a>(s: &'a AppState, id: &str) -> Option<discord_md::ResolvedRole<'a>> {
    if let Some(uid) = id.strip_prefix('@') {
        let gid = s.discord.active_guild_id.as_deref()?;
        return Some(discord_md::ResolvedRole {
            name: "",
            color: crate::discord::member_role_hex(s, gid, uid)
                .and_then(discord_threads::parse_hex_color),
        });
    }
    let find_in = |chans: &'a exo_rpc::DiscordChannels| {
        chans.roles.get(id).map(|role| discord_md::ResolvedRole {
            name: role.name.as_str(),
            color: role
                .color
                .as_deref()
                .and_then(discord_threads::parse_hex_color),
        })
    };
    if let Some(gid) = s.discord.active_guild_id.as_deref()
        && let Some(chans) = s.discord.channels_by_guild.get(gid)
        && let Some(found) = find_in(chans)
    {
        return Some(found);
    }
    s.discord.channels_by_guild.values().find_map(find_in)
}

fn build_message_ctx_target(
    s: &AppState,
    channel_id: &str,
    message_id: &str,
) -> Option<ContextMenuTarget> {
    let msg = s
        .discord
        .chat
        .messages_by_channel
        .get(channel_id)?
        .iter()
        .find(|m| m.id == message_id)?;
    let my_id = s.discord.home.me.as_ref().map(|m| m.id.as_str());
    Some(ContextMenuTarget::DiscordMessage {
        channel_id: channel_id.to_string(),
        guild_id: s.discord.active_guild_id.clone(),
        message_id: msg.id.clone(),
        author_id: msg.author.id.clone(),
        author_name: msg.display_name().to_string(),
        content: msg.content.clone(),
        mine: my_id == Some(msg.author.id.as_str()),
        pinned: msg.pinned,
    })
}

fn find_component_by_idx(
    comps: &[DiscordAppComponent],
    base_idx: usize,
    target_idx: usize,
) -> Option<&DiscordAppComponent> {
    for (i, c) in comps.iter().enumerate() {
        let idx = if base_idx == usize::MAX {
            i
        } else {
            base_idx * 31 + i
        };
        if idx == target_idx && matches!(c.kind, 3 | 5 | 6 | 7 | 8) {
            return Some(c);
        }
        if let Some(found) = find_component_by_idx(&c.components, idx, target_idx) {
            return Some(found);
        }
        if let Some(ref acc) = c.accessory {
            let acc_idx = idx * 31 + 99;
            if acc_idx == target_idx && matches!(acc.kind, 3 | 5 | 6 | 7 | 8) {
                return Some(acc);
            }
            if let Some(found) = find_component_by_idx(&acc.components, acc_idx, target_idx) {
                return Some(found);
            }
        }
    }
    None
}

fn inline_bar_transition(dy: f32) -> Transition {
    let enter = Transition::offset(0.0, dy).combined(Transition::opacity());
    Transition::asymmetric(enter, Transition::opacity())
        .springs(SpringPair::new(MOTION_IN, MOTION_OUT))
}

fn send_with_launch(s: &mut AppState, tx: &mut Tx) {
    if let Some(local_id) = s.send_discord_message() {
        tx.motion(MOTION_FLIGHT);
        tx.launch("dc-composer-input", format!("dc-msg-body-{local_id}"));
    }
}

fn card_surface() -> Color {
    control_fill()
}

fn mention_bar_ink() -> Color {
    FG
}

fn hover_bar(key: impl Into<String>, label: impl Into<String>) -> El {
    row()
        .key(key)
        .role("toolbar")
        .label(label)
        .focus_group()
        .h(HOVER_BAR_H)
        .px(HOVER_BAR_PAD)
        .gap(0.0)
        .center_y()
        .radius(10.0)
        .continuous_corners()
        .fill(crate::discord_look::popout())
        .hit()
        .cursor(Cursor::Default)
}

fn hover_action(key: impl Into<String>, label: &'static str, icon: El) -> El {
    el().key(key)
        .role("button")
        .label_static(label)
        .help(label)
        .size(HOVER_CELL, HOVER_CELL)
        .radius(HOVER_RADIUS)
        .center()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_IN)
        .dc_focus(HOVER_RADIUS)
        .child(icon)
}

fn header_tool(key: &'static str, label: &'static str, icon: El) -> IconBtn {
    IconBtn::plain(key, label, icon).size_px(HEADER_TOOL)
}

fn mention_accent() -> El {
    el().absolute(0.0, 0.0)
        .w(MENTION_BAR_W)
        .h_full()
        .fill(mention_bar_ink())
        .inert()
        .a11y_hidden()
}

fn composer_expression_action(
    s: &AppState,
    key: &'static str,
    label: &'static str,
    icon: El,
    tab: crate::discord_chat_state::ExpressionTab,
) -> El {
    let open = s.discord.chat.picker.open_for_composer && s.discord.chat.picker.tab == tab;
    composer_action(key, label, icon)
        .expanded(open)
        .on_press(move |s: &mut AppState| s.open_expression_picker_for_composer(tab))
}

fn composer_action(key: &'static str, label: &'static str, icon: El) -> El {
    el().key(key)
        .role("button")
        .label_static(label)
        .help(label)
        .size(HEADER_TOOL, HEADER_TOOL)
        .radius(RADIUS_PILL)
        .center()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .dc_focus(RADIUS_PILL)
        .child(icon)
}

fn typing_dots() -> El {
    row()
        .gap(3.0)
        .center_y()
        .a11y_hidden()
        .children([1.0, 0.6, 0.35].map(|a| {
            el().size(5.0, 5.0)
                .radius(RADIUS_PILL)
                .fill(fg_tertiary())
                .opacity(a)
        }))
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

fn group_leader(p: &DiscordMessage) -> bool {
    matches!(p.msg_type, 0 | 19)
}

fn within_seven_minutes(
    a: &DiscordMessage,
    b: &DiscordMessage,
    a_sent: Option<LocalDate>,
    b_sent: Option<LocalDate>,
) -> bool {
    if let (Some(ta), Some(tb)) = (a.snowflake_ms(), b.snowflake_ms()) {
        return (tb - ta).abs() <= 7 * 60 * 1000;
    }
    if let (Some(ta), Some(tb)) = (
        exo_rpc::local_time::iso_to_epoch_secs(&a.timestamp),
        exo_rpc::local_time::iso_to_epoch_secs(&b.timestamp),
    ) {
        return (tb - ta).abs() <= 7 * 60;
    }
    match (a_sent, b_sent) {
        (Some(da), Some(db)) => da.day_index == db.day_index,
        _ => false,
    }
}

fn tiny_action(key: String, label: &'static str, _danger: bool, icon: El) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .size(24.0, 24.0)
        .radius(RADIUS_SMALL)
        .fill(Color::TRANSPARENT)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .dc_focus(RADIUS_SMALL)
        .center()
        .child(icon)
}

const MEDIA_WIDE_W: f32 = 400.0;
const MEDIA_WIDE_H: f32 = 225.0;
const MEDIA_TALL_W: f32 = 225.0;
const MEDIA_TALL_H: f32 = 400.0;

fn inline_media_box(natural_w: f32, natural_h: f32) -> (f32, f32) {
    if natural_w <= 0.0 || natural_h <= 0.0 {
        return (MEDIA_WIDE_W, MEDIA_WIDE_H);
    }
    let (max_w, max_h) = if natural_h > natural_w {
        (MEDIA_TALL_W, MEDIA_TALL_H)
    } else {
        (MEDIA_WIDE_W, MEDIA_WIDE_H)
    };
    let factor = (max_w / natural_w).min(max_h / natural_h).min(1.0);
    (
        (natural_w * factor).round().max(48.0),
        (natural_h * factor).round().max(48.0),
    )
}

fn gif_box_dims(width: Option<u32>, height: Option<u32>) -> (f32, f32) {
    match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => inline_media_box(w as f32, h as f32),
        _ => (MEDIA_WIDE_W, MEDIA_WIDE_H),
    }
}

fn url_may_be_animated_image(url: &str) -> bool {
    let trimmed = url.trim();
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let lower = base.to_ascii_lowercase();
    if lower.ends_with(".gif") || lower.ends_with(".webp") || lower.ends_with(".apng") {
        return true;
    }
    query.is_some_and(|q| {
        q.split('&').any(|p| {
            let p = p.to_ascii_lowercase();
            p == "animated=true" || p == "format=webp" || p == "format=gif"
        })
    })
}

fn resolve_chat_embed_media_pixels(
    s: &AppState,
    slot_key: &str,
    msg_id: &str,
    media: &exo_rpc::DiscordEmbedMedia,
    url: &str,
    max_box: (f32, f32),
    scale: f32,
) -> Option<(rune::Pixels, Option<[u32; 2]>)> {
    let (max_w, max_h) = max_box;
    let (cap_w, cap_h) = if let (Some(w), Some(h)) = (media.width, media.height)
        && w > 0
        && h > 0
    {
        let (bw, bh) = embed_image_box_dims(Some(w), Some(h), None, max_w, max_h);
        chat_anim_box_cap(bw, bh)
    } else {
        chat_anim_box_cap(max_w, max_h)
    };
    if url_may_be_animated_image(url) {
        match s.discord_chat_anim_clip_status(url, cap_w, cap_h) {
            Some(ImageAnimSlot::Ready(clip)) => {
                let nat = Some([clip.natural_w, clip.natural_h]);
                let px = if clip.is_animated() {
                    if s.discord_gif_should_play_msg(msg_id)
                        && s.bind_discord_chat_anim(slot_key, msg_id, &clip)
                    {
                        clip.pixels.clone()
                    } else {
                        s.unbind_discord_chat_anim(slot_key);
                        s.static_clip_frame_pixels(&clip)
                    }
                } else {
                    clip.pixels.clone()
                };
                return Some((px, nat));
            }
            Some(ImageAnimSlot::Loading | ImageAnimSlot::Failed) => return None,
            None => {}
        }
    }
    let img = s.remote_image_sized(url, embed_media_request_dim(media, max_w), scale)?;
    let px = if image_is_multiframe(&img) && !s.discord_gif_should_play_msg(msg_id) {
        s.static_frame_pixels(&img)
    } else {
        img.pixels().clone()
    };
    Some((px, img.size()))
}

fn chat_anim_box_cap(w: f32, h: f32) -> (u32, u32) {
    (
        (w.round() as u32).clamp(32, 420),
        (h.round() as u32).clamp(32, 320),
    )
}

fn render_inline_gif_tile(
    s: &AppState,
    gif_key: String,
    msg_id: &str,
    gif: &exo_rpc::remote_art::ClassifiedGif,
    gw: f32,
    gh: f32,
    scale: f32,
) -> El {
    let max_dim = gw.max(320.0);
    let (cap_w, cap_h) = chat_anim_box_cap(gw, gh);
    let should_play = s.discord_gif_should_play_msg(msg_id);

    let poster_status = gif
        .poster_url
        .as_deref()
        .map(|u| s.remote_image_status(u, max_dim, scale));
    let poster_img = match &poster_status {
        Some(RemoteImageStatus::Loaded(img)) => Some(img.clone()),
        _ => None,
    };
    let poster_failed = matches!(poster_status, Some(RemoteImageStatus::Failed));

    let save_url = gif
        .save_url
        .clone()
        .or_else(|| gif.animated_image_url.clone())
        .or_else(|| gif.poster_url.clone())
        .unwrap_or_else(|| gif.open_url.clone());
    let lb_src = gif
        .animated_image_url
        .clone()
        .or_else(|| gif.poster_url.clone())
        .unwrap_or_else(|| gif.open_url.clone());
    let lb_orig = gif.open_url.clone();
    let lb_cap = gif.title.clone();

    let key_press = gif_key.clone();
    let lb_src_c = lb_src.clone();
    let lb_orig_c = lb_orig.clone();
    let lb_cap_c = lb_cap.clone();
    let save_menu = save_url.clone();

    let action_label = format!("Open {}", gif.title);

    let mut tile = el()
        .key(format!("dc-gif-tile-{gif_key}"))
        .role("button")
        .label(action_label)
        .focusable(true)
        .w(gw)
        .h(gh)
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .clip_rounded(RADIUS_SMALL)
        .fill(placeholder_fill())
        .dc_focus(RADIUS_SMALL)
        .cursor(Cursor::Pointer)
        .hit()
        .on_press(move |s: &mut AppState| {
            if let Some(cid) = s.active_chat_channel_id() {
                s.open_channel_media_lightbox(
                    &cid,
                    Some(&key_press),
                    &lb_src_c,
                    &lb_orig_c,
                    &lb_cap_c,
                    &lb_cap_c,
                );
            } else {
                s.open_discord_lightbox(
                    vec![LightboxSlide {
                        src: lb_src_c.clone(),
                        original_url: lb_orig_c.clone(),
                        caption: lb_cap_c.clone(),
                        alt: lb_cap_c.clone(),
                    }],
                    0,
                );
            }
        })
        .on_secondary_press(move |s: &mut AppState, p, tx| {
            s.discord.chat.links.image_menu = Some(ImageMenuState {
                original_url: save_menu.clone(),
                x: p.x,
                y: p.y,
            });
            tx.focus_when_shown("dc-image-menu-copy", true);
        });

    let mut playback_failed = false;
    let mut rendered_media = false;

    if should_play {
        let mut try_video_fallback = false;
        if let Some(ref anim_url) = gif.animated_image_url {
            match s.discord_chat_anim_clip_status(anim_url, cap_w, cap_h) {
                Some(ImageAnimSlot::Ready(clip)) => {
                    if clip.is_animated() {
                        if s.bind_discord_chat_anim(&gif_key, msg_id, &clip) {
                            tile = tile.pixels_fit(&clip.pixels, SurfaceFit::Fill);
                        } else {
                            let still = s.static_clip_frame_pixels(&clip);
                            tile = tile.pixels_fit(&still, SurfaceFit::Fill);
                        }
                    } else {
                        tile = tile.pixels_fit(&clip.pixels, SurfaceFit::Fill);
                    }
                    rendered_media = true;
                }
                Some(ImageAnimSlot::Loading) => {
                    if let Some(ref pimg) = poster_img {
                        tile = tile.pixels_fit(pimg.pixels(), SurfaceFit::Fill);
                        rendered_media = true;
                    }
                }
                Some(ImageAnimSlot::Failed) => {
                    if gif.playable_video_url.is_some() {
                        try_video_fallback = true;
                    } else {
                        playback_failed = true;
                    }
                }
                None => {
                    if gif.playable_video_url.is_some() {
                        try_video_fallback = true;
                    } else if s.allow_discord_animated_gif(&gif_key, msg_id) {
                        match s.remote_image_status(anim_url, max_dim, scale) {
                            RemoteImageStatus::Loaded(img) => {
                                tile = tile.pixels_fit(img.pixels(), SurfaceFit::Fill);
                                rendered_media = true;
                            }
                            RemoteImageStatus::Loading => {
                                if let Some(ref pimg) = poster_img {
                                    tile = tile.pixels_fit(pimg.pixels(), SurfaceFit::Fill);
                                    rendered_media = true;
                                }
                            }
                            RemoteImageStatus::Failed => {
                                playback_failed = true;
                            }
                        }
                    } else if let Some(ref pimg) = poster_img {
                        tile = tile.pixels_fit(pimg.pixels(), SurfaceFit::Fill);
                        rendered_media = true;
                    }
                }
            }
        } else if gif.playable_video_url.is_some() {
            try_video_fallback = true;
        }

        if try_video_fallback && let Some(ref vurl) = gif.playable_video_url {
            if let Some(player) = s.acquire_discord_gif_player(&gif_key, msg_id, vurl) {
                if matches!(player.state(), PlayerState::Failed(_)) {
                    playback_failed = true;
                } else {
                    let mut vid = el().w_full().h_full().video(&player, SurfaceFit::Fill);
                    if let Some(ref pimg) = poster_img {
                        vid = vid.video_poster(pimg.pixels().clone());
                    }
                    tile = tile.child(vid);
                    rendered_media = true;
                }
            } else {
                playback_failed = true;
            }
        }
    } else {
        s.unbind_discord_chat_anim(&gif_key);
    }

    if !rendered_media {
        if let Some(ref pimg) = poster_img {
            let px = if image_is_multiframe(pimg) {
                s.static_frame_pixels(pimg)
            } else {
                pimg.pixels().clone()
            };
            tile = tile.pixels_fit(&px, SurfaceFit::Fill);
            rendered_media = true;
        } else if poster_failed {
            playback_failed = true;
        } else if gif.poster_url.is_none()
            && let Some(ref anim_url) = gif.animated_image_url
        {
            match s.discord_chat_anim_clip_status(anim_url, cap_w, cap_h) {
                Some(ImageAnimSlot::Ready(clip)) => {
                    let still = s.static_clip_frame_pixels(&clip);
                    tile = tile.pixels_fit(&still, SurfaceFit::Fill);
                    rendered_media = true;
                }
                Some(ImageAnimSlot::Failed) => {
                    playback_failed = true;
                }
                Some(ImageAnimSlot::Loading) => {}
                None => match s.remote_image_status(anim_url, max_dim, scale) {
                    RemoteImageStatus::Loaded(img) => {
                        let still = s.static_frame_pixels(&img);
                        tile = tile.pixels_fit(&still, SurfaceFit::Fill);
                        rendered_media = true;
                    }
                    RemoteImageStatus::Failed => {
                        playback_failed = true;
                    }
                    RemoteImageStatus::Loading => {}
                },
            }
        }
    }

    if playback_failed {
        let retry_key = gif_key.clone();
        let retry_poster = gif.poster_url.clone();
        let retry_anim = gif.animated_image_url.clone();
        tile = tile.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(BG.alpha(0.68))
                .center()
                .child(
                    col()
                        .gap(6.0)
                        .center()
                        .px(12.0)
                        .child(
                            text("Couldn’t load GIF. Try again.")
                                .font(type_label())
                                .color(FG),
                        )
                        .child(
                            Btn::quiet(format!("dc-gif-retry-{gif_key}"), "Retry").on_press(
                                move |s: &mut AppState| {
                                    s.retry_discord_gif(
                                        &retry_key,
                                        retry_poster.as_deref(),
                                        retry_anim.as_deref(),
                                        max_dim,
                                    );
                                },
                            ),
                        ),
                ),
        );
    } else if !should_play {
        tile = tile.child(
            el().key(format!("dc-gif-badge-{gif_key}"))
                .pin(Some(8.0), Some(8.0), None, None)
                .px(7.0)
                .py(2.0)
                .radius(RADIUS_SMALL)
                .fill(BG.alpha(0.84))
                .child(text("GIF").font(type_label()).color(FG)),
        );
        if !rendered_media {
            tile = tile.center().child(
                text(gif.title.clone())
                    .font(type_detail())
                    .color(fg_secondary())
                    .px(12.0)
                    .truncate(),
            );
        }
    } else if !rendered_media {
        tile = tile
            .center()
            .child(text("GIF").font(type_label()).color(fg_secondary()));
    }

    tile
}

const EMBED_MEDIA_MAX_W: f32 = 400.0;
const EMBED_MEDIA_MAX_H: f32 = 300.0;

fn embed_media_request_dim(media: &exo_rpc::DiscordEmbedMedia, max_dim: f32) -> f32 {
    match (media.width, media.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w.max(h) as f32).clamp(64.0, max_dim),
        _ => max_dim,
    }
}

fn embed_image_box_dims(
    meta_w: Option<u32>,
    meta_h: Option<u32>,
    decoded: Option<[u32; 2]>,
    max_w: f32,
    max_h: f32,
) -> (f32, f32) {
    let natural = match (meta_w, meta_h) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as f32, h as f32)),
        _ => decoded.and_then(|[w, h]| (w > 0 && h > 0).then_some((w as f32, h as f32))),
    };
    let Some((nw, nh)) = natural else {
        return (max_w.min(240.0), max_h.min(180.0));
    };
    let factor = (max_w / nw).min(max_h / nh).min(1.0);
    (
        (nw * factor).round().clamp(32.0, max_w),
        (nh * factor).round().clamp(32.0, max_h),
    )
}

fn embed_has_chrome(embed: &DiscordEmbed) -> bool {
    let has_author = embed
        .author
        .as_ref()
        .and_then(|a| a.name.as_deref())
        .or_else(|| embed.provider.as_ref().and_then(|p| p.name.as_deref()))
        .is_some_and(|t| !t.is_empty());
    let has_title = embed.title.as_deref().is_some_and(|t| !t.is_empty());
    let has_desc = embed.description.as_deref().is_some_and(|t| !t.is_empty());
    let has_footer = embed
        .footer
        .as_ref()
        .and_then(|f| f.text.as_deref())
        .is_some_and(|t| !t.is_empty());
    has_author || has_title || has_desc || !embed.fields.is_empty() || has_footer
}

fn embed_card(
    s: &AppState,
    embed: &DiscordEmbed,
    msg_id: &str,
    embed_idx: usize,
    row_hovered: bool,
    scale: f32,
) -> El {
    if let Some(classified) = exo_rpc::remote_art::classify_gif_embed(embed) {
        let (gw, gh) = gif_box_dims(classified.width, classified.height);
        return render_inline_gif_tile(
            s,
            format!("emb:{msg_id}:{embed_idx}"),
            msg_id,
            &classified,
            gw,
            gh,
            scale,
        );
    }
    if !embed_has_chrome(embed) && s.discord.settings_ext.user.inline_embed_media {
        let picked = embed
            .image
            .as_ref()
            .and_then(|m| {
                m.proxy_url
                    .as_deref()
                    .or(m.url.as_deref())
                    .filter(|u| !exo_rpc::remote_art::is_video_url(u))
                    .map(|u| (m, u, "emb-img"))
            })
            .or_else(|| {
                embed.thumbnail.as_ref().and_then(|m| {
                    m.proxy_url
                        .as_deref()
                        .or(m.url.as_deref())
                        .filter(|u| !exo_rpc::remote_art::is_video_url(u))
                        .map(|u| (m, u, "emb-thumb"))
                })
            });
        if let Some((media, url, prefix)) = picked {
            let slot_key = format!("{prefix}:{msg_id}:{embed_idx}");
            let (cap_w, cap_h) = if let (Some(w), Some(h)) = (media.width, media.height)
                && w > 0
                && h > 0
            {
                let (bw, bh) = embed_image_box_dims(
                    Some(w),
                    Some(h),
                    None,
                    EMBED_MEDIA_MAX_W,
                    EMBED_MEDIA_MAX_H,
                );
                chat_anim_box_cap(bw, bh)
            } else {
                chat_anim_box_cap(EMBED_MEDIA_MAX_W, EMBED_MEDIA_MAX_H)
            };
            let mut decoded_size: Option<[u32; 2]> = None;
            let mut rendered_px: Option<rune::Pixels> = None;
            let anim_slot = if url_may_be_animated_image(url) {
                s.discord_chat_anim_clip_status(url, cap_w, cap_h)
            } else {
                None
            };
            match anim_slot {
                Some(ImageAnimSlot::Ready(clip)) => {
                    decoded_size = Some([clip.natural_w, clip.natural_h]);
                    if clip.is_animated() {
                        if s.discord_gif_should_play_msg(msg_id)
                            && s.bind_discord_chat_anim(&slot_key, msg_id, &clip)
                        {
                            rendered_px = Some(clip.pixels.clone());
                        } else {
                            s.unbind_discord_chat_anim(&slot_key);
                            rendered_px = Some(s.static_clip_frame_pixels(&clip));
                        }
                    } else {
                        rendered_px = Some(clip.pixels.clone());
                    }
                }
                Some(ImageAnimSlot::Loading | ImageAnimSlot::Failed) => {}
                None => {
                    let req_dim = embed_media_request_dim(media, EMBED_MEDIA_MAX_W);
                    if let Some(img) = s.remote_image_sized(url, req_dim, scale) {
                        decoded_size = img.size();
                        let px = if image_is_multiframe(&img)
                            && !s.discord_gif_should_play_msg(msg_id)
                        {
                            s.static_frame_pixels(&img)
                        } else {
                            img.pixels().clone()
                        };
                        rendered_px = Some(px);
                    }
                }
            }
            let (mw, mh) = embed_image_box_dims(
                media.width,
                media.height,
                decoded_size,
                EMBED_MEDIA_MAX_W,
                EMBED_MEDIA_MAX_H,
            );
            let orig_c = media.url.clone().unwrap_or_else(|| url.to_string());
            let lb_src = url.to_string();
            let lb_orig = orig_c.clone();
            let lb_cap = embed.title.clone().unwrap_or_default();
            let lb_mid = slot_key;
            let mut tile = el()
                .key(format!("dc-emb-media-{msg_id}-{embed_idx}"))
                .role("button")
                .label("Open image")
                .focusable(true)
                .dc_focus(crate::discord_look::RADIUS)
                .w(mw)
                .h(mh)
                .radius(crate::discord_look::RADIUS)
                .continuous_corners()
                .clip_rounded(crate::discord_look::RADIUS)
                .fill(placeholder_fill())
                .cursor(Cursor::Pointer)
                .hit()
                .on_press(move |s: &mut AppState| {
                    if let Some(cid) = s.active_chat_channel_id() {
                        s.open_channel_media_lightbox(
                            &cid,
                            Some(&lb_mid),
                            &lb_src,
                            &lb_orig,
                            &lb_cap,
                            &lb_cap,
                        );
                    } else {
                        s.open_discord_lightbox(
                            vec![LightboxSlide {
                                src: lb_src.clone(),
                                original_url: lb_orig.clone(),
                                caption: lb_cap.clone(),
                                alt: lb_cap.clone(),
                            }],
                            0,
                        );
                    }
                })
                .on_secondary_press(move |s: &mut AppState, p, tx| {
                    s.discord.chat.links.image_menu = Some(ImageMenuState {
                        original_url: orig_c.clone(),
                        x: p.x,
                        y: p.y,
                    });
                    tx.focus_when_shown("dc-image-menu-copy", true);
                });
            if let Some(px) = rendered_px {
                tile = tile.pixels_fit(&px, SurfaceFit::Fit);
            }
            return tile;
        }
    }
    let ch_lookup = |id: &str| lookup_channel_name(s, id);
    let role_lookup = |id: &str| lookup_role(s, id);
    let sc_lookup = |name: &str| discord_pickers::lookup_guild_emoji_by_name(s, name);
    let emoji_resolver = |eid: &str, animated: bool, px: f32| {
        discord_pickers::emoji_inline_pixels(s, eid, animated, row_hovered, px, scale)
    };
    let mut text_col = col().grow(1.0).min_w(0.0).gap(6.0);
    if let Some(provider) = embed
        .provider
        .as_ref()
        .and_then(|p| p.name.as_deref())
        .filter(|s| !s.is_empty())
    {
        text_col = text_col.child(
            text(provider.to_string())
                .key(format!("dc-embed-provider-{msg_id}-{embed_idx}"))
                .font(type_label())
                .color(fg_secondary()),
        );
    }
    if let Some(author) = embed
        .author
        .as_ref()
        .and_then(|a| a.name.as_deref())
        .filter(|a| !a.is_empty())
    {
        let mut author_row = row().gap(6.0).center_y().min_w(0.0);
        let icon = embed
            .author
            .as_ref()
            .and_then(|a| a.proxy_icon_url.as_deref().or(a.icon_url.as_deref()))
            .and_then(|u| s.remote_image_sized(u, 24.0, scale));
        if let Some(img) = icon {
            author_row = author_row.child(
                el().size(20.0, 20.0)
                    .radius(10.0)
                    .clip_rounded(10.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        }
        let mut name_el = discord_md::render_inline_rich(
            author,
            &[],
            &ch_lookup,
            &role_lookup,
            &sc_lookup,
            &emoji_resolver,
            type_row_title(),
            if embed
                .author
                .as_ref()
                .and_then(|a| a.url.as_deref())
                .is_some()
            {
                crate::discord_md::link_fg()
            } else {
                FG
            },
            msg_id,
            true,
            false,
        );
        if let Some(url) = embed.author.as_ref().and_then(|a| a.url.clone()) {
            let label = author.to_string();
            name_el = el()
                .role("link")
                .label(label)
                .focusable(true)
                .min_h(22.0)
                .hover(hover_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .dc_focus(RADIUS_SMALL)
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .on_press(move |s: &mut AppState| s.open_external_url(&url))
                .child(name_el);
        }
        text_col = text_col.child(author_row.child(name_el.grow(1.0).min_w(0.0)));
    }
    if let Some(ref title) = embed.title
        && !title.is_empty()
    {
        let title_color = if embed.url.is_some() {
            crate::discord_md::link_fg()
        } else {
            FG
        };
        let mut title_el = discord_md::render_inline_rich(
            title,
            &[],
            &ch_lookup,
            &role_lookup,
            &sc_lookup,
            &emoji_resolver,
            type_section(),
            title_color,
            msg_id,
            true,
            embed.url.is_none(),
        );
        if let Some(ref url) = embed.url {
            let u = url.clone();
            title_el = el()
                .key(format!("dc-embed-title-{msg_id}-{embed_idx}"))
                .role("link")
                .label(title.clone())
                .focusable(true)
                .w_full()
                .min_h(24.0)
                .radius(RADIUS_SMALL)
                .hover(hover_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .dc_focus(RADIUS_SMALL)
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .on_press(move |s: &mut AppState| s.open_external_url(&u))
                .child(title_el);
        }
        text_col = text_col.child(title_el);
    }
    if let Some(desc) = embed_description(embed) {
        text_col = text_col.child(
            el().key(format!("dc-embed-desc-{msg_id}-{embed_idx}"))
                .w_full()
                .min_w(0.0)
                .child(discord_md::render_markdown_full(
                    &desc,
                    &[],
                    &ch_lookup,
                    &role_lookup,
                    &sc_lookup,
                    &emoji_resolver,
                    msg_id,
                    true,
                )),
        );
    }
    if !embed.fields.is_empty() {
        let mut frow = row().w_full().gap(12.0).flex_wrap();
        for f in &embed.fields {
            let mut fc = col()
                .gap(2.0)
                .child(discord_md::render_inline_rich(
                    &f.name,
                    &[],
                    &ch_lookup,
                    &role_lookup,
                    &sc_lookup,
                    &emoji_resolver,
                    type_label(),
                    fg_secondary(),
                    msg_id,
                    true,
                    false,
                ))
                .child(discord_md::render_markdown_full(
                    &f.value,
                    &[],
                    &ch_lookup,
                    &role_lookup,
                    &sc_lookup,
                    &emoji_resolver,
                    msg_id,
                    true,
                ));
            if f.inline {
                fc = fc.min_w(130.0).grow(1.0);
            } else {
                fc = fc.w_full();
            }
            frow = frow.child(fc);
        }
        text_col = text_col.child(frow);
    }
    let mut media_below: Option<El> = None;
    let mut media_side: Option<El> = None;
    let video_embed = embed.video.is_some()
        || embed
            .kind
            .as_deref()
            .is_some_and(|k| matches!(k, "video" | "gifv"));
    if s.discord.settings_ext.user.inline_embed_media && video_embed {
        let poster = embed.thumbnail.as_ref().or(embed.image.as_ref());
        let poster_url = poster.and_then(|m| {
            m.proxy_url
                .as_deref()
                .or(m.url.as_deref())
                .filter(|u| !exo_rpc::remote_art::is_video_url(u))
        });
        let play_target = embed
            .url
            .clone()
            .or_else(|| embed.video.as_ref().and_then(|v| v.url.clone()))
            .unwrap_or_default();
        let mut tile = el()
            .key(format!("dc-embed-video-{msg_id}-{embed_idx}"))
            .role("button")
            .label(format!(
                "Play {}",
                embed.title.clone().unwrap_or_else(|| "video".into())
            ))
            .focusable(true)
            .dc_focus(RADIUS_SMALL)
            .w(MEDIA_WIDE_W)
            .h(MEDIA_WIDE_H)
            .radius(RADIUS_SMALL)
            .continuous_corners()
            .clip_rounded(RADIUS_SMALL)
            .fill(placeholder_fill())
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .on_press(move |s: &mut AppState| s.open_external_url(&play_target));
        if let Some(media) = poster
            && let Some(url) = poster_url
            && let Some((px, decoded_size)) = resolve_chat_embed_media_pixels(
                s,
                &format!("emb-video:{msg_id}:{embed_idx}"),
                msg_id,
                media,
                url,
                (EMBED_MEDIA_MAX_W, MEDIA_WIDE_H),
                scale,
            )
        {
            let (pw, ph) = embed_image_box_dims(
                media.width,
                media.height,
                decoded_size,
                EMBED_MEDIA_MAX_W,
                MEDIA_WIDE_H,
            );
            tile = tile.w(pw).h(ph).pixels_fit(&px, SurfaceFit::Fit);
        }
        media_below = Some(
            tile.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .center()
                    .inert()
                    .a11y_hidden()
                    .child(
                        el().size(48.0, 48.0)
                            .radius(24.0)
                            .fill(BG.alpha(0.72))
                            .center()
                            .child(icon_play(20.0, FG)),
                    ),
            ),
        );
    }
    if media_below.is_none()
        && s.discord.settings_ext.user.inline_embed_media
        && let Some(media) = embed.image.as_ref()
        && let Some(url) = media
            .proxy_url
            .as_deref()
            .or(media.url.as_deref())
            .filter(|u| !exo_rpc::remote_art::is_video_url(u))
        && let Some((px, decoded_size)) = resolve_chat_embed_media_pixels(
            s,
            &format!("emb-img:{msg_id}:{embed_idx}"),
            msg_id,
            media,
            url,
            (EMBED_MEDIA_MAX_W, EMBED_MEDIA_MAX_H),
            scale,
        )
    {
        let (mw, mh) = embed_image_box_dims(
            media.width,
            media.height,
            decoded_size,
            EMBED_MEDIA_MAX_W,
            EMBED_MEDIA_MAX_H,
        );
        let orig_c = media.url.clone().unwrap_or_else(|| url.to_string());
        let lb_src = url.to_string();
        let lb_orig = orig_c.clone();
        let lb_cap = embed.title.clone().unwrap_or_default();
        let lb_mid = format!("emb-img:{msg_id}:{embed_idx}");
        media_below = Some(
            el().role("button")
                .key(format!("dc-embed-image-{msg_id}-{embed_idx}"))
                .label("Open image")
                .focusable(true)
                .dc_focus(RADIUS_SMALL)
                .w(mw)
                .h(mh)
                .radius(RADIUS_SMALL)
                .continuous_corners()
                .clip_rounded(RADIUS_SMALL)
                .cursor(Cursor::Pointer)
                .hit()
                .on_press(move |s: &mut AppState| {
                    if let Some(cid) = s.active_chat_channel_id() {
                        s.open_channel_media_lightbox(
                            &cid,
                            Some(&lb_mid),
                            &lb_src,
                            &lb_orig,
                            &lb_cap,
                            &lb_cap,
                        );
                    } else {
                        s.open_discord_lightbox(
                            vec![LightboxSlide {
                                src: lb_src.clone(),
                                original_url: lb_orig.clone(),
                                caption: lb_cap.clone(),
                                alt: lb_cap.clone(),
                            }],
                            0,
                        );
                    }
                })
                .on_secondary_press(move |s: &mut AppState, p, tx| {
                    s.discord.chat.links.image_menu = Some(ImageMenuState {
                        original_url: orig_c.clone(),
                        x: p.x,
                        y: p.y,
                    });
                    tx.focus_when_shown("dc-image-menu-copy", true);
                })
                .pixels_fit(&px, SurfaceFit::Fit),
        );
    } else if s.discord.settings_ext.user.inline_embed_media
        && let Some(media) = embed.thumbnail.as_ref()
        && let Some(url) = media
            .proxy_url
            .as_deref()
            .or(media.url.as_deref())
            .filter(|u| !exo_rpc::remote_art::is_video_url(u))
    {
        let has_copy = embed.title.is_some() || embed.description.is_some();
        let (max_w, max_h) = if has_copy {
            (EMBED_THUMB_W, EMBED_THUMB_W)
        } else {
            (EMBED_MEDIA_MAX_W, EMBED_MEDIA_MAX_H)
        };
        if let Some((px, decoded_size)) = resolve_chat_embed_media_pixels(
            s,
            &format!("emb-thumb:{msg_id}:{embed_idx}"),
            msg_id,
            media,
            url,
            (max_w, max_h),
            scale,
        ) {
            let orig_c = media.url.clone().unwrap_or_else(|| url.to_string());
            let lb_src = url.to_string();
            let lb_orig = orig_c.clone();
            let lb_cap = embed.title.clone().unwrap_or_default();
            let lb_mid = format!("emb-thumb:{msg_id}:{embed_idx}");
            let (tw, th) =
                embed_image_box_dims(media.width, media.height, decoded_size, max_w, max_h);
            media_side = Some(
                el().role("button")
                    .key(format!("dc-embed-thumb-{msg_id}-{embed_idx}"))
                    .label("Open image")
                    .focusable(true)
                    .dc_focus(RADIUS_SMALL)
                    .w(tw)
                    .h(th)
                    .radius(RADIUS_SMALL)
                    .continuous_corners()
                    .clip_rounded(RADIUS_SMALL)
                    .cursor(Cursor::Pointer)
                    .hit()
                    .on_press(move |s: &mut AppState| {
                        if let Some(cid) = s.active_chat_channel_id() {
                            s.open_channel_media_lightbox(
                                &cid,
                                Some(&lb_mid),
                                &lb_src,
                                &lb_orig,
                                &lb_cap,
                                &lb_cap,
                            );
                        } else {
                            s.open_discord_lightbox(
                                vec![LightboxSlide {
                                    src: lb_src.clone(),
                                    original_url: lb_orig.clone(),
                                    caption: lb_cap.clone(),
                                    alt: lb_cap.clone(),
                                }],
                                0,
                            );
                        }
                    })
                    .on_secondary_press(move |s: &mut AppState, p, tx| {
                        s.discord.chat.links.image_menu = Some(ImageMenuState {
                            original_url: orig_c.clone(),
                            x: p.x,
                            y: p.y,
                        });
                        tx.focus_when_shown("dc-image-menu-copy", true);
                    })
                    .pixels_fit(&px, SurfaceFit::Fit),
            );
        }
    }
    if let Some(ref f) = embed.footer
        && let Some(footer_txt) = f.text.as_deref().filter(|t| !t.is_empty())
    {
        let mut frow = row().gap(6.0).center_y();
        if let Some(icon_url) = f.proxy_icon_url.as_deref().or(f.icon_url.as_deref())
            && let Some(img) = s.remote_image_sized(icon_url, 24.0, scale)
        {
            frow = frow.child(
                el().size(16.0, 16.0)
                    .radius(4.0)
                    .clip_rounded(4.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        }
        frow = frow.child(
            el().grow(1.0)
                .min_w(0.0)
                .child(discord_md::render_inline_rich(
                    footer_txt,
                    &[],
                    &ch_lookup,
                    &role_lookup,
                    &sc_lookup,
                    &emoji_resolver,
                    type_label(),
                    fg_tertiary(),
                    msg_id,
                    true,
                    false,
                )),
        );
        text_col = text_col.child(frow);
    }

    let mut card_col = col().grow(1.0).min_w(0.0).gap(8.0);
    card_col = card_col.child(match media_side {
        Some(thumb) => row()
            .w_full()
            .gap(12.0)
            .items_start()
            .child(text_col)
            .child(thumb),
        None => text_col,
    });
    if let Some(below) = media_below {
        card_col = card_col.child(below);
    }
    row()
        .key(format!("dc-embed-{msg_id}-{embed_idx}"))
        .role("group")
        .label(format!(
            "{} embed",
            embed
                .provider
                .as_ref()
                .and_then(|p| p.name.as_deref())
                .or(embed.title.as_deref())
                .unwrap_or("Link")
        ))
        .w_full()
        .min_w(0.0)
        .max_w(EMBED_W)
        .pt(EMBED_PAD_TOP)
        .radius(RADIUS_SMALL)
        .continuous_corners()
        .clip_rounded(RADIUS_SMALL)
        .fill(card_surface())
        .child(
            el().key(format!("dc-embed-bar-{msg_id}-{embed_idx}"))
                .w(EMBED_BAR_W)
                .fill(embed_bar_color(embed))
                .inert(),
        )
        .child(card_col.pl(EMBED_PAD).pr(EMBED_PAD).py(EMBED_PAD))
}

fn render_attachment(
    s: &AppState,
    att: &DiscordAttachment,
    msg_id: &str,
    channel_id: &str,
    scale: f32,
) -> El {
    let is_spoiler = (att.filename.starts_with("SPOILER_") || (att.flags & 8) != 0)
        && !s.discord.chat.links.revealed_media.contains(&att.id)
        && !spoilers_auto_revealed(s, channel_id);

    if att.is_image() && s.discord.settings_ext.user.inline_attachment_media {
        let url = att.best_image_url().to_string();
        let orig_url = att.url.clone();
        let att_id = att.id.clone();
        let alt_open = s.discord.chat.links.alt_shown.contains(&att.id);
        let (box_w, box_h) = match (att.width, att.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => inline_media_box(w as f32, h as f32),
            _ => (MEDIA_WIDE_W, MEDIA_WIDE_H),
        };

        if is_spoiler {
            let reveal_id = att.id.clone();
            return el()
                .key(format!("dc-att-sp-{}", att.id))
                .role("button")
                .label_static("Show spoiler")
                .focusable(true)
                .dc_focus(crate::discord_look::RADIUS)
                .w(box_w)
                .h(box_h)
                .radius(crate::discord_look::RADIUS)
                .continuous_corners()
                .fill(placeholder_fill())
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .center()
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .on_press(move |s: &mut AppState| {
                    s.discord
                        .chat
                        .links
                        .revealed_media
                        .insert(reveal_id.clone());
                })
                .child(
                    el().px(14.0).py(6.0).radius(RADIUS_PILL).fill(BG).child(
                        text("Spoiler · Click to show")
                            .font(type_detail())
                            .color(FG),
                    ),
                );
        }

        let mut frame = if let Some(classified) = exo_rpc::remote_art::classify_gif_attachment(att)
        {
            render_inline_gif_tile(
                s,
                format!("att:{}", att.id),
                msg_id,
                &classified,
                box_w,
                box_h,
                scale,
            )
        } else {
            let orig_menu = orig_url.clone();
            let lb_src = url.clone();
            let lb_orig = orig_url.clone();
            let lb_cap = att.filename.clone();
            let lb_alt = att.description.clone().unwrap_or_default();
            let lb_mid = format!("att:{}", att.id);
            let mut img_frame = el()
                .key(format!("dc-att-img-{}", att.id))
                .role("button")
                .label(format!("Open image {}", att.filename))
                .focusable(true)
                .dc_focus(crate::discord_look::RADIUS)
                .w(box_w)
                .h(box_h)
                .radius(crate::discord_look::RADIUS)
                .continuous_corners()
                .clip_rounded(crate::discord_look::RADIUS)
                .fill(placeholder_fill())
                .cursor(Cursor::Pointer)
                .hit()
                .on_press(move |s: &mut AppState| {
                    if let Some(cid) = s.active_chat_channel_id() {
                        s.open_channel_media_lightbox(
                            &cid,
                            Some(&lb_mid),
                            &lb_src,
                            &lb_orig,
                            &lb_cap,
                            &lb_alt,
                        );
                    } else {
                        s.open_discord_lightbox(
                            vec![LightboxSlide {
                                src: lb_src.clone(),
                                original_url: lb_orig.clone(),
                                caption: lb_cap.clone(),
                                alt: lb_alt.clone(),
                            }],
                            0,
                        );
                    }
                })
                .on_secondary_press(move |s: &mut AppState, p, tx| {
                    s.discord.chat.links.image_menu = Some(ImageMenuState {
                        original_url: orig_menu.clone(),
                        x: p.x,
                        y: p.y,
                    });
                    tx.focus_when_shown("dc-image-menu-copy", true);
                });
            let mut rendered_att_px: Option<rune::Pixels> = None;
            let (cap_w, cap_h) = chat_anim_box_cap(box_w, box_h);
            let att_slot = if url_may_be_animated_image(&url) {
                s.discord_chat_anim_clip_status(&url, cap_w, cap_h)
            } else {
                None
            };
            match att_slot {
                Some(ImageAnimSlot::Ready(clip)) => {
                    if clip.is_animated() {
                        let slot_key = format!("att-anim:{}", att.id);
                        if s.discord_gif_should_play_msg(msg_id)
                            && s.bind_discord_chat_anim(&slot_key, msg_id, &clip)
                        {
                            rendered_att_px = Some(clip.pixels.clone());
                        } else {
                            s.unbind_discord_chat_anim(&slot_key);
                            rendered_att_px = Some(s.static_clip_frame_pixels(&clip));
                        }
                    } else {
                        rendered_att_px = Some(clip.pixels.clone());
                    }
                }
                Some(ImageAnimSlot::Loading | ImageAnimSlot::Failed) => {}
                None => {
                    if let Some(img) = s.remote_image_sized(&url, box_w, scale) {
                        let px = if image_is_multiframe(&img)
                            && !s.discord_gif_should_play_msg(msg_id)
                        {
                            s.static_frame_pixels(&img)
                        } else {
                            img.pixels().clone()
                        };
                        rendered_att_px = Some(px);
                    }
                }
            }
            if let Some(px) = rendered_att_px {
                img_frame = img_frame.pixels_fit(&px, SurfaceFit::Fit);
            } else {
                img_frame = img_frame.center().child(
                    text(att.filename.clone())
                        .font(type_detail())
                        .color(fg_secondary()),
                );
            }
            img_frame
        };
        if let Some(ref desc) = att.description
            && !desc.is_empty()
        {
            let aid_alt = att_id.clone();
            frame = frame.child(
                el().key(format!("dc-att-alt-{}", att.id))
                    .role("button")
                    .label_static("Toggle image description")
                    .focusable(true)
                    .expanded(alt_open)
                    .pin(Some(8.0), None, None, Some(8.0))
                    .min_w(32.0)
                    .min_h(24.0)
                    .px(8.0)
                    .center()
                    .radius(RADIUS_SMALL)
                    .fill(BG.alpha(0.82))
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT)
                    .dc_focus(RADIUS_SMALL)
                    .cursor(Cursor::Pointer)
                    .hit()
                    .press_on_down()
                    .on_press(move |s: &mut AppState| {
                        if !s.discord.chat.links.alt_shown.remove(&aid_alt) {
                            s.discord.chat.links.alt_shown.insert(aid_alt.clone());
                        }
                    })
                    .child(text("ALT").font(type_label()).color(FG)),
            );
            if alt_open {
                return col().gap(4.0).child(frame).child(
                    el().w(box_w)
                        .px(10.0)
                        .py(6.0)
                        .radius(RADIUS_SMALL)
                        .fill(placeholder_fill())
                        .child(
                            text(desc.clone())
                                .font(type_label())
                                .color(fg_secondary())
                                .w_full()
                                .wrap(),
                        ),
                );
            }
        }
        return frame;
    }

    if is_text_preview_filename(&att.filename, att.content_type.as_deref()) {
        let mut card = col()
            .key(format!("dc-att-txt-{}", att.id))
            .w(460.0)
            .max_w(520.0)
            .radius(crate::discord_look::RADIUS)
            .fill(card_surface());
        match s.discord.chat.links.file_texts.get(&att.url) {
            Some(FileTextEntry::Loaded {
                text: body_txt,
                left,
                expanded,
            }) => {
                let lines: Vec<&str> = body_txt.lines().collect();
                let long = lines.len() > 6 || *left > 0;
                let preview = if *expanded {
                    if *left > 0 {
                        format!("{body_txt}\n… {} more", format_bytes(*left))
                    } else {
                        body_txt.clone()
                    }
                } else {
                    lines.iter().take(6).copied().collect::<Vec<_>>().join("\n")
                };
                card = card.child(
                    el().w_full()
                        .px(12.0)
                        .py(8.0)
                        .fill(discord_md::md_code_block_bg())
                        .child(
                            text(preview)
                                .font(type_label())
                                .color(discord_md::md_code_fg())
                                .w_full()
                                .wrap(),
                        ),
                );
                if long {
                    let u = att.url.clone();
                    let line_word = if lines.len() == 1 { "line" } else { "lines" };
                    card = card.child(
                        el().key(format!("dc-att-exp-{}", att.id))
                            .role("button")
                            .label(if *expanded {
                                "Collapse file text"
                            } else {
                                "Expand file text"
                            })
                            .focusable(true)
                            .expanded(*expanded)
                            .w_full()
                            .min_h(28.0)
                            .px(12.0)
                            .py(6.0)
                            .hover(hover_fill())
                            .press(pressed_fill())
                            .hover_motion(MOTION_IN, MOTION_OUT)
                            .dc_focus(0.0)
                            .cursor(Cursor::Pointer)
                            .hit()
                            .press_on_down()
                            .on_press(move |s: &mut AppState| s.toggle_file_text_expand(&u))
                            .child(
                                text(if *expanded {
                                    format!("Collapse ({} {line_word})", lines.len())
                                } else {
                                    format!(
                                        "Expand ({}{} {line_word})",
                                        lines.len(),
                                        if *left > 0 { "+" } else { "" }
                                    )
                                })
                                .font(type_label())
                                .color(FG),
                            ),
                    );
                }
            }
            Some(FileTextEntry::Loading) => {
                card = card.child(
                    el().px(12.0).py(8.0).child(
                        text("Loading preview…")
                            .font(type_label())
                            .color(fg_tertiary()),
                    ),
                );
            }
            _ => {}
        }
        let open_u = att.url.clone();
        return card.child(
            row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(8.0)
                .center_y()
                .child(icon_paperclip(16.0, fg_secondary()))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(att.filename.clone())
                                .font(type_detail())
                                .color(FG)
                                .truncate(),
                        )
                        .child(
                            text(format_bytes(att.size))
                                .font(type_label())
                                .color(fg_tertiary()),
                        ),
                )
                .child(
                    tiny_action(
                        format!("dc-att-dl-{}", att.id),
                        "Open file",
                        false,
                        icon_download(16.0, fg_secondary()),
                    )
                    .on_press(move |s: &mut AppState| s.open_external_url(&open_u)),
                ),
        );
    }

    let open_u = att.url.clone();
    row()
        .key(format!("dc-att-file-{}", att.id))
        .role("link")
        .label(format!("Open file {}", att.filename))
        .focusable(true)
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .fill(card_surface())
        .hover(hover_fill())
        .cursor(Cursor::Pointer)
        .hit()
        .press_on_down()
        .on_press(move |s: &mut AppState| s.open_external_url(&open_u))
        .child(icon_paperclip(16.0, fg_secondary()))
        .child(text(att.filename.clone()).font(type_detail()).color(FG))
        .child(
            text(format_bytes(att.size))
                .font(type_label())
                .color(fg_tertiary()),
        )
        .child(icon_external(12.0, fg_tertiary()))
}

fn render_message_components(
    s: &AppState,
    msg: &DiscordMessage,
    row_hovered: bool,
    scale: f32,
) -> El {
    let mut wrap = col().w_full().gap(6.0).pt(4.0);
    for (i, comp) in msg.components.iter().enumerate() {
        wrap = wrap.child(render_component_node(s, msg, comp, i, row_hovered, scale));
    }
    if let Some(ref err) = s.discord.chat.apps.component_error {
        wrap = wrap.child(text(err.clone()).font(type_label()).color(bad()));
    }
    wrap
}

fn render_component_node(
    s: &AppState,
    msg: &DiscordMessage,
    comp: &DiscordAppComponent,
    idx: usize,
    row_hovered: bool,
    scale: f32,
) -> El {
    match comp.kind {
        1 => {
            let mut r = row().w_full().gap(6.0).flex_wrap().center_y();
            for (ci, child) in comp.components.iter().enumerate() {
                r = r.child(render_component_node(
                    s,
                    msg,
                    child,
                    idx * 31 + ci,
                    row_hovered,
                    scale,
                ));
            }
            r
        }
        2 => {
            let style = comp.style.unwrap_or(2);
            let is_link = style == 5;
            let label = comp.label.clone().unwrap_or_default();
            let emoji_raw = comp.emoji.as_ref().and_then(|e| e.name.as_deref());
            let busy = comp
                .custom_id
                .as_deref()
                .is_some_and(|id| s.discord.chat.apps.component_busy.as_deref() == Some(id));
            let inactive = comp.disabled || busy;
            let accessible_label = if !label.is_empty() {
                label.clone()
            } else if let Some(raw) = emoji_raw {
                readable_emoji_name(raw)
            } else {
                "Button".to_string()
            };
            let fill = match style {
                1 => FG,
                3 => exo_kit::track_fill(),
                4 => control_fill(),
                _ => placeholder_fill(),
            };
            let hover_c = match style {
                1 => FG.alpha(0.92),
                3 => exo_kit::track_fill(),
                4 => exo_kit::control_hover(),
                _ => hover_fill(),
            };
            let fg_c = match style {
                1 => PRIMARY_FG,
                4 => bad(),
                _ => FG,
            };
            let mut btn = row()
                .key(format!("dc-comp-btn-{}-{idx}", msg.id))
                .role(if is_link { "link" } else { "button" })
                .label(accessible_label)
                .focusable(!inactive)
                .disabled(inactive)
                .h(30.0)
                .px(12.0)
                .gap(6.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(fill)
                .opacity(if inactive { DISABLED_ALPHA } else { 1.0 })
                .cursor(if inactive {
                    Cursor::NotAllowed
                } else {
                    Cursor::Pointer
                })
                .dc_focus(RADIUS_SMALL)
                .hit();
            if busy {
                btn = btn.child(text("Sending…").font(type_detail()).color(fg_c));
            } else {
                if let Some(ref em) = comp.emoji {
                    btn = btn.child(discord_pickers::discord_emoji_el(
                        s,
                        em,
                        16.0,
                        row_hovered,
                        scale,
                    ));
                }
                if !label.is_empty() {
                    btn = btn.child(text(label).font(type_detail()).color(fg_c));
                }
            }
            if !inactive {
                btn = btn
                    .hover(hover_c)
                    .press(pressed_fill())
                    .press_on_down()
                    .press_scale(PRESS_SCALE)
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT);
            }
            if is_link {
                btn = btn.child(icon_external(12.0, fg_c));
                if !inactive && let Some(ref url) = comp.url {
                    let u = url.clone();
                    btn = btn.on_press(move |s: &mut AppState| s.open_external_url(&u));
                }
            } else if !inactive && let Some(ref custom_id) = comp.custom_id {
                let cid = msg.channel_id.clone();
                let mid = msg.id.clone();
                let app_id = msg
                    .application_id
                    .clone()
                    .unwrap_or_else(|| msg.author.id.clone());
                let flags = msg.flags;
                let ctype = comp.kind;
                let cust = custom_id.clone();
                btn = btn.on_press(move |s: &mut AppState| {
                    s.press_message_component(ComponentPress {
                        channel_id: &cid,
                        message_id: &mid,
                        application_id: &app_id,
                        message_flags: flags,
                        component_type: ctype,
                        custom_id: &cust,
                        values: None,
                    });
                });
            }
            btn
        }
        3 | 5 | 6 | 7 | 8 => {
            let select_id = format!("{}:{idx}", msg.id);
            let is_open = s.discord.chat.apps.open_select_id.as_deref() == Some(select_id.as_str());
            let placeholder = comp
                .placeholder
                .clone()
                .unwrap_or_else(|| "Select an option".into());
            let sid_toggle = select_id.clone();
            let has_options = !comp.options.is_empty();
            let inactive = comp.disabled;
            let mut trigger = row()
                .key(format!("dc-comp-sel-{select_id}"))
                .role("button")
                .label(placeholder.clone())
                .focusable(!inactive)
                .disabled(inactive)
                .expanded(is_open)
                .w(300.0)
                .h(34.0)
                .px(10.0)
                .justify_between()
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(placeholder_fill())
                .opacity(if inactive { DISABLED_ALPHA } else { 1.0 })
                .cursor(if inactive {
                    Cursor::NotAllowed
                } else {
                    Cursor::Pointer
                })
                .dc_focus(RADIUS_SMALL)
                .hit()
                .child(text(placeholder).font(type_detail()).color(fg_secondary()))
                .child(if is_open {
                    icon_chevron_up(16.0, fg_tertiary())
                } else {
                    icon_chevron_down(16.0, fg_tertiary())
                });
            if !inactive {
                trigger = trigger
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .press_on_down()
                    .press_scale(ROW_PRESS_SCALE)
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT)
                    .on_press_tx(move |s: &mut AppState, tx| {
                        if s.discord.chat.apps.open_select_id.as_deref()
                            == Some(sid_toggle.as_str())
                        {
                            s.discord.chat.apps.open_select_id = None;
                        } else {
                            s.discord.chat.apps.open_select_id = Some(sid_toggle.clone());
                            if has_options {
                                tx.focus_when_shown(format!("dc-comp-sopt-{sid_toggle}-0"), true);
                            }
                        }
                    });
            }
            trigger
        }
        9 => {
            let mut inner = col().grow(1.0).min_w(0.0).gap(4.0);
            for (ci, child) in comp.components.iter().enumerate() {
                inner = inner.child(render_component_node(
                    s,
                    msg,
                    child,
                    idx * 31 + ci,
                    row_hovered,
                    scale,
                ));
            }
            let mut sec = row().w_full().gap(10.0).center_y().child(inner);
            if let Some(ref acc) = comp.accessory {
                sec = sec.child(render_component_node(
                    s,
                    msg,
                    acc,
                    idx * 31 + 99,
                    row_hovered,
                    scale,
                ));
            }
            sec
        }
        10 => {
            let ch_lookup = |id: &str| lookup_channel_name(s, id);
            let role_lookup = |id: &str| lookup_role(s, id);
            let sc_lookup = |name: &str| discord_pickers::lookup_guild_emoji_by_name(s, name);
            let em_res = |eid: &str, animated: bool, px: f32| {
                discord_pickers::emoji_inline_pixels(s, eid, animated, row_hovered, px, scale)
            };
            discord_md::render_markdown_full(
                comp.content.as_deref().unwrap_or(""),
                &msg.mentions,
                &ch_lookup,
                &role_lookup,
                &sc_lookup,
                &em_res,
                &msg.id,
                true,
            )
        }
        14 => el().w_full().h(1.0).fill(hairline()),
        17 => {
            let mut inner = col().grow(1.0).min_w(0.0).gap(6.0);
            for (ci, child) in comp.components.iter().enumerate() {
                inner = inner.child(render_component_node(
                    s,
                    msg,
                    child,
                    idx * 31 + ci,
                    row_hovered,
                    scale,
                ));
            }
            row()
                .w_full()
                .min_w(0.0)
                .max_w(EMBED_W)
                .pt(EMBED_PAD_TOP)
                .child(inner)
        }
        _ => el(),
    }
}

fn render_link_cards(s: &AppState, msg: &DiscordMessage, is_mine: bool, scale: f32) -> Vec<El> {
    let mut out = Vec::new();
    if !msg.content.contains("://") {
        return out;
    }
    let lower_content = msg.content.to_ascii_lowercase();
    if lower_content.contains("spotify.")
        && let Some(jam_url) = extract_spotify_jam_url(&msg.content)
        && s.discord
            .chat
            .links
            .jams
            .get(&jam_url)
            .copied()
            .unwrap_or(false)
    {
        let u = jam_url.clone();
        out.push(
            col()
                .w(380.0)
                .padding(12.0)
                .gap(8.0)
                .radius(crate::discord_look::RADIUS)
                .fill(card_surface())
                .child(
                    text("Invite to a Spotify Jam")
                        .font(type_label())
                        .color(fg_secondary()),
                )
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(
                            col()
                                .child(text("Spotify Jam").font(type_section()).color(FG))
                                .child(
                                    text("Listen together")
                                        .font(type_detail())
                                        .color(fg_secondary()),
                                ),
                        )
                        .child(
                            primary_button("dc-jam", "Join", None)
                                .key(format!("dc-jam-{}", msg.id))
                                .on_press(move |s: &mut AppState| s.open_external_url(&u)),
                        ),
                ),
        );
    }

    if msg.content.contains("discord.gg/")
        || msg.content.contains("discord.com/invite/")
        || msg.content.contains("discordapp.com/invite/")
    {
        for code in extract_invite_codes(&msg.content) {
            match s.discord.chat.links.invites.get(&code) {
                Some(InviteCardEntry::Loaded(inv)) => {
                    let title = inv.name.clone().unwrap_or_else(|| "Discord server".into());
                    let joined = inv.joined;
                    let code_c = code.clone();
                    let gid_c = inv.guild_id.clone();
                    let cid_c = inv.channel_id.clone();
                    let subtitle = match (inv.online, inv.members) {
                        (Some(o), Some(m)) => format!(
                            "{o} online · {m} {}",
                            if m == 1 { "member" } else { "members" }
                        ),
                        (None, Some(m)) => {
                            format!("{m} {}", if m == 1 { "member" } else { "members" })
                        }
                        _ => "Server invite".into(),
                    };
                    out.push(
                        col()
                            .key(format!("dc-invcard-{}-{code}", msg.id))
                            .w(400.0)
                            .padding(12.0)
                            .gap(8.0)
                            .radius(crate::discord_look::RADIUS)
                            .fill(card_surface())
                            .child(
                                text(if is_mine {
                                    "Invite sent to join a server"
                                } else {
                                    "Invite received to join a server"
                                })
                                .font(type_label())
                                .color(fg_secondary()),
                            )
                            .child(
                                row()
                                    .w_full()
                                    .gap(10.0)
                                    .center_y()
                                    .child(avatar_box(
                                        s,
                                        inv.icon.as_deref(),
                                        &title,
                                        40.0,
                                        10.0,
                                        None,
                                        false,
                                        scale,
                                    ))
                                    .child(
                                        col()
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .child(
                                                text(title)
                                                    .font(type_control())
                                                    .color(FG)
                                                    .truncate(),
                                            )
                                            .child(
                                                text(subtitle)
                                                    .font(type_label())
                                                    .color(fg_secondary()),
                                            ),
                                    )
                                    .child(if joined {
                                        quiet_button("dc-inv-go", "Joined", None, false)
                                            .key(format!("dc-inv-go-{code}"))
                                            .on_press(move |s: &mut AppState| {
                                                if let Some(ref g) = gid_c {
                                                    s.open_discord_guild(g);
                                                    if let Some(ref c) = cid_c {
                                                        s.open_discord_channel(c);
                                                    }
                                                }
                                            })
                                    } else {
                                        primary_button("dc-inv-join", "Join", None)
                                            .key(format!("dc-inv-join-{code}"))
                                            .on_press(move |s: &mut AppState| {
                                                s.join_invite_code(&code_c)
                                            })
                                    }),
                            ),
                    );
                }
                Some(InviteCardEntry::Invalid) => {
                    out.push(
                        col()
                            .w(400.0)
                            .padding(12.0)
                            .gap(4.0)
                            .radius(crate::discord_look::RADIUS)
                            .fill(card_surface())
                            .child(
                                text("This invite link isn’t valid.")
                                    .font(type_control())
                                    .color(fg_secondary()),
                            )
                            .child(
                                text(if is_mine {
                                    "Send a new invite."
                                } else {
                                    "Ask for a new invite."
                                })
                                .font(type_label())
                                .color(fg_tertiary()),
                            ),
                    );
                }
                _ => {}
            }
        }
    }

    if msg.content.contains("discord.gift/") || msg.content.contains("discord.com/gifts/") {
        for code in extract_gift_codes(&msg.content) {
            match s.discord.chat.links.gifts.get(&code) {
                Some(GiftCardEntry::Loaded(gift)) => {
                    let claimed = gift.redeemed;
                    out.push(
                        col()
                            .key(format!("dc-gift-{}-{code}", msg.id))
                            .w(400.0)
                            .padding(12.0)
                            .gap(8.0)
                            .radius(crate::discord_look::RADIUS)
                            .fill(card_surface())
                            .child(
                                text(match gift.gifter.as_deref() {
                                    Some(g) => format!("{g} sent a gift"),
                                    None if is_mine => "Gift sent".into(),
                                    None => "Gift received".into(),
                                })
                                .font(type_label())
                                .color(fg_secondary()),
                            )
                            .child(
                                row()
                                    .w_full()
                                    .gap(10.0)
                                    .center_y()
                                    .child(icon_sparkles(20.0, FG))
                                    .child(
                                        col()
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .child(
                                                text(gift.name.clone())
                                                    .font(type_control())
                                                    .color(FG)
                                                    .truncate(),
                                            )
                                            .child(
                                                text(if claimed {
                                                    "Claimed"
                                                } else {
                                                    "Ready to claim"
                                                })
                                                .font(type_label())
                                                .color(fg_secondary()),
                                            ),
                                    ),
                            ),
                    );
                }
                Some(GiftCardEntry::Invalid) => {
                    out.push(
                        col()
                            .w(400.0)
                            .padding(12.0)
                            .gap(4.0)
                            .radius(crate::discord_look::RADIUS)
                            .fill(card_surface())
                            .child(
                                text("This gift expired or isn’t valid")
                                    .font(type_control())
                                    .color(fg_secondary()),
                            )
                            .child(
                                text("This gift code can no longer be claimed.")
                                    .font(type_label())
                                    .color(fg_tertiary()),
                            ),
                    );
                }
                _ => {}
            }
        }
    }

    out
}

fn system_message_row(s: &AppState, msg: &DiscordMessage) -> Option<El> {
    let my_id = s.discord.home.me.as_ref().map(|m| m.id.as_str());
    let name = msg.display_name().to_string();
    let sent = msg.sent_at(to_local_date);
    let compact = s.discord.chat_compact;
    let hour_cycle = s.discord.settings_ext.user.timestamp_hour_cycle;
    let row_px = if compact { 12.0 } else { 16.0 };
    let row_py = if compact { 2.0 } else { 6.0 };
    let ts_el = || -> El {
        match sent {
            Some(at) => text(format_message_time(at, hour_cycle))
                .label(full_local_datetime_label(at, hour_cycle))
                .font(type_label())
                .color(fg_tertiary()),
            None => el(),
        }
    };
    match msg.msg_type {
        3 => {
            let ended = msg
                .call
                .as_ref()
                .and_then(|c| c.ended_timestamp.as_deref())
                .is_some();
            let missed = ended
                && my_id.is_some_and(|me| {
                    msg.author.id != me
                        && !msg
                            .call
                            .as_ref()
                            .is_some_and(|c| c.participants.iter().any(|p| p == me))
                });
            let line = if missed {
                format!("Missed a call from {name}.")
            } else {
                format!("{name} started a call.")
            };
            Some(
                row()
                    .key(format!("dc-msg-row-{}", msg.id))
                    .role("listitem")
                    .w_full()
                    .px(row_px)
                    .py(row_py)
                    .gap(8.0)
                    .center_y()
                    .child(icon_phone(16.0, if missed { bad() } else { good() }))
                    .child(text(line).font(type_detail()).color(fg_secondary()))
                    .child(ts_el()),
            )
        }
        18 => {
            let thread_name = msg
                .thread
                .as_ref()
                .map(|t| t.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| msg.content.clone());
            let mut r = row()
                .key(format!("dc-msg-row-{}", msg.id))
                .role("listitem")
                .w_full()
                .px((row_px - 6.0).max(6.0))
                .py(row_py)
                .gap(8.0)
                .center_y()
                .child(icon_hash(16.0, fg_secondary()))
                .child(
                    text(format!("{name} started a thread: {thread_name}"))
                        .font(type_detail())
                        .color(fg_secondary()),
                )
                .child(ts_el());
            if let Some(ref th) = msg.thread {
                let tid = th.id.clone();
                r = r
                    .role("button")
                    .label(format!("Open thread {thread_name}"))
                    .focusable(true)
                    .radius(RADIUS_SMALL)
                    .continuous_corners()
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .dc_focus(RADIUS_SMALL)
                    .cursor(Cursor::Pointer)
                    .hit()
                    .press_on_down()
                    .on_press(move |s: &mut AppState| s.open_discord_channel(&tid));
            }
            Some(el().w_full().px(6.0).py(1.0).child(r))
        }
        46 => {
            let fields = msg
                .embeds
                .first()
                .map(|e| e.fields.as_slice())
                .unwrap_or(&[]);
            let question = fields
                .iter()
                .find(|f| f.name == "poll_question_text")
                .map(|f| f.value.as_str())
                .unwrap_or("A poll");
            let winner = fields
                .iter()
                .find(|f| f.name == "victor_answer_text")
                .map(|f| f.value.as_str());
            let votes = fields
                .iter()
                .find(|f| f.name == "victor_answer_votes")
                .and_then(|f| f.value.parse::<u32>().ok())
                .unwrap_or(0);
            let total = fields
                .iter()
                .find(|f| f.name == "total_votes")
                .and_then(|f| f.value.parse::<u32>().ok())
                .unwrap_or(0);
            let summary = if let Some(w) = winner
                && votes > 0
            {
                format!(
                    "{name}’s poll “{question}” closed. {w} won with {votes} of {total} {}.",
                    if total == 1 { "vote" } else { "votes" }
                )
            } else {
                format!("{name}’s poll “{question}” closed. There was no winner.")
            };
            Some(
                row()
                    .key(format!("dc-msg-row-{}", msg.id))
                    .role("listitem")
                    .w_full()
                    .px(row_px)
                    .py(row_py)
                    .gap(8.0)
                    .center_y()
                    .child(icon_check(16.0, FG))
                    .child(
                        text(summary)
                            .font(type_detail())
                            .color(fg_secondary())
                            .wrap(),
                    )
                    .child(ts_el()),
            )
        }
        6 => Some(
            row()
                .key(format!("dc-msg-row-{}", msg.id))
                .role("listitem")
                .w_full()
                .px(row_px)
                .py(row_py)
                .gap(8.0)
                .center_y()
                .child(icon_pin(16.0, fg_secondary()))
                .child(
                    text(format!("{name} pinned a message to this channel."))
                        .font(type_detail())
                        .color(fg_secondary()),
                )
                .child(ts_el()),
        ),
        67 => Some(
            row()
                .key(format!("dc-msg-row-{}", msg.id))
                .role("listitem")
                .w_full()
                .px(row_px)
                .py(row_py)
                .gap(8.0)
                .center_y()
                .child(icon_check(16.0, FG))
                .child(
                    text(format!("{name} accepted your friend request."))
                        .font(type_detail())
                        .color(fg_secondary()),
                )
                .child(ts_el()),
        ),
        _ => None,
    }
}

fn hash_text_emojis(
    s: &AppState,
    content: &str,
    row_hovered: bool,
    dim: f32,
    cdn_sz: u32,
    scale: f32,
    h: &mut impl Hasher,
) {
    for (eid, animated) in discord_md::extract_custom_emojis(content) {
        discord_pickers::emoji_image_status_tag(s, &eid, animated, row_hovered, dim, cdn_sz, scale)
            .hash(h);
    }
    for sc in discord_md::extract_shortcodes(content) {
        if let Some((eid, animated)) = discord_pickers::lookup_guild_emoji_by_name(s, &sc) {
            eid.hash(h);
            discord_pickers::emoji_image_status_tag(
                s,
                &eid,
                animated,
                row_hovered,
                dim,
                cdn_sz,
                scale,
            )
            .hash(h);
        }
    }
}

fn hash_component_emojis(
    s: &AppState,
    comps: &[DiscordAppComponent],
    row_hovered: bool,
    scale: f32,
    h: &mut impl Hasher,
) {
    for c in comps {
        if let Some(ref em) = c.emoji {
            em.id.hash(h);
            em.name.hash(h);
            em.animated.hash(h);
            if let Some(id) = em.id.as_deref().filter(|id| !id.is_empty()) {
                discord_pickers::emoji_image_status_tag(
                    s,
                    id,
                    em.animated,
                    row_hovered,
                    16.0,
                    48,
                    scale,
                )
                .hash(h);
            } else if let Some(n) = em.name.as_deref()
                && let Some((id, anim)) = discord_pickers::lookup_guild_emoji_by_name(s, n)
            {
                id.hash(h);
                discord_pickers::emoji_image_status_tag(s, &id, anim, row_hovered, 16.0, 48, scale)
                    .hash(h);
            }
        }
        if let Some(ref text) = c.content {
            hash_text_emojis(s, text, row_hovered, 22.0, 48, scale, h);
        }
        for opt in &c.options {
            if let Some(ref em) = opt.emoji
                && let Some(id) = em.id.as_deref().filter(|id| !id.is_empty())
            {
                discord_pickers::emoji_image_status_tag(s, id, em.animated, false, 16.0, 48, scale)
                    .hash(h);
            }
        }
        hash_component_emojis(s, &c.components, row_hovered, scale, h);
        if let Some(ref acc) = c.accessory {
            hash_component_emojis(s, std::slice::from_ref(acc), row_hovered, scale, h);
        }
    }
}

fn hash_embed_emojis(
    s: &AppState,
    emb: &DiscordEmbed,
    row_hovered: bool,
    scale: f32,
    h: &mut impl Hasher,
) {
    if let Some(author) = emb.author.as_ref().and_then(|a| a.name.as_deref()) {
        hash_text_emojis(s, author, row_hovered, 18.0, 48, scale, h);
    }
    if let Some(ref title) = emb.title {
        hash_text_emojis(s, title, row_hovered, 20.0, 48, scale, h);
    }
    if let Some(ref desc) = emb.description {
        hash_text_emojis(s, desc, row_hovered, 22.0, 48, scale, h);
    }
    for f in &emb.fields {
        f.name.hash(h);
        f.value.hash(h);
        hash_text_emojis(s, &f.name, row_hovered, 18.0, 48, scale, h);
        hash_text_emojis(s, &f.value, row_hovered, 22.0, 48, scale, h);
    }
    if let Some(footer) = emb.footer.as_ref().and_then(|f| f.text.as_deref()) {
        footer.hash(h);
        hash_text_emojis(s, footer, row_hovered, 18.0, 48, scale, h);
    }
}

fn hash_message_row_version(
    s: &AppState,
    channel_id: &str,
    msg: &DiscordMessage,
    prev: Option<&DiscordMessage>,
    scale: f32,
) -> u64 {
    let mut h = DefaultHasher::new();
    channel_id.hash(&mut h);
    msg.id.hash(&mut h);
    msg.msg_type.hash(&mut h);
    msg.content.hash(&mut h);
    msg.timestamp.hash(&mut h);
    msg.edited_timestamp.hash(&mut h);
    msg.pending.hash(&mut h);
    msg.failed.hash(&mut h);
    msg.pinned.hash(&mut h);
    msg.flags.hash(&mut h);
    msg.author.id.hash(&mut h);
    msg.author.username.hash(&mut h);
    msg.author.global_name.hash(&mut h);
    msg.author.avatar.hash(&mut h);
    msg.author.bot.hash(&mut h);
    local_today().day_index.hash(&mut h);
    if let Some(p) = prev {
        p.id.hash(&mut h);
        p.msg_type.hash(&mut h);
        p.author.id.hash(&mut h);
        p.timestamp.hash(&mut h);
    } else {
        0u8.hash(&mut h);
    }
    s.discord
        .home
        .me
        .as_ref()
        .map(|m| m.id.as_str())
        .hash(&mut h);
    s.discord.active_guild_id.hash(&mut h);
    (s.discord.chat.emoji_picker_for.as_deref() == Some(msg.id.as_str())).hash(&mut h);
    crate::discord::menu_open_on_message(s, &msg.id).hash(&mut h);
    s.discord.chat.unread_marker.get(channel_id).hash(&mut h);
    s.discord.revealed_spoilers.contains(&msg.id).hash(&mut h);
    (s.discord.chat.highlighted_message_id.as_deref() == Some(msg.id.as_str())).hash(&mut h);
    s.discord
        .chat
        .inbox
        .bookmark_ids
        .contains(&msg.id)
        .hash(&mut h);
    if let Some(gid) = s.discord.active_guild_id.as_deref()
        && let Some(c) = s
            .discord
            .chat
            .links
            .guild_colors
            .get(gid)
            .and_then(|m| m.get(&msg.author.id))
    {
        c.hash(&mut h);
    }
    if msg.content.contains("<#") || msg.content.contains("<@&") || !msg.embeds.is_empty() {
        s.discord.channels_rev.hash(&mut h);
    }
    let row_hovered = s.discord.chat.hovered_message_id.as_deref() == Some(msg.id.as_str());
    row_hovered.hash(&mut h);
    s.chrome.window_focused.hash(&mut h);
    s.discord.chat_compact.hash(&mut h);
    s.discord
        .settings_ext
        .user
        .timestamp_hour_cycle
        .hash(&mut h);
    s.discord.settings_ext.user.render_embeds.hash(&mut h);
    s.discord
        .settings_ext
        .user
        .inline_attachment_media
        .hash(&mut h);
    s.discord.settings_ext.user.render_reactions.hash(&mut h);
    s.discord.settings_ext.user.render_spoilers.hash(&mut h);
    s.discord.settings_ext.role_style.hash(&mut h);
    spoilers_auto_revealed(s, channel_id).hash(&mut h);
    s.discord_reduce_motion().hash(&mut h);
    s.discord.settings_ext.user.gif_auto_play.hash(&mut h);
    s.discord.settings_ext.user.animate_emoji.hash(&mut h);
    s.discord.settings_ext.user.animate_stickers.hash(&mut h);
    s.discord.settings_ext.user.inline_embed_media.hash(&mut h);
    s.discord.chat.gif_state_rev.hash(&mut h);
    if let Some(av) = msg.author.avatar_url() {
        s.discord_remote_image_sized(&av, 64.0, scale)
            .is_some()
            .hash(&mut h);
        if row_hovered
            && msg.author.has_animated_avatar()
            && s.discord_avatar_should_animate(true)
            && let Some(anim_av) = msg.author.avatar_url_animated(true)
        {
            s.discord_remote_image_sized(&anim_av, 64.0, scale)
                .is_some()
                .hash(&mut h);
        }
    }
    if let Some(ref r) = msg.referenced_message {
        r.id.hash(&mut h);
        r.content.hash(&mut h);
        r.author.id.hash(&mut h);
        if let Some(rav) = r.author.avatar_url() {
            s.discord_remote_image_sized(&rav, 64.0, scale)
                .is_some()
                .hash(&mut h);
        }
    }
    let jumbo_emoji = discord_md::is_custom_emoji_only_message(&msg.content);
    let inline_em_dim = if jumbo_emoji { 48.0 } else { 22.0 };
    let inline_em_cdn = if jumbo_emoji { 96 } else { 48 };
    s.discord.chat.picker.emojis.is_some().hash(&mut h);
    hash_text_emojis(
        s,
        &msg.content,
        row_hovered,
        inline_em_dim,
        inline_em_cdn,
        scale,
        &mut h,
    );
    msg.reactions.len().hash(&mut h);
    for r in &msg.reactions {
        r.count.hash(&mut h);
        r.me.hash(&mut h);
        r.me_burst.hash(&mut h);
        r.emoji.id.hash(&mut h);
        r.emoji.name.hash(&mut h);
        r.emoji.animated.hash(&mut h);
        if let Some(ref d) = r.count_details {
            d.normal.hash(&mut h);
            d.burst.hash(&mut h);
        }
        if let Some(ref eid) = r.emoji.id
            && !eid.is_empty()
        {
            discord_pickers::emoji_image_status_tag(
                s,
                eid,
                r.emoji.animated,
                row_hovered,
                18.0,
                48,
                scale,
            )
            .hash(&mut h);
        } else if let Some(ref n) = r.emoji.name
            && discord_pickers::is_custom_emoji_shortcode_name(n)
            && let Some((eid, anim)) = discord_pickers::lookup_guild_emoji_by_name(s, n)
        {
            eid.hash(&mut h);
            discord_pickers::emoji_image_status_tag(s, &eid, anim, row_hovered, 18.0, 48, scale)
                .hash(&mut h);
        }
    }
    msg.attachments.len().hash(&mut h);
    for att in &msg.attachments {
        att.id.hash(&mut h);
        att.filename.hash(&mut h);
        att.flags.hash(&mut h);
        s.discord
            .chat
            .links
            .revealed_media
            .contains(&att.id)
            .hash(&mut h);
        s.discord
            .chat
            .links
            .alt_shown
            .contains(&att.id)
            .hash(&mut h);
        if let Some(classified) = exo_rpc::remote_art::classify_gif_attachment(att) {
            let (box_w, box_h) = match (att.width, att.height) {
                (Some(w), Some(h)) if w > 0 && h > 0 => inline_media_box(w as f32, h as f32),
                _ => (MEDIA_WIDE_W, MEDIA_WIDE_H),
            };
            let max_dim = box_w.max(320.0);
            let (cap_w, cap_h) = chat_anim_box_cap(box_w, box_h);
            s.discord_gif_should_play_msg(&msg.id).hash(&mut h);
            if let Some(ref p) = classified.poster_url {
                let tag = match s.remote_image_status(p, max_dim, scale) {
                    RemoteImageStatus::Loaded(_) => 1u8,
                    RemoteImageStatus::Loading => 2u8,
                    RemoteImageStatus::Failed => 3u8,
                };
                tag.hash(&mut h);
            }
            if let Some(ref a) = classified.animated_image_url {
                let slot_tag = s.discord_chat_anim_slot_tag(a, cap_w, cap_h);
                if slot_tag.0 != 0 {
                    slot_tag.hash(&mut h);
                } else {
                    let tag = match s.remote_image_status(a, max_dim, scale) {
                        RemoteImageStatus::Loaded(_) => 1u8,
                        RemoteImageStatus::Loading => 2u8,
                        RemoteImageStatus::Failed => 3u8,
                    };
                    tag.hash(&mut h);
                }
            }
        } else if att.is_image() {
            let (box_w, box_h) = match (att.width, att.height) {
                (Some(w), Some(h)) if w > 0 && h > 0 => inline_media_box(w as f32, h as f32),
                _ => (MEDIA_WIDE_W, MEDIA_WIDE_H),
            };
            let url = att.best_image_url();
            let (cap_w, cap_h) = chat_anim_box_cap(box_w, box_h);
            let slot_tag = if url_may_be_animated_image(url) {
                s.discord_chat_anim_slot_tag(url, cap_w, cap_h)
            } else {
                (0, 0, 0, false)
            };
            if slot_tag.0 != 0 {
                slot_tag.hash(&mut h);
                s.discord_gif_should_play_msg(&msg.id).hash(&mut h);
            } else {
                s.remote_image_sized(url, box_w, scale)
                    .is_some()
                    .hash(&mut h);
            }
        } else if is_text_preview_filename(&att.filename, att.content_type.as_deref()) {
            match s.discord.chat.links.file_texts.get(&att.url) {
                Some(FileTextEntry::Loading) => 1u8.hash(&mut h),
                Some(FileTextEntry::Failed) => 2u8.hash(&mut h),
                Some(FileTextEntry::Loaded {
                    text,
                    left,
                    expanded,
                }) => {
                    3u8.hash(&mut h);
                    text.len().hash(&mut h);
                    left.hash(&mut h);
                    expanded.hash(&mut h);
                }
                None => 0u8.hash(&mut h),
            }
        }
    }
    msg.embeds.len().hash(&mut h);
    for (emb_idx, emb) in msg.embeds.iter().enumerate() {
        emb.title.hash(&mut h);
        emb.description.hash(&mut h);
        emb.color.hash(&mut h);
        emb.fields.len().hash(&mut h);
        hash_embed_emojis(s, emb, row_hovered, scale, &mut h);
        if let Some(classified) = exo_rpc::remote_art::classify_gif_embed(emb) {
            let (gw, gh) = gif_box_dims(classified.width, classified.height);
            let max_dim = gw.max(320.0);
            let (cap_w, cap_h) = chat_anim_box_cap(gw, gh);
            let gif_key = format!("emb:{}:{emb_idx}", msg.id);
            s.discord_gif_should_play_msg(&msg.id).hash(&mut h);
            let player_tag = s
                .discord
                .chat
                .gif_pool
                .borrow()
                .inline_player_state_tag(&gif_key);
            player_tag.hash(&mut h);
            if let Some(ref p) = classified.poster_url {
                let tag = match s.remote_image_status(p, max_dim, scale) {
                    RemoteImageStatus::Loaded(_) => 1u8,
                    RemoteImageStatus::Loading => 2u8,
                    RemoteImageStatus::Failed => 3u8,
                };
                tag.hash(&mut h);
            }
            if let Some(ref a) = classified.animated_image_url {
                let slot_tag = s.discord_chat_anim_slot_tag(a, cap_w, cap_h);
                if slot_tag.0 != 0 {
                    slot_tag.hash(&mut h);
                } else {
                    let tag = match s.remote_image_status(a, max_dim, scale) {
                        RemoteImageStatus::Loaded(_) => 1u8,
                        RemoteImageStatus::Loading => 2u8,
                        RemoteImageStatus::Failed => 3u8,
                    };
                    tag.hash(&mut h);
                }
            }
            continue;
        }
        let media_only = !embed_has_chrome(emb);
        if let Some(media) = emb.image.as_ref()
            && let Some(url) = media
                .proxy_url
                .as_deref()
                .or(media.url.as_deref())
                .filter(|u| !exo_rpc::remote_art::is_video_url(u))
        {
            let (max_w, max_h) = if media_only {
                (EMBED_MEDIA_MAX_W, EMBED_MEDIA_MAX_H)
            } else {
                (360.0, 260.0)
            };
            if url_may_be_animated_image(url) {
                let (cap_w, cap_h) = if let (Some(w), Some(h)) = (media.width, media.height)
                    && w > 0
                    && h > 0
                {
                    let (bw, bh) = embed_image_box_dims(Some(w), Some(h), None, max_w, max_h);
                    chat_anim_box_cap(bw, bh)
                } else {
                    chat_anim_box_cap(max_w, max_h)
                };
                let slot_tag = s.discord_chat_anim_slot_tag(url, cap_w, cap_h);
                if slot_tag.0 != 0 {
                    slot_tag.hash(&mut h);
                    s.discord_gif_should_play_msg(&msg.id).hash(&mut h);
                } else {
                    let req_dim = embed_media_request_dim(media, max_w);
                    s.remote_image_sized(url, req_dim, scale)
                        .map(|img| (true, img.size()))
                        .hash(&mut h);
                }
            } else {
                let req_dim = embed_media_request_dim(media, max_w);
                s.remote_image_sized(url, req_dim, scale)
                    .map(|img| (true, img.size()))
                    .hash(&mut h);
            }
        }
        if let Some(media) = emb.thumbnail.as_ref()
            && let Some(url) = media
                .proxy_url
                .as_deref()
                .or(media.url.as_deref())
                .filter(|u| !exo_rpc::remote_art::is_video_url(u))
        {
            let has_copy = emb.title.is_some() || emb.description.is_some();
            let (max_w, max_h) = if media_only || !has_copy {
                (EMBED_MEDIA_MAX_W, EMBED_MEDIA_MAX_H)
            } else {
                (112.0, 112.0)
            };
            if emb.image.is_none() && url_may_be_animated_image(url) {
                let (cap_w, cap_h) = if let (Some(w), Some(h)) = (media.width, media.height)
                    && w > 0
                    && h > 0
                {
                    let (bw, bh) = embed_image_box_dims(Some(w), Some(h), None, max_w, max_h);
                    chat_anim_box_cap(bw, bh)
                } else {
                    chat_anim_box_cap(max_w, max_h)
                };
                let slot_tag = s.discord_chat_anim_slot_tag(url, cap_w, cap_h);
                if slot_tag.0 != 0 {
                    slot_tag.hash(&mut h);
                    s.discord_gif_should_play_msg(&msg.id).hash(&mut h);
                } else {
                    let req_dim = embed_media_request_dim(media, max_w);
                    s.remote_image_sized(url, req_dim, scale)
                        .map(|img| (true, img.size()))
                        .hash(&mut h);
                }
            } else {
                let req_dim = embed_media_request_dim(
                    media,
                    if media_only { EMBED_MEDIA_MAX_W } else { 240.0 },
                );
                s.remote_image_sized(url, req_dim, scale)
                    .map(|img| (true, img.size()))
                    .hash(&mut h);
            }
        }
    }
    if (msg.flags & 4) == 0 && s.discord.settings_ext.user.inline_embed_media {
        for link_gif in
            exo_rpc::remote_art::extract_plain_gif_links(&msg.content, &msg.embeds).iter()
        {
            let (gw, gh) = gif_box_dims(link_gif.width, link_gif.height);
            let max_dim = gw.max(320.0);
            let (cap_w, cap_h) = chat_anim_box_cap(gw, gh);
            s.discord_gif_should_play_msg(&msg.id).hash(&mut h);
            if let Some(ref p) = link_gif.poster_url {
                let tag = match s.remote_image_status(p, max_dim, scale) {
                    RemoteImageStatus::Loaded(_) => 1u8,
                    RemoteImageStatus::Loading => 2u8,
                    RemoteImageStatus::Failed => 3u8,
                };
                tag.hash(&mut h);
            }
            if let Some(ref a) = link_gif.animated_image_url {
                let slot_tag = s.discord_chat_anim_slot_tag(a, cap_w, cap_h);
                if slot_tag.0 != 0 {
                    slot_tag.hash(&mut h);
                } else {
                    let tag = match s.remote_image_status(a, max_dim, scale) {
                        RemoteImageStatus::Loaded(_) => 1u8,
                        RemoteImageStatus::Loading => 2u8,
                        RemoteImageStatus::Failed => 3u8,
                    };
                    tag.hash(&mut h);
                }
            }
        }
    }
    msg.sticker_items.len().hash(&mut h);
    for st in &msg.sticker_items {
        st.id.hash(&mut h);
        st.format_type.hash(&mut h);
        if st.format_type == 3 {
            s.discord
                .chat
                .picker
                .sticker_lottie_json
                .get(&st.id)
                .is_some_and(Option::is_some)
                .hash(&mut h);
        } else {
            let anim =
                matches!(st.format_type, 2 | 4) && s.discord_sticker_should_animate(row_hovered);
            if let Some(url) =
                discord_pickers::sticker_cdn_url_for_motion(&st.id, st.format_type, 160, false)
            {
                s.remote_image_sized(&url, 128.0, scale)
                    .is_some()
                    .hash(&mut h);
            }
            if anim
                && let Some(url) =
                    discord_pickers::sticker_cdn_url_for_motion(&st.id, st.format_type, 160, true)
            {
                s.remote_image_sized(&url, 128.0, scale)
                    .is_some()
                    .hash(&mut h);
            }
        }
    }
    if let Some(ref poll) = msg.poll {
        poll.answers.len().hash(&mut h);
        if let Some(ref res) = poll.results {
            res.is_finalized.hash(&mut h);
            for ac in &res.answer_counts {
                ac.id.hash(&mut h);
                ac.count.hash(&mut h);
                ac.me_voted.hash(&mut h);
            }
        }
        if let Some(picks) = s.discord.chat.poll_picks.get(&msg.id) {
            let mut sorted: Vec<i32> = picks.iter().copied().collect();
            sorted.sort_unstable();
            sorted.hash(&mut h);
        }
    }
    if !msg.components.is_empty() {
        msg.components.len().hash(&mut h);
        hash_component_emojis(s, &msg.components, row_hovered, scale, &mut h);
        s.discord.chat.apps.component_busy.hash(&mut h);
        s.discord.chat.apps.component_error.hash(&mut h);
        let open_here = s
            .discord
            .chat
            .apps
            .open_select_id
            .as_deref()
            .filter(|sid| sid.starts_with(&msg.id));
        open_here.hash(&mut h);
    }
    if let Some(ref th) = msg.thread {
        th.id.hash(&mut h);
        th.name.hash(&mut h);
        th.message_count.hash(&mut h);
    }
    if msg.content.contains("://") {
        if msg.content.contains("discord.gg/")
            || msg.content.contains("discord.com/invite/")
            || msg.content.contains("discordapp.com/invite/")
        {
            for code in extract_invite_codes(&msg.content) {
                match s.discord.chat.links.invites.get(&code) {
                    Some(InviteCardEntry::Loaded(inv)) => {
                        1u8.hash(&mut h);
                        inv.joined.hash(&mut h);
                        inv.name.hash(&mut h);
                    }
                    Some(InviteCardEntry::Invalid) => 2u8.hash(&mut h),
                    Some(InviteCardEntry::Loading) => 3u8.hash(&mut h),
                    None => 0u8.hash(&mut h),
                }
            }
        }
        if msg.content.contains("discord.gift/") || msg.content.contains("discord.com/gifts/") {
            for code in extract_gift_codes(&msg.content) {
                match s.discord.chat.links.gifts.get(&code) {
                    Some(GiftCardEntry::Loaded(g)) => {
                        1u8.hash(&mut h);
                        g.redeemed.hash(&mut h);
                    }
                    Some(GiftCardEntry::Invalid) => 2u8.hash(&mut h),
                    Some(GiftCardEntry::Loading) => 3u8.hash(&mut h),
                    None => 0u8.hash(&mut h),
                }
            }
        }
        if msg.content.to_ascii_lowercase().contains("spotify.")
            && let Some(jam_url) = extract_spotify_jam_url(&msg.content)
        {
            s.discord.chat.links.jams.get(&jam_url).hash(&mut h);
        }
    }
    scale.to_bits().hash(&mut h);
    text_scale().to_bits().hash(&mut h);
    h.finish()
}

fn message_row(
    s: &AppState,
    channel_id: &str,
    msg: &DiscordMessage,
    prev: Option<&DiscordMessage>,
    scale: f32,
) -> El {
    if let Some(sys) = system_message_row(s, msg) {
        return sys;
    }

    let my_id = s.discord.home.me.as_ref().map(|m| m.id.as_str());
    let is_mine = my_id == Some(msg.author.id.as_str());
    let sent = msg.sent_at(to_local_date);
    let prev_sent = prev.and_then(|p| p.sent_at(to_local_date));
    let today = local_today();
    let new_day = match (sent, prev_sent) {
        (Some(cur), Some(p)) => cur.day_index != p.day_index,
        (Some(_), None) => true,
        _ => false,
    };
    let grouped = !new_day
        && msg.referenced_message.is_none()
        && msg.interaction_metadata.is_none()
        && msg.interaction.is_none()
        && prev.is_some_and(|p| {
            group_leader(p)
                && p.author.id == msg.author.id
                && within_seven_minutes(p, msg, prev_sent, sent)
        });

    let is_editing = s
        .discord
        .chat
        .editing
        .as_ref()
        .is_some_and(|(id, _)| id == &msg.id);
    let show_emoji_bar = s.discord.chat.emoji_picker_for.as_deref() == Some(msg.id.as_str());
    let compact = s.discord.chat_compact;
    let hour_cycle = s.discord.settings_ext.user.timestamp_hour_cycle;
    let role_style = s.discord.settings_ext.role_style.as_str();
    let show_embeds = s.discord.settings_ext.user.render_embeds;
    let show_inline_embed = s.discord.settings_ext.user.inline_embed_media;
    let show_inline_att = s.discord.settings_ext.user.inline_attachment_media;
    let show_reactions = s.discord.settings_ext.user.render_reactions;
    let reveal_spoilers =
        s.discord.revealed_spoilers.contains(&msg.id) || spoilers_auto_revealed(s, channel_id);
    let highlighted = s.discord.chat.highlighted_message_id.as_deref() == Some(msg.id.as_str());

    let mut lead_items: Vec<El> = Vec::new();

    if let Some(ix) = msg
        .interaction_metadata
        .as_ref()
        .or(msg.interaction.as_ref())
    {
        let who = ix
            .user
            .as_ref()
            .map(|u| u.global_name.as_deref().unwrap_or(&u.username))
            .unwrap_or("Someone");
        let cmd_str = ix
            .name
            .as_deref()
            .map(|n| format!("used /{n}"))
            .unwrap_or_else(|| "used a command".into());
        lead_items.push(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(icon_sparkles(12.0, fg_tertiary()))
                .child(
                    text(who.to_string())
                        .font(type_label())
                        .color(fg_secondary()),
                )
                .child(text(cmd_str).font(type_label()).color(fg_tertiary())),
        );
    }

    if let Some(ref r) = msg.referenced_message {
        let preview = {
            let line = reply_preview_line(&r.content);
            if line.is_empty() {
                "Attachment".to_string()
            } else {
                line
            }
        };
        let r_av = r.author.avatar_url();
        let jump_gid = s.discord.active_guild_id.clone();
        let jump_cid = channel_id.to_string();
        let jump_mid = r.id.clone();
        let mut reply_row = row()
            .key(format!("dc-reply-jump-{}", msg.id))
            .role("link")
            .label(format!("Jump to reply from {}", r.display_name()))
            .focusable(true)
            .w_full()
            .h(if compact { 20.0 } else { REPLY_ROW_H })
            .gap(7.0)
            .center_y()
            .radius(RADIUS_TAG)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .dc_focus(RADIUS_TAG)
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .on_press_tx(move |s: &mut AppState, tx| {
                s.jump_to_discord_message(jump_gid.as_deref(), &jump_cid, &jump_mid);
                tx.scroll_center_in(
                    format!("dc-timeline-{jump_cid}"),
                    format!("dc-msg-row-{jump_mid}"),
                );
            });
        if compact {
            reply_row = reply_row.child(reply_elbow());
        } else {
            reply_row = reply_row
                .child(
                    el().pin(
                        Some(-(MSG_GAP + MSG_AVATAR * 0.5) - 1.0),
                        Some(REPLY_ROW_H * 0.5 - 3.0),
                        None,
                        None,
                    )
                    .size(MSG_GAP + MSG_AVATAR * 0.5 - 7.0, REPLY_LINK_H)
                    .child(reply_link(MSG_GAP + MSG_AVATAR * 0.5 - 7.0, REPLY_LINK_H))
                    .inert()
                    .a11y_hidden(),
                )
                .child(avatar_box(
                    s,
                    r_av.as_deref(),
                    r.display_name(),
                    REPLY_AVATAR,
                    REPLY_AVATAR * 0.5,
                    None,
                    false,
                    scale,
                ));
        }
        let reply_role = s.discord.active_guild_id.as_deref().and_then(|gid| {
            crate::discord::role_ink(crate::discord::member_role_hex(s, gid, &r.author.id))
        });
        let reply_name_color = if role_style == "username" {
            reply_role.unwrap_or(FG)
        } else {
            FG
        };
        lead_items.push(
            reply_row
                .child(
                    text(reply_name_line(r.display_name()))
                        .key(format!("dc-reply-name-{}", msg.id))
                        .font(rune::TextStyle {
                            weight: 600.0,
                            ..type_body()
                        })
                        .color(reply_name_color),
                )
                .child(
                    text(preview)
                        .key(format!("dc-reply-text-{}", msg.id))
                        .font(type_body())
                        .color(FG)
                        .grow(1.0)
                        .truncate(),
                ),
        );
    }

    let avatar_drop = lead_items.len() as f32 * (REPLY_ROW_H + 4.0);
    let cid_actions = channel_id.to_string();
    let mid_actions = msg.id.clone();
    let author_name = msg.display_name().to_string();
    let msg_content_for_edit = msg.content.clone();
    let is_pinned = msg.pinned;

    let qa = |key: String, label: &'static str, icon: El| -> El { hover_action(key, label, icon) };
    let mut actions = hover_bar(format!("dc-msg-actions-{}", msg.id), "Message actions");
    for &(em, em_name) in QUICK_EMOJIS.iter().take(3) {
        let cid_q = channel_id.to_string();
        let mid_q = msg.id.clone();
        let em_s = em.to_string();
        let already = msg.reactions.iter().any(|r| r.emoji.key() == em && r.me);
        actions = actions.child(
            el().key(format!("dc-msg-qe-{}-{em}", msg.id))
                .role("button")
                .label(format!("React with {em_name}"))
                .help(format!("React with {em_name}"))
                .checked(already)
                .size(HOVER_CELL, HOVER_CELL)
                .radius(HOVER_RADIUS)
                .fill(if already {
                    track_fill()
                } else {
                    Color::TRANSPARENT
                })
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .dc_focus(HOVER_RADIUS)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .hit()
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .center()
                .on_press(move |s: &mut AppState| {
                    s.toggle_discord_reaction(&cid_q, &mid_q, &em_s, already)
                })
                .child(text(em).font(type_body()).color(FG)),
        );
    }
    actions = actions.child(quick_bar_divider());
    {
        let mid_e = mid_actions.clone();
        let first_qrx = format!("dc-qrx-{}-{}", msg.id, QUICK_EMOJIS[0].0);
        actions = actions.child(
            qa(
                format!("dc-msg-react-{}", msg.id),
                "Add reaction",
                icon_smile(16.0, FG),
            )
            .expanded(show_emoji_bar)
            .on_press_tx(move |s: &mut AppState, tx| {
                if s.discord.chat.emoji_picker_for.as_deref() == Some(mid_e.as_str()) {
                    s.discord.chat.emoji_picker_for = None;
                    s.discord.chat.picker.open_for_reaction = None;
                } else {
                    s.open_expression_picker_for_reaction(&mid_e);
                    tx.focus_when_shown(first_qrx.clone(), true);
                }
            }),
        );
    }
    {
        let mid_r = mid_actions.clone();
        let name_r = author_name.clone();
        actions = actions.child(
            qa(
                format!("dc-msg-reply-{}", msg.id),
                "Reply",
                icon_reply(16.0, FG),
            )
            .on_press_tx(move |s: &mut AppState, tx| {
                s.discord.chat.reply_to = Some((mid_r.clone(), name_r.clone()));
                s.discord.chat.reply_ping = true;
                tx.focus_when_shown("dc-composer-input", false);
            }),
        );
    }
    if s.discord.active_guild_id.is_some() && msg.thread.is_none() && !msg.pending {
        let cid_t = cid_actions.clone();
        let mid_t = mid_actions.clone();
        let preview_t = msg.content.clone();
        actions = actions.child(
            qa(
                format!("dc-msg-thread-{}", msg.id),
                "Create thread",
                icon_chat(16.0, FG),
            )
            .on_press(move |s: &mut AppState| s.open_new_thread_dialog(&cid_t, &mid_t, &preview_t)),
        );
    }
    if is_mine && !msg.pending {
        let mid_ed = mid_actions.clone();
        let content_ed = msg_content_for_edit.clone();
        actions = actions.child(
            qa(
                format!("dc-msg-edit-{}", msg.id),
                "Edit",
                icon_edit(16.0, FG),
            )
            .on_press(move |s: &mut AppState| s.begin_edit_discord_message(&mid_ed, &content_ed)),
        );
    }
    {
        let cid_m = cid_actions.clone();
        let mid_m = mid_actions.clone();
        let more_key = format!("dc-msg-more-{}", msg.id);
        let more_key_c = more_key.clone();
        let more_open = crate::discord::menu_open_on(s, &more_key);
        actions = actions.child(
            qa(more_key, "More", icon_more_horiz(16.0, FG))
                .expanded(more_open)
                .on_press(move |s: &mut AppState| {
                    if let Some(target) = build_message_ctx_target(s, &cid_m, &mid_m) {
                        s.open_context_menu_at_element(target, &more_key_c);
                    }
                }),
        );
    }
    let keep_bar =
        show_emoji_bar || crate::discord::menu_open_on(s, &format!("dc-msg-more-{}", msg.id));
    let actions = el()
        .pin(None, Some(-QUICK_BAR_RISE), Some(LINE_PAD_X), None)
        .group_opacity(if keep_bar { 1.0 } else { 0.0 }, 1.0)
        .child(actions);
    let mut actions = Some(actions);
    let _ = is_pinned;

    let role_color = s.discord.active_guild_id.as_deref().and_then(|gid| {
        crate::discord::role_ink(crate::discord::member_role_hex(s, gid, &msg.author.id))
    });
    let role_dot = if role_style == "dot" {
        role_color
    } else {
        None
    };
    let name_color = if role_style == "username" {
        role_color.unwrap_or(FG)
    } else {
        FG
    };

    let build_author_button = |min_h: f32, pad_x: f32| -> El {
        let pf_uid = msg.author.id.clone();
        let pf_gid = s.discord.active_guild_id.clone();
        let pf_name = author_name.clone();
        let pf_uname = msg.author.username.clone();
        let pf_av = msg.author.avatar_url();
        let ctx_uid = pf_uid.clone();
        let ctx_gid = pf_gid.clone();
        let ctx_name = pf_name.clone();
        let ctx_uname = pf_uname.clone();
        let mut inner = row().gap(5.0).center_y();
        if let Some(dot_c) = role_dot {
            inner = inner.child(
                el().key(format!("dc-msg-roledot-{}", msg.id))
                    .size(8.0, 8.0)
                    .radius(4.0)
                    .fill(dot_c),
            );
        }
        inner = inner.child(
            text(author_name.clone())
                .font(type_row_title())
                .color(name_color),
        );
        el().key(format!("dc-msg-author-{}", msg.id))
            .role("button")
            .label(format!("Open profile of {author_name}"))
            .focusable(true)
            .min_h(min_h)
            .ml(-pad_x)
            .px(pad_x)
            .center_y()
            .radius(RADIUS_SMALL)
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .dc_focus(RADIUS_SMALL)
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .on_press(move |s: &mut AppState| {
                s.open_user_profile_dialog(ProfileOpenRequest {
                    user_id: &pf_uid,
                    guild_id: pf_gid.as_deref(),
                    fallback_name: &pf_name,
                    fallback_username: &pf_uname,
                    fallback_avatar: pf_av.as_deref(),
                    full: false,
                    tab: ProfileTab::About,
                });
            })
            .on_secondary_press(move |s: &mut AppState, p, _| {
                s.open_context_menu(
                    ContextMenuTarget::DiscordMember {
                        guild_id: ctx_gid.clone(),
                        user_id: ctx_uid.clone(),
                        name: ctx_name.clone(),
                        username: (!ctx_uname.is_empty()).then(|| ctx_uname.clone()),
                        in_voice: false,
                    },
                    p.x,
                    p.y,
                );
            })
            .child(inner)
    };

    let row_hovered = s.discord.chat.hovered_message_id.as_deref() == Some(msg.id.as_str());
    let custom_emojis_in_msg = discord_md::extract_custom_emojis(&msg.content);
    let needs_hover_tracking = msg.author.has_animated_avatar()
        || custom_emojis_in_msg.iter().any(|(_, anim)| *anim)
        || msg.reactions.iter().any(|r| r.emoji.animated)
        || msg
            .sticker_items
            .iter()
            .any(|st| matches!(st.format_type, 2 | 4));

    let ch_lookup = |id: &str| lookup_channel_name(s, id);
    let role_lookup = |id: &str| lookup_role(s, id);
    let sc_lookup = |name: &str| discord_pickers::lookup_guild_emoji_by_name(s, name);
    let emoji_resolver = |eid: &str, animated: bool, px: f32| -> Option<rune::Pixels> {
        discord_pickers::emoji_inline_pixels(s, eid, animated, row_hovered, px, scale)
    };

    let mut extras: Vec<El> = Vec::new();

    if let Some(ref fail) = msg.failed {
        extras.push(text(fail.clone()).font(type_label()).color(bad()));
    }

    if !msg.attachments.is_empty() {
        let mut att_col = col().w_full().gap(6.0).pt(2.0);
        let img_indices: Vec<usize> = if show_inline_att {
            msg.attachments
                .iter()
                .enumerate()
                .filter(|(_, a)| a.is_image())
                .map(|(i, _)| i)
                .collect()
        } else {
            Vec::new()
        };
        if img_indices.len() >= 2 {
            let cid_strip = channel_id.to_string();
            let mid_strip = msg.id.clone();
            let indices_k = img_indices.clone();
            let indices_b = img_indices;
            let cid_k = cid_strip.clone();
            let mid_k = mid_strip.clone();
            att_col = att_col.child(
                row()
                    .key(format!("dc-att-xscroll-{}", msg.id))
                    .w_full()
                    .h(268.0)
                    .scroll_x()
                    .child(
                        row()
                            .key(format!("dc-att-strip-{}", msg.id))
                            .gap(8.0)
                            .virtual_cols(
                                indices_k.len(),
                                280.0,
                                move |s: &AppState, i: usize| {
                                    let att_idx = indices_k[i];
                                    s.discord
                                        .chat
                                        .messages_by_channel
                                        .get(&cid_k)
                                        .and_then(|v| v.iter().find(|m| m.id == mid_k))
                                        .and_then(|m| m.attachments.get(att_idx))
                                        .map(|a| Cow::Borrowed(a.id.as_str()))
                                        .unwrap_or(Cow::Borrowed("missing"))
                                },
                                move |s: &AppState, i: usize| {
                                    let att_idx = indices_b[i];
                                    s.discord
                                        .chat
                                        .messages_by_channel
                                        .get(&cid_strip)
                                        .and_then(|v| v.iter().find(|m| m.id == mid_strip))
                                        .and_then(|m| m.attachments.get(att_idx))
                                        .map(|a| {
                                            render_attachment(s, a, &mid_strip, &cid_strip, scale)
                                        })
                                        .unwrap_or_else(el)
                                },
                            ),
                    ),
            );
            for att in msg.attachments.iter().filter(|a| !a.is_image()) {
                att_col = att_col.child(render_attachment(s, att, &msg.id, channel_id, scale));
            }
        } else {
            for att in &msg.attachments {
                att_col = att_col.child(render_attachment(s, att, &msg.id, channel_id, scale));
            }
        }
        extras.push(att_col);
    }

    if let Some(ref poll) = msg.poll {
        extras.push(discord_threads::poll_card(s, msg, poll, scale));
    }

    if !msg.sticker_items.is_empty() {
        let mut st_row = row().gap(8.0).flex_wrap();
        for st in &msg.sticker_items {
            let mut tile = col().gap(2.0).center();
            if st.format_type == 3 {
                s.queue_lottie_sticker_fetch(&st.id);
                if let Some(shape) = s.lottie_sticker_shape(&st.id) {
                    tile = tile.child(canvas(shape).size(128.0, 128.0));
                } else {
                    tile = tile.child(
                        el().size(112.0, 112.0)
                            .radius(RADIUS_SMALL)
                            .fill(placeholder_fill())
                            .center()
                            .px(8.0)
                            .child(
                                text(st.name.clone())
                                    .font(type_label())
                                    .color(fg_secondary())
                                    .truncate(),
                            ),
                    );
                }
            } else {
                let anim = matches!(st.format_type, 2 | 4)
                    && s.discord_sticker_should_animate(row_hovered);
                let still_url =
                    discord_pickers::sticker_cdn_url_for_motion(&st.id, st.format_type, 160, false);
                let anim_url = anim
                    .then(|| {
                        discord_pickers::sticker_cdn_url_for_motion(
                            &st.id,
                            st.format_type,
                            160,
                            true,
                        )
                    })
                    .flatten();
                let img = anim_url
                    .as_deref()
                    .and_then(|u| s.remote_image_sized(u, 128.0, scale))
                    .or_else(|| {
                        still_url
                            .as_deref()
                            .and_then(|u| s.remote_image_sized(u, 128.0, scale))
                    });
                if let Some(img) = img {
                    tile = tile.child(
                        el().size(128.0, 128.0)
                            .pixels_fit(img.pixels(), SurfaceFit::Fit),
                    );
                } else {
                    tile = tile.child(
                        el().size(96.0, 96.0)
                            .radius(RADIUS_SMALL)
                            .fill(placeholder_fill())
                            .center()
                            .px(6.0)
                            .child(
                                text(st.name.clone())
                                    .font(type_label())
                                    .color(fg_secondary())
                                    .truncate(),
                            ),
                    );
                }
            }
            st_row = st_row.child(tile);
        }
        extras.push(st_row);
    }

    if (msg.flags & 4) == 0 {
        for (embed_idx, embed) in msg.embeds.iter().enumerate() {
            let media_only = is_media_only_embed(embed);
            if (media_only && show_inline_embed) || (!media_only && show_embeds) {
                extras.push(embed_card(s, embed, &msg.id, embed_idx, row_hovered, scale));
            }
        }
        if s.discord.settings_ext.user.inline_embed_media {
            for (link_idx, link_gif) in
                exo_rpc::remote_art::extract_plain_gif_links(&msg.content, &msg.embeds)
                    .iter()
                    .enumerate()
            {
                let (gw, gh) = gif_box_dims(link_gif.width, link_gif.height);
                extras.push(render_inline_gif_tile(
                    s,
                    format!("link:{}:{link_idx}", msg.id),
                    &msg.id,
                    link_gif,
                    gw,
                    gh,
                    scale,
                ));
            }
        }
    }

    if show_embeds {
        for card in render_link_cards(s, msg, is_mine, scale) {
            extras.push(card);
        }
    }

    if !msg.components.is_empty() && !is_editing {
        extras.push(render_message_components(s, msg, row_hovered, scale));
    }

    if let Some(snap) = msg.message_snapshots.first() {
        let mut fwd = col()
            .w(460.0)
            .max_w(520.0)
            .padding(10.0)
            .gap(4.0)
            .radius(crate::discord_look::RADIUS)
            .fill(placeholder_fill())
            .child(text("Forwarded").font(type_label()).color(fg_secondary()));
        if !snap.message.content.is_empty() {
            fwd = fwd.child(discord_md::render_markdown_full(
                &snap.message.content,
                &[],
                &ch_lookup,
                &role_lookup,
                &sc_lookup,
                &emoji_resolver,
                &msg.id,
                true,
            ));
        }
        extras.push(fwd);
    }

    if let Some(ref th) = msg.thread {
        let tid = th.id.clone();
        let cnt = th.message_count.unwrap_or(0);
        extras.push(
            row()
                .key(format!("dc-thbox-{}", th.id))
                .role("button")
                .label(format!("Open thread {}", th.name))
                .focusable(true)
                .px(10.0)
                .py(6.0)
                .gap(8.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .fill(placeholder_fill())
                .hover(hover_fill())
                .press(pressed_fill())
                .press_scale(ROW_PRESS_SCALE)
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .dc_focus(RADIUS_SMALL)
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .on_press(move |s: &mut AppState| s.open_discord_channel(&tid))
                .child(icon_hash(16.0, fg_secondary()))
                .child(text(th.name.clone()).font(type_detail()).color(FG))
                .child(
                    text(format!(
                        "{cnt} {}",
                        if cnt == 1 { "message" } else { "messages" }
                    ))
                    .font(type_label())
                    .color(fg_tertiary()),
                ),
        );
    }

    if (msg.flags & 64) != 0 {
        let cid_dis = msg.channel_id.clone();
        let mid_dis = msg.id.clone();
        extras.push(
            row()
                .gap(6.0)
                .center_y()
                .child(
                    text("Only you can see this ·")
                        .font(type_label())
                        .color(fg_tertiary()),
                )
                .child(
                    el().key(format!("dc-ephemeral-dismiss-{mid_dis}"))
                        .role("button")
                        .label_static("Dismiss message")
                        .focusable(true)
                        .min_h(24.0)
                        .px(6.0)
                        .center()
                        .radius(RADIUS_SMALL)
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .dc_focus(RADIUS_SMALL)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .on_press(move |s: &mut AppState| {
                            s.dismiss_ephemeral_message(&cid_dis, &mid_dis)
                        })
                        .child(text("Dismiss message").font(type_control()).color(FG)),
                ),
        );
    }

    if !msg.reactions.is_empty() && show_reactions {
        let mut rrow = row().w_full().gap(6.0).pt(4.0).flex_wrap().center_y();
        for r in &msg.reactions {
            let (normal, burst) = r
                .count_details
                .as_ref()
                .map(|d| (d.normal, d.burst))
                .unwrap_or((r.count, 0));
            let emoji_name = r
                .emoji
                .name
                .as_deref()
                .map(readable_emoji_name)
                .unwrap_or_else(|| "Emoji".into());
            for (is_burst, cnt, mine) in [(true, burst, r.me_burst), (false, normal, r.me)] {
                if cnt <= 0 {
                    continue;
                }
                let cid_rx = channel_id.to_string();
                let mid_rx = msg.id.clone();
                let key_rx = r.emoji.key();
                let cid_view = channel_id.to_string();
                let mid_view = msg.id.clone();
                let key_view = r.emoji.key();
                let rx_word = if cnt == 1 { "reaction" } else { "reactions" };
                rrow = rrow.child(
                    row()
                        .key(format!("dc-rx-{}-{}-{is_burst}", msg.id, key_rx))
                        .role("button")
                        .label(format!("{emoji_name}, {cnt} {rx_word}"))
                        .focusable(true)
                        .checked(mine)
                        .h(REACTION_H)
                        .pl(8.0)
                        .pr(10.0)
                        .gap(6.0)
                        .center_y()
                        .radius(RADIUS_PILL)
                        .fill(if mine { track_fill() } else { control_fill() })
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .motion(MOTION_OUT)
                        .dc_focus(RADIUS_PILL)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .press_scale(PRESS_SCALE)
                        .on_press(move |s: &mut AppState| {
                            s.toggle_discord_reaction_with_burst(
                                &cid_rx, &mid_rx, &key_rx, mine, is_burst,
                            )
                        })
                        .on_secondary_press(move |s: &mut AppState, _, _| {
                            s.open_reactors_dialog(&cid_view, &mid_view, &key_view, is_burst)
                        })
                        .child(discord_pickers::reaction_emoji_el_with_hover(
                            s,
                            &r.emoji,
                            row_hovered,
                            scale,
                        ))
                        .child(text(cnt.to_string()).font(type_control()).color(if mine {
                            FG
                        } else {
                            fg_secondary()
                        })),
                );
            }
        }
        extras.push(rrow);
    }

    let mentions_me = my_id.is_some_and(|id| msg.mentions.iter().any(|u| u.id == id));
    let row_fill = if mentions_me {
        crate::discord_look::mention_row()
    } else if highlighted {
        selected_fill()
    } else {
        Color::TRANSPARENT
    };
    let row_hover = hover_fill();
    let row_label = match sent {
        Some(at) => format!(
            "{author_name}, {}",
            full_local_datetime_label(at, hour_cycle)
        ),
        None => author_name.clone(),
    };
    let cid_ctx = channel_id.to_string();
    let mid_ctx = msg.id.clone();

    let edit_el = if is_editing {
        s.discord.chat.editing.as_ref().map(|(_, edit_buf)| {
            col()
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .radius(RADIUS_SMALL)
                .fill(placeholder_fill())
                .child(auto_grow(
                    text_input(edit_buf, type_body())
                        .key(format!("dc-edit-in-{}", msg.id))
                        .label("Edit message")
                        .w_full()
                        .color(FG)
                        .on_edit(edit_access(|s: &mut AppState| {
                            match s.discord.chat.editing.as_mut() {
                                Some(editing) => &mut editing.1,
                                None => &mut s.ui_discard_edit,
                            }
                        }))
                        .on_submit(|s: &mut AppState, _| s.save_discord_edit()),
                    1,
                    6,
                ))
                .child(
                    row()
                        .gap(6.0)
                        .child(
                            primary_button("dc-edit-save", "Save", None)
                                .key(format!("dc-edit-save-{}", msg.id))
                                .on_press(|s: &mut AppState| s.save_discord_edit()),
                        )
                        .child(
                            quiet_button("dc-edit-cancel", "Cancel", None, false)
                                .key(format!("dc-edit-cancel-{}", msg.id))
                                .on_press(|s: &mut AppState| s.cancel_edit_discord_message()),
                        ),
                )
        })
    } else {
        None
    };

    let media_links = exo_rpc::remote_art::extract_plain_gif_links(&msg.content, &msg.embeds);
    let md_el = if !is_editing
        && (msg.flags & 128) == 0
        && !msg.content.is_empty()
        && !content_only_renders_media(&msg.content, &msg.embeds, &media_links, show_inline_embed)
    {
        Some(el().key(format!("dc-msg-body-{}", msg.id)).w_full().child(
            discord_md::render_markdown_full(
                &msg.content,
                &msg.mentions,
                &ch_lookup,
                &role_lookup,
                &sc_lookup,
                &emoji_resolver,
                &msg.id,
                reveal_spoilers,
            ),
        ))
    } else {
        None
    };

    let mut line = if compact {
        let ts_col_w = ((if hour_cycle == 2 { 42.0 } else { 60.0 }) * text_scale()).round();
        let compact_gap = 6.0;
        let compact_indent = ts_col_w + compact_gap;

        let mut ts_cell = row().w(ts_col_w).min_h(20.0).justify_end().center_y();
        if let Some(at) = sent {
            let mut ts_txt = text(format_message_stamp(at, hour_cycle, today.day_index))
                .key(format!("dc-msg-ts-{}", msg.id))
                .label(full_local_datetime_label(at, hour_cycle))
                .font(type_label())
                .color(fg_tertiary());
            if grouped {
                ts_txt = ts_txt.group_opacity(0.0, 1.0);
            }
            ts_cell = ts_cell.child(ts_txt);
        }

        let mut container = col()
            .key(format!("dc-msg-row-{}", msg.id))
            .role("listitem")
            .label(row_label)
            .w_full()
            .pl(6.0)
            .pr(6.0 + MESSAGE_PAD_R)
            .pt(if grouped { 1.0 } else { 3.0 })
            .pb(1.0)
            .gap(2.0)
            .radius(RADIUS_SMALL)
            .continuous_corners()
            .fill(row_fill)
            .hover(row_hover)
            .hover_group()
            .hover_motion(MOTION_IN, MOTION_OUT)
            .hit()
            .on_secondary_press(move |s: &mut AppState, p, _| {
                if let Some(target) = build_message_ctx_target(s, &cid_ctx, &mid_ctx) {
                    s.open_context_menu(target, p.x, p.y);
                }
            });

        if !lead_items.is_empty() {
            let mut lead_col = col().w_full().pl(compact_indent).gap(2.0);
            for item in lead_items {
                lead_col = lead_col.child(item);
            }
            container = container.child(lead_col);
        }

        let mut main_row = row()
            .w_full()
            .min_h(22.0)
            .gap(compact_gap)
            .items_start()
            .child(ts_cell);

        if !grouped {
            let mut author_prefix = row()
                .gap(5.0)
                .center_y()
                .child(build_author_button(20.0, 2.0));
            if msg.author.bot {
                author_prefix = author_prefix.child(name_tag("App"));
            }
            if msg.pending {
                author_prefix =
                    author_prefix.child(text("Sending…").font(type_label()).color(fg_tertiary()));
            }
            if (msg.flags & 4096) != 0 {
                author_prefix = author_prefix.child(
                    el().label_static("Silent message")
                        .child(icon_bell_off(12.0, fg_tertiary())),
                );
            }
            if msg.pinned {
                author_prefix = author_prefix.child(
                    el().label_static("Pinned")
                        .child(icon_pin(16.0, fg_tertiary())),
                );
            }
            main_row = main_row.child(author_prefix);
        }

        let mut inline_used_extras = false;
        if let Some(ed) = edit_el {
            main_row = main_row.child(col().grow(1.0).min_w(0.0).child(ed));
        } else if (msg.flags & 128) != 0 {
            main_row = main_row.child(
                col().grow(1.0).min_w(0.0).pt(1.0).child(
                    text(format!("{author_name} is thinking…"))
                        .font(type_detail())
                        .color(fg_secondary()),
                ),
            );
        } else if let Some(md) = md_el {
            let mut content_col = col().grow(1.0).min_w(0.0).pt(1.5).gap(2.0).child(md);
            if msg.edited_timestamp.is_some() {
                content_col = content_col.child(
                    text("(edited)")
                        .label_static("Edited")
                        .font(type_label())
                        .color(fg_tertiary()),
                );
            }
            main_row = main_row.child(content_col);
        } else if grouped && !extras.is_empty() {
            let mut inline_extras = col().grow(1.0).min_w(0.0).gap(3.0);
            for ex in extras.drain(..) {
                inline_extras = inline_extras.child(ex);
            }
            main_row = main_row.child(inline_extras);
            inline_used_extras = true;
        } else if msg.edited_timestamp.is_some() {
            main_row = main_row.child(
                col().grow(1.0).min_w(0.0).child(
                    text("(edited)")
                        .label_static("Edited")
                        .font(type_label())
                        .color(fg_tertiary()),
                ),
            );
        } else {
            main_row = main_row.child(el().grow(1.0).min_w(0.0));
        }

        container = container.child(main_row);

        if !inline_used_extras && !extras.is_empty() {
            let mut extras_col = col().w_full().pl(compact_indent).gap(3.0);
            for ex in extras {
                extras_col = extras_col.child(ex);
            }
            container = container.child(extras_col);
        }

        container = container.children(actions.take());

        container
    } else {
        let mut body = col().grow(1.0).min_w(0.0).gap(4.0);
        for item in lead_items {
            body = body.child(item);
        }

        if !grouped {
            let mut header_left = row()
                .gap(7.0)
                .center_y()
                .child(build_author_button(21.0, 4.0));
            if msg.author.bot {
                header_left = header_left.child(name_tag("App"));
            }
            if let Some(at) = sent {
                header_left = header_left.child(
                    text(format_message_stamp(at, hour_cycle, today.day_index))
                        .key(format!("dc-msg-ts-{}", msg.id))
                        .label(full_local_datetime_label(at, hour_cycle))
                        .font(type_detail())
                        .color(fg_tertiary()),
                );
            }
            if msg.pending {
                header_left =
                    header_left.child(text("Sending…").font(type_label()).color(fg_tertiary()));
            }
            if msg.edited_timestamp.is_some() {
                header_left = header_left.child(
                    text("(edited)")
                        .label_static("Edited")
                        .font(type_label())
                        .color(fg_tertiary()),
                );
            }
            if (msg.flags & 4096) != 0 {
                header_left = header_left.child(
                    el().label_static("Silent message")
                        .child(icon_bell_off(12.0, fg_tertiary())),
                );
            }
            if msg.pinned {
                header_left = header_left.child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .child(icon_pin(16.0, fg_tertiary()))
                        .child(text("Pinned").font(type_detail()).color(fg_tertiary())),
                );
            }
            body = body.child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .mb(-4.0)
                    .child(header_left),
            );
        }

        if let Some(ed) = edit_el {
            body = body.child(ed);
        } else if (msg.flags & 128) != 0 {
            body = body.child(
                text(format!("{author_name} is thinking…"))
                    .font(type_detail())
                    .color(fg_secondary()),
            );
        } else if let Some(md) = md_el {
            body = body.child(md);
        }

        for ex in extras {
            body = body.child(ex);
        }

        if grouped {
            row()
                .key(format!("dc-msg-row-{}", msg.id))
                .role("listitem")
                .label(row_label)
                .w_full()
                .pl(LINE_PAD_X + MSG_AVATAR + MSG_GAP)
                .pr(LINE_PAD_X + MESSAGE_PAD_R)
                .py(2.0)
                .radius(RADIUS_COVER)
                .fill(row_fill)
                .hover(row_hover)
                .hover_group()
                .hover_motion(MOTION_IN, MOTION_OUT)
                .hit()
                .on_secondary_press(move |s: &mut AppState, p, _| {
                    if let Some(target) = build_message_ctx_target(s, &cid_ctx, &mid_ctx) {
                        s.open_context_menu(target, p.x, p.y);
                    }
                })
                .child(body)
                .children(actions.take())
        } else {
            let av_url = msg.author.avatar_url();
            let pf_uid = msg.author.id.clone();
            let pf_gid = s.discord.active_guild_id.clone();
            let pf_name = msg.display_name().to_string();
            let pf_uname = msg.author.username.clone();
            let pf_av = av_url.clone();
            let ctx_uid = pf_uid.clone();
            let ctx_gid = pf_gid.clone();
            let ctx_name = pf_name.clone();
            let ctx_uname = pf_uname.clone();
            row()
                .key(format!("dc-msg-row-{}", msg.id))
                .role("listitem")
                .label(row_label)
                .w_full()
                .pl(LINE_PAD_X)
                .pr(LINE_PAD_X + MESSAGE_PAD_R)
                .pt(LINE_PAD_Y)
                .pb(0.0)
                .gap(MSG_GAP)
                .radius(RADIUS_COVER)
                .fill(row_fill)
                .hover(row_hover)
                .hover_group()
                .hover_motion(MOTION_IN, MOTION_OUT)
                .hit()
                .on_secondary_press(move |s: &mut AppState, p, _| {
                    if let Some(target) = build_message_ctx_target(s, &cid_ctx, &mid_ctx) {
                        s.open_context_menu(target, p.x, p.y);
                    }
                })
                .child(
                    el().key(format!("dc-msg-avatar-{}", msg.id))
                        .role("button")
                        .label(format!("Open profile of {}", msg.display_name()))
                        .focusable(true)
                        .mt(avatar_drop)
                        .radius(RADIUS_PILL)
                        .opacity(if msg.pending { 0.55 } else { 1.0 })
                        .dc_focus(RADIUS_PILL)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .on_press(move |s: &mut AppState| {
                            s.open_user_profile_dialog(ProfileOpenRequest {
                                user_id: &pf_uid,
                                guild_id: pf_gid.as_deref(),
                                fallback_name: &pf_name,
                                fallback_username: &pf_uname,
                                fallback_avatar: pf_av.as_deref(),
                                full: false,
                                tab: ProfileTab::About,
                            });
                        })
                        .on_secondary_press(move |s: &mut AppState, p, _| {
                            s.open_context_menu(
                                ContextMenuTarget::DiscordMember {
                                    guild_id: ctx_gid.clone(),
                                    user_id: ctx_uid.clone(),
                                    name: ctx_name.clone(),
                                    username: (!ctx_uname.is_empty()).then(|| ctx_uname.clone()),
                                    in_voice: false,
                                },
                                p.x,
                                p.y,
                            );
                        })
                        .child(avatar_box_animated(
                            s,
                            av_url.as_deref(),
                            msg.display_name(),
                            MSG_AVATAR,
                            MSG_AVATAR * 0.5,
                            None,
                            false,
                            row_hovered,
                            scale,
                        )),
                )
                .child(body)
                .children(actions.take())
        }
    };
    if needs_hover_tracking {
        let mid_hover = msg.id.clone();
        line = line.on_hover_change(move |s: &mut AppState, on, _| {
            if on {
                s.discord.chat.hovered_message_id = Some(mid_hover.clone());
            } else if s.discord.chat.hovered_message_id.as_deref() == Some(mid_hover.as_str()) {
                s.discord.chat.hovered_message_id = None;
            }
        });
    }

    if s.discord
        .chat
        .jump_center
        .as_ref()
        .is_some_and(|(_, mid)| mid == &msg.id)
    {
        let center_cid = channel_id.to_string();
        let center_mid = msg.id.clone();
        line = line.on_layout_tx(move |s: &mut AppState, _, tx: &mut Tx| {
            if s.discord
                .chat
                .jump_center
                .as_ref()
                .is_some_and(|(_, mid)| mid == &center_mid)
            {
                s.discord.chat.jump_center = None;
                tx.scroll_center_in_instant(
                    format!("dc-timeline-{center_cid}"),
                    format!("dc-msg-row-{center_mid}"),
                );
            }
        });
    }
    let line = el()
        .w_full()
        .py(2.0)
        .child(line)
        .children(mentions_me.then(mention_accent));
    let unread_from = s
        .discord
        .chat
        .unread_marker
        .get(channel_id)
        .is_some_and(|last| prev.is_some_and(|p| p.id == *last));
    if !new_day && !unread_from {
        return line;
    }
    let mut out = col().w_full();
    if new_day && let Some(at) = sent {
        out = out.child(day_divider(
            format!("dc-day-{}", msg.id),
            local_day_label(at),
            false,
        ));
    }
    if unread_from {
        out = out.child(day_divider(
            format!("dc-new-{}", msg.id),
            "New".into(),
            true,
        ));
    }
    out.child(line)
}

fn day_divider(key: String, label: String, unread: bool) -> El {
    let rule = || {
        el().grow(1.0)
            .h(1.0)
            .fill(if unread { FG } else { hairline_strong() })
            .a11y_hidden()
    };
    row()
        .key(key)
        .w_full()
        .pt(8.0)
        .pb(10.0)
        .gap(8.0)
        .center_y()
        .child(rule())
        .child(
            text(label)
                .font(rune::TextStyle {
                    weight: 600.0,
                    ..type_detail()
                })
                .color(if unread { FG } else { fg_tertiary() }),
        )
        .child(rule())
}

fn name_tag(words: &'static str) -> El {
    el().h(TAG_H)
        .px(6.0)
        .radius(RADIUS_TAG)
        .fill(control_fill())
        .center()
        .child(
            text(words)
                .font(rune::TextStyle {
                    weight: 600.0,
                    ..type_count()
                })
                .color(fg_secondary()),
        )
}

pub fn timeline_and_composer(
    s: &AppState,
    channel_id: &str,
    placeholder: String,
    welcome_title: String,
    welcome_sub: String,
    can_send: bool,
    scale: f32,
) -> El {
    let msgs = s
        .discord
        .chat
        .messages_by_channel
        .get(channel_id)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let loading = s.discord.chat.loading_channels.contains(channel_id);
    let has_more = s
        .discord
        .chat
        .has_more_before
        .get(channel_id)
        .copied()
        .unwrap_or(false);

    let mut feed = col()
        .w_full()
        .grow(1.0)
        .justify_end()
        .pt(6.0)
        .pb(10.0)
        .pl(CHAT_PAD_L - LINE_PAD_X)
        .pr(CHAT_PAD_R - LINE_PAD_X);

    if has_more && let Some(oldest_id) = msgs.first().map(|m| m.id.clone()) {
        let cid_more = channel_id.to_string();
        feed = feed.child(
            el().w_full().py(10.0).center().child(
                quiet_button(
                    "dc-load-older",
                    if loading {
                        "Loading older…"
                    } else {
                        "Load older messages"
                    },
                    None,
                    false,
                )
                .on_press(move |s: &mut AppState| {
                    s.load_discord_messages(&cid_more, Some(&oldest_id))
                }),
            ),
        );
    } else if msgs.is_empty() {
        feed = feed.child(
            col()
                .w_full()
                .px(16.0)
                .pt(22.0)
                .pb(12.0)
                .gap(4.0)
                .child(
                    text(welcome_title)
                        .font(type_page_title())
                        .color(FG)
                        .truncate(),
                )
                .child(
                    text(welcome_sub)
                        .font(type_body())
                        .color(fg_secondary())
                        .w_full()
                        .wrap(),
                ),
        );
    }

    if !msgs.is_empty() {
        let cid_key = channel_id.to_string();
        let cid_build = channel_id.to_string();
        let cid_vis = channel_id.to_string();
        let est_row_h = if s.discord.chat_compact { 28.0 } else { 68.0 };
        feed = feed.child(
            col()
                .w_full()
                .growth(GrowthSpec::default())
                .selection_group(true)
                .virtual_rows(
                    msgs.len(),
                    est_row_h,
                    move |s: &AppState, i: usize| {
                        s.discord
                            .chat
                            .messages_by_channel
                            .get(&cid_key)
                            .and_then(|v| v.get(i))
                            .map(|m| Cow::Borrowed(m.id.as_str()))
                            .unwrap_or(Cow::Borrowed("missing"))
                    },
                    move |s: &AppState, i: usize| {
                        let Some(list) = s.discord.chat.messages_by_channel.get(&cid_build) else {
                            return el();
                        };
                        let Some(msg) = list.get(i) else {
                            return el();
                        };
                        let prev = i.checked_sub(1).and_then(|p| list.get(p));
                        let is_editing = s
                            .discord
                            .chat
                            .editing
                            .as_ref()
                            .is_some_and(|(id, _)| id == &msg.id);
                        if is_editing {
                            return message_row(s, &cid_build, msg, prev, scale);
                        }
                        let ver = hash_message_row_version(s, &cid_build, msg, prev, scale);
                        rune::memo(format!("dc-msg-row-{}", msg.id), ver, || {
                            message_row(s, &cid_build, msg, prev, scale)
                        })
                    },
                )
                .on_visible_rows(move |s: &mut AppState, range| {
                    s.prune_offscreen_discord_gif_players(&cid_vis, range)
                }),
        );
    } else if loading {
        feed = feed.child(
            text("Loading messages…")
                .font(type_detail())
                .color(fg_secondary())
                .px(16.0)
                .py(12.0),
        );
    }

    let timeline = col()
        .key(format!("dc-timeline-{channel_id}"))
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .scroll_fade(
            rune::ScrollFade::strength(TIMELINE_FADE_TOP).with_end(rune::ScrollFade::strength(0.0)),
        )
        .child(feed)
        .exo_scroll_bar();

    let mut composer_wrap = col()
        .w_full()
        .pl(CHAT_PAD_L)
        .pr(CHAT_PAD_R)
        .pb(CHAT_PAD_B)
        .pt(2.0)
        .gap(6.0);

    if let Some(ac) = discord_pickers::mention_autocomplete_popover(s, channel_id, scale) {
        composer_wrap = composer_wrap.child(ac);
    }
    if let Some(slash) = discord_pickers::slash_command_list_popover(s, channel_id) {
        composer_wrap = composer_wrap.child(slash);
    }

    if let Some((_, ref author)) = s.discord.chat.reply_to {
        let ping_on = s.discord.chat.reply_ping;
        composer_wrap = composer_wrap.child(
            row()
                .key("dc-reply-bar")
                .w_full()
                .h(CONTROL_H)
                .pl(16.0)
                .pr(4.0)
                .justify_between()
                .center_y()
                .radius(RADIUS_PILL)
                .fill(control_fill())
                .transition(inline_bar_transition(6.0))
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(icon_reply(16.0, fg_secondary()))
                        .child(
                            text(format!("Replying to {author}"))
                                .font(type_detail())
                                .color(FG),
                        ),
                )
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(
                            el().key("dc-reply-ping")
                                .role("checkbox")
                                .label_static("Mention author")
                                .focusable(true)
                                .checked(ping_on)
                                .px(10.0)
                                .h(24.0)
                                .radius(RADIUS_PILL)
                                .fill(if ping_on {
                                    track_fill()
                                } else {
                                    Color::TRANSPARENT
                                })
                                .hover(hover_fill())
                                .press(pressed_fill())
                                .hover_motion(MOTION_IN, MOTION_OUT)
                                .motion(MOTION_OUT)
                                .dc_focus(RADIUS_PILL)
                                .center()
                                .cursor(Cursor::Pointer)
                                .hit()
                                .press_on_down()
                                .on_press(|s: &mut AppState| {
                                    s.discord.chat.reply_ping = !s.discord.chat.reply_ping;
                                })
                                .child(
                                    text(if ping_on { "Mention on" } else { "Mention off" })
                                        .font(type_control())
                                        .color(if ping_on { FG } else { fg_secondary() }),
                                ),
                        )
                        .child(
                            tiny_action(
                                "dc-reply-cancel".into(),
                                "Cancel reply",
                                false,
                                icon_close(12.0, fg_secondary()),
                            )
                            .on_press(|s: &mut AppState| s.discord.chat.reply_to = None),
                        ),
                ),
        );
    }

    if !s.discord.chat.pending_uploads.is_empty() {
        let count = s.discord.chat.pending_uploads.len();
        composer_wrap = composer_wrap.child(
            row()
                .key("dc-up-xscroll")
                .w_full()
                .h(36.0)
                .scroll_x()
                .child(row().key("dc-up-strip").gap(6.0).virtual_cols(
                    count,
                    220.0,
                    |s: &AppState, i: usize| {
                        s.discord
                            .chat
                            .pending_uploads
                            .get(i)
                            .map(|u| Cow::Borrowed(u.local_id.as_str()))
                            .unwrap_or(Cow::Borrowed("missing"))
                    },
                    |s: &AppState, i: usize| {
                        s.discord
                            .chat
                            .pending_uploads
                            .get(i)
                            .map(pending_upload_chip)
                            .unwrap_or_else(el)
                    },
                )),
        );
    }

    if can_send {
        let mut composer = row()
            .key("dc-composer")
            .w_full()
            .min_h(COMPOSER_H)
            .pl(COMPOSER_PAD_X)
            .pr(COMPOSER_PAD_X)
            .py(COMPOSER_PAD)
            .gap(COMPOSER_GAP)
            .center_y()
            .radius(COMPOSER_RADIUS)
            .continuous_corners()
            .fill(crate::discord_look::field());
        composer = if s.discord.chat.drop_hover {
            composer.fill(exo_kit::segment_selected())
        } else {
            composer
        };

        let middle = if let Some(cmd_form) = discord_pickers::slash_command_form(s) {
            col().grow(1.0).min_w(0.0).child(cmd_form)
        } else {
            auto_grow(
                text_input(&s.discord.chat.composer, type_body())
                    .key("dc-composer-input")
                    .label(placeholder.clone())
                    .cursor(Cursor::Text)
                    .grow(1.0)
                    .color(FG)
                    .placeholder_when_idle(&s.discord.chat.composer, placeholder, fg_tertiary())
                    .on_edit(edit_access(|s: &mut AppState| {
                        s.notify_discord_typing();
                        &mut s.discord.chat.composer
                    }))
                    .on_submit(send_with_launch),
                1,
                8,
            )
            .grow(1.0)
            .min_w(0.0)
        };
        let ready = !s.discord.chat.composer.text.trim().is_empty()
            || !s.discord.chat.pending_uploads.is_empty();
        let mut composer = composer
            .child(
                IconBtn::new(
                    BtnKind::Plain,
                    "dc-composer-plus",
                    "Upload a file or create a poll",
                    icon_plus(16.0, FG),
                )
                .size_px(HEADER_TOOL)
                .expanded(s.discord.chat.plus_menu_open)
                .build()
                .fill(control_pressed())
                .on_press_tx(|s: &mut AppState, tx| {
                    let open = !s.discord.chat.plus_menu_open;
                    s.discord.chat.plus_menu_open = open;
                    s.discord.chat.picker.open_for_composer = false;
                    if open {
                        tx.focus_when_shown("dc-pm-drop-hint", true);
                    }
                }),
            )
            .child(middle)
            .child(composer_expression_action(
                s,
                "dc-composer-gif",
                "Open GIF picker",
                icon_gif(18.0, window_glyph_ink()),
                crate::discord_chat_state::ExpressionTab::Gif,
            ))
            .child(composer_expression_action(
                s,
                "dc-composer-sticker",
                "Open sticker picker",
                icon_sticker(18.0, window_glyph_ink()),
                crate::discord_chat_state::ExpressionTab::Sticker,
            ))
            .child(composer_expression_action(
                s,
                "dc-composer-emoji",
                "Open emoji picker",
                icon_smile(18.0, window_glyph_ink()),
                crate::discord_chat_state::ExpressionTab::Emoji,
            ));
        if let Some(cid_apps) = s.discord.active_channel_id.clone() {
            composer = composer.child(
                composer_action(
                    "dc-composer-apps",
                    "Open apps and slash commands",
                    icon_apps(18.0, window_glyph_ink()),
                )
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.discord.chat.composer = rune::TextEdit::new("/");
                    s.ensure_channel_commands_loaded(&cid_apps);
                    tx.focus_when_shown("dc-composer-input", false);
                }),
            );
        }
        composer = composer.child(
            IconBtn::new(
                if ready {
                    BtnKind::Primary
                } else {
                    BtnKind::Plain
                },
                "dc-composer-send",
                "Send message",
                icon_arrow_up(16.0, if ready { PRIMARY_FG } else { fg_tertiary() }),
            )
            .size_px(HEADER_TOOL)
            .on_press_tx(send_with_launch),
        );
        let typing = s
            .discord
            .chat
            .apps
            .app_status
            .clone()
            .or_else(|| s.discord.chat.typing_label(channel_id));
        let len = s.discord.chat.composer.text.chars().count();
        let left = (s.discord.chat.char_limit as isize) - (len as isize);
        let show_count = left <= (s.discord.chat.char_limit / 10) as isize;
        {
            let mut foot = row()
                .key("dc-typing")
                .w_full()
                .h(TYPING_H)
                .pl(20.0)
                .justify_between()
                .center_y();
            foot = foot.child(match typing {
                Some(words) => row()
                    .gap(8.0)
                    .center_y()
                    .role("status")
                    .label(words.clone())
                    .child(typing_dots())
                    .child(text(words).font(type_detail()).color(fg_tertiary())),
                None => el(),
            });
            let show_foot = composer_foot_shown(s, channel_id);
            let mut right_foot = row().gap(8.0).center_y();
            if s.discord.chat.too_long_prompt || left < 0 {
                right_foot = right_foot.child(
                    el().key("dc-upload-as-file-prompt")
                        .role("button")
                        .label_static("Upload as file")
                        .focusable(true)
                        .min_h(24.0)
                        .px(6.0)
                        .center()
                        .radius(RADIUS_SMALL)
                        .hover(hover_fill())
                        .press(pressed_fill())
                        .hover_motion(MOTION_IN, MOTION_OUT)
                        .dc_focus(RADIUS_SMALL)
                        .cursor(Cursor::Pointer)
                        .hit()
                        .press_on_down()
                        .on_press(|s: &mut AppState| s.upload_composer_text_as_file())
                        .child(text("Upload as file").font(type_control()).color(FG)),
                );
            }
            if show_count {
                right_foot = right_foot.child(
                    text(left.to_string())
                        .font(type_label())
                        .color(if left < 0 { bad() } else { fg_secondary() }),
                );
            }
            if show_foot {
                composer_wrap = composer_wrap.child(foot.child(right_foot));
            }
        }
        composer_wrap = composer_wrap.child(composer);
    } else {
        composer_wrap = composer_wrap.child(
            row()
                .w_full()
                .h(40.0)
                .px(14.0)
                .center_y()
                .radius(RADIUS_COVER)
                .fill(placeholder_fill())
                .child(
                    text("You can’t send messages in this channel.")
                        .font(type_detail())
                        .color(fg_secondary()),
                ),
        );
    }

    let mut stage = col()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .on_drop_hover(|s: &mut AppState, over, _| s.discord.chat.drop_hover = over)
        .on_drop_files(|s: &mut AppState, files, _| s.attach_discord_files(files))
        .child(timeline)
        .child(composer_wrap);

    if let Some(picker) = discord_pickers::expression_picker_popover(s, scale) {
        stage = stage.child(picker);
    }
    if let Some(filters) = discord_search::search_filters_popover(s, scale) {
        stage = stage.child(filters);
    }
    if let Some(threads) = discord_search::threads_popover(s, scale) {
        stage = stage.child(threads);
    }

    stage
}

fn pending_upload_chip(u: &PendingAttachment) -> El {
    let lid_mod = u.local_id.clone();
    let lid_sp = u.local_id.clone();
    let lid_rm = u.local_id.clone();
    let status_txt = if u.uploading {
        "Uploading…".into()
    } else if let Some(ref e) = u.error {
        e.clone()
    } else if u.spoiler {
        format!("Spoiler · {}", format_bytes(u.size))
    } else {
        format_bytes(u.size)
    };
    row()
        .key(format!("dc-up-{}", u.local_id))
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .fill(card_surface())
        .child(icon_paperclip(12.0, fg_secondary()))
        .child(text(u.name.clone()).font(type_detail()).color(FG))
        .child(text(status_txt).font(type_label()).color(fg_tertiary()))
        .child(
            tiny_action(
                format!("dc-up-ed-{}", u.local_id),
                "Modify attachment",
                false,
                icon_edit(12.0, fg_secondary()),
            )
            .on_press(move |s: &mut AppState| s.open_modify_attachment(&lid_mod)),
        )
        .child(
            el().key(format!("dc-up-sp-{}", u.local_id))
                .role("checkbox")
                .label_static("Mark as spoiler")
                .focusable(true)
                .checked(u.spoiler)
                .min_w(24.0)
                .h(24.0)
                .px(8.0)
                .radius(RADIUS_SMALL)
                .fill(if u.spoiler {
                    exo_kit::track_fill()
                } else {
                    placeholder_fill()
                })
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .dc_focus(RADIUS_SMALL)
                .center()
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .on_press(move |s: &mut AppState| s.toggle_attachment_spoiler(&lid_sp))
                .child(text("Spoiler").font(type_label()).color(if u.spoiler {
                    good()
                } else {
                    fg_secondary()
                })),
        )
        .child(
            tiny_action(
                format!("dc-up-rm-{}", u.local_id),
                "Remove attachment",
                false,
                icon_close(12.0, fg_secondary()),
            )
            .on_press(move |s: &mut AppState| s.remove_pending_upload(&lid_rm)),
        )
}

pub fn chat_drawer_panel(s: &AppState, scale: f32) -> Option<El> {
    match s.discord.chat.drawer {
        ChatDrawer::None => None,
        ChatDrawer::Pins => Some(discord_search::pins_drawer(s, scale)),
        ChatDrawer::Search => Some(discord_search::search_drawer(s, scale)),
    }
}

pub(crate) fn compute_lightbox_image_layout(
    img_px: [u32; 2],
    stage: [f32; 2],
    scale: f32,
    zoom: f32,
) -> (f32, f32, f32, i32) {
    let s = scale.max(0.5);
    let nat_w = (img_px[0] as f32 / s).max(1.0);
    let nat_h = (img_px[1] as f32 / s).max(1.0);
    let sw = stage[0].max(64.0);
    let sh = stage[1].max(64.0);
    let fit_scale = (sw / nat_w).min(sh / nat_h).min(1.0);
    let effective = (fit_scale * zoom.max(0.1)).clamp(0.05, 8.0);
    let disp_w = (nat_w * effective).round().max(1.0);
    let disp_h = (nat_h * effective).round().max(1.0);
    let pct = (effective * 100.0).round() as i32;
    (disp_w, disp_h, fit_scale, pct)
}

fn discord_lightbox_layers(s: &AppState, scale: f32) -> Vec<El> {
    let slides = &s.discord.chat.links.lightbox_slides;
    let total = slides.len();
    let Some(active_idx) = s.discord.chat.links.lightbox.current_index(total) else {
        return Vec::new();
    };
    let active = &slides[active_idx];
    let img_full = s
        .remote_image_sized(&active.src, 1400.0, scale)
        .filter(|i| i.error().is_none());
    let img_preview = if img_full.as_ref().is_some_and(|i| i.is_ready()) {
        img_full
    } else {
        let fallback_ready = [360.0_f32, 340.0, 240.0].into_iter().find_map(|d| {
            let bucket = crate::image_cache::bucket_dim(d);
            let key = format!(
                "rem:{}@{bucket:.0}",
                exo_rpc::remote_art::canonical_cache_key(&active.src)
            );
            s.images
                .borrow_mut()
                .get(&key, s.image_cache.as_ref())
                .flatten()
                .filter(|i| i.is_ready() && i.error().is_none())
        });
        fallback_ready.or(img_full)
    };
    let img_failed = img_preview.is_none()
        && matches!(
            s.remote_image_status(&active.src, 1400.0, scale),
            RemoteImageStatus::Failed
        );

    if total > 1 {
        if active_idx > 0 {
            let _ = s.remote_image_sized(&slides[active_idx - 1].src, 1400.0, scale);
        }
        if active_idx + 1 < total {
            let _ = s.remote_image_sized(&slides[active_idx + 1].src, 1400.0, scale);
        }
    }

    let lb = &s.discord.chat.links.lightbox;
    let zoom = lb.zoom();
    let pan = lb.pan();
    let can_prev = lb.can_prev(total);
    let can_next = lb.can_next(total);
    let can_zoom_out = lb.is_zoomed();
    let can_zoom_in = zoom < 3.99;

    let win_w = if s.chrome.top_bar_width > 1.0 {
        s.chrome.top_bar_width
    } else {
        1280.0
    };
    let win_h = if s.chrome.window_height > 1.0 {
        s.chrome.window_height
    } else {
        800.0
    };
    let avail_w = (win_w - 48.0).max(320.0);
    let avail_h = (win_h - TOP_BAR_H - 32.0).max(260.0);
    let viewer_w = avail_w.min(1360.0);
    let viewer_h = avail_h.min(960.0);
    let measured_stage = s.discord.chat.links.lightbox_stage_size;
    let nav_reserve = if total > 1 { 120.0 } else { 0.0 };
    let stage_w = if measured_stage[0] > 64.0 {
        measured_stage[0]
    } else {
        (viewer_w - 40.0 - nav_reserve).max(160.0)
    };
    let stage_h = if measured_stage[1] > 64.0 {
        measured_stage[1]
    } else {
        (viewer_h - 104.0 - 32.0).max(160.0)
    };

    let (disp_w, disp_h, zoom_pct) = match img_preview.as_ref().and_then(|img| {
        img.size().or_else(|| {
            let (pw, ph) = img.pixels().size();
            (pw > 0 && ph > 0).then_some([pw, ph])
        })
    }) {
        Some(px) => {
            let (dw, dh, _, pct) =
                compute_lightbox_image_layout(px, [stage_w, stage_h], scale, zoom);
            (dw, dh, pct)
        }
        None => (0.0, 0.0, (zoom * 100.0).round() as i32),
    };

    let zoom_out_btn = Btn::quiet("dc-lightbox-zoom-out", "−")
        .aria_label("Zoom out")
        .compact()
        .disabled(!can_zoom_out)
        .on_press(move |st: &mut AppState| {
            if can_zoom_out {
                st.discord.chat.links.lightbox.zoom_out();
                st.wake_top_bar_from_input();
            }
        });

    let zoom_reset_btn = Btn::quiet("dc-lightbox-zoom-reset", format!("{zoom_pct}%"))
        .aria_label(format!("Reset zoom, {zoom_pct}%"))
        .compact()
        .on_press(|st: &mut AppState| {
            st.discord.chat.links.lightbox.reset_zoom();
            st.wake_top_bar_from_input();
        });

    let zoom_in_btn = Btn::quiet("dc-lightbox-zoom-in", "+")
        .aria_label("Zoom in")
        .compact()
        .disabled(!can_zoom_in)
        .on_press(move |st: &mut AppState| {
            if can_zoom_in {
                st.discord.chat.links.lightbox.zoom_in();
                st.wake_top_bar_from_input();
            }
        });

    let close_btn = IconBtn::quiet("dc-lightbox-close", "Close viewer", icon_close(16.0, FG))
        .compact()
        .on_press(|st: &mut AppState| {
            st.close_discord_lightbox();
            st.wake_top_bar_from_input();
        });

    let mut top_left = row().grow(1.0).min_w(0.0).gap(10.0).center_y().child(
        el().key("dc-lightbox-counter")
            .px(10.0)
            .h(26.0)
            .radius(RADIUS_PILL)
            .fill(placeholder_fill())
            .center()
            .child(
                text(format!("{} / {}", active_idx + 1, total))
                    .font(type_detail())
                    .color(FG),
            ),
    );
    if !active.caption.is_empty() {
        top_left = top_left.child(
            text(active.caption.clone())
                .font(type_detail())
                .color(fg_secondary())
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    }

    let top_bar = row()
        .key("dc-lightbox-topbar")
        .w_full()
        .h(52.0)
        .px(16.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .fill(raised())
        .border_sides([0.0, 0.0, 1.0, 0.0], hairline())
        .hit()
        .child(top_left)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(zoom_out_btn)
                .child(zoom_reset_btn)
                .child(zoom_in_btn)
                .child(close_btn),
        );

    let stage_child = if let Some(img) = img_preview
        && disp_w > 0.0
        && disp_h > 0.0
    {
        let alt_label = if !active.alt.is_empty() {
            active.alt.clone()
        } else if !active.caption.is_empty() {
            active.caption.clone()
        } else {
            "Image preview".to_string()
        };
        el().key("dc-lightbox-image")
            .role("img")
            .label(alt_label)
            .w(disp_w)
            .h(disp_h)
            .pixels_fit(img.pixels(), SurfaceFit::Fit)
            .offset(pan[0], pan[1])
            .hit()
            .on_double_press(|st: &mut AppState| {
                st.discord.chat.links.lightbox.toggle_zoom();
                st.wake_top_bar_from_input();
            })
            .on_drag(|st: &mut AppState, drag, _| {
                if st.discord.chat.links.lightbox.is_zoomed() {
                    let cur = st.discord.chat.links.lightbox.pan();
                    st.discord
                        .chat
                        .links
                        .lightbox
                        .set_pan([cur[0] + drag.dx, cur[1] + drag.dy]);
                }
            })
    } else if img_failed {
        let retry_src = active.src.clone();
        col()
            .key("dc-lightbox-error")
            .gap(10.0)
            .center()
            .hit()
            .child(
                text("Image couldn’t load.")
                    .font(type_body())
                    .color(fg_secondary()),
            )
            .child(Btn::quiet("dc-lightbox-retry", "Try again").on_press(
                move |st: &mut AppState| {
                    st.retry_remote_image(&retry_src, 1400.0);
                },
            ))
    } else {
        col()
            .key("dc-lightbox-loading")
            .gap(8.0)
            .center()
            .hit()
            .child(
                text("Loading image…")
                    .font(type_body())
                    .color(fg_secondary()),
            )
    };

    let stage = el()
        .key("dc-lightbox-stage")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .clip_rounded(0.0)
        .center()
        .hit()
        .on_layout(|st: &mut AppState, r| {
            if r[2] > 1.0 && r[3] > 1.0 {
                let prev = st.discord.chat.links.lightbox_stage_size;
                if (prev[0] - r[2]).abs() > 1.0 || (prev[1] - r[3]).abs() > 1.0 {
                    st.discord.chat.links.lightbox_stage_size = [r[2], r[3]];
                }
            }
        })
        .on_magnify(|st: &mut AppState, ev: MagnifyEvent, _| {
            let factor = (1.0 + ev.delta).max(0.1);
            st.discord.chat.links.lightbox.zoom_by(factor);
            st.wake_top_bar_from_input();
            true
        })
        .on_wheel(|st: &mut AppState, ev: WheelEvent, _| {
            if ev.mods.ctrl || ev.mods.cmd {
                let factor = (1.0 + ev.dy / 200.0).max(0.1);
                st.discord.chat.links.lightbox.zoom_by(factor);
                st.wake_top_bar_from_input();
                true
            } else {
                false
            }
        })
        .child(stage_child);

    let mut middle = row()
        .key("dc-lightbox-middle")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .fill(BG);

    if total > 1 {
        let prev_btn = IconBtn::quiet(
            "dc-lightbox-prev",
            "Previous image",
            icon_chevron_left(16.0, if can_prev { FG } else { fg_tertiary() }),
        )
        .disabled(!can_prev)
        .on_press(move |st: &mut AppState| {
            if can_prev {
                st.discord.chat.links.lightbox.prev(total);
                st.wake_top_bar_from_input();
            }
        });
        middle = middle.child(prev_btn);
    }

    middle = middle.child(stage);

    if total > 1 {
        let next_btn = IconBtn::quiet(
            "dc-lightbox-next",
            "Next image",
            icon_chevron_right(16.0, if can_next { FG } else { fg_tertiary() }),
        )
        .disabled(!can_next)
        .on_press(move |st: &mut AppState| {
            if can_next {
                st.discord.chat.links.lightbox.next(total);
                st.wake_top_bar_from_input();
            }
        });
        middle = middle.child(next_btn);
    }

    let active_orig = if active.original_url.is_empty() {
        active.src.clone()
    } else {
        active.original_url.clone()
    };
    let orig_copy = active_orig.clone();
    let orig_save = active_orig.clone();
    let orig_open = active_orig;

    let bottom_bar = row()
        .key("dc-lightbox-actions")
        .w_full()
        .h(52.0)
        .px(16.0)
        .gap(8.0)
        .center_y()
        .justify_center()
        .fill(raised())
        .border_sides([1.0, 0.0, 0.0, 0.0], hairline())
        .hit()
        .child(
            IconBtn::quiet("dc-lb-copy", "Copy image", icon_copy(16.0, FG))
                .disabled(orig_copy.is_empty())
                .on_press(move |st: &mut AppState| {
                    st.discord_image_action("copy", &orig_copy);
                }),
        )
        .child(
            IconBtn::quiet("dc-lb-save", "Save image", icon_download(16.0, FG))
                .disabled(orig_save.is_empty())
                .on_press(move |st: &mut AppState| {
                    st.discord_image_action("save", &orig_save);
                }),
        )
        .child(
            IconBtn::quiet("dc-lb-open", "Open original", icon_external(16.0, FG))
                .disabled(orig_open.is_empty())
                .on_press(move |st: &mut AppState| {
                    st.open_external_url(&orig_open);
                }),
        );

    let viewer_card = col()
        .key("dc-lightbox")
        .role("dialog")
        .label_static("Image viewer")
        .focusable(true)
        .tab_index(-1)
        .autofocus()
        .w(viewer_w)
        .h(viewer_h)
        .radius(RADIUS_RAISED)
        .continuous_corners()
        .clip_rounded(RADIUS_RAISED)
        .fill(BG)
        .hit()
        .child(top_bar)
        .child(middle)
        .child(bottom_bar);

    let frame = el()
        .key("dc-lightbox-frame")
        .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
        .center()
        .modal_tx(true, |st: &mut AppState, tx| {
            if st.discord.chat.links.lightbox.handle_escape() {
                st.discord.chat.links.lightbox_slides.clear();
                st.wake_top_bar_from_input();
            } else {
                tx.focus("dc-lightbox", false);
            }
        })
        .modal_scrim(scrim_fill())
        .modal_live(["top-bar", "top-bar-drag-strip"])
        .on_pointer_move_local(|st: &mut AppState, p, tx| {
            st.note_top_bar_pointer_move(p.window_y, tx);
        })
        .on_key(move |st: &mut AppState, ev: &KeyEvent, _| {
            st.wake_top_bar_from_input();
            if ev.mods.alt || ev.mods.logo {
                return false;
            }
            match &ev.key {
                Key::Left => {
                    st.discord.chat.links.lightbox.prev(total);
                    true
                }
                Key::Right => {
                    st.discord.chat.links.lightbox.next(total);
                    true
                }
                Key::Home => {
                    st.discord.chat.links.lightbox.go_to(0, total);
                    true
                }
                Key::End => {
                    st.discord
                        .chat
                        .links
                        .lightbox
                        .go_to(total.saturating_sub(1), total);
                    true
                }
                Key::Text(t) if t == "+" || t == "=" => {
                    st.discord.chat.links.lightbox.zoom_in();
                    true
                }
                Key::Text(t) if t == "-" || t == "_" => {
                    st.discord.chat.links.lightbox.zoom_out();
                    true
                }
                Key::Text(t) if t == "0" => {
                    st.discord.chat.links.lightbox.reset_zoom();
                    true
                }
                Key::Escape if st.discord.chat.links.lightbox.is_zoomed() => {
                    st.discord.chat.links.lightbox.reset_zoom();
                    true
                }
                _ => false,
            }
        })
        .child(viewer_card);

    vec![
        el().key("dc-lightbox-titlebar-scrim")
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(TOP_BAR_H)
            .fill(scrim_fill())
            .inert(),
        frame,
    ]
}

pub fn chat_overlay_layers(s: &AppState, scale: f32) -> Vec<El> {
    let mut out = Vec::new();
    if let Some(el) = discord_threads::create_dm_overlay(s, scale) {
        out.push(el);
    }
    if let Some(el) = discord_threads::poll_creator_overlay(s) {
        out.push(el);
    }
    if let Some(el) = discord_threads::invite_dialog_overlay(s, scale) {
        out.push(el);
    }
    if let Some(el) = discord_threads::forward_dialog_overlay(s, scale) {
        out.push(el);
    }
    if let Some(el) = discord_threads::new_thread_dialog_overlay(s) {
        out.push(el);
    }
    if let Some(el) = discord_threads::report_dialog_overlay(s) {
        out.push(el);
    }
    if let Some(el) = discord_threads::modify_attachment_overlay(s) {
        out.push(el);
    }
    if let Some(el) = discord_threads::profile_dialog_overlay(s, scale) {
        out.push(el);
    }
    if let Some(el) = discord_pickers::reactions_dialog_overlay(s, scale) {
        out.push(el);
    }
    if let Some(el) = discord_pickers::app_modal_overlay(s) {
        out.push(el);
    }
    if s.discord.chat.links.lightbox.is_open() && !s.discord.chat.links.lightbox_slides.is_empty() {
        out.extend(discord_lightbox_layers(s, scale));
    }
    if s.discord.chat.plus_menu_open {
        let has_text = !s.discord.chat.composer.text.trim().is_empty();
        let mut pmenu = material(
            col()
                .key("dc-plus-menu")
                .role("menu")
                .label_static("Message actions")
                .focus_group()
                .anchored_fit(
                    "dc-composer-plus".to_string(),
                    rune::Side::Top,
                    rune::Align::Start,
                    6.0,
                )
                .w(232.0)
                .padding(MENU_PAD)
                .continuous_corners()
                .hit()
                .transition(popover_transition_from(rune::Vec2::new(0.0, 1.0))),
            Material::Smoke,
            Ground::Void,
        )
        .raise()
        .child(
            menu_item_row("dc-pm-drop-hint", "Upload a file", icon_paperclip(16.0, FG)).on_press(
                |s: &mut AppState| {
                    s.discord.chat.plus_menu_open = false;
                    s.notice = Some("Drop files onto the chat to upload.".into());
                },
            ),
        );
        if has_text {
            pmenu = pmenu.child(
                menu_item_row(
                    "dc-pm-as-file",
                    "Upload message as file",
                    icon_paperclip(16.0, FG),
                )
                .on_press(|s: &mut AppState| s.upload_composer_text_as_file()),
            );
        }
        pmenu = pmenu.child(
            menu_item_row("dc-pm-poll", "Create poll", icon_sparkles(16.0, FG))
                .on_press(|s: &mut AppState| s.open_poll_creator()),
        );
        out.push(
            el().key("dc-plus-menu-modal")
                .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
                .modal(true, |s: &mut AppState| {
                    s.discord.chat.plus_menu_open = false;
                })
                .modal_live(["top-bar", "dc-composer-plus"])
                .focus_return("dc-composer-plus")
                .child(pmenu),
        );
    }
    if let Some(ref open_sid) = s.discord.chat.apps.open_select_id
        && let Some((msg_id, idx_str)) = open_sid.rsplit_once(':')
        && let Ok(target_idx) = idx_str.parse::<usize>()
    {
        let found_msg = s
            .active_chat_channel_id()
            .and_then(|cid| s.discord.chat.messages_by_channel.get(&cid))
            .and_then(|list| list.iter().find(|m| m.id == msg_id))
            .or_else(|| {
                s.discord
                    .chat
                    .messages_by_channel
                    .values()
                    .find_map(|list| list.iter().find(|m| m.id == msg_id))
            });
        if let Some(msg) = found_msg
            && let Some(comp) = find_component_by_idx(&msg.components, usize::MAX, target_idx)
            && !comp.options.is_empty()
        {
            let trigger_key = format!("dc-comp-sel-{open_sid}");
            let mut opts = material(
                col()
                    .key(format!("dc-comp-smenu-{open_sid}"))
                    .role("listbox")
                    .label(
                        comp.placeholder
                            .clone()
                            .unwrap_or_else(|| "Select an option".into()),
                    )
                    .focus_group()
                    .anchored_fit(
                        trigger_key.clone(),
                        rune::Side::Bottom,
                        rune::Align::Start,
                        4.0,
                    )
                    .w(300.0)
                    .padding(MENU_PAD)
                    .continuous_corners()
                    .hit()
                    .transition(popover_transition_from(rune::Vec2::new(0.0, 0.0))),
                Material::Smoke,
                Ground::Void,
            )
            .raise();
            for (oi, opt) in comp.options.iter().enumerate() {
                let cid = msg.channel_id.clone();
                let mid = msg.id.clone();
                let app_id = msg
                    .application_id
                    .clone()
                    .unwrap_or_else(|| msg.author.id.clone());
                let flags = msg.flags;
                let ctype = comp.kind;
                let cust = comp.custom_id.clone().unwrap_or_default();
                let val = opt.value.clone();
                let mut item = col()
                    .key(format!("dc-comp-sopt-{open_sid}-{oi}"))
                    .role("option")
                    .label(opt.label.clone())
                    .focusable(true)
                    .w_full()
                    .min_h(MENU_ROW_H)
                    .px(MENU_ROW_PAD_X)
                    .py(6.0)
                    .gap(2.0)
                    .justify_center()
                    .radius(RADIUS_SMALL)
                    .continuous_corners()
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .focus_fill(selected_fill())
                    .press_scale(ROW_PRESS_SCALE)
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT)
                    .dc_focus(RADIUS_SMALL)
                    .cursor(Cursor::Pointer)
                    .hit()
                    .press_on_down()
                    .on_press(move |s: &mut AppState| {
                        s.press_message_component(ComponentPress {
                            channel_id: &cid,
                            message_id: &mid,
                            application_id: &app_id,
                            message_flags: flags,
                            component_type: ctype,
                            custom_id: &cust,
                            values: Some(vec![val.clone()]),
                        });
                    })
                    .child(if let Some(ref em) = opt.emoji {
                        row()
                            .w_full()
                            .gap(6.0)
                            .center_y()
                            .child(discord_pickers::discord_emoji_el(s, em, 16.0, false, scale))
                            .child(text(opt.label.clone()).font(type_control()).color(FG))
                    } else {
                        row()
                            .w_full()
                            .child(text(opt.label.clone()).font(type_control()).color(FG))
                    });
                if let Some(ref d) = opt.description {
                    item = item.child(text(d.clone()).font(type_label()).color(fg_tertiary()));
                }
                opts = opts.child(item);
            }
            out.push(
                el().key(format!("dc-comp-smenu-modal-{open_sid}"))
                    .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
                    .modal(true, |s: &mut AppState| {
                        s.discord.chat.apps.open_select_id = None;
                    })
                    .modal_live(["top-bar", trigger_key.as_str()])
                    .focus_return(trigger_key)
                    .child(opts),
            );
        }
    }
    if let Some(ref mid) = s.discord.chat.emoji_picker_for
        && let Some(cid) = s.active_chat_channel_id()
    {
        let msg = s
            .discord
            .chat
            .messages_by_channel
            .get(&cid)
            .and_then(|list| list.iter().find(|m| m.id == *mid));
        let trigger_key = format!("dc-msg-react-{mid}");
        let mut bar = material(
            row()
                .key(format!("dc-emoji-bar-{mid}"))
                .role("menu")
                .label_static("Quick reactions")
                .focus_group()
                .anchored_fit(trigger_key.clone(), rune::Side::Top, rune::Align::End, 6.0)
                .h(38.0)
                .px(MENU_PAD)
                .gap(4.0)
                .center_y()
                .hit()
                .transition(popover_transition_from(rune::Vec2::new(1.0, 1.0))),
            Material::Smoke.shaped(exo_kit::Shape::Pill),
            Ground::Void,
        )
        .raise();
        for &(em, em_name) in QUICK_EMOJIS {
            let cid_q = cid.clone();
            let mid_q = mid.clone();
            let em_s = em.to_string();
            let already =
                msg.is_some_and(|m| m.reactions.iter().any(|r| r.emoji.key() == em && r.me));
            bar = bar.child(
                el().key(format!("dc-qrx-{mid}-{em}"))
                    .role("menuitem")
                    .label(format!("React with {em_name}"))
                    .focusable(true)
                    .checked(already)
                    .size(28.0, 28.0)
                    .radius(RADIUS_SMALL)
                    .fill(if already {
                        exo_kit::track_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .hover(hover_fill())
                    .press(pressed_fill())
                    .focus_fill(selected_fill())
                    .press_scale(PRESS_SCALE)
                    .hover_motion(MOTION_IN, MOTION_OUT)
                    .motion(MOTION_OUT)
                    .dc_focus(RADIUS_SMALL)
                    .cursor(Cursor::Pointer)
                    .center()
                    .hit()
                    .press_on_down()
                    .on_press(move |s: &mut AppState| {
                        s.toggle_discord_reaction(&cid_q, &mid_q, &em_s, already);
                        s.discord.chat.emoji_picker_for = None;
                        s.discord.chat.picker.open_for_reaction = None;
                    })
                    .child(text(em).font(type_detail()).color(FG)),
            );
        }
        out.push(
            el().key(format!("dc-emoji-bar-modal-{mid}"))
                .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
                .modal(true, |s: &mut AppState| {
                    s.discord.chat.emoji_picker_for = None;
                    s.discord.chat.picker.open_for_reaction = None;
                })
                .modal_live(["top-bar", "dc-expr-picker", trigger_key.as_str()])
                .focus_return(trigger_key)
                .child(bar),
        );
    }
    if let Some(ref im) = s.discord.chat.links.image_menu {
        let copy_src = im.original_url.clone();
        let save_src = im.original_url.clone();
        let copy_link = im.original_url.clone();
        let open_link = im.original_url.clone();
        let pt_key = format!(
            "dc-image-menu-pt-{}-{}",
            im.x.round() as i32,
            im.y.round() as i32
        );
        let menu = material(
            col()
                .key("dc-image-menu")
                .role("menu")
                .label_static("Image actions")
                .focus_group()
                .anchored_fit(pt_key.clone(), rune::Side::Bottom, rune::Align::Start, 1.0)
                .w(196.0)
                .padding(MENU_PAD)
                .continuous_corners()
                .hit()
                .transition(popover_transition_from(rune::Vec2::new(0.0, 0.0))),
            Material::Smoke,
            Ground::Void,
        )
        .raise()
        .child(
            menu_item_row("dc-image-menu-copy", "Copy image", icon_copy(16.0, FG))
                .on_press(move |s: &mut AppState| s.discord_image_action("copy", &copy_src)),
        )
        .child(
            menu_item_row("dc-image-menu-save", "Save image", icon_download(16.0, FG))
                .on_press(move |s: &mut AppState| s.discord_image_action("save", &save_src)),
        )
        .child(
            el().w_full()
                .py(3.0)
                .px(10.0)
                .child(el().w_full().h(1.0).fill(hairline())),
        )
        .child(
            menu_item_row("dc-image-menu-copy-link", "Copy link", icon_copy(16.0, FG)).on_press_tx(
                move |s: &mut AppState, tx| {
                    tx.copy(copy_link.clone());
                    s.discord.chat.links.image_menu = None;
                    s.notice = Some("Copied image link".into());
                },
            ),
        )
        .child(
            menu_item_row(
                "dc-image-menu-open-link",
                "Open link",
                icon_external(16.0, FG),
            )
            .on_press(move |s: &mut AppState| {
                s.discord.chat.links.image_menu = None;
                s.open_external_url(&open_link);
            }),
        );
        out.push(
            el().key("dc-image-menu-scrim")
                .pin(Some(0.0), Some(TOP_BAR_H), Some(0.0), Some(0.0))
                .modal(true, |s: &mut AppState| {
                    s.discord.chat.links.image_menu = None
                })
                .modal_live(["top-bar"])
                .child(
                    el().key(pt_key)
                        .absolute(im.x, (im.y - TOP_BAR_H).max(0.0))
                        .size(0.0, 0.0),
                )
                .child(menu),
        );
    }
    out
}

pub fn header_tools(s: &AppState, search_label: &str) -> El {
    let search_open = s.discord.chat.drawer == ChatDrawer::Search;
    let pins_open = s.discord.chat.drawer == ChatDrawer::Pins;
    let narrow = s.discord.main_width > 1.0 && s.discord.main_width < crate::discord::NARROW_HEAD_W;
    let search_w = HEADER_SEARCH_W;
    let search = if narrow {
        IconBtn::quiet(
            "dc-hdr-search",
            search_label.to_string(),
            icon_search(16.0, FG),
        )
        .checked_icon(exo_kit::icon_search_filled(16.0, FG))
        .checked(search_open)
        .size_px(HEADER_TOOL)
        .on_press(|s: &mut AppState| s.toggle_discord_search_drawer())
    } else if s.discord.chat.search.header_filters_open {
        row()
            .key("dc-hdr-search")
            .w(search_w + 120.0)
            .h(crate::discord_look::HEADER_SEARCH_H)
            .child(
                exo_kit::search_field(
                    "dc-hdr-search-input",
                    &s.discord.chat.search_input,
                    search_label.to_string(),
                )
                .placeholder(search_label.to_string())
                .height(crate::discord_look::HEADER_SEARCH_H)
                .on_edit_with_key(
                    |s: &mut AppState| &mut s.discord.chat.search_input,
                    |s: &mut AppState, ev, _| match ev.key {
                        Key::Escape => {
                            s.discord.chat.search.header_filters_open = false;
                            true
                        }
                        Key::Enter => {
                            s.discord.chat.search.header_filters_open = false;
                            s.discord.chat.search.offset = 0;
                            s.run_discord_search();
                            true
                        }
                        _ => false,
                    },
                ),
            )
    } else {
        row()
            .key("dc-hdr-search")
            .role("button")
            .label(search_label.to_string())
            .checked(search_open)
            .w(search_w)
            .h(crate::discord_look::HEADER_SEARCH_H)
            .pl(10.0)
            .pr(10.0)
            .gap(6.0)
            .center_y()
            .radius(RADIUS_PILL)
            .fill(crate::discord_look::field())
            .cursor(Cursor::Text)
            .focusable(true)
            .hit()
            .press_on_down()
            .hover(exo_kit::control_hover())
            .press(control_pressed())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .dc_focus(RADIUS_PILL)
            .on_press_tx(|s: &mut AppState, tx| {
                s.open_discord_search_filters();
                tx.focus_when_shown("dc-hdr-search-input", false);
            })
            .child(icon_search(
                16.0,
                if search_open { FG } else { fg_tertiary() },
            ))
            .child(
                text(if s.discord.chat.search_input.text.trim().is_empty() {
                    search_label.to_string()
                } else {
                    s.discord.chat.search_input.text.clone()
                })
                .font(rune::TextStyle {
                    weight: 400.0,
                    ..type_control()
                })
                .color(if search_open { FG } else { fg_tertiary() })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
            )
    };
    let dm = s.discord.place == crate::discord_state::DiscordPlace::Messages;
    let inbox_open = s.discord.inbox_open;
    let members_hidden = if crate::discord::members_as_column(s) {
        !s.discord.show_members
    } else {
        !s.discord.members_overlay
    };
    let inbox = header_tool("dc-hdr-inbox", "Inbox", icon_inbox(16.0, FG))
        .checked_icon(exo_kit::icon_inbox_filled(16.0, FG))
        .checked(inbox_open)
        .on_press(|s: &mut AppState| {
            if s.discord.inbox_open {
                s.discord.inbox_open = false;
            } else {
                s.open_discord_inbox(crate::discord_chat_state::InboxTab::Unreads);
            }
        });
    let pins = header_tool("dc-hdr-pins", "Pinned messages", icon_pin(16.0, FG))
        .checked_icon(exo_kit::icon_pin_filled(16.0, FG))
        .checked(pins_open)
        .on_press(|s: &mut AppState| s.toggle_discord_pins_drawer());
    let threads_open = s.discord.threads_open;
    let threads = header_tool("dc-hdr-threads", "Threads", icon_thread(16.0, FG))
        .checked_icon(icon_thread_filled(16.0, FG))
        .checked(threads_open)
        .on_press(|s: &mut AppState| {
            if s.discord.threads_open {
                s.close_discord_threads();
            } else if let Some(gid) = s.discord.active_guild_id.clone() {
                s.toggle_discord_threads(&gid);
            }
        });
    let mut tools = row().gap(HEADER_TOOL_PITCH - HEADER_TOOL).center_y();
    if dm {
        let profile_hidden = s.discord.chat.dm_profile_hidden;
        tools = tools
            .child(pins)
            .child(
                header_tool("dc-hdr-add-dm", "Add to DM", icon_user_plus(16.0, FG))
                    .on_press(|s: &mut AppState| s.open_create_dm_dialog()),
            )
            .child(
                header_tool(
                    "dc-hdr-hide-profile",
                    if profile_hidden {
                        "Show profile"
                    } else {
                        "Hide profile"
                    },
                    if profile_hidden {
                        icon_users(16.0, FG)
                    } else {
                        exo_kit::icon_users_filled(16.0, FG)
                    },
                )
                .checked(profile_hidden)
                .on_press(|s: &mut AppState| {
                    s.discord.chat.dm_profile_hidden = !s.discord.chat.dm_profile_hidden
                }),
            );
    } else {
        tools = tools
            .child(threads)
            .child(
                header_tool(
                    "dc-hdr-notify",
                    "Notification settings",
                    icon_bell(16.0, FG),
                )
                .on_press(|s: &mut AppState| {
                    if let Some(target) = channel_menu_target(s) {
                        s.open_context_menu_at_element(target, "dc-hdr-notify");
                    }
                }),
            )
            .child(pins)
            .child(
                header_tool(
                    "dc-hdr-members",
                    if members_hidden {
                        "Show member list"
                    } else {
                        "Hide member list"
                    },
                    if members_hidden {
                        icon_users(16.0, FG)
                    } else {
                        exo_kit::icon_users_filled(16.0, FG)
                    },
                )
                .on_press(|s: &mut AppState| s.toggle_discord_members()),
            );
    }
    row()
        .gap(8.0)
        .center_y()
        .child(tools)
        .child(search)
        .child(inbox)
}

fn channel_menu_target(s: &AppState) -> Option<crate::state::ContextMenuTarget> {
    let guild_id = s.discord.active_guild_id.clone()?;
    let ch = s.discord.active_channel()?;
    let can_manage = s
        .discord
        .channels_by_guild
        .get(&guild_id)
        .is_some_and(|c| c.can_manage);
    Some(crate::state::ContextMenuTarget::DiscordChannel {
        guild_id,
        channel_id: ch.id.clone(),
        name: ch.name.clone(),
        kind: ch.kind.clone(),
        unread: ch.unread || ch.mentions > 0,
        muted: ch.muted,
        can_edit: ch.can_edit,
        can_manage,
    })
}

#[cfg(test)]
mod tests {
    use crate::shell;
    use crate::state::{AppState, Room};
    use exo_rpc::{DiscordMessage, DiscordUser};
    use rune::render::{KIND_GLYPH, KIND_IMAGE};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    fn chat_fixture(msgs: Vec<DiscordMessage>) -> AppState {
        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.switch_room(Room::Discord);
        s.discord.active_guild_id = Some("g-exo".into());
        s.discord.active_channel_id = Some("ch-test".into());
        s.discord.active_dm_id = None;
        s.discord
            .chat
            .messages_by_channel
            .insert("ch-test".into(), msgs);
        s
    }

    fn chat_runtime(state: AppState, size: (f32, f32)) -> Runtime<AppState> {
        let mut rt = Runtime::new(
            state,
            |st: &AppState, _cx| {
                rune::col()
                    .w_full()
                    .h_full()
                    .child(super::timeline_and_composer(
                        st,
                        "ch-test",
                        "Message #test".into(),
                        "Welcome".into(),
                        "Sub".into(),
                        true,
                        1.0,
                    ))
            },
            size,
            Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        rt
    }

    fn fixture_message(
        id: &str,
        author: (&str, &str),
        content: &str,
        timestamp: &str,
    ) -> DiscordMessage {
        DiscordMessage {
            id: id.into(),
            channel_id: "ch-test".into(),
            author: DiscordUser {
                id: author.0.into(),
                username: author.1.into(),
                global_name: Some(author.1.into()),
                avatar: None,
                bot: false,
            },
            content: content.into(),
            timestamp: timestamp.into(),
            ..Default::default()
        }
    }

    fn keys_of(rt: &Runtime<AppState>) -> Vec<String> {
        rt.elements().into_iter().filter_map(|e| e.key).collect()
    }

    #[test]
    fn messages_after_a_reply_continue_that_replys_group() {
        let mut reply = fixture_message(
            "m-2",
            ("200001", "Ada"),
            "not really",
            "2026-12-06T14:02:00Z",
        );
        reply.msg_type = 19;
        reply.referenced_message = Some(Box::new(fixture_message(
            "m-0",
            ("200002", "Kai"),
            "does it look right",
            "2026-12-06T14:01:00Z",
        )));
        let msgs = vec![
            fixture_message(
                "m-1",
                ("200001", "Ada"),
                "first line",
                "2026-12-06T14:00:00Z",
            ),
            reply,
            fixture_message(
                "m-3",
                ("200001", "Ada"),
                "its just that",
                "2026-12-06T14:03:00Z",
            ),
            fixture_message(
                "m-4",
                ("200001", "Ada"),
                "but every other thing works",
                "2026-12-06T14:04:00Z",
            ),
            fixture_message("m-5", ("200001", "Ada"), "later", "2026-12-06T14:12:00Z"),
        ];
        let rt = chat_runtime(chat_fixture(msgs), (1920.0, 1080.0));
        let keys = keys_of(&rt);
        assert!(
            keys.iter().any(|k| k == "dc-msg-avatar-m-2"),
            "a reply always starts its own group"
        );
        assert!(
            keys.iter().any(|k| k == "dc-msg-avatar-m-1"),
            "the first message starts a group"
        );
        assert!(
            !keys.iter().any(|k| k == "dc-msg-avatar-m-3"),
            "a message one minute after a reply continues the reply's group"
        );
        assert!(
            !keys.iter().any(|k| k == "dc-msg-avatar-m-4"),
            "same author, same minute keeps the group"
        );
        assert!(
            keys.iter().any(|k| k == "dc-msg-avatar-m-5"),
            "eight minutes later starts a new group"
        );
        assert!(
            rt.presented("dc-reply-jump-m-2").is_some(),
            "the reply keeps its preview line"
        );
    }

    #[test]
    fn a_reply_preview_names_its_author_with_an_at_sign_and_primary_ink() {
        let mut reply = fixture_message("m-2", ("200001", "Ada"), "agreed", "2026-12-06T14:02:00Z");
        reply.referenced_message = Some(Box::new(fixture_message(
            "m-0",
            ("200002", "Kai"),
            "we ship tonight",
            "2026-12-06T14:01:00Z",
        )));
        let rt = chat_runtime(
            chat_fixture(vec![
                fixture_message(
                    "m-1",
                    ("200002", "Kai"),
                    "we ship tonight",
                    "2026-12-06T14:01:00Z",
                ),
                reply,
            ]),
            (1920.0, 1080.0),
        );
        let name = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dc-reply-name-m-2"))
            .expect("reply preview name");
        assert_eq!(name.text.as_deref(), Some("@Kai"));
        let excerpt = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dc-reply-text-m-2"))
            .expect("reply preview excerpt");
        assert_eq!(excerpt.text.as_deref(), Some("we ship tonight"));
    }

    #[test]
    fn every_line_in_a_group_sits_on_one_pitch() {
        let msgs = vec![
            fixture_message("p-1", ("200001", "Ada"), "one", "2026-12-06T14:00:00Z"),
            fixture_message("p-2", ("200001", "Ada"), "two", "2026-12-06T14:01:00Z"),
            fixture_message("p-3", ("200001", "Ada"), "three", "2026-12-06T14:02:00Z"),
            fixture_message("p-4", ("200001", "Ada"), "four", "2026-12-06T14:03:00Z"),
        ];
        for size in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let rt = chat_runtime(chat_fixture(msgs.clone()), size);
            let tops: Vec<f32> = ["p-1", "p-2", "p-3", "p-4"]
                .iter()
                .map(|id| {
                    rt.presented(&format!("dc-msg-body-{id}"))
                        .unwrap_or_else(|| panic!("{id} body at {size:?}"))
                        .0[1]
                })
                .collect();
            let pitches: Vec<f32> = tops.windows(2).map(|w| w[1] - w[0]).collect();
            for pitch in &pitches {
                assert!(
                    (pitch - pitches[0]).abs() <= 1.0,
                    "line pitch inside one group must be even, got {pitches:?} at {size:?}"
                );
            }
            assert!(
                !keys_of(&rt).iter().any(|k| k == "dc-msg-avatar-p-2"),
                "p-2 continues the group"
            );
        }
    }

    #[test]
    fn an_embed_draws_a_colour_bar_provider_author_and_link_title() {
        use exo_rpc::{DiscordEmbed, DiscordEmbedAuthor, DiscordEmbedMedia, DiscordEmbedProvider};
        let mut msg = fixture_message("e-1", ("200001", "Ada"), "", "2026-12-06T14:00:00Z");
        msg.embeds.push(DiscordEmbed {
            kind: Some("rich".into()),
            title: Some("Exo 1.4 is out".into()),
            url: Some("https://getexo.app/changelog".into()),
            description: Some("Everything that changed in this build.".into()),
            color: Some(0x00ff0000),
            provider: Some(DiscordEmbedProvider {
                name: Some("YouTube".into()),
                url: Some("https://youtube.com".into()),
            }),
            author: Some(DiscordEmbedAuthor {
                name: Some("Exo".into()),
                url: Some("https://getexo.app".into()),
                ..Default::default()
            }),
            thumbnail: Some(DiscordEmbedMedia {
                url: Some("https://cdn.example.test/thumb.png".into()),
                proxy_url: Some("https://cdn.example.test/thumb.png".into()),
                width: Some(480),
                height: Some(360),
            }),
            ..Default::default()
        });
        for size in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let rt = chat_runtime(chat_fixture(vec![msg.clone()]), size);
            let (card, _) = rt
                .presented("dc-embed-e-1-0")
                .unwrap_or_else(|| panic!("embed card at {size:?}"));
            assert!(
                card[2] <= super::EMBED_W + 1.0,
                "an embed card stays within Phoenix's 432 px, got {card:?} at {size:?}"
            );
            let (bar, _) = rt
                .presented("dc-embed-bar-e-1-0")
                .unwrap_or_else(|| panic!("colour bar at {size:?}"));
            assert!(
                (bar[2] - super::EMBED_BAR_W).abs() <= 0.5,
                "the colour bar is 4 px wide, got {bar:?} at {size:?}"
            );
            assert!(
                (bar[0] - card[0]).abs() <= 0.5,
                "the colour bar sits on the card's left edge at {size:?}"
            );
            assert_eq!(
                super::embed_bar_color(&msg.embeds[0]),
                exo_kit::hex(0x00ff0000, 1.0)
            );
            let provider = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("dc-embed-provider-e-1-0"))
                .unwrap_or_else(|| panic!("provider name at {size:?}"));
            assert_eq!(provider.text.as_deref(), Some("YouTube"));
            assert!(
                rt.presented("dc-embed-title-e-1-0").is_some(),
                "the title is a link element at {size:?}"
            );
            assert!(
                rt.presented("dc-embed-desc-e-1-0").is_some(),
                "the description draws inside the card at {size:?}"
            );
        }
    }

    #[test]
    fn a_video_embed_draws_a_large_poster_with_play_affordance() {
        use exo_rpc::{DiscordEmbed, DiscordEmbedProvider};
        let mut msg = fixture_message("v-1", ("200001", "Ada"), "look", "2026-12-06T14:00:00Z");
        msg.embeds.push(DiscordEmbed {
            kind: Some("video".into()),
            title: Some("Exo in 60 seconds".into()),
            url: Some("https://youtube.com/watch?v=x".into()),
            provider: Some(DiscordEmbedProvider {
                name: Some("YouTube".into()),
                url: Some("https://youtube.com".into()),
            }),
            ..Default::default()
        });
        for size in [(1920.0, 1080.0), (2560.0, 1440.0)] {
            let rt = chat_runtime(chat_fixture(vec![msg.clone()]), size);
            let (tile, _) = rt
                .presented("dc-embed-video-v-1-0")
                .unwrap_or_else(|| panic!("video poster at {size:?}"));
            assert!(
                (tile[2] - super::MEDIA_WIDE_W).abs() <= 1.0
                    && (tile[3] - super::MEDIA_WIDE_H).abs() <= 1.0,
                "a video poster is 400 x 225, got {tile:?} at {size:?}"
            );
        }
    }

    #[test]
    fn embed_descriptions_clamp_to_eight_lines() {
        let long = (0..20)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let embed = exo_rpc::DiscordEmbed {
            description: Some(long),
            ..Default::default()
        };
        let clamped = super::embed_description(&embed).expect("clamped description");
        assert_eq!(clamped.lines().count(), super::EMBED_DESC_LINES + 1);
        assert!(clamped.ends_with('…'), "{clamped}");
    }

    #[test]
    fn inline_media_matches_phoenix_width_and_height_boxes() {
        assert_eq!(super::inline_media_box(480.0, 720.0), (225.0, 338.0));
        assert_eq!(super::inline_media_box(480.0, 270.0), (400.0, 225.0));
        assert_eq!(super::inline_media_box(120.0, 90.0), (120.0, 90.0));
        assert_eq!(super::gif_box_dims(Some(480), Some(720)), (225.0, 338.0));
        assert_eq!(super::gif_box_dims(None, None), (400.0, 225.0));
    }

    #[test]
    fn timestamps_show_the_date_before_today_and_only_the_time_today() {
        let day = exo_rpc::local_time::to_local_date(1_767_000_000);
        let today = super::format_message_stamp(day, 0, day.day_index);
        assert!(
            !today.contains('/'),
            "today reads as the time only: {today}"
        );
        let older = super::format_message_stamp(day, 0, day.day_index + 1);
        assert!(
            older.contains(&format!("{:02}/{:02}/{}", day.month, day.day, day.year)),
            "older messages carry MM/DD/YYYY: {older}"
        );
        assert!(
            older.ends_with(&today),
            "and keep the time: {older} vs {today}"
        );
    }

    #[test]
    fn the_composer_carries_gif_sticker_and_emoji_buttons_and_no_gift() {
        let rt = chat_runtime(
            chat_fixture(vec![fixture_message(
                "c-1",
                ("200001", "Ada"),
                "hi",
                "2026-12-06T14:00:00Z",
            )]),
            (2560.0, 1440.0),
        );
        let keys = keys_of(&rt);
        for key in [
            "dc-composer-gif",
            "dc-composer-sticker",
            "dc-composer-emoji",
        ] {
            assert!(
                keys.iter().any(|k| k == key),
                "{key} belongs in the composer"
            );
        }
        assert!(
            !keys.iter().any(|k| k == "dc-composer-gift"),
            "Exo has no gifts"
        );
        let (gif, _) = rt.presented("dc-composer-gif").expect("gif button");
        assert_eq!((gif[2], gif[3]), (32.0, 32.0), "composer tools are 32 px");
    }

    #[test]
    fn the_dm_header_shows_the_name_only_and_its_tools() {
        let mut rt = Runtime::new(
            AppState::with_demo_games(),
            shell::view,
            (2560.0, 1440.0),
            Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.switch_room(Room::Discord);
            s.open_discord_place(crate::discord_state::DiscordPlace::Messages);
            s.open_discord_dm("dm-ada");
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.presented("dc-dm-title").is_some(),
            "the DM header names the conversation"
        );
        assert!(
            rt.presented("dc-dm-activity").is_none(),
            "the status line belongs to the sidebar, not the header"
        );
        for key in [
            "dc-dm-call",
            "dc-dm-video",
            "dc-hdr-pins",
            "dc-hdr-add-dm",
            "dc-hdr-hide-profile",
            "dc-hdr-search",
        ] {
            assert!(
                rt.presented(key).is_some(),
                "{key} belongs in the DM header"
            );
        }
        let (video, _) = rt.presented("dc-dm-video").expect("video call tool");
        let (hide, _) = rt.presented("dc-hdr-hide-profile").expect("profile tool");
        assert!(
            (hide[0] - video[0]) > 0.0,
            "the profile tool sits right of the calls"
        );
    }

    #[test]
    #[ignore = "writes GPU proof PNGs of the embed cards, the composer and the DM header to native-ui/target/proof-shots"]
    fn render_chat_parity_proofs() {
        std::thread::Builder::new()
            .name("chat-parity-proof".into())
            .stack_size(256 * 1024 * 1024)
            .spawn(render_chat_parity_proofs_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_chat_parity_proofs_inner() {
        use crate::shell;
        use exo_rpc::{DiscordEmbed, DiscordEmbedAuthor, DiscordEmbedProvider};
        use rune::render::{Gpu, Offscreen};
        use rune::text::TextSystem;

        let out_dir = std::env::var("EXO_PROOF_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/proof-shots")
            });
        std::fs::create_dir_all(&out_dir).expect("create proof-shots");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        for (tag, (w, h)) in [
            ("1920x1080", (1920u32, 1080u32)),
            ("2560x1440", (2560, 1440)),
        ] {
            let mut s = AppState::with_demo_games();
            s.settings.reduce_motion = true;
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
            let author = s
                .discord
                .chat
                .messages_by_channel
                .get("ch-general")
                .and_then(|v| v.first())
                .map(|m| m.author.clone())
                .unwrap_or_default();
            let mut link = fixture_message(
                "1309000000000000811",
                ("200001", "Ada"),
                "https://getexo.app/changelog is the page I meant",
                "2026-11-22T18:26:00.000Z",
            );
            link.author = author.clone();
            let mut video = fixture_message(
                "1309000000000000812",
                ("200002", "Kai"),
                "watch this",
                "2026-11-22T18:27:00.000Z",
            );
            video.author = author.clone();
            video.embeds.push(DiscordEmbed {
                kind: Some("video".into()),
                title: Some("Exo in 60 seconds".into()),
                url: Some("https://youtube.com/watch?v=x".into()),
                provider: Some(DiscordEmbedProvider {
                    name: Some("YouTube".into()),
                    url: Some("https://youtube.com".into()),
                }),
                ..Default::default()
            });
            let mut rich = fixture_message(
                "1309000000000000813",
                ("200003", "Mina"),
                "",
                "2026-11-22T18:28:00.000Z",
            );
            rich.author = author;
            rich.embeds.push(DiscordEmbed {
                kind: Some("rich".into()),
                title: Some("Exo 1.4 is out".into()),
                url: Some("https://getexo.app/changelog".into()),
                description: Some(
                    "Everything that changed in this build, and what comes next for the rooms."
                        .into(),
                ),
                color: Some(0x00ff0000),
                provider: Some(DiscordEmbedProvider {
                    name: Some("YouTube".into()),
                    url: Some("https://youtube.com".into()),
                }),
                author: Some(DiscordEmbedAuthor {
                    name: Some("Exo".into()),
                    url: Some("https://getexo.app".into()),
                    ..Default::default()
                }),
                ..Default::default()
            });
            if let Some(list) = s.discord.chat.messages_by_channel.get_mut("ch-general") {
                list.push(link);
                list.push(video);
                list.push(rich);
            }

            s.chrome.top_bar_width = w as f32;
            s.chrome.window_height = h as f32;
            let mut rt = rune::Runtime::with_text(
                s,
                shell::view,
                (w as f32, h as f32),
                rune::Env::new(true, 1.0),
                TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES),
            );
            exo_kit::proof::as_window(&mut rt);
            for step in 0..6 {
                rt.frame(step as f64 / 60.0);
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
            let sample = |x: f32, y: f32| -> [u8; 4] {
                let px = x.round().clamp(0.0, w as f32 - 1.0) as usize;
                let py = y.round().clamp(0.0, h as f32 - 1.0) as usize;
                let off = (py * w as usize + px) * 4;
                [
                    pixels[off],
                    pixels[off + 1],
                    pixels[off + 2],
                    pixels[off + 3],
                ]
            };
            let (card, _) = rt
                .presented("dc-embed-1309000000000000813-0")
                .expect("rich embed card");
            let bar = sample(card[0] + 2.0, card[1] + card[3] * 0.5);
            assert!(
                bar[0] > 200 && bar[1] < 60 && bar[2] < 60,
                "{tag}: the colour bar draws the embed's red, got {bar:?}"
            );
            let inside = sample(card[0] + card[2] - 6.0, card[1] + 6.0);
            assert!(
                inside[0] > 16 && inside[0] < 90,
                "{tag}: the card paints a fill of its own, got {inside:?}"
            );
            image::save_buffer(
                out_dir.join(format!("chat-message-embeds-{tag}.png")),
                &pixels,
                w,
                h,
                image::ColorType::Rgba8,
            )
            .expect("save chat-message-embeds proof");

            let mut dm = AppState::with_demo_games();
            dm.settings.reduce_motion = true;
            dm.switch_room(Room::Discord);
            dm.open_discord_place(crate::discord_state::DiscordPlace::Messages);
            dm.open_discord_dm("dm-ada");
            dm.chrome.top_bar_width = w as f32;
            dm.chrome.window_height = h as f32;
            let mut rt = rune::Runtime::with_text(
                dm,
                shell::view,
                (w as f32, h as f32),
                rune::Env::new(true, 1.0),
                TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES),
            );
            exo_kit::proof::as_window(&mut rt);
            for step in 0..6 {
                rt.frame(step as f64 / 60.0);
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
            image::save_buffer(
                out_dir.join(format!("chat-composer-and-dm-header-{tag}.png")),
                &pixels,
                w,
                h,
                image::ColorType::Rgba8,
            )
            .expect("save chat-composer-and-dm-header proof");
        }
    }

    #[test]
    fn message_name_and_body_start_at_the_same_left_edge() {
        let mut rt = Runtime::new(
            AppState::with_demo_games(),
            shell::view,
            (2560.0, 1440.0),
            Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
        });
        rt.frame(0.0);
        rt.settle_all();
        let mid = rt
            .state
            .discord
            .chat
            .messages_by_channel
            .get("ch-general")
            .and_then(|l| l.first())
            .map(|m| m.id.clone())
            .expect("demo message");
        let (name, _) = rt
            .presented(&format!("dc-msg-author-{mid}"))
            .expect("author");
        let (body, _) = rt.presented(&format!("dc-msg-body-{mid}")).expect("body");
        let (row, _) = rt.presented(&format!("dc-msg-row-{mid}")).expect("row");
        assert!(
            (name[0] + 4.0 - body[0]).abs() <= 1.0,
            "name and body edges"
        );
        assert!(
            (body[0] - (row[0] + super::LINE_PAD_X + super::MSG_AVATAR + super::MSG_GAP)).abs()
                <= 1.0,
            "body sits one gutter past the avatar"
        );
    }

    #[test]
    fn the_channel_header_search_field_is_22_points_tall() {
        let mut rt = Runtime::new(
            AppState::with_demo_games(),
            shell::view,
            (2560.0, 1440.0),
            Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
        });
        rt.frame(0.0);
        rt.settle_all();
        let (rect, _) = rt.presented("dc-hdr-search").expect("search field");
        assert_eq!(rect[3], 22.0);
    }

    #[test]
    fn reply_previews_flatten_to_one_plain_line() {
        assert_eq!(
            super::reply_preview_line(
                "> first **line**\n\n second `code` ||hidden|| [link](https://example.test)"
            ),
            "first line second code hidden link"
        );
        assert_eq!(super::reply_preview_line("   "), "");
        assert_eq!(
            super::reply_preview_line(
                "Imagine <:HatsukaBlush:1009893120458113085> <a:wave:42> 1 < 2 <t:5:R>"
            ),
            "Imagine :HatsukaBlush: :wave: 1 < 2 <t:5:R>"
        );
        let long = "word ".repeat(60);
        assert_eq!(
            super::reply_preview_line(&long).len(),
            long.trim_end().len()
        );
    }

    #[test]
    fn a_media_only_link_does_not_also_draw_its_url_text() {
        let content = "https://media.giphy.com/media/xyz/giphy.gif";
        let gifs = exo_rpc::remote_art::extract_plain_gif_links(content, &[]);
        assert_eq!(gifs.len(), 1);
        assert!(super::content_only_renders_media(content, &[], &gifs, true));
        assert!(!super::content_only_renders_media(
            content,
            &[],
            &gifs,
            false
        ));
        assert!(!super::content_only_renders_media(
            "look https://media.giphy.com/media/xyz/giphy.gif",
            &[],
            &gifs,
            true
        ));
        assert!(!super::content_only_renders_media(
            "https://media.giphy.com/media/xyz/giphy.gif",
            &[],
            &[],
            true
        ));
    }

    #[test]
    fn quick_reaction_bar_draws_every_emoji_as_a_colour_glyph() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
        });
        rt.frame(0.0);
        rt.settle_all();
        let mid = rt
            .state
            .discord
            .chat
            .messages_by_channel
            .get("ch-general")
            .and_then(|l| l.last())
            .map(|m| m.id.clone())
            .expect("demo message");
        rt.update(|s, _| s.discord.chat.emoji_picker_for = Some(mid.clone()));
        for i in 1..=60 {
            rt.frame(i as f64 / 60.0);
        }
        let (_, bar_opacity) = rt
            .presented(&format!("dc-emoji-bar-{mid}"))
            .expect("quick reaction bar");
        assert_eq!(bar_opacity, 1.0, "quick reaction bar must settle opaque");
        for (em, name) in super::QUICK_EMOJIS {
            let (cell, _) = rt
                .presented(&format!("dc-qrx-{mid}-{em}"))
                .unwrap_or_else(|| panic!("{name} cell"));
            let images = rt
                .instances
                .iter()
                .filter(|i| {
                    i.params[1] == KIND_IMAGE
                        && i.rect[2] > 4.0
                        && i.rect[3] > 4.0
                        && i.rect[0] >= cell[0] - 1.0
                        && i.rect[1] >= cell[1] - 1.0
                        && i.rect[0] + i.rect[2] <= cell[0] + cell[2] + 1.0
                        && i.rect[1] + i.rect[3] <= cell[1] + cell[3] + 1.0
                })
                .count();
            assert_eq!(
                images, 1,
                "{name} ({em}) must draw one colour emoji glyph in its cell {cell:?}"
            );
        }
    }
    #[test]
    fn discord_message_context_menu_hits_above_the_timeline() {
        for reduce_motion in [true, false] {
            let mut s = AppState::with_demo_games();
            s.settings.reduce_motion = reduce_motion;
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
            let msg = s
                .discord
                .chat
                .messages_by_channel
                .get("ch-general")
                .and_then(|v| v.first())
                .cloned()
                .unwrap();
            let mine = s
                .discord
                .home
                .me
                .as_ref()
                .is_some_and(|m| m.id == msg.author.id);
            s.open_context_menu(
                crate::state::ContextMenuTarget::DiscordMessage {
                    channel_id: "ch-general".into(),
                    guild_id: s.discord.active_guild_id.clone(),
                    message_id: msg.id.clone(),
                    author_id: msg.author.id.clone(),
                    author_name: msg.display_name().to_string(),
                    content: msg.content.clone(),
                    mine,
                    pinned: msg.pinned,
                },
                560.0,
                300.0,
            );

            let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            for i in 0..=60 {
                rt.frame(i as f64 / 60.0);
            }

            let (menu_rect, opacity) = rt
                .presented("exo-ctx-menu")
                .expect("context menu presented");
            assert_eq!(
                opacity, 1.0,
                "reduce_motion={reduce_motion}: menu must settle opaque"
            );
            assert!(
                menu_rect[1] >= 0.0 && menu_rect[1] + menu_rect[3] <= 800.0 + 0.5,
                "reduce_motion={reduce_motion}: menu must fit the window: {menu_rect:?}"
            );
            let cx = menu_rect[0] + menu_rect[2] * 0.5;
            let cy = menu_rect[1] + menu_rect[3] * 0.5;
            let picked = rt
                .element_at(cx, cy)
                .expect("context menu centre must hit an element");
            let key = picked.key().unwrap_or_default();
            assert!(
                picked.path().contains("exo-ctx-menu") && !key.starts_with("dc-msg-row-"),
                "reduce_motion={reduce_motion}: menu centre must hit the context menu, got path {} key {key}",
                picked.path()
            );
        }
    }
    #[test]
    fn discord_messages_are_selectable_and_copyable() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1280.0, 800.0),
            Env::new(true, 1.0),
        );
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);

        rt.update(|s, _| {
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
            if let Some(list) = s.discord.chat.messages_by_channel.get_mut("ch-general") {
                list.push(DiscordMessage {
                    id: "msg-copy-test".into(),
                    channel_id: "ch-general".into(),
                    author: DiscordUser {
                        id: "u-copy".into(),
                        username: "copier".into(),
                        global_name: Some("Copier".into()),
                        ..Default::default()
                    },
                    content: "SelectableDiscordPhrase".into(),
                    timestamp: "2026-11-25T12:00:00.000Z".into(),
                    ..Default::default()
                });
            }
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (row_rect, _) = rt
            .presented("dc-msg-row-msg-copy-test")
            .expect("message row presented");

        // Locate glyphs rendered inside the bottom half (message body) of the row.
        let body_y_min = row_rect[1] + row_rect[3] * 0.45;
        let mut glyphs: Vec<(f32, f32)> = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == KIND_GLYPH)
            .map(|i| (i.rect[0] + i.rect[2] * 0.5, i.rect[1] + i.rect[3] * 0.5))
            .filter(|&(x, y)| {
                x >= row_rect[0] + super::LINE_PAD_X + super::MSG_AVATAR + super::MSG_GAP
                    && x <= row_rect[0] + row_rect[2]
                    && y >= body_y_min
                    && y <= row_rect[1] + row_rect[3]
            })
            .collect();
        glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(
            glyphs.len() >= 6,
            "expected rendered glyphs for selectable message body, found {}",
            glyphs.len()
        );
        let first = glyphs[0];
        let last = *glyphs.last().unwrap();

        rt.pointer_move(first.0 - 4.0, first.1);
        rt.pointer_down(first.0 - 4.0, first.1);
        rt.frame(2.0 / 60.0);
        rt.pointer_move(last.0 + 6.0, last.1);
        rt.frame(3.0 / 60.0);
        rt.pointer_up(last.0 + 6.0, last.1);
        rt.frame(4.0 / 60.0);

        assert!(
            rt.selected_text()
                .as_deref()
                .is_some_and(|t| t.contains("SelectableDiscordPhrase")),
            "expected drag across Discord message to highlight text, got {:?}",
            rt.selected_text()
        );

        rt.key(KeyEvent {
            key: Key::Command('c'),
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        });
        rt.frame(5.0 / 60.0);

        let copied = clipboard.text().unwrap_or_default();
        assert!(
            copied.contains("SelectableDiscordPhrase"),
            "expected Ctrl+C after dragging across Discord message to copy text, got {copied:?}"
        );
    }

    #[test]
    fn discord_lightbox_actions_stay_inside_modal_and_do_not_close_viewer() {
        let mut s = AppState::default();
        s.room = crate::state::Room::Discord;
        s.discord.status.signed_in = true;
        s.discord.loaded = true;
        s.discord.chat.links.lightbox_slides = vec![crate::discord_chat_state::LightboxSlide {
            src: "https://cdn.discordapp.com/attachments/1/2/photo.png".into(),
            original_url: "https://cdn.discordapp.com/attachments/1/2/photo.png".into(),
            alt: "Photo".into(),
            caption: String::new(),
        }];
        s.discord.chat.links.lightbox.open(0);

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1440.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.state.install_waker(std::sync::Arc::new(|| {}));
        if let Some(cache) = rt.state.image_cache.as_ref() {
            let mut png = std::io::Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(16, 16, image::Rgba([60, 120, 200, 255]))
                .write_to(&mut png, image::ImageFormat::Png)
                .expect("png");
            let img = cache.load_capped(png.into_inner(), 16.0, 1.0);
            img.wait().expect("decode");
            let url = "https://cdn.discordapp.com/attachments/1/2/photo.png";
            let bucket = crate::image_cache::bucket_dim(1400.0);
            let key = format!(
                "rem:{}@{bucket:.0}",
                exo_rpc::remote_art::canonical_cache_key(url)
            );
            rt.state.images.borrow_mut().insert(
                key,
                Some(img),
                crate::image_cache::CacheRoom::Discord,
                bucket,
                1.0,
            );
        }
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (frame_rect, _) = rt
            .presented("dc-lightbox-frame")
            .expect("dc-lightbox-frame");
        assert!(
            (frame_rect[1] - exo_kit::TOP_BAR_H).abs() <= 1.0,
            "lightbox frame should sit below titlebar, got {frame_rect:?}"
        );
        assert!(
            frame_rect[0].abs() <= 1.0,
            "lightbox frame should start at left=0, got {frame_rect:?}"
        );

        for btn in ["dc-lb-copy", "dc-lb-save", "dc-lb-open"] {
            let (bx, by) = rt.find(btn).unwrap_or_else(|| panic!("missing {btn}"));
            rt.pointer_move(bx, by);
            rt.pointer_down(bx, by);
            rt.pointer_up(bx, by);
            rt.frame(2.0 / 60.0);
            assert!(
                rt.state.discord.chat.links.lightbox.is_open(),
                "clicking {btn} closed the Discord photo viewer"
            );
        }
    }

    #[test]
    fn disabled_component_link_does_not_fire_and_emoji_button_has_readable_label() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1440.0, 900.0),
            Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
            if let Some(list) = s.discord.chat.messages_by_channel.get_mut("ch-general") {
                list.push(DiscordMessage {
                    id: "msg-comp-test".into(),
                    channel_id: "ch-general".into(),
                    author: DiscordUser {
                        id: "u-bot".into(),
                        username: "lobbybot".into(),
                        global_name: Some("Lobby Bot".into()),
                        ..Default::default()
                    },
                    content: "Lobby actions".into(),
                    timestamp: "2026-11-25T15:30:00.000Z".into(),
                    components: vec![exo_rpc::DiscordAppComponent {
                        kind: 1,
                        components: vec![
                            exo_rpc::DiscordAppComponent {
                                kind: 2,
                                style: Some(5),
                                label: Some("Disabled link".into()),
                                url: Some("https://example.com/blocked".into()),
                                disabled: true,
                                ..Default::default()
                            },
                            exo_rpc::DiscordAppComponent {
                                kind: 2,
                                style: Some(2),
                                custom_id: Some("fire-btn".into()),
                                emoji: Some(exo_rpc::DiscordReactionEmoji {
                                    id: None,
                                    name: Some("🔥".into()),
                                    animated: false,
                                }),
                                ..Default::default()
                            },
                        ],
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            }
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (lx, ly) = rt
            .find("dc-comp-btn-msg-comp-test-0")
            .expect("disabled link button");
        rt.pointer_move(lx, ly);
        rt.pointer_down(lx, ly);
        rt.pointer_up(lx, ly);
        rt.frame(2.0 / 60.0);
        assert!(
            rt.take_url_requests().is_empty(),
            "disabled component link should not fire"
        );

        let emoji_btn = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dc-comp-btn-msg-comp-test-1"))
            .expect("emoji-only component button");
        assert_eq!(emoji_btn.label.as_deref(), Some("Fire"));

        let ts_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dc-msg-ts-msg-comp-test"))
            .expect("message timestamp element");
        let ts_label = ts_el.label.as_deref().unwrap_or("");
        assert!(
            ts_label.contains("2026"),
            "timestamp label should include full local date-time, got {ts_label:?}"
        );
    }

    #[test]
    fn the_composer_tools_open_one_picker_and_the_apps_slot_enters_slash() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1440.0, 900.0),
            Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.switch_room(Room::Discord);
            s.status = crate::state::HostStatus::Connected;
            s.open_discord_guild("g-exo");
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let keys: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).collect();
        for key in [
            "dc-composer-gif",
            "dc-composer-sticker",
            "dc-composer-emoji",
            "dc-composer-apps",
        ] {
            assert!(
                keys.iter().any(|k| k == key),
                "{key} belongs in the composer"
            );
        }
        assert!(
            !keys.iter().any(|k| k == "dc-composer-gift"),
            "Exo has no gifts"
        );

        let xs: Vec<f32> = [
            "dc-composer-gif",
            "dc-composer-sticker",
            "dc-composer-emoji",
            "dc-composer-apps",
            "dc-composer-send",
        ]
        .iter()
        .map(|k| {
            rt.presented(k)
                .unwrap_or_else(|| panic!("{k} in the composer"))
                .0[0]
        })
        .collect();
        let pitches: Vec<f32> = xs.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(
            pitches.iter().all(|p| (*p - pitches[0]).abs() <= 1.0)
                && (pitches[0] - 40.0).abs() <= 1.0,
            "the tools share one 40 px pitch, got {pitches:?}"
        );
        assert!(
            pitches[0] > 0.0,
            "the pickers run left to right and Send is the last control, got {xs:?}"
        );

        for (key, tab) in [
            (
                "dc-composer-gif",
                crate::discord_chat_state::ExpressionTab::Gif,
            ),
            (
                "dc-composer-sticker",
                crate::discord_chat_state::ExpressionTab::Sticker,
            ),
            (
                "dc-composer-emoji",
                crate::discord_chat_state::ExpressionTab::Emoji,
            ),
        ] {
            rt.update(|s, _| s.discord.chat.picker.open_for_composer = false);
            rt.frame(2.0 / 60.0);
            let (x, y) = rt.find(key).expect(key);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(3.0 / 60.0);
            rt.settle_all();
            assert_eq!(rt.state.discord.chat.picker.tab, tab, "{key} opens {tab:?}");
            let picker_keys: Vec<String> =
                rt.elements().into_iter().filter_map(|e| e.key).collect();
            for tab_key in ["dc-exp-gif", "dc-exp-sticker", "dc-exp-emoji"] {
                assert!(
                    picker_keys.iter().any(|k| k == tab_key),
                    "one picker carries the {tab_key} tab"
                );
            }
        }

        rt.update(|s, _| s.discord.chat.picker.open_for_composer = false);
        rt.frame(2.0 / 60.0);
        let (x, y) = rt.find("dc-composer-apps").expect("apps slot");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(3.0 / 60.0);
        rt.settle_all();
        assert_eq!(
            rt.state.discord.chat.composer.text, "/",
            "the apps slot starts a slash command in the composer"
        );
    }

    #[test]
    fn chat_menus_focus_in_and_dismiss_on_escape_and_more_opens_context_menu() {
        let mut rt = Runtime::new(
            AppState::default(),
            shell::view,
            (1440.0, 900.0),
            Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
            if let Some(list) = s.discord.chat.messages_by_channel.get_mut("ch-general") {
                list.push(DiscordMessage {
                    id: "msg-menu-test".into(),
                    channel_id: "ch-general".into(),
                    author: DiscordUser {
                        id: "u-bot".into(),
                        username: "lobbybot".into(),
                        global_name: Some("Lobby Bot".into()),
                        ..Default::default()
                    },
                    content: "Pick a map".into(),
                    timestamp: "2026-11-25T16:00:00.000Z".into(),
                    components: vec![exo_rpc::DiscordAppComponent {
                        kind: 1,
                        components: vec![exo_rpc::DiscordAppComponent {
                            kind: 3,
                            custom_id: Some("map-select".into()),
                            placeholder: Some("Choose map".into()),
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
                                    ..Default::default()
                                },
                            ],
                            ..Default::default()
                        }],
                        ..Default::default()
                    }],
                    ..Default::default()
                });
            }
        });
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (px, py) = rt.find("dc-composer-plus").expect("plus trigger");
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        for i in 2..=62 {
            rt.frame(i as f64 / 60.0);
        }
        assert!(rt.state.discord.chat.plus_menu_open);
        let (_, plus_opacity) = rt.presented("dc-plus-menu").expect("plus menu presented");
        assert_eq!(plus_opacity, 1.0, "plus menu must settle fully opaque");
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("dc-pm-drop-hint") && e.focused),
            "plus menu should focus its first item"
        );
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(63.0 / 60.0);
        assert!(!rt.state.discord.chat.plus_menu_open);

        let (sx, sy) = rt
            .find("dc-comp-sel-msg-menu-test:0")
            .expect("component select trigger");
        rt.pointer_move(sx, sy);
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        for i in 64..=124 {
            rt.frame(i as f64 / 60.0);
        }
        assert_eq!(
            rt.state.discord.chat.apps.open_select_id.as_deref(),
            Some("msg-menu-test:0")
        );
        let (_, select_opacity) = rt
            .presented("dc-comp-smenu-msg-menu-test:0")
            .expect("component select menu presented");
        assert_eq!(
            select_opacity, 1.0,
            "component select menu must settle fully opaque"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("dc-comp-sopt-msg-menu-test:0-0") && e.focused),
            "component select menu should focus its first option"
        );
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(125.0 / 60.0);
        assert!(rt.state.discord.chat.apps.open_select_id.is_none());

        let (mx, my) = rt
            .find("dc-msg-more-msg-menu-test")
            .expect("message more button");
        rt.pointer_move(mx, my);
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(126.0 / 60.0);
        assert!(
            rt.state.context_menu.is_some(),
            "message more button should open the message context menu"
        );
    }

    #[test]
    fn inline_gif_plays_only_on_hover_ignores_clicks_and_respects_focus_player_cap_and_retry() {
        use super::{DiscordAttachment, DiscordEmbed, timeline_and_composer};
        use crate::discord_chat_state::{MAX_INLINE_GIF_PLAYERS, compile_lottie_static_shape};
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::state::Room;
        use exo_rpc::{DiscordEmbedMedia, DiscordStickerItem, DiscordUser};
        use std::sync::Arc;

        let mut s = AppState::default();
        s.room = Room::Discord;
        s.chrome.window_focused = true;
        s.settings.reduce_motion = true;
        s.image_cache = Some(rune::ImageCache::new(Arc::new(|| {})));
        s.discord.active_dm_id = Some("dm-gif".into());

        let poster_url = "https://images-ext-1.discordapp.net/external/abc/https/media.tenor.com/x8v1oNUOmg4AAAAe/wave.png?format=webp";
        let video_url = "https://media.tenor.com/x8v1oNUOmg4AAAPo/wave.mp4";
        let att_gif_url = "https://media.discordapp.net/attachments/1/2/party.gif";
        let att_poster_url = "https://media.discordapp.net/attachments/1/2/party.gif?format=webp";
        let msg = DiscordMessage {
            id: "msg-gif-1".into(),
            channel_id: "dm-gif".into(),
            author: DiscordUser {
                id: "42".into(),
                username: "erix".into(),
                global_name: Some("Erix".into()),
                avatar: Some("a_1234abcd".into()),
                bot: false,
            },
            content: "hi <a:party:555111>".into(),
            embeds: vec![DiscordEmbed {
                kind: Some("gifv".into()),
                url: Some("https://tenor.com/view/wave-1".into()),
                video: Some(DiscordEmbedMedia {
                    url: Some(video_url.into()),
                    proxy_url: None,
                    width: Some(320),
                    height: Some(200),
                }),
                thumbnail: Some(DiscordEmbedMedia {
                    url: Some("https://media.tenor.com/x8v1oNUOmg4AAAAe/wave.png".into()),
                    proxy_url: Some("https://images-ext-1.discordapp.net/external/abc/https/media.tenor.com/x8v1oNUOmg4AAAAe/wave.png".into()),
                    width: Some(320),
                    height: Some(200),
                }),
                ..Default::default()
            }],
            attachments: vec![DiscordAttachment {
                id: "att-gif-1".into(),
                filename: "party.gif".into(),
                url: att_gif_url.into(),
                proxy_url: Some(att_gif_url.into()),
                content_type: Some("image/gif".into()),
                width: Some(240),
                height: Some(180),
                ..Default::default()
            }],
            sticker_items: vec![DiscordStickerItem {
                id: "st-lottie-1".into(),
                name: "Wave".into(),
                format_type: 3,
            }],
            ..Default::default()
        };
        let lottie_json = r#"{"w":100,"h":100,"ip":0,"op":60,"layers":[{"ty":4,"ip":0,"op":60,"ks":{"o":{"a":0,"k":100},"p":{"a":0,"k":[50,50]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"el","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[60,60]}},{"ty":"fl","c":{"a":0,"k":[0.2,0.7,0.9,1]},"o":{"a":0,"k":100}}]}]}"#;
        assert!(compile_lottie_static_shape(lottie_json).is_some());
        s.discord
            .chat
            .picker
            .sticker_lottie_json
            .insert("st-lottie-1".into(), Some(lottie_json.into()));
        s.discord
            .chat
            .messages_by_channel
            .insert("dm-gif".into(), vec![msg]);

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                timeline_and_composer(
                    st,
                    "dm-gif",
                    "Message".into(),
                    "Welcome".into(),
                    "Sub".into(),
                    true,
                    1.0,
                )
            },
            (900.0, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.find("dc-gif-badge-emb:msg-gif-1:0").is_some(),
            "reduce motion should show the GIF badge on gifv still"
        );
        assert!(
            rt.find("dc-gif-badge-att:att-gif-1").is_some(),
            "reduce motion should show the GIF badge on .gif attachment still"
        );
        assert!(!rt.state.discord_gif_should_play());

        let (gx, gy) = rt
            .find("dc-gif-tile-emb:msg-gif-1:0")
            .expect("gifv tile mounted");
        rt.pointer_move(gx, gy);
        rt.frame(2.0 / 60.0);
        assert!(
            !rt.state.discord_gif_should_play_msg("msg-gif-1"),
            "reduce motion keeps GIFs still even while hovered"
        );

        rt.update(|st, _| st.settings.reduce_motion = false);
        rt.frame(2.5 / 60.0);
        assert!(
            rt.state.discord_gif_should_play_msg("msg-gif-1"),
            "hovering a message starts its GIF"
        );

        rt.pointer_move(-10.0, -10.0);
        rt.frame(3.0 / 60.0);
        assert!(
            !rt.state.discord_gif_should_play_msg("msg-gif-1"),
            "leaving the message stops its GIF on the first frame"
        );

        rt.pointer_move(gx, gy);
        rt.pointer_down(gx, gy);
        rt.pointer_up(gx, gy);
        rt.frame(3.2 / 60.0);
        assert!(
            rt.state.discord_gif_should_play_msg("msg-gif-1"),
            "a click never toggles GIF playback"
        );
        assert!(
            !rt.state.discord.chat.links.lightbox_slides.is_empty(),
            "clicking a GIF opens the media viewer"
        );
        rt.update(|st, _| st.close_discord_lightbox());
        rt.pointer_move(-10.0, -10.0);
        rt.frame(3.4 / 60.0);
        assert!(
            !rt.state.discord_gif_should_play_msg("msg-gif-1"),
            "a click must not leave playback running"
        );

        rt.update(|st, _| st.set_window_focused(false));
        rt.frame(3.6 / 60.0);
        assert!(
            !rt.state.discord_gif_should_play(),
            "unfocusing the window must pause inline GIF playback"
        );

        rt.update(|st, _| {
            st.set_window_focused(true);
            st.settings.reduce_motion = false;
            for i in 0..6 {
                let u = format!("https://media.tenor.com/id{i}AAAPo/clip.mp4");
                let _ = st.acquire_discord_gif_player(&format!("k-{i}"), &format!("m-{i}"), &u);
            }
        });
        assert!(
            rt.state.discord.chat.gif_pool.borrow().players.len() <= MAX_INLINE_GIF_PLAYERS,
            "inline GIF player pool must enforce bounded cap"
        );

        rt.update(|st, _| st.set_window_focused(false));
        rt.frame(3.5 / 60.0);
        assert!(
            rt.state.discord.chat.gif_pool.borrow().players.is_empty(),
            "blurring the window must drop all active inline GIF players"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "paused GIFs when unfocused must schedule zero wake deadlines"
        );

        rt.update(|st, _| {
            st.set_window_focused(true);
            let dim = bucket_dim(320.0);
            let k1 = format!(
                "rem:{}@{dim:.0}",
                exo_rpc::remote_art::canonical_cache_key(poster_url)
            );
            let k2 = format!(
                "rem:{}@{dim:.0}",
                exo_rpc::remote_art::canonical_cache_key(att_poster_url)
            );
            let k3 = format!(
                "rem:{}@{dim:.0}",
                exo_rpc::remote_art::canonical_cache_key(att_gif_url)
            );
            st.images
                .borrow_mut()
                .insert(k1, None, CacheRoom::Discord, dim, 1.0);
            st.images
                .borrow_mut()
                .insert(k2, None, CacheRoom::Discord, dim, 1.0);
            st.images
                .borrow_mut()
                .insert(k3, None, CacheRoom::Discord, dim, 1.0);
            st.discord.chat.gif_state_rev = st.discord.chat.gif_state_rev.saturating_add(1);
        });
        rt.frame(4.0 / 60.0);
        let (rx, ry) = rt
            .find("dc-gif-retry-att:att-gif-1")
            .expect("failed GIF must render retry control");
        let rev_before = rt.state.discord.chat.gif_state_rev;
        rt.pointer_move(rx, ry);
        rt.pointer_down(rx, ry);
        rt.pointer_up(rx, ry);
        rt.frame(5.0 / 60.0);
        assert!(
            rt.state.discord.chat.gif_state_rev > rev_before,
            "pressing Retry must trigger reload and bump gif_state_rev"
        );
    }

    #[test]
    fn channel_header_long_multiline_topic_never_overlaps_message_list_and_expands_on_press() {
        {
            let layout = "rail";
            let mut s = AppState::with_demo_games();
            s.switch_room(Room::Discord);
            s.open_discord_guild("g-exo");
            s.open_discord_channel("ch-general");
            let long_topic = "Line one of a very long Discord server channel topic that would wrap across multiple lines in narrow or classic layouts\nLine two with additional rules, links, and schedules that must never draw over the first message in the timeline";
            if let Some(chs) = s.discord.channels_by_guild.get_mut("g-exo")
                && let Some(ch) = chs.channels.iter_mut().find(|c| c.id == "ch-general")
            {
                ch.topic = Some(long_topic.into());
            }
            let msgs: Vec<DiscordMessage> = (0..18)
                .map(|i| DiscordMessage {
                    id: format!("msg-topic-{i}"),
                    channel_id: "ch-general".into(),
                    author: DiscordUser {
                        id: "u-top".into(),
                        username: "ada".into(),
                        global_name: Some("Ada".into()),
                        ..Default::default()
                    },
                    content: format!("Visible timeline message number {i} at the top of the list"),
                    timestamp: format!("2026-11-28T10:{i:02}:00.000Z"),
                    ..Default::default()
                })
                .collect();
            s.discord
                .chat
                .messages_by_channel
                .insert("ch-general".into(), msgs);

            let mut rt = Runtime::new(s, shell::view, (1280.0, 800.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.settle_all();
            rt.frame(1.0 / 60.0);

            let (hdr, _) = rt
                .presented("dc-channel-header")
                .expect("dc-channel-header presented");
            let (topic_btn, _) = rt
                .presented("dc-channel-topic")
                .expect("dc-channel-topic presented");
            let (tl, _) = rt
                .presented("dc-timeline-ch-general")
                .expect("dc-timeline-ch-general presented");

            let hdr_bottom = hdr[1] + hdr[3];
            assert!(
                hdr_bottom <= tl[1] + 0.5,
                "{layout} collapsed: header bottom ({hdr_bottom}) must not intersect timeline top ({})",
                tl[1]
            );
            assert!(
                topic_btn[3] <= 30.0,
                "{layout} collapsed: topic button must clamp to one line, got height {}",
                topic_btn[3]
            );
            assert!(
                topic_btn[1] + topic_btn[3] <= hdr_bottom + 0.5,
                "{layout} collapsed: topic rect must stay inside header bounds"
            );
            for i in 0..18 {
                if let Some((mr, _)) = rt.presented(&format!("dc-msg-row-msg-topic-{i}")) {
                    let visible_top = mr[1].max(tl[1]);
                    let visible_bottom = (mr[1] + mr[3]).min(tl[1] + tl[3]);
                    let intersects = visible_bottom > visible_top
                        && hdr[0] < mr[0] + mr[2]
                        && hdr[0] + hdr[2] > mr[0]
                        && hdr[1] < visible_bottom
                        && hdr_bottom > visible_top + 0.5;
                    assert!(
                        !intersects,
                        "{layout} collapsed: header {hdr:?} must not intersect message row {i} {mr:?}"
                    );
                }
            }

            let (tx, ty) = rt.find("dc-channel-topic").expect("topic button hit");
            rt.pointer_move(tx, ty);
            rt.pointer_down(tx, ty);
            rt.pointer_up(tx, ty);
            rt.frame(2.0 / 60.0);
            rt.settle_all();
            rt.frame(3.0 / 60.0);

            assert!(
                rt.presented("dc-channel-topic-expanded").is_some(),
                "{layout}: pressing topic must expand full topic view"
            );
            let (hdr_exp, _) = rt
                .presented("dc-channel-header")
                .expect("expanded header presented");
            let (tl_exp, _) = rt
                .presented("dc-timeline-ch-general")
                .expect("timeline after expand");
            assert!(
                hdr_exp[3] > hdr[3] + 10.0,
                "{layout}: expanded header must reserve vertical height ({} -> {})",
                hdr[3],
                hdr_exp[3]
            );
            assert!(
                hdr_exp[1] + hdr_exp[3] <= tl_exp[1] + 0.5,
                "{layout} expanded: header bottom ({}) must not intersect timeline top ({})",
                hdr_exp[1] + hdr_exp[3],
                tl_exp[1]
            );

            let (cx, cy) = rt
                .find("dc-channel-topic-close")
                .expect("collapse topic button");
            rt.pointer_move(cx, cy);
            rt.pointer_down(cx, cy);
            rt.pointer_up(cx, cy);
            rt.frame(4.0 / 60.0);
            rt.settle_all();
            rt.frame(5.0 / 60.0);
            assert!(rt.presented("dc-channel-topic-expanded").is_none());
        }
    }

    #[test]
    fn paused_and_offscreen_discord_gifs_drop_players_and_schedule_zero_wakes() {
        use super::{DiscordEmbed, timeline_and_composer};
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::state::Room;
        use exo_rpc::{DiscordEmbedMedia, DiscordUser};
        use std::sync::Arc;

        let mut s = AppState::default();
        s.room = Room::Discord;
        s.chrome.window_focused = true;
        s.settings.reduce_motion = true;
        let cache = rune::ImageCache::new(Arc::new(|| {}));
        let mut animated_gif = Vec::new();
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut animated_gif);
            let f0 = image::Frame::from_parts(
                image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(100, 1),
            );
            let f1 = image::Frame::from_parts(
                image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 255, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(100, 1),
            );
            enc.encode_frames([f0, f1]).expect("encode 2-frame gif");
        }
        let gif_img = cache.load(animated_gif);
        let _ = gif_img.wait();
        let plain_gif_url = "https://media.tenor.com/rawclip/animated.gif";
        let dim = bucket_dim(320.0);
        s.images.borrow_mut().insert(
            format!(
                "rem:{}@{dim:.0}",
                exo_rpc::remote_art::canonical_cache_key(plain_gif_url)
            ),
            Some(gif_img),
            CacheRoom::Discord,
            dim,
            1.0,
        );
        s.image_cache = Some(cache);
        s.discord.active_dm_id = Some("dm-idle".into());

        let msg_gif = DiscordMessage {
            id: "msg-gif-0".into(),
            channel_id: "dm-idle".into(),
            author: DiscordUser {
                id: "1".into(),
                username: "ada".into(),
                ..Default::default()
            },
            content: "paused gif".into(),
            embeds: vec![DiscordEmbed {
                kind: Some("image".into()),
                url: Some(plain_gif_url.into()),
                thumbnail: Some(DiscordEmbedMedia {
                    url: Some(plain_gif_url.into()),
                    proxy_url: None,
                    width: Some(160),
                    height: Some(120),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut list = vec![msg_gif];
        for i in 1..25 {
            list.push(DiscordMessage {
                id: format!("msg-plain-{i}"),
                channel_id: "dm-idle".into(),
                author: DiscordUser {
                    id: "1".into(),
                    username: "ada".into(),
                    ..Default::default()
                },
                content: format!("filler {i}"),
                ..Default::default()
            });
        }
        s.discord
            .chat
            .messages_by_channel
            .insert("dm-idle".into(), list);

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                timeline_and_composer(
                    st,
                    "dm-idle",
                    "Message".into(),
                    "Welcome".into(),
                    "Sub".into(),
                    true,
                    1.0,
                )
            },
            (900.0, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(|st: &mut AppState, now: f64, tx: &mut rune::Tx| st.tick_art(now, tx));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(
            rt.state.discord.chat.gif_pool.borrow().is_empty(),
            "paused GIF under reduce motion must hold zero players"
        );
        assert!(
            rt.wake_deadline().is_none(),
            "paused animated GIF must freeze to frame 0 with zero wakes, got {:?}",
            rt.wake_deadline()
        );

        rt.update(|st, _| {
            let _ = st.acquire_discord_gif_player(
                "emb:msg-gif-0:0",
                "msg-gif-0",
                "https://media.tenor.com/abcAAAPo/clip.mp4",
            );
            assert_eq!(st.discord.chat.gif_pool.borrow().players.len(), 1);
            st.prune_offscreen_discord_gif_players("dm-idle", 10..25);
        });
        assert!(
            rt.state.discord.chat.gif_pool.borrow().players.is_empty(),
            "scrolling a GIF message outside visible rows must immediately drop its player"
        );
        rt.frame(2.0 / 60.0);
        assert!(
            rt.wake_deadline().is_none(),
            "after off-screen GIF pruning, runtime must settle to zero wake deadlines"
        );
    }

    #[test]
    fn discord_compact_mode_toggles_layout_heights_and_keeps_scroll_anchor() {
        use super::timeline_and_composer;
        use crate::state::Room;
        use exo_rpc::{DiscordEmbed, DiscordReaction, DiscordReactionEmoji, DiscordUser};

        let mut s = AppState::with_demo_games();
        s.room = Room::Discord;
        s.settings.reduce_motion = true;
        s.discord.active_guild_id = Some("g-exo".into());
        s.discord.active_channel_id = Some("ch-compact".into());
        s.discord.active_dm_id = None;

        let mut msgs = Vec::new();
        for i in 0..40usize {
            let grouped = i % 3 == 1;
            let author_idx = if grouped { (i - 1) / 3 } else { i / 3 };
            let (uid, uname, gname) = match author_idx % 3 {
                0 => ("200001", "ada", "Ada"),
                1 => ("200002", "kai", "Kai"),
                _ => ("200003", "mina", "Mina"),
            };
            let mins = i % 59;
            let mut m = DiscordMessage {
                id: format!("m-{i:02}"),
                channel_id: "ch-compact".into(),
                author: DiscordUser {
                    id: uid.into(),
                    username: uname.into(),
                    global_name: Some(gname.into()),
                    avatar: None,
                    bot: false,
                },
                content: format!("Message number {i} checking default vs compact spacing"),
                timestamp: format!("2026-04-02T15:{mins:02}:00Z"),
                ..Default::default()
            };
            if i == 20 {
                m.referenced_message = Some(Box::new(DiscordMessage {
                    id: "m-19".into(),
                    channel_id: "ch-compact".into(),
                    content: "Earlier line".into(),
                    author: DiscordUser {
                        id: "200001".into(),
                        username: "ada".into(),
                        global_name: Some("Ada".into()),
                        avatar: None,
                        bot: false,
                    },
                    ..Default::default()
                }));
                m.reactions.push(DiscordReaction {
                    emoji: DiscordReactionEmoji {
                        id: None,
                        name: Some("🔥".into()),
                        animated: false,
                    },
                    count: 3,
                    me: true,
                    ..Default::default()
                });
                m.embeds.push(DiscordEmbed {
                    title: Some("Patch notes".into()),
                    description: Some("Compact mode update".into()),
                    ..Default::default()
                });
            }
            msgs.push(m);
        }
        s.discord
            .chat
            .messages_by_channel
            .insert("ch-compact".into(), msgs);

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                rune::col().w_full().h_full().child(timeline_and_composer(
                    st,
                    "ch-compact",
                    "Message #compact".into(),
                    "Welcome".into(),
                    "Sub".into(),
                    true,
                    1.0,
                ))
            },
            (920.0, 620.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let (vp_rect, _) = rt.presented("dc-timeline-ch-compact").expect("timeline");
        let check_no_overlap_or_gap = |rt: &rune::Runtime<AppState>, label: &str| {
            let mut rows: Vec<(usize, [f32; 4])> = (0..40usize)
                .filter_map(|i| rt.presented(&format!("m-{i:02}")).map(|(r, _)| (i, r)))
                .collect();
            assert!(!rows.is_empty(), "{label}: must present rows");
            rows.sort_by_key(|(i, _)| *i);
            for w in rows.windows(2) {
                let (i0, r0) = w[0];
                let (i1, r1) = w[1];
                if i1 == i0 + 1 {
                    let gap = r1[1] - (r0[1] + r0[3]);
                    assert!(
                        gap >= -0.75,
                        "{label}: row m-{i0:02} ({r0:?}) overlaps m-{i1:02} ({r1:?})"
                    );
                    assert!(
                        gap <= 24.0,
                        "{label}: unexpected gap {gap} between m-{i0:02} and m-{i1:02}"
                    );
                }
            }
            rows
        };

        let def_bottom_rows = check_no_overlap_or_gap(&rt, "default-bottom");
        let sample_ungrouped = def_bottom_rows
            .iter()
            .find(|(i, _)| i % 3 == 0 && *i != 20 && *i != 0)
            .copied()
            .expect("ungrouped message mounted");
        assert!(
            rt.presented(&format!("dc-msg-avatar-m-{:02}", sample_ungrouped.0))
                .is_some(),
            "Default mode must render avatar for ungrouped message"
        );
        let default_ungrouped_h = sample_ungrouped.1[3];

        let mut t = 2.0 / 60.0;
        for _ in 0..8 {
            rt.wheel_xy(460.0, 260.0, 0.0, 240.0);
            rt.frame(t);
            t += 1.0 / 60.0;
        }
        rt.settle_all();
        rt.frame(t);
        t += 1.0 / 60.0;

        let def_mid_rows = check_no_overlap_or_gap(&rt, "default-mid");
        let anchor = def_mid_rows
            .iter()
            .find(|(_, r)| r[1] >= vp_rect[1] && r[1] + r[3] <= vp_rect[1] + vp_rect[3])
            .copied()
            .expect("anchored visible row in mid-scroll");
        assert!(anchor.0 < 35, "must be scrolled away from bottom");

        rt.update(|st, _| {
            st.save_discord_user_settings(serde_json::json!({ "messageDisplayCompact": true }));
        });
        for _ in 0..4 {
            rt.frame(t);
            t += 1.0 / 60.0;
            rt.settle_all();
        }

        let compact_rows = check_no_overlap_or_gap(&rt, "compact-mid");
        for i in 0..40usize {
            assert!(
                rt.presented(&format!("dc-msg-avatar-m-{i:02}")).is_none(),
                "Compact mode must not render avatar dc-msg-avatar-m-{i:02}"
            );
        }
        let compact_ungrouped = compact_rows
            .iter()
            .find(|(i, _)| i % 3 == 0 && *i != 20 && *i != 0)
            .copied()
            .expect("compact ungrouped message mounted");
        assert!(
            rt.presented(&format!("dc-msg-author-m-{:02}", compact_ungrouped.0))
                .is_some()
        );
        assert!(
            rt.presented(&format!("dc-msg-ts-m-{:02}", compact_ungrouped.0))
                .is_some()
        );
        assert!(
            rt.presented(&format!("dc-msg-body-m-{:02}", compact_ungrouped.0))
                .is_some()
        );
        assert!(
            compact_ungrouped.1[3] < default_ungrouped_h,
            "Compact ungrouped height ({}) must be smaller than Default ({default_ungrouped_h})",
            compact_ungrouped.1[3]
        );
        let anchor_after = compact_rows.iter().find(|(i, _)| *i == anchor.0);
        assert!(
            anchor_after
                .is_some_and(|(_, r)| r[1] + r[3] >= vp_rect[1] - 40.0
                    && r[1] <= vp_rect[1] + vp_rect[3] + 40.0),
            "scroll anchor m-{:02} must remain in viewport after switching to Compact (got {anchor_after:?}, vp={vp_rect:?})",
            anchor.0
        );

        rt.update(|st, _| {
            st.save_discord_user_settings(serde_json::json!({ "messageDisplayCompact": false }));
        });
        for _ in 0..4 {
            rt.frame(t);
            t += 1.0 / 60.0;
            rt.settle_all();
        }
        let restored_rows = check_no_overlap_or_gap(&rt, "restored-default");
        let restored_ungrouped = restored_rows
            .iter()
            .find(|(i, _)| i % 3 == 0 && *i != 20)
            .copied()
            .expect("restored ungrouped message mounted");
        assert!(
            rt.presented(&format!("dc-msg-avatar-m-{:02}", restored_ungrouped.0))
                .is_some(),
            "Avatar must return after switching back to Default"
        );
        assert!(
            restored_rows.iter().any(|(i, r)| *i == anchor.0
                && r[1] + r[3] >= vp_rect[1] - 40.0
                && r[1] <= vp_rect[1] + vp_rect[3] + 40.0),
            "scroll anchor m-{:02} must remain in viewport after switching back to Default",
            anchor.0
        );
    }

    #[test]
    fn discord_chat_display_settings_affect_rendered_messages() {
        use super::{DiscordAttachment, DiscordEmbed, timeline_and_composer};
        use crate::state::Room;
        use exo_rpc::{DiscordEmbedMedia, DiscordReaction, DiscordReactionEmoji, DiscordUser};

        let mut s = AppState::with_demo_games();
        s.room = Room::Discord;
        s.settings.reduce_motion = true;
        s.discord.active_guild_id = Some("g-exo".into());
        s.discord.active_channel_id = Some("ch-opts".into());
        s.discord.active_dm_id = None;
        s.discord
            .chat
            .links
            .guild_colors
            .entry("g-exo".into())
            .or_default()
            .insert("200001".into(), "#55cc88".into());

        let msg_1 = DiscordMessage {
            id: "msg-opt".into(),
            channel_id: "ch-opts".into(),
            author: DiscordUser {
                id: "200001".into(),
                username: "ada".into(),
                global_name: Some("Ada".into()),
                avatar: None,
                bot: false,
            },
            content: "Check this out".into(),
            timestamp: "2026-04-02T15:05:00Z".into(),
            embeds: vec![
                DiscordEmbed {
                    title: Some("Rich Preview Title".into()),
                    description: Some("Preview details".into()),
                    ..Default::default()
                },
                DiscordEmbed {
                    kind: Some("image".into()),
                    thumbnail: Some(DiscordEmbedMedia {
                        url: Some("https://cdn.example.com/pic.png".into()),
                        proxy_url: Some("https://cdn.example.com/pic.png".into()),
                        width: Some(300),
                        height: Some(200),
                    }),
                    ..Default::default()
                },
            ],
            attachments: vec![DiscordAttachment {
                id: "att-img-1".into(),
                filename: "shot.png".into(),
                url: "https://cdn.example.com/shot.png".into(),
                content_type: Some("image/png".into()),
                width: Some(320),
                height: Some(180),
                ..Default::default()
            }],
            reactions: vec![DiscordReaction {
                emoji: DiscordReactionEmoji {
                    id: None,
                    name: Some("🔥".into()),
                    animated: false,
                },
                count: 2,
                me: false,
                ..Default::default()
            }],
            ..Default::default()
        };
        let msg_2 = DiscordMessage {
            id: "msg-opt-sp".into(),
            channel_id: "ch-opts".into(),
            author: DiscordUser {
                id: "200002".into(),
                username: "kai".into(),
                global_name: Some("Kai".into()),
                avatar: None,
                bot: false,
            },
            content: "Spoiler attachment".into(),
            timestamp: "2026-04-02T15:06:00Z".into(),
            attachments: vec![DiscordAttachment {
                id: "att-sp-1".into(),
                filename: "SPOILER_secret.png".into(),
                url: "https://cdn.example.com/secret.png".into(),
                content_type: Some("image/png".into()),
                width: Some(320),
                height: Some(180),
                ..Default::default()
            }],
            ..Default::default()
        };
        s.discord
            .chat
            .messages_by_channel
            .insert("ch-opts".into(), vec![msg_1, msg_2]);

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                rune::col().w_full().h_full().child(timeline_and_composer(
                    st,
                    "ch-opts",
                    "Message".into(),
                    "Welcome".into(),
                    "Sub".into(),
                    true,
                    1.0,
                ))
            },
            (920.0, 1200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.a11y_json().contains("Rich Preview Title"));
        assert!(rt.find("dc-att-img-att-img-1").is_some());
        assert!(rt.find("dc-att-sp-att-sp-1").is_some());
        assert!(rt.find("dc-rx-msg-opt-🔥-false").is_some());
        assert!(rt.find("dc-msg-roledot-msg-opt").is_none());

        rt.update(|st, _| {
            st.save_discord_user_settings(serde_json::json!({
                "renderEmbeds": false,
                "inlineAttachmentMedia": false,
                "renderReactions": false,
                "renderSpoilers": "ALWAYS",
                "timestampHourCycle": 2
            }));
            st.set_discord_role_style("dot");
        });
        rt.frame(2.0 / 60.0);
        rt.settle_all();
        rt.frame(3.0 / 60.0);

        let a11y_after = rt.a11y_json();
        assert!(!a11y_after.contains("Rich Preview Title"));
        assert!(rt.find("dc-att-img-att-img-1").is_none());
        assert!(rt.find("dc-att-file-att-img-1").is_some());
        assert!(rt.find("dc-att-sp-att-sp-1").is_none());
        assert!(rt.find("dc-rx-msg-opt-🔥-false").is_none());
        assert!(rt.find("dc-msg-roledot-msg-opt").is_some());
        let expected_24h = rt
            .state
            .discord
            .chat
            .messages_by_channel
            .get("ch-opts")
            .and_then(|v| v.first())
            .and_then(|m| m.sent_at(exo_rpc::local_time::to_local_date))
            .map(|d| d.clock_24h())
            .unwrap();
        assert!(a11y_after.contains(&expected_24h));
    }

    #[test]
    fn clicking_middle_image_or_gif_opens_lightbox_on_pressed_item() {
        use exo_rpc::{DiscordAttachment, DiscordEmbed};
        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-n3");

        let mk_msg = |id: &str,
                      atts: Vec<DiscordAttachment>,
                      embeds: Vec<DiscordEmbed>,
                      content: &str| DiscordMessage {
            id: id.into(),
            channel_id: "ch-n3".into(),
            author: DiscordUser {
                id: "200001".into(),
                username: "ada".into(),
                global_name: Some("Ada".into()),
                ..Default::default()
            },
            content: content.into(),
            timestamp: "2026-04-02T15:00:00Z".into(),
            attachments: atts,
            embeds,
            ..Default::default()
        };

        let msgs = vec![
            mk_msg(
                "m1",
                vec![DiscordAttachment {
                    id: "att-1".into(),
                    filename: "first.png".into(),
                    url: "https://cdn.discordapp.com/attachments/1/1/first.png".into(),
                    content_type: Some("image/png".into()),
                    width: Some(320),
                    height: Some(200),
                    ..Default::default()
                }],
                vec![],
                "",
            ),
            mk_msg(
                "m2",
                vec![DiscordAttachment {
                    id: "att-2".into(),
                    filename: "middle.gif".into(),
                    url: "https://cdn.discordapp.com/attachments/1/2/middle.gif".into(),
                    proxy_url: Some(
                        "https://media.discordapp.net/attachments/1/2/middle.gif?ex=1".into(),
                    ),
                    content_type: Some("image/gif".into()),
                    width: Some(300),
                    height: Some(200),
                    ..Default::default()
                }],
                vec![],
                "",
            ),
            mk_msg(
                "m3",
                vec![],
                vec![DiscordEmbed {
                    kind: Some("gifv".into()),
                    url: Some("https://tenor.com/view/demo-gif-123".into()),
                    thumbnail: Some(exo_rpc::DiscordEmbedMedia {
                        url: Some("https://media.tenor.com/abc/demo.png".into()),
                        proxy_url: Some(
                            "https://images-ext-1.discordapp.net/external/demo.png".into(),
                        ),
                        width: Some(320),
                        height: Some(240),
                    }),
                    ..Default::default()
                }],
                "",
            ),
            mk_msg(
                "m4",
                vec![DiscordAttachment {
                    id: "att-4".into(),
                    filename: "last.png".into(),
                    url: "https://cdn.discordapp.com/attachments/1/4/last.png".into(),
                    content_type: Some("image/png".into()),
                    width: Some(320),
                    height: Some(200),
                    ..Default::default()
                }],
                vec![],
                "",
            ),
        ];
        s.discord
            .chat
            .messages_by_channel
            .insert("ch-n3".into(), msgs);

        s.open_channel_media_lightbox(
            "ch-n3",
            Some("att:att-2"),
            "https://media.discordapp.net/attachments/1/2/middle.gif?ex=1",
            "https://cdn.discordapp.com/attachments/1/2/middle.gif",
            "middle.gif",
            "middle.gif",
        );
        assert_eq!(s.discord.chat.links.lightbox_slides.len(), 4);
        assert_eq!(
            s.discord.chat.links.lightbox.index(),
            Some(1),
            "pressing middle GIF attachment must open index 1, not last slide"
        );

        s.open_channel_media_lightbox(
            "ch-n3",
            Some("emb:m3:0"),
            "https://images-ext-1.discordapp.net/external/demo.png",
            "https://tenor.com/view/demo-gif-123",
            "",
            "",
        );
        assert_eq!(
            s.discord.chat.links.lightbox.index(),
            Some(2),
            "pressing GIF embed must open index 2, not last slide"
        );

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
        assert!(
            rt.a11y_json().contains("3 / 4"),
            "counter must show 3 / 4 even when other slides are unloaded"
        );
    }

    #[test]
    fn photo_viewer_uses_real_size_for_small_images_fits_large_and_keeps_bars_inside() {
        use super::compute_lightbox_image_layout;
        use crate::discord_chat_state::LightboxSlide;
        let (sw, sh, _, spct) = compute_lightbox_image_layout([128, 128], [900.0, 600.0], 1.0, 1.0);
        assert!((sw - 128.0).abs() < 0.5 && (sh - 128.0).abs() < 0.5);
        assert_eq!(spct, 100);

        let (sw2, sh2, _, spct2) =
            compute_lightbox_image_layout([128, 128], [900.0, 600.0], 2.0, 1.0);
        assert!((sw2 - 64.0).abs() < 0.5 && (sh2 - 64.0).abs() < 0.5);
        assert_eq!(spct2, 100);

        let (lw, lh, _, lpct) =
            compute_lightbox_image_layout([2400, 1600], [900.0, 600.0], 1.0, 1.0);
        assert!(lw <= 900.5 && lh <= 600.5);
        assert!((30..100).contains(&lpct));

        let dir = std::env::temp_dir().join(format!("exo-dc-n6-lb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create lb temp dir");

        let small_url = "https://cdn.discordapp.com/attachments/6/1/small.png";
        let large_url = "https://cdn.discordapp.com/attachments/6/2/large.png";
        for (url, w, h) in [(small_url, 128u32, 128u32), (large_url, 1600u32, 1000u32)] {
            let mut buf = Vec::new();
            let img = image::RgbaImage::from_pixel(w, h, image::Rgba([90, 180, 230, 255]));
            let mut cur = std::io::Cursor::new(&mut buf);
            img.write_to(&mut cur, image::ImageFormat::Png)
                .expect("encode png");
            let path = exo_rpc::remote_art::cache_path_for(&dir, url);
            std::fs::write(&path, &buf).expect("write cached png");
        }

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.remote_cache_dir = Some(dir.clone());
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.startup_disk_art.set(true);
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-general");
        s.open_discord_lightbox(
            vec![
                LightboxSlide {
                    src: small_url.into(),
                    original_url: small_url.into(),
                    caption: "small.png".into(),
                    alt: "small.png".into(),
                },
                LightboxSlide {
                    src: large_url.into(),
                    original_url: large_url.into(),
                    caption: "large.png".into(),
                    alt: "large.png".into(),
                },
            ],
            0,
        );

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        for _ in 0..5 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }

        let (card_r, _) = rt.presented("dc-lightbox").expect("lightbox card");
        let (top_r, _) = rt.presented("dc-lightbox-topbar").expect("lightbox topbar");
        let (bot_r, _) = rt
            .presented("dc-lightbox-actions")
            .expect("lightbox actions bar");
        let (img_r, _) = rt.presented("dc-lightbox-image").expect("lightbox image");
        assert!(rt.presented("dc-lightbox-titlebar-scrim").is_some());
        assert!(
            (img_r[2] - 128.0).abs() <= 1.5 && (img_r[3] - 128.0).abs() <= 1.5,
            "128x128 small image must render at 128x128 (never upscaled), got {:?}",
            img_r
        );
        assert!(
            rt.a11y_json().contains("Reset zoom, 100%"),
            "small image at real size must show 100% zoom label"
        );
        assert!(
            top_r[0] >= card_r[0] - 1.0
                && top_r[0] + top_r[2] <= card_r[0] + card_r[2] + 1.0
                && top_r[1] >= card_r[1] - 1.0,
            "top bar must stay inside lightbox card: top={top_r:?} card={card_r:?}"
        );
        assert!(
            bot_r[0] >= card_r[0] - 1.0
                && bot_r[0] + bot_r[2] <= card_r[0] + card_r[2] + 1.0
                && bot_r[1] + bot_r[3] <= card_r[1] + card_r[3] + 1.0,
            "bottom bar must stay inside lightbox card: bot={bot_r:?} card={card_r:?}"
        );

        rt.update(|st, _| {
            st.discord.chat.links.lightbox.next(2);
        });
        for _ in 0..5 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
        let (stage_r, _) = rt.presented("dc-lightbox-stage").expect("lightbox stage");
        let (limg_r, _) = rt
            .presented("dc-lightbox-image")
            .expect("large lightbox image");
        assert!(
            limg_r[2] <= stage_r[2] + 1.0 && limg_r[3] <= stage_r[3] + 1.0,
            "large image must fit inside stage: img={limg_r:?} stage={stage_r:?}"
        );
        assert!(
            !rt.a11y_json().contains("Reset zoom, 100%"),
            "large scaled-down image must report actual fit percentage < 100%"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_emoji_renders_as_image_in_embeds_components_and_reactions() {
        use super::timeline_and_composer;
        use crate::discord_pickers;
        use exo_rpc::{DiscordAppComponent, DiscordEmbed, DiscordReaction, DiscordReactionEmoji};
        let dir = std::env::temp_dir().join(format!("exo-dc-n7-emoji-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create emoji temp dir");

        let mut png_bytes = Vec::new();
        {
            let img = image::RgbaImage::from_pixel(48, 48, image::Rgba([245, 190, 60, 255]));
            let mut cur = std::io::Cursor::new(&mut png_bytes);
            img.write_to(&mut cur, image::ImageFormat::Png)
                .expect("encode png");
        }
        for id in ["9001", "9002", "9003"] {
            let u = discord_pickers::emoji_cdn_url(id, false, 48);
            let p = exo_rpc::remote_art::cache_path_for(&dir, &u);
            std::fs::write(&p, &png_bytes).expect("write emoji png");
        }

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.remote_cache_dir = Some(dir.clone());
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.startup_disk_art.set(true);
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-n7");
        s.discord.chat.picker.emojis = Some(exo_rpc::DiscordEmojisReply {
            premium: true,
            guilds: vec![exo_rpc::DiscordEmojiGuild {
                id: "g-exo".into(),
                name: "Exo".into(),
                icon: None,
                emojis: vec![
                    exo_rpc::DiscordGuildEmoji {
                        id: "9001".into(),
                        name: "VMCog".into(),
                        animated: false,
                        native: true,
                    },
                    exo_rpc::DiscordGuildEmoji {
                        id: "9002".into(),
                        name: "vmpLoadWhite".into(),
                        animated: false,
                        native: true,
                    },
                ],
            }],
        });

        let fail_webp = discord_pickers::emoji_cdn_url("9004", false, 48);
        let fail_png = discord_pickers::emoji_cdn_png_url("9004", 48);
        for fu in [&fail_webp, &fail_png] {
            let canonical = exo_rpc::remote_art::canonical_cache_key(fu);
            s.images.borrow_mut().mark_failed(
                format!("rem:{canonical}@64"),
                crate::image_cache::CacheRoom::Discord,
            );
            s.images.borrow_mut().mark_failed(
                format!("rem-fail:{canonical}"),
                crate::image_cache::CacheRoom::Discord,
            );
        }

        let msg = DiscordMessage {
            id: "msg-n7".into(),
            channel_id: "ch-n7".into(),
            author: DiscordUser {
                id: "200001".into(),
                username: "vmpbot".into(),
                global_name: Some("VoiceMaster".into()),
                bot: true,
                ..Default::default()
            },
            content: "Configured <:VMCog:9001>".into(),
            timestamp: "2026-04-02T15:00:00Z".into(),
            embeds: vec![DiscordEmbed {
                title: Some(":VMCog: Voice Settings".into()),
                description: Some("Tap a button below <:VMCog:9001>".into()),
                fields: vec![exo_rpc::DiscordEmbedField {
                    name: ":VMCog: Preset".into(),
                    value: "Active <:VMCog:9001>".into(),
                    inline: true,
                }],
                footer: Some(exo_rpc::DiscordEmbedFooter {
                    text: Some(":VMCog: Powered by Exo".into()),
                    icon_url: None,
                    proxy_icon_url: None,
                }),
                ..Default::default()
            }],
            components: vec![DiscordAppComponent {
                kind: 1,
                components: vec![DiscordAppComponent {
                    kind: 2,
                    style: Some(2),
                    custom_id: Some("load-settings".into()),
                    label: Some("Load Settings".into()),
                    emoji: Some(DiscordReactionEmoji {
                        id: Some("9002".into()),
                        name: Some("vmpLoadWhite".into()),
                        animated: false,
                    }),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            reactions: vec![
                DiscordReaction {
                    emoji: DiscordReactionEmoji {
                        id: Some("9003".into()),
                        name: Some("starSpin".into()),
                        animated: false,
                    },
                    count: 3,
                    me: true,
                    ..Default::default()
                },
                DiscordReaction {
                    emoji: DiscordReactionEmoji {
                        id: Some("9004".into()),
                        name: Some("MissingCog".into()),
                        animated: false,
                    },
                    count: 1,
                    me: false,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        s.discord
            .chat
            .messages_by_channel
            .insert("ch-n7".into(), vec![msg]);

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                rune::col().w_full().h_full().child(timeline_and_composer(
                    st,
                    "ch-n7",
                    "Message".into(),
                    "voice".into(),
                    "".into(),
                    true,
                    1.0,
                ))
            },
            (920.0, 900.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }

        let a11y = rt.a11y_json();
        assert!(
            !a11y.contains("vmpLoadWhite Load Settings"),
            "component button must not glue emoji name onto label"
        );
        assert!(
            a11y.contains("Load Settings"),
            "component button label must stay clean"
        );

        assert!(matches!(
            discord_pickers::emoji_image_status(&rt.state, "9004", false, false, 18.0, 48, 1.0),
            crate::state::RemoteImageStatus::Failed
        ));
        let mut fallback_state = AppState::default();
        fallback_state.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        for fu in [&fail_webp, &fail_png] {
            let canonical = exo_rpc::remote_art::canonical_cache_key(fu);
            fallback_state.images.borrow_mut().mark_failed(
                format!("rem:{canonical}@64"),
                crate::image_cache::CacheRoom::Discord,
            );
        }
        let mut fallback_rt = rune::Runtime::new(
            fallback_state,
            |st: &AppState, _cx| {
                let failed = DiscordReactionEmoji {
                    id: Some("9004".into()),
                    name: Some("MissingCog".into()),
                    animated: false,
                };
                rune::col()
                    .w_full()
                    .h_full()
                    .child(discord_pickers::discord_emoji_el(
                        st, &failed, 18.0, false, 1.0,
                    ))
            },
            (200.0, 80.0),
            rune::Env::new(true, 1.0),
        );
        fallback_rt.frame(0.0);
        assert!(
            fallback_rt.a11y_json().contains(":MissingCog:"),
            "failed custom reaction emoji must fall back to :name:, never a single letter"
        );

        let (btn_r, _) = rt
            .presented("dc-comp-btn-msg-n7-0")
            .expect("component button rect");
        let btn_has_image = rt.instances.iter().any(|inst| {
            inst.params[1] > 0.5
                && inst.rect[0] >= btn_r[0] - 1.0
                && inst.rect[0] + inst.rect[2] <= btn_r[0] + btn_r[2] + 1.0
                && inst.rect[1] >= btn_r[1] - 1.0
                && inst.rect[1] + inst.rect[3] <= btn_r[1] + btn_r[3] + 1.0
        });
        assert!(
            btn_has_image,
            "component button with custom emoji must render the emoji as an image inside the button"
        );

        let (rx_r, _) = rt
            .presented("dc-rx-msg-n7-starSpin:9003-false")
            .expect("loaded custom reaction chip rect");
        let rx_has_image = rt.instances.iter().any(|inst| {
            inst.params[1] > 0.5
                && inst.rect[0] >= rx_r[0] - 1.0
                && inst.rect[0] + inst.rect[2] <= rx_r[0] + rx_r[2] + 1.0
                && inst.rect[1] >= rx_r[1] - 1.0
                && inst.rect[1] + inst.rect[3] <= rx_r[1] + rx_r[3] + 1.0
        });
        assert!(
            rx_has_image,
            "loaded custom reaction chip must render its emoji image"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn render_discord_compact_proof() {
        std::thread::Builder::new()
            .name("discord-compact-proof".into())
            .stack_size(256 * 1024 * 1024)
            .spawn(render_discord_compact_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_discord_compact_proof_inner() {
        use crate::shell;
        use crate::state::Room;
        use rune::render::{Gpu, Offscreen};
        use rune::{Env, Runtime};

        let out_dir = std::path::PathBuf::from(
            std::env::var("EXO_PROOF_DIR")
                .unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned()),
        );
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        for (tag, (w, h)) in [
            ("1280x800", (1280u32, 800u32)),
            ("1920x1080", (1920, 1080)),
            ("2560x1440", (2560, 1440)),
        ] {
            for (mode, compact) in [("default", false), ("compact", true)] {
                let mut s = AppState::with_demo_games();
                s.settings.reduce_motion = true;
                s.switch_room(Room::Discord);
                s.open_discord_guild("g-exo");
                s.open_discord_channel("ch-general");
                s.save_discord_user_settings(
                    serde_json::json!({ "messageDisplayCompact": compact }),
                );

                let mut rt =
                    Runtime::new(s, shell::view, (w as f32, h as f32), Env::new(true, 1.0));
                rt.set_system_reduced_motion(true);
                exo_kit::proof::as_window(&mut rt);
                for step in 0..5 {
                    rt.frame(step as f64 / 60.0);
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
                image::save_buffer(
                    out_dir.join(format!("discord-{mode}-{tag}.png")),
                    &pixels,
                    w,
                    h,
                    image::ColorType::Rgba8,
                )
                .expect("save discord compact proof png");
            }
        }
    }

    #[test]
    fn regional_indicator_and_flag_reactions_render_tiles_and_accessible_names() {
        use super::{readable_emoji_name, timeline_and_composer};
        use exo_rpc::{DiscordReaction, DiscordReactionEmoji};

        assert_eq!(readable_emoji_name("🇨"), "Regional indicator C");
        assert_eq!(readable_emoji_name("🇺"), "Regional indicator U");
        assert_eq!(readable_emoji_name("🇧"), "Regional indicator B");
        assert_eq!(readable_emoji_name("🇪"), "Regional indicator E");
        assert_eq!(readable_emoji_name("🇺🇸"), "Flag: United States");
        assert_eq!(readable_emoji_name("🇯🇵"), "Flag: Japan");
        assert_eq!(readable_emoji_name("🔥"), "Fire");
        assert_eq!(readable_emoji_name("👍🏽"), "Thumbs up");
        assert_eq!(readable_emoji_name("1️⃣"), "Keycap 1");
        assert_eq!(readable_emoji_name("🍕"), "Pizza");

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-p5");
        let make_rx = |glyph: &str, count: i32| DiscordReaction {
            emoji: DiscordReactionEmoji {
                id: None,
                name: Some(glyph.into()),
                animated: false,
            },
            count,
            me: false,
            ..Default::default()
        };
        let msg = DiscordMessage {
            id: "msg-p5".into(),
            channel_id: "ch-p5".into(),
            author: DiscordUser {
                id: "200001".into(),
                username: "tester".into(),
                global_name: Some("Tester".into()),
                ..Default::default()
            },
            content: "Announcement".into(),
            timestamp: "2026-04-02T15:00:00Z".into(),
            reactions: vec![
                make_rx("🇨", 9),
                make_rx("🇺", 9),
                make_rx("🇧", 9),
                make_rx("🇪", 9),
                make_rx("🇺🇸", 3),
                make_rx("🔥", 2),
                make_rx("👍🏽", 1),
            ],
            ..Default::default()
        };
        s.discord
            .chat
            .messages_by_channel
            .insert("ch-p5".into(), vec![msg]);

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                rune::col().w_full().h_full().child(timeline_and_composer(
                    st,
                    "ch-p5",
                    "Message".into(),
                    "announcements".into(),
                    "".into(),
                    true,
                    1.0,
                ))
            },
            (920.0, 720.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }

        let a11y = rt.a11y_json();
        for expected in [
            "Regional indicator C, 9 reactions",
            "Regional indicator U, 9 reactions",
            "Regional indicator B, 9 reactions",
            "Regional indicator E, 9 reactions",
            "Flag: United States, 3 reactions",
            "Fire, 2 reactions",
            "Thumbs up, 1 reaction",
        ] {
            assert!(
                a11y.contains(expected),
                "missing accessible reaction name '{expected}' in {a11y}"
            );
        }
        assert!(
            !a11y.contains("Emoji, 9 reactions"),
            "regional indicators must not fall back to generic 'Emoji, 9 reactions'"
        );
        for key in ["dc-ri-C", "dc-ri-U", "dc-ri-B", "dc-ri-E", "dc-flag-US"] {
            assert!(
                rt.find(key).is_some(),
                "expected Twemoji-style tile '{key}' to be rendered"
            );
        }
    }

    #[test]
    fn small_webp_image_embed_shrinks_frame_to_real_size_and_caps_large_embeds() {
        use super::{
            EMBED_MEDIA_MAX_H, EMBED_MEDIA_MAX_W, embed_image_box_dims, timeline_and_composer,
        };
        use exo_rpc::{DiscordEmbed, DiscordEmbedMedia};

        assert_eq!(
            embed_image_box_dims(
                Some(150),
                Some(190),
                None,
                EMBED_MEDIA_MAX_W,
                EMBED_MEDIA_MAX_H
            ),
            (150.0, 190.0)
        );
        assert_eq!(
            embed_image_box_dims(
                None,
                None,
                Some([150, 190]),
                EMBED_MEDIA_MAX_W,
                EMBED_MEDIA_MAX_H
            ),
            (150.0, 190.0)
        );
        assert_eq!(
            embed_image_box_dims(
                Some(1200),
                Some(900),
                None,
                EMBED_MEDIA_MAX_W,
                EMBED_MEDIA_MAX_H
            ),
            (400.0, 300.0)
        );

        let dir = std::env::temp_dir().join(format!(
            "exo-dc-small-webp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let small_url = "https://media.discordapp.net/attachments/1/2/small.webp".to_string();
        let nometa_url = "https://media.discordapp.net/attachments/1/2/nometa.webp".to_string();
        let large_url = "https://media.discordapp.net/attachments/1/2/large.webp".to_string();

        let write_png = |url: &str, w: u32, h: u32| {
            let mut bytes = Vec::new();
            let img = image::RgbaImage::from_pixel(w, h, image::Rgba([90, 140, 210, 255]));
            let mut cur = std::io::Cursor::new(&mut bytes);
            img.write_to(&mut cur, image::ImageFormat::Png)
                .expect("encode png");
            let path = exo_rpc::remote_art::cache_path_for(&dir, url);
            std::fs::write(&path, &bytes).expect("write png");
        };
        write_png(&small_url, 150, 190);
        write_png(&nometa_url, 150, 190);
        write_png(&large_url, 1200, 900);

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.remote_cache_dir = Some(dir.clone());
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.startup_disk_art.set(true);
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-webp");

        let make_msg = |id: &str, url: &str, w: Option<u32>, h: Option<u32>| DiscordMessage {
            id: id.into(),
            channel_id: "ch-webp".into(),
            author: DiscordUser {
                id: "200001".into(),
                username: "poster".into(),
                global_name: Some("Poster".into()),
                ..Default::default()
            },
            content: String::new(),
            timestamp: "2026-04-02T15:00:00Z".into(),
            embeds: vec![DiscordEmbed {
                kind: Some("image".into()),
                image: Some(DiscordEmbedMedia {
                    url: Some(url.into()),
                    proxy_url: Some(url.into()),
                    width: w,
                    height: h,
                }),
                ..Default::default()
            }],
            ..Default::default()
        };

        s.discord.chat.messages_by_channel.insert(
            "ch-webp".into(),
            vec![
                make_msg("m-small", &small_url, Some(150), Some(190)),
                make_msg("m-nometa", &nometa_url, None, None),
                make_msg("m-large", &large_url, Some(1200), Some(900)),
            ],
        );

        let small_img = s
            .remote_image_sized(&small_url, 190.0, 1.0)
            .expect("small img");
        small_img.wait().expect("decode small");
        let nometa_img = s
            .remote_image_sized(&nometa_url, EMBED_MEDIA_MAX_W, 1.0)
            .expect("nometa img");
        nometa_img.wait().expect("decode nometa");
        let large_img = s
            .remote_image_sized(&large_url, EMBED_MEDIA_MAX_W, 1.0)
            .expect("large img");
        large_img.wait().expect("decode large");

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                rune::col().w_full().h_full().child(timeline_and_composer(
                    st,
                    "ch-webp",
                    "Message".into(),
                    "gifs".into(),
                    "".into(),
                    true,
                    1.0,
                ))
            },
            (920.0, 1100.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }

        let small_rect = rt
            .presented("dc-emb-media-m-small-0")
            .expect("small webp embed frame")
            .0;
        let nometa_rect = rt
            .presented("dc-emb-media-m-nometa-0")
            .expect("nometa webp embed frame")
            .0;
        let large_rect = rt
            .presented("dc-emb-media-m-large-0")
            .expect("large webp embed frame")
            .0;
        assert!(
            (small_rect[2] - 150.0).abs() <= 2.0 && (small_rect[3] - 190.0).abs() <= 2.0,
            "small 150x190 webp embed must shrink frame to 150x190, got {small_rect:?}"
        );
        assert!(
            (nometa_rect[2] - 150.0).abs() <= 2.0 && (nometa_rect[3] - 190.0).abs() <= 2.0,
            "metadata-less 150x190 webp embed must shrink frame to 150x190 after decode, got {nometa_rect:?}"
        );
        assert!(
            (large_rect[2] - 400.0).abs() <= 2.0 && (large_rect[3] - 300.0).abs() <= 2.0,
            "large 1200x900 embed must cap to 400x300, got {large_rect:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    fn bench_chat_process_cpu_secs() -> f64 {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut create = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut exit = create;
        let mut kernel = create;
        let mut user = create;
        let ok = unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut create,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        };
        if ok == 0 {
            return 0.0;
        }
        let to_u64 = |ft: FILETIME| ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
        (to_u64(kernel) + to_u64(user)) as f64 / 10_000_000.0
    }

    #[cfg(not(windows))]
    fn bench_chat_process_cpu_secs() -> f64 {
        0.0
    }

    fn encode_test_gif(
        w: u32,
        h: u32,
        frames: u32,
        delay_ms: u32,
        seed: u8,
        duplicate_every_other: bool,
    ) -> Vec<u8> {
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::{Delay, Frame, Rgba, RgbaImage};
        let mut out = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut out);
            enc.set_repeat(Repeat::Infinite).expect("set gif repeat");
            for i in 0..frames {
                let eff_i = if duplicate_every_other { i / 2 } else { i };
                let r = seed.wrapping_add((eff_i.wrapping_mul(11)) as u8);
                let g = seed.wrapping_add((eff_i.wrapping_mul(19)) as u8);
                let b = seed.wrapping_add((eff_i.wrapping_mul(29)) as u8);
                let mut img = RgbaImage::from_pixel(w, h, Rgba([r, g, b, 255]));
                let x0 = ((eff_i * 7) % w.saturating_sub(24).max(1)).min(w.saturating_sub(1));
                let y0 = ((eff_i * 5) % h.saturating_sub(24).max(1)).min(h.saturating_sub(1));
                for y in y0..(y0 + 24).min(h) {
                    for x in x0..(x0 + 24).min(w) {
                        img.put_pixel(
                            x,
                            y,
                            Rgba([
                                r.wrapping_add(90),
                                g.wrapping_add(45),
                                b.wrapping_add(130),
                                255,
                            ]),
                        );
                    }
                }
                let frame = Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(delay_ms, 1));
                enc.encode_frame(frame).expect("encode gif frame");
            }
        }
        out
    }

    #[test]
    #[ignore]
    fn bench_channel_animated_embeds_cpu() {
        use exo_rpc::{
            DiscordChannel, DiscordChannels, DiscordEmbed, DiscordEmbedMedia, DiscordGuild,
            DiscordMessage, DiscordUser,
        };

        let dir =
            std::env::temp_dir().join(format!("exo-dc-chat-anim-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create bench dir");

        let gif_a = encode_test_gif(480, 360, 30, 30, 30, false);
        let gif_b = encode_test_gif(480, 360, 30, 40, 110, false);
        let gif_c = encode_test_gif(480, 360, 30, 50, 190, false);
        let poster_png = {
            let mut bytes = Vec::new();
            let img = image::RgbaImage::from_pixel(320, 240, image::Rgba([45, 55, 75, 255]));
            let mut cur = std::io::Cursor::new(&mut bytes);
            img.write_to(&mut cur, image::ImageFormat::Png)
                .expect("encode poster png");
            bytes
        };

        let url_a = "https://cdn.discordapp.com/attachments/1/2/anim_a.gif";
        let url_b = "https://cdn.discordapp.com/attachments/1/2/anim_b.gif";
        let url_c = "https://cdn.discordapp.com/attachments/1/2/anim_c.gif";
        let write_cached = |url: &str, bytes: &[u8]| {
            let p = exo_rpc::remote_art::cache_path_for(&dir, url);
            std::fs::write(&p, bytes).expect("write cached art");
        };
        write_cached(url_a, &gif_a);
        write_cached(url_b, &gif_b);
        write_cached(url_c, &gif_c);
        for u in [url_a, url_b, url_c] {
            let poster = exo_rpc::remote_art::discord_proxy_still_url(u);
            if poster != u {
                write_cached(&poster, &poster_png);
            }
        }

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = false;
        s.chrome.window_focused = true;
        s.chrome.top_bar_width = 1296.0;
        s.chrome.window_height = 808.0;
        s.remote_cache_dir = Some(dir.clone());
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.test_remote_fetcher = Some(std::sync::Arc::new(|url, cache_dir| {
            let p = exo_rpc::remote_art::cache_path_for(cache_dir, url);
            p.is_file().then_some(p)
        }));
        s.discord.status.state = "ready".into();
        s.discord.home.guilds = vec![DiscordGuild {
            id: "g-bench".into(),
            name: "Bench Server".into(),
            ..Default::default()
        }];
        s.discord.channels_by_guild.insert(
            "g-bench".into(),
            DiscordChannels {
                name: Some("Bench Server".into()),
                channels: vec![DiscordChannel {
                    id: "ch-bench".into(),
                    name: "general".into(),
                    kind: "text".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        let make_gif_msg = |id: &str, url: &str| DiscordMessage {
            id: id.into(),
            channel_id: "ch-bench".into(),
            author: DiscordUser {
                id: "1001".into(),
                username: "tester".into(),
                global_name: Some("Tester".into()),
                ..Default::default()
            },
            content: String::new(),
            timestamp: "2026-04-02T15:00:00Z".into(),
            embeds: vec![DiscordEmbed {
                kind: Some("image".into()),
                image: Some(DiscordEmbedMedia {
                    url: Some(url.into()),
                    proxy_url: Some(url.into()),
                    width: Some(260),
                    height: Some(150),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        s.discord.chat.messages_by_channel.insert(
            "ch-bench".into(),
            vec![
                make_gif_msg("m-anim-1", url_a),
                make_gif_msg("m-anim-2", url_b),
                make_gif_msg("m-anim-3", url_c),
            ],
        );
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-bench");
        s.open_discord_channel("ch-bench");

        let gpu = rune::render::Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);
        let (pw, ph) = (
            (1296.0_f32 * 1.5).round() as u32,
            (808.0_f32 * 1.5).round() as u32,
        );
        let target = rune::render::Offscreen::with_format(&gpu.device, pw, ph, renderer.format());
        let text_sys = rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);

        let mut rt = rune::Runtime::with_text(
            s,
            crate::shell::view,
            (1296.0, 808.0),
            rune::Env::new(true, 1.5),
            text_sys,
        );
        exo_kit::proof::as_window(&mut rt);
        rt.poll = Some(crate::poll_state);
        rt.set_system_reduced_motion(false);

        let draw_gpu = |rt: &mut rune::Runtime<AppState>,
                        renderer: &mut rune::render::Renderer|
         -> (f64, f64, f64) {
            let t0 = std::time::Instant::now();
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            let t1 = std::time::Instant::now();
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (pw, ph),
            );
            let t2 = std::time::Instant::now();
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            gpu.queue.submit([enc.finish()]);
            let t3 = std::time::Instant::now();
            (
                (t1 - t0).as_secs_f64() * 1000.0,
                (t2 - t1).as_secs_f64() * 1000.0,
                (t3 - t2).as_secs_f64() * 1000.0,
            )
        };

        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        let _ = draw_gpu(&mut rt, &mut renderer);

        let commits_before = rt.stats.commits;
        let sim_start = rt.clock;
        let sim_end = sim_start + 5.0;
        let mut frames = 0usize;
        let mut drawn_frames = 0usize;
        let mut dirty_atlas_frames = 0usize;
        let mut dirty_rows_total = 0u64;
        let mut rt_ms = 0.0_f64;
        let mut upload_ms = 0.0_f64;
        let mut prep_ms = 0.0_f64;
        let mut draw_ms = 0.0_f64;
        let wall_0 = std::time::Instant::now();
        let cpu_0 = bench_chat_process_cpu_secs();
        while rt.clock < sim_end {
            let next = rt
                .wake_deadline()
                .map(|d| (d + 1e-6).max(rt.clock + 1.0 / 120.0))
                .unwrap_or(sim_end)
                .min(sim_end);
            let dt = (next - rt.clock).max(1.0 / 120.0);
            let f0 = std::time::Instant::now();
            let committed = rt.frame(dt);
            rt_ms += f0.elapsed().as_secs_f64() * 1000.0;
            let mut page_dirty = false;
            for p in &rt.images.pages {
                if let Some((y0, y1)) = p.dirty {
                    page_dirty = true;
                    dirty_rows_total += u64::from(y1.saturating_sub(y0));
                }
            }
            if page_dirty {
                dirty_atlas_frames += 1;
            }
            if committed || page_dirty {
                let (u, p, d) = draw_gpu(&mut rt, &mut renderer);
                upload_ms += u;
                prep_ms += p;
                draw_ms += d;
                drawn_frames += 1;
            }
            frames += 1;
            if frames > 2000 {
                break;
            }
        }
        let wall_s = wall_0.elapsed().as_secs_f64();
        let cpu_s = bench_chat_process_cpu_secs() - cpu_0;
        let commits = rt.stats.commits - commits_before;
        eprintln!(
            "CHAT_ANIM_BENCH [3 animated embeds]: frames={frames} drawn={drawn_frames} commits={commits} dirty_atlas={dirty_atlas_frames} dirty_rows={dirty_rows_total} rt_ms={rt_ms:.1} upload_ms={upload_ms:.1} prep_ms={prep_ms:.1} draw_ms={draw_ms:.1} wall_5s={wall_s:.3}s cpu_5s={cpu_s:.3}s"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn channel_animated_embeds_use_shared_20fps_clock_zero_commits_and_stop_when_inactive() {
        use crate::discord_admin::ImageAnimSlot;
        use exo_rpc::{
            DiscordChannel, DiscordChannels, DiscordEmbed, DiscordEmbedMedia, DiscordGuild,
            DiscordMessage, DiscordUser,
        };

        let dir = std::env::temp_dir().join(format!(
            "exo-dc-chat-anim-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("create test dir");

        let gif_a = encode_test_gif(480, 360, 20, 30, 30, false);
        let gif_b = encode_test_gif(480, 360, 20, 40, 110, false);
        let gif_dup = encode_test_gif(480, 360, 12, 50, 190, true);
        let url_a = "https://cdn.discordapp.com/attachments/1/2/test_a.gif";
        let url_b = "https://cdn.discordapp.com/attachments/1/2/test_b.gif";
        let url_dup = "https://cdn.discordapp.com/attachments/1/2/test_dup.gif";
        for (u, bytes) in [(url_a, &gif_a), (url_b, &gif_b), (url_dup, &gif_dup)] {
            let p = exo_rpc::remote_art::cache_path_for(&dir, u);
            std::fs::write(&p, bytes).expect("write test gif");
        }

        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = false;
        s.chrome.window_focused = true;
        s.remote_cache_dir = Some(dir.clone());
        s.image_cache = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
        s.discord.status.state = "ready".into();
        s.discord.home.guilds = vec![DiscordGuild {
            id: "g-anim".into(),
            name: "Anim Server".into(),
            ..Default::default()
        }];
        s.discord.channels_by_guild.insert(
            "g-anim".into(),
            DiscordChannels {
                name: Some("Anim Server".into()),
                channels: vec![DiscordChannel {
                    id: "ch-anim".into(),
                    name: "gifs".into(),
                    kind: "text".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        let make_msg = |id: &str, url: &str| DiscordMessage {
            id: id.into(),
            channel_id: "ch-anim".into(),
            author: DiscordUser {
                id: "1001".into(),
                username: "tester".into(),
                global_name: Some("Tester".into()),
                ..Default::default()
            },
            content: String::new(),
            timestamp: "2026-04-02T15:00:00Z".into(),
            embeds: vec![DiscordEmbed {
                kind: Some("image".into()),
                image: Some(DiscordEmbedMedia {
                    url: Some(url.into()),
                    proxy_url: Some(url.into()),
                    width: Some(260),
                    height: Some(150),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        s.discord.chat.messages_by_channel.insert(
            "ch-anim".into(),
            vec![
                make_msg("m-1", url_a),
                make_msg("m-2", url_b),
                make_msg("m-3", url_dup),
            ],
        );
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-anim");
        s.open_discord_channel("ch-anim");
        s.discord.chat.hovered_message_id = Some("m-1".into());

        let mut rt = rune::Runtime::new(
            s,
            crate::shell::view,
            (1296.0, 808.0),
            rune::Env::new(true, 1.5),
        );
        rt.poll = Some(crate::poll_state);
        rt.set_system_reduced_motion(false);
        for _ in 0..8 {
            rt.frame(1.0 / 60.0);
        }

        {
            let clips = rt.state.discord.chat.chat_anim_clips.borrow();
            assert_eq!(
                clips.len(),
                3,
                "all 3 animated embeds must decode via ChatAnimClip"
            );
            for (k, slot) in clips.iter() {
                let ImageAnimSlot::Ready(clip) = slot else {
                    panic!("expected ready clip for {k}");
                };
                assert!(
                    clip.width <= 260 && clip.height <= 150,
                    "clip {k} must decode at display size <=260x150, got {}x{}",
                    clip.width,
                    clip.height
                );
                if k.contains("test_dup.gif") {
                    assert!(
                        clip.frames.len() <= 6,
                        "duplicate consecutive frames must merge (got {} frames)",
                        clip.frames.len()
                    );
                }
            }
            assert_eq!(
                rt.state.discord.chat.gif_pool.borrow().anims.len(),
                1,
                "only the hovered message's embed binds into shared gif_pool.anims"
            );
        }

        assert!(
            rt.state.art_is_settled(),
            "animated channel embeds must not leave pending image decodes before the zero-commit window"
        );
        let commits_before = rt.stats.commits;
        let start = rt.clock;
        let end = start + 1.0;
        let mut wake_steps = 0usize;
        while rt.clock < end {
            let next = rt
                .wake_deadline()
                .expect("active animated embeds must schedule exact next-transition wake")
                .min(end);
            let dt = (next - rt.clock).max(1.0 / 120.0);
            rt.frame(dt);
            wake_steps += 1;
        }
        assert_eq!(
            rt.stats.commits, commits_before,
            "stepping the hovered animated embed must trigger zero view commits"
        );
        assert!(
            wake_steps <= 22,
            "shared 20fps clock must cap wakes to <=22 in 1s (got {wake_steps})"
        );

        rt.update(|st, _| {
            st.prune_offscreen_discord_gif_players("ch-anim", 10..20);
        });
        rt.frame(0.1);
        assert!(
            rt.state.discord.chat.gif_pool.borrow().anims.is_empty(),
            "scrolling animated embeds out of viewport must prune active animations"
        );
        assert!(
            rt.state
                .discord
                .chat
                .gif_pool
                .borrow()
                .anim_next_tick
                .is_none(),
            "offscreen animated embeds must clear anim_next_tick"
        );
        assert!(
            rt.wake_deadline().is_none_or(|d| d > rt.clock + 1.0),
            "offscreen animated embeds must not schedule animation wakes (got {:?} at {})",
            rt.wake_deadline(),
            rt.clock
        );

        rt.update(|st, _| {
            st.prune_offscreen_discord_gif_players("ch-anim", 0..3);
            st.discord.chat.gif_state_rev = st.discord.chat.gif_state_rev.saturating_add(1);
        });
        rt.frame(1.0 / 60.0);
        rt.frame(0.06);
        assert_eq!(rt.state.discord.chat.gif_pool.borrow().anims.len(), 1);

        rt.update(|st, _| st.set_window_focused(false));
        rt.frame(0.1);
        assert!(rt.state.discord.chat.gif_pool.borrow().anims.is_empty());
        assert!(
            rt.state
                .discord
                .chat
                .gif_pool
                .borrow()
                .anim_next_tick
                .is_none()
        );
        assert!(
            rt.wake_deadline().is_none_or(|d| d > rt.clock + 1.0),
            "unfocused window must not schedule animation wakes"
        );

        rt.update(|st, _| {
            st.set_window_focused(true);
            st.discord.chat.gif_state_rev = st.discord.chat.gif_state_rev.saturating_add(1);
        });
        rt.frame(1.0 / 60.0);
        rt.frame(0.06);
        assert_eq!(rt.state.discord.chat.gif_pool.borrow().anims.len(), 1);

        rt.update(|st, _| st.switch_room(crate::state::Room::Library));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.state.discord.chat.gif_pool.borrow().anims.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
