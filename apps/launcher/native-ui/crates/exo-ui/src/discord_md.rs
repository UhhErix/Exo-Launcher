use crate::state::AppState;
use exo_kit::{
    FG, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, RADIUS_SMALL, ROW_PRESS_SCALE, SPRING_BASE,
    SPRING_QUICK, fg_faint, fg_muted, focus_ring_color, glass_rim, hover_fill, md_code_bg,
    md_mention_bg, md_mention_fg, md_quote_bar, md_spoiler_hidden_bg, pressed_fill, subtle_fill,
    type_body, type_label, type_section, type_small, type_title,
};
pub(crate) use exo_kit::{md_code_block_bg, md_code_fg, md_link_fg as link_fg};
use exo_rpc::DiscordUser;
use rune::{
    Color, Cursor, El, InlineImage, Link, LinkPaint, Pixels, Span, TextStyle, col, el, row, text,
};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineCustomEmoji {
    pub start: usize,
    pub end: usize,
    pub id: String,
    pub name: String,
    pub animated: bool,
}

#[derive(Debug, Clone)]
pub struct ParsedInline {
    pub plain: String,
    pub spans: Vec<Span>,
    pub strikes: Vec<(usize, usize)>,
    pub links: Vec<(usize, usize, String)>,
    pub custom_emojis: Vec<InlineCustomEmoji>,
    pub has_spoiler: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ResolvedRole<'a> {
    pub name: &'a str,
    pub color: Option<Color>,
}

pub(crate) fn lift_accent_color(c: Color) -> Color {
    let luma = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let min_luma = 0.48;
    if luma >= min_luma {
        return Color { a: 1.0, ..c };
    }
    let t = ((min_luma - luma) / (1.0 - luma).max(0.001)).clamp(0.0, 1.0);
    Color {
        r: c.r + (1.0 - c.r) * t,
        g: c.g + (1.0 - c.g) * t,
        b: c.b + (1.0 - c.b) * t,
        a: 1.0,
    }
}

fn format_discord_timestamp(
    unix: i64,
    style: &str,
    zone: fn(i64) -> exo_rpc::local_time::LocalDate,
) -> String {
    if style == "R" {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(unix);
        let diff = unix - now;
        let abs = diff.abs();
        let unit = if abs < 60 {
            format!("{abs}s")
        } else if abs < 3600 {
            format!("{}m", abs / 60)
        } else if abs < 86_400 {
            format!("{}h", abs / 3600)
        } else {
            format!("{}d", abs / 86_400)
        };
        return if diff >= 0 {
            format!("in {unit}")
        } else {
            format!("{unit} ago")
        };
    }
    let at = zone(unix);
    let (year, m, d, hour, minute) = (at.year, at.month, at.day, at.hour, at.min);
    match style {
        "t" | "T" => format!("{hour:02}:{minute:02}"),
        "d" | "D" => format!("{year:04}-{m:02}-{d:02}"),
        _ => format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}"),
    }
}

#[cfg(test)]
pub fn parse_inline(input: &str, mentions: &[DiscordUser], reveal_spoilers: bool) -> ParsedInline {
    let empty = HashMap::new();
    parse_inline_with_channels(input, mentions, &empty, reveal_spoilers)
}

#[allow(dead_code)]
pub fn parse_inline_with_channels(
    input: &str,
    mentions: &[DiscordUser],
    channels: &HashMap<String, String>,
    reveal_spoilers: bool,
) -> ParsedInline {
    let ch_fn = |id: &str| channels.get(id).map(String::as_str);
    let role_fn = |id: &str| {
        channels.get(&format!("&{id}")).map(|name| ResolvedRole {
            name: name.as_str(),
            color: None,
        })
    };
    parse_inline_with_lookup(input, mentions, &ch_fn, &role_fn, reveal_spoilers)
}

pub(crate) fn parse_inline_with_lookup<'a>(
    input: &str,
    mentions: &[DiscordUser],
    channel_lookup: &dyn Fn(&str) -> Option<&'a str>,
    role_lookup: &dyn Fn(&str) -> Option<ResolvedRole<'a>>,
    reveal_spoilers: bool,
) -> ParsedInline {
    let no_sc = |_: &str| None;
    parse_inline_with_all_lookups(
        input,
        mentions,
        channel_lookup,
        role_lookup,
        &no_sc,
        reveal_spoilers,
    )
}

pub(crate) fn parse_inline_with_all_lookups<'a>(
    input: &str,
    mentions: &[DiscordUser],
    channel_lookup: &dyn Fn(&str) -> Option<&'a str>,
    role_lookup: &dyn Fn(&str) -> Option<ResolvedRole<'a>>,
    shortcode_lookup: &dyn Fn(&str) -> Option<(String, bool)>,
    reveal_spoilers: bool,
) -> ParsedInline {
    let mut out = ParsedInline {
        plain: String::with_capacity(input.len()),
        spans: Vec::new(),
        strikes: Vec::new(),
        links: Vec::new(),
        custom_emojis: Vec::new(),
        has_spoiler: false,
    };
    let cx = InlineCx {
        mentions,
        channel_lookup,
        role_lookup,
        shortcode_lookup,
        reveal_spoilers,
    };
    parse_into(input, &cx, &mut out);
    out
}

struct InlineCx<'m, 'a, 'b> {
    mentions: &'m [DiscordUser],
    channel_lookup: &'b dyn Fn(&str) -> Option<&'a str>,
    role_lookup: &'b dyn Fn(&str) -> Option<ResolvedRole<'a>>,
    shortcode_lookup: &'b dyn Fn(&str) -> Option<(String, bool)>,
    reveal_spoilers: bool,
}

fn parse_styled(
    inner: &str,
    cx: &InlineCx<'_, '_, '_>,
    out: &mut ParsedInline,
    style: impl FnOnce(&mut Span),
) -> (usize, usize) {
    let start = out.plain.len();
    let mark = out.spans.len();
    parse_into(inner, cx, out);
    let end = out.plain.len();
    let mut sp = Span::new(start, end);
    style(&mut sp);
    out.spans.insert(mark, sp);
    (start, end)
}

fn parse_into(input: &str, cx: &InlineCx<'_, '_, '_>, out: &mut ParsedInline) {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        if bytes[i] == b'`'
            && let Some(end_rel) = input[i + 1..].find('`')
            && end_rel > 0
        {
            let inner = &input[i + 1..i + 1 + end_rel];
            let start = out.plain.len();
            out.plain.push(' ');
            out.plain.push_str(inner);
            out.plain.push(' ');
            let end = out.plain.len();
            let mut sp = Span::new(start, end).bg(md_code_bg(), 2.0);
            sp.mono = true;
            sp.size = Some(type_small().size);
            sp.color = Some(md_code_fg());
            out.spans.push(sp);
            i = i + 2 + end_rel;
            continue;
        }

        if input[i..].starts_with("||")
            && let Some(end_rel) = input[i + 2..].find("||")
            && end_rel > 0
        {
            out.has_spoiler = true;
            let inner = &input[i + 2..i + 2 + end_rel];
            if cx.reveal_spoilers {
                parse_styled(inner, cx, out, |sp| {
                    sp.bg = Some(subtle_fill());
                    sp.bg_pad = 2.0;
                    sp.color = Some(FG);
                });
            } else {
                let start = out.plain.len();
                out.plain.push_str(" spoiler ");
                let end = out.plain.len();
                let mut sp = Span::new(start, end).bg(md_spoiler_hidden_bg(), 2.0);
                sp.color = Some(fg_faint());
                out.spans.push(sp);
            }
            i = i + 4 + end_rel;
            continue;
        }

        if input[i..].starts_with("***")
            && let Some(end_rel) = input[i + 3..].find("***")
            && end_rel > 0
        {
            let inner = &input[i + 3..i + 3 + end_rel];
            parse_styled(inner, cx, out, |sp| {
                sp.weight = Some(680.0);
                sp.italic = true;
            });
            i = i + 6 + end_rel;
            continue;
        }

        if input[i..].starts_with("**")
            && let Some(end_rel) = input[i + 2..].find("**")
            && end_rel > 0
        {
            let inner = &input[i + 2..i + 2 + end_rel];
            parse_styled(inner, cx, out, |sp| sp.weight = Some(680.0));
            i = i + 4 + end_rel;
            continue;
        }

        if input[i..].starts_with("~~")
            && let Some(end_rel) = input[i + 2..].find("~~")
            && end_rel > 0
        {
            let inner = &input[i + 2..i + 2 + end_rel];
            let range = parse_styled(inner, cx, out, |sp| sp.color = Some(fg_muted()));
            out.strikes.push(range);
            i = i + 4 + end_rel;
            continue;
        }

        if input[i..].starts_with("__")
            && let Some(end_rel) = input[i + 2..].find("__")
            && end_rel > 0
        {
            let inner = &input[i + 2..i + 2 + end_rel];
            parse_styled(inner, cx, out, |sp| sp.underline = Some(FG));
            i = i + 4 + end_rel;
            continue;
        }

        if bytes[i] == b'*'
            && !input[i..].starts_with("**")
            && let Some(end_rel) = input[i + 1..].find('*')
            && end_rel > 0
        {
            let inner = &input[i + 1..i + 1 + end_rel];
            parse_styled(inner, cx, out, |sp| sp.italic = true);
            i = i + 2 + end_rel;
            continue;
        }

        if bytes[i] == b'<'
            && let Some(close_rel) = input[i + 1..].find('>')
        {
            let token = &input[i + 1..i + 1 + close_rel];
            if let Some(uid) = token.strip_prefix("@!").or_else(|| token.strip_prefix('@'))
                && !uid.starts_with('&')
                && uid.chars().all(|c| c.is_ascii_digit())
            {
                let label = cx
                    .mentions
                    .iter()
                    .find(|u| u.id == uid)
                    .map(|u| {
                        u.global_name
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&u.username)
                            .to_string()
                    })
                    .unwrap_or_else(|| "user".into());
                let start = out.plain.len();
                out.plain.push_str(&format!(" @{label} "));
                let end = out.plain.len();
                let mut sp = Span::new(start, end).bg(md_mention_bg(), 2.0);
                sp.color = Some(md_mention_fg());
                sp.weight = Some(560.0);
                out.spans.push(sp);
                i = i + 2 + close_rel;
                continue;
            }
            if let Some(rid) = token.strip_prefix("@&")
                && rid.chars().all(|c| c.is_ascii_digit())
            {
                let start = out.plain.len();
                let resolved = (cx.role_lookup)(rid);
                let label = resolved
                    .filter(|r| !r.name.is_empty())
                    .map(|r| format!(" @{} ", r.name.trim_start_matches('@')))
                    .unwrap_or_else(|| " @role ".into());
                let (bg, fg) = match resolved.and_then(|r| r.color) {
                    Some(c) => (c.alpha(0.14), lift_accent_color(c)),
                    None => (md_mention_bg(), md_mention_fg()),
                };
                out.plain.push_str(&label);
                let end = out.plain.len();
                let mut sp = Span::new(start, end).bg(bg, 2.0);
                sp.color = Some(fg);
                sp.weight = Some(560.0);
                out.spans.push(sp);
                i = i + 2 + close_rel;
                continue;
            }
            if let Some(cid) = token.strip_prefix('#')
                && cid.chars().all(|c| c.is_ascii_digit())
            {
                let start = out.plain.len();
                let label = (cx.channel_lookup)(cid)
                    .filter(|name| !name.is_empty())
                    .map(|name| format!(" #{name} "))
                    .unwrap_or_else(|| " #channel ".into());
                out.plain.push_str(&label);
                let end = out.plain.len();
                let mut sp = Span::new(start, end).bg(subtle_fill(), 2.0);
                sp.color = Some(FG);
                sp.weight = Some(540.0);
                out.spans.push(sp);
                i = i + 2 + close_rel;
                continue;
            }
            if token.starts_with("https://") || token.starts_with("http://") {
                push_url(out, token);
                i = i + 2 + close_rel;
                continue;
            }
            let custom_em = if let Some(rest) = token.strip_prefix("a:") {
                Some((true, rest))
            } else {
                token.strip_prefix(':').map(|rest| (false, rest))
            };
            if let Some((animated, rest)) = custom_em
                && let Some((ename, eid)) = rest.split_once(':')
                && !ename.is_empty()
                && !eid.is_empty()
                && eid.chars().all(|c| c.is_ascii_digit())
            {
                let start = out.plain.len();
                out.plain.push_str(&format!(":{ename}:"));
                let end = out.plain.len();
                out.custom_emojis.push(InlineCustomEmoji {
                    start,
                    end,
                    id: eid.to_string(),
                    name: ename.to_string(),
                    animated,
                });
                i = i + 2 + close_rel;
                continue;
            }
            if let Some(rest) = token.strip_prefix("t:") {
                let mut parts = rest.split(':');
                let ts_part = parts.next().unwrap_or("");
                let style = parts.next().unwrap_or("f");
                if let Ok(unix) = ts_part.parse::<i64>() {
                    let formatted =
                        format_discord_timestamp(unix, style, exo_rpc::local_time::to_local_date);
                    let start = out.plain.len();
                    out.plain.push_str(&format!(" {formatted} "));
                    let end = out.plain.len();
                    let mut sp = Span::new(start, end).bg(subtle_fill(), 2.0);
                    sp.color = Some(fg_muted());
                    out.spans.push(sp);
                    i = i + 2 + close_rel;
                    continue;
                }
            }
        }

        if input[i..].starts_with("@everyone") || input[i..].starts_with("@here") {
            let word = if input[i..].starts_with("@everyone") {
                "@everyone"
            } else {
                "@here"
            };
            let start = out.plain.len();
            out.plain.push_str(&format!(" {word} "));
            let end = out.plain.len();
            let mut sp = Span::new(start, end).bg(md_mention_bg(), 2.0);
            sp.color = Some(md_mention_fg());
            sp.weight = Some(600.0);
            out.spans.push(sp);
            i += word.len();
            continue;
        }

        if bytes[i] == b'['
            && let Some(mid) = input[i + 1..].find("](")
        {
            let label = &input[i + 1..i + 1 + mid];
            let url_start = i + 1 + mid + 2;
            if !label.is_empty()
                && !label.contains('\n')
                && let Some(close_paren) = input[url_start..].find(')')
            {
                let raw_url = input[url_start..url_start + close_paren]
                    .trim()
                    .trim_start_matches('<')
                    .trim_end_matches('>');
                if raw_url.starts_with("https://") || raw_url.starts_with("http://") {
                    let (start, end) = parse_styled(label, cx, out, |sp| {
                        sp.color = Some(FG);
                        sp.underline = Some(FG);
                    });
                    out.links.push((start, end, raw_url.to_string()));
                    i = url_start + close_paren + 1;
                    continue;
                }
            }
        }

        if input[i..].starts_with("https://") || input[i..].starts_with("http://") {
            let end_rel = input[i..]
                .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>'))
                .unwrap_or(len - i);
            push_url(out, &input[i..i + end_rel]);
            i += end_rel;
            continue;
        }

        if bytes[i] == b':' {
            let prev_blocks = i > 0
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'/'
                    || bytes[i - 1] == b':');
            if !prev_blocks
                && let Some(end_rel) = input[i + 1..].find(':')
                && (2..=34).contains(&end_rel)
            {
                let candidate = &input[i + 1..i + 1 + end_rel];
                if candidate
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'~'))
                    && let Some((eid, animated)) = (cx.shortcode_lookup)(candidate)
                    && !eid.is_empty()
                {
                    let start = out.plain.len();
                    out.plain.push_str(&format!(":{candidate}:"));
                    let end = out.plain.len();
                    out.custom_emojis.push(InlineCustomEmoji {
                        start,
                        end,
                        id: eid,
                        name: candidate.to_string(),
                        animated,
                    });
                    i = i + 2 + end_rel;
                    continue;
                }
            }
        }

        let ch = input[i..].chars().next().unwrap_or(' ');
        out.plain.push(ch);
        i += ch.len_utf8();
    }
}

pub fn lookalike_question(brand: &str) -> String {
    if brand.is_empty() {
        "This link hides where it goes. Press it again to open it anyway.".into()
    } else {
        format!("Fake {brand} link? Press it again to open it anyway.")
    }
}

fn push_url(out: &mut ParsedInline, url: &str) {
    let start = out.plain.len();
    out.plain.push_str(url);
    let end = out.plain.len();
    let mut sp = Span::new(start, end);
    sp.color = Some(link_fg());
    out.spans.push(sp);
    out.links.push((start, end, url.to_string()));
}

pub(crate) fn extract_custom_emojis(content: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let bytes = content.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        if bytes[i] == b'<'
            && let Some(close_rel) = content[i + 1..].find('>')
        {
            let token = &content[i + 1..i + 1 + close_rel];
            let pair = if let Some(rest) = token.strip_prefix("a:") {
                Some((true, rest))
            } else {
                token.strip_prefix(':').map(|rest| (false, rest))
            };
            if let Some((animated, rest)) = pair
                && let Some((ename, eid)) = rest.split_once(':')
                && !ename.is_empty()
                && !eid.is_empty()
                && eid.chars().all(|c| c.is_ascii_digit())
            {
                let id_s = eid.to_string();
                if !out.iter().any(|(k, a)| k == &id_s && *a == animated) {
                    out.push((id_s, animated));
                }
                i = i + 2 + close_rel;
                continue;
            }
        }
        let ch = content[i..].chars().next().unwrap_or(' ');
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn extract_shortcodes(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = content.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        if bytes[i] == b':' {
            let prev_blocks = i > 0
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'/'
                    || bytes[i - 1] == b':');
            if !prev_blocks
                && let Some(end_rel) = content[i + 1..].find(':')
                && (2..=34).contains(&end_rel)
            {
                let candidate = &content[i + 1..i + 1 + end_rel];
                if candidate
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'~'))
                {
                    if !out.iter().any(|s: &String| s == candidate) {
                        out.push(candidate.to_string());
                    }
                    i = i + 2 + end_rel;
                    continue;
                }
            }
        }
        let ch = content[i..].chars().next().unwrap_or(' ');
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn is_custom_emoji_only_message(content: &str) -> bool {
    let mut rest = content.trim();
    if rest.is_empty() {
        return false;
    }
    let mut count = 0usize;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let Some(after_lt) = rest.strip_prefix('<') else {
            return false;
        };
        let Some(close) = after_lt.find('>') else {
            return false;
        };
        let token = &after_lt[..close];
        let body = token.strip_prefix("a:").or_else(|| token.strip_prefix(':'));
        let Some(body) = body else {
            return false;
        };
        let Some((name, id)) = body.split_once(':') else {
            return false;
        };
        if name.is_empty() || id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        count += 1;
        if count > 27 {
            return false;
        }
        rest = &after_lt[close + 1..];
    }
    count > 0
}

#[allow(clippy::too_many_arguments)]
fn render_inline_text<'a>(
    line: &str,
    mentions: &[DiscordUser],
    channel_lookup: &dyn Fn(&str) -> Option<&'a str>,
    role_lookup: &dyn Fn(&str) -> Option<ResolvedRole<'a>>,
    shortcode_lookup: &dyn Fn(&str) -> Option<(String, bool)>,
    emoji_resolver: &dyn Fn(&str, bool, f32) -> Option<Pixels>,
    style: TextStyle,
    color: Color,
    msg_id: &str,
    reveal_spoilers: bool,
    jumbo_emoji: bool,
    selectable: bool,
) -> El {
    let mut parsed = parse_inline_with_all_lookups(
        line,
        mentions,
        channel_lookup,
        role_lookup,
        shortcode_lookup,
        reveal_spoilers,
    );
    let emoji_px = if jumbo_emoji {
        40.0
    } else {
        (style.size * 1.35).clamp(16.0, 26.0)
    };
    let ascent = if jumbo_emoji { 34.0 } else { emoji_px * 0.80 };
    let descent = if jumbo_emoji { 6.0 } else { emoji_px * 0.20 };
    let mut inline_imgs: Vec<(std::ops::Range<usize>, InlineImage)> = Vec::new();
    for em in &parsed.custom_emojis {
        if let Some(pixels) = emoji_resolver(&em.id, em.animated, emoji_px) {
            inline_imgs.push((
                em.start..em.end,
                InlineImage::new(pixels, emoji_px, ascent, descent),
            ));
        } else {
            let mut sp = Span::new(em.start, em.end).bg(subtle_fill(), 2.0);
            sp.color = Some(fg_muted());
            parsed.spans.push(sp);
        }
    }
    let mut t = text(parsed.plain)
        .font(style)
        .color(color)
        .w_full()
        .wrap()
        .selectable(selectable)
        .span_radius(4.0);
    if !parsed.spans.is_empty() {
        t = t.spans(parsed.spans);
    }
    for (range, img) in inline_imgs {
        t = t.inline_image(range, img);
    }
    for (a, b) in parsed.strikes {
        t = t.strike(a, b, None);
    }
    if !parsed.links.is_empty() {
        for (a, b, url) in parsed.links {
            t = t.link(Link::new(a..b, url).hover(LinkPaint::new().underline(link_fg())));
        }
        t = t.on_link(|s: &mut AppState, url: &str, _| s.open_message_link(url));
    }
    if parsed.has_spoiler && !reveal_spoilers {
        let mid = msg_id.to_string();
        return el()
            .role("button")
            .label_static("Reveal spoiler")
            .focusable(true)
            .w_full()
            .min_h(24.0)
            .radius(RADIUS_SMALL)
            .cursor(Cursor::Pointer)
            .hover(hover_fill())
            .press(pressed_fill())
            .press_scale(ROW_PRESS_SCALE)
            .hover_motion(SPRING_QUICK, SPRING_BASE)
            .motion(SPRING_QUICK)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, focus_ring_color())
            .hit()
            .press_on_down()
            .on_press(move |s: &mut AppState| {
                s.discord.revealed_spoilers.insert(mid.clone());
            })
            .child(t);
    }
    t
}

#[allow(dead_code)]
pub fn render_markdown(
    content: &str,
    mentions: &[DiscordUser],
    msg_id: &str,
    reveal_spoilers: bool,
) -> El {
    let no_ch = |_: &str| None;
    let no_role = |_: &str| None;
    render_markdown_with_lookup(content, mentions, &no_ch, &no_role, msg_id, reveal_spoilers)
}

#[allow(dead_code)]
pub fn render_markdown_with_channels(
    content: &str,
    mentions: &[DiscordUser],
    channels: &HashMap<String, String>,
    msg_id: &str,
    reveal_spoilers: bool,
) -> El {
    let ch_fn = |id: &str| channels.get(id).map(String::as_str);
    let role_fn = |id: &str| {
        channels.get(&format!("&{id}")).map(|name| ResolvedRole {
            name: name.as_str(),
            color: None,
        })
    };
    render_markdown_with_lookup(content, mentions, &ch_fn, &role_fn, msg_id, reveal_spoilers)
}

pub(crate) fn render_markdown_with_lookup<'a>(
    content: &str,
    mentions: &[DiscordUser],
    channel_lookup: &dyn Fn(&str) -> Option<&'a str>,
    role_lookup: &dyn Fn(&str) -> Option<ResolvedRole<'a>>,
    msg_id: &str,
    reveal_spoilers: bool,
) -> El {
    let no_emoji = |_: &str, _: bool, _: f32| None;
    render_markdown_rich(
        content,
        mentions,
        channel_lookup,
        role_lookup,
        &no_emoji,
        msg_id,
        reveal_spoilers,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_inline_rich<'a>(
    line: &str,
    mentions: &[DiscordUser],
    channel_lookup: &dyn Fn(&str) -> Option<&'a str>,
    role_lookup: &dyn Fn(&str) -> Option<ResolvedRole<'a>>,
    shortcode_lookup: &dyn Fn(&str) -> Option<(String, bool)>,
    emoji_resolver: &dyn Fn(&str, bool, f32) -> Option<Pixels>,
    style: TextStyle,
    color: Color,
    msg_id: &str,
    reveal_spoilers: bool,
    selectable: bool,
) -> El {
    render_inline_text(
        line,
        mentions,
        channel_lookup,
        role_lookup,
        shortcode_lookup,
        emoji_resolver,
        style,
        color,
        msg_id,
        reveal_spoilers,
        false,
        selectable,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_markdown_rich<'a>(
    content: &str,
    mentions: &[DiscordUser],
    channel_lookup: &dyn Fn(&str) -> Option<&'a str>,
    role_lookup: &dyn Fn(&str) -> Option<ResolvedRole<'a>>,
    emoji_resolver: &dyn Fn(&str, bool, f32) -> Option<Pixels>,
    msg_id: &str,
    reveal_spoilers: bool,
) -> El {
    let no_sc = |_: &str| None;
    render_markdown_full(
        content,
        mentions,
        channel_lookup,
        role_lookup,
        &no_sc,
        emoji_resolver,
        msg_id,
        reveal_spoilers,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_markdown_full<'a>(
    content: &str,
    mentions: &[DiscordUser],
    channel_lookup: &dyn Fn(&str) -> Option<&'a str>,
    role_lookup: &dyn Fn(&str) -> Option<ResolvedRole<'a>>,
    shortcode_lookup: &dyn Fn(&str) -> Option<(String, bool)>,
    emoji_resolver: &dyn Fn(&str, bool, f32) -> Option<Pixels>,
    msg_id: &str,
    reveal_spoilers: bool,
) -> El {
    if content.is_empty() {
        return el();
    }
    let jumbo = is_custom_emoji_only_message(content);
    let mut blocks = col().w_full().gap(6.0);
    let lines: Vec<&str> = content.lines().collect();
    let mut idx = 0usize;

    while idx < lines.len() {
        let line = lines[idx];
        if let Some(fence_rest) = line.trim_start().strip_prefix("```") {
            let lang = fence_rest.trim().to_string();
            idx += 1;
            let mut code_lines = Vec::new();
            while idx < lines.len() && !lines[idx].trim_start().starts_with("```") {
                code_lines.push(lines[idx]);
                idx += 1;
            }
            if idx < lines.len() {
                idx += 1;
            }
            let code_body = code_lines.join("\n");
            let mut slab = col()
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(6.0)
                .radius(RADIUS_SMALL)
                .fill(md_code_block_bg())
                .border(1.0, glass_rim());
            if !lang.is_empty() {
                slab = slab.child(text(lang).font(type_label()).color(fg_faint()));
            }
            let mut mono_sp = Span::new(0, code_body.len());
            mono_sp.mono = true;
            mono_sp.size = Some(type_small().size);
            mono_sp.color = Some(md_code_fg());
            slab = slab.child(
                text(code_body)
                    .font(type_small())
                    .color(md_code_fg())
                    .spans(vec![mono_sp])
                    .w_full()
                    .wrap()
                    .selectable(true),
            );
            blocks = blocks.child(slab);
            continue;
        }

        if line.starts_with("> ") || line == ">" {
            let mut quote_lines = Vec::new();
            while idx < lines.len() && (lines[idx].starts_with("> ") || lines[idx] == ">") {
                quote_lines.push(lines[idx].strip_prefix("> ").unwrap_or(""));
                idx += 1;
            }
            let joined = quote_lines.join("\n");
            blocks = blocks.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .child(el().w(3.0).radius(2.0).fill(md_quote_bar()))
                    .child(col().grow(1.0).min_w(0.0).child(render_inline_text(
                        &joined,
                        mentions,
                        channel_lookup,
                        role_lookup,
                        shortcode_lookup,
                        emoji_resolver,
                        type_body(),
                        fg_muted(),
                        msg_id,
                        reveal_spoilers,
                        false,
                        true,
                    ))),
            );
            continue;
        }

        if let Some(sub) = line.strip_prefix("-# ") {
            blocks = blocks.child(render_inline_text(
                sub,
                mentions,
                channel_lookup,
                role_lookup,
                shortcode_lookup,
                emoji_resolver,
                type_label(),
                fg_faint(),
                msg_id,
                reveal_spoilers,
                false,
                true,
            ));
            idx += 1;
            continue;
        }
        if let Some(h) = line.strip_prefix("### ") {
            blocks = blocks.child(render_inline_text(
                h,
                mentions,
                channel_lookup,
                role_lookup,
                shortcode_lookup,
                emoji_resolver,
                type_section(),
                FG,
                msg_id,
                reveal_spoilers,
                false,
                true,
            ));
            idx += 1;
            continue;
        }
        if let Some(h) = line.strip_prefix("## ") {
            blocks = blocks.child(render_inline_text(
                h,
                mentions,
                channel_lookup,
                role_lookup,
                shortcode_lookup,
                emoji_resolver,
                type_title(),
                FG,
                msg_id,
                reveal_spoilers,
                false,
                true,
            ));
            idx += 1;
            continue;
        }
        if let Some(h) = line.strip_prefix("# ") {
            blocks = blocks.child(render_inline_text(
                h,
                mentions,
                channel_lookup,
                role_lookup,
                shortcode_lookup,
                emoji_resolver,
                type_title(),
                FG,
                msg_id,
                reveal_spoilers,
                false,
                true,
            ));
            idx += 1;
            continue;
        }

        let mut para = Vec::new();
        while idx < lines.len() {
            let cur = lines[idx];
            if cur.trim_start().starts_with("```")
                || cur.starts_with("> ")
                || cur == ">"
                || cur.starts_with("-# ")
                || cur.starts_with("# ")
                || cur.starts_with("## ")
                || cur.starts_with("### ")
            {
                break;
            }
            para.push(cur);
            idx += 1;
        }
        let joined = para.join("\n");
        if !joined.trim().is_empty() {
            blocks = blocks.child(render_inline_text(
                &joined,
                mentions,
                channel_lookup,
                role_lookup,
                shortcode_lookup,
                emoji_resolver,
                type_body(),
                FG,
                msg_id,
                reveal_spoilers,
                jumbo,
                true,
            ));
        }
    }

    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_kit::hex;

    #[test]
    fn parses_bold_code_strike_spoiler_and_mentions() {
        let mentions = vec![DiscordUser {
            id: "200001".into(),
            username: "ada".into(),
            global_name: Some("Ada".into()),
            avatar: None,
            bot: false,
        }];
        let p = parse_inline(
            "Hey <@200001> **ready** for `cargo test` ~~old~~ ||secret||",
            &mentions,
            false,
        );
        assert!(p.plain.contains("@Ada"));
        assert!(p.plain.contains("ready"));
        assert!(p.plain.contains("cargo test"));
        assert!(p.plain.contains("spoiler"));
        assert!(p.has_spoiler);
        assert_eq!(p.strikes.len(), 1);
        assert!(p.spans.len() >= 4);

        let revealed = parse_inline("||secret||", &mentions, true);
        assert_eq!(revealed.plain, "secret");

        let role_ts = parse_inline("Ping <@&999> at <t:1700000000:d>", &mentions, false);
        assert!(role_ts.plain.contains("@role"));
        let expected_local =
            format_discord_timestamp(1700000000, "d", exo_rpc::local_time::to_local_date);
        assert!(role_ts.plain.contains(&expected_local));
        assert_eq!(
            format_discord_timestamp(1700000000, "d", exo_rpc::local_time::to_utc_date),
            "2023-11-14"
        );

        let mut ch_map = HashMap::new();
        ch_map.insert("12345".into(), "rules".into());
        ch_map.insert("&999".into(), "Moderator".into());
        let named = parse_inline_with_channels("Ping <@&999>", &mentions, &ch_map, false);
        assert!(named.plain.contains("@Moderator"));
        let linked = parse_inline_with_channels(
            "[Download Exo Launcher](https://getexo.app/download/launcher) · See <#12345>",
            &mentions,
            &ch_map,
            false,
        );
        assert!(linked.plain.contains("Download Exo Launcher"));
        assert!(!linked.plain.contains("https://"));
        assert!(linked.plain.contains("#rules"));
    }

    fn covers(p: &ParsedInline, start: usize, end: usize, test: fn(&Span) -> bool) -> bool {
        p.spans
            .iter()
            .any(|s| s.start as usize == start && s.end as usize == end && test(s))
    }

    #[test]
    fn masked_links_render_inside_bold_italic_and_underline() {
        let p = parse_inline(
            "**[Download Exo Launcher](https://getexo.app/download/launcher)** · [Changelog](https://getexo.app/changelog)",
            &[],
            false,
        );
        assert_eq!(p.plain, "Download Exo Launcher · Changelog");
        let end = "Download Exo Launcher".len();
        assert!(covers(&p, 0, end, |s| s.weight == Some(680.0)));
        assert!(covers(&p, 0, end, |s| s.underline.is_some()));
        let cl = p.plain.find("Changelog").unwrap();
        assert!(covers(&p, cl, p.plain.len(), |s| s.underline.is_some()));

        let cases: [(&str, fn(&Span) -> bool); 3] = [
            ("*[Docs](https://getexo.app/help)*", |s| s.italic),
            ("__[Docs](https://getexo.app/help)__", |s| {
                s.underline.is_some() && s.color.is_none()
            }),
            ("~~[Docs](https://getexo.app/help)~~", |s| {
                s.color == Some(fg_muted())
            }),
        ];
        for (src, style) in cases {
            let p = parse_inline(src, &[], false);
            assert_eq!(p.plain, "Docs", "{src}");
            assert!(covers(&p, 0, 4, style), "{src}");
            assert!(covers(&p, 0, 4, |s| s.underline.is_some()), "{src}");
        }
    }

    #[test]
    fn link_text_keeps_bold_italic_and_underline() {
        let p = parse_inline(
            "[**Download** *now* __here__](https://getexo.app/download/launcher)",
            &[],
            false,
        );
        assert_eq!(p.plain, "Download now here");
        assert!(covers(&p, 0, p.plain.len(), |s| s.underline.is_some()));
        assert!(covers(&p, 0, 8, |s| s.weight == Some(680.0)));
        assert!(covers(&p, 9, 12, |s| s.italic));
        assert!(covers(&p, 13, 17, |s| s.underline.is_some() && s.color.is_none()));
        assert_eq!(
            p.links,
            vec![(0, 17, "https://getexo.app/download/launcher".to_string())]
        );
    }

    #[test]
    fn triple_stars_are_bold_italic_and_double_underscores_underline() {
        let p = parse_inline("***both*** and __under__", &[], false);
        assert_eq!(p.plain, "both and under");
        assert!(covers(&p, 0, 4, |s| s.italic && s.weight == Some(680.0)));
        let u = p.plain.find("under").unwrap();
        assert!(covers(&p, u, u + 5, |s| s.underline.is_some()
            && s.weight.is_none()));
    }

    #[test]
    fn a_lookalike_link_asks_before_it_opens() {
        assert_eq!(
            lookalike_question("Discord"),
            "Fake Discord link? Press it again to open it anyway."
        );
        assert_eq!(
            lookalike_question(""),
            "This link hides where it goes. Press it again to open it anyway."
        );
        let mut s = AppState::default();
        s.discord.link_confirm = Some("https://disc0rd.gift/x".into());
        s.open_message_link("https://getexo.app/help");
        assert_eq!(s.discord.link_confirm, None);
    }

    #[test]
    fn masked_bare_and_angle_links_are_pressable() {
        let p = parse_inline(
            "[Help](https://getexo.app/help) https://getexo.app/a <https://getexo.app/b>",
            &[],
            false,
        );
        assert_eq!(p.plain, "Help https://getexo.app/a https://getexo.app/b");
        let a = p.plain.find("https://getexo.app/a").unwrap();
        let b = p.plain.find("https://getexo.app/b").unwrap();
        assert_eq!(
            p.links,
            vec![
                (0, 4, "https://getexo.app/help".to_string()),
                (a, a + 20, "https://getexo.app/a".to_string()),
                (b, b + 20, "https://getexo.app/b".to_string()),
            ]
        );
        assert!(
            parse_inline("[x](javascript:alert)", &[], false)
                .links
                .is_empty()
        );
        assert!(
            parse_inline("||https://getexo.app/s||", &[], false)
                .links
                .is_empty()
        );
    }

    #[test]
    fn role_mentions_resolve_name_and_lifted_color() {
        let role_color = hex(0x1a2b5c, 1.0);
        let no_ch = |_: &str| None;
        let role_fn = |id: &str| {
            (id == "900001").then_some(ResolvedRole {
                name: "Squad",
                color: Some(role_color),
            })
        };
        let parsed = parse_inline_with_lookup(
            "Queue up <@&900001> and <@&999999>",
            &[],
            &no_ch,
            &role_fn,
            false,
        );
        assert!(parsed.plain.contains("@Squad"));
        assert!(parsed.plain.contains("@role"));
        let squad_start = parsed.plain.find(" @Squad ").unwrap();
        let squad_span = parsed
            .spans
            .iter()
            .find(|sp| sp.start as usize == squad_start)
            .expect("squad role span");
        let fg = squad_span.color.expect("role fg");
        let luma = 0.2126 * fg.r + 0.7152 * fg.g + 0.0722 * fg.b;
        assert!(luma >= 0.47, "lifted role mention luminance was {luma}");
        assert_eq!(squad_span.bg, Some(role_color.alpha(0.14)));

        let fallback_start = parsed.plain.find(" @role ").unwrap();
        let fallback_span = parsed
            .spans
            .iter()
            .find(|sp| sp.start as usize == fallback_start)
            .expect("fallback role span");
        assert_eq!(fallback_span.color, Some(md_mention_fg()));
        assert_eq!(fallback_span.bg, Some(md_mention_bg()));
    }

    #[test]
    fn custom_emoji_extracts_and_resolves_inline_images() {
        let extracted = extract_custom_emojis("hi <:wave:111> and <a:party:222> <:wave:111>");
        assert_eq!(
            extracted,
            vec![("111".to_string(), false), ("222".to_string(), true)]
        );
        assert!(is_custom_emoji_only_message("<:wave:111> <a:party:222>"));
        assert!(!is_custom_emoji_only_message("hello <:wave:111>"));

        let no_ch = |_: &str| None;
        let no_role = |_: &str| None;
        let seen = std::cell::RefCell::new(Vec::new());
        let resolver = |id: &str, animated: bool, px: f32| {
            seen.borrow_mut()
                .push((id.to_string(), animated, px > 28.0));
            None
        };
        let _ = render_markdown_rich(
            "<:wave:111> <a:party:222>",
            &[],
            &no_ch,
            &no_role,
            &resolver,
            "m1",
            true,
        );
        assert_eq!(
            *seen.borrow(),
            vec![
                ("111".to_string(), false, true),
                ("222".to_string(), true, true),
            ]
        );
    }
}
