use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

const ALLOWED_EXACT_IMAGE_HOSTS: &[&str] = &[
    "steamcdn-a.akamaihd.net",
    "store.steampowered.com",
    "cdn.discordapp.com",
    "i.imgur.com",
    "images.gog.com",
    "store-images.s-microsoft.com",
    "images-eds-ssl.xboxlive.com",
    "img.openmouse.app",
];

const ALLOWED_SUFFIX_IMAGE_HOSTS: &[&str] = &[
    "steamstatic.com",
    "epicgames.com",
    "unrealengine.com",
    "gog-statics.com",
    "discordapp.net",
    "ytimg.com",
    "mzstatic.com",
    "scdn.co",
    "spotifycdn.com",
    "googleusercontent.com",
    "tenor.com",
    "tenor.co",
    "giphy.com",
    "klipy.com",
];

const TENOR_FORMAT_CODES: &[&str] = &[
    "AAAPo/", "AAAP1/", "AAAP3/", "AAAPs/", "AAAP0/", "AAAP2/", "AAAP4/", "AAAPv/", "AAAAC/",
    "AAAAM/", "AAAAd/", "AAAAe/", "AAAAf/", "AAAAi/", "AAAAj/",
];

pub fn url_host(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("https://")?;
    let authority = rest.split('/').next().unwrap_or(rest);
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return None;
    }
    Some(authority.to_ascii_lowercase())
}

pub fn is_discord_proxy_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "media.discordapp.net" || h.ends_with(".discordapp.net")
}

pub fn is_discord_cdn_or_proxy_url(url: &str) -> bool {
    url_host(url).is_some_and(|h| h == "cdn.discordapp.com" || is_discord_proxy_host(&h))
}

fn is_tenor_host(host: &str) -> bool {
    host == "tenor.com"
        || host.ends_with(".tenor.com")
        || host == "tenor.co"
        || host.ends_with(".tenor.co")
}

fn is_giphy_host(host: &str) -> bool {
    host == "giphy.com" || host.ends_with(".giphy.com")
}

fn is_klipy_host(host: &str) -> bool {
    host == "klipy.com" || host.ends_with(".klipy.com")
}

pub fn is_video_url(url: &str) -> bool {
    let trimmed = url.trim();
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let path = base.split('#').next().unwrap_or(base).to_ascii_lowercase();
    if path.ends_with(".mp4") || path.ends_with(".webm") || path.ends_with(".mov") {
        return true;
    }
    if let Some(q) = query {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k.eq_ignore_ascii_case("format")
                && matches!(
                    v.to_ascii_lowercase().as_str(),
                    "mp4" | "webm" | "mov" | "video"
                )
            {
                return true;
            }
        }
    }
    false
}

pub fn is_mp4_url(url: &str) -> bool {
    let trimmed = url.trim();
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let path = base.split('#').next().unwrap_or(base).to_ascii_lowercase();
    if path.ends_with(".mp4") {
        return true;
    }
    if let Some(q) = query {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k.eq_ignore_ascii_case("format")
                && v.eq_ignore_ascii_case("mp4")
            {
                return true;
            }
        }
    }
    false
}

pub fn is_gif_url(url: &str) -> bool {
    let trimmed = url.trim();
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let path = base.split('#').next().unwrap_or(base).to_ascii_lowercase();
    if path.ends_with(".gif") {
        return true;
    }
    if let Some(q) = query {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k.eq_ignore_ascii_case("format")
                && v.eq_ignore_ascii_case("gif")
            {
                return true;
            }
        }
    }
    false
}

pub fn tenor_variant_url(url: &str, target_code: &str, target_ext: &str) -> Option<String> {
    let trimmed = url.trim();
    let host = url_host(trimmed)?;
    if !is_tenor_host(&host) {
        return None;
    }
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let mut matched = None;
    for code in TENOR_FORMAT_CODES {
        if let Some(pos) = base.find(code) {
            matched = Some((pos, code.len()));
            break;
        }
    }
    let (pos, len) = matched?;
    let mut converted = base.to_string();
    converted.replace_range(pos..pos + len, target_code);
    let lower = converted.to_ascii_lowercase();
    for ext in [".mp4", ".webm", ".gif", ".png", ".jpg", ".jpeg", ".webp"] {
        if lower.ends_with(ext) {
            converted.truncate(converted.len() - ext.len());
            converted.push('.');
            converted.push_str(target_ext);
            break;
        }
    }
    if let Some(q) = query
        && !q.is_empty()
    {
        converted.push('?');
        converted.push_str(q);
    }
    Some(converted)
}

pub fn tenor_poster_url(url: &str) -> Option<String> {
    tenor_variant_url(url, "AAAAe/", "png")
}

pub fn tenor_tinygif_url(url: &str) -> Option<String> {
    tenor_variant_url(url, "AAAAM/", "gif")
}

pub fn tenor_tinymp4_url(url: &str) -> Option<String> {
    tenor_variant_url(url, "AAAP1/", "mp4")
}

pub fn giphy_poster_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let host = url_host(trimmed)?;
    if !is_giphy_host(&host) {
        return None;
    }
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let slash = base.rfind('/')?;
    let file = base[slash + 1..].to_ascii_lowercase();
    if !matches!(
        file.as_str(),
        "giphy.mp4"
            | "giphy.webm"
            | "giphy.gif"
            | "giphy_s.gif"
            | "200.mp4"
            | "200.gif"
            | "200w.mp4"
            | "200w.gif"
            | "200w_s.gif"
    ) {
        return None;
    }
    let mut out = format!("{}/giphy_s.gif", &base[..slash]);
    if let Some(q) = query
        && !q.is_empty()
    {
        out.push('?');
        out.push_str(q);
    }
    Some(out)
}

pub fn normalize_gif_image_url(url: &str) -> String {
    let trimmed = url.trim();
    let Some(host) = url_host(trimmed) else {
        return trimmed.to_string();
    };
    if is_discord_proxy_host(&host) || host == "cdn.discordapp.com" {
        return trimmed.to_string();
    }
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let lower = base.to_ascii_lowercase();
    let is_video_ext = lower.ends_with(".mp4") || lower.ends_with(".webm");
    if !is_video_ext {
        return trimmed.to_string();
    }
    if is_tenor_host(&host) {
        return tenor_variant_url(trimmed, "AAAAC/", "gif").unwrap_or_else(|| {
            let ext_len = if lower.ends_with(".webm") { 5 } else { 4 };
            let stem = &base[..base.len() - ext_len];
            let mut out = format!("{stem}.gif");
            if let Some(q) = query
                && !q.is_empty()
            {
                out.push('?');
                out.push_str(q);
            }
            out
        });
    }
    if !is_giphy_host(&host) && !is_klipy_host(&host) {
        return trimmed.to_string();
    }
    let ext_len = if lower.ends_with(".webm") { 5 } else { 4 };
    let stem = &base[..base.len() - ext_len];
    let mut out = format!("{stem}.gif");
    if let Some(q) = query
        && !q.is_empty()
    {
        out.push('?');
        out.push_str(q);
    }
    out
}

pub fn discord_proxy_still_url(url: &str) -> String {
    let trimmed = url.trim();
    let Some(host) = url_host(trimmed) else {
        return trimmed.to_string();
    };
    if is_discord_proxy_host(&host) && !is_video_url(trimmed) {
        let (base, query) = match trimmed.split_once('?') {
            Some((b, q)) => (b, Some(q)),
            None => (trimmed, None),
        };
        let mut params: Vec<&str> = query
            .map(|q| {
                q.split('&')
                    .filter(|p| !p.is_empty())
                    .filter(|p| {
                        let k = p.split('=').next().unwrap_or("");
                        !k.eq_ignore_ascii_case("format") && !k.eq_ignore_ascii_case("animated")
                    })
                    .collect()
            })
            .unwrap_or_default();
        params.push("format=webp");
        return format!("{base}?{}", params.join("&"));
    }
    if let Some(p) = tenor_poster_url(trimmed) {
        return p;
    }
    if let Some(p) = giphy_poster_url(trimmed) {
        return p;
    }
    trimmed.to_string()
}

pub fn discord_avatar_url_for_motion(url: &str, animated: bool) -> String {
    let trimmed = url.trim();
    let Some(host) = url_host(trimmed) else {
        return trimmed.to_string();
    };
    if host != "cdn.discordapp.com" {
        return trimmed.to_string();
    }
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let Some(slash) = base.rfind('/') else {
        return trimmed.to_string();
    };
    let file = &base[slash + 1..];
    if !file.starts_with("a_") {
        return trimmed.to_string();
    }
    let lower_file = file.to_ascii_lowercase();
    let stem_end = [".webp", ".png", ".gif", ".jpg", ".jpeg"]
        .iter()
        .find_map(|ext| lower_file.strip_suffix(ext).map(|s| s.len()))
        .unwrap_or(file.len());
    let stem = &file[..stem_end];
    let target_ext = if animated { "gif" } else { "webp" };
    let mut out = format!("{}/{stem}.{target_ext}", &base[..slash]);
    if let Some(q) = query
        && !q.is_empty()
    {
        let kept: Vec<&str> = q
            .split('&')
            .filter(|p| !p.is_empty())
            .filter(|p| {
                let k = p.split('=').next().unwrap_or("");
                !k.eq_ignore_ascii_case("animated")
                    && (!animated || !k.eq_ignore_ascii_case("quality"))
            })
            .collect();
        if !kept.is_empty() {
            out.push('?');
            out.push_str(&kept.join("&"));
        }
    }
    out
}

pub fn is_animated_discord_avatar_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Some(host) = url_host(trimmed) else {
        return false;
    };
    if host != "cdn.discordapp.com" {
        return false;
    }
    let base = trimmed.split('?').next().unwrap_or(trimmed);
    base.rsplit('/').next().is_some_and(|f| f.starts_with("a_"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedGif {
    pub playable_video_url: Option<String>,
    pub animated_image_url: Option<String>,
    pub poster_url: Option<String>,
    pub open_url: String,
    pub save_url: Option<String>,
    pub title: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerGifMedia {
    pub poster_url: Option<String>,
    pub hover_video_url: Option<String>,
    pub hover_gif_url: Option<String>,
}

fn non_empty_opt(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}

fn pick_allowed_video_url(primary: Option<&str>, secondary: Option<&str>) -> Option<String> {
    let cands = [non_empty_opt(primary), non_empty_opt(secondary)];
    for cand in cands.into_iter().flatten() {
        if parse_allowed_https(cand).is_some() && is_mp4_url(cand) {
            return Some(cand.to_string());
        }
    }
    for cand in cands.into_iter().flatten() {
        if parse_allowed_https(cand).is_some() && is_video_url(cand) {
            return Some(cand.to_string());
        }
    }
    None
}

fn pick_allowed_image_url(primary: Option<&str>, secondary: Option<&str>) -> Option<String> {
    for cand in [non_empty_opt(primary), non_empty_opt(secondary)]
        .into_iter()
        .flatten()
    {
        if parse_allowed_https(cand).is_some() && !is_video_url(cand) {
            return Some(cand.to_string());
        }
    }
    None
}

pub fn classify_gif_embed(embed: &crate::DiscordEmbed) -> Option<ClassifiedGif> {
    let kind = embed.kind.as_deref().unwrap_or("");
    if kind == "gifv" {
        let vid_url = embed
            .video
            .as_ref()
            .and_then(|v| non_empty_opt(v.url.as_deref()));
        let vid_proxy = embed
            .video
            .as_ref()
            .and_then(|v| non_empty_opt(v.proxy_url.as_deref()));
        let playable_video_url = pick_allowed_video_url(vid_url, vid_proxy);
        let thumb_raw = embed
            .thumbnail
            .as_ref()
            .and_then(|m| pick_allowed_image_url(m.proxy_url.as_deref(), m.url.as_deref()));
        let img_raw = embed
            .image
            .as_ref()
            .and_then(|m| pick_allowed_image_url(m.proxy_url.as_deref(), m.url.as_deref()));
        let derived_poster = vid_url
            .and_then(|u| tenor_poster_url(u).or_else(|| giphy_poster_url(u)))
            .filter(|u| parse_allowed_https(u).is_some());
        let poster_url = thumb_raw
            .as_deref()
            .map(discord_proxy_still_url)
            .or_else(|| img_raw.as_deref().map(discord_proxy_still_url))
            .or(derived_poster);
        let animated_from_video = vid_url
            .and_then(|u| {
                tenor_tinygif_url(u).or_else(|| {
                    let norm = normalize_gif_image_url(u);
                    (!is_video_url(&norm) && parse_allowed_https(&norm).is_some()).then_some(norm)
                })
            })
            .filter(|u| parse_allowed_https(u).is_some());
        let animated_image_url = animated_from_video
            .or_else(|| img_raw.clone().filter(|u| is_gif_url(u)))
            .or_else(|| thumb_raw.clone().filter(|u| is_gif_url(u)));
        if playable_video_url.is_none() && animated_image_url.is_none() && poster_url.is_none() {
            return None;
        }
        let open_url = non_empty_opt(embed.url.as_deref())
            .map(str::to_string)
            .or_else(|| {
                embed
                    .thumbnail
                    .as_ref()
                    .and_then(|m| non_empty_opt(m.url.as_deref()))
                    .map(str::to_string)
            })
            .or_else(|| playable_video_url.clone())
            .or_else(|| animated_image_url.clone())
            .or_else(|| poster_url.clone())?;
        let save_url = animated_image_url
            .clone()
            .or_else(|| thumb_raw.clone())
            .or_else(|| img_raw.clone())
            .or_else(|| poster_url.clone());
        let media = embed
            .video
            .as_ref()
            .or(embed.thumbnail.as_ref())
            .or(embed.image.as_ref());
        return Some(ClassifiedGif {
            playable_video_url,
            animated_image_url,
            poster_url,
            open_url,
            save_url,
            title: embed.title.clone().unwrap_or_else(|| "GIF".into()),
            width: media.and_then(|m| m.width),
            height: media.and_then(|m| m.height),
        });
    }

    let candidate_media = if kind == "image" {
        embed.thumbnail.as_ref().or(embed.image.as_ref())
    } else if embed.title.is_none() && embed.description.is_none() && embed.fields.is_empty() {
        embed.image.as_ref().or(embed.thumbnail.as_ref())
    } else {
        None
    };
    if let Some(media) = candidate_media {
        let best = pick_allowed_image_url(media.proxy_url.as_deref(), media.url.as_deref())?;
        let raw_url = non_empty_opt(media.url.as_deref())
            .or_else(|| non_empty_opt(embed.url.as_deref()))
            .unwrap_or(&best);
        if is_gif_url(&best) || is_gif_url(raw_url) {
            let poster = discord_proxy_still_url(&best);
            return Some(ClassifiedGif {
                playable_video_url: None,
                animated_image_url: Some(best.clone()),
                poster_url: Some(poster),
                open_url: raw_url.to_string(),
                save_url: Some(best),
                title: embed.title.clone().unwrap_or_else(|| "GIF".into()),
                width: media.width,
                height: media.height,
            });
        }
    }
    None
}

pub fn classify_gif_attachment(att: &crate::DiscordAttachment) -> Option<ClassifiedGif> {
    if !att.is_gif() {
        return None;
    }
    let best = non_empty_opt(att.proxy_url.as_deref()).or_else(|| non_empty_opt(Some(&att.url)))?;
    parse_allowed_https(best)?;
    let poster = discord_proxy_still_url(best);
    let open = non_empty_opt(Some(&att.url)).unwrap_or(best).to_string();
    Some(ClassifiedGif {
        playable_video_url: None,
        animated_image_url: Some(best.to_string()),
        poster_url: Some(poster),
        open_url: open,
        save_url: Some(best.to_string()),
        title: if att.filename.is_empty() {
            "GIF".into()
        } else {
            att.filename.clone()
        },
        width: att.width,
        height: att.height,
    })
}

pub fn extract_plain_gif_links(
    content: &str,
    embeds: &[crate::DiscordEmbed],
) -> Vec<ClassifiedGif> {
    if !content.contains("https://") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for raw_tok in content.split_whitespace() {
        if out.len() >= 4 {
            break;
        }
        let cleaned = raw_tok
            .trim_start_matches('<')
            .trim_end_matches(['>', '.', ',', '!', '?', ';', ':', ')']);
        if !cleaned.starts_with("https://")
            || !is_gif_url(cleaned)
            || parse_allowed_https(cleaned).is_none()
        {
            continue;
        }
        let canon = canonical_cache_key(cleaned);
        if seen.contains(&canon) {
            continue;
        }
        let covered = embeds.iter().any(|e| {
            e.url
                .as_deref()
                .is_some_and(|u| canonical_cache_key(u) == canon)
                || e.thumbnail
                    .as_ref()
                    .and_then(|m| m.url.as_deref())
                    .is_some_and(|u| canonical_cache_key(u) == canon)
                || e.image
                    .as_ref()
                    .and_then(|m| m.url.as_deref())
                    .is_some_and(|u| canonical_cache_key(u) == canon)
        });
        if covered {
            continue;
        }
        seen.push(canon);
        let poster = discord_proxy_still_url(cleaned);
        out.push(ClassifiedGif {
            playable_video_url: None,
            animated_image_url: Some(cleaned.to_string()),
            poster_url: Some(poster),
            open_url: cleaned.to_string(),
            save_url: Some(cleaned.to_string()),
            title: "GIF".into(),
            width: None,
            height: None,
        });
    }
    out
}

pub fn classify_picker_gif(
    src: &str,
    preview: Option<&str>,
    gif_src: Option<&str>,
    format_hint: i32,
) -> PickerGifMedia {
    let src_t = src.trim();
    let preview_ok = non_empty_opt(preview)
        .filter(|u| parse_allowed_https(u).is_some() && !is_video_url(u))
        .map(discord_proxy_still_url);
    let derived_poster = tenor_poster_url(src_t)
        .or_else(|| giphy_poster_url(src_t))
        .filter(|u| parse_allowed_https(u).is_some());
    let src_as_image =
        (!src_t.is_empty() && parse_allowed_https(src_t).is_some() && !is_video_url(src_t))
            .then(|| discord_proxy_still_url(src_t));
    let gif_src_ok = non_empty_opt(gif_src)
        .filter(|u| parse_allowed_https(u).is_some() && !is_video_url(u))
        .map(str::to_string);
    let tiny_gif = tenor_tinygif_url(src_t).filter(|u| parse_allowed_https(u).is_some());
    let norm_gif = {
        let n = normalize_gif_image_url(src_t);
        (!n.is_empty() && !is_video_url(&n) && parse_allowed_https(&n).is_some()).then_some(n)
    };
    let poster_url = preview_ok
        .or(derived_poster)
        .or(src_as_image)
        .or_else(|| gif_src_ok.as_deref().map(discord_proxy_still_url))
        .or_else(|| tiny_gif.clone())
        .or_else(|| norm_gif.clone());
    let hover_video_url = tenor_tinymp4_url(src_t)
        .filter(|u| parse_allowed_https(u).is_some())
        .or_else(|| {
            ((is_video_url(src_t) || format_hint == 2)
                && !src_t.is_empty()
                && parse_allowed_https(src_t).is_some())
            .then(|| src_t.to_string())
        });
    let hover_gif_url = tiny_gif
        .or(gif_src_ok)
        .or_else(|| {
            (!src_t.is_empty() && !is_video_url(src_t) && parse_allowed_https(src_t).is_some())
                .then(|| src_t.to_string())
        })
        .or(norm_gif);
    PickerGifMedia {
        poster_url,
        hover_video_url,
        hover_gif_url,
    }
}

pub fn is_allowed_image_content_type(content_type: Option<&str>) -> bool {
    let Some(raw) = content_type else {
        return true;
    };
    let media_type = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if media_type.is_empty() {
        return true;
    }
    media_type.starts_with("image/")
}

pub fn looks_like_image_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return true;
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return true;
    }
    if bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return true;
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return true;
    }
    if bytes[0] == b'B' && bytes[1] == b'M' {
        return true;
    }
    if bytes[0] == 0 && bytes[1] == 0 && (bytes[2] == 1 || bytes[2] == 2) && bytes[3] == 0 {
        return true;
    }
    let head_len = bytes.len().min(512);
    if let Ok(head) = std::str::from_utf8(&bytes[..head_len]) {
        let trimmed = head.trim_start();
        if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
        {
            return true;
        }
    }
    false
}

const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_CACHE_BYTES: u64 = 150 * 1024 * 1024;
const TARGET_CACHE_BYTES: u64 = 120 * 1024 * 1024;
const MAX_CACHE_FILES: usize = 1500;
const TARGET_CACHE_FILES: usize = 1200;
const PRUNE_EVERY_WRITES: usize = 32;

static CACHE_WRITES: AtomicUsize = AtomicUsize::new(0);

pub fn parse_allowed_https(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return None;
    }
    let host = authority.to_ascii_lowercase();
    let allowed = ALLOWED_EXACT_IMAGE_HOSTS.contains(&host.as_str())
        || ALLOWED_SUFFIX_IMAGE_HOSTS
            .iter()
            .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")));
    if !allowed {
        return None;
    }
    Some((host, path_and_query.to_string()))
}

pub fn resolve_redirect_target(
    current_host: &str,
    current_path: &str,
    location: &str,
) -> Option<(String, String)> {
    let loc = location.trim();
    if loc.is_empty() {
        return None;
    }
    if loc.starts_with("https://") {
        return parse_allowed_https(loc);
    }
    if loc.starts_with("//") {
        return parse_allowed_https(&format!("https:{loc}"));
    }
    if loc.contains("://") || loc.starts_with("http:") {
        return None;
    }
    let next_path = if loc.starts_with('/') {
        loc.to_string()
    } else {
        let base = current_path.split('?').next().unwrap_or("/");
        let dir = match base.rfind('/') {
            Some(i) => &base[..=i],
            None => "/",
        };
        format!("{dir}{loc}")
    };
    parse_allowed_https(&format!("https://{current_host}{next_path}"))
}

pub fn clear_default_cache() -> usize {
    let Some(dir) = default_cache_dir() else {
        return 0;
    };
    let Ok(read_dir) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_file() && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn canonical_cache_key(url: &str) -> String {
    let trimmed = url.trim();
    let Some((base, query)) = trimmed.split_once('?') else {
        return trimmed.to_string();
    };
    let mut kept: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("");
            !key.eq_ignore_ascii_case("ex")
                && !key.eq_ignore_ascii_case("is")
                && !key.eq_ignore_ascii_case("hm")
        })
        .collect();
    if kept.is_empty() {
        return base.to_string();
    }
    kept.sort_unstable();
    format!("{base}?{}", kept.join("&"))
}

pub fn cache_path_for(cache_dir: &Path, url: &str) -> PathBuf {
    let key = canonical_cache_key(url);
    let h1 = fnv64(key.as_bytes(), 0xcbf29ce484222325);
    let h2 = fnv64(key.as_bytes(), 0x84222325cbf29ce4 ^ (key.len() as u64));
    let ext = key
        .split('?')
        .next()
        .and_then(|s| s.rsplit('.').next())
        .map(|s| s.to_ascii_lowercase())
        .filter(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif"))
        .unwrap_or_else(|| "img".into());
    cache_dir.join(format!("{h1:016x}{h2:016x}.{ext}"))
}

fn fnv64(bytes: &[u8], seed: u64) -> u64 {
    let mut h = seed;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn default_cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(base)
            .join("ExoLauncher")
            .join("cache")
            .join("rune-art"),
    )
}

pub fn prune_cache_dir(
    cache_dir: &Path,
    max_bytes: u64,
    target_bytes: u64,
    max_files: usize,
    target_files: usize,
) -> usize {
    let Ok(read_dir) = std::fs::read_dir(cache_dir) else {
        return 0;
    };
    let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;
    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) == Some("tmp") {
            continue;
        }
        let len = meta.len();
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(len);
        entries.push((path, len, modified));
    }
    if total_bytes <= max_bytes && entries.len() <= max_files {
        return 0;
    }
    entries.sort_by_key(|(_, _, modified)| *modified);
    let mut remaining = entries.len();
    let mut removed = 0;
    for (path, len, _) in entries {
        if total_bytes <= target_bytes && remaining <= target_files {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(len);
            remaining = remaining.saturating_sub(1);
            removed += 1;
        }
    }
    removed
}

pub fn cached_file_is_valid_image(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 512];
    let Ok(n) = f.read(&mut head) else {
        return false;
    };
    n > 0 && looks_like_image_bytes(&head[..n])
}

#[cfg(windows)]
pub fn fetch_cached_image(url: &str, cache_dir: &Path) -> Option<PathBuf> {
    let (host, path) = parse_allowed_https(url)?;
    let target = cache_path_for(cache_dir, url);
    if target.is_file() {
        if cached_file_is_valid_image(&target) {
            return Some(target);
        }
        let _ = std::fs::remove_file(&target);
    }
    let bytes = winhttp_get(&host, &path)?;
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES || !looks_like_image_bytes(&bytes) {
        return None;
    }
    std::fs::create_dir_all(cache_dir).ok()?;
    let tmp = target.with_extension("tmp");
    std::fs::write(&tmp, &bytes).ok()?;
    if std::fs::rename(&tmp, &target).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return if target.is_file() && cached_file_is_valid_image(&target) {
            Some(target)
        } else {
            None
        };
    }
    let writes = CACHE_WRITES.fetch_add(1, Ordering::Relaxed) + 1;
    if writes.is_multiple_of(PRUNE_EVERY_WRITES) {
        prune_cache_dir(
            cache_dir,
            MAX_CACHE_BYTES,
            TARGET_CACHE_BYTES,
            MAX_CACHE_FILES,
            TARGET_CACHE_FILES,
        );
    }
    Some(target)
}

#[cfg(not(windows))]
pub fn fetch_cached_image(_url: &str, _cache_dir: &Path) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
struct SharedSession(*mut std::ffi::c_void);

#[cfg(windows)]
unsafe impl Send for SharedSession {}

#[cfg(windows)]
unsafe impl Sync for SharedSession {}

#[cfg(windows)]
fn shared_winhttp_session() -> Option<*mut std::ffi::c_void> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use std::sync::OnceLock;
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DECOMPRESSION_FLAG_DEFLATE,
        WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_OPTION_DECOMPRESSION,
        WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_PROTOCOL_FLAG_HTTP2, WinHttpOpen,
        WinHttpSetOption, WinHttpSetTimeouts,
    };

    static SESSION: OnceLock<Option<SharedSession>> = OnceLock::new();
    let entry = SESSION.get_or_init(|| {
        let agent: Vec<u16> = OsStr::new("ExoLauncher-Rune/1.0")
            .encode_wide()
            .chain(Some(0))
            .collect();
        let raw = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        };
        if raw.is_null() {
            return None;
        }
        unsafe {
            WinHttpSetTimeouts(raw, 4000, 4000, 4000, 8000);
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            WinHttpSetOption(
                raw,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&policy as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let proto = WINHTTP_PROTOCOL_FLAG_HTTP2;
            WinHttpSetOption(
                raw,
                WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL,
                (&proto as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let decomp = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
            WinHttpSetOption(
                raw,
                WINHTTP_OPTION_DECOMPRESSION,
                (&decomp as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
        Some(SharedSession(raw))
    });
    entry.as_ref().map(|s| s.0)
}

#[cfg(windows)]
fn winhttp_get(host: &str, path: &str) -> Option<Vec<u8>> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_TYPE, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest,
    };

    const MAX_REDIRECTS: usize = 3;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    struct Handle(*mut std::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let session = shared_winhttp_session()?;
    let get_w = to_wide("GET");
    let mut cur_host = host.to_string();
    let mut cur_path = path.to_string();

    for hop in 0..=MAX_REDIRECTS {
        let host_w = to_wide(&cur_host);
        let conn = Handle(unsafe { WinHttpConnect(session, host_w.as_ptr(), 443, 0) });
        if conn.0.is_null() {
            return None;
        }

        let path_w = to_wide(&cur_path);
        let req = Handle(unsafe {
            WinHttpOpenRequest(
                conn.0,
                get_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            )
        });
        if req.0.is_null() {
            return None;
        }

        let sent = unsafe { WinHttpSendRequest(req.0, null(), 0, std::ptr::null(), 0, 0, 0) };
        if sent == 0 {
            return None;
        }
        if unsafe { WinHttpReceiveResponse(req.0, std::ptr::null_mut()) } == 0 {
            return None;
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let queried = unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut status_len,
                std::ptr::null_mut(),
            )
        };
        if queried == 0 {
            return None;
        }
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECTS {
                return None;
            }
            let mut loc_bytes: u32 = 0;
            unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    std::ptr::null_mut(),
                    &mut loc_bytes,
                    std::ptr::null_mut(),
                );
            }
            if loc_bytes == 0 || loc_bytes > 8192 {
                return None;
            }
            let mut buf = vec![0u16; (loc_bytes as usize).div_ceil(2)];
            let ok = unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    buf.as_mut_ptr().cast(),
                    &mut loc_bytes,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return None;
            }
            let len = (loc_bytes as usize) / 2;
            let location = String::from_utf16_lossy(&buf[..len.min(buf.len())]);
            let (next_host, next_path) =
                resolve_redirect_target(&cur_host, &cur_path, location.trim_end_matches('\0'))?;
            cur_host = next_host;
            cur_path = next_path;
            continue;
        }
        if status != 200 {
            return None;
        }

        let mut ct_bytes: u32 = 0;
        unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_CONTENT_TYPE,
                null(),
                std::ptr::null_mut(),
                &mut ct_bytes,
                std::ptr::null_mut(),
            );
        }
        if ct_bytes > 0 && ct_bytes <= 512 {
            let mut ct_buf = vec![0u16; (ct_bytes as usize).div_ceil(2)];
            let ok = unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_CONTENT_TYPE,
                    null(),
                    ct_buf.as_mut_ptr().cast(),
                    &mut ct_bytes,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                let len = (ct_bytes as usize) / 2;
                let ct = String::from_utf16_lossy(&ct_buf[..len.min(ct_buf.len())]);
                if !is_allowed_image_content_type(Some(ct.trim_end_matches('\0'))) {
                    return None;
                }
            }
        }

        let mut out = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) } == 0 {
                return None;
            }
            if avail == 0 {
                break;
            }
            let chunk_len = (avail as usize).min(64 * 1024);
            if out.len() + chunk_len > MAX_IMAGE_BYTES {
                return None;
            }
            let start = out.len();
            out.resize(start + chunk_len, 0);
            let mut read: u32 = 0;
            if unsafe {
                WinHttpReadData(
                    req.0,
                    out[start..].as_mut_ptr().cast(),
                    chunk_len as u32,
                    &mut read,
                )
            } == 0
            {
                return None;
            }
            out.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }
        return Some(out);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_steam_cdn_and_rejects_local_or_arbitrary_hosts() {
        assert!(parse_allowed_https("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1091500/header.jpg").is_some());
        assert!(parse_allowed_https("https://media.tenor.com/abcAAAAC/wave.gif").is_some());
        assert!(parse_allowed_https("https://media1.giphy.com/media/xyz/giphy.gif").is_some());
        assert!(parse_allowed_https("https://static.klipy.com/ii/1/a.gif").is_some());
        assert!(
            parse_allowed_https("https://steamcdn-a.akamaihd.net/steam/apps/1/header.jpg")
                .is_some()
        );
        assert!(parse_allowed_https("https://cdn.discordapp.com/avatars/1/a.png").is_some());
        assert!(parse_allowed_https("https://i.imgur.com/abc.gif").is_some());
        assert!(parse_allowed_https("http://shared.fastly.steamstatic.com/a.jpg").is_none());
        assert!(parse_allowed_https("https://127.0.0.1/secret.png").is_none());
        assert!(parse_allowed_https("https://evil.example/a.png").is_none());
        assert!(parse_allowed_https("https://evil.akamaihd.net/a.png").is_none());
        assert!(parse_allowed_https("https://gfycat.com/a.gif").is_none());
        assert!(parse_allowed_https("https://cdn.steamgriddb.com/a.png").is_none());
        assert!(parse_allowed_https("https://images.igdb.com/a.png").is_none());
        assert!(parse_allowed_https("https://i.redd.it/a.png").is_none());
        assert!(parse_allowed_https("https://klipy.co/a.gif").is_none());
        assert!(parse_allowed_https("https://evil.discordapp.com/a.png").is_none());
        assert!(parse_allowed_https("https://evil.imgur.com/a.png").is_none());
        assert!(parse_allowed_https("https://shared.fastly.steamstatic.com:8443/a.jpg").is_none());
    }

    #[test]
    fn redirect_target_revalidates_host_and_scheme_on_every_hop() {
        assert_eq!(
            resolve_redirect_target(
                "cdn.discordapp.com",
                "/attachments/1/a.png",
                "https://media.discordapp.net/attachments/1/a.png"
            ),
            Some((
                "media.discordapp.net".to_string(),
                "/attachments/1/a.png".to_string()
            ))
        );
        assert_eq!(
            resolve_redirect_target("cdn.discordapp.com", "/attachments/1/a.png", "/v2/a.png"),
            Some(("cdn.discordapp.com".to_string(), "/v2/a.png".to_string()))
        );
        assert!(
            resolve_redirect_target(
                "cdn.discordapp.com",
                "/attachments/1/a.png",
                "https://evil.example/track.png"
            )
            .is_none()
        );
        assert!(
            resolve_redirect_target(
                "cdn.discordapp.com",
                "/attachments/1/a.png",
                "https://127.0.0.1/internal"
            )
            .is_none()
        );
        assert!(
            resolve_redirect_target(
                "cdn.discordapp.com",
                "/attachments/1/a.png",
                "http://cdn.discordapp.com/a.png"
            )
            .is_none()
        );
        assert!(
            resolve_redirect_target(
                "cdn.discordapp.com",
                "/attachments/1/a.png",
                "//evil.example/track.png"
            )
            .is_none()
        );
    }

    #[test]
    fn normalize_gif_image_url_rewrites_tenor_and_giphy_video_variants() {
        assert_eq!(
            normalize_gif_image_url("https://media.tenor.com/abc123AAAPo/cat-dance.mp4"),
            "https://media.tenor.com/abc123AAAAC/cat-dance.gif"
        );
        assert_eq!(
            normalize_gif_image_url("https://media.tenor.com/abc123AAAP3/cat-dance.webm?c=1"),
            "https://media.tenor.com/abc123AAAAC/cat-dance.gif?c=1"
        );
        assert_eq!(
            normalize_gif_image_url("https://media.giphy.com/media/123/giphy.mp4"),
            "https://media.giphy.com/media/123/giphy.gif"
        );
        assert_eq!(
            normalize_gif_image_url("https://media.tenor.com/abc123AAAAM/cat-dance.gif"),
            "https://media.tenor.com/abc123AAAAM/cat-dance.gif"
        );
        assert_eq!(
            normalize_gif_image_url("https://cdn.discordapp.com/attachments/1/2/clip.mp4"),
            "https://cdn.discordapp.com/attachments/1/2/clip.mp4"
        );
    }

    #[test]
    fn canonical_cache_key_strips_volatile_discord_signature_params() {
        let a = "https://cdn.discordapp.com/attachments/1/2/photo.png?ex=67000001&is=66f00001&hm=aaa&width=400";
        let b = "https://cdn.discordapp.com/attachments/1/2/photo.png?width=400&ex=67999999&is=67888888&hm=zzz";
        assert_eq!(canonical_cache_key(a), canonical_cache_key(b));
        assert_eq!(
            canonical_cache_key(a),
            "https://cdn.discordapp.com/attachments/1/2/photo.png?width=400"
        );
        let dir = Path::new("cache");
        assert_eq!(cache_path_for(dir, a), cache_path_for(dir, b));

        let c = "https://cdn.discordapp.com/avatars/1/hash.webp?ex=1&is=2&hm=3";
        assert_eq!(
            canonical_cache_key(c),
            "https://cdn.discordapp.com/avatars/1/hash.webp"
        );
    }

    #[test]
    fn prune_cache_dir_evicts_oldest_files_when_over_budget() {
        let dir =
            std::env::temp_dir().join(format!("exo-remote-art-prune-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let f1 = dir.join("a.png");
        let f2 = dir.join("b.png");
        let f3 = dir.join("c.png");
        let tmp = dir.join("inprogress.tmp");
        std::fs::write(&f1, vec![1u8; 40]).expect("write f1");
        std::thread::sleep(std::time::Duration::from_millis(25));
        std::fs::write(&f2, vec![2u8; 40]).expect("write f2");
        std::thread::sleep(std::time::Duration::from_millis(25));
        std::fs::write(&f3, vec![3u8; 40]).expect("write f3");
        std::fs::write(&tmp, vec![4u8; 200]).expect("write tmp");

        assert_eq!(prune_cache_dir(&dir, 200, 100, 10, 5), 0);
        assert!(f1.is_file() && f2.is_file() && f3.is_file());

        let removed = prune_cache_dir(&dir, 100, 50, 10, 5);
        assert_eq!(removed, 2);
        assert!(!f1.is_file());
        assert!(!f2.is_file());
        assert!(f3.is_file());
        assert!(tmp.is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_gif_never_mutates_signed_discord_proxy_urls() {
        let proxy = "https://images-ext-1.discordapp.net/external/abcHMAC/https/media.tenor.com/x8v1oNUOmg4AAAPo/rickroll.mp4";
        assert_eq!(normalize_gif_image_url(proxy), proxy);
        let media = "https://media.discordapp.net/attachments/1/2/clip.mp4?ex=1&is=2&hm=3";
        assert_eq!(normalize_gif_image_url(media), media);
    }

    #[test]
    fn content_type_and_magic_bytes_validation() {
        assert!(is_allowed_image_content_type(Some("image/gif")));
        assert!(is_allowed_image_content_type(Some(
            "image/png; charset=utf-8"
        )));
        assert!(is_allowed_image_content_type(Some("IMAGE/WEBP")));
        assert!(is_allowed_image_content_type(None));
        assert!(!is_allowed_image_content_type(Some("video/mp4")));
        assert!(!is_allowed_image_content_type(Some("video/webm")));
        assert!(!is_allowed_image_content_type(Some(
            "text/html; charset=utf-8"
        )));
        assert!(!is_allowed_image_content_type(Some("application/json")));
        assert!(!is_allowed_image_content_type(Some(
            "application/octet-stream"
        )));

        assert!(looks_like_image_bytes(b"GIF89a\x01\x00"));
        assert!(looks_like_image_bytes(b"\x89PNG\r\n\x1a\n\x00"));
        assert!(looks_like_image_bytes(b"\xFF\xD8\xFF\xE0"));
        assert!(looks_like_image_bytes(b"RIFF\x10\x00\x00\x00WEBP"));
        assert!(!looks_like_image_bytes(b"\x00\x00\x00\x18ftypmp42"));
        assert!(!looks_like_image_bytes(b"<!DOCTYPE html><html>"));
        assert!(!looks_like_image_bytes(b"{\"error\":\"not found\"}"));
    }

    #[test]
    fn classify_gif_embed_separates_playable_video_poster_and_fallback() {
        let tenor_gifv = crate::DiscordEmbed {
            kind: Some("gifv".into()),
            url: Some("https://tenor.com/view/cat-123".into()),
            video: Some(crate::DiscordEmbedMedia {
                url: Some("https://media.tenor.com/abc123AAAPo/cat-dance.mp4".into()),
                proxy_url: Some("https://images-ext-1.discordapp.net/external/hmac/https/media.tenor.com/abc123AAAPo/cat-dance.mp4".into()),
                width: Some(480),
                height: Some(360),
            }),
            thumbnail: Some(crate::DiscordEmbedMedia {
                url: Some("https://media.tenor.com/abc123AAAAe/cat-dance.png".into()),
                proxy_url: Some("https://images-ext-1.discordapp.net/external/hmac/https/media.tenor.com/abc123AAAAe/cat-dance.png".into()),
                width: Some(480),
                height: Some(360),
            }),
            ..Default::default()
        };
        let c = classify_gif_embed(&tenor_gifv).expect("classified tenor gifv");
        assert_eq!(
            c.playable_video_url.as_deref(),
            Some("https://media.tenor.com/abc123AAAPo/cat-dance.mp4")
        );
        assert_eq!(
            c.animated_image_url.as_deref(),
            Some("https://media.tenor.com/abc123AAAAM/cat-dance.gif")
        );
        assert_eq!(
            c.poster_url.as_deref(),
            Some(
                "https://images-ext-1.discordapp.net/external/hmac/https/media.tenor.com/abc123AAAAe/cat-dance.png?format=webp"
            )
        );
        assert_eq!(c.open_url, "https://tenor.com/view/cat-123");
        assert_eq!(c.width, Some(480));
        assert_eq!(c.height, Some(360));

        let giphy_gifv = crate::DiscordEmbed {
            kind: Some("gifv".into()),
            url: Some("https://giphy.com/gifs/abc".into()),
            video: Some(crate::DiscordEmbedMedia {
                url: Some("https://media2.giphy.com/media/abc/giphy.mp4".into()),
                proxy_url: None,
                width: Some(320),
                height: Some(240),
            }),
            thumbnail: None,
            ..Default::default()
        };
        let g = classify_gif_embed(&giphy_gifv).expect("classified giphy gifv");
        assert_eq!(
            g.playable_video_url.as_deref(),
            Some("https://media2.giphy.com/media/abc/giphy.mp4")
        );
        assert_eq!(
            g.poster_url.as_deref(),
            Some("https://media2.giphy.com/media/abc/giphy_s.gif")
        );
        assert_eq!(
            g.animated_image_url.as_deref(),
            Some("https://media2.giphy.com/media/abc/giphy.gif")
        );

        let image_gif = crate::DiscordEmbed {
            kind: Some("image".into()),
            url: Some("https://media.giphy.com/media/abc/giphy.gif".into()),
            thumbnail: Some(crate::DiscordEmbedMedia {
                url: Some("https://media.giphy.com/media/abc/giphy.gif".into()),
                proxy_url: Some("https://images-ext-2.discordapp.net/external/h/https/media.giphy.com/media/abc/giphy.gif".into()),
                width: Some(200),
                height: Some(200),
            }),
            ..Default::default()
        };
        let ig = classify_gif_embed(&image_gif).expect("classified image gif embed");
        assert!(ig.playable_video_url.is_none());
        assert_eq!(
            ig.animated_image_url.as_deref(),
            Some(
                "https://images-ext-2.discordapp.net/external/h/https/media.giphy.com/media/abc/giphy.gif"
            )
        );
        assert_eq!(
            ig.poster_url.as_deref(),
            Some(
                "https://images-ext-2.discordapp.net/external/h/https/media.giphy.com/media/abc/giphy.gif?format=webp"
            )
        );

        let png_embed = crate::DiscordEmbed {
            kind: Some("image".into()),
            thumbnail: Some(crate::DiscordEmbedMedia {
                url: Some("https://cdn.discordapp.com/attachments/1/2/pic.png".into()),
                proxy_url: None,
                width: Some(200),
                height: Some(200),
            }),
            ..Default::default()
        };
        assert!(classify_gif_embed(&png_embed).is_none());
    }

    #[test]
    fn classify_gif_attachment_and_plain_gif_links_and_picker_media() {
        let att = crate::DiscordAttachment {
            id: "1".into(),
            filename: "party.gif".into(),
            url: "https://cdn.discordapp.com/attachments/1/2/party.gif?ex=1&is=2&hm=3".into(),
            proxy_url: Some(
                "https://media.discordapp.net/attachments/1/2/party.gif?ex=1&is=2&hm=3".into(),
            ),
            content_type: Some("image/gif".into()),
            width: Some(400),
            height: Some(300),
            ..Default::default()
        };
        let ca = classify_gif_attachment(&att).expect("gif attachment");
        assert!(ca.playable_video_url.is_none());
        assert_eq!(
            ca.animated_image_url.as_deref(),
            Some("https://media.discordapp.net/attachments/1/2/party.gif?ex=1&is=2&hm=3")
        );
        assert_eq!(
            ca.poster_url.as_deref(),
            Some(
                "https://media.discordapp.net/attachments/1/2/party.gif?ex=1&is=2&hm=3&format=webp"
            )
        );

        let links = extract_plain_gif_links(
            "check https://media.giphy.com/media/xyz/giphy.gif and https://evil.example/bad.gif",
            &[],
        );
        assert_eq!(links.len(), 1);
        assert_eq!(
            links[0].animated_image_url.as_deref(),
            Some("https://media.giphy.com/media/xyz/giphy.gif")
        );
        assert_eq!(
            links[0].poster_url.as_deref(),
            Some("https://media.giphy.com/media/xyz/giphy_s.gif")
        );

        let picker = classify_picker_gif(
            "https://media.tenor.com/x8v1oNUOmg4AAAPo/rickroll.mp4",
            None,
            None,
            2,
        );
        assert_eq!(
            picker.poster_url.as_deref(),
            Some("https://media.tenor.com/x8v1oNUOmg4AAAAe/rickroll.png")
        );
        assert_eq!(
            picker.hover_video_url.as_deref(),
            Some("https://media.tenor.com/x8v1oNUOmg4AAAP1/rickroll.mp4")
        );
        assert_eq!(
            picker.hover_gif_url.as_deref(),
            Some("https://media.tenor.com/x8v1oNUOmg4AAAAM/rickroll.gif")
        );

        let anim_av = discord_avatar_url_for_motion(
            "https://cdn.discordapp.com/avatars/42/a_1234abcd.webp?size=128&quality=lossless",
            true,
        );
        assert_eq!(
            anim_av,
            "https://cdn.discordapp.com/avatars/42/a_1234abcd.gif?size=128"
        );
        let still_av = discord_avatar_url_for_motion(&anim_av, false);
        assert_eq!(
            still_av,
            "https://cdn.discordapp.com/avatars/42/a_1234abcd.webp?size=128"
        );
        let static_user_av = discord_avatar_url_for_motion(
            "https://cdn.discordapp.com/avatars/42/1234abcd.webp?size=128&quality=lossless",
            true,
        );
        assert_eq!(
            static_user_av,
            "https://cdn.discordapp.com/avatars/42/1234abcd.webp?size=128&quality=lossless"
        );
    }
}
