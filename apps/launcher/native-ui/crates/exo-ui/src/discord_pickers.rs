use crate::discord::avatar_box;
use crate::discord_chat_state::{
    ExpressionTab, GifTab, SlashCommandEntry, active_mention_token, flatten_slash_commands,
};
use crate::discord_threads::{
    dc_finish_modal, dc_modal_footer, dc_modal_header_bar, dc_modal_size, dc_scroll_fade,
    dc_window_bounds,
};
use crate::state::{AppState, HostStatus};
use exo_kit::{
    BG, Btn, Chip, DISABLED_ALPHA, ExoGlass, FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, IconBtn,
    PRESS_SCALE, RADIUS_CARD, RADIUS_PANEL, RADIUS_PILL, RADIUS_SMALL, ROW_PRESS_SCALE,
    SPRING_BASE, SPRING_QUICK, TRANSPARENT, apply_glass, bad, chip_row, fg_muted, focus_ring_color,
    glass_control_fill, glass_rim, good, hairline, hover_fill, icon_close, icon_hash, icon_plus,
    icon_search, icon_star, icon_star_filled, icon_trash, modal_host, pressed_fill, scaled,
    selected_fill, subtle_fill, switch_pill_keyed, type_body, type_control, type_label,
    type_section, type_small,
};
use exo_rpc::{DiscordGif, DiscordMessage, DiscordReaction};
use rune::{
    Cursor, El, GrowthSpec, Key, ScrollSpec, SpringPair, SurfaceFit, TextEdit, Transition, col,
    edit_access, el, row, text, text_input,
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
    let anim = if animated { "&animated=true" } else { "" };
    format!("https://cdn.discordapp.com/emojis/{id}.webp?size={size}&quality=lossless{anim}")
}

pub fn reaction_emoji_el(s: &AppState, emoji: &exo_rpc::DiscordReactionEmoji, scale: f32) -> El {
    let custom = emoji.id.as_deref().filter(|id| !id.is_empty());
    if let Some(id) = custom
        && let Some(img) = s.remote_image_sized(&emoji_cdn_url(id, false, 48), 18.0, scale)
    {
        return el()
            .size(18.0, 18.0)
            .pixels_fit(img.pixels(), SurfaceFit::Fit);
    }
    text(emoji.display()).font(type_small()).color(FG)
}

pub fn sticker_cdn_url(id: &str, format: i32, size: u32) -> String {
    let ext = if format == 4 { "gif" } else { "png" };
    format!("https://media.discordapp.net/stickers/{id}.{ext}?size={size}")
}

fn gif_preview_url(g: &DiscordGif) -> Option<String> {
    let raw = g
        .preview
        .as_deref()
        .filter(|u| !u.trim().is_empty())
        .or_else(|| g.gif_src.as_deref().filter(|u| !u.trim().is_empty()))
        .or_else(|| (!g.src.trim().is_empty()).then_some(g.src.as_str()))?;
    Some(exo_rpc::remote_art::normalize_gif_image_url(raw))
}

pub(crate) fn show_gif_picker_tab(s: &AppState) -> bool {
    let picker = &s.discord.chat.picker;
    let has_loaded_art = picker.gifs.iter().any(|g| gif_preview_url(g).is_some())
        || picker
            .gif_favorites
            .iter()
            .any(|g| !g.src.trim().is_empty());
    if has_loaded_art {
        return true;
    }
    s.status == HostStatus::Connected
        && (picker.gifs_loading
            || !picker.gif_favorites_loaded
            || !picker.query.text.trim().is_empty())
}

pub(crate) fn show_sticker_picker_tab(s: &AppState) -> bool {
    let picker = &s.discord.chat.picker;
    let has_raster = picker
        .stickers
        .iter()
        .any(|g| g.stickers.iter().any(|st| st.format != 3));
    if has_raster {
        return true;
    }
    s.status == HostStatus::Connected
        && (picker.stickers_loading || picker.stickers_guild_id.is_none())
}

fn tab_pill(key: &str, label: &str, active: bool) -> Chip {
    Chip::new(key, label, active)
}

fn close_expression_picker(s: &mut AppState) {
    s.discord.chat.picker.open_for_composer = false;
    s.discord.chat.picker.open_for_reaction = None;
    s.discord.chat.emoji_picker_for = None;
    s.discord.chat.composer_emoji_open = false;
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
                    .on_edit(edit_access(|s: &mut AppState| {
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
            box_el = box_el.child(emoji_footer_bar(s));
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

fn resolve_preview_emoji(s: &AppState) -> (String, String, Option<&'static str>) {
    if let Some(ref hovered) = s.discord.chat.picker.hovered_name {
        if let Some(ch) = unicode_char_by_name(hovered) {
            return (hovered.clone(), hovered.clone(), Some(ch));
        }
        if let Some(em) = find_custom_emoji_by_id(s, hovered) {
            return (em.id, em.name, None);
        }
        return (hovered.clone(), hovered.clone(), None);
    }
    if let Some(first_fav) = s.discord.chat.picker.emoji_favorites.first() {
        if let Some(ch) = unicode_char_by_name(first_fav) {
            return (first_fav.clone(), first_fav.clone(), Some(ch));
        }
        if let Some(em) = find_custom_emoji_by_id(s, first_fav) {
            return (em.id, em.name, None);
        }
    }
    ("grinning".into(), "grinning".into(), Some("😀"))
}

fn emoji_footer_bar(s: &AppState) -> El {
    let (fav_key, display_name, glyph) = resolve_preview_emoji(s);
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
    let url = emoji_cdn_url(&em.id, em.animated, 48);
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

    if !locked {
        if let Some(img) = s.remote_image_sized(&url, 26.0, scale) {
            btn = btn.child(
                el().size(26.0, 26.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        } else {
            btn = btn.child(
                text(format!(":{}", em.name.chars().take(3).collect::<String>()))
                    .font(type_label())
                    .color(fg_muted()),
            );
        }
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
            .on_hover(move |s: &mut AppState| {
                s.discord.chat.picker.hovered_name = Some(hover_k.clone());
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
    url: String,
    thumb: String,
    title: String,
    width: u32,
    height: u32,
}

fn render_gif_card(s: &AppState, item: &GifRowItem, starred: bool, scale: f32) -> El {
    let url_pick = item.url.clone();
    let url_star = item.url.clone();
    let src_star = item.thumb.clone();
    let gw = item.width;
    let gh = item.height;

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
        .on_press(move |s: &mut AppState| s.send_direct_gif(&url_pick));

    if let Some(img) = s.remote_image_sized(&item.thumb, 190.0, scale) {
        card_btn = card_btn.pixels_fit(img.pixels(), SurfaceFit::Fill);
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
            .map(|(idx, g)| GifRowItem {
                idx,
                url: g.url.clone(),
                thumb: exo_rpc::remote_art::normalize_gif_image_url(&g.src),
                title: "Favorite GIF".into(),
                width: g.width,
                height: g.height,
            })
            .collect()
    } else {
        s.discord
            .chat
            .picker
            .gifs
            .iter()
            .filter_map(|g| {
                let thumb = gif_preview_url(g)?;
                Some((g, thumb))
            })
            .enumerate()
            .map(|(idx, (g, thumb))| GifRowItem {
                idx,
                url: g.url.clone(),
                thumb,
                title: g.title.clone().unwrap_or_else(|| "GIF".into()),
                width: g.width,
                height: g.height,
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
                    ),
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
                    .find(|st| &st.id == fav_id && st.format != 3)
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
            .filter(|st| st.format != 3 && (q.is_empty() || st.name.to_lowercase().contains(&q)))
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
    let prefix = if is_fav_section { "fav-" } else { "" };
    let url = sticker_cdn_url(&st.id, st.format, 96);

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

    if let Some(img) = s.remote_image_sized(&url, 64.0, scale) {
        tile = tile.child(
            el().size(64.0, 64.0)
                .pixels_fit(img.pixels(), SurfaceFit::Fit),
        );
    } else {
        tile = tile.child(el().size(64.0, 64.0).radius(8.0).fill(BG));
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
}
