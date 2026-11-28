use crate::discord::avatar_box;
use crate::discord_chat_state::{
    ExpressionTab, GifTab, SlashCommandEntry, active_mention_token, flatten_slash_commands,
};
use crate::discord_threads::{
    dc_finish_modal, dc_modal_footer, dc_modal_header_bar, dc_modal_size, dc_scroll_fade,
    dc_window_bounds,
};
use crate::state::{AppState, HostStatus, RemoteImageStatus};
use exo_kit::{
    BG, Btn, Chip, DISABLED_ALPHA, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn,
    PRESS_SCALE, RADIUS_CARD, RADIUS_PANEL, RADIUS_PILL, RADIUS_SMALL, ROW_PRESS_SCALE,
    SPRING_BASE, SPRING_QUICK, TRANSPARENT, apply_glass, bad, chip_row, fg_muted, focus_ring_color,
    glass_control_fill, glass_rim, good, hairline, hex, hover_fill, icon_close, icon_hash,
    icon_plus, icon_search, icon_star, icon_star_filled, icon_trash, modal_host, pressed_fill,
    scaled, selected_fill, subtle_fill, switch_pill_keyed, type_body, type_control, type_label,
    type_section, type_small,
};
use exo_rpc::{DiscordGif, DiscordMessage, DiscordReaction};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, PlayerState, ScrollSpec, SpringPair, SurfaceFit, TextEdit,
    TextStyle, Transition, canvas, col, edit_access, el, row, text, text_input,
};
use std::borrow::Cow;
use std::collections::HashSet;
use std::rc::Rc;

fn picker_pop_transition() -> Transition {
    let enter = Transition::offset(0.0, 6.0).combined(Transition::opacity());
    let exit = Transition::offset(0.0, 4.0).combined(Transition::opacity());
    Transition::asymmetric(enter, exit).springs(SpringPair::new(SPRING_BASE, SPRING_QUICK))
}

pub const UNICODE_EMOJI_GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Smileys & People",
        &[
            ("grinning", "😀"),
            ("joy", "😂"),
            ("rofl", "🤣"),
            ("smile", "😄"),
            ("wink", "😉"),
            ("blush", "😊"),
            ("heart_eyes", "😍"),
            ("sunglasses", "😎"),
            ("thinking", "🤔"),
            ("neutral_face", "😐"),
            ("rolling_eyes", "🙄"),
            ("sweat_smile", "😅"),
            ("sob", "😭"),
            ("scream", "😱"),
            ("rage", "😡"),
            ("skull", "💀"),
            ("clown", "🤡"),
            ("saluting_face", "🫡"),
            ("thumbsup", "👍"),
            ("thumbsdown", "👎"),
            ("clap", "👏"),
            ("pray", "🙏"),
            ("wave", "👋"),
            ("ok_hand", "👌"),
            ("point_up", "☝️"),
            ("eyes", "👀"),
            ("muscle", "💪"),
            ("brain", "🧠"),
        ],
    ),
    (
        "Nature & Animals",
        &[
            ("fire", "🔥"),
            ("sparkles", "✨"),
            ("star", "⭐"),
            ("zap", "⚡"),
            ("rainbow", "🌈"),
            ("sun", "☀️"),
            ("moon", "🌙"),
            ("snowflake", "❄️"),
            ("cat", "🐱"),
            ("dog", "🐶"),
            ("fox", "🦊"),
            ("owl", "🦉"),
            ("frog", "🐸"),
            ("penguin", "🐧"),
            ("butterfly", "🦋"),
            ("cherry_blossom", "🌸"),
        ],
    ),
    (
        "Food & Drink",
        &[
            ("pizza", "🍕"),
            ("hamburger", "🍔"),
            ("fries", "🍟"),
            ("taco", "🌮"),
            ("sushi", "🍣"),
            ("ramen", "🍜"),
            ("cake", "🎂"),
            ("cookie", "🍪"),
            ("coffee", "☕"),
            ("beer", "🍺"),
            ("champagne", "🍾"),
            ("boba", "🧋"),
        ],
    ),
    (
        "Activities & Objects",
        &[
            ("video_game", "🎮"),
            ("trophy", "🏆"),
            ("medal", "🏅"),
            ("soccer", "⚽"),
            ("basketball", "🏀"),
            ("tada", "🎉"),
            ("confetti_ball", "🎊"),
            ("rocket", "🚀"),
            ("headphones", "🎧"),
            ("microphone", "🎤"),
            ("musical_note", "🎵"),
            ("computer", "💻"),
            ("keyboard", "⌨️"),
            ("camera", "📷"),
            ("bulb", "💡"),
            ("lock", "🔒"),
        ],
    ),
    (
        "Symbols",
        &[
            ("heart", "❤️"),
            ("sparkling_heart", "💖"),
            ("broken_heart", "💔"),
            ("100", "💯"),
            ("white_check_mark", "✅"),
            ("x", "❌"),
            ("warning", "⚠️"),
            ("question", "❓"),
            ("exclamation", "❗"),
            ("bell", "🔔"),
            ("pin", "📌"),
            ("link", "🔗"),
        ],
    ),
];

pub fn unicode_char_by_name(name: &str) -> Option<&'static str> {
    for (_, list) in UNICODE_EMOJI_GROUPS {
        for &(n, ch) in *list {
            if n == name {
                return Some(ch);
            }
        }
    }
    None
}

pub fn regional_indicator_letter(ch: char) -> Option<char> {
    let cp = ch as u32;
    if (0x1F1E6..=0x1F1FF).contains(&cp) {
        char::from_u32(b'A' as u32 + (cp - 0x1F1E6))
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionalIndicatorKind {
    Single(char),
    FlagPair(char, char),
}

pub fn parse_regional_indicator(raw: &str) -> Option<RegionalIndicatorKind> {
    let mut letters = [None; 3];
    let mut count = 0usize;
    for ch in raw.trim().chars() {
        if ch == '\u{FE0F}' {
            continue;
        }
        let letter = regional_indicator_letter(ch)?;
        if count >= 2 {
            return None;
        }
        letters[count] = Some(letter);
        count += 1;
    }
    match (count, letters[0], letters[1]) {
        (1, Some(a), _) => Some(RegionalIndicatorKind::Single(a)),
        (2, Some(a), Some(b)) => Some(RegionalIndicatorKind::FlagPair(a, b)),
        _ => None,
    }
}

pub fn flag_country_name(a: char, b: char) -> Option<&'static str> {
    match (a, b) {
        ('A', 'E') => Some("United Arab Emirates"),
        ('A', 'R') => Some("Argentina"),
        ('A', 'T') => Some("Austria"),
        ('A', 'U') => Some("Australia"),
        ('B', 'E') => Some("Belgium"),
        ('B', 'G') => Some("Bulgaria"),
        ('B', 'R') => Some("Brazil"),
        ('C', 'A') => Some("Canada"),
        ('C', 'H') => Some("Switzerland"),
        ('C', 'L') => Some("Chile"),
        ('C', 'N') => Some("China"),
        ('C', 'O') => Some("Colombia"),
        ('C', 'Z') => Some("Czechia"),
        ('D', 'E') => Some("Germany"),
        ('D', 'K') => Some("Denmark"),
        ('E', 'G') => Some("Egypt"),
        ('E', 'S') => Some("Spain"),
        ('E', 'U') => Some("European Union"),
        ('F', 'I') => Some("Finland"),
        ('F', 'R') => Some("France"),
        ('G', 'B') | ('U', 'K') => Some("United Kingdom"),
        ('G', 'R') => Some("Greece"),
        ('H', 'K') => Some("Hong Kong"),
        ('H', 'R') => Some("Croatia"),
        ('H', 'U') => Some("Hungary"),
        ('I', 'D') => Some("Indonesia"),
        ('I', 'E') => Some("Ireland"),
        ('I', 'L') => Some("Israel"),
        ('I', 'N') => Some("India"),
        ('I', 'S') => Some("Iceland"),
        ('I', 'T') => Some("Italy"),
        ('J', 'P') => Some("Japan"),
        ('K', 'R') => Some("South Korea"),
        ('M', 'X') => Some("Mexico"),
        ('M', 'Y') => Some("Malaysia"),
        ('N', 'G') => Some("Nigeria"),
        ('N', 'L') => Some("Netherlands"),
        ('N', 'O') => Some("Norway"),
        ('N', 'Z') => Some("New Zealand"),
        ('P', 'E') => Some("Peru"),
        ('P', 'H') => Some("Philippines"),
        ('P', 'L') => Some("Poland"),
        ('P', 'T') => Some("Portugal"),
        ('R', 'O') => Some("Romania"),
        ('R', 'S') => Some("Serbia"),
        ('R', 'U') => Some("Russia"),
        ('S', 'A') => Some("Saudi Arabia"),
        ('S', 'E') => Some("Sweden"),
        ('S', 'G') => Some("Singapore"),
        ('S', 'I') => Some("Slovenia"),
        ('S', 'K') => Some("Slovakia"),
        ('T', 'H') => Some("Thailand"),
        ('T', 'R') => Some("Turkey"),
        ('T', 'W') => Some("Taiwan"),
        ('U', 'A') => Some("Ukraine"),
        ('U', 'N') => Some("United Nations"),
        ('U', 'S') => Some("United States"),
        ('V', 'N') => Some("Vietnam"),
        ('Z', 'A') => Some("South Africa"),
        _ => None,
    }
}

fn strip_emoji_modifiers(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|&c| c != '\u{FE0F}' && !('\u{1F3FB}'..='\u{1F3FF}').contains(&c))
        .collect()
}

pub fn unicode_emoji_readable_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(ri) = parse_regional_indicator(trimmed) {
        return Some(match ri {
            RegionalIndicatorKind::Single(letter) => format!("Regional indicator {letter}"),
            RegionalIndicatorKind::FlagPair(a, b) => match flag_country_name(a, b) {
                Some(country) => format!("Flag: {country}"),
                None => format!("Flag: {a}{b}"),
            },
        });
    }
    let norm = strip_emoji_modifiers(trimmed);
    let norm_chars: Vec<char> = norm.chars().collect();
    if norm_chars.len() == 2
        && norm_chars[1] == '\u{20E3}'
        && (norm_chars[0].is_ascii_digit() || matches!(norm_chars[0], '#' | '*'))
    {
        return Some(format!("Keycap {}", norm_chars[0]));
    }
    for &(_, items) in UNICODE_EMOJI_GROUPS {
        for &(shortcode, glyph) in items {
            if glyph == trimmed || strip_emoji_modifiers(glyph) == norm {
                return Some(emoji_aria_label(shortcode));
            }
        }
    }
    let extra = match norm.as_str() {
        "✅" => "Check mark",
        "☑" => "Check box with check",
        "✔" => "Check mark",
        "❌" => "Cross mark",
        "❎" => "Cross mark button",
        "⭐" => "Star",
        "🌟" => "Glowing star",
        "🎉" => "Party popper",
        "🥳" => "Partying face",
        "💯" => "Hundred points",
        "🙏" => "Folded hands",
        "😎" => "Smiling face with sunglasses",
        "🤔" => "Thinking face",
        "😭" => "Loudly crying face",
        "😢" => "Crying face",
        "🥹" => "Face holding back tears",
        "💀" => "Skull",
        "☠" => "Skull and crossbones",
        "👏" => "Clapping hands",
        "💪" => "Flexed biceps",
        "🎮" => "Video game",
        "🎵" => "Musical note",
        "🎶" => "Musical notes",
        "🔗" => "Link",
        "📌" => "Pushpin",
        "✨" => "Sparkles",
        "⚡" => "High voltage",
        "⚠" => "Warning",
        "ℹ" => "Information",
        "◀" | "⬅" => "Previous",
        "▶" | "➡" => "Next",
        "⬆" => "Up arrow",
        "⬇" => "Down arrow",
        "🔄" => "Refresh",
        "🗑" => "Delete",
        "🧡" => "Orange heart",
        "💛" => "Yellow heart",
        "💚" => "Green heart",
        "💙" => "Blue heart",
        "💜" => "Purple heart",
        "🖤" => "Black heart",
        "🤍" => "White heart",
        "🤎" => "Brown heart",
        "💕" => "Two hearts",
        "💞" => "Revolving hearts",
        "💓" => "Beating heart",
        "💗" => "Growing heart",
        "💘" => "Heart with arrow",
        "💝" => "Heart with ribbon",
        "🫶" => "Heart hands",
        "🥰" => "Smiling face with hearts",
        "😘" => "Face blowing a kiss",
        "😁" => "Beaming face with smiling eyes",
        "😆" => "Grinning squinting face",
        "🙂" => "Slightly smiling face",
        "🙃" => "Upside-down face",
        "😇" => "Smiling face with halo",
        "🤩" => "Star-struck",
        "😜" => "Winking face with tongue",
        "🤪" => "Zany face",
        "🤗" => "Hugging face",
        "🤭" => "Face with hand over mouth",
        "🤫" => "Shushing face",
        "😏" => "Smirking face",
        "😬" => "Grimacing face",
        "😌" => "Relieved face",
        "😔" => "Pensive face",
        "😴" => "Sleeping face",
        "🤯" => "Exploding head",
        "😳" => "Flushed face",
        "🥺" => "Pleading face",
        "😮" => "Face with open mouth",
        "😲" => "Astonished face",
        "😤" => "Face with steam from nose",
        "😠" => "Angry face",
        "🤬" => "Face with symbols on mouth",
        "😈" => "Smiling face with horns",
        "💩" => "Pile of poo",
        "👻" => "Ghost",
        "👽" => "Alien",
        "🤖" => "Robot",
        "✌" => "Victory hand",
        "🤞" => "Crossed fingers",
        "🤟" => "Love-you gesture",
        "🤘" => "Sign of the horns",
        "🤙" => "Call me hand",
        "🤝" => "Handshake",
        "👀" => "Eyes",
        "🫡" => "Saluting face",
        "🫠" => "Melting face",
        "🫣" => "Face with peeking eye",
        "🔟" => "Keycap 10",
        "🏳" => "White flag",
        "🏴" => "Black flag",
        "🏁" => "Chequered flag",
        "🚩" => "Triangular flag",
        "🏳\u{200d}🌈" => "Rainbow flag",
        "🏳\u{200d}⚧" => "Transgender flag",
        "🏴\u{200d}☠" => "Pirate flag",
        "🎈" => "Balloon",
        "🎁" => "Wrapped gift",
        "🥇" => "First place medal",
        "🥈" => "Second place medal",
        "🥉" => "Third place medal",
        "🎯" => "Bullseye",
        "🍿" => "Popcorn",
        "👑" => "Crown",
        "💎" => "Gem stone",
        "📢" => "Loudspeaker",
        "📣" => "Megaphone",
        _ => return None,
    };
    Some(extra.into())
}

pub fn emoji_aria_label(name: &str) -> String {
    match name {
        "thumbsup" => "Thumbs up".into(),
        "thumbsdown" => "Thumbs down".into(),
        "ok_hand" => "OK hand".into(),
        "rofl" => "Rolling on the floor laughing".into(),
        "tada" => "Party popper".into(),
        "100" => "Hundred points".into(),
        "x" => "Cross mark".into(),
        _ => {
            let spaced = name.replace('_', " ");
            let mut chars = spaced.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "Emoji".into(),
            }
        }
    }
}

pub fn emoji_cdn_url(id: &str, animated: bool, size: u32) -> String {
    if animated {
        format!("https://cdn.discordapp.com/emojis/{id}.gif?size={size}&quality=lossless")
    } else {
        format!("https://cdn.discordapp.com/emojis/{id}.webp?size={size}&quality=lossless")
    }
}

pub fn emoji_cdn_png_url(id: &str, size: u32) -> String {
    format!("https://cdn.discordapp.com/emojis/{id}.png?size={size}&quality=lossless")
}

pub fn is_custom_emoji_shortcode_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'~'))
}

pub fn lookup_guild_emoji_by_name(s: &AppState, name: &str) -> Option<(String, bool)> {
    if name.is_empty() {
        return None;
    }
    if let Some(ref reply) = s.discord.chat.picker.emojis {
        let active_gid = s.discord.active_guild_id.as_deref();
        if let Some(gid) = active_gid
            && let Some(g) = reply.guilds.iter().find(|g| g.id == gid)
            && let Some(em) = g.emojis.iter().find(|e| e.name == name && !e.id.is_empty())
        {
            return Some((em.id.clone(), em.animated));
        }
        for g in &reply.guilds {
            if let Some(em) = g.emojis.iter().find(|e| e.name == name && !e.id.is_empty()) {
                return Some((em.id.clone(), em.animated));
            }
        }
        for g in &reply.guilds {
            if let Some(em) = g
                .emojis
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(name) && !e.id.is_empty())
            {
                return Some((em.id.clone(), em.animated));
            }
        }
    }
    if let Some(cid) = s.active_chat_channel_id()
        && let Some(msgs) = s.discord.chat.messages_by_channel.get(&cid)
    {
        for m in msgs.iter().rev().take(60) {
            for r in &m.reactions {
                if let Some(id) = r.emoji.id.as_deref().filter(|id| !id.is_empty())
                    && r.emoji
                        .name
                        .as_deref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                {
                    return Some((id.to_string(), r.emoji.animated));
                }
            }
            if let Some(found) = find_component_emoji_by_name(&m.components, name) {
                return Some(found);
            }
        }
    }
    None
}

fn find_component_emoji_by_name(
    comps: &[exo_rpc::DiscordAppComponent],
    name: &str,
) -> Option<(String, bool)> {
    for c in comps {
        if let Some(ref em) = c.emoji
            && let Some(id) = em.id.as_deref().filter(|id| !id.is_empty())
            && em
                .name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        {
            return Some((id.to_string(), em.animated));
        }
        for opt in &c.options {
            if let Some(ref em) = opt.emoji
                && let Some(id) = em.id.as_deref().filter(|id| !id.is_empty())
                && em
                    .name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            {
                return Some((id.to_string(), em.animated));
            }
        }
        if let Some(found) = find_component_emoji_by_name(&c.components, name) {
            return Some(found);
        }
        if let Some(ref acc) = c.accessory
            && let Some(found) = find_component_emoji_by_name(std::slice::from_ref(acc), name)
        {
            return Some(found);
        }
    }
    None
}

pub fn emoji_image_status(
    s: &AppState,
    id: &str,
    animated: bool,
    hovered: bool,
    max_dim: f32,
    cdn_size: u32,
    scale: f32,
) -> RemoteImageStatus {
    let want_anim = animated && s.discord_emoji_should_animate(hovered);
    let mut any_loading = false;
    if want_anim {
        match s.remote_image_status(&emoji_cdn_url(id, true, cdn_size), max_dim, scale) {
            RemoteImageStatus::Loaded(img) => return RemoteImageStatus::Loaded(img),
            RemoteImageStatus::Loading => any_loading = true,
            RemoteImageStatus::Failed => {}
        }
    }
    match s.remote_image_status(&emoji_cdn_url(id, false, cdn_size), max_dim, scale) {
        RemoteImageStatus::Loaded(img) => return RemoteImageStatus::Loaded(img),
        RemoteImageStatus::Loading => return RemoteImageStatus::Loading,
        RemoteImageStatus::Failed => {}
    }
    match s.remote_image_status(&emoji_cdn_png_url(id, cdn_size), max_dim, scale) {
        RemoteImageStatus::Loaded(img) => RemoteImageStatus::Loaded(img),
        RemoteImageStatus::Loading => RemoteImageStatus::Loading,
        RemoteImageStatus::Failed => {
            if any_loading {
                RemoteImageStatus::Loading
            } else {
                RemoteImageStatus::Failed
            }
        }
    }
}

pub fn emoji_image_status_tag(
    s: &AppState,
    id: &str,
    animated: bool,
    hovered: bool,
    max_dim: f32,
    cdn_size: u32,
    scale: f32,
) -> u8 {
    match emoji_image_status(s, id, animated, hovered, max_dim, cdn_size, scale) {
        RemoteImageStatus::Loaded(_) => 1,
        RemoteImageStatus::Loading => 2,
        RemoteImageStatus::Failed => 3,
    }
}

pub fn emoji_inline_pixels(
    s: &AppState,
    id: &str,
    animated: bool,
    hovered: bool,
    px: f32,
    scale: f32,
) -> Option<rune::Pixels> {
    let cdn_sz = if px > 28.0 { 96 } else { 48 };
    match emoji_image_status(s, id, animated, hovered, px, cdn_sz, scale) {
        RemoteImageStatus::Loaded(img) => Some(img.pixels().clone()),
        _ => None,
    }
}

pub fn discord_emoji_el(
    s: &AppState,
    emoji: &exo_rpc::DiscordReactionEmoji,
    size: f32,
    hovered: bool,
    scale: f32,
) -> El {
    let resolved = emoji
        .id
        .as_deref()
        .filter(|id| !id.is_empty())
        .map(|id| (id.to_string(), emoji.animated))
        .or_else(|| {
            emoji
                .name
                .as_deref()
                .filter(|n| is_custom_emoji_shortcode_name(n))
                .and_then(|n| lookup_guild_emoji_by_name(s, n))
        });
    if let Some((id, animated)) = resolved {
        match emoji_image_status(s, &id, animated, hovered, size, 48, scale) {
            RemoteImageStatus::Loaded(img) => {
                return el()
                    .size(size, size)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit);
            }
            RemoteImageStatus::Loading => {
                return el().size(size, size).radius(4.0).fill(subtle_fill());
            }
            RemoteImageStatus::Failed => {
                let fallback = emoji
                    .name
                    .as_deref()
                    .filter(|n| !n.is_empty())
                    .unwrap_or("emoji");
                return text(format!(":{fallback}:"))
                    .font(type_label())
                    .color(fg_muted());
            }
        }
    }
    if let Some(name) = emoji.name.as_deref().filter(|n| !n.is_empty()) {
        if is_custom_emoji_shortcode_name(name) {
            return text(format!(":{name}:"))
                .font(type_label())
                .color(fg_muted());
        }
        if let Some(ri) = parse_regional_indicator(name) {
            return match ri {
                RegionalIndicatorKind::Single(letter) => el()
                    .key(format!("dc-ri-{letter}"))
                    .size(size, size)
                    .radius((size * 0.22).round().max(3.0))
                    .fill(hex(0x3B88C3, 1.0))
                    .center()
                    .child(
                        text(letter.to_string())
                            .font(TextStyle::new((size * 0.66).round().max(10.0), 700.0))
                            .color(Color::WHITE),
                    ),
                RegionalIndicatorKind::FlagPair(a, b) => {
                    let badge_w = (size * 1.28).round().max(size + 4.0);
                    el().key(format!("dc-flag-{a}{b}"))
                        .size(badge_w, size)
                        .radius((size * 0.22).round().max(3.0))
                        .fill(hex(0x2B4C7E, 1.0))
                        .border(1.0, FG.alpha(0.20))
                        .center()
                        .child(
                            text(format!("{a}{b}"))
                                .font(TextStyle::new((size * 0.50).round().max(9.0), 700.0))
                                .color(Color::WHITE),
                        )
                }
            };
        }
        return el().size(size, size).center().child(
            text(name.to_string())
                .font(TextStyle::new((size * 0.88).round().max(13.0), 400.0))
                .color(FG),
        );
    }
    text(":emoji:").font(type_label()).color(fg_muted())
}

pub fn reaction_emoji_el(s: &AppState, emoji: &exo_rpc::DiscordReactionEmoji, scale: f32) -> El {
    reaction_emoji_el_with_hover(s, emoji, false, scale)
}

pub fn reaction_emoji_el_with_hover(
    s: &AppState,
    emoji: &exo_rpc::DiscordReactionEmoji,
    hovered: bool,
    scale: f32,
) -> El {
    discord_emoji_el(s, emoji, 18.0, hovered, scale)
}

pub fn sticker_cdn_url_for_motion(
    id: &str,
    format: i32,
    size: u32,
    animated: bool,
) -> Option<String> {
    match format {
        3 => None,
        4 => {
            if animated {
                Some(format!(
                    "https://media.discordapp.net/stickers/{id}.gif?size={size}"
                ))
            } else {
                Some(format!(
                    "https://media.discordapp.net/stickers/{id}.gif?size={size}&format=webp"
                ))
            }
        }
        2 => {
            if animated {
                Some(format!(
                    "https://media.discordapp.net/stickers/{id}.png?size={size}"
                ))
            } else {
                Some(format!(
                    "https://media.discordapp.net/stickers/{id}.png?size={size}&passthrough=false"
                ))
            }
        }
        _ => Some(format!(
            "https://media.discordapp.net/stickers/{id}.png?size={size}"
        )),
    }
}

fn gif_preview_url(g: &DiscordGif) -> Option<String> {
    let media = exo_rpc::remote_art::classify_picker_gif(
        &g.src,
        g.preview.as_deref(),
        g.gif_src.as_deref(),
        2,
    );
    media.poster_url.or(media.hover_gif_url)
}

pub(crate) fn show_gif_picker_tab(s: &AppState) -> bool {
    if s.status == HostStatus::Connected {
        return true;
    }
    let picker = &s.discord.chat.picker;
    picker.gifs.iter().any(|g| gif_preview_url(g).is_some())
        || picker
            .gif_favorites
            .iter()
            .any(|g| !g.src.trim().is_empty())
}

pub(crate) fn show_sticker_picker_tab(s: &AppState) -> bool {
    if s.status == HostStatus::Connected {
        return true;
    }
    let picker = &s.discord.chat.picker;
    picker.stickers.iter().any(|g| {
        g.stickers.iter().any(|st| {
            st.format != 3
                || picker
                    .sticker_lottie_json
                    .get(&st.id)
                    .is_some_and(Option::is_some)
        })
    })
}

fn tab_pill(key: &str, label: &str, active: bool) -> Chip {
    Chip::new(key, label, active)
}

fn close_expression_picker(s: &mut AppState) {
    s.discord.chat.picker.open_for_composer = false;
    s.discord.chat.picker.open_for_reaction = None;
    s.discord.chat.picker.hovered_gif_key = None;
    s.discord.chat.picker.hovered_sticker_id = None;
    s.discord.chat.picker.gifs_search_due_at = None;
    s.discord.chat.emoji_picker_for = None;
    s.discord.chat.composer_emoji_open = false;
    s.clear_picker_gif_player();
}

pub fn expression_picker_popover(s: &AppState, scale: f32) -> Option<El> {
    let for_composer = s.discord.chat.picker.open_for_composer;
    let for_reaction = s.discord.chat.picker.open_for_reaction.clone();
    if !for_composer && for_reaction.is_none() {
        return None;
    }

    let show_gif = for_composer && show_gif_picker_tab(s);
    let show_sticker = for_composer && show_sticker_picker_tab(s);
    let tab = if for_reaction.is_some() {
        ExpressionTab::Emoji
    } else {
        match s.discord.chat.picker.tab {
            ExpressionTab::Gif if !show_gif => ExpressionTab::Emoji,
            ExpressionTab::Sticker if !show_sticker => ExpressionTab::Emoji,
            other => other,
        }
    };

    let (avail_w, avail_h) = dc_window_bounds(s);
    let picker_w = scaled(420.0).min(avail_w);
    let picker_h = scaled(430.0).min((avail_h - 64.0).max(260.0));
    let inner_w = (picker_w - 24.0).max(200.0);

    let dialog_label = if for_reaction.is_some() {
        "Add reaction"
    } else {
        "Expression picker"
    };

    let mut box_el = apply_glass(
        col()
            .key("dc-expr-picker")
            .role("dialog")
            .label(dialog_label)
            .pin(None, None, Some(12.0), Some(64.0))
            .w(picker_w)
            .h(picker_h)
            .padding(12.0)
            .gap(10.0)
            .radius(RADIUS_PANEL)
            .continuous_corners()
            .clip_rounded(RADIUS_PANEL)
            .hit()
            .cursor(Cursor::Default)
            .transition(picker_pop_transition()),
        ExoGlass::Menu,
    )
    .modal(true, close_expression_picker)
    .modal_live(["top-bar", "dc-composer-emoji"]);

    if for_composer {
        let mut tabs: Vec<El> = Vec::with_capacity(3);
        if show_gif {
            tabs.push(
                tab_pill("dc-exp-gif", "GIFs", tab == ExpressionTab::Gif)
                    .on_press(|s: &mut AppState| s.switch_expression_tab(ExpressionTab::Gif)),
            );
        }
        if show_sticker {
            tabs.push(
                tab_pill("dc-exp-sticker", "Stickers", tab == ExpressionTab::Sticker)
                    .on_press(|s: &mut AppState| s.switch_expression_tab(ExpressionTab::Sticker)),
            );
        }
        tabs.push(
            tab_pill("dc-exp-emoji", "Emoji", tab == ExpressionTab::Emoji)
                .on_press(|s: &mut AppState| s.switch_expression_tab(ExpressionTab::Emoji)),
        );
        box_el = box_el.child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(chip_row(tabs))
                .child(
                    IconBtn::quiet("dc-exp-close", "Close", icon_close(13.0, fg_muted()))
                        .compact()
                        .on_press(close_expression_picker),
                ),
        );
    } else {
        box_el = box_el.child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Add reaction").font(type_section()).color(FG))
                .child(
                    IconBtn::quiet("dc-exp-close", "Close", icon_close(13.0, fg_muted()))
                        .compact()
                        .on_press(close_expression_picker),
                ),
        );
    }

    let search_placeholder = match tab {
        ExpressionTab::Emoji => "Search emoji",
        ExpressionTab::Gif => "Search GIFs",
        ExpressionTab::Sticker => "Search stickers",
    };

    box_el = box_el.child(
        row()
            .w_full()
            .h(34.0)
            .px(10.0)
            .gap(8.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .fill(glass_control_fill())
            .border(1.0, glass_rim())
            .child(icon_search(13.0, fg_muted()))
            .child(
                text_input(&s.discord.chat.picker.query, type_small())
                    .key("dc-exp-search")
                    .label(search_placeholder)
                    .autofocus()
                    .grow(1.0)
                    .single_line()
                    .color(FG)
                    .placeholder(search_placeholder, fg_muted())
                    .on_edit(edit_access(move |s: &mut AppState| {
                        if tab == ExpressionTab::Gif {
                            s.schedule_gif_search();
                        }
                        &mut s.discord.chat.picker.query
                    }))
                    .on_submit(move |s: &mut AppState, _| {
                        if tab == ExpressionTab::Gif {
                            let q = s.discord.chat.picker.query.text.trim().to_string();
                            s.search_discord_gifs(if q.is_empty() { None } else { Some(&q) });
                        }
                    }),
            ),
    );

    match tab {
        ExpressionTab::Emoji => {
            box_el = box_el.child(emoji_tab_body(s, for_reaction.as_deref(), inner_w, scale));
            box_el = box_el.child(emoji_footer_bar(s, scale));
        }
        ExpressionTab::Gif => {
            box_el = box_el.child(gif_tab_body(s, scale));
        }
        ExpressionTab::Sticker => {
            box_el = box_el.child(sticker_tab_body(s, inner_w, scale));
        }
    }

    Some(box_el)
}

#[derive(Clone)]
struct CustomEmojiRowItem {
    id: String,
    name: String,
    animated: bool,
    native: bool,
}

#[derive(Clone)]
enum EmojiVirtualRow {
    Header {
        key: String,
        title: String,
    },
    Unicode {
        key: String,
        is_fav_section: bool,
        items: Vec<(&'static str, &'static str)>,
    },
    Custom {
        key: String,
        is_fav_section: bool,
        items: Vec<CustomEmojiRowItem>,
    },
}

impl EmojiVirtualRow {
    fn key(&self) -> &str {
        match self {
            Self::Header { key, .. } | Self::Unicode { key, .. } | Self::Custom { key, .. } => key,
        }
    }
}

fn find_custom_emoji_by_id(s: &AppState, id: &str) -> Option<CustomEmojiRowItem> {
    let data = s.discord.chat.picker.emojis.as_ref()?;
    for guild in &data.guilds {
        for em in &guild.emojis {
            if em.id == id {
                return Some(CustomEmojiRowItem {
                    id: em.id.clone(),
                    name: em.name.clone(),
                    animated: em.animated,
                    native: em.native,
                });
            }
        }
    }
    None
}

fn resolve_preview_emoji(
    s: &AppState,
) -> (String, String, Option<&'static str>, Option<(String, bool)>) {
    if let Some(ref hovered) = s.discord.chat.picker.hovered_name {
        if let Some(ch) = unicode_char_by_name(hovered) {
            return (hovered.clone(), hovered.clone(), Some(ch), None);
        }
        if let Some(em) = find_custom_emoji_by_id(s, hovered) {
            return (em.id.clone(), em.name, None, Some((em.id, em.animated)));
        }
        return (hovered.clone(), hovered.clone(), None, None);
    }
    if let Some(first_fav) = s.discord.chat.picker.emoji_favorites.first() {
        if let Some(ch) = unicode_char_by_name(first_fav) {
            return (first_fav.clone(), first_fav.clone(), Some(ch), None);
        }
        if let Some(em) = find_custom_emoji_by_id(s, first_fav) {
            return (em.id.clone(), em.name, None, Some((em.id, em.animated)));
        }
    }
    ("grinning".into(), "grinning".into(), Some("😀"), None)
}

fn emoji_footer_bar(s: &AppState, scale: f32) -> El {
    let (fav_key, display_name, glyph, custom_preview) = resolve_preview_emoji(s);
    let is_fav = s
        .discord
        .chat
        .picker
        .emoji_favorites
        .iter()
        .any(|k| k == &fav_key);
    let star_label = if is_fav {
        format!("Remove {} from favorites", emoji_aria_label(&display_name))
    } else {
        format!("Favorite {}", emoji_aria_label(&display_name))
    };

    let mut left = row().grow(1.0).min_w(0.0).gap(6.0).center_y();
    if let Some(ch) = glyph {
        left = left.child(text(ch).font(type_body()).color(FG));
    } else if let Some((cid, animated)) = custom_preview {
        let animate = animated && s.discord_emoji_should_animate(true);
        let img = if animate {
            s.remote_image_sized(&emoji_cdn_url(&cid, true, 48), 22.0, scale)
                .or_else(|| s.remote_image_sized(&emoji_cdn_url(&cid, false, 48), 22.0, scale))
        } else {
            s.remote_image_sized(&emoji_cdn_url(&cid, false, 48), 22.0, scale)
        };
        if let Some(img) = img {
            left = left.child(
                el().size(20.0, 20.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        }
    }
    left = left.child(
        text(format!(":{display_name}:"))
            .font(type_small())
            .color(FG)
            .truncate(),
    );

    row()
        .key("dc-exp-footer")
        .w_full()
        .h(30.0)
        .px(4.0)
        .gap(8.0)
        .justify_between()
        .center_y()
        .child(left)
        .child(
            text("Press F to favorite")
                .font(type_label())
                .color(fg_muted()),
        )
        .child(
            IconBtn::quiet(
                "dc-exp-fav-toggle",
                star_label,
                if is_fav {
                    icon_star_filled(14.0, good())
                } else {
                    icon_star(14.0, FG)
                },
            )
            .compact()
            .checked(is_fav)
            .on_press(move |s: &mut AppState| s.toggle_emoji_favorite(&fav_key)),
        )
}

fn build_emoji_virtual_rows(s: &AppState, cols: usize) -> Vec<EmojiVirtualRow> {
    let q = s.discord.chat.picker.query.text.trim().to_lowercase();
    let mut rows = Vec::new();

    if q.is_empty() && !s.discord.chat.picker.emoji_favorites.is_empty() {
        let mut fav_uni = Vec::new();
        let mut fav_custom = Vec::new();
        for key in &s.discord.chat.picker.emoji_favorites {
            if let Some(ch) = unicode_char_by_name(key) {
                fav_uni.push((
                    UNICODE_EMOJI_GROUPS
                        .iter()
                        .flat_map(|(_, list)| list.iter())
                        .find(|&&(n, _)| n == key)
                        .map(|&(n, _)| n)
                        .unwrap_or("star"),
                    ch,
                ));
            } else if let Some(em) = find_custom_emoji_by_id(s, key) {
                fav_custom.push(em);
            }
        }
        if !fav_uni.is_empty() || !fav_custom.is_empty() {
            rows.push(EmojiVirtualRow::Header {
                key: "dc-erow-hdr-fav".into(),
                title: "Favorites".into(),
            });
            for (ci, chunk) in fav_uni.chunks(cols).enumerate() {
                rows.push(EmojiVirtualRow::Unicode {
                    key: format!("dc-erow-fav-u-{ci}"),
                    is_fav_section: true,
                    items: chunk.to_vec(),
                });
            }
            for (ci, chunk) in fav_custom.chunks(cols).enumerate() {
                rows.push(EmojiVirtualRow::Custom {
                    key: format!("dc-erow-fav-c-{ci}"),
                    is_fav_section: true,
                    items: chunk.to_vec(),
                });
            }
        }
    }

    if let Some(ref data) = s.discord.chat.picker.emojis {
        for (gi, guild) in data.guilds.iter().enumerate() {
            let matching: Vec<CustomEmojiRowItem> = guild
                .emojis
                .iter()
                .filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q))
                .map(|em| CustomEmojiRowItem {
                    id: em.id.clone(),
                    name: em.name.clone(),
                    animated: em.animated,
                    native: em.native,
                })
                .collect();
            if matching.is_empty() {
                continue;
            }
            rows.push(EmojiVirtualRow::Header {
                key: format!("dc-erow-hdr-g-{gi}-{}", guild.id),
                title: guild.name.clone(),
            });
            for (ci, chunk) in matching.chunks(cols).enumerate() {
                rows.push(EmojiVirtualRow::Custom {
                    key: format!("dc-erow-g-{gi}-{ci}"),
                    is_fav_section: false,
                    items: chunk.to_vec(),
                });
            }
        }
    }

    for (gi, (group_name, emojis)) in UNICODE_EMOJI_GROUPS.iter().enumerate() {
        let matching: Vec<(&'static str, &'static str)> = emojis
            .iter()
            .copied()
            .filter(|(name, ch)| q.is_empty() || name.contains(&q) || ch.contains(&q))
            .collect();
        if matching.is_empty() {
            continue;
        }
        rows.push(EmojiVirtualRow::Header {
            key: format!("dc-erow-hdr-u-{gi}"),
            title: (*group_name).to_string(),
        });
        for (ci, chunk) in matching.chunks(cols).enumerate() {
            rows.push(EmojiVirtualRow::Unicode {
                key: format!("dc-erow-u-{gi}-{ci}"),
                is_fav_section: false,
                items: chunk.to_vec(),
            });
        }
    }

    rows
}

fn render_emoji_virtual_row(
    s: &AppState,
    entry: &EmojiVirtualRow,
    reacting_msg_id: Option<&str>,
    active_cid: &str,
    scale: f32,
) -> El {
    match entry {
        EmojiVirtualRow::Header { key, title } => row()
            .key(key.clone())
            .w_full()
            .h(24.0)
            .pt(6.0)
            .center_y()
            .child(text(title.clone()).font(type_label()).color(fg_muted())),
        EmojiVirtualRow::Unicode {
            key,
            is_fav_section,
            items,
        } => {
            let mut r = row().key(key.clone()).w_full().pb(4.0).gap(4.0);
            for &(name, ch) in items {
                let is_fav = s
                    .discord
                    .chat
                    .picker
                    .emoji_favorites
                    .iter()
                    .any(|k| k == name);
                r = r.child(unicode_emoji_tile(
                    name,
                    ch,
                    reacting_msg_id,
                    active_cid,
                    *is_fav_section,
                    is_fav,
                ));
            }
            r
        }
        EmojiVirtualRow::Custom {
            key,
            is_fav_section,
            items,
        } => {
            let mut r = row().key(key.clone()).w_full().pb(4.0).gap(4.0);
            for em in items {
                let is_fav = s
                    .discord
                    .chat
                    .picker
                    .emoji_favorites
                    .iter()
                    .any(|k| k == &em.id);
                r = r.child(custom_emoji_tile(
                    s,
                    em,
                    reacting_msg_id,
                    active_cid,
                    *is_fav_section,
                    is_fav,
                    scale,
                ));
            }
            r
        }
    }
}

fn custom_emoji_tile(
    s: &AppState,
    em: &CustomEmojiRowItem,
    reacting_msg_id: Option<&str>,
    active_cid: &str,
    is_fav_section: bool,
    is_fav: bool,
    scale: f32,
) -> El {
    let locked = !em.native;
    let is_hovered = s.discord.chat.picker.hovered_name.as_deref() == Some(em.id.as_str());
    let em_key = em.id.clone();
    let em_name = em.name.clone();
    let em_text = format!(
        "<{}:{}:{}>",
        if em.animated { "a" } else { "" },
        em.name,
        em.id
    );
    let reaction_key = format!("{}:{}", em.name, em.id);
    let reacting = reacting_msg_id.map(str::to_string);
    let cid_c = active_cid.to_string();
    let prefix = if is_fav_section { "fav" } else { "custom" };

    let mut btn = el()
        .key(format!("dc-cem-{prefix}-{}", em.id))
        .size(34.0, 34.0)
        .radius(8.0)
        .role("button")
        .label(emoji_aria_label(&em_name))
        .disabled(locked)
        .focusable(!locked)
        .opacity(if locked { DISABLED_ALPHA } else { 1.0 })
        .cursor(if locked {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .center()
        .hit()
        .motion(SPRING_QUICK);

    match emoji_image_status(s, &em.id, em.animated, is_hovered, 26.0, 48, scale) {
        RemoteImageStatus::Loaded(img) => {
            btn = btn.child(
                el().size(26.0, 26.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        }
        RemoteImageStatus::Loading => {
            btn = btn.child(el().size(24.0, 24.0).radius(6.0).fill(subtle_fill()));
        }
        RemoteImageStatus::Failed => {
            btn = btn.child(
                text(format!(":{}:", em.name))
                    .font(type_label())
                    .color(fg_muted())
                    .w_full()
                    .truncate(),
            );
        }
    }

    if !locked {
        let fav_k = em_key.clone();
        let key_fav = em_key.clone();
        let hover_k = em_key.clone();
        btn = btn
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .on_hover_change(move |s: &mut AppState, on, _| {
                if on {
                    s.discord.chat.picker.hovered_name = Some(hover_k.clone());
                } else if s.discord.chat.picker.hovered_name.as_deref() == Some(hover_k.as_str()) {
                    s.discord.chat.picker.hovered_name = None;
                }
            })
            .on_key(move |s: &mut AppState, ev, _| {
                if matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f") || t == "*") {
                    s.toggle_emoji_favorite(&key_fav);
                    true
                } else {
                    false
                }
            })
            .on_press(move |s: &mut AppState| {
                s.note_emoji_use(&em_key, reacting.is_some());
                if let Some(ref mid) = reacting {
                    s.toggle_discord_reaction(&cid_c, mid, &reaction_key, false);
                } else {
                    s.discord.chat.composer.text.push_str(&em_text);
                    let end = s.discord.chat.composer.text.len();
                    s.discord.chat.composer.anchor = end;
                    s.discord.chat.composer.focus = end;
                    close_expression_picker(s);
                }
                s.discord.chat.picker.hovered_name = Some(em_key.clone());
            })
            .on_secondary_press(move |s: &mut AppState, _, _| {
                s.toggle_emoji_favorite(&fav_k);
            });
        if is_fav {
            btn = btn.child(
                el().pin(None, Some(2.0), Some(2.0), None)
                    .size(5.0, 5.0)
                    .radius(2.5)
                    .fill(good()),
            );
        }
    } else {
        btn = btn.child(
            text(format!(":{}", em.name.chars().take(3).collect::<String>()))
                .font(type_label())
                .color(fg_muted()),
        );
    }

    btn
}

fn emoji_tab_body(s: &AppState, reacting_msg_id: Option<&str>, inner_w: f32, scale: f32) -> El {
    let cols = ((inner_w + 4.0) / 38.0).floor().clamp(4.0, 10.0) as usize;
    let rows = Rc::new(build_emoji_virtual_rows(s, cols));
    if rows.is_empty() {
        return el()
            .key("dc-exp-scroll")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .py(24.0)
            .center()
            .child(text("No emoji match.").font(type_small()).color(fg_muted()));
    }

    let count = rows.len();
    let rows_for_keys = Rc::clone(&rows);
    let rows_for_build = Rc::clone(&rows);
    let reacting_owned = reacting_msg_id.map(str::to_string);
    let active_cid = s.active_chat_channel_id().unwrap_or_default();

    col()
        .key("dc-exp-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade())
        .child(
            col()
                .key("dc-exp-emoji-rows")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    38.0,
                    move |_: &AppState, i| Cow::Owned(rows_for_keys[i].key().to_string()),
                    move |s: &AppState, i| {
                        render_emoji_virtual_row(
                            s,
                            &rows_for_build[i],
                            reacting_owned.as_deref(),
                            &active_cid,
                            scale,
                        )
                    },
                ),
        )
}

fn unicode_emoji_tile(
    name: &str,
    ch: &str,
    reacting_msg_id: Option<&str>,
    active_cid: &str,
    is_fav_section: bool,
    is_fav: bool,
) -> El {
    let key_prefix = if is_fav_section { "fav" } else { "uni" };
    let name_s = name.to_string();
    let hover_s = name.to_string();
    let ch_s = ch.to_string();
    let fav_key = name.to_string();
    let key_fav = name.to_string();
    let reacting = reacting_msg_id.map(str::to_string);
    let cid_c = active_cid.to_string();
    let mut tile = el()
        .key(format!("dc-uem-{key_prefix}-{name}"))
        .role("button")
        .label(emoji_aria_label(name))
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .size(34.0, 34.0)
        .radius(8.0)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .cursor(Cursor::Pointer)
        .center()
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .on_hover(move |s: &mut AppState| {
            s.discord.chat.picker.hovered_name = Some(hover_s.clone());
        })
        .on_key(move |s: &mut AppState, ev, _| {
            if matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f") || t == "*") {
                s.toggle_emoji_favorite(&key_fav);
                true
            } else {
                false
            }
        })
        .on_press(move |s: &mut AppState| {
            s.note_emoji_use(&name_s, reacting.is_some());
            if let Some(ref mid) = reacting {
                s.toggle_discord_reaction(&cid_c, mid, &ch_s, false);
            } else {
                s.discord.chat.composer.text.push_str(&ch_s);
                let end = s.discord.chat.composer.text.len();
                s.discord.chat.composer.anchor = end;
                s.discord.chat.composer.focus = end;
                close_expression_picker(s);
            }
            s.discord.chat.picker.hovered_name = Some(name_s.clone());
        })
        .on_secondary_press(move |s: &mut AppState, _, _| {
            s.toggle_emoji_favorite(&fav_key);
        })
        .child(text(ch).font(type_body()).color(FG));
    if is_fav {
        tile = tile.child(
            el().pin(None, Some(2.0), Some(2.0), None)
                .size(5.0, 5.0)
                .radius(2.5)
                .fill(good()),
        );
    }
    tile
}

#[derive(Clone)]
struct GifRowItem {
    idx: usize,
    key: String,
    url: String,
    raw_src: String,
    poster: Option<String>,
    hover_video: Option<String>,
    hover_gif: Option<String>,
    title: String,
    width: u32,
    height: u32,
}

fn render_gif_card(s: &AppState, item: &GifRowItem, starred: bool, scale: f32) -> El {
    let url_pick = item.url.clone();
    let url_star = item.url.clone();
    let src_star = item.raw_src.clone();
    let gw = item.width;
    let gh = item.height;
    let hovered = s.discord.chat.picker.hovered_gif_key.as_deref() == Some(item.key.as_str());
    let can_animate = hovered && s.chrome.window_focused && !s.discord_reduce_motion();

    let poster_status = item
        .poster
        .as_deref()
        .map(|u| s.remote_image_status(u, 190.0, scale));
    let poster_img = match &poster_status {
        Some(RemoteImageStatus::Loaded(img)) => Some(img.clone()),
        _ => None,
    };
    let poster_failed = matches!(poster_status, Some(RemoteImageStatus::Failed));

    let hover_key = item.key.clone();
    let mut card_btn = el()
        .key(format!("dc-gif-{}", item.idx))
        .role("button")
        .label(item.title.clone())
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .w_full()
        .h(124.0)
        .radius(RADIUS_SMALL)
        .clip_rounded(RADIUS_SMALL)
        .fill(subtle_fill())
        .border(1.0, hairline())
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .cursor(Cursor::Pointer)
        .hit()
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .on_hover_change(move |s: &mut AppState, on, _| {
            if on {
                s.discord.chat.picker.hovered_gif_key = Some(hover_key.clone());
            } else if s.discord.chat.picker.hovered_gif_key.as_deref() == Some(hover_key.as_str()) {
                s.discord.chat.picker.hovered_gif_key = None;
                s.clear_picker_gif_player();
            }
        })
        .on_press(move |s: &mut AppState| s.send_direct_gif(&url_pick));

    let mut rendered_media = false;
    if can_animate {
        if let Some(ref vurl) = item.hover_video
            && let Some(player) = s.acquire_picker_gif_player(&item.key, vurl)
            && !matches!(player.state(), PlayerState::Failed(_))
        {
            let mut vid = el().w_full().h_full().video(&player, SurfaceFit::Fill);
            if let Some(ref pimg) = poster_img {
                vid = vid.video_poster(pimg.pixels().clone());
            }
            card_btn = card_btn.child(vid);
            rendered_media = true;
        }
        if !rendered_media
            && let Some(ref gurl) = item.hover_gif
            && let Some(img) = s.remote_image_sized(gurl, 190.0, scale)
        {
            card_btn = card_btn.pixels_fit(img.pixels(), SurfaceFit::Fill);
            rendered_media = true;
        }
    }
    if !rendered_media {
        if let Some(ref pimg) = poster_img {
            card_btn = card_btn.pixels_fit(pimg.pixels(), SurfaceFit::Fill);
            rendered_media = true;
        } else if let Some(ref gurl) = item.hover_gif
            && item.poster.is_none()
            && let Some(img) = s.remote_image_sized(gurl, 190.0, scale)
        {
            let still = s.static_frame_pixels(&img);
            card_btn = card_btn.pixels_fit(&still, SurfaceFit::Fill);
            rendered_media = true;
        }
    }

    if !rendered_media {
        if poster_failed {
            let retry_poster = item.poster.clone();
            let retry_gif = item.hover_gif.clone();
            card_btn = card_btn.center().child(
                col()
                    .gap(4.0)
                    .center()
                    .px(8.0)
                    .child(
                        text(item.title.clone())
                            .font(type_label())
                            .color(fg_muted())
                            .truncate(),
                    )
                    .child(
                        Btn::secondary(format!("dc-gif-retry-{}", item.idx), "Retry").on_press(
                            move |s: &mut AppState| {
                                if let Some(ref p) = retry_poster {
                                    s.retry_remote_image(p, 190.0);
                                }
                                if let Some(ref g) = retry_gif {
                                    s.retry_remote_image(g, 190.0);
                                }
                            },
                        ),
                    ),
            );
        } else {
            card_btn = card_btn.center().child(
                text(if item.title.is_empty() {
                    "GIF".to_string()
                } else {
                    item.title.clone()
                })
                .font(type_label())
                .color(fg_muted())
                .px(8.0)
                .truncate(),
            );
        }
    }

    let star_btn = el()
        .key(format!("dc-gif-star-{}", item.idx))
        .pin(None, Some(6.0), Some(6.0), None)
        .role("button")
        .label_static(if starred {
            "Remove GIF from favorites"
        } else {
            "Favorite GIF"
        })
        .checked(starred)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .size(26.0, 26.0)
        .radius(13.0)
        .fill(BG.alpha(0.86))
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .center()
        .cursor(Cursor::Pointer)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .on_press(move |s: &mut AppState| {
            s.toggle_gif_favorite(&url_star, &src_star, gw, gh);
        })
        .child(if starred {
            icon_star_filled(13.0, good())
        } else {
            icon_star(13.0, FG)
        });

    el().grow(1.0)
        .min_w(0.0)
        .h(124.0)
        .child(card_btn)
        .child(star_btn)
}

fn gif_tab_body(s: &AppState, scale: f32) -> El {
    let searching = !s.discord.chat.picker.query.text.trim().is_empty();
    let on_favorites = s.discord.chat.picker.gif_tab == GifTab::Favorites && !searching;

    let mut root = col().grow(1.0).w_full().min_h(0.0).gap(8.0);
    root = root.child(chip_row([
        tab_pill(
            "dc-gif-trending",
            "Trending",
            s.discord.chat.picker.gif_tab == GifTab::Trending,
        )
        .on_press(|s: &mut AppState| {
            s.discord.chat.picker.gif_tab = GifTab::Trending;
            s.discord.chat.picker.query = TextEdit::default();
            s.discord.chat.picker.hovered_gif_key = None;
            s.clear_picker_gif_player();
            s.search_discord_gifs(None);
        }),
        tab_pill(
            "dc-gif-favs",
            "Favorites",
            s.discord.chat.picker.gif_tab == GifTab::Favorites,
        )
        .on_press(|s: &mut AppState| {
            s.discord.chat.picker.gif_tab = GifTab::Favorites;
            s.discord.chat.picker.query = TextEdit::default();
            s.discord.chat.picker.hovered_gif_key = None;
            s.clear_picker_gif_player();
            s.ensure_gif_favorites_loaded();
        }),
    ]));

    let items: Vec<GifRowItem> = if on_favorites {
        s.discord
            .chat
            .picker
            .gif_favorites
            .iter()
            .filter(|g| !g.src.trim().is_empty())
            .enumerate()
            .map(|(idx, g)| {
                let media = exo_rpc::remote_art::classify_picker_gif(&g.src, None, None, g.format);
                GifRowItem {
                    idx,
                    key: format!("fav:{}:{}", idx, g.url),
                    url: g.url.clone(),
                    raw_src: g.src.clone(),
                    poster: media.poster_url,
                    hover_video: media.hover_video_url,
                    hover_gif: media.hover_gif_url,
                    title: "Favorite GIF".into(),
                    width: g.width,
                    height: g.height,
                }
            })
            .collect()
    } else {
        s.discord
            .chat
            .picker
            .gifs
            .iter()
            .filter(|g| {
                !g.src.trim().is_empty()
                    || g.preview.as_deref().is_some_and(|u| !u.trim().is_empty())
                    || g.gif_src.as_deref().is_some_and(|u| !u.trim().is_empty())
            })
            .enumerate()
            .map(|(idx, g)| {
                let media = exo_rpc::remote_art::classify_picker_gif(
                    &g.src,
                    g.preview.as_deref(),
                    g.gif_src.as_deref(),
                    2,
                );
                let raw_src = if !g.src.trim().is_empty() {
                    g.src.clone()
                } else {
                    g.gif_src
                        .clone()
                        .or_else(|| g.preview.clone())
                        .unwrap_or_default()
                };
                GifRowItem {
                    idx,
                    key: format!("gif:{}:{}", idx, g.url),
                    url: g.url.clone(),
                    raw_src,
                    poster: media.poster_url,
                    hover_video: media.hover_video_url,
                    hover_gif: media.hover_gif_url,
                    title: g.title.clone().unwrap_or_else(|| "GIF".into()),
                    width: g.width,
                    height: g.height,
                }
            })
            .collect()
    };

    if s.discord.chat.picker.gifs_loading && items.is_empty() {
        return root.child(
            el().grow(1.0)
                .w_full()
                .py(24.0)
                .center()
                .child(text("Loading GIFs…").font(type_small()).color(fg_muted())),
        );
    }

    if items.is_empty() {
        if !on_favorites && let Some(ref err) = s.discord.chat.picker.gifs_error {
            return root.child(
                col()
                    .grow(1.0)
                    .w_full()
                    .py(24.0)
                    .gap(10.0)
                    .center()
                    .child(text(err.clone()).font(type_small()).color(bad()))
                    .child(Btn::secondary("dc-gif-reload", "Retry").on_press(
                        |s: &mut AppState| {
                            let q = s.discord.chat.picker.query.text.trim().to_string();
                            s.search_discord_gifs(if q.is_empty() { None } else { Some(&q) });
                        },
                    )),
            );
        }
        let empty = if on_favorites {
            "Star a GIF to keep it here."
        } else if searching {
            "No GIFs found."
        } else {
            "Nothing trending right now."
        };
        return root.child(
            el().grow(1.0)
                .w_full()
                .py(24.0)
                .center()
                .child(text(empty).font(type_small()).color(fg_muted())),
        );
    }

    let pairs: Rc<Vec<Vec<GifRowItem>>> =
        Rc::new(items.chunks(2).map(|chunk| chunk.to_vec()).collect());
    let count = pairs.len();
    let pairs_keys = Rc::clone(&pairs);
    let pairs_build = Rc::clone(&pairs);
    let pairs_vis = Rc::clone(&pairs);

    root.child(
        col()
            .key("dc-gif-scroll")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(dc_scroll_fade())
            .child(
                col()
                    .key("dc-gif-rows")
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        count,
                        130.0,
                        move |_: &AppState, i| {
                            let first_url =
                                pairs_keys[i].first().map(|g| g.url.as_str()).unwrap_or("");
                            Cow::Owned(format!("dc-gif-row-{i}-{first_url}"))
                        },
                        move |s: &AppState, i| {
                            let starred: HashSet<&str> = s
                                .discord
                                .chat
                                .picker
                                .gif_favorites
                                .iter()
                                .map(|g| g.url.as_str())
                                .collect();
                            let pair = &pairs_build[i];
                            let mut r = row().w_full().pb(6.0).gap(6.0);
                            for item in pair {
                                r = r.child(render_gif_card(
                                    s,
                                    item,
                                    starred.contains(item.url.as_str()),
                                    scale,
                                ));
                            }
                            if pair.len() == 1 {
                                r = r.child(el().grow(1.0).min_w(0.0));
                            }
                            r
                        },
                    )
                    .on_visible_rows(move |s: &mut AppState, range| {
                        if s.discord.chat.gif_pool.borrow().picker_player.is_none() {
                            return false;
                        }
                        let start = range.start.min(pairs_vis.len());
                        let end = range.end.min(pairs_vis.len());
                        let visible_keys: HashSet<&str> = pairs_vis[start..end]
                            .iter()
                            .flat_map(|pair| pair.iter().map(|g| g.key.as_str()))
                            .collect();
                        if s.discord
                            .chat
                            .gif_pool
                            .borrow_mut()
                            .prune_picker_outside_keys(&visible_keys)
                            && s.discord
                                .chat
                                .picker
                                .hovered_gif_key
                                .as_deref()
                                .is_some_and(|k| !visible_keys.contains(k))
                        {
                            s.discord.chat.picker.hovered_gif_key = None;
                        }
                        false
                    }),
            ),
    )
}

#[derive(Clone)]
struct StickerRowItem {
    id: String,
    name: String,
    format: i32,
    usable: bool,
}

#[derive(Clone)]
enum StickerVirtualRow {
    Header {
        key: String,
        title: String,
    },
    Row {
        key: String,
        is_fav_section: bool,
        items: Vec<StickerRowItem>,
    },
}

impl StickerVirtualRow {
    fn key(&self) -> &str {
        match self {
            Self::Header { key, .. } | Self::Row { key, .. } => key,
        }
    }
}

fn sticker_visible_in_picker(s: &AppState, st_id: &str, format: i32) -> bool {
    if format != 3 {
        return true;
    }
    s.status == HostStatus::Connected
        || s.discord
            .chat
            .picker
            .sticker_lottie_json
            .get(st_id)
            .is_some_and(Option::is_some)
}

fn build_sticker_virtual_rows(s: &AppState, cols: usize) -> Vec<StickerVirtualRow> {
    let q = s.discord.chat.picker.query.text.trim().to_lowercase();
    let mut rows = Vec::new();

    if q.is_empty() && !s.discord.chat.picker.sticker_favorites.is_empty() {
        let mut favs = Vec::new();
        for fav_id in &s.discord.chat.picker.sticker_favorites {
            for group in &s.discord.chat.picker.stickers {
                if let Some(st) = group
                    .stickers
                    .iter()
                    .find(|st| &st.id == fav_id && sticker_visible_in_picker(s, &st.id, st.format))
                {
                    favs.push(StickerRowItem {
                        id: st.id.clone(),
                        name: st.name.clone(),
                        format: st.format,
                        usable: group.usable,
                    });
                    break;
                }
            }
        }
        if !favs.is_empty() {
            rows.push(StickerVirtualRow::Header {
                key: "dc-strow-hdr-fav".into(),
                title: "Favorites".into(),
            });
            for (ci, chunk) in favs.chunks(cols).enumerate() {
                rows.push(StickerVirtualRow::Row {
                    key: format!("dc-strow-fav-{ci}"),
                    is_fav_section: true,
                    items: chunk.to_vec(),
                });
            }
        }
    }

    for (gi, group) in s.discord.chat.picker.stickers.iter().enumerate() {
        let matching: Vec<StickerRowItem> = group
            .stickers
            .iter()
            .filter(|st| {
                sticker_visible_in_picker(s, &st.id, st.format)
                    && (q.is_empty() || st.name.to_lowercase().contains(&q))
            })
            .map(|st| StickerRowItem {
                id: st.id.clone(),
                name: st.name.clone(),
                format: st.format,
                usable: group.usable,
            })
            .collect();
        if matching.is_empty() {
            continue;
        }
        let header = if group.usable {
            group.name.clone()
        } else {
            format!("{} · Nitro", group.name)
        };
        rows.push(StickerVirtualRow::Header {
            key: format!("dc-strow-hdr-{gi}-{}", group.id),
            title: header,
        });
        for (ci, chunk) in matching.chunks(cols).enumerate() {
            rows.push(StickerVirtualRow::Row {
                key: format!("dc-strow-{gi}-{ci}"),
                is_fav_section: false,
                items: chunk.to_vec(),
            });
        }
    }

    rows
}

fn render_sticker_tile(
    s: &AppState,
    st: &StickerRowItem,
    is_fav_section: bool,
    is_fav: bool,
    scale: f32,
) -> El {
    let locked = !st.usable;
    let st_id = st.id.clone();
    let fav_id = st.id.clone();
    let key_fav_id = st.id.clone();
    let star_id = st.id.clone();
    let hover_id = st.id.clone();
    let prefix = if is_fav_section { "fav-" } else { "" };
    let hovered = s.discord.chat.picker.hovered_sticker_id.as_deref() == Some(st.id.as_str());
    let animate = matches!(st.format, 2 | 4) && s.discord_sticker_should_animate(hovered);

    let mut tile = col()
        .key(format!("dc-st-{prefix}{}", st.id))
        .role("button")
        .label(st.name.clone())
        .disabled(locked)
        .focusable(!locked)
        .w(88.0)
        .padding(6.0)
        .gap(4.0)
        .center()
        .radius(RADIUS_SMALL)
        .fill(subtle_fill())
        .opacity(if locked { DISABLED_ALPHA } else { 1.0 })
        .cursor(if locked {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .hit()
        .motion(SPRING_QUICK);

    if st.format == 3 {
        s.queue_lottie_sticker_fetch(&st.id);
        if let Some(shape) = s.lottie_sticker_shape(&st.id) {
            tile = tile.child(canvas(shape).size(64.0, 64.0));
        } else {
            tile = tile.child(
                el().size(64.0, 64.0)
                    .radius(8.0)
                    .fill(BG)
                    .border(1.0, hairline())
                    .center()
                    .child(text("Sticker").font(type_label()).color(fg_muted())),
            );
        }
    } else {
        let still_url = sticker_cdn_url_for_motion(&st.id, st.format, 96, false);
        let anim_url = animate
            .then(|| sticker_cdn_url_for_motion(&st.id, st.format, 96, true))
            .flatten();
        let img = anim_url
            .as_deref()
            .and_then(|u| s.remote_image_sized(u, 64.0, scale))
            .or_else(|| {
                still_url
                    .as_deref()
                    .and_then(|u| s.remote_image_sized(u, 64.0, scale))
            });
        if let Some(img) = img {
            tile = tile.child(
                el().size(64.0, 64.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        } else {
            tile = tile.child(
                el().size(64.0, 64.0)
                    .radius(8.0)
                    .fill(BG)
                    .border(1.0, hairline())
                    .center()
                    .child(text("Sticker").font(type_label()).color(fg_muted())),
            );
        }
    }

    tile = tile.child(
        text(st.name.clone())
            .font(type_label())
            .color(fg_muted())
            .w_full()
            .truncate(),
    );

    if !locked {
        tile = tile
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .on_hover_change(move |s: &mut AppState, on, _| {
                if on {
                    s.discord.chat.picker.hovered_sticker_id = Some(hover_id.clone());
                } else if s.discord.chat.picker.hovered_sticker_id.as_deref()
                    == Some(hover_id.as_str())
                {
                    s.discord.chat.picker.hovered_sticker_id = None;
                }
            })
            .on_key(move |s: &mut AppState, ev, _| {
                if matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f") || t == "*") {
                    s.toggle_sticker_favorite(&key_fav_id);
                    true
                } else {
                    false
                }
            })
            .on_press(move |s: &mut AppState| s.send_discord_sticker(&st_id))
            .on_secondary_press(move |s: &mut AppState, _, _| {
                s.toggle_sticker_favorite(&fav_id);
            });
    }

    let mut wrap = el().w(88.0).child(tile);
    if !locked {
        let star_label = if is_fav {
            format!("Remove {} from favorites", st.name)
        } else {
            format!("Favorite {}", st.name)
        };
        wrap = wrap.child(
            el().key(format!("dc-st-star-{prefix}{}", st.id))
                .pin(None, Some(3.0), Some(3.0), None)
                .role("button")
                .label(star_label)
                .checked(is_fav)
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
                .size(24.0, 24.0)
                .radius(12.0)
                .fill(BG.alpha(0.86))
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(SPRING_QUICK, SPRING_BASE)
                .motion(SPRING_QUICK)
                .center()
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .on_press(move |s: &mut AppState| s.toggle_sticker_favorite(&star_id))
                .child(if is_fav {
                    icon_star_filled(12.0, good())
                } else {
                    icon_star(12.0, FG)
                }),
        );
    }
    wrap
}

fn sticker_tab_body(s: &AppState, inner_w: f32, scale: f32) -> El {
    let cols = ((inner_w + 6.0) / 94.0).floor().clamp(2.0, 4.0) as usize;
    let rows = Rc::new(build_sticker_virtual_rows(s, cols));
    let q = s.discord.chat.picker.query.text.trim();

    if rows.is_empty() {
        let msg = if s.discord.chat.picker.stickers_loading {
            "Loading stickers…"
        } else if q.is_empty() {
            "None of your servers has stickers."
        } else {
            "No stickers match."
        };
        return el()
            .key("dc-sticker-scroll")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .py(24.0)
            .center()
            .child(text(msg).font(type_small()).color(fg_muted()));
    }

    let count = rows.len();
    let rows_keys = Rc::clone(&rows);
    let rows_build = Rc::clone(&rows);

    col()
        .key("dc-sticker-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade())
        .child(
            col()
                .key("dc-sticker-rows")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    108.0,
                    move |_: &AppState, i| Cow::Owned(rows_keys[i].key().to_string()),
                    move |s: &AppState, i| match &rows_build[i] {
                        StickerVirtualRow::Header { key, title } => row()
                            .key(key.clone())
                            .w_full()
                            .h(24.0)
                            .pt(6.0)
                            .center_y()
                            .child(text(title.clone()).font(type_label()).color(fg_muted())),
                        StickerVirtualRow::Row {
                            key,
                            is_fav_section,
                            items,
                        } => {
                            let mut r = row().key(key.clone()).w_full().pb(6.0).gap(6.0);
                            for st in items {
                                let is_fav = s
                                    .discord
                                    .chat
                                    .picker
                                    .sticker_favorites
                                    .iter()
                                    .any(|id| id == &st.id);
                                r = r.child(render_sticker_tile(
                                    s,
                                    st,
                                    *is_fav_section,
                                    is_fav,
                                    scale,
                                ));
                            }
                            r
                        }
                    },
                ),
        )
}

fn ac_option_row(key: impl Into<String>, label: impl Into<String>, height: f32) -> El {
    row()
        .key(key)
        .role("option")
        .label(label)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
        .w_full()
        .h(height)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(SPRING_QUICK, SPRING_BASE)
        .motion(SPRING_QUICK)
        .cursor(Cursor::Pointer)
        .hit()
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
}

pub fn mention_autocomplete_popover(s: &AppState, channel_id: &str, scale: f32) -> Option<El> {
    if s.discord.chat.apps.active_command.is_some() {
        return None;
    }
    let text_now = s.discord.chat.composer.text.as_str();
    let (_, sigil, raw_q) = active_mention_token(text_now)?;
    if s.discord.chat.autocomplete.dismissed_token.as_deref() == Some(text_now) {
        return None;
    }
    let q = raw_q.to_lowercase();
    let mut rows: Vec<El> = Vec::new();

    match sigil {
        '@' => {
            let mut seen = HashSet::new();
            let mut users = Vec::new();
            if let Some(msgs) = s.discord.chat.messages_by_channel.get(channel_id) {
                for m in msgs.iter().rev() {
                    if seen.insert(m.author.id.clone()) {
                        users.push(m.author.clone());
                    }
                }
            }
            for u in &s.discord.chat.autocomplete.users {
                if seen.insert(u.id.clone()) {
                    users.push(u.clone());
                }
            }
            for u in users
                .into_iter()
                .filter(|u| {
                    q.is_empty()
                        || u.username.to_lowercase().contains(&q)
                        || u.global_name
                            .as_deref()
                            .is_some_and(|g| g.to_lowercase().contains(&q))
                })
                .take(7)
            {
                let display = u
                    .global_name
                    .clone()
                    .filter(|g| !g.is_empty())
                    .unwrap_or_else(|| u.username.clone());
                let insert = format!("@{display}");
                let raw = format!("<@{}>", u.id);
                let av = u.avatar_url();
                rows.push(
                    ac_option_row(format!("dc-ac-u-{}", u.id), display.clone(), 34.0)
                        .on_press(move |s: &mut AppState| {
                            s.apply_autocomplete_selection(&insert, Some(&raw));
                        })
                        .child(avatar_box(
                            s,
                            av.as_deref(),
                            &display,
                            22.0,
                            11.0,
                            None,
                            false,
                            scale,
                        ))
                        .child(text(display).font(type_small()).color(FG))
                        .child(
                            text(u.username)
                                .font(type_label())
                                .color(fg_muted())
                                .grow(1.0)
                                .truncate(),
                        ),
                );
            }
            for role in s
                .discord
                .chat
                .autocomplete
                .roles
                .iter()
                .filter(|r| q.is_empty() || r.name.to_lowercase().contains(&q))
                .take(4)
            {
                let insert = format!("@{}", role.name);
                let raw = format!("<@&{}>", role.id);
                rows.push(
                    ac_option_row(format!("dc-ac-r-{}", role.id), role.name.clone(), 32.0)
                        .on_press(move |s: &mut AppState| {
                            s.apply_autocomplete_selection(&insert, Some(&raw));
                        })
                        .child(text("@").font(type_small()).color(fg_muted()))
                        .child(text(role.name.clone()).font(type_small()).color(FG)),
                );
            }
            if s.discord.active_guild_id.is_some() {
                for (name, desc) in [
                    ("everyone", "Notify everyone who can view this channel"),
                    ("here", "Notify everyone online in this channel"),
                ] {
                    if name.starts_with(&q) {
                        let ins = format!("@{name}");
                        rows.push(
                            ac_option_row(format!("dc-ac-g-{name}"), ins.clone(), 32.0)
                                .on_press(move |s: &mut AppState| {
                                    s.apply_autocomplete_selection(&ins, None);
                                })
                                .child(text(format!("@{name}")).font(type_small()).color(FG))
                                .child(
                                    text(desc)
                                        .font(type_label())
                                        .color(fg_muted())
                                        .grow(1.0)
                                        .truncate(),
                                ),
                        );
                    }
                }
            }
        }
        '#' => {
            for ch in s
                .discord
                .chat
                .autocomplete
                .channels
                .iter()
                .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
                .take(8)
            {
                let insert = format!("#{}", ch.name);
                let raw = format!("<#{}>", ch.id);
                rows.push(
                    ac_option_row(format!("dc-ac-c-{}", ch.id), insert.clone(), 32.0)
                        .on_press(move |s: &mut AppState| {
                            s.apply_autocomplete_selection(&insert, Some(&raw));
                        })
                        .child(icon_hash(13.0, fg_muted()))
                        .child(text(ch.name.clone()).font(type_small()).color(FG))
                        .child(
                            text(ch.category.clone().unwrap_or_default())
                                .font(type_label())
                                .color(fg_muted())
                                .grow(1.0)
                                .truncate(),
                        ),
                );
            }
        }
        ':' => {
            if let Some(ref data) = s.discord.chat.picker.emojis {
                'guilds: for g in &data.guilds {
                    for em in g
                        .emojis
                        .iter()
                        .filter(|e| e.native && e.name.to_lowercase().contains(&q))
                        .take(4)
                    {
                        if rows.len() >= 10 {
                            break 'guilds;
                        }
                        let insert = format!(
                            "<{}:{}:{}>",
                            if em.animated { "a" } else { "" },
                            em.name,
                            em.id
                        );
                        rows.push(
                            ac_option_row(
                                format!("dc-ac-em-{}", em.id),
                                emoji_aria_label(&em.name),
                                32.0,
                            )
                            .on_press(move |s: &mut AppState| {
                                s.apply_autocomplete_selection(&insert, None);
                            })
                            .child(text(format!(":{}:", em.name)).font(type_small()).color(FG))
                            .child(text(g.name.clone()).font(type_label()).color(fg_muted())),
                        );
                    }
                }
            }
            for (_, group) in UNICODE_EMOJI_GROUPS {
                for &(name, ch) in *group {
                    if rows.len() >= 10 {
                        break;
                    }
                    if name.contains(&q) {
                        let ins = ch.to_string();
                        rows.push(
                            ac_option_row(format!("dc-ac-u-{name}"), emoji_aria_label(name), 32.0)
                                .on_press(move |s: &mut AppState| {
                                    s.apply_autocomplete_selection(&ins, None);
                                })
                                .child(text(ch).font(type_body()).color(FG))
                                .child(text(format!(":{name}:")).font(type_small()).color(FG)),
                        );
                    }
                }
            }
        }
        _ => {}
    }

    if rows.is_empty() {
        return None;
    }

    let mut panel = apply_glass(
        col()
            .key("dc-mention-ac")
            .role("listbox")
            .label("Suggestions")
            .w_full()
            .padding(6.0)
            .gap(2.0)
            .radius(RADIUS_CARD)
            .transition(picker_pop_transition())
            .on_key(|s: &mut AppState, ev, tx| {
                if ev.key == Key::Escape {
                    s.discord.chat.autocomplete.dismissed_token =
                        Some(s.discord.chat.composer.text.clone());
                    tx.focus("dc-composer-input", false);
                    true
                } else {
                    false
                }
            }),
        ExoGlass::Menu,
    );
    for r in rows {
        panel = panel.child(r);
    }
    Some(panel)
}

pub fn slash_command_list_popover(s: &AppState, channel_id: &str) -> Option<El> {
    if s.discord.chat.apps.active_command.is_some() {
        return None;
    }
    let raw = s.discord.chat.composer.text.as_str();
    let rest = raw.strip_prefix('/')?;
    if rest.contains(' ') {
        return None;
    }
    if s.discord.chat.autocomplete.dismissed_token.as_deref() == Some(raw) {
        return None;
    }
    let q = rest.to_lowercase();
    let loading = s.discord.chat.apps.loading_channel.as_deref() == Some(channel_id);
    let entries: Vec<SlashCommandEntry> = s
        .discord
        .chat
        .apps
        .commands_by_channel
        .get(channel_id)
        .map(|(cmds, apps)| flatten_slash_commands(cmds, apps))
        .unwrap_or_default()
        .into_iter()
        .filter(|e| {
            if q.is_empty() {
                return true;
            }
            let full = std::iter::once(e.command.name.as_str())
                .chain(e.path.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            full.contains(&q)
        })
        .take(12)
        .collect();

    let mut panel = apply_glass(
        col()
            .key("dc-slash-list")
            .role("listbox")
            .label("Slash commands")
            .w_full()
            .padding(6.0)
            .gap(2.0)
            .radius(RADIUS_CARD)
            .transition(picker_pop_transition())
            .on_key(|s: &mut AppState, ev, tx| {
                if ev.key == Key::Escape {
                    s.discord.chat.autocomplete.dismissed_token =
                        Some(s.discord.chat.composer.text.clone());
                    tx.focus("dc-composer-input", false);
                    true
                } else {
                    false
                }
            }),
        ExoGlass::Menu,
    );

    if loading && entries.is_empty() {
        panel = panel.child(
            el().px(10.0).py(8.0).child(
                text("Loading commands…")
                    .font(type_small())
                    .color(fg_muted()),
            ),
        );
    } else if entries.is_empty() {
        panel = panel.child(
            el().px(10.0).py(8.0).child(
                text("No commands match.")
                    .font(type_small())
                    .color(fg_muted()),
            ),
        );
    } else {
        for entry in entries {
            let full_name = std::iter::once(entry.command.name.as_str())
                .chain(entry.path.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" ");
            let app_name = entry
                .app
                .as_ref()
                .map(|a| a.name.clone())
                .unwrap_or_default();
            let desc = entry.description.clone();
            let key = format!("dc-cmd-{}-{}", entry.command.id, entry.path.join("_"));
            panel = panel.child(
                ac_option_row(key, format!("/{full_name}"), 36.0)
                    .on_press(move |s: &mut AppState| s.select_slash_command(entry.clone()))
                    .child(text(format!("/{full_name}")).font(type_control()).color(FG))
                    .child(
                        text(desc)
                            .font(type_small())
                            .color(fg_muted())
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(text(app_name).font(type_label()).color(fg_muted())),
            );
        }
    }

    Some(panel)
}

pub fn slash_command_form(s: &AppState) -> Option<El> {
    let cmd = s.discord.chat.apps.active_command.as_ref()?;
    let full_name = std::iter::once(cmd.entry.command.name.as_str())
        .chain(cmd.entry.path.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");

    let mut form_row = row().w_full().gap(6.0).flex_wrap().center_y().child(
        el().px(8.0)
            .py(4.0)
            .radius(RADIUS_PILL)
            .fill(good().alpha(0.18))
            .border(1.0, good().alpha(0.4))
            .child(text(format!("/{full_name}")).font(type_small()).color(FG)),
    );

    for opt in &cmd.entry.options {
        if !cmd.used_options.contains(&opt.name) {
            continue;
        }
        let opt_name = opt.name.clone();
        if opt.kind == 5 {
            let cur = cmd.bool_values.get(&opt.name).copied();
            let on_true = opt_name.clone();
            let on_false = opt_name.clone();
            form_row = form_row.child(
                row()
                    .role("radiogroup")
                    .focus_group()
                    .px(8.0)
                    .py(3.0)
                    .gap(4.0)
                    .center_y()
                    .radius(RADIUS_SMALL)
                    .fill(subtle_fill())
                    .border(1.0, hairline())
                    .child(
                        text(format!("{}:", opt.name))
                            .font(type_label())
                            .color(fg_muted()),
                    )
                    .child(
                        tab_pill(
                            &format!("dc-cmd-b-t-{}", opt.name),
                            "True",
                            cur == Some(true),
                        )
                        .role("radio")
                        .on_press(move |s: &mut AppState| {
                            if let Some(ref mut c) = s.discord.chat.apps.active_command {
                                c.bool_values.insert(on_true.clone(), true);
                            }
                        }),
                    )
                    .child(
                        tab_pill(
                            &format!("dc-cmd-b-f-{}", opt.name),
                            "False",
                            cur == Some(false),
                        )
                        .role("radio")
                        .on_press(move |s: &mut AppState| {
                            if let Some(ref mut c) = s.discord.chat.apps.active_command {
                                c.bool_values.insert(on_false.clone(), false);
                            }
                        }),
                    ),
            );
        } else {
            let empty = TextEdit::default();
            let edit_ref = cmd.values.get(&opt.name).unwrap_or(&empty);
            let opt_k = opt.name.clone();
            let placeholder = opt
                .description
                .clone()
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| opt.name.clone());
            form_row = form_row.child(
                row()
                    .px(8.0)
                    .py(4.0)
                    .gap(6.0)
                    .center_y()
                    .radius(RADIUS_SMALL)
                    .fill(subtle_fill())
                    .border(1.0, hairline())
                    .child(
                        text(format!("{}:", opt.name))
                            .font(type_label())
                            .color(fg_muted()),
                    )
                    .child(
                        text_input(edit_ref, type_small())
                            .key(format!("dc-cmd-opt-{}", opt.name))
                            .label(opt.name.clone())
                            .w(140.0)
                            .single_line()
                            .color(FG)
                            .placeholder(placeholder, fg_muted())
                            .on_edit(edit_access(move |s: &mut AppState| {
                                match s.discord.chat.apps.active_command.as_mut() {
                                    Some(cmd) => cmd.values.entry(opt_k.clone()).or_default(),
                                    None => &mut s.ui_discard_edit,
                                }
                            }))
                            .on_submit(|s: &mut AppState, _| s.run_active_slash_command()),
                    ),
            );
        }
    }

    for opt in &cmd.entry.options {
        if cmd.used_options.contains(&opt.name) {
            continue;
        }
        let name_c = opt.name.clone();
        form_row = form_row.child(
            Btn::secondary(format!("dc-cmd-add-{}", opt.name), opt.name.clone())
                .aria_label(format!("Add {}", opt.name))
                .compact()
                .icon(icon_plus(10.0, FG))
                .on_press(move |s: &mut AppState| {
                    if let Some(ref mut c) = s.discord.chat.apps.active_command {
                        c.used_options.push(name_c.clone());
                        c.focused_option = Some(name_c.clone());
                    }
                }),
        );
    }

    let mut wrap = col().w_full().gap(6.0).child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(col().grow(1.0).min_w(0.0).child(form_row))
            .child(
                Btn::secondary("dc-cmd-cancel", "Cancel").on_press(|s: &mut AppState| {
                    s.discord.chat.apps.active_command = None;
                }),
            )
            .child(
                Btn::primary("dc-cmd-run", if cmd.busy { "Sending…" } else { "Run" })
                    .busy(cmd.busy)
                    .on_press(|s: &mut AppState| s.run_active_slash_command()),
            ),
    );
    if let Some(ref err) = cmd.error {
        wrap = wrap.child(text(err.clone()).font(type_label()).color(bad()));
    }
    Some(wrap)
}

pub fn app_modal_overlay(s: &AppState) -> Option<El> {
    let active = s.discord.chat.apps.active_modal.as_ref()?;
    let mut fields_col = col().w_full().gap(10.0);
    let mut first_input = true;

    for (idx, comp) in active.modal.components.iter().enumerate() {
        if comp.kind == 10 {
            if let Some(ref body) = comp.content {
                fields_col = fields_col.child(
                    text(body.clone())
                        .font(type_body())
                        .color(fg_muted())
                        .w_full()
                        .wrap(),
                );
            }
            continue;
        }
        let inners: Vec<(&exo_rpc::DiscordAppComponent, Option<&str>)> = if comp.kind == 1 {
            comp.components
                .iter()
                .map(|c| (c, c.label.as_deref()))
                .collect()
        } else if comp.kind == 18 {
            comp.component
                .as_deref()
                .into_iter()
                .map(|c| (c, comp.label.as_deref().or(c.label.as_deref())))
                .collect()
        } else {
            Vec::new()
        };
        for (inner_idx, (field, label)) in inners.into_iter().enumerate() {
            let cid = field
                .custom_id
                .clone()
                .unwrap_or_else(|| format!("field-{idx}-{inner_idx}"));
            let label_str = label.unwrap_or("Input").to_string();
            if field.kind == 23 {
                let checked = active.bool_values.get(&cid).copied().unwrap_or(false);
                let cid_t = cid.clone();
                fields_col = fields_col.child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(text(label_str.clone()).font(type_small()).color(FG))
                        .child(
                            switch_pill_keyed(format!("dc-am-chk-{cid}"), label_str, checked)
                                .on_press(move |s: &mut AppState| {
                                    if let Some(ref mut m) = s.discord.chat.apps.active_modal {
                                        let cur =
                                            m.bool_values.get(&cid_t).copied().unwrap_or(false);
                                        m.bool_values.insert(cid_t.clone(), !cur);
                                    }
                                }),
                        ),
                );
            } else {
                let empty = TextEdit::default();
                let edit_ref = active.text_values.get(&cid).unwrap_or(&empty);
                let cid_e = cid.clone();
                let placeholder = field.placeholder.clone().unwrap_or_default();
                let is_para = field.style == Some(2);
                let mut input = text_input(edit_ref, type_body())
                    .key(format!("dc-am-in-{cid}"))
                    .label(label_str.clone())
                    .w_full()
                    .color(FG)
                    .placeholder(placeholder, fg_muted())
                    .on_edit(edit_access(move |s: &mut AppState| {
                        match s.discord.chat.apps.active_modal.as_mut() {
                            Some(modal) => modal.text_values.entry(cid_e.clone()).or_default(),
                            None => &mut s.ui_discard_edit,
                        }
                    }));
                if first_input {
                    input = input.autofocus();
                    first_input = false;
                }
                if !is_para {
                    input = input.single_line();
                } else {
                    input = rune::auto_grow(input, 3, 6);
                }
                fields_col = fields_col.child(
                    col()
                        .w_full()
                        .gap(4.0)
                        .child(text(label_str).font(type_small()).color(fg_muted()))
                        .child(
                            el().w_full()
                                .px(10.0)
                                .py(8.0)
                                .radius(RADIUS_SMALL)
                                .fill(glass_control_fill())
                                .border(1.0, glass_rim())
                                .child(input),
                        ),
                );
            }
        }
    }

    if let Some(ref err) = active.error {
        fields_col = fields_col.child(
            text(err.clone())
                .font(type_small())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let (w, max_h) = dc_modal_size(s, 460.0, 560.0);
    let footer = dc_modal_footer([
        Btn::secondary("dc-am-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.chat.apps.active_modal = None),
        Btn::primary(
            "dc-am-submit",
            if active.busy {
                "Submitting…"
            } else {
                "Submit"
            },
        )
        .busy(active.busy)
        .on_press(|s: &mut AppState| s.submit_active_app_modal()),
    ]);

    Some(dc_finish_modal(
        modal_host("dc-app-modal-card", |s: &mut AppState| {
            s.discord.chat.apps.active_modal = None
        })
        .label(active.modal.title.clone())
        .surface(ExoGlass::Sheet)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar(
            active.modal.title.clone(),
            "dc-am-close",
            |s| s.discord.chat.apps.active_modal = None,
        ))
        .child(fields_col)
        .footer(footer)
        .build(),
    ))
}

pub fn reactions_dialog_overlay(s: &AppState, scale: f32) -> Option<El> {
    let dlg = s.discord.chat.reactors_dialog.as_ref()?;
    let msg: Option<&DiscordMessage> = s
        .discord
        .chat
        .messages_by_channel
        .get(&dlg.channel_id)
        .and_then(|list| list.iter().find(|m| m.id == dlg.message_id));

    let mut chips: Vec<(&DiscordReaction, bool, i32)> = Vec::new();
    if let Some(m) = msg {
        for r in &m.reactions {
            let (normal, burst) = r
                .count_details
                .as_ref()
                .map(|d| (d.normal, d.burst))
                .unwrap_or((r.count, 0));
            if burst > 0 {
                chips.push((r, true, burst));
            }
            if normal > 0 {
                chips.push((r, false, normal));
            }
        }
    }

    let mut left_tabs = col().role("tablist").focus_group().w(118.0).gap(4.0);
    for (r, burst, count) in chips {
        let key = r.emoji.key();
        let active = dlg.selected_key == key && dlg.selected_burst == burst;
        let k_click = key.clone();
        let tab_label = if burst {
            format!("{} super reaction, {count}", r.emoji.display())
        } else {
            format!("{}, {count}", r.emoji.display())
        };
        let mut tab = row()
            .key(format!("dc-rtab-{key}-{burst}"))
            .role("tab")
            .label(tab_label)
            .checked(active)
            .focus_selected(active)
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .w_full()
            .h(34.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .fill(if active { selected_fill() } else { TRANSPARENT })
            .border(1.0, if active { glass_rim() } else { TRANSPARENT })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .on_press(move |s: &mut AppState| s.select_reactors_tab(&k_click, burst))
            .child(reaction_emoji_el(s, &r.emoji, scale))
            .child(text(count.to_string()).font(type_label()).color(fg_muted()));
        if burst {
            tab = tab.child(icon_star_filled(10.0, good()));
        }
        if active {
            tab = tab.autofocus();
        }
        left_tabs = left_tabs.child(tab);
    }

    let mut users_list = col().w_full().gap(6.0);
    if let Some(ref err) = dlg.error {
        users_list = users_list.child(
            text(err.clone())
                .font(type_small())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }
    if dlg.loading && dlg.users.is_empty() {
        users_list = users_list.child(
            text("Loading reactions…")
                .font(type_small())
                .color(fg_muted()),
        );
    } else if dlg.users.is_empty() {
        users_list = users_list.child(
            text("No reactions found.")
                .font(type_small())
                .color(fg_muted()),
        );
    } else {
        for user in &dlg.users {
            let name = user
                .global_name
                .clone()
                .filter(|g| !g.is_empty())
                .unwrap_or_else(|| user.username.clone());
            let av = user.avatar_url();
            let uid = user.id.clone();
            let mut urow = row()
                .key(format!("dc-reactor-{}", user.id))
                .w_full()
                .h(40.0)
                .px(8.0)
                .gap(10.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .child(avatar_box(
                    s,
                    av.as_deref(),
                    &name,
                    28.0,
                    14.0,
                    None,
                    false,
                    scale,
                ))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(name).font(type_small()).color(FG).truncate())
                        .child(
                            text(user.username.clone())
                                .font(type_label())
                                .color(fg_muted())
                                .truncate(),
                        ),
                );
            if dlg.can_remove {
                urow = urow.child(
                    IconBtn::danger(
                        format!("dc-reactor-rm-{}", user.id),
                        "Remove reaction",
                        icon_trash(13.0, bad()),
                    )
                    .compact()
                    .on_press(move |s: &mut AppState| s.remove_user_reaction(&uid)),
                );
            }
            users_list = users_list.child(urow);
        }
        if dlg.has_more
            && let Some(last_id) = dlg.users.last().map(|u| u.id.clone())
        {
            users_list = users_list.child(
                Btn::secondary("dc-reactors-more", "Load more")
                    .compact()
                    .busy(dlg.loading)
                    .on_press(move |s: &mut AppState| s.load_reactors_page(Some(&last_id))),
            );
        }
    }

    let (w, max_h) = dc_modal_size(s, 480.0, 380.0);
    let body_h = (max_h - 76.0).max(180.0);
    let split = row()
        .w_full()
        .h(body_h)
        .gap(12.0)
        .child(
            col()
                .h_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(left_tabs),
        )
        .child(el().w(1.0).h_full().fill(hairline()))
        .child(
            col()
                .grow(1.0)
                .h_full()
                .min_w(0.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(users_list),
        );

    Some(dc_finish_modal(
        modal_host("dc-reactors-card", |s: &mut AppState| {
            s.discord.chat.reactors_dialog = None
        })
        .label("Reactions")
        .surface(ExoGlass::Sheet)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar("Reactions", "dc-reactors-close", |s| {
            s.discord.chat.reactors_dialog = None
        }))
        .body_padding(16.0, 12.0)
        .child(split)
        .build(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::{DiscordSticker, DiscordStickerGroup};

    #[test]
    fn picker_hides_gif_and_sticker_tabs_without_art_when_disconnected() {
        let mut s = AppState::default();
        assert!(!show_gif_picker_tab(&s));
        assert!(!show_sticker_picker_tab(&s));

        s.discord.chat.picker.stickers = vec![DiscordStickerGroup {
            id: "g1".into(),
            name: "Lottie Only".into(),
            icon: None,
            usable: true,
            stickers: vec![DiscordSticker {
                id: "st1".into(),
                name: "Wave".into(),
                format: 3,
            }],
        }];
        assert!(!show_sticker_picker_tab(&s));

        s.discord.chat.picker.stickers[0]
            .stickers
            .push(DiscordSticker {
                id: "st2".into(),
                name: "High Five".into(),
                format: 1,
            });
        assert!(show_sticker_picker_tab(&s));

        s.discord.chat.picker.gifs.push(DiscordGif {
            id: "gif1".into(),
            preview: Some("https://media.tenor.com/demo.png".into()),
            ..Default::default()
        });
        assert!(show_gif_picker_tab(&s));
    }

    #[test]
    fn emoji_aria_label_formats_human_readable_names() {
        assert_eq!(emoji_aria_label("tada"), "Party popper");
        assert_eq!(emoji_aria_label("heart_eyes"), "Heart eyes");
        assert_eq!(emoji_aria_label("fire"), "Fire");
    }

    #[test]
    fn expression_picker_clamps_and_closes_on_outside_click() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.chat.picker.open_for_composer = true;

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                el().w_full()
                    .h_full()
                    .children(expression_picker_popover(st, 1.0))
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dc-expr-picker").is_some());
        assert!(rt.find("dc-exp-search").is_some());

        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.discord.chat.picker.open_for_composer);
    }

    #[test]
    fn emoji_and_sticker_cdn_urls_respect_motion_and_format() {
        assert_eq!(
            emoji_cdn_url("12345", false, 48),
            "https://cdn.discordapp.com/emojis/12345.webp?size=48&quality=lossless"
        );
        assert_eq!(
            emoji_cdn_url("12345", true, 48),
            "https://cdn.discordapp.com/emojis/12345.gif?size=48&quality=lossless"
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 1, 160, false).as_deref(),
            Some("https://media.discordapp.net/stickers/99.png?size=160")
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 2, 160, false).as_deref(),
            Some("https://media.discordapp.net/stickers/99.png?size=160&passthrough=false")
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 2, 160, true).as_deref(),
            Some("https://media.discordapp.net/stickers/99.png?size=160")
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 4, 160, false).as_deref(),
            Some("https://media.discordapp.net/stickers/99.gif?size=160&format=webp")
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 4, 160, true).as_deref(),
            Some("https://media.discordapp.net/stickers/99.gif?size=160")
        );
        assert_eq!(sticker_cdn_url_for_motion("99", 3, 160, false), None);
    }

    #[test]
    fn connected_picker_keeps_tabs_and_requests_visible_cell_previews() {
        use std::sync::Arc;

        let mut s = AppState::default();
        s.status = HostStatus::Connected;
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.image_cache = Some(rune::ImageCache::new(Arc::new(|| {})));
        s.discord.chat.picker.gif_favorites_loaded = true;
        s.discord.chat.picker.gifs_error = Some("Couldn’t load GIFs. Try again.".into());
        assert!(show_gif_picker_tab(&s));
        assert!(show_sticker_picker_tab(&s));

        s.discord.chat.picker.open_for_composer = true;
        s.discord.chat.picker.tab = ExpressionTab::Gif;
        s.discord.chat.picker.gifs_error = None;
        for i in 0..20 {
            s.discord.chat.picker.gifs.push(DiscordGif {
                id: format!("g-{i}"),
                title: Some(format!("Dance {i}")),
                url: format!("https://tenor.com/view/dance-{i}"),
                src: format!("https://media.tenor.com/id{i}AAAPo/dance-{i}.mp4"),
                gif_src: None,
                preview: None,
                width: 320,
                height: 200,
            });
        }
        let dir = std::env::temp_dir().join(format!("exo-gif-picker-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let poster0 = "https://media.tenor.com/id0AAAAe/dance-0.png";
        let poster_path = exo_rpc::remote_art::cache_path_for(&dir, poster0);
        let tiny_png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, b'I', b'D', b'A', b'T', 0x78,
            0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99,
            0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
        ];
        let _ = std::fs::write(&poster_path, tiny_png);
        s.remote_cache_dir = Some(dir.clone());
        s.startup_disk_art.set(true);

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                el().w_full()
                    .h_full()
                    .children(expression_picker_popover(st, 1.0))
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.find("dc-gif-0").is_some());
        assert!(rt.find("dc-gif-1").is_some());
        assert!(
            rt.find("dc-gif-18").is_none(),
            "off-screen GIF cells must remain virtualized until scrolled into view"
        );
        let loaded_key = format!("rem:{poster0}@{:.0}", crate::image_cache::bucket_dim(190.0));
        assert!(
            rt.state
                .images
                .borrow_mut()
                .get(&loaded_key, rt.state.image_cache.as_ref())
                .is_some(),
            "visible GIF cell must load its derived Tenor poster preview"
        );

        assert!(
            rt.state
                .discord
                .chat
                .gif_pool
                .borrow()
                .picker_player
                .is_none(),
            "idle GIF picker must hold zero video players"
        );
        rt.update(|st, _| {
            let _ = st.acquire_picker_gif_player(
                "gif:0:https://tenor.com/view/dance-0",
                "https://media.tenor.com/id0AAAP1/dance-0.mp4",
            );
            assert!(st.discord.chat.gif_pool.borrow().picker_player.is_some());
            st.switch_expression_tab(ExpressionTab::Sticker);
            st.discord.chat.picker.stickers = vec![DiscordStickerGroup {
                id: "pack:1".into(),
                name: "Wumpus".into(),
                icon: None,
                usable: true,
                stickers: vec![DiscordSticker {
                    id: "lottie-42".into(),
                    name: "Wave".into(),
                    format: 3,
                }],
            }];
        });
        assert!(
            rt.state
                .discord
                .chat
                .gif_pool
                .borrow()
                .picker_player
                .is_none(),
            "switching away from GIF tab must immediately drop the picker player"
        );
        rt.frame(2.0 / 60.0);
        assert!(rt.find("dc-st-lottie-42").is_some());
        assert!(
            rt.state
                .discord
                .chat
                .picker
                .pending_lottie_fetches
                .borrow()
                .iter()
                .any(|id| id == "lottie-42"),
            "visible Lottie sticker cell must queue an on-demand Lottie JSON fetch"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "writes GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_discord_gif_and_picker_proof() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::state::Room;
        use exo_rpc::{
            DiscordAttachment, DiscordEmbed, DiscordEmbedMedia, DiscordStickerItem, DiscordUser,
        };
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        use std::sync::Arc;

        let Ok(out_dir) = std::env::var("EXO_PROOF_DIR") else {
            return;
        };
        let out_dir = std::path::PathBuf::from(out_dir);
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let gpu = Gpu::headless();
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);

        let make_grad = |cache: &rune::ImageCache,
                         w: u32,
                         h: u32,
                         r0: u8,
                         g0: u8,
                         b0: u8,
                         r1: u8,
                         g1: u8,
                         b1: u8|
         -> rune::Image {
            use image::ImageEncoder;
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let tx = x as f32 / (w - 1).max(1) as f32;
                    let ty = y as f32 / (h - 1).max(1) as f32;
                    let r = (f32::from(r0) * (1.0 - tx) + f32::from(r1) * tx) as u8;
                    let g = (f32::from(g0) * (1.0 - ty) + f32::from(g1) * ty) as u8;
                    let b = (f32::from(b0) * (1.0 - tx) + f32::from(b1) * ty) as u8;
                    rgba.extend_from_slice(&[r, g, b, 255]);
                }
            }
            let mut png = Vec::new();
            image::codecs::png::PngEncoder::new(&mut png)
                .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
                .expect("encode gradient png");
            let img = cache.load(png);
            let _ = img.wait();
            img
        };

        let poster_ok = "https://images-ext-1.discordapp.net/external/ok/https/media.tenor.com/okAAAAe/wave.png?format=webp";
        let poster_fail = "https://images-ext-1.discordapp.net/external/fail/https/media.tenor.com/failAAAAe/clip.png?format=webp";
        let att_fail = "https://media.discordapp.net/attachments/1/2/broken.gif";
        let att_fail_still = "https://media.discordapp.net/attachments/1/2/broken.gif?format=webp";
        let emoji_url = emoji_cdn_url("555111", false, 48);

        let lottie_wumpus = r#"{"w":120,"h":120,"ip":0,"op":60,"layers":[{"ty":4,"ip":0,"op":60,"ks":{"o":{"a":0,"k":100},"p":{"a":0,"k":[44,54]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"el","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[14,18]}},{"ty":"fl","c":{"a":0,"k":[0.98,0.98,1,1]},"o":{"a":0,"k":100}}]},{"ty":4,"ip":0,"op":60,"ks":{"o":{"a":0,"k":100},"p":{"a":0,"k":[76,54]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"el","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[14,18]}},{"ty":"fl","c":{"a":0,"k":[0.98,0.98,1,1]},"o":{"a":0,"k":100}}]},{"ty":4,"ip":0,"op":60,"ks":{"o":{"a":0,"k":100},"p":{"a":0,"k":[60,60]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"el","p":{"a":0,"k":[0,4]},"s":{"a":0,"k":[84,74]}},{"ty":"fl","c":{"a":0,"k":[0.45,0.52,0.96,1]},"o":{"a":0,"k":100}}]}]}"#;

        for (w, h, tag) in [
            (1920u32, 1080u32, "1920x1080"),
            (1280u32, 800u32, "1280x800"),
        ] {
            let mut s = AppState::default();
            s.status = HostStatus::Connected;
            s.room = Room::Discord;
            s.chrome.window_focused = true;
            s.chrome.top_bar_width = w as f32;
            s.chrome.window_height = h as f32;
            s.settings.reduce_motion = true;
            let cache = rune::ImageCache::new(Arc::new(|| {}));
            s.install_waker(Arc::new(|| {}));
            s.discord.active_dm_id = Some("dm-proof".into());

            let dim320 = bucket_dim(320.0);
            let dim190 = bucket_dim(190.0);
            let dim22 = bucket_dim(22.0);
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim320:.0}",
                    exo_rpc::remote_art::canonical_cache_key(poster_ok)
                ),
                Some(make_grad(&cache, 160, 100, 55, 130, 235, 165, 90, 245)),
                CacheRoom::Discord,
                dim320,
                1.0,
            );
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim320:.0}",
                    exo_rpc::remote_art::canonical_cache_key(poster_fail)
                ),
                Some(make_grad(&cache, 160, 100, 45, 55, 70, 90, 60, 65)),
                CacheRoom::Discord,
                dim320,
                1.0,
            );
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim320:.0}",
                    exo_rpc::remote_art::canonical_cache_key(att_fail_still)
                ),
                None,
                CacheRoom::Discord,
                dim320,
                1.0,
            );
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim320:.0}",
                    exo_rpc::remote_art::canonical_cache_key(att_fail)
                ),
                None,
                CacheRoom::Discord,
                dim320,
                1.0,
            );
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim22:.0}",
                    exo_rpc::remote_art::canonical_cache_key(&emoji_url)
                ),
                Some(make_grad(&cache, 64, 64, 255, 200, 50, 245, 110, 40)),
                CacheRoom::Discord,
                dim22,
                1.0,
            );

            for i in 0..6 {
                let p_url = format!("https://media.tenor.com/proof{i}AAAAe/clip-{i}.png");
                s.discord.chat.picker.gifs.push(DiscordGif {
                    id: format!("g-{i}"),
                    title: Some(format!("Clip {i}")),
                    url: format!("https://tenor.com/view/clip-{i}"),
                    src: format!("https://media.tenor.com/proof{i}AAAPo/clip-{i}.mp4"),
                    gif_src: None,
                    preview: None,
                    width: 320,
                    height: 200,
                });
                let c0 = ((i * 41 + 40) % 210) as u8;
                let c1 = ((i * 67 + 90) % 210) as u8;
                s.images.borrow_mut().insert(
                    format!(
                        "rem:{}@{dim190:.0}",
                        exo_rpc::remote_art::canonical_cache_key(&p_url)
                    ),
                    Some(make_grad(&cache, 160, 100, c0, 90, 180, 180, c1, 110)),
                    CacheRoom::Discord,
                    dim190,
                    1.0,
                );
            }
            s.image_cache = Some(cache);

            s.discord
                .chat
                .picker
                .sticker_lottie_json
                .insert("lottie-proof".into(), Some(lottie_wumpus.into()));
            s.discord.chat.picker.open_for_composer = true;
            s.discord.chat.picker.tab = ExpressionTab::Gif;

            let msg = DiscordMessage {
                id: "msg-proof-1".into(),
                channel_id: "dm-proof".into(),
                author: DiscordUser {
                    id: "42".into(),
                    username: "ada".into(),
                    global_name: Some("Ada".into()),
                    avatar: None,
                    bot: false,
                },
                content: "Look at this GIF <:spark:555111>".into(),
                embeds: vec![DiscordEmbed {
                    kind: Some("gifv".into()),
                    title: Some("Wave".into()),
                    url: Some("https://tenor.com/view/wave-1".into()),
                    video: Some(DiscordEmbedMedia {
                        url: Some("https://media.tenor.com/okAAAPo/wave.mp4".into()),
                        proxy_url: None,
                        width: Some(320),
                        height: Some(200),
                    }),
                    thumbnail: Some(DiscordEmbedMedia {
                        url: Some("https://media.tenor.com/okAAAAe/wave.png".into()),
                        proxy_url: Some("https://images-ext-1.discordapp.net/external/ok/https/media.tenor.com/okAAAAe/wave.png".into()),
                        width: Some(320),
                        height: Some(200),
                    }),
                    ..Default::default()
                }],
                attachments: vec![DiscordAttachment {
                    id: "att-fail-1".into(),
                    filename: "broken.gif".into(),
                    url: att_fail.into(),
                    proxy_url: Some(att_fail.into()),
                    content_type: Some("image/gif".into()),
                    width: Some(260),
                    height: Some(150),
                    ..Default::default()
                }],
                sticker_items: vec![DiscordStickerItem {
                    id: "lottie-proof".into(),
                    name: "Wumpus".into(),
                    format_type: 3,
                }],
                ..Default::default()
            };
            s.discord
                .chat
                .messages_by_channel
                .insert("dm-proof".into(), vec![msg]);

            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = rune::Runtime::with_text(
                s,
                |st: &AppState, _cx| {
                    el().w_full()
                        .h_full()
                        .fill(BG)
                        .child(crate::discord_chat::timeline_and_composer(
                            st,
                            "dm-proof",
                            "Message Ada".into(),
                            "Ada".into(),
                            "Direct message".into(),
                            true,
                            1.0,
                        ))
                        .children(expression_picker_popover(st, 1.0))
                },
                (w as f32, h as f32),
                rune::Env::new(true, 1.0),
                text_sys,
            );
            rt.set_max_backdrop_blurs(exo_kit::EXO_MAX_BACKDROP_BLURS);
            rt.set_glass_policy(exo_kit::EXO_GLASS_POLICY);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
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
            let rgba = target.read(&gpu.device);
            let out_path = out_dir.join(format!("discord-gifs-picker-{tag}.png"));
            image::save_buffer(&out_path, &rgba, w, h, image::ColorType::Rgba8)
                .expect("save proof png");
        }
    }
}
